//! Bounded, derived MIME views. Canonical bytes and permissions remain in Kernel.
use super::blob_route::Route;
use super::error::{ApiError, ApiResult};
use mailparse::{MailHeaderMap, ParsedMail};
use serde_json::{Map, Value, json};
use uuid::Uuid;
pub(super) fn parse_error(error: anyhow::Error) -> ApiError {
    if error.is::<crate::mime::WorkLimit>() {
        ApiError {
            status: 413,
            code: "tooLarge",
        }
    } else {
        invalid()
    }
}
fn charge(budget: &mut crate::mime::WorkBudget, bytes: usize) -> ApiResult<()> {
    budget.charge(bytes).map_err(parse_error)
}
pub(super) const DEFAULT_FIELDS: &[&str] = &[
    "partId",
    "blobId",
    "size",
    "name",
    "type",
    "charset",
    "disposition",
    "cid",
    "language",
    "location",
];
pub(super) const FIELDS: &[&str] = &[
    "partId",
    "blobId",
    "size",
    "headers",
    "name",
    "type",
    "charset",
    "disposition",
    "cid",
    "language",
    "location",
    "subParts",
];
#[derive(Clone, Copy, Default)]
pub(super) struct Fetch {
    pub text: bool,
    pub html: bool,
    pub all: bool,
    pub max: usize,
}
pub(super) struct View {
    pub structure: Value,
    pub text: Vec<Value>,
    pub html: Vec<Value>,
    pub attachments: Vec<Value>,
    pub values: Map<String, Value>,
}
fn invalid() -> ApiError {
    ApiError {
        status: 400,
        code: "invalidData",
    }
}
pub(super) fn blob_id(email: Uuid, path: &str) -> String {
    format!("p_{email}_{}", path.replace('.', "_"))
}
pub(super) fn parse_blob(blob: &str) -> ApiResult<(Uuid, String)> {
    if blob.len() > 255 {
        return Err(ApiError::not_found());
    }
    let (id, path) = blob
        .strip_prefix("p_")
        .and_then(|s| s.split_once('_'))
        .ok_or_else(ApiError::not_found)?;
    let email = Uuid::parse_str(id).map_err(|_| ApiError::not_found())?;
    if email.to_string() != id {
        return Err(ApiError::not_found());
    }
    let parts = path.split('_').collect::<Vec<_>>();
    if parts.is_empty()
        || parts.len() > 31
        || parts[0] != "1"
        || parts.iter().any(|s| {
            s.parse::<usize>()
                .ok()
                .is_none_or(|n| n == 0 || n > 512 || n.to_string() != *s)
        })
    {
        return Err(ApiError::not_found());
    }
    Ok((email, parts.join(".")))
}
pub(super) fn validate_fields(fields: Option<&[String]>) -> ApiResult<()> {
    fields.map_or(Ok(()), |f| super::header_projection::validate(f, FIELDS))
}
#[cfg(test)]
fn project(part: &Value, fields: Option<&[String]>) -> Value {
    let mut result = part.as_object().expect("derived MIME object").clone();
    result.retain(|key, _| {
        fields.map_or_else(
            || DEFAULT_FIELDS.contains(&key.as_str()),
            |f| f.contains(key),
        )
    });
    if let Some(children) = result.get_mut("subParts").and_then(Value::as_array_mut) {
        for child in children {
            *child = project(child, fields);
        }
    }
    Value::Object(result)
}
fn cid(part: &ParsedMail<'_>) -> Option<String> {
    let raw = part.headers.get_first_value("Content-ID")?;
    let ids = super::threads::message_ids(&raw);
    if ids.len() == 1 {
        return ids.into_iter().next();
    }
    let raw = raw.trim();
    super::threads::valid_message_id(raw).then(|| raw.to_string())
}
fn essence(part: &ParsedMail<'_>) -> String {
    part.ctype.mimetype.to_ascii_lowercase()
}
fn without_comments(value: &str) -> String {
    let mut result = String::new();
    let mut depth = 0usize;
    let mut escaped = false;
    for c in value.chars() {
        if depth > 0 {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '(' {
                depth += 1;
            } else if c == ')' {
                depth -= 1;
            }
        } else if c == '(' {
            depth = 1;
        } else {
            result.push(c);
        }
    }
    result.trim().to_string()
}
fn transfer(part: &ParsedMail<'_>) -> (String, bool) {
    let encoding = part
        .headers
        .get_first_value("Content-Transfer-Encoding")
        .map(|v| without_comments(&v))
        .unwrap_or_else(|| "7bit".into())
        .to_ascii_lowercase();
    let known = matches!(
        encoding.as_str(),
        "7bit" | "8bit" | "binary" | "base64" | "quoted-printable"
    );
    (encoding, known)
}
fn decoded(part: &ParsedMail<'_>) -> ApiResult<Vec<u8>> {
    use mailparse::body::Body;
    let (encoding, _) = transfer(part);
    let body = Body::new(
        crate::mime::split(part.raw_bytes).1,
        &part.ctype,
        &Some(encoding),
    );
    let bytes = match body {
        Body::Base64(v) => v.get_decoded().map_err(|_| invalid())?,
        Body::QuotedPrintable(v) => {
            // The library's strict mode accepts a final lone '=' as an empty
            // soft break. A soft break requires a line ending; reject that
            // truncated escape (ignoring transport-added terminal SP/HTAB).
            if v.get_raw()
                .iter()
                .rev()
                .find(|&&b| !matches!(b, b' ' | b'\t'))
                == Some(&b'=')
            {
                return Err(invalid());
            }
            quoted_printable::decode(v.get_raw(), quoted_printable::ParseMode::Strict)
                .map_err(|_| invalid())?
        }
        Body::SevenBit(v) | Body::EightBit(v) => v.get_raw().to_vec(),
        Body::Binary(v) => v.get_raw().to_vec(),
    };
    if bytes.len() > crate::blob::MAX_BLOB {
        return Err(ApiError {
            status: 413,
            code: "tooLarge",
        });
    }
    Ok(bytes)
}
fn text_decoded(part: &ParsedMail<'_>, bytes: &[u8]) -> (String, bool) {
    let (_, known_cte) = transfer(part);
    let label = part
        .ctype
        .params
        .get("charset")
        .map(String::as_str)
        .unwrap_or("us-ascii");
    let ascii = matches!(
        label.trim().to_ascii_lowercase().as_str(),
        "us-ascii" | "ascii" | "ansi_x3.4-1968"
    );
    match charset::Charset::for_label(label.as_bytes()) {
        Some(charset) => {
            let (value, _, malformed) = charset.decode(bytes);
            (
                value.replace("\r\n", "\n"),
                !known_cte || malformed || (ascii && !bytes.is_ascii()),
            )
        }
        None => (String::from_utf8_lossy(bytes).replace("\r\n", "\n"), true),
    }
}
pub(super) fn preview_budgeted(
    mail: &ParsedMail<'_>,
    work: &mut crate::mime::WorkBudget,
) -> ApiResult<String> {
    let mut pending = vec![mail];
    while let Some(part) = pending.pop() {
        if essence(part).starts_with("multipart/") {
            pending.extend(part.subparts.iter().rev());
        } else if matches!(essence(part).as_str(), "text/plain" | "text/html")
            && part.get_content_disposition().disposition != mailparse::DispositionType::Attachment
        {
            charge(work, crate::mime::split(part.raw_bytes).1.len())?;
            let bytes = decoded(part)?;
            charge(work, bytes.len())?;
            let (value, _) = text_decoded(part, &bytes);
            charge(work, value.len())?;
            return Ok(value.chars().take(256).collect());
        }
    }
    Ok(String::new())
}

