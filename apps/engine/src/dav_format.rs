use crate::dav_store::{reject, require};
use anyhow::{Context, Result};
use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone, Utc};
use ical::{IcalParser, VcardParser, property::Property};
use std::io::Cursor;
pub const MAX_RESOURCE: usize = 8 * 1024 * 1024;
// Normalize case-insensitive property/component names only for parsing. Stored bytes remain unchanged.
// Validate matching, unfolded component boundaries before the recursive parser.
pub(crate) fn parser_input(raw: &[u8]) -> Result<Vec<u8>> {
    require(
        !raw.is_empty() && raw.len() <= MAX_RESOURCE,
        413,
        "resource-too-large",
    )?;
    let text = std::str::from_utf8(raw).map_err(|_| reject(403, "valid-data"))?;
    require(
        text.chars().all(|c| {
            matches!(c, '\r' | '\n' | '\t') || (c >= ' ' && c != '\u{fffe}' && c != '\u{ffff}')
        }) && text.lines().count() <= 32768,
        403,
        "valid-data",
    )?;
    let mut stack = Vec::new();
    let mut components = 0;
    let mut output = String::with_capacity(raw.len());
    for line in ical::LineReader::new(Cursor::new(raw)) {
        let line = line.as_str();
        let (header, value) = line.split_once(':').unwrap_or((line, ""));
        let name = header.split(';').next().unwrap_or("");
        if name.eq_ignore_ascii_case("BEGIN") || name.eq_ignore_ascii_case("END") {
            require(
                !header.contains(';') && !value.is_empty(),
                403,
                "valid-data",
            )?;
            let value = value.to_ascii_uppercase();
            if name.eq_ignore_ascii_case("BEGIN") {
                stack.push(value.clone());
                components += 1;
                require(stack.len() <= 16 && components <= 1024, 403, "valid-data")?;
            } else {
                require(
                    stack.pop().as_deref() == Some(value.as_str()),
                    403,
                    "valid-data",
                )?;
            }
            output.push_str(&name.to_ascii_uppercase());
            output.push(':');
            output.push_str(&value);
        } else {
            require(
                !stack.is_empty() || line.trim().is_empty(),
                403,
                "valid-data",
            )?;
            output.push_str(&name.to_ascii_uppercase());
            if name.eq_ignore_ascii_case("RRULE") || name.eq_ignore_ascii_case("EXRULE") {
                output.push_str(&line[name.len()..].to_ascii_uppercase());
            } else {
                output.push_str(&line[name.len()..]);
            }
        }
        output.push_str("\r\n");
    }
    require(stack.is_empty(), 403, "valid-data")?;
    Ok(output.into_bytes())
}
pub fn calendar(raw: &[u8]) -> Result<ical::parser::ical::component::IcalCalendar> {
    let mut parser = IcalParser::new(Cursor::new(parser_input(raw)?));
    let c = parser.next().context("missing calendar")??;
    require(parser.next().is_none(), 403, "valid-calendar-data")?;
    Ok(c)
}
pub fn value<'a>(props: &'a [Property], name: &str) -> Option<&'a str> {
    props
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
        .and_then(|p| p.value.as_deref())
}
pub fn validate(raw: &[u8], kind: &str) -> Result<String> {
    let input = parser_input(raw)?;
    let uid = if kind == "calendar" {
        let c = calendar(raw).map_err(|_| reject(403, "valid-calendar-data"))?;
        require(
            value(&c.properties, "VERSION") == Some("2.0")
                && value(&c.properties, "METHOD").is_none()
                && !c.events.is_empty()
                && c.todos.is_empty()
                && c.journals.is_empty()
                && c.free_busys.is_empty(),
            403,
            "supported-calendar-component",
        )?;
        let uid = value(&c.events[0].properties, "UID")
            .context("missing UID")?
            .to_owned();
        let mut master = 0;
        for event in &c.events {
            require(
                value(&event.properties, "UID") == Some(uid.as_str())
                    && value(&event.properties, "DTSTART").is_some()
                    && value(&event.properties, "DTSTAMP").is_some(),
                403,
                "valid-calendar-object-resource",
            )?;
            for property in &event.properties {
                if ["DTSTART", "DTEND", "DTSTAMP", "RECURRENCE-ID"]
                    .contains(&property.name.as_str())
                {
                    let v = property.value.as_deref().unwrap_or("");
                    let valid = if v.len() == 8 {
                        property.name != "DTSTAMP" && NaiveDate::parse_from_str(v, "%Y%m%d").is_ok()
                    } else {
                        (v.len() == 15 || (v.len() == 16 && v.ends_with('Z')))
                            && NaiveDateTime::parse_from_str(
                                v.trim_end_matches('Z'),
                                "%Y%m%dT%H%M%S",
                            )
                            .is_ok()
                            && (property.name != "DTSTAMP" || v.ends_with('Z'))
                    };
                    require(valid, 403, "valid-calendar-data")?;
                }
                if property.name == "RRULE" {
                    crate::dav_recurrence::validate_rule_syntax(
                        property.value.as_deref().unwrap_or(""),
                        value(&event.properties, "DTSTART").unwrap_or(""),
                    )
                    .map_err(|_| reject(403, "valid-calendar-data"))?;
                }
            }
            if value(&event.properties, "RECURRENCE-ID").is_none() {
                master += 1;
            }
        }
        require(master <= 1, 403, "valid-calendar-object-resource")?;
        uid
    } else {
        let mut parser = VcardParser::new(Cursor::new(input));
        let c = parser.next().context("missing vcard")??;
        require(parser.next().is_none(), 403, "valid-address-data")?;
        require(
            matches!(value(&c.properties, "VERSION"), Some("3.0" | "4.0"))
                && value(&c.properties, "FN").is_some(),
            403,
            "supported-address-data",
        )?;
        value(&c.properties, "UID")
            .context("missing UID")?
            .to_owned()
    };
    require(
        !uid.is_empty() && uid.len() <= 1024 && !uid.chars().any(char::is_control),
        403,
        "valid-data",
    )?;
    Ok(uid)
}
pub(crate) fn parameter<'a>(p: &'a Property, name: &str) -> Option<&'a str> {
    p.params
        .as_ref()?
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))?
        .1
        .first()
        .map(String::as_str)
}
pub use crate::dav_recurrence::{Instance, instances};
pub fn property_utc(p: &Property, context: Option<&str>) -> Result<DateTime<Utc>> {
    crate::dav_recurrence::property_utc(p, context)
}
pub fn utc(value: &str) -> Result<DateTime<Utc>> {
    Ok(Utc.from_utc_datetime(&NaiveDateTime::parse_from_str(value, "%Y%m%dT%H%M%SZ")?))
}
pub fn in_range(
    raw: &[u8],
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    context: Option<&str>,
) -> Result<bool> {
    Ok(!instances(raw, from, to, context)?.is_empty())
}
pub fn card_properties(raw: &[u8]) -> Result<Vec<Property>> {
    Ok(VcardParser::new(Cursor::new(parser_input(raw)?))
        .next()
        .context("missing card")??
        .properties)
}
#[cfg(test)]
mod compatibility_tests {
    use super::*;
    fn cal(event: &str) -> Vec<u8> {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Engine QA//EN\r\n{event}END:VCALENDAR\r\n"
        )
        .into_bytes()
    }
    fn event(extra: &str) -> String {
        format!(
            "BEGIN:VEVENT\r\nUID:recurrence-qa\r\nDTSTAMP:20261218T000000Z\r\nDTSTART:20261218T090000Z\r\nDTEND:20261218T100000Z\r\n{extra}END:VEVENT\r\n"
        )
    }
    #[test]
    fn future_range_and_single_override_are_resolved_independently() {
        let raw = cal(&(event("RRULE:FREQ=DAILY;COUNT=6\r\nSUMMARY:Original\r\n")
            + &event("RECURRENCE-ID;RANGE=THISANDFUTURE:20261220T090000Z\r\nSUMMARY:Future\r\n")
                .replace("DTSTART:20261218T090000Z", "DTSTART:20261220T110000Z")
                .replace("DTEND:20261218T100000Z", "DTEND:20261220T123000Z")
            + &event("RECURRENCE-ID:20261221T090000Z\r\nSUMMARY:Detached\r\n")
                .replace("DTSTART:20261218T090000Z", "DTSTART:20261224T150000Z")
                .replace("DTEND:20261218T100000Z", "DTEND:20261224T160000Z")));
        let rows = instances(
            &raw,
            utc("20261218T000000Z").unwrap(),
            utc("20261225T000000Z").unwrap(),
            None,
        )
        .unwrap();
        assert_eq!(rows.len(), 6);
        assert_eq!(
            rows.iter()
                .map(|i| i.start.format("%dT%H%M").to_string())
                .collect::<Vec<_>>(),
            [
                "18T0900", "19T0900", "20T1100", "22T1100", "23T1100", "24T1500"
            ]
        );
        assert_eq!((rows[3].end - rows[3].start).num_minutes(), 90);
        assert_eq!(value(&rows[3].event.properties, "SUMMARY"), Some("Future"));
        assert_eq!(
            value(&rows[5].event.properties, "SUMMARY"),
            Some("Detached")
        );
    }
    #[test]
    fn rdate_period_and_excluded_start() {
        let raw = cal(&event(
            "EXDATE:20261218T090000Z\r\nRDATE;VALUE=PERIOD:20261220T120000Z/20261220T180000Z,20261222T120000Z/PT3H\r\n",
        ));
        let rows = instances(
            &raw,
            utc("20261218T000000Z").unwrap(),
            utc("20261223T000000Z").unwrap(),
            None,
        )
        .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].end - rows[0].start).num_hours(), 6);
        assert_eq!((rows[1].end - rows[1].start).num_hours(), 3);
    }
    #[test]
    fn dst_invalid_times_do_not_consume_count() {
        let raw = cal(&event("RRULE:FREQ=DAILY;COUNT=3\r\n")
            .replace(
                "DTSTART:20261218T090000Z",
                "DTSTART;TZID=America/New_York:20260307T023000",
            )
            .replace(
                "DTEND:20261218T100000Z",
                "DTEND;TZID=America/New_York:20260307T033000",
            ));
        let rows = instances(
            &raw,
            utc("20260307T000000Z").unwrap(),
            utc("20260311T000000Z").unwrap(),
            None,
        )
        .unwrap();
        assert_eq!(
            rows.iter()
                .map(|i| i.start.with_timezone(&Utc).format("%dT%H%M").to_string())
                .collect::<Vec<_>>(),
            ["07T0730", "09T0630", "10T0630"]
        );
    }
    #[test]
    fn ambiguous_fall_time_uses_first_occurrence() {
        let raw = cal(&event("RRULE:FREQ=DAILY;COUNT=2\r\n")
            .replace(
                "DTSTART:20261218T090000Z",
                "DTSTART;TZID=America/New_York:20261101T013000",
            )
            .replace(
                "DTEND:20261218T100000Z",
                "DTEND;TZID=America/New_York:20261101T023000",
            ));
        let rows = instances(
            &raw,
            utc("20261101T000000Z").unwrap(),
            utc("20261103T000000Z").unwrap(),
            None,
        )
        .unwrap();
        assert_eq!(
            rows.iter()
                .map(|i| i.start.with_timezone(&Utc).format("%dT%H%M").to_string())
                .collect::<Vec<_>>(),
            ["01T0530", "02T0630"]
        );
    }
    #[test]
    fn all_day_until_and_long_running_series() {
        let raw = cal(&event("RRULE:FREQ=DAILY;UNTIL=20260309\r\n")
            .replace("DTSTART:20261218T090000Z", "DTSTART;VALUE=DATE:20260307")
            .replace("DTEND:20261218T100000Z", "DTEND;VALUE=DATE:20260308"));
        let rows = instances(
            &raw,
            utc("20260307T000000Z").unwrap(),
            utc("20260311T000000Z").unwrap(),
            Some("America/New_York"),
        )
        .unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!((rows[1].end - rows[1].start).num_hours(), 23);
        let raw = cal(&event("RRULE:FREQ=DAILY\r\n")
            .replace("20261218T090000Z", "20000101T090000Z")
            .replace("20261218T100000Z", "20000101T100000Z"));
        assert_eq!(
            instances(
                &raw,
                utc("20500101T000000Z").unwrap(),
                utc("20500102T000000Z").unwrap(),
                None
            )
            .unwrap()
            .len(),
            1
        );
    }
}
