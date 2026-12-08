//! Makes Tasuki's release signing key (plan.md 6.14).
//!
//!     cargo run -p tasuki --example release_key
//!
//! Writes the public key into `assets/release-key.pub` (commit it) and
//! prints the private key once, for the GitHub secret `TASUKI_SIGNING_KEY`.
//! The private key is not saved anywhere: whoever has it can sign updates
//! that every installed Tasuki accepts. Run this once; a new key means
//! copies installed with the old one can no longer update themselves.

use ed25519_dalek::SigningKey;
use std::path::Path;
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};

fn main() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/release-key.pub");
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    if existing
        .lines()
        .any(|line| !line.trim().is_empty() && !line.starts_with('#'))
    {
        eprintln!(
            "{} already holds a key. Replacing it stops installed copies from \
             updating; delete the key line by hand first if you really mean to.",
            path.display()
        );
        std::process::exit(1);
    }

    let mut seed = [0u8; 32];
    // SAFETY: fills the buffer from the system's random number generator.
    let status = unsafe { BCryptGenRandom(None, &mut seed, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if status.is_err() {
        eprintln!("could not get random bytes: {status:?}");
        std::process::exit(1);
    }
    let signing = SigningKey::from_bytes(&seed);
    let public = hex(signing.verifying_key().as_bytes());

    let header: String = existing
        .lines()
        .filter(|line| line.starts_with('#') && !line.contains("No key yet"))
        .map(|line| format!("{line}\n"))
        .collect();
    if let Err(error) = std::fs::write(&path, format!("{header}{public}\n")) {
        eprintln!("could not write {}: {error}", path.display());
        std::process::exit(1);
    }
    println!("Public key written to {}. Commit it.", path.display());
    println!();
    println!("Private key (shown once; it is not saved anywhere):");
    println!();
    println!("    {}", hex(&seed));
    println!();
    println!("On GitHub: the repository's Settings > Secrets and variables > Actions >");
    println!("New repository secret, named TASUKI_SIGNING_KEY, with the line above.");
    println!("Keep a copy somewhere safe (a password manager), then clear this window.");
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
