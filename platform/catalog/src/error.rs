use std::fmt;

use crate::manifest::{ChangeRejection, ProductId, Version};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TrustError {
    Unsigned,
    UnknownSigner(String),
    Expired,
    Revoked,
    DigestMismatch,
}

impl fmt::Display for TrustError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsigned => write!(formatter, "package has no signature"),
            Self::UnknownSigner(signer) => write!(formatter, "unknown signer: {signer}"),
            Self::Expired => write!(formatter, "signature expired"),
            Self::Revoked => write!(formatter, "signature revoked"),
            Self::DigestMismatch => {
                write!(formatter, "package digest does not match the signed digest")
            }
        }
    }
}

impl std::error::Error for TrustError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidManifest(String),
    UnsupportedSchema(u32),
    UnsupportedApiMajor {
        field: &'static str,
        major: u32,
    },
    UnknownPermission(String),
    UnsafeRoute(String),
    MissingDependency {
        module: String,
        required: Version,
        found: Option<Version>,
    },
    DuplicateInstall {
        product: ProductId,
        version: Version,
    },
    IdentityConflict {
        product: ProductId,
        version: Version,
    },
    CommandConflict(String),
    NotFound(ProductId),
    NotEnabled(ProductId),
    NothingToRollBack(ProductId),
    AccessDenied {
        product: ProductId,
        reason: &'static str,
    },
    Trust(TrustError),
    ChangeDenied(ChangeRejection),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidManifest(message) => write!(formatter, "invalid manifest: {message}"),
            Self::UnsupportedSchema(schema) => {
                write!(formatter, "unsupported manifest schema: {schema}")
            }
            Self::UnsupportedApiMajor { field, major } => {
                write!(formatter, "unsupported API major in {field}: {major}")
            }
            Self::UnknownPermission(name) => write!(formatter, "unknown permission: {name}"),
            Self::UnsafeRoute(route) => write!(formatter, "unsafe route: {route}"),
            Self::MissingDependency {
                module,
                required,
                found,
            } => match found {
                Some(found) => write!(
                    formatter,
                    "dependency {module} requires {required}, installed {found}"
                ),
                None => write!(
                    formatter,
                    "dependency {module} requires {required}, not installed"
                ),
            },
            Self::DuplicateInstall { product, version } => {
                write!(
                    formatter,
                    "product {product} version {version} is already installed"
                )
            }
            Self::IdentityConflict { product, version } => {
                write!(
                    formatter,
                    "product {product} version {version} conflicts with the registered release"
                )
            }
            Self::CommandConflict(command_id) => {
                write!(
                    formatter,
                    "command id {command_id} was already used for a different install"
                )
            }
            Self::NotFound(product) => write!(formatter, "unknown product: {product}"),
            Self::NotEnabled(product) => write!(formatter, "product is not enabled: {product}"),
            Self::NothingToRollBack(product) => {
                write!(formatter, "no previous version to roll back to: {product}")
            }
            Self::AccessDenied { product, reason } => {
                write!(formatter, "access denied for {product}: {reason}")
            }
            Self::Trust(error) => write!(formatter, "trust check failed: {error}"),
            Self::ChangeDenied(rejection) => {
                write!(formatter, "manifest change denied: {rejection}")
            }
        }
    }
}

impl std::error::Error for Error {}
