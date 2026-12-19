//! Canonical read projection and independent frozen operational provenance.
use super::{
    compose::Tx,
    error::{ApiError, ApiResult},
    header_projection::Block,
};
use serde_json::Value;
use sqlx::Row;

pub(super) const FIELDS: [&str; 11] = [
    "subject",
    "from",
    "to",
    "cc",
    "bcc",
    "replyTo",
    "sender",
    "messageId",
    "inReplyTo",
    "references",
    "sentAt",
];

#[derive(Clone)]
pub(super) struct Write {
    pub parsed: Value,
    pub format: i16,
    pub facts: Option<Value>,
    pub legacy: Option<Value>,
    pub seconds: Option<i64>,
    pub nanos: Option<i32>,
    pub context: Option<Value>,
}
impl Write {
    pub fn raw(raw: &[u8]) -> ApiResult<Self> {
        let legacy = super::content::parsed_metadata(raw)?;
        Self::project(raw, legacy, &mut crate::mime::WorkBudget::new(), false)
            .map(|(value, _)| value)
    }
    pub(super) fn import(
        raw: &[u8],
        work: &mut crate::mime::WorkBudget,
    ) -> ApiResult<(Self, Option<chrono::DateTime<chrono::Utc>>)> {
        let legacy = super::content::import_metadata(raw, work)?;
        let (value, block) = Self::project(raw, legacy, work, true)?;
        Ok((value, block.received_date(work)?))
    }
    fn project(
        raw: &[u8],
        mut legacy: Value,
        work: &mut crate::mime::WorkBudget,
        metered: bool,
    ) -> ApiResult<(Self, Block)> {
        super::body_cache::omit(&mut legacy);
        if metered {
            work.ensure(crate::mime::split(raw).0.len() * 64 + 1024)
                .map_err(super::mime_parts::parse_error)?;
        }
        let block = Block::parse(raw, work)?;
        let projection = block.conveniences(work)?;
        if metered {
            super::header_projection::charge_serialized(&legacy, work)?;
        }
        let mut parsed = legacy.clone();
        parsed
            .as_object_mut()
            .ok_or_else(ApiError::unavailable)?
            .extend(projection.fields);
        Ok((
            Self {
                parsed,
                format: 2,
                facts: None,
                legacy: Some(legacy),
                seconds: projection.date.map(|v| v.0),
                nanos: projection.date.map(|v| v.1),
                context: None,
            },
            block,
        ))
    }
    pub(super) fn import_clone(&self, work: &mut crate::mime::WorkBudget) -> ApiResult<Self> {
        for value in std::iter::once(&self.parsed)
            .chain(self.facts.iter())
            .chain(self.legacy.iter())
            .chain(self.context.iter())
        {
            // Prepared clone, then eventual SQLx JSON transfer, both admitted
            // before either allocation. The existing bytes are not reloaded.
            super::header_projection::charge_serialized(value, work)?;
            super::header_projection::charge_serialized(value, work)?;
        }
        // Two SQL transfers of at most300 hashes/one998-byte Message-ID plus
        // bounded keywords/result fields fit this conservative fixed allowance.
        work.charge(65536).map_err(super::mime_parts::parse_error)?;
        Ok(self.clone())
    }
    pub fn copied(row: &sqlx::postgres::PgRow) -> Self {
        let format: i16 = row.get("header_cache_format");
        Self {
            parsed: row.get("parsed"),
            format: format.max(1),
            facts: row.get("header_operational_facts"),
            legacy: if format == 0 {
                Some(row.get("parsed"))
            } else {
                None
            },
            seconds: row.get("sent_at_sort_seconds"),
            nanos: row.get("sent_at_sort_nanos"),
            context: None,
        }
    }
    pub async fn facts(&self, tx: &mut Tx<'_>) -> ApiResult<Value> {
        if let Some(facts) = &self.facts {
            return Ok(facts.clone());
        }
        let legacy = self.legacy.as_ref().ok_or_else(ApiError::unavailable)?;
        Ok(
            sqlx::query_scalar("SELECT engine_header_operational_facts_v1($1)")
                .bind(legacy)
                .fetch_one(&mut **tx)
                .await?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sha2::{Digest, Sha256};
    #[test]
    fn new_projection_is_canonical_while_operational_values_stay_legacy() {
        let value = Write::raw(b"Subject: first\r\nSubject: =?UTF-8?Q?caf=C3=A9?=\r\nMessage-ID: <first@example.invalid>\r\nMessage-ID: <last@example.invalid>\r\nDate: Sat, 31 Dec 2016 23:59:60 +0000\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n=GG").unwrap();
        assert_eq!(value.parsed["subject"], "caf\u{e9}");
        assert_eq!(value.legacy.as_ref().unwrap()["subject"], "first");
        assert_eq!(value.parsed["messageId"][0], "last@example.invalid");
        assert_eq!(
            value.legacy.as_ref().unwrap()["messageId"][0],
            "first@example.invalid"
        );
        assert_eq!(value.nanos, Some(1_000_000_000));
        assert!(FIELDS.iter().all(|f| value.parsed.get(f).is_some()));
        for key in ["bodyValues", "textBody", "htmlBody", "attachments"] {
            assert!(value.parsed.get(key).is_none());
        }
    }
    #[tokio::test]
    #[ignore = "requires disposable engine_auth_test_* PostgreSQL; SQL/Rust frozen-fact parity only"]
    async fn sql_facts_match_frozen_rust_extraction() {
        let url = std::fs::read_to_string(
            std::env::var("KURRIER_ENGINE_TEST_DATABASE_URL_FILE").unwrap(),
        )
        .unwrap();
        let address = url::Url::parse(url.trim()).unwrap();
        assert!(
            matches!(address.host_str(), Some("localhost" | "127.0.0.1"))
                && address.path().starts_with("/engine_auth_test_")
        );
        let pool = sqlx::PgPool::connect(url.trim()).await.unwrap();
        sqlx::migrate!().run(&pool).await.unwrap();
        let mut tokens = vec![
            "a@[x@y]".to_owned(),
            "a@[x\\y]".into(),
            "a@[x]y]".into(),
            "a..b@x".into(),
            ".a@x".into(),
            "a.@x".into(),
            "\"a\"@x".into(),
            "é@x".into(),
            "a@@x".into(),
            "a@[]".into(),
        ];
        for byte in 1..=127u8 {
            tokens.push(format!("a{}b@x", byte as char));
            tokens.push(format!("a@[x{}y]", byte as char));
        }
        tokens.push(format!("{}@x", "a".repeat(996)));
        tokens.push(format!("{}@x", "a".repeat(997)));
        for token in tokens {
            let actual: bool = sqlx::query_scalar("SELECT engine_operational_message_id_v1($1)")
                .bind(&token)
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(
                actual,
                super::super::threads::valid_message_id(&token),
                "validator vector"
            );
        }
        let array = (0..130)
            .map(|i| {
                if i % 9 == 0 {
                    json!(17)
                } else if i % 7 == 0 {
                    json!("invalid")
                } else {
                    json!(format!("{i}@example.invalid"))
                }
            })
            .collect::<Vec<_>>();
        for subject in [
            json!("Re: Cafe\u{301}"),
            json!("Re: Café"),
            Value::Null,
            json!(true),
            json!(["subject"]),
        ] {
            for first in [json!("bad"), json!("draft@example.invalid"), Value::Null] {
                let mut own = array.clone();
                own.insert(0, first);
                let parsed = json!({"subject":subject,"references":array,"inReplyTo":["duplicate@x","duplicate@x"],"messageId":own});
                let hashes = ["references", "inReplyTo", "messageId"]
                    .into_iter()
                    .flat_map(|f| super::super::threads::ids(&parsed, f))
                    .map(|id| format!("{:x}", Sha256::digest(id.as_bytes())))
                    .collect::<Vec<_>>();
                let draft = parsed["messageId"]
                    .as_array()
                    .and_then(|v| v.first())
                    .and_then(Value::as_str)
                    .filter(|id| super::super::threads::valid_message_id(id));
                let subject_hash: String = sqlx::query_scalar(
                    "SELECT encode(sha256(convert_to(engine_thread_subject($1),'UTF8')),'hex')",
                )
                .bind(parsed["subject"].as_str().unwrap_or_default())
                .fetch_one(&pool)
                .await
                .unwrap();
                let expected = json!({"version":1,"subjectHash":subject_hash,"orderedMessageHashes":hashes,"draftMessageId":draft});
                let actual: Value =
                    sqlx::query_scalar("SELECT engine_header_operational_facts_v1($1)")
                        .bind(&parsed)
                        .fetch_one(&pool)
                        .await
                        .unwrap();
                assert_eq!(actual, expected);
            }
        }
        pool.close().await;
    }
}
