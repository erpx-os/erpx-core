//! Pure POS product-image facts mirrored from the TS upload/serve path:
//! `pos-images.ts` (save/upload/serve), `upload-validation.ts` signatures and
//! the bounded-body reader in files `application/attachments/upload.ts`.
//! Byte storage, scanning, preview generation and image metadata stay behind
//! the `PosImageStorePort` in `application::images`; this module only decides
//! header shapes, formats and digests.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sha2::{Digest, Sha256};

pub const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
/// JS safe-integer bound used by the TS checks.
pub const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

pub fn image_input() -> BusinessError {
    BusinessError::invalid(
        "POS_IMAGE_INPUT",
        "Use a command key and current catalog version",
    )
}

pub fn image_format(message: &'static str) -> BusinessError {
    BusinessError::invalid("POS_IMAGE_FORMAT", message)
}

pub fn upload_size(message: &'static str) -> BusinessError {
    BusinessError::invalid("UPLOAD_SIZE", message)
}

pub fn image_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "POS_IMAGE_MISSING",
        "Image bytes are unavailable",
    )
}

pub fn checksum_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "POS_IMAGE_CHECKSUM_MISMATCH",
        "Product image integrity check failed",
    )
}

pub fn version_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "POS_VERSION_CONFLICT",
        "Product data changed",
    )
}

/// Fail-closed error for every unbound store port operation.
pub fn store_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_IMAGE_STORE_UNAVAILABLE",
        "Native product image storage is unavailable.",
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PosImageMime {
    Png,
    Jpeg,
    Webp,
}

impl PosImageMime {
    /// TS `['image/png','image/jpeg','image/webp'].includes(mime)` on the raw
    /// header value (pos-images.ts:135); parameters are not stripped.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "image/png" => Some(Self::Png),
            "image/jpeg" => Some(Self::Jpeg),
            "image/webp" => Some(Self::Webp),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
        }
    }
    /// TS reservation filename suffix (pos-images.ts:159).
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Webp => "webp",
            Self::Jpeg => "jpg",
        }
    }
}

/// TS `matchesUploadSignature` for the three accepted types
/// (files domain/upload-validation.ts:5-9).
pub fn matches_signature(mime: PosImageMime, bytes: &[u8]) -> bool {
    match mime {
        PosImageMime::Png => bytes.starts_with(&[0x89, 0x50, 0x4e, 0x47]),
        PosImageMime::Jpeg => bytes.starts_with(&[0xff, 0xd8]),
        PosImageMime::Webp => {
            bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP"
        }
    }
}

/// TS key schema `/^[a-zA-Z0-9:_.-]{8,180}$/` (pos-images.ts:133, pos-core.ts:986).
pub fn valid_command_key(key: &str) -> bool {
    (8..=180).contains(&key.chars().count())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// TS `pos-image-${hash(`${companyId}:${productId}:${digest}`)}`
/// (pos-images.ts:143).
pub fn image_id_for(company_id: &str, product_id: &str, digest: &str) -> String {
    format!(
        "pos-image-{}",
        sha256_hex(format!("{company_id}:{product_id}:{digest}").as_bytes())
    )
}

/// JS `Number(header)` narrowed to a safe integer: trims whitespace, accepts
/// decimal integer text, rejects NaN and non-integers. `None` input is JS
/// `Number(null) === 0`; callers treat 0 like any other out-of-range value.
pub fn js_number_header(value: Option<&str>) -> Option<i64> {
    let raw = value?.trim();
    if raw.is_empty() {
        return Some(0);
    }
    if let Ok(parsed) = raw.parse::<i64>() {
        return Some(parsed);
    }
    let parsed: f64 = raw.parse().ok()?;
    if parsed.is_finite() && parsed.fract() == 0.0 && parsed.abs() <= MAX_SAFE_INTEGER as f64 {
        Some(parsed as i64)
    } else {
        None
    }
}

/// Header facts for `uploadPosProductImage` (pos-images.ts:171-176), with the
/// TS `?? ''` defaults. `catalog_version` is `None` for NaN/non-integer text,
/// which the save path rejects as `POS_IMAGE_INPUT`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UploadFacts {
    pub product_id: String,
    pub content_type: String,
    pub key: String,
    pub catalog_version: Option<i64>,
}

