//! IMAP4rev1 wire names are preserved byte-for-byte, including modified UTF-7.
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};

pub fn validate(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty() && name.len() <= 512,
        "invalid mailbox name length"
    );
    ensure!(
        name.bytes().all(|b| (32..127).contains(&b)),
        "mailbox requires modified UTF-7"
    );
    ensure!(
        !name.split('/').any(str::is_empty),
        "empty hierarchy component"
    );
    let mut rest = name;
    let mut shifted = false;
    while let Some(at) = rest.find('&') {
        if at > 0 {
            shifted = false;
        }
        rest = &rest[at + 1..];
        let end = rest
            .find('-')
            .ok_or_else(|| anyhow::anyhow!("unterminated mailbox shift"))?;
        let encoded = &rest[..end];
        if encoded.is_empty() {
            shifted = false;
        } else {
            ensure!(
                !shifted
                    && encoded
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b','),
                "invalid mailbox shift"
            );
            let bytes = STANDARD_NO_PAD.decode(encoded.replace(',', "/"))?;
            ensure!(bytes.len() % 2 == 0, "invalid mailbox UTF-16");
            let text = String::from_utf16(
                &bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| u16::from_be_bytes([b[0], b[1]]))
                    .collect::<Vec<_>>(),
            )?;
            ensure!(
                !text.is_empty() && text.chars().all(|c| !(' '..='~').contains(&c)),
                "superfluous mailbox encoding"
            );
            shifted = true;
        }
        rest = &rest[end + 1..];
    }
    Ok(())
}

pub fn ancestors(name: &str) -> impl Iterator<Item = &str> {
    name.match_indices('/').map(|(at, _)| &name[..at])
}
