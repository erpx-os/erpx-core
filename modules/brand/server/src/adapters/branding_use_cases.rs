//! Branding owner use cases. Ports own current authority, replay, snapshots and
//! the transaction; this layer never opens a transaction or reads HTTP.
use crate::adapters::identity_use_cases::BrandActor;
use crate::domain::branding::{
    BrandMediaInput, BrandPresentationContext, BrandProfileEvidence, BrandScopeKind, BrandVariant,
    BrandingAttachment, BrandingBranch, BrandingProfile, BrandingProfiles, BrandingPublication,
    BrandingStorefront, BrandingWorkspace, DocumentBrand, DocumentMode, StorefrontAppBrand,
    UpdateProfileInput, UpdateStorefrontInput, WorkspaceBrand, brand_presentation,
    storefront_presentation,
};
use crate::domain::identity::ActiveBrandIdentity;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::commands::{CommandField, CommandJson};
use serde::Serialize;
use serde_json::{Value, json};
use std::future::Future;

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn input_json<T: Serialize>(input: &T) -> Result<CommandJson, BusinessError> {
    CommandJson::from_serializable(input)
}

#[derive(Clone, Debug)]
pub struct BrandingMutationCommon {
    pub key: String,
    pub operation: &'static str,
    pub record_id: String,
    pub version: i64,
    pub input: CommandJson,
    pub now: i64,
}

#[derive(Clone, Debug)]
pub struct ProfileMutation {
    pub input: UpdateProfileInput,
    pub current: Option<BrandingProfile>,
    pub previous_attachment_id: Option<String>,
    pub previous_publication_id: Option<String>,
    pub result: Value,
}

#[derive(Clone, Debug)]
pub struct StorefrontMutation {
    pub input: UpdateStorefrontInput,
    pub current: BrandingStorefront,
    pub previous_attachment_id: Option<String>,
    pub previous_publication_id: Option<String>,
    pub result: Value,
}

#[derive(Clone, Debug)]
pub struct MediaMutation {
    pub input: BrandMediaInput,
    pub current_profile: Option<BrandingProfile>,
    pub current_storefront: Option<BrandingStorefront>,
    pub previous_attachment_id: Option<String>,
    pub previous_publication_id: Option<String>,
    pub result: Value,
}

#[derive(Clone, Debug)]
pub enum BrandingMutationAction {
    Profile(Box<ProfileMutation>),
    Storefront(Box<StorefrontMutation>),
    Media(Box<MediaMutation>),
}

#[derive(Clone, Debug)]
pub struct BrandingMutation {
    pub common: BrandingMutationCommon,
    pub action: BrandingMutationAction,
}

pub trait BrandingPorts {
    type Error: From<BusinessError> + Send;

    fn actor(&self) -> &BrandActor;
    fn now(&self) -> i64;
    fn assert_media_writable(&self) -> Result<(), BusinessError>;
    fn authorize(
        &mut self,
        write: bool,
        owner: bool,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn replay(
        &mut self,
        key: &str,
        operation: &str,
        record_id: &str,
        input: &CommandJson,
    ) -> impl Future<Output = Result<Option<Value>, Self::Error>> + Send;
    fn profile(
        &mut self,
        scope_kind: BrandScopeKind,
        scope_id: &str,
    ) -> impl Future<Output = Result<Option<BrandingProfile>, Self::Error>> + Send;
    fn branch(
        &mut self,
        id: &str,
    ) -> impl Future<Output = Result<Option<BrandingBranch>, Self::Error>> + Send;
    fn branches(&mut self)
    -> impl Future<Output = Result<Vec<BrandingBranch>, Self::Error>> + Send;
    fn storefront(
        &mut self,
    ) -> impl Future<Output = Result<Option<BrandingStorefront>, Self::Error>> + Send;
    fn published(&mut self) -> impl Future<Output = Result<Option<Value>, Self::Error>> + Send;
    fn holding_name(
        &mut self,
    ) -> impl Future<Output = Result<Option<String>, Self::Error>> + Send;
    fn attachment(
        &mut self,
        id: &str,
    ) -> impl Future<Output = Result<Option<BrandingAttachment>, Self::Error>> + Send;
    fn publication(
        &mut self,
        id: &str,
    ) -> impl Future<Output = Result<Option<BrandingPublication>, Self::Error>> + Send;
    fn commit(
        &mut self,
        mutation: &BrandingMutation,
        result: &Value,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

fn now_or_expected(current: Option<i64>, expected: Option<i64>, now: i64) -> i64 {
    expected
        .map(|value| value.saturating_add(1))
        .or_else(|| current.map(|value| value.saturating_add(1)))
        .unwrap_or(now)
        .min(9_007_199_254_740_991)
}

fn scope_label(scope: BrandScopeKind, id: &str) -> String {
    match scope {
        BrandScopeKind::Holding => format!("holding:{id}"),
        BrandScopeKind::Branch => format!("branch:{id}"),
    }
}

fn expected_owner(scope: BrandScopeKind) -> &'static str {
    match scope {
        BrandScopeKind::Holding => "holding_brand",
        BrandScopeKind::Branch => "branch_brand",
    }
}

fn own_branch_profile(
    profile: Option<BrandingProfile>,
    company_id: &str,
) -> Option<BrandingProfile> {
    profile.filter(|row| row.company_id.as_deref() == Some(company_id))
}

fn validate_attachment(
    scope: BrandScopeKind,
    scope_id: &str,
    company_id: &str,
    actor_holding_id: &str,
    variant: Option<BrandVariant>,
    attachment: Option<&BrandingAttachment>,
) -> Result<(), BusinessError> {
    let Some(attachment) = attachment else {
        return Err(conflict(
            "BRAND_MEDIA_NOT_FOUND",
            "Choose an existing approved Brand media source.",
        ));
    };
    let owner_id = match scope {
        BrandScopeKind::Holding => actor_holding_id,
        BrandScopeKind::Branch => scope_id,
    };
    let purpose = variant.map(BrandVariant::as_str).unwrap_or("logo");
    if attachment.owner_type != expected_owner(scope)
        || attachment.owner_id != owner_id
        || attachment.purpose != purpose
        || attachment.revoked_at.is_some()
        || attachment
            .company_id
            .as_deref()
            .is_some_and(|value| value != company_id)
    {
        return Err(conflict(
            "BRAND_MEDIA_NOT_AVAILABLE",
            "The selected media is not available for this Brand owner.",
        ));
    }
    Ok(())
}

fn validate_publication(
    publication: Option<&BrandingPublication>,
    attachment_id: Option<&str>,
    expected_target_type: &str,
    target_id: &str,
    company_id: &str,
) -> Result<(), BusinessError> {
    let Some(publication) = publication else {
        return Err(conflict(
            "BRAND_MEDIA_NOT_APPROVED",
            "Choose an independently approved Brand media publication.",
        ));
    };
    if publication.state != "approved"
        || publication.company_id != company_id
        || publication.target_type != expected_target_type
        || publication.target_id != target_id
        || attachment_id.is_some_and(|id| publication.source_attachment_id.as_deref() != Some(id))
    {
        return Err(conflict(
            "BRAND_MEDIA_NOT_APPROVED",
            "Choose an independently approved Brand media publication.",
        ));
    }
    Ok(())
}

/// Update a Holding or Branch branding profile or remove one of its media
/// references. The command key and request hash are retained by the adapter.
pub async fn update_brand_profile<P: BrandingPorts>(
    ports: &mut P,
    raw: &Value,
    key: &str,
) -> Result<Value, P::Error> {
    let input = UpdateProfileInput::parse(raw)?;
    let actor = ports.actor().clone();
    if input.remove.is_some() {
        ports.assert_media_writable()?;
    }
    if input.scope_kind == BrandScopeKind::Holding && input.scope_id != actor.holding_id {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "BRAND_MANAGEMENT_FORBIDDEN",
            "A Holding owner or authorized organization administrator is required.",
        )
        .into());
    }
    ports
        .authorize(true, input.scope_kind == BrandScopeKind::Holding)
        .await?;
    if input.scope_kind == BrandScopeKind::Branch && ports.branch(&input.scope_id).await?.is_none()
    {
        return Err(conflict("BRANCH_NOT_FOUND", "The document Branch is unavailable.").into());
    }
    let operation = "organization.brand.update";
    let record_id = scope_label(input.scope_kind, &input.scope_id);
    let command_input = input_json(&input)?;
    if let Some(prior) = ports
        .replay(key, operation, &record_id, &command_input)
        .await?
    {
        return Ok(prior);
    }
    let current = ports.profile(input.scope_kind, &input.scope_id).await?;
    let current = if input.scope_kind == BrandScopeKind::Branch {
        own_branch_profile(current, actor.company_id())
    } else {
        current
    };
    let previous_attachment_id = match input.remove {
        Some(BrandVariant::Primary) => current
            .as_ref()
            .and_then(|row| row.primary_attachment_id.clone()),
        Some(BrandVariant::Inverse) => current
            .as_ref()
            .and_then(|row| row.inverse_attachment_id.clone()),
        None => None,
    };
    let previous_publication_id = match input.remove {
        Some(BrandVariant::Primary) => current
            .as_ref()
            .and_then(|row| row.primary_publication_id.clone()),
        Some(BrandVariant::Inverse) => current
            .as_ref()
            .and_then(|row| row.inverse_publication_id.clone()),
        None => None,
    };
    let document_mode = match input.scope_kind {
        BrandScopeKind::Holding => DocumentMode::Holding,
        BrandScopeKind::Branch => input
            .document_mode
            .or_else(|| {
                current
                    .as_ref()
                    .and_then(|row| DocumentMode::parse(&row.document_mode))
            })
            .unwrap_or(DocumentMode::Branch),
    };
    let result = json!({
        "scopeKind": input.scope_kind.as_str(),
        "scopeId": input.scope_id.clone(),
        "documentMode": document_mode.as_str(),
        "removedVariant": input.remove.map(BrandVariant::as_str),
    });
    let now = ports.now();
    let version = now_or_expected(
        current.as_ref().map(|row| row.updated_at),
        input.expected_updated_at,
        now,
    );
    ports
        .commit(
            &BrandingMutation {
                common: BrandingMutationCommon {
                    key: key.to_owned(),
                    operation,
                    record_id,
                    version,
                    input: command_input,
                    now,
                },
                action: BrandingMutationAction::Profile(Box::new(ProfileMutation {
                    input,
                    current,
                    previous_attachment_id,
                    previous_publication_id,
                    result: result.clone(),
                })),
            },
            &result,
        )
        .await?;
    Ok(result)
}

