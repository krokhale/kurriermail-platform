use anyhow::{Result, bail, ensure};
use imap_codec::imap_types::fetch::{Part, Section};
use mailparse::{MailHeaderMap, ParsedMail};

const MAX_MIME_DEPTH: usize = 30;
const MAX_MIME_PARTS: usize = 512;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_HEADER_LINES: usize = 1024;
const MAX_SHAPE_WORK: usize = 64 * 1024 * 1024;
#[derive(Debug)]
pub(crate) struct WorkLimit;
impl std::fmt::Display for WorkLimit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MIME work limit")
    }
}
impl std::error::Error for WorkLimit {}
pub(crate) struct WorkBudget(usize);
impl WorkBudget {
    pub(crate) fn spent(&self) -> usize {
        MAX_SHAPE_WORK - self.0
    }
    pub(crate) fn new() -> Self {
        Self(MAX_SHAPE_WORK)
    }
    pub(crate) fn ensure(&self, bytes: usize) -> Result<()> {
        ensure!(bytes <= self.0, WorkLimit);
        Ok(())
    }
    pub(crate) fn charge(&mut self, bytes: usize) -> Result<()> {
        self.0 = self.0.checked_sub(bytes).ok_or(WorkLimit)?;
        Ok(())
    }
}
fn headers_bounded(raw: &[u8]) -> Result<()> {
    let headers = split(raw).0;
    ensure!(
        headers.len() <= MAX_HEADER_BYTES
            && headers.iter().filter(|&&b| b == b'\n').count() <= MAX_HEADER_LINES,
        "MIME header limit"
    );
    Ok(())
}
fn line_prefix(raw: &[u8], start: usize, prefix: &[u8]) -> Option<usize> {
    let mut at = start;
    while at < raw.len() {
        if (at == 0 || raw[at - 1] == b'\n') && raw[at..].starts_with(prefix) {
            return Some(at);
        }
        at += raw[at..].iter().position(|&b| b == b'\n')? + 1;
    }
    None
}
fn before_boundary(raw: &[u8], start: usize, end: usize) -> usize {
    let mut at = end;
    if at > start && raw[at - 1] == b'\n' {
        at -= 1;
        if at > start && raw[at - 1] == b'\r' {
            at -= 1;
        }
    }
    at
}
/// Iterative preflight must precede mailparse's recursive allocation. Delimiter
/// traversal intentionally includes its 0.16.1 line-prefix matching semantics.
fn shape_bounded(
    raw: &[u8],
    budget: &mut WorkBudget,
    follow_messages: bool,
) -> Result<(usize, usize)> {
    let mut pending = vec![(raw, 0usize, false)];
    let mut parts = 0usize;
    let mut work = 0usize;
    let mut header_bytes = 0usize;
    while let Some((part, depth, digest)) = pending.pop() {
        budget.charge(part.len())?;
        parts += 1;
        work = work
            .checked_add(part.len())
            .ok_or_else(|| anyhow::anyhow!("MIME work limit"))?;
        ensure!(
            depth <= MAX_MIME_DEPTH && parts <= MAX_MIME_PARTS && work <= MAX_SHAPE_WORK,
            "MIME complexity limit"
        );
        headers_bounded(part)?;
        header_bytes = header_bytes
            .checked_add(split(part).0.len())
            .ok_or(WorkLimit)?;
        let (headers, body_start) = mailparse::parse_headers(part)?;
        let content_type = mailparse::parse_content_type(
            &headers.get_first_value("Content-Type").unwrap_or_else(|| {
                if digest {
                    "message/rfc822"
                } else {
                    "text/plain"
                }
                .into()
            }),
        );
        if follow_messages && content_type.mimetype == "message/rfc822" && body_start < part.len() {
            pending.push((&part[body_start..], depth + 1, false));
        } else if content_type.mimetype.starts_with("multipart/") {
            let Some(boundary) = content_type.params.get("boundary") else {
                continue;
            };
            ensure!(
                !boundary.is_empty()
                    && boundary.len() <= 200
                    && boundary.bytes().all(|b| (32..127).contains(&b)),
                "MIME boundary limit"
            );
            let marker = format!("--{boundary}");
            let Some(first) = line_prefix(part, body_start, marker.as_bytes()) else {
                continue;
            };
            let mut delimiter_end = first + marker.len();
            while let Some(next_line) = part[delimiter_end..].iter().position(|&b| b == b'\n') {
                let start = delimiter_end + next_line + 1;
                let next = line_prefix(part, start, marker.as_bytes());
                let end = next
                    .map(|n| before_boundary(part, start, n))
                    .unwrap_or(part.len());
                pending.push((
                    &part[start..end],
                    depth + 1,
                    content_type.mimetype == "multipart/digest",
                ));
                ensure!(pending.len() + parts <= MAX_MIME_PARTS, "MIME part limit");
                delimiter_end = next.map(|n| n + marker.len()).unwrap_or(part.len());
                if delimiter_end + 2 > part.len() || part[delimiter_end..].starts_with(b"--") {
                    break;
                }
            }
        }
    }
    Ok((header_bytes, parts))
}
pub fn parse(raw: &[u8]) -> Result<ParsedMail<'_>> {
    // Preserve published/native section preflight semantics.
    shape_bounded(raw, &mut WorkBudget::new(), true)?;
    Ok(mailparse::parse_mail(raw)?)
}
pub(crate) fn parse_multipart_tree(raw: &[u8]) -> Result<ParsedMail<'_>> {
    parse_budgeted(raw, &mut WorkBudget::new())
}
pub(crate) fn parse_budgeted<'a>(raw: &'a [u8], budget: &mut WorkBudget) -> Result<ParsedMail<'a>> {
    // mailparse recursively allocates multipart children only. Attached messages
    // stay opaque until an explicit derived boundary, with one shared budget.
    shape_bounded(raw, budget, false)?;
    Ok(mailparse::parse_mail(raw)?)
}
pub(crate) fn parse_import_budgeted<'a>(
    raw: &'a [u8],
    budget: &mut WorkBudget,
) -> Result<ParsedMail<'a>> {
    let (headers, parts) = shape_bounded(raw, budget, false)?;
    // Conservative admission for variable header/parameter buffers before the
    // established recursive parser allocates them. Actual metadata is metered
    // by the owning import path; no budget reset and no native parser change.
    budget.ensure(
        headers
            .checked_mul(64)
            .and_then(|n| n.checked_add(parts * 256))
            .ok_or(WorkLimit)?,
    )?;
    Ok(mailparse::parse_mail(raw)?)
}
pub fn parse_headers_only(raw: &[u8]) -> Result<ParsedMail<'_>> {
    headers_bounded(raw)?;
    Ok(mailparse::parse_mail(split(raw).0)?)
}
pub fn section_needs_parse(section: &Option<Section<'_>>) -> bool {
    !matches!(
        section,
        None | Some(
            Section::Header(None)
                | Section::Text(None)
                | Section::HeaderFields(None, _)
                | Section::HeaderFieldsNot(None, _)
        )
    )
}
pub fn raw_section(raw: &[u8], section: &Option<Section<'_>>) -> Result<(String, Option<Vec<u8>>)> {
    Ok(match section {
        None => (String::new(), Some(raw.to_vec())),
        Some(Section::Header(None)) => ("HEADER".into(), Some(split(raw).0.to_vec())),
        Some(Section::Text(None)) => ("TEXT".into(), Some(split(raw).1.to_vec())),
        Some(Section::HeaderFields(None, names) | Section::HeaderFieldsNot(None, names)) => {
            let exclude = matches!(section, Some(Section::HeaderFieldsNot(..)));
            let names: Vec<String> = names
                .as_ref()
                .iter()
                .map(|n| String::from_utf8_lossy(n.as_ref()).into_owned())
                .collect();
            (
                format!(
                    "{} ({})",
                    if exclude {
                        "HEADER.FIELDS.NOT"
                    } else {
                        "HEADER.FIELDS"
                    },
                    names.join(" ")
                ),
                Some(filtered_headers(raw, &names, exclude)),
            )
        }
        _ => bail!("structured MIME section required"),
    })
}

