//! Credential authentication and current-access checks for the forthcoming native adapters.
//! This module does not expose or advertise an IMAP/SMTP/DAV listener.
use super::{
    error::{ApiError, ApiResult},
    store::{Actor, Kernel},
};
use argon2::{Argon2, PasswordVerifier, password_hash::PasswordHash};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;
#[derive(Clone, Copy)]
pub enum ClientProtocol {
    Imap,
    Smtp,
    Dav,
}
impl ClientProtocol {
    fn name(self) -> &'static str {
        match self {
            Self::Imap => "imap",
            Self::Smtp => "smtp",
            Self::Dav => "dav",
        }
    }
}
#[derive(Clone)]
pub struct ClientSession {
    actor: Actor,
    credential: Uuid,
    account: Option<Uuid>,
    protocol: ClientProtocol,
}
impl ClientSession {
    pub fn actor(&self) -> &Actor {
        &self.actor
    }
    pub fn account(&self) -> Option<Uuid> {
        self.account
    }
}
impl Kernel {
    pub async fn authenticate_client(
        &self,
        username: &str,
        password: &str,
        protocol: ClientProtocol,
    ) -> ApiResult<Option<ClientSession>> {
        if username.len() > 255 || password.len() > 256 {
            return Ok(None);
        }
        let Some(login) = username.strip_prefix("c_") else {
            return Ok(None);
        };
        let (credential, account) = if let Some((credential, account)) = login.split_once(".a_") {
            (credential, Some(account))
        } else {
            (login, None)
        };
        let Ok(credential) = Uuid::parse_str(credential) else {
            return Ok(None);
        };
        let account = if let Some(account) = account {
            let Ok(id) = Uuid::parse_str(account) else {
                return Ok(None);
            };
            Some(id)
        } else {
            None
        };
        if !matches!(
            (protocol, account),
            (ClientProtocol::Dav, None) | (ClientProtocol::Imap | ClientProtocol::Smtp, Some(_))
        ) {
            return Ok(None);
        }
        let row=sqlx::query("SELECT c.password_hash,c.tenant_id,c.principal_id,p.auth_subject FROM engine_credentials c JOIN engine_principals p ON p.id=c.principal_id JOIN engine_members m ON m.tenant_id=c.tenant_id AND m.principal_id=c.principal_id JOIN engine_tenants t ON t.id=c.tenant_id WHERE c.id=$1 AND c.active AND c.protocols ? $2 AND p.active AND m.active AND t.active AND t.application=$3").bind(credential).bind(protocol.name()).bind(&self.application).fetch_optional(&self.pool).await?;
        let Some(row) = row else { return Ok(None) };
        let hash: String = row.get("password_hash");
        let password = password.to_string();
        let permit = self
            .auth_slots
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| ApiError::unavailable())?;
        let valid = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            PasswordHash::new(&hash).is_ok_and(|hash| {
                Argon2::default()
                    .verify_password(password.as_bytes(), &hash)
                    .is_ok()
            })
        })
        .await
        .map_err(|_| ApiError::unavailable())?;
        if !valid {
            return Ok(None);
        }
        let session = ClientSession {
            actor: Actor {
                principal: row.get("principal_id"),
                tenant: row.get("tenant_id"),
                subject: row.get("auth_subject"),
            },
            credential,
            account,
            protocol,
        };
        let mut tx = self.pool.begin().await?;
        match self.lock_client(&mut tx, &session, false).await {
            Ok(()) => {
                tx.commit().await?;
                Ok(Some(session))
            }
            Err(error) if error.status < 500 => Ok(None),
            Err(error) => Err(error),
        }
    }
    pub async fn lock_client(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        session: &ClientSession,
        modify: bool,
    ) -> ApiResult<()> {
        if let Some(account) = session.account {
            self.lock_account(tx, &session.actor, account, modify)
                .await?;
        } else {
            let query = if modify {
                "SELECT id FROM engine_tenants WHERE id=$1 AND application=$2 AND active FOR UPDATE"
            } else {
                "SELECT id FROM engine_tenants WHERE id=$1 AND application=$2 AND active FOR SHARE"
            };
            sqlx::query(query)
                .bind(session.actor.tenant)
                .bind(&self.application)
                .fetch_one(&mut **tx)
                .await?;
        }
        let valid:Option<Uuid>=sqlx::query_scalar("SELECT c.id FROM engine_credentials c JOIN engine_members m ON m.tenant_id=c.tenant_id AND m.principal_id=c.principal_id JOIN engine_principals p ON p.id=c.principal_id JOIN engine_tenants t ON t.id=c.tenant_id WHERE c.id=$1 AND c.tenant_id=$2 AND c.principal_id=$3 AND c.active AND c.protocols ? $4 AND m.active AND p.active AND t.active AND t.application=$5 FOR SHARE OF c,m,p,t").bind(session.credential).bind(session.actor.tenant).bind(session.actor.principal).bind(session.protocol.name()).bind(&self.application).fetch_optional(&mut **tx).await?;
        valid.map(|_| ()).ok_or_else(ApiError::unauthenticated)
    }
}
