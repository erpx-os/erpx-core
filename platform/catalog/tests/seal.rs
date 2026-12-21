#![cfg(not(target_arch = "wasm32"))]

use erpx_catalog::{RingSeal, SealError, SealKey, SealPort, VerifyingKey};
use ring::digest::{SHA256, digest};

const DOMAIN: &[u8] = b"erpx-seal-test-v1";
const OTHER_DOMAIN: &[u8] = b"erpx-seal-other-v1";
const MESSAGE: &[u8] = b"federation payload";

#[test]
fn generated_pkcs8_key_signs_and_verifies_round_trip() {
    let key = RingSeal.generate().unwrap();
    assert_eq!(key.pkcs8().len(), 83);
    assert_ne!(key.public_key(), [0u8; 32]);
    let reloaded = SealKey::from_pkcs8(key.pkcs8()).unwrap();
    assert_eq!(reloaded.public_key(), key.public_key());
    assert_eq!(reloaded.pkcs8(), key.pkcs8());
    let signature = RingSeal.sign(&reloaded, DOMAIN, MESSAGE).unwrap();
    assert_eq!(signature.len(), 64);
    assert_eq!(
        RingSeal
            .verify(&key.verifying_key(), DOMAIN, MESSAGE, &signature)
            .unwrap(),
        ()
    );
    let other = RingSeal.generate().unwrap();
    assert_ne!(other.pkcs8(), key.pkcs8());
    assert_ne!(other.public_key(), key.public_key());
}

#[test]
fn fingerprint_is_sha256_hex_of_public_key() {
    let key = RingSeal.generate().unwrap();
    let expected = hex::encode(digest(&SHA256, &key.public_key()));
    assert_eq!(key.fingerprint(), expected);
    assert_eq!(expected.len(), 64);
    assert_eq!(key.verifying_key().fingerprint(), expected);
    assert_eq!(RingSeal.fingerprint(&key.verifying_key()), expected);
}

#[test]
fn tampered_message_signature_domain_and_key_are_rejected() {
    let key = RingSeal.generate().unwrap();
    let signature = RingSeal.sign(&key, DOMAIN, MESSAGE).unwrap();
    let verifying = key.verifying_key();
    let mut tampered_message = MESSAGE.to_vec();
    tampered_message[0] ^= 1;
    assert_eq!(
        RingSeal.verify(&verifying, DOMAIN, &tampered_message, &signature),
        Err(SealError::InvalidSignature)
    );
    let mut tampered_signature = signature;
    tampered_signature[0] ^= 1;
    assert_eq!(
        RingSeal.verify(&verifying, DOMAIN, MESSAGE, &tampered_signature),
        Err(SealError::InvalidSignature)
    );
    assert_eq!(
        RingSeal.verify(&verifying, OTHER_DOMAIN, MESSAGE, &signature),
        Err(SealError::InvalidSignature)
    );
    let other = RingSeal.generate().unwrap();
    assert_eq!(
        RingSeal.verify(&other.verifying_key(), DOMAIN, MESSAGE, &signature),
        Err(SealError::InvalidSignature)
    );
    assert_eq!(
        RingSeal.verify(&verifying, DOMAIN, MESSAGE, &signature[..63]),
        Err(SealError::InvalidSignature)
    );
}

#[test]
fn domain_separation_produces_distinct_signatures() {
    let key = RingSeal.generate().unwrap();
    let first = RingSeal.sign(&key, DOMAIN, MESSAGE).unwrap();
    let second = RingSeal.sign(&key, OTHER_DOMAIN, MESSAGE).unwrap();
    assert_ne!(first, second);
    assert_eq!(
        RingSeal.sign(&key, b"", MESSAGE),
        Err(SealError::InvalidDomain)
    );
    assert_eq!(
        RingSeal.verify(&key.verifying_key(), b"", MESSAGE, &first),
        Err(SealError::InvalidDomain)
    );
}

#[test]
fn seed_key_is_deterministic_and_pkcs8_round_trips() {
    let seed = [7u8; 32];
    let key = SealKey::from_seed(&seed).unwrap();
    let again = SealKey::from_seed(&seed).unwrap();
    assert_eq!(again.public_key(), key.public_key());
    assert_eq!(again.pkcs8(), key.pkcs8());
    assert_eq!(again.pkcs8().len(), 83);
    let reloaded = SealKey::from_pkcs8(key.pkcs8()).unwrap();
    assert_eq!(reloaded.public_key(), key.public_key());
    let signature = RingSeal.sign(&reloaded, DOMAIN, MESSAGE).unwrap();
    assert_eq!(
        RingSeal
            .verify(&key.verifying_key(), DOMAIN, MESSAGE, &signature)
            .unwrap(),
        ()
    );
    let other = SealKey::from_seed(&[8u8; 32]).unwrap();
    assert_ne!(other.public_key(), key.public_key());
}

#[test]
fn invalid_keys_are_rejected() {
    assert_eq!(SealKey::from_pkcs8(b""), Err(SealError::InvalidKey));
    assert_eq!(
        SealKey::from_pkcs8(b"not a pkcs8 der"),
        Err(SealError::InvalidKey)
    );
    let key = SealKey::from_seed(&[9u8; 32]).unwrap();
    let truncated = &key.pkcs8()[..key.pkcs8().len() - 1];
    assert_eq!(SealKey::from_pkcs8(truncated), Err(SealError::InvalidKey));
    assert_eq!(SealKey::from_seed(&[0u8; 32]), Err(SealError::InvalidKey));
    assert_eq!(VerifyingKey::new([0u8; 32]), Err(SealError::InvalidKey));
    assert!(VerifyingKey::new([1u8; 32]).is_ok());
}
