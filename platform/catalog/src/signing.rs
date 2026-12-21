use crate::error::TrustError;
use crate::manifest::Manifest;
use crate::seal::{RingSeal, SealKey, SealPort};
use crate::trust::{SIGNING_DOMAIN, manifest_json, package_digest as trusted_package_digest};

pub fn package_digest(bytes: &[u8]) -> String {
    trusted_package_digest(bytes)
}

pub fn sign(pkcs8_der: &[u8], manifest: &Manifest) -> Result<String, TrustError> {
    let unknown = || TrustError::UnknownSigner(manifest.publisher.clone());
    let key = SealKey::from_pkcs8(pkcs8_der).map_err(|_| unknown())?;
    let message = manifest_json(manifest)?;
    let signature = RingSeal
        .sign(&key, SIGNING_DOMAIN.as_bytes(), &message)
        .map_err(|_| unknown())?;
    Ok(hex::encode(signature))
}
