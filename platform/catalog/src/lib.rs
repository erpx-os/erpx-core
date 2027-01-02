mod error;
mod manifest;
mod registry;
mod store;

pub use error::{Error, TrustError};
pub use manifest::{
    ChangeDecision, ChangeRejection, Dependency, Manifest, Migration, ProductId, Surface, Version,
    VersionRelation, WorkflowRef,
};
pub use registry::{OpenGrant, Receipt, Registry, TrustPort, UninstallReceipt, compatible};
pub use store::{RegistryStore, StoreError};

#[cfg(not(target_arch = "wasm32"))]
pub use store::FileStore;

#[cfg(not(target_arch = "wasm32"))]
mod seal;
#[cfg(not(target_arch = "wasm32"))]
mod signing;
#[cfg(not(target_arch = "wasm32"))]
mod trust;
#[cfg(not(target_arch = "wasm32"))]
pub use seal::{RingSeal, SealError, SealKey, SealPort, VerifyingKey};
#[cfg(not(target_arch = "wasm32"))]
pub use signing::{package_digest, sign};
#[cfg(not(target_arch = "wasm32"))]
pub use trust::{
    Ed25519Trust, PackageTrust, SIGNING_DOMAIN, TrustSnapshot, TrustedEntry, signing_payload,
};
