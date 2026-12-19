use std::fmt;

use ring::digest::{SHA256, digest};
use ring::rand::SystemRandom;
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};

const PKCS8_PREFIX: [u8; 16] = [
    0x30, 0x51, 0x02, 0x01, 0x01, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
];
const PKCS8_MID: [u8; 3] = [0x81, 0x21, 0x00];

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SealError {
    InvalidKey,
    InvalidDomain,
    InvalidSignature,
    Generate,
}

impl fmt::Display for SealError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidKey => write!(formatter, "invalid signing key"),
            Self::InvalidDomain => write!(formatter, "signing domain must not be empty"),
            Self::InvalidSignature => write!(formatter, "invalid signature"),
            Self::Generate => write!(formatter, "signing key generation failed"),
        }
    }
}

impl std::error::Error for SealError {}

#[derive(Clone, Eq, PartialEq)]
pub struct SealKey {
    pkcs8: Vec<u8>,
    public: [u8; 32],
}

impl SealKey {
    pub fn pkcs8(&self) -> &[u8] {
        &self.pkcs8
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.public
    }

    pub fn verifying_key(&self) -> VerifyingKey {
        VerifyingKey(self.public)
    }

    pub fn fingerprint(&self) -> String {
        sha256_hex(&self.public)
    }
}

impl fmt::Debug for SealKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SealKey")
            .field("pkcs8", &"<redacted>")
            .field("public_key", &hex::encode(self.public))
            .finish()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VerifyingKey([u8; 32]);

impl VerifyingKey {
    pub fn new(bytes: [u8; 32]) -> Result<Self, SealError> {
        if bytes.iter().all(|byte| *byte == 0) {
            return Err(SealError::InvalidKey);
        }
        Ok(Self(bytes))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub fn fingerprint(&self) -> String {
        sha256_hex(&self.0)
    }
}

pub trait SealPort {
    fn generate(&self) -> Result<SealKey, SealError>;
    fn from_pkcs8(&self, pkcs8: &[u8]) -> Result<SealKey, SealError>;
    fn from_seed(&self, seed: &[u8; 32]) -> Result<SealKey, SealError>;
    fn sign(&self, key: &SealKey, domain: &[u8], message: &[u8]) -> Result<[u8; 64], SealError>;
    fn verify(
        &self,
        key: &VerifyingKey,
        domain: &[u8],
        message: &[u8],
        signature: &[u8],
    ) -> Result<(), SealError>;
    fn fingerprint(&self, key: &VerifyingKey) -> String;
}

pub struct RingSeal;

impl SealPort for RingSeal {
    fn generate(&self) -> Result<SealKey, SealError> {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .map_err(|_| SealError::Generate)?;
        self.from_pkcs8(pkcs8.as_ref())
            .map_err(|_| SealError::Generate)
    }

    fn from_pkcs8(&self, pkcs8: &[u8]) -> Result<SealKey, SealError> {
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8).map_err(|_| SealError::InvalidKey)?;
        Ok(SealKey {
            pkcs8: pkcs8.to_vec(),
            public: public_of(&pair),
        })
    }

    fn from_seed(&self, seed: &[u8; 32]) -> Result<SealKey, SealError> {
        if seed.iter().all(|byte| *byte == 0) {
            return Err(SealError::InvalidKey);
        }
        let direct =
            Ed25519KeyPair::from_seed_unchecked(seed).map_err(|_| SealError::InvalidKey)?;
        let public = public_of(&direct);
        let mut pkcs8 = Vec::with_capacity(PKCS8_PREFIX.len() + seed.len() + PKCS8_MID.len() + 32);
        pkcs8.extend_from_slice(&PKCS8_PREFIX);
        pkcs8.extend_from_slice(seed);
        pkcs8.extend_from_slice(&PKCS8_MID);
        pkcs8.extend_from_slice(&public);
        let key = self.from_pkcs8(&pkcs8)?;
        if key.public != public {
            return Err(SealError::InvalidKey);
        }
        Ok(key)
    }

    fn sign(&self, key: &SealKey, domain: &[u8], message: &[u8]) -> Result<[u8; 64], SealError> {
        require_domain(domain)?;
        let pair = Ed25519KeyPair::from_pkcs8(&key.pkcs8).map_err(|_| SealError::InvalidKey)?;
        if public_of(&pair) != key.public {
            return Err(SealError::InvalidKey);
        }
        let signature = pair.sign(&frame(domain, message));
        let bytes = signature.as_ref();
        let mut out = [0u8; 64];
        out.copy_from_slice(bytes);
        Ok(out)
    }

    fn verify(
        &self,
        key: &VerifyingKey,
        domain: &[u8],
        message: &[u8],
        signature: &[u8],
    ) -> Result<(), SealError> {
        require_domain(domain)?;
        if signature.len() != 64 {
            return Err(SealError::InvalidSignature);
        }
        UnparsedPublicKey::new(&ED25519, key.0)
            .verify(&frame(domain, message), signature)
            .map_err(|_| SealError::InvalidSignature)
    }

    fn fingerprint(&self, key: &VerifyingKey) -> String {
        key.fingerprint()
    }
}

pub(crate) fn frame(domain: &[u8], message: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(domain.len() + 1 + message.len());
    out.extend_from_slice(domain);
    out.push(0);
    out.extend_from_slice(message);
    out
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(digest(&SHA256, bytes))
}

fn require_domain(domain: &[u8]) -> Result<(), SealError> {
    if domain.is_empty() {
        return Err(SealError::InvalidDomain);
    }
    Ok(())
}

fn public_of(pair: &Ed25519KeyPair) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(pair.public_key().as_ref());
    out
}
