use super::{
    auth::{Authenticator, TokenKind},
    error::{ApiError, ApiResult},
    store::Kernel,
};
use http_body_util::{BodyExt, Full, Limited, combinators::UnsyncBoxBody};
use hyper::{
    Request, Response,
    body::{Bytes, Incoming},
    header,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use std::{
    convert::Infallible,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::io::{AsyncRead, AsyncWrite};
use uuid::Uuid;
pub(super) type Body = UnsyncBoxBody<Bytes, Infallible>;
#[derive(Clone)]
pub struct Service {
    pub kernel: Kernel,
    pub auth: Arc<Authenticator>,
    pub origin: String,
}
fn response(status: u16, value: Value) -> Response<Body> {
    let mut response = Response::new(
        Full::new(Bytes::from(serde_json::to_vec(&value).unwrap_or_default())).boxed_unsync(),
    );
    *response.status_mut() =
        hyper::StatusCode::from_u16(status).unwrap_or(hyper::StatusCode::INTERNAL_SERVER_ERROR);
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("application/json"),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    if status == 401 {
        response.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            header::HeaderValue::from_static("Bearer"),
        );
    }
    response
}
fn download_headers(name: &str, query: Option<&str>, derived: &str) -> ApiResult<(String, String)> {
    let name = percent_encoding::percent_decode_str(name)
        .decode_utf8()
        .map_err(|_| ApiError::invalid())?;
    if name.is_empty()
        || name.len() > 255
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
        || matches!(name.as_ref(), "." | "..")
    {
        return Err(ApiError::invalid());
    }
    let mut kind = derived.to_string();
    let mut seen = false;
    for (key, value) in url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
        if key != "type" || seen {
            return Err(ApiError::invalid());
        }
        seen = true;
        kind = value.into_owned();
    }
    let token = |v: &str| {
        !v.is_empty()
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
    };
    if kind.len() > 255
        || kind
            .split_once('/')
            .is_none_or(|(a, b)| !token(a) || !token(b))
    {
        return Err(ApiError::invalid());
    }
    let fallback = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || " ._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect::<String>();
    let encoded = percent_encoding::utf8_percent_encode(&name, percent_encoding::NON_ALPHANUMERIC);
    Ok((
        kind,
        format!("attachment; filename=\"{fallback}\"; filename*=UTF-8''{encoded}"),
    ))
}
impl Service {
    async fn dispatch(&self, request: Request<Incoming>) -> ApiResult<Response<Body>> {
        if request.uri().path().len() > 2048
            || request.uri().query().is_some_and(|q| q.len() > 2048)
        {
            return Err(ApiError::invalid());
        }
        if request.method() == hyper::Method::GET && request.uri().path() == "/jmap/events" {
            let bearer = request
                .headers()
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.strip_prefix("Bearer "))
                .ok_or_else(ApiError::unauthenticated)?;
            let verified = self.auth.verify(bearer, TokenKind::Delegation)?;
            return self
                .kernel
                .event_stream(verified, request.uri().query())
                .await;
        }
        let parts = request
            .uri()
            .path()
            .trim_start_matches('/')
            .split('/')
            .collect::<Vec<_>>();
        if matches!(
            parts.as_slice(),
            ["jmap", "upload", _] | ["jmap", "download", _, _, _]
        ) {
            let account = super::models::uuid(parts[2])?;
            let header = request
                .headers()
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(ApiError::unauthenticated)?;
            let verified = self.auth.verify(
                header
                    .strip_prefix("Bearer ")
                    .ok_or_else(ApiError::unauthenticated)?,
                TokenKind::Delegation,
            )?;
            let actor = self.kernel.actor(&verified).await?;
            let _transfer = self
                .kernel
                .transfer_slots
                .clone()
                .try_acquire_owned()
                .map_err(|_| ApiError {
                    status: 429,
                    code: "rateLimited",
                })?;
            if request.method() == hyper::Method::POST && parts.len() == 3 && parts[1] == "upload" {
                let content_type = request
                    .headers()
                    .get(header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("application/octet-stream")
                    .split(';')
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                if !matches!(
                    content_type.as_str(),
                    "message/rfc822" | "application/octet-stream"
                ) {
                    return Err(ApiError::invalid());
                }
                let bytes = tokio::time::timeout(
                    Duration::from_secs(30),
                    Limited::new(request.into_body(), crate::blob::MAX_BLOB).collect(),
                )
                .await
                .map_err(|_| ApiError::invalid())?
                .map_err(|_| ApiError {
                    status: 413,
                    code: "tooLarge",
                })?
                .to_bytes();
                return self
                    .kernel
                    .upload(&actor, account, bytes.to_vec(), &content_type)
                    .await
                    .map(|value| response(201, value));
            }
            if request.method() == hyper::Method::GET && parts.len() == 5 && parts[1] == "download"
            {
                // Validate caller-controlled response metadata before remote I/O.
                download_headers(parts[4], request.uri().query(), "application/octet-stream")?;
                let (bytes, derived) = self.kernel.download(&actor, account, parts[3]).await?;
                let (content_type, disposition) =
                    download_headers(parts[4], request.uri().query(), &derived)?;
                let size = bytes.len();
                let mut result = Response::new(Full::new(Bytes::from(bytes)).boxed_unsync());
                result.headers_mut().insert(
                    header::CONTENT_TYPE,
                    header::HeaderValue::from_str(&content_type)
                        .map_err(|_| ApiError::invalid())?,
                );
                result.headers_mut().insert(
                    header::CONTENT_DISPOSITION,
                    header::HeaderValue::from_str(&disposition).map_err(|_| ApiError::invalid())?,
                );
                result.headers_mut().insert(
                    header::CONTENT_LENGTH,
                    header::HeaderValue::from_str(&size.to_string())
                        .map_err(|_| ApiError::invalid())?,
                );
                result.headers_mut().insert(
                    header::CACHE_CONTROL,
                    header::HeaderValue::from_static("no-store"),
                );
                result.headers_mut().insert(
                    "X-Content-Type-Options",
                    header::HeaderValue::from_static("nosniff"),
                );
                return Ok(result);
            }
            return Err(ApiError::not_found());
        }
        if request.uri().path().starts_with("/dav/v1/") {
            return self.handle_dav(request).await;
        }
        self.handle(request).await.map(|value| response(200, value))
    }
    async fn handle_dav(&self, request: Request<Incoming>) -> ApiResult<Response<Body>> {
        let _transfer = self
            .kernel
            .transfer_slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| ApiError {
                status: 429,
                code: "rateLimited",
            })?;
        let path = request.uri().path().to_owned();
        let method = request.method().as_str().to_owned();
        let query = request.uri().query().map(str::to_owned);
        let bearer = request
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
            .ok_or_else(ApiError::unauthenticated)?;
        let verified = self.auth.verify(bearer, TokenKind::Delegation)?;

