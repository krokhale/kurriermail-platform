//! Bounded wall-clock recurrence generation with explicit timezone resolution.
//! rrule handles recurrence grammar/calendar arithmetic; the engine resolves each
//! candidate before counting it, so DST gaps never consume COUNT (RFC 5545).
use crate::{
    dav_format as f,
    dav_store::{reject, require},
};
use anyhow::{Context, Result};
use chrono::{
    DateTime, Datelike, Days, Duration, FixedOffset, NaiveDate, NaiveDateTime, Offset, TimeZone,
    Utc,
};
use ical::{
    parser::ical::component::{IcalCalendar, IcalEvent, IcalTimeZone},
    property::Property,
};
use rrule::{RRule, RRuleSet, Tz, Unvalidated};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};
type Time = DateTime<FixedOffset>;
const WORK: usize = 500_000;
#[derive(Clone)]
struct Observance {
    start: NaiveDateTime,
    from: i32,
    to: i32,
    rules: Vec<String>,
    dates: Vec<NaiveDateTime>,
}
#[derive(Clone)]
struct Definition {
    observances: Vec<Observance>,
    cache: RefCell<BTreeMap<i32, Vec<(i64, i32)>>>,
}
#[derive(Clone)]
enum Zone {
    Iana(chrono_tz::Tz),
    Custom(Rc<Definition>),
}
fn naive(s: &str) -> Result<NaiveDateTime> {
    Ok(if s.len() == 8 {
        NaiveDate::parse_from_str(s, "%Y%m%d")?
            .and_hms_opt(0, 0, 0)
            .unwrap()
    } else {
        NaiveDateTime::parse_from_str(s.trim_end_matches('Z'), "%Y%m%dT%H%M%S")?
    })
}
fn offset(s: &str) -> Result<i32> {
    require(
        s.is_ascii()
            && matches!(s.len(), 5 | 7)
            && matches!(s.as_bytes()[0], b'+' | b'-')
            && s.as_bytes()[1..].iter().all(u8::is_ascii_digit),
        403,
        "valid-calendar-data",
    )?;
    let h = s[1..3].parse::<i32>()?;
    let m = s[3..5].parse::<i32>()?;
    let sec = if s.len() == 7 {
        s[5..7].parse::<i32>()?
    } else {
        0
    };
    require(h < 24 && m < 60 && sec < 60, 403, "valid-calendar-data")?;
    Ok((h * 3600 + m * 60 + sec) * if s.starts_with('-') { -1 } else { 1 })
}
impl Definition {
    fn new(raw: &IcalTimeZone) -> Result<Self> {
        let mut observances = Vec::new();
        for o in &raw.transitions {
            let start =
                naive(f::value(&o.properties, "DTSTART").context("missing observance start")?)?;
            let from = offset(f::value(&o.properties, "TZOFFSETFROM").context("missing offset")?)?;
            let to = offset(f::value(&o.properties, "TZOFFSETTO").context("missing offset")?)?;
            let rules: Vec<String> = o
                .properties
                .iter()
                .filter(|p| p.name == "RRULE")
                .map(|p| p.value.clone().unwrap_or_default())
                .collect();
            for rule in &rules {
                require(
                    rule.split(';').any(|p| p == "FREQ=YEARLY"),
                    403,
                    "valid-calendar-data",
                )?;
                let parsed: RRule<Unvalidated> = rule.parse()?;
                parsed.validate(Tz::UTC.from_utc_datetime(&start))?;
            }
            let mut dates = Vec::new();
            for p in o.properties.iter().filter(|p| p.name == "RDATE") {
                for d in p.value.as_deref().unwrap_or("").split(',') {
                    dates.push(naive(d)?);
                }
            }
            observances.push(Observance {
                start,
                from,
                to,
                rules,
                dates,
            });
        }
        require(!observances.is_empty(), 403, "valid-calendar-data")?;
        observances.sort_by_key(|o| o.start);
        Ok(Self {
            observances,
            cache: RefCell::new(BTreeMap::new()),
        })
    }
    fn transitions(&self, year: i32) -> Result<Vec<(i64, i32)>> {
        if let Some(v) = self.cache.borrow().get(&year) {
            return Ok(v.clone());
        }
        let end = NaiveDate::from_ymd_opt((year + 2).min(9999), 12, 31)
            .context("timezone year outside range")?
            .and_hms_opt(23, 59, 59)
            .unwrap();
        let mut values = Vec::new();
        for o in &self.observances {
            let mut dates = o.dates.clone();
            dates.push(o.start);
            for raw in &o.rules {
                require(
                    raw.split(';').any(|p| p == "FREQ=YEARLY"),
                    403,
                    "supported-filter",
                )?;
                let spec: Result<Vec<_>> = raw
                    .split(';')
                    .map(|p| {
                        if let Some(v) = p.strip_prefix("UNTIL=").filter(|v| v.ends_with('Z')) {
                            let wall = naive(v)?
                                .checked_add_signed(Duration::seconds(i64::from(o.from)))
                                .context("timezone until overflow")?;
                            Ok(format!("UNTIL={}Z", wall.format("%Y%m%dT%H%M%S")))
                        } else {
                            Ok(p.to_owned())
                        }
                    })
                    .collect();
                let start = Tz::UTC.from_utc_datetime(&o.start);
                let rule: RRule<Unvalidated> = spec?.join(";").parse()?;
                let generated = RRuleSet::new(start)
                    .rrule(rule.validate(start)?)
                    .before(Tz::UTC.from_utc_datetime(&end))
                    .all(20001);
                require(!generated.limited, 507, "number-of-matches-within-limits")?;
                dates.extend(generated.dates.into_iter().map(|d| d.naive_utc()));
            }
            for date in dates {
                if date <= end {
                    let utc = date
                        .and_utc()
                        .timestamp()
                        .checked_sub(i64::from(o.from))
                        .context("timezone overflow")?;
                    values.push((utc, o.to));
                }
            }
        }
        values.sort_unstable();
        values.dedup();
        require(
            values.len() <= 40000,
            507,
            "number-of-matches-within-limits",
        )?;
        self.cache.borrow_mut().insert(year, values.clone());
        Ok(values)
    }
    fn at_utc(&self, utc: i64, year: i32) -> Result<i32> {
        Ok(self
            .transitions(year)?
            .iter()
            .rev()
            .find(|(at, _)| *at <= utc)
            .map(|(_, offset)| *offset)
            .unwrap_or(self.observances[0].from))
    }
}
impl Zone {
    fn local(&self, wall: NaiveDateTime) -> Result<Option<Time>> {
        match self {
            Self::Iana(tz) => Ok(tz
                .from_local_datetime(&wall)
                .earliest()
                .map(|t| t.fixed_offset())),
            Self::Custom(d) => {
                let offsets: BTreeSet<_> =
                    d.observances.iter().flat_map(|o| [o.from, o.to]).collect();
                let mut found = Vec::new();
                for seconds in offsets {
                    let utc = wall.and_utc().timestamp() - i64::from(seconds);
                    if d.at_utc(utc, wall.year())? == seconds {
                        found.push(
                            FixedOffset::east_opt(seconds)
                                .unwrap()
                                .from_local_datetime(&wall)
                                .single()
                                .unwrap(),
                        );
                    }
                }
                found.sort();
                Ok(found.first().copied())
            }
        }
    }
    fn explicit(&self, wall: NaiveDateTime) -> Result<Time> {
        if let Some(t) = self.local(wall)? {
            return Ok(t);
        }
        // An explicitly specified nonexistent time uses the offset before the gap.
        // Generated recurrence candidates use local() and are skipped instead.
        let before = wall
            .checked_sub_signed(Duration::days(2))
            .context("timezone boundary")?;
        let offset = match self {
            Self::Iana(tz) => tz.offset_from_utc_datetime(&before).fix(),
            Self::Custom(d) => {
                FixedOffset::east_opt(d.at_utc(before.and_utc().timestamp(), wall.year())?)
                    .context("invalid offset")?
            }
        };
        offset
            .from_local_datetime(&wall)
            .single()
            .context("invalid local time")
    }
}
struct Zones {
    named: BTreeMap<String, Zone>,
    default: Zone,
}
impl Zones {
    fn new(calendar: &IcalCalendar, context: Option<&str>) -> Result<Self> {
        let mut named = BTreeMap::new();
        for z in &calendar.timezones {
            let name = f::value(&z.properties, "TZID").context("missing TZID")?;
            require(!named.contains_key(name), 403, "valid-calendar-data")?;
            named.insert(name.into(), Zone::Custom(Rc::new(Definition::new(z)?)));
        }
        let mut set = Self {
            named,
            default: Zone::Iana(chrono_tz::UTC),
        };
        if let Some(context) = context {
            if context.contains("BEGIN:VCALENDAR") || context.contains("begin:vcalendar") {
                let c = f::calendar(context.as_bytes())?;
                require(c.timezones.len() == 1, 403, "valid-calendar-data")?;
                let z = &c.timezones[0];
                let name = f::value(&z.properties, "TZID").context("missing TZID")?;
                set.default = Zone::Custom(Rc::new(Definition::new(z)?));
                set.named.entry(name.into()).or_insert(set.default.clone());
            } else {
                set.default = set.named(context)?;
            }
        }
        Ok(set)
    }
    fn named(&self, name: &str) -> Result<Zone> {
        let name = name.trim_matches('"');
        if let Some(z) = self.named.get(name) {
            return Ok(z.clone());
        }
        let normalized = name.split("/Tzfile/").last().unwrap_or(name);
        Ok(Zone::Iana(
            normalized
                .parse()
                .map_err(|_| reject(403, "valid-calendar-data"))?,
        ))
    }
    fn parse(&self, p: &Property) -> Result<Moment> {
        let value = p.value.as_deref().context("missing date")?;
        let wall = naive(value)?;
        let zone = if value.ends_with('Z') {
            Zone::Iana(chrono_tz::UTC)
        } else if let Some(name) = f::parameter(p, "TZID") {
            self.named(name)?
        } else {
            self.default.clone()
        };
        let instant = zone.explicit(wall)?;
        Ok(Moment {
            wall,
            instant,
            zone,
            all_day: value.len() == 8,
        })
    }
}
#[derive(Clone)]
struct Moment {
    wall: NaiveDateTime,
    instant: Time,
    zone: Zone,
    all_day: bool,
}
#[derive(Clone, Copy)]
struct Span {
    days: u64,
    seconds: i64,
}
impl Span {
    fn end(self, start: &Moment) -> Result<Time> {
        let wall = start
            .wall
            .checked_add_days(Days::new(self.days))
            .context("duration overflow")?;
        let date = start.zone.explicit(wall)?;
        date.checked_add_signed(Duration::try_seconds(self.seconds).context("duration overflow")?)
            .context("duration overflow")
    }
    fn margin(self) -> Result<i64> {
        self.seconds
            .checked_add(
                i64::try_from(self.days)?
                    .checked_mul(172800)
                    .context("duration overflow")?,
            )
            .context("duration overflow")
    }
}
fn duration(raw: &str) -> Result<Span> {
    require(raw.starts_with('P'), 403, "valid-calendar-data")?;
    let (mut days, mut seconds) = (0u64, 0i64);
    let mut digits = String::new();
    let mut time = false;
    let mut present = false;
    for c in raw[1..].chars() {
        if c == 'T' {
            require(!time, 403, "valid-calendar-data")?;
            time = true;
            continue;
        }
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        let n = digits.parse::<u64>()?;
        digits.clear();
        present = true;
        if !time && matches!(c, 'W' | 'D') {
            days = days
                .checked_add(
                    n.checked_mul(if c == 'W' { 7 } else { 1 })
                        .context("duration overflow")?,
                )
                .context("duration overflow")?;
        } else {
            let factor = match c {
                'H' if time => 3600,
                'M' if time => 60,
                'S' if time => 1,
                _ => return Err(reject(403, "valid-calendar-data")),
            };
            seconds = seconds
                .checked_add(
                    i64::try_from(n)?
                        .checked_mul(factor)
                        .context("duration overflow")?,
                )
                .context("duration overflow")?;
        }
    }
    require(present && digits.is_empty(), 403, "valid-calendar-data")?;
    Ok(Span { days, seconds })
}
fn event_start(event: &IcalEvent, zones: &Zones) -> Result<Moment> {
    zones.parse(
        event
            .properties
            .iter()
            .find(|p| p.name == "DTSTART")
            .context("missing DTSTART")?,
    )
}
fn event_span(event: &IcalEvent, start: &Moment, zones: &Zones) -> Result<Span> {
    if let Some(end) = event.properties.iter().find(|p| p.name == "DTEND") {
        let end = zones.parse(end)?;
        require(end.instant >= start.instant, 403, "valid-calendar-data")?;
        Ok(if start.all_day {
            Span {
                days: u64::try_from((end.wall.date() - start.wall.date()).num_days())?,
                seconds: 0,
            }
        } else {
            Span {
                days: 0,
                seconds: (end.instant - start.instant).num_seconds(),
            }
        })
    } else if let Some(raw) = f::value(&event.properties, "DURATION") {
        duration(raw)
    } else {
        Ok(Span {
            days: u64::from(start.all_day),
            seconds: 0,
        })
    }
}
fn merge(master: &IcalEvent, changed: &IcalEvent) -> IcalEvent {
    let mut e = master.clone();
    e.properties
        .retain(|p| !changed.properties.iter().any(|c| c.name == p.name));
    e.properties.extend(changed.properties.clone());
    if !changed.alarms.is_empty() {
        e.alarms = changed.alarms.clone();
    }
    e
}
#[derive(Clone)]
pub struct Instance {
    pub event: IcalEvent,
    pub start: Time,
    pub end: Time,
    pub recurrence: Option<Property>,
}
fn instance(
    event: IcalEvent,
    start: &Moment,
    span: Span,
    rid: Option<&Moment>,
) -> Result<Instance> {
    let recurrence = rid.map(|rid| Property {
        name: "RECURRENCE-ID".into(),
        params: if rid.all_day {
            Some(vec![("VALUE".into(), vec!["DATE".into()])])
        } else {
            None
        },
        value: Some(if rid.all_day {
            rid.wall.format("%Y%m%d").to_string()
        } else {
            rid.instant
                .with_timezone(&Utc)
                .format("%Y%m%dT%H%M%SZ")
                .to_string()
        }),
    });
    Ok(Instance {
        event,
        start: start.instant,
        end: span.end(start)?,
        recurrence,
    })
}
fn overlapping(start: &Moment, span: Span, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<bool> {
    Ok(if span.days == 0 && span.seconds == 0 {
        start.instant >= from && start.instant < to
    } else {
        start.instant < to && span.end(start)? > from
    })
}
fn rule_dates(
    raw: &str,
    start: &Moment,
    lower: DateTime<Utc>,
    upper: DateTime<Utc>,
) -> Result<Vec<Moment>> {
    let mut count = None;
    let mut until = None;
    let mut kept = Vec::new();
    for part in raw.split(';') {
        if let Some(v) = part.strip_prefix("COUNT=") {
            count = Some(v.parse::<u32>()?);
            require(count != Some(0), 403, "valid-calendar-data")?;
        } else if let Some(v) = part.strip_prefix("UNTIL=") {
            until = Some(if v.ends_with('Z') {
                naive(v)?.and_utc().fixed_offset()
            } else {
                let wall = if v.len() == 8 {
                    NaiveDate::parse_from_str(v, "%Y%m%d")?
                        .and_hms_opt(23, 59, 59)
                        .unwrap()
                } else {
                    naive(v)?
                };
                start.zone.explicit(wall)?
            });
        } else {
            kept.push(part);
        }
    }
    let fake = Tz::UTC.from_utc_datetime(&start.wall);
    let rule: RRule<Unvalidated> = kept.join(";").parse()?;
    let mut iter = RRuleSet::new(fake)
        .rrule(rule.validate(fake)?)
        .limit()
        .into_iter();
    let wall_upper = upper
        .naive_utc()
        .checked_add_signed(Duration::days(2))
        .unwrap_or(NaiveDateTime::MAX);
    let mut used = 0u32;
    let mut result = Vec::new();
    for _ in 0..WORK {
        let next = iter
            .next()
            .ok_or_else(|| reject(507, "number-of-matches-within-limits"))?;
        let wall = next.naive_utc();
        if wall > wall_upper {
            return Ok(result);
        }
        let Some(instant) = start.zone.local(wall)? else {
            continue;
        };
        if until.is_some_and(|u| instant > u) || instant > upper {
            return Ok(result);
        }
        used = used.checked_add(1).context("recurrence count overflow")?;
        if instant >= lower {
            result.push(Moment {
                wall,
                instant,
                zone: start.zone.clone(),
                all_day: start.all_day,
            });
            require(
                result.len() <= 10001,
                507,
                "number-of-matches-within-limits",
            )?;
        }
        if count.is_some_and(|c| used >= c) {
            return Ok(result);
        }
    }
    Err(reject(507, "number-of-matches-within-limits"))
}
pub fn property_utc(p: &Property, context: Option<&str>) -> Result<DateTime<Utc>> {
    let calendar = IcalCalendar::new();
    Ok(Zones::new(&calendar, context)?
        .parse(p)?
        .instant
        .with_timezone(&Utc))
}
pub fn instances(
    raw: &[u8],
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    context: Option<&str>,
) -> Result<Vec<Instance>> {
    require(from < to, 400, "invalid-filter")?;
    let calendar = f::calendar(raw)?;
    let max_instances = (32 * 1024 * 1024 / raw.len().max(1)).clamp(1, 10000);
    let zones = Zones::new(&calendar, context)?;
    let mut result = Vec::new();
    let mut overrides = BTreeMap::new();
    let mut margin = 0i64;
    let master = calendar
        .events
        .iter()
        .find(|e| f::value(&e.properties, "RECURRENCE-ID").is_none());
    for event in &calendar.events {
        if let Some(p) = event.properties.iter().find(|p| p.name == "RECURRENCE-ID") {
            let rid = zones.parse(p)?;
            let ranged =
                f::parameter(p, "RANGE").is_some_and(|v| v.eq_ignore_ascii_case("THISANDFUTURE"));
            require(
                f::parameter(p, "RANGE").is_none() || ranged,
                403,
                "supported-filter",
            )?;
            let start = event_start(event, &zones)?;
            let span = event_span(event, &start, &zones)?;
            if ranged {
                let shift = (start.wall - rid.wall)
                    .num_seconds()
                    .checked_abs()
                    .context("range overflow")?;
                margin = margin.max(
                    shift
                        .checked_add(span.margin()?)
                        .context("range overflow")?,
                );
            }
            if f::value(&event.properties, "STATUS") != Some("CANCELLED")
                && overlapping(&start, span, from, to)?
            {
                require(
                    result.len() < max_instances,
                    507,
                    "number-of-matches-within-limits",
                )?;
                result.push(instance(
                    master
                        .map(|m| merge(m, event))
                        .unwrap_or_else(|| event.clone()),
                    &start,
                    span,
                    Some(&rid),
                )?);
            }
            require(
                overrides
                    .insert(rid.instant.timestamp(), (event, rid, ranged))
                    .is_none(),
                403,
                "valid-calendar-data",
            )?;
        }
    }
    if let Some(master) = master.filter(|m| f::value(&m.properties, "STATUS") != Some("CANCELLED"))
    {
        let start = event_start(master, &zones)?;
        let span = event_span(master, &start, &zones)?;
        let recurring = master
            .properties
            .iter()
            .any(|p| matches!(p.name.as_str(), "RRULE" | "EXDATE" | "RDATE"))
            || !overrides.is_empty();
        let mut candidates = BTreeMap::from([(start.instant.timestamp(), start.clone())]);
        let mut excluded = BTreeSet::new();
        let mut periods = BTreeMap::new();
        for p in &master.properties {
            if matches!(p.name.as_str(), "RDATE" | "EXDATE") {
                for item in p.value.as_deref().unwrap_or("").split(',') {
                    let (begin, end) = item
                        .split_once('/')
                        .map_or((item, None), |(b, e)| (b, Some(e)));
                    let mut prop = p.clone();
                    prop.value = Some(begin.into());
                    let date = zones.parse(&prop)?;
                    if p.name == "EXDATE" {
                        require(end.is_none(), 403, "valid-calendar-data")?;
                        excluded.insert(date.instant.timestamp());
                    } else {
                        if let Some(end) = end {
                            let period = if end.starts_with('P') {
                                duration(end)?
                            } else {
                                prop.value = Some(end.into());
                                let end = zones.parse(&prop)?;
                                require(end.instant > date.instant, 403, "valid-calendar-data")?;
                                Span {
                                    days: 0,
                                    seconds: (end.instant - date.instant).num_seconds(),
                                }
                            };
                            margin = margin.max(period.margin()?);
                            periods.insert(date.instant.timestamp(), period);
                        }
                        candidates.insert(date.instant.timestamp(), date);
                    }
                }
            }
        }
        let lookback = span
            .margin()?
            .max(margin)
            .checked_add(margin)
            .context("range overflow")?
            .max(1);
        let lower = from
            .checked_sub_signed(Duration::try_seconds(lookback).context("range overflow")?)
            .unwrap_or(DateTime::<Utc>::MIN_UTC);
        let upper = to
            .checked_add_signed(Duration::try_seconds(margin).context("range overflow")?)
            .unwrap_or(DateTime::<Utc>::MAX_UTC);
        for p in master.properties.iter().filter(|p| p.name == "RRULE") {
            for date in rule_dates(p.value.as_deref().unwrap_or(""), &start, lower, upper)? {
                candidates.insert(date.instant.timestamp(), date);
            }
        }
        for (key, date) in candidates {
            if excluded.contains(&key) || overrides.contains_key(&key) {
                continue;
            }
            let range = overrides
                .range(..key)
                .rev()
                .find(|(_, (_, _, r))| *r)
                .map(|(_, v)| v);
            let (event, actual, span) = if let Some((changed, rid, _)) = range {
                if f::value(&changed.properties, "STATUS") == Some("CANCELLED") {
                    continue;
                }
                let shifted = event_start(changed, &zones)?;
                let delta = shifted.wall - rid.wall;
                let wall = date
                    .wall
                    .checked_add_signed(delta)
                    .context("range overflow")?;
                let Some(instant) = shifted.zone.local(wall)? else {
                    continue;
                };
                let span = event_span(changed, &shifted, &zones)?;
                (
                    merge(master, changed),
                    Moment {
                        wall,
                        instant,
                        zone: shifted.zone,
                        all_day: shifted.all_day,
                    },
                    span,
                )
            } else {
                (
                    master.clone(),
                    date.clone(),
                    periods.get(&key).copied().unwrap_or(span),
                )
            };
            if overlapping(&actual, span, from, to)? {
                require(
                    result.len() < max_instances,
                    507,
                    "number-of-matches-within-limits",
                )?;
                result.push(instance(event, &actual, span, recurring.then_some(&date))?);
            }
        }
    }
    require(
        result.len() <= 10000,
        507,
        "number-of-matches-within-limits",
    )?;
    result.sort_by_key(|i| i.start);
    Ok(result)
}

/// Validate supported date/zone/duration semantics before publishing a resource.
/// This never expands a recurrence set or consumes an unbounded iterator.
pub fn validate(calendar: &IcalCalendar, context: Option<&str>) -> Result<()> {
    let zones = Zones::new(calendar, context)?;
    let mut ids = BTreeSet::new();
    for event in &calendar.events {
        let start = event_start(event, &zones)?;
        let span = event_span(event, &start, &zones)?;
        span.end(&start)?;
        if let Some(end) = event.properties.iter().find(|p| p.name == "DTEND") {
            require(
                zones.parse(end)?.all_day == start.all_day,
                403,
                "valid-calendar-data",
            )?;
            require(
                f::value(&event.properties, "DURATION").is_none(),
                403,
                "valid-calendar-data",
            )?;
        }
        if let Some(rid) = event.properties.iter().find(|p| p.name == "RECURRENCE-ID") {
            let moment = zones.parse(rid)?;
            require(
                ids.insert(moment.instant.timestamp()),
                403,
                "valid-calendar-data",
            )?;
            require(
                f::parameter(rid, "RANGE").is_none_or(|s| s.eq_ignore_ascii_case("THISANDFUTURE")),
                403,
                "valid-calendar-data",
            )?;
        }
        let rules: Vec<_> = event
            .properties
            .iter()
            .filter(|p| p.name == "RRULE")
            .collect();
        require(rules.len() <= 1, 403, "valid-calendar-data")?;
        for p in rules {
            validate_rule_syntax(
                p.value.as_deref().unwrap_or(""),
                f::value(&event.properties, "DTSTART").unwrap_or(""),
            )?;
        }
        for p in event
            .properties
            .iter()
            .filter(|p| matches!(p.name.as_str(), "RDATE" | "EXDATE"))
        {
            for item in p.value.as_deref().unwrap_or("").split(',') {
                let (a, b) = item
                    .split_once('/')
                    .map_or((item, None), |(a, b)| (a, Some(b)));
                let mut property = p.clone();
                property.value = Some(a.into());
                let moment = zones.parse(&property)?;
                if let Some(end) = b {
                    require(p.name == "RDATE", 403, "valid-calendar-data")?;
                    if end.starts_with('P') {
                        duration(end)?.end(&moment)?;
                    } else {
                        property.value = Some(end.into());
                        require(
                            zones.parse(&property)?.instant > moment.instant,
                            403,
                            "valid-calendar-data",
                        )?;
                    }
                } else {
                    require(moment.all_day == start.all_day, 403, "valid-calendar-data")?;
                }
            }
        }
    }
    Ok(())
}
pub fn validate_timezone(raw: &str) -> Result<()> {
    let c = f::calendar(raw.as_bytes())?;
    require(
        c.timezones.len() == 1
            && c.events.is_empty()
            && c.todos.is_empty()
            && c.journals.is_empty()
            && c.free_busys.is_empty(),
        403,
        "valid-calendar-data",
    )?;
    Zones::new(&c, Some(raw))?;
    Ok(())
}

pub fn property_utc_in(raw: &[u8], p: &Property, context: Option<&str>) -> Result<DateTime<Utc>> {
    let c = f::calendar(raw)?;
    Ok(Zones::new(&c, context)?
        .parse(p)?
        .instant
        .with_timezone(&Utc))
}
pub fn limited_ids(
    raw: &[u8],
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    context: Option<&str>,
) -> Result<BTreeSet<i64>> {
    let c = f::calendar(raw)?;
    let zones = Zones::new(&c, context)?;
    let master = c
        .events
        .iter()
        .find(|e| f::value(&e.properties, "RECURRENCE-ID").is_none());
    let master_span = master
        .map(|e| {
            let start = event_start(e, &zones)?;
            event_span(e, &start, &zones)
        })
        .transpose()?;
    let mut result = BTreeSet::new();
    let mut prior = None;
    for event in &c.events {
        if let Some(p) = event.properties.iter().find(|p| p.name == "RECURRENCE-ID") {
            let rid = zones.parse(p)?;
            let start = event_start(event, &zones)?;
            let span = event_span(event, &start, &zones)?;
            if overlapping(&start, span, from, to)?
                || overlapping(&rid, master_span.unwrap_or(span), from, to)?
            {
                result.insert(rid.instant.timestamp());
            }
            if f::parameter(p, "RANGE").is_some() {
                if rid.instant < from {
                    prior = Some(prior.map_or(rid.instant.timestamp(), |k: i64| {
                        k.max(rid.instant.timestamp())
                    }));
                } else if rid.instant < to {
                    result.insert(rid.instant.timestamp());
                }
            }
        }
    }
    if let Some(id) = prior {
        result.insert(id);
    }
    Ok(result)
}

pub(crate) fn validate_rule_syntax(raw: &str, start: &str) -> Result<()> {
    let mut count = false;
    let mut until = false;
    let mut parts = Vec::new();
    for part in raw.split(';') {
        if let Some(value) = part.strip_prefix("UNTIL=") {
            until = true;
            require(
                (start.len() == 8) == (value.len() == 8),
                403,
                "valid-calendar-data",
            )?;
            naive(value)?;
            require(
                value.len() == 8
                    || value.len() == 15
                    || (value.len() == 16 && value.ends_with('Z')),
                403,
                "valid-calendar-data",
            )?;
        } else {
            if part.starts_with("COUNT=") {
                count = true;
            }
            parts.push(part);
        }
    }
    require(!(count && until), 403, "valid-calendar-data")?;
    let rule: RRule<Unvalidated> = parts.join(";").parse()?;
    rule.validate(Tz::UTC.from_utc_datetime(&naive(start)?))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn custom() -> String {
        "BEGIN:VTIMEZONE\r\nTZID:Engine/Custom\r\nBEGIN:STANDARD\r\nDTSTART:20251102T020000\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\nRRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\r\nEND:STANDARD\r\nBEGIN:DAYLIGHT\r\nDTSTART:20260308T020000\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n".into()
    }
    #[test]
    fn embedded_custom_zone_drives_daily_and_dst_count() {
        let raw = format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{}BEGIN:VEVENT\r\nUID:custom\r\nDTSTAMP:20260101T000000Z\r\nDTSTART;TZID=Engine/Custom:20260307T023000\r\nDURATION:PT1H\r\nRRULE:FREQ=DAILY;COUNT=3\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
            custom()
        );
        let rows = instances(
            raw.as_bytes(),
            f::utc("20260307T000000Z").unwrap(),
            f::utc("20260311T000000Z").unwrap(),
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
    fn supplied_timezone_definition_is_authoritative_and_nominal_days_follow_it() {
        let timezone = format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{}END:VCALENDAR\r\n",
            custom()
        );
        let raw=b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:floating\r\nDTSTAMP:20260101T000000Z\r\nDTSTART;VALUE=DATE:20260308\r\nDURATION:P1D\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let rows = instances(
            raw,
            f::utc("20260308T000000Z").unwrap(),
            f::utc("20260310T000000Z").unwrap(),
            Some(&timezone),
        )
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].end - rows[0].start).num_hours(), 23);
        let raw = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTIMEZONE\r\nTZID:America/New_York\r\nBEGIN:STANDARD\r\nDTSTART:20000101T000000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0100\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nUID:authority\r\nDTSTAMP:20260101T000000Z\r\nDTSTART;TZID=America/New_York:20261218T090000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n".to_string();
        assert_eq!(
            instances(
                raw.as_bytes(),
                f::utc("20261218T000000Z").unwrap(),
                f::utc("20261219T000000Z").unwrap(),
                None
            )
            .unwrap()[0]
                .start
                .with_timezone(&Utc)
                .format("%H%M")
                .to_string(),
            "0800"
        );
    }
}
