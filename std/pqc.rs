// First-party wrapper for the established AWS-LC provider; no KEM arithmetic
// or seed handling is implemented here. This source is shared by generated Rust
// and the Astra interpreter.
use aws_lc_rs::{hkdf, kem};
use std::fmt;
use zeroize::Zeroizing;

pub const PUBLIC_KEY_BYTES: usize = 1184;
pub const CIPHERTEXT_BYTES: usize = 1088;
pub const DERIVED_KEY_BYTES: usize = 32;
const CONTEXT_LIMIT: usize = 128;
const DERIVE_DOMAIN: &[u8] = b"mikasa:pqc:ml-kem-768:key-derivation:v1\0";

pub struct PrivateKey(kem::DecapsulationKey);
pub struct PublicKey(kem::EncapsulationKey);
pub struct SharedSecret(kem::SharedSecret);

impl fmt::Debug for PrivateKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("<ML-KEM-768 private key>")
    }
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("<ML-KEM-768 public key>")
    }
}

impl fmt::Debug for SharedSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("<ML-KEM-768 shared secret>")
    }
}

fn checked_bytes<const N: usize>(wire: Vec<i64>, error: &'static str) -> Result<[u8; N], String> {
    if wire.len() != N {
        return Err(error.into());
    }
    let mut bytes = [0; N];
    for (output, value) in bytes.iter_mut().zip(wire) {
        *output = u8::try_from(value).map_err(|_| error)?;
    }
    Ok(bytes)
}

fn wire_bytes(bytes: &[u8]) -> Vec<i64> {
    bytes.iter().copied().map(i64::from).collect()
}

/// Generate an ephemeral private key with the provider's system randomness.
pub fn keygen() -> Result<PrivateKey, String> {
    kem::DecapsulationKey::generate(&kem::ML_KEM_768)
        .map(PrivateKey)
        .map_err(|_| "pqc_keygen_failed".into())
}

pub fn public_key(key: &PrivateKey) -> Result<PublicKey, String> {
    key.0
        .encapsulation_key()
        .map(PublicKey)
        .map_err(|_| "pqc_public_key_failed".into())
}

pub fn export_public_key(key: &PublicKey) -> Result<Vec<i64>, String> {
    key.0
        .key_bytes()
        .map(|bytes| wire_bytes(bytes.as_ref()))
        .map_err(|_| "pqc_public_key_failed".into())
}

pub fn import_public_key(wire: Vec<i64>) -> Result<PublicKey, String> {
    let bytes = checked_bytes::<PUBLIC_KEY_BYTES>(wire, "pqc_invalid_public_key")?;
    kem::EncapsulationKey::new(&kem::ML_KEM_768, &bytes)
        .map(PublicKey)
        .map_err(|_| "pqc_invalid_public_key".into())
}

/// Return wire ciphertext and an opaque shared secret. This does not
/// authenticate the recipient's public key or the sender.
pub fn encapsulate(key: &PublicKey) -> Result<(Vec<i64>, SharedSecret), String> {
    key.0
        .encapsulate()
        .map(|(ciphertext, secret)| (wire_bytes(ciphertext.as_ref()), SharedSecret(secret)))
        .map_err(|_| "pqc_encapsulation_failed".into())
}

/// An accepted ciphertext length (even with a successful return) does not
/// authenticate sender or ciphertext. ML-KEM implements implicit rejection.
pub fn decapsulate(key: &PrivateKey, wire: Vec<i64>) -> Result<SharedSecret, String> {
    let bytes = checked_bytes::<CIPHERTEXT_BYTES>(wire, "pqc_invalid_ciphertext")?;
    key.0
        .decapsulate(kem::Ciphertext::from(bytes.as_slice()))
        .map(SharedSecret)
        .map_err(|_| "pqc_decapsulation_failed".into())
}

/// Explicit application bridge. The raw KEM secret never leaves the provider.
/// The returned ordinary vector is sensitive and is not automatically wiped.
pub fn derive_key_bytes(secret: &SharedSecret, context: &str) -> Result<Vec<i64>, String> {
    derive_key_material(secret, context).map(|bytes| wire_bytes(bytes.as_ref()))
}

