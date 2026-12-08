//! Checking that an update was made by Tasuki's release workflow (plan.md
//! 6.14): an Ed25519 signature over the setup program, as hex, checked
//! against the public key in `assets/release-key.pub`.

use ed25519_dalek::{Signature, VerifyingKey};

const RELEASE_KEY: &str = include_str!("../../../assets/release-key.pub");

/// The release public key, if this build has one: the first line of
/// `release-key.pub` that is not a comment.
fn public_key() -> Result<VerifyingKey, String> {
    let line = RELEASE_KEY
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .ok_or("this build has no release key, so it cannot check updates")?;
    let bytes: [u8; 32] = hex(line)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or("this build's release key is not valid")?;
    VerifyingKey::from_bytes(&bytes).map_err(|_| "this build's release key is not valid".into())
}

/// Whether this build can check signatures at all.
pub fn has_key() -> bool {
    public_key().is_ok()
}

/// Checks `signature` (hex text, as in the release's `.sig` file) over
/// `data`.
pub fn verify(data: &[u8], signature: &[u8]) -> Result<(), String> {
    verify_with(&public_key()?, data, signature)
}

fn verify_with(key: &VerifyingKey, data: &[u8], signature: &[u8]) -> Result<(), String> {
    let text = std::str::from_utf8(signature).map_err(|_| "the signature is not text")?;
    let bytes: [u8; 64] = hex(text.trim())
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or("the signature is not 64 bytes of hex")?;
    key.verify_strict(data, &Signature::from_bytes(&bytes))
        .map_err(|_| {
            "the signature does not match: the download was not made by Tasuki's releases".into()
        })
}

/// Hex text to bytes.
fn hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn to_hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn accepts_only_matching_signatures() {
        let signing = SigningKey::from_bytes(&[7; 32]);
        let key = signing.verifying_key();
        let data = b"tasuki setup program";
        let signature = to_hex(&signing.sign(data).to_bytes());
        assert_eq!(verify_with(&key, data, signature.as_bytes()), Ok(()));
        assert_eq!(
            verify_with(&key, data, format!("{signature}\r\n").as_bytes()),
            Ok(())
        );
        // Another file, another key, or a mangled signature: refused.
        assert!(verify_with(&key, b"tampered", signature.as_bytes()).is_err());
        let other = SigningKey::from_bytes(&[8; 32]).verifying_key();
        assert!(verify_with(&other, data, signature.as_bytes()).is_err());
        assert!(verify_with(&key, data, b"00").is_err());
        assert!(verify_with(&key, data, b"zz").is_err());
    }

    #[test]
    fn reads_hex() {
        assert_eq!(hex("00ff7A"), Some(vec![0, 255, 122]));
        assert_eq!(hex("0"), None);
        assert_eq!(hex("0g"), None);
    }
}