/// Update the storefront name, accent or logo. Published identity is owned by
/// the native identity command and remains authoritative while active.
pub async fn update_storefront<P: BrandingPorts>(
    ports: &mut P,
    raw: &Value,
    key: &str,
) -> Result<Value, P::Error> {
    let input = UpdateStorefrontInput::parse(raw)?;
    if input.remove_logo.unwrap_or(false) {
        ports.assert_media_writable()?;
    }
    ports.authorize(true, false).await?;
    if ports.published().await?.is_some() {
        return Err(conflict(
            "BRAND_PUBLISHED_IDENTITY_CONTROLLED",
            "Save and independently publish a Brand identity draft to change the current storefront identity.",
        )
        .into());
    }
    let current = ports
        .storefront()
        .await?
        .ok_or_else(|| conflict("COMPANY_REQUIRED", "The Company storefront is unavailable."))?;
    let operation = "organization.storefront-brand.update";
    let record_id = current.company_id.clone();
    let command_input = input_json(&input)?;
    if let Some(prior) = ports
        .replay(key, operation, &record_id, &command_input)
        .await?
    {
        return Ok(prior);
    }
    let result = json!({
        "companyId": current.company_id.clone(),
        "shortName": input.short_name.clone().or_else(|| current.short_name.clone()).unwrap_or_else(|| current.company_name.chars().take(40).collect()),
        "accentColor": input.accent_color.clone().or_else(|| current.accent_color.clone()).unwrap_or_else(|| "#3659c9".into()),
        "logoRemoved": input.remove_logo.unwrap_or(false),
    });
    let previous_attachment_id = if input.remove_logo.unwrap_or(false) {
        current.logo_attachment_id.clone()
    } else {
        None
    };
    let previous_publication_id = if input.remove_logo.unwrap_or(false) {
        current.logo_publication_id.clone()
    } else {
        None
    };
    let now = ports.now();
    let version = now_or_expected(Some(current.updated_at), input.expected_updated_at, now);
    ports
        .commit(
            &BrandingMutation {
                common: BrandingMutationCommon {
                    key: key.to_owned(),
                    operation,
                    record_id,
                    version,
                    input: command_input,
                    now,
                },
                action: BrandingMutationAction::Storefront(Box::new(StorefrontMutation {
                    input,
                    current,
                    previous_attachment_id,
                    previous_publication_id,
                    result: result.clone(),
                })),
            },
            &result,
        )
        .await?;
    Ok(result)
}

