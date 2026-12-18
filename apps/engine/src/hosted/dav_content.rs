//! RFC bytes are canonical; JSON is a bounded, rebuildable projection.
use super::error::{ApiError, ApiResult};
use crate::{
    dav_data::{self, Component},
    dav_format as format, dav_recurrence,
};
use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone, Utc};
use ical::property::Property;
use serde_json::{Value, json};
use uuid::Uuid;

pub(super) fn invalid() -> ApiError {
    ApiError {
        status: 400,
        code: "invalidData",
    }
}
fn unsupported() -> ApiError {
    ApiError {
        status: 409,
        code: "unsupportedEdit",
    }
}
fn prop(name: &str, value: String) -> Property {
    Property {
        name: name.into(),
        value: Some(value),
        params: None,
    }
}
fn val(props: &[Property], name: &str) -> String {
    unescape(format::value(props, name).unwrap_or_default())
}
fn escaped(text: &str) -> ApiResult<String> {
    if text.len() > 8192
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    {
        return Err(invalid());
    }
    Ok(text
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace(';', "\\;")
        .replace(',', "\\,"))
}
fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(c) => out.push(c),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}
fn split(text: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut escape = false;
    for c in text.chars() {
        if c == ';' && !escape {
            parts.push(String::new());
        } else {
            parts.last_mut().expect("one part").push(c);
        }
        if escape {
            escape = false;
        } else if c == '\\' {
            escape = true;
        }
    }
    parts
}
fn replace(props: &mut Vec<Property>, name: &str, values: Vec<Property>) {
    props.retain(|p| dav_data::base_name(&p.name) != name);
    props.extend(values);
}
fn string<'a>(v: &'a Value, key: &str) -> ApiResult<&'a str> {
    v[key].as_str().ok_or_else(invalid)
}
fn known(v: &Value, fields: &[&str]) -> ApiResult<()> {
    if v.as_object()
        .is_none_or(|v| v.keys().any(|k| !fields.contains(&k.as_str())))
    {
        return Err(invalid());
    }
    Ok(())
}
fn birthday(text: &str) -> ApiResult<String> {
    if let Some(md) = text.strip_prefix("--") {
        NaiveDate::parse_from_str(&format!("2000-{md}"), "%Y-%m-%d").map_err(|_| invalid())?;
        if text.len() != 7 {
            return Err(invalid());
        }
        Ok(format!("--{}", md.replace('-', "")))
    } else {
        let date = NaiveDate::parse_from_str(text, "%Y-%m-%d").map_err(|_| invalid())?;
        if text.len() != 10 {
            return Err(invalid());
        }
        Ok(date.format("%Y%m%d").to_string())
    }
}
fn birthday_summary(p: &Property) -> Option<String> {
    let raw = p.value.as_deref()?;
    if format::parameter(p, "VALUE").is_some_and(|v| v.eq_ignore_ascii_case("text")) {
        return None;
    }
    let normalized = raw.replace('-', "");
    if raw.starts_with("--") && normalized.len() == 4 {
        let text = format!("--{}-{}", &normalized[..2], &normalized[2..]);
        return birthday(&text).ok().map(|_| text);
    }
    let date = NaiveDate::parse_from_str(&normalized, "%Y%m%d").ok()?;
    if format::parameter(p, "X-APPLE-OMIT-YEAR").is_some_and(|year| raw.starts_with(year)) {
        Some(date.format("--%m-%d").to_string())
    } else {
        Some(date.format("%Y-%m-%d").to_string())
    }
}
fn contact_summary(c: &Component) -> Value {
    let names = split(format::value(&c.properties, "N").unwrap_or_default());
    let values = |name| {
        c.properties
            .iter()
            .filter(|p| dav_data::base_name(&p.name) == name)
            .take(32)
            .map(|p| {
                let label = format::parameter(p, "TYPE")
                    .unwrap_or("other")
                    .to_ascii_lowercase();
                json!({"value":unescape(p.value.as_deref().unwrap_or_default()),"label":if label=="cell"{"mobile"}else{&label}})
            })
            .collect::<Vec<_>>()
    };
    let birth = c
        .properties
        .iter()
        .find(|p| dav_data::base_name(&p.name) == "BDAY");
    let editable = !c.properties.iter().any(|p| {
        matches!(
            dav_data::base_name(&p.name),
            "KIND" | "X-ADDRESSBOOKSERVER-KIND"
        ) && p.value.as_deref() != Some("individual")
    }) && birth.is_none_or(|p| birthday_summary(p).is_some());
    json!({"editable":editable,"contact":{"fullName":val(&c.properties,"FN"),"familyName":unescape(names.first().map(String::as_str).unwrap_or_default()),"givenName":unescape(names.get(1).map(String::as_str).unwrap_or_default()),"emails":values("EMAIL"),"phones":values("TEL"),"note":val(&c.properties,"NOTE"),"birthday":birth.and_then(birthday_summary)}})
}
fn edit_contact(c: &mut Component, fields: &Value, create: bool) -> ApiResult<()> {
    known(
        fields,
        &[
            "fullName",
            "givenName",
            "familyName",
            "emails",
            "phones",
            "note",
            "birthday",
        ],
    )?;
    if create && fields.get("fullName").is_none() {
        return Err(invalid());
    }
    for (field, name) in [("fullName", "FN"), ("note", "NOTE")] {
        if fields.get(field).is_some() {
            let text = string(fields, field)?;
            if field == "fullName" && text.trim().is_empty() {
                return Err(invalid());
            }
            replace(&mut c.properties, name, vec![prop(name, escaped(text)?)]);
        }
    }
    if fields.get("givenName").is_some() || fields.get("familyName").is_some() {
        let mut names = split(format::value(&c.properties, "N").unwrap_or_default());
        names.resize(5, String::new());
        for (field, i) in [("familyName", 0), ("givenName", 1)] {
            if fields.get(field).is_some() {
                names[i] = escaped(string(fields, field)?)?;
            }
        }
        replace(&mut c.properties, "N", vec![prop("N", names.join(";"))]);
    }
    for (field, name) in [("emails", "EMAIL"), ("phones", "TEL")] {
        if let Some(input) = fields.get(field) {
            let values = input
                .as_array()
                .filter(|v| v.len() <= 32)
                .ok_or_else(invalid)?;
            let mut props = Vec::new();
            // Replacing grouped properties would leave Apple's companion labels stale.
            if c.properties
                .iter()
                .any(|p| dav_data::base_name(&p.name) == name && p.name.contains('.'))
            {
                return Err(unsupported());
            }
            for item in values {
                known(item, &["value", "label"])?;
                let text = string(item, "value")?;
                if text.len() > 1024 || text.is_empty() {
                    return Err(invalid());
                }
                let label = item
                    .get("label")
                    .map(|v| v.as_str().ok_or_else(invalid))
                    .transpose()?
                    .unwrap_or("other");
                if !["home", "work", "other", "mobile"].contains(&label) {
                    return Err(invalid());
                }
                let mut p = prop(name, escaped(text)?);
                p.params = Some(vec![(
                    "TYPE".into(),
                    vec![if label == "mobile" { "cell" } else { label }.into()],
                )]);
                if name == "TEL" && format::value(&c.properties, "VERSION") == Some("4.0") {
                    p.params
                        .as_mut()
                        .expect("parameters")
                        .push(("VALUE".into(), vec!["text".into()]));
                }
                props.push(p);
            }
            replace(&mut c.properties, name, props);
        }
    }
    if let Some(input) = fields.get("birthday") {
        if c.properties
            .iter()
            .any(|p| dav_data::base_name(&p.name) == "BDAY" && p.name.contains('.'))
        {
            return Err(unsupported());
        }
        let values = if input.is_null() {
            Vec::new()
        } else {
            let text = input.as_str().ok_or_else(invalid)?;
            let normalized = birthday(text)?;
            let mut p = prop("BDAY", normalized);
            if format::value(&c.properties, "VERSION") == Some("3.0") {
                if let Some(md) = text.strip_prefix("--") {
                    p.value = Some(format!("1604-{md}"));
                    p.params = Some(vec![("X-APPLE-OMIT-YEAR".into(), vec!["1604".into()])]);
                } else {
                    p.value = Some(text.into());
                }
            }
            vec![p]
        };
        replace(&mut c.properties, "BDAY", values);
    }
    Ok(())
}
fn zone(text: &str) -> ApiResult<chrono_tz::Tz> {
    text.parse().map_err(|_| invalid())
}
fn local(text: &str) -> ApiResult<NaiveDateTime> {
    if !matches!(text.len(), 16 | 19) {
        return Err(invalid());
    }
    NaiveDateTime::parse_from_str(
        text,
        if text.len() == 16 {
            "%Y-%m-%dT%H:%M"
        } else {
            "%Y-%m-%dT%H:%M:%S"
        },
    )
    .map_err(|_| invalid())
}
fn event_summary(c: &Component, context: &str) -> ApiResult<Value> {
    let events = c
        .children
        .iter()
        .filter(|c| c.name == "VEVENT")
        .collect::<Vec<_>>();
    let event = events
        .iter()
        .find(|c| format::value(&c.properties, "RECURRENCE-ID").is_none())
        .or_else(|| events.first())
        .ok_or_else(invalid)?;
    let p = event
        .properties
        .iter()
        .find(|p| p.name == "DTSTART")
        .ok_or_else(invalid)?;
    let start = p.value.as_deref().ok_or_else(invalid)?;
    let all_day = start.len() == 8;
    let time_zone = if start.ends_with('Z') {
        "UTC"
    } else {
        format::parameter(p, "TZID").unwrap_or(context)
    };
    let end = event.properties.iter().find(|p| p.name == "DTEND");
    let display = |p: &Property| -> Option<String> {
        let raw = p.value.as_deref()?;
        if all_day {
            NaiveDate::parse_from_str(raw, "%Y%m%d")
                .ok()
                .map(|d| d.format("%Y-%m-%d").to_string())
        } else {
            NaiveDateTime::parse_from_str(raw.trim_end_matches('Z'), "%Y%m%dT%H%M%S")
                .ok()
                .map(|d| d.format("%Y-%m-%dT%H:%M:%S").to_string())
        }
    };
    let editable = events.len() == 1
        && end.is_some()
        && zone(time_zone).is_ok()
        && c.children.iter().all(|c| c.name == "VEVENT")
        && event.properties.iter().all(|p| {
            !matches!(
                p.name.as_str(),
                "EXDATE" | "RDATE" | "EXRULE" | "RECURRENCE-ID" | "ATTENDEE" | "ORGANIZER"
            )
        })
        && end.is_none_or(|p| {
            format::parameter(p, "TZID").unwrap_or(time_zone) == time_zone
                && p.value.as_ref().is_some_and(|v| {
                    v.len() == start.len() && v.ends_with('Z') == start.ends_with('Z')
                })
        });
    Ok(
        json!({"editable":editable,"event":{"title":val(&event.properties,"SUMMARY"),"description":val(&event.properties,"DESCRIPTION"),"location":val(&event.properties,"LOCATION"),"allDay":all_day,"start":display(p),"end":end.and_then(display),"timeZone":time_zone,"recurrenceRule":format::value(&event.properties,"RRULE")}}),
    )
}
fn edit_event(c: &mut Component, fields: &Value, create: bool, context: &str) -> ApiResult<()> {
    known(
        fields,
        &[
            "title",
            "description",
            "location",
            "allDay",
            "start",
            "end",
            "timeZone",
            "recurrenceRule",
        ],
    )?;
    let mut full = if create {
        json!({"allDay":false,"timeZone":context,"recurrenceRule":null,"description":"","location":""})
    } else {
        event_summary(c, context)?["event"].clone()
    };
    for (key, value) in fields.as_object().ok_or_else(invalid)? {
        full[key] = value.clone();
    }
    let event = c
        .children
        .iter_mut()
        .find(|c| c.name == "VEVENT")
        .ok_or_else(invalid)?;
    for (field, name) in [
        ("title", "SUMMARY"),
        ("description", "DESCRIPTION"),
        ("location", "LOCATION"),
    ] {
        if fields.get(field).is_some() || create {
            let text = string(&full, field)?;
            if field == "title" && text.trim().is_empty() {
                return Err(invalid());
            }
            replace(
                &mut event.properties,
                name,
                vec![prop(name, escaped(text)?)],
            );
        }
    }
    if create
        || ["allDay", "start", "end", "timeZone"]
            .iter()
            .any(|f| fields.get(*f).is_some())
    {
        let all_day = full["allDay"].as_bool().ok_or_else(invalid)?;
        let start = string(&full, "start")?;
        let end = string(&full, "end")?;
        let tz = zone(string(&full, "timeZone")?)?;
        let properties = if all_day {
            let parse = |s: &str| -> ApiResult<NaiveDate> {
                if s.len() != 10 {
                    return Err(invalid());
                }
                NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| invalid())
            };
            let (s, e) = (parse(start)?, parse(end)?);
            if e <= s {
                return Err(invalid());
            }
            [
                ("DTSTART", s.format("%Y%m%d").to_string()),
                ("DTEND", e.format("%Y%m%d").to_string()),
            ]
            .into_iter()
            .map(|(name, value)| {
                let mut p = prop(name, value);
                p.params = Some(vec![("VALUE".into(), vec!["DATE".into()])]);
                p
            })
            .collect::<Vec<_>>()
        } else {
            let (s, e) = (local(start)?, local(end)?);
            let a = tz.from_local_datetime(&s).single().ok_or_else(invalid)?;
            let b = tz.from_local_datetime(&e).single().ok_or_else(invalid)?;
            if b <= a {
                return Err(invalid());
            }
            [("DTSTART", s), ("DTEND", e)]
                .into_iter()
                .map(|(name, date)| {
                    let mut p = prop(name, date.format("%Y%m%dT%H%M%S").to_string());
                    if tz == chrono_tz::UTC {
                        p.value.as_mut().expect("value").push('Z');
                    } else {
                        p.params = Some(vec![("TZID".into(), vec![tz.to_string()])]);
                    }
                    p
                })
                .collect()
        };
        for p in properties {
            let name = p.name.clone();
            replace(&mut event.properties, &name, vec![p]);
        }
    }
    if create || fields.get("recurrenceRule").is_some() {
        let rules = if full["recurrenceRule"].is_null() {
            Vec::new()
        } else {
            let rule = string(&full, "recurrenceRule")?;
            if rule.len() > 2048 || rule.contains(['\r', '\n', ':']) {
                return Err(invalid());
            }
            vec![prop("RRULE", rule.into())]
        };
        replace(&mut event.properties, "RRULE", rules);
    }
    replace(
        &mut event.properties,
        "DTSTAMP",
        vec![prop(
            "DTSTAMP",
            Utc::now().format("%Y%m%dT%H%M%SZ").to_string(),
        )],
    );
    Ok(())
}
pub(super) fn inspect(raw: &[u8], kind: &str, context: &str) -> ApiResult<(String, Value)> {
    let uid = format::validate(raw, kind).map_err(|_| invalid())?;
    let c = dav_data::parse(raw).map_err(|_| invalid())?;
    let summary = if kind == "calendar" {
        let cal = format::calendar(raw).map_err(|_| invalid())?;
        dav_recurrence::validate(&cal, Some(context)).map_err(|_| invalid())?;
        event_summary(&c, context)?
    } else {
        contact_summary(&c)
    };
    if serde_json::to_vec(&summary).map_err(|_| invalid())?.len() > 32768 {
        return Err(invalid());
    }
    Ok((uid, summary))
}
pub(super) fn write(
    body: &Value,
    old: Option<&[u8]>,
    id: Uuid,
    kind: &str,
    context: &str,
    patch: bool,
) -> ApiResult<(Vec<u8>, String, Value)> {
    if body.as_object().is_none_or(|b| b.len() != 1) {
        return Err(invalid());
    }
    if let Some(data) = body.get("data") {
        if patch {
            return Err(invalid());
        }
        let raw = data.as_str().ok_or_else(invalid)?.as_bytes().to_vec();
        let (uid, summary) = inspect(&raw, kind, context)?;
        return Ok((raw, uid, summary));
    }
    let fields = body
        .get(if kind == "calendar" {
            "event"
        } else {
            "contact"
        })
        .ok_or_else(invalid)?;
    let mut c = if let Some(old) = old {
        if !inspect(old, kind, context)?.1["editable"]
            .as_bool()
            .unwrap_or(false)
        {
            return Err(unsupported());
        }
        dav_data::parse(old).map_err(|_| invalid())?
    } else if kind == "calendar" {
        Component {
            name: "VCALENDAR".into(),
            properties: vec![
                prop("VERSION", "2.0".into()),
                prop("PRODID", "-//Kurriermail//Engine//EN".into()),
            ],
            children: vec![Component {
                name: "VEVENT".into(),
                properties: vec![prop("UID", id.to_string())],
                children: Vec::new(),
            }],
        }
    } else {
        Component {
            name: "VCARD".into(),
            properties: vec![prop("VERSION", "4.0".into()), prop("UID", id.to_string())],
            children: Vec::new(),
        }
    };
    if kind == "calendar" {
        edit_event(&mut c, fields, old.is_none(), context)?;
    } else {
        edit_contact(&mut c, fields, old.is_none())?;
    }
    let raw = dav_data::serialize(&c);
    let (uid, summary) = inspect(&raw, kind, context)?;
    Ok((raw, uid, summary))
}
pub(super) fn occurrences(
    raw: &[u8],
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    context: &str,
) -> ApiResult<Vec<Value>> {
    let instances =
        dav_recurrence::instances(raw, start, end, Some(context)).map_err(|_| invalid())?;
    instances.into_iter().map(|i| {
        let all_day=format::value(&i.event.properties,"DTSTART").is_some_and(|v|v.len()==8);
        Ok(json!({"start":i.start.with_timezone(&Utc).to_rfc3339_opts(chrono::SecondsFormat::Secs,true),"end":i.end.with_timezone(&Utc).to_rfc3339_opts(chrono::SecondsFormat::Secs,true),"allDay":all_day,"dateStart":if all_day{Some(i.start.format("%Y-%m-%d").to_string())}else{None},"dateEnd":if all_day{Some(i.end.format("%Y-%m-%d").to_string())}else{None},"recurrenceId":i.recurrence.as_ref().and_then(|p|p.value.clone()),"title":val(&i.event.properties,"SUMMARY"),"description":val(&i.event.properties,"DESCRIPTION"),"location":val(&i.event.properties,"LOCATION")}))
    }).collect()
}
