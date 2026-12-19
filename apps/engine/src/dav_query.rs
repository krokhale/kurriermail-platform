//! Namespaced CalDAV/CardDAV query predicates shared with occurrence evaluation.
use crate::{
    dav_data::{self, Component, base_name},
    dav_format as format,
    dav_store::{reject, require},
};
use anyhow::Result;
use ical::property::Property;
use roxmltree::Node;
use unicode_normalization::UnicodeNormalization;
const C: &str = "urn:ietf:params:xml:ns:caldav";
const A: &str = "urn:ietf:params:xml:ns:carddav";
fn is(n: Node<'_, '_>, ns: &str, name: &str) -> bool {
    n.is_element() && n.tag_name().namespace() == Some(ns) && n.tag_name().name() == name
}
fn children<'a, 'input>(n: Node<'a, 'input>) -> impl Iterator<Item = Node<'a, 'input>> {
    n.children().filter(Node::is_element)
}
fn unescape(s: &str) -> String {
    let mut result = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n' | 'N') => result.push('\n'),
                Some(c) => result.push(c),
                None => result.push('\\'),
            }
        } else {
            result.push(c)
        }
    }
    result
}
pub(crate) fn unicode_casemap(s: &str) -> impl Iterator<Item = char> + '_ {
    s.chars()
        .flat_map(|c| {
            let mapped = unicode_case_mapping::to_titlecase(c);
            if mapped[0] == 0 {
                vec![c]
            } else {
                mapped
                    .into_iter()
                    .filter_map(char::from_u32)
                    .filter(|c| *c != '\0')
                    .collect()
            }
        })
        .nfkd()
}
pub(crate) fn fold(s: &str, collation: &str) -> String {
    if collation == "i;octet" {
        s.into()
    } else if collation == "i;ascii-casemap" {
        s.to_ascii_uppercase()
    } else {
        unicode_casemap(s).collect()
    }
}
fn text(n: Node<'_, '_>, values: &[String], ns: &str) -> Result<bool> {
    let collation = n.attribute("collation").unwrap_or(if ns == A {
        "i;unicode-casemap"
    } else {
        "i;ascii-casemap"
    });
    let needle = fold(n.text().unwrap_or(""), collation);
    let mode = n.attribute("match-type").unwrap_or("contains");
    let found = values.iter().any(|v| {
        let hay = fold(&unescape(v), collation);
        match mode {
            "equals" => hay == needle,
            "starts-with" => hay.starts_with(&needle),
            "ends-with" => hay.ends_with(&needle),
            _ => hay.contains(&needle),
        }
    });
    Ok(if n.attribute("negate-condition") == Some("yes") {
        !found
    } else {
        found
    })
}
fn combine(n: Node<'_, '_>, values: Vec<bool>, ns: &str) -> bool {
    if n.attribute("test")
        .unwrap_or(if ns == A { "anyof" } else { "allof" })
        == "anyof"
    {
        values.into_iter().any(|v| v)
    } else {
        values.into_iter().all(|v| v)
    }
}
pub fn validate(root: Node<'_, '_>, kind: &str) -> Result<()> {
    let ns = if kind == "calendar" { C } else { A };
    let Some(filter) = children(root).find(|n| is(*n, ns, "filter")) else {
        return Ok(());
    };
    for n in filter.descendants().filter(Node::is_element) {
        require(
            n.tag_name().namespace() == Some(ns),
            403,
            "supported-filter",
        )?;
        require(
            n.attribute("test")
                .is_none_or(|s| matches!(s, "anyof" | "allof")),
            400,
            "valid-filter",
        )?;
        let name = n.tag_name().name();
        require(
            [
                "filter",
                "prop-filter",
                "param-filter",
                "text-match",
                "is-not-defined",
            ]
            .contains(&name)
                || (ns == C && matches!(name, "comp-filter" | "time-range")),
            403,
            "supported-filter",
        )?;
        match name {
            "filter" => {
                require(
                    children(n).all(|c| {
                        is(
                            c,
                            ns,
                            if ns == C {
                                "comp-filter"
                            } else {
                                "prop-filter"
                            },
                        )
                    }),
                    400,
                    "valid-filter",
                )?;
            }
            "comp-filter" => {
                require(
                    n.attribute("name").is_some()
                        && children(n).all(|c| {
                            ["comp-filter", "prop-filter", "time-range", "is-not-defined"]
                                .contains(&c.tag_name().name())
                        }),
                    400,
                    "valid-filter",
                )?;
            }
            "prop-filter" => {
                require(
                    n.attribute("name").is_some()
                        && children(n).all(|c| {
                            ["param-filter", "text-match", "is-not-defined", "time-range"]
                                .contains(&c.tag_name().name())
                        }),
                    400,
                    "valid-filter",
                )?;
            }
            "param-filter" => {
                require(
                    n.attribute("name").is_some()
                        && children(n).all(|c| {
                            ["text-match", "is-not-defined"].contains(&c.tag_name().name())
                        }),
                    400,
                    "valid-filter",
                )?;
            }
            "text-match" => {
                require(
                    n.attribute("collation").is_none_or(|s| {
                        ["i;unicode-casemap", "i;ascii-casemap", "i;octet"].contains(&s)
                    }),
                    403,
                    "supported-collation",
                )?;
                require(
                    matches!(n.attribute("negate-condition"), None | Some("yes" | "no"))
                        && n.attribute("match-type").is_none_or(|s| {
                            ["contains", "equals", "starts-with", "ends-with"].contains(&s)
                        }),
                    400,
                    "valid-filter",
                )?;
            }
            "time-range" => {
                require(
                    n.attribute("start").is_some() || n.attribute("end").is_some(),
                    400,
                    "valid-filter",
                )?;
                dav_data::range(n)?;
            }
            _ => {}
        }
        if children(n).any(|n| is(n, ns, "is-not-defined")) {
            require(children(n).count() == 1, 400, "valid-filter")?;
        }
    }
    Ok(())
}
fn parameter_filter(n: Node<'_, '_>, p: &Property, ns: &str) -> Result<bool> {
    let name = n.attribute("name").unwrap_or("");
    let values: Vec<String> = p
        .params
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case(name))
        .flat_map(|(_, v)| v.clone())
        .collect();
    if children(n).any(|c| is(c, ns, "is-not-defined")) {
        return Ok(values.is_empty());
    }
    if values.is_empty() {
        return Ok(false);
    }
    for t in children(n) {
        if !text(t, &values, ns)? {
            return Ok(false);
        }
    }
    Ok(true)
}
#[derive(Clone, Copy)]
struct Context<'a> {
    raw: &'a [u8],
    timezone: Option<&'a str>,
}
fn property_filter(
    n: Node<'_, '_>,
    properties: &[Property],
    ns: &str,
    context: Option<Context<'_>>,
) -> Result<bool> {
    let name = n.attribute("name").unwrap_or("");
    let found: Vec<_> = properties
        .iter()
        .filter(|p| base_name(&p.name).eq_ignore_ascii_case(name))
        .collect();
    if children(n).any(|c| is(c, ns, "is-not-defined")) {
        return Ok(found.is_empty());
    }
    for p in found {
        let mut checks = vec![];
        for t in children(n) {
            checks.push(match t.tag_name().name() {
                "text-match" => text(t, &[p.value.clone().unwrap_or_default()], ns)?,
                "param-filter" => parameter_filter(t, p, ns)?,
                "time-range" => {
                    let (from, to) = dav_data::range(t)?;
                    let d = if let Some(c) = context {
                        crate::dav_recurrence::property_utc_in(c.raw, p, c.timezone)?
                    } else {
                        format::property_utc(p, None)?
                    };
                    d >= from && d < to
                }
                _ => return Err(reject(403, "supported-filter")),
            });
        }
        if checks.is_empty() || combine(n, checks, ns) {
            return Ok(true);
        }
    }
    Ok(false)
}
pub fn card(root: Node<'_, '_>, raw: &[u8]) -> Result<bool> {
    let Some(filter) = children(root).find(|n| is(*n, A, "filter")) else {
        return Ok(true);
    };
    if children(filter).next().is_none() {
        return Ok(true);
    }
    let props = format::card_properties(raw)?;
    let values: Result<Vec<_>> = children(filter)
        .map(|n| property_filter(n, &props, A, None))
        .collect();
    let values = values?;
    Ok(values.is_empty() || combine(filter, values, A))
}
fn component_filter(n: Node<'_, '_>, c: &Component, context: Option<Context<'_>>) -> Result<bool> {
    for test in children(n) {
        match test.tag_name().name() {
            "prop-filter" => {
                if !property_filter(test, &c.properties, C, context)? {
                    return Ok(false);
                }
            }
            "comp-filter" => {
                let matching: Vec<_> = c
                    .children
                    .iter()
                    .filter(|c| {
                        test.attribute("name")
                            .is_some_and(|s| s.eq_ignore_ascii_case(&c.name))
                    })
                    .collect();
                if children(test).any(|n| is(n, C, "is-not-defined")) {
                    if !matching.is_empty() {
                        return Ok(false);
                    }
                } else {
                    let mut any = false;
                    for child in matching {
                        if component_filter(test, child, context)? {
                            any = true;
                            break;
                        }
                    }
                    if !any {
                        return Ok(false);
                    }
                }
            }
            "is-not-defined" => return Ok(false),
            "time-range" => {}
            _ => return Err(reject(403, "supported-filter")),
        }
    }
    Ok(true)
}
pub fn calendar(root: Node<'_, '_>, raw: &[u8], floating: Option<&str>) -> Result<bool> {
    let Some(filter) = children(root).find(|n| is(*n, C, "filter")) else {
        return Ok(true);
    };
    if children(filter).next().is_none() {
        return Ok(true);
    }
    let mut tree = dav_data::parse(raw)?;
    let range_nodes: Vec<_> = filter
        .descendants()
        .filter(|n| is(*n, C, "time-range") && n.parent().is_some_and(|p| is(p, C, "comp-filter")))
        .collect();
    require(
        range_nodes.iter().all(|n| {
            n.parent()
                .and_then(|p| p.attribute("name"))
                .is_some_and(|s| s.eq_ignore_ascii_case("VEVENT"))
        }),
        403,
        "supported-filter",
    )?;
    if let Some(range) = range_nodes.first() {
        require(range_nodes.len() == 1, 403, "supported-filter")?;
        let (from, to) = dav_data::range(*range)?;
        let instances = format::instances(raw, from, to, floating)?;
        tree.children.retain(|c| c.name != "VEVENT");
        for i in instances {
            let mut properties = i.event.properties;
            for p in &mut properties {
                if p.name == "DTSTART" || p.name == "DTEND" {
                    let time = if p.name == "DTSTART" { i.start } else { i.end };
                    if p.value.as_deref().is_some_and(|v| v.len() == 8) {
                        p.value = Some(time.format("%Y%m%d").to_string());
                    } else {
                        p.value = Some(
                            time.with_timezone(&chrono::Utc)
                                .format("%Y%m%dT%H%M%SZ")
                                .to_string(),
                        );
                        p.params = None;
                    }
                }
            }
            tree.children.push(Component {
                name: "VEVENT".into(),
                properties,
                children: i
                    .event
                    .alarms
                    .into_iter()
                    .map(|a| Component {
                        name: "VALARM".into(),
                        properties: a.properties,
                        children: vec![],
                    })
                    .collect(),
            });
        }
    }
    for n in children(filter) {
        if n.attribute("name")
            .is_none_or(|s| !s.eq_ignore_ascii_case("VCALENDAR"))
        {
            return Err(reject(400, "valid-filter"));
        }
        if !component_filter(
            n,
            &tree,
            Some(Context {
                raw,
                timezone: floating,
            }),
        )? {
            return Ok(false);
        }
    }
    Ok(true)
}
