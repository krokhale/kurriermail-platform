use crate::{
    mime,
    store::{Folder, MAX_MESSAGE, Message, Principal, Store},
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::DateTime;
use imap_codec::{
    CommandCodec,
    decode::{CommandDecodeError, Decoder},
    imap_types::{
        command::{Command, CommandBody},
        core::{AString, LiteralMode, Tag},
        fetch::{MacroOrMessageDataItemNames, MessageDataItemName},
        flag::{StoreResponse, StoreType},
        mailbox::{ListMailbox, Mailbox},
        search::SearchKey,
        sequence::{SeqOrUid, Sequence, SequenceSet},
        status::StatusDataItemName,
    },
};
use mailparse::MailHeaderMap;
use std::{collections::BTreeSet, sync::Arc, time::Duration};
use tokio::{
    io::{
        AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf,
    },
    net::TcpStream,
};
use tokio_rustls::server::TlsStream;

type Stream = TlsStream<TcpStream>;
const LINE_LIMIT: usize = 65536;
pub async fn line<R: AsyncBufRead + Unpin>(reader: &mut R, limit: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let buf = reader.fill_buf().await?;
        if buf.is_empty() {
            bail!("connection closed")
        }
        let n = buf
            .iter()
            .position(|b| *b == b'\n')
            .map(|n| n + 1)
            .unwrap_or(buf.len());
        ensure!(out.len() + n <= limit, "line exceeds limit");
        let done = buf[n - 1] == b'\n';
        out.extend_from_slice(&buf[..n]);
        reader.consume(n);
        if done {
            ensure!(out.ends_with(b"\r\n"), "CRLF required");
            return Ok(out);
        }
    }
}
fn astring(a: &AString<'_>) -> Result<String> {
    Ok(std::str::from_utf8(a.as_ref())?.to_owned())
}
fn mailbox(m: &Mailbox<'_>) -> Result<String> {
    match m {
        Mailbox::Inbox => Ok("INBOX".into()),
        Mailbox::Other(m) => Ok(std::str::from_utf8(m.as_ref())?.to_owned()),
    }
}
fn wildcard(m: &ListMailbox<'_>) -> Result<String> {
    match m {
        ListMailbox::Token(t) => Ok(std::str::from_utf8(t.as_ref())?.to_owned()),
        ListMailbox::String(t) => Ok(std::str::from_utf8(t.as_ref())?.to_owned()),
    }
}
fn selected(set: &SequenceSet, value: u32, max: u32) -> bool {
    let expand = |n: &SeqOrUid| match n {
        SeqOrUid::Value(v) => v.get(),
        SeqOrUid::Asterisk => max,
    };
    set.0.as_ref().iter().any(|s| match s {
        Sequence::Single(n) => value == expand(n),
        Sequence::Range(a, b) => {
            let (a, b) = (expand(a), expand(b));
            value >= a.min(b) && value <= a.max(b)
        }
    })
}
fn matches_pattern(pattern: &str, value: &str) -> bool {
    let p = pattern.as_bytes();
    let v = value.as_bytes();
    let mut dp = vec![false; v.len() + 1];
    dp[0] = true;
    for &c in p {
        let mut next = vec![false; v.len() + 1];
        if c == b'*' || c == b'%' {
            next[0] = dp[0];
            for j in 1..=v.len() {
                next[j] = dp[j] || (next[j - 1] && (c == b'*' || v[j - 1] != b'/'));
            }
        } else {
            for j in 1..=v.len() {
                next[j] = dp[j - 1] && c == v[j - 1];
            }
        }
        dp = next
    }
    dp[v.len()]
}
fn flags(m: &Message) -> String {
    let mut f = m.flags.iter().cloned().collect::<Vec<_>>();
    if m.recent {
        f.push("\\Recent".into())
    }
    f.join(" ")
}
const CAPABILITIES: &str = "IMAP4rev1 AUTH=PLAIN SASL-IR IDLE MOVE UNSELECT LITERAL+ UIDPLUS";
// imap-codec 1.0.0 does not decode UID EXPUNGE. Reuse its validated Tag
// and SequenceSet types for this bounded extension, without rewriting baseline commands.
fn uid_expunge(frame: &[u8]) -> Result<Option<(String, SequenceSet)>> {
    let Ok(text) = std::str::from_utf8(frame) else {
        return Ok(None);
    };
    let text = text.strip_suffix("\r\n").context("CRLF required")?;
    let mut words = text.split(' ');
    let tag = words.next().unwrap_or("");
    if !words.next().is_some_and(|w| w.eq_ignore_ascii_case("UID"))
        || !words
            .next()
            .is_some_and(|w| w.eq_ignore_ascii_case("EXPUNGE"))
    {
        return Ok(None);
    }
    Tag::try_from(tag)?;
    let set = words.next().context("UID set required")?;
    ensure!(
        words.next().is_none()
            && !set.contains('*')
            && set
                .bytes()
                .all(|b| b.is_ascii_digit() || b == b':' || b == b','),
        "invalid UID set"
    );
    Ok(Some((tag.to_owned(), SequenceSet::try_from(set)?)))
}
fn uid_list(values: impl Iterator<Item = u32>) -> String {
    values.map(|v| v.to_string()).collect::<Vec<_>>().join(",")
}
struct Session {
    reader: BufReader<ReadHalf<Stream>>,
    writer: WriteHalf<Stream>,
    store: Arc<Store>,
    principal: Option<Principal>,
    folder: Option<Folder>,
    snapshot: Vec<Message>,
    recent: BTreeSet<u32>,
    read_only: bool,
}
async fn refresh_state(
    store: &Store,
    p: &Principal,
    f: &Folder,
    snapshot: &mut Vec<Message>,
    recent: &mut BTreeSet<u32>,
    read_only: bool,
    writer: &mut WriteHalf<Stream>,
) -> Result<()> {
    if !store.principal_active(p)? {
        writer.write_all(b"* BYE Credentials revoked\r\n").await?;
        bail!("principal revoked");
    }
    let mut current = store.messages(p, f)?;
    let old_recent = recent.len();
    if read_only {
        recent.extend(current.iter().filter(|m| m.recent).map(|m| m.uid));
    } else {
        recent.extend(store.claim_recent(p, f)?);
    }
    recent.retain(|uid| current.iter().any(|m| m.uid == *uid));
    for m in &mut current {
        m.recent = recent.contains(&m.uid)
    }
    let mut old = snapshot.clone();
    let mut removed = 0;
    let mut output = String::new();
    for (index, m) in snapshot.iter().enumerate() {
        if !current.iter().any(|n| n.uid == m.uid) {
            output.push_str(&format!("* {} EXPUNGE\r\n", index + 1 - removed));
            removed += 1;
        }
    }
    old.retain(|m| current.iter().any(|n| n.uid == m.uid));
    if old.len() != current.len() {
        output.push_str(&format!("* {} EXISTS\r\n", current.len()));
    }
    for (i, m) in current.iter().enumerate() {
        if old
            .iter()
            .find(|n| n.uid == m.uid)
            .is_some_and(|n| n.flags != m.flags)
        {
            output.push_str(&format!(
                "* {} FETCH (UID {} FLAGS ({}))\r\n",
                i + 1,
                m.uid,
                flags(m)
            ));
        }
    }
    if old_recent != recent.len() {
        output.push_str(&format!("* {} RECENT\r\n", recent.len()));
    }
    *snapshot = current;
    if !output.is_empty() {
        writer.write_all(output.as_bytes()).await?;
        writer.flush().await?;
    }
    Ok(())
}
impl Session {
    async fn send(&mut self, s: impl AsRef<[u8]>) -> Result<()> {
        self.writer.write_all(s.as_ref()).await?;
        self.writer.flush().await?;
        Ok(())
    }
    async fn ok(&mut self, tag: &str, text: &str) -> Result<()> {
        self.send(format!("{tag} OK {text}\r\n")).await
    }
    fn principal(&self) -> Result<Principal> {
        self.principal.clone().context("authentication required")
    }
    fn folder(&self) -> Result<Folder> {
        self.folder.clone().context("select a mailbox first")
    }
    async fn frame(&mut self) -> Result<Vec<u8>> {
        let mut data =
            tokio::time::timeout(Duration::from_secs(300), line(&mut self.reader, LINE_LIMIT))
                .await??;
        ensure!(
            data.iter().filter(|b| **b == b' ' || **b == b'(').count() <= 256,
            "command complexity limit"
        );
        loop {
            if uid_expunge(&data)?.is_some() {
                return Ok(data);
            }
            match CommandCodec::default().decode(&data) {
                Ok((rest, _)) => {
                    ensure!(rest.is_empty(), "unexpected frame suffix");
                    return Ok(data);
                }
                Err(CommandDecodeError::LiteralFound { tag, length, mode }) => {
                    if length as usize > MAX_MESSAGE
                        || data.len() + length as usize > MAX_MESSAGE + LINE_LIMIT
                    {
                        self.send(format!(
                            "{} NO [TOOBIG] Literal exceeds development limit\r\n",
                            tag.as_ref()
                        ))
                        .await?;
                        bail!("literal limit")
                    }
                    if mode == LiteralMode::Sync {
                        self.send("+ Ready for literal\r\n").await?;
                    }
                    let offset = data.len();
                    data.resize(offset + length as usize, 0);
                    tokio::time::timeout(
                        Duration::from_secs(120),
                        self.reader.read_exact(&mut data[offset..]),
                    )
                    .await??;
                    data.extend(
                        tokio::time::timeout(
                            Duration::from_secs(120),
                            line(&mut self.reader, LINE_LIMIT),
                        )
                        .await??,
                    );
                }
                Err(CommandDecodeError::Incomplete) => {
                    bail!("incomplete command")
                }
                Err(_) => {
                    self.send("* BAD Invalid or unsupported command\r\n")
                        .await?;
                    bail!("invalid command")
                }
            }
        }
    }
    async fn refresh(&mut self) -> Result<()> {
        if let (Some(p), Some(f)) = (&self.principal, &self.folder) {
            if !self.store.folder_is_current(p, f)? {
                self.folder = None;
                self.snapshot.clear();
                self.recent.clear();
                self.send("* NO Selected mailbox no longer exists; select again\r\n")
                    .await?;
                return Ok(());
            }
            refresh_state(
                &self.store,
                p,
                f,
                &mut self.snapshot,
                &mut self.recent,
                self.read_only,
                &mut self.writer,
            )
            .await?;
        }
        Ok(())
    }
    async fn login(&mut self, login: String, password: Vec<u8>, tag: &str) -> Result<()> {
        ensure!(self.principal.is_none(), "already authenticated");
        ensure!(
            login.len() <= 254 && password.len() <= 256,
            "invalid credentials"
        );
        let store = self.store.clone();
        let result =
            tokio::task::spawn_blocking(move || store.authenticate(&login, &password)).await??;
        if let Some(p) = result {
            self.principal = Some(p);
            self.ok(tag, &format!("[CAPABILITY {CAPABILITIES}] Authenticated"))
                .await
        } else {
            tokio::time::sleep(Duration::from_millis(300)).await;
            self.send(format!(
                "{tag} NO [AUTHENTICATIONFAILED] Invalid credentials\r\n"
            ))
            .await
        }
    }
    async fn choose(&mut self, m: &Mailbox<'_>, ro: bool, tag: &str) -> Result<()> {
        let p = self.principal()?;
        self.folder = None;
        self.snapshot.clear();
        let f = self.store.folder(&p, &mailbox(m)?)?;
        let mut msgs = self.store.messages(&p, &f)?;
        self.recent = if ro {
            msgs.iter().filter(|m| m.recent).map(|m| m.uid).collect()
        } else {
            self.store.claim_recent(&p, &f)?
        };
        for m in &mut msgs {
            m.recent = self.recent.contains(&m.uid)
        }
        let unseen = msgs.iter().position(|m| !m.flags.contains("\\Seen"));
        let permanent = if ro {
            ""
        } else {
            "\\Answered \\Flagged \\Deleted \\Seen \\Draft \\*"
        };
        self.send(format!("* FLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft \\Recent)\r\n* {} EXISTS\r\n* {} RECENT\r\n* OK [UIDVALIDITY {}] Stable mailbox identity\r\n* OK [UIDNEXT {}] Next UID\r\n* OK [PERMANENTFLAGS ({permanent})] Flags permitted\r\n",msgs.len(),self.recent.len(),f.validity,f.next)).await?;
        if let Some(i) = unseen {
            self.send(format!("* OK [UNSEEN {}] First unseen\r\n", i + 1))
                .await?;
        }
        self.folder = Some(f);
        self.snapshot = msgs;
        self.read_only = ro;
        self.ok(
            tag,
            if ro {
                "[READ-ONLY] Selected"
            } else {
                "[READ-WRITE] Selected"
            },
        )
        .await
    }
    fn view(&self, p: &Principal, f: &Folder) -> Result<Vec<(u32, Message)>> {
        let current = self.store.messages(p, f)?;
        let by_uid: std::collections::HashMap<u32, Message> =
            current.into_iter().map(|m| (m.uid, m)).collect();
        Ok(self
            .snapshot
            .iter()
            .enumerate()
            .filter_map(|(i, old)| {
                by_uid.get(&old.uid).cloned().map(|mut m| {
                    m.recent = self.recent.contains(&m.uid);
                    (i as u32 + 1, m)
                })
            })
            .collect())
    }
    async fn fetch(
        &mut self,
        set: &SequenceSet,
        items: &MacroOrMessageDataItemNames<'_>,
        uid: bool,
        tag: &str,
    ) -> Result<()> {
        let p = self.principal()?;
        let f = self.folder()?;
        let messages = self.view(&p, &f)?;
        let base_attributes = match items {
            MacroOrMessageDataItemNames::Macro(m) => m.expand(),
            MacroOrMessageDataItemNames::MessageDataItemNames(names) => names.clone(),
        };
        let max = if uid {
            messages.last().map(|(_, m)| m.uid).unwrap_or(0)
        } else {
            self.snapshot.len() as u32
        };
        for (sequence, m) in &messages {
            if !selected(set, if uid { m.uid } else { *sequence }, max) {
                continue;
            }
            let mut attributes = base_attributes.clone();
            let needs_bytes = attributes.iter().any(|a| {
                !matches!(
                    a,
                    MessageDataItemName::Uid
                        | MessageDataItemName::Flags
                        | MessageDataItemName::Rfc822Size
                        | MessageDataItemName::InternalDate
                )
            });
            let raw = if needs_bytes {
                let hash = m.hash.clone();
                self.store
                    .object_io(move |store| store.read_blob(&hash))
                    .await?
            } else {
                Vec::new()
            };
            let needs_parse = attributes.iter().any(|a| matches!(a, MessageDataItemName::Body | MessageDataItemName::BodyStructure) || matches!(a, MessageDataItemName::BodyExt { section, .. } if mime::section_needs_parse(section)));
            let mail = if needs_parse {
                Some(mime::parse(&raw)?)
            } else {
                None
            };
            let mut m = m.clone();
            if !self.read_only
                && attributes.iter().any(|a| {
                    matches!(
                        a,
                        MessageDataItemName::Rfc822
                            | MessageDataItemName::Rfc822Text
                            | MessageDataItemName::BodyExt { peek: false, .. }
                    )
                })
            {
                let was_seen = m.flags.contains("\\Seen");
                m.flags = self.store.update_flags(
                    &p,
                    &f,
                    m.uid,
                    &BTreeSet::from(["\\Seen".into()]),
                    "add",
                )?;
                if !was_seen
                    && !attributes
                        .iter()
                        .any(|a| matches!(a, MessageDataItemName::Flags))
                {
                    attributes.push(MessageDataItemName::Flags);
                }
            }
            if let Some(known) = self.snapshot.iter_mut().find(|old| old.uid == m.uid) {
                known.flags = m.flags.clone();
            }
            let mut out = format!("* {} FETCH (", sequence).into_bytes();
            let mut first = true;
            if uid
                && !attributes
                    .iter()
                    .any(|a| matches!(a, MessageDataItemName::Uid))
            {
                out.extend_from_slice(format!("UID {}", m.uid).as_bytes());
                first = false;
            }
            for a in &attributes {
                if !first {
                    out.push(b' ')
                }
                first = false;
                let simple = match a {
                    MessageDataItemName::Uid => Some(format!("UID {}", m.uid)),
                    MessageDataItemName::Flags => Some(format!("FLAGS ({})", flags(&m))),
                    MessageDataItemName::Rfc822Size => Some(format!("RFC822.SIZE {}", m.size)),
                    MessageDataItemName::InternalDate => Some(format!(
                        "INTERNALDATE {}",
                        mime::quote(
                            &DateTime::parse_from_rfc3339(&m.date)?
                                .format("%d-%b-%Y %H:%M:%S %z")
                                .to_string()
                        )
                    )),
                    MessageDataItemName::Envelope => Some(format!(
                        "ENVELOPE {}",
                        mime::envelope(&mime::parse_headers_only(&raw)?)
                    )),
                    MessageDataItemName::Body => Some(format!(
                        "BODY {}",
                        mime::structure(
                            mail.as_ref().context("message bytes required")?,
                            false,
                            0
                        )?
                    )),
                    MessageDataItemName::BodyStructure => Some(format!(
                        "BODYSTRUCTURE {}",
                        mime::structure(mail.as_ref().context("message bytes required")?, true, 0)?
                    )),
                    _ => None,
                };
                if let Some(s) = simple {
                    out.extend_from_slice(s.as_bytes());
                    continue;
                }
                let (name, data) = match a {
                    MessageDataItemName::Rfc822 => ("RFC822".into(), Some(raw.clone())),
                    MessageDataItemName::Rfc822Header => {
                        ("RFC822.HEADER".into(), Some(mime::split(&raw).0.to_vec()))
                    }
                    MessageDataItemName::Rfc822Text => {
                        ("RFC822.TEXT".into(), Some(mime::split(&raw).1.to_vec()))
                    }
                    MessageDataItemName::BodyExt {
                        section, partial, ..
                    } => {
                        let (section, data) = if mime::section_needs_parse(section) {
                            mime::section(
                                mail.as_ref().context("message bytes required")?,
                                section,
                            )?
                        } else {
                            mime::raw_section(&raw, section)?
                        };
                        let mut name = format!("BODY[{section}]");
                        let data = if let Some((offset, length)) = partial {
                            name.push_str(&format!("<{offset}>"));
                            data.map(|b| {
                                let start = (*offset as usize).min(b.len());
                                b[start..(start + length.get() as usize).min(b.len())].to_vec()
                            })
                        } else {
                            data
                        };
                        (name, data)
                    }
                    _ => bail!("unsupported fetch attribute"),
                };
                match data {
                    Some(bytes) => {
                        out.extend_from_slice(format!("{name} {{{}}}\r\n", bytes.len()).as_bytes());
                        out.extend(bytes)
                    }
                    None => out.extend_from_slice(format!("{name} NIL").as_bytes()),
                }
            }
            out.extend_from_slice(b")\r\n");
            self.send(out).await?;
        }
        self.ok(tag, "FETCH complete").await
    }
    async fn handle(&mut self, command: &Command<'_>) -> Result<bool> {
        let tag = command.tag.as_ref();
        if !matches!(
            command.body,
            CommandBody::Fetch { .. }
                | CommandBody::Copy { .. }
                | CommandBody::Move { .. }
                | CommandBody::Store { .. }
                | CommandBody::Search { .. }
                | CommandBody::Idle
                | CommandBody::Select { .. }
                | CommandBody::Examine { .. }
                | CommandBody::Login { .. }
                | CommandBody::Authenticate { .. }
                | CommandBody::Capability
                | CommandBody::Logout
        ) {
            self.refresh().await?;
        }
        match &command.body {
            CommandBody::Capability => {
                self.send(format!("* CAPABILITY {CAPABILITIES}\r\n"))
                    .await?;
                self.ok(tag, "CAPABILITY complete").await?
            }
            CommandBody::Noop => {
                self.refresh().await?;
                self.ok(tag, "NOOP complete").await?
            }
            CommandBody::Logout => {
                self.send(format!("* BYE Logging out\r\n{tag} OK LOGOUT complete\r\n"))
                    .await?;
                return Ok(false);
            }
            CommandBody::Login { username, password } => {
                self.login(
                    astring(username)?,
                    password.declassify().as_ref().to_vec(),
                    tag,
                )
                .await?
            }
            CommandBody::Authenticate {
                mechanism,
                initial_response,
            } => {
                ensure!(
                    mechanism.to_string().eq_ignore_ascii_case("PLAIN"),
                    "unsupported SASL mechanism"
                );
                let bytes = if let Some(ir) = initial_response {
                    ir.declassify().to_vec()
                } else {
                    self.send("+ \r\n").await?;
                    let l =
                        tokio::time::timeout(Duration::from_secs(30), line(&mut self.reader, 4096))
                            .await??;
                    STANDARD.decode(&l[..l.len() - 2])?
                };
                let parts = bytes.split(|b| *b == 0).collect::<Vec<_>>();
                ensure!(
                    parts.len() == 3 && (parts[0].is_empty() || parts[0] == parts[1]),
                    "invalid SASL authorization identity"
                );
                self.login(
                    std::str::from_utf8(parts[1])?.into(),
                    parts[2].to_vec(),
                    tag,
                )
                .await?;
            }
            _ => {
                let p = self.principal()?;
                match &command.body {
                    CommandBody::Select { mailbox } => self.choose(mailbox, false, tag).await?,
                    CommandBody::Examine { mailbox } => self.choose(mailbox, true, tag).await?,
                    CommandBody::Unselect => {
                        self.folder = None;
                        self.snapshot.clear();
                        self.ok(tag, "UNSELECT complete").await?
                    }
                    CommandBody::List {
                        reference,
                        mailbox_wildcard,
                    }
                    | CommandBody::Lsub {
                        reference,
                        mailbox_wildcard,
                    } => {
                        let lsub = matches!(command.body, CommandBody::Lsub { .. });
                        let reference = mailbox(reference)?;
                        let pattern = wildcard(mailbox_wildcard)?;
                        let kind = if lsub { "LSUB" } else { "LIST" };
                        if pattern.is_empty() {
                            self.send(format!("* {kind} (\\Noselect) \"/\" \"\"\r\n"))
                                .await?;
                        } else {
                            let pattern = if reference.is_empty() || pattern.starts_with('/') {
                                pattern
                            } else {
                                format!("{reference}{pattern}")
                            };
                            let folders = self.store.folders(&p)?;
                            let subscriptions = self.store.subscriptions(&p)?;
                            let source: Vec<String> = if lsub {
                                subscriptions.clone()
                            } else {
                                folders.iter().map(|f| f.name.clone()).collect()
                            };
                            let mut names = BTreeSet::new();
                            for name in &source {
                                names.insert(name.clone());
                                names.extend(crate::mailbox::ancestors(name).map(str::to_owned));
                            }
                            for name in &names {
                                if !matches_pattern(&pattern, name) {
                                    continue;
                                }
                                let exists = folders.iter().any(|f| &f.name == name);
                                let subscribed = subscriptions.contains(name);
                                if lsub
                                    && !subscribed
                                    && !source.iter().any(|n| n.starts_with(&format!("{name}/")))
                                {
                                    continue;
                                }
                                let children = folders
                                    .iter()
                                    .any(|f| f.name.starts_with(&format!("{name}/")));
                                let special = match name.as_str() {
                                    "Drafts" => "\\Drafts",
                                    "Sent" => "\\Sent",
                                    "Trash" => "\\Trash",
                                    "Junk" => "\\Junk",
                                    _ => "",
                                };
                                let selectable = if !exists || (lsub && !subscribed) {
                                    "\\Noselect "
                                } else {
                                    ""
                                };
                                let hierarchy = if children {
                                    "\\HasChildren"
                                } else {
                                    "\\HasNoChildren"
                                };
                                self.send(format!(
                                    "* {kind} ({selectable}{hierarchy} {special}) \"/\" {}\r\n",
                                    mime::quote(name)
                                ))
                                .await?;
                            }
                        }
                        self.ok(tag, "LIST complete").await?;
                    }
                    CommandBody::Create { mailbox: m } => {
                        self.store.create_folder(&p, &mailbox(m)?)?;
                        self.ok(tag, "CREATE complete").await?
                    }
                    CommandBody::Delete { mailbox: m } => {
                        self.store.delete_folder(&p, &mailbox(m)?)?;
                        self.ok(tag, "DELETE complete").await?
                    }
                    CommandBody::Rename { from, to } => {
                        self.store
                            .rename_folder(&p, &mailbox(from)?, &mailbox(to)?)?;
                        self.ok(tag, "RENAME complete").await?
                    }
                    CommandBody::Subscribe { mailbox: m }
                    | CommandBody::Unsubscribe { mailbox: m } => {
                        self.store.subscribe(
                            &p,
                            &mailbox(m)?,
                            matches!(command.body, CommandBody::Subscribe { .. }),
                        )?;
                        self.ok(tag, "Subscription updated").await?
                    }
                    CommandBody::Status {
                        mailbox: m,
                        item_names,
                    } => {
                        let f = self.store.folder(&p, &mailbox(m)?)?;
                        let ms = self.store.messages(&p, &f)?;
                        let mut values = Vec::new();
                        for item in item_names.iter() {
                            let (name, n) = match item {
                                StatusDataItemName::Messages => ("MESSAGES", ms.len() as u32),
                                StatusDataItemName::Recent => (
                                    "RECENT",
                                    ms.iter().filter(|m| m.recent).count() as u32
                                        + if self
                                            .folder
                                            .as_ref()
                                            .is_some_and(|selected| selected.id == f.id)
                                        {
                                            self.recent.len() as u32
                                        } else {
                                            0
                                        },
                                ),
                                StatusDataItemName::UidNext => ("UIDNEXT", f.next),
                                StatusDataItemName::UidValidity => ("UIDVALIDITY", f.validity),
                                StatusDataItemName::Unseen => (
                                    "UNSEEN",
                                    ms.iter().filter(|m| !m.flags.contains("\\Seen")).count()
                                        as u32,
                                ),
                                _ => bail!("unsupported status item"),
                            };
                            values.push(format!("{name} {n}"))
                        }
                        self.send(format!(
                            "* STATUS {} ({})\r\n",
                            mime::quote(&f.name),
                            values.join(" ")
                        ))
                        .await?;
                        self.ok(tag, "STATUS complete").await?;
                    }
                    CommandBody::Append {
                        mailbox: m,
                        flags,
                        date,
                        message,
                    } => {
                        let principal = p.clone();
                        let name = mailbox(m)?;
                        let bytes = message.as_ref().to_vec();
                        let flags = flags.iter().map(|f| f.to_string()).collect();
                        let date = date.as_ref().map(|d| d.as_ref().to_rfc3339());
                        let (validity, assigned) = self
                            .store
                            .object_io(move |store| {
                                store.append(&principal, &name, &bytes, flags, date)
                            })
                            .await?;
                        self.refresh().await?;
                        self.ok(
                            tag,
                            &format!("[APPENDUID {validity} {assigned}] APPEND complete"),
                        )
                        .await?
                    }
                    CommandBody::Check => {
                        self.folder()?;
                        self.ok(tag, "CHECK complete").await?
                    }
                    CommandBody::Close => {
                        let f = self.folder()?;
                        if !self.read_only {
                            self.store.expunge(&p, &f)?
                        }
                        self.folder = None;
                        self.snapshot.clear();
                        self.ok(tag, "CLOSE complete").await?
                    }
                    CommandBody::Expunge => {
                        ensure!(!self.read_only, "read-only mailbox");
                        let f = self.folder()?;
                        self.store.expunge(&p, &f)?;
                        self.refresh().await?;
                        self.ok(tag, "EXPUNGE complete").await?
                    }
                    CommandBody::Fetch {
                        sequence_set,
                        macro_or_item_names,
                        uid,
                    } => {
                        self.fetch(sequence_set, macro_or_item_names, *uid, tag)
                            .await?
                    }
                    CommandBody::Store {
                        sequence_set,
                        kind,
                        response,
                        flags: updates,
                        uid,
                    } => {
                        ensure!(!self.read_only, "read-only mailbox");
                        let f = self.folder()?;
                        let ms = self.view(&p, &f)?;
                        let max = if *uid {
                            ms.last().map(|(_, m)| m.uid).unwrap_or(0)
                        } else {
                            self.snapshot.len() as u32
                        };
                        let updates: BTreeSet<String> =
                            updates.iter().map(|f| f.to_string()).collect();
                        for (sequence, m) in &ms {
                            if selected(sequence_set, if *uid { m.uid } else { *sequence }, max) {
                                let mode = match kind {
                                    StoreType::Replace => "replace",
                                    StoreType::Add => "add",
                                    StoreType::Remove => "remove",
                                };
                                let new = self.store.update_flags(&p, &f, m.uid, &updates, mode)?;
                                if let Some(known) =
                                    self.snapshot.iter_mut().find(|old| old.uid == m.uid)
                                {
                                    known.flags = new.clone();
                                }
                                if *response != StoreResponse::Silent {
                                    self.send(format!(
                                        "* {} FETCH (UID {} FLAGS ({}))\r\n",
                                        sequence,
                                        m.uid,
                                        new.iter().cloned().collect::<Vec<_>>().join(" ")
                                    ))
                                    .await?;
                                }
                            }
                        }
                        self.ok(tag, "STORE complete").await?;
                    }
                    CommandBody::Copy {
                        sequence_set,
                        mailbox: m,
                        uid,
                    }
                    | CommandBody::Move {
                        sequence_set,
                        mailbox: m,
                        uid,
                    } => {
                        let moving = matches!(command.body, CommandBody::Move { .. });
                        ensure!(!moving || !self.read_only, "read-only mailbox");
                        let f = self.folder()?;
                        let uids = if *uid {
                            let ms = self.store.messages(&p, &f)?;
                            let max = ms.last().map(|m| m.uid).unwrap_or(0);
                            ms.iter()
                                .filter(|m| selected(sequence_set, m.uid, max))
                                .map(|m| m.uid)
                                .collect::<Vec<_>>()
                        } else {
                            self.view(&p, &f)?
                                .iter()
                                .filter(|(sequence, _)| {
                                    selected(sequence_set, *sequence, self.snapshot.len() as u32)
                                })
                                .map(|(_, m)| m.uid)
                                .collect::<Vec<_>>()
                        };
                        let (validity, mapping) =
                            self.store.copy_move(&p, &f, &uids, &mailbox(m)?, moving)?;
                        let code = if mapping.is_empty() {
                            String::new()
                        } else {
                            format!(
                                "[COPYUID {validity} {} {}] ",
                                uid_list(mapping.iter().map(|(s, _)| *s)),
                                uid_list(mapping.iter().map(|(_, d)| *d))
                            )
                        };
                        if moving {
                            if !code.is_empty() {
                                self.send(format!("* OK {code}Moved UID mapping\r\n"))
                                    .await?;
                            }
                            self.refresh().await?;
                            self.ok(tag, "MOVE complete").await?;
                        } else {
                            self.refresh().await?;
                            self.ok(tag, &format!("{code}COPY complete")).await?;
                        }
                    }
                    CommandBody::Search {
                        charset,
                        criteria,
                        uid,
                    } => {
                        ensure!(
                            charset
                                .as_ref()
                                .is_none_or(|c| c.as_ref().eq_ignore_ascii_case("UTF-8")
                                    || c.as_ref().eq_ignore_ascii_case("US-ASCII")),
                            "unsupported charset"
                        );
                        let f = self.folder()?;
                        let ms = self.view(&p, &f)?;
                        let mut found = Vec::new();
                        for (sequence, m) in &ms {
                            let raw = if search_needs_bytes(criteria) {
                                let hash = m.hash.clone();
                                self.store
                                    .object_io(move |store| store.read_blob(&hash))
                                    .await?
                            } else {
                                Vec::new()
                            };
                            if search(
                                criteria,
                                m,
                                *sequence,
                                self.snapshot.len() as u32,
                                ms.last().map(|(_, m)| m.uid).unwrap_or(0),
                                &raw,
                            )? {
                                found.push(if *uid { m.uid } else { *sequence }.to_string())
                            }
                        }
                        self.send(format!(
                            "* SEARCH{}\r\n",
                            if found.is_empty() {
                                String::new()
                            } else {
                                format!(" {}", found.join(" "))
                            }
                        ))
                        .await?;
                        self.ok(tag, "SEARCH complete").await?;
                    }
                    CommandBody::Idle => {
                        self.folder()?;
                        let mut rx = self.store.events.subscribe();
                        self.refresh().await?;
                        self.send("+ Idling\r\n").await?;
                        {
                            let principal = self.principal()?;
                            let folder = self.folder()?;
                            let pending = tokio::time::timeout(
                                Duration::from_secs(1740),
                                line(&mut self.reader, LINE_LIMIT),
                            );
                            tokio::pin!(pending);
                            // CLI administration uses a separate Store/process, so its
                            // revocations cannot rely on this process's broadcast channel.
                            let mut authorization_tick =
                                tokio::time::interval(Duration::from_secs(1));
                            loop {
                                tokio::select! {
                                    _=authorization_tick.tick()=>{
                                        if !self.store.principal_active(&principal)? {
                                            self.writer.write_all(b"* BYE Credentials revoked\r\n").await?;
                                            bail!("principal revoked");
                                        }
                                    },
                                    done=&mut pending=>{ensure!(done??.eq_ignore_ascii_case(b"DONE\r\n"),"expected DONE");break},
                                    _event=rx.recv()=>{refresh_state(&self.store,&principal,&folder,&mut self.snapshot,&mut self.recent,self.read_only,&mut self.writer).await?;}
                                }
                            }
                        }
                        self.ok(tag, "IDLE complete").await?;
                    }
                    _ => {
                        self.send(format!("{tag} BAD Command not implemented\r\n"))
                            .await?;
                    }
                }
            }
        }
        Ok(true)
    }
}
fn decoded_body(mail: &mailparse::ParsedMail<'_>) -> String {
    if mail.subparts.is_empty() {
        mail.get_body()
            .unwrap_or_else(|_| String::from_utf8_lossy(mime::split(mail.raw_bytes).1).into_owned())
    } else {
        mail.subparts
            .iter()
            .map(decoded_body)
            .collect::<Vec<_>>()
            .join("\n")
    }
}
fn search_needs_bytes(key: &SearchKey<'_>) -> bool {
    use SearchKey::*;
    match key {
        And(keys) => keys.as_ref().iter().any(search_needs_bytes),
        Or(a, b) => search_needs_bytes(a) || search_needs_bytes(b),
        Not(k) => search_needs_bytes(k),
        SentBefore(_)
        | SentOn(_)
        | SentSince(_)
        | Bcc(_)
        | Cc(_)
        | From(_)
        | To(_)
        | Subject(_)
        | Header(_, _)
        | Body(_)
        | Text(_) => true,
        _ => false,
    }
}