pub fn quote(s: &str) -> String {
    if s.bytes().any(|b| !(32..127).contains(&b)) {
        format!("{{{}}}\r\n{}", s.len(), s)
    } else {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }
}
fn nstring(s: Option<String>) -> String {
    s.map(|s| quote(&s)).unwrap_or_else(|| "NIL".into())
}
pub fn split(raw: &[u8]) -> (&[u8], &[u8]) {
    let mut end = 0;
    for line in raw.split_inclusive(|&b| b == b'\n') {
        end += line.len();
        if line == b"\r\n" || line == b"\n" {
            return (&raw[..end], &raw[end..]);
        }
    }
    (raw, &[])
}

fn single(a: &mailparse::SingleInfo) -> String {
    let (local, domain) = a.addr.rsplit_once('@').unwrap_or((&a.addr, ""));
    format!(
        "({} NIL {} {})",
        nstring(a.display_name.clone()),
        quote(local),
        quote(domain)
    )
}
fn addresses(s: Option<String>) -> String {
    let Some(s) = s else { return "NIL".into() };
    let Ok(addrs) = mailparse::addrparse(&s) else {
        return "NIL".into();
    };
    let mut result = String::new();
    for a in addrs.iter() {
        match a {
            mailparse::MailAddr::Single(a) => result.push_str(&single(a)),
            mailparse::MailAddr::Group(g) => {
                result.push_str(&format!("(NIL NIL {} NIL)", quote(&g.group_name)));
                for a in &g.addrs {
                    result.push_str(&single(a))
                }
                result.push_str("(NIL NIL NIL NIL)");
            }
        }
    }
    if result.is_empty() {
        "NIL".into()
    } else {
        format!("({result})")
    }
}
pub fn envelope(mail: &ParsedMail<'_>) -> String {
    let h = &mail.headers;
    let from = h.get_first_value("From");
    format!(
        "({} {} {} {} {} {} {} {} {} {})",
        nstring(h.get_first_value("Date")),
        nstring(h.get_first_value("Subject")),
        addresses(from.clone()),
        addresses(h.get_first_value("Sender").or(from.clone())),
        addresses(h.get_first_value("Reply-To").or(from)),
        addresses(h.get_first_value("To")),
        addresses(h.get_first_value("Cc")),
        addresses(h.get_first_value("Bcc")),
        nstring(h.get_first_value("In-Reply-To")),
        nstring(h.get_first_value("Message-ID"))
    )
}
fn parameters(params: &std::collections::BTreeMap<String, String>) -> String {
    if params.is_empty() {
        "NIL".into()
    } else {
        format!(
            "({})",
            params
                .iter()
                .map(|(k, v)| format!("{} {}", quote(&k.to_ascii_uppercase()), quote(v)))
                .collect::<Vec<_>>()
                .join(" ")
        )
    }
}
fn disposition(mail: &ParsedMail<'_>) -> String {
    let Some(value) = mail.headers.get_first_value("Content-Disposition") else {
        return "NIL".into();
    };
    let p = mailparse::parse_content_disposition(&value);
    let kind = value
        .split(';')
        .next()
        .unwrap_or("inline")
        .trim()
        .to_ascii_uppercase();
    let params = p.params.into_iter().collect();
    format!("({} {})", quote(&kind), parameters(&params))
}
pub fn structure(mail: &ParsedMail<'_>, extended: bool, depth: usize) -> Result<String> {
    if depth > 30 {
        bail!("MIME nesting exceeds prototype limit")
    }
    let (kind, subtype) = mail
        .ctype
        .mimetype
        .split_once('/')
        .unwrap_or(("text", "plain"));
    let params = mail
        .ctype
        .params
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if kind.eq_ignore_ascii_case("multipart") {
        // RFC 3501 body-type-mpart is 1*body SP media-subtype: child
        // bodies are adjacent, with no SP between their parentheses.
        let bodies = mail
            .subparts
            .iter()
            .map(|p| structure(p, extended, depth + 1))
            .collect::<Result<Vec<_>>>()?
            .concat();
        let mut out = vec![quote(&subtype.to_ascii_uppercase())];
        if extended {
            out.extend([
                parameters(&params),
                disposition(mail),
                "NIL".into(),
                "NIL".into(),
            ]);
        }
        return Ok(format!("({bodies} {})", out.join(" ")));
    }
    let (_, body) = split(mail.raw_bytes);
    let mut out = vec![
        quote(&kind.to_ascii_uppercase()),
        quote(&subtype.to_ascii_uppercase()),
        parameters(&params),
        nstring(mail.headers.get_first_value("Content-ID")),
        nstring(mail.headers.get_first_value("Content-Description")),
        quote(
            &mail
                .headers
                .get_first_value("Content-Transfer-Encoding")
                .unwrap_or_else(|| "7BIT".into())
                .to_ascii_uppercase(),
        ),
        body.len().to_string(),
    ];
    if kind.eq_ignore_ascii_case("text") {
        out.push(body.iter().filter(|&&b| b == b'\n').count().to_string())
    } else if kind.eq_ignore_ascii_case("message") && subtype.eq_ignore_ascii_case("rfc822") {
        let nested = parse(body)?;
        out.push(envelope(&nested));
        out.push(structure(&nested, extended, depth + 1)?);
        out.push(body.iter().filter(|&&b| b == b'\n').count().to_string());
    }
    if extended {
        out.extend(["NIL".into(), disposition(mail), "NIL".into(), "NIL".into()]);
    }
    Ok(format!("({})", out.join(" ")))
}
fn part<'a>(mail: &ParsedMail<'a>, numbers: &Part) -> Result<Option<&'a [u8]>> {
    let mut raw = mail.raw_bytes;
    for (depth, n) in numbers.0.as_ref().iter().enumerate() {
        let mut current = parse(raw)?;
        if depth > 0
            && current
                .ctype
                .mimetype
                .eq_ignore_ascii_case("message/rfc822")
        {
            raw = split(raw).1;
            current = parse(raw)?;
            if current.subparts.is_empty() && n.get() == 1 {
                continue;
            }
        } else if depth == 0 && current.subparts.is_empty() && n.get() == 1 {
            continue;
        }
        let Some(child) = current.subparts.get((n.get() - 1) as usize) else {
            return Ok(None);
        };
        raw = child.raw_bytes;
    }
    Ok(Some(raw))
}
fn message_section(raw: &[u8]) -> Result<Option<&[u8]>> {
    let mail = parse_headers_only(raw)?;
    Ok(mail
        .ctype
        .mimetype
        .eq_ignore_ascii_case("message/rfc822")
        .then(|| split(raw).1))
}
fn part_name(part: &Part) -> String {
    part.0
        .as_ref()
        .iter()
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(".")
}
fn prefix(p: &Option<Part>, suffix: &str) -> String {
    p.as_ref()
        .map(|p| format!("{}.{}", part_name(p), suffix))
        .unwrap_or_else(|| suffix.into())
}
fn filtered_headers(raw: &[u8], names: &[String], exclude: bool) -> Vec<u8> {
    let (head, _) = split(raw);
    let mut groups: Vec<Vec<u8>> = Vec::new();
    for line in head.split_inclusive(|b| *b == b'\n') {
        if line == b"\r\n" || line == b"\n" {
            break;
        }
        if (line.starts_with(b" ") || line.starts_with(b"\t")) && !groups.is_empty() {
            groups.last_mut().unwrap().extend_from_slice(line)
        } else {
            groups.push(line.to_vec())
        }
    }
    let mut result = Vec::new();
    for group in groups {
        let key = group.split(|b| *b == b':').next().unwrap_or(&[]);
        let found = names.iter().any(|n| key.eq_ignore_ascii_case(n.as_bytes()));
        if found != exclude {
            result.extend(group)
        }
    }
    result.extend_from_slice(b"\r\n");
    result
}
pub fn section(
    mail: &ParsedMail<'_>,
    section: &Option<Section<'_>>,
) -> Result<(String, Option<Vec<u8>>)> {
    let Some(section) = section else {
        return Ok((String::new(), Some(mail.raw_bytes.to_vec())));
    };
    let (name, p, mode) = match section {
        Section::Part(p) => (part_name(p), Some(p), "body"),
        Section::Header(p) => (prefix(p, "HEADER"), p.as_ref(), "header"),
        Section::Text(p) => (prefix(p, "TEXT"), p.as_ref(), "body"),
        Section::Mime(p) => (format!("{}.MIME", part_name(p)), Some(p), "header"),
        Section::HeaderFields(p, names) | Section::HeaderFieldsNot(p, names) => {
            let exclude = matches!(section, Section::HeaderFieldsNot(..));
            let names: Vec<String> = names
                .as_ref()
                .iter()
                .map(|n| String::from_utf8_lossy(n.as_ref()).into_owned())
                .collect();
            let label = format!(
                "{} ({})",
                prefix(
                    p,
                    if exclude {
                        "HEADER.FIELDS.NOT"
                    } else {
                        "HEADER.FIELDS"
                    }
                ),
                names.join(" ")
            );
            let target = match p {
                Some(p) => match part(mail, p)? {
                    Some(raw) => message_section(raw)?,
                    None => None,
                },
                None => Some(mail.raw_bytes),
            };
            return Ok((
                label,
                target.map(|raw| filtered_headers(raw, &names, exclude)),
            ));
        }
    };
    let target = match p {
        Some(p) => part(mail, p)?,
        None => Some(mail.raw_bytes),
    };
    let target = if p.is_some() && matches!(section, Section::Header(_) | Section::Text(_)) {
        match target {
            Some(raw) => message_section(raw)?,
            None => None,
        }
    } else {
        target
    };
    let result = target.map(|raw| {
        let (h, b) = split(raw);
        if mode == "header" {
            h.to_vec()
        } else {
            b.to_vec()
        }
    });
    Ok((name, result))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preflight_bounds_recursion_parts_and_headers_before_parse() -> Result<()> {
        let mut raw = Vec::new();
        for n in 0..1024 {
            raw.extend(
                format!("Content-Type: multipart/mixed; boundary=b{n}\r\n\r\n--b{n}\r\n")
                    .as_bytes(),
            );
        }
        raw.extend(b"Content-Type: text/plain\r\n\r\nsynthetic\r\n");
        for n in (0..1024).rev() {
            raw.extend(format!("\r\n--b{n}--\r\n").as_bytes());
        }
        assert!(parse(&raw).is_err());
        assert_eq!(raw_section(&raw, &None)?.1.unwrap(), raw);
        assert!(parse_headers_only(&raw).is_ok());
        let mut broad = b"Content-Type: multipart/mixed; boundary=x\r\n\r\n".to_vec();
        for _ in 0..600 {
            broad.extend(b"--x\r\nContent-Type: text/plain\r\n\r\npart\r\n");
        }
        broad.extend(b"--x--\r\n");
        assert!(parse(&broad).is_err());
        let huge = format!("X-Long: {}\r\n\r\nbody", "x".repeat(MAX_HEADER_BYTES));
        assert!(parse_headers_only(huge.as_bytes()).is_err());
        // Earliest blank line wins for mixed CRLF/LF and empty headers.
        assert_eq!(
            split(b"Subject: mixed\n\nbody\r\n\r\nrest").1,
            b"body\r\n\r\nrest"
        );
        assert_eq!(split(b"\r\nbody").1, b"body");
        Ok(())
    }
    #[test]
    fn multipart_fetch_response_obeys_imap_grammar() -> Result<()> {
        use imap_codec::{ResponseCodec, decode::Decoder};
        let raw = b"Content-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\nContent-Type: multipart/alternative; boundary=y\r\n\r\n--y\r\nContent-Type: text/plain\r\n\r\nplain\r\n--y\r\nContent-Type: text/html\r\n\r\n<p>html</p>\r\n--y--\r\n--x\r\nContent-Type: application/octet-stream\r\nContent-Transfer-Encoding: base64\r\n\r\nAAEC\r\n--x--\r\n";
        let mail = parse(raw)?;
        for (name, extended) in [("BODY", false), ("BODYSTRUCTURE", true)] {
            let response = format!(
                "* 1 FETCH (UID 42 {name} {})\r\n",
                structure(&mail, extended, 0)?
            );
            let (remaining, _) = ResponseCodec::new()
                .decode(response.as_bytes())
                .map_err(|e| {
                    anyhow::anyhow!("Independent response grammar rejected {name}: {e:?}")
                })?;
            assert!(remaining.is_empty());
        }
        Ok(())
    }
    #[test]
    fn exact_headers_and_mime_parts() -> Result<()> {
        let raw=b"From: Alice <alice@example.test>\r\nSubject: Example\r\nX-Fold: a\r\n b\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\nContent-Type: text/plain\r\n\r\nbody\r\n--x\r\nContent-Type: application/octet-stream; name=a.bin\r\nContent-Disposition: attachment; filename=a.bin\r\nContent-Transfer-Encoding: base64\r\n\r\nAAECAw==\r\n--x--\r\n";
        let m = mailparse::parse_mail(raw)?;
        assert_eq!(section(&m, &None)?.1.unwrap(), raw);
        let s = structure(&m, true, 0)?;
        assert!(s.contains("ATTACHMENT"));
        assert!(s.contains("a.bin"));
        assert!(envelope(&m).contains("alice"));
        assert_eq!(
            filtered_headers(raw, &["x-fold".into()], false),
            b"X-Fold: a\r\n b\r\n\r\n"
        );
        Ok(())
    }
}