impl UploadFacts {
    pub fn from_headers(
        product_id: Option<&str>,
        content_type: Option<&str>,
        key: Option<&str>,
        catalog_version: Option<&str>,
    ) -> Self {
        Self {
            product_id: product_id.unwrap_or_default().to_owned(),
            content_type: content_type.unwrap_or_default().to_owned(),
            key: key.unwrap_or_default().to_owned(),
            catalog_version: js_number_header(catalog_version),
        }
    }
}

/// TS GET `original` flag: first `original` query value equals `"1"`
/// (route.ts:32). Other parameters are ignored.
pub fn original_from_query(query: Option<&str>) -> bool {
    let Some(query) = query else { return false };
    query.split('&').any(|pair| {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        name == "original" && value == "1"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_sha256_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let id = image_id_for("company-1", "product-1", &sha256_hex(b"abc"));
        assert!(id.starts_with("pos-image-") && id.chars().count() == 10 + 64);
        assert_eq!(
            id,
            image_id_for("company-1", "product-1", &sha256_hex(b"abc"))
        );
        assert_ne!(
            id,
            image_id_for("company-2", "product-1", &sha256_hex(b"abc"))
        );
    }

    #[test]
    fn signature_matrix() {
        assert!(matches_signature(
            PosImageMime::Png,
            &[0x89, 0x50, 0x4e, 0x47, 0x0d]
        ));
        assert!(!matches_signature(PosImageMime::Png, &[0x89, 0x50, 0x4e]));
        assert!(matches_signature(PosImageMime::Jpeg, &[0xff, 0xd8, 0xff]));
        assert!(!matches_signature(PosImageMime::Jpeg, &[0xff]));
        let mut webp = b"RIFFxxxxWEBP".to_vec();
        assert!(matches_signature(PosImageMime::Webp, &webp));
        webp[8] = b'X';
        assert!(!matches_signature(PosImageMime::Webp, &webp));
        assert!(!matches_signature(PosImageMime::Webp, b"RIFF"));
        assert_eq!(PosImageMime::parse("image/png"), Some(PosImageMime::Png));
        assert_eq!(PosImageMime::parse("image/png; charset=binary"), None);
        assert_eq!(PosImageMime::parse(""), None);
        assert_eq!(PosImageMime::Jpeg.extension(), "jpg");
    }

    #[test]
    fn command_key_shape() {
        assert!(valid_command_key("12345678"));
        assert!(valid_command_key(&"a".repeat(180)));
        assert!(!valid_command_key("short12"));
        assert!(!valid_command_key(&"a".repeat(181)));
        assert!(!valid_command_key("bad key!"));
        assert!(!valid_command_key(""));
    }

    #[test]
    fn js_number_header_semantics() {
        assert_eq!(js_number_header(None), None);
        assert_eq!(js_number_header(Some("")), Some(0));
        assert_eq!(js_number_header(Some(" 42 ")), Some(42));
        assert_eq!(js_number_header(Some("-3")), Some(-3));
        assert_eq!(js_number_header(Some("1.5")), None);
        assert_eq!(js_number_header(Some("abc")), None);
        assert_eq!(js_number_header(Some("3.0")), Some(3));
    }

    #[test]
    fn upload_facts_defaults_and_original_query() {
        let facts = UploadFacts::from_headers(None, None, None, None);
        assert_eq!(facts.product_id, "");
        assert_eq!(facts.content_type, "");
        assert_eq!(facts.key, "");
        assert_eq!(facts.catalog_version, None);
        let facts = UploadFacts::from_headers(Some("p1"), Some("image/png"), Some("k"), Some("7"));
        assert_eq!(facts.catalog_version, Some(7));
        assert!(original_from_query(Some("original=1")));
        assert!(original_from_query(Some("x=1&original=1")));
        assert!(!original_from_query(Some("original=0")));
        assert!(!original_from_query(Some("original=true")));
        assert!(!original_from_query(None));
    }
}
