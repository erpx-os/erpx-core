//! Branding profiles, storefront values and media references.
//!
//! These are the native owner contracts. The retained TypeScript read helpers
//! keep their accepted shapes; all mutations are parsed here and executed by
//! the Brand owner transaction.
use crate::domain::identity::ActiveBrandIdentity;
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

fn text<'a>(value: Option<&'a Value>, code: &'static str) -> Result<&'a str, BusinessError> {
    value
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| invalid(code, "Provide a valid branding value."))
}

fn optional_text(value: Option<&Value>, code: &'static str) -> Result<Option<String>, BusinessError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if !value.is_empty() => Ok(Some(value.clone())),
        Some(_) => Err(invalid(code, "Provide a valid branding value.")),
    }
}

fn optional_integer(value: Option<&Value>) -> Result<Option<i64>, BusinessError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let value = value
                .as_i64()
                .or_else(|| value.as_f64().filter(|value| value.fract() == 0.0).map(|value| value as i64))
                .filter(|value| (0..=MAX_SAFE_INTEGER).contains(value))
                .ok_or_else(|| invalid("BRAND_VERSION_INVALID", "Use a valid branding version."))?;
            Ok(Some(value))
        }
    }
}

fn optional_bool(value: Option<&Value>) -> Result<Option<bool>, BusinessError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(invalid("STOREFRONT_CHANGE_REQUIRED", "Choose a valid storefront change.")),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrandScopeKind {
    Holding,
    Branch,
}

impl BrandScopeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Holding => "holding",
            Self::Branch => "branch",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "holding" => Some(Self::Holding),
            "branch" => Some(Self::Branch),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrandVariant {
    Primary,
    Inverse,
}