/// Attach an existing approved attachment/publication to a Brand profile or the
/// storefront. Raw byte ingestion and preview generation belong to the Files
/// owner; this command owns the Brand pointer and previous-media revocation.
pub async fn attach_brand_media<P: BrandingPorts>(
    ports: &mut P,
    raw: &Value,
    key: &str,
) -> Result<Value, P::Error> {
    let input = BrandMediaInput::parse(raw)?;
    ports.assert_media_writable()?;
    let actor = ports.actor().clone();
    if input.scope_kind == BrandScopeKind::Holding && input.scope_id != actor.holding_id {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "BRAND_MANAGEMENT_FORBIDDEN",
            "A Holding owner or authorized organization administrator is required.",
        )
        .into());
    }
    ports
        .authorize(true, input.scope_kind == BrandScopeKind::Holding)
        .await?;
    if input.scope_kind == BrandScopeKind::Branch && ports.branch(&input.scope_id).await?.is_none()
    {
        return Err(conflict("BRANCH_NOT_FOUND", "The document Branch is unavailable.").into());
    }
    let target_type = match input.variant {
        Some(_) => expected_owner(input.scope_kind),
        None => "company_storefront_brand",
    };
    let target_id: &str = if input.variant.is_some() {
        input.scope_id.as_str()
    } else {
        actor.company_id()
    };
    let publication = match input.publication_id.as_deref() {
        Some(id) => ports.publication(id).await?,
        None => None,
    };
    if input.attachment_id.is_none() {
        validate_publication(
            publication.as_ref(),
            None,
            target_type,
            target_id,
            actor.company_id(),
        )?;
    }
    let attachment_id = input
        .attachment_id
        .clone()
        .or_else(|| publication.as_ref().and_then(|row| row.source_attachment_id.clone()));
    let attachment = match attachment_id.as_deref() {
        Some(id) => ports.attachment(id).await?,
        None => None,
    };
    validate_attachment(
        input.scope_kind,
        &input.scope_id,
        actor.company_id(),
        &actor.holding_id,
        input.variant,
        attachment.as_ref(),
    )?;
    if input.attachment_id.is_some() && input.publication_id.is_some() {
        validate_publication(
            publication.as_ref(),
            input.attachment_id.as_deref(),
            target_type,
            target_id,
            actor.company_id(),
        )?;
    }
    let operation = if input.variant.is_some() {
        "organization.brand.media"
    } else {
        "organization.storefront-brand.media"
    };
    let record_id = if input.variant.is_some() {
        scope_label(input.scope_kind, &input.scope_id)
    } else {
        actor.company_id().to_owned()
    };
    let command_input = input_json(&input)?;
    if let Some(prior) = ports
        .replay(key, operation, &record_id, &command_input)
        .await?
    {
        return Ok(prior);
    }
    let current_profile = if input.variant.is_some() {
        let profile = ports.profile(input.scope_kind, &input.scope_id).await?;
        if input.scope_kind == BrandScopeKind::Branch {
            own_branch_profile(profile, actor.company_id())
        } else {
            profile
        }
    } else {
        None
    };
    let current_storefront = if input.variant.is_none() {
        ports.storefront().await?
    } else {
        None
    };
    let previous_attachment_id = match input.variant {
        Some(BrandVariant::Primary) => current_profile
            .as_ref()
            .and_then(|row| row.primary_attachment_id.clone()),
        Some(BrandVariant::Inverse) => current_profile
            .as_ref()
            .and_then(|row| row.inverse_attachment_id.clone()),
        None => current_storefront
            .as_ref()
            .and_then(|row| row.logo_attachment_id.clone()),
    };
    let previous_publication_id = match input.variant {
        Some(BrandVariant::Primary) => current_profile
            .as_ref()
            .and_then(|row| row.primary_publication_id.clone()),
        Some(BrandVariant::Inverse) => current_profile
            .as_ref()
            .and_then(|row| row.inverse_publication_id.clone()),
        None => current_storefront
            .as_ref()
            .and_then(|row| row.logo_publication_id.clone()),
    };
    let result = json!({
        "scopeKind": input.scope_kind.as_str(),
        "scopeId": input.scope_id.clone(),
        "variant": input.variant.map(BrandVariant::as_str),
        "attachmentId": attachment_id,
        "publicationId": input.publication_id.clone(),
        "previousAttachmentId": previous_attachment_id.clone(),
        "previousPublicationId": previous_publication_id.clone(),
    });
    let current_updated = if let Some(profile) = &current_profile {
        Some(profile.updated_at)
    } else {
        current_storefront.as_ref().map(|row| row.updated_at)
    };
    let now = ports.now();
    let version = now_or_expected(current_updated, input.expected_updated_at, now);
    ports
        .commit(
            &BrandingMutation {
                common: BrandingMutationCommon {
                    key: key.to_owned(),
                    operation,
                    record_id,
                    version,
                    input: command_input,
                    now,
                },
                action: BrandingMutationAction::Media(Box::new(MediaMutation {
                    input,
                    current_profile,
                    current_storefront,
                    previous_attachment_id,
                    previous_publication_id,
                    result: result.clone(),
                })),
            },
            &result,
        )
        .await?;
    Ok(result)
}

/// Read the Branding administration workspace. The caller retains current
/// records/read authority; the response keeps stable IDs and the published
/// identity overlay separately so the HTTP client can build the retained URLs.
pub async fn read_branding_workspace<P: BrandingPorts>(
    ports: &mut P,
) -> Result<BrandingWorkspace, P::Error> {
    ports.authorize(false, false).await?;
    let actor = ports.actor().clone();
    let storefront = ports
        .storefront()
        .await?
        .ok_or_else(|| conflict("COMPANY_REQUIRED", "The Company storefront is unavailable."))?;
    let holding_profile = ports
        .profile(BrandScopeKind::Holding, &actor.holding_id)
        .await?;
    let branches = ports.branches().await?;
    let mut branch_rows = Vec::with_capacity(branches.len());
    for branch in branches {
        let profile = ports.profile(BrandScopeKind::Branch, &branch.id).await?;
        let profile = own_branch_profile(profile, actor.company_id());
        branch_rows.push((branch, profile));
    }
    let published = ports.published().await?;
    let holding_name = ports
        .holding_name()
        .await?
        .unwrap_or_else(|| actor.holding_id.clone());
    Ok(BrandingWorkspace {
        holding_id: actor.holding_id.clone(),
        holding_name,
        company_id: storefront.company_id.clone(),
        company_slug: storefront.company_slug.clone(),
        company_name: storefront.company_name.clone(),
        holding_profile,
        branches: branch_rows,
        storefront,
        published_identity: published,
    })
}

fn company_required() -> BusinessError {
    conflict("COMPANY_REQUIRED", "The Company storefront is unavailable.")
}

fn branch_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "BRANCH_NOT_FOUND",
        "The document Branch is unavailable.",
    )
}

fn selected_branch(actor: &BrandActor) -> Option<&str> {
    match &actor.command.branch_id {
        CommandField::Value(branch) if !branch.is_empty() => Some(branch.as_str()),
        _ => None,
    }
}