        let actor = self.kernel.actor(&verified).await?;
        let conditions = super::dav::Conditions {
            matching: request
                .headers()
                .get(header::IF_MATCH)
                .map(|v| {
                    v.to_str()
                        .map(str::to_owned)
                        .map_err(|_| ApiError::invalid())
                })
                .transpose()?,
            absent: request
                .headers()
                .get(header::IF_NONE_MATCH)
                .map(|v| {
                    v.to_str()
                        .map(str::to_owned)
                        .map_err(|_| ApiError::invalid())
                })
                .transpose()?,
        };
        let body = if matches!(method.as_str(), "PUT" | "PATCH") {
            if request
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_none_or(|s| s.split(';').next().map(str::trim) != Some("application/json"))
            {
                return Err(ApiError::invalid());
            }
            let bytes = tokio::time::timeout(
                Duration::from_secs(15),
                Limited::new(request.into_body(), 1024 * 1024).collect(),
            )
            .await
            .map_err(|_| ApiError::invalid())?
            .map_err(|_| ApiError {
                status: 413,
                code: "tooLarge",
            })?
            .to_bytes();
            serde_json::from_slice(&bytes).map_err(|_| ApiError::invalid())?
        } else {
            Value::Null
        };
        let (status, value) = self
            .kernel
            .dav_request(
                &actor,
                &method,
                (&path, query.as_deref()),
                conditions,
                body,
                &self.origin,
            )
            .await?;
        Ok(response(status, value))
    }
    async fn handle(&self, request: Request<Incoming>) -> ApiResult<Value> {
        let path = request.uri().path().to_owned();
        let method = request.method().as_str().to_owned();
        let query = request.uri().query().map(str::to_owned);
        if method == "GET" && path == "/health" {
            sqlx::query("SELECT 1").execute(&self.kernel.pool).await?;
            return Ok(json!({"status":"ok"}));
        }
        if path.len() > 2048 || query.as_ref().is_some_and(|s| s.len() > 2048) {
            return Err(ApiError::invalid());
        }
        let kind = if path.starts_with("/v1/") {
            TokenKind::Management
        } else {
            TokenKind::Delegation
        };
        let header = request
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(ApiError::unauthenticated)?;
        let bearer = header
            .strip_prefix("Bearer ")
            .ok_or_else(ApiError::unauthenticated)?;
        let verified = self.auth.verify(bearer, kind)?;
        if method == "GET" {
            return match path.as_str() {
                "/.well-known/jmap" | "/jmap/session" => {
                    self.kernel.session(&verified, &self.origin).await
                }
                p if p.starts_with("/v1/") => {
                    self.kernel
                        .management_read(&verified, p, query.as_deref())
                        .await
                }
                _ => Err(ApiError::not_found()),
            };
        }
        let key = request
            .headers()
            .get("Idempotency-Key")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        if !matches!(method.as_str(), "PUT" | "POST") {
            return Err(ApiError::not_found());
        }
        if request
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_none_or(|s| s.split(';').next().map(str::trim) != Some("application/json"))
        {
            return Err(ApiError::invalid());
        }
        let bytes = tokio::time::timeout(
            Duration::from_secs(15),
            Limited::new(request.into_body(), 65536).collect(),
        )
        .await
        .map_err(|_| ApiError::invalid())?
        .map_err(|_| ApiError {
            status: 413,
            code: "tooLarge",
        })?
        .to_bytes();
        let body: Value = serde_json::from_slice(&bytes).map_err(|_| ApiError::invalid())?;
        match path.as_str() {
            "/jmap" if method == "POST" => self.kernel.jmap(&verified, &self.origin, body).await,
            p if p.starts_with("/v1/") => {
                self.kernel
                    .management_write(
                        &verified,
                        &method,
                        p,
                        key.as_deref().ok_or_else(ApiError::invalid)?,
                        &body,
                    )
                    .await
            }
            _ => Err(ApiError::not_found()),
        }
    }
    pub async fn serve<S>(self: Arc<Self>, stream: S)
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let service = self.clone();
        let _=hyper::server::conn::http1::Builder::new().max_headers(32).max_buf_size(32768).serve_connection(TokioIo::new(stream),service_fn(move|request|{
            let service=service.clone();async move {
                let started=Instant::now();let diagnostic=Uuid::new_v4();
                let operation=if request.uri().path().starts_with("/v1/") {"engine.management"} else if request.uri().path()=="/health" {"engine.health"} else if request.uri().path().starts_with("/dav/v1/") {"engine.dav"} else {"engine.jmap"};
                let result=match service.dispatch(request).await {Ok(value)=>value,Err(error)=>response(error.status,error.body())};let status=result.status().as_u16();
                let outcome=if status<400 {"succeeded"} else if status<500 {"rejected"} else {"failed"};
                tracing::info!(event="engine.http.completed",operation,outcome,status,duration_ms=started.elapsed().as_millis() as u64,diagnostic=%diagnostic);
                Ok::<_,Infallible>(result)
            }
        })).await;
    }
}

#[cfg(test)]
mod download_tests {
    use super::*;
    #[test]
    fn filename_type_variables_are_validated_and_never_execute_content() {
        let (kind, disposition) = download_headers(
            "r%C3%A9sum%C3%A9.pdf",
            Some("type=application%2Fpdf"),
            "application/octet-stream",
        )
        .unwrap();
        assert_eq!(kind, "application/pdf");
        assert!(disposition.starts_with("attachment; filename="));
        assert!(disposition.contains("filename*=UTF-8''r%C3%A9sum%C3%A9%2Epdf"));
        for name in [
            "..",
            "x%0d%0aInjected",
            "folder%2Ffile",
            "C%3A%5Cfile",
            "%FF",
        ] {
            assert!(download_headers(name, None, "text/plain").is_err());
        }
        for query in [
            "type=text%2Fplain%0d%0aInjected",
            "type=text%2Fplain&type=image%2Fpng",
            "other=x",
        ] {
            assert!(download_headers("safe.txt", Some(query), "text/plain").is_err());
        }
    }
}
