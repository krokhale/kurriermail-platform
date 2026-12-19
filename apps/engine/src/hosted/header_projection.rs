//! Canonical, read-only header projections. Never repair the persisted cache here.
use super::error::{ApiError, ApiResult};
use crate::mime::WorkBudget;
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::Datelike;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Form {
    Raw,
    Text,
    Addresses,
    GroupedAddresses,
    MessageIds,
    Date,
    URLs,
}
struct Selector<'a> {
    name: &'a str,
    form: Form,
    all: bool,
}
impl<'a> Selector<'a> {
    fn parse(property: &'a str) -> ApiResult<Self> {
        let pieces = property
            .strip_prefix("header:")
            .ok_or_else(ApiError::invalid)?
            .split(':')
            .collect::<Vec<_>>();
        let name = pieces[0];
        if name.is_empty() || name.len() > 255 || !name.bytes().all(|b| (33..=126).contains(&b)) {
            return Err(ApiError::invalid());
        }
        let (form, all) = match &pieces[1..] {
            [] => (Form::Raw, false),
            ["all"] => (Form::Raw, true),
            [form] => (parse_form(form)?, false),
            [form, "all"] => (parse_form(form)?, true),
            _ => return Err(ApiError::invalid()),
        };
        if !form_allowed(name, form) {
            return Err(ApiError::invalid());
        }
        Ok(Self { name, form, all })
    }
}
fn parse_form(value: &str) -> ApiResult<Form> {
    Ok(match value {
        "asRaw" => Form::Raw,
        "asText" => Form::Text,
        "asAddresses" => Form::Addresses,
        "asGroupedAddresses" => Form::GroupedAddresses,
        "asMessageIds" => Form::MessageIds,
        "asDate" => Form::Date,
        "asURLs" => Form::URLs,
        _ => return Err(ApiError::invalid()),
    })
}
fn form_allowed(name: &str, form: Form) -> bool {
    let name = name.to_ascii_lowercase();
    let addresses = [
        "from",
        "sender",
        "reply-to",
        "to",
        "cc",
        "bcc",
        "resent-from",
        "resent-sender",
        "resent-reply-to",
        "resent-to",
        "resent-cc",
        "resent-bcc",
    ];
    let ids = [
        "message-id",
        "in-reply-to",
        "references",
        "resent-message-id",
    ];
    let date = ["date", "resent-date"];
    let text = ["subject", "comments", "keywords"];
    let urls = [
        "list-help",
        "list-unsubscribe",
        "list-subscribe",
        "list-post",
        "list-owner",
        "list-archive",
    ];
    let known = addresses
        .iter()
        .chain(ids.iter())
        .chain(date.iter())
        .chain(text.iter())
        .chain(urls.iter())
        .any(|s| *s == name)
        || matches!(name.as_str(), "return-path" | "received");
    !known
        || match form {
            Form::Raw => true,
            Form::Text => text.contains(&name.as_str()) || name == "list-id",
            Form::Addresses | Form::GroupedAddresses => addresses.contains(&name.as_str()),
            Form::MessageIds => ids.contains(&name.as_str()),
            Form::Date => date.contains(&name.as_str()),
            Form::URLs => urls.contains(&name.as_str()),
        }
}
pub(super) fn requested(fields: Option<&[String]>) -> bool {
    fields.is_some_and(|f| f.iter().any(|s| s == "headers" || s.starts_with("header:")))
}
pub(super) fn validate(fields: &[String], fixed: &[&str]) -> ApiResult<()> {
    if fields.len() > 100 {
        return Err(ApiError::invalid());
    }
    for field in fields {
        if !fixed.contains(&field.as_str()) {
            Selector::parse(field)?;
        }
    }
    Ok(())
}
pub(super) fn charge(work: &mut WorkBudget, bytes: usize) -> ApiResult<()> {
    work.charge(bytes).map_err(super::mime_parts::parse_error)
}
/// Charge the exact formatted entry, including keys, escapes and nested arrays.
pub(super) fn charge_entry(work: &mut WorkBudget, key: &str, value: &Value) -> ApiResult<()> {
    charge_serialized(&(key, value), work)
}
/// Count serialized variable data without first allocating a JSON buffer.
pub(super) fn charge_serialized(
    value: &impl serde::Serialize,
    work: &mut WorkBudget,
) -> ApiResult<()> {
    struct Meter<'a>(&'a mut WorkBudget);
    impl std::io::Write for Meter<'_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.charge(bytes.len()).map_err(std::io::Error::other)?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Meter(work), value).map_err(|_| ApiError {
        status: 413,
        code: "tooLarge",
    })
}
pub(super) fn charge_embedded(value: &Value, work: &mut WorkBudget) -> ApiResult<()> {
    if let Some(object) = value.as_object() {
        for (key, value) in object {
            if key == "headers" || key.starts_with("header:") {
                charge_entry(work, key, value)?;
            }
        }
        if let Some(children) = object.get("subParts").and_then(Value::as_array) {
            for child in children {
                charge_embedded(child, work)?;
            }
        }
    }
    Ok(())
}
struct Field {
    name: String,
    value: String,
}
pub(super) struct Block {
    fields: Vec<Field>,
}
pub(super) struct Conveniences {
    pub fields: Map<String, Value>,
    pub date: Option<(i64, i32)>,
}
impl Block {
    pub(super) fn conveniences(&self, work: &mut WorkBudget) -> ApiResult<Conveniences> {
        let fields = [
            ("subject", "Subject", Form::Text),
            ("from", "From", Form::Addresses),
            ("to", "To", Form::Addresses),
            ("cc", "Cc", Form::Addresses),
            ("bcc", "Bcc", Form::Addresses),
            ("replyTo", "Reply-To", Form::Addresses),
            ("sender", "Sender", Form::Addresses),
            ("messageId", "Message-ID", Form::MessageIds),
            ("inReplyTo", "In-Reply-To", Form::MessageIds),
            ("references", "References", Form::MessageIds),
            ("sentAt", "Date", Form::Date),
        ];
        let mut object = Map::new();
        let mut tuple = None;
        for (key, name, form) in fields {
            let raw = self
                .fields
                .iter()
                .rev()
                .find(|f| f.name.eq_ignore_ascii_case(name));
            let value = if let Some(raw) = raw {
                charge(work, raw.value.len())?;
                if form == Form::Date {
                    let parsed = date(&raw.value);
                    tuple = parsed.map(|d| (d.timestamp(), d.timestamp_subsec_nanos() as i32));
                    parsed
                        .map(|d| json!(d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)))
                        .unwrap_or(Value::Null)
                } else {
                    format_value(&raw.value, form)
                }
            } else {
                Value::Null
            };
            charge_entry(work, key, &value)?;
            object.insert(key.to_owned(), value);
        }
        Ok(Conveniences {
            fields: object,
            date: tuple,
        })
    }
    pub(super) fn received_date(
        &self,
        work: &mut WorkBudget,
    ) -> ApiResult<Option<chrono::DateTime<chrono::Utc>>> {
        for field in self
            .fields
            .iter()
            .filter(|f| f.name.eq_ignore_ascii_case("Received"))
        {
            // Existing unfolding/comment helpers allocate bounded temporary
            // strings. Reserve their conservative copy work BEFORE doing so.
            charge(
                work,
                field
                    .value
                    .len()
                    .checked_mul(8)
                    .ok_or_else(ApiError::unavailable)?,
            )?;
            let Some(clean) = without_comments(&unfold(&field.value), false) else {
                continue;
            };
            let Some((_, suffix)) = clean.rsplit_once(';') else {
                continue;
            };
            let Some(date) = date(suffix).map(|d| d.with_timezone(&chrono::Utc)) else {
                continue;
            };
            if (0..=9999).contains(&date.year())
                && date.timestamp_subsec_nanos() < 1_000_000_000
                && date.timestamp_subsec_nanos() % 1000 == 0
            {
                return Ok(Some(date));
            }
        }
        Ok(None)
    }
    pub fn parse(raw: &[u8], work: &mut WorkBudget) -> ApiResult<Self> {
        // Reuse the existing root bounds/parser; recover values from consumed
        // source slices because MailHeader::get_value_raw removes initial SP.
        crate::mime::parse_headers_only(raw).map_err(|_| ApiError {
            status: 400,
            code: "invalidData",
        })?;
        let raw = crate::mime::split(raw).0;
        charge(work, raw.len())?;
        let mut at = 0;
        let mut fields = Vec::new();
        while at < raw.len() && !raw[at..].starts_with(b"\r\n") && !raw[at..].starts_with(b"\n") {
            let (header, used) = mailparse::parse_header(&raw[at..]).map_err(|_| ApiError {
                status: 400,
                code: "invalidData",
            })?;
            if used == 0 {
                return Err(ApiError {
                    status: 400,
                    code: "invalidData",
                });
            }
            let source = &raw[at..at + used];
            let source = source
                .strip_suffix(b"\r\n")
                .or_else(|| source.strip_suffix(b"\n"))
                .unwrap_or(source);
            let value = source
                .iter()
                .position(|&b| b == b':')
                .map(|colon| &source[colon + 1..])
                .unwrap_or_default();
            fields.push(Field {
                name: header.get_key_ref().to_string(),
                value: String::from_utf8_lossy(value)
                    .chars()
                    .filter(|&c| c != '\0')
                    .collect(),
            });
            at += used;
        }
        Ok(Self { fields })
    }
    pub fn append(
        &self,
        object: &mut Map<String, Value>,
        fields: &[String],
        work: &mut WorkBudget,
    ) -> ApiResult<()> {
        let mut emitted = BTreeSet::new();
        for key in fields {
            if !emitted.insert(key) {
                continue;
            }
            let value = if key == "headers" {
                Some(Value::Array(
                    self.fields
                        .iter()
                        .map(|f| json!({"name":f.name,"value":f.value}))
                        .collect(),
                ))
            } else if key.starts_with("header:") {
                let selector = Selector::parse(key)?;
                let mut matching = self
                    .fields
                    .iter()
                    .filter(|f| f.name.eq_ignore_ascii_case(selector.name));
                if selector.all {
                    let mut values = Vec::new();
                    for field in matching {
                        charge(work, field.value.len())?;
                        values.push(format_value(&field.value, selector.form));
                    }
                    Some(Value::Array(values))
                } else if let Some(field) = matching.next_back() {
                    charge(work, field.value.len())?;
                    Some(format_value(&field.value, selector.form))
                } else {
                    Some(Value::Null)
                }
            } else {
                None
            };
            if let Some(value) = value {
                charge_entry(work, key, &value)?;
                object.insert(key.clone(), value);
            }
        }
        Ok(())
    }
}
fn unfold(value: &str) -> String {
    value.replace("\r\n", "").replace('\n', "")
}
/// The encoding separator followed by an initial Q escape also spells '?='.
/// Search for a closing token only within the payload and the 75-byte limit.
fn encoded_word_end(value: &str) -> Option<usize> {
    let bytes = value.as_bytes();
    let word = &bytes[..bytes.len().min(75)];
    if !word.starts_with(b"=?") {
        return None;
    }
    let charset_end = 2 + word[2..].iter().position(|&byte| byte == b'?')?;
    let encoding_end = charset_end
        + 1
        + word[charset_end + 1..]
            .iter()
            .position(|&byte| byte == b'?')?;
    let payload = encoding_end + 1;
    Some(payload + word[payload..].windows(2).position(|pair| pair == b"?=")? + 2)
}
fn encoded_word(word: &str) -> Option<String> {
    if word.len() > 75 {
        return None;
    }
    let word = word.strip_prefix("=?")?.strip_suffix("?=")?;
    let mut parts = word.split('?');
    let label = parts.next()?;
    let encoding = parts.next()?;
    let text = parts.next()?;
    if parts.next().is_some()
        || label.is_empty()
        || text.is_empty()
        || !word.bytes().all(|b| (33..=126).contains(&b))
        || label.bytes().any(|b| b"()<>@,;:\\\"/[]?=".contains(&b))
    {
        return None;
    }
    // RFC2231 extends encoded-word charset with an optional '*language'.
    // Language metadata does not change decoding or become displayed text.
    let label = if let Some((charset, language)) = label.split_once('*') {
        if charset.is_empty()
            || language.split('-').any(|part| {
                part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_alphanumeric())
            })
        {
            return None;
        }
        charset
    } else {
        label
    };
    let bytes = match encoding {
        "b" | "B" => STANDARD.decode(text).ok()?,
        "q" | "Q" => {
            let bytes = text.as_bytes();
            let mut at = 0;
            while at < bytes.len() {
                if bytes[at] == b'=' {
                    if !bytes.get(at + 1).is_some_and(u8::is_ascii_hexdigit)
                        || !bytes.get(at + 2).is_some_and(u8::is_ascii_hexdigit)
                    {
                        return None;
                    }
                    at += 3;
                } else {
                    at += 1;
                }
            }
            quoted_printable::decode(text.replace('_', " "), quoted_printable::ParseMode::Strict)
                .ok()?
        }
        _ => return None,
    };
    Some(
        match charset::Charset::for_label_no_replacement(label.as_bytes()) {
            Some(charset) => charset
                .decode_without_bom_handling(&bytes)
                .0
                .chars()
                .filter(|c| !c.is_control())
                .collect(),
            None => "\u{fffd}".to_string(),
        },
    )
}
fn text(value: &str) -> String {
    let input = unfold(value);
    let input = input.trim_start_matches(' ');
    let mut result = String::new();
    let mut copied = 0;
    let mut search = 0;
    let mut previous_encoded = false;
    while let Some(relative) = input[search..].find("=?") {
        let start = search + relative;
        search = start + 2;
        if start > 0 && !matches!(input.as_bytes()[start - 1], b' ' | b'\t') {
            continue;
        }
        let Some(end) = encoded_word_end(&input[start..]).map(|end| start + end) else {
            continue;
        };
        if end < input.len() && !matches!(input.as_bytes()[end], b' ' | b'\t') {
            continue;
        }
        let Some(decoded) = encoded_word(&input[start..end]) else {
            continue;
        };
        let between = &input[copied..start];
        if !previous_encoded || !between.bytes().all(|b| matches!(b, b' ' | b'\t')) {
            result.push_str(between);
        }
        result.push_str(&decoded);
        copied = end;
        search = end;
        previous_encoded = true;
    }
    result.push_str(&input[copied..]);
    result.nfc().collect()
}
fn clean_name(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .nfc()
        .collect()
}
/// Mailparse returns to Initial after a group and expects the next mailbox,
/// rather than consuming its separating comma. Remove only that lexical CFWS/
/// delimiter boundary, never punctuation from an already parsed addr-spec.
fn group_tail(value: &str, mut at: usize) -> usize {
    let bytes = value.as_bytes();
    while let Some(&byte) = bytes.get(at) {
        if matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | b',') {
            at += 1;
        } else if byte == b'(' {
            let start = at;
            let mut depth = 1usize;
            let mut escaped = false;
            at += 1;
            while depth > 0 {
                let Some(&byte) = bytes.get(at) else {
                    return start; // Retain malformed input for best-effort parsing.
                };
                if escaped {
                    escaped = false;
                } else if byte == b'\\' {
                    escaped = true;
                } else if byte == b'(' {
                    depth += 1;
                } else if byte == b')' {
                    depth -= 1;
                }
                at += 1;
            }
        } else {
            break;
        }
    }
    at
}
/// Mailparse's address tokenizer decodes words inside quoted strings too. Shield
/// those literals (and addr-spec tokens) before using its established grammar.
/// NUL cannot collide: it has already been removed from canonical Raw values.
fn address_input(value: &str) -> (String, Vec<String>) {
    let mut result = String::new();
    let mut literals = Vec::new();
    let mut quoted = false;
    let mut escaped = false;
    let mut angle = false;
    let mut literal = false;
    let mut comments = 0usize;
    let mut at = 0;
    let mut last_encoded = false;
    while at < value.len() {
        if value[at..].starts_with("=?")
            && let Some(end) = encoded_word_end(&value[at..]).map(|end| at + end)
        {
            let boundary = |ch: u8| ch.is_ascii_whitespace() || b"(),:;<>".contains(&ch);
            let decoded = (!quoted
                && !angle
                && !literal
                && (at == 0 || boundary(value.as_bytes()[at - 1]))
                && (end == value.len() || boundary(value.as_bytes()[end])))
            .then(|| encoded_word(&value[at..end]))
            .flatten();
            if decoded.is_some() && last_encoded {
                while result.ends_with([' ', '\t', '\r', '\n']) {
                    result.pop();
                }
            }
            last_encoded = decoded.is_some();
            let marker = format!("\0{}\0", literals.len());
            let (replacement, next) = if let Some(decoded) = decoded {
                (decoded, end)
            } else {
                // Shield only the opening token for a literal/invalid word;
                // its remaining quotes, commas or brackets still belong to the
                // address grammar and must not disappear inside a placeholder.
                ("=?".to_string(), at + 2)
            };
            literals.push(replacement);
            result.push_str(&marker);
            at = next;
            continue;
        }
        let ch = value[at..].chars().next().expect("in bounds");
        let group_end = !quoted && !angle && !literal && comments == 0 && !escaped && ch == ';';
        result.push(ch);
        at += ch.len_utf8();
        if !ch.is_ascii_whitespace() {
            last_encoded = false;
        }
        if escaped {
            escaped = false;
        } else if comments > 0 {
            match ch {
                '\\' => escaped = true,
                '(' => comments += 1,
                ')' => comments -= 1,
                _ => {}
            }
        } else if literal {
            if ch == '\\' {
                escaped = true;
            } else if ch == ']' {
                literal = false;
            }
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            quoted = !quoted;
        } else if !quoted && ch == '[' {
            literal = true;
        } else if !quoted && ch == '<' {
            angle = true;
        } else if !quoted && ch == '>' {
            angle = false;
        } else if !quoted && !angle && ch == '(' {
            comments = 1;
        }
        if group_end {
            at = group_tail(value, at);
        }
    }
    (result, literals)
}
fn restore(value: &str, literals: &[String]) -> String {
    let mut result = String::new();
    let mut rest = value;
    while let Some(at) = rest.find('\0') {
        result.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let Some(end) = after.find('\0') else {
            result.push_str(after);
            return result;
        };
        if let Some(replacement) = after[..end]
            .parse::<usize>()
            .ok()
            .and_then(|n| literals.get(n))
        {
            result.push_str(replacement);
        }
        rest = &after[end + 1..];
    }
    result.push_str(rest);
    result
}
fn addresses(value: &str, grouped: bool) -> Value {
    let (input, literals) = address_input(value);
    let source = format!("From:{input}\r\n");
    let Ok((header, _)) = mailparse::parse_header(source.as_bytes()) else {
        return json!([]);
    };
    let Ok(parsed) = mailparse::addrparse_header(&header) else {
        return json!([]);
    };
    let name = |value: &str| clean_name(&restore(value, &literals));
    let address = |a: &mailparse::SingleInfo| json!({"name":a.display_name.as_deref().map(name),"email":restore(&a.addr,&literals)});
    if !grouped {
        return Value::Array(
            parsed
                .iter()
                .flat_map(|a| match a {
                    mailparse::MailAddr::Single(a) => vec![address(a)],
                    mailparse::MailAddr::Group(g) => g.addrs.iter().map(address).collect(),
                })
                .collect(),
        );
    }
    let mut result = Vec::new();
    let mut singles = Vec::new();
    for item in parsed.iter() {
        match item {
            mailparse::MailAddr::Single(a) => singles.push(address(a)),
            mailparse::MailAddr::Group(g) => {
                if !singles.is_empty() {
                    result.push(json!({"name":null,"addresses":std::mem::take(&mut singles)}));
                }
                result.push(json!({"name":name(&g.group_name),"addresses":g.addrs.iter().map(address).collect::<Vec<_>>()}));
            }
        }
    }
    if !singles.is_empty() {
        result.push(json!({"name":null,"addresses":singles}));
    }
    Value::Array(result)
}
/// Obsolete msg-id CFWS may occur inside angle brackets. URI parentheses and
/// quoted-string/domain-literal parentheses remain data in their own grammars.
fn without_comments(value: &str, inside_ids: bool) -> Option<String> {
    let mut result = String::new();
    let mut depth = 0;
    let mut escaped = false;
    let mut angle = false;
    let mut quoted = false;
    let mut literal = false;
    for ch in value.chars() {
        if depth > 0 {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '(' {
                depth += 1;
            } else if ch == ')' {
                depth -= 1;
                if depth == 0 {
                    result.push(' ');
                }
            }
        } else if escaped {
            result.push(ch);
            escaped = false;
        } else if literal {
            result.push(ch);
            if ch == '\\' {
                escaped = true;
            } else if ch == ']' {
                literal = false;
            }
        } else if angle && !quoted && ch == '[' {
            literal = true;
            result.push(ch);
        } else if ch == '\\' && quoted {
            result.push(ch);
            escaped = true;
        } else if ch == '"' {
            quoted = !quoted;
            result.push(ch);
        } else if !quoted && ch == '<' {
            angle = true;
            result.push(ch);
        } else if !quoted && ch == '>' {
            angle = false;
            result.push(ch);
        } else if (!angle || inside_ids) && !quoted && ch == '(' {
            depth = 1;
        } else if (!angle || inside_ids) && !quoted && ch == ')' {
            return None;
        } else {
            result.push(ch);
        }
    }
    (depth == 0 && !quoted && !literal && !escaped).then_some(result)
}
fn id_atom(value: &str) -> bool {
    !value.is_empty()
        && value.split('.').all(|part| {
            !part.is_empty()
                && part.chars().all(|c| {
                    c.is_ascii_alphanumeric()
                        || "!#$%&'*+-/=?^_`{|}~".contains(c)
                        || !c.is_ascii() && !c.is_control()
                })
        })
}
fn quoted_end(value: &str, end: char) -> Option<usize> {
    let mut escaped = false;
    for (at, c) in value.char_indices().skip(1) {
        if escaped {
            if c.is_control() && c != '\t' {
                return None;
            }
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == end {
            return Some(at + c.len_utf8());
        } else if (c.is_control() || c.is_ascii_whitespace())
            && !(end == '"' && matches!(c, ' ' | '\t'))
            || (end == ']' && matches!(c, '[' | ']'))
        {
            return None;
        }
    }
    None
}
fn trim_fws(value: &str) -> &str {
    value.trim_start_matches([' ', '\t', '\r', '\n'])
}
/// RFC5322 obs-id-left/right use local-part/domain: CFWS is allowed around
/// words, dots and '@', but must never join two otherwise separate atoms.
fn id_words(mut rest: &str, quoted: bool) -> Option<(String, &str)> {
    let mut result = String::new();
    loop {
        rest = trim_fws(rest);
        let end = if quoted && rest.starts_with('"') {
            quoted_end(rest, '"')?
        } else {
            let end = rest
                .find(['.', '@', ' ', '\t', '\r', '\n'])
                .unwrap_or(rest.len());
            if !id_atom(&rest[..end]) {
                return None;
            }
            end
        };
        result.push_str(&rest[..end]);
        rest = trim_fws(&rest[end..]);
        if let Some(next) = rest.strip_prefix('.') {
            result.push('.');
            rest = next;
        } else {
            return Some((result, rest));
        }
    }
}
fn normalized_id(value: &str) -> Option<String> {
    let (left, rest) = id_words(value, true)?;
    let rest = trim_fws(rest.strip_prefix('@')?);
    let (right, rest) = if rest.starts_with('[') {
        let end = quoted_end(rest, ']')?;
        if end <= 2 {
            return None;
        }
        (rest[..end].to_string(), &rest[end..])
    } else {
        id_words(rest, false)?
    };
    trim_fws(rest).is_empty().then(|| format!("{left}@{right}"))
}
fn message_ids(value: &str) -> Value {
    let Some(clean) = without_comments(&unfold(value), true) else {
        return Value::Null;
    };
    // mailparse::msgidparse stops at any '>', including valid quoted/literal
    // data. Keep the bounded RFC token boundary separate from write/group keys.
    let mut rest = clean.trim();
    let mut ids = Vec::new();
    while !rest.is_empty() {
        let Some(body) = rest.strip_prefix('<') else {
            return Value::Null;
        };
        let mut quoted = false;
        let mut literal = false;
        let mut escaped = false;
        let mut end = None;
        for (at, ch) in body.char_indices() {
            if escaped {
                escaped = false;
            } else if ch == '\\' && (quoted || literal) {
                escaped = true;
            } else if quoted {
                if ch == '"' {
                    quoted = false;
                }
            } else if literal {
                if ch == ']' {
                    literal = false;
                }
            } else if ch == '"' {
                quoted = true;
            } else if ch == '[' {
                literal = true;
            } else if ch == '>' {
                end = Some(at);
                break;
            }
        }
        let Some(end) = end else { return Value::Null };
        let Some(id) = normalized_id(&body[..end]) else {
            return Value::Null;
        };
        ids.push(Value::String(id));
        rest = body[end + 1..].trim_start();
    }
    if ids.is_empty() {
        Value::Null
    } else {
        Value::Array(ids)
    }
}
fn urls(value: &str) -> Value {
    let Some(clean) = without_comments(value, false) else {
        return Value::Null;
    };
    let mut rest = clean.trim();
    let mut values = Vec::new();
    while let Some(start) = rest.strip_prefix('<') {
        let Some(end) = start.find('>') else { break };
        let target = start[..end]
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .collect::<String>();
        if url::Url::parse(&target).is_err() {
            break;
        }
        values.push(target);
        rest = start[end + 1..].trim();
        let Some(next) = rest.strip_prefix(',') else {
            break;
        };
        rest = next.trim();
    }
    if values.is_empty() {
        Value::Null
    } else {
        json!(values)
    }
}
fn date(value: &str) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    without_comments(&unfold(value), false)
        .and_then(|s| chrono::DateTime::parse_from_rfc2822(s.trim()).ok())
        .filter(|d| (0..=9999).contains(&d.year()))
}
fn format_value(value: &str, form: Form) -> Value {
    match form {
        Form::Raw => json!(value),
        Form::Text => json!(text(value)),
        Form::Addresses => addresses(value, false),
        Form::GroupedAddresses => addresses(value, true),
        Form::MessageIds => message_ids(value),
        Form::URLs => urls(value),
        Form::Date => date(value)
            .map(|d| json!(d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)))
            .unwrap_or(Value::Null),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(raw: &[u8], fields: &[&str]) -> Map<String, Value> {
        let mut work = WorkBudget::new();
        let block = Block::parse(raw, &mut work).unwrap();
        let mut object = Map::new();
        block
            .append(
                &mut object,
                &fields.iter().map(|s| (*s).to_string()).collect::<Vec<_>>(),
                &mut work,
            )
            .unwrap();
        object
    }
    #[test]
    fn raw_last_all_case_and_null_preserve_source_folding() {
        let raw = b"X-Test: first\r\nX-TEST:  second\r\n\tcontinued\0\xff\r\n\r\nBody";
        let value = read(
            raw,
            &[
                "headers",
                "header:x-Test",
                "header:X-Test:all",
                "header:Missing",
                "header:Missing:all",
            ],
        );
        assert_eq!(value["header:x-Test"], "  second\r\n\tcontinued\u{fffd}");
        assert_eq!(
            value["header:X-Test:all"],
            json!([" first", "  second\r\n\tcontinued\u{fffd}"])
        );
        assert!(value["header:Missing"].is_null());
        assert_eq!(value["header:Missing:all"], json!([]));
        assert_eq!(value["headers"][0]["name"], "X-Test");
    }
    #[test]
    fn selector_rules_and_text_placement_normalization() {
        for field in [
            "header:Date:asText",
            "header:From:asDate",
            "header:X:all:asText",
            "header:X:astext",
            "header::all",
            "header:X:asRaw:all:all",
        ] {
            assert!(Selector::parse(field).is_err(), "{field}");
        }
        for field in [
            "header:From:asGroupedAddresses:all",
            "header:List-Unsubscribe:asURLs",
            "header:X-Vendor:asDate",
            "header:Resent-Reply-To:asAddresses",
        ] {
            assert!(Selector::parse(field).is_ok(), "{field}");
        }
        assert_eq!(
            text(" =?utf-8?Q?caf=C3=A9?= \t =?utf-8?Q?_=65=CC=81?="),
            "café é"
        );
        assert_eq!(
            text("prefix=?utf-8?Q?literal?=suffix"),
            "prefix=?utf-8?Q?literal?=suffix"
        );
        assert_eq!(text("(=?utf-8?Q?literal?=)"), "(=?utf-8?Q?literal?=)");
        assert_eq!(text("=?utf-8?Q?a=00=01b?="), "ab");
        assert_eq!(text("e\u{301}"), "é");
        assert_eq!(text(" first\r\n\tcontinued"), "first\tcontinued");
    }
    #[test]
    fn structured_forms_keep_grouping_and_failures_per_occurrence() {
        let value=read(b"To: a@example.invalid, Friends: b@example.invalid, c@example.invalid;, d@example.invalid\r\nBcc: Undisclosed:;\r\nReferences: (comment) <one@example.invalid> <two@[127.0.0.1]>\r\nDate: Fri, 21 Nov 1997 09:55:06 -0600\r\nList-Unsubscribe: (help) <mailto:list@example.invalid>, <https://example.invalid/a(b)>\r\n\r\n", &["header:To:asGroupedAddresses","header:To:asAddresses","header:Bcc:asGroupedAddresses","header:References:asMessageIds","header:Date:asDate","header:List-Unsubscribe:asURLs"]);
        assert_eq!(
            value["header:To:asGroupedAddresses"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert_eq!(value["header:To:asAddresses"].as_array().unwrap().len(), 4);
        assert_eq!(
            value["header:Bcc:asGroupedAddresses"][0]["addresses"],
            json!([])
        );
        assert_eq!(
            value["header:References:asMessageIds"],
            json!(["one@example.invalid", "two@[127.0.0.1]"])
        );
        assert_eq!(value["header:Date:asDate"], "1997-11-21T09:55:06-06:00");
        assert_eq!(
            value["header:List-Unsubscribe:asURLs"],
            json!([
                "mailto:list@example.invalid",
                "https://example.invalid/a(b)"
            ])
        );
        assert!(message_ids("<not-an-id>").is_null());
        assert!(format_value("31 Feb 2024 00:00:00 +0000", Form::Date).is_null());
        assert!(urls("NO").is_null());
        assert_eq!(
            format_value("Sat, 31 Dec 2016 23:59:60 +0000", Form::Date),
            "2016-12-31T23:59:60Z"
        );
        assert_eq!(
            message_ids("(c) <\"a>b\"@[x>y]> <müller@example.invalid>"),
            json!(["\"a>b\"@[x>y]", "müller@example.invalid"])
        );
    }
    #[test]
    fn address_helper_does_not_decode_quoted_or_addr_spec_words() {
        let value = addresses("\"=?utf-8?Q?literal?=\" <a@example.invalid>", false);
        assert_eq!(value[0]["name"], "=?utf-8?Q?literal?=");
        let value = addresses("Álïce =?utf-8?Q?Smi=C3=AEth?= <a@example.invalid>", false);
        assert_eq!(value[0]["name"], "Álïce Smiîth");
        let value = addresses("<\"=?utf-8?Q?literal?=\"@example.invalid>", false);
        assert!(
            value[0]["email"]
                .as_str()
                .unwrap()
                .contains("=?utf-8?Q?literal?=")
        );
        assert_eq!(text("=?utf-8?Q?truncated=?="), "=?utf-8?Q?truncated=?=");
        let value = addresses("=?utf-8?Q?Last=2C_First?= <a@example.invalid>", false);
        assert_eq!(value[0]["name"], "Last, First");
        let nested = format!(
            "=?utf-8?B?{}?= <a@example.invalid>",
            STANDARD.encode("=?utf-8?Q?literal?=")
        );
        assert_eq!(addresses(&nested, false)[0]["name"], "=?utf-8?Q?literal?=");
    }
    #[test]
    fn retained_case_variants_and_missing_keys_share_one_budget() {
        let raw = format!("X-Long: {}\r\n\r\n", "x".repeat(400));
        let fields = vec!["header:X-Long:asRaw".to_string(); 100];
        let mut work = WorkBudget::new();
        work.charge(64 * 1024 * 1024 - 1400).unwrap();
        let block = Block::parse(raw.as_bytes(), &mut work).unwrap();
        let mut object = Map::new();
        block.append(&mut object, &fields, &mut work).unwrap();
        assert_eq!(object.len(), 1);
        assert!(
            block
                .append(&mut object, &["header:x-long:asRaw".to_string()], &mut work)
                .is_err_and(|e| e.code == "tooLarge")
        );
        let mut work = WorkBudget::new();
        work.charge(64 * 1024 * 1024 - 512).unwrap();
        let block = Block::parse(b"\r\n", &mut work).unwrap();
        let mut object = Map::new();
        let fields = vec![
            format!("header:{}:asRaw", "a".repeat(255)),
            format!("header:A{}:asRaw", "a".repeat(254)),
        ];
        assert!(
            block
                .append(&mut object, &fields, &mut work)
                .is_err_and(|e| e.code == "tooLarge")
        );
    }
    #[test]
    fn every_retained_header_array_copy_is_metered() {
        let raw = format!("X-Long: {}\r\n\r\n", "x".repeat(400));
        let mut work = WorkBudget::new();
        work.charge(64 * 1024 * 1024 - 1000).unwrap();
        let block = Block::parse(raw.as_bytes(), &mut work).unwrap();
        let mut object = Map::new();
        block
            .append(&mut object, &["headers".to_string()], &mut work)
            .unwrap();
        assert!(
            charge_embedded(&Value::Object(object), &mut work).is_err_and(|e| e.code == "tooLarge")
        );
    }
    #[test]
    fn obsolete_identification_cfws_and_defined_resent_form_rules() {
        assert_eq!(
            message_ids("<(comment)one@example.invalid>"),
            json!(["one@example.invalid"])
        );
        assert_eq!(
            message_ids("<two (comment) @ example.invalid>"),
            json!(["two@example.invalid"])
        );
        assert_eq!(
            message_ids("<\"a\r\n b\" (c) @ example.invalid>"),
            json!(["\"a b\"@example.invalid"])
        );
        assert_eq!(
            message_ids("< (outer(nested)) one (c) . two @ example (c) . invalid >"),
            json!(["one.two@example.invalid"])
        );
        assert_eq!(
            message_ids("< (c) \"a (literal)>b\" . two @ [x(y)>z] (c) >"),
            json!(["\"a (literal)>b\".two@[x(y)>z]"])
        );
        for value in [
            "<one (c) two@example.invalid>",
            "<one@example (c) invalid>",
            "<one(unclosed@example.invalid>",
        ] {
            assert!(message_ids(value).is_null(), "{value}");
        }
        for form in ["Text", "Date", "MessageIds", "URLs"] {
            assert!(Selector::parse(&format!("header:Resent-Reply-To:as{form}")).is_err());
        }
        for form in ["Raw", "Addresses", "GroupedAddresses"] {
            assert!(Selector::parse(&format!("header:Resent-Reply-To:as{form}:all")).is_ok());
        }
    }
    #[test]
    fn encoded_word_language_is_separate_from_charset() {
        for language in ["fr", "FR", "en-US", "zh-Hant"] {
            let word = format!("=?utf-8*{language}?Q?caf=C3=A9?=");
            assert_eq!(text(&word), "café");
            assert_eq!(
                addresses(&format!("{word} <one@example.invalid>"), false)[0]["name"],
                "café"
            );
        }
        assert_eq!(text("=?utf-8*fr?B?Y2Fmw6k=?="), "café");
        assert_eq!(text("=?unknown*fr?Q?value?="), "\u{fffd}");
        assert_eq!(
            text("\"=?utf-8*fr?Q?literal?=\""),
            "\"=?utf-8*fr?Q?literal?=\""
        );
        for value in [
            "=?utf-8*?Q?value?=",
            "=?utf-8*fr*en?Q?value?=",
            "=?utf-8*fr--CA?Q?value?=",
        ] {
            assert_eq!(text(value), value);
        }
    }
    #[test]
    fn q_word_initial_escape_is_payload_not_the_terminator() {
        for charset in ["UTF-8", "UTF-8*fr"] {
            let word = format!("=?{charset}?Q?=C3=81l=C3=AFce?=");
            assert_eq!(text(&word), "Álïce");
            assert_eq!(
                addresses(&format!("{word} <alice@example.invalid>"), false)[0]["name"],
                "Álïce"
            );
            assert_eq!(
                addresses(&format!("{word}: alice@example.invalid;"), true)[0]["name"],
                "Álïce"
            );
        }
    }
    #[test]
    fn group_separator_does_not_become_the_following_mailbox() {
        for group in ["Team", "=?UTF-8?Q?=C3=89quipe?="] {
            let value = format!(
                "{group}: \"Bob, B\" <bob@example.invalid>, carol@example.invalid;, lone@example.invalid"
            );
            assert_eq!(addresses(&value, false)[2]["email"], "lone@example.invalid");
            assert_eq!(
                addresses(&value, true)[1]["addresses"][0]["email"],
                "lone@example.invalid"
            );
        }
        let value = "A: a@example.invalid; (outer(nested)) , B: b@example.invalid;, Tail <\"comma,name\"@example.invalid>, <left@[a;,b]>";
        let flat = addresses(value, false);
        assert_eq!(flat[0]["email"], "a@example.invalid");
        assert_eq!(flat[1]["email"], "b@example.invalid");
        assert_eq!(flat[2]["email"], "\"comma,name\"@example.invalid");
        assert_eq!(flat[3]["email"], "left@[a;,b]");
    }
}
