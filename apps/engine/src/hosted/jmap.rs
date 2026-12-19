use super::{
    auth::Verified,
    error::{ApiError, ApiResult},
    store::Kernel,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::time::Instant;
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
    "Email/queryChanges",
    "Mailbox/queryChanges",
    "Email/changes",
    "Thread/get",
    "Thread/changes",
    "Email/prepareReply",
    "Email/import",
    "Email/copy",
    "Email/parse",
    "Email/set",
    "Mailbox/set",
    "Identity/get",
    "EmailSubmission/get",
    "EmailSubmission/set",
];
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Request {
    using: Vec<String>,
    method_calls: Vec<(String, Value, String)>,
    created_ids: Option<Map<String, Value>>,
}
fn method_error(code: &str) -> &'static str {
    match code {
        "notFound" => "accountNotFound",
        "fromAccountNotFound" => "fromAccountNotFound",
        "forbidden" => "forbidden",
        "cannotCalculateChanges" => "cannotCalculateChanges",
        "unsupportedFilter" => "unsupportedFilter",
        "unsupportedSort" => "unsupportedSort",
        "anchorNotFound" => "anchorNotFound",
        "stateMismatch" => "stateMismatch",
        "idempotencyConflict" => "idempotencyConflict",
        "invalidEmail" => "invalidEmail",
        "invalidData" => "invalidData",
        "invalidRecipients" => "invalidRecipients",
        "noRecipients" => "noRecipients",
        "tooManyRecipients" => "tooManyRecipients",
        "forbiddenFrom" => "forbiddenFrom",
        "forbiddenMailFrom" => "forbiddenMailFrom",
        "tooLarge" => "tooLarge",
        "requestTooLarge" => "requestTooLarge",
        "tooManyObjects" => "tooManyObjects",
        "tooManyIdentities" => "tooManyIdentities",
        "invalidRequest" => "invalidArguments",
        _ => "serverFail",
    }
}
fn observe_method(method: &str, started: Instant, result: &ApiResult<Value>) {
    let diagnostic = Uuid::new_v4();
    let duration_ms = started.elapsed().as_millis() as u64;
    match result {
        Ok(value) => {
            let cleanup_outcome = if method == "Email/copy" {
                match value["implicit"]["arguments"]["type"].as_str() {
                    Some("accountNotFound") => "accountNotFound",
                    Some("forbidden") => "forbidden",
                    Some("stateMismatch") => "stateMismatch",
                    Some(_) => "serverFail",
                    None if value["implicit"].is_null() => "notRequested",
                    None => "processed",
                }
            } else {
                "notApplicable"
            };
            let value = if method == "Email/copy" {
                &value["copy"]
            } else if method == "EmailSubmission/set" {
                &value["submission"]
            } else {
                value
            };
            let count = |field: &str| {
                value.get(field).map_or(0, |v| {
                    v.as_object()
                        .map_or_else(|| v.as_array().map_or(0, Vec::len), Map::len)
                })
            };
            let accepted = count("created")
                + count("updated")
                + count("destroyed")
                + count("list")
                + count("ids")
                + count("parsed");
            let rejected = count("notCreated")
                + count("notUpdated")
                + count("notDestroyed")
                + count("notParsable")
                + count("notFound");
            let outcome = if rejected > 0 && accepted == 0 {
                "rejected"
            } else {
                "succeeded"
            };
            tracing::info!(event="engine.jmap.method.completed",operation=method,outcome,code="processed",accepted_count=accepted,rejected_count=rejected,cleanup_outcome,duration_ms,diagnostic=%diagnostic);
        }
        Err(error) if error.status < 500 => {
            tracing::info!(event="engine.jmap.method.completed",operation=method,outcome="rejected",code=method_error(error.code),duration_ms,diagnostic=%diagnostic)
        }
        Err(error) => {
            tracing::error!(event="engine.jmap.method.completed",operation=method,outcome="failed",code=method_error(error.code),duration_ms,diagnostic=%diagnostic)
        }
    }
}
impl Kernel {
    pub async fn session(&self, verified: &Verified, origin: &str) -> ApiResult<Value> {
        let actor = self.actor(verified).await?;
        let rows=sqlx::query("SELECT a.id,a.display_name,g.can_modify,g.can_modify AND EXISTS(SELECT 1 FROM engine_send_as s JOIN engine_addresses d ON d.id=s.address_id WHERE s.account_id=a.id AND s.principal_id=g.principal_id AND d.active) AS can_send FROM engine_accounts a JOIN engine_grants g ON g.account_id=a.id JOIN engine_members m ON m.tenant_id=g.tenant_id AND m.principal_id=g.principal_id JOIN engine_principals p ON p.id=g.principal_id JOIN engine_tenants t ON t.id=g.tenant_id WHERE g.tenant_id=$1 AND g.principal_id=$2 AND g.can_read AND a.active AND m.active AND p.active AND t.active AND t.application=$3 ORDER BY a.id")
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
        let external = self
            .provider
            .as_ref()
            .is_some_and(|p| p.adapter.config.tenant_id == actor.tenant);
        let mut capabilities = json!({CORE:{"maxSizeUpload":16777216,"maxConcurrentUpload":4,"maxSizeRequest":65536,"maxConcurrentRequests":8,"maxCallsInRequest":16,"maxObjectsInGet":100,"maxObjectsInSet":100,"collationAlgorithms":["i;unicode-casemap"]},PREVIEW:{"supportedMethods":METHODS,"maxMimeBytesPerGet":16777216,"maxParseSourceBytes":16777216,"maxParseMessageBytes":16777216,"maxParseWorkBytes":67108864,"maxHeaderWorkBytes":67108864,"maxMailboxQueryCandidates":10000,"maxMailboxQueryLimit":1000,"maxMailboxQuerySourceBytes":8388608,"maxMailboxQueryWorkBytes":67108864,"maxParseMessageBoundaries":8,"features":{"mailboxQuery":true,"getAll":true,"mailRead":true,"mailWrite":true,"crossAccountCopy":true,"upload":true,"download":true,"import":true,"durableChanges":true,"textSearch":false,"threadGrouping":true,"prepareReply":true,"replyParentContext":true,"resultReferences":true,"creationReferences":true,"advancedQuery":true,"headerSearch":true,"mimeStructure":true,"emailParse":true,"headerProjections":true,"attachmentDownload":true,"submission":true,"drafts":true,"internalSubmission":!external,"externalSubmission":external,"events":true}}});
        capabilities[PREVIEW]["maxImportSourceBytes"] = json!(16777216);
        capabilities[PREVIEW]["maxImportWorkBytes"] = json!(67108864);
        capabilities[PREVIEW]["maxEmailQueryCandidates"] = json!(10000);
        capabilities[PREVIEW]["maxEmailQueryLimit"] = json!(1000);
        capabilities[PREVIEW]["maxChangesIds"] = json!(1000);
        capabilities[PREVIEW]["maxChangesJournalRows"] = json!(10000);
        let state = format!(
            "{:x}",
            Sha256::digest(
                serde_json::to_vec(&json!([
                    actor.tenant,
                    actor.principal,
                    accounts,
                    capabilities
                ]))
                .map_err(|_| ApiError::unavailable())?
            )
        );
        let mut primary = Map::new();
        if let Some(first) = first {
            primary.insert(PREVIEW.to_string(), json!(first));
        }
        Ok(
            json!({"capabilities":capabilities,"accounts":accounts,"primaryAccounts":primary,"username":actor.subject,"apiUrl":format!("{origin}/jmap"),"downloadUrl":format!("{origin}/jmap/download/{{accountId}}/{{blobId}}/{{name}}?type={{type}}"),"uploadUrl":format!("{origin}/jmap/upload/{{accountId}}"),"eventSourceUrl":format!("{origin}/jmap/events?types={{types}}&closeafter={{closeafter}}&ping={{ping}}"),"state":state}),
        )
    }
    pub async fn jmap(&self, verified: &Verified, origin: &str, body: Value) -> ApiResult<Value> {
        let request: Request = serde_json::from_value(body).map_err(|_| ApiError::invalid())?;
        if request.using.is_empty()
            || request.using.iter().any(|s| s != CORE && s != PREVIEW)
            || request.method_calls.len() > 16
            || request.created_ids.as_ref().is_some_and(|m| {
                m.len() > 1600
                    || m.iter().any(|(key, value)| {
                        !super::creation_ids::valid_id(key)
                            || value
                                .as_str()
                                .is_none_or(|s| !super::creation_ids::valid_id(s))
                    })
            })
        {
            return Err(ApiError::invalid());
        }
        let mut responses = Vec::new();
        let return_created = request.created_ids.is_some();
        let mut created = request.created_ids.unwrap_or_default();
        for (method, args, id) in request.method_calls {
            if id.len() > 128 || !args.is_object() {
                responses.push(json!(["error",{"type":"invalidArguments"},id]));
                continue;
            }
            self.actor(verified).await?;
            let mut args = match super::references::arguments(args, &responses) {
                Ok(args) => args,
                Err(code) => {
                    responses.push(json!(["error",{"type":code},id]));
                    continue;
                }
            };
            if matches!(
                method.as_str(),
                "Mailbox/set" | "Email/set" | "Email/import" | "Email/copy" | "EmailSubmission/set"
            ) && ["create", "emails"].iter().any(|field| {
                args.get(*field)
                    .and_then(Value::as_object)
                    .is_some_and(|items| {
                        items.keys().any(|key| !super::creation_ids::valid_id(key))
                    })
            }) {
                responses.push(json!(["error",{ "type":"invalidArguments" },id]));
                continue;
            }
            if super::creation_ids::arguments(&method, &mut args, &created).is_err() {
                responses.push(json!(["error",{"type":"invalidArguments"},id]));
                continue;
            }
            if method == "Core/echo" {
                responses.push(Value::Array(vec![
                    Value::String(method),
                    args,
                    Value::String(id),
                ]));
                continue;
            }
            if !request.using.iter().any(|s| s == PREVIEW) || !METHODS.contains(&method.as_str()) {
                responses.push(json!(["error",{"type":"unknownMethod"},id]));
                continue;
            }
            let actor = self.actor(verified).await?;
            let started = Instant::now();
            if method == "Email/copy" {
                let result = self.email_copy(&actor, args).await;
                observe_method(&method, started, &result);
                match result {
                    Ok(value) => {
                        super::creation_ids::collect(&value["copy"], &mut created);
                        responses.push(json!([method, value["copy"], id]));
                        if !value["implicit"].is_null() {
                            responses.push(json!([
                                value["implicit"]["name"],
                                value["implicit"]["arguments"],
                                id
                            ]));
                        }
                    }
                    Err(error) => {
                        responses.push(json!(["error",{"type":method_error(error.code)},id]))
                    }
                }
                continue;
            }
            if method == "EmailSubmission/set" {
                let result = self.submission_set(&actor, args).await;
                observe_method(&method, started, &result);
                match result {
                    Ok(value) => {
                        super::creation_ids::collect(&value["submission"], &mut created);
                        responses.push(json!([method, value["submission"], id]));
                        if !value["implicitEmail"].is_null() {
                            responses.push(json!(["Email/set", value["implicitEmail"], id]));
                        }
                    }
                    Err(error) => {
                        responses.push(json!(["error",{"type":method_error(error.code)},id]))
                    }
                };
                continue;
            }
            let result = match method.as_str() {
                "Mailbox/get" => self.mail_get(&actor, "Mailbox", args).await,
                "Email/get" => self.mail_get(&actor, "Email", args).await,
                "Email/parse" => self.email_parse(&actor, args).await,
                "Thread/get" => self.thread_get(&actor, args).await,
                "Email/prepareReply" => self.prepare_reply(&actor, args).await,
                "Mailbox/query" => self.mailbox_query(&actor, args).await,
                "Email/query" => self.mail_query(&actor, "Email", args).await,
                "Email/queryChanges" => self.query_changes(&actor, args).await,
                "Mailbox/queryChanges" => self.mailbox_query_changes(&actor, args).await,
                "Mailbox/changes" => self.mail_changes(&actor, "Mailbox", args).await,
                "Email/changes" => self.mail_changes(&actor, "Email", args).await,
                "Thread/changes" => self.mail_changes(&actor, "Thread", args).await,
                "Email/import" => self.mail_import_references(&actor, args, &created).await,
                "Email/set" => self.email_set_with_creations(&actor, args, &created).await,
                "Mailbox/set" => self.mailbox_set(&actor, args, &created).await,
                "Identity/get" => self.identity_get(&actor, args).await,
                "EmailSubmission/get" => self.submission_get(&actor, args).await,
                _ => unreachable!(),
            };
            observe_method(&method, started, &result);
            match result {
                Ok(value) => {
                    super::creation_ids::collect(&value, &mut created);
                    responses.push(Value::Array(vec![
                        Value::String(method),
                        value,
                        Value::String(id),
                    ]));
                }
                Err(error) => responses.push(json!(["error",{"type":method_error(error.code)},id])),
            }
        }
        let state = self.session(verified, origin).await?["state"].clone();
        let mut result = Value::Object(Map::from_iter([
            ("methodResponses".into(), Value::Array(responses)),
            ("sessionState".into(), state),
        ]));
        if return_created {
            result["createdIds"] = Value::Object(created);
        }
        Ok(result)
    }
}
