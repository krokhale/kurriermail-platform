use super::{
    auth::Verified,
    error::{ApiError, ApiResult},
    http::Body,
    mail::state,
    store::Kernel,
};
use http_body_util::{BodyExt, StreamBody};
use hyper::{
    Response,
    body::{Bytes, Frame},
    header,
};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::{
    collections::BTreeSet,
    convert::Infallible,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use uuid::Uuid;
struct Options {
    types: BTreeSet<String>,
    close_after_state: bool,
    ping: u64,
}
fn options(query: Option<&str>) -> ApiResult<Options> {
    let mut types = [
        "Email".to_string(),
        "Mailbox".to_string(),
        "Thread".to_string(),
    ]
    .into_iter()
    .collect();
    let mut close_after_state = false;
    let mut ping = 30;
    let mut seen = BTreeSet::new();
    for (key, value) in url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
        if !seen.insert(key.to_string()) {
            return Err(ApiError::invalid());
        }
        match key.as_ref() {
            "types" => {
                if !value.is_empty() && value != "*" {
                    let selected = value
                        .split(',')
                        .map(str::to_string)
                        .collect::<BTreeSet<_>>();
                    if selected
                        .iter()
                        .any(|s| !matches!(s.as_str(), "Email" | "Mailbox" | "Thread"))
                    {
                        return Err(ApiError::invalid());
                    }
                    types = selected;
                }
            }
            "closeafter" => match value.as_ref() {
                "" | "no" => close_after_state = false,
                "state" => close_after_state = true,
                _ => return Err(ApiError::invalid()),
            },
            "ping" => {
                if !value.is_empty() {
                    ping = value.parse::<u64>().map_err(|_| ApiError::invalid())?;
                    if ping > 0 {
                        ping = ping.clamp(1, 300);
                    }
                }
            }
            _ => return Err(ApiError::invalid()),
        }
    }
    Ok(Options {
        types,
        close_after_state,
        ping,
    })
}
struct Snapshot {
    changed: Value,
    access: String,
}
fn frame(event: &str, data: &Value, id: Option<&str>) -> Result<Frame<Bytes>, Infallible> {
    let id = id.map(|id| format!("id: {id}\n")).unwrap_or_default();
    Ok(Frame::data(Bytes::from(format!(
        "{id}event: {event}\ndata: {data}\n\n"
    ))))
}
impl Kernel {
    async fn event_snapshot(
        &self,
        verified: &Verified,
        types: &BTreeSet<String>,
    ) -> ApiResult<Snapshot> {
        let actor = self.actor(verified).await?;
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "SELECT id FROM engine_tenants WHERE id=$1 AND application=$2 AND active FOR SHARE",
        )
        .bind(actor.tenant)
        .bind(&self.application)
        .fetch_one(&mut *tx)
        .await?;
        let member=sqlx::query("SELECT m.version AS member_version,p.version AS principal_version,t.version AS tenant_version FROM engine_members m JOIN engine_principals p ON p.id=m.principal_id JOIN engine_tenants t ON t.id=m.tenant_id WHERE m.tenant_id=$1 AND m.principal_id=$2 AND t.application=$3 AND m.active AND p.active AND t.active FOR SHARE OF m,p,t").bind(actor.tenant).bind(actor.principal).bind(&self.application).fetch_one(&mut *tx).await?;
        let rows=sqlx::query("SELECT a.id,a.version AS account_version,g.version AS grant_version FROM engine_accounts a JOIN engine_grants g ON g.account_id=a.id WHERE g.tenant_id=$1 AND g.principal_id=$2 AND g.can_read AND a.active ORDER BY a.id FOR SHARE OF a,g").bind(actor.tenant).bind(actor.principal).fetch_all(&mut *tx).await?;
        let mut changed = Map::new();
        let mut visibility = Vec::new();
        for row in rows {
            let account: Uuid = row.get("id");
            visibility.push(json!([
                account,
                row.get::<i64, _>("account_version"),
                row.get::<i64, _>("grant_version")
            ]));
            let states=sqlx::query("SELECT object_type,max(state) AS state FROM engine_changes WHERE account_id=$1 AND object_type IN ('Email','Mailbox','Thread') GROUP BY object_type").bind(account).fetch_all(&mut *tx).await?;
            let mut map = Map::new();
            for kind in types {
                let at = states
                    .iter()
                    .find(|r| r.get::<String, _>("object_type") == *kind)
                    .map_or(0, |r| r.get::<i64, _>("state"));
                map.insert(kind.clone(), json!(state(account, kind, at)));
            }
            changed.insert(account.to_string(), Value::Object(map));
        }
        let access = format!(
            "{:x}",
            Sha256::digest(
                serde_json::to_vec(&json!([
                    member.get::<i64, _>("member_version"),
                    member.get::<i64, _>("principal_version"),
                    member.get::<i64, _>("tenant_version"),
                    visibility
                ]))
                .map_err(|_| ApiError::unavailable())?
            )
        );
        tx.commit().await?;
        Ok(Snapshot {
            changed: Value::Object(changed),
            access,
        })
    }
    pub async fn event_stream(
        &self,
        verified: Verified,
        query: Option<&str>,
    ) -> ApiResult<Response<Body>> {
        let permit = self
            .event_slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| ApiError {
                status: 429,
                code: "rateLimited",
            })?;
        let options = options(query)?;
        let initial = self.event_snapshot(&verified, &options.types).await?;
        let kernel = self.clone();
        let (sender, receiver) = mpsc::channel::<Result<Frame<Bytes>, Infallible>>(4);
        let expires = UNIX_EPOCH
            .checked_add(Duration::from_secs((verified.claims.exp + 5).max(0) as u64))
            .ok_or_else(ApiError::unauthenticated)?;
        let remaining = expires
            .duration_since(SystemTime::now())
            .map_err(|_| ApiError::unauthenticated())?;
        tokio::spawn(async move {
            let _permit = permit;
            let started = Instant::now();
            let diagnostic = Uuid::new_v4();
            let mut snapshot = initial;
            let mut last_sent = Instant::now();
            let mut first = true;
            let mut interval = tokio::time::interval(Duration::from_secs(1));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let deadline = tokio::time::sleep(remaining);
            tokio::pin!(deadline);
            let reason = loop {
                if first {
                    let id = format!("{:x}", Sha256::digest(snapshot.changed.to_string()));
                    let data = json!({"@type":"StateChange","changed":snapshot.changed});
                    if sender.try_send(frame("state", &data, Some(&id))).is_err() {
                        break "backpressure";
                    }
                    first = false;
                    last_sent = Instant::now();
                    if options.close_after_state {
                        break "stateDelivered";
                    }
                }
                tokio::select! {_=sender.closed()=>break "clientClosed",_=&mut deadline=>break "expired",_=interval.tick()=>{}}
                let next = match kernel.event_snapshot(&verified, &options.types).await {
                    Ok(value) => value,
                    Err(error) => {
                        break if error.status < 500 {
                            "revoked"
                        } else {
                            "unavailable"
                        };
                    }
                };
                if next.access != snapshot.access {
                    break "accessChanged";
                }
                if next.changed != snapshot.changed {
                    snapshot = next;
                    first = true;
                    continue;
                }
                if options.ping > 0 && last_sent.elapsed() >= Duration::from_secs(options.ping) {
                    if sender
                        .try_send(frame("ping", &json!({"interval":options.ping}), None))
                        .is_err()
                    {
                        break "backpressure";
                    }
                    last_sent = Instant::now();
                }
            };
            if reason == "unavailable" {
                tracing::error!(event="engine.events.closed",outcome="failed",code=reason,duration_ms=started.elapsed().as_millis() as u64,diagnostic=%diagnostic);
            } else {
                tracing::info!(event="engine.events.closed",outcome="succeeded",code=reason,duration_ms=started.elapsed().as_millis() as u64,diagnostic=%diagnostic);
            }
        });
        let body = StreamBody::new(ReceiverStream::new(receiver)).boxed_unsync();
        let mut response = Response::new(body);
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("text/event-stream"),
        );
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("no-store"),
        );
        response
            .headers_mut()
            .insert("X-Accel-Buffering", header::HeaderValue::from_static("no"));
        Ok(response)
    }
}
