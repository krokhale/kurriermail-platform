use super::{
    auth::Verified,
    error::{ApiError, ApiResult},
    store::Kernel,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use uuid::Uuid;
pub const CORE: &str = "urn:ietf:params:jmap:core";
pub const PREVIEW: &str = "urn:kurriermail:params:jmap:mail-preview";
pub const METHODS: &[&str] = &[
    "Core/echo",
    "Mailbox/get",
    "Mailbox/query",
    "Mailbox/changes",
    "Email/get",
    "Email/query",
    "Email/changes",
    "Email/import",
    "Email/set",
    "Mailbox/set",
];
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    using: Vec<String>,
    method_calls: Vec<(String, Value, String)>,
    created_ids: Option<Map<String, Value>>,
}
impl Kernel {
    pub async fn session(&self, verified: &Verified, origin: &str) -> ApiResult<Value> {
        let actor = self.actor(verified).await?;
        let rows=sqlx::query("SELECT a.id,a.display_name,g.can_modify,EXISTS(SELECT 1 FROM engine_send_as s JOIN engine_addresses d ON d.id=s.address_id WHERE s.account_id=a.id AND s.principal_id=g.principal_id AND d.active) AS can_send FROM engine_accounts a JOIN engine_grants g ON g.account_id=a.id JOIN engine_members m ON m.tenant_id=g.tenant_id AND m.principal_id=g.principal_id JOIN engine_principals p ON p.id=g.principal_id JOIN engine_tenants t ON t.id=g.tenant_id WHERE g.tenant_id=$1 AND g.principal_id=$2 AND g.can_read AND a.active AND m.active AND p.active AND t.active AND t.application=$3 ORDER BY a.id")
            .bind(actor.tenant).bind(actor.principal).bind(&self.application).fetch_all(&self.pool).await?;
        let mut accounts = Map::new();
        let mut first = None;
        for row in rows {
            let id = row.get::<Uuid, _>("id").to_string();
            if first.is_none() {
                first = Some(id.clone());
            }
            accounts.insert(id,json!({"name":row.get::<String,_>("display_name"),"isPersonal":false,"isReadOnly":!row.get::<bool,_>("can_modify"),"accountCapabilities":{PREVIEW:{"maySend":row.get::<bool,_>("can_send")}}}));
        }
        let state = format!(
            "{:x}",
            Sha256::digest(
                serde_json::to_vec(&json!([actor.tenant, actor.principal, accounts]))
                    .map_err(|_| ApiError::unavailable())?
            )
        );
        let mut primary = Map::new();
        if let Some(first) = first {
            primary.insert(PREVIEW.to_string(), json!(first));
        }
        Ok(
            json!({"capabilities":{CORE:{"maxSizeUpload":16777216,"maxConcurrentUpload":4,"maxSizeRequest":65536,"maxConcurrentRequests":8,"maxCallsInRequest":16,"maxObjectsInGet":100,"maxObjectsInSet":100,"collationAlgorithms":["i;unicode-casemap"]},PREVIEW:{"supportedMethods":METHODS,"features":{"mailRead":true,"mailWrite":true,"upload":true,"download":true,"import":true,"durableChanges":true,"textSearch":false,"threadGrouping":false,"attachmentDownload":false,"submission":false,"events":false}}},"accounts":accounts,"primaryAccounts":primary,"username":actor.subject,"apiUrl":format!("{origin}/jmap"),"downloadUrl":format!("{origin}/jmap/download/{{accountId}}/{{blobId}}/{{name}}?type={{type}}"),"uploadUrl":format!("{origin}/jmap/upload/{{accountId}}"),"eventSourceUrl":format!("{origin}/jmap/events?types={{types}}&closeafter={{closeafter}}&ping={{ping}}"),"state":state}),
        )
    }
    pub async fn jmap(&self, verified: &Verified, origin: &str, body: Value) -> ApiResult<Value> {
        let request: Request = serde_json::from_value(body).map_err(|_| ApiError::invalid())?;
        if request.using.is_empty()
            || request.using.iter().any(|s| s != CORE && s != PREVIEW)
            || request.method_calls.len() > 16
            || request.created_ids.is_some_and(|m| !m.is_empty())
        {
            return Err(ApiError::invalid());
        }
        let mut responses = Vec::new();
        for (method, args, id) in request.method_calls {
            if id.len() > 128 || !args.is_object() {
                responses.push(json!(["error",{"type":"invalidArguments"},id]));
                continue;
            }
            self.actor(verified).await?;
            if method == "Core/echo" {
                responses.push(json!([method, args, id]));
                continue;
            }
            if !request.using.iter().any(|s| s == PREVIEW) || !METHODS.contains(&method.as_str()) {
                responses.push(json!(["error",{"type":"unknownMethod"},id]));
                continue;
            }
            let actor = self.actor(verified).await?;
            let result = match method.as_str() {
                "Mailbox/get" => self.mail_get(&actor, "Mailbox", args).await,
                "Email/get" => self.mail_get(&actor, "Email", args).await,
                "Mailbox/query" => self.mail_query(&actor, "Mailbox", args).await,
                "Email/query" => self.mail_query(&actor, "Email", args).await,
                "Mailbox/changes" => self.mail_changes(&actor, "Mailbox", args).await,
                "Email/changes" => self.mail_changes(&actor, "Email", args).await,
                "Email/import" => self.mail_import(&actor, args).await,
                "Email/set" => self.email_set(&actor, args).await,
                "Mailbox/set" => self.mailbox_set(&actor, args).await,
                _ => unreachable!(),
            };
            match result {Ok(value)=>responses.push(json!([method,value,id])),Err(error)=>responses.push(json!(["error",{"type":match error.code {"notFound"=>"accountNotFound","forbidden"=>"forbidden","cannotCalculateChanges"=>"cannotCalculateChanges","stateMismatch"=>"stateMismatch","invalidRequest"=>"invalidArguments",_=>"serverFail"}},id]))}
        }
        let state = self.session(verified, origin).await?["state"].clone();
        Ok(json!({"methodResponses":responses,"sessionState":state}))
    }
}