pub(crate) fn derive_key_material(
    secret: &SharedSecret,
    context: &str,
) -> Result<Zeroizing<[u8; DERIVED_KEY_BYTES]>, String> {
    if context.is_empty() || context.len() > CONTEXT_LIMIT {
        return Err("pqc_invalid_context".into());
    }
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &[]).extract(secret.0.as_ref());
    // The complete info encoding is domain bytes, one NUL, then UTF-8 context.
    let info = [DERIVE_DOMAIN, context.as_bytes()];
    let okm = prk
        .expand(&info, hkdf::HKDF_SHA256)
        .map_err(|_| "pqc_derivation_failed")?;
    let mut bytes = Zeroizing::new([0; DERIVED_KEY_BYTES]);
    okm.fill(bytes.as_mut())
        .map_err(|_| "pqc_derivation_failed")?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_wire_exchange_and_derived_key_agree() {
        let recipient = keygen().unwrap();
        let public_wire = export_public_key(&public_key(&recipient).unwrap()).unwrap();
        assert_eq!(public_wire.len(), PUBLIC_KEY_BYTES);
        let remote_public = import_public_key(public_wire.clone()).unwrap();
        assert_eq!(export_public_key(&remote_public).unwrap(), public_wire);

        // Interoperate with the established provider directly on the sender.
        let provider_input = checked_bytes::<PUBLIC_KEY_BYTES>(public_wire, "test").unwrap();
        let provider_public =
            kem::EncapsulationKey::new(&kem::ML_KEM_768, &provider_input).unwrap();
        let (wire, provider_secret) = provider_public.encapsulate().unwrap();
        assert_eq!(wire.as_ref().len(), CIPHERTEXT_BYTES);
        let received = decapsulate(&recipient, wire_bytes(wire.as_ref())).unwrap();
        assert!(
            received.0.as_ref() == provider_secret.as_ref(),
            "provider exchange mismatch"
        );

        let (wire, sent) = encapsulate(&remote_public).unwrap();
        let received = decapsulate(&recipient, wire).unwrap();
        let sent_key = Zeroizing::new(derive_key_bytes(&sent, "sample/app/v1").unwrap());
        let received_key = Zeroizing::new(derive_key_bytes(&received, "sample/app/v1").unwrap());
        let other_use = Zeroizing::new(derive_key_bytes(&received, "sample/other/v1").unwrap());
        assert_eq!(sent_key.len(), DERIVED_KEY_BYTES);
        assert!(
            sent_key.as_slice() == received_key.as_slice(),
            "derived key mismatch"
        );
        assert!(
            sent_key.as_slice() != other_use.as_slice(),
            "context not applied"
        );
    }

    #[test]
    fn strict_transport_and_context_errors_and_redacted_debug() {
        assert_eq!(
            import_public_key(vec![]).unwrap_err(),
            "pqc_invalid_public_key"
        );
        assert_eq!(
            import_public_key(vec![256; PUBLIC_KEY_BYTES]).unwrap_err(),
            "pqc_invalid_public_key"
        );
        let recipient = keygen().unwrap();
        assert_eq!(format!("{recipient:?}"), "<ML-KEM-768 private key>");
        assert_eq!(
            decapsulate(&recipient, vec![]).unwrap_err(),
            "pqc_invalid_ciphertext"
        );
        assert_eq!(
            decapsulate(&recipient, vec![-1; CIPHERTEXT_BYTES]).unwrap_err(),
            "pqc_invalid_ciphertext"
        );
        let (_, secret) = encapsulate(&public_key(&recipient).unwrap()).unwrap();
        assert_eq!(format!("{secret:?}"), "<ML-KEM-768 shared secret>");
        assert_eq!(
            derive_key_bytes(&secret, "").unwrap_err(),
            "pqc_invalid_context"
        );
        assert_eq!(
            derive_key_bytes(&secret, &"é".repeat(65)).unwrap_err(),
            "pqc_invalid_context"
        );
    }
}