struct Build<'a> {
    source: &'a Route,
    work: Option<&'a mut crate::mime::WorkBudget>,
    header_fields: Option<&'a [String]>,
    fetch: Fetch,
    remaining: usize,
    text: Vec<Value>,
    html: Vec<Value>,
    attachments: Vec<Value>,
    values: Map<String, Value>,
}
impl Build<'_> {
    fn copy_leaf(&mut self, node: &Value) -> ApiResult<Value> {
        if self.header_fields.is_some()
            && let Some(work) = self.work.as_deref_mut()
        {
            super::header_projection::charge_embedded(node, work)?;
        }
        Ok(node.clone())
    }
    fn decode(&mut self, part: &ParsedMail<'_>) -> ApiResult<Vec<u8>> {
        if let Some(work) = self.work.as_mut() {
            charge(work, crate::mime::split(part.raw_bytes).1.len())?;
        }
        let bytes = decoded(part)?;
        if let Some(work) = self.work.as_mut() {
            charge(work, bytes.len())?;
        }
        Ok(bytes)
    }
    fn node(&mut self, part: &ParsedMail<'_>, path: String) -> ApiResult<Value> {
        let kind = essence(part);
        let multipart = kind.starts_with("multipart/");
        let disposition = part
            .headers
            .get_first_value("Content-Disposition")
            .map(|v| {
                without_comments(v.split(';').next().unwrap_or_default()).to_ascii_lowercase()
            });
        let params = part.get_content_disposition();
        let name = params
            .params
            .get("filename")
            .or_else(|| part.ctype.params.get("name"))
            .cloned();
        let charset = if kind.starts_with("text/") {
            Some(
                part.ctype
                    .params
                    .get("charset")
                    .cloned()
                    .unwrap_or_else(|| "us-ascii".into()),
            )
        } else {
            None
        };
        let language = part.headers.get_first_value("Content-Language").map(|v| {
            let cleaned = without_comments(&v);
            cleaned
                .split(',')
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        });
        let bytes = if multipart {
            Vec::new()
        } else {
            self.decode(part)?
        };
        let size = bytes.len();
        let mut node = json!({"partId":if multipart{None}else{Some(&path)},"blobId":if multipart{None}else{Some(self.source.descendant(&path)?)},"size":size,"name":name,"type":kind,"charset":charset,"disposition":disposition,"cid":cid(part),"language":language,"location":part.headers.get_first_value("Content-Location"),"subParts":null});
        if let Some(fields) = self.header_fields {
            if super::header_projection::requested(Some(fields)) {
                let work = self
                    .work
                    .as_deref_mut()
                    .expect("header projections own a budget");
                let block = super::header_projection::Block::parse(part.raw_bytes, work)?;
                block.append(node.as_object_mut().expect("MIME node"), fields, work)?;
            }
        } else {
            node["headers"]=Value::Array(part.headers.iter().map(|h|json!({"name":h.get_key_ref(),"value":String::from_utf8_lossy(h.get_value_raw())})).collect());
        }
        if multipart {
            let mut children = Vec::new();
            for (n, child) in part.subparts.iter().enumerate() {
                children.push(self.node(child, format!("{path}.{}", n + 1))?);
            }
            node["subParts"] = Value::Array(children);
        } else {
            let body = disposition.as_deref() != Some("attachment")
                && matches!(kind.as_str(), "text/plain" | "text/html");
            if body && kind == "text/plain" {
                let copy = self.copy_leaf(&node)?;
                self.text.push(copy);
            } else if body && kind == "text/html" {
                let copy = self.copy_leaf(&node)?;
                self.html.push(copy);
            } else {
                let copy = self.copy_leaf(&node)?;
                self.attachments.push(copy);
            }
            let selected = self.fetch.all && kind.starts_with("text/")
                || body
                    && ((kind == "text/plain" && self.fetch.text)
                        || (kind == "text/html" && self.fetch.html));
            if selected {
                let (mut value, bad) = text_decoded(part, &bytes);
                if let Some(work) = self.work.as_mut() {
                    charge(work, value.len())?;
                }
                let per_part = if self.fetch.max == 0 {
                    65536
                } else {
                    self.fetch.max.min(65536)
                };
                let mut cutoff = value.len().min(self.remaining).min(per_part);
                while !value.is_char_boundary(cutoff) {
                    cutoff -= 1;
                }
                let truncated = cutoff < value.len();
                value.truncate(cutoff);
                self.remaining -= cutoff;
                self.values.insert(
                    path,
                    json!({"value":value,"isEncodingProblem":bad,"isTruncated":truncated}),
                );
            }
        }
        Ok(node)
    }
}
#[cfg(test)]
fn inspect(raw: &[u8], email: Uuid, fetch: Fetch) -> ApiResult<View> {
    let parsed = crate::mime::parse_multipart_tree(raw).map_err(|_| invalid())?;
    inspect_parsed(&parsed, &Route::email(email), fetch, None)
}
#[cfg(test)]
fn inspect_parsed(
    parsed: &ParsedMail<'_>,
    source: &Route,
    fetch: Fetch,
    work: Option<&mut crate::mime::WorkBudget>,
) -> ApiResult<View> {
    let mut build = Build {
        source,
        work,
        header_fields: None,
        fetch,
        remaining: 65536,
        text: Vec::new(),
        html: Vec::new(),
        attachments: Vec::new(),
        values: Map::new(),
    };
    let structure = build.node(parsed, "1".into())?;
    Ok(View {
        structure,
        text: build.text,
        html: build.html,
        attachments: build.attachments,
        values: build.values,
    })
}
fn project_owned(mut part: Value, fields: &[String]) -> Value {
    if let Some(object) = part.as_object_mut() {
        object.retain(|key, _| fields.contains(key));
        if let Some(children) = object.get_mut("subParts").and_then(Value::as_array_mut) {
            for child in children {
                *child = project_owned(child.take(), fields);
            }
        }
    }
    part
}
pub(super) fn inspect_projected(
    parsed: &ParsedMail<'_>,
    source: &Route,
    fetch: Fetch,
    fields: Option<&[String]>,
    work: &mut crate::mime::WorkBudget,
) -> ApiResult<View> {
    let defaults = DEFAULT_FIELDS
        .iter()
        .map(|s| (*s).to_string())
        .collect::<Vec<_>>();
    let fields = fields.unwrap_or(&defaults);
    let mut build = Build {
        source,
        work: Some(work),
        header_fields: Some(fields),
        fetch,
        remaining: 65536,
        text: Vec::new(),
        html: Vec::new(),
        attachments: Vec::new(),
        values: Map::new(),
    };
    let structure = build.node(parsed, "1".to_string())?;
    Ok(View {
        structure: project_owned(structure, fields),
        text: build
            .text
            .into_iter()
            .map(|p| project_owned(p, fields))
            .collect(),
        html: build
            .html
            .into_iter()
            .map(|p| project_owned(p, fields))
            .collect(),
        attachments: build
            .attachments
            .into_iter()
            .map(|p| project_owned(p, fields))
            .collect(),
        values: build.values,
    })
}
pub(super) fn extract(raw: &[u8], path: &str) -> ApiResult<(Vec<u8>, String)> {
    let parsed = crate::mime::parse_multipart_tree(raw).map_err(|_| invalid())?;
    extract_parsed(&parsed, path, None)
}
pub(super) fn extract_budgeted(
    raw: &[u8],
    path: &str,
    work: &mut crate::mime::WorkBudget,
) -> ApiResult<(Vec<u8>, String)> {
    let parsed = crate::mime::parse_budgeted(raw, work).map_err(parse_error)?;
    extract_parsed(&parsed, path, Some(work))
}
fn extract_parsed(
    parsed: &ParsedMail<'_>,
    path: &str,
    mut work: Option<&mut crate::mime::WorkBudget>,
) -> ApiResult<(Vec<u8>, String)> {
    let mut target = parsed;
    let mut segments = path.split('.');
    if segments.next() != Some("1") {
        return Err(ApiError::not_found());
    }
    for segment in segments {
        if !essence(target).starts_with("multipart/") {
            return Err(ApiError::not_found());
        }
        let n = segment
            .parse::<usize>()
            .map_err(|_| ApiError::not_found())?;
        target = target
            .subparts
            .get(n.checked_sub(1).ok_or_else(ApiError::not_found)?)
            .ok_or_else(ApiError::not_found)?;
    }
    if essence(target).starts_with("multipart/") {
        return Err(ApiError::not_found());
    }
    if let Some(work) = work.as_mut() {
        charge(work, crate::mime::split(target.raw_bytes).1.len())?;
    }
    let bytes = decoded(target)?;
    if let Some(work) = work.as_mut() {
        charge(work, bytes.len())?;
    }
    Ok((bytes, essence(target)))
}
#[cfg(test)]
mod tests {
    use super::*;
    const MIXED:&[u8]=b"MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\nContent-Type: text/plain; charset=iso-8859-1\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\ncaf=E9\r\n--x\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename*=utf-8''r%C3%A9sum%C3%A9.bin\r\nContent-ID: (comment) <file@example.invalid>\r\nContent-Language: en, fr\r\nContent-Location: https://invalid.invalid/never-fetch\r\nContent-Transfer-Encoding: base64\r\n\r\nAAEC/w==\r\n--x\r\nContent-Type: text/plain\r\nContent-Disposition: attachment; filename=note.txt\r\n\r\nAttached text\r\n--x--\r\n";
    #[test]
    fn structure_projection_decoded_integrity_and_scoped_ids() {
        let email = Uuid::new_v4();
        let view = inspect(
            MIXED,
            email,
            Fetch {
                all: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(view.structure["partId"].is_null());
        assert!(view.structure["blobId"].is_null());
        assert_eq!(view.structure["subParts"][1]["name"], "résumé.bin");
        assert_eq!(view.structure["subParts"][1]["cid"], "file@example.invalid");
        assert_eq!(
            view.structure["subParts"][1]["language"],
            json!(["en", "fr"])
        );
        let limited = inspect(
            MIXED,
            email,
            Fetch {
                text: true,
                max: 4,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(limited.values["1.1"]["value"], "caf");
        assert_eq!(limited.values["1.1"]["isTruncated"], true);
        assert_eq!(view.text.len(), 1);
        assert_eq!(view.attachments.len(), 2);
        assert_eq!(view.values["1.1"]["value"], "café");
        assert_eq!(view.values["1.3"]["value"], "Attached text");
        assert_eq!(extract(MIXED, "1.2").unwrap().0, vec![0, 1, 2, 255]);
        assert_eq!(extract(MIXED, "1.1").unwrap().0, b"caf\xe9");
        assert_eq!(
            parse_blob(&blob_id(email, "1.2")).unwrap(),
            (email, "1.2".into())
        );
        assert!(extract(MIXED, "1").is_err());
        assert!(extract(MIXED, "1.2.1").is_err());
        let defaults = project(&view.structure, None);
        assert!(defaults.get("subParts").is_none());
        assert!(defaults.get("headers").is_none());
        let fields = vec!["type".into(), "subParts".into(), "blobId".into()];
        let selected = project(&view.structure, Some(&fields));
        assert!(selected["subParts"][0].get("size").is_none());
        assert_eq!(selected["subParts"][1]["blobId"], blob_id(email, "1.2"));
    }
    #[test]
    fn empty_unknown_invalid_encoding_and_opaque_message_are_distinct() {
        assert_eq!(
            extract(b"Content-Type: application/octet-stream\r\n\r\n", "1")
                .unwrap()
                .0,
            b""
        );
        assert_eq!(
            extract(b"Content-Transfer-Encoding: unknown\r\n\r\nAAEC", "1")
                .unwrap()
                .0,
            b"AAEC"
        );
        assert!(extract(b"Content-Transfer-Encoding: base64\r\n\r\n!!!", "1").is_err());
        let raw = b"Content-Type: message/rfc822\r\n\r\nSubject: Nested\r\n\r\nEmbedded body";
        let view = inspect(raw, Uuid::new_v4(), Fetch::default()).unwrap();
        assert!(view.structure["subParts"].is_null());
        assert_eq!(view.attachments.len(), 1);
        assert_eq!(
            extract(raw, "1").unwrap().0,
            b"Subject: Nested\r\n\r\nEmbedded body"
        );
        assert!(extract(raw, "1.1").is_err());
        let id = Uuid::new_v4();
        for path in ["0", "1_0", "1_01", "1__2", "1_513", "1_2_../../"] {
            assert!(parse_blob(&format!("p_{id}_{path}")).is_err());
        }
    }
    #[test]
    fn body_values_report_unknown_encoding_charset_and_lossy_input() {
        for raw in [b"Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: custom\r\n\r\nASCII".as_slice(),b"Content-Type: text/plain; charset=unknown-label\r\n\r\nASCII",b"Content-Type: text/plain; charset=utf-8\r\n\r\ninvalid \xff",b"Content-Type: text/plain; charset=us-ascii\r\n\r\ninvalid \xff"]{
            let view=inspect(raw,Uuid::new_v4(),Fetch{text:true,..Default::default()}).unwrap();assert_eq!(view.values["1"]["isEncodingProblem"],true);
        }
        let raw=b"Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64 \r\n\r\nY2Fmw6k=";
        let view = inspect(
            raw,
            Uuid::new_v4(),
            Fetch {
                text: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(view.values["1"]["value"], "café");
        assert_eq!(view.values["1"]["isEncodingProblem"], false);
        assert_eq!(extract(raw, "1").unwrap().0, "café".as_bytes());
    }
    #[test]
    fn quoted_printable_rejects_malformed_but_preserves_empty_and_soft_breaks() {
        for body in ["=GG", "=", "= ", "=A", "=ff", "unencoded\u{ff}"] {
            let raw = format!(
                "Content-Type: application/octet-stream\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n{body}"
            );
            assert_eq!(
                extract(raw.as_bytes(), "1").unwrap_err().code,
                "invalidData"
            );
        }
        for (body, expected) in [
            ("", ""),
            ("=\r\n", ""),
            ("first=\r\nsecond=3D\r\nthird", "firstsecond=\r\nthird"),
        ] {
            let raw = format!(
                "Content-Type: text/plain\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n{body}"
            );
            assert_eq!(extract(raw.as_bytes(), "1").unwrap().0, expected.as_bytes());
            let view = inspect(
                raw.as_bytes(),
                Uuid::new_v4(),
                Fetch {
                    text: true,
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(view.values["1"]["value"], expected.replace("\r\n", "\n"));
            assert_eq!(view.values["1"]["isEncodingProblem"], false);
        }
    }
    #[test]
    fn nested_alternative_and_related_keep_paths_and_inline_bytes() {
        let raw = b"Content-Type: multipart/related; boundary=x\r\n\r\n--x\r\nContent-Type: multipart/alternative; boundary=y\r\n\r\n--y\r\nContent-Type: text/plain\r\n\r\nplain\r\n--y\r\nContent-Type: text/html\r\n\r\n<p>html<img src=cid:picture@example.invalid></p>\r\n--y--\r\n--x\r\nContent-Type: image/png\r\nContent-Disposition: inline; filename=picture.png\r\nContent-ID: <picture@example.invalid>\r\nContent-Transfer-Encoding: base64\r\n\r\nAAEC\r\n--x--\r\n";
        let email = Uuid::new_v4();
        let view = inspect(
            raw,
            email,
            Fetch {
                text: true,
                html: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(view.text[0]["partId"], "1.1.1");
        assert_eq!(view.html[0]["partId"], "1.1.2");
        assert_eq!(view.values["1.1.1"]["value"], "plain");
        assert_eq!(
            view.values["1.1.2"]["value"],
            "<p>html<img src=cid:picture@example.invalid></p>"
        );
        assert_eq!(view.attachments[0]["blobId"], blob_id(email, "1.2"));
        assert_eq!(view.attachments[0]["cid"], "picture@example.invalid");
        assert_eq!(extract(raw, "1.2").unwrap().0, [0, 1, 2]);
        assert!(extract(raw, "1.1").is_err());
    }
    #[test]
    fn body_values_normalize_crlf_while_download_preserves_octets() {
        for label in ["utf-8", "unknown-label"] {
            let raw =
                format!("Content-Type: text/plain; charset={label}\r\n\r\nfirst\r\nsecond\r\n");
            let view = inspect(
                raw.as_bytes(),
                Uuid::new_v4(),
                Fetch {
                    text: true,
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(view.values["1"]["value"], "first\nsecond\n");
            assert_eq!(view.structure["size"], 15);
            assert_eq!(
                extract(raw.as_bytes(), "1").unwrap().0,
                b"first\r\nsecond\r\n"
            );
        }
    }
    #[test]
    fn structured_header_comments_do_not_change_bytes_or_disposition() {
        let raw=b"Content-Type: text/plain; charset=utf-8\r\nContent-Disposition: (note) attachment; filename=note.txt\r\nContent-Language: (primary) en, fr (secondary)\r\nContent-Transfer-Encoding: (MIME) base64\r\n\r\nY2Fmw6k=";
        let view = inspect(
            raw,
            Uuid::new_v4(),
            Fetch {
                all: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(view.attachments.len(), 1);
        assert_eq!(view.structure["language"], json!(["en", "fr"]));
        assert_eq!(view.values["1"]["value"], "café");
        assert_eq!(view.values["1"]["isEncodingProblem"], false);
        assert_eq!(extract(raw, "1").unwrap().0, "café".as_bytes());
    }
}