impl BrandVariant {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Inverse => "inverse",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "primary" => Some(Self::Primary),
            "inverse" => Some(Self::Inverse),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DocumentMode {
    Holding,
    Branch,
    Both,
}

impl DocumentMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Holding => "holding",
            Self::Branch => "branch",
            Self::Both => "both",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "holding" => Some(Self::Holding),
            "branch" => Some(Self::Branch),
            "both" => Some(Self::Both),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProfileInput {
    pub scope_kind: BrandScopeKind,
    pub scope_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document_mode: Option<DocumentMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remove: Option<BrandVariant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_updated_at: Option<i64>,
}

impl UpdateProfileInput {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = raw
            .as_object()
            .ok_or_else(|| invalid("BRANDING_COMMAND_REQUIRED", "Choose a branding change."))?;
        let scope_kind = text(object.get("scopeKind"), "BRANDING_COMMAND_REQUIRED")
            .and_then(|value| BrandScopeKind::parse(value).ok_or_else(|| invalid("BRANDING_COMMAND_REQUIRED", "Choose a branding scope.")))?;
        let scope_id = text(object.get("scopeId"), "BRANDING_COMMAND_REQUIRED")?.to_owned();
        let document_mode = match object.get("documentMode") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_str()
                    .and_then(DocumentMode::parse)
                    .ok_or_else(|| invalid("BRAND_MODE_INVALID", "Choose a valid document branding mode."))?,
            ),
        };
        let remove = match object.get("remove") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_str()
                    .and_then(BrandVariant::parse)
                    .ok_or_else(|| invalid("BRANDING_COMMAND_REQUIRED", "Choose a branding variant."))?,
            ),
        };
        if document_mode.is_none() && remove.is_none() {
            return Err(invalid("BRANDING_COMMAND_REQUIRED", "Choose a document mode or a media removal."));
        }
        if scope_kind == BrandScopeKind::Holding && document_mode.is_some_and(|mode| mode != DocumentMode::Holding) {
            return Err(invalid("BRAND_MODE_INVALID", "Holding branding uses Holding mode."));
        }
        Ok(Self {
            scope_kind,
            scope_id,
            document_mode,
            remove,
            expected_updated_at: optional_integer(object.get("expectedUpdatedAt"))?,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStorefrontInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remove_logo: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_updated_at: Option<i64>,
}

impl UpdateStorefrontInput {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = raw
            .as_object()
            .ok_or_else(|| invalid("STOREFRONT_CHANGE_REQUIRED", "Choose a storefront change."))?;
        let short_name = optional_text(object.get("shortName"), "STOREFRONT_NAME_INVALID")?
            .map(|value| value.trim().to_owned());
        if let Some(value) = &short_name {
            let units = value.chars().count();
            if !(1..=40).contains(&units) {
                return Err(invalid("STOREFRONT_NAME_INVALID", "Use a storefront name between 1 and 40 characters."));
            }
        }
        let accent_color = optional_text(object.get("accentColor"), "STOREFRONT_COLOR_INVALID")?;
        if let Some(value) = &accent_color {
            let bytes = value.as_bytes();
            if value.chars().count() != 7 || bytes[0] != b'#' || !bytes[1..].iter().all(u8::is_ascii_hexdigit) {
                return Err(invalid("STOREFRONT_COLOR_INVALID", "Use a six-digit hex color such as #3659c9."));
            }
        }
        let remove_logo = optional_bool(object.get("removeLogo"))?;
        if short_name.is_none() && accent_color.is_none() && !remove_logo.unwrap_or(false) {
            return Err(invalid("STOREFRONT_CHANGE_REQUIRED", "Choose a name, color, or logo change."));
        }
        Ok(Self {
            short_name,
            accent_color: accent_color.map(|value| value.to_ascii_lowercase()),
            remove_logo,
            expected_updated_at: optional_integer(object.get("expectedUpdatedAt"))?,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrandMediaInput {
    pub scope_kind: BrandScopeKind,
    pub scope_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<BrandVariant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publication_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_updated_at: Option<i64>,
}

impl BrandMediaInput {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = raw
            .as_object()
            .ok_or_else(|| invalid("BRAND_MEDIA_INVALID", "Choose approved Brand media."))?;
        let scope_kind = text(object.get("scopeKind"), "BRAND_MEDIA_INVALID")
            .and_then(|value| BrandScopeKind::parse(value).ok_or_else(|| invalid("BRAND_MEDIA_INVALID", "Choose a branding scope.")))?;
        let scope_id = text(object.get("scopeId"), "BRAND_MEDIA_INVALID")?.to_owned();
        let variant = match object.get("variant") {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.as_str().and_then(BrandVariant::parse).ok_or_else(|| invalid("BRAND_MEDIA_INVALID", "Choose a branding variant."))?),
        };
        let attachment_id = optional_text(object.get("attachmentId"), "BRAND_MEDIA_INVALID")?;
        let publication_id = optional_text(object.get("publicationId"), "BRAND_MEDIA_INVALID")?;
        if attachment_id.is_none() && publication_id.is_none() {
            return Err(invalid("BRAND_MEDIA_INVALID", "Choose approved Brand media."));
        }
        if scope_kind == BrandScopeKind::Branch && variant.is_none() {
            return Err(invalid("BRAND_MEDIA_INVALID", "Choose a Branch branding variant."));
        }
        Ok(Self {
            scope_kind,
            scope_id,
            variant,
            attachment_id,
            publication_id,
            expected_updated_at: optional_integer(object.get("expectedUpdatedAt"))?,
        })
    }
}

/// Logo bounds of the retired TypeScript `validateBrandImageDimensions`:
/// both dimensions required, at least 32 by 32, at most 16 megapixels.
pub fn validate_brand_image_dimensions(
    width: Option<u64>,
    height: Option<u64>,
) -> Result<(), BusinessError> {
    let (width, height) = match (width, height) {
        (Some(width), Some(height)) if width >= 32 && height >= 32 => (width, height),
        _ => {
            return Err(invalid(
                "LOGO_DIMENSIONS",
                "Logo dimensions must be at least 32 by 32 pixels.",
            ));
        }
    };
    if width
        .checked_mul(height)
        .is_none_or(|pixels| pixels > 16_777_216)
    {
        return Err(invalid(
            "LOGO_PIXELS",
            "Logo dimensions must not exceed 16 megapixels.",
        ));
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrandingProfile {
    pub scope_kind: String,
    pub scope_id: String,
    pub company_id: Option<String>,
    pub primary_attachment_id: Option<String>,
    pub inverse_attachment_id: Option<String>,
    pub primary_publication_id: Option<String>,
    pub inverse_publication_id: Option<String>,
    pub document_mode: String,
    pub updated_at: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrandingStorefront {
    pub company_id: String,
    pub company_slug: String,
    pub company_name: String,
    pub short_name: Option<String>,
    pub accent_color: Option<String>,
    pub logo_attachment_id: Option<String>,
    pub logo_publication_id: Option<String>,
    pub updated_at: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrandingBranch {
    pub id: String,
    pub display_name: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrandingAttachment {
    pub id: String,
    pub company_id: Option<String>,
    pub owner_type: String,
    pub owner_id: String,
    pub purpose: String,
    pub revoked_at: Option<i64>,
    pub object_key: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrandingPublication {
    pub id: String,
    pub company_id: String,
    pub target_type: String,
    pub target_id: String,
    pub state: String,
    pub source_attachment_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrandingWorkspace {
    pub holding_id: String,
    pub holding_name: String,
    pub company_id: String,
    pub company_slug: String,
    pub company_name: String,
    pub holding_profile: Option<BrandingProfile>,
    pub branches: Vec<(BrandingBranch, Option<BrandingProfile>)>,
    pub storefront: BrandingStorefront,
    pub published_identity: Option<Value>,
}

/// Rendered workspace brand for the front-app shell and document headers.
/// Mirrors the retained `WorkspaceBrand` values without exposing SQL readers.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceBrand {
    pub scope_kind: String,
    pub scope_id: String,
    pub label: String,
    pub initials: String,
    pub primary_url: Option<String>,
    pub inverse_url: Option<String>,
    pub document_mode: String,
}

/// Rendered Company storefront values. The published Brand identity overlays the
/// retained storefront row without changing its stored values.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StorefrontAppBrand {
    pub company_id: String,
    pub holding_slug: String,
    pub company_slug: String,
    pub company_name: String,
    pub short_name: String,
    pub accent_color: String,
    pub logo_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identity_revision: Option<i64>,
}

/// Holding and Branch brand choice for a business document.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DocumentBrand {
    pub mode: String,
    pub company_name: String,
    pub branch_name: Option<String>,
    pub holding: WorkspaceBrand,
    pub branch: Option<WorkspaceBrand>,
}

/// Branding administration projection: the Holding profile, every active Branch
/// profile and the Company storefront in one read.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BrandingProfiles {
    pub holding: WorkspaceBrand,
    pub branches: Vec<WorkspaceBrand>,
    pub storefront: StorefrontAppBrand,
}

/// Retained executive Brand evidence row. The field names stay the accepted
/// snake_case reader shape consumed by the retained runtime evidence types.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct BrandProfileEvidence {
    pub id: String,
    pub branch_name: String,
    pub document_mode: String,
    pub updated_at: i64,
    pub primary_attachment_id: Option<String>,
    pub inverse_attachment_id: Option<String>,
}

fn invalid_presentation() -> BusinessError {
    invalid(
        "BRAND_PRESENTATION_INVALID",
        "The Brand presentation context is unavailable.",
    )
}

fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_'))
}

fn valid_workspace_base(value: &str) -> bool {
    value.chars().count() > 1
        && value.chars().count() <= 512
        && value.starts_with('/')
        && !value.ends_with('/')
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'/' | b'-' | b'_' | b'.' | b'~' | b':' | b'%' | b'!' | b'*' | b'\'' | b'(' | b')'
                )
        })
}

