use super::{
    auth::{AuthConfig, Authenticator},
    error::{ApiError, ApiResult},
    http::Service,
    store::Kernel,
};
use std::{env, fs, net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};
use tokio::{net::TcpListener, sync::Semaphore};
use tokio_rustls::TlsAcceptor;
fn config(name: &str) -> ApiResult<String> {
    env::var(name).map_err(|_| ApiError::invalid())
}
pub(super) fn database_url() -> ApiResult<String> {
    let dbpath = PathBuf::from(config("KURRIER_ENGINE_DATABASE_URL_FILE")?);
    let metadata = fs::symlink_metadata(&dbpath).map_err(|_| ApiError::invalid())?;
    use std::os::unix::fs::PermissionsExt;
    if !metadata.is_file() || metadata.permissions().mode() & 0o077 != 0 {
        return Err(ApiError::invalid());
    }
    fs::read_to_string(dbpath).map_err(|_| ApiError::invalid())
}
pub(super) async fn configured_objects() -> ApiResult<(Arc<dyn crate::object::ObjectStore>, String)>
{
    if let Some(path) = env::var_os("KURRIER_ENGINE_OBJECT_CONFIG") {
        let objects = crate::aws_storage::S3Objects::connect(
            crate::aws_storage::Config::read(&PathBuf::from(path))
                .map_err(|_| ApiError::invalid())?,
        )
        .await
        .map_err(|_| ApiError::unavailable())?;
        let identity = objects.identity();
        Ok((Arc::new(objects), identity))
    } else {
        let data = PathBuf::from(config("MAIL_ENGINE_DATA")?);
        let blobs = crate::blob::configured(&data).map_err(|_| ApiError::unavailable())?;
        let identity = if env::var("MAIL_ENGINE_BLOB_BACKEND")
            .as_deref()
            .unwrap_or("filesystem")
            == "filesystem"
        {
            use sha2::{Digest, Sha256};
            let canonical =
                fs::canonicalize(data.join("blobs")).map_err(|_| ApiError::invalid())?;
            format!(
                "filesystem-v2:{:x}",
                Sha256::digest(canonical.as_os_str().as_encoded_bytes())
            )
        } else {
            blobs.identity()
        };
        Ok((
            Arc::new(crate::object::BlockingObjects(Arc::from(blobs))),
            identity,
        ))
    }
}
pub async fn run(tls: Option<TlsAcceptor>) -> ApiResult<()> {
    let database = database_url()?;
    let auth_config: AuthConfig = serde_json::from_slice(
        &fs::read(config("KURRIER_ENGINE_AUTH_CONFIG")?).map_err(|_| ApiError::invalid())?,
    )
    .map_err(|_| ApiError::invalid())?;
    let auth = Arc::new(Authenticator::new(auth_config)?);
    let addr: SocketAddr = config("KURRIER_ENGINE_HTTP_ADDR")?
        .parse()
        .map_err(|_| ApiError::invalid())?;
    let origin = config("KURRIER_ENGINE_PUBLIC_ORIGIN")?;
    let parsed = url::Url::parse(&origin).map_err(|_| ApiError::invalid())?;
    if !addr.ip().is_loopback()
        || parsed.path() != "/"
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || !matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
        || parsed.port_or_known_default() != Some(addr.port())
        || if tls.is_some() {
            parsed.scheme() != "https"
        } else {
            parsed.scheme() != "http"
                || env::var("KURRIER_ENGINE_ALLOW_HTTP_LOOPBACK").as_deref() != Ok("1")
        }
    {
        return Err(ApiError::invalid());
    }
    let (objects, identity) = configured_objects().await?;
    let kernel =
        Kernel::connect_objects(database.trim(), auth.application.clone(), objects, identity)
            .await?;
    let kernel = if let Some(path) = env::var_os("KURRIER_ENGINE_SES_CONFIG") {
        kernel.enable_ses(&PathBuf::from(path)).await?
    } else {
        kernel
    };
    let service = Arc::new(Service {
        kernel,
        auth,
        origin: origin.trim_end_matches('/').to_string(),
    });
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|_| ApiError::unavailable())?;
    let slots = Arc::new(Semaphore::new(64));
    let jobs = service.kernel.clone();
    let dispatcher = tokio::spawn(async move {
        loop {
            let started = std::time::Instant::now();
            match async {
                if jobs.reconcile_ses_feedback_one().await? || jobs.dispatch_ses_one().await? {
                    return Ok(true);
                }
                jobs.dispatch_internal_one().await
            }
            .await
            {
                Ok(true) => {
                    tracing::info!(
                        event = "engine.submission.dispatch.completed",
                        operation = "engine.submission.dispatch",
                        outcome = "succeeded",
                        duration_ms = started.elapsed().as_millis() as u64
                    );
                    continue;
                }
                Ok(false) => {}
                Err(_) => tracing::error!(
                    event = "engine.submission.dispatch.completed",
                    operation = "engine.submission.dispatch",
                    outcome = "failed",
                    code = "unavailable",
                    duration_ms = started.elapsed().as_millis() as u64
                ),
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    });
    let mut queue_workers = Vec::new();
    if service.kernel.provider.is_some() {
        for feedback in [false, true] {
            let jobs = service.kernel.clone();
            queue_workers.push(tokio::spawn(async move {
                loop {
                    if jobs.poll_ses_queue(feedback).await.is_err() {
                        tracing::error!(
                            event = "engine.provider.queue.completed",
                            operation = if feedback {
                                "engine.provider.feedback"
                            } else {
                                "engine.provider.receive"
                            },
                            outcome = "failed",
                            code = "unavailable"
                        );
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                }
            }));
        }
    }
    tracing::info!(event = "engine.hosted.ready", outcome = "succeeded");
    loop {
        tokio::select! {
            result=listener.accept()=>{
                let (socket,_)=result.map_err(|_|ApiError::unavailable())?;
                let Ok(permit)=slots.clone().try_acquire_owned() else {continue};
                let service=service.clone();let tls=tls.clone();
                tokio::spawn(async move {let _permit=permit;
                    if let Some(tls)=tls {if let Ok(Ok(stream))=tokio::time::timeout(Duration::from_secs(15),tls.accept(socket)).await {service.serve(stream).await;}}
                    else {service.serve(socket).await;}
                });
            },
            _=tokio::signal::ctrl_c()=>{dispatcher.abort();for worker in queue_workers {worker.abort();}service.kernel.pool.close().await;return Ok(());}
        }
    }
}
