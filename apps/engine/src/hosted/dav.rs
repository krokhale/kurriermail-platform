//! Hosted DAV preview shares RFC parsers and canonical blobs with future native adapters.
use super::{
    dav_content,
    error::{ApiError, ApiResult},
    models::{self, input},
    store::{Actor, Kernel},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction, postgres::PgRow};
use std::collections::BTreeMap;
use uuid::Uuid;
type Tx<'a> = Transaction<'a, Postgres>;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NewCollection {
    kind: String,
    name: String,
    time_zone: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rename {
    name: String,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Grant {
    pub read: bool,
    pub modify: bool,
}
#[derive(Default)]
pub(super) struct Conditions {
    pub matching: Option<String>,
    pub absent: Option<String>,
}
fn precondition() -> ApiError {
    ApiError {
        status: 412,
        code: "preconditionFailed",
    }
}
fn tag(id: Uuid) -> String {
    format!("\"{id}\"")
}
fn collection_tag(row: &PgRow) -> String {
    format!(
        "\"{}-{}\"",
        row.get::<Uuid, _>("id"),
        row.get::<i64, _>("version")
    )
}
fn state(id: Uuid, n: i64) -> String {
    URL_SAFE_NO_PAD.encode(format!("dav1:{id}:{n}"))
}
fn from_state(id: Uuid, s: &str) -> ApiResult<i64> {
    let bytes = URL_SAFE_NO_PAD.decode(s).map_err(|_| ApiError::invalid())?;
    let text = std::str::from_utf8(&bytes).map_err(|_| ApiError::invalid())?;
    let prefix = format!("dav1:{id}:");
    let n = text
        .strip_prefix(&prefix)
        .ok_or_else(ApiError::invalid)?
        .parse()
        .map_err(|_| ApiError::invalid())?;
    if n < 0 {
        return Err(ApiError::invalid());
    }
    Ok(n)
}
fn query(q: Option<&str>, allowed: &[&str]) -> ApiResult<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for (k, v) in url::form_urlencoded::parse(q.unwrap_or_default().as_bytes()) {
        if !allowed.contains(&k.as_ref()) || out.insert(k.into_owned(), v.into_owned()).is_some() {
            return Err(ApiError::invalid());
        }
    }
    Ok(out)
}
fn page(q: &BTreeMap<String, String>, default: i64, max: i64) -> ApiResult<(i64, Uuid)> {
    let limit = q
        .get("limit")
        .map(|s| s.parse().map_err(|_| ApiError::invalid()))
        .transpose()?
        .unwrap_or(default);
    if !(1..=max).contains(&limit) {
        return Err(ApiError::invalid());
    }
    let cursor = q
        .get("cursor")
        .map(|s| models::uuid(s))
        .transpose()?
        .unwrap_or(Uuid::nil());
    Ok((limit, cursor))
}
fn collection(row: &PgRow) -> Value {
    json!({"id":row.get::<Uuid,_>("id"),"kind":row.get::<String,_>("kind"),"name":row.get::<String,_>("name"),"timeZone":row.get::<Option<String>,_>("time_zone"),"state":state(row.get("id"),row.get("change_state")),"etag":collection_tag(row),"myRights":{"read":true,"modify":row.get::<bool,_>("can_modify")}})
}
fn object(row: &PgRow, kind: &str) -> Value {
    let mut value: Value = row.get("summary");
    value["id"] = json!(row.get::<Uuid, _>("id"));
    value["uid"] = json!(row.get::<String, _>("uid"));
    value["name"] = json!(row.get::<String, _>("name"));
    value["etag"] = json!(tag(row.get("etag")));
    value["kind"] = json!(kind);
    value
}
fn check_conditions(c: &Conditions, existing: Option<&str>) -> ApiResult<()> {
    match (&c.matching, &c.absent, existing) {
        (None, Some(s), None) if s == "*" => Ok(()),
        (Some(s), None, Some(etag)) if s == etag => Ok(()),
        _ => Err(precondition()),
    }
}
impl Kernel {
    pub(super) async fn management_dav_read(
        &self,
        parts: &[&str],
        q: Option<&str>,
    ) -> ApiResult<Value> {
        let q = query(q, &["limit", "cursor"])?;
        let (limit, cursor) = page(&q, 50, 100)?;
        let mut tx = self.pool.begin().await?;
        let tenant = models::uuid(parts[2])?;
        self.tenant(&mut tx, tenant).await?;
        let rows=match parts {
            ["v1","tenants",_,"collections"]=>sqlx::query("SELECT id AS sort_id,jsonb_build_object('id',id,'tenantId',tenant_id,'kind',kind,'name',name,'timeZone',time_zone,'version',version) AS resource FROM engine_dav_collections WHERE tenant_id=$1 AND id>$2 ORDER BY id LIMIT $3").bind(tenant).bind(cursor).bind(limit+1).fetch_all(&mut *tx).await?,
            ["v1","tenants",_,"collections",c,"grants"]=> {
                let c=models::uuid(c)?;sqlx::query("SELECT id FROM engine_dav_collections WHERE id=$1 AND tenant_id=$2").bind(c).bind(tenant).fetch_one(&mut *tx).await?;
                sqlx::query("SELECT principal_id AS sort_id,jsonb_build_object('id',principal_id,'principalId',principal_id,'collectionId',collection_id,'tenantId',tenant_id,'read',can_read,'modify',can_modify,'version',version) AS resource FROM engine_dav_grants WHERE collection_id=$1 AND tenant_id=$2 AND principal_id>$3 ORDER BY principal_id LIMIT $4").bind(c).bind(tenant).bind(cursor).bind(limit+1).fetch_all(&mut *tx).await?
            },_=>return Err(ApiError::not_found())
        };
        let more = rows.len() > limit as usize;
        let rows = &rows[..rows.len().min(limit as usize)];
        let value = json!({"list":rows.iter().map(|r|r.get::<Value,_>("resource")).collect::<Vec<_>>(),"nextCursor":if more{rows.last().map(|r|r.get::<Uuid,_>("sort_id"))}else{None}});
        tx.commit().await?;
        Ok(value)
    }
    async fn lock_dav_member(&self, tx: &mut Tx<'_>, actor: &Actor, write: bool) -> ApiResult<()> {
        let sql = if write {
            "SELECT id FROM engine_tenants WHERE id=$1 AND application=$2 AND active FOR UPDATE"
        } else {
            "SELECT id FROM engine_tenants WHERE id=$1 AND application=$2 AND active FOR SHARE"
        };
        sqlx::query(sql)
            .bind(actor.tenant)
            .bind(&self.application)
            .fetch_one(&mut **tx)
            .await?;
        sqlx::query("SELECT m.principal_id FROM engine_members m JOIN engine_principals p ON p.id=m.principal_id WHERE m.tenant_id=$1 AND m.principal_id=$2 AND m.active AND p.active AND p.application=$3 FOR SHARE OF m,p").bind(actor.tenant).bind(actor.principal).bind(&self.application).fetch_optional(&mut **tx).await?.ok_or_else(ApiError::forbidden)?;
        Ok(())
    }
    async fn lock_dav(
        &self,
        tx: &mut Tx<'_>,
        actor: &Actor,
        id: Uuid,
        write: bool,
    ) -> ApiResult<PgRow> {
        self.lock_dav_member(tx, actor, write).await?;
        let row=sqlx::query("SELECT c.*,g.can_modify FROM engine_dav_collections c JOIN engine_dav_grants g ON g.collection_id=c.id AND g.tenant_id=c.tenant_id WHERE c.id=$1 AND c.tenant_id=$2 AND g.principal_id=$3 AND g.can_read FOR SHARE OF c,g").bind(id).bind(actor.tenant).bind(actor.principal).fetch_optional(&mut **tx).await?.ok_or_else(ApiError::not_found)?;
        if write && !row.get::<bool, _>("can_modify") {
            return Err(ApiError::forbidden());
        }
        Ok(row)
    }
    async fn dav_blob(&self, hash: String) -> ApiResult<Vec<u8>> {
        let permit = self
            .object_slots
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| ApiError::unavailable())?;
        let blobs = self.blobs.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            blobs
                .load(&hash)
                .map_err(|_| ApiError::unavailable())?
                .ok_or_else(ApiError::unavailable)
        })
        .await
        .map_err(|_| ApiError::unavailable())?
    }
    async fn dav_change(
        tx: &mut Tx<'_>,
        collection: Uuid,
        id: Uuid,
        etag: Option<Uuid>,
        deleted: bool,
    ) -> ApiResult<i64> {
        let n:i64=sqlx::query_scalar("UPDATE engine_dav_collections SET change_state=change_state+1 WHERE id=$1 RETURNING change_state").bind(collection).fetch_one(&mut **tx).await?;
        sqlx::query("INSERT INTO engine_dav_changes(collection_id,state,object_id,etag,deleted) VALUES($1,$2,$3,$4,$5)").bind(collection).bind(n).bind(id).bind(etag).bind(deleted).execute(&mut **tx).await?;
        Ok(n)
    }
    pub(super) async fn dav_request(
        &self,
        actor: &Actor,
        method: &str,
        target: (&str, Option<&str>),
        conditions: Conditions,
        body: Value,
        origin: &str,
    ) -> ApiResult<(u16, Value)> {
        let (path, q) = target;
        let parts = path.trim_start_matches('/').split('/').collect::<Vec<_>>();
        match parts.as_slice() {
            ["dav", "v1", "session"] if method == "GET" => {
                query(q, &[])?;
                let mut tx = self.pool.begin().await?;
                self.lock_dav_member(&mut tx, actor, false).await?;
                tx.commit().await?;
                Ok((
                    200,
                    json!({"capabilities":{"contacts":true,"calendar":true,"changes":true,"recurrenceQuery":true,"events":false,"scheduling":false,"nativeDav":false},"collectionsUrl":format!("{origin}/dav/v1/collections")}),
                ))
            }
            ["dav", "v1", "collections"] if method == "GET" => {
                Ok((200, self.dav_collections(actor, q).await?))
            }
            ["dav", "v1", "collections", id] => {
                query(q, &[])?;
                let id = models::uuid(id)?;
                match method {
                    "PUT" => self
                        .dav_create_collection(actor, id, conditions, body)
                        .await
                        .map(|v| (201, v)),
                    "GET" | "PATCH" => {
                        let mut tx = self.pool.begin().await?;
                        let mut row = self.lock_dav(&mut tx, actor, id, method == "PATCH").await?;
                        if method == "PATCH" {
                            check_conditions(&conditions, Some(&collection_tag(&row)))?;
                            let input: Rename = input(&body)?;
                            models::text(&input.name, 256)?;
                            sqlx::query("UPDATE engine_dav_collections SET name=$1,version=version+1 WHERE id=$2").bind(input.name).bind(id).execute(&mut *tx).await?;
                            self.record_mail_audit(&mut tx, actor, "dav.collection.update", id)
                                .await?;
                            row = self.lock_dav(&mut tx, actor, id, true).await?;
                        }
                        let value = json!({"collection":collection(&row)});
                        tx.commit().await?;
                        Ok((200, value))
                    }
                    _ => Err(ApiError::not_found()),
                }
            }
            ["dav", "v1", "collections", c, "objects"] if method == "GET" => {
                Ok((200, self.dav_objects(actor, models::uuid(c)?, q).await?))
            }
            ["dav", "v1", "collections", c, "changes"] if method == "GET" => {
                Ok((200, self.dav_changes(actor, models::uuid(c)?, q).await?))
            }
            ["dav", "v1", "collections", c, "objects", id] => {
                query(q, &[])?;
                self.dav_object(
                    actor,
                    models::uuid(c)?,
                    models::uuid(id)?,
                    method,
                    conditions,
                    body,
                )
                .await
            }
            _ => Err(ApiError::not_found()),
        }
    }
    async fn dav_collections(&self, actor: &Actor, q: Option<&str>) -> ApiResult<Value> {
        let q = query(q, &["kind", "limit", "cursor"])?;
        let (limit, cursor) = page(&q, 50, 100)?;
        let kind = q.get("kind");
        if kind.is_some_and(|s| !matches!(s.as_str(), "calendar" | "addressbook")) {
            return Err(ApiError::invalid());
        }
        let mut tx = self.pool.begin().await?;
        self.lock_dav_member(&mut tx, actor, false).await?;
        let rows=sqlx::query("SELECT c.*,g.can_modify FROM engine_dav_collections c JOIN engine_dav_grants g ON g.collection_id=c.id WHERE c.tenant_id=$1 AND g.principal_id=$2 AND g.can_read AND c.id>$3 AND ($4::text IS NULL OR c.kind=$4) ORDER BY c.id LIMIT $5").bind(actor.tenant).bind(actor.principal).bind(cursor).bind(kind).bind(limit+1).fetch_all(&mut *tx).await?;
        let more = rows.len() > limit as usize;
        let rows = &rows[..rows.len().min(limit as usize)];
        let value = json!({"list":rows.iter().map(collection).collect::<Vec<_>>(),"nextCursor":if more{rows.last().map(|r|r.get::<Uuid,_>("id"))}else{None}});
        tx.commit().await?;
        Ok(value)
    }
    async fn dav_create_collection(
        &self,
        actor: &Actor,
        id: Uuid,
        conditions: Conditions,
        body: Value,
    ) -> ApiResult<Value> {
        check_conditions(&conditions, None)?;
        let input: NewCollection = input(&body)?;
        models::text(&input.name, 256)?;
        if !matches!(input.kind.as_str(), "calendar" | "addressbook")
            || input.kind == "addressbook" && input.time_zone.is_some()
        {
            return Err(ApiError::invalid());
        }
        let zone = if input.kind == "calendar" {
            let zone = input.time_zone.unwrap_or_else(|| "UTC".into());
            zone.parse::<chrono_tz::Tz>()
                .map_err(|_| dav_content::invalid())?;
            Some(zone)
        } else {
            None
        };
        let mut tx = self.pool.begin().await?;
        self.lock_dav_member(&mut tx, actor, true).await?;
        let existing = sqlx::query("SELECT id FROM engine_dav_collections WHERE id=$1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
        if existing.is_some() {
            return Err(precondition());
        }
        sqlx::query("INSERT INTO engine_dav_collections(id,tenant_id,kind,name,time_zone,creator_id) VALUES($1,$2,$3,$4,$5,$6)").bind(id).bind(actor.tenant).bind(input.kind).bind(input.name).bind(zone).bind(actor.principal).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO engine_dav_grants(collection_id,tenant_id,principal_id,can_read,can_modify) VALUES($1,$2,$3,true,true)").bind(id).bind(actor.tenant).bind(actor.principal).execute(&mut *tx).await?;
        self.record_mail_audit(&mut tx, actor, "dav.collection.create", id)
            .await?;
        let row = self.lock_dav(&mut tx, actor, id, true).await?;
        let value = json!({"collection":collection(&row)});
        tx.commit().await?;
        Ok(value)
    }
    async fn dav_objects(&self, actor: &Actor, id: Uuid, q: Option<&str>) -> ApiResult<Value> {
        let q = query(q, &["limit", "cursor", "start", "end"])?;
        let (limit, cursor) = page(&q, 50, 100)?;
        let window = match (q.get("start"), q.get("end")) {
            (None, None) => None,
            (Some(a), Some(b)) => {
                let parse = |s: &str| {
                    DateTime::parse_from_rfc3339(s)
                        .ok()
                        .filter(|d| d.offset().local_minus_utc() == 0)
                        .map(|d| d.with_timezone(&Utc))
                        .ok_or_else(ApiError::invalid)
                };
                let (a, b) = (parse(a)?, parse(b)?);
                if b <= a || b - a > chrono::Duration::days(366) {
                    return Err(ApiError::invalid());
                }
                Some((a, b))
            }
            _ => return Err(ApiError::invalid()),
        };
        let mut tx = self.pool.begin().await?;
        let c = self.lock_dav(&mut tx, actor, id, false).await?;
        let kind: String = c.get("kind");
        let context: String = c
            .get::<Option<String>, _>("time_zone")
            .unwrap_or_else(|| "UTC".into());
        if window.is_some() && kind != "calendar" {
            return Err(ApiError::invalid());
        }
        let rows=sqlx::query("SELECT * FROM engine_dav_objects WHERE collection_id=$1 AND id>$2 AND NOT deleted ORDER BY id LIMIT $3").bind(id).bind(cursor).bind(limit+1).fetch_all(&mut *tx).await?;
        let more = rows.len() > limit as usize;
        let rows = &rows[..rows.len().min(limit as usize)];
        let mut list = Vec::new();
        let mut count = 0;
        for row in rows {
            let mut value = object(row, &kind);
            if let Some((a, b)) = window {
                let raw = self.dav_blob(row.get("blob_hash")).await?;
                let permit = self
                    .object_slots
                    .clone()
                    .acquire_owned()
                    .await
                    .map_err(|_| ApiError::unavailable())?;
                let zone = context.clone();
                let found = tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    dav_content::occurrences(&raw, a, b, &zone)
                })
                .await
                .map_err(|_| ApiError::unavailable())??;
                count += found.len();
                if count > 2000 {
                    return Err(ApiError {
                        status: 400,
                        code: "tooManyOccurrences",
                    });
                }
                if found.is_empty() {
                    continue;
                }
                value["occurrences"] = json!(found);
            }
            list.push(value);
        }
        let value = json!({"collectionId":id,"state":state(id,c.get("change_state")),"list":list,"nextCursor":if more{rows.last().map(|r|r.get::<Uuid,_>("id"))}else{None}});
        tx.commit().await?;
        Ok(value)
    }
    async fn dav_changes(&self, actor: &Actor, id: Uuid, q: Option<&str>) -> ApiResult<Value> {
        let q = query(q, &["sinceState", "limit"])?;
        let (limit, _) = page(&q, 100, 1000)?;
        let since = from_state(id, q.get("sinceState").ok_or_else(ApiError::invalid)?)?;
        let mut tx = self.pool.begin().await?;
        let c = self.lock_dav(&mut tx, actor, id, false).await?;
        let current: i64 = c.get("change_state");
        if since > current {
            return Err(ApiError::invalid());
        }
        let rows=sqlx::query("SELECT state,object_id,etag,deleted FROM engine_dav_changes WHERE collection_id=$1 AND state>$2 ORDER BY state LIMIT $3").bind(id).bind(since).bind(limit+1).fetch_all(&mut *tx).await?;
        let more = rows.len() > limit as usize;
        let rows = &rows[..rows.len().min(limit as usize)];
        let after = if more {
            rows.last().map(|r| r.get("state")).unwrap_or(since)
        } else {
            current
        };
        let mut final_changes = BTreeMap::new();
        for r in rows {
            final_changes.insert(
                r.get::<Uuid, _>("object_id"),
                (
                    r.get::<bool, _>("deleted"),
                    r.get::<Option<Uuid>, _>("etag"),
                ),
            );
        }
        let changed = final_changes
            .iter()
            .filter(|(_, (deleted, _))| !*deleted)
            .map(|(id, (_, etag))| json!({"id":id,"etag":etag.map(tag)}))
            .collect::<Vec<_>>();
        let deleted = final_changes
            .iter()
            .filter(|(_, (deleted, _))| *deleted)
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        let result = json!({"collectionId":id,"oldState":state(id,since),"newState":state(id,after),"hasMoreChanges":more,"changed":changed,"deleted":deleted});
        tx.commit().await?;
        Ok(result)
    }
    async fn dav_object(
        &self,
        actor: &Actor,
        cid: Uuid,
        id: Uuid,
        method: &str,
        conditions: Conditions,
        body: Value,
    ) -> ApiResult<(u16, Value)> {
        if !matches!(method, "GET" | "PUT" | "PATCH" | "DELETE") {
            return Err(ApiError::not_found());
        }
        let mut tx = self.pool.begin().await?;
        let c = self.lock_dav(&mut tx, actor, cid, method != "GET").await?;
        let kind: String = c.get("kind");
        let context = c
            .get::<Option<String>, _>("time_zone")
            .unwrap_or_else(|| "UTC".into());
        let row = sqlx::query(
            "SELECT * FROM engine_dav_objects WHERE collection_id=$1 AND id=$2 AND NOT deleted",
        )
        .bind(cid)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let existing = row.as_ref().map(|r| tag(r.get("etag")));
        if method == "GET" {
            let r = row.ok_or_else(ApiError::not_found)?;
            let mut value = object(&r, &kind);
            let bytes = self.dav_blob(r.get("blob_hash")).await?;
            value["data"] = json!(String::from_utf8(bytes).map_err(|_| ApiError::unavailable())?);
            tx.commit().await?;
            return Ok((200, json!({"object":value})));
        }
        if method != "PUT" && row.is_none() {
            return Err(ApiError::not_found());
        }
        check_conditions(&conditions, existing.as_deref())?;
        if method == "DELETE" {
            sqlx::query(
                "UPDATE engine_dav_objects SET deleted=true WHERE collection_id=$1 AND id=$2",
            )
            .bind(cid)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            let n = Self::dav_change(&mut tx, cid, id, None, true).await?;
            self.record_mail_audit(&mut tx, actor, "dav.object.delete", id)
                .await?;
            tx.commit().await?;
            return Ok((200, json!({"deleted":true,"id":id,"state":state(cid,n)})));
        }
        let old = if let Some(row) = &row {
            Some(self.dav_blob(row.get("blob_hash")).await?)
        } else {
            None
        };
        // Expensive RFC parsing and object work precede the actual guarded write.
        tx.commit().await?;
        let permit = self
            .object_slots
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| ApiError::unavailable())?;
        let typed_kind = kind.clone();
        let patch = method == "PATCH";
        let (bytes, uid, summary) = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            dav_content::write(&body, old.as_deref(), id, &typed_kind, &context, patch)
        })
        .await
        .map_err(|_| ApiError::unavailable())??;
        let hash = self.put_bytes(bytes).await?;
        let mut tx = self.pool.begin().await?;
        self.lock_dav(&mut tx, actor, cid, true).await?;
        let current =
            sqlx::query("SELECT * FROM engine_dav_objects WHERE collection_id=$1 AND id=$2")
                .bind(cid)
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?;
        let actual = current
            .as_ref()
            .filter(|r| !r.get::<bool, _>("deleted"))
            .map(|r| tag(r.get("etag")));
        check_conditions(&conditions, actual.as_deref())?;
        if current
            .as_ref()
            .is_some_and(|r| r.get::<String, _>("uid") != uid)
        {
            return Err(ApiError::conflict());
        }
        let etag = Uuid::new_v4();
        let name = format!("{id}.{}", if kind == "calendar" { "ics" } else { "vcf" });
        sqlx::query("INSERT INTO engine_dav_objects(id,collection_id,name,uid,blob_hash,etag,summary) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(collection_id,id) DO UPDATE SET blob_hash=EXCLUDED.blob_hash,etag=EXCLUDED.etag,summary=EXCLUDED.summary,deleted=false").bind(id).bind(cid).bind(name).bind(uid).bind(hash).bind(etag).bind(summary).execute(&mut *tx).await?;
        let n = Self::dav_change(&mut tx, cid, id, Some(etag), false).await?;
        self.record_mail_audit(&mut tx, actor, "dav.object.write", id)
            .await?;
        let saved =
            sqlx::query("SELECT * FROM engine_dav_objects WHERE collection_id=$1 AND id=$2")
                .bind(cid)
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
        let value = json!({"object":object(&saved,&kind),"state":state(cid,n)});
        tx.commit().await?;
        Ok((if existing.is_none() { 201 } else { 200 }, value))
    }
}