/// `encodeURIComponent` for path segments. Brand/attachment identifiers are
/// opaque; escaping keeps one identifier from changing the URL path.
fn encode_component(value: &str) -> String {
    use std::fmt::Write;
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            encoded.push(*byte as char);
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

fn present_id(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.is_empty())
}

/// The two retained media URL shapes. The caller supplies the current workspace
/// API base; the owner supplies the public Holding publication base.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrandMediaUrls {
    attachment_base: String,
    publication_base: String,
}

impl BrandMediaUrls {
    fn new(workspace_api_base: &str, holding_slug: &str) -> Self {
        Self {
            attachment_base: format!("{workspace_api_base}/attachments"),
            publication_base: format!(
                "/api/public/holdings/{}/media-publications",
                encode_component(holding_slug)
            ),
        }
    }

    pub fn attachment(&self, id: Option<&str>) -> Option<String> {
        present_id(id).map(|id| format!("{}/{}/content", self.attachment_base, encode_component(id)))
    }

    pub fn publication(&self, id: Option<&str>) -> Option<String> {
        present_id(id).map(|id| format!("{}/{}/content", self.publication_base, encode_component(id)))
    }
}

/// Presentation facts the Brand owner cannot derive: the selected Holding name
/// and public slug plus the current workspace API base and the Files owner's
/// legacy-attachment readability. Every value is validated once; a malformed
/// context fails closed instead of rendering a partial URL.
#[derive(Clone, Debug)]
pub struct BrandPresentationContext {
    holding_name: String,
    holding_slug: String,
    media: BrandMediaUrls,
    legacy_media_readable: bool,
}

