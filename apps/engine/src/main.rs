use anyhow::{Context, Result, ensure};
use mail_engine::{backup, dav, imap, smtp, store::Store};
use std::{
    collections::BTreeSet,
    env,
    fs::File,
    io::{BufReader, Read},
    net::SocketAddr,
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use tokio::{net::TcpListener, sync::Semaphore};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{self, ServerConfig},
};

fn root() -> PathBuf {
    env::var_os("MAIL_ENGINE_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(".local/data"))
}
fn password() -> Result<String> {
    let mut s = String::new();
    std::io::stdin().take(4096).read_to_string(&mut s)?;
    Ok(s.trim_end_matches(['\r', '\n']).to_owned())
}
fn address(name: &str, default: &str) -> Result<SocketAddr> {
    let a: SocketAddr = env::var(name).unwrap_or_else(|_| default.into()).parse()?;
    ensure!(
        a.ip().is_loopback(),
        "prototype listeners must bind to loopback"
    );
    Ok(a)
}
fn tls() -> Result<TlsAcceptor> {
    let cert = env::var("MAIL_ENGINE_TLS_CERT").context("MAIL_ENGINE_TLS_CERT is required")?;
    let key = env::var("MAIL_ENGINE_TLS_KEY").context("MAIL_ENGINE_TLS_KEY is required")?;
    let certs = rustls_pemfile::certs(&mut BufReader::new(File::open(cert)?))
        .collect::<std::io::Result<Vec<_>>>()?;
    let key = rustls_pemfile::private_key(&mut BufReader::new(File::open(key)?))?
        .context("no private key")?;
    let config = ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_no_client_auth()
    .with_single_cert(certs, key)?;
    Ok(TlsAcceptor::from(Arc::new(config)))
}
async fn listen(
    addr: SocketAddr,
    kind: &'static str,
    store: Arc<Store>,
    tls: TlsAcceptor,
    slots: Arc<Semaphore>,
) -> Result<()> {
    let listener = TcpListener::bind(addr).await?;
    tracing::info!(protocol=kind,address=%addr,"loopback listener ready");
    loop {
        let (socket, _) = listener.accept().await?;
        let Ok(permit) = slots.clone().try_acquire_owned() else {
            drop(socket);
            continue;
        };
        let tls = tls.clone();
        let store = store.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let result = async {
                let stream =
                    tokio::time::timeout(Duration::from_secs(15), tls.accept(socket)).await??;
                if kind == "imap" {
                    imap::serve(stream, store).await
                } else if kind == "dav" {
                    dav::serve(stream, store).await
                } else {
                    smtp::serve(stream, store).await
                }
            }
            .await;
            if result.is_err() {
                tracing::debug!(
                    protocol = kind,
                    outcome = "closed",
                    "session ended or rejected"
                );
            }
        });
    }
}
#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() -> Result<()> {
    if env::args().nth(1).as_deref() == Some("hosted-header-cache") {
        tracing_subscriber::fmt()
            .json()
            .with_writer(std::io::stderr)
            .with_env_filter("mail_engine=info")
            .without_time()
            .init();
        let started = std::time::Instant::now();
        match mail_engine::hosted::header_cache_operator::run_cli(
            &env::args().skip(2).collect::<Vec<_>>(),
        )
        .await
        {
            Ok(receipt) => {
                println!("{receipt}");
                tracing::info!(
                    event = "engine.header_cache.maintenance.completed",
                    operation = "engine.header_cache.maintenance",
                    outcome = "succeeded",
                    duration_ms = started.elapsed().as_millis() as u64
                );
                return Ok(());
            }
            Err(failure) => {
                if let Some(receipt) = failure.receipt {
                    println!("{receipt}");
                }
                tracing::error!(
                    event = "engine.header_cache.maintenance.completed",
                    operation = "engine.header_cache.maintenance",
                    outcome = "failed",
                    code = failure.error.code,
                    duration_ms = started.elapsed().as_millis() as u64
                );
                anyhow::bail!("header cache maintenance failed: {}", failure.error.code);
            }
        }
    }
    if env::args().nth(1).as_deref() == Some("hosted-cache") {
        tracing_subscriber::fmt()
            .json()
            .with_writer(std::io::stderr)
            .with_env_filter("mail_engine=info")
            .without_time()
            .init();
        let started = std::time::Instant::now();
        match mail_engine::hosted::body_cache::run_cli(&env::args().skip(2).collect::<Vec<_>>())
            .await
        {
            Ok(receipt) => {
                tracing::info!(
                    event = "engine.metadata_cache.maintenance.completed",
                    operation = "engine.metadata_cache.maintenance",
                    outcome = "succeeded",
                    duration_ms = started.elapsed().as_millis() as u64
                );
                println!("{receipt}");
                return Ok(());
            }
            Err(error) => {
                if error.code == "unavailable" {
                    tracing::error!(
                        event = "engine.metadata_cache.maintenance.completed",
                        operation = "engine.metadata_cache.maintenance",
                        outcome = "failed",
                        code = error.code,
                        duration_ms = started.elapsed().as_millis() as u64
                    );
                } else {
                    tracing::info!(
                        event = "engine.metadata_cache.maintenance.completed",
                        operation = "engine.metadata_cache.maintenance",
                        outcome = "rejected",
                        code = error.code,
                        duration_ms = started.elapsed().as_millis() as u64
                    );
                }
                anyhow::bail!("hosted cache maintenance failed: {}", error.code);
            }
        }
    }
    if env::args().nth(1).as_deref() == Some("serve-hosted") {
        tracing_subscriber::fmt()
            .json()
            .with_env_filter("mail_engine=info")
            .without_time()
            .init();
        let acceptor = if env::var("KURRIER_ENGINE_ALLOW_HTTP_LOOPBACK").as_deref() == Ok("1") {
            None
        } else {
            Some(tls()?)
        };
        return mail_engine::hosted::runtime::run(acceptor)
            .await
            .map_err(|error| anyhow::anyhow!("hosted startup or runtime failed: {}", error.code));
    }
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "mail_engine=info".into()),
        )
        .without_time()
        .init();
    let args = env::args().collect::<Vec<_>>();
    match args.get(1).map(String::as_str) {
        Some("restore-filesystem") => {
            ensure!(
                args.len() == 4,
                "restore-filesystem needs BACKUP NEW_DESTINATION"
            );
            let count = backup::restore_filesystem(
                std::path::Path::new(&args[2]),
                std::path::Path::new(&args[3]),
            )?;
            println!("Private filesystem restore completed; verified objects: {count}");
            return Ok(());
        }
        Some("verify-backup") => {
            ensure!(args.len() == 3, "verify-backup needs BACKUP");
            let count = backup::verify(std::path::Path::new(&args[2]))?;
            println!("Private snapshot verified; objects: {count}");
            return Ok(());
        }
        _ => {}
    }
    let store = Arc::new(Store::open_configured(&root())?);
    match args.get(1).map(String::as_str).unwrap_or("help") {
        "create-account" => {
            let login = args
                .get(2)
                .context("create-account requires synthetic .test login; password on stdin")?;
            store.create_account(login, &password()?)?;
            println!("Synthetic account created; password not printed.");
        }
        "append" => {
            let login = args
                .get(2)
                .context("append requires login, folder and message file; password on stdin")?;
            let folder = args.get(3).context("missing folder")?;
            let file = args.get(4).context("missing message file")?;
            let p = store
                .authenticate(login, password()?.as_bytes())?
                .context("authentication failed")?;
            let bytes = std::fs::read(file)?;
            store.append(&p, folder, &bytes, BTreeSet::new(), None)?;
            println!("Synthetic message persisted.");
        }
        "recover-submission" => {
            ensure!(
                args.len() >= 4,
                "recover-submission LOGIN RECEIPT [--apply] [--sent-folder NAME] [--retire-draft FOLDER UIDVALIDITY UID SHA256]; password stdin"
            );
            let mut request = mail_engine::recovery::RecoveryRequest {
                receipt: args[3].clone(),
                sent_folder: "Sent".into(),
                retire_draft: None,
            };
            let mut apply = false;
            let mut sent_option_seen = false;
            let mut i = 4;
            while i < args.len() {
                match args[i].as_str() {
                    "--apply" if !apply => {
                        apply = true;
                        i += 1;
                    }
                    "--sent-folder" if !sent_option_seen && i + 1 < args.len() => {
                        sent_option_seen = true;
                        request.sent_folder = args[i + 1].clone();
                        i += 2;
                    }
                    "--retire-draft" if request.retire_draft.is_none() && i + 4 < args.len() => {
                        request.retire_draft = Some(mail_engine::recovery::DraftGuard {
                            folder: args[i + 1].clone(),
                            uid_validity: args[i + 2].parse()?,
                            uid: args[i + 3].parse()?,
                            sha256: args[i + 4].clone(),
                        });
                        i += 5;
                    }
                    _ => anyhow::bail!("invalid or repeated recovery option"),
                }
            }
            let p = store
                .authenticate(&args[2], password()?.as_bytes())?
                .context("authentication failed")?;
            println!(
                "{}",
                serde_json::to_string_pretty(&store.recover_submission(&p, &request, apply)?)?
            );
        }
        "dav-init" => {
            let login = args
                .get(2)
                .context("dav-init requires synthetic login; password on stdin")?;
            let p = store
                .authenticate(login, password()?.as_bytes())?
                .context("authentication failed")?;
            for c in store.dav_defaults(&p)? {
                println!("{} {} {}", c.kind, c.id, c.href());
            }
        }
        "dav-grant" => {
            ensure!(
                args.len() == 6,
                "dav-grant OWNER_LOGIN COLLECTION TARGET_LOGIN read|write|revoke; owner password stdin"
            );
            let p = store
                .authenticate(&args[2], password()?.as_bytes())?
                .context("authentication failed")?;
            store.dav_grant(&p, &args[3], &args[4], &args[5])?;
            println!("DAV grant updated.");
        }
        "disable-account" => {
            let login = args
                .get(2)
                .context("disable-account requires synthetic login")?;
            store.disable_principal(login)?;
            println!("Synthetic account disabled.");
        }
        "serve-dav" => {
            let tls = tls()?;
            let addr = address("MAIL_ENGINE_DAV_ADDR", "127.0.0.1:18443")?;
            let slots = Arc::new(Semaphore::new(32));
            tokio::select! {r=listen(addr,"dav",store,tls,slots)=>r?,r=tokio::signal::ctrl_c()=>r?}
        }
        "backup" => {
            ensure!(args.len() == 3, "backup needs NEW_DESTINATION");
            let count = backup::create(&store, std::path::Path::new(&args[2]))?;
            println!("Private snapshot completed; verified objects: {count}");
        }
        "status" => println!("Local capture count: {}", store.captured_count()?),
        "serve" => {
            let tls = tls()?;
            let imap = address("MAIL_ENGINE_IMAP_ADDR", "127.0.0.1:19993")?;
            let smtp = address("MAIL_ENGINE_SMTP_ADDR", "127.0.0.1:14655")?;
            let slots = Arc::new(Semaphore::new(64));
            let dav_addr = env::var_os("MAIL_ENGINE_DAV_ADDR")
                .map(|_| address("MAIL_ENGINE_DAV_ADDR", "127.0.0.1:18443"))
                .transpose()?;
            let dav_store = store.clone();
            let dav_tls = tls.clone();
            let dav_listener = async move {
                if let Some(addr) = dav_addr {
                    listen(
                        addr,
                        "dav",
                        dav_store,
                        dav_tls,
                        Arc::new(Semaphore::new(32)),
                    )
                    .await
                } else {
                    std::future::pending::<Result<()>>().await
                }
            };
            tokio::select! {r=listen(imap,"imap",store.clone(),tls.clone(),slots.clone())=>r?,r=listen(smtp,"smtp",store,tls,slots)=>r?,r=dav_listener=>r?,r=tokio::signal::ctrl_c()=>r?}
        }
        _ => println!(
            "mail-engine development prototype: create-account LOGIN (password stdin), append LOGIN FOLDER FILE (password stdin), recover-submission LOGIN RECEIPT [--apply] [--sent-folder NAME] [--retire-draft FOLDER UIDVALIDITY UID SHA256] (password stdin; previews by default), status, backup NEW_DESTINATION, verify-backup BACKUP, restore-filesystem BACKUP NEW_DESTINATION, dav-init LOGIN (password stdin), dav-grant OWNER COLLECTION TARGET read|write|revoke (owner password stdin), disable-account LOGIN, serve-dav, serve (add DAV with MAIL_ENGINE_DAV_ADDR). Configure MAIL_ENGINE_DATA and TLS certificate/key environment; loopback only; SMTP captures synthetic mail locally."
        ),
    }
    Ok(())
}
