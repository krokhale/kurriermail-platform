use super::error::{ApiError, ApiResult};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde::Deserialize;
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TokenKind {
    Management,
    Delegation,
}
impl TokenKind {
    fn typ(self) -> &'static str {
        match self {
            Self::Management => "kurriermail-engine-management+jwt",
            Self::Delegation => "kurriermail-engine-delegation+jwt",
        }
    }
    fn audience(self) -> &'static str {
        match self {
            Self::Management => "urn:kurriermail:engine:management",
            Self::Delegation => "urn:kurriermail:engine:data",
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AuthConfig {
    pub issuer: String,
    pub application: String,
    pub auth_issuers: Vec<String>,
    pub keys: Vec<PublicKey>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicKey {
    pub kid: String,
    pub kind: TokenKind,
    pub x: String,
    #[serde(default)]
    pub scopes: Vec<String>,
}
struct TrustedKey {
    kind: TokenKind,
    key: DecodingKey,
    scopes: Vec<String>,
}
pub struct Authenticator {
    issuer: String,
    pub application: String,
    auth_issuers: Vec<String>,
    keys: BTreeMap<String, TrustedKey>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictHeader {
    alg: String,
    typ: String,
    kid: String,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Claims {
    pub iss: String,
    pub aud: String,
    pub sub: String,
    pub purpose: String,
    pub jti: Uuid,
    pub iat: i64,
    pub exp: i64,
    pub nbf: Option<i64>,
    pub actor_issuer: Option<String>,
    pub tenant_id: Option<Uuid>,
}
#[derive(Clone)]
pub struct Verified {
    pub kind: TokenKind,
    pub claims: Claims,
    pub scopes: Vec<String>,
}
impl Authenticator {
    pub fn new(config: AuthConfig) -> ApiResult<Self> {
        if config.issuer.is_empty() || config.application.is_empty() || config.keys.is_empty() {
            return Err(ApiError::invalid());
        }
        let mut keys = BTreeMap::new();
        let mut key_kinds = BTreeMap::new();
        for key in config.keys {
            if key.kid.is_empty()
                || key.kid.len() > 128
                || URL_SAFE_NO_PAD
                    .decode(&key.x)
                    .map_err(|_| ApiError::invalid())?
                    .len()
                    != 32
            {
                return Err(ApiError::invalid());
            }
            if key_kinds
                .insert(key.x.clone(), key.kind)
                .is_some_and(|kind| kind != key.kind)
            {
                return Err(ApiError::invalid());
            }
            let trusted = TrustedKey {
                kind: key.kind,
                key: DecodingKey::from_ed_components(&key.x).map_err(|_| ApiError::invalid())?,
                scopes: key.scopes,
            };
            if keys.insert(key.kid, trusted).is_some() {
                return Err(ApiError::invalid());
            }
        }
        Ok(Self {
            issuer: config.issuer,
            application: config.application,
            auth_issuers: config.auth_issuers,
            keys,
        })
    }
    pub fn verify(&self, bearer: &str, expected: TokenKind) -> ApiResult<Verified> {
        let fail = ApiError::unauthenticated;
        if bearer.len() > 8192 {
            return Err(fail());
        }
        let header: StrictHeader = serde_json::from_slice(
            &URL_SAFE_NO_PAD
                .decode(bearer.split('.').next().ok_or_else(fail)?)
                .map_err(|_| fail())?,
        )
        .map_err(|_| fail())?;
        if header.alg != "EdDSA" || header.typ != expected.typ() {
            return Err(fail());
        }
        let key = self.keys.get(&header.kid).ok_or_else(fail)?;
        if key.kind != expected {
            return Err(fail());
        }
        let mut validation = Validation::new(Algorithm::EdDSA);
        validation.leeway = 5;
        validation.validate_nbf = true;
        validation.set_issuer(&[&self.issuer]);
        validation.set_audience(&[expected.audience()]);
        validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        let claims = jsonwebtoken::decode::<Claims>(bearer, &key.key, &validation)
            .map_err(|_| fail())?
            .claims;
        let now = chrono::Utc::now().timestamp();
        if claims.iss != self.issuer
            || claims.aud != expected.audience()
            || claims.sub.is_empty()
            || claims.sub.len() > 256
            || claims.exp <= claims.iat
            || claims.exp.saturating_sub(claims.iat) > 60
            || claims.iat > now + 5
            || claims.exp <= now - 5
            || claims.nbf.is_some_and(|t| t > now + 5)
        {
            return Err(fail());
        }
        match expected {
            TokenKind::Management
                if claims.purpose != "management"
                    || claims.sub != "kurriermail-web"
                    || claims.actor_issuer.is_some()
                    || claims.tenant_id.is_some() =>
            {
                return Err(fail());
            }
            TokenKind::Delegation
                if claims.purpose != "user"
                    || claims.tenant_id.is_none()
                    || !claims
                        .actor_issuer
                        .as_ref()
                        .is_some_and(|s| self.auth_issuers.contains(s)) =>
            {
                return Err(fail());
            }
            _ => {}
        }
        Ok(Verified {
            kind: expected,
            claims,
            scopes: key.scopes.clone(),
        })
    }
}
impl Verified {
    pub fn require_scope(&self, scope: &str) -> ApiResult<()> {
        if self.kind == TokenKind::Management && self.scopes.iter().any(|s| s == scope) {
            Ok(())
        } else {
            Err(ApiError::forbidden())
        }
    }
}
