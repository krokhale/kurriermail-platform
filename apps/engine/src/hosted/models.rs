use super::error::{ApiError, ApiResult};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TenantInput {
    pub active: bool,
    pub display_name: String,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrincipalInput {
    pub auth_issuer: String,
    pub auth_subject: String,
    pub active: bool,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MemberInput {
    pub active: bool,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccountInput {
    pub display_name: String,
    pub active: bool,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddressInput {
    pub account_id: Uuid,
    pub email: String,
    pub active: bool,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GrantInput {
    pub read: bool,
    pub modify: bool,
    pub send_as_address_ids: Vec<Uuid>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CredentialInput {
    pub principal_id: Uuid,
    pub label: String,
    pub protocols: Vec<String>,
    pub secret: String,
}
pub fn text(s: &str, max: usize) -> ApiResult<()> {
    if s.is_empty() || s.len() > max || s.chars().any(char::is_control) {
        Err(ApiError::invalid())
    } else {
        Ok(())
    }
}
pub fn external(s: &str) -> ApiResult<()> {
    if !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
    {
        Ok(())
    } else {
        Err(ApiError::invalid())
    }
}
pub fn uuid(s: &str) -> ApiResult<Uuid> {
    Uuid::parse_str(s).map_err(|_| ApiError::invalid())
}
pub fn input<T: serde::de::DeserializeOwned>(body: &serde_json::Value) -> ApiResult<T> {
    serde_json::from_value(body.clone()).map_err(|_| ApiError::invalid())
}
