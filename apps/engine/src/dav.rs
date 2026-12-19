//! Local HTTPS DAV service. No provider traffic, public listener or Kurrier coupling.
use crate::{
    dav_format as format,
    dav_store::{Collection, Condition, Failure, Object, none_match, reject, require},
    store::{Principal, Store},
};
use anyhow::Result;
use base64::{Engine, engine::general_purpose::STANDARD};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Request, Response, StatusCode,
    body::{Bytes, Incoming},
    header::HeaderMap,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use percent_encoding::{CONTROLS, percent_decode_str, utf8_percent_encode};
use roxmltree::{Document, Node, ParsingOptions};
use serde_json::{Map, Value};
use std::{convert::Infallible, sync::Arc, time::Duration};
use tokio::net::TcpStream;
use tokio_rustls::server::TlsStream;

const D: &str = "DAV:";
const C: &str = "urn:ietf:params:xml:ns:caldav";
const A: &str = "urn:ietf:params:xml:ns:carddav";
const CS: &str = "http://calendarserver.org/ns/";
const I: &str = "http://apple.com/ns/ical/";
const DAV: &str = "1, calendar-access, addressbook, sync-collection";
const ALLOW: &str =
    "OPTIONS, GET, HEAD, COPY, MOVE, PROPFIND, PROPPATCH, REPORT, PUT, DELETE, MKCOL, MKCALENDAR";
#[derive(Clone, Default)]
struct Props {
    names: Vec<(String, String)>,
    all: bool,
}
impl std::ops::Deref for Props {
    type Target = Vec<(String, String)>;
    fn deref(&self) -> &Self::Target {
        &self.names
    }
}
impl FromIterator<(String, String)> for Props {
    fn from_iter<T: IntoIterator<Item = (String, String)>>(iter: T) -> Self {
        Self {
            names: iter.into_iter().collect(),
            all: false,
        }
    }
}
impl IntoIterator for Props {
    type Item = (String, String);
    type IntoIter = std::vec::IntoIter<Self::Item>;
    fn into_iter(self) -> Self::IntoIter {
        self.names.into_iter()
    }
}
impl<'a> IntoIterator for &'a Props {
    type Item = &'a (String, String);
    type IntoIter = std::slice::Iter<'a, (String, String)>;
    fn into_iter(self) -> Self::IntoIter {
        self.names.iter()
    }
}
fn stored<'a>(c: &'a Collection, ns: &str, name: &str) -> Option<&'a Value> {
    c.props
        .get(&format!("{{{ns}}}{name}"))
        .or_else(|| c.props.get(&format!("{ns}{name}")))
}
fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
const SEGMENT: percent_encoding::AsciiSet = CONTROLS
    .add(b' ')
    .add(b'/')
    .add(b'?')
    .add(b'#')
    .add(b'%')
    .add(b'\\')
    .add(b'"')
    .add(b'<')
    .add(b'>');
fn segment(s: &str) -> String {
    utf8_percent_encode(s, &SEGMENT).to_string()
}