impl BrandPresentationContext {
    pub fn new(
        holding_name: &str,
        holding_slug: &str,
        workspace_api_base: &str,
        legacy_media_readable: bool,
    ) -> Result<Self, BusinessError> {
        let holding_name = holding_name.trim();
        let holding_slug = holding_slug.trim();
        let workspace_api_base = workspace_api_base.trim_end_matches('/');
        if holding_name.is_empty()
            || holding_name.chars().count() > 200
            || !valid_slug(holding_slug)
            || !valid_workspace_base(workspace_api_base)
        {
            return Err(invalid_presentation());
        }
        Ok(Self {
            holding_name: holding_name.to_owned(),
            holding_slug: holding_slug.to_owned(),
            media: BrandMediaUrls::new(workspace_api_base, holding_slug),
            legacy_media_readable,
        })
    }

    pub fn holding_name(&self) -> &str {
        &self.holding_name
    }

    pub fn holding_slug(&self) -> &str {
        &self.holding_slug
    }

    pub fn media(&self) -> &BrandMediaUrls {
        &self.media
    }

    pub fn legacy_media_readable(&self) -> bool {
        self.legacy_media_readable
    }
}

/// The retained initials rule: first and last word initial, uppercase, three
/// characters, or an em dash when the label has no word.
fn brand_initials(label: &str) -> String {
    let words: Vec<&str> = label.split_whitespace().collect();
    let selected: Vec<&str> = if words.len() > 1 {
        vec![words[0], words[words.len() - 1]]
    } else {
        words
    };
    let initials: String = selected
        .into_iter()
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_uppercase)
        .take(3)
        .collect();
    if initials.is_empty() {
        "—".into()
    } else {
        initials
    }
}

/// Approved public media wins; the legacy attachment URL is only rendered while
/// the caller reports legacy reads still available.
pub fn brand_presentation(
    kind: BrandScopeKind,
    scope_id: &str,
    label: &str,
    profile: Option<&BrandingProfile>,
    urls: &BrandMediaUrls,
    legacy_media_readable: bool,
) -> WorkspaceBrand {
    let publication = |column: Option<&str>| urls.publication(column);
    let attachment = |column: Option<&str>| {
        if legacy_media_readable {
            None
        } else {
            urls.attachment(column)
        }
    };
    let primary_publication = profile.and_then(|row| row.primary_publication_id.as_deref());
    let inverse_publication = profile.and_then(|row| row.inverse_publication_id.as_deref());
    WorkspaceBrand {
        scope_kind: kind.as_str().into(),
        scope_id: scope_id.into(),
        label: label.into(),
        initials: brand_initials(label),
        primary_url: publication(primary_publication).or_else(|| {
            attachment(profile.and_then(|row| row.primary_attachment_id.as_deref()))
        }),
        inverse_url: publication(inverse_publication).or_else(|| {
            attachment(profile.and_then(|row| row.inverse_attachment_id.as_deref()))
        }),
        document_mode: match kind {
            BrandScopeKind::Holding => "holding".into(),
            BrandScopeKind::Branch => profile
                .map(|row| row.document_mode.clone())
                .unwrap_or_else(|| "branch".into()),
        },
    }
}

