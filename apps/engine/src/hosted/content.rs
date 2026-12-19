use super::{
    error::{ApiError, ApiResult},
    store::{Actor, Kernel},
};
use mailparse::MailHeaderMap;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use uuid::Uuid;

pub fn raw_blob_id(id: Uuid) -> String {
    format!("e_{id}")
}
pub fn upload_blob_id(id: Uuid) -> String {
    format!("u_{id}")
}
pub(super) fn parsed_metadata(raw: &[u8]) -> ApiResult<Value> {
    let mail = crate::mime::parse_multipart_tree(raw).map_err(|_| ApiError {
        status: 400,
        code: "invalidEmail",
    })?;
    metadata(&mail, None)
}
pub(super) fn import_metadata(raw: &[u8], work: &mut crate::mime::WorkBudget) -> ApiResult<Value> {
    let mail = crate::mime::parse_import_budgeted(raw, work).map_err(|e| {
        if e.is::<crate::mime::WorkLimit>() {
            ApiError {
                status: 413,
                code: "tooLarge",
            }
        } else {
            ApiError {
                status: 400,
                code: "invalidEmail",
            }
        }
    })?;
    metadata(&mail, Some(work))
}
fn metadata_charge(work: &mut Option<&mut crate::mime::WorkBudget>, bytes: usize) -> ApiResult<()> {
    if let Some(work) = work.as_deref_mut() {
        work.charge(bytes).map_err(super::mime_parts::parse_error)?;
    }
    Ok(())
}
fn metadata(
    mail: &mailparse::ParsedMail<'_>,
    mut work: Option<&mut crate::mime::WorkBudget>,
) -> ApiResult<Value> {
    if let Some(work) = work.as_deref_mut() {
        work.ensure(crate::mime::split(mail.raw_bytes).0.len() * 64 + 1024)
            .map_err(super::mime_parts::parse_error)?;
    }
    let mut metadata = parsed_headers(mail);
    let mut pending = vec![(mail, "1".to_string())];
    let mut text = Vec::new();
    let mut html = Vec::new();
    let mut values = Map::new();
    let mut attachments = Vec::new();
    let mut remaining = 65536;
    while let Some((part, id)) = pending.pop() {
        if !part.subparts.is_empty() {
            for (i, child) in part.subparts.iter().enumerate().rev() {
                metadata_charge(&mut work, id.len() + 5)?;
                pending.push((child, format!("{id}.{}", i + 1)));
            }
            continue;
        }
        if let Some(work) = work.as_deref_mut() {
            work.ensure(crate::mime::split(part.raw_bytes).0.len() * 64 + 1024)
                .map_err(super::mime_parts::parse_error)?;
        }
        let disposition = part.get_content_disposition();
        let content_type = part.ctype.mimetype.to_ascii_lowercase();
        let name = disposition
            .params
            .get("filename")
            .or_else(|| part.ctype.params.get("name"))
            .cloned();
        use mailparse::body::Body;
        let encoded_body = if work.is_some() {
            let (raw, decode, text) = match part.get_body_encoded() {
                Body::Base64(v) => (v.get_raw(), 2, 5),
                // Robust QP keeps a filtered copy and normalizes LF to CRLF:
                // decoded bytes can be twice the encoded input, not merely n.
                Body::QuotedPrintable(v) => (v.get_raw(), 3, 9),
                Body::SevenBit(v) | Body::EightBit(v) => (v.get_raw(), 1, 0),
                Body::Binary(v) => (v.get_raw(), 1, 0),
            };
            // Keep the library's existing robust body semantics. Meter decoder
            // buffers BEFORE allocation, only on the selected import path.
            metadata_charge(&mut work, raw.len() * decode)?;
            Some((raw, text))
        } else {
            None
        };
        let body_part = json!({"partId":id,"type":content_type,"name":name,"charset":part.ctype.charset,"size":part.get_body_raw().map(|b|b.len()).unwrap_or(0)});
        if let Some(work) = work.as_deref_mut() {
            super::header_projection::charge_serialized(&body_part, work)?;
        }
        if disposition.disposition != mailparse::DispositionType::Attachment
            && matches!(content_type.as_str(), "text/plain" | "text/html")
        {
            if let Some((raw, encoded_text_bound)) = encoded_body {
                let charset = charset::Charset::for_label(part.ctype.charset.as_bytes());
                let plain_bound = encoded_text_bound == 0
                    && (charset.map_or(raw.is_ascii(), |c| {
                        c.is_ascii_compatible() && raw.is_ascii()
                            || c.name() == "UTF-8" && std::str::from_utf8(raw).is_ok()
                    }));
                metadata_charge(
                    &mut work,
                    raw.len()
                        * if plain_bound {
                            1
                        } else if encoded_text_bound != 0 {
                            encoded_text_bound
                        } else {
                            3
                        },
                )?;
            }
            let decoded = part.get_body();
            let encoding_problem = decoded.is_err();
            let mut value = decoded.unwrap_or_default();
            let mut cutoff = value.len().min(remaining);
            while !value.is_char_boundary(cutoff) {
                cutoff -= 1;
            }
            let truncated = cutoff < value.len();
            value.truncate(cutoff);
            remaining -= cutoff;
            metadata_charge(&mut work, id.len() + value.len())?;
            values.insert(
                id.clone(),
                json!({"value":value,"isEncodingProblem":encoding_problem,"isTruncated":truncated}),
            );
            if content_type == "text/plain" {
                text.push(body_part);
            } else {
                html.push(body_part);
            }
        } else {
            attachments.push(body_part);
        }
    }
    metadata_charge(&mut work, 1024)?;
    let preview = values
        .values()
        .filter_map(|v| v["value"].as_str())
        .next()
        .unwrap_or_default()
        .chars()
        .take(256)
        .collect::<String>();
    metadata.insert("preview".into(), json!(preview));
    metadata.insert("textBody".into(), json!(text));
    metadata.insert("htmlBody".into(), json!(html));
    metadata.insert("hasAttachment".into(), json!(!attachments.is_empty()));
    metadata.insert("attachments".into(), json!(attachments));
    metadata.insert("bodyValues".into(), Value::Object(values));
    if let Some(work) = work {
        super::header_projection::charge_serialized(&metadata, work)?;
    }
    Ok(Value::Object(metadata))
}
pub(super) fn parsed_headers(mail: &mailparse::ParsedMail<'_>) -> Map<String, Value> {
    let mut metadata = Map::new();
    for field in ["subject", "messageId", "inReplyTo", "references", "sentAt"] {
        metadata.insert(field.to_owned(), Value::Null);
    }
    for (field, header) in [
        ("subject", "Subject"),
        ("messageId", "Message-ID"),
        ("inReplyTo", "In-Reply-To"),
        ("references", "References"),
        ("sentAtHeader", "Date"),
    ] {
        if let Some(value) = mail.headers.get_first_value(header) {
            let normalized = if matches!(field, "messageId" | "inReplyTo" | "references") {
                let ids = super::threads::message_ids(&value);
                if ids.is_empty() {
                    Value::Null
                } else {
                    json!(ids)
                }
            } else if field == "sentAtHeader" {
                mailparse::dateparse(&value)
                    .ok()
                    .and_then(|t| chrono::DateTime::<chrono::Utc>::from_timestamp(t, 0))
                    .map(|t| json!(t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)))
                    .unwrap_or(Value::Null)
            } else {
                json!(value)
            };
            metadata.insert(
                if field == "sentAtHeader" {
                    "sentAt"
                } else {
                    field
                }
                .to_owned(),
                normalized,
            );
        }
    }
    for (field, header) in [
        ("from", "From"),
        ("to", "To"),
        ("cc", "Cc"),
        ("bcc", "Bcc"),
        ("replyTo", "Reply-To"),
        ("sender", "Sender"),
    ] {
        let value = mail.headers.get_first_value(header).unwrap_or_default();
        let mut addresses = Vec::new();
        if let Ok(parsed) = mailparse::addrparse(&value) {
            for address in parsed.iter() {
                let singles: Vec<&mailparse::SingleInfo> = match address {
                    mailparse::MailAddr::Single(info) => vec![info],
                    mailparse::MailAddr::Group(group) => group.addrs.iter().collect(),
                };
                for single in singles {
                    addresses.push(json!({"name":single.display_name,"email":single.addr}));
                }
            }
        }
        metadata.insert(field.to_owned(), json!(addresses));
    }
    metadata
}
impl Kernel {
    pub async fn put_bytes(&self, bytes: Vec<u8>) -> ApiResult<String> {
        if bytes.len() > crate::blob::MAX_BLOB {
            return Err(ApiError {
                status: 413,
                code: "tooLarge",
            });
        }
        let permit = self
            .object_slots
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| ApiError::unavailable())?;
        let lease = std::sync::Arc::new(permit);
        let hash_lease = lease.clone();
        let (hash, bytes) = tokio::task::spawn_blocking(move || {
            let _lease = hash_lease;
            (format!("{:x}", Sha256::digest(&bytes)), bytes)
        })
        .await
        .map_err(|_| ApiError::unavailable())?;
        self.blobs
            .put(&hash, bytes.clone(), lease.clone())
            .await
            .map_err(|_| ApiError::unavailable())?;
        let readback = self
            .blobs
            .load(&hash, lease)
            .await
            .map_err(|_| ApiError::unavailable())?
            .ok_or_else(ApiError::unavailable)?;
        if readback != bytes {
            return Err(ApiError::unavailable());
        }
        Ok(hash)
    }
    pub async fn upload(
        &self,
        actor: &Actor,
        account: Uuid,
        bytes: Vec<u8>,
        content_type: &str,
    ) -> ApiResult<Value> {
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, account, true).await?;
        tx.commit().await?;
        let size = bytes.len() as i64;
        let hash = self.put_bytes(bytes).await?;
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, account, true).await?;
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO engine_uploads(id,tenant_id,account_id,principal_id,blob_hash,size,content_type) VALUES($1,$2,$3,$4,$5,$6,$7)").bind(id).bind(actor.tenant).bind(account).bind(actor.principal).bind(hash).bind(size).bind(content_type).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(json!({"accountId":account,"blobId":upload_blob_id(id),"type":content_type,"size":size}))
    }
    pub async fn download(
        &self,
        actor: &Actor,
        account: Uuid,
        blob: &str,
    ) -> ApiResult<(Vec<u8>, String)> {
        if blob.starts_with("d1_") {
            return self.download_derived(actor, account, blob).await;
        }
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, account, false).await?;
        let (hash, kind, path) = Self::download_reference(&mut tx, actor, account, blob).await?;
        tx.commit().await?;
        let lease = std::sync::Arc::new(
            self.object_slots
                .clone()
                .acquire_owned()
                .await
                .map_err(|_| ApiError::unavailable())?,
        );
        let bytes = self
            .blobs
            .load(&hash, lease.clone())
            .await
            .map_err(|_| ApiError::unavailable())?
            .ok_or_else(ApiError::unavailable)?;
        let (bytes, kind) = if let Some(path) = path {
            tokio::task::spawn_blocking(move || {
                let _lease = lease;
                super::mime_parts::extract(&bytes, &path)
            })
            .await
            .map_err(|_| ApiError::unavailable())??
        } else {
            drop(lease);
            (bytes, kind)
        };
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, account, false).await?;
        if Self::download_reference(&mut tx, actor, account, blob)
            .await?
            .0
            != hash
        {
            return Err(ApiError::not_found());
        }
        tx.commit().await?;
        Ok((bytes, kind))
    }
    async fn download_reference(
        tx: &mut super::compose::Tx<'_>,
        actor: &Actor,
        account: Uuid,
        blob: &str,
    ) -> ApiResult<(String, String, Option<String>)> {
        if let Some(id) = blob.strip_prefix("u_") {
            let row=sqlx::query("SELECT blob_hash,content_type FROM engine_uploads WHERE id=$1 AND account_id=$2 AND tenant_id=$3 AND principal_id=$4 AND expires_at>now()").bind(Uuid::parse_str(id).map_err(|_|ApiError::not_found())?).bind(account).bind(actor.tenant).bind(actor.principal).fetch_one(&mut **tx).await?;
            return Ok((row.get("blob_hash"), row.get("content_type"), None));
        }
        let (id, path) = if let Some(id) = blob.strip_prefix("e_") {
            (
                Uuid::parse_str(id).map_err(|_| ApiError::not_found())?,
                None,
            )
        } else {
            let (id, path) = super::mime_parts::parse_blob(blob)?;
            (id, Some(path))
        };
        let hash: String =
            sqlx::query_scalar("SELECT blob_hash FROM engine_emails WHERE id=$1 AND account_id=$2")
                .bind(id)
                .bind(account)
                .fetch_one(&mut **tx)
                .await?;
        Ok((hash, "message/rfc822".into(), path))
    }
}
