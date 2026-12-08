//! Signs a release's setup program (plan.md 6.14). Used by
//! `scripts/package.py` in the release workflow:
//!
//!     TASUKI_SIGNING_KEY=<hex> cargo run -p tasuki --example sign_release -- <file>
//!
//! Writes `<file>.sig`: the Ed25519 signature as hex. Refuses if the key does
//! not match `assets/release-key.pub`, since installed copies would then
//! refuse the update.

use ed25519_dalek::{Signer, SigningKey};
use std::path::PathBuf;

fn main() {
    if let Err(error) = run() {
        eprintln!("sign_release: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let file = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("usage: sign_release <file>")?;
    let secret =
        std::env::var("TASUKI_SIGNING_KEY").map_err(|_| "TASUKI_SIGNING_KEY is not set")?;
    let seed: [u8; 32] = unhex(secret.trim())
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or("TASUKI_SIGNING_KEY is not 32 bytes of hex")?;
    let signing = SigningKey::from_bytes(&seed);

    let public = include_str!("../../../assets/release-key.pub")
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .ok_or("assets/release-key.pub has no key yet")?;
    if hex(signing.verifying_key().as_bytes()) != public.to_lowercase() {
        return Err("TASUKI_SIGNING_KEY does not match assets/release-key.pub".into());
    }

    let data = std::fs::read(&file).map_err(|error| format!("{}: {error}", file.display()))?;
    let signature = hex(&signing.sign(&data).to_bytes());
    let mut out = file.into_os_string();
    out.push(".sig");
    let out = PathBuf::from(out);
    std::fs::write(&out, format!("{signature}\n"))
        .map_err(|error| format!("{}: {error}", out.display()))?;
    println!("signed: {}", out.display());
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok())
        .collect()
}
