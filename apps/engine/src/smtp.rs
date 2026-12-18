use crate::{
    imap::line,
    store::{MAX_MESSAGE, Principal, Store},
};
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncWriteExt, BufReader},
    net::TcpStream,
};
use tokio_rustls::server::TlsStream;

pub async fn serve(stream: TlsStream<TcpStream>, store: Arc<Store>) -> Result<()> {
    let (read, mut write) = tokio::io::split(stream);
    let mut read = BufReader::new(read);
    write
        .write_all(b"220 localhost mail-engine local capture only\r\n")
        .await?;
    let session = uuid::Uuid::new_v4();
    let mut principal: Option<Principal> = None;
    let mut greeted = false;
    let mut sender: Option<String> = None;
    let mut recipients = Vec::new();
    let mut failures = 0;
    loop {
        let bytes =
            tokio::time::timeout(Duration::from_secs(300), line(&mut read, 65536)).await??;
        if let Some(p) = &principal
            && !store.principal_active(p)?
        {
            write
                .write_all(b"421 Session no longer authorized\r\n")
                .await?;
            return Ok(());
        }
        let text = std::str::from_utf8(&bytes[..bytes.len() - 2])?;
        let (verb, arg) = text.split_once(' ').unwrap_or((text, ""));
        let verb = verb.to_ascii_uppercase();
        // Only fixed command names are observable: unknown input may contain secrets.
        let observed_command = match verb.as_str() {
            "EHLO" | "HELO" | "QUIT" | "NOOP" | "RSET" | "AUTH" | "MAIL" | "RCPT" | "DATA" => {
                verb.as_str()
            }
            _ => "unknown",
        };
        tracing::debug!(protocol = "smtp", session = %session, command = observed_command, "command received");
        let mut receipt = None;
        let response = match verb.as_str() {
            "EHLO" => {
                greeted = true;
                sender = None;
                recipients.clear();
                format!(
                    "250-localhost\r\n250-SIZE {MAX_MESSAGE}\r\n250-8BITMIME\r\n250 AUTH PLAIN LOGIN\r\n"
                )
            }
            "HELO" => {
                greeted = true;
                sender = None;
                recipients.clear();
                "250 localhost\r\n".into()
            }
            "QUIT" => {
                write.write_all(b"221 Bye\r\n").await?;
                return Ok(());
            }
            "NOOP" => "250 OK\r\n".into(),
            "RSET" => {
                sender = None;
                recipients.clear();
                "250 Reset\r\n".into()
            }
            "AUTH" if !greeted => "503 Send EHLO first\r\n".into(),
            "AUTH" if principal.is_some() => "503 Already authenticated\r\n".into(),
            "AUTH" => {
                let (mechanism, ir) = arg.split_once(' ').unwrap_or((arg, ""));
                let creds = if mechanism.eq_ignore_ascii_case("PLAIN") {
                    let encoded = if ir.is_empty() {
                        write.write_all(b"334 \r\n").await?;
                        let l =
                            tokio::time::timeout(Duration::from_secs(30), line(&mut read, 4096))
                                .await??;
                        l[..l.len() - 2].to_vec()
                    } else {
                        ir.as_bytes().to_vec()
                    };
                    STANDARD.decode(encoded).ok().and_then(|bytes| {
                        let p = bytes.split(|b| *b == 0).collect::<Vec<_>>();
                        if p.len() == 3 && (p[0].is_empty() || p[0] == p[1]) {
                            Some((String::from_utf8(p[1].to_vec()).ok()?, p[2].to_vec()))
                        } else {
                            None
                        }
                    })
                } else if mechanism.eq_ignore_ascii_case("LOGIN") {
                    let username = if ir.is_empty() {
                        write.write_all(b"334 VXNlcm5hbWU6\r\n").await?;
                        let l =
                            tokio::time::timeout(Duration::from_secs(30), line(&mut read, 4096))
                                .await??;
                        STANDARD.decode(&l[..l.len() - 2]).ok()
                    } else {
                        STANDARD.decode(ir).ok()
                    };
                    write.write_all(b"334 UGFzc3dvcmQ6\r\n").await?;
                    let l = tokio::time::timeout(Duration::from_secs(30), line(&mut read, 4096))
                        .await??;
                    let password = STANDARD.decode(&l[..l.len() - 2]).ok();
                    username.and_then(|u| Some((String::from_utf8(u).ok()?, password?)))
                } else {
                    None
                };
                if let Some((login, password)) =
                    creds.filter(|(l, p)| l.len() <= 254 && p.len() <= 256)
                {
                    let s = store.clone();
                    principal =
                        tokio::task::spawn_blocking(move || s.authenticate(&login, &password))
                            .await??;
                }
                if principal.is_some() {
                    "235 Authentication successful\r\n".into()
                } else {
                    failures += 1;
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    "535 Authentication failed\r\n".into()
                }
            }
            "MAIL" if principal.is_none() => "530 Authentication required\r\n".into(),
            "MAIL" => {
                sender = None;
                recipients.clear();
                let p = principal.as_ref().unwrap();
                if let Some(addr) = path(arg, "FROM:") {
                    if addr.eq_ignore_ascii_case(&p.login) {
                        sender = Some(addr);
                        "250 Sender accepted\r\n".into()
                    } else {
                        "553 Sender not authorized\r\n".into()
                    }
                } else {
                    "501 Invalid reverse path\r\n".into()
                }
            }
            "RCPT" if sender.is_none() => "503 Send MAIL first\r\n".into(),
            "RCPT" => {
                if recipients.len() >= 100 {
                    "452 Recipient limit\r\n".into()
                } else if let Some(addr) =
                    path(arg, "TO:").filter(|a| a.ends_with(".test") && a.contains('@'))
                {
                    recipients.push(addr);
                    "250 Synthetic recipient captured locally\r\n".into()
                } else {
                    "550 Only synthetic .test recipients allowed\r\n".into()
                }
            }
            "DATA" if sender.is_none() || recipients.is_empty() => {
                "503 Send MAIL and RCPT first\r\n".into()
            }
            "DATA" => {
                write.write_all(b"354 End with CRLF . CRLF\r\n").await?;
                let mut data = Vec::new();
                loop {
                    let l = tokio::time::timeout(Duration::from_secs(120), line(&mut read, 65536))
                        .await??;
                    if l == b".\r\n" {
                        break;
                    }
                    let l = if l.starts_with(b"..") { &l[1..] } else { &l };
                    if data.len() + l.len() > MAX_MESSAGE {
                        write
                            .write_all(b"552 Message exceeds development limit\r\n")
                            .await?;
                        return Ok(());
                    }
                    data.extend_from_slice(l);
                }
                let principal = principal.as_ref().unwrap().clone();
                let envelope_sender = sender.take().unwrap();
                let destinations = std::mem::take(&mut recipients);
                let session_id = session.to_string();
                let result = store
                    .object_io(move |store| {
                        store.capture(
                            &principal,
                            &envelope_sender,
                            &destinations,
                            &data,
                            &session_id,
                        )
                    })
                    .await;
                match result {
                    Ok(id) => {
                        tracing::info!(protocol = "smtp", session = %session, receipt = %id, outcome = "captured", "local submission persisted");
                        let response =
                            format!("250 2.0.0 Captured as {id}; no external delivery\r\n");
                        receipt = Some(id);
                        response
                    }
                    Err(_) => "451 4.3.0 Could not persist capture\r\n".into(),
                }
            }
            _ => "502 Command not implemented\r\n".into(),
        };
        tracing::debug!(protocol = "smtp", session = %session, command = observed_command, status = &response[..3], "response ready");
        let written: Result<()> = async {
            tokio::time::timeout(
                Duration::from_secs(30),
                write.write_all(response.as_bytes()),
            )
            .await??;
            tokio::time::timeout(Duration::from_secs(30), write.flush()).await??;
            Ok(())
        }
        .await;
        if let Some(id) = receipt {
            let state = if written.is_ok() {
                "written"
            } else {
                "uncertain"
            };
            if store.record_submission_reply(&id, written.is_ok()).is_err() {
                tracing::warn!(protocol = "smtp", session = %session, receipt = %id, outcome = "journal_pending", "reply journal update unavailable");
            }
            tracing::debug!(protocol = "smtp", session = %session, receipt = %id, outcome = state, "submission reply transport outcome");
        }
        written?;
        ensure!(failures < 5, "authentication attempt limit");
    }
}
fn path(arg: &str, prefix: &str) -> Option<String> {
    if arg.len() < prefix.len() || !arg.get(..prefix.len())?.eq_ignore_ascii_case(prefix) {
        return None;
    }
    let rest = arg[prefix.len()..].trim_start();
    let rest = rest.strip_prefix('<')?;
    let end = rest.find('>')?;
    let address = &rest[..end];
    if address.len() > 254
        || !address.is_ascii()
        || address
            .bytes()
            .any(|b| b <= 32 || b >= 127 || b == b'<' || b == b'>')
    {
        return None;
    }
    Some(address.to_ascii_lowercase())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_envelope_injection() {
        assert_eq!(
            path("FROM:<alice@example.test> SIZE=123", "FROM:"),
            Some("alice@example.test".into())
        );
        assert!(path("FROM:<alice\r\n@example.test>", "FROM:").is_none());
    }
}
