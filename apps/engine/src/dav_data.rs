//! Read-only calendar/vCard projections and negotiated representations.
use crate::{
    dav_format as format,
    dav_store::{reject, require},
};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use ical::{PropertyParser, property::Property};
use roxmltree::Node;
use std::io::Cursor;
const C: &str = "urn:ietf:params:xml:ns:caldav";
const A: &str = "urn:ietf:params:xml:ns:carddav";
#[derive(Clone, Debug)]
pub struct Component {
    pub name: String,
    pub properties: Vec<Property>,
    pub children: Vec<Component>,
}
pub fn parse(raw: &[u8]) -> Result<Component> {
    let mut stack: Vec<Component> = Vec::new();
    let mut root = None;
    for p in PropertyParser::from_reader(Cursor::new(format::parser_input(raw)?)) {
        let p = p?;
        if p.name == "BEGIN" {
            stack.push(Component {
                name: p.value.context("missing component")?,
                properties: vec![],
                children: vec![],
            });
        } else if p.name == "END" {
            let c = stack.pop().context("unmatched component")?;
            if let Some(parent) = stack.last_mut() {
                parent.children.push(c)
            } else {
                require(root.is_none(), 403, "valid-data")?;
                root = Some(c);
            }
        } else {
            stack
                .last_mut()
                .context("property outside component")?
                .properties
                .push(p);
        }
    }
    root.context("missing component")
}
pub fn base_name(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}
pub fn property_line(p: &Property) -> String {
    let mut s = p.name.clone();
    for (k, values) in p.params.as_deref().unwrap_or(&[]) {
        s.push(';');
        s.push_str(k);
        s.push('=');
        s.push_str(
            &values
                .iter()
                .map(|v| {
                    if v.contains([':', ';', ',']) || v.starts_with(' ') || v.ends_with(' ') {
                        format!("\"{}\"", v.replace('"', "^'"))
                    } else {
                        v.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(","),
        );
    }
    s.push(':');
    s.push_str(p.value.as_deref().unwrap_or(""));
    s
}
pub fn serialize(c: &Component) -> Vec<u8> {
    fn line(out: &mut String, s: &str) {
        let mut count = 0;
        for ch in s.chars() {
            if count + ch.len_utf8() > 75 {
                out.push_str("\r\n ");
                count = 1;
            }
            out.push(ch);
            count += ch.len_utf8();
        }
        out.push_str("\r\n");
    }
    fn component(out: &mut String, c: &Component) {
        line(out, &format!("BEGIN:{}", c.name));
        for p in &c.properties {
            line(out, &property_line(p));
        }
        for child in &c.children {
            component(out, child);
        }
        line(out, &format!("END:{}", c.name));
    }
    let mut out = String::new();
    component(&mut out, c);
    out.into_bytes()
}
fn is(n: Node<'_, '_>, ns: &str, name: &str) -> bool {
    n.is_element() && n.tag_name().namespace() == Some(ns) && n.tag_name().name() == name
}
pub fn range(n: Node<'_, '_>) -> Result<(DateTime<Utc>, DateTime<Utc>)> {
    let start = n
        .attribute("start")
        .map(format::utc)
        .transpose()?
        .unwrap_or(DateTime::<Utc>::MIN_UTC);
    let end = n
        .attribute("end")
        .map(format::utc)
        .transpose()?
        .unwrap_or(DateTime::<Utc>::MAX_UTC);
    require(start < end, 400, "invalid-filter")?;
    Ok((start, end))
}
pub fn validate_request(n: Node<'_, '_>, kind: &str) -> Result<()> {
    let ns = if kind == "calendar" { C } else { A };
    require(
        n.attributes()
            .all(|a| matches!(a.name(), "content-type" | "version")),
        400,
        "valid-data-request",
    )?;
    require(
        n.attribute("content-type").is_none_or(|s| {
            s.eq_ignore_ascii_case(if kind == "calendar" {
                "text/calendar"
            } else {
                "text/vcard"
            })
        }),
        403,
        if kind == "calendar" {
            "supported-calendar-data"
        } else {
            "supported-address-data"
        },
    )?;
    require(
        n.attribute("version").is_none_or(|s| {
            if kind == "calendar" {
                s == "2.0"
            } else {
                matches!(s, "3.0" | "4.0")
            }
        }),
        403,
        if kind == "calendar" {
            "supported-calendar-data"
        } else {
            "supported-address-data"
        },
    )?;
    for child in n.descendants().filter(|c| c.is_element() && *c != n) {
        require(
            child.tag_name().namespace() == Some(ns),
            400,
            "valid-data-request",
        )?;
        match child.tag_name().name() {
            "comp" if kind == "calendar" => {
                require(child.attribute("name").is_some(), 400, "valid-data-request")?;
            }
            "prop" => {
                require(
                    child.attribute("name").is_some()
                        && matches!(child.attribute("novalue"), None | Some("yes" | "no")),
                    400,
                    "valid-data-request",
                )?;
            }
            "allprop" => {}
            "allcomp" if kind == "calendar" => {}
            "expand" | "limit-recurrence-set" if kind == "calendar" => {
                require(
                    child.parent() == Some(n)
                        && child.attribute("start").is_some()
                        && child.attribute("end").is_some(),
                    400,
                    "valid-data-request",
                )?;
                range(child).map_err(|_| reject(400, "valid-data-request"))?;
            }
            _ => {
                return Err(reject(
                    403,
                    if kind == "calendar" {
                        "supported-calendar-data"
                    } else {
                        "supported-address-data"
                    },
                ));
            }
        }
    }
    require(
        n.children().filter(|c| is(*c, C, "comp")).count() <= 1
            && n.children()
                .filter(|c| is(*c, C, "expand") || is(*c, C, "limit-recurrence-set"))
                .count()
                <= 1,
        400,
        "valid-data-request",
    )?;
    for node in std::iter::once(n).chain(n.descendants().filter(|c| is(*c, C, "comp"))) {
        require(
            !(node.children().any(|c| is(c, ns, "allprop"))
                && node.children().any(|c| is(c, ns, "prop"))),
            400,
            "valid-data-request",
        )?;
        require(
            !(node.children().any(|c| is(c, C, "allcomp"))
                && node.children().any(|c| is(c, C, "comp"))),
            400,
            "valid-data-request",
        )?;
    }
    Ok(())
}
fn selected_properties(props: &[Property], request: Node<'_, '_>, ns: &str) -> Vec<Property> {
    if request.children().any(|n| is(n, ns, "allprop")) {
        return props.to_vec();
    }
    props
        .iter()
        .filter_map(|p| {
            request
                .children()
                .find(|n| {
                    is(*n, ns, "prop")
                        && n.attribute("name")
                            .is_some_and(|s| s.eq_ignore_ascii_case(base_name(&p.name)))
                })
                .map(|n| {
                    let mut p = p.clone();
                    if n.attribute("novalue") == Some("yes") {
                        p.value = None;
                    }
                    p
                })
        })
        .collect()
}
fn project(c: &Component, request: Node<'_, '_>) -> Component {
    let children = if request.children().any(|n| is(n, C, "allcomp")) {
        c.children.clone()
    } else {
        c.children
            .iter()
            .filter_map(|child| {
                request
                    .children()
                    .find(|n| {
                        is(*n, C, "comp")
                            && n.attribute("name")
                                .is_some_and(|s| s.eq_ignore_ascii_case(&child.name))
                    })
                    .map(|n| project(child, n))
            })
            .collect()
    };
    Component {
        name: c.name.clone(),
        properties: selected_properties(&c.properties, request, C),
        children,
    }
}
fn parameter_remove(p: &mut Property, name: &str) {
    if let Some(params) = &mut p.params {
        params.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
    }
}
fn parameter_add(p: &mut Property, name: &str, value: &str) {
    parameter_remove(p, name);
    p.params
        .get_or_insert_default()
        .push((name.into(), vec![value.into()]));
}
fn convert_date(p: &mut Property, to4: bool) -> Result<()> {
    let value = p.value.as_deref().unwrap_or("").to_owned();
    if format::parameter(p, "VALUE").is_some_and(|v| v.eq_ignore_ascii_case("text")) {
        require(to4, 403, "supported-address-data")?;
        return Ok(());
    }
    if to4 {
        if let Some(sentinel) = format::parameter(p, "X-APPLE-OMIT-YEAR").map(str::to_owned) {
            require(
                value.is_ascii() && value.len() == 10,
                403,
                "supported-address-data",
            )?;
            chrono::NaiveDate::parse_from_str(&value, "%Y-%m-%d")
                .map_err(|_| reject(403, "supported-address-data"))?;
            p.value = Some(if value.get(..4) == Some(sentinel.as_str()) {
                format!("--{}", value[5..].replace('-', ""))
            } else {
                value.replace('-', "")
            });
            parameter_remove(p, "X-APPLE-OMIT-YEAR");
        } else if value.len() == 10
            && value.as_bytes().get(4) == Some(&b'-')
            && value.as_bytes().get(7) == Some(&b'-')
        {
            chrono::NaiveDate::parse_from_str(&value, "%Y-%m-%d")
                .map_err(|_| reject(403, "supported-address-data"))?;
            p.value = Some(value.replace('-', ""));
        }
    } else if value.starts_with("--") && value.len() == 6 && value.is_ascii() {
        let date = format!("1604-{}-{}", &value[2..4], &value[4..]);
        chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d")
            .map_err(|_| reject(403, "supported-address-data"))?;
        p.value = Some(date);
        parameter_add(p, "X-APPLE-OMIT-YEAR", "1604");
    } else if value.len() == 8 && value.bytes().all(|b| b.is_ascii_digit()) {
        let date = chrono::NaiveDate::parse_from_str(&value, "%Y%m%d")
            .map_err(|_| reject(403, "supported-address-data"))?;
        p.value = Some(date.format("%Y-%m-%d").to_string());
    } else if format::parameter(p, "VALUE") == Some("text") {
        return Err(reject(403, "supported-address-data"));
    }
    if to4
        && format::parameter(p, "VALUE").is_some_and(|v| {
            v.eq_ignore_ascii_case("DATE") || v.eq_ignore_ascii_case("DATE-AND-OR-TIME")
        })
    {
        parameter_remove(p, "VALUE");
    }
    Ok(())
}
const ANNIVERSARY_LABEL: &str = "_$!<Anniversary>!$_";
fn property_group(p: &Property) -> Option<&str> {
    p.name.rsplit_once('.').map(|(group, _)| group)
}
fn rename_property(p: &mut Property, name: &str) {
    p.name = property_group(p).map_or_else(|| name.to_owned(), |g| format!("{g}.{name}"));
}
fn apple_anniversary_groups(c: &Component) -> std::collections::BTreeSet<String> {
    c.properties
        .iter()
        .filter(|p| base_name(&p.name) == "X-ABDATE")
        .filter_map(property_group)
        .filter(|group| {
            c.properties.iter().any(|p| {
                property_group(p) == Some(*group)
                    && base_name(&p.name) == "X-ABLABEL"
                    && p.value.as_deref() == Some(ANNIVERSARY_LABEL)
            })
        })
        .map(str::to_owned)
        .collect()
}
type AnniversaryKey = (Option<String>, Vec<(String, Vec<String>)>);
fn anniversary_key(p: &Property) -> Result<AnniversaryKey> {
    let mut p = p.clone();
    convert_date(&mut p, true)?;
    let mut params = p.params.unwrap_or_default();
    params.retain(|(k, values)| {
        !(k == "VALUE"
            && values.len() == 1
            && ["DATE", "DATE-AND-OR-TIME"]
                .iter()
                .any(|t| values[0].eq_ignore_ascii_case(t)))
    });
    params.sort();
    Ok((p.value, params))
}
fn convert_apple_anniversaries(c: &mut Component) -> Result<()> {
    let groups = apple_anniversary_groups(c);
    if !groups.is_empty() {
        let values = c
            .properties
            .iter()
            .filter(|p| {
                matches!(base_name(&p.name), "ANNIVERSARY" | "X-ANNIVERSARY")
                    || (base_name(&p.name) == "X-ABDATE"
                        && property_group(p).is_some_and(|g| groups.contains(g)))
            })
            .map(|p| anniversary_key(p).map(|key| key.0))
            .collect::<Result<std::collections::BTreeSet<_>>>()?;
        require(values.len() <= 1, 403, "supported-address-data")?;
    }
    let remove_labels: std::collections::BTreeSet<_> = groups
        .iter()
        .filter(|g| {
            c.properties
                .iter()
                .filter(|p| property_group(p) == Some(g.as_str()))
                .all(|p| {
                    matches!(
                        base_name(&p.name),
                        "X-ABDATE" | "X-ABLABEL" | "X-ANNIVERSARY" | "ANNIVERSARY"
                    )
                })
        })
        .cloned()
        .collect();
    let mut represented = c
        .properties
        .iter()
        .filter(|p| matches!(base_name(&p.name), "ANNIVERSARY" | "X-ANNIVERSARY"))
        .map(anniversary_key)
        .collect::<Result<Vec<_>>>()?;
    let mut properties = Vec::new();
    for mut p in std::mem::take(&mut c.properties) {
        let group = property_group(&p).unwrap_or("");
        if base_name(&p.name) == "X-ABLABEL"
            && remove_labels.contains(group)
            && p.value.as_deref() == Some(ANNIVERSARY_LABEL)
        {
            continue;
        }
        if base_name(&p.name) == "X-ABDATE" && groups.contains(group) {
            let key = anniversary_key(&p)?;
            if represented.contains(&key) {
                continue;
            }
            represented.push(key);
            rename_property(&mut p, "ANNIVERSARY");
        }
        properties.push(p);
    }
    c.properties = properties;
    Ok(())
}
fn apple_date_alias_candidate(p: &Property) -> bool {
    if !matches!(base_name(&p.name), "ANNIVERSARY" | "X-ANNIVERSARY")
        || format::parameter(p, "VALUE").is_some_and(|v| v.eq_ignore_ascii_case("text"))
    {
        return false;
    }
    let v = p.value.as_deref().unwrap_or("");
    v.is_ascii()
        && ((v.len() == 8 && v.bytes().all(|b| b.is_ascii_digit()))
            || (v.len() == 10 && v.as_bytes()[4] == b'-' && v.as_bytes()[7] == b'-')
            || (v.len() == 6 && v.starts_with("--")))
}
fn add_apple_anniversaries(c: &mut Component) -> Result<()> {
    let mut used: std::collections::BTreeSet<_> = c
        .properties
        .iter()
        .filter_map(property_group)
        .map(str::to_owned)
        .collect();
    let groups = apple_anniversary_groups(c);
    let mut represented = c
        .properties
        .iter()
        .filter(|p| {
            base_name(&p.name) == "X-ABDATE"
                && property_group(p).is_some_and(|g| groups.contains(g))
        })
        .map(anniversary_key)
        .collect::<Result<Vec<_>>>()?;
    let mut aliases = Vec::new();
    for p in c
        .properties
        .iter()
        .filter(|p| apple_date_alias_candidate(p))
    {
        let key = anniversary_key(p)?;
        if represented.contains(&key) {
            continue;
        }
        represented.push(key);
        let mut n = 1;
        while used.contains(&format!("ITEM{n}")) {
            n += 1;
        }
        let group = format!("ITEM{n}");
        used.insert(group.clone());
        let mut date = p.clone();
        convert_date(&mut date, false)?;
        date.name = format!("{group}.X-ABDATE");
        parameter_add(&mut date, "VALUE", "DATE");
        aliases.push(date);
        aliases.push(Property {
            name: format!("{group}.X-ABLABEL"),
            params: None,
            value: Some(ANNIVERSARY_LABEL.into()),
        });
    }
    c.properties.extend(aliases);
    Ok(())
}
fn convert_card(c: &mut Component, target: &str) -> Result<()> {
    let source = format::value(&c.properties, "VERSION").context("missing version")?;
    if source == target {
        if target == "3.0" && apple_anniversary_groups(c).is_empty() {
            add_apple_anniversaries(c)?;
        }
        return Ok(());
    }
    let to4 = target == "4.0";
    if to4 {
        convert_apple_anniversaries(c)?;
    }
    let mut projected_anniversaries = std::collections::BTreeSet::new();
    for (index, p) in c.properties.iter_mut().enumerate() {
        let name = base_name(&p.name).to_owned();
        if !to4
            && name == "ANNIVERSARY"
            && property_group(p).is_none()
            && apple_date_alias_candidate(p)
        {
            projected_anniversaries.insert(index);
        }
        if name == "VERSION" {
            p.value = Some(target.into());
            continue;
        }
        if matches!(name.as_str(), "BDAY" | "ANNIVERSARY" | "X-ANNIVERSARY") {
            convert_date(p, to4)?;
        }
        if to4 {
            if name == "X-ANNIVERSARY" {
                p.name = p.name.replace(&name, "ANNIVERSARY");
            }
            if let Some(pref) = format::parameter(p, "X-PREF").map(str::to_owned) {
                parameter_remove(p, "X-PREF");
                parameter_add(p, "PREF", &pref);
            }
            match name.as_str() {
                "X-ADDRESSBOOKSERVER-KIND" => p.name = p.name.replace(&name, "KIND"),
                "X-ADDRESSBOOKSERVER-MEMBER" => p.name = p.name.replace(&name, "MEMBER"),
                "TEL" if format::parameter(p, "VALUE").is_none() => {
                    parameter_add(p, "VALUE", "text")
                }
                "PHOTO" | "LOGO" | "SOUND" | "KEY"
                    if format::parameter(p, "ENCODING").is_some_and(|s| {
                        s.eq_ignore_ascii_case("b") || s.eq_ignore_ascii_case("BASE64")
                    }) =>
                {
                    let subtype = format::parameter(p, "TYPE")
                        .unwrap_or(if name == "PHOTO" || name == "LOGO" {
                            "jpeg"
                        } else {
                            "octet-stream"
                        })
                        .to_ascii_lowercase();
                    let media = if name == "PHOTO" || name == "LOGO" {
                        format!("image/{subtype}")
                    } else {
                        format!("application/{subtype}")
                    };
                    p.value = Some(format!(
                        "data:{media};base64,{}",
                        p.value.as_deref().unwrap_or("")
                    ));
                    parameter_remove(p, "ENCODING");
                    parameter_remove(p, "TYPE");
                    parameter_add(p, "VALUE", "uri");
                }
                _ => {}
            }
            let preferred = p.params.as_mut().is_some_and(|params| {
                let mut pref = false;
                for (k, vs) in params.iter_mut() {
                    if k == "TYPE" {
                        vs.retain(|v| {
                            if v.eq_ignore_ascii_case("PREF") {
                                pref = true;
                                false
                            } else {
                                true
                            }
                        })
                    }
                }
                params.retain(|(_, v)| !v.is_empty());
                pref
            });
            if preferred {
                parameter_add(p, "PREF", "1");
            }
        } else {
            match name.as_str() {
                "KIND" => p.name = p.name.replace(&name, "X-ADDRESSBOOKSERVER-KIND"),
                "MEMBER" => p.name = p.name.replace(&name, "X-ADDRESSBOOKSERVER-MEMBER"),
                "PHOTO" | "LOGO" | "SOUND" | "KEY" => {
                    let v = p.value.as_deref().unwrap_or("");
                    if let Some((header, data)) =
                        v.strip_prefix("data:").and_then(|v| v.split_once(","))
                    {
                        require(header.ends_with(";base64"), 403, "supported-address-data")?;
                        let subtype = header
                            .trim_end_matches(";base64")
                            .split('/')
                            .next_back()
                            .unwrap_or("octet-stream")
                            .to_ascii_uppercase();
                        p.value = Some(data.into());
                        parameter_remove(p, "VALUE");
                        parameter_add(p, "ENCODING", "b");
                        parameter_add(p, "TYPE", &subtype);
                    } else {
                        parameter_add(p, "VALUE", "uri");
                    }
                }
                "TEL" => {
                    if let Some(number) = p.value.as_deref().and_then(|v| v.strip_prefix("tel:")) {
                        p.value = Some(
                            percent_encoding::percent_decode_str(number)
                                .decode_utf8()
                                .map_err(|_| reject(403, "supported-address-data"))?
                                .into_owned(),
                        );
                    }
                    parameter_remove(p, "VALUE");
                }
                "ANNIVERSARY" => p.name = p.name.replace(&name, "X-ANNIVERSARY"),
                _ => {}
            }
            if let Some(pref) = format::parameter(p, "PREF").map(str::to_owned) {
                parameter_remove(p, "PREF");
                if pref == "1" {
                    p.params
                        .get_or_insert_default()
                        .push(("TYPE".into(), vec!["PREF".into()]));
                } else {
                    parameter_add(p, "X-PREF", &pref);
                }
            }
        }
    }
    if !to4 {
        add_apple_anniversaries(c)?;
        // A single editable projection avoids hidden fallback dates going stale.
        let mut index = 0;
        c.properties.retain(|_| {
            let keep = !projected_anniversaries.contains(&index);
            index += 1;
            keep
        });
    }
    Ok(())
}
pub fn render(
    raw: &[u8],
    kind: &str,
    request: Node<'_, '_>,
    floating: Option<&str>,
) -> Result<Vec<u8>> {
    validate_request(request, kind)?;
    let target = request
        .attribute("version")
        .unwrap_or(if kind == "calendar" { "2.0" } else { "3.0" });
    let mut c = parse(raw)?;
    let conversion =
        kind == "addressbook" && format::value(&c.properties, "VERSION") != Some(target);
    let enrich_dates = kind == "addressbook"
        && target == "3.0"
        && c.properties.iter().any(apple_date_alias_candidate);
    if !conversion && !enrich_dates && !request.children().any(|n| n.is_element()) {
        return Ok(raw.to_vec());
    }
    if kind == "addressbook" {
        convert_card(&mut c, target)?;
        if request.children().any(|n| n.is_element()) {
            c.properties = selected_properties(&c.properties, request, A);
        }
    } else {
        if let Some(limit) = request
            .children()
            .find(|n| is(*n, C, "limit-recurrence-set"))
        {
            let (from, to) = range(limit)?;
            let ids = crate::dav_recurrence::limited_ids(raw, from, to, floating)?;
            let mut kept = Vec::new();
            for child in c.children {
                if let Some(rid) = child.properties.iter().find(|p| p.name == "RECURRENCE-ID") {
                    let id =
                        crate::dav_recurrence::property_utc_in(raw, rid, floating)?.timestamp();
                    if !ids.contains(&id) {
                        continue;
                    }
                }
                kept.push(child);
            }
            c.children = kept;
        }
        if let Some(expand) = request.children().find(|n| is(*n, C, "expand")) {
            let (from, to) = range(expand)?;
            let instances = format::instances(raw, from, to, floating)?;
            c.children = instances
                .into_iter()
                .map(|i| -> Result<Component> {
                    let all_day =
                        format::value(&i.event.properties, "DTSTART").is_some_and(|v| v.len() == 8);
                    let mut properties = i.event.properties;
                    properties.retain(|p| {
                        !matches!(
                            p.name.as_str(),
                            "RRULE"
                                | "EXDATE"
                                | "RDATE"
                                | "EXRULE"
                                | "RECURRENCE-ID"
                                | "DTSTART"
                                | "DTEND"
                                | "DURATION"
                        )
                    });
                    let make = |name: &str, time: DateTime<chrono::FixedOffset>| Property {
                        name: name.into(),
                        params: if all_day {
                            Some(vec![("VALUE".into(), vec!["DATE".into()])])
                        } else {
                            None
                        },
                        value: Some(if all_day {
                            time.format("%Y%m%d").to_string()
                        } else {
                            time.with_timezone(&Utc)
                                .format("%Y%m%dT%H%M%SZ")
                                .to_string()
                        }),
                    };
                    properties.push(make("DTSTART", i.start));
                    properties.push(make("DTEND", i.end));
                    if let Some(mut rid) = i.recurrence {
                        if !all_day {
                            rid = make(
                                "RECURRENCE-ID",
                                format::property_utc(&rid, None)?.fixed_offset(),
                            );
                        }
                        properties.push(rid);
                    }
                    let children = i
                        .event
                        .alarms
                        .into_iter()
                        .map(|a| Component {
                            name: "VALARM".into(),
                            properties: a.properties,
                            children: vec![],
                        })
                        .collect();
                    Ok(Component {
                        name: "VEVENT".into(),
                        properties,
                        children,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
        }
        if let Some(comp) = request.children().find(|n| is(*n, C, "comp")) {
            require(
                comp.attribute("name")
                    .is_some_and(|s| s.eq_ignore_ascii_case("VCALENDAR")),
                400,
                "valid-data-request",
            )?;
            c = project(&c, comp);
        }
    }
    Ok(serialize(&c))
}
