use super::{
    auth::{TokenKind, Verified},
    error::{ApiError, ApiResult},
    models::*,
};
use argon2::{
    Argon2,
    password_hash::{PasswordHasher, SaltString},
};
use rand::rngs::OsRng;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Row, Transaction, postgres::PgPoolOptions};
use std::{sync::Arc, time::Duration};
use uuid::Uuid;

#[derive(Clone)]
pub struct Kernel {
    pub pool: PgPool,
    pub application: String,
    pub blobs: Arc<dyn crate::object::ObjectStore>,
    pub object_slots: Arc<tokio::sync::Semaphore>,
    pub transfer_slots: Arc<tokio::sync::Semaphore>,
    pub event_slots: Arc<tokio::sync::Semaphore>,
    pub auth_slots: Arc<tokio::sync::Semaphore>,
    pub(super) provider: Option<Arc<super::provider::BoundProvider>>,
}
#[derive(Clone)]
pub struct Actor {
    pub principal: Uuid,
    pub tenant: Uuid,
    pub subject: String,
}
type Tx<'a> = Transaction<'a, Postgres>;
type ReadSelection = (
    &'static str,
    &'static str,
    &'static str,
    Option<Uuid>,
    Option<Uuid>,
    Option<(&'static str, String)>,
);
const TENANT: &str = "jsonb_build_object('id',id,'externalKey',external_key,'displayName',display_name,'active',active,'version',version)";
const PRINCIPAL: &str = "jsonb_build_object('id',id,'externalKey',external_key,'authIssuer',auth_issuer,'authSubject',auth_subject,'active',active,'version',version)";
const MEMBER: &str = "jsonb_build_object('id',principal_id,'tenantId',tenant_id,'principalId',principal_id,'active',active,'version',version)";
const ACCOUNT: &str = "jsonb_build_object('id',id,'tenantId',tenant_id,'externalKey',external_key,'displayName',display_name,'active',active,'version',version)";
const ADDRESS: &str = "jsonb_build_object('id',id,'tenantId',tenant_id,'accountId',account_id,'externalKey',external_key,'email',email,'active',active,'version',version)";
const CREDENTIAL: &str = "jsonb_build_object('id',id,'tenantId',tenant_id,'principalId',principal_id,'externalKey',external_key,'label',label,'protocols',protocols,'active',active,'version',version)";
const GRANT: &str = "jsonb_build_object('id',g.principal_id,'tenantId',g.tenant_id,'accountId',g.account_id,'principalId',g.principal_id,'read',g.can_read,'modify',g.can_modify,'version',g.version,'sendAsAddressIds',COALESCE((SELECT jsonb_agg(s.address_id ORDER BY s.address_id) FROM engine_send_as s WHERE s.account_id=g.account_id AND s.principal_id=g.principal_id),'[]'::jsonb))";

enum Mutation {
    Tenant(String, TenantInput),
    Principal(String, PrincipalInput),
    Member(Uuid, Uuid, MemberInput),
    Account(Uuid, String, AccountInput),
    Address(Uuid, String, AddressInput),
    Grant(Uuid, Uuid, Uuid, GrantInput),
    DavGrant(Uuid, Uuid, Uuid, super::dav::Grant),
    Credential(Uuid, String, CredentialInput),
    Revoke(Uuid, Uuid),
}
fn prepare(method: &str, path: &str, body: &Value) -> ApiResult<(Mutation, Value)> {
    let parts: Vec<_> = path.trim_start_matches('/').split('/').collect();
    let pair = match parts.as_slice() {
        ["v1", "tenants", key] if method == "PUT" => {
            external(key)?;
            let v: TenantInput = input(body)?;
            text(&v.display_name, 256)?;
            (Mutation::Tenant(key.to_string(), v), body.clone())
        }
        ["v1", "principals", key] if method == "PUT" => {
            external(key)?;
            let v: PrincipalInput = input(body)?;
            text(&v.auth_issuer, 512)?;
            text(&v.auth_subject, 256)?;
            (Mutation::Principal(key.to_string(), v), body.clone())
        }
        ["v1", "tenants", tenant, "members", principal] if method == "PUT" => (
            Mutation::Member(uuid(tenant)?, uuid(principal)?, input(body)?),
            body.clone(),
        ),
        ["v1", "tenants", tenant, "accounts", key] if method == "PUT" => {
            external(key)?;
            let v: AccountInput = input(body)?;
            text(&v.display_name, 256)?;
            (
                Mutation::Account(uuid(tenant)?, key.to_string(), v),
                body.clone(),
            )
        }
        ["v1", "tenants", tenant, "addresses", key] if method == "PUT" => {
            external(key)?;
            let mut v: AddressInput = input(body)?;
            v.email = v.email.to_ascii_lowercase();
            text(&v.email, 254)?;
            let (local, domain) = v.email.split_once('@').ok_or_else(ApiError::invalid)?;
            if local.is_empty()
                || domain.is_empty()
                || !v.email.is_ascii()
                || v.email.chars().any(char::is_whitespace)
                || domain.contains('@')
            {
                return Err(ApiError::invalid());
            }
            let canonical = serde_json::to_value(&v).map_err(|_| ApiError::invalid())?;
            (
                Mutation::Address(uuid(tenant)?, key.to_string(), v),
                canonical,
            )
        }
        [
            "v1",
            "tenants",
            tenant,
            "accounts",
            account,
            "grants",
            principal,
        ] if method == "PUT" => {
            let mut v: GrantInput = input(body)?;
            if v.modify && !v.read
                || !v.read && !v.send_as_address_ids.is_empty()
                || v.send_as_address_ids.len() > 100
            {
                return Err(ApiError::invalid());
            }
            v.send_as_address_ids.sort();
            if v.send_as_address_ids.windows(2).any(|w| w[0] == w[1]) {
                return Err(ApiError::invalid());
            }
            let canonical = serde_json::to_value(&v).map_err(|_| ApiError::invalid())?;
            (
                Mutation::Grant(uuid(tenant)?, uuid(account)?, uuid(principal)?, v),
                canonical,
            )
        }
        ["v1", "tenants", tenant, "credentials", key] if method == "PUT" => {
            external(key)?;
            let mut v: CredentialInput = input(body)?;
            text(&v.label, 128)?;
            if v.secret.len() < 32
                || v.secret.len() > 256
                || !v
                    .secret
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
                || v.protocols.is_empty()
                || v.protocols.len() > 3
                || v.protocols
                    .iter()
                    .any(|s| !matches!(s.as_str(), "imap" | "smtp" | "dav"))
            {
                return Err(ApiError::invalid());
            }
            v.protocols.sort();
            if v.protocols.windows(2).any(|w| w[0] == w[1]) {
                return Err(ApiError::invalid());
            }
            let canonical = serde_json::to_value(&v).map_err(|_| ApiError::invalid())?;
            (
                Mutation::Credential(uuid(tenant)?, key.to_string(), v),
                canonical,
            )
        }
        [
            "v1",
            "tenants",
            tenant,
            "collections",
            collection,
            "grants",
            principal,
        ] if method == "PUT" => {
            let v: super::dav::Grant = input(body)?;
            if v.modify && !v.read {
                return Err(ApiError::invalid());
            }
            (
                Mutation::DavGrant(uuid(tenant)?, uuid(collection)?, uuid(principal)?, v),
                body.clone(),
            )
        }
        ["v1", "tenants", tenant, "credentials", credential, "revoke"] if method == "POST" => {
            if body != &json!({}) {
                return Err(ApiError::invalid());
            }
            (
                Mutation::Revoke(uuid(tenant)?, uuid(credential)?),
                body.clone(),
            )
        }
        _ => return Err(ApiError::not_found()),
    };
    Ok(pair)
}
impl Kernel {
    pub async fn connect(
        url: &str,
        application: String,
        blobs: Arc<dyn crate::blob::BlobStorage>,
        storage_identity: String,
    ) -> ApiResult<Self> {
        Self::connect_objects(
            url,
            application,
            Arc::new(crate::object::BlockingObjects(blobs)),
            storage_identity,
        )
        .await
    }
    pub async fn connect_objects(
        url: &str,
        application: String,
        blobs: Arc<dyn crate::object::ObjectStore>,
        storage_identity: String,
    ) -> ApiResult<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(12)
            .acquire_timeout(Duration::from_secs(5))
            .connect(url)
            .await?;
        sqlx::migrate!()
            .run(&pool)
            .await
            .map_err(|_| ApiError::unavailable())?;
        sqlx::query("INSERT INTO engine_applications(id) VALUES($1) ON CONFLICT DO NOTHING")
            .bind(&application)
            .execute(&pool)
            .await?;
        sqlx::query("INSERT INTO engine_storage_configuration(application,identity) VALUES($1,$2) ON CONFLICT DO NOTHING").bind(&application).bind(&storage_identity).execute(&pool).await?;
        let actual: String = sqlx::query_scalar(
            "SELECT identity FROM engine_storage_configuration WHERE application=$1",
        )
        .bind(&application)
        .fetch_one(&pool)
        .await?;
        if actual != storage_identity {
            return Err(ApiError::conflict());
        }
        Ok(Self {
            pool,
            application,
            blobs,
            object_slots: Arc::new(tokio::sync::Semaphore::new(4)),
            transfer_slots: Arc::new(tokio::sync::Semaphore::new(4)),
            event_slots: Arc::new(tokio::sync::Semaphore::new(8)),
            auth_slots: Arc::new(tokio::sync::Semaphore::new(4)),
            provider: None,
        })
    }
    pub(super) async fn tenant(&self, tx: &mut Tx<'_>, tenant: Uuid) -> ApiResult<()> {
        sqlx::query("SELECT id FROM engine_tenants WHERE id=$1 AND application=$2 FOR UPDATE")
            .bind(tenant)
            .bind(&self.application)
            .fetch_one(&mut **tx)
            .await?;
        Ok(())
    }
    async fn principal(&self, tx: &mut Tx<'_>, principal: Uuid) -> ApiResult<()> {
        sqlx::query("SELECT id FROM engine_principals WHERE id=$1 AND application=$2")
            .bind(principal)
            .bind(&self.application)
            .fetch_one(&mut **tx)
            .await?;
        Ok(())
    }
    pub async fn actor(&self, verified: &Verified) -> ApiResult<Actor> {
        if verified.kind != TokenKind::Delegation {
            return Err(ApiError::unauthenticated());
        }
        let tenant = verified
            .claims
            .tenant_id
            .ok_or_else(ApiError::unauthenticated)?;
        let id:Uuid=sqlx::query_scalar("SELECT p.id FROM engine_principals p JOIN engine_members m ON m.principal_id=p.id JOIN engine_tenants t ON t.id=m.tenant_id WHERE p.application=$1 AND p.auth_issuer=$2 AND p.auth_subject=$3 AND p.active AND m.active AND t.active AND t.id=$4")
            .bind(&self.application).bind(&verified.claims.actor_issuer).bind(&verified.claims.sub).bind(tenant).fetch_optional(&self.pool).await?.ok_or_else(ApiError::forbidden)?;
        Ok(Actor {
            principal: id,
            tenant,
            subject: verified.claims.sub.clone(),
        })
    }
    pub async fn lock_account(
        &self,
        tx: &mut Tx<'_>,
        actor: &Actor,
        account: Uuid,
        modify: bool,
    ) -> ApiResult<()> {
        let tenant_lock = if modify {
            "SELECT id FROM engine_tenants WHERE id=$1 AND application=$2 AND active FOR UPDATE"
        } else {
            "SELECT id FROM engine_tenants WHERE id=$1 AND application=$2 AND active FOR SHARE"
        };
        sqlx::query(tenant_lock)
            .bind(actor.tenant)
            .bind(&self.application)
            .fetch_one(&mut **tx)
            .await?;
        let allowed:Option<bool>=sqlx::query_scalar("SELECT g.can_modify FROM engine_grants g JOIN engine_accounts a ON a.id=g.account_id JOIN engine_members m ON m.tenant_id=g.tenant_id AND m.principal_id=g.principal_id JOIN engine_principals p ON p.id=g.principal_id JOIN engine_tenants t ON t.id=g.tenant_id WHERE g.account_id=$1 AND g.principal_id=$2 AND g.tenant_id=$3 AND t.application=$4 AND g.can_read AND a.active AND m.active AND p.active AND t.active FOR SHARE OF g,a,m,p,t")
            .bind(account).bind(actor.principal).bind(actor.tenant).bind(&self.application).fetch_optional(&mut **tx).await?;
        match allowed {
            Some(can_modify) if !modify || can_modify => Ok(()),
            Some(_) => Err(ApiError::forbidden()),
            None => Err(ApiError::not_found()),
        }
    }
    pub async fn changes(
        tx: &mut Tx<'_>,
        account: Uuid,
        items: &[(&str, Uuid, &str)],
    ) -> ApiResult<i64> {
        let state:i64=sqlx::query_scalar("UPDATE engine_accounts SET change_state=change_state+1 WHERE id=$1 RETURNING change_state").bind(account).fetch_one(&mut **tx).await?;
        for (kind, id, change) in items {
            sqlx::query("INSERT INTO engine_changes(account_id,state,object_type,object_id,change_kind) VALUES($1,$2,$3,$4,$5)").bind(account).bind(state).bind(kind).bind(id).bind(change).execute(&mut **tx).await?;
        }
        Ok(state)
    }
    pub(super) async fn allocate_uid(
        tx: &mut Tx<'_>,
        account: Uuid,
        folder: Uuid,
    ) -> ApiResult<i64> {
        // Capacity failure must abort the mutation, rather than become a per-item
        // client error after memberships or Email rows have already changed.
        sqlx::query_scalar("UPDATE engine_folders SET next_uid=next_uid+1 WHERE id=$1 AND account_id=$2 AND next_uid<4294967295 RETURNING next_uid-1")
            .bind(folder).bind(account).fetch_optional(&mut **tx).await?.ok_or_else(ApiError::unavailable)
    }
    pub async fn management_write(
        &self,
        verified: &Verified,
        method: &str,
        path: &str,
        key: &str,
        body: &Value,
    ) -> ApiResult<Value> {
        if key.is_empty() || key.len() > 128 || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(ApiError::invalid());
        }
        let (mutation, canonical) = prepare(method, path, body)?;
        verified.require_scope(
            if matches!(&mutation, Mutation::Credential(..) | Mutation::Revoke(..)) {
                "credentials"
            } else {
                "provision"
            },
        )?;
        let fingerprint = format!(
            "{:x}",
            Sha256::digest(
                serde_json::to_vec(&json!([method, path, canonical]))
                    .map_err(|_| ApiError::invalid())?
            )
        );
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("op:{}:{key}", self.application))
            .execute(&mut *tx)
            .await?;
        if let Some(row)=sqlx::query("SELECT id,fingerprint,result FROM engine_operations WHERE application=$1 AND idempotency_key=$2").bind(&self.application).bind(key).fetch_optional(&mut *tx).await? {
            if row.get::<String,_>("fingerprint")!=fingerprint {return Err(ApiError{status:409,code:"idempotencyConflict"});}
            let result:Value=row.get("result");tx.commit().await?;return Ok(result);
        }
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("resource:{}:{path}", self.application))
            .execute(&mut *tx)
            .await?;
        let operation = Uuid::new_v4();
        let (resource, tenant, action) = match mutation {
            Mutation::Tenant(external, v) => {
                let resource:Value=sqlx::query_scalar("INSERT INTO engine_tenants(id,application,external_key,display_name,active) VALUES($1,$2,$3,$4,$5) ON CONFLICT(application,external_key) DO UPDATE SET display_name=EXCLUDED.display_name,active=EXCLUDED.active,version=engine_tenants.version+1 RETURNING jsonb_build_object('id',id,'externalKey',external_key,'displayName',display_name,'active',active,'version',version)")
                    .bind(Uuid::new_v4()).bind(&self.application).bind(external).bind(v.display_name).bind(v.active).fetch_one(&mut *tx).await?;
                (resource, None, "tenant.upsert")
            }
            Mutation::Principal(external, v) => {
                let resource:Option<Value>=sqlx::query_scalar("INSERT INTO engine_principals(id,application,external_key,auth_issuer,auth_subject,active) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(application,external_key) DO UPDATE SET active=EXCLUDED.active,version=engine_principals.version+1 WHERE engine_principals.auth_issuer=EXCLUDED.auth_issuer AND engine_principals.auth_subject=EXCLUDED.auth_subject RETURNING jsonb_build_object('id',id,'externalKey',external_key,'authIssuer',auth_issuer,'authSubject',auth_subject,'active',active,'version',version)")
                    .bind(Uuid::new_v4()).bind(&self.application).bind(external).bind(v.auth_issuer).bind(v.auth_subject).bind(v.active).fetch_optional(&mut *tx).await?;
                (
                    resource.ok_or_else(ApiError::conflict)?,
                    None,
                    "principal.upsert",
                )
            }
            Mutation::Member(tenant, principal, v) => {
                self.tenant(&mut tx, tenant).await?;
                self.principal(&mut tx, principal).await?;
                let resource:Value=sqlx::query_scalar("INSERT INTO engine_members(tenant_id,principal_id,application,active) VALUES($1,$2,$3,$4) ON CONFLICT(tenant_id,principal_id) DO UPDATE SET active=EXCLUDED.active,version=engine_members.version+1 RETURNING jsonb_build_object('id',principal_id,'tenantId',tenant_id,'principalId',principal_id,'active',active,'version',version)")
                    .bind(tenant).bind(principal).bind(&self.application).bind(v.active).fetch_one(&mut *tx).await?;
                if !v.active {
                    sqlx::query(
                        "DELETE FROM engine_send_as WHERE tenant_id=$1 AND principal_id=$2",
                    )
                    .bind(tenant)
                    .bind(principal)
                    .execute(&mut *tx)
                    .await?;
                    sqlx::query("UPDATE engine_grants SET can_read=false,can_modify=false,version=version+1 WHERE tenant_id=$1 AND principal_id=$2 AND (can_read OR can_modify)").bind(tenant).bind(principal).execute(&mut *tx).await?;
                    sqlx::query("UPDATE engine_dav_grants SET can_read=false,can_modify=false,version=version+1 WHERE tenant_id=$1 AND principal_id=$2 AND (can_read OR can_modify)").bind(tenant).bind(principal).execute(&mut *tx).await?;
                    sqlx::query("UPDATE engine_credentials SET active=false,version=version+1 WHERE tenant_id=$1 AND principal_id=$2 AND active").bind(tenant).bind(principal).execute(&mut *tx).await?;
                }
                (resource, Some(tenant), "member.upsert")
            }
            Mutation::Account(tenant, external, v) => {
                self.tenant(&mut tx, tenant).await?;
                let existing: Option<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM engine_accounts WHERE tenant_id=$1 AND external_key=$2",
                )
                .bind(tenant)
                .bind(&external)
                .fetch_optional(&mut *tx)
                .await?;
                let resource:Value=sqlx::query_scalar("INSERT INTO engine_accounts(id,tenant_id,external_key,display_name,active) VALUES($1,$2,$3,$4,$5) ON CONFLICT(tenant_id,external_key) DO UPDATE SET display_name=EXCLUDED.display_name,active=EXCLUDED.active,version=engine_accounts.version+1 RETURNING jsonb_build_object('id',id,'tenantId',tenant_id,'externalKey',external_key,'displayName',display_name,'active',active,'version',version)")
                    .bind(Uuid::new_v4()).bind(tenant).bind(external).bind(v.display_name).bind(v.active).fetch_one(&mut *tx).await?;
                if existing.is_none() {
                    let id = resource_id(&resource)?;
                    let mut changed = Vec::new();
                    for (name, role) in [
                        ("INBOX", "inbox"),
                        ("Drafts", "drafts"),
                        ("Sent", "sent"),
                        ("Trash", "trash"),
                        ("Junk", "junk"),
                    ] {
                        let folder = Uuid::new_v4();
                        sqlx::query("INSERT INTO engine_folders(id,account_id,name,role,uid_validity) VALUES($1,$2,$3,$4,$5)").bind(folder).bind(id).bind(name).bind(role).bind(i64::from(rand::random::<u32>().max(1))).execute(&mut *tx).await?;
                        changed.push(("Mailbox", folder, "created"));
                    }
                    Self::changes(&mut tx, id, &changed).await?;
                }
                (resource, Some(tenant), "account.upsert")
            }
            Mutation::Address(tenant, external, v) => {
                self.tenant(&mut tx, tenant).await?;
                sqlx::query(
                    "SELECT id FROM engine_accounts WHERE id=$1 AND tenant_id=$2 FOR UPDATE",
                )
                .bind(v.account_id)
                .bind(tenant)
                .fetch_one(&mut *tx)
                .await?;
                let resource:Option<Value>=sqlx::query_scalar("INSERT INTO engine_addresses(id,tenant_id,account_id,external_key,email,active) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(tenant_id,external_key) DO UPDATE SET email=EXCLUDED.email,active=EXCLUDED.active,version=engine_addresses.version+1 WHERE engine_addresses.account_id=EXCLUDED.account_id RETURNING jsonb_build_object('id',id,'tenantId',tenant_id,'accountId',account_id,'externalKey',external_key,'email',email,'active',active,'version',version)")
                    .bind(Uuid::new_v4()).bind(tenant).bind(v.account_id).bind(external).bind(v.email).bind(v.active).fetch_optional(&mut *tx).await?;
                let resource = resource.ok_or_else(ApiError::conflict)?;
                Self::changes(
                    &mut tx,
                    v.account_id,
                    &[("Identity", resource_id(&resource)?, "updated")],
                )
                .await?;
                (resource, Some(tenant), "address.upsert")
            }
            Mutation::Grant(tenant, account, principal, v) => {
                self.tenant(&mut tx, tenant).await?;
                sqlx::query(
                    "SELECT id FROM engine_accounts WHERE id=$1 AND tenant_id=$2 FOR UPDATE",
                )
                .bind(account)
                .bind(tenant)
                .fetch_one(&mut *tx)
                .await?;
                sqlx::query("SELECT principal_id FROM engine_members WHERE tenant_id=$1 AND principal_id=$2 FOR UPDATE").bind(tenant).bind(principal).fetch_one(&mut *tx).await?;
                if !v.send_as_address_ids.is_empty() {
                    let count:i64=sqlx::query_scalar("SELECT count(*) FROM engine_addresses WHERE id=ANY($1) AND account_id=$2 AND tenant_id=$3 AND active").bind(&v.send_as_address_ids).bind(account).bind(tenant).fetch_one(&mut *tx).await?;
                    if count != v.send_as_address_ids.len() as i64 {
                        return Err(ApiError::not_found());
                    }
                }
                sqlx::query("INSERT INTO engine_grants(tenant_id,account_id,principal_id,can_read,can_modify) VALUES($1,$2,$3,$4,$5) ON CONFLICT(account_id,principal_id) DO UPDATE SET can_read=EXCLUDED.can_read,can_modify=EXCLUDED.can_modify,version=engine_grants.version+1").bind(tenant).bind(account).bind(principal).bind(v.read).bind(v.modify).execute(&mut *tx).await?;
                sqlx::query("DELETE FROM engine_send_as WHERE account_id=$1 AND principal_id=$2")
                    .bind(account)
                    .bind(principal)
                    .execute(&mut *tx)
                    .await?;
                for address in v.send_as_address_ids {
                    sqlx::query("INSERT INTO engine_send_as(tenant_id,account_id,address_id,principal_id) VALUES($1,$2,$3,$4)").bind(tenant).bind(account).bind(address).bind(principal).execute(&mut *tx).await?;
                }
                sqlx::query("UPDATE engine_members SET version=version+1 WHERE tenant_id=$1 AND principal_id=$2").bind(tenant).bind(principal).execute(&mut *tx).await?;
                let resource:Value=sqlx::query_scalar("SELECT jsonb_build_object('id',g.principal_id,'tenantId',g.tenant_id,'accountId',g.account_id,'principalId',g.principal_id,'read',g.can_read,'modify',g.can_modify,'version',g.version,'sendAsAddressIds',COALESCE((SELECT jsonb_agg(s.address_id ORDER BY s.address_id) FROM engine_send_as s WHERE s.account_id=g.account_id AND s.principal_id=g.principal_id),'[]'::jsonb)) FROM engine_grants g WHERE account_id=$1 AND principal_id=$2").bind(account).bind(principal).fetch_one(&mut *tx).await?;
                (resource, Some(tenant), "grant.replace")
            }
            Mutation::Credential(tenant, external, v) => {
                self.tenant(&mut tx, tenant).await?;
                sqlx::query("SELECT principal_id FROM engine_members WHERE tenant_id=$1 AND principal_id=$2").bind(tenant).bind(v.principal_id).fetch_one(&mut *tx).await?;
                let hash = tokio::task::spawn_blocking(move || {
                    Argon2::default()
                        .hash_password(v.secret.as_bytes(), &SaltString::generate(&mut OsRng))
                        .map(|p| p.to_string())
                        .map_err(|_| ApiError::unavailable())
                })
                .await
                .map_err(|_| ApiError::unavailable())??;
                let resource:Option<Value>=sqlx::query_scalar("INSERT INTO engine_credentials(id,tenant_id,principal_id,external_key,label,protocols,password_hash,intent_hash) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(tenant_id,external_key) DO UPDATE SET external_key=EXCLUDED.external_key WHERE engine_credentials.intent_hash=EXCLUDED.intent_hash RETURNING jsonb_build_object('id',id,'tenantId',tenant_id,'principalId',principal_id,'externalKey',external_key,'label',label,'protocols',protocols,'active',active,'version',version)")
                    .bind(Uuid::new_v4()).bind(tenant).bind(v.principal_id).bind(external).bind(v.label).bind(json!(v.protocols)).bind(hash).bind(&fingerprint).fetch_optional(&mut *tx).await?;
                (
                    resource.ok_or_else(ApiError::conflict)?,
                    Some(tenant),
                    "credential.create",
                )
            }
            Mutation::DavGrant(tenant, collection, principal, v) => {
                self.tenant(&mut tx, tenant).await?;
                self.principal(&mut tx, principal).await?;
                sqlx::query("SELECT id FROM engine_dav_collections WHERE id=$1 AND tenant_id=$2")
                    .bind(collection)
                    .bind(tenant)
                    .fetch_one(&mut *tx)
                    .await?;
                sqlx::query("SELECT principal_id FROM engine_members WHERE tenant_id=$1 AND principal_id=$2").bind(tenant).bind(principal).fetch_one(&mut *tx).await?;
                let resource:Value=sqlx::query_scalar("INSERT INTO engine_dav_grants(collection_id,tenant_id,principal_id,can_read,can_modify) VALUES($1,$2,$3,$4,$5) ON CONFLICT(collection_id,principal_id) DO UPDATE SET can_read=EXCLUDED.can_read,can_modify=EXCLUDED.can_modify,version=engine_dav_grants.version+1 RETURNING jsonb_build_object('id',principal_id,'principalId',principal_id,'collectionId',collection_id,'tenantId',tenant_id,'read',can_read,'modify',can_modify,'version',version)").bind(collection).bind(tenant).bind(principal).bind(v.read).bind(v.modify).fetch_one(&mut *tx).await?;
                (resource, Some(tenant), "dav.grant.replace")
            }
            Mutation::Revoke(tenant, credential) => {
                self.tenant(&mut tx, tenant).await?;
                let resource:Value=sqlx::query_scalar("UPDATE engine_credentials SET active=false,version=version+1 WHERE id=$1 AND tenant_id=$2 RETURNING jsonb_build_object('id',id,'tenantId',tenant_id,'principalId',principal_id,'externalKey',external_key,'label',label,'protocols',protocols,'active',active,'version',version)").bind(credential).bind(tenant).fetch_one(&mut *tx).await?;
                (resource, Some(tenant), "credential.revoke")
            }
        };
        let result = json!({"operationId":operation,"resource":resource});
        sqlx::query("INSERT INTO engine_operations(id,application,idempotency_key,fingerprint,result) VALUES($1,$2,$3,$4,$5)").bind(operation).bind(&self.application).bind(key).bind(&fingerprint).bind(&result).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO engine_audit(id,application,operation_id,tenant_id,actor_subject,action,resource_id) VALUES($1,$2,$3,$4,$5,$6,$7)").bind(Uuid::new_v4()).bind(&self.application).bind(operation).bind(tenant).bind(&verified.claims.sub).bind(action).bind(resource_id(&resource)?).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(result)
    }
    pub async fn management_read(
        &self,
        verified: &Verified,
        path: &str,
        query: Option<&str>,
    ) -> ApiResult<Value> {
        let parts: Vec<_> = path.trim_start_matches('/').split('/').collect();
        if let ["v1", "operations", id] = parts.as_slice() {
            verified.require_scope("operations:read")?;
            let operation = uuid(id)?;
            let result: Value = sqlx::query_scalar(
                "SELECT result FROM engine_operations WHERE id=$1 AND application=$2",
            )
            .bind(operation)
            .bind(&self.application)
            .fetch_one(&self.pool)
            .await?;
            return Ok(
                json!({"id":operation,"status":"succeeded","result":{"resource":result["resource"]}}),
            );
        }
        verified.require_scope(if parts.get(3) == Some(&"credentials") {
            "credentials"
        } else {
            "provision"
        })?;
        if parts.get(3) == Some(&"collections") {
            return self.management_dav_read(&parts, query).await;
        }
        let mut tx = self.pool.begin().await?;
        let (table, fields, id_field, tenant, account, lookup): ReadSelection =
            match parts.as_slice() {
                ["v1", "tenants"] => ("engine_tenants", TENANT, "id", None, None, None),
                ["v1", "tenants", key] => {
                    external(key)?;
                    (
                        "engine_tenants",
                        TENANT,
                        "id",
                        None,
                        None,
                        Some(("external_key", key.to_string())),
                    )
                }
                ["v1", "principals"] => ("engine_principals", PRINCIPAL, "id", None, None, None),
                ["v1", "principals", key] => {
                    external(key)?;
                    (
                        "engine_principals",
                        PRINCIPAL,
                        "id",
                        None,
                        None,
                        Some(("external_key", key.to_string())),
                    )
                }
                ["v1", "tenants", t, "members"] => (
                    "engine_members",
                    MEMBER,
                    "principal_id",
                    Some(uuid(t)?),
                    None,
                    None,
                ),
                ["v1", "tenants", t, "members", p] => (
                    "engine_members",
                    MEMBER,
                    "principal_id",
                    Some(uuid(t)?),
                    None,
                    Some(("principal_id", uuid(p)?.to_string())),
                ),
                ["v1", "tenants", t, "accounts"] => {
                    ("engine_accounts", ACCOUNT, "id", Some(uuid(t)?), None, None)
                }
                ["v1", "tenants", t, "accounts", key] => {
                    external(key)?;
                    (
                        "engine_accounts",
                        ACCOUNT,
                        "id",
                        Some(uuid(t)?),
                        None,
                        Some(("external_key", key.to_string())),
                    )
                }
                ["v1", "tenants", t, "addresses"] => (
                    "engine_addresses",
                    ADDRESS,
                    "id",
                    Some(uuid(t)?),
                    None,
                    None,
                ),
                ["v1", "tenants", t, "addresses", key] => {
                    external(key)?;
                    (
                        "engine_addresses",
                        ADDRESS,
                        "id",
                        Some(uuid(t)?),
                        None,
                        Some(("external_key", key.to_string())),
                    )
                }
                ["v1", "tenants", t, "credentials"] => (
                    "engine_credentials",
                    CREDENTIAL,
                    "id",
                    Some(uuid(t)?),
                    None,
                    None,
                ),
                ["v1", "tenants", t, "credentials", key] => {
                    external(key)?;
                    (
                        "engine_credentials",
                        CREDENTIAL,
                        "id",
                        Some(uuid(t)?),
                        None,
                        Some(("external_key", key.to_string())),
                    )
                }
                ["v1", "tenants", t, "accounts", a, "grants"] => (
                    "engine_grants",
                    GRANT,
                    "principal_id",
                    Some(uuid(t)?),
                    Some(uuid(a)?),
                    None,
                ),
                ["v1", "tenants", t, "accounts", a, "grants", p] => (
                    "engine_grants",
                    GRANT,
                    "principal_id",
                    Some(uuid(t)?),
                    Some(uuid(a)?),
                    Some(("principal_id", uuid(p)?.to_string())),
                ),
                _ => return Err(ApiError::not_found()),
            };
        if let Some(tenant) = tenant {
            self.tenant(&mut tx, tenant).await?;
        }
        if let (Some(tenant), Some(account)) = (tenant, account) {
            sqlx::query("SELECT id FROM engine_accounts WHERE id=$1 AND tenant_id=$2")
                .bind(account)
                .bind(tenant)
                .fetch_one(&mut *tx)
                .await?;
        }
        let (limit, cursor) = page(query)?;
        let is_single = lookup.is_some();
        let mut q = sqlx::QueryBuilder::<Postgres>::new("SELECT ");
        q.push(fields)
            .push(" AS resource, g.")
            .push(id_field)
            .push(" AS sort_id FROM ")
            .push(table)
            .push(" g WHERE ");
        if let Some(tenant) = tenant {
            q.push("g.tenant_id=").push_bind(tenant);
        } else {
            q.push("g.application=").push_bind(&self.application);
        }
        if let Some(account) = account {
            q.push(" AND g.account_id=").push_bind(account);
        }
        if let Some((field, key)) = lookup {
            q.push(" AND g.").push(field).push("=");
            if field == "principal_id" {
                q.push_bind(uuid(&key)?);
            } else {
                q.push_bind(key);
            }
        } else {
            q.push(" AND g.").push(id_field).push(">").push_bind(cursor);
        }
        q.push(" ORDER BY g.")
            .push(id_field)
            .push(" LIMIT ")
            .push_bind(if is_single { 1_i64 } else { limit + 1 });
        let rows = q.build().fetch_all(&mut *tx).await?;
        let result = if is_single {
            json!({"resource":rows.first().ok_or_else(ApiError::not_found)?.get::<Value,_>("resource")})
        } else {
            let more = rows.len() > limit as usize;
            let rows = &rows[..rows.len().min(limit as usize)];
            let next = if more {
                rows.last().map(|r| r.get::<Uuid, _>("sort_id").to_string())
            } else {
                None
            };
            json!({"list":rows.iter().map(|r|r.get::<Value,_>("resource")).collect::<Vec<_>>(),"nextCursor":next})
        };
        tx.commit().await?;
        Ok(result)
    }
}
pub fn resource_id(value: &Value) -> ApiResult<Uuid> {
    uuid(value["id"].as_str().ok_or_else(ApiError::invalid)?)
}
fn page(query: Option<&str>) -> ApiResult<(i64, Uuid)> {
    let mut limit = 50;
    let mut cursor = Uuid::nil();
    let mut seen = std::collections::BTreeSet::new();
    for (key, value) in url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
        if !seen.insert(key.to_string()) {
            return Err(ApiError::invalid());
        }
        match key.as_ref() {
            "limit" => {
                limit = value.parse().map_err(|_| ApiError::invalid())?;
                if !(1..=100).contains(&limit) {
                    return Err(ApiError::invalid());
                }
            }
            "cursor" => cursor = uuid(&value)?,
            _ => return Err(ApiError::invalid()),
        }
    }
    Ok((limit, cursor))
}