fn principal(p: &Principal) -> String {
    format!("/dav/principals/{}/", p.id)
}
fn home(p: &Principal, kind: &str) -> String {
    format!(
        "/dav/{}/{}/",
        if kind == "calendar" {
            "calendars"
        } else {
            "addressbooks"
        },
        p.id
    )
}
fn document(raw: &[u8]) -> Result<Document<'_>> {
    require(raw.len() <= 1024 * 1024, 413, "request-too-large")?;
    let s = std::str::from_utf8(raw).map_err(|_| reject(400, "invalid-xml"))?;
    Document::parse_with_options(
        s,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 10000,
            ..Default::default()
        },
    )
    .map_err(|_| reject(400, "invalid-xml"))
}
fn is(node: Node<'_, '_>, ns: &str, name: &str) -> bool {
    node.is_element() && node.tag_name().namespace() == Some(ns) && node.tag_name().name() == name
}
fn response(status: u16, body: impl Into<Bytes>, content_type: &str) -> Response<Full<Bytes>> {
    Response::builder()
        .status(status)
        .header("DAV", DAV)
        .header("Content-Type", content_type)
        .header("Cache-Control", "no-store")
        .body(Full::new(body.into()))
        .unwrap()
}
fn error(e: anyhow::Error, kind: Option<&str>) -> Response<Full<Bytes>> {
    let (code, tag) = e
        .downcast_ref::<Failure>()
        .map(|f| (f.0, f.1))
        .unwrap_or((500, "operation-failed"));
    let ns = if [
        "valid-sync-token",
        "number-of-matches-within-limits",
        "need-privileges",
        "not-found",
        "precondition-failed",
    ]
    .contains(&tag)
    {
        D
    } else if kind == Some("addressbook") {
        A
    } else {
        C
    };
    response(
        code,
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><D:error xmlns:D=\"DAV:\"><X:{tag} xmlns:X=\"{ns}\"/></D:error>"
        ),
        "application/xml; charset=utf-8",
    )
}
#[derive(Clone)]
enum Target {
    Root,
    Principals,
    Principal,
    OtherPrincipal(String, String),
    Home(String),
    BookAccount(Collection),
    BookHome(Collection),
    Collection(Collection),
    Object(Collection, String),
}
fn path_parts(path: &str) -> Result<Vec<String>> {
    require(
        path.starts_with('/') && !path.contains("//"),
        400,
        "invalid-path",
    )?;
    path.trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|s| {
            let s = percent_decode_str(s)
                .decode_utf8()
                .map_err(|_| reject(400, "invalid-path"))?
                .into_owned();
            require(
                !s.is_empty()
                    && s != "."
                    && s != ".."
                    && !s.contains('/')
                    && !s.contains('\\')
                    && !s.chars().any(char::is_control)
                    && s.len() <= 512,
                400,
                "invalid-path",
            )?;
            Ok(s)
        })
        .collect()
}
fn target(store: &Store, p: &Principal, path: &str) -> Result<Target> {
    let v = path_parts(path)?;
    let parts: Vec<_> = v.iter().map(String::as_str).collect();
    match parts.as_slice() {
        [] | ["dav"] => Ok(Target::Root),
        ["dav", "addressbook-accounts", id, "home", "book"]
        | ["dav", "addressbook-accounts", id, "home", "book", _] => {
            let mut c = store.dav_collection(p, id, false)?;
            require(c.kind == "addressbook", 404, "not-found")?;
            c.account_scope = true;
            Ok(if parts.len() == 6 {
                Target::Object(c, parts[5].into())
            } else {
                Target::Collection(c)
            })
        }
        ["dav", "addressbook-accounts", id] | ["dav", "addressbook-accounts", id, "home"] => {
            let c = store.dav_collection(p, id, false)?;
            require(c.kind == "addressbook", 404, "not-found")?;
            Ok(if parts.len() == 4 {
                Target::BookHome(c)
            } else {
                Target::BookAccount(c)
            })
        }
        ["dav", "principals"] => Ok(Target::Principals),
        ["dav", "principals", id] => {
            if *id == p.id {
                Ok(Target::Principal)
            } else {
                let login = store
                    .dav_owner_login(p, id)?
                    .ok_or_else(|| reject(404, "not-found"))?;
                Ok(Target::OtherPrincipal((*id).into(), login))
            }
        }
        ["dav", kind, id] if ["calendars", "addressbooks"].contains(kind) => {
            require(*id == p.id, 404, "not-found")?;
            Ok(Target::Home(
                if *kind == "calendars" {
                    "calendar"
                } else {
                    "addressbook"
                }
                .into(),
            ))
        }
        ["dav", kind, owner, id] | ["dav", kind, owner, id, _]
            if ["calendars", "addressbooks"].contains(kind) =>
        {
            let c = store.dav_collection(p, id, false)?;
            require(
                c.owner == *owner && ((c.kind == "calendar") == (*kind == "calendars")),
                404,
                "not-found",
            )?;
            if parts.len() == 5 {
                Ok(Target::Object(c, parts[4].into()))
            } else {
                Ok(Target::Collection(c))
            }
        }
        _ => Err(reject(404, "not-found")),
    }
}
fn href(t: &Target, p: &Principal) -> String {
    match t {
        Target::Root => "/dav/".into(),
        Target::Principals => "/dav/principals/".into(),
        Target::Principal => principal(p),
        Target::OtherPrincipal(id, _) => format!("/dav/principals/{id}/"),
        Target::BookAccount(c) => format!("/dav/addressbook-accounts/{}/", c.id),
        Target::BookHome(c) => format!("/dav/addressbook-accounts/{}/home/", c.id),
        Target::Home(kind) => home(p, kind),
        Target::Collection(c) => c.href(),
        Target::Object(c, n) => format!("{}{}", c.href(), segment(n)),
    }
}
fn all_props() -> Props {
    let mut result: Props = [
        (D, "resourcetype"),
        (D, "displayname"),
        (D, "current-user-principal"),
        (D, "principal-URL"),
        (D, "principal-collection-set"),
        (D, "current-user-privilege-set"),
        (D, "supported-report-set"),
        (D, "owner"),
        (D, "getetag"),
        (D, "getcontenttype"),
        (D, "getcontentlength"),
        (D, "getlastmodified"),
        (D, "sync-token"),
        (C, "calendar-home-set"),
        (C, "calendar-user-address-set"),
        (C, "calendar-user-type"),
        (C, "supported-calendar-component-set"),
        (C, "supported-calendar-data"),
        (C, "calendar-description"),
        (C, "calendar-timezone"),
        (A, "addressbook-home-set"),
        (A, "supported-address-data"),
        (A, "supported-collation-set"),
        (A, "max-resource-size"),
        (C, "max-resource-size"),
        (A, "addressbook-description"),
        (CS, "getctag"),
        (CS, "calendar-order"),
        (I, "calendar-order"),
        (I, "calendar-color"),
    ]
    .into_iter()
    .map(|(a, b)| (a.into(), b.into()))
    .collect();
    result.all = true;
    result
}
fn props(root: Node<'_, '_>) -> Props {
    root.children()
        .find(|n| is(*n, D, "prop"))
        .map(|n| {
            n.children()
                .filter(Node::is_element)
                .map(|n| {
                    (
                        n.tag_name().namespace().unwrap_or("").into(),
                        n.tag_name().name().into(),
                    )
                })
                .collect()
        })
        .unwrap_or_else(all_props)
}
fn prop_tag(ns: &str, name: &str, value: Option<&str>) -> String {
    match value {
        Some(v) => format!("<X:{name} xmlns:X=\"{}\">{v}</X:{name}>", xml(ns)),
        None => format!("<X:{name} xmlns:X=\"{}\"/>", xml(ns)),
    }
}
fn property(
    t: &Target,
    p: &Principal,
    o: Option<&Object>,
    raw: Option<&[u8]>,
    ns: &str,
    name: &str,
) -> Option<String> {
    let c = match t {
        Target::Collection(c) | Target::Object(c, _) => Some(c),
        _ => None,
    };
    let is_calendar = c.is_some_and(|c| c.kind == "calendar");
    let is_book = c.is_some_and(|c| c.kind == "addressbook");
    let h = |v: String| format!("<D:href>{}</D:href>", xml(&v));
    if let Target::OtherPrincipal(id, login) = t {
        let value = match (ns, name) {
            (D, "resourcetype") => "<D:collection/><D:principal/>".into(),
            (D, "displayname") => xml(login),
            (D, "principal-URL") => h(format!("/dav/principals/{id}/")),
            (D, "current-user-principal") => h(principal(p)),
            (D, "principal-collection-set") => h("/dav/principals/".into()),
            (D, "current-user-privilege-set") => "<D:privilege><D:read/></D:privilege>".into(),
            (C, "calendar-user-address-set") => h(format!("mailto:{login}")),
            _ => return None,
        };
        return Some(prop_tag(ns, name, Some(&value)));
    }
    // A collection-specific account URL provides one address book to clients
    // that select only one book per CardDAV account. Authorization is unchanged.
    let scoped_collection = match t {
        Target::BookAccount(c) | Target::BookHome(c) => Some(c),
        Target::Collection(c) | Target::Object(c, _) if c.account_scope => Some(c),
        _ => None,
    };
    if let Some(c) = scoped_collection {
        let account = format!("/dav/addressbook-accounts/{}/", c.id);
        let scoped = match (ns, name) {
            (D, "current-user-principal" | "principal-URL") => Some(h(account.clone())),
            (D, "principal-collection-set") => Some(h(account.clone())),
            (A, "addressbook-home-set") => Some(h(format!("{account}home/"))),
            (D, "resourcetype") if matches!(t, Target::BookAccount(_)) => {
                Some("<D:collection/><D:principal/>".into())
            }
            (D, "displayname") => Some(xml(&c.name)),
            _ => None,
        };
        if let Some(v) = scoped {
            return Some(prop_tag(ns, name, Some(&v)));
        }
    }
    if let Target::Collection(c) = t
        && let Some(raw) = stored(c, ns, name)
            .and_then(|v| v.get("xml"))
            .and_then(Value::as_str)
    {
        return Some(raw.into());
    }
    let value=match (ns,name){
  (D,"resourcetype")=>match t{Target::Object(..)=>String::new(),Target::Principal=>"<D:collection/><D:principal/>".into(),Target::Collection(c)=>format!("<D:collection/>{}",if c.kind=="calendar"{"<C:calendar/>"}else{"<A:addressbook/>"}),_=>"<D:collection/>".into()},
  (D,"displayname")=>xml(&match t{Target::Collection(c)=>c.name.clone(),Target::Object(_,n)=>n.clone(),Target::Principal=>p.login.clone(),Target::Home(k)=>if k=="calendar"{"Calendars"}else{"Address Books"}.into(),_=>"Mail Engine DAV".into()}),
  (D,"current-user-principal"|"principal-URL")=>h(principal(p)),
  (D,"principal-collection-set")=>h("/dav/principals/".into()),
  (D,"owner")=>h(format!("/dav/principals/{}/",c.map(|c|c.owner.as_str()).unwrap_or(&p.id))),
  (D,"current-user-privilege-set")=>format!("<D:privilege><D:read/></D:privilege><D:privilege><D:read-current-user-privilege-set/></D:privilege><D:privilege><D:write-properties/></D:privilege>{}",if c.is_none_or(|c|c.writable){"<D:privilege><D:write/></D:privilege><D:privilege><D:write-content/></D:privilege><D:privilege><D:write-properties/></D:privilege><D:privilege><D:bind/></D:privilege><D:privilege><D:unbind/></D:privilege>"}else{""}),
  (D,"supported-report-set")=>{
   let reports=if is_calendar{vec![(C,"calendar-query"),(C,"calendar-multiget"),(D,"sync-collection")]}else if is_book{vec![(A,"addressbook-query"),(A,"addressbook-multiget"),(D,"sync-collection")]}else{vec![]};
   reports.into_iter().map(|(ns,n)|format!("<D:supported-report><D:report>{}</D:report></D:supported-report>",prop_tag(ns,n,None))).collect()
  },
  (D,"getetag")=>xml(&o?.etag()),(D,"getcontentlength")=>o?.size.to_string(),
  (D,"getlastmodified")=>chrono::DateTime::from_timestamp(o?.updated,0)?.format("%a, %d %b %Y %H:%M:%S GMT").to_string(),
  (D,"getcontenttype")=>{o?;if is_calendar{"text/calendar; charset=utf-8"}else{"text/vcard; charset=utf-8"}.into()},
  (D,"sync-token")|(CS,"getctag")=>xml(&c?.token()),
  (C,"calendar-home-set")=>h(home(p,"calendar")),(A,"addressbook-home-set")=>h(home(p,"addressbook")),
  (C,"calendar-user-address-set")=>h(format!("mailto:{}",p.login)),(C,"calendar-user-type")=>"INDIVIDUAL".into(),
  (C,"supported-calendar-component-set") if is_calendar=>"<C:comp name=\"VEVENT\"/>".into(),
  (A,"supported-collation-set") if is_book=>"<A:supported-collation>i;unicode-casemap</A:supported-collation><A:supported-collation>i;ascii-casemap</A:supported-collation><A:supported-collation>i;octet</A:supported-collation>".into(),
  (A|C,"max-resource-size") if is_book||is_calendar=>format::MAX_RESOURCE.to_string(),
  (C,"supported-calendar-data") if is_calendar=>"<C:calendar-data content-type=\"text/calendar\" version=\"2.0\"/>".into(),
  (A,"supported-address-data") if is_book=>"<A:address-data-type content-type=\"text/vcard\" version=\"3.0\"/><A:address-data-type content-type=\"text/vcard\" version=\"4.0\"/>".into(),
  (C,"calendar-data") if is_calendar=>xml(std::str::from_utf8(raw?).ok()?),
  (A,"address-data") if is_book=>xml(std::str::from_utf8(raw?).ok()?),
  (I,"calendar-color") if is_calendar=>xml(stored(c?,I,name).and_then(Value::as_str).unwrap_or("#5588CCFF")),
  (CS|I,"calendar-order") if is_calendar=>xml(stored(c?,ns,name).and_then(Value::as_str).unwrap_or("0")),
  (C,"calendar-description"|"calendar-timezone") if is_calendar=>xml(stored(c?,C,name)?.as_str()?),
  (A,"addressbook-description") if is_book=>xml(stored(c?,A,name)?.as_str()?),
  _=>return if let Target::Collection(c)=t {stored(c,ns,name).and_then(Value::as_str).map(|v|prop_tag(ns,name,Some(&xml(v))))}else{None},
 };
    Some(prop_tag(ns, name, Some(&value)))
}
fn multistatus(responses: &str, token: Option<&str>) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><D:multistatus xmlns:D=\"DAV:\" xmlns:C=\"{C}\" xmlns:A=\"{A}\">{responses}{}</D:multistatus>",
        token
            .map(|s| format!("<D:sync-token>{}</D:sync-token>", xml(s)))
            .unwrap_or_default()
    )
}
fn properties(
    store: &Store,
    t: &Target,
    p: &Principal,
    o: Option<&Object>,
    requested: &Props,
    names_only: bool,
) -> Result<String> {
    properties_inner(store, t, p, o, requested, names_only, None)
}
fn properties_inner(
    store: &Store,
    t: &Target,
    p: &Principal,
    o: Option<&Object>,
    requested: &Props,
    names_only: bool,
    selection: Option<Node<'_, '_>>,
) -> Result<String> {
    let raw = if let Some(o) = o {
        if requested
            .iter()
            .any(|(ns, n)| (ns == C && n == "calendar-data") || (ns == A && n == "address-data"))
        {
            Some(store.read_blob(&o.hash)?)
        } else {
            None
        }
    } else {
        None
    };
    let raw = if let (Some(raw), Some(selection), Target::Object(c, _)) = (&raw, selection, t) {
        let namespace = if c.kind == "calendar" { C } else { A };
        let name = if c.kind == "calendar" {
            "calendar-data"
        } else {
            "address-data"
        };
        if let Some(request) = selection
            .children()
            .find(|n| is(*n, D, "prop"))
            .and_then(|prop| prop.children().find(|n| is(*n, namespace, name)))
        {
            let floating = stored(c, C, "calendar-timezone").and_then(Value::as_str);
            Some(crate::dav_data::render(raw, &c.kind, request, floating)?)
        } else {
            Some(raw.clone())
        }
    } else {
        raw
    };
    let mut requested = requested.clone();
    if requested.all
        && let Target::Collection(c) = t
    {
        for key in c.props.keys() {
            if let Some((ns, name)) = key.strip_prefix('{').and_then(|s| s.split_once('}')) {
                let pair = (ns.to_owned(), name.to_owned());
                if !requested.names.contains(&pair) {
                    requested.names.push(pair);
                }
            }
        }
    }
    let mut good = String::new();
    let mut missing = String::new();
    for (ns, name) in &requested {
        if let Some(value) = property(t, p, o, raw.as_deref(), ns, name) {
            good.push_str(&if names_only {
                prop_tag(ns, name, None)
            } else {
                value
            });
        } else {
            missing.push_str(&prop_tag(ns, name, None));
        }
    }
    let group = |p: String, status: u16| {
        if p.is_empty() {
            String::new()
        } else {
            format!(
                "<D:propstat><D:prop>{p}</D:prop><D:status>HTTP/1.1 {status} {}</D:status></D:propstat>",
                StatusCode::from_u16(status)
                    .unwrap()
                    .canonical_reason()
                    .unwrap()
            )
        }
    };
    Ok(format!(
        "<D:response><D:href>{}</D:href>{}{}</D:response>",
        xml(&href(t, p)),
        group(good, 200),
        group(missing, 404)
    ))
}
fn status_href(href: &str, status: u16) -> String {
    format!(
        "<D:response><D:href>{}</D:href><D:status>HTTP/1.1 {status} {}</D:status></D:response>",
        xml(href),
        StatusCode::from_u16(status)
            .unwrap()
            .canonical_reason()
            .unwrap()
    )
}
fn xml_element(n: Node<'_, '_>) -> String {
    let name = n.tag_name().name();
    let ns = n.tag_name().namespace();
    let tag = if ns.is_some() {
        format!("P:{name}")
    } else {
        name.into()
    };
    let mut out = if let Some(ns) = ns {
        format!("<{tag} xmlns:P=\"{}\"", xml(ns))
    } else {
        format!("<{tag}")
    };
    for (i, a) in n.attributes().enumerate() {
        if let Some(ns) = a.namespace() {
            if ns == "http://www.w3.org/XML/1998/namespace" {
                out.push_str(&format!(" xml:{}=\"{}\"", a.name(), xml(a.value())));
            } else {
                out.push_str(&format!(
                    " xmlns:A{i}=\"{}\" A{i}:{}=\"{}\"",
                    xml(ns),
                    a.name(),
                    xml(a.value())
                ));
            }
        } else {
            out.push_str(&format!(" {}=\"{}\"", a.name(), xml(a.value())));
        }
    }
    out.push('>');
    for child in n.children() {
        if child.is_element() {
            out.push_str(&xml_element(child));
        } else if child.is_text() {
            out.push_str(&xml(child.text().unwrap_or("")));
        }
    }
    out.push_str(&format!("</{tag}>"));
    out
}
fn writable_property(ns: &str, name: &str) -> bool {
    let mutable = [
        (D, "displayname"),
        (C, "calendar-description"),
        (C, "calendar-timezone"),
        (A, "addressbook-description"),
        (I, "calendar-color"),
        (I, "calendar-order"),
        (CS, "calendar-order"),
    ];
    mutable.contains(&(ns, name))
        || (ns != D
            && !all_props().iter().any(|(n, k)| n == ns && k == name)
            && !matches!(name, "calendar-data" | "address-data"))
}
fn validate_update(root: Node<'_, '_>) -> Result<()> {
    for op in root.children().filter(Node::is_element) {
        require(is(op, D, "set") || is(op, D, "remove"), 400, "invalid-xml")?;
        require(
            op.children().filter(Node::is_element).count() == 1
                && op.children().any(|n| is(n, D, "prop")),
            400,
            "invalid-xml",
        )?;
    }
    Ok(())
}
fn collection_changes(root: Node<'_, '_>) -> Result<Map<String, Value>> {
    let mut changes = Map::new();
    validate_update(root)?;
    let creation = !is(root, D, "propertyupdate");
    for operation in root.children().filter(Node::is_element) {
        require(
            is(operation, D, "set") || is(operation, D, "remove"),
            400,
            "invalid-xml",
        )?;
        let prop = operation
            .children()
            .find(|n| is(*n, D, "prop"))
            .ok_or_else(|| reject(400, "invalid-xml"))?;
        for n in prop.children().filter(Node::is_element) {
            let ns = n.tag_name().namespace().unwrap_or("");
            let name = n.tag_name().name();
            if creation && is(n, D, "resourcetype") {
                continue;
            }
            require(
                writable_property(ns, name),
                403,
                "cannot-modify-protected-property",
            )?;
            let key = if is(n, D, "displayname") {
                "DAV:displayname".into()
            } else {
                format!("{{{ns}}}{name}")
            };
            if is(n, C, "calendar-timezone") && !is(operation, D, "remove") {
                crate::dav_recurrence::validate_timezone(n.text().unwrap_or(""))
                    .map_err(|_| reject(403, "valid-calendar-data"))?;
            }
            let value = if is(operation, D, "remove") {
                Value::Null
            } else if n.children().any(|c| c.is_element()) || n.attributes().next().is_some() {
                serde_json::json!({"xml":xml_element(n)})
            } else {
                Value::String(n.text().unwrap_or("").into())
            };
            changes.insert(key, value);
        }
    }
    Ok(changes)
}
fn patch_response(t: &Target, p: &Principal, props: &[(String, String, u16)]) -> String {
    let mut body = String::new();
    for status in [200, 403, 424] {
        let names: String = props
            .iter()
            .filter(|(_, _, s)| *s == status)
            .map(|(ns, n, _)| prop_tag(ns, n, None))
            .collect();
        if !names.is_empty() {
            body.push_str(&format!("<D:propstat><D:prop>{names}</D:prop><D:status>HTTP/1.1 {status} {}</D:status>{}</D:propstat>",StatusCode::from_u16(status).unwrap().canonical_reason().unwrap(),if status==403{"<D:error><D:cannot-modify-protected-property/></D:error>"}else{""}));
        }
    }
    format!(
        "<D:response><D:href>{}</D:href>{body}</D:response>",
        xml(&href(t, p))
    )
}
fn report(store: &Store, p: &Principal, c: &Collection, raw: &[u8], host: &str) -> Result<String> {
    let doc = document(raw)?;
    let root = doc.root_element();
    let requested = props(root);
    for n in root
        .children()
        .filter(|n| is(*n, D, "prop"))
        .flat_map(|p| p.children())
        .filter(|n| is(*n, C, "calendar-data") || is(*n, A, "address-data"))
    {
        crate::dav_data::validate_request(n, &c.kind)?;
    }
    let mut out = String::new();
    if is(root, D, "sync-collection") {
        let token = root
            .children()
            .find(|n| is(*n, D, "sync-token"))
            .and_then(|n| n.text())
            .unwrap_or("");
        let since = if token.is_empty() {
            None
        } else {
            let prefix = format!("urn:mail-engine:sync:{}:", c.id);
            Some(
                token
                    .strip_prefix(&prefix)
                    .ok_or_else(|| reject(403, "valid-sync-token"))?
                    .parse::<i64>()
                    .map_err(|_| reject(403, "valid-sync-token"))?,
            )
        };
        let level = root
            .children()
            .find(|n| is(*n, D, "sync-level"))
            .and_then(|n| n.text())
            .unwrap_or("1");
        require(level == "1", 403, "sync-traversal-supported")?;
        let (mut current, rows) = store.dav_sync(p, &c.id, since)?;
        current.account_scope = c.account_scope;
        for (name, o) in rows {
            if let Some(o) = o {
                out.push_str(&properties_inner(
                    store,
                    &Target::Object(current.clone(), name),
                    p,
                    Some(&o),
                    &requested,
                    false,
                    Some(root),
                )?);
            } else {
                out.push_str(&status_href(
                    &format!("{}{}", current.href(), segment(&name)),
                    404,
                ));
            }
            require(
                out.len() <= 32 * 1024 * 1024,
                507,
                "number-of-matches-within-limits",
            )?;
        }
        return Ok(multistatus(&out, Some(&current.token())));
    }
    let multi = is(root, C, "calendar-multiget") && c.kind == "calendar"
        || is(root, A, "addressbook-multiget") && c.kind == "addressbook";
    if multi {
        for n in root.children().filter(|n| is(*n, D, "href")) {
            let requested_href = n.text().unwrap_or("");
            let path = if requested_href.starts_with('/') {
                requested_href.into()
            } else {
                let u = url::Url::parse(requested_href)?;
                require(u.authority() == host, 400, "invalid-href")?;
                u.path().to_owned()
            };
            match target(store, p, &path) {
                Ok(Target::Object(other, name)) if other.id == c.id => {
                    match store.dav_get(p, &c.id, &name) {
                        Ok((_, o)) => out.push_str(&properties_inner(
                            store,
                            &Target::Object(c.clone(), name),
                            p,
                            Some(&o),
                            &requested,
                            false,
                            Some(root),
                        )?),
                        Err(e) if e.downcast_ref::<Failure>().is_some_and(|f| f.0 == 404) => {
                            out.push_str(&status_href(&path, 404))
                        }
                        Err(e) => return Err(e),
                    }
                }
                Err(e) if e.downcast_ref::<Failure>().is_none_or(|f| f.0 >= 500) => return Err(e),
                _ => out.push_str(&status_href(&path, 404)),
            }
            require(
                out.len() <= 32 * 1024 * 1024,
                507,
                "number-of-matches-within-limits",
            )?;
        }
        return Ok(multistatus(&out, None));
    }
    require(
        is(root, C, "calendar-query") && c.kind == "calendar"
            || is(root, A, "addressbook-query") && c.kind == "addressbook",
        403,
        "supported-report",
    )?;
    crate::dav_query::validate(root, &c.kind).map_err(|e| {
        if e.downcast_ref::<Failure>().is_some() {
            e
        } else {
            reject(400, "valid-filter")
        }
    })?;
    let (_, objects) = store.dav_objects(p, &c.id)?;
    for o in objects {
        let has_filter = root
            .children()
            .filter(|n| is(*n, C, "filter") || is(*n, A, "filter"))
            .any(|n| n.children().any(|c| c.is_element()));
        let data = if has_filter {
            store.read_blob(&o.hash)?
        } else {
            Vec::new()
        };
        let matched = if c.kind == "calendar" {
            calendar_filter(root, &data, c)?
        } else {
            card_filter(root, &data)?
        };
        if matched {
            out.push_str(&properties_inner(
                store,
                &Target::Object(c.clone(), o.name.clone()),
                p,
                Some(&o),
                &requested,
                false,
                Some(root),
            )?);
        }
        require(
            out.len() <= 32 * 1024 * 1024,
            507,
            "number-of-matches-within-limits",
        )?;
    }
    Ok(multistatus(&out, None))
}
fn calendar_filter(root: Node<'_, '_>, raw: &[u8], c: &Collection) -> Result<bool> {
    let report_zone = root
        .children()
        .find(|n| is(*n, C, "timezone"))
        .and_then(|n| n.text());
    let zone = report_zone.or_else(|| stored(c, C, "calendar-timezone").and_then(Value::as_str));
    let floating = zone;
    crate::dav_query::calendar(root, raw, floating).map_err(|e| {
        if e.downcast_ref::<Failure>().is_some() {
            e
        } else {
            reject(403, "supported-filter")
        }
    })
}
fn card_filter(root: Node<'_, '_>, raw: &[u8]) -> Result<bool> {
    crate::dav_query::card(root, raw)
}
fn process(
    store: &Store,
    p: &Principal,
    method: &str,
    path: &str,
    headers: &HeaderMap,
    raw: &[u8],
) -> Result<Response<Full<Bytes>>> {
    let host = headers
        .get("host")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("localhost");
    if method == "MKCALENDAR" || method == "MKCOL" {
        let parts = path_parts(path)?;
        require(
            parts.len() == 4 && parts[0] == "dav" && parts[2] == p.id,
            403,
            "need-privileges",
        )?;
        let kind = if parts[1] == "calendars" {
            "calendar"
        } else if parts[1] == "addressbooks" {
            "addressbook"
        } else {
            return Err(reject(409, "invalid-location"));
        };
        let mut properties = if raw.is_empty() {
            Map::new()
        } else {
            let doc = document(raw)?;
            require(
                doc.descendants().any(|n| {
                    is(
                        n,
                        if kind == "calendar" { C } else { A },
                        if kind == "calendar" {
                            "calendar"
                        } else {
                            "addressbook"
                        },
                    )
                }) || method == "MKCALENDAR",
                403,
                "supported-resourcetype",
            )?;
            collection_changes(doc.root_element())?
        };
        let name = properties
            .remove("DAV:displayname")
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_else(|| parts[3].clone());
        let c = store.dav_create(p, kind, &name, Some(&parts[3]), properties)?;
        let mut r = response(201, Bytes::new(), "application/xml");
        r.headers_mut().insert("Location", c.href().parse()?);
        return Ok(r);
    }
    let t = target(store, p, path)?;
    let condition = Condition {
        matches: headers
            .get("if-match")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned),
        none_matches: headers
            .get("if-none-match")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned),
    };
    match method {
        "PROPFIND" => {
            let depth = headers
                .get("depth")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("infinity");
            require(["0", "1"].contains(&depth), 403, "propfind-finite-depth")?;
            let (requested, names_only) = if raw.is_empty() {
                (all_props(), false)
            } else {
                let doc = document(raw)?;
                require(is(doc.root_element(), D, "propfind"), 400, "invalid-xml")?;
                (
                    props(doc.root_element()),
                    doc.root_element().children().any(|n| is(n, D, "propname")),
                )
            };
            let known: Vec<_> = all_props()
                .into_iter()
                .filter(|v| requested.contains(v))
                .map(|(_, n)| n)
                .collect();
            tracing::debug!(protocol="dav", depth, properties=?known, "DAV property discovery");
            let o = if let Target::Object(c, n) = &t {
                Some(store.dav_get(p, &c.id, n)?.1)
            } else {
                None
            };
            let mut out = properties(store, &t, p, o.as_ref(), &requested, names_only)?;
            if depth == "1" {
                match &t {
                    Target::Root => {
                        for child in [
                            Target::Principal,
                            Target::Home("calendar".into()),
                            Target::Home("addressbook".into()),
                        ] {
                            out.push_str(&properties(
                                store, &child, p, None, &requested, names_only,
                            )?);
                        }
                    }
                    Target::BookAccount(c) => out.push_str(&properties(
                        store,
                        &Target::BookHome(c.clone()),
                        p,
                        None,
                        &requested,
                        names_only,
                    )?),
                    Target::BookHome(c) => {
                        let mut c = c.clone();
                        c.account_scope = true;
                        out.push_str(&properties(
                            store,
                            &Target::Collection(c),
                            p,
                            None,
                            &requested,
                            names_only,
                        )?);
                    }
                    Target::Principals => out.push_str(&properties(
                        store,
                        &Target::Principal,
                        p,
                        None,
                        &requested,
                        names_only,
                    )?),
                    Target::Home(kind) => {
                        for c in store.dav_collections(p, kind)? {
                            out.push_str(&properties(
                                store,
                                &Target::Collection(c),
                                p,
                                None,
                                &requested,
                                names_only,
                            )?);
                        }
                    }
                    Target::Collection(c) => {
                        for o in store.dav_objects(p, &c.id)?.1 {
                            out.push_str(&properties(
                                store,
                                &Target::Object(c.clone(), o.name.clone()),
                                p,
                                Some(&o),
                                &requested,
                                names_only,
                            )?);
                            require(
                                out.len() <= 32 * 1024 * 1024,
                                507,
                                "number-of-matches-within-limits",
                            )?;
                        }
                    }
                    _ => {}
                }
            }
            require(
                out.len() <= 32 * 1024 * 1024,
                507,
                "number-of-matches-within-limits",
            )?;
            Ok(response(
                207,
                multistatus(&out, None),
                "application/xml; charset=utf-8",
            ))
        }
        "REPORT" => {
            let Target::Collection(c) = &t else {
                return Err(reject(403, "supported-report"));
            };
            Ok(response(
                207,
                report(store, p, c, raw, host)?,
                "application/xml; charset=utf-8",
            ))
        }
        "GET" | "HEAD" => {
            let Target::Object(c, n) = &t else {
                return Ok(response(
                    200,
                    if method == "HEAD" {
                        Bytes::new()
                    } else {
                        Bytes::from_static(b"Mail Engine local DAV service\n")
                    },
                    "text/plain",
                ));
            };
            let (_, o) = store.dav_get(p, &c.id, n)?;
            let bytes = store.read_blob(&o.hash)?;
            Condition {
                matches: condition.matches.clone(),
                none_matches: None,
            }
            .check(Some(&o))?;
            let not_modified = condition
                .none_matches
                .as_ref()
                .is_some_and(|h| none_match(h, &o.etag()));
            let mut r = response(
                if not_modified { 304 } else { 200 },
                if method == "HEAD" || not_modified {
                    Bytes::new()
                } else {
                    Bytes::from(bytes)
                },
                if c.kind == "calendar" {
                    "text/calendar; charset=utf-8"
                } else {
                    "text/vcard; charset=utf-8"
                },
            );
            r.headers_mut().insert("ETag", o.etag().parse()?);
            if method == "HEAD" {
                r.headers_mut()
                    .insert("Content-Length", o.size.to_string().parse()?);
            }
            Ok(r)
        }
        "COPY" | "MOVE" => {
            let Target::Object(c, name) = &t else {
                return Err(reject(403, "cannot-copy-collection"));
            };
            let destination = headers
                .get("destination")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| reject(400, "invalid-destination"))?;
            let path = if destination.starts_with('/') {
                destination.to_owned()
            } else {
                let u = url::Url::parse(destination)?;
                require(
                    u.authority() == host && u.query().is_none() && u.fragment().is_none(),
                    400,
                    "invalid-destination",
                )?;
                u.path().to_owned()
            };
            let Target::Object(dest, new_name) = target(store, p, &path)? else {
                return Err(reject(409, "invalid-destination"));
            };
            let overwrite = headers
                .get("overwrite")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("T");
            require(["T", "F"].contains(&overwrite), 400, "invalid-overwrite")?;
            let created = store.dav_transfer(
                p,
                (&c.id, name),
                (&dest.id, &new_name),
                method == "MOVE",
                overwrite == "T",
                &condition,
            )?;
            Ok(response(
                if created { 201 } else { 204 },
                Bytes::new(),
                "application/xml",
            ))
        }
        "PUT" => {
            let Target::Object(c, n) = &t else {
                return Err(reject(405, "invalid-location"));
            };
            let uid = format::validate(raw, &c.kind).map_err(|e| {
                if e.downcast_ref::<Failure>().is_some() {
                    e
                } else {
                    reject(
                        403,
                        if c.kind == "calendar" {
                            "valid-calendar-data"
                        } else {
                            "valid-address-data"
                        },
                    )
                }
            })?;
            if c.kind == "calendar" {
                let calendar = format::calendar(raw)?;
                crate::dav_recurrence::validate(
                    &calendar,
                    stored(c, C, "calendar-timezone").and_then(Value::as_str),
                )
                .map_err(|_| reject(403, "valid-calendar-data"))?;
            }
            let (created, o) = store.dav_put(p, &c.id, n, &uid, raw, &condition)?;
            let mut r = response(
                if created { 201 } else { 204 },
                Bytes::new(),
                "application/xml",
            );
            r.headers_mut().insert("ETag", o.etag().parse()?);
            Ok(r)
        }
        "DELETE" => {
            match &t {
                Target::Object(c, n) => store.dav_delete(p, &c.id, Some(n), &condition)?,
                Target::Collection(c) => store.dav_delete(p, &c.id, None, &condition)?,
                _ => return Err(reject(403, "need-privileges")),
            };
            Ok(response(204, Bytes::new(), "application/xml"))
        }
        "PROPPATCH" => {
            let Target::Collection(c) = &t else {
                return Err(reject(403, "cannot-modify-protected-property"));
            };
            let doc = document(raw)?;
            require(
                is(doc.root_element(), D, "propertyupdate"),
                400,
                "invalid-xml",
            )?;
            validate_update(doc.root_element())?;
            let mut requested: Vec<_> = doc
                .root_element()
                .children()
                .filter(Node::is_element)
                .flat_map(|op| op.children().filter(|n| is(*n, D, "prop")))
                .flat_map(|prop| prop.children().filter(Node::is_element))
                .map(|n| {
                    (
                        n.tag_name().namespace().unwrap_or("").to_owned(),
                        n.tag_name().name().to_owned(),
                        200,
                    )
                })
                .collect();
            let protected = requested
                .iter()
                .any(|(ns, name, _)| !writable_property(ns, name));
            if protected {
                for (ns, name, status) in &mut requested {
                    *status = if writable_property(ns, name) {
                        424
                    } else {
                        403
                    };
                }
            } else {
                let changes = collection_changes(doc.root_element())?;
                store.dav_properties(p, &c.id, changes)?;
            }
            Ok(response(
                207,
                multistatus(&patch_response(&t, p, &requested), None),
                "application/xml; charset=utf-8",
            ))
        }
        _ => {
            let mut r = response(405, Bytes::new(), "text/plain");
            r.headers_mut().insert("Allow", ALLOW.parse()?);
            Ok(r)
        }
    }
}
async fn handle(req: Request<Incoming>, store: Arc<Store>) -> Result<Response<Full<Bytes>>> {
    let path = req.uri().path().to_owned();
    let method = req.method().as_str().to_owned();
    if path == "/.well-known/caldav" || path == "/.well-known/carddav" {
        let mut r = response(301, Bytes::new(), "text/plain");
        r.headers_mut().insert("Location", "/dav/".parse()?);
        return Ok(r);
    }
    if method == "OPTIONS" {
        let mut r = response(200, Bytes::new(), "text/plain");
        r.headers_mut().insert("Allow", ALLOW.parse()?);
        return Ok(r);
    }
    let creds = req
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split_once(' '))
        .filter(|(kind, _)| kind.eq_ignore_ascii_case("Basic"))
        .and_then(|(_, s)| STANDARD.decode(s).ok())
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|s| {
            s.split_once(':')
                .map(|(u, p)| (u.to_owned(), p.as_bytes().to_vec()))
        });
    let principal = if let Some((login, password)) = creds {
        let s = store.clone();
        tokio::task::spawn_blocking(move || s.authenticate(&login, &password)).await??
    } else {
        None
    };
    let Some(p) = principal else {
        let mut r = response(401, Bytes::new(), "text/plain");
        r.headers_mut().insert(
            "WWW-Authenticate",
            "Basic realm=\"Mail Engine DAV\", charset=\"UTF-8\"".parse()?,
        );
        return Ok(r);
    };
    let headers = req.headers().clone();
    let body = tokio::time::timeout(
        Duration::from_secs(30),
        Limited::new(req.into_body(), format::MAX_RESOURCE).collect(),
    )
    .await
    .map_err(|_| reject(408, "request-timeout"))?
    .map_err(|_| reject(413, "request-too-large"))?
    .to_bytes();
    let s = store.clone();
    store
        .object_io(move |_| process(&s, &p, &method, &path, &headers, &body))
        .await
}
pub async fn serve(stream: TlsStream<TcpStream>, store: Arc<Store>) -> Result<()> {
    hyper::server::conn::http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(Duration::from_secs(15))
        .max_headers(64)
        .serve_connection(
            TokioIo::new(stream),
            service_fn(move |req: Request<Incoming>| {
                let store = store.clone();
                async move {
                    let kind = if req.uri().path().contains("addressbooks")
                        || req.uri().path().contains("addressbook-accounts")
                    {
                        Some("addressbook")
                    } else {
                        Some("calendar")
                    };
                    let method = match req.method().as_str() {
                        "OPTIONS" => "OPTIONS",
                        "PROPFIND" => "PROPFIND",
                        "REPORT" => "REPORT",
                        "GET" => "GET",
                        "PUT" => "PUT",
                        "DELETE" => "DELETE",
                        "PROPPATCH" => "PROPPATCH",
                        _ => "other",
                    };
                    let location = if req.uri().path().contains("principals") {
                        "principal"
                    } else if req.uri().path().contains("addressbooks")
                        || req.uri().path().contains("addressbook-accounts")
                    {
                        "addressbook"
                    } else if req.uri().path().contains("calendars") {
                        "calendar"
                    } else if ["/", "/dav/"].contains(&req.uri().path()) {
                        "root"
                    } else {
                        "other"
                    };
                    let result = handle(req, store).await;
                    tracing::debug!(
                        protocol = "dav",
                        method,
                        location,
                        status = result
                            .as_ref()
                            .map(|r| r.status().as_u16())
                            .unwrap_or_else(|e| e
                                .downcast_ref::<Failure>()
                                .map(|f| f.0)
                                .unwrap_or(500)),
                        "DAV request completed"
                    );
                    Ok::<_, Infallible>(match result {
                        Ok(r) => r,
                        Err(e) => {
                            tracing::debug!(
                                protocol = "dav",
                                outcome = "rejected",
                                reason = e
                                    .downcast_ref::<Failure>()
                                    .map(|f| f.1)
                                    .unwrap_or("operation-failed"),
                                "DAV operation unavailable or rejected"
                            );
                            error(e, kind)
                        }
                    })
                }
            }),
        )
        .await?;
    Ok(())
}
