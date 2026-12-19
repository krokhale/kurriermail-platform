use super::{
    error::{ApiError, ApiResult},
    header_cache::Write as CacheWrite,
    mail::{current, decode_state, state},
    models,
    store::{Actor, Kernel},
};
use mail_builder::MessageBuilder;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Row, Transaction};
use std::collections::BTreeMap;
use uuid::Uuid;
pub(super) type Tx<'a> = Transaction<'a, Postgres>;
pub(super) struct Intent {
    pub account: Uuid,
    pub id: Uuid,
    pub fingerprint: String,
}
impl Intent {
    pub fn new(account: Uuid, id: Uuid, method: &str, args: &Value) -> ApiResult<Self> {
        Ok(Self {
            account,
            id,
            fingerprint: format!(
                "{:x}",
                Sha256::digest(
                    serde_json::to_vec(&json!([method, args])).map_err(|_| ApiError::invalid())?
                )
            ),
        })
    }
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Address {
    pub email: String,
    pub name: Option<String>,
}
pub(super) fn email(text: &str) -> ApiResult<String> {
    if text.is_empty()
        || text.len() > 254
        || !text.is_ascii()
        || text.bytes().any(|b| {
            b.is_ascii_control() || b.is_ascii_whitespace() || b"<>(),;:\\[]\"".contains(&b)
        })
    {
        return Err(ApiError::invalid());
    }
    let (local, domain) = text.split_once('@').ok_or_else(ApiError::invalid)?;
    if local.is_empty()
        || domain.is_empty()
        || domain.contains('@')
        || local.starts_with('.')
        || local.ends_with('.')
        || text.contains("..")
    {
        return Err(ApiError::invalid());
    }
    Ok(text.to_ascii_lowercase())
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DraftSet {
    account_id: Uuid,
    kurrier_client_mutation_id: Uuid,
    kurrier_replace_draft_id: Option<Uuid>,
    if_in_state: Option<String>,
    create: BTreeMap<String, Draft>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Draft {
    #[serde(default)]
    kurrier_reply_context: Value,
    from: Vec<Address>,
    #[serde(default)]
    to: Vec<Address>,
    #[serde(default)]
    cc: Vec<Address>,
    #[serde(default)]
    bcc: Vec<Address>,
    #[serde(default)]
    subject: String,
    #[serde(default)]
    in_reply_to: Vec<String>,
    #[serde(default)]
    references: Vec<String>,
    text_body: Vec<TextPart>,
    body_values: BTreeMap<String, BodyValue>,
    mailbox_ids: BTreeMap<Uuid, bool>,
    keywords: BTreeMap<String, bool>,
    #[serde(default)]
    attachments: Vec<Attachment>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TextPart {
    part_id: String,
    #[serde(rename = "type")]
    kind: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BodyValue {
    value: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Attachment {
    blob_id: String,
    #[serde(rename = "type")]
    kind: String,
    name: String,
}
pub(super) struct NewEmail {
    pub id: Uuid,
    pub thread: Option<Uuid>,
    pub hash: String,
    pub size: i64,
    pub parsed: CacheWrite,
    pub keywords: Value,
    pub folders: Vec<Uuid>,
}
fn invalid_context_result(account: Uuid, at: i64, creation: &str) -> Value {
    json!({"accountId":account,"oldState":state(account,"Email",at),"newState":state(account,"Email",at),"created":{},"notCreated":{creation:{"type":"invalidReplyContext"}},"updated":{},"notUpdated":{},"destroyed":[],"notDestroyed":{}})
}
impl Kernel {
    pub(super) async fn replay_mail(
        &self,
        tx: &mut Tx<'_>,
        actor: &Actor,
        intent: &Intent,
    ) -> ApiResult<Option<Value>> {
        self.lock_account(tx, actor, intent.account, true).await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!(
                "mail:{}:{}:{}",
                intent.account, actor.principal, intent.id
            ))
            .execute(&mut **tx)
            .await?;
        let row=sqlx::query("SELECT fingerprint,result FROM engine_mail_mutations WHERE account_id=$1 AND tenant_id=$2 AND principal_id=$3 AND mutation_id=$4").bind(intent.account).bind(actor.tenant).bind(actor.principal).bind(intent.id).fetch_optional(&mut **tx).await?;
        row.map(|r| {
            if r.get::<String, _>("fingerprint") == intent.fingerprint {
                Ok(r.get("result"))
            } else {
                Err(ApiError {
                    status: 409,
                    code: "idempotencyConflict",
                })
            }
        })
        .transpose()
    }
    pub(super) async fn finish_mail(
        &self,
        tx: &mut Tx<'_>,
        actor: &Actor,
        intent: &Intent,
        result: &Value,
    ) -> ApiResult<()> {
        sqlx::query("INSERT INTO engine_mail_mutations(account_id,tenant_id,principal_id,mutation_id,fingerprint,result) VALUES($1,$2,$3,$4,$5,$6)").bind(intent.account).bind(actor.tenant).bind(actor.principal).bind(intent.id).bind(&intent.fingerprint).bind(result).execute(&mut **tx).await?;
        Ok(())
    }
    pub(super) async fn send_identity(
        &self,
        tx: &mut Tx<'_>,
        actor: &Actor,
        account: Uuid,
        identity: Uuid,
    ) -> ApiResult<String> {
        sqlx::query_scalar("SELECT d.email FROM engine_send_as s JOIN engine_addresses d ON d.id=s.address_id WHERE s.account_id=$1 AND s.principal_id=$2 AND d.id=$3 AND d.tenant_id=$4 AND d.active").bind(account).bind(actor.principal).bind(identity).bind(actor.tenant).fetch_optional(&mut **tx).await?.ok_or_else(ApiError::forbidden)
    }
    pub(super) async fn load_bytes(&self, hash: String) -> ApiResult<Vec<u8>> {
        let permit = self
            .object_slots
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| ApiError::unavailable())?;
        self.blobs
            .load(&hash, std::sync::Arc::new(permit))
            .await
            .map_err(|_| ApiError::unavailable())?
            .ok_or_else(ApiError::unavailable)
    }
    pub(super) async fn insert_email(
        &self,
        tx: &mut Tx<'_>,
        account: Uuid,
        mut value: NewEmail,
    ) -> ApiResult<Uuid> {
        let facts = value.parsed.facts(tx).await?;
        let thread = self
            .assign_thread(tx, account, &facts, value.thread)
            .await?;
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM engine_emails WHERE account_id=$1 AND thread_id=$2)",
        )
        .bind(account)
        .bind(thread)
        .fetch_one(&mut **tx)
        .await?;
        super::body_cache::omit(&mut value.parsed.parsed);
        sqlx::query("INSERT INTO engine_emails(id,account_id,blob_hash,size,received_at,thread_id,keywords,parsed,header_cache_format,header_operational_facts,sent_at_sort_seconds,sent_at_sort_nanos,reply_parent_context,header_cache_fingerprint) VALUES($1,$2,$3,$4,now(),$5,$6,$7,$8,$9,$10,$11,$12,engine_header_cache_fingerprint_v2($1,$2,$3,$4,$5,$8,$7,$9,$10,$11,$12))")
            .bind(value.id).bind(account).bind(value.hash).bind(value.size).bind(thread).bind(value.keywords).bind(value.parsed.parsed).bind(value.parsed.format).bind(facts).bind(value.parsed.seconds).bind(value.parsed.nanos).bind(value.parsed.context).execute(&mut **tx).await?;
        let mut changes = vec![
            ("Email", value.id, "created"),
            ("Thread", thread, if exists { "updated" } else { "created" }),
        ];
        for folder in value.folders {
            let uid = Self::allocate_uid(tx, account, folder).await?;
            sqlx::query("INSERT INTO engine_memberships(id,account_id,folder_id,email_id,uid) VALUES($1,$2,$3,$4,$5)").bind(Uuid::new_v4()).bind(account).bind(folder).bind(value.id).bind(uid).execute(&mut **tx).await?;
            changes.push(("Mailbox", folder, "updated"));
        }
        Self::changes(tx, account, &changes).await?;
        Ok(thread)
    }
    pub(super) async fn draft_set(&self, actor: &Actor, args: Value) -> ApiResult<Value> {
        let request: DraftSet = models::input(&args)?;
        if request.create.len() != 1
            || request.kurrier_replace_draft_id.is_some() && request.if_in_state.is_none()
        {
            return Err(ApiError::invalid());
        }
        let intent = Intent::new(
            request.account_id,
            request.kurrier_client_mutation_id,
            "Email/set",
            &args,
        )?;
        let mut tx = self.pool.begin().await?;
        if let Some(result) = self.replay_mail(&mut tx, actor, &intent).await? {
            tx.commit().await?;
            return Ok(result);
        }
        let initial_state = current(&mut tx, request.account_id, "Email").await?;
        if request.if_in_state.as_ref().is_some_and(|s| {
            decode_state(s, request.account_id, "Email").ok() != Some(initial_state)
        }) {
            return Err(ApiError {
                status: 409,
                code: "stateMismatch",
            });
        }
        let drafts: Uuid = sqlx::query_scalar(
            "SELECT id FROM engine_folders WHERE account_id=$1 AND role='drafts'",
        )
        .bind(request.account_id)
        .fetch_one(&mut *tx)
        .await?;
        let (creation, draft) = request.create.into_iter().next().expect("one create");
        models::text(&creation, 128)?;
        if draft.from.len() != 1
            || draft.to.len() + draft.cc.len() + draft.bcc.len() > 50
            || draft.subject.len() > 4096
            || draft.subject.chars().any(char::is_control)
            || draft.in_reply_to.len() > 100
            || draft.references.len() > 100
            || draft
                .in_reply_to
                .iter()
                .chain(&draft.references)
                .any(|id| !super::threads::valid_message_id(id))
            || draft.text_body.len() != 1
            || draft.body_values.len() != 1
            || draft.attachments.len() > 10
            || draft.mailbox_ids != BTreeMap::from([(drafts, true)])
            || draft.keywords.get("$draft") != Some(&true)
            || draft
                .keywords
                .iter()
                .any(|(k, v)| !v || !["$draft", "$seen"].contains(&k.as_str()))
        {
            return Err(ApiError::invalid());
        }
        let mut sender = None;
        for address in draft
            .from
            .iter()
            .chain(&draft.to)
            .chain(&draft.cc)
            .chain(&draft.bcc)
        {
            let normalized = email(&address.email)?;
            if let Some(name) = &address.name
                && (name.len() > 512 || name.chars().any(char::is_control))
            {
                return Err(ApiError::invalid());
            }
            if sender.is_none() {
                sender = Some(normalized);
            }
        }
        let sender = sender.expect("one sender");
        let identity:Uuid=sqlx::query_scalar("SELECT d.id FROM engine_send_as s JOIN engine_addresses d ON d.id=s.address_id WHERE s.account_id=$1 AND s.principal_id=$2 AND d.email=$3 AND d.active").bind(request.account_id).bind(actor.principal).bind(&sender).fetch_optional(&mut *tx).await?.ok_or_else(ApiError::forbidden)?;
        let part = &draft.text_body[0];
        if part.kind != "text/plain" || part.part_id.len() > 64 {
            return Err(ApiError::invalid());
        }
        let text = draft
            .body_values
            .get(&part.part_id)
            .ok_or_else(ApiError::invalid)?
            .value
            .clone();
        if text.len() > 32768 || text.contains('\0') {
            return Err(ApiError::invalid());
        }
        let mut loaded = Vec::new();
        let mut upload_ids = Vec::new();
        let mut total = 0;
        for attachment in &draft.attachments {
            models::text(&attachment.name, 256)?;
            let (major, minor) = attachment
                .kind
                .split_once('/')
                .ok_or_else(ApiError::invalid)?;
            if major.is_empty()
                || minor.is_empty()
                || attachment.kind.len() > 128
                || !attachment
                    .kind
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/!#$&^_.+-".contains(&b))
            {
                return Err(ApiError::invalid());
            }
            let upload = models::uuid(
                attachment
                    .blob_id
                    .strip_prefix("u_")
                    .ok_or_else(ApiError::invalid)?,
            )?;
            let row=sqlx::query("SELECT blob_hash,size FROM engine_uploads WHERE id=$1 AND tenant_id=$2 AND account_id=$3 AND principal_id=$4 AND expires_at>now()").bind(upload).bind(actor.tenant).bind(request.account_id).bind(actor.principal).fetch_one(&mut *tx).await?;
            total += row.get::<i64, _>("size");
            if total > 8 * 1024 * 1024 {
                return Err(ApiError {
                    status: 413,
                    code: "tooLarge",
                });
            }
            loaded.push((
                attachment.kind.clone(),
                attachment.name.clone(),
                row.get::<String, _>("blob_hash"),
            ));
            upload_ids.push(upload);
        }
        let replaced = if let Some(old_id) = request.kurrier_replace_draft_id {
            Some(sqlx::query("SELECT e.thread_id,e.parsed,e.reply_parent_context,COALESCE(e.header_operational_facts,engine_header_operational_facts_v1(e.parsed)) AS operational_facts FROM engine_emails e JOIN engine_memberships m ON m.email_id=e.id WHERE e.id=$1 AND e.account_id=$2 AND m.folder_id=$3 AND e.keywords ? '$draft'")
                .bind(old_id).bind(request.account_id).bind(drafts).fetch_optional(&mut *tx).await?.ok_or_else(ApiError::conflict)?)
        } else {
            None
        };
        let prior_thread = if let Some(row) = &replaced {
            let parsed: Value = row.get("parsed");
            if super::reply_context::subject_key(
                &mut tx,
                parsed["subject"].as_str().unwrap_or_default(),
            )
            .await?
                == super::reply_context::subject_key(&mut tx, &draft.subject).await?
            {
                Some(row.get::<Uuid, _>("thread_id"))
            } else {
                None
            }
        } else {
            None
        };
        let prior_facts = replaced
            .as_ref()
            .map(|r| r.get::<Value, _>("operational_facts"));
        let message_id = prior_facts
            .as_ref()
            .and_then(|p| p.get("draftMessageId"))
            .and_then(Value::as_str)
            .filter(|s| super::threads::valid_message_id(s))
            .map(str::to_owned);
        let explicit_context = args["create"][&creation]
            .get("kurrierReplyContext")
            .map(|_| &draft.kurrier_reply_context);
        let mut reply_plan = match self
            .draft_reply_plan(
                &mut tx,
                request.account_id,
                super::reply_context::Input {
                    supplied: explicit_context,
                    prior: replaced.as_ref(),
                    subject: &draft.subject,
                    in_reply_to: &draft.in_reply_to,
                    references: &draft.references,
                    ordinary: prior_thread,
                },
            )
            .await
        {
            Ok(plan) => plan,
            Err(error) if error.code == "invalidReplyContext" => {
                let at = current(&mut tx, request.account_id, "Email").await?;
                tx.commit().await?;
                return Ok(invalid_context_result(request.account_id, at, &creation));
            }
            Err(error) => return Err(error),
        };
        tx.commit().await?;
        let mut attachments = Vec::new();
        for (kind, name, hash) in loaded {
            attachments.push((kind, name, self.load_bytes(hash).await?));
        }
        let id = Uuid::new_v4();
        let permit = self
            .object_slots
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| ApiError::unavailable())?;
        let (raw, mut parsed, keywords) = tokio::task::spawn_blocking(move || -> ApiResult<_> {
            let _permit = permit;
            let addresses = |v: Vec<Address>| {
                v.into_iter()
                    .map(|a| (a.name.unwrap_or_default(), a.email))
                    .collect::<Vec<_>>()
            };
            let mut builder = MessageBuilder::new()
                .message_id(message_id.unwrap_or_else(|| format!("{id}@kurriermail.local")))
                .from(addresses(draft.from))
                .subject(draft.subject)
                .text_body(text);
            if !draft.in_reply_to.is_empty() {
                builder = builder.in_reply_to(draft.in_reply_to);
            }
            if !draft.references.is_empty() {
                builder = builder.references(draft.references);
            }
            if !draft.to.is_empty() {
                builder = builder.to(addresses(draft.to));
            }
            if !draft.cc.is_empty() {
                builder = builder.cc(addresses(draft.cc));
            }
            if !draft.bcc.is_empty() {
                builder = builder.bcc(addresses(draft.bcc));
            }
            for (kind, name, bytes) in attachments {
                builder = builder.attachment(kind, name, bytes);
            }
            let raw = builder
                .write_to_vec()
                .map_err(|_| ApiError::unavailable())?;
            if raw.len() > crate::blob::MAX_BLOB {
                return Err(ApiError {
                    status: 413,
                    code: "tooLarge",
                });
            }
            let parsed = CacheWrite::raw(&raw)?;
            Ok((raw, parsed, json!(draft.keywords)))
        })
        .await
        .map_err(|_| ApiError::unavailable())??;
        let size = raw.len() as i64;
        let hash = self.put_bytes(raw).await?;
        let mut tx = self.pool.begin().await?;
        if let Some(result) = self.replay_mail(&mut tx, actor, &intent).await? {
            tx.commit().await?;
            return Ok(result);
        }
        let old = current(&mut tx, request.account_id, "Email").await?;
        if request
            .if_in_state
            .is_some_and(|s| decode_state(&s, request.account_id, "Email").ok() != Some(old))
        {
            return Err(ApiError {
                status: 409,
                code: "stateMismatch",
            });
        }
        if self
            .send_identity(&mut tx, actor, request.account_id, identity)
            .await?
            != sender
        {
            return Err(ApiError::conflict());
        }
        if !upload_ids.is_empty() {
            let count:i64=sqlx::query_scalar("SELECT count(*) FROM engine_uploads WHERE id=ANY($1) AND account_id=$2 AND principal_id=$3 AND expires_at>now()").bind(&upload_ids).bind(request.account_id).bind(actor.principal).fetch_one(&mut *tx).await?;
            let unique = upload_ids.iter().collect::<std::collections::BTreeSet<_>>();
            if count != unique.len() as i64 {
                return Err(ApiError::not_found());
            }
        }
        if let Some(old_id) = request.kurrier_replace_draft_id {
            let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM engine_emails e JOIN engine_memberships m ON m.email_id=e.id WHERE e.id=$1 AND e.account_id=$2 AND m.folder_id=$3 AND e.keywords ? '$draft')").bind(old_id).bind(request.account_id).bind(drafts).fetch_one(&mut *tx).await?;
            if !valid {
                return Err(ApiError::conflict());
            }
        }
        if let Err(error) = self
            .check_reply_plan(&mut tx, request.account_id, &mut reply_plan, prior_thread)
            .await
        {
            if error.code == "invalidReplyContext" {
                tx.commit().await?;
                return Ok(invalid_context_result(request.account_id, old, &creation));
            }
            return Err(error);
        }
        parsed.context = reply_plan.context;
        let thread = self
            .insert_email(
                &mut tx,
                request.account_id,
                NewEmail {
                    id,
                    thread: reply_plan.preferred,
                    hash,
                    size,
                    parsed,
                    keywords,
                    folders: vec![drafts],
                },
            )
            .await?;
        let destroyed = if let Some(old_id) = request.kurrier_replace_draft_id {
            self.destroy_email(&mut tx, actor, request.account_id, old_id)
                .await?;
            vec![old_id]
        } else {
            Vec::new()
        };
        self.record_mail_audit(&mut tx, actor, "email.draft.create", id)
            .await?;
        let after = current(&mut tx, request.account_id, "Email").await?;
        let result = json!({"accountId":request.account_id,"oldState":state(request.account_id,"Email",old),"newState":state(request.account_id,"Email",after),"created":{creation:{"id":id,"blobId":format!("e_{id}"),"threadId":thread,"size":size}},"notCreated":{},"updated":{},"notUpdated":{},"destroyed":destroyed,"notDestroyed":{}});
        self.finish_mail(&mut tx, actor, &intent, &result).await?;
        tx.commit().await?;
        Ok(result)
    }
    pub(super) async fn identity_get(&self, actor: &Actor, args: Value) -> ApiResult<Value> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Get {
            account_id: Uuid,
            ids: Option<Vec<Uuid>>,
            properties: Option<Vec<String>>,
        }
        let args: Get = models::input(&args)?;
        let allowed = [
            "id",
            "name",
            "email",
            "replyTo",
            "bcc",
            "textSignature",
            "htmlSignature",
            "mayDelete",
        ];
        if args.ids.as_ref().is_some_and(|v| v.len() > 100)
            || args
                .properties
                .as_ref()
                .is_some_and(|p| p.iter().any(|s| !allowed.contains(&s.as_str())))
        {
            return Err(ApiError::invalid());
        }
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, args.account_id, true)
            .await?;
        let rows=sqlx::query("SELECT d.id,d.email,a.display_name FROM engine_send_as s JOIN engine_addresses d ON d.id=s.address_id JOIN engine_accounts a ON a.id=s.account_id WHERE s.account_id=$1 AND s.principal_id=$2 AND d.active ORDER BY d.id LIMIT 101").bind(args.account_id).bind(actor.principal).fetch_all(&mut *tx).await?;
        if rows.len() > 100 {
            return Err(ApiError {
                status: 400,
                code: "tooManyIdentities",
            });
        }
        let mut list = Vec::new();
        let mut all = Vec::new();
        let mut found = Vec::new();
        for row in rows {
            let id: Uuid = row.get("id");
            let mut value = json!({"id":id,"name":row.get::<String,_>("display_name"),"email":row.get::<String,_>("email"),"replyTo":[],"bcc":[],"textSignature":"","htmlSignature":"","mayDelete":false});
            all.push(value.clone());
            if args.ids.as_ref().is_some_and(|v| !v.contains(&id)) {
                continue;
            }
            found.push(id);
            if let Some(properties) = &args.properties {
                value
                    .as_object_mut()
                    .expect("object")
                    .retain(|k, _| k == "id" || properties.contains(k));
            }
            list.push(value);
        }
        let state = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&all).map_err(|_| ApiError::unavailable())?)
        );
        let not_found = args
            .ids
            .unwrap_or_default()
            .into_iter()
            .filter(|id| !found.contains(id))
            .collect::<Vec<_>>();
        tx.commit().await?;
        Ok(json!({"accountId":args.account_id,"state":state,"list":list,"notFound":not_found}))
    }
}
