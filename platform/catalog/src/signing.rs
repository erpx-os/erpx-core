use ring::signature::Ed25519KeyPair;

use crate::error::TrustError;
use crate::manifest::Manifest;
use crate::trust::package_digest as trusted_package_digest;
use crate::trust::signing_payload;

pub fn package_digest(bytes: &[u8]) -> String {
    trusted_package_digest(bytes)
}

pub fn sign(pkcs8_der: &[u8], manifest: &Manifest) -> Result<String, TrustError> {
    let key_pair = Ed25519KeyPair::from_pkcs8(pkcs8_der)
        .map_err(|_| TrustError::UnknownSigner(manifest.publisher.clone()))?;
    let payload = signing_payload(manifest)?;
    Ok(hex::encode(key_pair.sign(&payload)))
}