/// Authoritative business document whose Branch a native presentation read may
/// resolve. Mirrors the retained `BrandRecordKind` consumer contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BrandRecordKind {
    Order,
    Expense,
    Invoice,
    Payment,
    Journal,
}

impl BrandRecordKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Order => "order",
            Self::Expense => "expense",
            Self::Invoice => "invoice",
            Self::Payment => "payment",
            Self::Journal => "journal",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "order" => Some(Self::Order),
            "expense" => Some(Self::Expense),
            "invoice" => Some(Self::Invoice),
            "payment" => Some(Self::Payment),
            "journal" => Some(Self::Journal),
            _ => None,
        }
    }
}

/// Native presentation reads. The caller retains the current Holding transaction
/// and WorkContext; every query is Company-scoped inside the adapter.
pub trait BrandingPresentationPorts {
    type Error: From<BusinessError> + Send;

    fn actor(&self) -> &BrandActor;
    fn authorize(&mut self) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn authorize_workspace(&mut self) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn profile(
        &mut self,
        scope_kind: BrandScopeKind,
        scope_id: &str,
    ) -> impl Future<Output = Result<Option<BrandingProfile>, Self::Error>> + Send;
    fn profiles(
        &mut self,
    ) -> impl Future<Output = Result<Vec<BrandingProfile>, Self::Error>> + Send;
    fn branch(
        &mut self,
        id: &str,
    ) -> impl Future<Output = Result<Option<BrandingBranch>, Self::Error>> + Send;
    fn branches(&mut self)
    -> impl Future<Output = Result<Vec<BrandingBranch>, Self::Error>> + Send;
    fn storefront(
        &mut self,
    ) -> impl Future<Output = Result<Option<BrandingStorefront>, Self::Error>> + Send;
    fn active_identity(
        &mut self,
    ) -> impl Future<Output = Result<Option<ActiveBrandIdentity>, Self::Error>> + Send;
    fn evidence(
        &mut self,
        branch_id: &str,
    ) -> impl Future<Output = Result<Option<BrandProfileEvidence>, Self::Error>> + Send;
    fn record_branch(
        &mut self,
        kind: BrandRecordKind,
        id: &str,
    ) -> impl Future<Output = Result<Option<String>, Self::Error>> + Send;
}

/// The workspace brand for the selected scope. A selected Branch that is not an
/// active Branch of this Company falls back to the Holding brand exactly as the
/// retained reader did.
pub async fn resolve_workspace_brand<P: BrandingPresentationPorts>(
    ports: &mut P,
    context: &BrandPresentationContext,
) -> Result<WorkspaceBrand, P::Error> {
    ports.authorize_workspace().await?;
    let actor = ports.actor().clone();
    let branch_id = selected_branch(ports.actor()).map(str::to_owned);
    if let Some(branch_id) = branch_id
        && let Some(branch) = ports.branch(&branch_id).await?
    {
        let profile = ports
            .profile(BrandScopeKind::Branch, &branch.id)
            .await?;
        let profile = own_branch_profile(profile, actor.company_id());
        return Ok(brand_presentation(
            BrandScopeKind::Branch,
            &branch.id,
            &branch.display_name,
            profile.as_ref(),
            context.media(),
            context.legacy_media_readable(),
        ));
    }
    let profile = ports
        .profile(BrandScopeKind::Holding, &actor.holding_id)
        .await?;
    Ok(brand_presentation(
        BrandScopeKind::Holding,
        &actor.holding_id,
        context.holding_name(),
        profile.as_ref(),
        context.media(),
        context.legacy_media_readable(),
    ))
}

/// The document brand choice. A document without a Branch uses Holding mode and
/// ignores a requested Branch mode; a Branch document defaults to its stored
/// document mode.
pub async fn resolve_document_brand<P: BrandingPresentationPorts>(
    ports: &mut P,
    context: &BrandPresentationContext,
    branch_id: Option<&str>,
    requested_mode: Option<&str>,
) -> Result<DocumentBrand, P::Error> {
    ports.authorize().await?;
    let actor = ports.actor().clone();
    let storefront = ports.storefront().await?.ok_or_else(company_required)?;
    let holding_profile = ports
        .profile(BrandScopeKind::Holding, &actor.holding_id)
        .await?;
    let holding = brand_presentation(
        BrandScopeKind::Holding,
        &actor.holding_id,
        context.holding_name(),
        holding_profile.as_ref(),
        context.media(),
        context.legacy_media_readable(),
    );
    let Some(branch_id) = branch_id else {
        return Ok(DocumentBrand {
            mode: DocumentMode::Holding.as_str().into(),
            company_name: storefront.company_name,
            branch_name: None,
            holding,
            branch: None,
        });
    };
    let branch = ports.branch(branch_id).await?.ok_or_else(branch_not_found)?;
    let profile = ports.profile(BrandScopeKind::Branch, &branch.id).await?;
    let profile = own_branch_profile(profile, actor.company_id());
    let mode = requested_mode
        .and_then(DocumentMode::parse)
        .or_else(|| {
            profile
                .as_ref()
                .and_then(|row| DocumentMode::parse(&row.document_mode))
        })
        .unwrap_or(DocumentMode::Branch);
    let presentation = brand_presentation(
        BrandScopeKind::Branch,
        &branch.id,
        &branch.display_name,
        profile.as_ref(),
        context.media(),
        context.legacy_media_readable(),
    );
    Ok(DocumentBrand {
        mode: mode.as_str().into(),
        company_name: storefront.company_name,
        branch_name: Some(branch.display_name),
        holding,
        branch: Some(presentation),
    })
}

/// The Branding administration projection. Holding and Branch profiles are
/// restricted to this Holding/Company so another tenant's values cannot win.
pub async fn list_brand_profiles<P: BrandingPresentationPorts>(
    ports: &mut P,
    context: &BrandPresentationContext,
) -> Result<BrandingProfiles, P::Error> {
    ports.authorize().await?;
    let actor = ports.actor().clone();
    let branches = ports.branches().await?;
    let holding_profile = ports
        .profile(BrandScopeKind::Holding, &actor.holding_id)
        .await?;
    let mut branch_rows = Vec::with_capacity(branches.len());
    for branch in &branches {
        let profile = own_branch_profile(
            ports.profile(BrandScopeKind::Branch, &branch.id).await?,
            actor.company_id(),
        );
        branch_rows.push(brand_presentation(
            BrandScopeKind::Branch,
            &branch.id,
            &branch.display_name,
            profile.as_ref(),
            context.media(),
            context.legacy_media_readable(),
        ));
    }
    let storefront = ports.storefront().await?.ok_or_else(company_required)?;
    let published = ports.active_identity().await?;
    let holding = brand_presentation(
        BrandScopeKind::Holding,
        &actor.holding_id,
        context.holding_name(),
        holding_profile.as_ref(),
        context.media(),
        context.legacy_media_readable(),
    );
    let branches = branch_rows;
    Ok(BrandingProfiles {
        holding,
        branches,
        storefront: storefront_presentation(
            &storefront.company_id,
            context,
            &storefront,
            published.as_ref(),
            context.media(),
        ),
    })
}

