use crate::error::TrustError;
use crate::manifest::{Manifest, ProductId};
use crate::registry::TrustPort;
use crate::seal::{RingSeal, SealPort, VerifyingKey, frame, sha256_hex};

pub const SIGNING_DOMAIN: &str = "erpx-catalog-manifest-v1";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrustedEntry {
    pub publisher: String,
    pub owner: String,
    pub product_id: ProductId,
    pub public_key: [u8; 32],
    pub revoked: bool,
    pub expires_at: Option<u64>,
}

impl TrustedEntry {
    pub fn new(
        publisher: impl Into<String>,
        owner: impl Into<String>,
        product_id: ProductId,
        public_key_hex: &str,
    ) -> Result<Self, TrustError> {
        let publisher = publisher.into();
        let bytes = hex::decode(public_key_hex)
            .map_err(|_| TrustError::UnknownSigner(publisher.clone()))?;
        let public_key: [u8; 32] = bytes
            .try_into()
            .map_err(|_| TrustError::UnknownSigner(publisher.clone()))?;
        Ok(Self {
            publisher,
            owner: owner.into(),
            product_id,
            public_key,
            revoked: false,
            expires_at: None,
        })
    }

    pub fn revoked(mut self) -> Self {
        self.revoked = true;
        self
    }

    pub fn expires_at(mut self, expires_at: u64) -> Self {
        self.expires_at = Some(expires_at);
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrustSnapshot {
    pub entries: Vec<TrustedEntry>,
    pub issued_at_unix: u64,
    pub max_age_secs: u64,
}

impl TrustSnapshot {
    pub fn new(entries: Vec<TrustedEntry>, issued_at_unix: u64, max_age_secs: u64) -> Self {
        Self {
            entries,
            issued_at_unix,
            max_age_secs,
        }
    }

    pub fn verify_fresh(&self, now_unix: u64) -> Result<(), TrustError> {
        if now_unix < self.issued_at_unix {
            return Err(TrustError::Expired);
        }
        if now_unix - self.issued_at_unix >= self.max_age_secs {
            return Err(TrustError::Expired);
        }
        Ok(())
    }
}

pub struct Ed25519Trust {
    entries: Vec<TrustedEntry>,
    now_unix: u64,
}

impl Ed25519Trust {
    pub fn new(entries: Vec<TrustedEntry>, now_unix: u64) -> Self {
        Self { entries, now_unix }
    }

    pub fn from_snapshot(snapshot: TrustSnapshot, now_unix: u64) -> Result<Self, TrustError> {
        snapshot.verify_fresh(now_unix)?;
        Ok(Self {
            entries: snapshot.entries,
            now_unix,
        })
    }

    pub fn new_with_snapshot(
        entries: Vec<TrustedEntry>,
        issued_at_unix: u64,
        max_age_secs: u64,
        now_unix: u64,
    ) -> Result<Self, TrustError> {
        Self::from_snapshot(
            TrustSnapshot::new(entries, issued_at_unix, max_age_secs),
            now_unix,
        )
    }

    pub fn package(&self, bytes: &[u8]) -> PackageTrust<'_> {
        PackageTrust {
            authority: self,
            digest: package_digest(bytes),
        }
    }
}

pub struct PackageTrust<'a> {
    authority: &'a Ed25519Trust,
    digest: String,
}

impl TrustPort for PackageTrust<'_> {
    fn verify(&self, manifest: &Manifest) -> Result<String, TrustError> {
        if self
            .authority
            .pinned(manifest)
            .iter()
            .any(|entry| entry.revoked)
        {
            return Err(TrustError::Revoked);
        }
        if self.digest != manifest.digest {
            return Err(TrustError::DigestMismatch);
        }
        self.authority.verify(manifest)
    }
}

impl Ed25519Trust {
    fn pinned(&self, manifest: &Manifest) -> Vec<&TrustedEntry> {
        self.entries
            .iter()
            .filter(|entry| {
                entry.publisher == manifest.publisher
                    && entry.owner == manifest.owner
                    && entry.product_id == manifest.product_id
            })
            .collect()
    }

    pub fn verify(&self, manifest: &Manifest) -> Result<String, TrustError> {
        let publisher = manifest.publisher.clone();
        let unknown = || TrustError::UnknownSigner(publisher.clone());
        let pinned = self.pinned(manifest);
        if pinned.is_empty() {
            return Err(unknown());
        }
        if pinned.iter().any(|entry| entry.revoked) {
            return Err(TrustError::Revoked);
        }
        let live: Vec<&&TrustedEntry> = pinned
            .iter()
            .filter(|entry| !expired(entry, self.now_unix))
            .collect();
        if live.is_empty() {
            return Err(TrustError::Expired);
        }
        let signature = manifest.signature.as_deref().ok_or(TrustError::Unsigned)?;
        let message = manifest_json(manifest).map_err(|_| unknown())?;
        let signature_bytes = hex::decode(signature).map_err(|_| unknown())?;
        if signature_bytes.len() != 64 {
            return Err(unknown());
        }
        for entry in &live {
            let Ok(key) = VerifyingKey::new(entry.public_key) else {
                continue;
            };
            if RingSeal
                .verify(&key, SIGNING_DOMAIN.as_bytes(), &message, &signature_bytes)
                .is_ok()
            {
                return Ok(publisher);
            }
        }
        Err(unknown())
    }
}

pub fn signing_payload(manifest: &Manifest) -> Result<Vec<u8>, TrustError> {
    Ok(frame(SIGNING_DOMAIN.as_bytes(), &manifest_json(manifest)?))
}

pub(crate) fn manifest_json(manifest: &Manifest) -> Result<Vec<u8>, TrustError> {
    let invalid = || TrustError::UnknownSigner(manifest.publisher.clone());
    manifest.validate().map_err(|_| invalid())?;
    let mut cleared = manifest.clone();
    cleared.signature = None;
    let json = serde_json::to_string(&cleared).map_err(|_| invalid())?;
    Ok(json.into_bytes())
}

pub(crate) fn package_digest(bytes: &[u8]) -> String {
    sha256_hex(bytes)
}

fn expired(entry: &TrustedEntry, now_unix: u64) -> bool {
    entry
        .expires_at
        .is_some_and(|expires_at| now_unix >= expires_at)
}