fn search(
    key: &SearchKey<'_>,
    m: &Message,
    seq: u32,
    count: u32,
    max_uid: u32,
    raw: &[u8],
) -> Result<bool> {
    use SearchKey::*;
    let has = |f: &str| m.flags.iter().any(|x| x.eq_ignore_ascii_case(f));
    let contains = |hay: &str, needle: &AString<'_>| {
        hay.to_lowercase()
            .contains(&String::from_utf8_lossy(needle.as_ref()).to_lowercase())
    };
    let header = |key: &str| {
        mime::parse_headers_only(raw)
            .map(|m| m.headers.get_first_value(key).unwrap_or_default())
            .unwrap_or_default()
    };
    let internal = DateTime::parse_from_rfc3339(&m.date)?.date_naive();
    let sent = DateTime::parse_from_rfc2822(&header("Date"))
        .map(|d| d.date_naive())
        .unwrap_or(internal);
    Ok(match key {
        And(keys) => {
            let mut pass = true;
            for k in keys.as_ref() {
                pass &= search(k, m, seq, count, max_uid, raw)?
            }
            pass
        }
        Or(a, b) => {
            search(a, m, seq, count, max_uid, raw)? || search(b, m, seq, count, max_uid, raw)?
        }
        Not(k) => !search(k, m, seq, count, max_uid, raw)?,
        All => true,
        Old => !m.recent,
        Recent => m.recent,
        New => m.recent && !has("\\Seen"),
        Answered => has("\\Answered"),
        Deleted => has("\\Deleted"),
        Draft => has("\\Draft"),
        Flagged => has("\\Flagged"),
        Seen => has("\\Seen"),
        Unanswered => !has("\\Answered"),
        Undeleted => !has("\\Deleted"),
        Undraft => !has("\\Draft"),
        Unflagged => !has("\\Flagged"),
        Unseen => !has("\\Seen"),
        Keyword(k) => has(k.as_ref()),
        Unkeyword(k) => !has(k.as_ref()),
        SequenceSet(set) => selected(set, seq, count),
        Uid(set) => selected(set, m.uid, max_uid),
        Larger(n) => m.size > *n as usize,
        Smaller(n) => m.size < *n as usize,
        Before(d) => internal < *d.as_ref(),
        On(d) => internal == *d.as_ref(),
        Since(d) => internal >= *d.as_ref(),
        SentBefore(d) => sent < *d.as_ref(),
        SentOn(d) => sent == *d.as_ref(),
        SentSince(d) => sent >= *d.as_ref(),
        Bcc(s) => contains(&header("Bcc"), s),
        Cc(s) => contains(&header("Cc"), s),
        From(s) => contains(&header("From"), s),
        To(s) => contains(&header("To"), s),
        Subject(s) => contains(&header("Subject"), s),
        Header(k, v) => contains(&header(&astring(k)?), v),
        Body(s) => contains(&decoded_body(&mime::parse(raw)?), s),
        Text(s) => {
            let parsed = mime::parse(raw)?;
            let mut text = parsed
                .headers
                .iter()
                .map(|h| format!("{}: {}", h.get_key(), h.get_value()))
                .collect::<Vec<_>>()
                .join("\n");
            text.push_str(&decoded_body(&parsed));
            contains(&text, s)
        }
    })
}
pub async fn serve(stream: Stream, store: Arc<Store>) -> Result<()> {
    let (reader, writer) = tokio::io::split(stream);
    let mut s = Session {
        reader: BufReader::new(reader),
        writer,
        store,
        principal: None,
        folder: None,
        snapshot: Vec::new(),
        recent: BTreeSet::new(),
        read_only: false,
    };
    s.send("* OK mail-engine isolated development server\r\n")
        .await?;
    loop {
        let frame = s.frame().await?;
        if let Some(p) = &s.principal
            && !s.store.principal_active(p)?
        {
            s.send("* BYE Credentials revoked\r\n").await?;
            return Ok(());
        }
        if let Some((tag, set)) = uid_expunge(&frame)? {
            let result = async {
                let p = s.principal()?;
                ensure!(!s.read_only, "read-only mailbox");
                s.refresh().await?;
                let f = s.folder()?;
                let uids = s
                    .store
                    .messages(&p, &f)?
                    .into_iter()
                    .filter(|m| selected(&set, m.uid, 0))
                    .map(|m| m.uid)
                    .collect::<Vec<_>>();
                s.store.expunge_uids(&p, &f, Some(&uids))?;
                s.refresh().await?;
                s.ok(&tag, "UID EXPUNGE complete").await
            }
            .await;
            if result.is_err() {
                s.send(format!("{tag} NO UID EXPUNGE unavailable or rejected\r\n"))
                    .await?;
            }
            continue;
        }
        let (_, command) = CommandCodec::default()
            .decode(&frame)
            .map_err(|_| anyhow::anyhow!("invalid command"))?;
        let tag = command.tag.as_ref();
        let name = command.body.name();
        tracing::debug!(
            protocol = "imap",
            command = name,
            outcome = "received",
            "local protocol command"
        );
        match s.handle(&command).await {
            Ok(false) => return Ok(()),
            Ok(true) => {}
            Err(_) => {
                if let Some(p) = &s.principal
                    && !s.store.principal_active(p)?
                {
                    return Ok(());
                }
                tracing::warn!(
                    protocol = "imap",
                    command = name,
                    outcome = "rejected",
                    "command did not complete"
                );
                s.send(format!("{tag} NO Operation unavailable or rejected\r\n"))
                    .await?
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reversed_ranges_and_patterns() {
        let set = SequenceSet::try_from("8:2,20:*").unwrap();
        assert!(selected(&set, 3, 25));
        assert!(selected(&set, 24, 25));
        assert!(!selected(&set, 10, 25));
        assert!(matches_pattern("%", "INBOX"));
        assert!(!matches_pattern("%", "A/B"));
        assert!(matches_pattern("*", "A/B"));
    }
}