/// The Company storefront brand for the front-app shell.
pub async fn read_storefront_app_brand<P: BrandingPresentationPorts>(
    ports: &mut P,
    context: &BrandPresentationContext,
) -> Result<StorefrontAppBrand, P::Error> {
    ports.authorize().await?;
    let company_id = ports.actor().company_id().to_owned();
    let storefront = ports.storefront().await?.ok_or_else(company_required)?;
    let published = ports.active_identity().await?;
    Ok(storefront_presentation(
        &company_id,
        context,
        &storefront,
        published.as_ref(),
        context.media(),
    ))
}

/// Retained executive Brand evidence: the active Branch profile joined to its
/// Company Branch record. `None` keeps the retained reader's null row.
pub async fn read_brand_profile_evidence<P: BrandingPresentationPorts>(
    ports: &mut P,
    branch_id: &str,
) -> Result<Option<BrandProfileEvidence>, P::Error> {
    ports.authorize().await?;
    ports.evidence(branch_id).await
}

/// Native Branch resolution for an authoritative business document. The document
/// kind and id arrive as bounded presentation strings; an unknown kind is refused
/// before any read. `None` preserves the retained reader's NULL Branch semantics:
/// no record, no Branch, mixed-Branch payment or an unsupported source stays NULL.
pub async fn resolve_record_branch<P: BrandingPresentationPorts>(
    ports: &mut P,
    kind: &str,
    id: &str,
) -> Result<Option<String>, P::Error> {
    let kind = BrandRecordKind::parse(kind).ok_or_else(|| {
        BusinessError::new(
            FailureKind::InvalidInput,
            "BRANDING_REQUEST_INVALID",
            "Use one bounded Branding presentation read.",
        )
    })?;
    ports.authorize().await?;
    ports.record_branch(kind, id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::identity::{BrandIdentity, IdentitySection, VisualSection};
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, UserId};
    use erpx_workflow_server::public::commands::WorkAuthority;

    fn actor_with_branch(branch: Option<&str>) -> BrandActor {
        let now_branch = match branch {
            Some(value) => CommandField::Value(value.to_owned()),
            None => CommandField::Omitted,
        };
        BrandActor::new(
            "h001",
            erpx_workflow_server::public::commands::CommandActor {
                user_id: UserId::new("owner").unwrap(),
                assignment_id: AssignmentId::new("assign-1").unwrap(),
                role: "holding_owner".into(),
                company_id: CompanyId::new("company").unwrap(),
                branch_id: now_branch,
                department_id: CommandField::Omitted,
                authority: CommandField::Value(WorkAuthority {
                    session_id: "session".into(),
                    revision: 1,
                    assignment_version: 1,
                }),
                iam: CommandField::Value(
                    CommandJson::parse(
                        r#"{"roleRevision":1,"identityVersion":1,"permissions":[],"grantablePermissions":[],"principalId":"principal","personId":null,"personUserIds":[],"freshUntil":null}"#,
                    )
                    .unwrap(),
                ),
                assignment_scope_kind: "holding".into(),
                assignment_scope_node_id: None,
            },
            vec!["brand".into()],
            vec!["organization.manage".into(), "records.read".into()],
        )
    }

    fn context(legacy: bool) -> BrandPresentationContext {
        BrandPresentationContext::new("Acme Holding", "acme", "/api/v1/holdings/acme", legacy)
            .unwrap()
    }

    fn profile(kind: &str, id: &str, mode: &str) -> BrandingProfile {
        BrandingProfile {
            scope_kind: kind.into(),
            scope_id: id.into(),
            company_id: Some("company".into()),
            primary_attachment_id: Some("att-primary".into()),
            inverse_attachment_id: None,
            primary_publication_id: Some("pub-primary".into()),
            inverse_publication_id: None,
            document_mode: mode.into(),
            updated_at: 7,
        }
    }

    fn storefront() -> BrandingStorefront {
        BrandingStorefront {
            company_id: "company".into(),
            company_slug: "acme".into(),
            company_name: "Acme Co".into(),
            short_name: Some("Acme".into()),
            accent_color: Some("#112233".into()),
            logo_attachment_id: Some("att-logo".into()),
            logo_publication_id: Some("pub-logo".into()),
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
                    tagline: "Tag".into(),
                },
                visual: VisualSection {
                    accent_color: "#445566".into(),
                    logo_publication_id: Some("pub-active".into()),
                },
            },
        }
    }

    fn denied() -> BusinessError {
        BusinessError::new(FailureKind::Forbidden, "TEST_FORBIDDEN", "Denied.")
    }

    struct FakePresentation {
        actor: BrandActor,
        fail_authorize: bool,
        fail_workspace: bool,
        calls: Vec<&'static str>,
        profile_calls: Vec<String>,
        all_profiles: Vec<BrandingProfile>,
        branches: Vec<BrandingBranch>,
        storefront: Option<BrandingStorefront>,
        active: Option<ActiveBrandIdentity>,
        evidence: Option<BrandProfileEvidence>,
        record_branch: Option<String>,
    }

    impl FakePresentation {
        fn new(actor: BrandActor) -> Self {
            Self {
                actor,
                fail_authorize: false,
                fail_workspace: false,
                calls: Vec::new(),
                profile_calls: Vec::new(),
                all_profiles: vec![
                    profile("holding", "h001", "holding"),
                    profile("branch", "br-1", "both"),
                ],
                branches: vec![BrandingBranch {
                    id: "br-1".into(),
                    display_name: "North".into(),
                }],
                storefront: Some(storefront()),
                active: None,
                evidence: None,
                record_branch: None,
            }
        }
        fn find(&self, kind: BrandScopeKind, id: &str) -> Option<BrandingProfile> {
            self.all_profiles
                .iter()
                .find(|row| row.scope_kind == kind.as_str() && row.scope_id == id)
                .cloned()
        }
    }

    impl BrandingPresentationPorts for FakePresentation {
        type Error = BusinessError;
        fn actor(&self) -> &BrandActor {
            &self.actor
        }
        async fn authorize(&mut self) -> Result<(), BusinessError> {
            self.calls.push("authorize");
            if self.fail_authorize {
                Err(denied())
            } else {
                Ok(())
            }
        }
        async fn authorize_workspace(&mut self) -> Result<(), BusinessError> {
            self.calls.push("authorize_workspace");
            if self.fail_workspace {
                Err(denied())
            } else {
                Ok(())
            }
        }
        async fn profile(
            &mut self,
            kind: BrandScopeKind,
            id: &str,
        ) -> Result<Option<BrandingProfile>, BusinessError> {
            self.profile_calls.push(format!("{}:{id}", kind.as_str()));
            Ok(self.find(kind, id))
        }
        async fn profiles(&mut self) -> Result<Vec<BrandingProfile>, BusinessError> {
            self.calls.push("profiles_list");
            Ok(self.all_profiles.clone())
        }
        async fn branch(&mut self, id: &str) -> Result<Option<BrandingBranch>, BusinessError> {
            Ok(self.branches.iter().find(|b| b.id == id).cloned())
        }
        async fn branches(&mut self) -> Result<Vec<BrandingBranch>, BusinessError> {
            Ok(self.branches.clone())
        }
        async fn storefront(&mut self) -> Result<Option<BrandingStorefront>, BusinessError> {
            Ok(self.storefront.clone())
        }
        async fn active_identity(
            &mut self,
        ) -> Result<Option<ActiveBrandIdentity>, BusinessError> {
            Ok(self.active.clone())
        }
        async fn evidence(
            &mut self,
            branch_id: &str,
        ) -> Result<Option<BrandProfileEvidence>, BusinessError> {
            Ok(self
                .evidence
                .clone()
                .filter(|row| row.id == branch_id))
        }
        async fn record_branch(
            &mut self,
            _kind: BrandRecordKind,
            _id: &str,
        ) -> Result<Option<String>, BusinessError> {
            self.calls.push("record_branch");
            Ok(self.record_branch.clone())
        }
    }
    #[tokio::test]
    async fn workspace_brand_prefers_selected_active_branch() {
        let mut ports = FakePresentation::new(actor_with_branch(Some("br-1")));
        let brand = resolve_workspace_brand(&mut ports, &context(false)).await.unwrap();
        assert_eq!(brand.scope_kind, "branch");
        assert_eq!(brand.scope_id, "br-1");
        assert_eq!(brand.label, "North");
        assert_eq!(brand.document_mode, "both");
    }

    #[tokio::test]
    async fn workspace_brand_falls_back_to_holding_without_active_selection() {
        for selected in [Some("br-missing"), None] {
            let mut ports = FakePresentation::new(actor_with_branch(selected));
            let brand = resolve_workspace_brand(&mut ports, &context(false)).await.unwrap();
            assert_eq!(brand.scope_kind, "holding");
            assert_eq!(brand.scope_id, "h001");
            assert_eq!(brand.label, "Acme Holding");
        }
    }

    #[tokio::test]
    async fn workspace_brand_authorize_failure_propagates() {
        let mut ports = FakePresentation::new(actor_with_branch(Some("br-1")));
        ports.fail_workspace = true;
        let error = resolve_workspace_brand(&mut ports, &context(false))
            .await
            .unwrap_err();
        assert_eq!(error.code, "TEST_FORBIDDEN");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[tokio::test]
    async fn document_brand_without_branch_ignores_requested_mode() {
        let mut ports = FakePresentation::new(actor_with_branch(None));
        let brand = resolve_document_brand(&mut ports, &context(false), None, Some("branch"))
            .await
            .unwrap();
        assert_eq!(brand.mode, "holding");
        assert!(brand.branch.is_none());
        assert_eq!(brand.holding.scope_kind, "holding");
        assert_eq!(brand.company_name, "Acme Co");
    }

    #[tokio::test]
    async fn document_brand_branch_requested_mode_wins_then_stored_mode() {
        let mut ports = FakePresentation::new(actor_with_branch(None));
        let requested =
            resolve_document_brand(&mut ports, &context(false), Some("br-1"), Some("holding"))
                .await
                .unwrap();
        assert_eq!(requested.mode, "holding");
        assert_eq!(requested.branch_name.as_deref(), Some("North"));
        assert_eq!(requested.branch.unwrap().document_mode, "both");
        let stored =
            resolve_document_brand(&mut ports, &context(false), Some("br-1"), Some("bogus"))
                .await
                .unwrap();
        assert_eq!(stored.mode, "both");
    }

    #[tokio::test]
    async fn document_brand_missing_branch_and_storefront_fail_closed() {
        let mut ports = FakePresentation::new(actor_with_branch(None));
        let error = resolve_document_brand(&mut ports, &context(false), Some("br-x"), None)
            .await
            .unwrap_err();
        assert_eq!(error.code, "BRANCH_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        ports.storefront = None;
        let error = resolve_document_brand(&mut ports, &context(false), None, None)
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMPANY_REQUIRED");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[tokio::test]
    async fn profiles_project_scoped_rows_and_published_overlay() {
        let mut ports = FakePresentation::new(actor_with_branch(None));
        ports.active = Some(active());
        ports.all_profiles.push(profile("branch", "other", "holding"));
        let profiles = list_brand_profiles(&mut ports, &context(false)).await.unwrap();
        assert_eq!(profiles.holding.scope_kind, "holding");
        assert_eq!(profiles.branches.len(), 1);
        assert_eq!(profiles.branches[0].scope_id, "br-1");
        assert_eq!(profiles.branches[0].document_mode, "both");
        assert_eq!(profiles.storefront.short_name, "Published");
        assert_eq!(profiles.storefront.accent_color, "#445566");
        assert_eq!(profiles.storefront.identity_revision, Some(5));
    }

    #[tokio::test]
    async fn profiles_fetch_details_by_id_not_from_the_list() {
        let mut ports = FakePresentation::new(actor_with_branch(None));
        let profiles = list_brand_profiles(&mut ports, &context(false)).await.unwrap();
        assert_eq!(profiles.branches.len(), 1);
        assert_eq!(profiles.branches[0].document_mode, "both");
        assert_eq!(
            ports.profile_calls,
            vec!["holding:h001".to_owned(), "branch:br-1".to_owned()]
        );
        assert!(!ports.calls.contains(&"profiles_list"));
    }

    #[tokio::test]
    async fn profiles_branch_detail_from_another_company_stays_unprofiled() {
        let mut ports = FakePresentation::new(actor_with_branch(None));
        for row in &mut ports.all_profiles {
            if row.scope_kind == "branch" {
                row.company_id = Some("other-co".into());
            }
        }
        let profiles = list_brand_profiles(&mut ports, &context(false)).await.unwrap();
        assert_eq!(profiles.branches.len(), 1);
        assert_eq!(profiles.branches[0].document_mode, "branch");
        assert_eq!(profiles.branches[0].primary_url, None);
    }

    #[tokio::test]
    async fn workspace_brand_branch_profile_from_another_company_stays_unprofiled() {
        let mut ports = FakePresentation::new(actor_with_branch(Some("br-1")));
        for row in &mut ports.all_profiles {
            if row.scope_kind == "branch" {
                row.company_id = Some("other-co".into());
            }
        }
        let brand = resolve_workspace_brand(&mut ports, &context(false)).await.unwrap();
        assert_eq!(brand.scope_kind, "branch");
        assert_eq!(brand.document_mode, "branch");
        assert_eq!(brand.primary_url, None);
        assert_eq!(brand.inverse_url, None);
    }

    #[tokio::test]
    async fn document_brand_branch_profile_from_another_company_stays_unprofiled() {
        let mut ports = FakePresentation::new(actor_with_branch(None));
        for row in &mut ports.all_profiles {
            if row.scope_kind == "branch" {
                row.company_id = Some("other-co".into());
            }
        }
        let brand = resolve_document_brand(&mut ports, &context(false), Some("br-1"), Some("bogus"))
            .await
            .unwrap();
        assert_eq!(brand.mode, "branch");
        let branch = brand.branch.unwrap();
        assert_eq!(branch.document_mode, "branch");
        assert_eq!(branch.primary_url, None);
        assert_eq!(branch.inverse_url, None);
    }

    #[tokio::test]
    async fn branding_workspace_and_profile_update_ignore_foreign_branch_profile() {
        let mut foreign = profile("branch", "br-1", "both");
        foreign.company_id = Some("other-co".into());
        let mut ports = FakeBranding {
            actor: actor_with_branch(None),
            fail_authorize: false,
            all_profiles: vec![profile("holding", "h001", "holding"), foreign],
            branches: vec![BrandingBranch {
                id: "br-1".into(),
                display_name: "North".into(),
            }],
            storefront: Some(storefront()),
            published: None,
            holding_name: Some("Acme Holding".into()),
            removed: Vec::new(),
            attachment: None,
            publication: None,
            media: Vec::new(),
        };
        let workspace = read_branding_workspace(&mut ports).await.unwrap();
        assert_eq!(workspace.branches.len(), 1);
        assert!(workspace.branches[0].1.is_none());
        let result = update_brand_profile(
            &mut ports,
            &json!({"scopeKind": "branch", "scopeId": "br-1", "remove": "primary"}),
            "cmd-foreign-1",
        )
        .await
        .unwrap();
        assert_eq!(result["documentMode"], "branch");
        assert_eq!(ports.removed, vec![None]);
    }

    #[tokio::test]
    async fn profiles_missing_storefront_fails_closed() {
        let mut ports = FakePresentation::new(actor_with_branch(None));
        ports.storefront = None;
        let error = list_brand_profiles(&mut ports, &context(false))
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMPANY_REQUIRED");
    }

    #[tokio::test]
    async fn storefront_brand_overlay_and_fallback() {
        let mut ports = FakePresentation::new(actor_with_branch(None));
        let fallback = read_storefront_app_brand(&mut ports, &context(false))
            .await
            .unwrap();
        assert_eq!(fallback.short_name, "Acme");
        assert_eq!(fallback.accent_color, "#112233");
        assert!(fallback
            .logo_url
            .as_deref()
            .unwrap()
            .ends_with("/pub-logo/content"));
        assert_eq!(fallback.identity_revision, None);
        ports.active = Some(active());
        let overlay = read_storefront_app_brand(&mut ports, &context(false))
            .await
            .unwrap();
        assert_eq!(overlay.short_name, "Published");
        assert!(overlay
            .logo_url
            .as_deref()
            .unwrap()
            .ends_with("/pub-active/content"));
        ports.storefront = None;
        let error = read_storefront_app_brand(&mut ports, &context(false))
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMPANY_REQUIRED");
    }

    #[tokio::test]
    async fn evidence_and_record_branch_paths() {
        let mut ports = FakePresentation::new(actor_with_branch(None));
        ports.evidence = Some(BrandProfileEvidence {
            id: "br-1".into(),
            branch_name: "North".into(),
            document_mode: "both".into(),
            updated_at: 7,
            primary_attachment_id: Some("att-primary".into()),
            inverse_attachment_id: None,
        });
        assert_eq!(
            read_brand_profile_evidence(&mut ports, "br-1")
                .await
                .unwrap()
                .unwrap()
                .branch_name,
            "North"
        );
        assert!(read_brand_profile_evidence(&mut ports, "br-x")
            .await
            .unwrap()
            .is_none());
        ports.record_branch = Some("br-1".into());
        assert_eq!(
            resolve_record_branch(&mut ports, "invoice", "inv-1")
                .await
                .unwrap()
                .as_deref(),
            Some("br-1")
        );
        assert!(ports.calls.contains(&"record_branch"));
        let before = ports.calls.len();
        let error = resolve_record_branch(&mut ports, "bogus", "inv-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "BRANDING_REQUEST_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(ports.calls.len(), before);
    }

    struct FakeBranding {
        actor: BrandActor,
        fail_authorize: bool,
        all_profiles: Vec<BrandingProfile>,
        branches: Vec<BrandingBranch>,
        storefront: Option<BrandingStorefront>,
        published: Option<Value>,
        holding_name: Option<String>,
        removed: Vec<Option<String>>,
        attachment: Option<BrandingAttachment>,
        publication: Option<BrandingPublication>,
        media: Vec<Value>,
    }

    impl BrandingPorts for FakeBranding {
        type Error = BusinessError;
        fn actor(&self) -> &BrandActor {
            &self.actor
        }
        fn now(&self) -> i64 {
            100
        }
        fn assert_media_writable(&self) -> Result<(), BusinessError> {
            Ok(())
        }
        async fn authorize(&mut self, _w: bool, _o: bool) -> Result<(), BusinessError> {
            if self.fail_authorize {
                Err(denied())
            } else {
                Ok(())
            }
        }
        async fn replay(
            &mut self,
            _k: &str,
            _o: &str,
            _r: &str,
            _i: &CommandJson,
        ) -> Result<Option<Value>, BusinessError> {
            Ok(None)
        }
        async fn profile(
            &mut self,
            kind: BrandScopeKind,
            id: &str,
        ) -> Result<Option<BrandingProfile>, BusinessError> {
            Ok(self
                .all_profiles
                .iter()
                .find(|r| r.scope_kind == kind.as_str() && r.scope_id == id)
                .cloned())
        }
        async fn branch(&mut self, id: &str) -> Result<Option<BrandingBranch>, BusinessError> {
            Ok(self.branches.iter().find(|b| b.id == id).cloned())
        }
        async fn branches(&mut self) -> Result<Vec<BrandingBranch>, BusinessError> {
            Ok(self.branches.clone())
        }
        async fn storefront(&mut self) -> Result<Option<BrandingStorefront>, BusinessError> {
            Ok(self.storefront.clone())
        }
        async fn published(&mut self) -> Result<Option<Value>, BusinessError> {
            Ok(self.published.clone())
        }
        async fn holding_name(&mut self) -> Result<Option<String>, BusinessError> {
            Ok(self.holding_name.clone())
        }
        async fn attachment(
            &mut self,
            id: &str,
        ) -> Result<Option<BrandingAttachment>, BusinessError> {
            Ok(self
                .attachment
                .as_ref()
                .filter(|row| row.id == id)
                .cloned())
        }
        async fn publication(
            &mut self,
            id: &str,
        ) -> Result<Option<BrandingPublication>, BusinessError> {
            Ok(self
                .publication
                .as_ref()
                .filter(|row| row.id == id)
                .cloned())
        }
        async fn commit(
            &mut self,
            mutation: &BrandingMutation,
            result: &Value,
        ) -> Result<(), BusinessError> {
            match &mutation.action {
                BrandingMutationAction::Profile(profile) => {
                    self.removed.push(profile.previous_attachment_id.clone());
                }
                BrandingMutationAction::Media(_) => {
                    self.media.push(result.clone());
                }
                _ => {}
            }
            Ok(())
        }
    }

    #[tokio::test]
    async fn branding_workspace_read_and_failures() {
        let mut ports = FakeBranding {
            actor: actor_with_branch(None),
            fail_authorize: false,
            all_profiles: vec![
                profile("holding", "h001", "holding"),
                profile("branch", "br-1", "both"),
            ],
            branches: vec![BrandingBranch {
                id: "br-1".into(),
                display_name: "North".into(),
            }],
            storefront: Some(storefront()),
            published: Some(json!({"revision": 5})),
            holding_name: Some("Acme Holding".into()),
            removed: Vec::new(),
            attachment: None,
            publication: None,
            media: Vec::new(),
        };
        let workspace = read_branding_workspace(&mut ports).await.unwrap();
        assert_eq!(workspace.company_id, "company");
        assert_eq!(workspace.holding_name, "Acme Holding");
        assert!(workspace.holding_profile.is_some());
        assert_eq!(workspace.branches.len(), 1);
        assert!(workspace.branches[0].1.is_some());
        assert_eq!(workspace.published_identity, Some(json!({"revision": 5})));
        ports.holding_name = None;
        let workspace = read_branding_workspace(&mut ports).await.unwrap();
        assert_eq!(workspace.holding_name, "h001");
        ports.storefront = None;
        let error = read_branding_workspace(&mut ports).await.unwrap_err();
        assert_eq!(error.code, "COMPANY_REQUIRED");
        ports.fail_authorize = true;
        assert_eq!(
            read_branding_workspace(&mut ports).await.unwrap_err().code,
            "TEST_FORBIDDEN"
        );
    }

    fn media_attachment() -> BrandingAttachment {
        BrandingAttachment {
            id: "att-1".into(),
            company_id: Some("company".into()),
            owner_type: "branch_brand".into(),
            owner_id: "br-1".into(),
            purpose: "primary".into(),
            revoked_at: None,
            object_key: "key-1".into(),
        }
    }

    fn media_publication() -> BrandingPublication {
        BrandingPublication {
            id: "pub-1".into(),
            company_id: "company".into(),
            target_type: "branch_brand".into(),
            target_id: "br-1".into(),
            state: "approved".into(),
            source_attachment_id: Some("att-1".into()),
        }
    }

    fn media_ports(
        attachment: Option<BrandingAttachment>,
        publication: Option<BrandingPublication>,
    ) -> FakeBranding {
        FakeBranding {
            actor: actor_with_branch(Some("br-1")),
            fail_authorize: false,
            all_profiles: Vec::new(),
            branches: vec![BrandingBranch {
                id: "br-1".into(),
                display_name: "North".into(),
            }],
            storefront: None,
            published: None,
            holding_name: None,
            removed: Vec::new(),
            attachment,
            publication,
            media: Vec::new(),
        }
    }

    fn publication_only() -> Value {
        json!({"scopeKind": "branch", "scopeId": "br-1", "variant": "primary", "publicationId": "pub-1"})
    }

    #[tokio::test]
    async fn publication_only_bind_derives_attachment_and_commits() {
        let mut ports = media_ports(Some(media_attachment()), Some(media_publication()));
        let result = attach_brand_media(&mut ports, &publication_only(), "key-1")
            .await
            .unwrap();
        assert_eq!(result["attachmentId"], "att-1");
        assert_eq!(result["publicationId"], "pub-1");
        assert_eq!(ports.media.len(), 1);
        assert_eq!(ports.media[0]["attachmentId"], "att-1");
    }

    #[tokio::test]
    async fn publication_only_bind_rejects_foreign_company_publication() {
        let mut publication = media_publication();
        publication.company_id = "company-2".into();
        let mut ports = media_ports(Some(media_attachment()), Some(publication));
        let error = attach_brand_media(&mut ports, &publication_only(), "key-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "BRAND_MEDIA_NOT_APPROVED");
        assert!(ports.media.is_empty());
    }

    #[tokio::test]
    async fn publication_only_bind_rejects_revoked_derived_attachment() {
        let mut attachment = media_attachment();
        attachment.revoked_at = Some(7);
        let mut ports = media_ports(Some(attachment), Some(media_publication()));
        let error = attach_brand_media(&mut ports, &publication_only(), "key-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "BRAND_MEDIA_NOT_AVAILABLE");
        assert!(ports.media.is_empty());
    }

    #[tokio::test]
    async fn publication_only_bind_without_source_attachment_fails_closed() {
        let mut publication = media_publication();
        publication.source_attachment_id = None;
        let mut ports = media_ports(Some(media_attachment()), Some(publication));
        let error = attach_brand_media(&mut ports, &publication_only(), "key-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "BRAND_MEDIA_NOT_FOUND");
        assert!(ports.media.is_empty());
    }

    #[tokio::test]
    async fn publication_only_bind_missing_publication_fails_closed() {
        let mut ports = media_ports(Some(media_attachment()), None);
        let error = attach_brand_media(&mut ports, &publication_only(), "key-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "BRAND_MEDIA_NOT_APPROVED");
        assert!(ports.media.is_empty());
    }

    #[tokio::test]
    async fn attach_with_attachment_keeps_attachment_first_validation() {
        let mut ports = media_ports(Some(media_attachment()), Some(media_publication()));
        let raw = json!({"scopeKind": "branch", "scopeId": "br-1", "variant": "primary", "attachmentId": "att-other", "publicationId": "pub-1"});
        let error = attach_brand_media(&mut ports, &raw, "key-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "BRAND_MEDIA_NOT_FOUND");
        assert!(ports.media.is_empty());
    }
}
