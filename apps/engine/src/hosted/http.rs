use super::{
    auth::{Authenticator, TokenKind},
    error::{ApiError, ApiResult},
    store::Kernel,
};
use http_body_util::{BodyExt, Full, Limited};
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
#[derive(Clone)]
pub struct Service {
    pub kernel: Kernel,
    pub auth: Arc<Authenticator>,
    pub origin: String,
}
fn response(status: u16, value: Value) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from(
        serde_json::to_vec(&value).unwrap_or_default(),
    )));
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
impl Service {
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
                let operation=if request.uri().path().starts_with("/v1/") {"engine.management"} else if request.uri().path()=="/health" {"engine.health"} else {"engine.jmap"};
                let (status,value)=match service.handle(request).await {Ok(value)=>(200,value),Err(error)=>(error.status,error.body())};
                let outcome=if status<400 {"succeeded"} else if status<500 {"rejected"} else {"failed"};
                tracing::info!(event="engine.http.completed",operation,outcome,status,duration_ms=started.elapsed().as_millis() as u64,diagnostic=%diagnostic);
                Ok::<_,Infallible>(response(status,value))
            }
        })).await;
    }
}