/// The retained storefront overlay: the active published identity replaces the
/// short name, accent and logo; the stored storefront row remains the fallback.
pub fn storefront_presentation(
    company_id: &str,
    context: &BrandPresentationContext,
    storefront: &BrandingStorefront,
    published: Option<&ActiveBrandIdentity>,
    urls: &BrandMediaUrls,
) -> StorefrontAppBrand {
    let publication = published
        .map(|active| active.identity.visual.logo_publication_id.as_deref())
        .unwrap_or(storefront.logo_publication_id.as_deref());
    let logo_url = urls.publication(publication).or_else(|| {
        if published.is_some() || context.legacy_media_readable() {
            None
        } else {
            urls.attachment(storefront.logo_attachment_id.as_deref())
        }
    });
    let short_name = match published {
        Some(active) => active.identity.identity.short_name.clone(),
        None => storefront
            .short_name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| storefront.company_name.trim().chars().take(40).collect()),
    };
    let accent_color = published
        .map(|active| active.identity.visual.accent_color.clone())
        .or_else(|| storefront.accent_color.clone())
        .unwrap_or_else(|| "#3659c9".into());
    StorefrontAppBrand {
        company_id: company_id.into(),
        holding_slug: context.holding_slug().into(),
        company_slug: storefront.company_slug.clone(),
        company_name: storefront.company_name.clone(),
        short_name,
        accent_color,
        logo_url,
        identity_revision: published.map(|active| active.revision),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::identity::{BrandIdentity, IdentitySection, VisualSection};

    fn context() -> BrandPresentationContext {
        BrandPresentationContext::new("Acme Holding", "acme", "/api/v1/holdings/acme", false)
            .unwrap()
    }

    fn profile(mode: &str) -> BrandingProfile {
        BrandingProfile {
            scope_kind: "branch".into(),
            scope_id: "br-1".into(),
            company_id: Some("company".into()),
            primary_attachment_id: Some("att-1".into()),
            inverse_attachment_id: Some("att-2".into()),
            primary_publication_id: Some("pub-1".into()),
            inverse_publication_id: None,
            document_mode: mode.into(),
            updated_at: 7,
        }
    }

    fn storefront() -> BrandingStorefront {
        BrandingStorefront {
            company_id: "company".into(),
            company_slug: "acme".into(),
            company_name: "Acme Company With A Rather Long Name".into(),
            short_name: None,
            accent_color: None,
            logo_attachment_id: Some("att-logo".into()),
            logo_publication_id: None,
            updated_at: 3,
        }
    }

    fn active() -> ActiveBrandIdentity {
        ActiveBrandIdentity {
            id: "ver-1".into(),
            company_id: "company".into(),
            revision: 5,
            identity_json: "{}".into(),
            draft_id: "draft-1".into(),
            draft_version: 2,
            created_by: "owner".into(),
            published_by: "owner".into(),
            published_at: 9,
            active_version: 1,
            identity: BrandIdentity {
                identity: IdentitySection {
                    short_name: "Published".into(),
                    tagline: String::new(),
                },
                visual: VisualSection {
                    accent_color: "#445566".into(),
                    logo_publication_id: None,
                },
            },
        }
    }

    #[test]
    fn context_validates_every_fact_fail_closed() {
        assert!(BrandPresentationContext::new("Acme", "acme", "/api/v1/holdings/acme", true).is_ok());
        for (name, slug, base) in [
            ("", "acme", "/api/v1/holdings/acme"),
            ("   ", "acme", "/api/v1/holdings/acme"),
            ("Acme", "ACME", "/api/v1/holdings/acme"),
            ("Acme", "bad/slug", "/api/v1/holdings/acme"),
            ("Acme", "", "/api/v1/holdings/acme"),
            ("Acme", "acme", "api/v1/holdings/acme"),
            ("Acme", "acme", ""),
            ("Acme", "acme", "/api/v1/bad base"),
        ] {
            let error = BrandPresentationContext::new(name, slug, base, true).unwrap_err();
            assert_eq!(error.code, "BRAND_PRESENTATION_INVALID", "{name}/{slug}/{base}");
        }
        let long = "x".repeat(201);
        assert!(BrandPresentationContext::new(&long, "acme", "/api", true).is_err());
    }

    #[test]
    fn presentation_publication_wins_and_modes_follow_scope() {
        let urls = BrandMediaUrls::new("/api/v1/holdings/acme", "acme");
        let holding = brand_presentation(
            BrandScopeKind::Holding,
            "h001",
            "Acme Holding",
            Some(&profile("branch")),
            &urls,
            false,
        );
        assert_eq!(holding.document_mode, "holding");
        assert_eq!(holding.initials, "AH");
        assert_eq!(
            holding.primary_url.as_deref(),
            Some("/api/public/holdings/acme/media-publications/pub-1/content")
        );
        assert_eq!(
            holding.inverse_url.as_deref(),
            Some("/api/v1/holdings/acme/attachments/att-2/content")
        );
        let branch = brand_presentation(
            BrandScopeKind::Branch,
            "br-1",
            "North",
            None,
            &urls,
            false,
        );
        assert_eq!(branch.document_mode, "branch");
        assert_eq!(branch.primary_url, None);
        assert_eq!(branch.initials, "N");
        let bare = brand_presentation(BrandScopeKind::Holding, "h001", "  ", None, &urls, false);
        assert_eq!(bare.initials, "—");
    }

    #[test]
    fn presentation_legacy_attachment_only_when_legacy_unreadable() {
        let urls = BrandMediaUrls::new("/api/v1/holdings/acme", "acme");
        let mut bare = profile("branch");
        bare.primary_publication_id = None;
        let legacy_off = brand_presentation(
            BrandScopeKind::Branch,
            "br-1",
            "North",
            Some(&bare),
            &urls,
            false,
        );
        assert_eq!(
            legacy_off.primary_url.as_deref(),
            Some("/api/v1/holdings/acme/attachments/att-1/content")
        );
        let legacy_on = brand_presentation(
            BrandScopeKind::Branch,
            "br-1",
            "North",
            Some(&bare),
            &urls,
            true,
        );
        assert_eq!(legacy_on.primary_url, None);
    }

    #[test]
    fn media_urls_escape_identifiers() {
        let urls = BrandMediaUrls::new("/api/v1/holdings/acme", "acme");
        assert_eq!(
            urls.attachment(Some("a/b c")).as_deref(),
            Some("/api/v1/holdings/acme/attachments/a%2Fb%20c/content")
        );
        assert_eq!(urls.attachment(Some("")), None);
        assert_eq!(urls.attachment(None), None);
        assert_eq!(
            urls.publication(Some("pub 1")).as_deref(),
            Some("/api/public/holdings/acme/media-publications/pub%201/content")
        );
    }

    #[test]
    fn storefront_fallback_derives_name_and_default_accent() {
        let brand = storefront_presentation("company", &context(), &storefront(), None, context().media());
        assert_eq!(brand.short_name, "Acme Company With A Rather Long Name");
        assert_eq!(brand.accent_color, "#3659c9");
        assert_eq!(brand.identity_revision, None);
        assert_eq!(
            brand.logo_url.as_deref(),
            Some("/api/v1/holdings/acme/attachments/att-logo/content")
        );
    }

    #[test]
    fn storefront_published_overlay_suppresses_legacy_logo() {
        let brand = storefront_presentation(
            "company",
            &context(),
            &storefront(),
            Some(&active()),
            context().media(),
        );
        assert_eq!(brand.short_name, "Published");
        assert_eq!(brand.accent_color, "#445566");
        assert_eq!(brand.logo_url, None);
        assert_eq!(brand.identity_revision, Some(5));
    }

    #[test]
    fn enums_parse_round_trip_and_reject_unknown() {
        assert_eq!(BrandScopeKind::parse("holding"), Some(BrandScopeKind::Holding));
        assert_eq!(BrandScopeKind::parse("Branch"), None);
        assert_eq!(BrandVariant::parse("inverse"), Some(BrandVariant::Inverse));
        assert_eq!(BrandVariant::parse("logo"), None);
        assert_eq!(DocumentMode::parse("both"), Some(DocumentMode::Both));
        assert_eq!(DocumentMode::Both.as_str(), "both");
        assert_eq!(DocumentMode::parse(""), None);
    }

    #[test]
    fn storefront_accent_bound_counts_unicode_scalars() {
        let with_accent = |accent: &str| {
            UpdateStorefrontInput::parse(&serde_json::json!({"accentColor": accent}))
        };
        assert!(with_accent("#3659c9").is_ok());
        assert_eq!(
            with_accent("#3659ก").unwrap_err().code,
            "STOREFRONT_COLOR_INVALID"
        );
        assert_eq!(
            with_accent("#😀😀😀😀😀😀").unwrap_err().code,
            "STOREFRONT_COLOR_INVALID"
        );
        assert!(with_accent("#3659c90").is_err());
        let long_name = UpdateStorefrontInput::parse(&serde_json::json!({
            "shortName": "😀".repeat(40)
        }));
        assert!(long_name.is_ok());
    }

    #[test]
    fn image_dimensions_bounds() {
        assert!(validate_brand_image_dimensions(Some(32), Some(32)).is_ok());
        assert!(validate_brand_image_dimensions(Some(4096), Some(4096)).is_ok());
        assert_eq!(
            validate_brand_image_dimensions(Some(31), Some(32)).unwrap_err().code,
            "LOGO_DIMENSIONS"
        );
        assert_eq!(
            validate_brand_image_dimensions(None, Some(32)).unwrap_err().code,
            "LOGO_DIMENSIONS"
        );
        assert_eq!(
            validate_brand_image_dimensions(Some(5000), Some(5000)).unwrap_err().code,
            "LOGO_PIXELS"
        );
    }
}
