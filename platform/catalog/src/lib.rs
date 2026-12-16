mod error;
mod manifest;
mod registry;

pub use error::{Error, TrustError};
pub use manifest::{Dependency, Manifest, Migration, ProductId, Surface, Version};
pub use registry::{OpenGrant, Receipt, Registry, TrustPort, UninstallReceipt, compatible};

#[cfg(not(target_arch = "wasm32"))]
mod trust;
#[cfg(not(target_arch = "wasm32"))]
pub use trust::{Ed25519Trust, PackageTrust, SIGNING_DOMAIN, TrustedEntry, signing_payload};
