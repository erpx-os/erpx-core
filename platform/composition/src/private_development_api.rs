//! Explicit private development assembly. No environment discovery, migrations,
//! public listener, installed service, business readiness or legacy backend proxy.
use crate::runtime_database::RuntimeDatabase;
use crate::work_expense_probe::CommercialExpenseProbe;
#[cfg(feature = "files-scan-worker")]
use crate::support_files::{SupportFilesBackend, SupportFilesService};
#[cfg(feature = "finance-field-write")]
use crate::{
    business_http::{BusinessHttpTarget, business_router},
    finance_journal_batch::{
        FinanceJournalBatchService, FinanceJournalBatchTarget, finance_journal_batch_router,
    },
    finance_journal_create::{FinanceJournalCreateConfiguration, FinanceJournalCreateService},
    finance_journal_create_http::{FinanceJournalCreateTarget, finance_journal_create_router},
    finance_journal_edit::FinanceJournalEditService,
    finance_journal_edit_http::{FinanceJournalEditTarget, finance_journal_edit_router},
    finance_journal_review::{FinanceJournalConfiguration, FinanceJournalReviewAdministration},
};
use crate::{
    field_service_http::{FieldServiceHttpTarget, field_service_http_router},
    field_service_parts::{
        FieldServicePartsAdministration, FieldServicePartsConfiguration,
        FieldServicePartsEnvironment, OrderCreateDispatcher, RequestDispatcher,
    },
    field_service_reservation_read::{
        FieldServiceReservationReadConfiguration, FieldServiceReservationReadService,
    },
    field_service_reservation_read_http::{
        FieldServiceReadScopeHeaders, FieldServiceReservationReadTarget,
    },
    inventory_availability_http::{
        InventoryAvailabilityHttpTarget, inventory_availability_http_router,
    },
    inventory_availability_read::InventoryAvailabilityReadService,
    inventory_count_commands::InventoryCountCommand,
    inventory_count_http::{InventoryCountHttpTarget, inventory_count_http_router},
    inventory_landed_cost_commands::{InventoryLandedCostCommand, InventoryLandedCostDetailBackend},
    inventory_owner_commands_http::{
        InventoryLandedCostHttpTarget, InventoryReorderHttpTarget, InventoryTransferHttpTarget,
        inventory_landed_cost_http_router, inventory_reorder_http_router,
        inventory_transfer_http_router,
    },
    inventory_reorder_commands::InventoryReorderCommand,
    inventory_transfer_commands::InventoryTransferCommand,
    inventory_transit_commands::InventoryTransitCommand,
    inventory_transit_http::{InventoryTransitHttpTarget, inventory_transit_http_router},
    manufacturing_order_commands::ManufacturingOrderCommand,
    manufacturing_order_http::{ManufacturingOrderHttpTarget, manufacturing_order_http_router},
    support_evidence_command::SupportEvidenceCommand,
    support_evidence_http::{SupportEvidenceHttpTarget, support_evidence_http_router},
    support_incident_command::SupportIncidentCommand,
    support_incident_http::{SupportIncidentHttpTarget, support_incident_http_router},
    support_read_http::{
        SlaPolicyReadBackend, SupportEventHistoryBackend, SupportReadHttpTarget,
        support_read_http_router,
    },
    support_session_command::SupportSessionCommand,
    support_session_http::{SupportSessionHttpTarget, support_session_http_router},
    support_sla_command::{SupportSlaCommand, drain_support_sla},
    support_sla_http::{SupportSlaHttpTarget, support_sla_http_router},
    support_ticket_command::SupportTicketCommand,
    support_ticket_http::{SupportTicketHttpTarget, support_ticket_http_router},
    support_ticket_read::SupportTicketReadService,
};
#[cfg(feature = "finance-field-write")]
use crate::{
    finance_due_draft_schedule_http::{
        FinanceDueDraftScheduleTarget, finance_due_draft_schedule_router,
    },
    finance_journal_create::FinanceJournalCreateConfiguration as InvoicePostConfiguration,
    finance_service_invoice_post_http::{
        FinanceServiceInvoicePostTarget, finance_service_invoice_post_router,
    },
    finance_service_receipt_http::{FinanceServiceReceiptTarget, finance_service_receipt_router},
};
use crate::{
    finance_journal_detail::{FinanceJournalDetailService, FinanceJournalReadConfiguration},
    finance_journal_detail_http::{
        FinanceJournalReadScopeHeaders, FinanceJournalReadTarget, finance_journal_read_router,
    },
    finance_journal_environment::FinanceJournalEnvironment,
};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::post,
};
use erpx_commercial_server::public::purchases::current_package_catalogue;
use erpx_identity_access_server::public::{
    AccountAuthentication, AccountCredentials, AccountInvitations, AccountMailKeyring,
    AccountPolicy, Argon2Passwords, AuthenticationSecrets, HoldingOrigin, Password,
    PasswordHashing, PostgresAccountCredentials, PostgresAccountInvitations,
    PostgresAccountRepository, PostgresInvitationCredentialAuthority, ProductOrigin,
    SystemAccountClock, SystemAuthenticationSecrets, account_auth_router,
    account_credentials_router,
    account_holding_bindings::{
        ConfiguredAccountHolding, ConfiguredHoldingRegistry, lock_holding_binding_sources,
    },
    account_profile_read::{
        AccountProfile, AccountProfileCommandInput, AccountProfileCommandPort,
        AccountProfileCommandTarget, CommandActor, account_profile_command_router,
        save_account_profile,
    },
    private_session_preferences::{
        SessionPreferenceActor, SessionPreferenceCommand, SessionPreferenceCommandPort,
        SessionPreferenceResult, SessionPreferenceTarget, assert_session_preference_authority,
        session_preference_command_router,
    },
    provider_context::{ProviderContextPort, ProviderContextTarget, provider_context_router},
    account_invitations_router,
    account_revocation::{AccountHoldingWriter, PostgresAccountWorkContextInvalidation},
    account_session_router,
    account_sso::{
        AccountSso, PostgresAccountSso, SsoPolicy, SystemSsoCryptography, account_sso_router,
    },
    effective_authority::{
        HoldingWorkAuthorizer, WorkAuthorizationRequest, WorkPermissionRequirement,
    },
};
use erpx_identity_access_server::public::{
    command_metadata::project_queued_command_iam, work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::{
    foundation_router, foundation_router_without_ready,
    postgres::{
        DatabaseConfig, DatabasePool, LeasedDevelopmentDatabase, MigrationTrack, PgRequestLease,
        PgTransactionError, PgUnitOfWork, PoolLimits, TransactionOptions,
        WorkerAttestationRequest, attest_worker_database, load_migrations,
        verify_current_migration_inventory,
    },
    validate_foundation_address,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_work_projection_server::public::quick_access_preferences::{
    SaveQuickAccessInput, read_quick_access, save_quick_access,
};
use erpx_support_server::public::sla_drain::{
    DEFAULT_INTERVAL_MS, SlaDrainSchedule, run_sla_drain_tick,
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    io::Read,
    net::SocketAddr,
    path::Path,
    sync::Arc,
    time::Duration,
};
use tokio::sync::Semaphore;

#[cfg(feature = "existing-business")]
use crate::http_scope::BusinessScopeSlugs;
#[cfg(feature = "existing-business")]
#[cfg(feature = "existing-business")]
use erpx_identity_access_server::public::{
    RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    work_context::HoldingWorkContextInspector,
};
#[cfg(feature = "existing-business")]
use erpx_organization_server::public::authority_flow_preview::{
    FlowPreviewActor, PgAuthorityFlowPreviewRead, handle_flow_preview,
};
#[cfg(feature = "existing-business")]
use serde_json::Value;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DatabaseDocument {
    url: String,
    #[serde(default)]
    lease_token: Option<String>,
    /// Explicit development-only direct selection of the installed
    /// `erpx_dev_*` database with its matching application role. It never
    /// admits a production database or an arbitrary role.
    #[serde(default)]
    direct: bool,
    #[serde(default)]
    browser: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HoldingDocument {
    holding_id: String,
    slug: String,
    host: String,
    write_binding: String,
    read_binding: String,
    files_binding: String,
    database: DatabaseDocument,
    #[serde(default)]
    read_database: Option<DatabaseDocument>,
    /// Read-model writer for the Work projection. Uses the read jobs role;
    /// reads stay on `read_database` with the read-only role.
    #[serde(default)]
    projection_database: Option<DatabaseDocument>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProductOriginDocument {
    host: String,
    key: String,
    holding_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FinanceReadDocument {
    holding_id: String,
    company_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FieldAttachmentDocument {
    holding_id: String,
    mode: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(
    not(feature = "files-scan-worker"),
    allow(
        dead_code,
        reason = "Decoded only to reject unavailable provider policy in this build"
    )
)]
struct FieldFilesPolicyDocument {
    mode: String,
    uploads_frozen: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FieldInitialCountDocument {
    holding_id: String,
    files_enabled: bool,
    files_read_only: bool,
    uploads_frozen: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ServicePackageDocument {
    provider_holding_id: String,
    holding_ids: Vec<String>,
    review_secret: String,
}
struct ServicePackageConfiguration {
    provider_holding: HoldingId,
    holdings: BTreeSet<HoldingId>,
    signer: Arc<erpx_commercial_server::public::package_review::PackageLifecycleReviewSigner>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CommercialPackageGrantsDocument {
    review_secret: String,
}
struct CommercialPackageGrantsConfiguration {
    signer: Arc<erpx_commercial_server::public::package_review::PackageLifecycleReviewSigner>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AccountSecurityKeyDocument {
    id: String,
    key_hex: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AccountSecurityKeysDocument {
    current: String,
    keys: Vec<AccountSecurityKeyDocument>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DirectoryProvenanceKeyDocument {
    id: String,
    key_hex: String,
}
/// Opt-in native Directory sign-in. Both members are supplied together or not
/// at all; the composition mounts the Directory router only for an explicit
/// pair, so an unconfigured document keeps the previous surface exactly.
#[cfg_attr(
    not(feature = "directory-ldaps"),
    allow(
        dead_code,
        reason = "Decoded only to reject an unavailable feature in this build"
    )
)]
struct DirectoryConfiguration {
    profiles: std::path::PathBuf,
    provenance_keys: Vec<(String, [u8; 32])>,
}
/// Default-off native POS Stripe runtime. Each exact realm and its test
/// or live credentials are supplied only by the process environment; absence
/// of the enable flag keeps the previous surface unchanged. The unprefixed
/// `ERPX_POS_STRIPE_*` set remains the H004/Ezze realm; the
/// `ERPX_POS_STRIPE_H001_*` set mounts H001/Acme beside it.
struct PosStripeRuntimeConfig {
    holding: HoldingId,
    company: CompanyId,
    realm: erpx_pos_server::public::stripe::StripeRealm,
    secret_key: String,
    webhook_secret: String,
    live_secret_key: Option<String>,
    live_webhook_secret: Option<String>,
}
struct PosStripeRealmSpec {
    prefix: &'static str,
    secret_key: &'static str,
    webhook_secret: &'static str,
    live_secret_key: &'static str,
    live_webhook_secret: &'static str,
    holding_id: &'static str,
    company_id: &'static str,
    holding_slug: &'static str,
    company_slug: &'static str,
    origin: &'static str,
    account_country: &'static str,
    settlement_currency: &'static str,
}
fn pos_stripe_runtime_configs() -> Result<Vec<PosStripeRuntimeConfig>, &'static str> {
    if std::env::var("ERPX_POS_STRIPE_RUNTIME_ENABLED").ok().as_deref() != Some("true") {
        return Ok(Vec::new());
    }
    const INVALID: &str = "PRIVATE_API_POS_STRIPE_CONFIGURATION_INVALID";
    let specs = [
        PosStripeRealmSpec {
            prefix: "ERPX_POS_STRIPE_",
            secret_key: "POS_STRIPE_TEST_SECRET_KEY",
            webhook_secret: "POS_STRIPE_TEST_WEBHOOK_SECRET",
            live_secret_key: "POS_STRIPE_LIVE_SECRET_KEY",
            live_webhook_secret: "POS_STRIPE_LIVE_WEBHOOK_SECRET",
            holding_id: "h004",
            company_id: "ezze-co",
            holding_slug: "ezze",
            company_slug: "ezze",
            origin: "https://ezze-dev.jesadakorn.com",
            account_country: "US",
            settlement_currency: "USD",
        },
        PosStripeRealmSpec {
            prefix: "ERPX_POS_STRIPE_H001_",
            secret_key: "POS_STRIPE_H001_TEST_SECRET_KEY",
            webhook_secret: "POS_STRIPE_H001_TEST_WEBHOOK_SECRET",
            live_secret_key: "POS_STRIPE_H001_LIVE_SECRET_KEY",
            live_webhook_secret: "POS_STRIPE_H001_LIVE_WEBHOOK_SECRET",
            holding_id: "h001",
            company_id: "acme-co",
            holding_slug: "acme",
            company_slug: "acme",
            origin: "https://acme.jesadakorn.com",
            account_country: "TH",
            settlement_currency: "THB",
        },
    ];
    let mut configs = Vec::new();
    for spec in specs {
        let read = |suffix: &str| {
            std::env::var(format!("{}{suffix}", spec.prefix))
                .ok()
                .filter(|value| !value.is_empty())
                .ok_or(INVALID)
        };
        // A realm mounts only when its holding is selected; a selected realm
        // must then be complete and exact, as before.
        if std::env::var(format!("{}HOLDING_ID", spec.prefix))
            .ok()
            .filter(|value| !value.is_empty())
            .is_none()
        {
            continue;
        }
        let holding = HoldingId::new(&read("HOLDING_ID")?).map_err(|_| INVALID)?;
        let company = CompanyId::new(&read("COMPANY_ID")?).map_err(|_| INVALID)?;
        let realm = erpx_pos_server::public::stripe::StripeRealm {
            holding_id: holding.as_str().to_owned(),
            holding_slug: read("HOLDING_SLUG")?,
            company_id: company.as_str().to_owned(),
            company_slug: read("COMPANY_SLUG")?,
            origin: read("ORIGIN")?,
            account_country: read("ACCOUNT_COUNTRY")?,
            settlement_currency: read("SETTLEMENT_CURRENCY")?,
        };
        if holding.as_str() != spec.holding_id
            || company.as_str() != spec.company_id
            || realm.holding_slug != spec.holding_slug
            || realm.company_slug != spec.company_slug
            || realm.origin != spec.origin
            || realm.account_country != spec.account_country
            || realm.settlement_currency != spec.settlement_currency
        {
            return Err(INVALID);
        }
        realm.validate().map_err(|_| INVALID)?;
        let read_optional = |name: &str| {
            std::env::var(name).ok().filter(|value| !value.is_empty())
        };
        let test_secret_key = read_optional(spec.secret_key);
        let test_webhook_secret = read_optional(spec.webhook_secret);
        let live_secret_key = read_optional(spec.live_secret_key);
        let live_webhook_secret = read_optional(spec.live_webhook_secret);
        let (secret_key, webhook_secret) = match (test_secret_key, test_webhook_secret) {
            (Some(secret), Some(webhook)) => (secret, webhook),
            (None, None) => match (&live_secret_key, &live_webhook_secret) {
                (Some(secret), Some(webhook)) => (secret.clone(), webhook.clone()),
                _ => return Err(INVALID),
            },
            _ => return Err(INVALID),
        };
        configs.push(PosStripeRuntimeConfig {
            holding,
            company,
            realm,
            secret_key,
            webhook_secret,
            live_secret_key,
            live_webhook_secret,
        });
    }
    if configs.is_empty() {
        return Err(INVALID);
    }
    Ok(configs)
}
/// Opt-in native Talent requisition transport (`ERPX_NATIVE_TALENT_CONFIG`),
/// mirroring the Executive reads configuration: absence keeps the requisition
/// routes unmounted (the retained TypeScript reader stays in use); a present
/// value must be exact or assembly fails closed.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NativeTalentHoldingDocument {
    origin: String,
    holding_slug: String,
    holding_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NativeTalentConfigurationDocument {
    private_base_url: String,
    timeout_ms: u64,
    holdings: Vec<NativeTalentHoldingDocument>,
}
struct NativeTalentHolding {
    host: String,
    holding_slug: String,
    holding: HoldingId,
}
fn native_talent_holdings() -> Result<Vec<NativeTalentHolding>, &'static str> {
    const INVALID: &str = "PRIVATE_API_TALENT_CONFIGURATION_INVALID";
    let raw = match std::env::var("ERPX_NATIVE_TALENT_CONFIG") {
        Ok(raw) => raw,
        Err(std::env::VarError::NotPresent) => return Ok(Vec::new()),
        Err(_) => return Err(INVALID),
    };
    let doc: NativeTalentConfigurationDocument =
        serde_json::from_str(&raw).map_err(|_| INVALID)?;
    if !(250..=30_000).contains(&doc.timeout_ms)
        || doc.holdings.is_empty()
        || doc.holdings.len() > 64
    {
        return Err(INVALID);
    }
    let base = url::Url::parse(&doc.private_base_url).map_err(|_| INVALID)?;
    let port = base.port().ok_or(INVALID)?;
    if base.scheme() != "http"
        || !base.username().is_empty()
        || base.password().is_some()
        || matches!(port, 3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080)
        || (3200..=3299).contains(&port)
    {
        return Err(INVALID);
    }
    let base_origin = match base.host_str() {
        Some("127.0.0.1") => format!("http://127.0.0.1:{port}"),
        Some("::1") => format!("http://[::1]:{port}"),
        _ => return Err(INVALID),
    };
    if base_origin != doc.private_base_url {
        return Err(INVALID);
    }
    let mut hosts = BTreeSet::new();
    let mut slugs = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut holdings = Vec::new();
    for holding in doc.holdings {
        let origin = url::Url::parse(&holding.origin).map_err(|_| INVALID)?;
        let host = origin.host_str().ok_or(INVALID)?;
        if origin.scheme() != "https"
            || origin.port().is_some()
            || !origin.username().is_empty()
            || origin.password().is_some()
            || format!("https://{host}") != holding.origin
            || holding.holding_slug.is_empty()
            || holding.holding_slug.len() > 128
            || !holding.holding_slug.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'
            })
            || !hosts.insert(host.to_owned())
            || !slugs.insert(holding.holding_slug.clone())
        {
            return Err(INVALID);
        }
        let holding_id = HoldingId::new(&holding.holding_id).map_err(|_| INVALID)?;
        if !ids.insert(holding_id.clone()) {
            return Err(INVALID);
        }
        holdings.push(NativeTalentHolding {
            host: host.to_owned(),
            holding_slug: holding.holding_slug,
            holding: holding_id,
        });
    }
    Ok(holdings)
}
/// Opt-in native PMS refund-context transport
/// (`ERPX_NATIVE_PMS_REFUND_CONTEXT_CONFIG`), mirroring the Talent
/// configuration above: absence keeps the refund-context routes unmounted
/// (the retained TypeScript reader stays in use); a present value must be
/// exact or assembly fails closed.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NativePmsRefundContextHoldingDocument {
    origin: String,
    holding_slug: String,
    holding_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NativePmsRefundContextConfigurationDocument {
    private_base_url: String,
    timeout_ms: u64,
    holdings: Vec<NativePmsRefundContextHoldingDocument>,
}
struct NativePmsRefundContextHolding {
    host: String,
    holding_slug: String,
    holding: HoldingId,
}
fn native_pms_refund_context_holdings() -> Result<Vec<NativePmsRefundContextHolding>, &'static str> {
    const INVALID: &str = "PRIVATE_API_PMS_REFUND_CONTEXT_CONFIGURATION_INVALID";
    let raw = match std::env::var("ERPX_NATIVE_PMS_REFUND_CONTEXT_CONFIG") {
        Ok(raw) => raw,
        Err(std::env::VarError::NotPresent) => return Ok(Vec::new()),
        Err(_) => return Err(INVALID),
    };
    let doc: NativePmsRefundContextConfigurationDocument =
        serde_json::from_str(&raw).map_err(|_| INVALID)?;
    if !(250..=30_000).contains(&doc.timeout_ms)
        || doc.holdings.is_empty()
        || doc.holdings.len() > 64
    {
        return Err(INVALID);
    }
    let base = url::Url::parse(&doc.private_base_url).map_err(|_| INVALID)?;
    let port = base.port().ok_or(INVALID)?;
    if base.scheme() != "http"
        || !base.username().is_empty()
        || base.password().is_some()
        || matches!(port, 3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080)
        || (3200..=3299).contains(&port)
    {
        return Err(INVALID);
    }
    let base_origin = match base.host_str() {
        Some("127.0.0.1") => format!("http://127.0.0.1:{port}"),
        Some("::1") => format!("http://[::1]:{port}"),
        _ => return Err(INVALID),
    };
    if base_origin != doc.private_base_url {
        return Err(INVALID);
    }
    let mut hosts = BTreeSet::new();
    let mut slugs = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut holdings = Vec::new();
    for holding in doc.holdings {
        let origin = url::Url::parse(&holding.origin).map_err(|_| INVALID)?;
        let host = origin.host_str().ok_or(INVALID)?;
        if origin.scheme() != "https"
            || origin.port().is_some()
            || !origin.username().is_empty()
            || origin.password().is_some()
            || format!("https://{host}") != holding.origin
            || holding.holding_slug.is_empty()
            || holding.holding_slug.len() > 128
            || !holding.holding_slug.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'
            })
            || !hosts.insert(host.to_owned())
            || !slugs.insert(holding.holding_slug.clone())
        {
            return Err(INVALID);
        }
        let holding_id = HoldingId::new(&holding.holding_id).map_err(|_| INVALID)?;
        if !ids.insert(holding_id.clone()) {
            return Err(INVALID);
        }
        holdings.push(NativePmsRefundContextHolding {
            host: host.to_owned(),
            holding_slug: holding.holding_slug,
            holding: holding_id,
        });
    }
    Ok(holdings)
}
/// Opt-in native Account profile transport (`ERPX_NATIVE_ACCOUNT_PROFILE_CONFIG`),
/// mirroring the Talent configuration above: absence keeps the profile routes
/// for this Holding unmounted (the retained TypeScript reader stays in use);
/// a present value must be exact or assembly fails closed. The published
/// document is the single-Holding shape the TypeScript adapters validate
/// (`privateBaseUrl`, `host`, `holdingSlug`, `timeoutMs`), so the Talent
/// holdings-vector validation is adapted to that one Holding.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NativeAccountProfileConfigurationDocument {
    private_base_url: String,
    host: String,
    holding_slug: String,
    timeout_ms: u64,
}
#[allow(
    dead_code,
    reason = "Parsed fail-closed at assembly; host/slug gate wiring is lead-pending"
)]
struct NativeAccountProfileConfiguration {
    host: String,
    holding_slug: String,
}
fn native_account_profile_configuration(
) -> Result<Option<NativeAccountProfileConfiguration>, &'static str> {
    const INVALID: &str = "PRIVATE_API_ACCOUNT_PROFILE_CONFIGURATION_INVALID";
    let raw = match std::env::var("ERPX_NATIVE_ACCOUNT_PROFILE_CONFIG") {
        Ok(raw) => raw,
        Err(std::env::VarError::NotPresent) => return Ok(None),
        Err(_) => return Err(INVALID),
    };
    let doc: NativeAccountProfileConfigurationDocument =
        serde_json::from_str(&raw).map_err(|_| INVALID)?;
    if !(250..=30_000).contains(&doc.timeout_ms) {
        return Err(INVALID);
    }
    let base = url::Url::parse(&doc.private_base_url).map_err(|_| INVALID)?;
    let port = base.port().ok_or(INVALID)?;
    if base.scheme() != "http"
        || !base.username().is_empty()
        || base.password().is_some()
        || matches!(port, 3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080)
        || (3200..=3299).contains(&port)
    {
        return Err(INVALID);
    }
    let base_origin = match base.host_str() {
        Some("127.0.0.1") => format!("http://127.0.0.1:{port}"),
        Some("::1") => format!("http://[::1]:{port}"),
        _ => return Err(INVALID),
    };
    if base_origin != doc.private_base_url {
        return Err(INVALID);
    }
    let origin = url::Url::parse(&format!("https://{}", doc.host)).map_err(|_| INVALID)?;
    if origin.host_str() != Some(doc.host.as_str())
        || origin.port().is_some()
        || !origin.username().is_empty()
        || origin.password().is_some()
        || origin.path() != "/"
        || doc.holding_slug.is_empty()
        || doc.holding_slug.len() > 128
        || !doc.holding_slug.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'
        })
    {
        return Err(INVALID);
    }
    Ok(Some(NativeAccountProfileConfiguration {
        host: doc.host,
        holding_slug: doc.holding_slug,
    }))
}
/// Opt-in native Marketing public-submission transport
/// (`ERPX_NATIVE_MARKETING_PUBLIC_CONFIG`), mirroring the Talent
/// configuration above: absence keeps the public-submission routes
/// unmounted (the retained TypeScript reader stays in use); a present
/// value must be exact or assembly fails closed. The document shape is
/// the one the TypeScript adapter validates (`privateBaseUrl`,
/// `timeoutMs`, `holdings` with `origin`/`holdingSlug`/`holdingId`/
/// `companyId`), so the Talent holdings-vector validation is adapted
/// with the additional exact `companyId` per Holding.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NativeMarketingPublicHoldingDocument {
    origin: String,
    holding_slug: String,
    holding_id: String,
    company_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NativeMarketingPublicConfigurationDocument {
    private_base_url: String,
    timeout_ms: u64,
    holdings: Vec<NativeMarketingPublicHoldingDocument>,
}
struct NativeMarketingPublicHolding {
    host: String,
    holding_slug: String,
    holding: HoldingId,
    company: CompanyId,
}
fn native_marketing_public_holdings() -> Result<Vec<NativeMarketingPublicHolding>, &'static str> {
    const INVALID: &str = "PRIVATE_API_MARKETING_PUBLIC_CONFIGURATION_INVALID";
    let raw = match std::env::var("ERPX_NATIVE_MARKETING_PUBLIC_CONFIG") {
        Ok(raw) => raw,
        Err(std::env::VarError::NotPresent) => return Ok(Vec::new()),
        Err(_) => return Err(INVALID),
    };
    let doc: NativeMarketingPublicConfigurationDocument =
        serde_json::from_str(&raw).map_err(|_| INVALID)?;
    if !(250..=30_000).contains(&doc.timeout_ms)
        || doc.holdings.is_empty()
        || doc.holdings.len() > 64
    {
        return Err(INVALID);
    }
    let base = url::Url::parse(&doc.private_base_url).map_err(|_| INVALID)?;
    let port = base.port().ok_or(INVALID)?;
    if base.scheme() != "http"
        || !base.username().is_empty()
        || base.password().is_some()
        || matches!(port, 3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080)
        || (3200..=3299).contains(&port)
    {
        return Err(INVALID);
    }
    let base_origin = match base.host_str() {
        Some("127.0.0.1") => format!("http://127.0.0.1:{port}"),
        Some("::1") => format!("http://[::1]:{port}"),
        _ => return Err(INVALID),
    };
    if base_origin != doc.private_base_url {
        return Err(INVALID);
    }
    let mut hosts = BTreeSet::new();
    let mut slugs = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut companies = BTreeSet::new();
    let mut holdings = Vec::new();
    for holding in doc.holdings {
        let origin = url::Url::parse(&holding.origin).map_err(|_| INVALID)?;
        let host = origin.host_str().ok_or(INVALID)?;
        if origin.scheme() != "https"
            || origin.port().is_some()
            || !origin.username().is_empty()
            || origin.password().is_some()
            || format!("https://{host}") != holding.origin
            || holding.holding_slug.is_empty()
            || holding.holding_slug.len() > 128
            || !holding.holding_slug.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'
            })
            || !hosts.insert(host.to_owned())
            || !slugs.insert(holding.holding_slug.clone())
        {
            return Err(INVALID);
        }
        let holding_id = HoldingId::new(&holding.holding_id).map_err(|_| INVALID)?;
        let company = CompanyId::new(&holding.company_id).map_err(|_| INVALID)?;
        if !ids.insert(holding_id.clone()) || !companies.insert(company.clone()) {
            return Err(INVALID);
        }
        holdings.push(NativeMarketingPublicHolding {
            host: host.to_owned(),
            holding_slug: holding.holding_slug,
            holding: holding_id,
            company,
        });
    }
    Ok(holdings)
}
/// Opt-in native Customer Portal transport
/// (`ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG`), mirroring the Talent
/// configuration above: absence keeps the customer-portal routes unmounted;
/// a present value must be exact or assembly fails closed. The document
/// shape is the one the TypeScript portal route/page validate
/// (`privateBaseUrl`, `timeoutMs`, and either `holdings` with
/// `origin`/`holdingSlug`/`holdingId` or a single `host`/`holdingSlug`
/// without a Holding id), so both published shapes parse here.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NativeCustomerPortalHoldingDocument {
    origin: String,
    holding_slug: String,
    holding_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NativeCustomerPortalConfigurationDocument {
    private_base_url: String,
    timeout_ms: u64,
    #[serde(default)]
    holdings: Option<Vec<NativeCustomerPortalHoldingDocument>>,
    #[serde(default)]
    host: Option<String>,
    #[serde(default)]
    holding_slug: Option<String>,
}
struct NativeCustomerPortalHolding {
    host: String,
    holding_slug: String,
    holding: Option<HoldingId>,
}
fn native_customer_portal_holdings() -> Result<Vec<NativeCustomerPortalHolding>, &'static str> {
    const INVALID: &str = "PRIVATE_API_CUSTOMER_PORTAL_CONFIGURATION_INVALID";
    let raw = match std::env::var("ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG") {
        Ok(raw) => raw,
        Err(std::env::VarError::NotPresent) => return Ok(Vec::new()),
        Err(_) => return Err(INVALID),
    };
    let doc: NativeCustomerPortalConfigurationDocument =
        serde_json::from_str(&raw).map_err(|_| INVALID)?;
    if !(250..=30_000).contains(&doc.timeout_ms) {
        return Err(INVALID);
    }
    let base = url::Url::parse(&doc.private_base_url).map_err(|_| INVALID)?;
    let port = base.port().ok_or(INVALID)?;
    if base.scheme() != "http"
        || !base.username().is_empty()
        || base.password().is_some()
        || matches!(port, 3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080)
        || (3200..=3299).contains(&port)
    {
        return Err(INVALID);
    }
    let base_origin = match base.host_str() {
        Some("127.0.0.1") => format!("http://127.0.0.1:{port}"),
        Some("::1") => format!("http://[::1]:{port}"),
        _ => return Err(INVALID),
    };
    if base_origin != doc.private_base_url {
        return Err(INVALID);
    }
    let slug_valid = |slug: &str| {
        !slug.is_empty()
            && slug.len() <= 128
            && slug.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'
            })
    };
    if let Some(holdings) = doc.holdings {
        if doc.host.is_some() || doc.holding_slug.is_some() || holdings.is_empty() || holdings.len() > 64 {
            return Err(INVALID);
        }
        let mut hosts = BTreeSet::new();
        let mut slugs = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut parsed = Vec::new();
        for holding in holdings {
            let origin = url::Url::parse(&holding.origin).map_err(|_| INVALID)?;
            let host = origin.host_str().ok_or(INVALID)?;
            if origin.scheme() != "https"
                || origin.port().is_some()
                || !origin.username().is_empty()
                || origin.password().is_some()
                || format!("https://{host}") != holding.origin
                || !slug_valid(&holding.holding_slug)
                || !hosts.insert(host.to_owned())
                || !slugs.insert(holding.holding_slug.clone())
            {
                return Err(INVALID);
            }
            let holding_id = HoldingId::new(&holding.holding_id).map_err(|_| INVALID)?;
            if !ids.insert(holding_id.clone()) {
                return Err(INVALID);
            }
            parsed.push(NativeCustomerPortalHolding {
                host: host.to_owned(),
                holding_slug: holding.holding_slug,
                holding: Some(holding_id),
            });
        }
        return Ok(parsed);
    }
    let (Some(host), Some(slug)) = (doc.host, doc.holding_slug) else {
        return Err(INVALID);
    };
    if host.is_empty() || !slug_valid(&slug) {
        return Err(INVALID);
    }
    Ok(vec![NativeCustomerPortalHolding {
        host,
        holding_slug: slug,
        holding: None,
    }])
}
/// Opt-in native Legal Portal transport (`ERPX_NATIVE_LEGAL_PORTAL_CONFIG`),
/// mirroring the Customer Portal configuration above: absence keeps the
/// legal-portal list/quick-access routes unmounted; a present value must be
/// exact or assembly fails closed. The document shape is the one the
/// TypeScript portal bridge validates (`privateBaseUrl`, `timeoutMs`,
/// `holdings` with `origin`/`holdingSlug`/`holdingId`): host uniqueness is
/// the bridge's only cross-entry rule (the fixture repeats one slug/id
/// across product hosts), and an origin port is retained in the host exactly
/// as the bridge's `URL.host`, because the published development envelope
/// carries `:3443`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NativeLegalPortalHoldingDocument {
    origin: String,
    holding_slug: String,
    holding_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NativeLegalPortalConfigurationDocument {
    private_base_url: String,
    timeout_ms: u64,
    holdings: Vec<NativeLegalPortalHoldingDocument>,
}
struct NativeLegalPortalHolding {
    host: String,
    holding_slug: String,
    holding: HoldingId,
}
fn native_legal_portal_holdings() -> Result<Vec<NativeLegalPortalHolding>, &'static str> {
    const INVALID: &str = "PRIVATE_API_LEGAL_PORTAL_CONFIGURATION_INVALID";
    let raw = match std::env::var("ERPX_NATIVE_LEGAL_PORTAL_CONFIG") {
        Ok(raw) => raw,
        Err(std::env::VarError::NotPresent) => return Ok(Vec::new()),
        Err(_) => return Err(INVALID),
    };
    let doc: NativeLegalPortalConfigurationDocument =
        serde_json::from_str(&raw).map_err(|_| INVALID)?;
    if !(250..=30_000).contains(&doc.timeout_ms)
        || doc.holdings.is_empty()
        || doc.holdings.len() > 64
    {
        return Err(INVALID);
    }
    let base = url::Url::parse(&doc.private_base_url).map_err(|_| INVALID)?;
    let port = base.port().ok_or(INVALID)?;
    if base.scheme() != "http"
        || !base.username().is_empty()
        || base.password().is_some()
        || matches!(port, 3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080)
        || (3200..=3299).contains(&port)
    {
        return Err(INVALID);
    }
    let base_origin = match base.host_str() {
        Some("127.0.0.1") => format!("http://127.0.0.1:{port}"),
        Some("::1") => format!("http://[::1]:{port}"),
        _ => return Err(INVALID),
    };
    if base_origin != doc.private_base_url {
        return Err(INVALID);
    }
    let mut hosts = BTreeSet::new();
    let mut holdings = Vec::new();
    for holding in doc.holdings {
        let origin = url::Url::parse(&holding.origin).map_err(|_| INVALID)?;
        let host_name = origin.host_str().ok_or(INVALID)?;
        let host = match origin.port() {
            Some(port) => format!("{host_name}:{port}"),
            None => host_name.to_owned(),
        };
        if origin.scheme() != "https"
            || !origin.username().is_empty()
            || origin.password().is_some()
            || format!("https://{host}") != holding.origin
            || holding.holding_slug.is_empty()
            || holding.holding_slug.len() > 128
            || !holding.holding_slug.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'
            })
            || !hosts.insert(host.clone())
        {
            return Err(INVALID);
        }
        let holding_id = HoldingId::new(&holding.holding_id).map_err(|_| INVALID)?;
        holdings.push(NativeLegalPortalHolding {
            host,
            holding_slug: holding.holding_slug,
            holding: holding_id,
        });
    }
    Ok(holdings)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ConfigurationDocument {
    version: u8,
    mode: String,
    transport: String,
    #[serde(default)]
    environment: Option<String>,
    listen: String,
    account_host: String,
    require_email_verification: bool,
    password_workers: usize,
    maximum_requests: usize,
    request_timeout_ms: u64,
    control: DatabaseDocument,
    #[serde(default, rename = "controlRead")]
    control_read: Option<DatabaseDocument>,
    holdings: Vec<HoldingDocument>,
    #[serde(default)]
    product_origins: Vec<ProductOriginDocument>,
    #[serde(default)]
    finance_journal_reads: Vec<FinanceReadDocument>,
    #[serde(default)]
    pos_companies: Vec<FinanceReadDocument>,
    #[serde(default)]
    crm_companies: Vec<FinanceReadDocument>,
    #[serde(default)]
    operations_companies: Vec<FinanceReadDocument>,
    #[serde(default)]
    commerce_companies: Vec<FinanceReadDocument>,
    #[serde(default)]
    assets_companies: Vec<FinanceReadDocument>,
    #[serde(default)]
    platform_administration_companies: Vec<FinanceReadDocument>,
    #[serde(default)]
    platform_billing_forecast_holdings: Option<Vec<String>>,
    #[serde(default)]
    maintenance_companies: Vec<FinanceReadDocument>,
    #[serde(default)]
    finance_field_service_invoice_reads: Vec<String>,
    #[serde(default)]
    finance_field_service_invoice_posts: Vec<String>,
    #[serde(default)]
    finance_field_service_receipt_writes: Vec<String>,
    #[serde(default)]
    finance_journal_posts: Vec<String>,
    #[serde(default)]
    finance_field_service_journal_posts: Vec<String>,
    #[serde(default)]
    finance_journal_creates: Vec<String>,
    #[serde(default)]
    finance_journal_edits: Vec<String>,
    #[serde(default)]
    finance_journal_reversals: Vec<String>,
    #[serde(default)]
    support_ticket_writes: Vec<FinanceReadDocument>,
    #[serde(default)]
    support_incident_writes: Vec<FinanceReadDocument>,
    #[serde(default)]
    support_session_writes: Vec<FinanceReadDocument>,
    #[serde(default)]
    support_sla_writes: Vec<FinanceReadDocument>,
    #[serde(default)]
    support_evidence_writes: Vec<FinanceReadDocument>,
    #[serde(default)]
    field_service_reads: Vec<FinanceReadDocument>,
    #[serde(default)]
    inventory_availability_reads: Vec<FinanceReadDocument>,
    #[serde(default)]
    field_service_workspace_reads: Vec<String>,
    #[serde(default)]
    field_service_parts_posting_setups: Vec<String>,
    #[serde(default)]
    field_service_parts_prerequisites: Vec<String>,
    #[serde(default)]
    field_service_stock_setups: Vec<String>,
    #[serde(default)]
    field_service_initial_counts: Vec<FieldInitialCountDocument>,
    #[serde(default)]
    field_service_source_record_reads: Vec<FieldAttachmentDocument>,
    #[serde(default)]
    field_attachment_links: Vec<FieldAttachmentDocument>,
    #[serde(default)]
    field_attachment_binds: Vec<FieldAttachmentDocument>,
    #[serde(default)]
    field_files_providers: Option<serde_json::Value>,
    #[serde(default)]
    field_files_policy: Option<FieldFilesPolicyDocument>,
    #[serde(default)]
    field_service_work_reads: Vec<String>,
    #[serde(default)]
    field_service_detail_reads: Vec<String>,
    #[serde(default)]
    field_service_reservations: Vec<String>,
    #[serde(default)]
    field_service_issues: Vec<String>,
    #[serde(default)]
    field_service_requests: Vec<String>,
    #[serde(default)]
    field_service_order_creates: Vec<String>,
    #[serde(default)]
    field_service_visits: Vec<String>,
    #[serde(default)]
    field_service_visit_completions: Vec<String>,
    #[serde(default)]
    field_service_visit_recoveries: Vec<String>,
    #[serde(default)]
    field_service_order_cancellations: Vec<String>,
    #[serde(default)]
    field_service_billing_releases: Vec<String>,
    #[serde(default)]
    field_service_agreement_reviews: Vec<String>,
    #[serde(default)]
    field_service_agreement_creates: Vec<String>,
    #[serde(default)]
    account_bootstrap: bool,
    #[serde(default)]
    service_package_lifecycle: Option<ServicePackageDocument>,
    /// Opt-in native Platform Commercial package grant preview/apply. The
    /// mounted owner router shares the existing package review wire domain.
    #[serde(default)]
    commercial_package_grants: Option<CommercialPackageGrantsDocument>,
    #[serde(default)]
    account_security_keys: Option<AccountSecurityKeysDocument>,
    /// Absolute path to the private Directory credential profile file. Opt-in:
    /// neither this nor `directory_provenance_keys` is required, and the native
    /// Directory sign-in route stays unmounted unless both are present.
    #[serde(default)]
    directory_profiles: Option<String>,
    /// Explicit provenance ring keys for the same environment as `environment`.
    /// Opt-in and only read when `directory_profiles` is also present.
    #[serde(default)]
    directory_provenance_keys: Option<Vec<DirectoryProvenanceKeyDocument>>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Profile {
    OasisDemoStaging,
    Development,
    Production,
    Test,
}
/// A selected database is either a disposable leased development database or a
/// durable private production database. Both expose the same pool operations.
pub(crate) struct HoldingConfiguration {
    pub(crate) host: String,
    pub(crate) registration: ConfiguredAccountHolding,
    database: RuntimeDatabase,
    read_database: Option<RuntimeDatabase>,
    projection_database: Option<RuntimeDatabase>,
}
/// Only a bounded explicit parser can construct this configuration. Debug never
/// exposes database credentials, key material, cookies or private file contents.
pub struct DevelopmentApiConfiguration {
    profile: Profile,
    environment: String,
    listen: SocketAddr,
    policy: Arc<AccountPolicy>,
    password_workers: usize,
    maximum_requests: usize,
    request_timeout: Duration,
    holdings_registry: Arc<ConfiguredHoldingRegistry>,
    control: RuntimeDatabase,
    control_read: Option<RuntimeDatabase>,
    pub(crate) holdings: Vec<HoldingConfiguration>,
    products: Vec<ProductOrigin>,
    finance_journal_reads: BTreeMap<HoldingId, BTreeSet<CompanyId>>,
    pos_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>>,
    crm_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>>,
    operations_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>>,
    commerce_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>>,
    assets_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>>,
    platform_administration_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>>,
    platform_billing_forecast_holdings: Option<Vec<HoldingId>>,
    maintenance_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>>,
    finance_field_service_invoice_reads: BTreeSet<HoldingId>,
    finance_field_service_invoice_posts: BTreeSet<HoldingId>,
    finance_field_service_receipt_writes: BTreeSet<HoldingId>,
    finance_journal_posts: BTreeSet<HoldingId>,
    finance_field_service_journal_posts: BTreeSet<HoldingId>,
    finance_journal_creates: BTreeSet<HoldingId>,
    finance_journal_edits: BTreeSet<HoldingId>,
    finance_journal_reversals: BTreeSet<HoldingId>,
    support_ticket_writes: Vec<(HoldingId, CompanyId)>,
    support_incident_writes: Vec<(HoldingId, CompanyId)>,
    support_session_writes: Vec<(HoldingId, CompanyId)>,
    support_sla_writes: Vec<(HoldingId, CompanyId)>,
    support_evidence_writes: Vec<(HoldingId, CompanyId)>,
    field_service_reads: BTreeMap<HoldingId, BTreeSet<CompanyId>>,
    inventory_availability_reads: BTreeMap<HoldingId, BTreeSet<CompanyId>>,
    field_service_workspace_reads: BTreeSet<HoldingId>,
    field_service_parts_posting_setups: BTreeSet<HoldingId>,
    field_service_parts_prerequisites: BTreeSet<HoldingId>,
    field_service_stock_setups: BTreeSet<HoldingId>,
    field_service_initial_counts:
        BTreeMap<HoldingId, crate::service_initial_physical_stock::CountBindingFeatures>,
    field_service_source_record_reads:
        BTreeMap<HoldingId, crate::field_service_source_record::SourceRecordMode>,
    field_attachment_links: BTreeMap<HoldingId, bool>,
    field_attachment_binds: BTreeMap<HoldingId, bool>,
    #[cfg(feature = "files-scan-worker")]
    field_files_providers: Option<serde_json::Value>,
    #[cfg(feature = "files-scan-worker")]
    field_files_policy: crate::field_attachment_intake_http::FieldIntakePolicy,
    field_files_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>>,
    field_service_work_reads: BTreeSet<HoldingId>,
    field_service_detail_reads: BTreeSet<HoldingId>,
    field_service_reservations: BTreeSet<HoldingId>,
    field_service_issues: BTreeSet<HoldingId>,
    field_service_requests: BTreeSet<HoldingId>,
    field_service_order_creates: BTreeSet<HoldingId>,
    field_service_visits: BTreeSet<HoldingId>,
    field_service_visit_completions: BTreeSet<HoldingId>,
    field_service_visit_recoveries: BTreeSet<HoldingId>,
    field_service_order_cancellations: BTreeSet<HoldingId>,
    field_service_billing_releases: BTreeSet<HoldingId>,
    field_service_agreement_reviews: BTreeSet<HoldingId>,
    field_service_agreement_creates: BTreeSet<HoldingId>,
    account_bootstrap: bool,
    service_package_lifecycle: Option<ServicePackageConfiguration>,
    commercial_package_grants: Option<CommercialPackageGrantsConfiguration>,
    account_security_keys:
        Option<Arc<erpx_identity_access_server::public::account_security::AccountMfaKeyring>>,
    #[cfg_attr(
        not(feature = "directory-ldaps"),
        allow(dead_code, reason = "Only read by the opt-in Directory router")
    )]
    directory: Option<DirectoryConfiguration>,
}

impl DevelopmentApiConfiguration {
    /// Registered public product hosts, in configuration order.
    pub(crate) fn account_host(&self) -> &str {
        self.policy.account_host.as_str()
    }

    pub(crate) fn environment(&self) -> &str {
        &self.environment
    }

    pub(crate) fn product_hosts(&self) -> Vec<String> {
        self.policy
            .products
            .iter()
            .map(|product| product.host.clone())
            .collect()
    }

    /// First registered Company for a Holding across the explicit owner scopes.
    /// Used by lane mounts that need a Company identity for a per-Holding reader.
    pub(crate) fn account_policy(&self) -> Arc<AccountPolicy> {
        self.policy.clone()
    }

    pub(crate) fn configured_holdings(&self) -> Arc<ConfiguredHoldingRegistry> {
        self.holdings_registry.clone()
    }

    pub(crate) fn holding_company(&self, holding: &HoldingId) -> Option<String> {
        let maps = [
            &self.finance_journal_reads,
            &self.pos_companies,
            &self.crm_companies,
            &self.operations_companies,
            &self.commerce_companies,
            &self.assets_companies,
            &self.platform_administration_companies,
            &self.maintenance_companies,
        ];
        maps.iter().find_map(|map| {
            map.get(holding)
                .and_then(|companies| companies.iter().next())
                .map(|company| company.as_str().to_owned())
        })
    }
}
impl fmt::Debug for DevelopmentApiConfiguration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DevelopmentApiConfiguration([REDACTED])")
    }
}
/// The private production service is loopback-only behind Cloudflare Tunnel.
/// Unlike a disposable development port it may use the installed 3101 slot.
/// Deployment-owned onboarding capacity. Values are explicit positive integers;
/// an unset or invalid value uses the retained default instead of minting
/// unbounded limits.
fn onboarding_limit(name: &str, fallback: i64) -> i64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(fallback)
}

fn validate_private_production_address(address: &str) -> Result<SocketAddr, &'static str> {
    let address: SocketAddr = address
        .parse()
        .map_err(|_| "EXPLICIT_LOOPBACK_ADDRESS_REQUIRED")?;
    if !address.ip().is_loopback()
        || address.port() == 0
        || matches!(
            address.port(),
            3000 | 3001 | 3100 | 3103 | 5432 | 5433 | 5435 | 8080 | 3200..=3299
        )
    {
        return Err("PRIVATE_PRODUCTION_LOOPBACK_PORT_REQUIRED");
    }
    Ok(address)
}
/// Production databases are durable loopback PostgreSQL resources. No lease
/// token, socket, options or remote host may be selected by the document.
/// Disposable test databases only: the exact `erpx_test_<10 hex>` names and
/// `erpx_test_admin` role created by tests/support/runtime-env.ts. This profile
/// is never accepted by the development or production parsers.
fn test_database(url: &str) -> Result<RuntimeDatabase, &'static str> {
    let endpoint = url::Url::parse(url).map_err(|_| "EXACT_TEST_DATABASE_REQUIRED")?;
    let database = endpoint.path().trim_matches('/');
    let exact = database
        .strip_prefix("erpx_test_")
        .and_then(|rest| rest.split_once('_'))
        .is_some_and(|(token, slot)| {
            token.len() == 10
                && token.bytes().all(|b| b.is_ascii_hexdigit())
                && matches!(
                    slot,
                    "control_db"
                        | "control_read_db"
                        | "h001_db"
                        | "h001_read_db"
                        | "h002_db"
                        | "h002_read_db"
                        | "h003_db"
                        | "h003_read_db"
                )
        });
    if !matches!(endpoint.scheme(), "postgres" | "postgresql")
        || endpoint.host_str() != Some("127.0.0.1")
        || endpoint.port() != Some(5432)
        || endpoint.username() != "erpx_test_admin"
        || endpoint.password().is_none_or(str::is_empty)
        || !exact
        || endpoint.query().is_some()
        || endpoint.fragment().is_some()
    {
        return Err("EXACT_TEST_DATABASE_REQUIRED");
    }
    let configuration =
        DatabaseConfig::from_url(url).map_err(|_| "EXACT_TEST_DATABASE_REQUIRED")?;
    Ok(RuntimeDatabase::Durable {
        configuration,
        identity: (database.to_owned(), "erpx_test_admin".to_owned()),
    })
}
fn durable_database(url: &str) -> Result<RuntimeDatabase, &'static str> {
    let endpoint =
        url::Url::parse(url).map_err(|_| "EXACT_PRIVATE_PRODUCTION_DATABASE_REQUIRED")?;
    if !matches!(endpoint.scheme(), "postgres" | "postgresql")
        || endpoint.host_str() != Some("127.0.0.1")
        || endpoint.port() != Some(5432)
        || endpoint.username().is_empty()
        || endpoint.password().is_none_or(str::is_empty)
        || endpoint.path().trim_matches('/').is_empty()
        || endpoint.query().is_some()
        || endpoint.fragment().is_some()
    {
        return Err("EXACT_PRIVATE_PRODUCTION_DATABASE_REQUIRED");
    }
    let configuration =
        DatabaseConfig::from_url(url).map_err(|_| "EXACT_PRIVATE_PRODUCTION_DATABASE_REQUIRED")?;
    let identity = (
        endpoint.path().trim_matches('/').to_owned(),
        endpoint.username().to_owned(),
    );
    Ok(RuntimeDatabase::Durable {
        configuration,
        identity,
    })
}
fn browser_development_database(url: &str) -> Result<RuntimeDatabase, &'static str> {
    let run = std::env::var("ERPX_BROWSER_SIMULATION_RUN_ID")
        .map_err(|_| "EXACT_BROWSER_DATABASE_RUN_REQUIRED")?;
    if run.len() != 12
        || !run
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return Err("EXACT_BROWSER_DATABASE_RUN_REQUIRED");
    }
    let endpoint = url::Url::parse(url).map_err(|_| "EXACT_BROWSER_DATABASE_REQUIRED")?;
    let database = endpoint.path().trim_matches('/');
    let prefix = format!("erpx_browser_{run}_");
    let suffix = database
        .strip_prefix(&prefix)
        .ok_or("EXACT_BROWSER_DATABASE_REQUIRED")?;
    let exact = matches!(
        suffix,
        "control_db"
            | "control_read_db"
            | "h001_db"
            | "h001_read_db"
            | "h002_db"
            | "h002_read_db"
            | "h003_db"
            | "h003_read_db"
    );
    if !matches!(endpoint.scheme(), "postgres" | "postgresql")
        || endpoint.host_str() != Some("127.0.0.1")
        || endpoint.port() != Some(5432)
        || endpoint.username() != "erpx_test_admin"
        || endpoint.password().is_none_or(str::is_empty)
        || !exact
        || endpoint.query().is_some()
        || endpoint.fragment().is_some()
    {
        return Err("EXACT_BROWSER_DATABASE_REQUIRED");
    }
    let configuration =
        DatabaseConfig::from_url(url).map_err(|_| "EXACT_BROWSER_DATABASE_REQUIRED")?;
    Ok(RuntimeDatabase::Durable {
        configuration,
        identity: (database.to_owned(), "erpx_test_admin".to_owned()),
    })
}

fn direct_development_database(url: &str) -> Result<RuntimeDatabase, &'static str> {
    let endpoint = url::Url::parse(url).map_err(|_| "EXACT_DEVELOPMENT_DATABASE_REQUIRED")?;
    let database = endpoint.path().trim_matches('/');
    let expected_role = format!("{database}_app");
    let expected_read_jobs = format!("{database}_jobs");
    let role = endpoint.username();
    let role_allowed = role == expected_role
        || (database.ends_with("_read") && role == expected_read_jobs);
    let exact_database = matches!(
        database,
        "erpx_dev_control"
            | "erpx_dev_control_read"
            | "erpx_dev_h001_write"
            | "erpx_dev_h001_read"
            | "erpx_dev_h002_write"
            | "erpx_dev_h002_read"
            | "erpx_dev_h003_write"
            | "erpx_dev_h003_read"
            | "erpx_dev_h004_write"
            | "erpx_dev_h004_read"
    );
    if !matches!(endpoint.scheme(), "postgres" | "postgresql")
        || endpoint.host_str() != Some("127.0.0.1")
        || endpoint.port() != Some(5432)
        || !role_allowed
        || endpoint.password().is_none_or(str::is_empty)
        || !exact_database
        || endpoint.query().is_some()
        || endpoint.fragment().is_some()
    {
        return Err("EXACT_DEVELOPMENT_DATABASE_REQUIRED");
    }
    let configuration =
        DatabaseConfig::from_url(url).map_err(|_| "EXACT_DEVELOPMENT_DATABASE_REQUIRED")?;
    Ok(RuntimeDatabase::Durable {
        configuration,
        identity: (database.to_owned(), role.to_owned()),
    })
}
const OASIS_DEMO_ACCOUNT_HOST: &str = "account-oasisdreamhouse-demo.jesadakorn.com";
const OASIS_DEMO_HOLDING_HOST: &str = "oasisdreamhouse-demo.jesadakorn.com";
const OASIS_DEMO_INERT_HOST: &str = "oasisdreamhouse-demo-internal.invalid";

/// Composition backend for the native Account profile/preferences command.
///
/// It resolves no identity, opens no second transaction and holds no business
/// rule: it opens exactly one serializable Control transaction per command and
/// delegates the whole command - session authority, the user-row lock, CAS on
/// name and version, the preference and user-name writes, the deferred
/// constraint flush and the second authorization - to the owner's
/// `save_account_profile`. A persistence fault inside that unit is reported as
/// the owner's `ACCOUNT_PREFERENCES_FAILED` so a declared deferred failure
/// keeps the retired TypeScript 500 instead of a transport 503.
pub struct AccountProfileCommandBackend {
    control: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl AccountProfileCommandBackend {
    pub fn new(control: DatabasePool, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self { control, clock }
    }
}

impl AccountProfileCommandPort for AccountProfileCommandBackend {
    fn save<'a>(
        &'a self,
        actor: CommandActor,
        input: AccountProfileCommandInput,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<AccountProfile, BusinessError>> + Send + 'a>>
    {
        let control = self.control.clone();
        let clock = self.clock.clone();
        Box::pin(async move {
            let now = clock.now().get();
            PgUnitOfWork::new(control)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let input = input.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        save_account_profile(&mut *connection, actor, input, now, move || {
                            clock.now().get()
                        })
                        .await
                        .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => BusinessError::new(
                        FailureKind::Unavailable,
                        "ACCOUNT_PREFERENCES_FAILED",
                        "Your account settings could not be saved.",
                    ),
                })
        })
    }
}

fn session_preference_persistence() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SESSION_PREFERENCE_PERSISTENCE",
        "Your personal shortcuts could not be saved.",
    )
}

fn session_preference_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => session_preference_persistence(),
    }
}

/// Composition backend for the native private-session quick-access preference
/// command.
///
/// The retired TypeScript path opened its own Control transaction, took
/// `LOCK TABLE session IN EXCLUSIVE MODE` and then delegated the preference
/// write back to Rust over HTTP, so the write needed a conflicting lock on
/// relations the caller already held and aborted. This backend opens exactly
/// one serializable Control transaction per command and delegates the whole
/// command - the table locks, the session authority, the preference read or
/// write, the deferred constraint flush and the second authorization - to the
/// owning Rust ports. It resolves no identity, opens no second transaction and
/// holds no business rule.
pub struct PrivateSessionPreferencesBackend {
    control: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl PrivateSessionPreferencesBackend {
    pub fn new(control: DatabasePool, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self { control, clock }
    }
}

impl SessionPreferenceCommandPort for PrivateSessionPreferencesBackend {
    fn execute<'a>(
        &'a self,
        actor: SessionPreferenceActor,
        command: SessionPreferenceCommand,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<SessionPreferenceResult, BusinessError>>
                + Send
                + 'a,
        >,
    > {
        let control = self.control.clone();
        let clock = self.clock.clone();
        Box::pin(async move {
            let now = clock.now().get();
            PgUnitOfWork::new(control)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let command = command.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        let moment = move || clock.now().get();
                        for statement in [
                            "SET LOCAL lock_timeout='5s'",
                            "LOCK TABLE session IN EXCLUSIVE MODE",
                            "LOCK TABLE sso_session_bindings IN SHARE MODE",
                            "LOCK TABLE quick_access_preferences,quick_access_preference_receipts IN SHARE ROW EXCLUSIVE MODE",
                        ] {
                            sqlx::query(statement)
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| session_preference_persistence())?;
                        }
                        assert_session_preference_authority(&mut *connection, &actor, moment())
                            .await
                            .map_err(PgTransactionError::Business)?;
                        let saved = match command {
                            SessionPreferenceCommand::Read(scope) => read_quick_access(
                                &mut *connection,
                                &actor.user_id,
                                &scope.surface,
                                &scope.context_key,
                            )
                            .await
                            .map_err(session_preference_business)?,
                            SessionPreferenceCommand::Save(scope, change) => {
                                save_quick_access(
                                    &mut *connection,
                                    &SaveQuickAccessInput {
                                        user_id: actor.user_id.clone(),
                                        surface: scope.surface,
                                        context_key: scope.context_key,
                                        pinned_ids: change.pinned_ids,
                                        expected_version: change.expected_version,
                                        available_ids: scope.available_ids,
                                        request_key: change.request_key,
                                    },
                                    now,
                                )
                                .await
                                .map_err(session_preference_business)?
                            }
                        };
                        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| session_preference_persistence())?;
                        assert_session_preference_authority(&mut *connection, &actor, moment())
                            .await
                            .map_err(PgTransactionError::Business)?;
                        Ok(SessionPreferenceResult {
                            pinned_ids: saved.pinned_ids,
                            version: saved.version,
                        })
                    })
                })
                .await
                .map_err(session_preference_business)
        })
    }
}

fn check_oasis_database(
    database: &RuntimeDatabase,
    scope: &str,
    access: &str,
) -> Result<(), &'static str> {
    let expected = format!("erpx_stage_oasis_demo_{scope}");
    match database {
        RuntimeDatabase::Durable { identity: (name, role), .. }
            if name == &expected && role == &format!("{expected}_{access}") => Ok(()),
        _ => Err("EXACT_OASIS_DEMO_DATABASE_REQUIRED"),
    }
}

fn runtime_database(
    document: &DatabaseDocument,
    profile: Profile,
    development_error: &'static str,
) -> Result<RuntimeDatabase, &'static str> {
    match profile {
        Profile::Development => {
            if document.browser {
                if document.direct || document.lease_token.is_some() {
                    return Err("DEVELOPMENT_DATABASE_SELECTION_CONFLICT");
                }
                return browser_development_database(&document.url);
            }
            if document.direct {
                if document.lease_token.is_some() {
                    return Err("DEVELOPMENT_DATABASE_SELECTION_CONFLICT");
                }
                return direct_development_database(&document.url);
            }
            let token = document.lease_token.as_deref().ok_or(development_error)?;
            LeasedDevelopmentDatabase::parse(&document.url, token)
                .map(RuntimeDatabase::Leased)
                .map_err(|_| development_error)
        }
        Profile::Test => {
            if document.lease_token.is_some() || document.direct || document.browser {
                return Err("EXACT_TEST_DATABASE_REQUIRED");
            }
            test_database(&document.url)
        }
        Profile::OasisDemoStaging => {
            if document.lease_token.is_some() || document.direct || document.browser {
                return Err("EXACT_OASIS_DEMO_DATABASE_REQUIRED");
            }
            durable_database(&document.url).map_err(|_| "EXACT_OASIS_DEMO_DATABASE_REQUIRED")
        }
        Profile::Production => {
            if document.lease_token.is_some() || document.direct || document.browser {
                return Err("PRODUCTION_API_LEASE_TOKEN_FORBIDDEN");
            }
            durable_database(&document.url)
        }
    }
}
fn control_read_aliases_control(
    control: &DatabaseDocument,
    read: Option<&DatabaseDocument>,
) -> bool {
    read.is_some_and(|read| read.url == control.url)
}
impl DevelopmentApiConfiguration {
    /// Explicit disposable development configuration. Production labels are
    /// rejected here; use `parse_production` for the private production runtime.
    pub fn parse(json: &str) -> Result<Self, &'static str> {
        Self::parse_profile(json, Profile::Development)
    }
    /// Explicit durable private production configuration. It accepts no lease
    /// tokens, requires real Account security keys, email verification, a real
    /// package lifecycle secret and a loopback listener.
    pub fn parse_production(json: &str) -> Result<Self, &'static str> {
        Self::parse_profile(json, Profile::Production)
    }
    /// Disposable integration-test configuration. It accepts only the exact
    /// `erpx_test_<10 hex>` databases created by the local test harness.
    pub fn parse_test(json: &str) -> Result<Self, &'static str> {
        Self::parse_profile(json, Profile::Test)
    }
    fn parse_profile(json: &str, profile: Profile) -> Result<Self, &'static str> {
        if json.len() > 32 * 1024 {
            return Err("PRIVATE_API_CONFIGURATION_INVALID");
        }
        let doc: ConfigurationDocument =
            serde_json::from_str(json).map_err(|_| "PRIVATE_API_CONFIGURATION_INVALID")?;
        #[cfg(not(feature = "finance-field-write"))]
        if !doc.finance_journal_posts.is_empty()
            || !doc.finance_field_service_journal_posts.is_empty()
            || !doc.finance_journal_creates.is_empty()
            || !doc.finance_journal_edits.is_empty()
            || !doc.finance_journal_reversals.is_empty()
        {
            return Err("PRIVATE_API_FINANCE_CONFIGURATION_INVALID");
        }
        let environment = match (profile, doc.environment.as_deref()) {
            (Profile::Development, None | Some("development")) => "development".to_owned(),
            (Profile::OasisDemoStaging, Some("staging")) => "staging".to_owned(),
            (Profile::Production, Some("production")) => "production".to_owned(),
            (Profile::Test, Some("development")) => "development".to_owned(),
            _ => return Err("PRIVATE_API_ENVIRONMENT_INVALID"),
        };
        let expected_mode = match profile {
            Profile::OasisDemoStaging => "oasis-demo-staging",
            Profile::Development => "development",
            Profile::Production => "production",
            Profile::Test => "test",
        };
        let contributor = doc.account_host == "account.erpx.localhost:3443";
        let browser_loopback = doc.account_host.ends_with(".erpxbrowser.test:3102")
            || doc.account_host.ends_with(".erpxbrowser.test:3103");
        if doc.version != 1
            || doc.mode != expected_mode
            || doc.transport != "direct-loopback"
            || if profile == Profile::Test {
                !(1..=3).contains(&doc.holdings.len())
            } else if profile == Profile::Development {
                !(2..=4).contains(&doc.holdings.len())
            } else {
                !(2..=3).contains(&doc.holdings.len())
            }
            || (contributor || browser_loopback) && doc.holdings.len() != 3
            || !(1..=8).contains(&doc.password_workers)
            || !(1..=64).contains(&doc.maximum_requests)
            || !(250..=60_000).contains(&doc.request_timeout_ms)
        {
            return Err(match profile {
                Profile::Development => "EXPLICIT_LEASED_DEVELOPMENT_API_REQUIRED",
                Profile::Production => "EXPLICIT_PRIVATE_PRODUCTION_API_REQUIRED",
                Profile::Test => "EXPLICIT_TEST_API_REQUIRED",
                Profile::OasisDemoStaging => "EXPLICIT_OASIS_DEMO_STAGING_REQUIRED",
            });
        }
        if profile == Profile::Production
            && (doc.account_bootstrap
                || !doc.require_email_verification
                || doc.account_security_keys.is_none()
                || doc.service_package_lifecycle.is_none())
        {
            return Err("PRODUCTION_API_SECURITY_CONFIGURATION_REQUIRED");
        }
        if profile == Profile::OasisDemoStaging
            && (doc.account_host != OASIS_DEMO_ACCOUNT_HOST
                || doc.holdings.len() != 2
                || !doc.account_bootstrap
                || !doc.require_email_verification
                || doc.account_security_keys.is_none())
        {
            return Err("EXACT_OASIS_DEMO_STAGING_CONFIGURATION_REQUIRED");
        }
        // Finance production composition is mounted with the production
        // environment and same-transaction release gates, never with
        // development semantics (see finance_composition_environment).
        let listen = match profile {
            Profile::Development => validate_foundation_address(&doc.listen)
                .map_err(|_| "DISPOSABLE_PRIVATE_API_PORT_REQUIRED")?,
            Profile::OasisDemoStaging => {
                if doc.listen != "127.0.0.1:3382" {
                    return Err("EXACT_OASIS_DEMO_LISTENER_REQUIRED");
                }
                std::net::SocketAddr::from(([127, 0, 0, 1], 3382))
            }
            Profile::Production => validate_private_production_address(&doc.listen)?,
            Profile::Test => validate_foundation_address(&doc.listen)
                .map_err(|_| "DISPOSABLE_TEST_API_PORT_REQUIRED")?,
        };
        let control =
            runtime_database(&doc.control, profile, "EXACT_LEASED_API_DATABASE_REQUIRED")?;
        let control_read = doc
            .control_read
            .as_ref()
            .map(|document| {
                runtime_database(document, profile, "EXACT_LEASED_API_DATABASE_REQUIRED")
            })
            .transpose()?;
        if control_read_aliases_control(&doc.control, doc.control_read.as_ref()) {
            return Err("PRIVATE_API_CONTROL_READ_CONFIGURATION_INVALID");
        }
        if profile == Profile::OasisDemoStaging {
            check_oasis_database(&control, "control", "app")?;
            if let Some(read) = &control_read {
                check_oasis_database(read, "control", "read")?;
            }
        }
        let mut tokens = BTreeSet::new();
        if let Some(token) = &doc.control.lease_token {
            tokens.insert(token.clone());
        }
        let mut urls = BTreeSet::from([doc.control.url.clone()]);
        let mut ids = BTreeSet::new();
        let mut slugs = BTreeSet::new();
        let mut hosts = BTreeSet::from([doc.account_host.clone()]);
        let mut writes = BTreeSet::new();
        let mut holdings = Vec::new();
        let origin_scheme = if browser_loopback { "http" } else { "https" };
        let mut origins = Vec::new();
        for h in doc.holdings {
            let holding_id =
                HoldingId::new(&h.holding_id).map_err(|_| "PRIVATE_API_HOLDING_INVALID")?;
            let database =
                runtime_database(&h.database, profile, "EXACT_LEASED_API_DATABASE_REQUIRED")?;
            if !ids.insert(h.holding_id.clone())
                || !slugs.insert(h.slug.clone())
                || !hosts.insert(h.host.clone())
                || !writes.insert(h.write_binding.clone())
                || h.slug.is_empty()
                || h.slug.len() > 128
                || !h
                    .slug
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
                || [&h.write_binding, &h.read_binding, &h.files_binding]
                    .iter()
                    .any(|s| {
                        s.is_empty()
                            || s.len() > 128
                            || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    })
            {
                return Err("DISTINCT_EXACT_API_HOLDINGS_REQUIRED");
            }
            match profile {
                Profile::Development => {
                    if h.database.browser {
                        if h.database.direct || h.database.lease_token.is_some() {
                            return Err("DEVELOPMENT_DATABASE_SELECTION_CONFLICT");
                        }
                    } else if h.database.direct {
                        if h.database.lease_token.is_some() {
                            return Err("DEVELOPMENT_DATABASE_SELECTION_CONFLICT");
                        }
                    } else {
                        let token = h
                            .database
                            .lease_token
                            .as_ref()
                            .ok_or("EXACT_LEASED_API_DATABASE_REQUIRED")?;
                        if !tokens.insert(token.clone()) {
                            return Err("DISTINCT_EXACT_API_HOLDINGS_REQUIRED");
                        }
                    }
                }
                Profile::OasisDemoStaging => {
                    let expected = match h.holding_id.as_str() {
                        "h001" => ("oasis-demo", OASIS_DEMO_HOLDING_HOST),
                        "h002" => ("oasis-internal", OASIS_DEMO_INERT_HOST),
                        _ => return Err("EXACT_OASIS_DEMO_HOLDING_REQUIRED"),
                    };
                    if (h.slug.as_str(), h.host.as_str()) != expected {
                        return Err("EXACT_OASIS_DEMO_HOLDING_REQUIRED");
                    }
                    check_oasis_database(&database, &h.holding_id, "app")?;
                }
                Profile::Production | Profile::Test => {
                    if !urls.insert(h.database.url.clone()) {
                        return Err("DISTINCT_EXACT_API_HOLDINGS_REQUIRED");
                    }
                }
            }
            let read_database = match h.read_database {
                Some(read) => {
                    let selected =
                        runtime_database(&read, profile, "EXACT_LEASED_API_DATABASE_REQUIRED")?;
                    match profile {
                        Profile::Development => {
                            if read.browser {
                                if read.direct || read.lease_token.is_some() {
                                    return Err("DEVELOPMENT_DATABASE_SELECTION_CONFLICT");
                                }
                            } else if read.direct {
                                if read.lease_token.is_some() {
                                    return Err("DEVELOPMENT_DATABASE_SELECTION_CONFLICT");
                                }
                            } else {
                                let token = read
                                    .lease_token
                                    .as_ref()
                                    .ok_or("EXACT_LEASED_API_DATABASE_REQUIRED")?;
                                if !tokens.insert(token.clone()) {
                                    return Err("DISTINCT_EXACT_API_HOLDINGS_REQUIRED");
                                }
                            }
                        }
                        Profile::OasisDemoStaging => check_oasis_database(&selected, &h.holding_id, "read")?,
                        Profile::Production | Profile::Test => {
                            if !urls.insert(read.url.clone()) {
                                return Err("DISTINCT_EXACT_API_HOLDINGS_REQUIRED");
                            }
                        }
                    }
                    Some(selected)
                }
                None => None,
            };
            let projection_database = match h.projection_database {
                Some(projection) => {
                    let selected = runtime_database(
                        &projection,
                        profile,
                        "EXACT_LEASED_API_DATABASE_REQUIRED",
                    )?;
                    match profile {
                        Profile::Development => {
                            if projection.browser {
                                if projection.direct || projection.lease_token.is_some() {
                                    return Err("DEVELOPMENT_DATABASE_SELECTION_CONFLICT");
                                }
                            } else if projection.direct {
                                if projection.lease_token.is_some() {
                                    return Err("DEVELOPMENT_DATABASE_SELECTION_CONFLICT");
                                }
                            } else {
                                let token = projection
                                    .lease_token
                                    .as_ref()
                                    .ok_or("EXACT_LEASED_API_DATABASE_REQUIRED")?;
                                if !tokens.insert(token.clone()) {
                                    return Err("DISTINCT_EXACT_API_HOLDINGS_REQUIRED");
                                }
                            }
                        }
                        Profile::OasisDemoStaging => return Err("OASIS_DEMO_PROJECTION_DATABASE_UNSUPPORTED"),
                        Profile::Production | Profile::Test => {
                            if !urls.insert(projection.url.clone()) {
                                return Err("DISTINCT_EXACT_API_HOLDINGS_REQUIRED");
                            }
                        }
                    }
                    Some(selected)
                }
                None => None,
            };
            origins.push(HoldingOrigin {
                origin: format!("{origin_scheme}://{}", h.host),
                host: h.host.clone(),
                audience: format!("holding:{}:{}:{}", environment, h.holding_id, h.host),
            });
            holdings.push(HoldingConfiguration {
                host: h.host,
                registration: ConfiguredAccountHolding {
                    holding_id,
                    slug: h.slug,
                    write_binding: h.write_binding,
                    read_binding: h.read_binding,
                    files_binding: h.files_binding,
                },
                database,
                read_database,
                projection_database,
            });
        }
        let two_ids = BTreeSet::from(["h001".to_owned(), "h002".to_owned()]);
        let three_ids = BTreeSet::from(["h001".to_owned(), "h002".to_owned(), "h003".to_owned()]);
        let four_ids = BTreeSet::from([
            "h001".to_owned(),
            "h002".to_owned(),
            "h003".to_owned(),
            "h004".to_owned(),
        ]);
        let valid_ids = if contributor || browser_loopback {
            ids == three_ids
        } else if profile == Profile::Test {
            ids == BTreeSet::from(["h001".to_owned()]) || ids == two_ids || ids == three_ids
        } else if profile == Profile::Development {
            ids == two_ids || ids == three_ids || ids == four_ids
        } else {
            ids == two_ids || ids == three_ids
        };
        if !valid_ids
            || (contributor
                && ![("h001", "acme"), ("h002", "northstar"), ("h003", "erpx")]
                    .iter()
                    .all(|(id, slug)| {
                        holdings.iter().any(|h| {
                            h.registration.holding_id.as_str() == *id
                                && h.registration.slug == *slug
                        })
                    }))
            || (ids.contains("h003")
                && !holdings.iter().any(|h| {
                    h.registration.holding_id.as_str() == "h003" && h.registration.slug == "erpx"
                }))
            || (ids.contains("h004")
                && !holdings.iter().any(|h| {
                    h.registration.holding_id.as_str() == "h004" && h.registration.slug == "ezze"
                }))
        {
            return Err("EXACT_H001_H002_RESOURCES_REQUIRED");
        }
        let mut finance_journal_reads: BTreeMap<HoldingId, BTreeSet<CompanyId>> = BTreeMap::new();
        for read in doc.finance_journal_reads {
            let holding = HoldingId::new(&read.holding_id)
                .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&read.company_id)
                .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
            if !ids.contains(&read.holding_id)
                || !finance_journal_reads
                    .entry(holding)
                    .or_default()
                    .insert(company)
            {
                return Err("PRIVATE_API_FINANCE_CONFIGURATION_INVALID");
            }
        }
        let mut pos_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>> = BTreeMap::new();
        for read in doc.pos_companies {
            let holding = HoldingId::new(&read.holding_id)
                .map_err(|_| "PRIVATE_API_POS_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&read.company_id)
                .map_err(|_| "PRIVATE_API_POS_CONFIGURATION_INVALID")?;
            if !ids.contains(&read.holding_id)
                || !pos_companies.entry(holding).or_default().insert(company)
            {
                return Err("PRIVATE_API_POS_CONFIGURATION_INVALID");
            }
        }
        let mut crm_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>> = BTreeMap::new();
        for read in doc.crm_companies {
            let holding = HoldingId::new(&read.holding_id)
                .map_err(|_| "PRIVATE_API_CRM_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&read.company_id)
                .map_err(|_| "PRIVATE_API_CRM_CONFIGURATION_INVALID")?;
            if !ids.contains(&read.holding_id)
                || !crm_companies.entry(holding).or_default().insert(company)
            {
                return Err("PRIVATE_API_CRM_CONFIGURATION_INVALID");
            }
        }
        let mut operations_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>> = BTreeMap::new();
        for read in doc.operations_companies {
            let holding = HoldingId::new(&read.holding_id)
                .map_err(|_| "PRIVATE_API_OPERATIONS_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&read.company_id)
                .map_err(|_| "PRIVATE_API_OPERATIONS_CONFIGURATION_INVALID")?;
            if !ids.contains(&read.holding_id)
                || !operations_companies
                    .entry(holding)
                    .or_default()
                    .insert(company)
            {
                return Err("PRIVATE_API_OPERATIONS_CONFIGURATION_INVALID");
            }
        }
        let mut commerce_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>> = BTreeMap::new();
        for read in doc.commerce_companies {
            let holding = HoldingId::new(&read.holding_id)
                .map_err(|_| "PRIVATE_API_COMMERCE_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&read.company_id)
                .map_err(|_| "PRIVATE_API_COMMERCE_CONFIGURATION_INVALID")?;
            if !ids.contains(&read.holding_id)
                || !commerce_companies
                    .entry(holding)
                    .or_default()
                    .insert(company)
            {
                return Err("PRIVATE_API_COMMERCE_CONFIGURATION_INVALID");
            }
        }
        let mut assets_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>> = BTreeMap::new();
        for read in doc.assets_companies {
            let holding = HoldingId::new(&read.holding_id)
                .map_err(|_| "PRIVATE_API_ASSETS_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&read.company_id)
                .map_err(|_| "PRIVATE_API_ASSETS_CONFIGURATION_INVALID")?;
            if !ids.contains(&read.holding_id)
                || !assets_companies.entry(holding).or_default().insert(company)
            {
                return Err("PRIVATE_API_ASSETS_CONFIGURATION_INVALID");
            }
        }
        let mut platform_administration_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>> =
            BTreeMap::new();
        for read in doc.platform_administration_companies {
            let holding = HoldingId::new(&read.holding_id)
                .map_err(|_| "PRIVATE_API_PLATFORM_ADMINISTRATION_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&read.company_id)
                .map_err(|_| "PRIVATE_API_PLATFORM_ADMINISTRATION_CONFIGURATION_INVALID")?;
            if !ids.contains(&read.holding_id)
                || !platform_administration_companies
                    .entry(holding)
                    .or_default()
                    .insert(company)
            {
                return Err("PRIVATE_API_PLATFORM_ADMINISTRATION_CONFIGURATION_INVALID");
            }
        }
        let platform_billing_forecast_holdings = doc.platform_billing_forecast_holdings
            .map(|customers| {
                let mut unique = BTreeSet::new();
                for id in customers {
                    if id == "h003" || !ids.contains(&id) {
                        return Err("PRIVATE_API_PLATFORM_BILLING_FORECAST_CONFIGURATION_INVALID");
                    }
                    let id = HoldingId::new(&id)
                        .map_err(|_| "PRIVATE_API_PLATFORM_BILLING_FORECAST_CONFIGURATION_INVALID")?;
                    if !unique.insert(id) {
                        return Err("PRIVATE_API_PLATFORM_BILLING_FORECAST_CONFIGURATION_INVALID");
                    }
                }
                Ok(unique.into_iter().collect())
            })
            .transpose()?;
        let mut maintenance_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>> = BTreeMap::new();
        for read in doc.maintenance_companies {
            let holding = HoldingId::new(&read.holding_id)
                .map_err(|_| "PRIVATE_API_MAINTENANCE_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&read.company_id)
                .map_err(|_| "PRIVATE_API_MAINTENANCE_CONFIGURATION_INVALID")?;
            if !ids.contains(&read.holding_id)
                || !maintenance_companies
                    .entry(holding)
                    .or_default()
                    .insert(company)
            {
                return Err("PRIVATE_API_MAINTENANCE_CONFIGURATION_INVALID");
            }
        }
        let mut finance_field_service_invoice_reads = BTreeSet::new();
        for id in doc.finance_field_service_invoice_reads {
            let holding =
                HoldingId::new(id).map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
            if !finance_journal_reads.contains_key(&holding)
                || !finance_field_service_invoice_reads.insert(holding)
            {
                return Err("PRIVATE_API_FINANCE_CONFIGURATION_INVALID");
            }
        }
        let mut finance_field_service_invoice_posts = BTreeSet::new();
        for id in doc.finance_field_service_invoice_posts {
            let holding =
                HoldingId::new(id).map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
            if !cfg!(feature = "finance-field-write")
                || !finance_field_service_invoice_reads.contains(&holding)
                || !finance_field_service_invoice_posts.insert(holding)
            {
                return Err("PRIVATE_API_FINANCE_CONFIGURATION_INVALID");
            }
        }
        let mut finance_field_service_receipt_writes = BTreeSet::new();
        for id in doc.finance_field_service_receipt_writes {
            let holding =
                HoldingId::new(id).map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
            if !cfg!(feature = "finance-field-write")
                || !finance_field_service_invoice_posts.contains(&holding)
                || !finance_field_service_receipt_writes.insert(holding)
            {
                return Err("PRIVATE_API_FINANCE_CONFIGURATION_INVALID");
            }
        }
        let mut finance_journal_posts = BTreeSet::new();
        for id in doc.finance_journal_posts {
            let holding =
                HoldingId::new(id).map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
            if !finance_journal_reads.contains_key(&holding)
                || !finance_journal_posts.insert(holding)
            {
                return Err("PRIVATE_API_FINANCE_CONFIGURATION_INVALID");
            }
        }
        let mut finance_journal_creates = BTreeSet::new();
        for id in doc.finance_journal_creates {
            let holding =
                HoldingId::new(id).map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
            if !finance_journal_reads.contains_key(&holding)
                || !finance_journal_creates.insert(holding)
            {
                return Err("PRIVATE_API_FINANCE_CONFIGURATION_INVALID");
            }
        }
        let mut finance_journal_reversals = BTreeSet::new();
        let mut finance_journal_edits = BTreeSet::new();
        for id in doc.finance_journal_edits {
            let holding =
                HoldingId::new(id).map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
            if !finance_journal_reads.contains_key(&holding)
                || !finance_journal_edits.insert(holding)
            {
                return Err("PRIVATE_API_FINANCE_CONFIGURATION_INVALID");
            }
        }
        for id in doc.finance_journal_reversals {
            let holding =
                HoldingId::new(id).map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
            if !finance_journal_reads.contains_key(&holding)
                || !finance_journal_reversals.insert(holding)
            {
                return Err("PRIVATE_API_FINANCE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_reads: BTreeMap<HoldingId, BTreeSet<CompanyId>> = BTreeMap::new();
        for read in doc.field_service_reads {
            let holding = HoldingId::new(&read.holding_id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&read.company_id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !ids.contains(&read.holding_id)
                || !field_service_reads
                    .entry(holding)
                    .or_default()
                    .insert(company)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut inventory_availability_reads: BTreeMap<HoldingId, BTreeSet<CompanyId>> =
            BTreeMap::new();
        for read in doc.inventory_availability_reads {
            let holding = HoldingId::new(&read.holding_id)
                .map_err(|_| "PRIVATE_API_INVENTORY_AVAILABILITY_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&read.company_id)
                .map_err(|_| "PRIVATE_API_INVENTORY_AVAILABILITY_CONFIGURATION_INVALID")?;
            if !ids.contains(&read.holding_id)
                || !inventory_availability_reads
                    .entry(holding)
                    .or_default()
                    .insert(company)
            {
                return Err("PRIVATE_API_INVENTORY_AVAILABILITY_CONFIGURATION_INVALID");
            }
        }
        let mut field_attachment_links = BTreeMap::new();
        for target in doc.field_attachment_links {
            let holding = HoldingId::new(target.holding_id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            let read_only = match target.mode.as_str() {
                "enabled" => false,
                "read-only" => true,
                _ => return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID"),
            };
            if !field_service_reads.contains_key(&holding)
                || field_attachment_links.insert(holding, read_only).is_some()
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_attachment_binds = BTreeMap::new();
        for target in doc.field_attachment_binds {
            let holding = HoldingId::new(target.holding_id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            let read_only = match target.mode.as_str() {
                "enabled" => false,
                "read-only" => true,
                _ => return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID"),
            };
            if !field_service_reads.contains_key(&holding)
                || field_attachment_binds.insert(holding, read_only).is_some()
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_source_record_reads = BTreeMap::new();
        for target in doc.field_service_source_record_reads {
            let holding = HoldingId::new(target.holding_id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            let mode = match target.mode.as_str() {
                "disabled" => crate::field_service_source_record::SourceRecordMode::Disabled,
                "shadow" => crate::field_service_source_record::SourceRecordMode::Shadow,
                "enforced" => crate::field_service_source_record::SourceRecordMode::Enforced,
                _ => return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID"),
            };
            if !field_service_reads.contains_key(&holding)
                || field_service_source_record_reads
                    .insert(holding, mode)
                    .is_some()
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let account_security_keys = match doc.account_security_keys {
            None => None,
            Some(input) => {
                if input.keys.is_empty() || input.keys.len() > 8 {
                    return Err("PRIVATE_API_ACCOUNT_SECURITY_CONFIGURATION_INVALID");
                }
                let mut keys = Vec::new();
                for key in input.keys {
                    if key.key_hex.len() != 64 {
                        return Err("PRIVATE_API_ACCOUNT_SECURITY_CONFIGURATION_INVALID");
                    }
                    let bytes: [u8; 32] = hex::decode(key.key_hex)
                        .map_err(|_| "PRIVATE_API_ACCOUNT_SECURITY_CONFIGURATION_INVALID")?
                        .try_into()
                        .map_err(|_| "PRIVATE_API_ACCOUNT_SECURITY_CONFIGURATION_INVALID")?;
                    keys.push((key.id, bytes));
                }
                Some(Arc::new(
                    erpx_identity_access_server::public::account_security::AccountMfaKeyring::new(
                        input.current,
                        keys,
                    )
                    .map_err(|_| "PRIVATE_API_ACCOUNT_SECURITY_CONFIGURATION_INVALID")?,
                ))
            }
        };
        // Native Directory sign-in is strictly opt-in: it mounts only for an
        // explicit profile file plus provenance key pair. A document that
        // supplies just one half keeps the route absent (fail-closed) instead
        // of inventing a key ring or an ambient profile path.
        let directory = match (doc.directory_profiles, doc.directory_provenance_keys) {
            (Some(profiles), Some(keys)) => {
                let profiles = std::path::PathBuf::from(profiles);
                if !profiles.is_absolute() || keys.is_empty() || keys.len() > 8 {
                    return Err("PRIVATE_API_DIRECTORY_CONFIGURATION_INVALID");
                }
                let mut ids = BTreeSet::new();
                let mut provenance_keys = Vec::new();
                for key in keys {
                    let valid_id = !key.id.is_empty()
                        && key.id.len() <= 80
                        && key
                            .id
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
                    if !valid_id || !ids.insert(key.id.clone()) || key.key_hex.len() != 64 {
                        return Err("PRIVATE_API_DIRECTORY_CONFIGURATION_INVALID");
                    }
                    let bytes: [u8; 32] = hex::decode(key.key_hex)
                        .map_err(|_| "PRIVATE_API_DIRECTORY_CONFIGURATION_INVALID")?
                        .try_into()
                        .map_err(|_| "PRIVATE_API_DIRECTORY_CONFIGURATION_INVALID")?;
                    provenance_keys.push((key.id, bytes));
                }
                Some(DirectoryConfiguration {
                    profiles,
                    provenance_keys,
                })
            }
            _ => None,
        };
        #[cfg(not(feature = "directory-ldaps"))]
        if directory.is_some() {
            return Err("PRIVATE_API_DIRECTORY_FEATURE_REQUIRED");
        }
        let service_package_lifecycle = match doc.service_package_lifecycle {
            None => None,
            Some(input) => {
                let provider_holding = HoldingId::new(input.provider_holding_id)
                    .map_err(|_| "PRIVATE_API_SERVICE_PACKAGE_CONFIGURATION_INVALID")?;
                if account_security_keys.is_none()
                    || !holdings
                        .iter()
                        .any(|h| h.registration.holding_id == provider_holding)
                    || input.holding_ids.is_empty()
                    || input.review_secret.len() > 4096
                {
                    return Err("PRIVATE_API_SERVICE_PACKAGE_CONFIGURATION_INVALID");
                }
                let mut selected = BTreeSet::new();
                for id in input.holding_ids {
                    let id = HoldingId::new(id)
                        .map_err(|_| "PRIVATE_API_SERVICE_PACKAGE_CONFIGURATION_INVALID")?;
                    if !matches!(
                        field_service_source_record_reads.get(&id),
                        Some(crate::field_service_source_record::SourceRecordMode::Enforced)
                    ) || !selected.insert(id)
                    {
                        return Err("PRIVATE_API_SERVICE_PACKAGE_CONFIGURATION_INVALID");
                    }
                }
                let signer=erpx_commercial_server::public::package_review::PackageLifecycleReviewSigner::new(&input.review_secret).map_err(|_|"PRIVATE_API_SERVICE_PACKAGE_CONFIGURATION_INVALID")?;
                Some(ServicePackageConfiguration {
                    provider_holding,
                    holdings: selected,
                    signer: Arc::new(signer),
                })
            }
        };
        let commercial_package_grants = match doc.commercial_package_grants {
            None => None,
            Some(input) => {
                if input.review_secret.len() > 4096 {
                    return Err("PRIVATE_API_COMMERCIAL_PACKAGE_GRANTS_CONFIGURATION_INVALID");
                }
                let signer =
                    erpx_commercial_server::public::package_review::PackageLifecycleReviewSigner::new(
                        &input.review_secret,
                    )
                    .map_err(|_| "PRIVATE_API_COMMERCIAL_PACKAGE_GRANTS_CONFIGURATION_INVALID")?;
                Some(CommercialPackageGrantsConfiguration {
                    signer: Arc::new(signer),
                })
            }
        };
        let mut field_service_parts_prerequisites = BTreeSet::new();
        for id in doc.field_service_parts_prerequisites {
            let holding = HoldingId::new(id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reads.contains_key(&holding)
                || !field_service_parts_prerequisites.insert(holding)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_initial_counts = BTreeMap::new();
        for target in doc.field_service_initial_counts {
            let holding = HoldingId::new(target.holding_id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reads.contains_key(&holding)
                || field_service_initial_counts
                    .insert(
                        holding,
                        crate::service_initial_physical_stock::CountBindingFeatures {
                            enabled: target.files_enabled,
                            read_only: target.files_read_only,
                            uploads_frozen: target.uploads_frozen,
                        },
                    )
                    .is_some()
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_stock_setups = BTreeSet::new();
        for id in doc.field_service_stock_setups {
            let holding = HoldingId::new(id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reads.contains_key(&holding)
                || !field_service_stock_setups.insert(holding)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_parts_posting_setups = BTreeSet::new();
        for id in doc.field_service_parts_posting_setups {
            let holding = HoldingId::new(id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reads.contains_key(&holding)
                || !field_service_parts_posting_setups.insert(holding)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_workspace_reads = BTreeSet::new();
        for id in doc.field_service_workspace_reads {
            let holding = HoldingId::new(id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reads.contains_key(&holding)
                || !field_service_workspace_reads.insert(holding)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_work_reads = BTreeSet::new();
        for id in doc.field_service_work_reads {
            let holding = HoldingId::new(id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reads.contains_key(&holding)
                || !field_service_work_reads.insert(holding)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_detail_reads = BTreeSet::new();
        for id in doc.field_service_detail_reads {
            let holding = HoldingId::new(id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reads.contains_key(&holding)
                || !field_service_detail_reads.insert(holding)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_reservations = BTreeSet::new();
        for id in doc.field_service_reservations {
            let holding = HoldingId::new(id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reads.contains_key(&holding)
                || !field_service_reservations.insert(holding)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_issues = BTreeSet::new();
        for id in doc.field_service_issues {
            let holding = HoldingId::new(id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reservations.contains(&holding)
                || !field_service_reads.get(&holding).is_some_and(|required| {
                    finance_journal_reads
                        .get(&holding)
                        .is_some_and(|companies| required.is_subset(companies))
                })
                || !finance_journal_reads.contains_key(&holding)
                || !field_service_issues.insert(holding)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_requests = BTreeSet::new();
        for id in doc.field_service_requests {
            let holding = HoldingId::new(id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reads.contains_key(&holding)
                || !field_service_requests.insert(holding)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_order_creates = BTreeSet::new();
        for id in doc.field_service_order_creates {
            let holding = HoldingId::new(id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reads.contains_key(&holding)
                || !field_service_order_creates.insert(holding)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_visits = BTreeSet::new();
        for id in doc.field_service_visits {
            let holding = HoldingId::new(id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reads.contains_key(&holding) || !field_service_visits.insert(holding)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_visit_completions = BTreeSet::new();
        for id in doc.field_service_visit_completions {
            let holding = HoldingId::new(id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reads.contains_key(&holding)
                || !field_service_visit_completions.insert(holding)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_visit_recoveries = BTreeSet::new();
        for id in doc.field_service_visit_recoveries {
            let holding = HoldingId::new(id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reads.contains_key(&holding)
                || !field_service_visit_recoveries.insert(holding)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_order_cancellations = BTreeSet::new();
        for id in doc.field_service_order_cancellations {
            let holding = HoldingId::new(id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reads.contains_key(&holding)
                || !field_service_order_cancellations.insert(holding)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_billing_releases = BTreeSet::new();
        for id in doc.field_service_billing_releases {
            let holding = HoldingId::new(id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reads.contains_key(&holding)
                || !field_service_billing_releases.insert(holding)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_agreement_reviews = BTreeSet::new();
        for id in doc.field_service_agreement_reviews {
            let holding = HoldingId::new(id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reads.contains_key(&holding)
                || !field_service_agreement_reviews.insert(holding)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut field_service_agreement_creates = BTreeSet::new();
        for id in doc.field_service_agreement_creates {
            let holding = HoldingId::new(id)
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            if !field_service_reads.contains_key(&holding)
                || !field_service_agreement_creates.insert(holding)
            {
                return Err("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID");
            }
        }
        let mut finance_field_service_journal_posts = BTreeSet::new();
        for id in doc.finance_field_service_journal_posts {
            let holding =
                HoldingId::new(id).map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
            if !finance_journal_posts.contains(&holding)
                || !field_service_issues.contains(&holding)
                || !finance_field_service_journal_posts.insert(holding)
            {
                return Err("PRIVATE_API_FINANCE_CONFIGURATION_INVALID");
            }
        }
        if matches!(profile, Profile::Development | Profile::Production)
            && doc.account_bootstrap
            && finance_journal_reads.is_empty()
            && field_service_reads.is_empty()
        {
            return Err("PRIVATE_API_FINANCE_CONFIGURATION_INVALID");
        }
        let mut product_hosts = BTreeSet::new();
        let mut products = Vec::new();
        for product in doc.product_origins {
            if product.host.is_empty()
                || product.host.len() > 253
                || product
                    .host
                    .bytes()
                    .any(|b| !b.is_ascii_alphanumeric() && !matches!(b, b'.' | b'-' | b':'))
                || !product_hosts.insert(product.host.clone())
                || !holdings
                    .iter()
                    .any(|holding| holding.registration.holding_id.as_str() == product.holding_id)
            {
                return Err("PRIVATE_API_PRODUCT_ORIGIN_INVALID");
            }
            let holding_id = holdings
                .iter()
                .find(|holding| holding.registration.holding_id.as_str() == product.holding_id)
                .map(|holding| holding.registration.holding_id.clone())
                .ok_or("PRIVATE_API_PRODUCT_ORIGIN_INVALID")?;
            if product.key.is_empty()
                || product.key.len() > 128
                || !product
                    .key
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
            {
                return Err("PRIVATE_API_PRODUCT_ORIGIN_INVALID");
            }
            products.push(ProductOrigin {
                origin: format!("{origin_scheme}://{}", product.host),
                audience: product.key,
                host: product.host,
                holding_id,
            });
        }
        let policy = Arc::new(AccountPolicy {
            account_origin: format!("{origin_scheme}://{}", doc.account_host),
            account_host: doc.account_host,
            environment: environment.clone(),
            require_email_verification: doc.require_email_verification,
            holdings: origins,
            products,
        });
        policy
            .validate()
            .map_err(|_| "PRIVATE_API_AUTHORITY_INVALID")?;
        let holdings_registry = Arc::new(
            ConfiguredHoldingRegistry::new(
                &policy,
                holdings.iter().map(|h| h.registration.clone()).collect(),
            )
            .map_err(|_| "PRIVATE_API_BINDINGS_INVALID")?,
        );
        #[cfg(not(feature = "files-scan-worker"))]
        if doc.field_files_providers.is_some() || doc.field_files_policy.is_some() {
            return Err("PRIVATE_API_FIELD_FILES_FEATURE_REQUIRED");
        }
        #[cfg(feature = "files-scan-worker")]
        let field_files_policy = match &doc.field_files_policy {
            Some(policy) if doc.field_files_providers.is_some() => {
                crate::field_attachment_intake_http::FieldIntakePolicy {
                    mode: match policy.mode.as_str() {
                        "enabled" => crate::field_attachment_intake_http::FieldIntakeMode::Enabled,
                        "read-only" => {
                            crate::field_attachment_intake_http::FieldIntakeMode::ReadOnly
                        }
                        "disabled" => {
                            crate::field_attachment_intake_http::FieldIntakeMode::Disabled
                        }
                        _ => return Err("PRIVATE_API_FIELD_FILES_POLICY_INVALID"),
                    },
                    uploads_frozen: policy.uploads_frozen,
                }
            }
            None if doc.field_files_providers.is_none() => {
                crate::field_attachment_intake_http::FieldIntakePolicy {
                    mode: crate::field_attachment_intake_http::FieldIntakeMode::Disabled,
                    uploads_frozen: true,
                }
            }
            _ => return Err("PRIVATE_API_FIELD_FILES_POLICY_INVALID"),
        };
        #[cfg(feature = "files-scan-worker")]
        let mut field_files_companies = BTreeMap::<HoldingId, BTreeSet<CompanyId>>::new();
        #[cfg(not(feature = "files-scan-worker"))]
        let field_files_companies = BTreeMap::<HoldingId, BTreeSet<CompanyId>>::new();
        #[cfg(feature = "files-scan-worker")]
        if let Some(ref providers) = doc.field_files_providers {
            let raw = serde_json::to_vec(providers)
                .map_err(|_| "PRIVATE_API_FIELD_FILES_CONFIGURATION_INVALID")?;
            let targets =
                crate::field_files_runtime_configuration::parse_field_files_runtime_configuration(
                    &raw,
                    &holdings_registry,
                )
                .map_err(|_| "PRIVATE_API_FIELD_FILES_CONFIGURATION_INVALID")?;
            for target in targets {
                if !field_service_reads.contains_key(&target.holding_id)
                    || !field_attachment_links.contains_key(&target.holding_id)
                    || !field_attachment_binds.contains_key(&target.holding_id)
                {
                    return Err("PRIVATE_API_FIELD_FILES_CONFIGURATION_INVALID");
                }
                if field_files_policy.mode
                    != crate::field_attachment_intake_http::FieldIntakeMode::Enabled
                {
                    if let Some(value) = field_attachment_links.get_mut(&target.holding_id) {
                        *value = true;
                    }
                    if let Some(value) = field_attachment_binds.get_mut(&target.holding_id) {
                        *value = true;
                    }
                }
                field_files_companies
                    .entry(target.holding_id)
                    .or_default()
                    .insert(target.company_id);
            }
        }
        let mut support_ticket_writes = Vec::new();
        for target in doc.support_ticket_writes {
            let holding = HoldingId::new(&target.holding_id)
                .map_err(|_| "PRIVATE_API_SUPPORT_TICKET_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&target.company_id)
                .map_err(|_| "PRIVATE_API_SUPPORT_TICKET_CONFIGURATION_INVALID")?;
            if !holdings
                .iter()
                .any(|h| h.registration.holding_id == holding)
                || support_ticket_writes
                    .iter()
                    .any(|(h, c)| h == &holding && c == &company)
            {
                return Err("PRIVATE_API_SUPPORT_TICKET_CONFIGURATION_INVALID");
            }
            support_ticket_writes.push((holding, company));
        }
        let mut support_incident_writes = Vec::new();
        for target in doc.support_incident_writes {
            let holding = HoldingId::new(&target.holding_id)
                .map_err(|_| "PRIVATE_API_SUPPORT_INCIDENT_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&target.company_id)
                .map_err(|_| "PRIVATE_API_SUPPORT_INCIDENT_CONFIGURATION_INVALID")?;
            if !holdings
                .iter()
                .any(|h| h.registration.holding_id == holding)
                || support_incident_writes
                    .iter()
                    .any(|(h, c)| h == &holding && c == &company)
            {
                return Err("PRIVATE_API_SUPPORT_INCIDENT_CONFIGURATION_INVALID");
            }
            support_incident_writes.push((holding, company));
        }
        let mut support_session_writes = Vec::new();
        for target in doc.support_session_writes {
            let holding = HoldingId::new(&target.holding_id)
                .map_err(|_| "PRIVATE_API_SUPPORT_SESSION_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&target.company_id)
                .map_err(|_| "PRIVATE_API_SUPPORT_SESSION_CONFIGURATION_INVALID")?;
            if !holdings
                .iter()
                .any(|h| h.registration.holding_id == holding)
                || support_session_writes
                    .iter()
                    .any(|(h, c)| h == &holding && c == &company)
            {
                return Err("PRIVATE_API_SUPPORT_SESSION_CONFIGURATION_INVALID");
            }
            support_session_writes.push((holding, company));
        }
        let mut support_sla_writes = Vec::new();
        for target in doc.support_sla_writes {
            let holding = HoldingId::new(&target.holding_id)
                .map_err(|_| "PRIVATE_API_SUPPORT_SLA_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&target.company_id)
                .map_err(|_| "PRIVATE_API_SUPPORT_SLA_CONFIGURATION_INVALID")?;
            if !holdings
                .iter()
                .any(|h| h.registration.holding_id == holding)
                || support_sla_writes
                    .iter()
                    .any(|(h, c)| h == &holding && c == &company)
            {
                return Err("PRIVATE_API_SUPPORT_SLA_CONFIGURATION_INVALID");
            }
            support_sla_writes.push((holding, company));
        }
        let mut support_evidence_writes = Vec::new();
        for target in doc.support_evidence_writes {
            let holding = HoldingId::new(&target.holding_id)
                .map_err(|_| "PRIVATE_API_SUPPORT_EVIDENCE_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&target.company_id)
                .map_err(|_| "PRIVATE_API_SUPPORT_EVIDENCE_CONFIGURATION_INVALID")?;
            if !holdings
                .iter()
                .any(|h| h.registration.holding_id == holding)
                || support_evidence_writes
                    .iter()
                    .any(|(h, c)| h == &holding && c == &company)
            {
                return Err("PRIVATE_API_SUPPORT_EVIDENCE_CONFIGURATION_INVALID");
            }
            support_evidence_writes.push((holding, company));
        }
        let products = policy.products.clone();
        Ok(Self {
            profile,
            environment,
            #[cfg(feature = "files-scan-worker")]
            field_files_providers: doc.field_files_providers,
            #[cfg(feature = "files-scan-worker")]
            field_files_policy,
            field_files_companies,
            listen,
            policy,
            password_workers: doc.password_workers,
            maximum_requests: doc.maximum_requests,
            request_timeout: Duration::from_millis(doc.request_timeout_ms),
            holdings_registry,
            control,
            control_read,
            holdings,
            products,
            finance_journal_reads,
            pos_companies,
            crm_companies,
            operations_companies,
            commerce_companies,
            assets_companies,
            platform_administration_companies,
            platform_billing_forecast_holdings,
            maintenance_companies,
            finance_field_service_invoice_reads,
            finance_field_service_invoice_posts,
            finance_field_service_receipt_writes,
            finance_journal_posts,
            finance_field_service_journal_posts,
            finance_journal_creates,
            finance_journal_edits,
            finance_journal_reversals,
            support_ticket_writes,
            support_incident_writes,
            support_session_writes,
            support_sla_writes,
            support_evidence_writes,
            field_service_reads,
            inventory_availability_reads,
            field_service_workspace_reads,
            field_service_parts_posting_setups,
            field_service_parts_prerequisites,
            field_service_stock_setups,
            field_service_initial_counts,
            field_service_source_record_reads,
            field_attachment_links,
            field_attachment_binds,
            field_service_work_reads,
            field_service_detail_reads,
            field_service_reservations,
            field_service_issues,
            field_service_requests,
            field_service_order_creates,
            field_service_visits,
            field_service_visit_completions,
            field_service_visit_recoveries,
            field_service_order_cancellations,
            field_service_billing_releases,
            field_service_agreement_reviews,
            field_service_agreement_creates,
            account_bootstrap: doc.account_bootstrap,
            service_package_lifecycle,
            commercial_package_grants,
            account_security_keys,
            directory,
        })
    }
    pub fn from_file(path: &Path) -> Result<Self, &'static str> {
        Self::read_configuration_file(path, Profile::Development)
    }
    pub fn from_production_file(path: &Path) -> Result<Self, &'static str> {
        Self::read_configuration_file(path, Profile::Production)
    }
    pub fn from_test_file(path: &Path) -> Result<Self, &'static str> {
        Self::read_configuration_file(path, Profile::Test)
    }
    fn read_configuration_file(path: &Path, profile: Profile) -> Result<Self, &'static str> {
        if !path.is_absolute() {
            return Err("PRIVATE_ABSOLUTE_API_CONFIGURATION_REQUIRED");
        }
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(nix::fcntl::OFlag::O_NOFOLLOW.bits());
        }
        let file = options
            .open(path)
            .map_err(|_| "PRIVATE_API_CONFIGURATION_REQUIRED")?;
        let meta = file
            .metadata()
            .map_err(|_| "PRIVATE_API_CONFIGURATION_REQUIRED")?;
        if !meta.is_file() || meta.len() > 32 * 1024 {
            return Err("PRIVATE_API_CONFIGURATION_REQUIRED");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if meta.permissions().mode() & 0o077 != 0 {
                return Err("PRIVATE_API_CONFIGURATION_REQUIRED");
            }
        }
        let mut json = String::new();
        file.take(32 * 1024 + 1)
            .read_to_string(&mut json)
            .map_err(|_| "PRIVATE_API_CONFIGURATION_INVALID")?;
        Self::parse_profile(&json, profile)
    }
    pub fn listen_address(&self) -> SocketAddr {
        self.listen
    }
}

struct CheckedAssembly {
    router: Router,
    #[cfg(feature = "files-scan-worker")]
    files_workers:
        Arc<tokio::sync::Mutex<Vec<crate::files_scan_native::NativeFilesScanWorker<SharedClock>>>>,
}
/// The assembled private API runtime. Development and production share the
/// same owner routers; only the database binding and environment label differ.
pub struct DevelopmentApiRuntime {
    router: Router,
    listen: SocketAddr,
    pools: Vec<DatabasePool>,
    #[cfg(feature = "files-scan-worker")]
    files_workers:
        Arc<tokio::sync::Mutex<Vec<crate::files_scan_native::NativeFilesScanWorker<SharedClock>>>>,
}
impl DevelopmentApiRuntime {
    pub fn router(&self) -> Router {
        self.router.clone()
    }
    pub fn listen_address(&self) -> SocketAddr {
        self.listen
    }
    pub async fn close(self) {
        #[cfg(feature = "files-scan-worker")]
        let workers = self
            .files_workers
            .lock()
            .await
            .drain(..)
            .collect::<Vec<_>>();
        #[cfg(feature = "files-scan-worker")]
        for worker in workers {
            worker.close().await;
        }
        for pool in &self.pools {
            pool.close().await;
        }
    }
}
/// Does not bind a port. Opens the explicitly selected databases (leased in
/// development, durable in production) and performs read-only migration and
/// registry checks before assembling the real owner services.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TestPasswordHashRequest {
    password: String,
}

/// Test-only Argon2id hash for fixtures that must sign in through the native
/// Account API. The route exists only in `Profile::Test`.
async fn test_account_password_hash(Json(body): Json<TestPasswordHashRequest>) -> Response {
    let hasher = match Argon2Passwords::new(1) {
        Ok(hasher) => hasher,
        Err(_) => {
            return (StatusCode::SERVICE_UNAVAILABLE, "PASSWORD_HASH_UNAVAILABLE").into_response();
        }
    };
    let password = match Password::sign_in(body.password) {
        Ok(password) => password,
        Err(_) => return (StatusCode::UNPROCESSABLE_ENTITY, "INVALID_PASSWORD").into_response(),
    };
    match hasher.hash(password).await {
        Ok(hash) => Json(serde_json::json!({"hash": hash.as_str()})).into_response(),
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, "PASSWORD_HASH_UNAVAILABLE").into_response(),
    }
}

fn test_account_password_hash_router() -> Router {
    Router::new().route(
        "/api/v1/test/account-password-hash",
        post(test_account_password_hash),
    )
}

#[derive(Clone)]
struct LegalEnrollmentState {
    credentials: Arc<AccountCredentials>,
    account_origin: String,
    holdings: Vec<(String, String, DatabasePool)>,
    secret: Arc<Vec<u8>>,
    clock: Arc<dyn Clock + Send + Sync>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegalEnrollmentRequest {
    token: String,
    name: String,
    password: String,
    continuation: String,
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    const BLOCK: usize = 64;
    let mut normalized = [0_u8; BLOCK];
    if key.len() > BLOCK {
        normalized[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        normalized[..key.len()].copy_from_slice(key);
    }
    let mut inner_pad = [0x36_u8; BLOCK];
    let mut outer_pad = [0x5c_u8; BLOCK];
    for index in 0..BLOCK {
        inner_pad[index] ^= normalized[index];
        outer_pad[index] ^= normalized[index];
    }
    let mut inner = Sha256::new();
    inner.update(inner_pad);
    inner.update(data);
    let inner = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(outer_pad);
    outer.update(inner);
    outer.finalize().into()
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0_u8;
    for (left, right) in left.iter().zip(right) {
        difference |= left ^ right;
    }
    difference == 0
}

fn verify_legal_enrollment_token(
    secret: &[u8],
    token: &str,
    now: i64,
) -> Result<(String, String), BusinessError> {
    use base64::Engine;
    let invalid = || {
        BusinessError::invalid(
            "LEGAL_ENROLLMENT_TOKEN_INVALID",
            "This Legal invitation is unavailable.",
        )
    };
    if token.len() > 8192 {
        return Err(invalid());
    }
    let mut parts = token.split('.');
    let (raw_header, raw_payload, signature) = (
        parts.next().ok_or_else(invalid)?,
        parts.next().ok_or_else(invalid)?,
        parts.next().ok_or_else(invalid)?,
    );
    if parts.next().is_some() {
        return Err(invalid());
    }
    let decode = |value: &str| {
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(value)
            .map_err(|_| invalid())
    };
    let header: serde_json::Value =
        serde_json::from_slice(&decode(raw_header)?).map_err(|_| invalid())?;
    if header.get("alg").and_then(serde_json::Value::as_str) != Some("HS256") {
        return Err(invalid());
    }
    let payload: serde_json::Value =
        serde_json::from_slice(&decode(raw_payload)?).map_err(|_| invalid())?;
    let expected = hmac_sha256(secret, format!("{raw_header}.{raw_payload}").as_bytes());
    if !constant_time_eq(&decode(signature)?, &expected) {
        return Err(invalid());
    }
    if payload.get("aud").and_then(serde_json::Value::as_str) != Some("erpx-legal-enrollment") {
        return Err(invalid());
    }
    let expires = payload
        .get("exp")
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(invalid)?;
    if expires <= now / 1000 {
        return Err(invalid());
    }
    let slug = payload
        .get("slug")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty() && value.len() <= 128)
        .ok_or_else(invalid)?
        .to_owned();
    let share = payload
        .get("shareId")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .ok_or_else(invalid)?
        .to_owned();
    Ok((slug, share))
}

async fn legal_enrollment_inner(
    state: &LegalEnrollmentState,
    body: LegalEnrollmentRequest,
) -> Result<serde_json::Value, BusinessError> {
    let now = state.clock.now().get();
    let (slug, share_id) = verify_legal_enrollment_token(&state.secret, &body.token, now)?;
    if !body.continuation.starts_with("/legal-portal/continue?") || body.continuation.len() > 4096 {
        return Err(BusinessError::invalid(
            "LEGAL_ENROLLMENT_CONTINUATION_INVALID",
            "This Legal invitation return is unavailable.",
        ));
    }
    let pool = state
        .holdings
        .iter()
        .find(|(holding_id, holding_slug, _)| holding_id == &slug || holding_slug == &slug)
        .map(|(_, _, pool)| pool)
        .ok_or_else(|| {
            BusinessError::invalid(
                "LEGAL_ENROLLMENT_TOKEN_INVALID",
                "This Legal invitation is unavailable.",
            )
        })?;
    let row = sqlx::query(
        "SELECT s.email FROM legal_shares s \
         JOIN legal_items i ON i.id=s.item_id \
         JOIN legal_documents d ON d.id=s.document_id AND d.item_id=i.id \
         JOIN legal_settings st ON st.company_id=i.company_id AND st.enabled \
         WHERE s.id=$1 AND s.expires_at>$2 AND s.revoked_at IS NULL \
         AND NOT EXISTS(SELECT 1 FROM legal_destructions x WHERE x.item_id=i.id AND x.state IN ('executing','completed'))",
    )
    .bind(&share_id)
    .bind(now)
    .fetch_optional(pool.raw())
    .await
    .map_err(|_| {
        BusinessError::new(
            FailureKind::Unavailable,
            "LEGAL_ENROLLMENT_UNAVAILABLE",
            "The Legal invitation is unavailable.",
        )
    })?
    .ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "LEGAL_INVITATION_UNAVAILABLE",
            "This Legal invitation is unavailable.",
        )
    })?;
    use sqlx::Row;
    let email: String = row.try_get("email").map_err(|_| {
        BusinessError::new(
            FailureKind::Unavailable,
            "LEGAL_ENROLLMENT_UNAVAILABLE",
            "The Legal invitation is unavailable.",
        )
    })?;
    let verification_token = state
        .credentials
        .sign_up_legal(
            body.name,
            &email,
            body.password,
            body.token,
            Some(&body.continuation),
        )
        .await?;
    Ok(serde_json::json!({
        "verificationToken": verification_token,
        "accountOrigin": state.account_origin,
        "callbackURL": body.continuation,
    }))
}

async fn legal_enrollment(
    State(state): State<Arc<LegalEnrollmentState>>,
    Json(body): Json<LegalEnrollmentRequest>,
) -> Response {
    match legal_enrollment_inner(&state, body).await {
        Ok(data) => Json(serde_json::json!({ "data": data })).into_response(),
        Err(error) => (
            StatusCode::from_u16(match error.kind {
                FailureKind::InvalidInput => 422,
                FailureKind::Unauthenticated => 401,
                FailureKind::Forbidden => 403,
                FailureKind::NotFound => 404,
                FailureKind::Conflict => 409,
                FailureKind::Unavailable => 503,
            })
            .unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
            Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
        )
            .into_response(),
    }
}

fn legal_enrollment_router(state: Arc<LegalEnrollmentState>) -> Router {
    Router::new()
        .route("/api/v1/account/legal-enrollment", post(legal_enrollment))
        .with_state(state)
}

/// Native `POST /authority/flows/preview` ingress (N120 owner handler).
/// Order mirrors the retained TS route: application-origin check, then
/// WorkContext resolution, then the owner read. Preview is a read-only
/// simulation: no `Idempotency-Key` is required or read.
#[cfg(feature = "existing-business")]
struct AuthorityFlowPreviewTarget {
    host: String,
    holding_slug: String,
    inspector: Arc<HoldingWorkContextInspector>,
    pool: DatabasePool,
}

#[cfg(feature = "existing-business")]
struct AuthorityFlowPreviewState {
    policy: Arc<AccountPolicy>,
    scopes: FinanceJournalReadScopeHeaders,
    targets: BTreeMap<(String, String), AuthorityFlowPreviewTarget>,
}

#[cfg(feature = "existing-business")]
fn authority_flow_preview_not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

#[cfg(feature = "existing-business")]
fn authority_flow_preview_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_AUTHORITY_READ_UNAVAILABLE",
        "The native Organization authority read is unavailable.",
    )
}

#[cfg(feature = "existing-business")]
fn authority_flow_preview_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => authority_flow_preview_unavailable(),
    }
}

#[cfg(feature = "existing-business")]
async fn authority_flow_preview_inner(
    state: &AuthorityFlowPreviewState,
    holding_slug: &str,
    headers: &axum::http::HeaderMap,
    body: &axum::body::Bytes,
) -> Result<Value, BusinessError> {
    let host = headers
        .get("host")
        .and_then(|value| value.to_str().ok())
        .ok_or_else(authority_flow_preview_not_found)?;
    let target = state
        .targets
        .get(&(host.to_owned(), holding_slug.to_owned()))
        .ok_or_else(authority_flow_preview_not_found)?;
    let inbound = parse_inbound_account_request(&state.policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(authority_flow_preview_not_found());
    }
    if unique_request_header(headers, "origin")?
        .is_some_and(|origin| origin != inbound.expected_origin())
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    let (branch, department) = state.scopes.slugs(headers)?;
    let mut workspace = CapturedHoldingMutation::capture(headers, branch, department).resolve()?;
    workspace.mutation = false;
    let selection = target
        .inspector
        .inspect(host, inbound.into_proof(), workspace)
        .await
        .map_err(authority_flow_preview_business)?;
    let actor = FlowPreviewActor {
        company_id: selection.workspace().company_id.as_str().to_owned(),
        user_id: selection.assignment().user_id.as_str().to_owned(),
    };
    if body.len() > 65536 {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "The command exceeds its bounded input.",
        ));
    }
    let value: Value = serde_json::from_slice(body).map_err(|_| {
        BusinessError::invalid(
            "VALIDATION_FAILED",
            "Provide a complete department flow preview request.",
        )
    })?;
    handle_flow_preview(
        &PgAuthorityFlowPreviewRead::new(target.pool.clone()),
        &actor,
        &value,
    )
    .await
}

#[cfg(feature = "existing-business")]
async fn authority_flow_preview(
    State(state): State<Arc<AuthorityFlowPreviewState>>,
    axum::extract::Path(holding_slug): axum::extract::Path<String>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    match authority_flow_preview_inner(&state, &holding_slug, &headers, &body).await {
        Ok(value) => (
            [(header::CACHE_CONTROL, "private, no-store")],
            Json(value),
        )
            .into_response(),
        Err(error) => (
            StatusCode::from_u16(match error.kind {
                FailureKind::InvalidInput => 422,
                FailureKind::Unauthenticated => 401,
                FailureKind::Forbidden => 403,
                FailureKind::NotFound => 404,
                FailureKind::Conflict => 409,
                FailureKind::Unavailable => 503,
            })
            .unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
            Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
        )
            .into_response(),
    }
}

#[cfg(feature = "existing-business")]
fn authority_flow_preview_router(
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    scopes: FinanceJournalReadScopeHeaders,
    targets: Vec<AuthorityFlowPreviewTarget>,
) -> Result<Router, BusinessError> {
    policy.validate()?;
    let invalid = || {
        BusinessError::invalid(
            "ORGANIZATION_AUTHORITY_PREVIEW_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        )
    };
    let mut configured = BTreeMap::new();
    for target in targets {
        let valid = policy
            .audience(&target.host)
            .and_then(|audience| registry.expected_for_audience(&audience).ok())
            .is_some_and(|holding| holding.slug == target.holding_slug);
        if !valid
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    target,
                )
                .is_some()
        {
            return Err(invalid());
        }
    }
    if configured.is_empty() {
        return Err(invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/authority/flows/preview",
            post(authority_flow_preview),
        )
        .with_state(Arc::new(AuthorityFlowPreviewState {
            policy,
            scopes,
            targets: configured,
        })))
}

/// Company-keyed executor for the native Collaboration owner-write routes.
/// It opens one serializable Holding transaction per write and builds the owner
/// statement there; the Company-to-pool binding comes from the same registered
/// Holding set used by the sibling Collaboration routers.
struct Wf1a7Executor {
    pools: std::collections::BTreeMap<String, erpx_platform_runtime_server::public::postgres::DatabasePool>,
    /// Test-profile fallback pool for unregistered fixture companies.
    default_pool: Option<erpx_platform_runtime_server::public::postgres::DatabasePool>,
}

impl crate::collaboration_wf1a7::OwnerWriteExecutor for Wf1a7Executor {
    fn execute<'a>(
        &'a self,
        company_id: &'a str,
        kind: &'a str,
        values: &'a [serde_json::Value],
        now: i64,
        key: &'a str,
        predicate: Option<&'a str>,
        target: Option<&'a str>,
    ) -> erpx_collaboration_server::public::wf1a7_http::OwnerWriteFuture<'a> {
        use erpx_platform_runtime_server::public::postgres::{
            PgTransactionError, PgUnitOfWork, TransactionOptions,
        };
        let pool = self
            .pools
            .get(company_id)
            .cloned()
            .or_else(|| self.default_pool.clone());
        let company_id = company_id.to_owned();
        let kind = kind.to_owned();
        let values = values.to_vec();
        let key = key.to_owned();
        let predicate = predicate.map(str::to_owned);
        let target = target.map(str::to_owned);
        Box::pin(async move {
            let pool = pool.ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "COLLABORATION_UNAVAILABLE",
                    "The native Collaboration service is unavailable.",
                )
            })?;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company_id = company_id.clone();
                    let kind = kind.clone();
                    let values = values.clone();
                    let key = key.clone();
                    let predicate = predicate.clone();
                    let target = target.clone();
                    Box::pin(async move {
                        crate::collaboration_wf1a7::execute_on_unit(
                            connection,
                            &company_id,
                            &kind,
                            values,
                            now,
                            &key,
                            predicate.as_deref(),
                            target.as_deref(),
                        )
                        .await
                        .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => BusinessError::new(
                        FailureKind::Unavailable,
                        "COLLABORATION_UNAVAILABLE",
                        "The native Collaboration service is unavailable.",
                    ),
                })
        })
    }
}

/// Test-profile pool check for the Company-keyed system notification route.
///
/// The owner router falls back to the sole registered target when exactly
/// one Company pair is registered. Test fixtures seed a fresh Company per
/// test after this composition starts, so no startup registration can name
/// it. In Test profile the composition therefore registers only the first
/// Holding's target (see the merge site in `assemble_development_api`), and
/// this backend admits a request only when its Company exists as a company
/// node in that Holding's pool, and delegating to the unchanged
/// DB-free system planner. Unseeded Companies keep the router's fail-closed
/// 404 shape. An empty or 'system' Company id keeps the planner's existing fallback.
struct TestSystemNotificationBackend {
    pool: DatabasePool,
}

impl erpx_collaboration_server::public::notification_statement_http::StatementBackend
    for TestSystemNotificationBackend
{
    fn statement<'a>(
        &'a self,
        request: erpx_collaboration_server::public::notification_statement_http::StatementRequest<
            'a,
        >,
    ) -> erpx_collaboration_server::public::notification_statement_http::StatementFuture<'a>
    {
        Box::pin(async move {
            let company_id = request.input.company_id.clone();
            if !company_id.is_empty() && company_id != "system" {
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM organization_nodes WHERE id = $1 AND kind = 'company')",
                )
                .bind(&company_id)
                .fetch_one(self.pool.raw())
                .await
                .map_err(|_| {
                    BusinessError::new(
                        FailureKind::Unavailable,
                        "COLLABORATION_UNAVAILABLE",
                        "The native Collaboration service is unavailable.",
                    )
                })?;
                if !exists {
                    return Err(BusinessError::new(
                        FailureKind::NotFound,
                        "NOT_FOUND",
                        "Not found.",
                    ));
                }
            }
            let backend = crate::collaboration::SystemNotificationBackend::new(self.pool.clone());
            erpx_collaboration_server::public::notification_statement_http::StatementBackend::statement(
                &backend, request,
            )
            .await
        })
    }
}

pub async fn assemble_development_api(
    config: DevelopmentApiConfiguration,
    clock: Arc<dyn Clock + Send + Sync>,
    secrets: Arc<dyn AuthenticationSecrets>,
) -> Result<DevelopmentApiRuntime, &'static str> {
    crate::module_assembly::validate_build()?;
    let limits = PoolLimits {
        max_connections: 3,
        acquire_timeout: Duration::from_secs(5),
    };
    let control = config
        .control
        .connect(limits)
        .await
        .map_err(|_| "PRIVATE_API_DATABASE_UNAVAILABLE")?;
    let mut pools = vec![control.clone()];
    for holding in &config.holdings {
        match holding.database.connect(limits).await {
            Ok(pool) => pools.push(pool),
            Err(_) => {
                for p in &pools {
                    p.close().await;
                }
                return Err("PRIVATE_API_DATABASE_UNAVAILABLE");
            }
        }
    }
    let control_read = match &config.control_read {
        Some(database) => match database.connect(limits).await {
            Ok(pool) => Some(pool),
            Err(_) => {
                for p in &pools {
                    p.close().await;
                }
                return Err("PRIVATE_API_DATABASE_UNAVAILABLE");
            }
        },
        None => None,
    };
    let mut holding_reads = std::collections::BTreeMap::new();
    let mut holding_projections = std::collections::BTreeMap::new();
    for holding in &config.holdings {
        if let Some(database) = &holding.read_database {
            match database.connect(limits).await {
                Ok(pool) => {
                    holding_reads.insert(holding.registration.slug.clone(), pool);
                }
                Err(_) => {
                    for p in &pools {
                        p.close().await;
                    }
                    if let Some(read) = &control_read {
                        read.close().await;
                    }
                    for pool in holding_reads.values() {
                        pool.close().await;
                    }
                    return Err("PRIVATE_API_DATABASE_UNAVAILABLE");
                }
            }
        }
        if let Some(database) = &holding.projection_database {
            match database.connect(limits).await {
                Ok(pool) => {
                    holding_projections.insert(holding.registration.slug.clone(), pool);
                }
                Err(_) => {
                    for p in &pools {
                        p.close().await;
                    }
                    if let Some(read) = &control_read {
                        read.close().await;
                    }
                    for pool in holding_reads.values() {
                        pool.close().await;
                    }
                    for pool in holding_projections.values() {
                        pool.close().await;
                    }
                    return Err("PRIVATE_API_DATABASE_UNAVAILABLE");
                }
            }
        }
    }
    let result = assemble_checked(
        &config,
        &pools,
        control_read.as_ref(),
        &holding_reads,
        &holding_projections,
        clock,
        secrets,
    )
    .await;
    match result {
        Ok(assembly) => {
            if let Some(read) = control_read {
                pools.push(read);
            }
            pools.extend(holding_reads.into_values());
            pools.extend(holding_projections.into_values());
            Ok(DevelopmentApiRuntime {
                router: assembly.router,
                #[cfg(feature = "files-scan-worker")]
                files_workers: assembly.files_workers,
                listen: config.listen,
                pools,
            })
        }
        Err(error) => {
            for pool in &pools {
                pool.close().await;
            }
            if let Some(read) = &control_read {
                read.close().await;
            }
            for pool in holding_reads.values() {
                pool.close().await;
            }
            for pool in holding_projections.values() {
                pool.close().await;
            }
            Err(error)
        }
    }
}
/// Finance composition is mounted with the environment this document was
/// parsed under. Development documents mount development semantics; a private
/// production document mounts the production environment whose every command
/// and read is gated by the Finance production release acceptance of the
/// Company within the same serializable transaction. The runtime gate stays
/// fail-closed (`FINANCE_PRODUCTION_RELEASE_REQUIRED`) until an accepted
/// release exists.
fn finance_composition_environment(
    configuration: &DevelopmentApiConfiguration,
) -> FinanceJournalEnvironment {
    match configuration.profile {
        Profile::Development | Profile::Test | Profile::OasisDemoStaging => FinanceJournalEnvironment::Development,
        Profile::Production => FinanceJournalEnvironment::Production,
    }
}
#[cfg(feature = "directory-ldaps")]
struct DirectoryRouters {
    sign_in: Router,
    source: Option<Router>,
    connection: Option<Router>,
}
/// Optional native Directory routers. They are built only when the
/// configuration supplies both an absolute profile file and its explicit
/// provenance key ring; any missing member leaves the routes unmounted. The
/// adapters validate the profile/ring/environment pairing again at construction
/// so a mismatched document cannot mount a partially configured surface. The
/// source preview/approve router is mounted only when the Account security keys
/// needed for fresh-MFA evidence are configured.
#[cfg(feature = "directory-ldaps")]
async fn directory_routers(
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    clock: Arc<dyn Clock + Send + Sync>,
    secrets: Arc<dyn AuthenticationSecrets>,
    invalidation: Arc<PostgresAccountWorkContextInvalidation>,
    account: Arc<AccountAuthentication>,
) -> Result<Option<DirectoryRouters>, &'static str> {
    use erpx_identity_access_server::public::directory::{
        DirectoryAuthentication, DirectoryDatabaseBindings, DirectoryHoldingDatabase,
        DirectoryProfileStore, LdapDirectoryProvider, PostgresDirectory, directory_account_router,
        provenance::ProvenanceKeyRing,
    };
    let Some(configuration) = &config.directory else {
        return Ok(None);
    };
    let ring = ProvenanceKeyRing::from_keys(
        config.environment.clone(),
        configuration.provenance_keys.clone(),
    )
    .map_err(|_| "PRIVATE_API_DIRECTORY_CONFIGURATION_INVALID")?;
    let profiles = Arc::new(
        DirectoryProfileStore::load(&configuration.profiles, Arc::new(ring))
            .await
            .map_err(|_| "PRIVATE_API_DIRECTORY_CONFIGURATION_INVALID")?,
    );
    let mut holdings = BTreeMap::new();
    for (index, holding) in config.holdings.iter().enumerate() {
        let audience = config
            .policy
            .holdings
            .iter()
            .find(|origin| origin.host == holding.host)
            .map(|origin| origin.audience.clone())
            .ok_or("PRIVATE_API_DIRECTORY_CONFIGURATION_INVALID")?;
        holdings.insert(
            holding.registration.holding_id.clone(),
            DirectoryHoldingDatabase {
                audience,
                write_binding: holding.registration.write_binding.clone(),
                pool: pools[index + 1].clone(),
            },
        );
    }
    let store = Arc::new(
        PostgresDirectory::new(
            DirectoryDatabaseBindings {
                control: pools[0].clone(),
                holdings,
                registry: config.holdings_registry.clone(),
                environment: config.environment.clone(),
            },
            profiles.clone(),
            clock.clone(),
            secrets,
            invalidation,
        )
        .map_err(|_| "PRIVATE_API_DIRECTORY_CONFIGURATION_INVALID")?,
    );
    let provider: Arc<dyn erpx_identity_access_server::public::directory::DirectoryProviderRead> =
        Arc::new(LdapDirectoryProvider::new(profiles, clock.clone()));
    let sign_in = directory_account_router(
        account,
        Arc::new(DirectoryAuthentication::new(
            store.clone(),
            provider.clone(),
            store.clone(),
            store.clone(),
            store.clone(),
            clock.clone(),
        )),
    );
    let source = match &config.account_security_keys {
        None => None,
        Some(keys) => {
            let mut targets = Vec::new();
            for (index, holding) in config.holdings.iter().enumerate() {
                let authorizer = Arc::new(
                    HoldingWorkAuthorizer::new(
                        pools[0].clone(),
                        pools[index + 1].clone(),
                        holding.registration.holding_id.clone(),
                        (*config.policy).clone(),
                        clock.clone(),
                        config.holdings_registry.clone(),
                    )
                    .map_err(|_| "PRIVATE_API_DIRECTORY_CONFIGURATION_INVALID")?,
                );
                targets.push(crate::directory_source_http::DirectorySourceHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    administration: Arc::new(
                        crate::directory_source_administration::DirectorySourceAdministration::new(
                            store.clone(),
                            authorizer,
                            keys.clone(),
                            Arc::new(SharedClock(clock.clone())),
                        ),
                    ),
                });
            }
            Some(
                crate::directory_source_http::directory_source_router(
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    targets,
                )
                .map_err(|_| "PRIVATE_API_DIRECTORY_CONFIGURATION_INVALID")?,
            )
        }
    };
    let connection = match &config.account_security_keys {
        None => None,
        Some(keys) => {
            let mut targets = Vec::new();
            for (index, holding) in config.holdings.iter().enumerate() {
                let Some(company) = config
                    .finance_journal_reads
                    .get(&holding.registration.holding_id)
                    .and_then(|companies| companies.iter().next())
                else {
                    continue;
                };
                let authorizer = Arc::new(
                    HoldingWorkAuthorizer::new(
                        pools[0].clone(),
                        pools[index + 1].clone(),
                        holding.registration.holding_id.clone(),
                        (*config.policy).clone(),
                        clock.clone(),
                        config.holdings_registry.clone(),
                    )
                    .map_err(|_| "PRIVATE_API_DIRECTORY_CONFIGURATION_INVALID")?,
                );
                targets.push(
                    erpx_identity_access_server::public::directory_connection::DirectoryConnectionHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::directory_connection_administration::DirectoryConnectionBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                store.clone(),
                                authorizer,
                                provider.clone(),
                                keys.clone(),
                                Arc::new(SharedClock(clock.clone())),
                                pools[0].clone(),
                                holding.registration.holding_id.clone(),
                                company.clone(),
                            ),
                        ),
                    },
                );
            }
            if targets.is_empty() {
                None
            } else {
                Some(
                    erpx_identity_access_server::public::directory_connection::directory_connection_http_router(
                        targets,
                    )
                    .map_err(|_| "PRIVATE_API_DIRECTORY_CONFIGURATION_INVALID")?,
                )
            }
        }
    };
    Ok(Some(DirectoryRouters {
        sign_in,
        source,
        connection,
    }))
}

/// Verified-session mint for the Assets financial-assets reads and the
/// Finance asset-accounting commands (OC815). Mirrors the posting
/// prerequisites session adapter: inbound Account proof -> Holding work
/// authorization -> session actor for the registered target Company.
/// Permission, scope and purchase gates stay soft-empty at the read layer
/// exactly as in TS (`requireWorkContext` mints, the workflow gates).
#[cfg(feature = "existing-business")]
fn fa_unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "Sign in to continue.",
    )
}

#[cfg(feature = "existing-business")]
fn fa_read_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ASSETS_FINANCIAL_READ_UNAVAILABLE",
        "The native Assets financial read is unavailable.",
    )
}

#[cfg(feature = "existing-business")]
fn fa_header_str<'a>(
    headers: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
    name: &str,
) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

#[cfg(feature = "existing-business")]
fn fa_optional_slug(
    headers: &erpx_platform_runtime_server::public::http_support::HeaderMap,
    name: &str,
) -> Result<Option<String>, BusinessError> {
    match fa_header_str(headers, name) {
        None => Ok(None),
        Some(value)
            if !value.is_empty()
                && value.len() <= 128
                && value.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'-' | b'_')
                }) =>
        {
            Ok(Some(value.to_owned()))
        }
        Some(_) => Err(fa_read_unavailable()),
    }
}

#[cfg(feature = "existing-business")]
struct FinancialAssetsSessionSource {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
}

#[cfg(feature = "existing-business")]
impl FinancialAssetsSessionSource {
    fn new(authorizer: Arc<HoldingWorkAuthorizer>, policy: Arc<AccountPolicy>) -> Self {
        Self { authorizer, policy }
    }

    async fn mint(
        &self,
        company: &str,
        headers: &erpx_platform_runtime_server::public::http_support::HeaderMap,
    ) -> Result<
        erpx_assets_server::public::financial_assets_authority::FinancialAssetsSessionActor,
        BusinessError,
    > {
        use erpx_assets_server::public::financial_assets_authority::FinancialAssetsSessionActor;
        let host = fa_header_str(headers, "host")
            .ok_or_else(fa_unauthenticated)?
            .to_owned();
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(fa_unauthenticated());
        }
        let header_company = fa_header_str(headers, "x-erpx-context-company")
            .ok_or_else(fa_unauthenticated)?;
        if header_company != company {
            return Err(fa_unauthenticated());
        }
        let workspace = HoldingWorkspaceRequest {
            company_id: CompanyId::new(header_company.to_owned())
                .map_err(|_| fa_unauthenticated())?,
            branch_slug: fa_optional_slug(headers, "x-erpx-workspace-branch")?,
            department_slug: fa_optional_slug(headers, "x-erpx-workspace-department")?,
            expected: None,
            mutation: false,
        };
        let target_company = company.to_owned();
        self.authorizer
            .execute(
                &host,
                inbound.into_proof(),
                workspace,
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "assets/financial-assets".to_owned(),
                    api: true,
                },
                move |_connection, current| {
                    let target_company = target_company.clone();
                    Box::pin(async move {
                        let iam = serde_json::to_value(
                            project_queued_command_iam(current)
                                .map_err(|_| fa_read_unavailable())?,
                        )
                        .map_err(|_| fa_read_unavailable())?;
                        let object = iam.as_object().ok_or_else(fa_read_unavailable)?;
                        let strings = |key: &str| -> Vec<String> {
                            object
                                .get(key)
                                .and_then(|value| value.as_array())
                                .map(|values| {
                                    values
                                        .iter()
                                        .filter_map(|value| value.as_str().map(str::to_owned))
                                        .collect()
                                })
                                .unwrap_or_default()
                        };
                        let selected = current.selection();
                        let resolved = selected.workspace();
                        if resolved.company_id.as_str() != target_company {
                            return Err(PgTransactionError::Business(fa_unauthenticated()));
                        }
                        Ok(FinancialAssetsSessionActor {
                            user_id: current.user_id().as_str().to_owned(),
                            company_id: resolved.company_id.as_str().to_owned(),
                            person_user_ids: strings("personUserIds"),
                            beta: current.beta(),
                            holding_scoped: true,
                            branch_id: resolved
                                .branch_id
                                .clone()
                                .map(|id| id.as_str().to_owned()),
                            department_id: resolved
                                .department_id
                                .clone()
                                .map(|id| id.as_str().to_owned()),
                            permissions: strings("permissions"),
                            modules: current.modules().to_vec(),
                        })
                    })
                },
            )
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => fa_unauthenticated(),
            })
    }
}

#[cfg(feature = "existing-business")]
impl erpx_assets_server::public::financial_assets_authority::FinancialAssetsSessionPort
    for FinancialAssetsSessionSource
{
    fn session_actor<'a>(
        &'a self,
        company: &'a str,
        headers: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
    ) -> erpx_assets_server::public::financial_assets_http::FinancialAssetsFuture<
        'a,
        erpx_assets_server::public::financial_assets_authority::FinancialAssetsSessionActor,
    > {
        Box::pin(async move { self.mint(company, headers).await })
    }
}

#[cfg(feature = "existing-business")]
impl erpx_finance_server::public::asset_accounting::AssetAccountingAuthorityPort
    for FinancialAssetsSessionSource
{
    fn actor<'a>(
        &'a self,
        company: &'a str,
        headers: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<
                        erpx_finance_server::public::asset_accounting::AssetAccountingActor,
                        BusinessError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            let session = self.mint(company, headers).await?;
            let mut actor = erpx_finance_server::public::asset_accounting::AssetAccountingActor::new(
                session.user_id,
                session.company_id,
            );
            actor.person_user_ids = session.person_user_ids;
            Ok(actor)
        })
    }
}

/// Release-acceptance backend for the business-readiness releases cutover:
/// resolves the holding session through the work authorizer, then runs the
/// owner application over the holding pool (status via PgReleaseAcceptanceRead,
/// writes via the owner on-pool executors, one transaction per command).
#[cfg(feature = "existing-business")]
struct ReleaseAcceptanceBackend {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    pool: DatabasePool,
}

#[cfg(feature = "existing-business")]
impl erpx_platform_administration_server::public::native_release_acceptance_write::ReleaseAcceptanceWriteHttpBackend
    for ReleaseAcceptanceBackend
{
    fn execute<'a>(
        &'a self,
        request: erpx_platform_administration_server::public::native_release_acceptance_write::ReleaseAcceptanceWriteHttpRequest<'a>,
    ) -> erpx_platform_administration_server::public::native_release_acceptance_write::ReleaseAcceptanceWriteHttpFuture<
        'a,
        erpx_platform_administration_server::public::native_release_acceptance_write::ReleaseAcceptanceWriteHttpResponse,
    > {
        Box::pin(async move {
            use erpx_platform_administration_server::public::native_release_acceptance_write as rel;
            let host = fa_header_str(request.headers, "host")
                .ok_or_else(fa_unauthenticated)?
                .to_owned();
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(fa_unauthenticated());
            }
            let header_company = fa_header_str(request.headers, "x-erpx-context-company")
                .ok_or_else(fa_unauthenticated)?
                .to_owned();
            let kind = request.command.kind;
            let workspace_req = HoldingWorkspaceRequest {
                company_id: CompanyId::new(header_company.clone())
                    .map_err(|_| fa_unauthenticated())?,
                branch_slug: fa_optional_slug(request.headers, "x-erpx-workspace-branch")?,
                department_slug: fa_optional_slug(
                    request.headers,
                    "x-erpx-workspace-department",
                )?,
                expected: None,
                mutation: kind != rel::ReleaseAcceptanceWriteKind::Status,
            };
            let input = request.command.input.clone();
            let key = request.command.idempotency_key.clone();
            let release_id = request.command.id.clone();
            let pool = self.pool.clone();
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_millis() as i64)
                .unwrap_or(0);
            let target_company = header_company.clone();
            self.authorizer
                .execute(
                    &host,
                    inbound.into_proof(),
                    workspace_req,
                    WorkAuthorizationRequest {
                        permission: WorkPermissionRequirement::SelectedAssignment,
                        module: None,
                        destination: "admin/business-readiness".to_owned(),
                        api: true,
                    },
                    move |_connection, current| {
                        let pool = pool.clone();
                        let input = input.clone();
                        let key = key.clone();
                        let release_id = release_id.clone();
                        let target_company = target_company.clone();
                        Box::pin(async move {
                            let selected = current.selection();
                            let ws = selected.workspace();
                            let assignment = selected.assignment();
                            if ws.company_id.as_str() != target_company {
                                return Err(PgTransactionError::Business(fa_unauthenticated()));
                            }
                            let actor = rel::ReleaseAcceptanceActor {
                                company_id: ws.company_id.as_str().to_owned(),
                                user_id: current.user_id().as_str().to_owned(),
                                assignment_id: assignment.id.as_str().to_owned(),
                                company_scope: ws.branch_id.is_none()
                                    && ws.department_id.is_none(),
                                permissions: current.command_iam_metadata().permissions.clone(),
                                software_version: crate::finance_production_release::current_software_version(),
                            };
                            let context = serde_json::json!({
                                "userId": current.user_id().as_str(),
                                "holdingId": current.holding_id().as_str(),
                                "companyId": ws.company_id.as_str(),
                                "branchId": ws.branch_id.as_ref().map(|value| value.as_str()),
                                "departmentId": ws.department_id.as_ref().map(|value| value.as_str()),
                                "branchSlug": ws.branch_slug,
                                "departmentSlug": ws.department_slug,
                                "assignmentId": assignment.id.as_str(),
                                "assignmentVersion": assignment.version,
                                "revision": selected.revision(),
                                "role": assignment.role,
                                "assignmentScopeKind": format!("{:?}", assignment.scope_kind).to_lowercase(),
                                "modules": current.modules(),
                                "permissions": current.command_iam_metadata().permissions,
                                "expiresAt": current.expires_at(),
                            });
                            let data = match kind {
                                rel::ReleaseAcceptanceWriteKind::Status => {
                                    let read = erpx_platform_administration_server::public::native_release_acceptance_read::PgReleaseAcceptanceRead::new(pool);
                                    rel::release_acceptance_status(
                                        &read,
                                        &actor,
                                        release_id.as_deref(),
                                    )
                                    .await
                                    .map_err(PgTransactionError::Business)
                                }
                                rel::ReleaseAcceptanceWriteKind::Submit => {
                                    rel::submit_release_acceptance_on_pool(
                                        pool,
                                        actor,
                                        input,
                                        key,
                                        uuid::Uuid::new_v4().simple().to_string(),
                                        now,
                                    )
                                    .await
                                    .map_err(PgTransactionError::Business)
                                }
                                rel::ReleaseAcceptanceWriteKind::Review => {
                                    let release_id = release_id.ok_or_else(|| {
                                        PgTransactionError::Business(rel::input_invalid())
                                    })?;
                                    rel::review_release_acceptance_on_pool(
                                        pool, actor, release_id, input, key, now,
                                    )
                                    .await
                                    .map_err(PgTransactionError::Business)
                                }
                                rel::ReleaseAcceptanceWriteKind::Revoke => {
                                    let release_id = release_id.ok_or_else(|| {
                                        PgTransactionError::Business(rel::input_invalid())
                                    })?;
                                    rel::revoke_release_acceptance_on_pool(
                                        pool, actor, release_id, input, key, now,
                                    )
                                    .await
                                    .map_err(PgTransactionError::Business)
                                }
                                rel::ReleaseAcceptanceWriteKind::Evidence => {
                                    let release_id = release_id.ok_or_else(|| {
                                        PgTransactionError::Business(rel::input_invalid())
                                    })?;
                                    rel::bind_release_evidence_on_pool(
                                        pool, actor, release_id, input, key, now,
                                    )
                                    .await
                                    .map_err(PgTransactionError::Business)
                                }
                            };
                            Ok(rel::ReleaseAcceptanceWriteHttpResponse {
                                data: data?,
                                context,
                            })
                        })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => fa_read_unavailable(),
                })
        })
    }
}

/// PMS feature-catalogue backend: resolves the holding session through
/// the work authorizer, then runs the owner use cases over the holding
/// pool. Cross-owner readiness facts execute the retained owner kind
/// SQLs (POS/PMS/Finance/Commerce/Organization/Legal rollout facts);
/// release acceptance reads the ungated PA status value per scope;
/// engineering uses the PMS availability probe; inventory acceptance
/// is the static hospitality-evidence gate set. The rollout change
/// runs the owner writer on one serializable unit with the workflow
/// command fingerprint as `request_hash`.
#[cfg(feature = "existing-business")]
struct FeatureCatalogueBackend {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    pool: DatabasePool,
}

#[cfg(feature = "existing-business")]
type FeatureCatalogueTxError = PgTransactionError<BusinessError>;

#[cfg(feature = "existing-business")]
fn fc_business(error: FeatureCatalogueTxError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => fa_read_unavailable(),
    }
}

#[cfg(feature = "existing-business")]
async fn fc_kind_exists<'q>(
    connection: &mut sqlx::PgConnection,
    sql: &'q str,
    company_id: &'q str,
) -> Result<bool, sqlx::Error> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for _ in 0..sql.matches('?').count() {
        query = query.bind(company_id);
    }
    query
        .fetch_optional(&mut *connection)
        .await
        .map(|row| row.is_some())
}

#[cfg(feature = "existing-business")]
fn fc_inventory_accepted() -> Vec<String> {
    use std::sync::OnceLock;
    static ACCEPTED: OnceLock<Vec<String>> = OnceLock::new();
    ACCEPTED
        .get_or_init(|| {
            let summary: serde_json::Value = serde_json::from_str(include_str!(
                "../../catalogue/src/hospitality-evidence.generated.json"
            ))
            .expect("hospitality evidence summary must be valid JSON");
            let mut ids = Vec::new();
            if let Some(entries) = summary.as_object() {
                for (id, gates) in entries {
                    let accepted = ["automated", "browser", "provider", "production"]
                        .iter()
                        .all(|gate| gates.get(gate).and_then(|v| v.as_bool()) == Some(true));
                    if accepted {
                        ids.push(id.clone());
                    }
                }
            }
            ids
        })
        .clone()
}

#[cfg(feature = "existing-business")]
async fn fc_accepted(
    pool: &DatabasePool,
    company_id: &str,
    scope: erpx_platform_administration_server::public::release_predicate::ReleaseScopeVersion,
) -> Result<bool, BusinessError> {
    use erpx_platform_administration_server::public::native_release_acceptance_write as rel;
    let read =
        erpx_platform_administration_server::public::native_release_acceptance_read::PgReleaseAcceptanceRead::new(
            pool.clone(),
        );
    let value = rel::release_acceptance_status_value(
        &read,
        company_id,
        &crate::finance_production_release::current_software_version(),
        None,
        scope,
    )
    .await?;
    Ok(value["state"].as_str() == Some("passed"))
}

#[cfg(feature = "existing-business")]
async fn fc_external_facts(
    pool: DatabasePool,
    company_id: &str,
) -> Result<erpx_pms_server::public::feature_catalogue::FeatureCatalogueExternalFacts, BusinessError>
{
    use erpx_pms_server::public::feature_catalogue::FeatureCatalogueExternalFacts;
    use std::collections::BTreeMap;
    let company = company_id.to_owned();
    let (readiness, engineering) = PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let company = company.clone();
            Box::pin(async move {
                let pos_sql = erpx_pos_server::public::attachment_policy_reads::sql(
                    "pos_read_pms_rollout_facts",
                )
                .ok_or_else(|| PgTransactionError::Business(fa_read_unavailable()))?;
                let pms_statement = erpx_pms_server::public::native_read_sql::read_statement(
                    erpx_pms_server::public::native_read_sql::PMS_RD_ROLLOUT_SETUP_READY,
                )
                .ok_or_else(|| PgTransactionError::Business(fa_read_unavailable()))?;
                let finance_statement = erpx_finance_server::public::native_finance_read::read_statement(
                    "finance_rd_pms_rollout_finance_ready",
                )
                .ok_or_else(|| PgTransactionError::Business(fa_read_unavailable()))?;
                let warehouse_statement = erpx_commerce_server::public::native_commerce_read_sql::read_statement(
                    erpx_commerce_server::public::native_commerce_read_sql::RD_PMS_WAREHOUSE_ACTIVE,
                )
                .ok_or_else(|| PgTransactionError::Business(fa_read_unavailable()))?;
                let settings_statement = erpx_commerce_server::public::native_commerce_read_sql::read_statement(
                    erpx_commerce_server::public::native_commerce_read_sql::RD_PMS_SETTINGS_EXISTS,
                )
                .ok_or_else(|| PgTransactionError::Business(fa_read_unavailable()))?;
                let organization_sql =
                    erpx_organization_server::public::sql_for(
                        "pms_rollout_active_branch",
                        &[serde_json::Value::String(company.clone())],
                    )
                    .ok_or_else(|| PgTransactionError::Business(fa_read_unavailable()))?;
                let legal_sql =
                    erpx_legal_server::public::legal_read_plan::legal_read_plan_sql(
                        "legal_rd_settings_enabled_flag",
                    )
                    .ok_or_else(|| PgTransactionError::Business(fa_read_unavailable()))?;
                let pos = fc_kind_exists(connection, pos_sql, &company).await?;
                let pms = fc_kind_exists(connection, pms_statement.sql, &company).await?;
                let finance =
                    fc_kind_exists(connection, finance_statement.sql, &company).await?;
                let inventory =
                    fc_kind_exists(connection, warehouse_statement.sql, &company).await?;
                let organization =
                    fc_kind_exists(connection, &organization_sql, &company).await?;
                let commerce =
                    fc_kind_exists(connection, settings_statement.sql, &company).await?;
                let legal = fc_kind_exists(connection, legal_sql, &company).await?;
                let engineering = erpx_pms_server::public::feature_availability::PgFeatureAvailability::new(
                    connection,
                )
                .engineering(&company)
                .await?;
                let mut readiness = BTreeMap::new();
                readiness.insert("pos".to_owned(), pos);
                readiness.insert("pms".to_owned(), pms);
                readiness.insert("finance".to_owned(), finance);
                readiness.insert("inventory".to_owned(), inventory);
                readiness.insert("organization".to_owned(), organization);
                readiness.insert("procurement".to_owned(), commerce);
                readiness.insert("sales".to_owned(), commerce);
                readiness.insert("legal".to_owned(), legal);
                Ok((readiness, engineering))
            })
        })
        .await
        .map_err(fc_business)?;
    use erpx_platform_administration_server::public::release_predicate::ReleaseScopeVersion;
    let production_accepted = fc_accepted(&pool, company_id, ReleaseScopeVersion::Production).await?;
    let legal_accepted = fc_accepted(&pool, company_id, ReleaseScopeVersion::Legal).await?;
    Ok(FeatureCatalogueExternalFacts {
        readiness,
        production_accepted,
        legal_accepted,
        engineering,
        inventory_accepted: fc_inventory_accepted(),
    })
}

#[cfg(feature = "existing-business")]
struct FeatureCatalogueFactsSource {
    pool: DatabasePool,
}

#[cfg(feature = "existing-business")]
impl erpx_pms_server::public::feature_catalogue::FeatureCatalogueFactsPort
    for FeatureCatalogueFactsSource
{
    type Error = FeatureCatalogueTxError;

    fn external_facts<'a>(
        &'a self,
        company_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<
        'a,
        erpx_pms_server::public::feature_catalogue::FeatureCatalogueExternalFacts,
        Self::Error,
    > {
        let pool = self.pool.clone();
        let company_id = company_id.to_owned();
        Box::pin(async move {
            fc_external_facts(pool, &company_id)
                .await
                .map_err(PgTransactionError::Business)
        })
    }
}

#[cfg(feature = "existing-business")]
struct FeatureCatalogueReadSource {
    pool: DatabasePool,
}

#[cfg(feature = "existing-business")]
impl erpx_pms_server::public::feature_catalogue::FeatureCatalogueReadRepository
    for FeatureCatalogueReadSource
{
    type Error = FeatureCatalogueTxError;

    fn rollouts<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<
        'a,
        Vec<erpx_pms_server::public::feature_catalogue::FeatureRolloutRow>,
        Self::Error,
    > {
        let pool = self.pool.clone();
        let company_id = company_id.to_owned();
        Box::pin(async move {
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company_id = company_id.clone();
                    Box::pin(async move {
                        erpx_pms_server::public::feature_catalogue::PgFeatureCatalogueRead::new(
                            connection,
                        )
                        .rollouts(&company_id)
                        .await
                    })
                })
                .await
        })
    }
}

#[cfg(feature = "existing-business")]
struct FeatureCatalogueAcceptanceSource {
    pool: DatabasePool,
}

#[cfg(feature = "existing-business")]
impl erpx_pms_server::public::feature_catalogue::FeatureReleaseAcceptancePort
    for FeatureCatalogueAcceptanceSource
{
    type Error = FeatureCatalogueTxError;

    fn accepted<'a>(
        &'a self,
        company_id: &'a str,
        legal_scope: bool,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, bool, Self::Error> {
        use erpx_platform_administration_server::public::release_predicate::ReleaseScopeVersion;
        let pool = self.pool.clone();
        let company_id = company_id.to_owned();
        Box::pin(async move {
            let scope = if legal_scope {
                ReleaseScopeVersion::Legal
            } else {
                ReleaseScopeVersion::Production
            };
            fc_accepted(&pool, &company_id, scope)
                .await
                .map_err(PgTransactionError::Business)
        })
    }
}

#[cfg(feature = "existing-business")]
fn fc_command_actor(
    current: &erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext,
) -> erpx_workflow_server::public::commands::CommandActor {
    use erpx_identity_access_server::public::work_context::WorkScopeKind;
    use erpx_workflow_server::public::commands::{CommandActor, CommandField, WorkAuthority};
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    let scope_field = |node: Option<&erpx_platform_shared_server::public::RecordId>| {
        node.map(|node| CommandField::Value(node.as_str().to_owned()))
            .unwrap_or(CommandField::Null)
    };
    CommandActor {
        user_id: current.user_id().clone(),
        assignment_id: assignment.id.clone(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.clone(),
        branch_id: scope_field(workspace.branch_id.as_ref()),
        department_id: scope_field(workspace.department_id.as_ref()),
        authority: CommandField::Value(WorkAuthority {
            session_id: current.session_id().as_str().into(),
            revision: selected.revision(),
            assignment_version: assignment.version,
        }),
        iam: CommandField::Omitted,
        assignment_scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .into(),
        assignment_scope_node_id: assignment
            .scope_node_id
            .as_ref()
            .map(|node| node.as_str().to_owned()),
    }
}

#[cfg(feature = "existing-business")]
impl erpx_pms_server::public::feature_catalogue::FeatureCatalogueHttpBackend
    for FeatureCatalogueBackend
{
    fn catalogue<'a>(
        &'a self,
        request: erpx_pms_server::public::feature_catalogue::FeatureCatalogueRequest<'a>,
    ) -> erpx_pms_server::public::feature_catalogue::FeatureCatalogueHttpFuture<
        'a,
        Vec<erpx_pms_server::public::feature_catalogue::FeatureCatalogueView>,
    > {
        Box::pin(async move {
            use erpx_pms_server::public::feature_catalogue as fc;
            use erpx_pms_server::public::room_board::PmsBoardActor;
            let host = fa_header_str(request.headers, "host")
                .ok_or_else(fa_unauthenticated)?
                .to_owned();
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(fa_unauthenticated());
            }
            let header_company = fa_header_str(request.headers, "x-erpx-context-company")
                .ok_or_else(fa_unauthenticated)?
                .to_owned();
            if header_company != request.company_id {
                return Err(fa_unauthenticated());
            }
            let workspace_req = HoldingWorkspaceRequest {
                company_id: CompanyId::new(header_company.clone())
                    .map_err(|_| fa_unauthenticated())?,
                branch_slug: fa_optional_slug(request.headers, "x-erpx-workspace-branch")?,
                department_slug: fa_optional_slug(request.headers, "x-erpx-workspace-department")?,
                expected: None,
                mutation: false,
            };
            let pool = self.pool.clone();
            let target_company = header_company.clone();
            self.authorizer
                .execute(
                    &host,
                    inbound.into_proof(),
                    workspace_req,
                    WorkAuthorizationRequest {
                        permission: WorkPermissionRequirement::SelectedAssignment,
                        module: None,
                        destination: "admin/feature-catalogue".to_owned(),
                        api: true,
                    },
                    move |_connection, current| {
                        let pool = pool.clone();
                        let target_company = target_company.clone();
                        Box::pin(async move {
                            let selected = current.selection();
                            let ws = selected.workspace();
                            if ws.company_id.as_str() != target_company {
                                return Err(PgTransactionError::Business(fa_unauthenticated()));
                            }
                            let actor = PmsBoardActor {
                                user_id: current.user_id().as_str().to_owned(),
                                company_id: ws.company_id.as_str().to_owned(),
                                branch_id: ws
                                    .branch_id
                                    .clone()
                                    .map(|id| id.as_str().to_owned()),
                                department_id: ws
                                    .department_id
                                    .clone()
                                    .map(|id| id.as_str().to_owned()),
                                permissions: current
                                    .command_iam_metadata()
                                    .permissions
                                    .clone(),
                                modules: current.modules().to_vec(),
                                expires_at: current.expires_at(),
                            };
                            let mut read = FeatureCatalogueReadSource { pool: pool.clone() };
                            let facts = FeatureCatalogueFactsSource { pool };
                            fc::company_feature_catalogue(
                                &mut read,
                                &facts,
                                &actor,
                                fc::registry_entries(),
                                fc::production_environment(),
                            )
                            .await
                        })
                    },
                )
                .await
                .map_err(fc_business)
        })
    }

    fn change<'a>(
        &'a self,
        request: erpx_pms_server::public::feature_catalogue::FeatureCatalogueChangeRequest<'a>,
    ) -> erpx_pms_server::public::feature_catalogue::FeatureCatalogueHttpFuture<
        'a,
        erpx_pms_server::public::feature_catalogue::FeatureRolloutChangeResult,
    > {
        Box::pin(async move {
            use erpx_pms_server::public::feature_catalogue as fc;
            use erpx_pms_server::public::room_board::PmsBoardActor;
            let host = fa_header_str(request.headers, "host")
                .ok_or_else(fa_unauthenticated)?
                .to_owned();
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(fa_unauthenticated());
            }
            let header_company = fa_header_str(request.headers, "x-erpx-context-company")
                .ok_or_else(fa_unauthenticated)?
                .to_owned();
            if header_company != request.company_id {
                return Err(fa_unauthenticated());
            }
            let workspace_req = HoldingWorkspaceRequest {
                company_id: CompanyId::new(header_company.clone())
                    .map_err(|_| fa_unauthenticated())?,
                branch_slug: fa_optional_slug(request.headers, "x-erpx-workspace-branch")?,
                department_slug: fa_optional_slug(request.headers, "x-erpx-workspace-department")?,
                expected: None,
                mutation: true,
            };
            let input = request.input.clone();
            let key = request.key.clone();
            let pool = self.pool.clone();
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_millis() as i64)
                .unwrap_or(0);
            let target_company = header_company.clone();
            self.authorizer
                .execute(
                    &host,
                    inbound.into_proof(),
                    workspace_req,
                    WorkAuthorizationRequest {
                        permission: WorkPermissionRequirement::SelectedAssignment,
                        module: None,
                        destination: "admin/feature-catalogue".to_owned(),
                        api: true,
                    },
                    move |_connection, current| {
                        let pool = pool.clone();
                        let input = input.clone();
                        let key = key.clone();
                        let target_company = target_company.clone();
                        Box::pin(async move {
                            let selected = current.selection();
                            let ws = selected.workspace();
                            if ws.company_id.as_str() != target_company {
                                return Err(PgTransactionError::Business(fa_unauthenticated()));
                            }
                            let actor = PmsBoardActor {
                                user_id: current.user_id().as_str().to_owned(),
                                company_id: ws.company_id.as_str().to_owned(),
                                branch_id: ws.branch_id.clone().map(|id| id.as_str().to_owned()),
                                department_id: ws
                                    .department_id
                                    .clone()
                                    .map(|id| id.as_str().to_owned()),
                                permissions: current
                                    .command_iam_metadata()
                                    .permissions
                                    .clone(),
                                modules: current.modules().to_vec(),
                                expires_at: current.expires_at(),
                            };
                            let record_id = input.command_id(&actor.company_id);
                            let input_value = serde_json::json!({
                                "moduleId": input.module_id,
                                "state": input.state,
                                "expectedVersion": input.expected_version,
                                "reason": input.reason,
                            });
                            let hash = erpx_workflow_server::public::commands::command_fingerprint(
                                &fc_command_actor(&current),
                                fc::FEATURE_ROLLOUT_OPERATION,
                                &record_id,
                                &erpx_workflow_server::public::commands::CommandJson::from_serializable(
                                    &input_value,
                                )
                                .map_err(PgTransactionError::Business)?,
                            )
                            .map_err(PgTransactionError::Business)?;
                            PgUnitOfWork::new(pool.clone())
                                .run::<_, BusinessError, _>(
                                    TransactionOptions::default(),
                                    move |connection| {
                                        let actor = actor.clone();
                                        let input = input.clone();
                                        let key = key.clone();
                                        let hash = hash.clone();
                                        let acceptance_pool = pool.clone();
                                        Box::pin(async move {
                                            let mut writer =
                                                fc::PgFeatureRolloutWriter::new(connection);
                                            let acceptance = FeatureCatalogueAcceptanceSource {
                                                pool: acceptance_pool,
                                            };
                                            fc::change_company_feature_rollout(
                                                &mut writer,
                                                &acceptance,
                                                &actor,
                                                &input,
                                                &key,
                                                &hash,
                                                fc::registry_entries(),
                                                fc::production_environment(),
                                                now,
                                            )
                                            .await
                                        })
                                    },
                                )
                                .await
                        })
                    },
                )
                .await
                .map_err(fc_business)
        })
    }
}

/// Commercial purchased-access reads for the financial-assets gates
/// (OC815): `assets.register`, `finance.asset-recognition` and
/// `finance.asset-disposal` purposes on the Holding pool, enforced mode,
/// mirroring the posting prerequisites purchase adapter. Unreadable
/// purchase facts error; access is never fabricated.
#[cfg(feature = "existing-business")]
struct FinancialAssetsPurchaseSource {
    holding: HoldingId,
    pool: DatabasePool,
}

#[cfg(feature = "existing-business")]
impl erpx_assets_server::public::financial_assets_authority::FinancialAssetsPurchasePort
    for FinancialAssetsPurchaseSource
{
    fn purchased_accesses<'a>(
        &'a self,
        company: &'a str,
    ) -> erpx_assets_server::public::financial_assets_http::FinancialAssetsFuture<
        'a,
        erpx_assets_server::public::financial_assets_authority::FinancialPurchasedAccess,
    > {
        Box::pin(async move {
            use erpx_assets_server::public::financial_assets_authority::{
                FinancialPurchasedAccess, PurchasedCapability,
            };
            const CAPABILITIES: [&str; 3] = [
                "assets.register",
                "finance.asset-recognition",
                "finance.asset-disposal",
            ];
            let catalogue =
                current_package_catalogue().map_err(|_| fa_read_unavailable())?;
            let company_id = CompanyId::new(company.to_owned())
                .map_err(|_| fa_read_unavailable())?;
            let mut connection = self
                .pool
                .raw()
                .acquire()
                .await
                .map_err(|_| fa_read_unavailable())?;
            let mut reader = erpx_commercial_server::public::purchases::PgCompanyPurchaseReader::new(
                self.holding.clone(),
                company_id,
                &mut connection,
                &catalogue,
            );
            let now = TimestampMillis::new(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|elapsed| elapsed.as_millis().min(i64::MAX as u128) as i64)
                    .unwrap_or(0),
            );
            let wanted: Vec<String> = CAPABILITIES.iter().map(|value| (*value).to_owned()).collect();
            let mut flags: BTreeMap<(String, &'static str), bool> = BTreeMap::new();
            for (purpose, axis) in [
                (
                    erpx_commercial_server::public::purchases::CapabilityPurpose::History,
                    "history",
                ),
                (
                    erpx_commercial_server::public::purchases::CapabilityPurpose::NewWork,
                    "new_work",
                ),
                (
                    erpx_commercial_server::public::purchases::CapabilityPurpose::SettleExisting,
                    "settle_existing",
                ),
            ] {
                let inspection = reader
                    .inspect(
                        &erpx_commercial_server::public::purchases::PurchaseRequest {
                            capabilities: wanted.clone(),
                            purpose,
                            mode: erpx_commercial_server::public::purchases::PackageEnforcementMode::Enforced,
                        },
                        now,
                    )
                    .await
                    .map_err(|_| fa_read_unavailable())?;
                for access in &inspection.access {
                    flags.insert((access.capability.clone(), axis), access.allowed_by_mode);
                }
            }
            let capability = |name: &str| -> Result<PurchasedCapability, BusinessError> {
                let get = |axis: &'static str| {
                    flags
                        .get(&(name.to_owned(), axis))
                        .copied()
                        .ok_or_else(fa_read_unavailable)
                };
                Ok(PurchasedCapability {
                    new_work: get("new_work")?,
                    settle_existing: get("settle_existing")?,
                    history: get("history")?,
                })
            };
            Ok(FinancialPurchasedAccess {
                register: capability("assets.register")?,
                recognition: capability("finance.asset-recognition")?,
                disposal: capability("finance.asset-disposal")?,
            })
        })
    }
}

async fn canonical_public_booking_response(
    response: axum::response::Response,
) -> axum::response::Response {
    if response.status() != axum::http::StatusCode::OK {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, 64 * 1024 * 1024).await else {
        parts.status = axum::http::StatusCode::BAD_GATEWAY;
        parts.headers.remove(axum::http::header::CONTENT_LENGTH);
        return axum::response::Response::from_parts(parts, axum::body::Body::empty());
    };
    let rewritten = serde_json::from_slice::<serde_json::Value>(&bytes).ok().and_then(|mut value| {
        erpx_work_projection_server::public::work_navigation_http::canonical_destination_links(&mut value);
        serde_json::to_vec(&value).ok()
    });
    match rewritten {
        Some(out) if out != bytes.as_ref() => {
            parts.headers.remove(axum::http::header::CONTENT_LENGTH);
            axum::response::Response::from_parts(parts, axum::body::Body::from(out))
        }
        _ => axum::response::Response::from_parts(parts, axum::body::Body::from(bytes)),
    }
}

async fn assemble_checked(
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    control_read: Option<&DatabasePool>,
    holding_reads: &std::collections::BTreeMap<String, DatabasePool>,
    holding_projections: &std::collections::BTreeMap<String, DatabasePool>,
    clock: Arc<dyn Clock + Send + Sync>,
    secrets: Arc<dyn AuthenticationSecrets>,
) -> Result<CheckedAssembly, &'static str> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");
    let control_files = load_migrations(&root, MigrationTrack::Control)
        .await
        .map_err(|_| "PRIVATE_API_REVIEWED_SCHEMA_UNAVAILABLE")?;
    let holding_files = load_migrations(&root, MigrationTrack::HoldingWrite)
        .await
        .map_err(|_| "PRIVATE_API_REVIEWED_SCHEMA_UNAVAILABLE")?;
    verify_current_migration_inventory(&pools[0], MigrationTrack::Control, &control_files)
        .await
        .map_err(|_| "PRIVATE_API_SCHEMA_MISMATCH")?;
    for pool in &pools[1..] {
        verify_current_migration_inventory(pool, MigrationTrack::HoldingWrite, &holding_files)
            .await
            .map_err(|_| "PRIVATE_API_SCHEMA_MISMATCH")?;
    }
    let registry = config.holdings_registry.clone();
    PgRequestLease::new(pools[0].clone())
        .run(move |c| {
            Box::pin(async move {
                lock_holding_binding_sources(c).await?;
                registry.verify_startup(c).await
            })
        })
        .await
        .map_err(|_| "PRIVATE_API_BINDINGS_MISMATCH")?;
    // One shared bounded password worker, never one independent limit per route.
    let passwords = Arc::new(
        Argon2Passwords::new(config.password_workers)
            .map_err(|_| "PRIVATE_API_PASSWORD_WORKER_UNAVAILABLE")?,
    );
    let writers = config
        .holdings
        .iter()
        .enumerate()
        .map(|(i, h)| {
            (
                h.registration.holding_id.clone(),
                AccountHoldingWriter {
                    write_binding: h.registration.write_binding.clone(),
                    pool: pools[i + 1].clone(),
                },
            )
        })
        .collect::<BTreeMap<_, _>>();
    let invalidation = Arc::new(
        PostgresAccountWorkContextInvalidation::new(writers, clock.clone())
            .map_err(|_| "PRIVATE_API_BINDINGS_MISMATCH")?,
    );
    let auth = Arc::new(
        AccountAuthentication::new(
            (*config.policy).clone(),
            Arc::new(
                PostgresAccountRepository::from_control_database(
                    pools[0].clone(),
                    config.environment.clone(),
                    config.policy.require_email_verification,
                    invalidation.clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_ACCOUNT_UNAVAILABLE")?,
            ),
            passwords.clone(),
            secrets.clone(),
            clock.clone(),
        )
        .map_err(|_| "PRIVATE_API_ACCOUNT_UNAVAILABLE")?,
    );
    #[cfg(feature = "directory-ldaps")]
    let directory_routers = directory_routers(
        config,
        pools,
        clock.clone(),
        secrets.clone(),
        invalidation.clone(),
        auth.clone(),
    )
    .await?;
    #[cfg(feature = "directory-ldaps")]
    let (directory_sign_in, directory_source, directory_connection) = match directory_routers {
        Some(routers) => (Some(routers.sign_in), routers.source, routers.connection),
        None => (None, None, None),
    };
    #[cfg(not(feature = "directory-ldaps"))]
    let (directory_sign_in, directory_source, directory_connection): (
        Option<Router>,
        Option<Router>,
        Option<Router>,
    ) = (None, None, None);
    let directory_sign_in_mounted = directory_sign_in.is_some();
    let directory_source_mounted = directory_source.is_some();
    let directory_connection_mounted = directory_connection.is_some();
    let operator_data_dir = std::env::var_os("ERPX_DATA_DIR")
        .map(std::path::PathBuf::from)
        .filter(|data_dir| data_dir.is_absolute());
    // With an operator data dir, native operator readiness owns public
    // /api/ready; the foundation migration probe must not also register it
    // (axum merge panics on the duplicate method route).
    let mut router = (if operator_data_dir.is_some() {
        foundation_router_without_ready()
    } else {
        foundation_router()
    })
    .merge(
        crate::account_time_preference_http::browser_time_preference_router(
            pools[0].clone(),
            config.policy.clone(),
            config.holdings_registry.clone(),
            Arc::new(SharedClock(clock.clone())),
        ),
    );
    if let Some(data_dir) = operator_data_dir {
        use erpx_platform_runtime_server::public::native_r3_ready::{
            ControlReadySource, r3_ready_router,
        };
        router = router.merge(r3_ready_router(ControlReadySource::new(
            pools[0].clone(),
            data_dir,
        )));
    }
    if config.profile == Profile::Test {
        router = router.merge(test_account_password_hash_router());
    }
    if let Some(keys) = &config.account_security_keys {
        use erpx_identity_access_server::public::{
            account_security::*, account_security_http::account_security_router,
        };
        let mfa = PostgresAccountMfa::new(
            pools[0].clone(),
            config.environment.clone(),
            keys.clone(),
            clock.clone(),
            config.holdings_registry.clone(),
        )
        .map_err(|_| "PRIVATE_API_ACCOUNT_SECURITY_CONFIGURATION_INVALID")?;
        let repository = PostgresAccountSecurity::new(
            pools[0].clone(),
            config.environment.clone(),
            clock.clone(),
            invalidation.clone(),
            keys.clone(),
            config.holdings_registry.clone(),
        )
        .map_err(|_| "PRIVATE_API_ACCOUNT_SECURITY_CONFIGURATION_INVALID")?;
        let security = AccountSecurity::new(
            (*config.policy).clone(),
            Arc::new(mfa),
            Arc::new(repository),
            secrets.clone(),
        )
        .map_err(|_| "PRIVATE_API_ACCOUNT_SECURITY_CONFIGURATION_INVALID")?;
        router = router.merge(account_security_router(Arc::new(security)));

        use erpx_identity_access_server::public::{
            recovery::{
                EmergencyAccess, PgRecoveryCommands, PgRecoveryRegistry, RecoveryCommands, target,
            },
            recovery_http::recovery_router,
        };
        let commands = |pool: DatabasePool| -> Arc<dyn RecoveryCommands> {
            Arc::new(PgRecoveryCommands::new(
                pool,
                config.environment.clone(),
                keys.clone(),
                config.holdings_registry.clone(),
            ))
        };
        let holdings = config
            .holdings
            .iter()
            .enumerate()
            .map(|(index, holding)| {
                target(
                    commands(pools[index + 1].clone()),
                    String::new(),
                    Some(holding.registration.slug.clone()),
                    holding.registration.slug.clone(),
                )
            })
            .collect();
        let registry = Arc::new(PgRecoveryRegistry::new(
            target(
                commands(pools[0].clone()),
                "platform".into(),
                None,
                String::new(),
            ),
            holdings,
        ));
        router = router.merge(recovery_router(Arc::new(EmergencyAccess::new(
            (*config.policy).clone(),
            secrets.clone(),
            registry,
            clock.clone(),
        ))));
    }

    let invitation_authority = Arc::new(PostgresInvitationCredentialAuthority::new(
        config
            .holdings
            .iter()
            .enumerate()
            .map(|(i, h)| (h.registration.holding_id.clone(), pools[i + 1].clone()))
            .collect(),
        clock.clone(),
    ));
    let mail_keyring = Arc::new(
        AccountMailKeyring::new(
            "erpx-development".into(),
            vec![("erpx-development".into(), [7u8; 32])],
        )
        .map_err(|_| "PRIVATE_API_ACCOUNT_UNAVAILABLE")?,
    );
    let credentials = Arc::new(
        AccountCredentials::new(
            (*config.policy).clone(),
            Arc::new(
                PostgresAccountCredentials::from_control_database(
                    pools[0].clone(),
                    config.environment.clone(),
                    invitation_authority.clone(),
                    invalidation.clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_ACCOUNT_UNAVAILABLE")?,
            ),
            passwords.clone(),
            secrets.clone(),
            mail_keyring.clone(),
            clock.clone(),
        )
        .map_err(|_| "PRIVATE_API_ACCOUNT_UNAVAILABLE")?,
    );
    router = router.merge(
        account_credentials_router(auth.clone(), credentials.clone())
            .map_err(|_| "PRIVATE_API_ACCOUNT_UNAVAILABLE")?,
    );
    let invitations_repository = Arc::new(PostgresAccountInvitations::new(
        pools[0].clone(),
        config
            .holdings
            .iter()
            .enumerate()
            .map(|(i, h)| (h.registration.holding_id.clone(), pools[i + 1].clone()))
            .collect(),
        clock.clone(),
    ));
    let invitations = Arc::new(AccountInvitations::new(
        invitations_repository,
        credentials.clone(),
        passwords.clone(),
        secrets.clone(),
        clock.clone(),
    ));
    router = router.merge(
        account_invitations_router(auth.clone(), invitations)
            .map_err(|_| "PRIVATE_API_ACCOUNT_UNAVAILABLE")?,
    );
    let legal_enrollment_state = Arc::new(LegalEnrollmentState {
        credentials: credentials.clone(),
        account_origin: config.policy.account_origin.clone(),
        holdings: config
            .holdings
            .iter()
            .enumerate()
            .map(|(index, holding)| {
                (
                    holding.registration.holding_id.as_str().to_owned(),
                    holding.registration.slug.clone(),
                    pools[index + 1].clone(),
                )
            })
            .collect(),
        secret: Arc::new(
            std::env::var("BETTER_AUTH_SECRET")
                .unwrap_or_default()
                .into_bytes(),
        ),
        clock: clock.clone(),
    });
    router = router.merge(legal_enrollment_router(legal_enrollment_state));

    if config.account_bootstrap {
        let sso_policy = SsoPolicy::new((*config.policy).clone())
            .map_err(|_| "PRIVATE_API_ACCOUNT_UNAVAILABLE")?;
        let sso = Arc::new(AccountSso::new(
            sso_policy.clone(),
            Arc::new(PostgresAccountSso::from_control_database(
                pools[0].clone(),
                sso_policy,
                clock.clone(),
                config.holdings_registry.clone(),
            )),
            Arc::new(SystemSsoCryptography),
            secrets,
            clock.clone(),
        ));
        router = router
            .merge(account_auth_router(auth))
            .merge(account_sso_router(sso));
    } else {
        router = router.merge(account_session_router(auth));
    }
    if let Some(directory) = directory_sign_in {
        router = router.merge(directory);
    }
    if let Some(directory) = directory_source {
        router = router.merge(directory);
    }
    if let Some(directory) = directory_connection {
        router = router.merge(directory);
    }
    let mut generic_attachment_targets: BTreeSet<(String, String)> = BTreeSet::new();
    let mut finance_targets = BTreeSet::new();
    let mut finance_service_invoice_targets = BTreeSet::new();
    #[cfg(feature = "finance-field-write")]
    let mut finance_service_invoice_post_targets = BTreeSet::new();
    #[cfg(not(feature = "finance-field-write"))]
    let finance_service_invoice_post_targets = BTreeSet::new();
    #[cfg(feature = "finance-field-write")]
    let mut finance_service_receipt_targets = BTreeSet::new();
    #[cfg(not(feature = "finance-field-write"))]
    let finance_service_receipt_targets = BTreeSet::new();
    #[cfg(feature = "finance-field-write")]
    let mut finance_post_targets = BTreeSet::new();
    #[cfg(not(feature = "finance-field-write"))]
    let finance_post_targets = BTreeSet::new();
    #[cfg(feature = "finance-field-write")]
    let mut finance_create_targets = BTreeSet::new();
    #[cfg(not(feature = "finance-field-write"))]
    let finance_create_targets = BTreeSet::new();
    #[cfg(feature = "finance-field-write")]
    let mut finance_edit_targets = BTreeSet::new();
    #[cfg(not(feature = "finance-field-write"))]
    let finance_edit_targets = BTreeSet::new();
    #[cfg(feature = "finance-field-write")]
    let mut finance_reversal_targets = BTreeSet::new();
    #[cfg(not(feature = "finance-field-write"))]
    let finance_reversal_targets = BTreeSet::new();
    let mut service_read_targets = BTreeSet::new();
    let mut service_workspace_targets = BTreeSet::new();
    let mut service_parts_posting_targets = BTreeSet::new();
    let mut service_parts_prerequisite_targets = BTreeSet::new();
    let mut service_stock_setup_targets = BTreeSet::new();
    let mut service_initial_count_targets = BTreeSet::new();
    let mut field_attachment_targets = BTreeSet::new();
    let mut withdrawal_field_configs: BTreeMap<
        HoldingId,
        BTreeMap<CompanyId, FieldServiceReservationReadConfiguration>,
    > = BTreeMap::new();
    let mut field_attachment_bind_targets = BTreeSet::new();
    let mut service_work_targets = BTreeSet::new();
    let mut service_source_record_targets = BTreeSet::new();
    let mut service_detail_targets = BTreeSet::new();
    let mut service_reservation_targets = BTreeSet::new();
    let mut service_issue_targets = BTreeSet::new();
    let mut service_request_targets = BTreeSet::new();
    let mut service_order_create_targets = BTreeSet::new();
    let mut service_visit_targets = BTreeSet::new();
    let mut service_billing_targets = BTreeSet::new();
    let mut service_agreement_review_targets = BTreeSet::new();
    let mut service_agreement_create_targets = BTreeSet::new();
    #[cfg(not(feature = "finance-field-write"))]
    if !config.finance_journal_posts.is_empty()
        || !config.finance_field_service_journal_posts.is_empty()
        || !config.finance_journal_creates.is_empty()
        || !config.finance_journal_edits.is_empty()
        || !config.finance_journal_reversals.is_empty()
    {
        return Err("PRIVATE_API_FINANCE_CONFIGURATION_INVALID");
    }
    let platform_administration_store = Arc::new(
        erpx_platform_administration_server::public::platform_operations::PgPlatformAdministration::new(
            pools[0].clone(),
            config
                .holdings
                .iter()
                .enumerate()
                .filter(|(_, h)| {
                    !matches!(h.registration.holding_id.as_str(), "h003" | "erpx")
                })
                .map(|(i, h)| {
                    erpx_platform_administration_server::public::platform_operations::PlatformHoldingDatabase {
                        identity: erpx_platform_administration_server::public::platform_operations::PlatformHoldingIdentity {
                            id: h.registration.holding_id.as_str().to_owned(),
                            slug: h.registration.slug.clone(),
                            display_name: h.registration.slug.clone(),
                        },
                        pool: pools[i + 1].clone(),
                    }
                })
                .collect(),
            holding_files.clone(),
        )
        .map_err(|_| "PRIVATE_API_PLATFORM_ADMINISTRATION_CONFIGURATION_INVALID")?,
    );
    let platform_administration_slots = vec![
        erpx_platform_administration_server::public::platform_operations::PlatformResourceSlot {
            id: "h004".into(),
            write: "H004_DB".into(),
            read: "H004_READ_DB".into(),
            files: "H004_FILES".into(),
            beta: false,
            internal: false,
        },
    ];
    let platform_administration_holdings: Vec<
        erpx_platform_administration_server::public::platform_operations::PlatformHoldingIdentity,
    > = config
        .holdings
        .iter()
        .map(|h| {
            erpx_platform_administration_server::public::platform_operations::PlatformHoldingIdentity {
                id: h.registration.holding_id.as_str().to_owned(),
                slug: h.registration.slug.clone(),
                display_name: h.registration.slug.clone(),
            }
        })
        .collect();
    // Platform Administration has its own explicit Company binding. Its target
    // must not depend on a Finance journal read or another business scope.
    let mut platform_administration_targets = Vec::new();
    let mut platform_projection_targets = Vec::new();
    let mut platform_executive_targets = Vec::new();
    let mut platform_iam_targets = Vec::new();
    let mut platform_assignment_targets = Vec::new();
    let mut platform_user_access_targets = Vec::new();
    for (i, holding) in config.holdings.iter().enumerate() {
        let Some(companies) = config
            .platform_administration_companies
            .get(&holding.registration.holding_id)
        else {
            continue;
        };
        if companies.len() > 1 {
            return Err("PRIVATE_API_PLATFORM_ADMINISTRATION_CONFIGURATION_INVALID");
        }
        for company in companies {
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_PLATFORM_ADMINISTRATION_CONFIGURATION_INVALID")?,
            );
            let executive = control_read.map(|read| {
                Arc::new(
                    erpx_platform_administration_server::public::platform_executive::PgPlatformExecutive::new(
                        pools[0].clone(),
                        read.clone(),
                    ),
                )
            });
            let platform_backend = Arc::new(
                crate::platform_administration::PlatformAdministrationBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    Arc::new(crate::platform_administration::PlatformAdministrationService::new(
                        authorizer,
                        crate::platform_administration::PlatformAdministrationConfiguration::new(
                            holding.registration.holding_id.clone(),
                            holding.registration.slug.clone(),
                            company.clone(),
                            platform_administration_store.clone(),
                            platform_administration_slots.clone(),
                            platform_administration_holdings.clone(),
                            pools[0].clone(),
                            executive.clone(),
                        )
                        .with_billing_forecast_holdings(
                            config.platform_billing_forecast_holdings.clone(),
                        ),
                        Arc::new(SharedClock(clock.clone())),
                    )),
                ),
            );
            if executive.is_some() {
                platform_executive_targets.push(
                    erpx_platform_administration_server::public::platform_executive::PlatformExecutiveHttpTarget {
                        host: holding.host.clone(),
                        backend: platform_backend.clone(),
                    },
                );
            }
            platform_administration_targets.push(
                erpx_platform_administration_server::public::platform_operations::PlatformHttpTarget {
                    host: holding.host.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: platform_backend.clone(),
                },
            );
            platform_projection_targets.push(
                erpx_platform_administration_server::public::platform_operations_projection::PlatformOperationsProjectionHttpTarget {
                    host: holding.host.clone(),
                    backend: platform_backend.clone(),
                },
            );
            let platform_iam_backend = Arc::new(crate::platform_iam::PlatformIamBackend::new(
                config.policy.clone(),
                Arc::new(FinanceJournalReadScopeHeaders),
                Arc::new(crate::platform_iam::PlatformIamService::new(
                    Arc::new(
                        HoldingWorkAuthorizer::new(
                            pools[0].clone(),
                            pools[i + 1].clone(),
                            holding.registration.holding_id.clone(),
                            (*config.policy).clone(),
                            clock.clone(),
                            config.holdings_registry.clone(),
                        )
                        .map_err(|_| "PRIVATE_API_PLATFORM_IAM_CONFIGURATION_INVALID")?,
                    ),
                    crate::platform_iam::PlatformIamConfiguration::new(
                        holding.registration.holding_id.clone(),
                        holding.registration.slug.clone(),
                        company.clone(),
                        pools[0].clone(),
                        pools[i + 1].clone(),
                    ),
                    Arc::new(SharedClock(clock.clone())),
                )),
            ));
            platform_iam_targets.push(
                erpx_identity_access_server::public::iam_roles_http::IamPlatformRolesReviewsHttpTarget {
                    host: holding.host.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: platform_iam_backend.clone(),
                },
            );
            platform_assignment_targets.push(
                erpx_identity_access_server::public::assignment_http::IamPlatformAssignmentHttpTarget {
                    host: holding.host.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: platform_iam_backend.clone(),
                },
            );
            platform_user_access_targets.push(
                erpx_identity_access_server::public::user_access_http::IamPlatformUserAccessHttpTarget {
                    host: holding.host.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: platform_iam_backend.clone(),
                },
            );
        }
    }
    // Executive external connections: Account session, selected Work authority
    // and the exact registered Holding are resolved by the composition; token,
    // audit and shared MCP request budget stay on the Control unit.
    let mut executive_connection_targets = Vec::new();
    let executive_mcp_rate_limit = crate::executive_connections::executive_mcp_rate_limit_router(
        pools[0].clone(),
        Arc::new(SharedClock(clock.clone())),
    );
    for (i, holding) in config.holdings.iter().enumerate() {
        let holding_id = holding.registration.holding_id.clone();
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                pools[0].clone(),
                pools[i + 1].clone(),
                holding_id.clone(),
                (*config.policy).clone(),
                clock.clone(),
                config.holdings_registry.clone(),
            )
            .map_err(|_| "PRIVATE_API_EXECUTIVE_CONNECTIONS_CONFIGURATION_INVALID")?,
        );
        let inspector = Arc::new(
            erpx_identity_access_server::public::work_context::HoldingWorkContextInspector::new(
                pools[0].clone(),
                pools[i + 1].clone(),
                holding_id.clone(),
                (*config.policy).clone(),
                clock.clone(),
                config.holdings_registry.clone(),
            )
            .map_err(|_| "PRIVATE_API_EXECUTIVE_CONNECTIONS_CONFIGURATION_INVALID")?,
        );
        let store = Arc::new(
            erpx_platform_runtime_server::public::executive_connections::PgExecutiveConnections::new(
                pools[0].clone(),
                pools[i + 1].clone(),
            ),
        );
        let service = Arc::new(
            crate::executive_connections::ExecutiveConnectionsService::new(
                authorizer,
                inspector,
                store,
                holding_id,
                Arc::new(SharedClock(clock.clone())),
            ),
        );
        let backend = Arc::new(
            crate::executive_connections::ExecutiveConnectionsBackend::new(
                config.policy.clone(),
                Arc::new(FinanceJournalReadScopeHeaders),
                service,
            ),
        );
        executive_connection_targets.push(
            crate::executive_connections::executive_connections_target(
                holding.host.clone(),
                holding.registration.slug.clone(),
                backend,
            ),
        );
    }
    router = router
        .merge(
            erpx_platform_runtime_server::public::executive_connections::executive_connections_router(
                executive_connection_targets,
            )
            .map_err(|_| "PRIVATE_API_EXECUTIVE_CONNECTIONS_CONFIGURATION_INVALID")?,
        )
        .merge(executive_mcp_rate_limit);
    if !platform_administration_targets.is_empty() {
        router = router.merge(
            erpx_platform_administration_server::public::platform_operations::platform_router(
                platform_administration_targets,
            )
            .map_err(|_| "PRIVATE_API_PLATFORM_ADMINISTRATION_CONFIGURATION_INVALID")?,
        );
    }
    if !platform_projection_targets.is_empty() {
        router = router.merge(
            erpx_platform_administration_server::public::platform_operations_projection::platform_operations_projection_router(
                platform_projection_targets,
            )
            .map_err(|_| "PRIVATE_API_PLATFORM_ADMINISTRATION_CONFIGURATION_INVALID")?,
        );
    }
    if !platform_executive_targets.is_empty() {
        router = router.merge(
            erpx_platform_administration_server::public::platform_executive::platform_executive_router(
                platform_executive_targets,
            )
            .map_err(|_| "PRIVATE_API_PLATFORM_ADMINISTRATION_CONFIGURATION_INVALID")?,
        );
    }
    if !platform_iam_targets.is_empty() {
        router = router.merge(
            erpx_identity_access_server::public::iam_roles_http::iam_platform_roles_reviews_http_router(
                platform_iam_targets,
            )
            .map_err(|_| "PRIVATE_API_PLATFORM_IAM_CONFIGURATION_INVALID")?,
        );
    }
    if !platform_assignment_targets.is_empty() {
        router = router.merge(
            erpx_identity_access_server::public::assignment_http::iam_platform_assignment_http_router(
                platform_assignment_targets,
            )
            .map_err(|_| "PRIVATE_API_PLATFORM_IAM_CONFIGURATION_INVALID")?,
        );
    }
    if !platform_user_access_targets.is_empty() {
        router = router.merge(
            erpx_identity_access_server::public::user_access_http::iam_platform_user_access_http_router(
                platform_user_access_targets,
            )
            .map_err(|_| "PRIVATE_API_PLATFORM_IAM_CONFIGURATION_INVALID")?,
        );
    }
    if let Some(grants) = &config.commercial_package_grants {
        let holdings: BTreeMap<HoldingId, DatabasePool> = config
            .holdings
            .iter()
            .enumerate()
            .map(|(index, holding)| {
                (
                    holding.registration.holding_id.clone(),
                    pools[index + 1].clone(),
                )
            })
            .collect();
        let clock = Arc::new(crate::commercial::CommercialClock::new(clock.clone()));
        let mut targets = Vec::new();
        for holding in &config.holdings {
            targets.push(
                erpx_commercial_server::public::purchases::PackageGrantsHttpTarget {
                    host: holding.host.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: Arc::new(crate::commercial::CommercialPackageGrantsBackend::new(
                        crate::commercial::CommercialPackageGrantsConfiguration::new(
                            holding.host.clone(),
                            holding.registration.holding_id.clone(),
                            holding.registration.slug.clone(),
                            pools[0].clone(),
                            config.policy.clone(),
                            config.holdings_registry.clone(),
                            holdings.clone(),
                            grants.signer.clone(),
                            clock.clone(),
                        ),
                    )),
                },
            );
        }
        router = router.merge(
            erpx_commercial_server::public::purchases::package_grants_router(targets)
                .map_err(|_| "PRIVATE_API_COMMERCIAL_PACKAGE_GRANTS_CONFIGURATION_INVALID")?,
        );
    }
    // Native Platform AI-gateway policy/statement/cost commands. The ERPX
    // internal Holding hosts the router and is never a customer target; the
    // current Platform Commercial authority remains the decisive gate.
    {
        let holdings: BTreeMap<HoldingId, DatabasePool> = config
            .holdings
            .iter()
            .enumerate()
            .filter(|(_, holding)| {
                !matches!(holding.registration.holding_id.as_str(), "h003" | "erpx")
            })
            .map(|(index, holding)| {
                (
                    holding.registration.holding_id.clone(),
                    pools[index + 1].clone(),
                )
            })
            .collect();
        if let Some(platform) = config
            .holdings
            .iter()
            .find(|holding| matches!(holding.registration.holding_id.as_str(), "h003" | "erpx"))
        {
            if !holdings.is_empty() {
                router = router.merge(
                    erpx_agent_server::public::gateway::ai_gateway_http_router(vec![
                        crate::agent_ai_gateway::ai_gateway_target(
                            platform.host.clone(),
                            format!("https://{}", platform.host),
                            Arc::new(crate::agent_ai_gateway::AiGatewayBackend::new(
                                crate::agent_ai_gateway::AiGatewayConfiguration::new(
                                    platform.host.clone(),
                                    platform.registration.holding_id.clone(),
                                    pools[0].clone(),
                                    config.policy.clone(),
                                    config.holdings_registry.clone(),
                                    holdings,
                                    clock.clone(),
                                ),
                            )),
                        ),
                    ])
                    .map_err(|_| "PRIVATE_API_AGENT_AI_GATEWAY_CONFIGURATION_INVALID")?,
                );
            }
        }
    }
    #[cfg(feature = "existing-business")]
    {
        use erpx_organization_server::public::{HoldingAddressTarget, holding_address_router};
        let targets = config
            .holdings
            .iter()
            .zip(pools.iter().skip(1))
            .map(|(holding, pool)| HoldingAddressTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
                holding_id: holding.registration.holding_id.clone(),
                pool: pool.clone(),
            })
            .collect();
        router = router.merge(
            holding_address_router(targets)
                .map_err(|_| "PRIVATE_API_HOLDING_ADDRESS_CONFIGURATION_INVALID")?,
        );
    }
    #[cfg(feature = "existing-business")]
    if !config.holdings.is_empty() {
        let mut targets = Vec::new();
        for (holding, pool) in config.holdings.iter().zip(pools.iter().skip(1)) {
            let inspector = Arc::new(
                HoldingWorkContextInspector::new(
                    pools[0].clone(),
                    pool.clone(),
                    holding.registration.holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_AUTHORITY_FLOW_PREVIEW_INVALID")?,
            );
            targets.push(AuthorityFlowPreviewTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
                inspector,
                pool: pool.clone(),
            });
        }
        router = router.merge(
            authority_flow_preview_router(
                config.policy.clone(),
                config.holdings_registry.clone(),
                FinanceJournalReadScopeHeaders,
                targets,
            )
            .map_err(|_| "PRIVATE_API_AUTHORITY_FLOW_PREVIEW_INVALID")?,
        );
    }
    #[cfg(feature = "existing-business")]
    if !config.holdings.is_empty() {
        use erpx_identity_access_server::public::work_context::HoldingWorkContextInspector;
        use erpx_people_payroll_server::public::holding_directory::{
            HoldingDirectoryBackend, composed_router as composed_directory_router,
        };
        use erpx_people_payroll_server::public::native_leave_calendar::{
            LeaveCalendarHttpBackend, LeaveCalendarTarget, composed_calendar_router,
        };
        let targets = config
            .holdings
            .iter()
            .zip(pools.iter().skip(1))
            .map(|(holding, pool)| {
                let inspector = Arc::new(
                    HoldingWorkContextInspector::new(
                        pools[0].clone(),
                        pool.clone(),
                        holding.registration.holding_id.clone(),
                        (*config.policy).clone(),
                        clock.clone(),
                        config.holdings_registry.clone(),
                    )
                    .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_LEAVE_CALENDAR_INVALID")?,
                );
                let backend = Arc::new(crate::people_payroll::HoldingPeopleReadBackend {
                    inspector: inspector.clone(),
                    preferences: crate::native_account_preferences::NativeAccountPreferenceService {
                        control: pools[0].clone(),
                        inspector,
                        policy: config.policy.clone(),
                        registry: config.holdings_registry.clone(),
                        clock: Arc::new(SharedClock(clock.clone())),
                    },
                    policy: config.policy.clone(),
                    scopes: Arc::new(FinanceJournalReadScopeHeaders),
                    clock: clock.clone(),
                    holding_id: holding.registration.holding_id.as_str().into(),
                });
                Ok((holding, backend))
            })
            .collect::<Result<Vec<_>, &'static str>>()?;
        let calendars = targets
            .iter()
            .map(|(holding, backend)| {
                (
                    LeaveCalendarTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                    },
                    backend.clone() as Arc<dyn LeaveCalendarHttpBackend>,
                )
            })
            .collect();
        router = router.merge(
            composed_calendar_router(calendars)
                .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_LEAVE_CALENDAR_INVALID")?,
        );
        let directories = targets
            .into_iter()
            .map(|(holding, backend)| {
                (
                    holding.host.clone(),
                    holding.registration.slug.clone(),
                    backend as Arc<dyn HoldingDirectoryBackend>,
                )
            })
            .collect();
        router = router.merge(
            composed_directory_router(directories)
                .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_HOLDING_DIRECTORY_INVALID")?,
        );
    }
    #[cfg(feature = "existing-business")]
    {
        use erpx_customer_authority_server::public::sales_review_counts::{
            SalesReviewCountsTarget, sales_review_counts_router,
        };
        let mut targets = Vec::new();
        for (holding, pool) in config.holdings.iter().zip(pools.iter().skip(1)) {
            let Some(company) = config.operations_companies
                .get(&holding.registration.holding_id)
                .and_then(|companies| companies.first())
            else {
                continue;
            };
            let authorizer = Arc::new(HoldingWorkAuthorizer::new(
                pools[0].clone(),
                pool.clone(),
                holding.registration.holding_id.clone(),
                (*config.policy).clone(),
                clock.clone(),
                config.holdings_registry.clone(),
            ).map_err(|_| "PRIVATE_API_CUSTOMER_REVIEW_COUNTS_CONFIGURATION_INVALID")?);
            let service = crate::customer_authority::CustomerAuthorityService::new(
                authorizer,
                crate::customer_authority::CustomerAuthorityConfiguration::new(
                    holding.registration.holding_id.clone(),
                    company.clone(),
                ),
                Arc::new(SharedClock(clock.clone())),
            );
            targets.push(SalesReviewCountsTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
                origin: format!("https://{}", holding.host),
                company_id: company.as_str().to_owned(),
                backend: Arc::new(crate::customer_authority::CustomerAuthorityBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    Arc::new(service),
                )),
            });
        }
        if !targets.is_empty() {
            router = router.merge(sales_review_counts_router(targets)
                .map_err(|_| "PRIVATE_API_CUSTOMER_REVIEW_COUNTS_CONFIGURATION_INVALID")?);
        }
    }
    // Branding has its own explicit Operations Company target. It must mount
    // independently of Finance, POS, CRM and Commerce configuration.
    #[cfg(feature = "existing-business")]
    if !config.operations_companies.is_empty() {
        let mut branding_targets = Vec::new();
        for (index, holding) in config.holdings.iter().enumerate() {
            let Some(companies) = config.operations_companies.get(&holding.registration.holding_id) else {
                continue;
            };
            for company in companies {
                let authorizer = Arc::new(
                    HoldingWorkAuthorizer::new(
                        pools[0].clone(),
                        pools[index + 1].clone(),
                        holding.registration.holding_id.clone(),
                        (*config.policy).clone(),
                        clock.clone(),
                        config.holdings_registry.clone(),
                    )
                    .map_err(|_| "PRIVATE_API_BRANDING_CONFIGURATION_INVALID")?,
                );
                branding_targets.push(
                    erpx_brand_server::public::branding_http::BrandingHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::branding::BrandingBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::branding::BrandingService::new(
                                authorizer,
                                crate::branding::BrandingConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
            }
        }
        router = router.merge(
            erpx_brand_server::public::branding_http::branding_http_router(branding_targets)
                .map_err(|_| "PRIVATE_API_BRANDING_CONFIGURATION_INVALID")?,
        );
    }
    let business_routes_configured = !config.finance_journal_reads.is_empty()
        || !config.pos_companies.is_empty()
        || !config.crm_companies.is_empty()
        || !config.commerce_companies.is_empty();
    let business_catalogue = business_routes_configured
        .then(|| current_package_catalogue().map(Arc::new))
        .transpose()
        .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
    // Resolve the registered private root once for all Files and Projects reads.
    #[cfg(feature = "files-scan-worker")]
    let messaging_files_roots: BTreeMap<HoldingId, std::path::PathBuf> =
        match config.field_files_providers.as_ref().filter(|_| business_routes_configured) {
            Some(raw) => {
                let bytes = serde_json::to_vec(raw)
                    .map_err(|_| "PRIVATE_API_FIELD_FILES_CONFIGURATION_INVALID")?;
                crate::field_files_runtime_configuration::parse_field_files_runtime_configuration(
                    &bytes,
                    &config.holdings_registry,
                )
                .map_err(|_| "PRIVATE_API_FIELD_FILES_CONFIGURATION_INVALID")?
                .into_iter()
                .map(|target| (target.holding_id, target.files_root))
                .collect()
            }
            None => BTreeMap::new(),
        };
    #[cfg(not(feature = "files-scan-worker"))]
    let messaging_files_roots: BTreeMap<HoldingId, std::path::PathBuf> = BTreeMap::new();
    #[cfg(all(feature = "existing-business", feature = "files-scan-worker"))]
    let project_files_stores: BTreeMap<_, _> = messaging_files_roots.iter()
        .filter_map(|(holding, root)| {
            erpx_files_server::public::canonical_original::LocalOriginalStore::open(root, 8)
                .ok()
                .map(|store| (holding.clone(), Arc::new(store)))
        })
        .collect();
    #[cfg(feature = "existing-business")]
    let attachment_storage_environment = if config.environment == "development" {
        std::env::var("ERPX_ENVIRONMENT").unwrap_or_else(|_| "local".to_owned())
    } else {
        config.environment.clone()
    };
    let mut staff_work_targets = Vec::new();
    #[cfg(feature = "existing-business")]
    let mut pms_record_bind_targets = Vec::new();
    for (index, holding) in config.holdings.iter().enumerate() {
        let holding_id = &holding.registration.holding_id;
        let operations_company = config.operations_companies.get(holding_id)
            .and_then(|companies| companies.first());
        #[cfg(feature = "existing-business")]
        let files_company = operations_company
            .or_else(|| config.finance_journal_reads.get(holding_id).and_then(|companies| companies.first()))
            .or_else(|| config.field_service_reads.get(holding_id).and_then(|companies| companies.first()))
            .or_else(|| config.field_files_companies.get(holding_id).and_then(|companies| companies.first()));
        #[cfg(feature = "existing-business")]
        if files_company.is_none() { continue; }
        #[cfg(not(feature = "existing-business"))]
        if operations_company.is_none() { continue; }
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                pools[0].clone(),
                pools[index + 1].clone(),
                holding_id.clone(),
                (*config.policy).clone(),
                clock.clone(),
                config.holdings_registry.clone(),
            )
            .map_err(|_| "PRIVATE_API_OPERATIONS_CONFIGURATION_INVALID")?,
        );
        #[cfg(feature = "existing-business")]
        if let Some(company) = files_company {
            let mut files_service = crate::files::FilesService::new(
                authorizer.clone(),
                crate::files::FilesConfiguration::new(
                    holding_id.clone(), holding.registration.slug.clone(), company.clone(),
                ),
                Arc::new(SharedClock(clock.clone())),
            );
            if let (Some(company), Some(catalogue)) = (operations_company, &business_catalogue) {
                files_service = files_service.with_project_bind(company.clone(), catalogue.clone());
            }
            #[cfg(feature = "files-scan-worker")]
            {
                files_service = files_service.with_project_content_store(
                    project_files_stores.get(holding_id).cloned(),
                );
            }
            if let Some(catalogue) = business_catalogue.as_ref() {
                #[cfg(feature = "files-scan-worker")]
                let local = project_files_stores.get(holding_id).cloned();
                #[cfg(not(feature = "files-scan-worker"))]
                let local = None;
                let store = crate::files_object_store::HoldingOriginalStore::from_runtime(
                    holding_id,
                    &attachment_storage_environment,
                    local,
                    config.profile != Profile::Test,
                )
                .ok()
                .flatten();
                let mode =
                    crate::finance_journal_detail::finance_purchase_mode(config.environment())
                        .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
                let read_only =
                    erpx_files_server::public::attachment_features::attachments_v2_read_only();
                let messaging_mode =
                    crate::messaging_attachment_history::messaging_attachment_package_mode(
                        config.environment(),
                    );
                files_service = files_service.with_messaging_content(
                    crate::messaging_attachment_content::MessagingAttachmentContentConfiguration {
                        store: store.clone(),
                        catalogue: catalogue.clone(),
                        mode: messaging_mode,
                        scheduled_release: std::env::var("NODE_ENV")
                            .map(|value| value == "production")
                            .unwrap_or(config.environment != "development"),
                        read_only,
                    },
                );
                files_service = files_service.with_incident_content(
                    crate::incident_attachment_content::IncidentAttachmentContentConfiguration {
                        store: store.clone(),
                        catalogue: catalogue.clone(),
                        mode: crate::incident_attachment_policy::incident_attachment_package_mode(
                            if config.environment() == "development" {
                                "local"
                            } else {
                                config.environment()
                            },
                        ),
                        scheduled_release: std::env::var("NODE_ENV")
                            .map(|value| value == "production")
                            .unwrap_or(config.environment != "development"),
                        read_only,
                    },
                );
                files_service = files_service.with_brand_content(
                    crate::brand_attachment_content::BrandAttachmentContentConfiguration {
                        store: store.clone(),
                        scheduled_release: std::env::var("NODE_ENV")
                            .map(|value| value == "production")
                            .unwrap_or(config.environment != "development"),
                        read_only,
                    },
                );
                files_service = files_service.with_support_ticket_content(
                    crate::support_ticket_attachment_content::SupportTicketAttachmentContentConfiguration {
                        store: store.clone(),
                        catalogue: catalogue.clone(),
                        modes: crate::support_ticket_attachment_policy::TicketAttachmentPackageModes::from_environment(
                            config.environment(),
                        ),
                        scheduled_release: std::env::var("NODE_ENV")
                            .map(|value| value == "production")
                            .unwrap_or(config.environment != "development"),
                        read_only,
                    },
                );
                files_service = files_service.with_generic_content_store(store.clone());
                files_service = files_service.with_supplier_bill_content(
                    crate::supplier_bill_attachment_content::SupplierBillAttachmentContentConfiguration {
                        store,
                        catalogue: catalogue.clone(),
                        mode,
                        scheduled_release: config.environment != "development",
                        read_only,
                    },
                );
            }
            pms_record_bind_targets.push(
                erpx_files_server::public::attachment_http::AttachmentReadHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: Arc::new(crate::files::FilesBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(files_service),
                    )),
                },
            );
        }
        let Some(company) = operations_company else { continue; };
        let service = crate::operations::StaffWorkService::new(
            authorizer,
            crate::operations::StaffWorkConfiguration::new(holding_id.clone(), company.clone()),
            Arc::new(SharedClock(clock.clone())),
        );
        staff_work_targets.push(
            erpx_operations_server::public::staff_work_http::StaffWorkHttpTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
                origin: format!("https://{}", holding.host),
                backend: Arc::new(crate::operations::StaffWorkBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    Arc::new(service),
                )),
            },
        );
    }
    #[cfg(feature = "existing-business")]
    let shared_content_core = if pms_record_bind_targets.is_empty() {
        None
    } else {
        let core = erpx_files_server::public::attachment_http::pms_record_bind_router(
            pms_record_bind_targets,
        ).map_err(|_| "PRIVATE_API_FILES_CONFIGURATION_INVALID")?;
        router = router.merge(core.clone());
        Some(core)
    };
    if !staff_work_targets.is_empty() {
        router = router.merge(
            erpx_operations_server::public::staff_work_http::staff_work_router(staff_work_targets)
                .map_err(|_| "PRIVATE_API_OPERATIONS_CONFIGURATION_INVALID")?,
        );
    }
    // Workflow wf3a13 planner (Company reads/writes, Holding reads and the
    // executing route) mounts independently of the business catalogue,
    // mirroring the Customer Authority wave3 mount below. The planner is
    // stateless, the Company-keyed route is loopback-only at the boundary,
    // and callers execute the returned statement on their own unit, so
    // gating this mount on Finance/POS/CRM/Commerce reads only turned
    // planner-backed reads into 404s. Test and Development profiles fall
    // back to the default backend for unregistered fixture companies;
    // Production and OasisDemoStaging stay fail-closed.
    {
        // One Company may be registered under several Holdings; the
        // Company-keyed router admits each Company exactly once, so the
        // per-Holding sets are unioned and deduplicated before mounting.
        let mut workflow_companies: Vec<String> = config
            .operations_companies
            .values()
            .flatten()
            .map(|company| company.as_str().to_owned())
            .collect();
        workflow_companies.sort();
        workflow_companies.dedup();
        let planner: Arc<dyn crate::workflow_wave3::WorkflowWave3Executor> =
            Arc::new(crate::workflow_wave3::WorkflowWave3Planner);
        if !workflow_companies.is_empty() {
            router = router.merge(
                crate::workflow_wave3::workflow_wave3_company_with_default(
                    planner.clone(),
                    workflow_companies,
                    matches!(config.profile, Profile::Test | Profile::Development),
                )
                .map_err(|_| "PRIVATE_API_WORKFLOW_WAVE3_CONFIGURATION_INVALID")?,
            );
        }
        if !config.holdings.is_empty() {
            router = router.merge(
                crate::workflow_wave3::workflow_wave3_holding(
                    planner.clone(),
                    config
                        .holdings
                        .iter()
                        .map(|holding| holding.registration.holding_id.as_str().to_owned())
                        .collect(),
                )
                .map_err(|_| "PRIVATE_API_WORKFLOW_WAVE3_HOLDING_CONFIGURATION_INVALID")?,
            );
            router = router.merge(
                crate::workflow_wave3::workflow_wave3_execute_pools(
                    config
                        .holdings
                        .iter()
                        .enumerate()
                        .map(|(i, holding)| {
                            (
                                holding.registration.holding_id.as_str().to_owned(),
                                pools[i + 1].clone(),
                            )
                        })
                        .collect(),
                )
                .map_err(|_| "PRIVATE_API_WORKFLOW_WAVE3_CONFIGURATION_INVALID")?,
            );
        }
    }
    if let Some(catalogue) = business_catalogue {
        let finance_package_mode =
            crate::finance_journal_detail::finance_purchase_mode(config.environment())
                .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
        let mut targets = Vec::new();
        let mut revenue_targets = Vec::new();
        let mut finance_report_targets = Vec::new();
        let mut sales_workspace_targets = Vec::new();
        let mut finance_money_targets = Vec::new();
        let mut flow_http_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut brand_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut organization_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut organization_access_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut position_move_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut organization_setup_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut organization_position_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut approval_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut handbook_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut learning_targets = Vec::new();
        let mut executive_reads_targets = Vec::new();
        let mut executive_generation_targets = Vec::new();
        let mut executive_report_targets = Vec::new();
        let mut executive_report_read_targets = Vec::new();
        let mut executive_events_targets = Vec::new();
        let mut executive_ezze_targets = Vec::new();
        let executive_generation_provider = Arc::new(
            erpx_agent_server::public::guided_intake_ports::AiProviderEnv {
                production: std::env::var("NODE_ENV").as_deref() == Ok("production"),
                deployment_base_url: std::env::var("AI_BASE_URL").ok(),
                deployment_model: std::env::var("AI_MODEL").ok(),
                deployment_api_key: std::env::var("AI_API_KEY").ok(),
                simulation_enabled: std::env::var("NODE_ENV").as_deref() == Ok("development")
                    && std::env::var("ERPX_ENVIRONMENT").as_deref() == Ok("local")
                    && std::env::var("ERPX_AI_ADAPTER").as_deref() == Ok("deterministic-v1")
                    && std::env::var("ERPX_BROWSER_SIMULATION").is_ok(),
            },
        );
        let mut quality_targets = Vec::new();
        let mut quality_work_context_targets = Vec::new();
        let mut identity_access_targets = Vec::new();
        let mut people_relationship_targets = Vec::new();
        let mut people_grants_targets = Vec::new();
        let mut user_management_targets = Vec::new();
        let mut directory_operation_targets = Vec::new();
        let mut technology_targets = Vec::new();
        let mut iam_roles_targets = Vec::new();
        let mut position_gpo_targets = Vec::new();
        let mut position_gpo_system_targets: Vec<(
            String,
            std::sync::Arc<
                dyn erpx_identity_access_server::public::position_gpo_http::PositionGpoHttpBackend,
            >,
        )> = Vec::new();
        let mut billing_targets = Vec::new();
        let mut billing_forecast_targets = Vec::new();
        let mut billing_holding_target_targets = Vec::new();
        let mut billing_admin_targets = Vec::new();
        let mut billing_enrollment_targets = Vec::new();
        let mut billing_enroll_targets = Vec::new();
        let mut billing_approve_target_targets = Vec::new();
        let mut billing_invoice_targets = Vec::new();
        let mut billing_rollout_targets = Vec::new();
        let mut billing_provider_targets = Vec::new();
        let mut billing_retry_targets = Vec::new();
        let mut billing_evidence_targets = Vec::new();
        let mut document_derivative_targets = Vec::new();
        let document_derivative_ports = {
            let attachments_v2 = std::env::var("ERPX_ATTACHMENTS_V2").as_deref() == Ok("true");
            let read_only = !attachments_v2
                && std::env::var("ERPX_ATTACHMENTS_READ_ONLY").as_deref() == Ok("true");
            let uploads_frozen =
                std::env::var("ERPX_ATTACHMENT_UPLOAD_FREEZE").as_deref() == Ok("true");
            erpx_files_server::public::document_derivative::PgDocumentDerivativePorts::new(
                erpx_files_server::public::document_derivative::PgExpenseDerivativeAuthority,
                read_only,
                uploads_frozen,
            )
        };
        let document_derivative_minio = {
            let configured = |name: &str| {
                std::env::var(name).ok().filter(|value| !value.is_empty())
            };
            (|| {
                Some(erpx_files_server::public::document_derivative::MinioDerivativeConfig {
                    endpoint: url::Url::parse(&configured("ERPX_MINIO_ENDPOINT")?).ok()?,
                    bucket: configured("ERPX_MINIO_BUCKET")?,
                    access: configured("ERPX_MINIO_ACCESS_KEY")?,
                    secret: configured("ERPX_MINIO_SECRET_KEY")?,
                    region: configured("ERPX_MINIO_REGION")
                        .unwrap_or_else(|| "us-east-1".to_owned()),
                })
            })()
        };
        let mut billing_rate_targets = Vec::new();
        // Wave-1 native axum command routers.
        let mut billing_access_event_targets = Vec::new();
        let mut account_time_preference_targets = Vec::new();
        let mut account_profile_command_targets = Vec::new();
        let mut session_preference_targets = Vec::new();
        let mut provider_context_targets = Vec::new();
        let mut provider_context_public_targets: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
        let mut pms_import_targets = Vec::new();
        let mut pos_day_close_targets = Vec::new();
        let mut pos_startup_facts_targets = Vec::new();
        let mut pos_checkout_return_targets = Vec::new();
        let mut member_profile_targets = Vec::new();
        let mut member_profile_view_targets = Vec::new();
        let mut wf1a7_targets: Vec<(String, String, String)> = Vec::new();
        let mut runtime_native_targets = Vec::new();
        let mut runtime_company_pools: std::collections::BTreeMap<
            String,
            erpx_platform_runtime_server::public::postgres::DatabasePool,
        > = std::collections::BTreeMap::new();
        let mut crm_native_targets = Vec::new();
        let mut crm_company_pools: std::collections::BTreeMap<
            String,
            erpx_platform_runtime_server::public::postgres::DatabasePool,
        > = std::collections::BTreeMap::new();
        let mut inventory_native_targets = Vec::new();
        let mut inventory_company_pools: std::collections::BTreeMap<
            String,
            erpx_platform_runtime_server::public::postgres::DatabasePool,
        > = std::collections::BTreeMap::new();
        let mut company_money_pools: std::collections::BTreeMap<
            String,
            erpx_platform_runtime_server::public::postgres::DatabasePool,
        > = std::collections::BTreeMap::new();
        let mut finance_owner_write_pools: std::collections::BTreeMap<
            String,
            erpx_platform_runtime_server::public::postgres::DatabasePool,
        > = std::collections::BTreeMap::new();
        let mut commerce_owner_write_targets = Vec::new();
        let mut commerce_receipt_origin_targets = Vec::new();
        let mut commerce_currency_targets = Vec::new();
        let mut commerce_warehouse_targets = Vec::new();
        let mut commerce_sales_service_products_targets = Vec::new();
        let mut commerce_posting_setup_targets = Vec::new();
        let mut records_native_targets = Vec::new();
        let mut records_company_pools: std::collections::BTreeMap<
            String,
            erpx_platform_runtime_server::public::postgres::DatabasePool,
        > = std::collections::BTreeMap::new();
        let mut procurement_native_targets = Vec::new();
        let mut procurement_company_pools: std::collections::BTreeMap<
            String,
            erpx_platform_runtime_server::public::postgres::DatabasePool,
        > = std::collections::BTreeMap::new();
        let mut agent_quota_targets: Vec<(String, String, String)> = Vec::new();
        let mut agent_owner_targets: Vec<(String, String, String, bool)> = Vec::new();
        let mut agent_pools: std::collections::BTreeMap<
            String,
            erpx_platform_runtime_server::public::postgres::DatabasePool,
        > = std::collections::BTreeMap::new();
        let mut work_cursor_targets: Vec<(String, String, String)> = Vec::new();
        let mut executive_evidence_targets = Vec::new();
        let mut billing_evidence_transfer_targets = Vec::new();
        let mut billing_evidence_scan_targets = Vec::new();
        let mut rfq_targets = Vec::new();
        let rfq_mode = crate::rfq_bind::rfq_enforcement_mode()
            .map_err(|_| "PRIVATE_API_PROCUREMENT_CONFIGURATION_INVALID")?;
        let billing_evidence_intake = erpx_billing_server::public::evidence_transfer_backend::ClamdBillingEvidenceScanner::from_env().ok().map(|scanner| {
            Arc::new(
                erpx_billing_server::public::evidence_transfer_backend::BillingEvidenceIntake::environment(
                    Arc::new(scanner),
                ),
            )
        });
        let billing_evidence_root = std::env::var_os("ERPX_DATA_DIR")
            .map(std::path::PathBuf::from)
            .filter(|data_dir| data_dir.is_absolute())
            .map(|data_dir| data_dir.join("files").join("platform-billing"));
        let mut commercial_grant_save_targets = Vec::new();
        let mut commercial_owner_write_targets = Vec::new();
        let mut commercial_owner_read_targets = Vec::new();
        let mut pos_native_targets = Vec::new();
        let mut pos_owner_write_company_pools: std::collections::BTreeMap<
            String,
            erpx_platform_runtime_server::public::postgres::DatabasePool,
        > = std::collections::BTreeMap::new();
        let mut organization_native_targets = Vec::new();
        let mut organization_owner_write_company_pools: std::collections::BTreeMap<
            String,
            erpx_platform_runtime_server::public::postgres::DatabasePool,
        > = std::collections::BTreeMap::new();
        let mut ecommerce_native_targets = Vec::new();
        let mut marketing_native_targets = Vec::new();
        let mut marketing_company_pools: std::collections::BTreeMap<
            String,
            erpx_platform_runtime_server::public::postgres::DatabasePool,
        > = std::collections::BTreeMap::new();
        let mut engineering_enrollment_targets = Vec::new();
        let mut engineering_verification_targets = Vec::new();
        let mut email_delivery_targets = Vec::new();
        let mut admin_owner_targets: Vec<(String, String, String, bool)> = Vec::new();
        let mut manage_owner_targets: Vec<(String, String, String, bool)> = Vec::new();
        // Private development assembly: scheduled predicates admit locally and
        // production rendering still fails closed because it is not enabled.
        let runtime_policy =
            erpx_platform_runtime_server::public::native_command::FeaturePredicateConfig {
                production: false,
                rollout_active_sql: String::new(),
                engineering_sql: None,
                engineering_modules: Vec::new(),
                release_modules: Vec::new(),
            };
        let mut wf1a7_company_pools: std::collections::BTreeMap<
            String,
            erpx_platform_runtime_server::public::postgres::DatabasePool,
        > = std::collections::BTreeMap::new();
        let pos_stripes = pos_stripe_runtime_configs()?;
        let native_talent_holdings = native_talent_holdings()?;
        let native_marketing_public_holdings = native_marketing_public_holdings()?;
        // Fail-fast validation only: the booking-refund routes ride the
        // main `pms_targets` router for every Holding; the TS client gates
        // on this same config. (The former per-Holding target vec was
        // collected but never merged — removed as dead code.)
        let _ = native_pms_refund_context_holdings()?;
        let native_account_profile_configuration = native_account_profile_configuration()?;
        let native_customer_portal_holdings = native_customer_portal_holdings()?;
        let native_legal_portal_holdings = native_legal_portal_holdings()?;
        let mut pos_targets = Vec::new();
        let mut pos_command_targets = Vec::new();
        let mut pos_workspace_targets = Vec::new();
        let mut release_acceptance_targets = Vec::new();
        let mut feature_catalogue_targets = Vec::new();
        let mut pos_stripe_webhook_targets = Vec::new();
        let mut commercial_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut commerce_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut commerce_delivery_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut commerce_receipt_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut commerce_returns_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut commerce_invoicing_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut commerce_masters_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut customer_360_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut customer_portal_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut customer_portal_quick_access_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut customer_portal_quick_access_backends = Vec::new();
        let mut customer_directory_targets = Vec::new();
        let mut customer_metric_targets = Vec::new();
        let mut customer_notes_targets = Vec::new();
        let mut customer_activity_targets = Vec::new();
        let mut customer_timeline_activity_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut customer_authority_targets = Vec::new();
        let mut customer_sources_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut customer_duplicate_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut customer_identity_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut ecommerce_targets = Vec::new();
        let mut ecom_exec_metric_targets: Vec<(
            erpx_ecommerce_server::public::native_exec_metric::ExecMetricTarget,
            erpx_platform_runtime_server::public::postgres::DatabasePool,
        )> = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut ecommerce_listing_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut ecommerce_route_command_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut ecommerce_route_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut crm_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut crm_sales_report_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut crm_marketing_report_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut crm_history_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut crm_workspace_detail_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut crm_route_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut crm_route_command_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut crm_command_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut crm_identity_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut crm_intake_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut crm_activity_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut crm_activity_workspace_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut crm_sales_projection_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut crm_calendar_lead_facts_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut crm_collaboration_lead_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut crm_attachment_policy_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut crm_work_targets = Vec::new();
        let mut manage_erpx_targets = Vec::new();
        let mut manage_erpx_command_targets = Vec::new();
        let onboarding_holdings: BTreeMap<
            String,
            erpx_platform_runtime_server::public::postgres::DatabasePool,
        > = config
            .holdings
            .iter()
            .enumerate()
            .map(|(index, holding)| {
                (
                    holding.registration.holding_id.as_str().to_owned(),
                    pools[index + 1].clone(),
                )
            })
            .collect();
        let onboarding_resources: Vec<
            erpx_manage_erpx_server::public::onboarding_command::OnboardingCommandResource,
        > = config
            .holdings
            .iter()
            .map(|holding| {
                erpx_manage_erpx_server::public::onboarding_command::OnboardingCommandResource {
                    holding_id: holding.registration.holding_id.as_str().to_owned(),
                    write_binding: holding.registration.write_binding.clone(),
                    read_binding: holding.registration.read_binding.clone(),
                    files_binding: holding.registration.files_binding.clone(),
                    beta: true,
                }
            })
            .collect();
        let onboarding_limits =
            erpx_manage_erpx_server::public::onboarding_command::OnboardingCommandLimits {
                members: onboarding_limit("BETA_MEMBER_LIMIT", 20),
                branches: onboarding_limit("BETA_BRANCH_LIMIT", 5),
                ai: onboarding_limit("BETA_AI_LIMIT", 100),
                storage: onboarding_limit("BETA_STORAGE_BYTES", 1_073_741_824),
            };
        let onboarding_enabled =
            std::env::var("ERPX_PUBLIC_BETA").is_ok_and(|value| value == "true");
        let onboarding_backend =
            Arc::new(crate::manage_erpx::ManageErpxOnboardingCommandBackend::new(
                config.policy.clone(),
                config.holdings_registry.clone(),
                pools[0].clone(),
                onboarding_holdings,
                onboarding_resources,
                onboarding_limits,
                onboarding_enabled,
                clock.clone(),
            ));
        let mut agent_evidence_targets = Vec::new();
        let mut records_context_targets = Vec::new();
        let mut records_details_targets = Vec::new();
        let mut records_details_query_targets = Vec::new();
        let mut records_registry_targets = Vec::new();
        let mut records_point_gate_holdings: Vec<(
            String,
            String,
            DatabasePool,
            Arc<dyn Clock + Send + Sync>,
        )> = Vec::new();
        let mut records_requests_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut legal_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut support_service_team_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut support_auxiliary_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut support_ticket_portal_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut agent_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut agent_workspace_targets = Vec::new();
        let mut ai_provider_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut social_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut beta_targets: Vec<erpx_collaboration_server::public::beta_http::BetaHttpTarget> = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut beta_drafts_targets: Vec<erpx_collaboration_server::public::beta_drafts_http::BetaDraftsTarget> = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut messaging_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut collaboration_inbox_targets = Vec::new();
        let mut collaboration_inbox_write_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut collaboration_work_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut ecommerce_checkout_targets: Vec<(
            erpx_ecommerce_server::public::native_checkout_detail::CheckoutDetailTarget,
            DatabasePool,
        )> = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut planning_obligations_targets: Vec<
            erpx_planning_server::public::package_obligations::PlanningPackageObligationsTarget,
        > = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut org_spending_template_targets: Vec<(
            erpx_organization_server::public::native_spending_template::LaneTarget,
            DatabasePool,
        )> = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut org_default_pay_targets: Vec<(
            erpx_organization_server::public::native_default_pay::LaneTarget,
            DatabasePool,
        )> = Vec::new();
        let mut notification_statement_targets = Vec::new();
        let mut notification_statement_system_targets = Vec::new();
        let mut notification_statement_companies = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut legal_auxiliary_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut legal_retention_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut legal_trust_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut legal_portal_targets = Vec::new();
        let mut benefits_targets = Vec::new();
        let mut benefits_command_targets: Vec<
            erpx_benefits_server::public::command_http::BenefitsCommandHttpTarget,
        > = Vec::new();
        let mut benefits_evidence_targets: Vec<
            erpx_benefits_server::public::executive_evidence::BenefitsExecutiveEvidenceHttpTarget,
        > = Vec::new();
        let mut pms_targets = Vec::new();
        let mut pms_public_booking_targets = Vec::new();
        let mut pms_payment_status_targets = Vec::new();
        let mut routine_targets = Vec::new();
        let mut pms_stay_room_targets = Vec::new();
        let mut pms_room_command_targets = Vec::new();
        let mut pms_report_targets = Vec::new();
        let mut pms_reservation_targets = Vec::new();
        let mut pms_guest_account_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut maintenance_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut bom_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut planning_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut planning_evidence_targets = Vec::new();
        let mut planning_command_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut specification_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut manufacturing_order_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut manufacturing_profile_targets: Vec<
            erpx_manufacturing_server::public::accounting_profile_wave3_http::ProfileHttpTarget,
        > = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut manufacturing_owner_write_targets: Vec<
            erpx_manufacturing_server::public::owner_write_wave3_http::OwnerWriteTarget,
        > = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut manufacturing_read_targets: Vec<(String, String, String)> = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut marketing_read_targets: Vec<(String, String, String)> = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut assets_read_targets: Vec<(String, String, String)> = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut legal_read_targets: Vec<(String, String, String)> = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut marketing_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut marketing_lead_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut marketing_lead_command_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut marketing_route_command_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut marketing_public_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut marketing_public_presentation_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut talent_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut talent_lifecycle_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut talent_dispatcher_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut sales_documents_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut sales_cancellation_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut sales_price_lists_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut sales_notification_reconciliation_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut sales_followup_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut portal_support_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut portal_support_customer_targets = Vec::new();
        let mut portal_thread_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut sales_notification_command_targets = Vec::new();
        let mut files_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut portal_attachment_targets = Vec::new();
        let mut procurement_targets = Vec::new();
        let mut procurement_policy_targets = Vec::new();
        let mut procurement_command_targets = Vec::new();
        let mut procurement_bill_command_targets = Vec::new();
        let mut procurement_bill_id_targets = Vec::new();
        let mut procurement_bill_workspace_targets = Vec::new();
        let mut files_command_targets = Vec::new();
        let mut finance_attachment_binding_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut projects_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut project_read_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut project_graph_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut project_command_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut project_save_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut project_attachment_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut project_attachment_intake_targets = Vec::new();
        let mut project_attachment_read_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut project_structure_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut project_handoff_targets = Vec::new();
        #[cfg(feature = "existing-business")]
        let mut project_actuals_targets = Vec::new();
        let mut operations_targets = Vec::new();
        let mut people_payroll_targets = Vec::new();
        let mut people_payroll_command_targets = Vec::new();
        let mut people_payroll_native_companies = std::collections::BTreeMap::new();
        #[cfg(feature = "existing-business")]
        let mut workforce_targets = Vec::new();
        let mut asset_targets = Vec::new();
        let mut asset_read_targets = Vec::new();
        let mut asset_financial_targets = Vec::new();
        let mut asset_accounting_targets = Vec::new();
        let mut bank_targets = Vec::new();
        let mut generic_payment_targets = Vec::new();
        let mut bank_workspace_targets = Vec::new();
        let mut finance_root_targets = Vec::new();
        #[cfg(feature = "finance-field-write")]
        let mut invoice_post_targets = Vec::new();
        #[cfg(feature = "finance-field-write")]
        let mut receipt_targets = Vec::new();
        #[cfg(feature = "finance-field-write")]
        let mut post_targets = Vec::new();
        #[cfg(feature = "finance-field-write")]
        let mut batch_targets = Vec::new();
        #[cfg(feature = "finance-field-write")]
        let mut create_targets = Vec::new();
        #[cfg(feature = "finance-field-write")]
        let mut edit_targets = Vec::new();
        // Assets mounts from its own Company scope so the keyed development
        // profile can expose the owner without mounting every Finance-linked
        // router. Production keeps the Finance-read fallback.
        for product in &config.policy.products {
            if product.audience == "admin" {
                provider_context_public_targets
                    .entry(product.host.clone())
                    .or_insert_with(|| product.origin.clone());
            }
        }
        for holding in &config.holdings {
            if holding.registration.slug == "erpx" {
                provider_context_public_targets
                    .entry(holding.host.clone())
                    .or_insert_with(|| format!("https://{}", holding.host));
            }
        }
        let mut platform_assignments_active_targets:
            Vec<erpx_identity_access_server::public::platform_assignments_active::PlatformAssignmentsActiveTarget> =
            Vec::new();
        if let Some((index, holding)) = config
            .holdings
            .iter()
            .enumerate()
            .find(|(_, holding)| holding.registration.holding_id.as_str() == "h003")
        {
            let inspector = Arc::new(
                erpx_identity_access_server::public::work_context::HoldingWorkContextInspector::new(
                    pools[0].clone(),
                    pools[index + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_PLATFORM_ASSIGNMENTS_ACTIVE_CONFIGURATION_INVALID")?,
            );
            let mut assignment_targets: std::collections::BTreeMap<String, (String, bool)> =
                std::collections::BTreeMap::new();
            for product in &config.policy.products {
                if product.audience == "admin" {
                    assignment_targets
                        .entry(product.host.clone())
                        .or_insert_with(|| (product.origin.clone(), true));
                }
            }
            assignment_targets
                .entry(holding.host.clone())
                .or_insert_with(|| (format!("https://{}", holding.host), false));
            platform_assignments_active_targets = assignment_targets
                .into_iter()
                .map(|(host, (origin, is_admin_host))| {
                    erpx_identity_access_server::public::platform_assignments_active::PlatformAssignmentsActiveTarget {
                        host,
                        origin,
                        port: Arc::new(
                            crate::platform_assignments_active_http::PlatformAssignmentsActiveBackend::new(
                                config.policy.clone(),
                                config.holdings_registry.clone(),
                                pools[0].clone(),
                                pools[index + 1].clone(),
                                inspector.clone(),
                                clock.clone(),
                                is_admin_host,
                            ),
                        ),
                    }
                })
                .collect();
        }
        for (i, holding) in config.holdings.iter().enumerate() {
            let Some(companies) = config
                .assets_companies
                .get(&holding.registration.holding_id)
                .or_else(|| {
                    config
                        .finance_journal_reads
                        .get(&holding.registration.holding_id)
                })
            else {
                continue;
            };
            for company in companies {
                let authorizer = Arc::new(
                    HoldingWorkAuthorizer::new(
                        pools[0].clone(),
                        pools[i + 1].clone(),
                        holding.registration.holding_id.clone(),
                        (*config.policy).clone(),
                        clock.clone(),
                        config.holdings_registry.clone(),
                    )
                    .map_err(|_| "PRIVATE_API_ASSETS_CONFIGURATION_INVALID")?,
                );
                asset_targets.push(erpx_assets_server::public::asset_http::AssetHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: Arc::new(crate::asset_http::AssetHttpService::new(
                        config.policy.clone(),
                        authorizer,
                        crate::asset_http::AssetHttpConfiguration::new(
                            holding.registration.holding_id.clone(),
                            company.clone(),
                        ),
                        Arc::new(SharedClock(clock.clone())),
                        Arc::new(crate::asset_http::FinanceAssetCost::new(
                            company.clone(),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    )),
                });
            }
            if let Some(company) = companies.iter().next() {
                let authorizer = Arc::new(
                    HoldingWorkAuthorizer::new(
                        pools[0].clone(),
                        pools[i + 1].clone(),
                        holding.registration.holding_id.clone(),
                        (*config.policy).clone(),
                        clock.clone(),
                        config.holdings_registry.clone(),
                    )
                    .map_err(|_| "PRIVATE_API_ASSETS_CONFIGURATION_INVALID")?,
                );
                asset_read_targets.push(
                    erpx_assets_server::public::native_asset_read::NativeAssetReadTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        actor: Arc::new(crate::asset_http::NativeAssetReadActorSource::new(
                            config.policy.clone(),
                            authorizer.clone(),
                            holding.registration.holding_id.clone(),
                            company.clone(),
                        )),
                        reader: erpx_assets_server::public::native_asset_read::asset_read_for_pool(
                            pools[i + 1].clone(),
                        ),
                    },
                );
                // Financial-assets reads/commands (OC518 §4): both routers
                // key targets by (host, holding_slug), so the first Company
                // only. GET resolves the actor per request (verified
                // session + Commercial purchased access) over the live
                // company-scoped SQL reads. POST mounts the Finance owner
                // backend over the same Holding pool with the verified
                // session authority and the composition financial-asset
                // ports (authorization, journal, money, policy, decision,
                // posting-setup).
                #[cfg(feature = "existing-business")]
                {
                    let session_source = Arc::new(FinancialAssetsSessionSource::new(
                        authorizer.clone(),
                        config.policy.clone(),
                    ));
                    let authority: Arc<
                        dyn erpx_assets_server::public::financial_assets_authority::FinancialAssetsAuthorityPort,
                    > = Arc::new(
                        erpx_assets_server::public::financial_assets_authority::PgFinancialAssetsAuthority::new(
                            session_source.clone(),
                            Arc::new(FinancialAssetsPurchaseSource {
                                holding: holding.registration.holding_id.clone(),
                                pool: pools[i + 1].clone(),
                            }),
                        ),
                    );
                    // Command-context key for this PDA target: hex SHA-256 of
                    // the registered (holding, slug, host, company) identity,
                    // echoed by available GETs. Native prerequisite POSTs
                    // format-gate hex64 only (validate_setup_request); the
                    // confirm path never recomputes it, so no per-request
                    // stamp is fabricated here.
                    let context_key = {
                        use sha2::{Digest, Sha256};
                        hex::encode(Sha256::digest(
                            serde_json::json!([
                                holding.registration.holding_id.as_str(),
                                holding.registration.slug.to_string(),
                                holding.host.to_string(),
                                company.as_str(),
                            ])
                            .to_string()
                            .as_bytes(),
                        ))
                    };
                    asset_financial_targets.push(
                        erpx_assets_server::public::financial_assets_http::FinancialAssetsTarget::new(
                            holding.host.clone(),
                            holding.registration.slug.clone(),
                            company.as_str().to_owned(),
                            Arc::new(
                                erpx_assets_server::public::financial_assets_authority::AuthorizingFinancialAssetsBackend::new(
                                    authority,
                                    pools[i + 1].clone(),
                                )
                                .with_context_key(Some(context_key)),
                            ),
                        ),
                    );
                    let asset_ports = Arc::new(crate::financial_asset_ports::FinancialAssetPorts::new(
                        holding.registration.holding_id.clone(),
                        company.clone(),
                        clock.clone(),
                        pools[i + 1].raw().clone(),
                    ));
                    let accounting_backend: Arc<
                        dyn erpx_assets_server::public::asset_accounting_http::AssetAccountingBackend,
                    > = Arc::new(
                        erpx_finance_server::public::asset_accounting::FinanceAssetAccountingBackend::new(
                            session_source,
                            Arc::new(
                                erpx_finance_server::public::asset_accounting::PgAssetAccountingPorts::new(
                                    pools[i + 1].raw().clone(),
                                    erpx_finance_server::public::asset_accounting::PgAssetAccountingPortsOptions {
                                        authorization: Some(asset_ports.clone()),
                                        journal: Some(asset_ports.clone()),
                                        money: Some(asset_ports.clone()),
                                        policy: Some(asset_ports.clone()),
                                        decision: Some(asset_ports.clone()),
                                        fixed_now: None,
                                    },
                                ),
                            ),
                            asset_ports,
                        ),
                    );
                    asset_accounting_targets.push(
                        erpx_assets_server::public::asset_accounting_http::AssetAccountingTarget::new(
                            holding.host.clone(),
                            holding.registration.slug.clone(),
                            company.as_str().to_owned(),
                            format!("https://{}", holding.host),
                            accounting_backend,
                        ),
                    );
                }
            }
        }
        for (i, holding) in config.holdings.iter().enumerate() {
            let Some(companies) = config.pos_companies.get(&holding.registration.holding_id) else {
                continue;
            };
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_POS_CONFIGURATION_INVALID")?,
            );
            for company in companies {
                let pos_service_clock = Arc::new(SharedClock(clock.clone()));
                let mut pos_configuration = crate::pos::PosConfiguration::new(
                    holding.registration.holding_id.clone(),
                    company.clone(),
                );
                let stripe_target = pos_stripes.iter().find(|stripe| {
                    stripe.holding == holding.registration.holding_id && stripe.company == *company
                });
                if let Some(stripe) = stripe_target {
                    pos_configuration = pos_configuration
                        .with_stripe_realm(stripe.realm.clone())
                        .map_err(|_| "PRIVATE_API_POS_STRIPE_CONFIGURATION_INVALID")?;
                }
                let pos_backend = Arc::new(crate::pos::PosBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    Arc::new(crate::pos::PosService::new(
                        authorizer.clone(),
                        pos_configuration,
                        pos_service_clock.clone(),
                    )),
                ));
                pos_targets.push(
                    erpx_pos_server::public::cash_movement_http::CashMovementHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: pos_backend.clone(),
                    },
                );
                pos_command_targets.push(
                    erpx_pos_server::public::commands_http::PosCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: pos_backend.clone(),
                    },
                );
                pos_workspace_targets.push(
                    erpx_pos_server::public::read_http::PosWorkspaceHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: pos_backend,
                    },
                );
                #[cfg(feature = "existing-business")]
                release_acceptance_targets.push(
                    erpx_platform_administration_server::public::native_release_acceptance_write::ReleaseAcceptanceWriteHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(ReleaseAcceptanceBackend {
                            authorizer: authorizer.clone(),
                            policy: config.policy.clone(),
                            pool: pools[i + 1].clone(),
                        }),
                    },
                );
                #[cfg(feature = "existing-business")]
                feature_catalogue_targets.push(
                    erpx_pms_server::public::feature_catalogue::FeatureCatalogueHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(FeatureCatalogueBackend {
                            authorizer: authorizer.clone(),
                            policy: config.policy.clone(),
                            pool: pools[i + 1].clone(),
                        }),
                    },
                );
                if let Some(stripe) = stripe_target {
                    let secret = erpx_pos_server::public::stripe::StripeWebhookSecret::new(
                        stripe.webhook_secret.clone(),
                    )
                    .map_err(|_| "PRIVATE_API_POS_STRIPE_CONFIGURATION_INVALID")?;
                    pos_stripe_webhook_targets.push(
                        erpx_pos_server::public::stripe::PosStripeWebhookTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            secret: Arc::new(secret),
                            clock: pos_service_clock.clone(),
                            backend: Arc::new(crate::pos_stripe::PosStripeWebhookService {
                                pool: pools[i + 1].clone(),
                                company: company.clone(),
                                clock: pos_service_clock.clone(),
                            }),
                        },
                    );
                }
            }
        }
        #[cfg(feature = "existing-business")]
        for (i, holding) in config.holdings.iter().enumerate() {
            let Some(companies) = config.crm_companies.get(&holding.registration.holding_id) else {
                continue;
            };
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_CRM_AUTHORITY_INVALID")?,
            );
            for company in companies {
                let crm_backend = Arc::new(crate::crm::CrmBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    Arc::new(crate::crm::CrmService::new(
                        authorizer.clone(),
                        crate::crm::CrmConfiguration::new(
                            holding.registration.holding_id.clone(),
                            company.clone(),
                        ),
                        Arc::new(SharedClock(clock.clone())),
                    )),
                ));
                crm_targets.push(
                    erpx_crm_server::public::pipeline_http::CrmPipelineHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: crm_backend.clone(),
                    },
                );
                if config.profile == Profile::OasisDemoStaging
                    && holding.host == OASIS_DEMO_HOLDING_HOST
                {
                    crm_sales_report_targets.push(
                        erpx_crm_server::public::sales_report_http::CrmSalesReportHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: crm_backend.clone(),
                        },
                    );
                }
                crm_marketing_report_targets.push(
                    erpx_crm_server::public::crm_marketing_report_http::CrmMarketingReportTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: crm_backend.clone(),
                    },
                );
                crm_history_targets.push(
                    erpx_crm_server::public::crm_case_event_history::CrmCaseEventHistoryHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: crm_backend.clone(),
                    },
                );
                crm_workspace_detail_targets.push(
                    erpx_crm_server::public::workspace_detail::CrmWorkspaceDetailHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: crm_backend.clone(),
                    },
                );
                crm_route_targets.push(
                    erpx_crm_server::public::crm_route_http::CrmRouteHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        guest_backend: crm_backend.clone(),
                        workspace_backend: crm_backend.clone(),
                    },
                );
                crm_command_targets.push(
                    erpx_crm_server::public::leads_http::CrmLeadCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::crm::CrmCommandBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::crm::CrmCommandService::new(
                                authorizer.clone(),
                                crate::crm::CrmConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                crm_activity_targets.push(
                    erpx_crm_server::public::activities_http::CrmActivityCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::crm::CrmActivityCommandBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::crm::CrmActivityCommandService::new(
                                authorizer.clone(),
                                crate::crm::CrmConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                crm_activity_workspace_targets.push(
                    erpx_crm_server::public::activity_workspace_http::CrmActivityWorkspaceHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::crm_activity_workspace::CrmActivityWorkspaceBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                Arc::new(
                                    crate::crm_activity_workspace::CrmActivityWorkspaceService::new(
                                        authorizer.clone(),
                                        crate::crm_activity_workspace::CrmActivityWorkspaceConfiguration::new(
                                            holding.registration.holding_id.clone(),
                                            company.clone(),
                                        ),
                                        Arc::new(SharedClock(clock.clone())),
                                    ),
                                ),
                            ),
                        ),
                    },
                );
                crm_sales_projection_targets.push(
                    erpx_crm_server::public::sales_projection::SalesProjectionHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::crm_sales_projection::CrmSalesProjectionBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                Arc::new(
                                    crate::crm_sales_projection::CrmSalesProjectionService::new(
                                        authorizer.clone(),
                                        crate::crm_sales_projection::CrmSalesProjectionConfiguration::new(
                                            holding.registration.holding_id.clone(),
                                            company.clone(),
                                        ),
                                        Arc::new(SharedClock(clock.clone())),
                                    ),
                                ),
                            ),
                        ),
                    },
                );
                crm_calendar_lead_facts_targets.push(
                    erpx_crm_server::public::calendar_lead_facts::CalendarLeadFactsHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::crm_calendar_lead_facts::CrmCalendarLeadFactsBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                Arc::new(
                                    crate::crm_calendar_lead_facts::CrmCalendarLeadFactsService::new(
                                        authorizer.clone(),
                                        crate::crm_calendar_lead_facts::CrmCalendarLeadFactsConfiguration::new(
                                            holding.registration.holding_id.clone(),
                                            company.clone(),
                                        ),
                                        Arc::new(SharedClock(clock.clone())),
                                    ),
                                ),
                            ),
                        ),
                    },
                );
                crm_collaboration_lead_targets.push(
                    erpx_crm_server::public::collaboration_lead::CollaborationLeadHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::crm_collaboration_lead::CrmCollaborationLeadBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                Arc::new(
                                    crate::crm_collaboration_lead::CrmCollaborationLeadService::new(
                                        authorizer.clone(),
                                        crate::crm_collaboration_lead::CrmCollaborationLeadConfiguration::new(
                                            holding.registration.holding_id.clone(),
                                            company.clone(),
                                        ),
                                        Arc::new(SharedClock(clock.clone())),
                                    ),
                                ),
                            ),
                        ),
                    },
                );
                crm_attachment_policy_targets.push(
                    erpx_crm_server::public::attachment_policy::AttachmentPolicyHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::crm_attachment_policy::CrmAttachmentPolicyBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                Arc::new(
                                    crate::crm_attachment_policy::CrmAttachmentPolicyService::new(
                                        authorizer.clone(),
                                        crate::crm_attachment_policy::CrmAttachmentPolicyConfiguration::new(
                                            holding.registration.holding_id.clone(),
                                            company.clone(),
                                        ),
                                        Arc::new(SharedClock(clock.clone())),
                                    ),
                                ),
                            ),
                        ),
                    },
                );
                crm_work_targets.push(erpx_crm_server::public::crm_work_http::CrmWorkHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: Arc::new(crate::crm_work::CrmWorkBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(crate::crm_work::CrmWorkService::new(
                            authorizer.clone(),
                            crate::crm_work::CrmWorkConfiguration::new(
                                holding.registration.holding_id.clone(),
                                company.clone(),
                            ),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    )),
                });
                let crm_intake_backend = Arc::new(crate::crm_intake::CrmIntakeBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    Arc::new(crate::crm_intake::CrmIntakeService::new(
                        authorizer.clone(),
                        crate::crm_intake::CrmIntakeConfiguration::new(
                            holding.registration.holding_id.clone(),
                            company.clone(),
                        ),
                        Arc::new(SharedClock(clock.clone())),
                    )),
                ));
                crm_identity_targets.push(
                    erpx_crm_server::public::accounts_http::CrmAccountCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: crm_intake_backend.clone(),
                    },
                );
                crm_intake_targets.push(
                    erpx_crm_server::public::leads_intake_http::CrmLeadIntakeHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: crm_intake_backend.clone(),
                    },
                );
                crm_route_command_targets.push(
                    erpx_crm_server::public::crm_route_command_http::CrmRouteCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        identity_backend: crm_intake_backend.clone(),
                        intake_backend: crm_intake_backend.clone(),
                        lead_backend: Arc::new(crate::crm::CrmCommandBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::crm::CrmCommandService::new(
                                authorizer.clone(),
                                crate::crm::CrmConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                #[cfg(feature = "existing-business")]
                {
                    let marketing_backend = Arc::new(crate::marketing::MarketingBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(crate::marketing::MarketingService::new(
                            authorizer.clone(),
                            crate::marketing::MarketingConfiguration::new(
                                holding.registration.holding_id.clone(),
                                company.clone(),
                            ),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    ));
                    marketing_targets.push(
                        erpx_marketing_server::public::campaign_attribution_http::MarketingCampaignHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: marketing_backend.clone(),
                        },
                    );
                    marketing_lead_targets.push(
                        erpx_marketing_server::public::lead_candidate_http::MarketingLeadHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: marketing_backend.clone(),
                        },
                    );
                    marketing_lead_command_targets.push(
                        erpx_marketing_server::public::lead_candidate_command_http::MarketingLeadCommandHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: marketing_backend.clone(),
                        },
                    );
                    marketing_route_command_targets.push(
                        erpx_marketing_server::public::marketing_route_command_http::MarketingRouteCommandHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: marketing_backend.clone(),
                        },
                    );
                }
            }
        }
        // Native Files command executor: one pool per Company so the owner write
        // runs inside that Holding's serializable unit.
        let files_executor = {
            let mut by_company = std::collections::BTreeMap::new();
            for (i, holding) in config.holdings.iter().enumerate() {
                for company in config
                    .operations_companies
                    .get(&holding.registration.holding_id)
                    .into_iter()
                    .flatten()
                {
                    by_company.insert(company.as_str().to_owned(), pools[i + 1].clone());
                }
            }
            Arc::new(
                crate::files_wave1b::FilesCommandPools::new(by_company)
                    .with_default(pools.get(1).cloned().unwrap_or_else(|| pools[0].clone())),
            )
        };
        // One whole-command binding route: one serializable Holding unit owns
        // the Finance guard, the Files set/link bind and the version step.
        let finance_attachment_binding_backend = {
            let mut by_company = std::collections::BTreeMap::new();
            for (i, holding) in config.holdings.iter().enumerate() {
                for company in config
                    .operations_companies
                    .get(&holding.registration.holding_id)
                    .into_iter()
                    .flatten()
                {
                    by_company.insert(company.as_str().to_owned(), pools[i + 1].clone());
                }
            }
            Arc::new(
                crate::finance_attachment_binding::FinanceAttachmentBindingBackendImpl::new(
                    by_company,
                    Some(pools.get(1).cloned().unwrap_or_else(|| pools[0].clone())),
                ),
            )
        };
        for (i, holding) in config.holdings.iter().enumerate() {
            let Some(companies) = config
                .operations_companies
                .get(&holding.registration.holding_id)
            else {
                continue;
            };
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_OPERATIONS_CONFIGURATION_INVALID")?,
            );
            #[cfg(feature = "existing-business")]
            {
                work_cursor_targets.push((
                    holding.host.clone(),
                    holding.registration.slug.clone(),
                    format!("https://{}", holding.host),
                ));
                admin_owner_targets.push((
                    holding.host.clone(),
                    holding.registration.slug.clone(),
                    format!("https://{}", holding.host),
                    false,
                ));
                manage_owner_targets.push((
                    holding.host.clone(),
                    holding.registration.slug.clone(),
                    format!("https://{}", holding.host),
                    false,
                ));
                agent_quota_targets.push((
                    holding.host.clone(),
                    holding.registration.slug.clone(),
                    format!("https://{}", holding.host),
                ));
                agent_owner_targets.push((
                    holding.host.clone(),
                    holding.registration.slug.clone(),
                    format!("https://{}", holding.host),
                    false,
                ));
                wf1a7_targets.push((
                    holding.host.clone(),
                    holding.registration.slug.clone(),
                    format!("https://{}", holding.host),
                ));
                records_native_targets.push(
                    erpx_records_server::public::native_command_http::NativeCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::records_wave2::RecordsNativeBackend::new(
                            pools[i + 1].clone(),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    },
                );
                procurement_native_targets.push(
                    erpx_procurement_server::public::native_command_http::NativeCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::procurement_wave2::ProcurementNativeBackend::new(
                            pools[i + 1].clone(),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    },
                );
                executive_evidence_targets.push(
                    erpx_platform_runtime_server::public::executive_evidence::ExecutiveEvidenceHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::executive_evidence_wave2::ExecutiveEvidenceBackend::new(
                                pools[i + 1].clone(),
                                holding.registration.holding_id.clone(),
                                Arc::new(SharedClock(clock.clone())),
                            ),
                        ),
                    },
                );
                {
                    let holding_id = holding.registration.holding_id.clone();
                    let resolver: Arc<
                        dyn erpx_files_server::public::document_derivative::DocumentDerivativeActorResolver,
                    > = Arc::new(
                        erpx_files_server::public::document_derivative::SessionDocumentDerivativeActorResolver::new(
                            Arc::new(
                                erpx_files_server::public::document_derivative::HoldingDerivativeIdentityPort::new(
                                    authorizer.clone(),
                                    (*config.policy).clone(),
                                ),
                            ),
                            holding.registration.slug.clone(),
                        ),
                    );
                    let store: Arc<
                        dyn erpx_files_server::public::document_derivative::DocumentDerivativeByteStore,
                    > = match &document_derivative_minio {
                        Some(minio) => match erpx_files_server::public::document_derivative::MinioDerivativeByteStore::for_holding(
                            minio.clone(),
                            config.environment(),
                            &holding_id,
                        ) {
                            Ok(store) => Arc::new(store),
                            Err(_) => Arc::new(
                                erpx_files_server::public::document_derivative::UnavailableDocumentDerivativeByteStore,
                            ),
                        },
                        None => Arc::new(
                            erpx_files_server::public::document_derivative::UnavailableDocumentDerivativeByteStore,
                        ),
                    };
                    document_derivative_targets.push(
                        erpx_files_server::public::document_derivative::DocumentDerivativeTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: Arc::new(
                                erpx_files_server::public::document_derivative::PgDocumentDerivativeBackend::new(
                                    pools[i + 1].clone(),
                                    document_derivative_ports.clone(),
                                    store,
                                    resolver,
                                    holding_id.as_str().to_owned(),
                                ),
                            ),
                        },
                    );
                }
                if let (Some(intake), Some(root)) =
                    (&billing_evidence_intake, &billing_evidence_root)
                {
                    billing_evidence_transfer_targets.push(
                        erpx_billing_server::public::evidence_transfer_http::BillingEvidenceTransferHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: Arc::new(
                                erpx_billing_server::public::evidence_transfer_backend::BillingEvidenceTransferBackend::new(
                                    holding.registration.holding_id.clone(),
                                    pools[0].clone(),
                                    Arc::new(
                                        erpx_billing_server::public::evidence_transfer_backend::HeaderBillingEvidenceSessionPort,
                                    ),
                                    Arc::new(
                                        erpx_billing_server::public::evidence_transfer_backend::FilesystemEvidenceByteStore::new(
                                            root.clone(),
                                        ),
                                    ),
                                    intake.clone(),
                                ),
                            ),
                        },
                    );
                    if let Ok(scan_port) =
                        erpx_billing_server::public::evidence_scan_backend::ClamdBillingEvidenceScanPort::from_env()
                    {
                        billing_evidence_scan_targets.push(
                            erpx_billing_server::public::evidence_scan_http::BillingEvidenceScanHttpTarget {
                                host: holding.host.clone(),
                                holding_slug: holding.registration.slug.clone(),
                                origin: format!("https://{}", holding.host),
                                backend: Arc::new(
                                    erpx_billing_server::public::evidence_scan_backend::BillingEvidenceScanBackend::new(
                                        holding.registration.holding_id.clone(),
                                        pools[0].clone(),
                                        Arc::new(
                                            erpx_billing_server::public::evidence_transfer_backend::HeaderBillingEvidenceSessionPort,
                                        ),
                                        Arc::new(
                                            erpx_billing_server::public::evidence_transfer_backend::FilesystemEvidenceByteStore::new(
                                                root.clone(),
                                            ),
                                        ),
                                        Arc::new(scan_port),
                                        intake.clone(),
                                    ),
                                ),
                            },
                        );
                    }
                }
                rfq_targets.push(
                    erpx_procurement_server::public::native_r3_rfq::RfqHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            erpx_procurement_server::public::native_r3_rfq::pg_rfq_http_backend_with_staging(
                                PgUnitOfWork::new(pools[i + 1].clone()),
                                |request: &erpx_procurement_server::public::native_r3_rfq::RfqHttpRequest<'_>| {
                                    crate::rfq_bind::rfq_actor_of(request)
                                },
                                Some(crate::work_probe::commerce_purchased_access_port(
                                    holding.registration.holding_id.clone(),
                                )),
                                rfq_mode,
                                Some(Arc::new(
                                    |actor: &erpx_procurement_server::public::native_r3_rfq::RfqActor| {
                                        crate::rfq_bind::rfq_evidence_port(actor)
                                    },
                                )),
                                Some(Arc::new(crate::rfq_bind::RfqNoticeAdapter)),
                            ),
                        ),
                    },
                );
                ecommerce_native_targets.push(
                    erpx_ecommerce_server::public::wave2_http::CheckoutWave2HttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::ecommerce_wave2::CheckoutWave2Backend::new(
                            pools[i + 1].clone(),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    },
                );
                marketing_native_targets.push(
                    erpx_marketing_server::public::native_command_http::NativeCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::marketing_wave2_native::MarketingNativeBackend::new(
                                pools[i + 1].clone(),
                                pools[0].clone(),
                                Arc::new(SharedClock(clock.clone())),
                            ),
                        ),
                    },
                );
                if !marketing_lead_command_targets.iter().any(|target| {
                    target.host == holding.host && target.holding_slug == holding.registration.slug
                }) {
                    marketing_lead_command_targets.push(
                        erpx_marketing_server::public::lead_candidate_command_http::MarketingLeadCommandHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: Arc::new(crate::marketing_wave2::MarketingWave2Backend::new(pools[i + 1].clone(), Arc::new(SharedClock(clock.clone())))),
                        },
                    );
                }
                engineering_enrollment_targets.push(
                    erpx_platform_administration_server::public::engineering_enrollment_http::EngineeringEnrollmentHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::platform_administration_wave2::EngineeringEnrollmentBackend::new(pools[0].clone(), Arc::new(SharedClock(clock.clone())))),
                    },
                );
                engineering_verification_targets.push(
                    erpx_platform_administration_server::public::native_engineering_verification_read_http::EngineeringVerificationReadHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::platform_administration_wave2::EngineeringVerificationReadBackend::new(pools[0].clone())),
                    },
                );
                email_delivery_targets.push(
                    erpx_manage_erpx_server::public::email_delivery_http::EmailDeliveryHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::manage_erpx_wave2::EmailDeliveryBackend::new(
                            pools[0].clone(),
                        )),
                    },
                );
                commercial_grant_save_targets.push(
                    erpx_commercial_server::public::wave2_http::GrantSaveHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::commercial_wave2::GrantSaveBackend::new(
                            pools[i + 1].clone(),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    },
                );
                commercial_owner_write_targets.push(
                    erpx_commercial_server::public::owner_write_http::OwnerWriteTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::commercial_owner_write::CommercialOwnerWriteBackend::new(
                                pools[i + 1].clone(),
                                Arc::new(SharedClock(clock.clone())),
                            ),
                        ),
                    },
                );
                commercial_owner_read_targets.push(
                    erpx_commercial_server::public::owner_read_http::OwnerReadTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::commercial_owner_read::CommercialOwnerReadBackend),
                    },
                );
                pos_startup_facts_targets.push((
                    erpx_pos_server::public::startup_facts::FactsTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                    },
                    pools[i + 1].clone(),
                ));
                pos_checkout_return_targets.push(
                    erpx_pos_server::public::native_checkout_return::CheckoutReturnTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                    },
                );
                pos_native_targets.push(
                    erpx_pos_server::public::owner_writes_http::PosOwnerWriteTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::pos_owner_writes::PosOwnerWriteBackendImpl::new(
                            Arc::new(crate::pos_owner_writes::PosOwnerWriteCompanyExecutor::new(
                                pools[i + 1].clone(),
                            )),
                        )),
                    },
                );
                organization_native_targets.push(
                    erpx_organization_server::public::organization_owner_write::OrganizationOwnerWriteTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::organization_owner_write::OrganizationOwnerWriteBackendImpl::new(pools[i + 1].clone(), Arc::new(SharedClock(clock.clone())))),
                    },
                );
                commerce_owner_write_targets.push(
                    erpx_commerce_server::public::owner_write_http::OwnerWriteTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::commerce_owner_write::CommerceOwnerWriteBackend::new(
                                pools[i + 1].clone(),
                                Arc::new(SharedClock(clock.clone())),
                            ),
                        ),
                    },
                );
                {
                    use erpx_commerce_server::public::quality_receipt_origin_read::{
                        PgQualityReceiptOriginRead, QualityReceiptOriginRead,
                        QualityReceiptOriginReadTarget,
                    };
                    let reader: Arc<dyn QualityReceiptOriginRead> =
                        Arc::new(PgQualityReceiptOriginRead::new(pools[i + 1].clone()));
                    commerce_receipt_origin_targets.push((
                        QualityReceiptOriginReadTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        reader,
                    ));
                }
                {
                    use erpx_commerce_server::public::records_request_page_source::{
                        CommerceCurrencyRead, CommerceCurrencyReadTarget, PgCommerceCurrencyRead,
                    };
                    let reader: Arc<dyn CommerceCurrencyRead> =
                        Arc::new(PgCommerceCurrencyRead::new(pools[i + 1].clone()));
                    commerce_currency_targets.push((
                        CommerceCurrencyReadTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        reader,
                    ));
                }
                commerce_warehouse_targets.push(
                    erpx_commerce_server::public::wave2_http::WarehouseSaveHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::commerce_wave2::WarehouseSaveBackend::new(
                            pools[i + 1].clone(),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    },
                );
                commerce_sales_service_products_targets.push(
                    erpx_commerce_server::public::sales_service_products_http::SalesServiceProductsHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: crate::commerce_sales_service_products::commerce_sales_service_products_backend(
                            pools[i + 1].clone(),
                            Arc::new(HoldingWorkAuthorizer::new(pools[0].clone(), pools[i + 1].clone(), holding.registration.holding_id.clone(), (*config.policy).clone(), clock.clone(), config.holdings_registry.clone()).map_err(|_| "PRIVATE_API_COMMERCE_SALES_SERVICE_PRODUCTS_CONFIGURATION_INVALID")?),
                            config.policy.clone(),
                            holding.registration.holding_id.clone(),
                        ),
                    },
                );
                commerce_posting_setup_targets.push(
                    erpx_commerce_server::public::posting_setup_http::PostingSetupHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: crate::commerce_posting_setup::commerce_posting_setup_backend(
                            pools[i + 1].clone(),
                            clock.clone(),
                            Arc::new(
                                HoldingWorkAuthorizer::new(
                                    pools[0].clone(),
                                    pools[i + 1].clone(),
                                    holding.registration.holding_id.clone(),
                                    (*config.policy).clone(),
                                    clock.clone(),
                                    config.holdings_registry.clone(),
                                )
                                .map_err(
                                    |_| "PRIVATE_API_COMMERCE_POSTING_SETUP_CONFIGURATION_INVALID",
                                )?,
                            ),
                            config.policy.clone(),
                            holding.registration.holding_id.clone(),
                        ),
                    },
                );
                inventory_native_targets.push(
                    erpx_inventory_server::public::native_command_http::NativeCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::inventory_wave2::InventoryNativeBackend::new(
                            pools[i + 1].clone(),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    },
                );
                crm_native_targets.push(
                    erpx_crm_server::public::native_command_http::NativeCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::crm_wave2_native::CrmNativeBackend::new(
                            pools[i + 1].clone(),
                            pools[0].clone(),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    },
                );
                runtime_native_targets.push(
                    erpx_platform_runtime_server::public::native_command_http::NativeCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::runtime_wave2_native::RuntimeNativeBackend::new(
                            pools[i + 1].clone(),
                            pools[0].clone(),
                            Arc::new(SharedClock(clock.clone())),
                            runtime_policy.clone(),
                        )),
                    },
                );
            }
            for company in companies {
                if !config
                    .finance_journal_reads
                    .contains_key(&holding.registration.holding_id)
                {
                    people_payroll_targets.push(
                        erpx_people_payroll_server::public::payroll_summary_http::PayrollReadHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: Arc::new(crate::people_payroll::PeoplePayrollBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                Arc::new(crate::people_payroll::PeoplePayrollService::new(
                                    authorizer.clone(),
                                    crate::people_payroll::PeoplePayrollConfiguration::new(
                                        holding.registration.holding_id.clone(),
                                        company.clone(),
                                    ),
                                    Arc::new(SharedClock(clock.clone())),
                                )),
                            )),
                        },
                    );
                }
                operations_targets.push(
                    erpx_operations_server::public::operations_http::OperationsHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::operations::OperationsBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::operations::OperationsService::new(
                                authorizer.clone(),
                                crate::operations::OperationsConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                #[cfg(feature = "existing-business")]
                let manufacturing_backend =
                    Arc::new(crate::manufacturing::ManufacturingBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(crate::manufacturing::ManufacturingService::new(
                            authorizer.clone(),
                            crate::manufacturing::ManufacturingConfiguration::new(
                                holding.registration.holding_id.clone(),
                                company.clone(),
                            ),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    ));
                #[cfg(feature = "existing-business")]
                bom_targets.push(erpx_manufacturing_server::public::bom_http::BomHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: manufacturing_backend.clone(),
                });
                specification_targets.push(
                    erpx_manufacturing_server::public::specification::SpecificationHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: manufacturing_backend.clone(),
                    },
                );
                manufacturing_order_targets.push(ManufacturingOrderHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    command: Arc::new(ManufacturingOrderCommand {
                        authorizer: authorizer.clone(),
                        holding: holding.registration.holding_id.clone(),
                        company: company.clone(),
                        clock: Arc::new(SharedClock(clock.clone())),
                    }),
                });
                manufacturing_profile_targets.push(
                    erpx_manufacturing_server::public::accounting_profile_wave3_http::ProfileHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::manufacturing_wave3::ManufacturingProfileBackend::new(
                                pools[i + 1].clone(),
                                Arc::new(SharedClock(clock.clone())),
                            ),
                        ),
                    },
                );
                manufacturing_owner_write_targets.push(
                    erpx_manufacturing_server::public::owner_write_wave3_http::OwnerWriteTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::manufacturing_wave3::ManufacturingOwnerWriteBackend::new(
                                pools[i + 1].clone(),
                                Arc::new(SharedClock(clock.clone())),
                            ),
                        ),
                    },
                );
                manufacturing_read_targets.push((
                    holding.host.clone(),
                    holding.registration.slug.clone(),
                    format!("https://{}", holding.host),
                ));
                marketing_read_targets.push((
                    holding.host.clone(),
                    holding.registration.slug.clone(),
                    format!("https://{}", holding.host),
                ));
                assets_read_targets.push((
                    holding.host.clone(),
                    holding.registration.slug.clone(),
                    format!("https://{}", holding.host),
                ));
                legal_read_targets.push((
                    holding.host.clone(),
                    holding.registration.slug.clone(),
                    format!("https://{}", holding.host),
                ));
                let mut pms_service = crate::pms::PmsService::new(
                    authorizer.clone(),
                    crate::pms::PmsConfiguration::new(
                        holding.registration.holding_id.clone(),
                        company.clone(),
                    ),
                    Arc::new(SharedClock(clock.clone())),
                );
                if let Some(booking_mail) = crate::pms::PmsService::<SharedClock>::booking_mail_config(
                    format!("https://{}", holding.host),
                ) {
                    pms_service = pms_service.with_booking_mail_config(booking_mail);
                }
                pms_service = pms_service.with_pool(pools[i + 1].clone());
                let pms_backend = Arc::new(crate::pms::PmsBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    Arc::new(pms_service),
                ));
                pms_targets.push(erpx_pms_server::public::pms_http::PmsHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: pms_backend.clone(),
                });
                for host in [holding.host.clone(), "booking-dev-erpx.jesadakorn.com".to_owned()] {
                    pms_public_booking_targets.push(
                        erpx_pms_server::public::public_booking_http::PublicBookingTarget {
                            origin: format!("https://{host}"),
                            host,
                            holding_slug: holding.registration.slug.clone(),
                            backend: pms_backend.clone(),
                        },
                    );
                }
                pms_payment_status_targets.push(
                    erpx_pms_server::public::payment_status::PmsPaymentStatusHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        backend: pms_backend.clone(),
                    },
                );
                pms_stay_room_targets.push(
                    erpx_pms_server::public::stay_room::PmsStayRoomHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: pms_backend.clone(),
                    },
                );
                pms_room_command_targets.push(
                    erpx_pms_server::public::room_command::PmsRoomCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: pms_backend.clone(),
                    },
                );
                routine_targets.push(
                    erpx_operations_server::public::routine_commands_http::RoutineHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::routine_commands::RoutineBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::routine_commands::RoutineService::new(
                                authorizer.clone(),
                                crate::routine_commands::RoutineConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                pms_report_targets.push(erpx_pms_server::public::report::PmsReportHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: pms_backend.clone(),
                });
                pms_reservation_targets.push(
                    erpx_pms_server::public::reservation::PmsReservationHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: pms_backend.clone(),
                    },
                );
                pms_guest_account_targets.push(
                    erpx_pms_server::public::guest_account::PmsGuestAccountHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: pms_backend,
                    },
                );
                {
                    let legal_backend = Arc::new(crate::legal::LegalBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(crate::legal::LegalService::new(
                            authorizer.clone(),
                            crate::legal::LegalConfiguration::new(
                                holding.registration.holding_id.clone(),
                                holding.registration.slug.clone(),
                                company.clone(),
                            ),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    ));
                    legal_trust_targets.push(
                        erpx_legal_server::public::trust_http::LegalTrustHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: legal_backend.clone(),
                        },
                    );
                    legal_retention_targets.push(
                        erpx_legal_server::public::auxiliary::LegalRetentionHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            pool: pools[i + 1].clone(),
                            clock: Arc::new(SharedClock(clock.clone())),
                            backend: Arc::new(crate::legal::LegalRetentionBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                authorizer.clone(),
                                crate::legal::LegalConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    holding.registration.slug.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        },
                    );
                    legal_auxiliary_targets.push(
                        erpx_legal_server::public::auxiliary::LegalAuxiliaryHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: legal_backend.clone(),
                        },
                    );
                    legal_targets.push(erpx_legal_server::public::legal_records::LegalHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::legal::LegalBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::legal::LegalService::new(
                                authorizer.clone(),
                                crate::legal::LegalConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    holding.registration.slug.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    });
                    let legal_portal_product = config.policy.products.iter().find(|product| {
                        product.holding_id == holding.registration.holding_id
                            && product.audience == "legal-portal"
                    });
                    let legal_portal_configured =
                        native_legal_portal_holdings.iter().any(|configured| {
                            configured.holding_slug == holding.registration.slug
                                && configured.holding == holding.registration.holding_id
                                && (configured.host == holding.host
                                    || legal_portal_product
                                        .is_some_and(|portal| portal.host == configured.host))
                        });
                    if legal_portal_configured {
                        legal_portal_targets.push(
                            erpx_legal_server::public::native_r3_legal_portal::PortalTarget {
                                host: holding.host.clone(),
                                holding_slug: holding.registration.slug.clone(),
                                origin: format!("https://{}", holding.host),
                                context_key: holding.registration.holding_id.as_str().to_owned(),
                            },
                        );
                        if let Some(legal_portal) = legal_portal_product {
                            legal_portal_targets.push(
                                erpx_legal_server::public::native_r3_legal_portal::PortalTarget {
                                    host: legal_portal.host.clone(),
                                    holding_slug: holding.registration.slug.clone(),
                                    origin: legal_portal.origin.clone(),
                                    context_key: holding.registration.holding_id.as_str().to_owned(),
                                },
                            );
                        }
                    }
                }
                #[cfg(feature = "existing-business")]
                {
                    notification_statement_targets.push(
                        erpx_collaboration_server::public::notification_statement_http::StatementTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: Arc::new(crate::collaboration::CollaborationWorkBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                Arc::new(crate::collaboration::CollaborationWorkService::new(
                                    authorizer.clone(),
                                    crate::collaboration::SocialConfiguration::new(
                                        holding.registration.holding_id.clone(),
                                        company.clone(),
                                    ),
                                    Arc::new(SharedClock(clock.clone())),
                                )),
                            )),
                        },
                    );
                    notification_statement_system_targets.push(
                        erpx_collaboration_server::public::notification_statement_http::StatementTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: Arc::new(
                                crate::collaboration::SystemNotificationBackend::new(
                                    pools[i + 1].clone(),
                                ),
                            ),
                        },
                    );
                    notification_statement_companies.push(company.clone());
                    wf1a7_company_pools.insert(company.as_str().to_owned(), pools[i + 1].clone());
                    runtime_company_pools
                        .insert(company.as_str().to_owned(), pools[i + 1].clone());
                    crm_company_pools.insert(company.as_str().to_owned(), pools[i + 1].clone());
                    inventory_company_pools
                        .insert(company.as_str().to_owned(), pools[i + 1].clone());
                    company_money_pools
                        .insert(company.as_str().to_owned(), pools[i + 1].clone());
                    finance_owner_write_pools
                        .insert(company.as_str().to_owned(), pools[i + 1].clone());
                    pos_owner_write_company_pools
                        .insert(company.as_str().to_owned(), pools[i + 1].clone());
                    organization_owner_write_company_pools
                        .insert(company.as_str().to_owned(), pools[i + 1].clone());
                    records_company_pools
                        .insert(company.as_str().to_owned(), pools[i + 1].clone());
                    procurement_company_pools
                        .insert(company.as_str().to_owned(), pools[i + 1].clone());
                    agent_pools.insert(
                        holding.registration.slug.clone(),
                        pools[i + 1].clone(),
                    );
                    marketing_company_pools
                        .insert(company.as_str().to_owned(), pools[i + 1].clone());
                    collaboration_work_targets.push(
                        erpx_collaboration_server::public::collaboration_work_http::CollaborationWorkHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: Arc::new(
                                crate::collaboration::CollaborationWorkBackend::new(
                                    config.policy.clone(),
                                    Arc::new(FinanceJournalReadScopeHeaders),
                                    Arc::new(
                                        crate::collaboration::CollaborationWorkService::new(
                                            authorizer.clone(),
                                            crate::collaboration::SocialConfiguration::new(
                                                holding.registration.holding_id.clone(),
                                                company.clone(),
                                            ),
                                            Arc::new(SharedClock(clock.clone())),
                                        ),
                                    ),
                                ),
                            ),
                        },
                    );
                    ecommerce_checkout_targets.push((
                        erpx_ecommerce_server::public::native_checkout_detail::CheckoutDetailTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    ));
                    planning_obligations_targets.push(
                        erpx_planning_server::public::package_obligations::PlanningPackageObligationsTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            company_id: company.as_str().to_owned(),
                            backend: std::sync::Arc::new(
                                erpx_planning_server::public::package_obligations::PgPlanningPackageObligationsBackend::new_with_header_session(
                                    pools[i + 1].clone(),
                                ),
                            ),
                        },
                    );
                    org_spending_template_targets.push((
                        erpx_organization_server::public::native_spending_template::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    ));
                    org_default_pay_targets.push((
                        erpx_organization_server::public::native_default_pay::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    ));
                }
                #[cfg(feature = "existing-business")]
                {
                    let inbox = crate::collaboration::InboxService::new(
                        authorizer.clone(),
                        crate::collaboration::SocialConfiguration::new(
                            holding.registration.holding_id.clone(),
                            company.clone(),
                        ),
                        Arc::new(SharedClock(clock.clone())),
                    );
                    let inbox = if matches!(
                        config.field_service_source_record_reads.get(&holding.registration.holding_id),
                        Some(crate::field_service_source_record::SourceRecordMode::Enforced)
                    ) {
                        inbox.with_field_candidates(cfg!(feature = "field-service-http")
                            && config.field_service_initial_counts.contains_key(&holding.registration.holding_id))
                    } else {
                        inbox
                    };
                    let inbox_service = Arc::new(inbox);
                    collaboration_inbox_targets.push(
                        erpx_collaboration_server::public::inbox_http::InboxHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: Arc::new(crate::collaboration::InboxBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                inbox_service.clone(),
                            )),
                        },
                    );
                    collaboration_inbox_write_targets.push(
                        erpx_collaboration_server::public::inbox_post_http::InboxWriteTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: Arc::new(crate::collaboration::InboxWriteBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                inbox_service,
                            )),
                        },
                    );
                }
                #[cfg(feature = "existing-business")]
                {
                    #[cfg(feature = "files-scan-worker")]
                    let files: Option<
                        Arc<
                            dyn erpx_collaboration_server::public::messaging_http::MessagingFilesPort,
                        >,
                    > = match messaging_files_roots
                        .get(&holding.registration.holding_id)
                    {
                        Some(root) => {
                            let store =
                                erpx_files_server::public::canonical_original::LocalOriginalStore::open(
                                    root, 8,
                                )
                                .map_err(|_| "PRIVATE_API_FIELD_FILES_CONFIGURATION_INVALID")?;
                            let audience = Arc::new(
                                crate::collaboration::CompositionMessagingFilesAudience::new(
                                    config.policy.clone(),
                                    Arc::new(FinanceJournalReadScopeHeaders),
                                    authorizer.clone(),
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                    clock.clone(),
                                ),
                            );
                            Some(Arc::new(
                                erpx_files_server::public::messaging_files::PgMessagingFiles::new(
                                    pools[i + 1].clone(),
                                    audience,
                                    Arc::new(store),
                                    clock.clone(),
                                ),
                            ))
                        }
                        None => None,
                    };
                    #[cfg(not(feature = "files-scan-worker"))]
                    let files: Option<
                        Arc<
                            dyn erpx_collaboration_server::public::messaging_http::MessagingFilesPort,
                        >,
                    > = None;
                    messaging_targets.push(
                        erpx_collaboration_server::public::messaging_http::MessagingHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: Arc::new(crate::collaboration::MessagingBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                Arc::new(crate::collaboration::MessagingService::new(
                                    authorizer.clone(),
                                    crate::collaboration::SocialConfiguration::new(
                                        holding.registration.holding_id.clone(),
                                        company.clone(),
                                    ),
                                    pools[0].clone(),
                                    Arc::new(SharedClock(clock.clone())),
                                )),
                            )),
                            files,
                        },
                    );
                }
                #[cfg(feature = "existing-business")]
                {
                    let entry_inspector = Arc::new(
                        erpx_identity_access_server::public::work_context::HoldingWorkContextInspector::new(
                            pools[0].clone(),
                            pools[i + 1].clone(),
                            holding.registration.holding_id.clone(),
                            (*config.policy).clone(),
                            clock.clone(),
                            config.holdings_registry.clone(),
                        ).map_err(|_| "PRIVATE_API_SOCIAL_ENTRY_INSPECTOR_INVALID")?,
                    );
                    let social_backend = Arc::new(crate::collaboration::SocialBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::collaboration::SocialService::new(
                                authorizer.clone(),
                                crate::collaboration::SocialConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                    ).with_entry_inspector(entry_inspector));
                    social_targets.push(crate::collaboration::social_target(
                        holding.host.clone(),
                        holding.registration.slug.clone(),
                        format!("https://{}", holding.host),
                        social_backend.clone(),
                    ));
                    beta_drafts_targets.push(
                        erpx_collaboration_server::public::beta_drafts_http::BetaDraftsTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: social_backend,
                        },
                    );
                    beta_targets.push(erpx_collaboration_server::public::beta_http::BetaHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(erpx_collaboration_server::public::beta_http::PgBetaBackend::new(
                            pools[i + 1].clone(),
                        )),
                    });
                }
                #[cfg(feature = "existing-business")]
                {
                    agent_targets.push(crate::agent_governance::agent_target(
                        holding.host.clone(),
                        holding.registration.slug.clone(),
                        format!("https://{}", holding.host),
                        Arc::new(crate::agent_governance::AgentGovernanceBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::agent_governance::AgentGovernanceService::new(
                                authorizer.clone(),
                                crate::agent_governance::AgentGovernanceConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    ));
                    agent_workspace_targets.push(crate::agent_governance::agent_workspace_target(
                        holding.host.clone(),
                        holding.registration.slug.clone(),
                        holding.registration.holding_id.clone().into(),
                        format!("https://{}", holding.host),
                        Arc::new(crate::agent_governance::AgentWorkspaceReadBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::agent_governance::AgentGovernanceService::new(
                                authorizer.clone(),
                                crate::agent_governance::AgentGovernanceConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    ));
                }
                ai_provider_targets.push(crate::agent_ai_providers::ai_provider_target(
                    holding.host.clone(),
                    holding.registration.slug.clone(),
                    format!("https://{}", holding.host),
                    Arc::new(crate::agent_ai_providers::AiProviderBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(crate::agent_ai_providers::AiProviderService::new(
                            authorizer.clone(),
                            crate::agent_ai_providers::AiProviderConfiguration::new(
                                holding.registration.holding_id.clone(),
                                company.clone(),
                            ),
                            crate::agent_ai_providers::AiProviderRuntime::from_environment(),
                            crate::agent_ai_providers::credential_keys_from_environment(),
                            Some(pools[i + 1].clone()),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    )),
                ));
                {
                    let support_workspace_backend =
                        Arc::new(crate::support_workspace::SupportWorkspaceBackend::new(
                            Arc::new(crate::support_workspace::SupportWorkspaceService::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                authorizer.clone(),
                                crate::support_workspace::SupportWorkspaceConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    holding.registration.slug.clone(),
                                    company.clone(),
                                ),
                                pools[0].clone(),
                                pools[i + 1].clone(),
                                config.configured_holdings(),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        ));
                    support_ticket_portal_targets.push(
                        erpx_support_server::public::ticket_portal_http::TicketPortalHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: support_workspace_backend.clone(),
                        },
                    );
                    support_service_team_targets.push(
                        erpx_support_server::public::service_teams_http::ServiceTeamHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: support_workspace_backend.clone(),
                        },
                    );
                    support_auxiliary_targets.push(
                        erpx_support_server::public::support_auxiliary_http::SupportAuxiliaryHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: support_workspace_backend.clone(),
                        },
                    );
                }
                let procurement_backend = Arc::new(crate::procurement::ProcurementBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    Arc::new(crate::procurement::ProcurementService::new(
                        authorizer.clone(),
                        crate::procurement::ProcurementConfiguration::new(
                            holding.registration.holding_id.clone(),
                            company.clone(),
                        ),
                        Arc::new(SharedClock(clock.clone())),
                    )),
                ));
                procurement_targets.push(
                    erpx_procurement_server::public::supplier_promise_history_http::SupplierPromiseHistoryHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: procurement_backend.clone(),
                    },
                );
                procurement_command_targets.push(
                    erpx_procurement_server::public::supplier_promise_command_http::SupplierPromiseCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: procurement_backend.clone(),
                    },
                );
                procurement_policy_targets.push(
                    erpx_procurement_server::public::supplier_bill_policy_read::SupplierBillPolicyHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: procurement_backend.clone(),
                    },
                );
                files_command_targets.push(
                    Arc::new(crate::files_wave1b::FilesCommandBackendImpl::new(
                        files_executor.clone(),
                    ))
                    .target(
                            holding.host.clone(),
                            holding.registration.slug.clone(),
                            format!("https://{}", holding.host),
                        ),
                );
                finance_attachment_binding_targets.push(
                    finance_attachment_binding_backend.clone().target(
                        holding.host.clone(),
                        holding.registration.slug.clone(),
                        format!("https://{}", holding.host),
                    ),
                );
                procurement_bill_id_targets.push(
                    erpx_procurement_server::public::supplier_bill_id_http::SupplierBillIdHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        detail_backend: procurement_backend.clone(),
                        command_backend: procurement_backend.clone(),
                    },
                );
                procurement_bill_command_targets.push(
                    erpx_procurement_server::public::supplier_bill_command_http::SupplierBillCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: procurement_backend,
                    },
                );
                procurement_bill_workspace_targets.push(
                    erpx_procurement_server::public::native_r3_supplier_bill_workspace::SupplierBillWorkspaceHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            erpx_procurement_server::public::native_r3_supplier_bill_workspace::PgSupplierBillWorkspaceHttpBackend::new(
                                PgUnitOfWork::new(pools[i + 1].clone()),
                                Arc::new(crate::supplier_bill_workspace_bind::SupplierBillWorkspaceActorPortImpl::new(
                                    pools[i + 1].clone(),
                                    holding.registration.holding_id.clone(),
                                )),
                            ),
                        ),
                    },
                );
                #[cfg(feature = "existing-business")]
                #[cfg(feature = "existing-business")]
                #[cfg(feature = "existing-business")]
                ecommerce_targets.push(
                    erpx_ecommerce_server::public::ecommerce_http::EcommerceHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::ecommerce::EcommerceBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::ecommerce::EcommerceService::new(
                                authorizer.clone(),
                                crate::ecommerce::EcommerceConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                ecom_exec_metric_targets.push((
                    erpx_ecommerce_server::public::native_exec_metric::ExecMetricTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                    },
                    pools[i + 1].clone(),
                ));
                ecommerce_listing_targets.push(
                    erpx_ecommerce_server::public::ecommerce_http::EcommerceListingHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::ecommerce_listing::EcommerceListingBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::ecommerce_listing::EcommerceListingService::new(
                                authorizer.clone(),
                                crate::ecommerce::EcommerceConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                ecommerce_route_command_targets.push(
                    erpx_ecommerce_server::public::ecommerce_route_command_http::EcommerceRouteCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        channel_backend: Arc::new(crate::ecommerce::EcommerceBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::ecommerce::EcommerceService::new(
                                authorizer.clone(),
                                crate::ecommerce::EcommerceConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                        listing_backend: Arc::new(crate::ecommerce_listing::EcommerceListingBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::ecommerce_listing::EcommerceListingService::new(
                                authorizer.clone(),
                                crate::ecommerce::EcommerceConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                        cart_backend: Arc::new(
                            erpx_ecommerce_server::public::cart::EcommerceCartPostgresBackend::new(
                                pools[i + 1].clone(),
                                Arc::new(SharedClock(clock.clone())),
                            )
                            .with_money(Arc::new(crate::ecommerce_wave2::FinanceMoneySnapshot))
                            .with_quote(Arc::new(crate::ecommerce_route::CartQuoteBackend::new(
                                pools[i + 1].clone(),
                                Arc::new(SharedClock(clock.clone())),
                            ))),
                        ),
                        route_backend: Arc::new(crate::ecommerce_route::EcommerceRouteCommandBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::ecommerce_route::EcommerceRouteCommandService::new(
                                authorizer.clone(),
                                crate::ecommerce::EcommerceConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                #[cfg(feature = "existing-business")]
                ecommerce_route_targets.push(
                    erpx_ecommerce_server::public::ecommerce_route_http::EcommerceRouteHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        route_backend: Arc::new(crate::ecommerce_route::EcommerceRouteReadBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::ecommerce_route::EcommerceRouteReadService::new(
                                authorizer.clone(),
                                crate::ecommerce::EcommerceConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                                pools[i + 1].clone(),
                            )),
                        )),
                        checkout_backend: Arc::new(
                            erpx_ecommerce_server::public::native_checkout_detail::LocalCheckoutDetailBackend::pg(
                                pools[i + 1].clone(),
                                Arc::new(
                                    erpx_ecommerce_server::public::native_checkout_detail::HeaderCheckoutDetailSession,
                                ),
                            ),
                        ),
                    },
                );
                let identity_backend =
                    Arc::new(crate::identity_access::IdentityAccessBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(crate::identity_access::IdentityAccessService::new(
                            authorizer.clone(),
                            crate::identity_access::IdentityAccessConfiguration::new(
                                holding.registration.holding_id.clone(),
                                company.clone(),
                            ),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    ));
                iam_roles_targets.push(
                    erpx_identity_access_server::public::iam_roles_http::IamRolesReviewsHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: identity_backend.clone(),
                    },
                );
                identity_access_targets.push(
                    erpx_identity_access_server::public::assignment_http::IamAssignmentHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: identity_backend.clone(),
                    },
                );
                let position_gpo_backend =
                    Arc::new(crate::identity_access::IdentityAccessBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(
                            crate::identity_access::IdentityAccessService::new(
                                authorizer.clone(),
                                crate::identity_access::IdentityAccessConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )
                            .with_control_pool(pools[0].clone()),
                        ),
                    )
                    .with_holding_pool(pools[i + 1].clone())
                    .with_system_fixture_fallback(matches!(config.profile, Profile::Test)));
                position_gpo_system_targets.push((
                    company.as_str().to_owned(),
                    position_gpo_backend.clone(),
                ));
                position_gpo_targets.push(
                    erpx_identity_access_server::public::position_gpo_http::PositionGpoHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: position_gpo_backend,
                    },
                );
                people_relationship_targets.push(
                    erpx_identity_access_server::public::people_access_http::PeopleRelationshipsHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: identity_backend.clone(),
                    },
                );
                user_management_targets.push(
                    erpx_identity_access_server::public::user_management::UserManagementHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: identity_backend.clone(),
                    },
                );
                directory_operation_targets.push(
                    erpx_identity_access_server::public::directory_operation::DirectoryOperationHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: identity_backend.clone(),
                    },
                );
                technology_targets.push(
                    erpx_identity_access_server::public::technology_http::TechnologyHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::identity_access::IdentityAccessBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(
                                crate::identity_access::IdentityAccessService::new(
                                    authorizer.clone(),
                                    crate::identity_access::IdentityAccessConfiguration::new(
                                        holding.registration.holding_id.clone(),
                                        company.clone(),
                                    ),
                                    Arc::new(SharedClock(clock.clone())),
                                )
                                .with_control_pool(pools[0].clone()),
                            ),
                        )),
                    },
                );
                // Reviewed People access command family. The staging pools are
                // only used after the Holding unit commits.
                let people_grants_backend = Arc::new(
                    crate::identity_access::IdentityAccessBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(crate::identity_access::IdentityAccessService::new(
                            authorizer.clone(),
                            crate::identity_access::IdentityAccessConfiguration::new(
                                holding.registration.holding_id.clone(),
                                company.clone(),
                            ),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    )
                    .with_delivery_databases(pools[0].clone(), pools[i + 1].clone()),
                );
                people_grants_targets.push(
                    erpx_identity_access_server::public::people_grants_http::PeopleGrantsHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: people_grants_backend,
                    },
                );
                #[cfg(feature = "existing-business")]
                let projects_service = Arc::new(crate::projects::ProjectsService::new(
                    authorizer.clone(),
                    crate::projects::ProjectsConfiguration::new(
                        holding.registration.holding_id.clone(),
                        company.clone(),
                    ),
                    Arc::new(SharedClock(clock.clone())),
                    catalogue.clone(),
                    pools[i + 1].clone(),
                ));
                let projects_backend = Arc::new(crate::projects::ProjectsBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    projects_service.clone(),
                ));
                #[cfg(feature = "existing-business")]
                project_read_targets.push(
                    erpx_projects_server::public::project_read_http::ProjectReadHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::project_read::ProjectReadBackend::new(
                            pools[i + 1].clone(),
                            Arc::new(SharedClock(clock.clone())),
                            holding.registration.holding_id.clone(),
                            catalogue.clone(),
                            crate::projects::project_actuals_purchase_mode()
                                .map_err(|_| "PRIVATE_API_PROJECTS_CONFIGURATION_INVALID")?,
                        )),
                    },
                );
                #[cfg(feature = "existing-business")]
                projects_targets.push(
                    erpx_projects_server::public::project_wbs_http::ProjectWbsHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: projects_backend.clone(),
                    },
                );
                #[cfg(feature = "existing-business")]
                project_graph_targets.push(
                    erpx_projects_server::public::project_graph_http::ProjectGraphHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: projects_backend.clone(),
                    },
                );
                #[cfg(feature = "existing-business")]
                project_handoff_targets.push(
                    erpx_projects_server::public::project_handoffs_http::HandoffViewHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        actor: erpx_projects_server::public::project_handoffs::HandoffViewActor {
                            can_read_costs: false,
                            same_person: Arc::new(|_| false),
                        },
                        backend: projects_backend.clone(),
                    },
                );
                #[cfg(feature = "existing-business")]
                project_structure_targets.push(
                    erpx_projects_server::public::project_structure_http::ProjectStructureHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: projects_backend.clone(),
                    },
                );
                #[cfg(feature = "existing-business")]
                project_actuals_targets.push(
                    erpx_projects_server::public::project_actuals_http::ProjectActualsHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: projects_backend.clone(),
                    },
                );
                #[cfg(feature = "existing-business")]
                project_command_targets.push(
                    erpx_projects_server::public::project_commands_http::ProjectCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: projects_backend.clone(),
                    },
                );
                #[cfg(feature = "existing-business")]
                project_save_targets.push(
                    erpx_projects_server::public::project_save_http::ProjectSaveHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: projects_backend.clone(),
                    },
                );
                #[cfg(feature = "existing-business")]
                project_attachment_targets.push(
                    erpx_projects_server::public::project_attachment_http::ProjectAttachmentHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: projects_backend.clone(),
                    },
                );
                #[cfg(feature = "existing-business")]
                {
                    #[cfg(feature = "files-scan-worker")]
                    let project_root = messaging_files_roots.get(&holding.registration.holding_id);
                    #[cfg(feature = "files-scan-worker")]
                    let project_store = project_files_stores.get(&holding.registration.holding_id).cloned();
                    #[cfg(not(feature = "files-scan-worker"))]
                    let project_store = None;
                    project_attachment_read_targets.push(
                        erpx_projects_server::public::project_attachment_read_http::ProjectAttachmentReadHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: Arc::new(
                                crate::projects::ProjectAttachmentReadBackend::new(
                                    config.policy.clone(),
                                    Arc::new(FinanceJournalReadScopeHeaders),
                                    projects_service.clone(),
                                    project_store,
                                ),
                            ),
                        },
                    );
                    #[cfg(feature = "files-scan-worker")]
                    let project_writer = project_root
                        .and_then(|root| {
                            erpx_files_server::public::field_visit_upload::LocalFieldQuarantineWriter::open(
                                root, 2,
                            )
                            .ok()
                        })
                        .map(Arc::new);
                    #[cfg(not(feature = "files-scan-worker"))]
                    let project_writer: Option<
                        Arc<erpx_files_server::public::field_visit_upload::LocalFieldQuarantineWriter>,
                    > = None;
                    #[cfg(feature = "files-scan-worker")]
                    let project_availability =
                        erpx_files_server::public::project_attachment_intake::ProjectAttachmentIntakeAvailability {
                            uploads_frozen: config.field_files_policy.uploads_frozen,
                            // The store root only exists when the reviewed Field
                            // Files providers (ClamAV/preview) are configured. The
                            // native scan receipt still gates bind and content.
                            scanner_ready: project_root.is_some(),
                            preview_ready: project_root.is_some(),
                        };
                    #[cfg(not(feature = "files-scan-worker"))]
                    let project_availability =
                        erpx_files_server::public::project_attachment_intake::ProjectAttachmentIntakeAvailability {
                            uploads_frozen: true,
                            scanner_ready: false,
                            preview_ready: false,
                        };
                    if let Some(writer) = project_writer {
                        project_attachment_intake_targets.push(
                            erpx_projects_server::public::project_attachment_intake_http::ProjectAttachmentIntakeHttpTarget {
                                host: holding.host.clone(),
                                holding_slug: holding.registration.slug.clone(),
                                origin: format!("https://{}", holding.host),
                                backend: Arc::new(
                                    crate::projects::ProjectAttachmentIntakeBackend::new(
                                        config.policy.clone(),
                                        Arc::new(FinanceJournalReadScopeHeaders),
                                        projects_service.clone(),
                                        Some(writer),
                                        project_availability,
                                    ),
                                ),
                            },
                        );
                    }
                }
                #[cfg(feature = "existing-business")]
                {
                    let access_configuration =
                        crate::organization_access::OrganizationAccessConfiguration::new(
                            holding.registration.holding_id.clone(),
                            company.clone(),
                        );
                    organization_access_targets.push(crate::organization_access::access_target(
                        holding.host.clone(),
                        holding.registration.slug.clone(),
                        format!("https://{}", holding.host),
                        Arc::new(crate::organization_access::OrganizationAccessBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::organization_access::OrganizationAccessService::new(
                                authorizer.clone(),
                                access_configuration.clone(),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    ));
                    position_move_targets.push(crate::organization_access::position_target(
                        holding.host.clone(),
                        holding.registration.slug.clone(),
                        format!("https://{}", holding.host),
                        Arc::new(crate::organization_access::PositionMoveBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::organization_access::PositionMoveService::new(
                                authorizer.clone(),
                                access_configuration,
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    ));
                }
                #[cfg(feature = "existing-business")]
                organization_targets.push(
                    crate::organization_nodes_http::OrganizationNodesTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        service: Arc::new(crate::organization_nodes::OrganizationNodeService::new(
                            authorizer.clone(),
                            crate::organization_nodes::OrganizationNodesConfiguration::new(
                                holding.registration.holding_id.clone(),
                                company.clone(),
                            ),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    },
                );
                #[cfg(feature = "existing-business")]
                let talent_lifecycle_backend = Arc::new(crate::talent_lifecycle::TalentBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    Arc::new(crate::talent_lifecycle::TalentService::new(
                        authorizer.clone(),
                        crate::talent_lifecycle::TalentConfiguration::new(
                            holding.registration.holding_id.clone(),
                            company.clone(),
                        ),
                        Arc::new(SharedClock(clock.clone())),
                    )),
                ));
                #[cfg(feature = "existing-business")]
                #[cfg(feature = "existing-business")]
                talent_lifecycle_targets.push(
                    erpx_talent_server::public::talent_http::TalentLifecycleHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: talent_lifecycle_backend.clone(),
                    },
                );
                if native_talent_holdings.iter().any(|configured| {
                    configured.host == holding.host
                        && configured.holding_slug == holding.registration.slug
                        && configured.holding == holding.registration.holding_id
                }) {
                    let talent_requisition_backend = Arc::new(crate::talent::TalentBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(crate::talent::TalentService::new(
                            authorizer.clone(),
                            crate::talent::TalentConfiguration::new(
                                holding.registration.holding_id.clone(),
                                company.clone(),
                            ),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    ));
                    talent_targets.push(
                        erpx_talent_server::public::requisition_http::TalentRequisitionHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: talent_requisition_backend.clone(),
                        },
                    );
                    talent_dispatcher_targets.push(
                        erpx_talent_server::public::talent_dispatcher_http::TalentDispatcherHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            requisition_backend: talent_requisition_backend,
                            lifecycle_backend: talent_lifecycle_backend.clone(),
                        },
                    );
                }
                if native_marketing_public_holdings.iter().any(|configured| {
                    configured.host == holding.host
                        && configured.holding_slug == holding.registration.slug
                        && configured.holding == holding.registration.holding_id
                        && configured.company == *company
                }) && let holding_id = holding.registration.holding_id.clone() {
                    marketing_public_presentation_targets.push(
                        erpx_marketing_server::public::public_presentation::Target {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            backend: Arc::new(
                                crate::marketing::WitnessedPublicPresentationBackend::new(
                                    pools[i + 1].clone(),
                                    holding_id.clone(),
                                    company.clone(),
                                ),
                            ),
                        },
                    );
                    marketing_public_targets.push(
                        erpx_marketing_server::public::public_submission::Target {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: Arc::new(
                                crate::marketing::WitnessedPublicSubmissionBackend::new(
                                    pools[i + 1].clone(),
                                    holding_id,
                                    company.clone(),
                                ),
                            ),
                        },
                    );
                }
                #[cfg(feature = "existing-business")]
                {
                    let benefits_backend = Arc::new(crate::benefits::BenefitsBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(crate::benefits::BenefitsService::new(
                            authorizer.clone(),
                            crate::benefits::BenefitsConfiguration::new(
                                holding.registration.holding_id.clone(),
                                company.clone(),
                            ),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    ));
                    benefits_targets.push(
                        erpx_benefits_server::public::workspace_http::BenefitsWorkspaceHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: benefits_backend.clone(),
                        },
                    );
                    benefits_command_targets.push(
                        erpx_benefits_server::public::command_http::BenefitsCommandHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: benefits_backend.clone(),
                        },
                    );
                    benefits_evidence_targets.push(
                        erpx_benefits_server::public::executive_evidence::BenefitsExecutiveEvidenceHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: benefits_backend,
                        },
                    );
                }
                #[cfg(feature = "existing-business")]
                learning_targets.push(
                    erpx_learning_server::public::learning_http::LearningHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::learning::LearningBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::learning::LearningService::new(
                                authorizer.clone(),
                                crate::learning::LearningConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                    matches!(config.profile, Profile::Development | Profile::Test),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                executive_generation_targets.push(
                    crate::executive_generation::ExecutiveGenerationTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        holding: holding.registration.holding_id.clone(),
                        company: company.clone(),
                        policy: config.policy.clone(),
                        scopes: Arc::new(FinanceJournalReadScopeHeaders),
                        authorizer: authorizer.clone(),
                        clock: Arc::new(SharedClock(clock.clone())),
                        provider: executive_generation_provider.clone(),
                    },
                );
                executive_report_targets.push(crate::executive_reports::ExecutiveReportsTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    holding: holding.registration.holding_id.clone(),
                    company: company.clone(),
                    policy: config.policy.clone(),
                    scopes: Arc::new(FinanceJournalReadScopeHeaders),
                    authorizer: authorizer.clone(),
                    clock: Arc::new(SharedClock(clock.clone())),
                });
                executive_report_read_targets.push(
                    crate::executive_reports::executive_report_read_target(
                        holding.host.clone(),
                        holding.registration.slug.clone(),
                        holding.registration.holding_id.clone(),
                        company.clone(),
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        authorizer.clone(),
                        pools[i + 1].clone(),
                        clock.clone(),
                    ),
                );
                executive_reads_targets.push(crate::executive_reads::ExecutiveReadsTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    holding: holding.registration.holding_id.clone(),
                    company: company.clone(),
                    policy: config.policy.clone(),
                    scopes: Arc::new(FinanceJournalReadScopeHeaders),
                    authorizer: authorizer.clone(),
                    pool: pools[i + 1].clone(),
                });
                executive_events_targets.push(crate::executive_reports::ExecutiveEventsTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    holding: holding.registration.holding_id.clone(),
                    company: company.clone(),
                    policy: config.policy.clone(),
                    scopes: Arc::new(FinanceJournalReadScopeHeaders),
                    authorizer: authorizer.clone(),
                    pool: pools[i + 1].clone(),
                    clock: clock.clone(),
                });
                executive_ezze_targets.push(crate::executive_reads::ExecutiveReadsTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    holding: holding.registration.holding_id.clone(),
                    company: company.clone(),
                    policy: config.policy.clone(),
                    scopes: Arc::new(FinanceJournalReadScopeHeaders),
                    authorizer: authorizer.clone(),
                    pool: pools[i + 1].clone(),
                });
                let customer_360_backend: Arc<
                    crate::customer_360::Customer360Backend<SharedClock>,
                > = Arc::new(crate::customer_360::Customer360Backend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    Arc::new(crate::customer_360::Customer360Service::new(
                        authorizer.clone(),
                        crate::customer_360::Customer360Configuration::new(
                            holding.registration.holding_id.clone(),
                            company.clone(),
                        ),
                        Arc::new(SharedClock(clock.clone())),
                    )),
                ));
                customer_directory_targets.push(
                    erpx_customer_360_server::public::customer_directory_http::CustomerDirectoryHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: customer_360_backend.clone(),
                    },
                );
                customer_metric_targets.push(
                    erpx_customer_360_server::public::customer_activity_metric_http::CustomerActivityMetricHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: customer_360_backend.clone(),
                    },
                );
                customer_360_targets.push(
                    erpx_customer_360_server::public::customer_timeline_http::CustomerTimelineHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: customer_360_backend.clone(),
                    },
                );
                #[cfg(feature = "existing-business")]
                {
                    let portal_product = config.policy.products.iter().find(|product| {
                        product.holding_id == holding.registration.holding_id
                            && product.audience == "portal"
                    });
                    let portal_configured = native_customer_portal_holdings.iter().any(|configured| {
                        configured.holding_slug == holding.registration.slug
                            && configured
                                .holding
                                .as_ref()
                                .map_or(true, |id| *id == holding.registration.holding_id)
                            && (configured.host == holding.host
                                || portal_product.is_some_and(|portal| portal.host == configured.host))
                    });
                    if portal_configured {
                        let customer_portal_backend = Arc::new(crate::customer_portal::CustomerPortalBackend::new(
                            pools[0].clone(),
                            pools[i + 1].clone(),
                            config.policy.clone(),
                            Arc::new(SharedClock(clock.clone())),
                            holding.registration.holding_id.clone(),
                            holding.registration.slug.clone(),
                        ));
                        customer_portal_targets.push(
                            erpx_customer_360_server::public::customer_portal_http::CustomerPortalHttpTarget {
                                host: holding.host.clone(),
                                holding_slug: holding.registration.slug.clone(),
                                origin: format!("https://{}", holding.host),
                                backend: customer_portal_backend.clone(),
                            },
                        );
                        let mut control_conn = pools[0]
                            .raw()
                            .acquire()
                            .await
                            .map_err(|_| "PRIVATE_API_CUSTOMER_PORTAL_CONFIGURATION_INVALID")?;
                        let holding_target =
                            erpx_customer_360_server::public::customer_portal_quick_access_http::portal_quick_access_target(
                                &mut control_conn,
                                holding.host.clone(),
                                format!("https://{}", holding.host),
                                holding.registration.slug.clone(),
                                holding.registration.holding_id.as_str(),
                            )
                            .await
                            .map_err(|_| "PRIVATE_API_CUSTOMER_PORTAL_CONFIGURATION_INVALID")?;
                        let context_key = holding_target.context_key.clone();
                        customer_portal_quick_access_targets.push(holding_target);
                        customer_portal_quick_access_backends.push((
                            (holding.host.clone(), holding.registration.slug.clone()),
                            context_key.clone(),
                            customer_portal_backend.clone(),
                        ));
                        if let Some(portal) = portal_product {
                            customer_portal_quick_access_targets.push(
                                erpx_customer_360_server::public::customer_portal_quick_access_http::portal_quick_access_target(
                                    &mut control_conn,
                                    portal.host.clone(),
                                    portal.origin.clone(),
                                    holding.registration.slug.clone(),
                                    holding.registration.holding_id.as_str(),
                                )
                                .await
                                .map_err(|_| "PRIVATE_API_CUSTOMER_PORTAL_CONFIGURATION_INVALID")?,
                            );
                            customer_portal_quick_access_backends.push((
                                (portal.host.clone(), holding.registration.slug.clone()),
                                context_key.clone(),
                                customer_portal_backend.clone(),
                            ));
                            customer_portal_targets.push(
                                erpx_customer_360_server::public::customer_portal_http::CustomerPortalHttpTarget {
                                    host: portal.host.clone(),
                                    holding_slug: holding.registration.slug.clone(),
                                    origin: portal.origin.clone(),
                                    backend: customer_portal_backend,
                                },
                            );
                        }
                    }
                }
                customer_timeline_activity_targets.push(
                    erpx_customer_360_server::public::customer_timeline_activity_http::CustomerTimelineActivityHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: customer_360_backend.clone(),
                    },
                );
                customer_activity_targets.push(
                    erpx_customer_360_server::public::customer_activity_http::CustomerActivityHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: customer_360_backend,
                    },
                );
                quality_targets.push(
                    erpx_quality_server::public::quality_http::QualityHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::quality::QualityBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::quality::QualityService::new(
                                authorizer.clone(),
                                crate::quality::QualityConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                quality_work_context_targets.push(
                    crate::quality_work_context_read::QualityWorkContextTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        service: Arc::new(
                            crate::quality_work_context_read::QualityWorkContextService::new(
                                authorizer.clone(),
                                crate::quality_work_context_read::QualityWorkContextConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            ),
                        ),
                    },
                );
                customer_notes_targets.push(
                    erpx_customer_360_server::public::customer_notes_http::CustomerNotesHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::customer_360_notes::CustomerNotesBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::customer_360_notes::CustomerNotesService::new(
                                authorizer.clone(),
                                crate::customer_360::Customer360Configuration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                let planning_backend = Arc::new(crate::manufacturing::ManufacturingBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    Arc::new(crate::manufacturing::ManufacturingService::new(
                        authorizer.clone(),
                        crate::manufacturing::ManufacturingConfiguration::new(
                            holding.registration.holding_id.clone(),
                            company.clone(),
                        ),
                        Arc::new(SharedClock(clock.clone())),
                    )),
                ));
                planning_targets.push(
                    erpx_planning_server::public::planning_http::PlanningHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: planning_backend.clone(),
                    },
                );
                planning_command_targets.push(
                    erpx_planning_server::public::planning_command_http::PlanningCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: planning_backend.clone(),
                    },
                );
                customer_identity_targets.push(
                    erpx_customer_authority_server::public::identity_http::CustomerIdentityHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::customer_authority::CustomerAuthorityBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                Arc::new(crate::customer_authority::CustomerAuthorityService::new(
                                    authorizer.clone(),
                                    crate::customer_authority::CustomerAuthorityConfiguration::new(
                                        holding.registration.holding_id.clone(),
                                        company.clone(),
                                    ),
                                    Arc::new(SharedClock(clock.clone())),
                                )),
                            ),
                        ),
                    },
                );
                customer_duplicate_targets.push(
                    erpx_customer_authority_server::public::duplicates_http::CustomerDuplicateHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::customer_authority::CustomerAuthorityBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                Arc::new(crate::customer_authority::CustomerAuthorityService::new(
                                    authorizer.clone(),
                                    crate::customer_authority::CustomerAuthorityConfiguration::new(
                                        holding.registration.holding_id.clone(),
                                        company.clone(),
                                    ),
                                    Arc::new(SharedClock(clock.clone())),
                                )),
                            ),
                        ),
                    },
                );
                customer_authority_targets.push(
                    erpx_customer_authority_server::public::access_http::CustomerAccessHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::customer_authority::CustomerAuthorityBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                Arc::new(crate::customer_authority::CustomerAuthorityService::new(
                                    authorizer.clone(),
                                    crate::customer_authority::CustomerAuthorityConfiguration::new(
                                        holding.registration.holding_id.clone(),
                                        company.clone(),
                                    ),
                                    Arc::new(SharedClock(clock.clone())),
                                )),
                            ),
                        ),
                    },
                );
                customer_sources_targets.push(
                    erpx_customer_authority_server::public::access_sources::AccessSourcesTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        company_id: company.as_str().to_owned(),
                        backend: Arc::new(
                            crate::customer_authority::CustomerAuthorityBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                Arc::new(crate::customer_authority::CustomerAuthorityService::new(
                                    authorizer.clone(),
                                    crate::customer_authority::CustomerAuthorityConfiguration::new(
                                        holding.registration.holding_id.clone(),
                                        company.clone(),
                                    ),
                                    Arc::new(SharedClock(clock.clone())),
                                )),
                            ),
                        ),
                    },
                );
            }
        }
        #[cfg(feature = "existing-business")]
        for (i, holding) in config.holdings.iter().enumerate() {
            let Some(companies) = config
                .maintenance_companies
                .get(&holding.registration.holding_id)
            else {
                continue;
            };
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_MAINTENANCE_CONFIGURATION_INVALID")?,
            );
            for company in companies {
                maintenance_targets.push(
                    erpx_maintenance_server::public::http::MaintenanceHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::maintenance::MaintenanceBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::maintenance::MaintenanceService::new(
                                authorizer.clone(),
                                crate::maintenance::MaintenanceConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
            }
        }
        #[cfg(feature = "existing-business")]
        for (i, holding) in config.holdings.iter().enumerate() {
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_PLANNING_EVIDENCE_CONFIGURATION_INVALID")?,
            );
            planning_evidence_targets.push(
                erpx_planning_server::public::evidence::EvidenceHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: Arc::new(crate::planning_evidence::PlanningEvidenceBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(crate::planning_evidence::PlanningEvidenceService::new(
                            authorizer,
                            crate::planning_evidence::PlanningEvidenceConfiguration {
                                holding: holding.registration.holding_id.clone(),
                            },
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    )),
                },
            );
        }
        for (i, holding) in config.holdings.iter().enumerate() {
            let Some(companies) = config
                .finance_journal_reads
                .get(&holding.registration.holding_id)
            else {
                continue;
            };
            // Native journal post and Field handoffs have Company targets.
            // Other journal editing/reversal routers retain their own cutover.
            if companies.len() > 1
                && [
                    &config.finance_journal_reversals,
                    &config.finance_journal_creates,
                    &config.finance_journal_edits,
                ]
                .iter()
                .any(|scopes| scopes.contains(&holding.registration.holding_id))
            {
                return Err("PRIVATE_API_FINANCE_CONFIGURATION_INVALID");
            }
            for company in companies {
                let authorizer = Arc::new(
                    HoldingWorkAuthorizer::new(
                        pools[0].clone(),
                        pools[i + 1].clone(),
                        holding.registration.holding_id.clone(),
                        (*config.policy).clone(),
                        clock.clone(),
                        config.holdings_registry.clone(),
                    )
                    .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
                );
                let configuration = FinanceJournalReadConfiguration::new(
                    finance_composition_environment(config),
                    holding.registration.holding_id.clone(),
                    company.clone(),
                    catalogue.clone(),
                )
                .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?
                .with_purchase_mode(finance_package_mode);
                generic_payment_targets.push(
                    crate::finance_generic_payment_http::GenericPaymentTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        authorizer: authorizer.clone(),
                        configuration: FinanceJournalCreateConfiguration::new(
                            finance_composition_environment(config),
                            holding.registration.holding_id.clone(),
                            company.clone(),
                            catalogue.clone(),
                        )
                        .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
                        clock: Arc::new(SharedClock(clock.clone())),
                    },
                );
                bank_targets.push(crate::finance_bank_http::FinanceBankTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    authorizer: authorizer.clone(),
                    configuration: FinanceJournalCreateConfiguration::new(
                        finance_composition_environment(config),
                        holding.registration.holding_id.clone(),
                        company.clone(),
                        catalogue.clone(),
                    )
                    .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
                    clock: Arc::new(SharedClock(clock.clone())),
                });
                bank_workspace_targets
                    .push(crate::finance_bank_workspace::FinanceBankWorkspaceTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    service: Arc::new(
                        crate::finance_bank_workspace::FinanceBankWorkspaceService::new(
                            authorizer.clone(),
                            crate::finance_bank_workspace::FinanceBankWorkspaceConfiguration::new(
                                holding.registration.holding_id.clone(),
                                company.clone(),
                                catalogue.clone(),
                            )
                            .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
                            Arc::new(SharedClock(clock.clone())),
                        ),
                    ),
                });
                finance_root_targets.push(crate::finance_root_r3::FinanceRootTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    service: Arc::new(crate::finance_root_r3::FinanceRootService::new(
                        authorizer.clone(),
                        crate::finance_root_r3::FinanceRootConfiguration::new(
                            holding.registration.holding_id.clone(),
                            company.clone(),
                            catalogue.clone(),
                            finance_package_mode,
                        )
                        .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
                        Arc::new(SharedClock(clock.clone())),
                    )),
                });
                #[cfg(feature = "existing-business")]
                brand_targets.push(crate::brand_identity_http::BrandIdentityTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    service: Arc::new(crate::brand_identity::BrandIdentityService::new(
                        authorizer.clone(),
                        crate::brand_identity::BrandIdentityConfiguration::new(
                            holding.registration.holding_id.clone(),
                            company.clone(),
                        ),
                        Arc::new(SharedClock(clock.clone())),
                    )),
                });
                let billing_service = Arc::new(crate::billing::BillingService::new(
                    authorizer.clone(),
                    crate::billing::BillingConfiguration::new(
                        holding.registration.holding_id.clone(),
                        company.clone(),
                    ),
                    Arc::new(SharedClock(clock.clone())),
                    pools[0].clone(),
                ));
                let billing_backend = Arc::new(crate::billing::BillingBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    billing_service.clone(),
                ));
                billing_invoice_targets.push(
                    erpx_billing_server::public::invoice_http::BillingInvoiceHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: billing_backend.clone(),
                    },
                );
                billing_targets.push(
                    erpx_billing_server::public::billing_http::BillingHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: billing_backend.clone(),
                    },
                );
                billing_holding_target_targets.push(
                    erpx_billing_server::public::holding_target_http::BillingHoldingTargetHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::billing::BillingTargetBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            billing_service.clone(),
                        )),
                    },
                );
                billing_admin_targets.push(
                    erpx_billing_server::public::admin_command_http::BillingAdminCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::billing::BillingAdminBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            billing_service.clone(),
                        )),
                    },
                );
                billing_enrollment_targets.push(
                    erpx_billing_server::public::enrollment_command_http::BillingEnrollmentCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::billing::BillingEnrollmentBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            billing_service.clone(),
                        )),
                    },
                );
                billing_enroll_targets.push(
                    erpx_billing_server::public::enroll_http::BillingEnrollHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::billing::BillingEnrollBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            billing_service.clone(),
                        )),
                    },
                );
                billing_approve_target_targets.push(
                    erpx_billing_server::public::target_approve_http::BillingApproveTargetHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::billing::BillingApproveTargetBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            billing_service.clone(),
                        )),
                    },
                );
                billing_forecast_targets.push(
                    erpx_billing_server::public::forecast_http::BillingForecastHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::billing::BillingForecastBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            billing_service,
                        )),
                    },
                );
                billing_rollout_targets.push(
                    erpx_billing_server::public::target_rollout_http::BillingTargetRolloutHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: billing_backend.clone(),
                    },
                );
                billing_provider_targets.push(
                    erpx_billing_server::public::target_provider_http::BillingTargetProviderHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: billing_backend.clone(),
                    },
                );
                billing_retry_targets.push(
                    erpx_billing_server::public::retry_job_http::BillingRetryJobHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: billing_backend.clone(),
                    },
                );
                billing_access_event_targets.push(
                    erpx_billing_server::public::access_event_http::BillingAccessEventHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: billing_backend.clone(),
                    },
                );
                account_time_preference_targets.push(
                    erpx_identity_access_server::public::account_time_preference_http::AccountTimePreferenceHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::account_time_preference_http::AccountTimePreferenceBackend::new(
                                pools[0].clone(),
                                "control",
                                Arc::new(SharedClock(clock.clone())),
                            ),
                        ),
                    },
                );
                if native_account_profile_configuration.iter().any(|configured| {
                    configured.host == holding.host
                        && configured.holding_slug == holding.registration.slug
                }) {
                    account_profile_command_targets.push(AccountProfileCommandTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        command: Arc::new(AccountProfileCommandBackend::new(
                            pools[0].clone(),
                            clock.clone(),
                        )),
                    });
                }
                session_preference_targets.push(SessionPreferenceTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    command: Arc::new(PrivateSessionPreferencesBackend::new(
                        pools[0].clone(),
                        clock.clone(),
                    )),
                });
                provider_context_targets.push(ProviderContextTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    port: Arc::new(crate::provider_context_http::ProviderContextBackend::new(
                        pools[0].clone(),
                        clock.clone(),
                    )),
                });
                let pms_import_backend = Arc::new(crate::pms_import_http::PmsImportBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    Arc::new(crate::pms_import_http::PmsImportService::new(
                        authorizer.clone(),
                        crate::pms_import_http::PmsImportConfiguration::new(
                            holding.registration.holding_id.clone(),
                            company.clone(),
                        ),
                        Arc::new(SharedClock(clock.clone())),
                    )),
                ));
                pms_import_targets.push(erpx_pms_server::public::pms_import::PmsImportHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: pms_import_backend,
                });
                let day_close_backend = Arc::new(crate::pos_day_close_http::DayCloseBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    Arc::new(crate::pos_day_close_http::DayCloseService::new(
                        authorizer.clone(),
                        crate::pos_day_close_http::DayCloseConfiguration::new(
                            holding.registration.holding_id.clone(),
                            company.clone(),
                        ),
                        Arc::new(SharedClock(clock.clone())),
                    )),
                ));
                pos_day_close_targets.push(
                    erpx_pos_server::public::day_close_http::DayCloseHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: day_close_backend,
                    },
                );
                member_profile_targets.push(
                    erpx_organization_server::public::member_profile::MemberProfileCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::member_profile_http::MemberProfileBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::member_profile_http::MemberProfileService::new(
                                authorizer.clone(),
                                crate::member_profile_http::MemberProfileConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                member_profile_view_targets.push(
                    erpx_organization_server::public::member_profile_view::MemberProfileViewHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        backend: Arc::new(crate::member_profile_view_http::MemberProfileViewBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::member_profile_view_http::MemberProfileViewService::new(
                                authorizer.clone(),
                                crate::member_profile_view_http::MemberProfileViewConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                                pools[0].clone(),
                            )),
                        )),
                    },
                );
                billing_evidence_targets.push(
                    erpx_billing_server::public::target_evidence_http::BillingTargetEvidenceHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: billing_backend.clone(),
                    },
                );
                billing_rate_targets.push(
                    erpx_billing_server::public::target_rate_http::BillingRateTargetHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: billing_backend,
                    },
                );
                commercial_targets.push(
                    erpx_commercial_server::public::purchases::CompanyPackageReadHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::commercial::CommercialBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::commercial::CommercialService::new(
                                authorizer.clone(),
                                crate::commercial::CommercialConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                manage_erpx_targets.push(
                    erpx_manage_erpx_server::public::onboarding_http::ManageErpxHttpTarget {
                        host: holding.host.clone(),
                        backend: Arc::new(crate::manage_erpx::ManageErpxBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::manage_erpx::ManageErpxService::new(
                                authorizer.clone(),
                                crate::manage_erpx::ManageErpxConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                manage_erpx_command_targets.push(
                    erpx_manage_erpx_server::public::onboarding_command_http::ManageErpxOnboardingCommandTarget {
                        host: holding.host.clone(),
                        backend: onboarding_backend.clone(),
                    },
                );

                if holding.registration.holding_id.as_str() == "h003" {
                    agent_evidence_targets.push(
                        erpx_platform_administration_server::public::agent_evidence_http::AgentEvidenceHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: format!("https://{}", holding.host),
                            backend: Arc::new(crate::platform_administration::AgentEvidenceBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                Arc::new(crate::platform_administration::AgentEvidenceService::new(
                                    authorizer.clone(),
                                    crate::platform_administration::AgentEvidenceConfiguration::new(
                                        holding.registration.holding_id.clone(),
                                        company.clone(),
                                    ),
                                    Arc::new(SharedClock(clock.clone())),
                                )),
                            )),
                        },
                    );
                }
                #[cfg(feature = "existing-business")]
                let sales_backend = Arc::new(crate::sales::SalesBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    Arc::new(crate::sales::SalesService::new(
                        authorizer.clone(),
                        crate::sales::SalesConfiguration::new(
                            holding.registration.holding_id.clone(),
                            company.clone(),
                        ),
                        Arc::new(SharedClock(clock.clone())),
                    )),
                ));
                #[cfg(feature = "existing-business")]
                #[cfg(feature = "existing-business")]
                sales_cancellation_targets.push(crate::sales_cancellation::target(
                    holding.host.clone(),
                    holding.registration.slug.clone(),
                    format!("https://{}", holding.host),
                    Arc::new(crate::sales_cancellation::SalesCancellationBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(crate::sales_cancellation::SalesCancellationService::new(
                            authorizer.clone(),
                            crate::sales_cancellation::SalesCancellationConfiguration::new(
                                holding.registration.holding_id.clone(),
                                company.clone(),
                            ),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    )),
                ));
                #[cfg(feature = "existing-business")]
                portal_support_targets.push(crate::portal_support_commands::target(
                    holding.host.clone(),
                    holding.registration.slug.clone(),
                    format!("https://{}", holding.host),
                    Arc::new(crate::portal_support_commands::PortalSupportBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(
                            crate::portal_support_commands::PortalSupportService::from_runtime(
                                authorizer.clone(),
                                crate::portal_support_commands::PortalSupportConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            ),
                        ),
                    )),
                ));
                #[cfg(feature = "existing-business")]
                if let Some(portal) = config.policy.products.iter().find(|product| {
                    product.holding_id == holding.registration.holding_id
                        && product.audience == "portal"
                }) {
                    if !portal_support_customer_targets.iter().any(|target: &erpx_customer_authority_server::public::portal_support_commands::CustomerTarget| target.host == portal.host) {
                    let ack_service = Arc::new(crate::portal_support_commands::PortalSupportAcknowledgementService::from_runtime(
                        pools[0].clone(),
                        pools[i + 1].clone(),
                        crate::portal_support_commands::PortalSupportAcknowledgementConfiguration::new(
                            holding.registration.holding_id.clone(),
                            holding.registration.slug.clone(),
                            portal.audience.clone(),
                        ),
                        config.policy.environment.clone(),
                        Arc::new(SharedClock(clock.clone())),
                    ));
                    let ack_backend = Arc::new(crate::portal_support_commands::PortalSupportAcknowledgementBackend::new(
                        ack_service,
                    ));
                    portal_support_customer_targets.push(crate::portal_support_commands::customer_target(
                        portal.host.clone(),
                        holding.registration.slug.clone(),
                        portal.origin.clone(),
                        ack_backend.clone(),
                    ));
                    portal_thread_targets.push(
                        erpx_customer_authority_server::public::portal_support_threads::CustomerThreadTarget {
                            host: portal.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: portal.origin.clone(),
                            backend: ack_backend,
                        },
                    );
                    }
                }
                #[cfg(feature = "existing-business")]
                sales_notification_command_targets.push(
                    crate::sales_notification_commands::target(
                        holding.host.clone(),
                        holding.registration.slug.clone(),
                        format!("https://{}", holding.host),
                        Arc::new(
                            crate::sales_notification_commands::SalesNotificationCommandBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                Arc::new(
                                    crate::sales_notification_commands::SalesNotificationCommandService::from_runtime(
                                        authorizer.clone(),
                                        crate::sales_notification_commands::SalesNotificationCommandConfiguration::new(
                                            holding.registration.holding_id.clone(),
                                            company.clone(),
                                        ),
                                        Arc::new(SharedClock(clock.clone())),
                                    ),
                                ),
                            ),
                        ),
                    ),
                );
                #[cfg(feature = "existing-business")]
                sales_followup_targets.push(crate::sales_followups::target(
                    holding.host.clone(),
                    holding.registration.slug.clone(),
                    format!("https://{}", holding.host),
                    Arc::new(crate::sales_followups::SalesFollowupBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(crate::sales_followups::SalesFollowupService::from_runtime(
                            authorizer.clone(),
                            crate::sales_followups::SalesFollowupConfiguration::new(
                                holding.registration.holding_id.clone(),
                                company.clone(),
                            ),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    )),
                ));
                #[cfg(feature = "existing-business")]
                sales_notification_reconciliation_targets.push(
                    crate::sales_notification_reconciliation::target(
                        holding.host.clone(),
                        holding.registration.slug.clone(),
                        format!("https://{}", holding.host),
                        Arc::new(
                            crate::sales_notification_reconciliation::SalesNotificationReconciliationBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                Arc::new(
                                    crate::sales_notification_reconciliation::SalesNotificationReconciliationService::from_runtime(
                                        authorizer.clone(),
                                        crate::sales_notification_reconciliation::SalesNotificationReconciliationConfiguration::new(
                                            holding.registration.holding_id.clone(),
                                            company.clone(),
                                        ),
                                        Arc::new(SharedClock(clock.clone())),
                                    ),
                                ),
                            ),
                        ),
                    ),
                );
                sales_documents_targets.push(
                    erpx_sales_server::public::sales_documents_http::SalesDocumentsHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: sales_backend.clone(),
                    },
                );
                #[cfg(feature = "existing-business")]
                sales_price_lists_targets.push(
                    erpx_sales_server::public::sales_price_lists_http::PriceListHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: sales_backend.clone(),
                    },
                );
                let records_configuration = crate::records::RecordsConfiguration::new(
                    holding.registration.holding_id.clone(),
                    company.clone(),
                );
                let records_command = Arc::new(crate::records_command::RecordsCommandService::new(
                    authorizer.clone(),
                    records_configuration.clone(),
                    Arc::new(SharedClock(clock.clone())),
                )
                .with_holding_pool(pools[i + 1].clone()));
                let request_ai = Arc::new(
                    crate::records_request_ai::RequestAiService::new(
                        authorizer.clone(),
                        crate::records_request_ai::RequestAiConfiguration::new(
                            holding.registration.holding_id.clone(),
                            company.clone(),
                            holding.registration.slug.clone(),
                        ),
                        Arc::new(SharedClock(clock.clone())),
                    )
                    .with_holding_pool(pools[i + 1].clone()),
                );
                let records_backend = Arc::new(crate::records::RecordsBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    pools[0].clone(),
                    Arc::new(
                        crate::records::RecordsService::new(
                            authorizer.clone(),
                            records_configuration,
                            Arc::new(SharedClock(clock.clone())),
                        )
                        .with_holding_pool(pools[i + 1].clone()),
                    ),
                    records_command,
                    request_ai,
                ));
                records_context_targets.push(
                    erpx_records_server::public::record_context_http::RecordsContextHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: records_backend.clone(),
                    },
                );
                records_registry_targets.push(
                    erpx_records_server::public::record_registry_http::RecordsRegistryHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: records_backend.clone(),
                    },
                );
                records_point_gate_holdings.push((
                    holding.registration.slug.clone(),
                    holding.registration.holding_id.as_str().to_owned(),
                    pools[i + 1].clone(),
                    clock.clone(),
                ));
                records_requests_targets.push(
                    crate::records_requests_http::RecordsRequestsTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: records_backend.clone(),
                    },
                );
                records_details_targets.push(
                    erpx_records_server::public::record_details_http::RecordsDetailsHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: records_backend.clone(),
                    },
                );
                records_details_query_targets.push(
                    erpx_records_server::public::record_details_http::RecordsDetailsHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: records_backend.clone(),
                    },
                );
                let files_service = crate::files::FilesService::new(
                    authorizer.clone(),
                    crate::files::FilesConfiguration::new(
                        holding.registration.holding_id.clone(),
                        holding.registration.slug.clone(),
                        company.clone(),
                    ),
                    Arc::new(SharedClock(clock.clone())),
                );
                #[cfg(feature = "existing-business")]
                let files_service = files_service.with_portal(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    config.policy.environment.clone(),
                    config
                        .policy
                        .products
                        .iter()
                        .map(|product| (product.host.clone(), product.audience.clone()))
                        .collect(),
                );
                #[cfg(feature = "existing-business")]
                let files_service = {
                    #[cfg(feature = "files-scan-worker")]
                    let local =
                        project_files_stores.get(&holding.registration.holding_id).cloned();
                    #[cfg(not(feature = "files-scan-worker"))]
                    let local = None;
                    let store = crate::files_object_store::HoldingOriginalStore::from_runtime(
                        &holding.registration.holding_id,
                        &attachment_storage_environment,
                        local,
                        config.profile != Profile::Test,
                    )
                    .ok()
                    .flatten();
                    let files_service =
                        files_service.with_generic_content_store(store.clone());
                    files_service.with_customer_ticket_preview(
                        crate::files::CustomerTicketPreviewConfiguration {
                            store,
                            scheduled_release: std::env::var("NODE_ENV")
                                .map(|value| value == "production")
                                .unwrap_or(config.environment != "development"),
                        },
                    )
                };
                let files_backend = Arc::new(crate::files::FilesBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    Arc::new(files_service),
                ));
                files_targets.push(
                    erpx_files_server::public::attachment_http::AttachmentReadHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: files_backend.clone(),
                    },
                );
                #[cfg(feature = "existing-business")]
                portal_attachment_targets.push(
                    erpx_files_server::public::portal_attachment_http::PortalAttachmentHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: files_backend.clone(),
                    },
                );
                #[cfg(feature = "existing-business")]
                if let Some(portal) = config.policy.products.iter().find(|product| {
                    product.holding_id == holding.registration.holding_id
                        && product.audience == "portal"
                }) {
                    portal_attachment_targets.push(
                        erpx_files_server::public::portal_attachment_http::PortalAttachmentHttpTarget {
                            host: portal.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            origin: portal.origin.clone(),
                            backend: files_backend,
                        },
                    );
                }
                let people_payroll_backend =
                    Arc::new(crate::people_payroll::PeoplePayrollBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(crate::people_payroll::PeoplePayrollService::new(
                            authorizer.clone(),
                            crate::people_payroll::PeoplePayrollConfiguration::new(
                                holding.registration.holding_id.clone(),
                                company.clone(),
                            ),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    ));
                people_payroll_targets.push(
                    erpx_people_payroll_server::public::payroll_summary_http::PayrollReadHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: people_payroll_backend.clone(),
                    },
                );
                people_payroll_command_targets.push(
                    erpx_people_payroll_server::public::payroll_run_http::PayrollCommandHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: people_payroll_backend.clone(),
                    },
                );
                people_payroll_native_companies
                    .insert(company.as_str().to_owned(), pools[i + 1].clone());
                #[cfg(feature = "existing-business")]
                workforce_targets.push(
                    erpx_people_payroll_server::public::workforce_http::WorkforceHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::people_workforce::WorkforceBackend::new(
                            Arc::new(crate::people_workforce::WorkforceService::new(
                                authorizer.clone(),
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                crate::people_workforce::WorkforceConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(pools[0].clone()),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                if !operations_targets.iter().any(|target: &erpx_operations_server::public::operations_http::OperationsHttpTarget| {
                    target.host == holding.host
                        && target.holding_slug == holding.registration.slug
                }) {
                operations_targets.push(
                    erpx_operations_server::public::operations_http::OperationsHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::operations::OperationsBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::operations::OperationsService::new(
                                authorizer.clone(),
                                crate::operations::OperationsConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                }
                #[cfg(feature = "existing-business")]
                handbook_targets.push(
                    erpx_collaboration_server::public::handbook_http::HandbookHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::handbook::HandbookBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::handbook::HandbookService::new(
                                authorizer.clone(),
                                crate::handbook::HandbookConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                #[cfg(feature = "existing-business")]
                approval_targets.push(
                erpx_workflow_server::public::approval_oversight_http::ApprovalOversightHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: Arc::new(crate::approval_oversight::ApprovalOversightBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(crate::approval_oversight::ApprovalOversightService::new(
                            authorizer.clone(),
                            crate::approval_oversight::ApprovalOversightConfiguration::new(
                                holding.registration.holding_id.clone(),
                                company.clone(),
                            ),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    )),
                },
            );
                #[cfg(feature = "existing-business")]
                organization_setup_targets.push(
                erpx_organization_server::public::organization_setup_http::OrganizationSetupHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: Arc::new(crate::organization_setup::OrganizationSetupBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(crate::organization_setup::OrganizationSetupService::new(
                            authorizer.clone(),
                            crate::organization_setup::OrganizationSetupConfiguration::new(
                                holding.registration.holding_id.clone(),
                                company.clone(),
                            ),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    )),
                },
            );
                organization_position_targets.push(
                    erpx_organization_server::public::position::OrganizationPositionHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(crate::organization_position::OrganizationPositionBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(crate::organization_position::OrganizationPositionService::new(
                                authorizer.clone(),
                                crate::organization_position::OrganizationPositionConfiguration::new(
                                    holding.registration.holding_id.clone(),
                                    company.clone(),
                                ),
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        )),
                    },
                );
                let configuration = if config
                    .field_service_issues
                    .contains(&holding.registration.holding_id)
                {
                    configuration.with_field_service_parts()
                } else {
                    configuration
                };
                let configuration = if config
                    .finance_field_service_invoice_reads
                    .contains(&holding.registration.holding_id)
                {
                    finance_service_invoice_targets
                        .insert((holding.host.clone(), holding.registration.slug.clone()));
                    configuration.with_field_service_invoices()
                } else {
                    configuration
                };
                finance_targets.insert((holding.host.clone(), holding.registration.slug.clone()));
                #[cfg(feature = "finance-field-write")]
                {
                    let post = config
                        .finance_journal_posts
                        .contains(&holding.registration.holding_id);
                    let reverse = config
                        .finance_journal_reversals
                        .contains(&holding.registration.holding_id);
                    if post || reverse {
                        let action_config = FinanceJournalConfiguration::new_private_actions(
                            finance_composition_environment(config),
                            holding.registration.holding_id.clone(),
                            company.clone(),
                            catalogue.clone(),
                            post,
                            reverse,
                        )
                        .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
                        let action_config = if config
                            .finance_field_service_journal_posts
                            .contains(&holding.registration.holding_id)
                        {
                            action_config
                                .with_field_service_post()
                                .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?
                        } else {
                            action_config
                        };
                        let target = (holding.host.clone(), holding.registration.slug.clone());
                        if post {
                            finance_post_targets.insert(target.clone());
                        }
                        if reverse {
                            finance_reversal_targets.insert(target);
                        }
                        // Batch-post reuses the exact journal-post Company/Holding
                        // allow-chain and its enforced finance review policy.
                        if post {
                            batch_targets.push(FinanceJournalBatchTarget {
                                host: holding.host.clone(),
                                holding_slug: holding.registration.slug.clone(),
                                service: Arc::new(FinanceJournalBatchService::new(
                                    authorizer.clone(),
                                    action_config.clone(),
                                    catalogue.clone(),
                                    company.clone(),
                                    Arc::new(SharedClock(clock.clone())),
                                )),
                            });
                        }
                        post_targets.push(BusinessHttpTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            #[cfg(feature = "business-http")]
                            legal: None,
                            finance: Some(Arc::new(FinanceJournalReviewAdministration::new(
                                authorizer.clone(),
                                action_config,
                                Arc::new(SharedClock(clock.clone())),
                            ))),
                        });
                    }
                    if config
                        .finance_journal_creates
                        .contains(&holding.registration.holding_id)
                    {
                        let create_config = FinanceJournalCreateConfiguration::new(
                            finance_composition_environment(config),
                            holding.registration.holding_id.clone(),
                            company.clone(),
                            catalogue.clone(),
                        )
                        .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
                        finance_create_targets
                            .insert((holding.host.clone(), holding.registration.slug.clone()));
                        create_targets.push(FinanceJournalCreateTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            service: Arc::new(FinanceJournalCreateService::new(
                                authorizer.clone(),
                                create_config,
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        });
                    }
                    if config
                        .finance_journal_edits
                        .contains(&holding.registration.holding_id)
                    {
                        let edit_config = FinanceJournalCreateConfiguration::new(
                            finance_composition_environment(config),
                            holding.registration.holding_id.clone(),
                            company.clone(),
                            catalogue.clone(),
                        )
                        .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
                        finance_edit_targets
                            .insert((holding.host.clone(), holding.registration.slug.clone()));
                        edit_targets.push(FinanceJournalEditTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            service: Arc::new(FinanceJournalEditService::new(
                                authorizer.clone(),
                                edit_config,
                                Arc::new(SharedClock(clock.clone())),
                            )),
                        });
                    }
                }
                #[cfg(feature = "finance-field-write")]
                if config
                    .finance_field_service_invoice_posts
                    .contains(&holding.registration.holding_id)
                {
                    let configuration = InvoicePostConfiguration::new(
                        finance_composition_environment(config),
                        holding.registration.holding_id.clone(),
                        company.clone(),
                        catalogue.clone(),
                    )
                    .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
                    finance_service_invoice_post_targets
                        .insert((holding.host.clone(), holding.registration.slug.clone()));
                    invoice_post_targets.push(FinanceServiceInvoicePostTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        authorizer: authorizer.clone(),
                        configuration,
                        clock: Arc::new(SharedClock(clock.clone())),
                    });
                }
                #[cfg(feature = "finance-field-write")]
                if config
                    .finance_field_service_receipt_writes
                    .contains(&holding.registration.holding_id)
                {
                    let configuration = InvoicePostConfiguration::new(
                        finance_composition_environment(config),
                        holding.registration.holding_id.clone(),
                        company.clone(),
                        catalogue.clone(),
                    )
                    .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
                    finance_service_receipt_targets
                        .insert((holding.host.clone(), holding.registration.slug.clone()));
                    let file_features=erpx_files_server::public::payment_proof_binding::PaymentProofBindingFeatures {enabled:false,read_only:false,uploads_frozen:true};
                    #[cfg(feature = "files-scan-worker")]
                    let file_features = if config
                        .field_files_companies
                        .get(&holding.registration.holding_id)
                        .is_some_and(|companies| companies.contains(company))
                    {
                        use crate::field_attachment_intake_http::FieldIntakeMode;
                        erpx_files_server::public::payment_proof_binding::PaymentProofBindingFeatures {enabled:config.field_files_policy.mode==FieldIntakeMode::Enabled,read_only:config.field_files_policy.mode==FieldIntakeMode::ReadOnly,uploads_frozen:config.field_files_policy.uploads_frozen}
                    } else {
                        file_features
                    };
                    receipt_targets.push(FinanceServiceReceiptTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        authorizer: authorizer.clone(),
                        configuration,
                        file_features,
                        clock: Arc::new(SharedClock(clock.clone())),
                    });
                }
                let receipt_entry_inspector = Arc::new(
                    erpx_identity_access_server::public::work_context::HoldingWorkContextInspector::new(
                        pools[0].clone(),
                        pools[i + 1].clone(),
                        holding.registration.holding_id.clone(),
                        (*config.policy).clone(),
                        clock.clone(),
                        config.holdings_registry.clone(),
                    )
                    .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
                );
                let journal_service = Arc::new(
                    FinanceJournalDetailService::new(
                        authorizer.clone(),
                        configuration.clone(),
                        Arc::new(SharedClock(clock.clone())),
                    )
                    .with_receipt_entry_inspector(receipt_entry_inspector),
                );
                targets.push(FinanceJournalReadTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    service: journal_service.clone(),
                });
                finance_report_targets.push(
                    erpx_finance_server::public::finance_report_http::FinanceReportHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::finance_journal_detail_http::FinanceReportBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                journal_service.clone(),
                            ),
                        ),
                    },
                );
                finance_money_targets.push(
                    erpx_finance_server::public::finance_money_http::FinanceMoneyHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::finance_journal_detail_http::FinanceMoneyBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                journal_service.clone(),
                            ),
                        ),
                    },
                );
                sales_workspace_targets.push(
                    erpx_finance_server::public::sales_workspace_http::FinanceSalesWorkspaceHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::finance_journal_detail_http::FinanceSalesWorkspaceBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                journal_service.clone(),
                            ),
                        ),
                    },
                );
                revenue_targets.push(
                    erpx_finance_server::public::revenue_recognition::RevenueRecognitionHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            crate::finance_journal_detail_http::RevenueRecognitionBackend::new(
                                config.policy.clone(),
                                Arc::new(FinanceJournalReadScopeHeaders),
                                journal_service,
                            ),
                        ),
                    },
                );
            }
        }
        for (i, holding) in config.holdings.iter().enumerate() {
            flow_http_targets.push(
                erpx_workflow_server::public::flow_http::FlowHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: Arc::new(
                        erpx_workflow_server::public::flow_http_postgres::PgFlowHttpBackend::new(
                            pools[i + 1].raw().clone(),
                            crate::flow_http_bind::flow_port_impl(
                                holding.registration.holding_id.clone(),
                                config.environment == "production",
                            ),
                            crate::flow_http_bind::flow_actor_of(),
                        ),
                    ),
                },
            );
        }
        #[cfg(feature = "finance-field-write")]
        if !invoice_post_targets.is_empty() {
            router = router.merge(
                finance_service_invoice_post_router(
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    invoice_post_targets,
                )
                .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "finance-field-write")]
        {
            let mut due_draft_targets = Vec::new();
            for (i, holding) in config.holdings.iter().enumerate() {
                let Some(companies) = config
                    .finance_journal_reads
                    .get(&holding.registration.holding_id)
                else {
                    continue;
                };
                for company in companies {
                    let authorizer = Arc::new(
                        HoldingWorkAuthorizer::new(
                            pools[0].clone(),
                            pools[i + 1].clone(),
                            holding.registration.holding_id.clone(),
                            (*config.policy).clone(),
                            clock.clone(),
                            config.holdings_registry.clone(),
                        )
                        .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
                    );
                    let configuration =
                        crate::finance_due_draft_schedule_command::FinanceDueDraftConfiguration::new(
                            holding.registration.holding_id.clone(),
                            company.clone(),
                            catalogue.clone(),
                        )
                        .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
                    due_draft_targets.push(FinanceDueDraftScheduleTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        authorizer,
                        configuration,
                        clock: Arc::new(SharedClock(clock.clone())),
                    });
                }
            }
            if !due_draft_targets.is_empty() {
                router = router.merge(
                    finance_due_draft_schedule_router(
                        config.policy.clone(),
                        config.holdings_registry.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        due_draft_targets,
                    )
                    .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
                );
            }
        }
        #[cfg(feature = "finance-field-write")]
        if !receipt_targets.is_empty() {
            router = router.merge(
                finance_service_receipt_router(
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    receipt_targets,
                )
                .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "finance-field-write")]
        {
            if !create_targets.is_empty() {
                router = router.merge(
                    finance_journal_create_router(
                        config.policy.clone(),
                        config.holdings_registry.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        create_targets,
                    )
                    .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
                );
            }
            if !edit_targets.is_empty() {
                router = router.merge(
                    finance_journal_edit_router(
                        config.policy.clone(),
                        config.holdings_registry.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        edit_targets,
                    )
                    .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
                );
            }
            if !post_targets.is_empty() {
                router = router.merge(
                    business_router(
                        config.policy.clone(),
                        config.holdings_registry.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        post_targets,
                    )
                    .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
                );
            }
            if !batch_targets.is_empty() {
                router = router.merge(
                    finance_journal_batch_router(
                        config.policy.clone(),
                        config.holdings_registry.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        batch_targets,
                    )
                    .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
                );
            }
        }
        router = router.merge(
            finance_journal_read_router(
                config.policy.clone(),
                config.holdings_registry.clone(),
                Arc::new(FinanceJournalReadScopeHeaders),
                targets,
            )
            .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
        );
        if !revenue_targets.is_empty() {
            router = router.merge(
                erpx_finance_server::public::revenue_recognition::revenue_recognition_router(
                    revenue_targets,
                )
                .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
            );
        }
        if !finance_report_targets.is_empty() {
            let origin_policy = if config.environment == "development" {
                erpx_finance_server::public::finance_report_http::FinanceReportOriginPolicy::NonProduction
            } else {
                erpx_finance_server::public::finance_report_http::FinanceReportOriginPolicy::Production
            };
            router = router.merge(
                erpx_finance_server::public::finance_report_http::finance_report_http_router_with_origin_policy(
                    finance_report_targets,
                    origin_policy,
                )
                .map_err(|_| "PRIVATE_API_FINANCE_REPORT_CONFIGURATION_INVALID")?,
            );
        }
        if !sales_workspace_targets.is_empty() {
            let origin_policy = if config.environment == "development" {
                erpx_finance_server::public::sales_workspace_http::FinanceSalesOriginPolicy::NonProduction
            } else {
                erpx_finance_server::public::sales_workspace_http::FinanceSalesOriginPolicy::Production
            };
            router = router.merge(
                erpx_finance_server::public::sales_workspace_http::finance_sales_workspace_http_router_with_origin_policy(
                    sales_workspace_targets,
                    origin_policy,
                )
                .map_err(|_| "PRIVATE_API_FINANCE_SALES_WORKSPACE_CONFIGURATION_INVALID")?,
            );
        }
        if !finance_money_targets.is_empty() {
            let origin_policy = if config.environment == "development" {
                erpx_finance_server::public::finance_money_http::FinanceMoneyOriginPolicy::NonProduction
            } else {
                erpx_finance_server::public::finance_money_http::FinanceMoneyOriginPolicy::Production
            };
            router = router.merge(
                erpx_finance_server::public::finance_money_http::finance_money_http_router_with_origin_policy(
                    finance_money_targets,
                    origin_policy,
                )
                .map_err(|_| "PRIVATE_API_FINANCE_MONEY_CONFIGURATION_INVALID")?,
            );
        }
        if !flow_http_targets.is_empty() {
            router = router.merge(
                erpx_workflow_server::public::flow_http::flow_http_router(flow_http_targets)
                    .map_err(|_| "PRIVATE_API_WORKFLOW_FLOW_CONFIGURATION_INVALID")?,
            );
        }
        if !generic_payment_targets.is_empty() {
            router = router.merge(
                crate::finance_generic_payment_http::finance_generic_payment_router(
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    generic_payment_targets,
                )
                .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
            );
        }
        if !bank_targets.is_empty() {
            router = router.merge(
                crate::finance_bank_http::finance_bank_router(
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    bank_targets,
                )
                .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
            );
        }
        if !bank_workspace_targets.is_empty() {
            router = router.merge(
                crate::finance_bank_workspace::finance_bank_workspace_router(
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    bank_workspace_targets,
                )
                .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
            );
        }
        if !finance_root_targets.is_empty() {
            router = router.merge(
                crate::finance_root_r3::finance_root_router(
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    finance_root_targets,
                )
                .map_err(|_| "PRIVATE_API_FINANCE_ROOT_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !brand_targets.is_empty() {
            router = router.merge(
                crate::brand_identity_http::brand_identity_router(
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    brand_targets,
                )
                .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !organization_targets.is_empty() {
            router = router.merge(
                crate::organization_nodes_http::organization_nodes_router(
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    organization_targets,
                )
                .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !organization_access_targets.is_empty() {
            router = router.merge(
                erpx_organization_server::public::organization_access::organization_access_router(
                    organization_access_targets,
                )
                .map_err(|_| "PRIVATE_API_ORGANIZATION_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !position_move_targets.is_empty() {
            router = router.merge(
                erpx_organization_server::public::position_moves::position_moves_router(
                    position_move_targets,
                )
                .map_err(|_| "PRIVATE_API_ORGANIZATION_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !organization_setup_targets.is_empty() {
            router = router.merge(
                erpx_organization_server::public::organization_setup_http::organization_setup_router(
                    organization_setup_targets,
                )
                .map_err(|_| "PRIVATE_API_ORGANIZATION_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !organization_position_targets.is_empty() {
            router = router.merge(
                erpx_organization_server::public::position::organization_position_router(
                    organization_position_targets,
                )
                .map_err(|_| "PRIVATE_API_ORGANIZATION_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !approval_targets.is_empty() {
            router = router.merge(
                erpx_workflow_server::public::approval_oversight_http::approval_oversight_http_router(
                    approval_targets,
                )
                .map_err(|_| "PRIVATE_API_WORKFLOW_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !handbook_targets.is_empty() {
            router = router.merge(
                erpx_collaboration_server::public::handbook_http::handbook_router(handbook_targets)
                    .map_err(|_| "PRIVATE_API_COLLABORATION_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !learning_targets.is_empty() {
            router = router.merge(
                erpx_learning_server::public::learning_http::learning_http_router(learning_targets)
                    .map_err(|_| "PRIVATE_API_LEARNING_CONFIGURATION_INVALID")?,
            );
        }
        if !executive_reads_targets.is_empty() {
            router = router.merge(
                crate::executive_reads::executive_reads_router(executive_reads_targets)
                    .map_err(|_| "PRIVATE_API_EXECUTIVE_READS_CONFIGURATION_INVALID")?,
            );
        }
        if !executive_ezze_targets.is_empty() {
            if let Some(origin) = executive_ezze_targets
                .iter()
                .find(|target| target.host == "ezze-dev.jesadakorn.com")
                .map(|target| format!("https://{}", target.host))
            {
                let backend =
                    crate::executive_reads::executive_ezze_backend(executive_ezze_targets)
                        .map_err(|_| "PRIVATE_API_EXECUTIVE_EZZE_CONFIGURATION_INVALID")?;
                router = router.merge(
                    erpx_platform_runtime_server::public::executive_ezze::executive_ezze_router(
                        backend, origin,
                    ),
                );
            }
        }
        if !executive_generation_targets.is_empty() {
            router = router.merge(
                crate::executive_generation::executive_generation_router(
                    executive_generation_targets,
                )
                .map_err(|_| "PRIVATE_API_EXECUTIVE_GENERATION_CONFIGURATION_INVALID")?,
            );
        }
        if !executive_report_targets.is_empty() {
            router = router.merge(
                crate::executive_reports::executive_reports_router(executive_report_targets)
                    .map_err(|_| "PRIVATE_API_EXECUTIVE_REPORTS_CONFIGURATION_INVALID")?,
            );
        }
        if !executive_report_read_targets.is_empty() {
            router = router.merge(
                erpx_collaboration_server::public::executive_report_http::executive_report_router(
                    executive_report_read_targets,
                )
                .map_err(|_| "PRIVATE_API_EXECUTIVE_REPORT_READS_CONFIGURATION_INVALID")?,
            );
        }
        if !executive_events_targets.is_empty() {
            let backend =
                crate::executive_reports::executive_events_backend(executive_events_targets)
                    .map_err(|_| "PRIVATE_API_EXECUTIVE_EVENTS_CONFIGURATION_INVALID")?;
            router = router.merge(
                erpx_platform_runtime_server::public::executive_events::executive_events_router(
                    backend,
                    erpx_platform_runtime_server::public::executive_events::EventsTiming::default(
                    ),
                ),
            );
        }
        if !quality_targets.is_empty() {
            router = router.merge(
                erpx_quality_server::public::quality_http::quality_router(quality_targets)
                    .map_err(|_| "PRIVATE_API_QUALITY_CONFIGURATION_INVALID")?,
            );
        }
        if !quality_work_context_targets.is_empty() {
            router = router.merge(
                crate::quality_work_context_read::quality_work_context_router(
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    quality_work_context_targets,
                )
                .map_err(|_| "PRIVATE_API_QUALITY_WORK_CONTEXT_CONFIGURATION_INVALID")?,
            );
        }
        if !identity_access_targets.is_empty() {
            router = router.merge(
                erpx_identity_access_server::public::assignment_http::iam_assignment_http_router(
                    identity_access_targets,
                )
                .map_err(|_| "PRIVATE_API_IDENTITY_ACCESS_CONFIGURATION_INVALID")?,
            );
        }
        if !iam_roles_targets.is_empty() {
            router = router.merge(
                erpx_identity_access_server::public::iam_roles_http::iam_roles_reviews_http_router(
                    iam_roles_targets,
                )
                .map_err(|_| "PRIVATE_API_IDENTITY_ACCESS_CONFIGURATION_INVALID")?,
            );
        }
        if !position_gpo_targets.is_empty() {
            router = router.merge(
                erpx_identity_access_server::public::position_gpo_http::position_gpo_http_router(
                    position_gpo_targets,
                )
                .map_err(|_| "PRIVATE_API_POSITION_GPO_CONFIGURATION_INVALID")?,
            );
        }
        if !position_gpo_system_targets.is_empty() {
            // One Company may be registered under several Holdings; the
            // Company-keyed system route admits each Company exactly once,
            // so the first registered target wins (system-notification
            // precedent). The backend re-checks its configured Company.
            let mut by_company: BTreeMap<
                String,
                std::sync::Arc<
                    dyn erpx_identity_access_server::public::position_gpo_http::PositionGpoHttpBackend,
                >,
            > = BTreeMap::new();
            for (company, backend) in position_gpo_system_targets {
                by_company.entry(company).or_insert(backend);
            }
            let default_backend = matches!(config.profile, Profile::Test)
                .then(|| by_company.values().next().cloned())
                .flatten();
            let pairs = by_company.into_iter().collect::<Vec<_>>();
            router = router.merge(
                erpx_identity_access_server::public::position_gpo_http::system_position_gpo_http_router_with_default(
                    pairs,
                    default_backend,
                )
                .map_err(|_| "PRIVATE_API_SYSTEM_POSITION_GPO_CONFIGURATION_INVALID")?,
            );
        }
        if !people_relationship_targets.is_empty() {
            router = router.merge(
                erpx_identity_access_server::public::people_access_http::people_relationships_http_router(
                    people_relationship_targets,
                )
                .map_err(|_| "PRIVATE_API_IDENTITY_ACCESS_CONFIGURATION_INVALID")?,
            );
        }
        if !people_grants_targets.is_empty() {
            router = router.merge(
                erpx_identity_access_server::public::people_grants_http::people_grants_http_router(
                    people_grants_targets,
                )
                .map_err(|_| "PRIVATE_API_IDENTITY_ACCESS_CONFIGURATION_INVALID")?,
            );
        }
        if !user_management_targets.is_empty() {
            router = router.merge(
                erpx_identity_access_server::public::user_management::user_management_http_router(
                    user_management_targets,
                )
                .map_err(|_| "PRIVATE_API_USER_MANAGEMENT_CONFIGURATION_INVALID")?,
            );
        }
        if !directory_operation_targets.is_empty() {
            router = router.merge(
                erpx_identity_access_server::public::directory_operation::directory_operation_http_router(
                    directory_operation_targets,
                )
                .map_err(|_| "PRIVATE_API_DIRECTORY_OPERATION_CONFIGURATION_INVALID")?,
            );
        }
        if !technology_targets.is_empty() {
            router = router.merge(
                erpx_identity_access_server::public::technology_http::technology_http_router(
                    technology_targets,
                )
                .map_err(|_| "PRIVATE_API_TECHNOLOGY_CONFIGURATION_INVALID")?,
            );
        }
        if !billing_targets.is_empty() {
            router = router.merge(
                erpx_billing_server::public::billing_http::billing_router(billing_targets)
                    .map_err(|_| "PRIVATE_API_BILLING_CONFIGURATION_INVALID")?,
            );
        }
        if !billing_holding_target_targets.is_empty() {
            router = router.merge(
                erpx_billing_server::public::holding_target_http::billing_holding_target_router(
                    billing_holding_target_targets,
                )
                .map_err(|_| "PRIVATE_API_BILLING_TARGET_CONFIGURATION_INVALID")?,
            );
        }
        if !billing_admin_targets.is_empty() {
            router = router.merge(
                erpx_billing_server::public::admin_command_http::billing_admin_command_router(
                    billing_admin_targets,
                )
                .map_err(|_| "PRIVATE_API_BILLING_ADMIN_CONFIGURATION_INVALID")?,
            );
        }
        if !billing_enrollment_targets.is_empty() {
            router = router.merge(
                erpx_billing_server::public::enrollment_command_http::billing_enrollment_command_router(
                    billing_enrollment_targets,
                )
                .map_err(|_| "PRIVATE_API_BILLING_ENROLLMENT_CONFIGURATION_INVALID")?,
            );
        }
        if !billing_enroll_targets.is_empty() {
            router = router.merge(
                erpx_billing_server::public::enroll_http::billing_enroll_router(
                    billing_enroll_targets,
                )
                .map_err(|_| "PRIVATE_API_BILLING_ENROLL_CONFIGURATION_INVALID")?,
            );
        }
        if !billing_approve_target_targets.is_empty() {
            router = router.merge(
                erpx_billing_server::public::target_approve_http::billing_approve_target_router(
                    billing_approve_target_targets,
                )
                .map_err(|_| "PRIVATE_API_BILLING_APPROVE_TARGET_CONFIGURATION_INVALID")?,
            );
        }
        if !billing_invoice_targets.is_empty() {
            router = router.merge(
                erpx_billing_server::public::invoice_http::billing_invoice_router(
                    billing_invoice_targets,
                )
                .map_err(|_| "PRIVATE_API_BILLING_INVOICE_CONFIGURATION_INVALID")?,
            );
        }
        if !billing_rollout_targets.is_empty() {
            router = router.merge(
                erpx_billing_server::public::target_rollout_http::billing_target_rollout_router(
                    billing_rollout_targets,
                )
                .map_err(|_| "PRIVATE_API_BILLING_ROLLOUT_CONFIGURATION_INVALID")?,
            );
        }
        if !billing_provider_targets.is_empty() {
            router = router.merge(
                erpx_billing_server::public::target_provider_http::billing_target_provider_router(
                    billing_provider_targets,
                )
                .map_err(|_| "PRIVATE_API_BILLING_PROVIDER_CONFIGURATION_INVALID")?,
            );
        }
        if !billing_retry_targets.is_empty() {
            router = router.merge(
                erpx_billing_server::public::retry_job_http::billing_retry_job_router(
                    billing_retry_targets,
                )
                .map_err(|_| "PRIVATE_API_BILLING_RETRY_CONFIGURATION_INVALID")?,
            );
        }
        if !billing_evidence_targets.is_empty() {
            router = router.merge(
                erpx_billing_server::public::target_evidence_http::billing_target_evidence_router(
                    billing_evidence_targets,
                )
                .map_err(|_| "PRIVATE_API_BILLING_EVIDENCE_CONFIGURATION_INVALID")?,
            );
        }
        if !billing_evidence_scan_targets.is_empty() {
            router = router.merge(
                erpx_billing_server::public::evidence_scan_http::billing_evidence_scan_router(
                    billing_evidence_scan_targets,
                )
                .map_err(|_| "PRIVATE_API_BILLING_EVIDENCE_SCAN_CONFIGURATION_INVALID")?,
            );
        }
        if !rfq_targets.is_empty() {
            router = router.merge(
                erpx_procurement_server::public::native_r3_rfq::rfq_router(rfq_targets)
                    .map_err(|_| "PRIVATE_API_PROCUREMENT_CONFIGURATION_INVALID")?,
            );
        }
        if !billing_rate_targets.is_empty() {
            router = router.merge(
                erpx_billing_server::public::target_rate_http::billing_rate_target_router(
                    billing_rate_targets,
                )
                .map_err(|_| "PRIVATE_API_BILLING_RATE_CONFIGURATION_INVALID")?,
            );
        }
        if !billing_access_event_targets.is_empty() {
            router = router.merge(
                erpx_billing_server::public::access_event_http::billing_access_event_router(
                    billing_access_event_targets,
                )
                .map_err(|_| "PRIVATE_API_BILLING_ACCESS_EVENT_CONFIGURATION_INVALID")?,
            );
        }
        if !account_time_preference_targets.is_empty() {
            router = router.merge(
                erpx_identity_access_server::public::account_time_preference_http::account_time_preference_http_router(
                    account_time_preference_targets,
                )
                .map_err(|_| "PRIVATE_API_ACCOUNT_TIME_PREFERENCE_CONFIGURATION_INVALID")?,
            );
        }
        if !account_profile_command_targets.is_empty() {
            router = router.merge(
                account_profile_command_router(account_profile_command_targets)
                    .map_err(|_| "PRIVATE_API_ACCOUNT_PROFILE_COMMAND_INVALID")?,
            );
        }
        if !session_preference_targets.is_empty() {
            router = router.merge(
                session_preference_command_router(session_preference_targets)
                    .map_err(|_| "PRIVATE_API_SESSION_PREFERENCE_CONFIGURATION_INVALID")?,
            );
        }
        if !provider_context_targets.is_empty() {
            router = router.merge(
                provider_context_router(provider_context_targets)
                    .map_err(|_| "PRIVATE_API_PROVIDER_CONTEXT_CONFIGURATION_INVALID")?,
            );
        }
        if !provider_context_public_targets.is_empty() {
            router = router.merge(
                crate::provider_context_http::provider_context_public_router(
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    pools[0].clone(),
                    clock.clone(),
                    provider_context_public_targets.into_iter().collect(),
                )
                .map_err(|_| "PRIVATE_API_PROVIDER_CONTEXT_PUBLIC_CONFIGURATION_INVALID")?,
            );
        }
        if !platform_assignments_active_targets.is_empty() {
            router = router.merge(
                erpx_identity_access_server::public::platform_assignments_active::platform_assignments_active_router(
                    platform_assignments_active_targets,
                )
                .map_err(|_| "PRIVATE_API_PLATFORM_ASSIGNMENTS_ACTIVE_CONFIGURATION_INVALID")?,
            );
        }
        router = router.merge(
            crate::account_profile_public_http::account_profile_public_router(
                pools[0].clone(),
                config.policy.clone(),
                config.holdings_registry.clone(),
                clock.clone(),
                vec![(config.account_host().to_owned(), config.policy.account_origin.clone())],
            )
            .map_err(|_| "PRIVATE_API_ACCOUNT_PROFILE_PUBLIC_CONFIGURATION_INVALID")?,
        );
        router = router.merge(
            crate::account_time_preference_http::identity_owner_write_router(
                pools[0].clone(),
                Arc::new(SharedClock(clock.clone())),
                config
                    .holdings
                    .iter()
                    .map(|holding| {
                        (
                            holding.host.clone(),
                            holding.registration.slug.clone(),
                            format!("https://{}", holding.host),
                        )
                    })
                    .collect(),
            )
            .map_err(|_| "PRIVATE_API_IDENTITY_OWNER_WRITE_CONFIGURATION_INVALID")?,
        );
        if !pms_import_targets.is_empty() {
            router = router.merge(
                erpx_pms_server::public::pms_import::pms_import_router(pms_import_targets)
                    .map_err(|_| "PRIVATE_API_PMS_IMPORT_CONFIGURATION_INVALID")?,
            );
        }
        if !pos_day_close_targets.is_empty() {
            router = router.merge(
                erpx_pos_server::public::day_close_http::pos_day_close_router(
                    pos_day_close_targets,
                )
                .map_err(|_| "PRIVATE_API_POS_DAY_CLOSE_CONFIGURATION_INVALID")?,
            );
        }
        if !member_profile_targets.is_empty() {
            router = router.merge(
                erpx_organization_server::public::member_profile::member_profile_command_router(
                    member_profile_targets,
                )
                .map_err(|_| "PRIVATE_API_MEMBER_PROFILE_CONFIGURATION_INVALID")?,
            );
        }
        if !member_profile_view_targets.is_empty() {
            router = router.merge(
                erpx_organization_server::public::member_profile_view::member_profile_view_router(
                    member_profile_view_targets,
                )
                .map_err(|_| "PRIVATE_API_MEMBER_PROFILE_VIEW_CONFIGURATION_INVALID")?,
            );
        }
        if !pos_targets.is_empty() {
            router = router.merge(
                erpx_pos_server::public::cash_movement_http::cash_movement_router(pos_targets)
                    .map_err(|_| "PRIVATE_API_POS_CONFIGURATION_INVALID")?,
            );
        }
        if !pos_command_targets.is_empty() {
            router = router.merge(
                erpx_pos_server::public::commands_http::pos_command_router(pos_command_targets)
                    .map_err(|_| "PRIVATE_API_POS_COMMAND_CONFIGURATION_INVALID")?,
            );
        }
        if !pos_workspace_targets.is_empty() {
            router = router.merge(
                erpx_pos_server::public::read_http::pos_workspace_router(pos_workspace_targets)
                    .map_err(|_| "PRIVATE_API_POS_WORKSPACE_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !release_acceptance_targets.is_empty() {
            router = router.merge(
                erpx_platform_administration_server::public::native_release_acceptance_write::release_acceptance_router(release_acceptance_targets)
                    .map_err(|_| "PRIVATE_API_RELEASE_ACCEPTANCE_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !feature_catalogue_targets.is_empty() {
            router = router.merge(
                erpx_pms_server::public::feature_catalogue::feature_catalogue_router(
                    feature_catalogue_targets,
                )
                .map_err(|_| "PRIVATE_API_FEATURE_CATALOGUE_CONFIGURATION_INVALID")?,
            );
        }
        if !pos_stripe_webhook_targets.is_empty() {
            router = router.merge(
                erpx_pos_server::public::stripe::pos_stripe_webhook_router(
                    pos_stripe_webhook_targets,
                )
                .map_err(|_| "PRIVATE_API_POS_STRIPE_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        {
            // The beta Stripe webhook mounts unconditionally: with no
            // STRIPE_WEBHOOK_SECRET configured the owner must still answer
            // 400 INVALID_SIGNATURE instead of falling through to 404.
            router = router.merge(
                erpx_billing_server::public::beta_webhook_http::beta_webhook_router(
                    crate::beta_webhook::beta_webhook_target(pools[0].clone(), clock.clone()),
                ),
            );
        }
        if !commercial_targets.is_empty() {
            router = router.merge(
                erpx_commercial_server::public::purchases::company_package_router(
                    commercial_targets,
                )
                .map_err(|_| "PRIVATE_API_COMMERCIAL_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        // Commerce routes are Company-keyed: discover each Holding's real
        // Companies so the owner command-plan route is mounted even when the
        // manifest carries no explicit commerceCompanies map.
        let mut commerce_companies = config.commerce_companies.clone();
        for (i, holding) in config.holdings.iter().enumerate() {
            let companies: Vec<String> = sqlx::query_scalar(
                "SELECT id FROM organization_nodes WHERE kind='company' ORDER BY id",
            )
            .fetch_all(pools[i + 1].raw())
            .await
            .map_err(|_| "PRIVATE_API_COMMERCE_COMPANY_DISCOVERY_FAILED")?;
            for company in companies {
                if let Ok(company) = CompanyId::new(&company) {
                    commerce_companies
                        .entry(holding.registration.holding_id.clone())
                        .or_default()
                        .insert(company);
                }
            }
        }
        for (i, holding) in config.holdings.iter().enumerate() {
            let Some(companies) = commerce_companies.get(&holding.registration.holding_id)
            else {
                continue;
            };
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_COMMERCE_CONFIGURATION_INVALID")?,
            );
            {
                let commerce_backend = Arc::new(crate::commerce::CommerceBackend::new(
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    Arc::new(crate::commerce::CommerceService::new(
                        authorizer.clone(),
                        crate::commerce::CommerceConfiguration::for_companies(
                            holding.registration.holding_id.clone(),
                            companies.iter().cloned().collect(),
                        )
                        .map_err(|_| "PRIVATE_API_COMMERCE_CONFIGURATION_INVALID")?,
                        Arc::new(SharedClock(clock.clone())),
                    )),
                ));
                commerce_targets.push(
                    erpx_commerce_server::public::order_http::CommerceOrderHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: commerce_backend.clone(),
                    },
                );
                commerce_delivery_targets.push(
                    erpx_commerce_server::public::order_http::CommerceSalesDeliveryHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: commerce_backend.clone(),
                    },
                );
                commerce_receipt_targets.push(
                    erpx_commerce_server::public::receipt_http::CommerceReceiptHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: commerce_backend,
                    },
                );
                // Returns: real session port (Holding work authorizer);
                // journal/invoice ports deny by default until real
                // Finance implementations land, so approve/complete
                // fail closed 503 while request is fully served.
                commerce_returns_targets.push(
                    erpx_commerce_server::public::commerce_returns_http::CommerceReturnsHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            erpx_commerce_server::public::commerce_returns_backend::CommerceReturnsBackend::new(
                                pools[i + 1].clone(),
                                crate::commerce::commerce_returns_session_adapter(
                                    authorizer.clone(),
                                    config.policy.clone(),
                                ),
                                Arc::new(
                                    erpx_commerce_server::public::commerce_returns_backend::DenyCommerceReturnsJournals,
                                ),
                                Arc::new(
                                    erpx_commerce_server::public::commerce_returns_backend::DenyCommerceReturnsInvoice,
                                ),
                            ),
                        ),
                    },
                );
            }
            commerce_invoicing_targets.push(
                erpx_commerce_server::public::commerce_invoicing_http::CommerceInvoicingHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: crate::commerce_invoicing::commerce_invoicing_backend(
                        pools[i + 1].clone(),
                        clock.clone(),
                        authorizer.clone(),
                        config.policy.clone(),
                        holding.registration.holding_id.clone(),
                    ),
                },
            );
            commerce_masters_targets.push(
                erpx_commerce_server::public::commerce_masters_http::CommerceMastersHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: crate::commerce_masters::commerce_masters_backend(
                        pools[i + 1].clone(),
                        clock.clone(),
                        authorizer.clone(),
                        config.policy.clone(),
                    ),
                },
            );
        }
        #[cfg(feature = "existing-business")]
        if !commerce_targets.is_empty() {
            // The development workspace uses the exact local HTTPS port 3443;
            // production keeps the strict default-origin policy.
            let origin_policy = if config.environment == "development" {
                erpx_commerce_server::public::order_http::CommerceOriginPolicy::NonProduction
            } else {
                erpx_commerce_server::public::order_http::CommerceOriginPolicy::Production
            };
            router = router.merge(
                erpx_commerce_server::public::order_http::commerce_order_http_router_with_origin_policy_and_sales_delivery(
                    commerce_targets,
                    origin_policy,
                    commerce_delivery_targets,
                )
                .map_err(|_| "PRIVATE_API_COMMERCE_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !commerce_returns_targets.is_empty() {
            router = router.merge(
                erpx_commerce_server::public::commerce_returns_http::commerce_returns_http_router(
                    commerce_returns_targets,
                )
                .map_err(|_| "PRIVATE_API_COMMERCE_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !commerce_invoicing_targets.is_empty() {
            router = router.merge(
                erpx_commerce_server::public::commerce_invoicing_http::commerce_invoicing_http_router(
                    commerce_invoicing_targets,
                )
                .map_err(|_| "PRIVATE_API_COMMERCE_INVOICING_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !commerce_masters_targets.is_empty() {
            router = router.merge(
                erpx_commerce_server::public::commerce_masters_http::commerce_masters_http_router(
                    commerce_masters_targets,
                )
                .map_err(|_| "PRIVATE_API_COMMERCE_MASTERS_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !commerce_receipt_targets.is_empty() {
            let origin_policy = if config.environment == "development" {
                erpx_commerce_server::public::receipt_http::CommerceOriginPolicy::NonProduction
            } else {
                erpx_commerce_server::public::receipt_http::CommerceOriginPolicy::Production
            };
            router = router.merge(
                erpx_commerce_server::public::receipt_http::commerce_receipt_http_router_with_origin_policy(
                    commerce_receipt_targets,
                    origin_policy,
                )
                .map_err(|_| "PRIVATE_API_COMMERCE_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !customer_directory_targets.is_empty() {
            router = router.merge(
                erpx_customer_360_server::public::customer_directory_http::customer_directory_http_router(
                    customer_directory_targets,
                )
                .map_err(|_| "PRIVATE_API_CUSTOMER_360_CONFIGURATION_INVALID")?,
            );
        }
        if !customer_metric_targets.is_empty() {
            router = router.merge(
                erpx_customer_360_server::public::customer_activity_metric_http::customer_activity_metric_http_router(
                    customer_metric_targets,
                )
                .map_err(|_| "PRIVATE_API_CUSTOMER_360_CONFIGURATION_INVALID")?,
            );
        }
        if !customer_360_targets.is_empty() {
            router = router.merge(
                erpx_customer_360_server::public::customer_timeline_http::customer_timeline_http_router(
                    customer_360_targets,
                )
                .map_err(|_| "PRIVATE_API_CUSTOMER_360_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !customer_portal_targets.is_empty() {
            router = router.merge(
                erpx_customer_360_server::public::customer_portal_http::customer_portal_http_router(
                    customer_portal_targets,
                )
                .map_err(|_| "PRIVATE_API_CUSTOMER_PORTAL_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !customer_portal_quick_access_targets.is_empty() {
            let quick_access_backends = Arc::new(
                crate::customer_portal::PortalQuickAccessBackends::new(
                    customer_portal_quick_access_backends,
                ),
            );
            router = router.merge(
                erpx_customer_360_server::public::customer_portal_quick_access_http::customer_portal_quick_access_http_router(
                    customer_portal_quick_access_targets,
                    quick_access_backends.clone(),
                    quick_access_backends,
                    Arc::new(
                        erpx_customer_360_server::public::customer_portal_quick_access::PgPortalQuickAccessPreferences::new(
                            pools[0].clone(),
                            clock.clone(),
                            Arc::new(crate::customer_portal::CustomerPortalQuickAccessStore),
                        ),
                    ),
                )
                .map_err(|_| "PRIVATE_API_CUSTOMER_PORTAL_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !customer_notes_targets.is_empty() {
            router = router.merge(
                erpx_customer_360_server::public::customer_notes_http::customer_notes_http_router(
                    customer_notes_targets,
                )
                .map_err(|_| "PRIVATE_API_CUSTOMER_NOTES_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !customer_activity_targets.is_empty() {
            router = router.merge(
                erpx_customer_360_server::public::customer_activity_http::customer_activity_http_router(
                    customer_activity_targets,
                )
                .map_err(|_| "PRIVATE_API_CUSTOMER_ACTIVITY_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !customer_timeline_activity_targets.is_empty() {
            router = router.merge(
                erpx_customer_360_server::public::customer_timeline_activity_http::customer_timeline_activity_http_router(
                    customer_timeline_activity_targets,
                )
                .map_err(|_| "PRIVATE_API_CUSTOMER_TIMELINE_ACTIVITY_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !customer_authority_targets.is_empty() {
            router = router.merge(
                erpx_customer_authority_server::public::access_http::customer_access_http_router(
                    customer_authority_targets,
                )
                .map_err(|_| "PRIVATE_API_CUSTOMER_AUTHORITY_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !customer_sources_targets.is_empty() {
            router = router.merge(
                erpx_customer_authority_server::public::access_sources::customer_access_sources_router(
                    customer_sources_targets,
                )
                .map_err(|_| "PRIVATE_API_CUSTOMER_ACCESS_SOURCES_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        {
            // Public Customer Portal enrollment is served on the exact Account
            // origin; the signed token selects the Holding. Missing signing
            // secret or Account origin keeps the native surface unmounted so the
            // Next route fails closed.
            // The Account host comes from the policy directly: an
            // "account"-audience product can never validate alongside it
            // (distinct-host rule in AccountPolicy::validate), so the
            // previous product lookup kept this gate closed in every
            // profile and enrollment/signup/enroll never mounted.
            let account_host = Some(config.account_host().to_owned());
            let secret = std::env::var("BETTER_AUTH_SECRET")
                .ok()
                .filter(|value| !value.is_empty());
            if let (Some(host), Some(secret)) = (account_host, secret) {
                let holdings: BTreeMap<String, DatabasePool> = config
                    .holdings
                    .iter()
                    .enumerate()
                    .map(|(index, holding)| {
                        (holding.registration.slug.clone(), pools[index + 1].clone())
                    })
                    .collect();
                let mode = match std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
                    .unwrap_or_else(|_| "disabled".to_owned())
                    .as_str()
                {
                    "shadow" => {
                        erpx_commercial_server::public::purchases::PackageEnforcementMode::Shadow
                    }
                    "enforced"
                        if std::env::var("ERPX_ENVIRONMENT").ok().as_deref() == Some("local") =>
                    {
                        erpx_commercial_server::public::purchases::PackageEnforcementMode::Enforced
                    }
                    _ => {
                        erpx_commercial_server::public::purchases::PackageEnforcementMode::Disabled
                    }
                };
                let signup_host = host.clone();
                let signup_backend: Arc<dyn erpx_customer_authority_server::public::portal_signup::PortalSignupHttpBackend> =
                    Arc::new(
                        erpx_customer_authority_server::public::portal_signup::PgPortalSignupBackend::new(
                            erpx_customer_authority_server::public::portal_signup::PgPortalSignupReservations::new(
                                holdings.clone(),
                                secret.clone(),
                                clock.clone(),
                                mode,
                                std::env::var("NODE_ENV").ok().as_deref() == Some("production"),
                            ),
                            erpx_customer_authority_server::public::portal_signup::IdentityPortalSignupCredentials::new(
                                credentials.clone(),
                            ),
                            erpx_customer_authority_server::public::portal_signup::PortalVerificationEmail::new(
                                Arc::from(crate::customer_portal_invitation_worker::email_port(Some(
                                    pools[0].clone(),
                                ))),
                                format!("https://{host}"),
                                std::env::var("ERPX_EMAIL_ADAPTER").ok().as_deref() == Some("sandbox")
                                    || (std::env::var("RESEND_API_KEY").is_ok_and(|v| !v.is_empty())
                                        && std::env::var("RESEND_FROM").is_ok_and(|v| !v.is_empty())),
                            ),
                        ),
                    );
                let service = Arc::new(crate::portal_enrollment::PortalEnrollmentService::new(
                    Arc::new(
                        crate::portal_enrollment::PortalEnrollmentConfiguration::new(
                            pools[0].clone(),
                            holdings,
                            config.environment.clone(),
                            secret,
                            mode,
                            std::env::var("NODE_ENV").ok().as_deref() == Some("production"),
                        ),
                    ),
                    clock.clone(),
                ));
                let enroll_host = host.clone();
                let enroll_signup_backend = signup_backend.clone();
                let enroll_service = service.clone();
                // Exactly one portal product -> absolute portalUrl origin; zero or
                // per-holding many -> None (relative portalUrl, always safe).
                // Non-https (loopback profile) also -> None.
                let portal_origin = {
                    let mut portal_products = config
                        .products
                        .iter()
                        .filter(|product| product.audience == "portal");
                    match (portal_products.next(), portal_products.next()) {
                        (Some(product), None) if product.origin.starts_with("https://") => {
                            Some(product.origin.clone())
                        }
                        _ => None,
                    }
                };
                router = router.merge(
                    erpx_customer_authority_server::public::portal_enrollment::portal_enrollment_http_router(
                        vec![erpx_customer_authority_server::public::portal_enrollment::PortalEnrollmentHttpTarget {
                            host,
                            backend: Arc::new(crate::portal_enrollment::PortalEnrollmentBackend::new(service)),
                        }],
                    )
                    .map_err(|_| "PRIVATE_API_PORTAL_ENROLLMENT_CONFIGURATION_INVALID")?,
                );
                router = router.merge(
                    erpx_customer_authority_server::public::portal_signup::portal_signup_http_router(
                        vec![erpx_customer_authority_server::public::portal_signup::PortalSignupHttpTarget {
                            host: signup_host,
                            backend: signup_backend,
                        }],
                    )
                    .map_err(|_| "PRIVATE_API_PORTAL_SIGNUP_CONFIGURATION_INVALID")?,
                );
                router = router.merge(
                    erpx_customer_authority_server::public::portal_enroll::portal_enroll_router(
                        enroll_host,
                        enroll_signup_backend,
                        Arc::new(crate::portal_enrollment::PortalEnrollmentBackend::new(enroll_service)),
                        portal_origin,
                    )
                    .map_err(|_| "PRIVATE_API_PORTAL_ENROLL_CONFIGURATION_INVALID")?,
                );
            }
        }
        #[cfg(feature = "existing-business")]
        if !customer_identity_targets.is_empty() {
            router = router.merge(
                erpx_customer_authority_server::public::identity_http::customer_identity_http_router(
                    customer_identity_targets,
                )
                .map_err(|_| "PRIVATE_API_CUSTOMER_AUTHORITY_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !customer_duplicate_targets.is_empty() {
            router = router.merge(
                erpx_customer_authority_server::public::duplicates_http::customer_duplicate_http_router(
                    customer_duplicate_targets,
                )
                .map_err(|_| "PRIVATE_API_CUSTOMER_AUTHORITY_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        {
            // Customer Authority wf3a13 is a plan-only owner slice: the native
            // route returns the fixed statement and the caller's unit executes
            // it. Mount it for every registered Holding and every configured
            // operations Company.
            let planner: Arc<dyn crate::customer_authority_wave3::CustomerAuthorityWave3Executor> =
                Arc::new(crate::customer_authority_wave3::CustomerAuthorityWave3Planner);
            let wave3_targets = config
                .holdings
                .iter()
                .map(|holding| {
                    (
                        holding.host.clone(),
                        holding.registration.slug.clone(),
                        format!("https://{}", holding.host),
                    )
                })
                .collect::<Vec<_>>();
            let wave3_companies = config
                .operations_companies
                .values()
                .flatten()
                .map(|company| company.as_str().to_owned())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>();
            if !wave3_targets.is_empty() {
                router = router.merge(
                    crate::customer_authority_wave3::customer_authority_wave3_browser(
                        planner.clone(),
                        wave3_targets,
                    )
                    .map_err(|_| "PRIVATE_API_CUSTOMER_AUTHORITY_WAVE3_CONFIGURATION_INVALID")?,
                );
            }
            if !wave3_companies.is_empty() {
                router = router.merge(
                    crate::customer_authority_wave3::customer_authority_wave3_company(
                        planner,
                        wave3_companies,
                    )
                    .map_err(|_| "PRIVATE_API_CUSTOMER_AUTHORITY_WAVE3_CONFIGURATION_INVALID")?,
                );
            }
        }
        #[cfg(feature = "existing-business")]
        if !config.holdings.is_empty() {
            router = router.merge(
                erpx_platform_runtime_server::public::control_plane_read_port::control_plane_read_router(
                    config
                        .holdings
                        .iter()
                        .map(|holding| format!("https://{}", holding.host))
                        .collect(),
                )
                .map_err(|_| "PRIVATE_API_CONTROL_PLANE_READ_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !ecommerce_targets.is_empty() {
            router = router.merge(
                erpx_ecommerce_server::public::ecommerce_http::ecommerce_router(ecommerce_targets)
                    .map_err(|_| "PRIVATE_API_ECOMMERCE_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !ecom_exec_metric_targets.is_empty() {
            router = router.merge(
                erpx_ecommerce_server::public::native_exec_metric::router_for_holdings(
                    ecom_exec_metric_targets,
                )
                .map_err(|_| "PRIVATE_API_ECOM_EXEC_METRIC_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !ecommerce_listing_targets.is_empty() {
            router = router.merge(
                erpx_ecommerce_server::public::ecommerce_http::ecommerce_listing_router(
                    ecommerce_listing_targets,
                )
                .map_err(|_| "PRIVATE_API_ECOMMERCE_LISTING_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !ecommerce_route_command_targets.is_empty() {
            router = router.merge(
                erpx_ecommerce_server::public::ecommerce_route_command_http::ecommerce_route_command_http_router(
                    ecommerce_route_command_targets,
                )
                .map_err(|_| "PRIVATE_API_ECOMMERCE_ROUTE_COMMAND_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !ecommerce_route_targets.is_empty() {
            router = router.merge(
                erpx_ecommerce_server::public::ecommerce_route_http::ecommerce_route_http_router(
                    ecommerce_route_targets,
                )
                .map_err(|_| "PRIVATE_API_ECOMMERCE_ROUTE_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !crm_targets.is_empty() {
            router = router.merge(
                erpx_crm_server::public::pipeline_http::crm_pipeline_http_router(crm_targets)
                    .map_err(|_| "PRIVATE_API_CRM_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !crm_sales_report_targets.is_empty() {
            router = router.merge(
                erpx_crm_server::public::sales_report_http::crm_sales_report_router(
                    crm_sales_report_targets,
                )
                .map_err(|_| "PRIVATE_API_CRM_SALES_REPORT_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !crm_marketing_report_targets.is_empty() {
            router = router.merge(
                erpx_crm_server::public::crm_marketing_report_http::crm_marketing_report_router(
                    crm_marketing_report_targets,
                )
                .map_err(|_| "PRIVATE_API_CRM_MARKETING_REPORT_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !crm_history_targets.is_empty() {
            router = router.merge(
                erpx_crm_server::public::crm_case_event_history::crm_case_event_history_http_router(
                    crm_history_targets,
                )
                .map_err(|_| "PRIVATE_API_CRM_HISTORY_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !crm_workspace_detail_targets.is_empty() {
            router = router.merge(
                erpx_crm_server::public::workspace_detail::crm_workspace_detail_http_router(
                    crm_workspace_detail_targets,
                )
                .map_err(|_| "PRIVATE_API_CRM_WORKSPACE_DETAIL_ROUTER_INVALID")?,
            );
        }
        // No separate guest-history merge: crm_route_http_router below owns
        // GET .../crm and dispatches view=guest-history to the same backend.
        #[cfg(feature = "existing-business")]
        if !crm_route_targets.is_empty() {
            router = router.merge(
                erpx_crm_server::public::crm_route_http::crm_route_http_router(crm_route_targets)
                    .map_err(|_| "PRIVATE_API_CRM_ROUTE_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !crm_route_command_targets.is_empty() {
            router = router.merge(
                erpx_crm_server::public::crm_route_command_http::crm_route_command_http_router(
                    crm_route_command_targets,
                )
                .map_err(|_| "PRIVATE_API_CRM_ROUTE_COMMAND_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !crm_command_targets.is_empty() {
            router = router.merge(
                erpx_crm_server::public::leads_http::crm_lead_command_http_router(
                    crm_command_targets,
                )
                .map_err(|_| "PRIVATE_API_CRM_COMMAND_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !crm_activity_targets.is_empty() {
            router = router.merge(
                erpx_crm_server::public::activities_http::crm_activity_command_http_router(
                    crm_activity_targets,
                )
                .map_err(|_| "PRIVATE_API_CRM_ACTIVITY_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        let agents_public_read_targets = agent_workspace_targets
            .iter()
            .map(|target| {
                erpx_agent_server::public::agents_public_read::AgentsPublicReadTarget {
                    host: target.host.clone(),
                    holding_slug: target.holding_slug.clone(),
                    holding_id: target.holding_id.clone(),
                    origin: target.origin.clone(),
                    backend: Arc::new(crate::agent_governance::AgentsPublicWorkspace {
                        workspace: target.backend.clone(),
                        evidence: agent_evidence_targets
                            .iter()
                            .find(|evidence| evidence.host == target.host && evidence.holding_slug == target.holding_slug)
                            .map(|evidence| evidence.backend.clone()),
                    }),
                }
            })
            .collect::<Vec<_>>();
        #[cfg(feature = "existing-business")]
        if !crm_activity_workspace_targets.is_empty() {
            router = router.merge(
                crate::crm_activity_workspace::crm_activity_workspace_router(
                    crm_activity_workspace_targets,
                )
                .map_err(|_| "PRIVATE_API_CRM_ACTIVITY_WORKSPACE_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !crm_sales_projection_targets.is_empty() {
            router = router.merge(
                crate::crm_sales_projection::crm_sales_projection_router(
                    crm_sales_projection_targets,
                )
                .map_err(|_| "PRIVATE_API_CRM_SALES_PROJECTION_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !crm_calendar_lead_facts_targets.is_empty() {
            router = router.merge(
                crate::crm_calendar_lead_facts::crm_calendar_lead_facts_router(
                    crm_calendar_lead_facts_targets,
                )
                .map_err(|_| "PRIVATE_API_CRM_CALENDAR_LEAD_FACTS_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !crm_collaboration_lead_targets.is_empty() {
            router = router.merge(
                crate::crm_collaboration_lead::crm_collaboration_lead_router(
                    crm_collaboration_lead_targets,
                )
                .map_err(|_| "PRIVATE_API_CRM_COLLABORATION_LEAD_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !crm_attachment_policy_targets.is_empty() {
            router = router.merge(
                crate::crm_attachment_policy::crm_attachment_policy_router(
                    crm_attachment_policy_targets,
                )
                .map_err(|_| "PRIVATE_API_CRM_ATTACHMENT_POLICY_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !crm_identity_targets.is_empty() {
            router = router.merge(
                crate::crm_intake::crm_account_command_router(crm_identity_targets)
                    .map_err(|_| "PRIVATE_API_CRM_IDENTITY_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !crm_intake_targets.is_empty() {
            router = router.merge(
                crate::crm_intake::crm_lead_intake_router(crm_intake_targets)
                    .map_err(|_| "PRIVATE_API_CRM_INTAKE_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !crm_work_targets.is_empty() {
            router = router.merge(
                crate::crm_work::crm_work_router(crm_work_targets)
                    .map_err(|_| "PRIVATE_API_CRM_WORK_ROUTER_INVALID")?,
            );
        }
        if !manage_erpx_targets.is_empty() {
            router = router.merge(
                erpx_manage_erpx_server::public::onboarding_http::manage_erpx_router(
                    manage_erpx_targets,
                )
                .map_err(|_| "PRIVATE_API_MANAGE_ERPX_CONFIGURATION_INVALID")?,
            );
        }
        if !manage_erpx_command_targets.is_empty() {
            router = router.merge(
                erpx_manage_erpx_server::public::onboarding_command_http::manage_erpx_onboarding_command_router(
                    manage_erpx_command_targets,
                )
                .map_err(|_| "PRIVATE_API_MANAGE_ERPX_CONFIGURATION_INVALID")?,
            );
        }

        if !agent_evidence_targets.is_empty() {
            router = router.merge(
                erpx_platform_administration_server::public::agent_evidence_http::agent_evidence_http_router(
                    agent_evidence_targets,
                )
                .map_err(|_| "PRIVATE_API_AGENT_EVIDENCE_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !collaboration_work_targets.is_empty() {
            router = router.merge(
                erpx_collaboration_server::public::collaboration_work_http::collaboration_work_router(
                    collaboration_work_targets,
                )
                .map_err(|_| "PRIVATE_API_COLLABORATION_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !ecommerce_checkout_targets.is_empty() {
            router = router.merge(
                erpx_ecommerce_server::public::native_checkout_detail::router_for_holdings(
                    ecommerce_checkout_targets,
                )
                .map_err(|_| "PRIVATE_API_ECOMMERCE_CHECKOUT_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !planning_obligations_targets.is_empty() {
            router = router.merge(
                erpx_planning_server::public::package_obligations::planning_package_obligations_router(
                    planning_obligations_targets,
                )
                .map_err(|_| "PRIVATE_API_PLANNING_PACKAGE_OBLIGATIONS_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !org_spending_template_targets.is_empty() {
            router = router.merge(
                erpx_organization_server::public::native_spending_template::router_for_holdings(
                    org_spending_template_targets,
                )
                .map_err(|_| "PRIVATE_API_ORGANIZATION_SPENDING_TEMPLATE_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !org_default_pay_targets.is_empty() {
            router = router.merge(
                erpx_organization_server::public::native_default_pay::router_for_holdings(
                    org_default_pay_targets,
                )
                .map_err(|_| "PRIVATE_API_ORGANIZATION_DEFAULT_PAY_CONFIGURATION_INVALID")?,
            );
        }
        if !notification_statement_targets.is_empty() {
            router = router.merge(
                erpx_collaboration_server::public::notification_statement_http::notification_statement_router(
                    notification_statement_targets.clone(),
                )
                .map_err(|_| "PRIVATE_API_NOTIFICATION_STATEMENT_CONFIGURATION_INVALID")?,
            );
        }
        if !notification_statement_companies.is_empty() {
            // One Company may be registered under several Holdings; the
            // Company-keyed route admits each Company exactly once, so pairs
            // are keyed by Company and the first registered target wins.
            let first_pair = notification_statement_companies
                .iter()
                .zip(notification_statement_system_targets.iter())
                .next()
                .map(|(company, target)| (company.as_str().to_owned(), target.clone()));
            let mut by_company: BTreeMap<String, _> = BTreeMap::new();
            for (company, target) in notification_statement_companies
                .into_iter()
                .zip(notification_statement_system_targets.clone().into_iter())
            {
                by_company
                    .entry(company.as_str().to_owned())
                    .or_insert(target);
            }
            let pairs = by_company.into_iter().collect::<Vec<_>>();
            // Test profile: fixtures seed a fresh Company per test after
            // this composition starts (fixtures/expenses/company.ts), so
            // exact per-Company registration can never name it and the
            // route 404s in suite setup. Register only the first Holding's
            // pair: with exactly one pair the owner router falls back to
            // it for unlisted Companies, and the pool-checked backend
            // admits only Companies present in that Holding's pool. Other
            // profiles keep the exact registration below unchanged.
            let pairs = if matches!(config.profile, Profile::Test) {
                let pool = pools
                    .get(1)
                    .cloned()
                    .unwrap_or_else(|| pools[0].clone());
                first_pair
                    .map(|(company, mut target)| {
                        target.backend =
                            Arc::new(TestSystemNotificationBackend { pool: pool.clone() });
                        (company, target)
                    })
                    .into_iter()
                    .collect::<Vec<_>>()
            } else {
                pairs
            };
            router = router.merge(
                erpx_collaboration_server::public::notification_statement_http::system_notification_statement_router(
                    pairs,
                )
                .map_err(|_| "PRIVATE_API_SYSTEM_NOTIFICATION_STATEMENT_CONFIGURATION_INVALID")?,
            );
        }
        // Holding-keyed system statements: legal reminders and beta cleanup
        // resolve their Company from the request and run on that Holding pool.
        router = router.merge(
            erpx_collaboration_server::public::notification_statement_http::holding_notification_statement_router(
                config
                    .holdings
                    .iter()
                    .enumerate()
                    .map(|(i, holding)| {
                        (
                            holding.registration.holding_id.as_str().to_owned(),
                            erpx_collaboration_server::public::notification_statement_http::StatementTarget {
                                host: holding.host.clone(),
                                holding_slug: holding.registration.slug.clone(),
                                origin: format!("https://{}", holding.host),
                                backend: Arc::new(
                                    crate::collaboration::HoldingSystemNotificationBackend::new(
                                        pools[i + 1].clone(),
                                    ),
                                ),
                            },
                        )
                    })
                    .collect(),
            )
            .map_err(|_| "PRIVATE_API_HOLDING_NOTIFICATION_STATEMENT_CONFIGURATION_INVALID")?,
        );
        if !runtime_native_targets.is_empty() {
            router = router.merge(
                erpx_platform_runtime_server::public::native_command_http::native_command_router(
                    runtime_native_targets,
                )
                .map_err(|_| "PRIVATE_API_RUNTIME_NATIVE_CONFIGURATION_INVALID")?,
            );
        }
        if !crm_native_targets.is_empty() {
            router = router.merge(
                erpx_crm_server::public::native_command_http::native_command_router(
                    crm_native_targets,
                )
                .map_err(|_| "PRIVATE_API_CRM_NATIVE_CONFIGURATION_INVALID")?,
            );
        }
        if !inventory_native_targets.is_empty() {
            router = router.merge(
                erpx_inventory_server::public::native_command_http::native_command_router(
                    inventory_native_targets,
                )
                .map_err(|_| "PRIVATE_API_INVENTORY_NATIVE_CONFIGURATION_INVALID")?,
            );
        }
        if !commerce_owner_write_targets.is_empty() {
            router = router
                .merge(
                    erpx_commerce_server::public::owner_write_http::commerce_owner_write_router(
                        commerce_owner_write_targets,
                    )
                    .map_err(|_| "PRIVATE_API_COMMERCE_OWNER_WRITE_CONFIGURATION_INVALID")?,
                )
                .merge(
                    erpx_commerce_server::public::records_request_page_source::commerce_currency_read_router_for_targets(
                        commerce_currency_targets,
                    )
                    .map_err(|_| "PRIVATE_API_COMMERCE_CURRENCY_READ_CONFIGURATION_INVALID")?,
                )
                .merge(
                    erpx_commerce_server::public::wave2_http::commerce_warehouse_save_router(
                        commerce_warehouse_targets,
                    )
                    .map_err(|_| "PRIVATE_API_COMMERCE_WAVE2_CONFIGURATION_INVALID")?,
                );
        }
        if !commerce_receipt_origin_targets.is_empty() {
            router = router.merge(
                erpx_commerce_server::public::quality_receipt_origin_read::quality_receipt_origin_read_router_for_targets(
                    commerce_receipt_origin_targets,
                )
                .map_err(|_| "PRIVATE_API_QUALITY_RECEIPT_ORIGIN_READ_CONFIGURATION_INVALID")?,
            );
        }
        if !commerce_sales_service_products_targets.is_empty() {
            router = router.merge(
                erpx_commerce_server::public::sales_service_products_http::commerce_sales_service_products_http_router(
                    commerce_sales_service_products_targets,
                )
                .map_err(|_| "PRIVATE_API_COMMERCE_SALES_SERVICE_PRODUCTS_CONFIGURATION_INVALID")?,
            );
        }
        if !commerce_posting_setup_targets.is_empty() {
            router = router.merge(
                erpx_commerce_server::public::posting_setup_http::commerce_posting_setup_http_router(
                    commerce_posting_setup_targets,
                )
                .map_err(|_| "PRIVATE_API_COMMERCE_POSTING_SETUP_CONFIGURATION_INVALID")?,
            );
        }
        // System workers address native commands by Company id. Discover each
        // registered Holding's real Companies from its own owner table so the
        // company-keyed routes cover every Holding, not only the finance subset.
        for (i, _) in config.holdings.iter().enumerate() {
            let companies: Vec<String> = sqlx::query_scalar(
                "SELECT id FROM organization_nodes WHERE kind='company' ORDER BY id",
            )
            .fetch_all(pools[i + 1].raw())
            .await
            .map_err(|_| "PRIVATE_API_COMPANY_DISCOVERY_FAILED")?;
            for company in companies {
                people_payroll_native_companies
                    .entry(company.clone())
                    .or_insert_with(|| pools[i + 1].clone());
                records_company_pools
                    .entry(company.clone())
                    .or_insert_with(|| pools[i + 1].clone());
                runtime_company_pools
                    .entry(company)
                    .or_insert_with(|| pools[i + 1].clone());
            }
        }
        if !records_native_targets.is_empty() {
            router = router.merge(
                erpx_records_server::public::native_command_http::native_command_router(
                    records_native_targets,
                )
                .map_err(|_| "PRIVATE_API_RECORDS_NATIVE_CONFIGURATION_INVALID")?,
            );
        }
        if !records_company_pools.is_empty() {
            let records_companies: Vec<String> = records_company_pools.keys().cloned().collect();
            let records_backend = Arc::new(
                crate::records_wave2::RecordsNativeBackend::new(
                    pools.get(1).cloned().unwrap_or_else(|| pools[0].clone()),
                    Arc::new(SharedClock(clock.clone())),
                )
                .with_companies(records_company_pools.clone()),
            );
            router = router.merge(
                crate::records_wave2::records_wave2_company_router(
                    records_companies,
                    records_backend,
                )
                .map_err(|_| "PRIVATE_API_RECORDS_NATIVE_CONFIGURATION_INVALID")?,
            );
        }
        if !procurement_native_targets.is_empty() {
            router = router.merge(
                erpx_procurement_server::public::native_command_http::native_command_router(
                    procurement_native_targets,
                )
                .map_err(|_| "PRIVATE_API_PROCUREMENT_NATIVE_CONFIGURATION_INVALID")?,
            );
        }
        if !procurement_company_pools.is_empty() {
            let procurement_companies: Vec<String> =
                procurement_company_pools.keys().cloned().collect();
            let procurement_backend = Arc::new(
                crate::procurement_wave2::ProcurementNativeBackend::new(
                    pools.get(1).cloned().unwrap_or_else(|| pools[0].clone()),
                    Arc::new(SharedClock(clock.clone())),
                )
                .with_companies(procurement_company_pools.clone()),
            );
            router = router.merge(
                crate::procurement_wave2::procurement_wave2_company_router(
                    procurement_companies,
                    procurement_backend,
                )
                .map_err(|_| "PRIVATE_API_PROCUREMENT_NATIVE_CONFIGURATION_INVALID")?,
            );
        }
        if !agent_pools.is_empty() {
            let quota_backend = Arc::new(crate::agent_wave2::AgentQuotaBackend::new(
                agent_pools.clone(),
            ));
            let targets = agent_quota_targets
                .into_iter()
                .map(|(host, holding_slug, origin)| erpx_agent_server::public::quota_http::AgentQuotaHttpTarget {
                    host,
                    holding_slug,
                    origin,
                    backend: quota_backend.clone(),
                })
                .collect();
            router = router.merge(
                erpx_agent_server::public::quota_http::agent_quota_http_router(targets)
                    .map_err(|_| "PRIVATE_API_AGENT_QUOTA_CONFIGURATION_INVALID")?,
            );
            let owner_backend = Arc::new(crate::agent_wave2::AgentOwnerWriteBackend::new(
                agent_pools.clone(),
                pools[0].clone(),
            ));
            router = router.merge(
                crate::agent_wave2::agent_owner_write_router(owner_backend, agent_owner_targets)
                    .map_err(|_| "PRIVATE_API_AGENT_OWNER_WRITE_CONFIGURATION_INVALID")?,
            );
        }
        if !agent_pools.is_empty() {
            let cursor_backend = Arc::new(
                crate::work_projection_wave2::HomeReadCursorBackend::new(agent_pools.clone()),
            );
            let targets = work_cursor_targets
                .into_iter()
                .map(|(host, holding_slug, origin)| erpx_work_projection_server::public::home_read_cursor_http::HomeReadCursorHttpTarget {
                    host,
                    holding_slug,
                    origin,
                    backend: cursor_backend.clone(),
                })
                .collect();
            router = router.merge(
                erpx_work_projection_server::public::home_read_cursor_http::home_read_cursor_http_router(targets)
                    .map_err(|_| "PRIVATE_API_WORK_CURSOR_CONFIGURATION_INVALID")?,
            );
        }
        // Work calendar commands are owner-wide: mount the command router for
        // every registered Holding, bound to that Holding's own write pool.
        // This is independent of the Company-keyed cursor/agent lanes.
        if !config.holdings.is_empty() {
            let work_pools: std::collections::BTreeMap<String, DatabasePool> = config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| (holding.registration.slug.clone(), pools[i + 1].clone()))
                .collect();
            let work_targets: Vec<(String, String, String, bool)> = config
                .holdings
                .iter()
                .map(|holding| {
                    (
                        holding.host.clone(),
                        holding.registration.slug.clone(),
                        format!("https://{}", holding.host),
                        false,
                    )
                })
                .collect();
            let work_owner_backend = Arc::new(
                crate::work_projection_wave2::WorkProjectionOwnerWriteBackend::with_reads(
                    holding_projections.clone(),
                    work_pools,
                    pools[0].clone(),
                ),
            );
            router = router.merge(
                crate::work_projection_wave2::work_projection_owner_write_router(
                    work_owner_backend,
                    work_targets,
                )
                .map_err(|_| "PRIVATE_API_WORK_OWNER_WRITE_CONFIGURATION_INVALID")?,
            );
        }
        if !executive_evidence_targets.is_empty() {
            router = router.merge(
                erpx_platform_runtime_server::public::executive_evidence::executive_evidence_http_router(
                    executive_evidence_targets,
                )
                .map_err(|_| "PRIVATE_API_EXECUTIVE_EVIDENCE_CONFIGURATION_INVALID")?,
            );
        }
        if !billing_evidence_transfer_targets.is_empty() {
            router = router.merge(
                erpx_billing_server::public::evidence_transfer_http::billing_evidence_transfer_router(
                    billing_evidence_transfer_targets,
                )
                .map_err(|_| "PRIVATE_API_BILLING_EVIDENCE_CONFIGURATION_INVALID")?,
            );
        }
        if !document_derivative_targets.is_empty() {
            router = router.merge(
                erpx_files_server::public::document_derivative::document_derivative_router(
                    document_derivative_targets,
                )
                .map_err(|_| "PRIVATE_API_DOCUMENT_DERIVATIVE_CONFIGURATION_INVALID")?,
            );
        }
        if !commercial_grant_save_targets.is_empty() {
            router = router.merge(
                erpx_commercial_server::public::wave2_http::commercial_grant_save_router(
                    commercial_grant_save_targets,
                )
                .map_err(|_| "PRIVATE_API_COMMERCIAL_WAVE2_CONFIGURATION_INVALID")?,
            );
        }
        if !commercial_owner_write_targets.is_empty() {
            router = router.merge(
                erpx_commercial_server::public::owner_write_http::commercial_owner_write_router(
                    commercial_owner_write_targets,
                )
                .map_err(|_| "PRIVATE_API_COMMERCIAL_OWNER_WRITE_CONFIGURATION_INVALID")?,
            );
        }
        if !commercial_owner_read_targets.is_empty() {
            router = router.merge(
                erpx_commercial_server::public::owner_read_http::commercial_owner_read_router(
                    commercial_owner_read_targets,
                )
                .map_err(|_| "PRIVATE_API_COMMERCIAL_OWNER_READ_CONFIGURATION_INVALID")?,
            );
        }
        if !ecommerce_native_targets.is_empty() {
            router = router.merge(
                erpx_ecommerce_server::public::wave2_http::ecommerce_checkout_wave2_router(
                    ecommerce_native_targets,
                )
                .map_err(|_| "PRIVATE_API_ECOMMERCE_WAVE2_CONFIGURATION_INVALID")?,
            );
        }
        if !marketing_native_targets.is_empty() {
            router = router.merge(
                erpx_marketing_server::public::native_command_http::native_command_router(
                    marketing_native_targets,
                )
                .map_err(|_| "PRIVATE_API_MARKETING_NATIVE_CONFIGURATION_INVALID")?,
            );
        }
        if !marketing_company_pools.is_empty() {
            let marketing_companies: Vec<String> =
                marketing_company_pools.keys().cloned().collect();
            let marketing_backend = Arc::new(
                crate::marketing_wave2_native::MarketingNativeBackend::new(
                    pools.get(1).cloned().unwrap_or_else(|| pools[0].clone()),
                    pools[0].clone(),
                    Arc::new(SharedClock(clock.clone())),
                )
                .with_companies(marketing_company_pools.clone()),
            );
            router = router.merge(
                crate::marketing_wave2_native::marketing_native_company_router(
                    marketing_companies,
                    marketing_backend,
                )
                .map_err(|_| "PRIVATE_API_MARKETING_NATIVE_CONFIGURATION_INVALID")?,
            );
        }
        if !engineering_enrollment_targets.is_empty() {
            router = router.merge(
                erpx_platform_administration_server::public::engineering_enrollment_http::engineering_enrollment_http_router(
                    engineering_enrollment_targets,
                )
                .map_err(|_| "PRIVATE_API_PLATFORM_ADMIN_CONFIGURATION_INVALID")?,
            );
        }
        if !engineering_verification_targets.is_empty() {
            router = router.merge(
                erpx_platform_administration_server::public::native_engineering_verification_read_http::engineering_verification_read_http_router(
                    engineering_verification_targets,
                )
                .map_err(|_| "PRIVATE_API_PLATFORM_ADMIN_CONFIGURATION_INVALID")?,
            );
        }
        if !email_delivery_targets.is_empty() {
            router = router.merge(
                erpx_manage_erpx_server::public::email_delivery_http::email_delivery_http_router(
                    email_delivery_targets,
                )
                .map_err(|_| "PRIVATE_API_MANAGE_ERPX_CONFIGURATION_INVALID")?,
            );
        }
        if !agent_pools.is_empty() {
            let admin_owner_backend = Arc::new(
                crate::platform_administration_wave2::PlatformAdministrationOwnerWriteBackend::new(
                    agent_pools.clone(),
                    pools[0].clone(),
                ),
            );
            router = router.merge(
                crate::platform_administration_wave2::platform_administration_owner_write_router(
                    admin_owner_backend,
                    admin_owner_targets,
                )
                .map_err(|_| "PRIVATE_API_PLATFORM_ADMIN_CONFIGURATION_INVALID")?,
            );
            let manage_owner_backend = Arc::new(
                crate::manage_erpx_wave2::ManageErpxOwnerWriteBackend::new(
                    agent_pools.clone(),
                    pools[0].clone(),
                ),
            );
            router = router.merge(
                crate::manage_erpx_wave2::manage_erpx_owner_write_router(
                    manage_owner_backend,
                    manage_owner_targets,
                )
                .map_err(|_| "PRIVATE_API_MANAGE_ERPX_CONFIGURATION_INVALID")?,
            );
        }
        if !finance_owner_write_pools.is_empty() {
            router = router.merge(
                crate::finance_owner_write::finance_owner_write_companies(
                    pools.get(1).cloned().unwrap_or_else(|| pools[0].clone()),
                    finance_owner_write_pools.clone(),
                )
                .map_err(|_| "PRIVATE_API_FINANCE_OWNER_WRITE_CONFIGURATION_INVALID")?,
            );
        if !pos_owner_write_company_pools.is_empty() {
            router = router.merge(
                crate::pos_owner_writes::pos_owner_write_company_backend_router_with_default(
                    Arc::new(
                        crate::pos_owner_writes::PosOwnerWriteCompanyExecutor::new(
                            pools.get(1).cloned().unwrap_or_else(|| pools[0].clone()),
                        )
                        .with_companies(pos_owner_write_company_pools.clone()),
                    ),
                    pos_owner_write_company_pools
                        .keys()
                        .cloned()
                        .chain(std::iter::once("system".to_owned()))
                        .collect(),
                    matches!(config.profile, Profile::Test),
                )
                .map_err(|_| "PRIVATE_API_POS_OWNER_WRITE_CONFIGURATION_INVALID")?,
            );
        }
        if !organization_owner_write_company_pools.is_empty() {
            router = router.merge(
                crate::organization_owner_write::organization_owner_write_company_backend_router(
                    Arc::new(
                        crate::organization_owner_write::OrganizationOwnerWriteBackendImpl::new(
                            pools.get(1).cloned().unwrap_or_else(|| pools[0].clone()),
                            Arc::new(SharedClock(clock.clone())),
                        ),
                    ),
                    organization_owner_write_company_pools
                        .keys()
                        .cloned()
                        .collect(),
                    matches!(config.profile, Profile::Test),
                )
                .map_err(|_| "PRIVATE_API_ORGANIZATION_OWNER_WRITE_CONFIGURATION_INVALID")?,
            );
        }
        if !organization_native_targets.is_empty() {
            router = router.merge(
                erpx_organization_server::public::organization_owner_write::organization_owner_write_router(
                    organization_native_targets,
                )
                .map_err(|_| "PRIVATE_API_ORGANIZATION_OWNER_WRITE_CONFIGURATION_INVALID")?,
            );
        }
        if !pos_startup_facts_targets.is_empty() {
            router = router.merge(
                erpx_pos_server::public::startup_facts::router_for_holdings(
                    pos_startup_facts_targets,
                )
                .map_err(|_| "PRIVATE_API_POS_STARTUP_FACTS_CONFIGURATION_INVALID")?,
            );
        }
        if !pos_checkout_return_targets.is_empty() {
            router = router.merge(
                erpx_pos_server::public::native_checkout_return::checkout_return_router(
                    pos_checkout_return_targets,
                )
                .map_err(|_| "PRIVATE_API_POS_CHECKOUT_RETURN_CONFIGURATION_INVALID")?,
            );
        }
        if !pos_native_targets.is_empty() {
            router = router.merge(
                erpx_pos_server::public::owner_writes_http::pos_owner_write_router(
                    pos_native_targets,
                )
                .map_err(|_| "PRIVATE_API_POS_OWNER_WRITE_CONFIGURATION_INVALID")?,
            );
        }
        }
        if !company_money_pools.is_empty() {
            // Test profile only: ephemeral fixture Companies are absent from
            // the configured owner map, so resolve them by probing each
            // Holding write pool instead of the first-Holding fallback.
            let search_pools = if matches!(config.profile, Profile::Test) {
                pools
                    .iter()
                    .skip(1)
                    .take(config.holdings.len())
                    .cloned()
                    .collect()
            } else {
                Vec::new()
            };
            router = router.merge(
                crate::company_money::company_money_reads_with_search(
                    pools.get(1).cloned().unwrap_or_else(|| pools[0].clone()),
                    company_money_pools.clone(),
                    search_pools,
                )
                .map_err(|_| "PRIVATE_API_COMPANY_MONEY_CONFIGURATION_INVALID")?,
            );
        }
        if !inventory_company_pools.is_empty() {
            let inventory_companies: Vec<String> =
                inventory_company_pools.keys().cloned().collect();
            let inventory_backend = Arc::new(
                crate::inventory_wave2::InventoryNativeBackend::new(
                    pools.get(1).cloned().unwrap_or_else(|| pools[0].clone()),
                    Arc::new(SharedClock(clock.clone())),
                )
                .with_companies(inventory_company_pools.clone()),
            );
            router = router.merge(
                crate::inventory_wave2::inventory_wave2_company_router(
                    inventory_companies,
                    inventory_backend,
                )
                .map_err(|_| "PRIVATE_API_INVENTORY_NATIVE_CONFIGURATION_INVALID")?,
            );
        }
        if !crm_company_pools.is_empty() {
            let crm_companies: Vec<String> = crm_company_pools.keys().cloned().collect();
            let crm_backend = Arc::new(
                crate::crm_wave2_native::CrmNativeBackend::new(
                    pools.get(1).cloned().unwrap_or_else(|| pools[0].clone()),
                    pools[0].clone(),
                    Arc::new(SharedClock(clock.clone())),
                )
                .with_companies(crm_company_pools.clone()),
            );
            router = router.merge(
                crate::crm_wave2_native::crm_native_company_router(crm_companies, crm_backend)
                    .map_err(|_| "PRIVATE_API_CRM_NATIVE_CONFIGURATION_INVALID")?,
            );
        }
        if !runtime_company_pools.is_empty() {
            let runtime_companies: Vec<String> = runtime_company_pools.keys().cloned().collect();
            let runtime_backend = Arc::new(
                crate::runtime_wave2_native::RuntimeNativeBackend::new(
                    pools.get(1).cloned().unwrap_or_else(|| pools[0].clone()),
                    pools[0].clone(),
                    Arc::new(SharedClock(clock.clone())),
                    runtime_policy.clone(),
                )
                .with_companies(runtime_company_pools.clone()),
            );
            router = router.merge(
                crate::runtime_wave2_native::runtime_native_company_router(
                    runtime_companies,
                    runtime_backend,
                )
                .map_err(|_| "PRIVATE_API_RUNTIME_NATIVE_CONFIGURATION_INVALID")?,
            );
        }
        if !wf1a7_targets.is_empty() || !wf1a7_company_pools.is_empty() {
            let wf1a7_companies: Vec<String> = wf1a7_company_pools.keys().cloned().collect();
            if !wf1a7_targets.is_empty() {
                let mut executor = Wf1a7Executor {
                    pools: wf1a7_company_pools.clone(),
                    default_pool: None,
                };
                if matches!(config.profile, Profile::Test) {
                    executor.default_pool =
                        Some(pools.get(1).cloned().unwrap_or_else(|| pools[0].clone()));
                }
                let executor = Arc::new(executor);
                router = router.merge(
                    crate::collaboration_wf1a7::wf1a7_router(executor, wf1a7_targets).map_err(
                        |_| "PRIVATE_API_COLLABORATION_OWNER_WRITE_CONFIGURATION_INVALID",
                    )?,
                );
            }
            if !wf1a7_companies.is_empty() {
                let mut executor_inner = Wf1a7Executor {
                    pools: wf1a7_company_pools,
                    default_pool: None,
                };
                if matches!(config.profile, Profile::Test) {
                    executor_inner.default_pool =
                        Some(pools.get(1).cloned().unwrap_or_else(|| pools[0].clone()));
                }
                let executor = Arc::new(executor_inner);
                router = router.merge(
                    crate::collaboration_wf1a7::wf1a7_company_router_with_default(
                        executor,
                        wf1a7_companies,
                        matches!(config.profile, Profile::Test),
                    )
                        .map_err(|_| "PRIVATE_API_COLLABORATION_OWNER_WRITE_COMPANY_CONFIGURATION_INVALID")?,
                );
            }
            router = router.merge(
                crate::collaboration_wf1a7::wf1a7_holding_system_router(
                    config
                        .holdings
                        .iter()
                        .enumerate()
                        .map(|(i, holding)| {
                            (
                                holding.registration.holding_id.as_str().to_owned(),
                                pools[i + 1].clone(),
                            )
                        })
                        .collect(),
                ),
            );
        }
        #[cfg(feature = "existing-business")]
        if !collaboration_inbox_targets.is_empty() || !collaboration_inbox_write_targets.is_empty()
        {
            router = router.merge(
                erpx_collaboration_server::public::inbox_http::inbox_router_with_write(
                    collaboration_inbox_targets,
                    collaboration_inbox_write_targets,
                )
                .map_err(|_| "PRIVATE_API_COLLABORATION_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !messaging_targets.is_empty() {
            router = router.merge(
                erpx_collaboration_server::public::messaging_http::messaging_router(
                    messaging_targets,
                )
                .map_err(|_| "PRIVATE_API_COLLABORATION_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !social_targets.is_empty() {
            router = router.merge(
                erpx_collaboration_server::public::social_http::social_router(social_targets)
                    .map_err(|_| "PRIVATE_API_COLLABORATION_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !beta_targets.is_empty() {
            router = router.merge(
                erpx_collaboration_server::public::beta_http::beta_router(beta_targets)
                    .map_err(|_| "PRIVATE_API_COLLABORATION_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !beta_drafts_targets.is_empty() {
            router = router.merge(
                erpx_collaboration_server::public::beta_drafts_http::beta_drafts_router(beta_drafts_targets)
                    .map_err(|_| "PRIVATE_API_COLLABORATION_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !config.holdings.is_empty() {
            let targets = config.holdings.iter().enumerate().map(|(i, holding)| {
                let authorizer = HoldingWorkAuthorizer::new(
                    pools[0].clone(), pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.policy).clone(), clock.clone(), config.holdings_registry.clone(),
                ).map_err(|_| "PRIVATE_API_PLUGIN_AUTHORITY_INVALID")?;
                Ok(((holding.host.clone(), holding.registration.slug.clone()), Arc::new(authorizer)))
            }).collect::<Result<BTreeMap<_, _>, &'static str>>()?;
            let token = std::env::var("ERPX_GITHUB_PLUGIN_TOKEN").ok();
            let catalogue = erpx_commercial_server::public::company_plugins::GithubPluginCatalogue::new(token.as_deref())
                .map_err(|_| "PRIVATE_API_PLUGIN_CATALOGUE_INVALID")?;
            router = router.merge(crate::company_plugins::plugin_router(crate::company_plugins::PluginRouterState {
                targets, catalogue, policy: config.policy.clone(), scopes: Arc::new(FinanceJournalReadScopeHeaders),
            }));
        }
        #[cfg(feature = "existing-business")]
        {
            let entries = config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    let inspector = Arc::new(
                        erpx_identity_access_server::public::work_context::HoldingWorkContextInspector::new(
                            pools[0].clone(),
                            pools[i + 1].clone(),
                            holding.registration.holding_id.clone(),
                            (*config.policy).clone(),
                            clock.clone(),
                            config.holdings_registry.clone(),
                        )
                        .map_err(|_| "PRIVATE_API_SESSION_CONTEXT_INVALID")?,
                    );
                    Ok::<_, &'static str>((
                        holding.host.clone(),
                        holding.registration.slug.clone(),
                        holding.registration.holding_id.as_str().to_owned(),
                        inspector,
                    ))
                })
                .collect::<Result<Vec<_>, &'static str>>()?;
            router = router.merge(
                crate::native_session_context::session_context_router_for_holdings(
                    entries.clone(),
                    config.policy.clone(),
                    Arc::new(FinanceJournalReadScopeHeaders),
                    clock.clone(),
                )
                .map_err(|_| "PRIVATE_API_SESSION_CONTEXT_INVALID")?,
            );
            let identity_targets = entries
                .iter()
                .map(|(host, slug, holding_id, inspector)| {
                    let lease = crate::native_session_context::session_context_lease_for_holdings(
                        vec![(host.clone(), slug.clone(), holding_id.clone(), inspector.clone())],
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                    )
                    .map_err(|_| "PRIVATE_API_IDENTITY_LANE44_INVALID")?;
                    Ok::<_, &'static str>((
                        erpx_identity_access_server::public::native_lane_44::LaneTarget {
                            host: host.clone(),
                            holding_slug: slug.clone(),
                            origin: format!("https://{host}"),
                        },
                        Arc::new(
                            erpx_identity_access_server::public::native_lane_44::PgAssignmentsActiveBackend::new(
                                lease,
                                clock.clone(),
                            ),
                        )
                            as Arc<
                                dyn erpx_identity_access_server::public::native_lane_44::NativeRouteBackend,
                            >,
                    ))
                })
                .collect::<Result<Vec<_>, &'static str>>()?;
            router = router.merge(
                erpx_identity_access_server::public::native_lane_44::router_for_holdings_with_browser_selection(
                    identity_targets,
                    !matches!(config.profile, Profile::Development | Profile::Production),
                )
                .map_err(|_| "PRIVATE_API_IDENTITY_LANE44_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !agent_targets.is_empty() {
            router = router.merge(
                erpx_agent_server::public::governance::agent_governance_command_http_router(agent_targets)
                    .map_err(|_| "PRIVATE_API_AGENT_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !agents_public_read_targets.is_empty() {
            router = router.merge(
                erpx_agent_server::public::agents_public_read::agents_public_read_router(
                    agents_public_read_targets,
                )
                .map_err(|_| "PRIVATE_API_AGENT_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !agent_workspace_targets.is_empty() {
            router = router.merge(
                crate::agent_governance::agent_workspace_router(agent_workspace_targets)
                    .map_err(|_| "PRIVATE_API_AGENT_CONFIGURATION_INVALID")?,
            );
        }
        if !ai_provider_targets.is_empty() {
            router = router.merge(
                erpx_agent_server::public::providers::ai_provider_http_router(ai_provider_targets)
                    .map_err(|_| "PRIVATE_API_AGENT_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        let support_ticket_portal_target_keys: BTreeSet<(String, String)> =
            support_ticket_portal_targets
                .iter()
                .map(|target| (target.host.clone(), target.holding_slug.clone()))
                .collect();
        #[cfg(not(feature = "existing-business"))]
        let support_ticket_portal_target_keys: BTreeSet<(String, String)> = BTreeSet::new();
        #[cfg(feature = "existing-business")]
        if !support_ticket_portal_targets.is_empty() {
            router = router.merge(
                erpx_support_server::public::ticket_portal_http::ticket_portal_http_router(
                    support_ticket_portal_targets,
                )
                .map_err(|_| "PRIVATE_API_SUPPORT_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !support_service_team_targets.is_empty() {
            router = router.merge(
                erpx_support_server::public::service_teams_http::service_teams_http_router(
                    support_service_team_targets,
                )
                .map_err(|_| "PRIVATE_API_SUPPORT_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !support_auxiliary_targets.is_empty() {
            router = router.merge(
                erpx_support_server::public::support_auxiliary_http::support_auxiliary_http_router(
                    support_auxiliary_targets,
                )
                .map_err(|_| "PRIVATE_API_SUPPORT_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !legal_trust_targets.is_empty() {
            router = router.merge(
                erpx_legal_server::public::trust_http::legal_trust_router(legal_trust_targets)
                    .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !legal_retention_targets.is_empty() {
            router = router.merge(
                erpx_legal_server::public::auxiliary::legal_retention_router(
                    legal_retention_targets,
                )
                .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !legal_auxiliary_targets.is_empty() {
            router = router.merge(
                erpx_legal_server::public::auxiliary::legal_auxiliary_router(
                    legal_auxiliary_targets,
                )
                .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !config.holdings.is_empty() {
            router = router.merge(
                erpx_sales_server::public::native_r3_followup_workspace::router_for_holdings(
                    config
                        .holdings
                        .iter()
                        .enumerate()
                        .map(|(i, holding)| {
                            (
                                erpx_sales_server::public::native_r3_followup_workspace::FollowupWorkspacePoolTarget {
                                    host: holding.host.clone(),
                                    holding_slug: holding.registration.slug.clone(),
                                    origin: format!("https://{}", holding.host),
                                },
                                pools[i + 1].clone(),
                            )
                        })
                        .collect(),
                )
                .map_err(|_| "PRIVATE_API_SALES_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !config.holdings.is_empty() {
            router = router.merge(
                erpx_sales_server::public::native_r3_followup_detail::router_for_holdings(
                    config
                        .holdings
                        .iter()
                        .enumerate()
                        .map(|(i, holding)| {
                            (
                                erpx_sales_server::public::native_r3_followup_detail::FollowupDetailPoolTarget {
                                    host: holding.host.clone(),
                                    holding_slug: holding.registration.slug.clone(),
                                    origin: format!("https://{}", holding.host),
                                },
                                pools[i + 1].clone(),
                            )
                        })
                        .collect(),
                )
                .map_err(|_| "PRIVATE_API_SALES_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !legal_portal_targets.is_empty() {
            let predicate = crate::legal_portal_authority::purchase_predicate()
                .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?;
            let portal_pools = config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, h)| (h.registration.holding_id.as_str().to_owned(), pools[i + 1].clone()))
                .collect::<Vec<_>>();
            struct LegalByteStore(Arc<crate::files_object_store::HoldingOriginalStore>);
            impl erpx_legal_server::public::native_r3_legal_portal::PortalByteStore for LegalByteStore {
                fn read_verified<'a>(&'a self, key:&'a str, size:usize, checksum:&'a str, limit:usize) -> erpx_legal_server::public::native_r3_legal_portal::PortalFuture<'a, Vec<u8>> {
                    use erpx_files_server::public::canonical_original::OriginalByteStore as _;
                    Box::pin(async move { self.0.read_verified(key, size, checksum, limit).await })
                }
            }
            let mut legal_byte_entries: Vec<(String, erpx_platform_runtime_server::public::postgres::DatabasePool, Arc<dyn erpx_legal_server::public::native_r3_legal_portal::PortalByteStore>)> = Vec::new();
            for (i, holding) in config.holdings.iter().enumerate() {
                #[cfg(feature = "files-scan-worker")]
                let local = project_files_stores.get(&holding.registration.holding_id).cloned();
                #[cfg(not(feature = "files-scan-worker"))]
                let local = None;
                if let Some(store) = crate::files_object_store::HoldingOriginalStore::from_runtime(&holding.registration.holding_id, &attachment_storage_environment, local, config.profile != Profile::Test).ok().flatten() {
                    legal_byte_entries.push((holding.registration.holding_id.as_str().to_owned(), pools[i + 1].clone(), Arc::new(LegalByteStore(store))));
                }
            }
            struct LegalStageByteStore(Arc<erpx_files_server::public::portal_attachment_commands::LocalPortalAttachmentQuarantineWriter>);
            impl erpx_legal_server::public::native_r3_legal_portal::PortalStageByteStore for LegalStageByteStore {
                fn put_once<'a>(&'a self, key:&'a str, bytes:&'a [u8], media_type:&'a str, checksum:&'a str, now:i64) -> erpx_legal_server::public::native_r3_legal_portal::PortalFuture<'a, erpx_legal_server::public::native_r3_legal_portal::PortalStagePutOutcome> {
                    use erpx_files_server::public::portal_attachment_commands::PortalAttachmentQuarantineWriter as _;
                    Box::pin(async move {
                        Ok(match self.0.put_once(key, bytes, media_type, checksum, now).await? {
                            erpx_files_server::public::portal_attachment_commands::PortalAttachmentPutOutcome::Stored => erpx_legal_server::public::native_r3_legal_portal::PortalStagePutOutcome::Stored,
                            erpx_files_server::public::portal_attachment_commands::PortalAttachmentPutOutcome::AlreadyStored => erpx_legal_server::public::native_r3_legal_portal::PortalStagePutOutcome::AlreadyStored,
                        })
                    })
                }
            }
            let mut legal_stage_entries: Vec<(String, erpx_platform_runtime_server::public::postgres::DatabasePool, Arc<dyn erpx_legal_server::public::native_r3_legal_portal::PortalStageByteStore>)> = Vec::new();
            for (i, holding) in config.holdings.iter().enumerate() {
                if let Some(root) = messaging_files_roots.get(&holding.registration.holding_id) {
                    let writer = Arc::new(erpx_files_server::public::portal_attachment_commands::LocalPortalAttachmentQuarantineWriter::new(erpx_files_server::public::field_visit_upload::LocalFieldQuarantineWriter::open(root, 2).map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?));
                    legal_stage_entries.push((holding.registration.holding_id.as_str().to_owned(), pools[i + 1].clone(), Arc::new(LegalStageByteStore(writer))));
                }
            }
            let legal_enroll_secret: Vec<u8> = std::env::var("BETTER_AUTH_SECRET")
                .unwrap_or_default()
                .into_bytes();
            let legal_enroll_holdings: Vec<(String, String)> = config
                .holdings
                .iter()
                .map(|holding| {
                    (
                        holding.registration.holding_id.as_str().to_owned(),
                        holding.registration.slug.clone(),
                    )
                })
                .collect();
            let legal_enroll_account_holdings: Vec<(
                String,
                String,
                erpx_platform_runtime_server::public::postgres::DatabasePool,
            )> = config
                .holdings
                .iter()
                .enumerate()
                .map(|(index, holding)| {
                    (
                        holding.registration.holding_id.as_str().to_owned(),
                        holding.registration.slug.clone(),
                        pools[index + 1].clone(),
                    )
                })
                .collect();
            struct LegalEnrollEmailTransportAdapter(
                Box<dyn erpx_customer_authority_server::public::portal_invitation_delivery::PortalInvitationEmailPort>,
            );
            impl erpx_legal_server::public::native_r3_legal_portal_enroll_ports::LegalEnrollEmailTransport
                for LegalEnrollEmailTransportAdapter
            {
                fn deliver<'a>(
                    &'a self,
                    message: erpx_legal_server::public::native_r3_legal_portal_enroll_ports::LegalEnrollEmailMessage,
                ) -> erpx_legal_server::public::native_r3_legal_portal::PortalFuture<'a, ()> {
                    Box::pin(async move {
                        self.0
                            .send(
                                erpx_customer_authority_server::public::portal_invitation_delivery::PortalEmail {
                                    delivery_key: message.delivery_key,
                                    recipient: message.recipient,
                                    subject: message.subject,
                                    text: message.text,
                                },
                            )
                            .await
                    })
                }
            }
            let legal_enroll_resend_key = std::env::var("RESEND_API_KEY").ok();
            let legal_enroll_resend_from = std::env::var("RESEND_FROM").ok();
            let legal_enroll_sandbox_requested =
                std::env::var("ERPX_EMAIL_ADAPTER").ok().as_deref() == Some("sandbox");
            let legal_enroll_sandbox: Option<Arc<dyn erpx_legal_server::public::native_r3_legal_portal_enroll_ports::LegalEnrollEmailTransport>> =
                if legal_enroll_sandbox_requested {
                    Some(Arc::new(LegalEnrollEmailTransportAdapter(Box::new(
                        erpx_customer_authority_server::public::portal_invitation_delivery::SandboxPortalInvitationEmail::new(
                            Some(pools[0].clone()),
                            std::env::var("BETTER_AUTH_SECRET").ok(),
                            std::env::var("ERPX_ENVIRONMENT").ok().as_deref() == Some("production"),
                        ),
                    ))))
                } else {
                    None
                };
            let legal_enroll_live: Option<Arc<dyn erpx_legal_server::public::native_r3_legal_portal_enroll_ports::LegalEnrollEmailTransport>> =
                match (
                    legal_enroll_resend_from.clone(),
                    legal_enroll_resend_key.clone(),
                ) {
                    (Some(from), Some(key))
                        if erpx_legal_server::public::native_r3_legal_portal_enroll_ports::resend_pair_configured(Some(key.as_str()), Some(from.as_str())) =>
                    {
                        match erpx_customer_authority_server::public::portal_invitation_delivery::ResendPortalInvitationEmail::new(from, key) {
                            Ok(port) => Some(Arc::new(LegalEnrollEmailTransportAdapter(Box::new(port)))),
                            Err(_) => None,
                        }
                    }
                    _ => None,
                };
            let legal_enroll_email =
                erpx_legal_server::public::native_r3_legal_portal_enroll_ports::email_port(
                    legal_enroll_sandbox_requested,
                    legal_enroll_sandbox,
                    legal_enroll_live,
                );
            let legal_enroll_keys = Arc::new(
                erpx_legal_server::public::native_r3_legal_portal_enroll::PortalEnrollPoolKeys::new(),
            );
            let legal_enroll_verifier = erpx_legal_server::public::native_r3_legal_portal_enroll_ports::Hs256PortalEnrollTokenVerify::new(
                legal_enroll_secret.clone(),
                clock.clone(),
            )
            .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?;
            let legal_enroll_resolver = erpx_legal_server::public::native_r3_legal_portal_enroll_ports::StaticPortalEnrollHoldingResolve::new(
                legal_enroll_holdings,
            )
            .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?;
            let legal_enroll_access = erpx_legal_server::public::native_r3_legal_portal_enroll::PgPortalEnrollAccess::with_predicate(
                portal_pools.clone(),
                Arc::new(legal_enroll_verifier),
                Arc::new(legal_enroll_resolver),
                clock.clone(),
                legal_enroll_keys.clone(),
                erpx_legal_server::public::native_r3_legal_portal_enroll_ports::enroll_email_configured(
                    legal_enroll_resend_key.as_deref(),
                    legal_enroll_resend_from.as_deref(),
                ),
                predicate.clone(),
            )
            .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?;
            let legal_enroll_attempt = erpx_legal_server::public::native_r3_legal_portal_enroll::PgPortalEnrollAttempt::new(
                portal_pools.clone(),
                legal_enroll_keys.clone(),
            )
            .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?;
            let legal_enroll_account = erpx_legal_server::public::native_r3_legal_portal_enroll_ports::PoolLegalEnrollAccount::new(
                credentials.clone(),
                legal_enroll_secret.clone(),
                clock.clone(),
                legal_enroll_account_holdings,
            )
            .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?;
            router = router.merge(
                erpx_legal_server::public::native_r3_legal_portal::enroll_router(
                    erpx_legal_server::public::native_r3_legal_portal::PortalEnrollConfig {
                        account_origin: Some(config.policy.account_origin.clone()),
                        public_origin: config.policy.account_origin.clone(),
                    },
                    erpx_legal_server::public::native_r3_legal_portal_enroll::portal_enroll_ports(
                        legal_enroll_access,
                        legal_enroll_attempt,
                        Arc::new(legal_enroll_account),
                        Arc::new(legal_enroll_email),
                    ),
                )
                .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
            );
            let legal_portal_authority: Arc<dyn erpx_legal_server::public::native_r3_legal_portal::PortalAuthority> =
                Arc::new(crate::legal_portal_authority::LegalPortalAuthority::new(
                    pools[0].clone(),
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    clock.clone(),
                ));
            let legal_portal_continue_targets = legal_portal_targets.clone();
            let legal_portal_continue_source = Arc::new(
                erpx_legal_server::public::native_r3_legal_portal_enroll::PgPortalEnrollmentRecheck::with_predicate(
                    portal_pools.clone(),
                    predicate.clone(),
                )
                .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
            );
            let legal_portal_page_source = Arc::new(
                erpx_legal_server::public::native_r3_legal_portal_enroll::PgPortalEnrollmentRecheck::with_predicate(
                    portal_pools.clone(),
                    predicate.clone(),
                )
                .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
            );
            router = router.merge(
                erpx_legal_server::public::native_r3_legal_portal::router_with_snapshot(
                    legal_portal_targets,
                    predicate,
                    legal_portal_authority.clone(),
                    Arc::new(
                        erpx_legal_server::public::native_r3_legal_portal::PgPortalSource::for_holdings(
                            portal_pools.clone(),
                        )
                        .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
                    ),
                    Arc::new(
                        erpx_legal_server::public::native_r3_legal_portal::PgPortalPreferences::new(
                            pools[0].clone(),
                            clock.clone(),
                            Arc::new(
                                crate::legal_portal_preferences::LegalPortalPreferences,
                            ),
                        ),
                    ),
                    Arc::new(
                        erpx_legal_server::public::native_r3_legal_portal::PgPortalDetailSource::for_holdings(
                            portal_pools.clone(),
                        )
                        .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
                    ),
                    Arc::new(
                        erpx_legal_server::public::native_r3_legal_portal::PgPortalDetailAudit::for_holdings(
                            portal_pools.clone(),
                            clock.clone(),
                            Arc::new(crate::legal_portal_authority::LegalPortalIdentifiers),
                        )
                        .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
                    ),
                    Arc::new(
                        erpx_legal_server::public::native_r3_legal_portal::PgPortalSnapshotSource::for_holdings(portal_pools.clone(), pools[0].clone(), clock.clone(), Arc::new(crate::legal_portal_authority::LegalPortalIdentifiers), None)
                            .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
                    ),
                    Arc::new(erpx_legal_server::public::native_r3_legal_portal::PgPortalPurchasePorts::new(
                        std::env::var("ERPX_LEGAL_PACKAGE_ENFORCEMENT").ok(),
                        Some(if config.environment() == "development" { "local".to_owned() } else { config.environment().to_owned() }),
                        config.environment() == "production",
                    )),
                    erpx_legal_server::public::native_r3_legal_portal::PortalActionPorts {
                        download_source: Some(Arc::new(
                            erpx_legal_server::public::native_r3_legal_portal::PgPortalDownloadSource::for_holdings(portal_pools.clone())
                                .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
                        )),
                        file_bytes: if legal_byte_entries.is_empty() { None } else {
                            Some(Arc::new(
                                erpx_legal_server::public::native_r3_legal_portal::PgPortalFileBytes::for_holdings(legal_byte_entries, clock.clone(), Arc::new(crate::legal_portal_authority::LegalPortalIdentifiers))
                                    .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
                            ) as Arc<dyn erpx_legal_server::public::native_r3_legal_portal::PortalFileBytes>)
                        },
                        download_audit: Some(Arc::new(
                            erpx_legal_server::public::native_r3_legal_portal::PgPortalDownloadAudit::for_holdings(portal_pools.clone(), clock.clone(), Arc::new(crate::legal_portal_authority::LegalPortalIdentifiers))
                                .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
                        )),
                        command_store: Some(Arc::new(
                            erpx_legal_server::public::native_r3_legal_portal::PgPortalCommandStore::for_holdings(portal_pools.clone(), clock.clone())
                                .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
                        )),
                        upload_stage: if legal_stage_entries.is_empty() { None } else {
                            Some(Arc::new(
                                erpx_legal_server::public::native_r3_legal_portal::PgPortalUploadStage::for_holdings(legal_stage_entries, clock.clone(), Arc::new(crate::legal_portal_authority::LegalPortalIdentifiers), Arc::new(erpx_legal_server::public::native_r3_legal_portal::UnavailablePortalScanNow))
                                    .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
                            ) as Arc<dyn erpx_legal_server::public::native_r3_legal_portal::PortalUploadStage>)
                        },
                        upload_store: Some(Arc::new(
                            erpx_legal_server::public::native_r3_legal_portal::PgPortalUploadStore::for_holdings(portal_pools.clone(), clock.clone())
                                .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
                        )),
                        upload_recovery: Some(Arc::new(
                            erpx_legal_server::public::native_r3_legal_portal::PgPortalUploadRecoverySource::for_holdings(portal_pools)
                                .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
                        )),
                        identifiers: Some(Arc::new(crate::legal_portal_authority::LegalPortalIdentifiers)),
                    },
                )
                .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
            );
            router = router.merge(
                erpx_legal_server::public::native_r3_legal_portal::continue_router(
                    legal_portal_continue_targets,
                    legal_portal_authority,
                    legal_portal_continue_source,
                )
                .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
            );
            let legal_portal_product_origin = config
                .policy
                .products
                .iter()
                .find(|product| product.audience == "legal-portal")
                .map(|product| product.origin.clone());
            // REPORT §4C branch gate: holding-routed deployments
            // take the mapped holding-UI handoff branch. Confirm
            // at smoke before pinning; see REPORT §8 step 6.
            let legal_continuation_handoff: Arc<
                dyn erpx_legal_server::public::legal_enrollment_continuation::ContinuationHandoff,
            > = Arc::new(
                erpx_legal_server::public::legal_enrollment_continuation::ProductOriginHandoff::new(
                    legal_portal_product_origin,
                ),
            );
            router = router.merge(
                erpx_legal_server::public::legal_enrollment_continuation::continuation_page_router(
                    erpx_legal_server::public::legal_enrollment_continuation::ContinuationPageConfig {
                        account_origin: config.policy.account_origin.clone(),
                    },
                    Arc::new(crate::legal_portal_authority::LegalContinuationAuthority::new(
                        pools[0].clone(),
                        config.policy.clone(),
                        config.holdings_registry.clone(),
                        clock.clone(),
                    )),
                    legal_continuation_handoff,
                    legal_portal_page_source,
                )
                .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        let mut cust360_attachments_mounted = false;
        #[cfg(feature = "existing-business")]
        if !config.holdings.is_empty() {
            let cust360_environment = erpx_files_server::public::attachment_create_set::AttachmentCreateSetEnvironment {
                v2_enabled: erpx_files_server::public::attachment_features::attachments_v2_enabled(),
                v2_read_only: erpx_files_server::public::attachment_features::attachments_v2_read_only(),
                uploads_frozen: erpx_files_server::public::attachment_features::attachment_uploads_frozen(),
            };
            let mut cust360_targets = Vec::new();
            for (i, holding) in config.holdings.iter().enumerate() {
                let Some(root) = messaging_files_roots.get(&holding.registration.holding_id) else { continue; };
                let commands = crate::cust360_bind::portal_commands(pools[i + 1].raw().clone(), root, holding.registration.holding_id.as_str(), cust360_environment)
                    .map_err(|_| "PRIVATE_API_CUST360_CONFIGURATION_INVALID")?;
                let repository = Arc::new(erpx_customer_360_server::public::customer_portal_attachments_http::PgPortalAttachmentRepository::new(pools[i + 1].raw().clone()));
                let files = Arc::new(erpx_customer_360_server::public::customer_portal_attachments_http::ObjectReaderPortalAttachmentFiles::new(crate::cust360_bind::LocalPortalObjectReader::new(root.clone())));
                cust360_targets.push(erpx_customer_360_server::public::customer_portal_attachments_http::CustomerPortalAttachmentsTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: Arc::new(erpx_customer_360_server::public::customer_portal_attachments_http::PgCustomerPortalAttachmentsBackend::new_with_header_session(repository, files).with_commands(Arc::new(commands))),
                });
            }
            if !cust360_targets.is_empty() {
                cust360_attachments_mounted = true;
                router = router.merge(erpx_customer_360_server::public::customer_portal_attachments_http::customer_portal_attachments_http_router(cust360_targets).map_err(|_| "PRIVATE_API_CUST360_CONFIGURATION_INVALID")?);
            }
        }
        #[cfg(feature = "existing-business")]
        if !config.holdings.is_empty() {
            let mut posting_prereq_targets = Vec::new();
            for (i, holding) in config.holdings.iter().enumerate() {
                let authorizer = Arc::new(HoldingWorkAuthorizer::new(pools[0].clone(), pools[i + 1].clone(), holding.registration.holding_id.clone(), (*config.policy).clone(), clock.clone(), config.holdings_registry.clone()).map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?);
                let backend = Arc::new(erpx_finance_server::public::native_r3_posting_prereq::PgPostingPrereqBackend::for_holdings(vec![(holding.registration.slug.clone(), pools[i + 1].clone())], pools[0].clone(), clock.clone(), Arc::new(crate::posting_prereq_bind::PostingPrereqSessionAdapter::new(authorizer, config.policy.clone())), Arc::new(crate::posting_prereq_bind::PostingPrereqPurchaseAdapter::new(holding.registration.holding_id.clone()))).map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?);
                posting_prereq_targets.push(erpx_finance_server::public::native_r3_posting_prereq::PostingPrereqHttpTarget { host: holding.host.clone(), holding_slug: holding.registration.slug.clone(), origin: format!("https://{}", holding.host), backend });
            }
            router = router.merge(erpx_finance_server::public::native_r3_posting_prereq::posting_prerequisites_router(posting_prereq_targets).map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?);
        }
        #[cfg(feature = "existing-business")]
        if !config.holdings.is_empty() {
            let mut manufacturing_posting_prereq_targets = Vec::new();
            for (i, holding) in config.holdings.iter().enumerate() {
                let authorizer = Arc::new(HoldingWorkAuthorizer::new(pools[0].clone(), pools[i + 1].clone(), holding.registration.holding_id.clone(), (*config.policy).clone(), clock.clone(), config.holdings_registry.clone()).map_err(|_| "PRIVATE_API_MANUFACTURING_CONFIGURATION_INVALID")?);
                manufacturing_posting_prereq_targets.push(erpx_manufacturing_server::public::native_r3_posting_prereq::PrereqHttpTarget { host: holding.host.clone(), holding_slug: holding.registration.slug.clone(), backend: crate::manufacturing_posting_prereq::manufacturing_posting_prereq_backend(pools[i + 1].clone(), clock.clone(), authorizer, config.policy.clone(), holding.registration.holding_id.clone()) });
            }
            router = router.merge(erpx_manufacturing_server::public::native_r3_posting_prereq::prerequisites_router(manufacturing_posting_prereq_targets).map_err(|_| "PRIVATE_API_MANUFACTURING_CONFIGURATION_INVALID")?);
        }
        #[cfg(feature = "existing-business")]
        if !config.holdings.is_empty() {
            let mut manufacturing_posting_setup_targets = Vec::new();
            for (i, holding) in config.holdings.iter().enumerate() {
                let authorizer = Arc::new(HoldingWorkAuthorizer::new(pools[0].clone(), pools[i + 1].clone(), holding.registration.holding_id.clone(), (*config.policy).clone(), clock.clone(), config.holdings_registry.clone()).map_err(|_| "PRIVATE_API_MANUFACTURING_CONFIGURATION_INVALID")?);
                manufacturing_posting_setup_targets.push(erpx_manufacturing_server::public::native_r3_posting_setup::PostingSetupHttpTarget { host: holding.host.clone(), holding_slug: holding.registration.slug.clone(), origin: format!("https://{}", holding.host), backend: crate::manufacturing_posting_setup::manufacturing_posting_setup_backend(pools[i + 1].clone(), clock.clone(), authorizer, config.policy.clone(), holding.registration.holding_id.clone()) });
            }
            router = router.merge(erpx_manufacturing_server::public::native_r3_posting_setup::posting_setup_router(manufacturing_posting_setup_targets).map_err(|_| "PRIVATE_API_MANUFACTURING_POSTING_SETUP_CONFIGURATION_INVALID")?);
        }
        #[cfg(feature = "existing-business")]
        if !config.holdings.is_empty() {
            let push_seal: Option<
                Arc<dyn erpx_collaboration_server::public::push_session_backend::PushSealPort>,
            > = match std::env::var("ERPX_PUSH_DATA_KEY") {
                Ok(key) if !key.is_empty() => Some(
                    Arc::new(
                        erpx_collaboration_server::public::push_session_backend::ProviderPushSealPort::new(
                            &key,
                        )
                        .map_err(|_| "PRIVATE_API_PUSH_CONFIGURATION_INVALID")?,
                    ) as Arc<
                        dyn erpx_collaboration_server::public::push_session_backend::PushSealPort,
                    >,
                ),
                _ => None,
            };
            let push_hosts: Vec<String> = config
                .holdings
                .iter()
                .map(|holding| holding.host.clone())
                .collect();
            let push_slugs: Vec<String> = config
                .holdings
                .iter()
                .map(|holding| holding.registration.slug.clone())
                .collect();
            let push_landing: Arc<
                dyn erpx_collaboration_server::public::push_session_backend::PushLandingPort,
            > = Arc::new(
                erpx_collaboration_server::public::push_session_backend::RoutePushLandingPort::new(
                    &push_hosts,
                    &push_slugs,
                    &[],
                    false,
                    Arc::new(
                        erpx_collaboration_server::public::push_session_backend::UnavailablePushFrontCompanyPort,
                    ),
                )
                .map_err(|_| "PRIVATE_API_PUSH_CONFIGURATION_INVALID")?,
            );
            let mut push_targets = Vec::new();
            for (i, holding) in config.holdings.iter().enumerate() {
                let authorizer = Arc::new(
                    HoldingWorkAuthorizer::new(
                        pools[0].clone(),
                        pools[i + 1].clone(),
                        holding.registration.holding_id.clone(),
                        (*config.policy).clone(),
                        clock.clone(),
                        config.holdings_registry.clone(),
                    )
                    .map_err(|_| "PRIVATE_API_PUSH_CONFIGURATION_INVALID")?,
                );
                let actors = Arc::new(
                    erpx_collaboration_server::public::push_session_backend::SessionPushActorPort::new(
                        Arc::new(
                            erpx_collaboration_server::public::push_session_backend::HoldingPushIdentityPort::new(
                                authorizer,
                                (*config.policy).clone(),
                            ),
                        ),
                        &holding.host,
                        &holding.registration.slug,
                        None,
                        "collaboration.push.preferences",
                    )
                    .map_err(|_| "PRIVATE_API_PUSH_CONFIGURATION_INVALID")?,
                );
                push_targets.push(
                    erpx_collaboration_server::public::push_session_http::PushSessionHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        origin: format!("https://{}", holding.host),
                        backend: Arc::new(
                            erpx_collaboration_server::public::push_session_backend::LocalPushSessionBackend::new(
                                pools[i + 1].clone(),
                                actors,
                                push_landing.clone(),
                                push_seal.clone(),
                                Arc::new(
                                    erpx_collaboration_server::public::push_session_backend::UnavailablePushPreferenceAuthority,
                                ),
                                Arc::new(SharedClock(clock.clone())),
                                Arc::new(
                                    erpx_collaboration_server::public::push_session_backend::AtomicPushIdPort::default(),
                                ),
                            ),
                        ),
                    },
                );
            }
            router = router.merge(
                erpx_collaboration_server::public::push_session_http::push_session_router(
                    push_targets,
                )
                .map_err(|_| "PRIVATE_API_PUSH_CONFIGURATION_INVALID")?,
            );
        }
        if !legal_targets.is_empty() {
            router = router.merge(
                erpx_legal_server::public::legal_records::legal_router(legal_targets)
                    .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?,
            );
        }
        if !pms_targets.is_empty() {
            router = router.merge(
                erpx_pms_server::public::pms_http::pms_http_router(pms_targets)
                    .map_err(|_| "PRIVATE_API_PMS_CONFIGURATION_INVALID")?,
            );
        }
        if !pms_public_booking_targets.is_empty() {
            router = router.merge(
                erpx_pms_server::public::public_booking_http::public_booking_router(
                    pms_public_booking_targets,
                )
                .map_err(|_| "PRIVATE_API_PMS_PUBLIC_BOOKING_CONFIGURATION_INVALID")?
                .layer(axum::middleware::map_response(
                    canonical_public_booking_response,
                )),
            );
        }
        if !pms_payment_status_targets.is_empty() {
            router = router.merge(
                erpx_pms_server::public::payment_status::pms_payment_status_router(
                    pms_payment_status_targets,
                )
                .map_err(|_| "PRIVATE_API_PMS_PAYMENT_STATUS_CONFIGURATION_INVALID")?,
            );
        }
        if !pms_stay_room_targets.is_empty() {
            router = router.merge(
                erpx_pms_server::public::stay_room::pms_stay_room_router(pms_stay_room_targets)
                    .map_err(|_| "PRIVATE_API_PMS_CONFIGURATION_INVALID")?,
            );
        }
        if !pms_room_command_targets.is_empty() {
            router = router.merge(
                erpx_pms_server::public::room_command::pms_room_command_router(
                    pms_room_command_targets,
                )
                .map_err(|_| "PRIVATE_API_PMS_CONFIGURATION_INVALID")?,
            );
        }
        if !pms_report_targets.is_empty() {
            router = router.merge(
                erpx_pms_server::public::report::pms_report_router(pms_report_targets)
                    .map_err(|_| "PRIVATE_API_PMS_CONFIGURATION_INVALID")?,
            );
        }
        if !routine_targets.is_empty() {
            router = router.merge(
                erpx_operations_server::public::routine_commands_http::routine_commands_router(
                    routine_targets,
                )
                .map_err(|_| "PRIVATE_API_OPERATIONS_ROUTINES_CONFIGURATION_INVALID")?,
            );
        }
        if !pms_reservation_targets.is_empty() {
            router = router.merge(
                erpx_pms_server::public::reservation::pms_reservation_router(
                    pms_reservation_targets,
                )
                .map_err(|_| "PRIVATE_API_PMS_CONFIGURATION_INVALID")?,
            );
        }
        if !pms_guest_account_targets.is_empty() {
            router = router.merge(
                erpx_pms_server::public::guest_account::pms_guest_account_router(
                    pms_guest_account_targets,
                )
                .map_err(|_| "PRIVATE_API_PMS_CONFIGURATION_INVALID")?,
            );
        }
        if !benefits_targets.is_empty() {
            router = router.merge(
                erpx_benefits_server::public::workspace_http::benefits_workspace_http_router(
                    benefits_targets,
                )
                .map_err(|_| "PRIVATE_API_BENEFITS_CONFIGURATION_INVALID")?,
            );
        }
        if !benefits_command_targets.is_empty() {
            router = router.merge(
                erpx_benefits_server::public::command_http::benefits_command_http_router(
                    benefits_command_targets,
                )
                .map_err(|_| "PRIVATE_API_BENEFITS_COMMAND_CONFIGURATION_INVALID")?,
            );
        }
        if !benefits_evidence_targets.is_empty() {
            router = router.merge(
                erpx_benefits_server::public::executive_evidence::benefits_executive_evidence_http_router(
                    benefits_evidence_targets,
                )
                .map_err(|_| "PRIVATE_API_BENEFITS_EVIDENCE_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !maintenance_targets.is_empty() {
            router = router.merge(
                erpx_maintenance_server::public::http::maintenance_router(maintenance_targets)
                    .map_err(|_| "PRIVATE_API_MAINTENANCE_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !planning_evidence_targets.is_empty() {
            router = router.merge(
                erpx_planning_server::public::evidence::planning_evidence_router(
                    planning_evidence_targets,
                )
                .map_err(|_| "PRIVATE_API_PLANNING_EVIDENCE_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !bom_targets.is_empty() {
            router = router.merge(
                erpx_manufacturing_server::public::bom_http::bom_router(bom_targets)
                    .map_err(|_| "PRIVATE_API_MANUFACTURING_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !specification_targets.is_empty() {
            router = router.merge(
                erpx_manufacturing_server::public::specification::specification_router(
                    specification_targets,
                )
                .map_err(|_| "PRIVATE_API_MANUFACTURING_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !manufacturing_order_targets.is_empty() {
            router = router.merge(
                manufacturing_order_http_router(
                    config.policy.clone(),
                    Arc::new(FieldServiceReadScopeHeaders),
                    manufacturing_order_targets,
                )
                .map_err(|_| "PRIVATE_API_MANUFACTURING_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !manufacturing_profile_targets.is_empty() {
            router = router.merge(
                erpx_manufacturing_server::public::accounting_profile_wave3_http::accounting_profile_wave3_http_router(
                    manufacturing_profile_targets,
                )
                .map_err(|_| "PRIVATE_API_MANUFACTURING_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !manufacturing_owner_write_targets.is_empty() {
            router = router.merge(
                erpx_manufacturing_server::public::owner_write_wave3_http::manufacturing_owner_write_router(
                    manufacturing_owner_write_targets,
                )
                .map_err(|_| "PRIVATE_API_MANUFACTURING_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !manufacturing_read_targets.is_empty() {
            router = router.merge(
                crate::manufacturing_read::manufacturing_read_all_composed_router(
                    manufacturing_read_targets,
                )
                .map_err(|_| "PRIVATE_API_MANUFACTURING_READ_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !marketing_read_targets.is_empty() {
            router = router.merge(
                crate::marketing_read::marketing_read_all_composed_router(marketing_read_targets)
                    .map_err(|_| "PRIVATE_API_MARKETING_READ_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !assets_read_targets.is_empty() {
            router = router.merge(
                crate::assets_read::assets_read_all_composed_router(assets_read_targets)
                    .map_err(|_| "PRIVATE_API_ASSETS_READ_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !legal_read_targets.is_empty() {
            router = router.merge(
                crate::legal_read::legal_read_all_composed_router(legal_read_targets)
                    .map_err(|_| "PRIVATE_API_LEGAL_READ_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !planning_targets.is_empty() {
            router = router.merge(
                erpx_planning_server::public::planning_http::planning_router(planning_targets)
                    .map_err(|_| "PRIVATE_API_MANUFACTURING_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !planning_command_targets.is_empty() {
            router = router.merge(
                erpx_planning_server::public::planning_command_http::planning_command_router(
                    planning_command_targets,
                )
                .map_err(|_| "PRIVATE_API_MANUFACTURING_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !marketing_targets.is_empty() {
            router = router.merge(
                erpx_marketing_server::public::campaign_attribution_http::marketing_campaign_http_router(marketing_targets)
                    .map_err(|_| "PRIVATE_API_MARKETING_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !marketing_lead_targets.is_empty() {
            router = router.merge(
                erpx_marketing_server::public::lead_candidate_http::marketing_lead_http_router(
                    marketing_lead_targets,
                )
                .map_err(|_| "PRIVATE_API_MARKETING_LEAD_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !marketing_lead_command_targets.is_empty() {
            router = router.merge(
                erpx_marketing_server::public::lead_candidate_command_http::marketing_lead_command_http_router(marketing_lead_command_targets)
                    .map_err(|_| "PRIVATE_API_MARKETING_COMMAND_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !marketing_route_command_targets.is_empty() {
            router = router.merge(
                erpx_marketing_server::public::marketing_route_command_http::marketing_route_command_http_router(
                    marketing_route_command_targets,
                )
                .map_err(|_| "PRIVATE_API_MARKETING_ROUTE_COMMAND_ROUTER_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !marketing_public_targets.is_empty() {
            router = router.merge(
                erpx_marketing_server::public::public_submission::router(marketing_public_targets)
                    .map_err(|_| "PRIVATE_API_MARKETING_PUBLIC_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !marketing_public_presentation_targets.is_empty() {
            router = router.merge(
                erpx_marketing_server::public::public_presentation::router(
                    marketing_public_presentation_targets,
                )
                .map_err(|_| "PRIVATE_API_MARKETING_PUBLIC_PRESENTATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        #[cfg(feature = "existing-business")]
        if !talent_lifecycle_targets.is_empty() {
            router = router.merge(
                erpx_talent_server::public::talent_http::talent_lifecycle_http_router(
                    talent_lifecycle_targets,
                )
                .map_err(|_| "PRIVATE_API_TALENT_CONFIGURATION_INVALID")?,
            );
        }
        if !talent_targets.is_empty() {
            router = router.merge(
                erpx_talent_server::public::requisition_http::talent_requisition_http_router(
                    talent_targets,
                )
                .map_err(|_| "PRIVATE_API_TALENT_CONFIGURATION_INVALID")?,
            );
        }
        // Talent owner-read execution (W1 allow-list, r10w36).
        router = router.merge(
            erpx_talent_server::public::native_talent_owner_read::router_for_holdings(
                config
                    .holdings
                    .iter()
                    .enumerate()
                    .map(|(i, holding)| {
                        (
                            erpx_talent_server::public::native_talent_owner_read::TalentOwnerReadTarget {
                                host: holding.host.clone(),
                                holding_slug: holding.registration.slug.clone(),
                            },
                            pools[i + 1].clone(),
                        )
                    })
                    .collect(),
            )
            .map_err(|_| "PRIVATE_API_TALENT_OWNER_READ_INVALID")?,
        );
        #[cfg(feature = "existing-business")]
        if !talent_dispatcher_targets.is_empty() {
            router = router.merge(
                erpx_talent_server::public::talent_dispatcher_http::talent_dispatcher_http_router(
                    talent_dispatcher_targets,
                )
                .map_err(|_| "PRIVATE_API_TALENT_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        #[cfg(feature = "existing-business")]
        if !sales_cancellation_targets.is_empty() {
            router = router.merge(
                erpx_sales_server::public::sales_order_cancellation_http::sales_order_cancellation_router(
                    sales_cancellation_targets,
                )
                .map_err(|_| "PRIVATE_API_SALES_CONFIGURATION_INVALID")?,
            );
        }
        if !sales_documents_targets.is_empty() {
            router = router.merge(
                erpx_sales_server::public::sales_documents_http::sales_documents_router(
                    sales_documents_targets,
                )
                .map_err(|_| "PRIVATE_API_SALES_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !sales_price_lists_targets.is_empty() {
            router = router.merge(
                erpx_sales_server::public::sales_price_lists_http::sales_price_lists_router(
                    sales_price_lists_targets,
                )
                .map_err(|_| "PRIVATE_API_SALES_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !portal_support_targets.is_empty() {
            router = router.merge(
                crate::portal_support_commands::router(portal_support_targets)
                    .map_err(|_| "PRIVATE_API_SALES_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !portal_support_customer_targets.is_empty() {
            router = router.merge(
                crate::portal_support_commands::customer_router(portal_support_customer_targets)
                    .map_err(|_| "PRIVATE_API_SALES_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !portal_thread_targets.is_empty() {
            router = router.merge(
                erpx_customer_authority_server::public::portal_support_threads::portal_support_threads_router(
                    portal_thread_targets,
                )
                .map_err(|_| "PRIVATE_API_PORTAL_THREADS_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !sales_notification_command_targets.is_empty() {
            router = router.merge(
                crate::sales_notification_commands::router(sales_notification_command_targets)
                    .map_err(|_| "PRIVATE_API_SALES_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !sales_followup_targets.is_empty() {
            router = router.merge(
                crate::sales_followups::router(sales_followup_targets)
                    .map_err(|_| "PRIVATE_API_SALES_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !sales_notification_reconciliation_targets.is_empty() {
            router = router.merge(
                erpx_sales_server::public::sales_notification_reconciliation::sales_notification_reconciliation_router(
                    sales_notification_reconciliation_targets,
                )
                .map_err(|_| "PRIVATE_API_SALES_CONFIGURATION_INVALID")?,
            );
        }
        if !records_context_targets.is_empty() {
            router = router.merge(
                erpx_records_server::public::record_context_http::records_context_http_router(
                    records_context_targets,
                )
                .map_err(|_| "PRIVATE_API_RECORDS_CONFIGURATION_INVALID")?,
            );
        }
        if !records_registry_targets.is_empty() {
            let point_gate: Option<
                Arc<dyn erpx_records_server::public::record_registry_http::RecordPointGatePort>,
            > = Some(Arc::new(crate::records::RecordsPointGateImpl::new(
                records_point_gate_holdings,
            )));
            router = router.merge(
                erpx_records_server::public::record_registry_http::records_registry_http_router_with_point_gate(
                    records_registry_targets,
                    point_gate,
                )
                .map_err(|_| "PRIVATE_API_RECORDS_CONFIGURATION_INVALID")?,
            );
        }
        if !records_requests_targets.is_empty() {
            router = router.merge(
                crate::records_requests_http::records_requests_router(
                    records_requests_targets,
                )
                .map_err(|_| "PRIVATE_API_RECORDS_REQUESTS_CONFIGURATION_INVALID")?,
            );
        }
        if !finance_attachment_binding_targets.is_empty() {
            router = router.merge(
                crate::finance_attachment_binding::mounted_router(
                    finance_attachment_binding_targets,
                )
                .map_err(|_| "PRIVATE_API_FINANCE_ATTACHMENT_BINDING_INVALID")?,
            );
        }
        if !records_details_targets.is_empty() {
            router = router.merge(
                erpx_records_server::public::record_details_http::records_details_http_router(
                    records_details_targets,
                )
                .map_err(|_| "PRIVATE_API_RECORDS_CONFIGURATION_INVALID")?,
            );
        }
        if !records_details_query_targets.is_empty() {
            router = router.merge(
                erpx_records_server::public::record_details_http::records_details_query_http_router(
                    records_details_query_targets,
                )
                .map_err(|_| "PRIVATE_API_RECORDS_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "files-scan-worker")]
        let field_files_providers_owned = config.field_files_providers.is_some();
        #[cfg(not(feature = "files-scan-worker"))]
        let field_files_providers_owned = false;
        let field_files_router_owned = field_files_providers_owned
            || !config.field_service_reads.is_empty()
            || !config.finance_journal_reads.is_empty()
            || !config.field_attachment_links.is_empty()
            || !config.field_attachment_binds.is_empty();
        generic_attachment_targets = files_targets
            .iter()
            .map(|target| (target.host.clone(), target.holding_slug.clone()))
            .collect();
        if !files_targets.is_empty() && !field_files_router_owned {
            router = router.merge(
                erpx_files_server::public::attachment_http::attachment_read_router_without_withdraw(files_targets)
                    .map_err(|_| "PRIVATE_API_FILES_CONFIGURATION_INVALID")?,
            );
        } else if field_files_router_owned && !files_targets.is_empty() {
            // Duplicate-status gate (77ce4c0ed4, N322 T2): when Field/Finance
            // reads own the namespaced attachment routes, bare link status
            // stays with the field-service reservation read router
            // (field_service_reservation_read_http), so the full reads
            // router must not mount here. Bare list + content GETs mount
            // via the list/content router, deduped to one backend per
            // (host, holding_slug) because the finance loop above pushes
            // one target per configured company and the router rejects
            // duplicate keys.
            let mut seen = BTreeSet::new();
            let content_targets: Vec<_> = files_targets
                .into_iter()
                .filter(|target| seen.insert((target.host.clone(), target.holding_slug.clone())))
                .collect();
            router = router.merge(
                erpx_files_server::public::attachment_http::attachment_list_content_router(content_targets)
                    .map_err(|_| "PRIVATE_API_FILES_CONFIGURATION_INVALID")?,
            );
        }
        // The cust360 attachment router owns POST .../attachment-links/{link_id}/withdraw
        // when mounted; merging the files withdraw router too would panic on the
        // overlapping method route. The sanitized preview GET has no cust360
        // owner, so it mounts in both cases via the preview-only router.
        #[cfg(feature = "existing-business")]
        if !portal_attachment_targets.is_empty() && cust360_attachments_mounted {
            router = router.merge(
                erpx_files_server::public::portal_attachment_http::portal_attachment_preview_http_router(
                    portal_attachment_targets,
                )
                .map_err(|_| "PRIVATE_API_FILES_CONFIGURATION_INVALID")?,
            );
        } else if !portal_attachment_targets.is_empty() {
            router = router.merge(
                erpx_files_server::public::portal_attachment_http::portal_attachment_http_router(
                    portal_attachment_targets,
                )
                .map_err(|_| "PRIVATE_API_FILES_CONFIGURATION_INVALID")?,
            );
        }
        if !procurement_targets.is_empty() {
            router = router.merge(
                erpx_procurement_server::public::supplier_promise_history_http::supplier_promise_history_router(procurement_targets)
                    .map_err(|_| "PRIVATE_API_PROCUREMENT_CONFIGURATION_INVALID")?,
            );
        }
        if !procurement_command_targets.is_empty() {
            router = router.merge(
                erpx_procurement_server::public::supplier_promise_command_http::supplier_promise_command_http_router(procurement_command_targets)
                    .map_err(|_| "PRIVATE_API_PROCUREMENT_CONFIGURATION_INVALID")?,
            );
        }
        if !procurement_bill_command_targets.is_empty() {
            router = router.merge(
                erpx_procurement_server::public::supplier_bill_command_http::supplier_bill_command_http_router(procurement_bill_command_targets)
                    .map_err(|_| "PRIVATE_API_PROCUREMENT_CONFIGURATION_INVALID")?,
            );
        }
        if !procurement_bill_id_targets.is_empty() {
            router = router.merge(
                erpx_procurement_server::public::supplier_bill_id_http::supplier_bill_id_http_router(procurement_bill_id_targets)
                    .map_err(|_| "PRIVATE_API_PROCUREMENT_CONFIGURATION_INVALID")?,
            );
        }
        if !procurement_policy_targets.is_empty() {
            router = router.merge(
                erpx_procurement_server::public::supplier_bill_policy_read::supplier_bill_policy_http_router(procurement_policy_targets)
                    .map_err(|_| "PRIVATE_API_PROCUREMENT_CONFIGURATION_INVALID")?,
            );
        }
        if !procurement_bill_workspace_targets.is_empty() {
            router = router.merge(
                erpx_procurement_server::public::native_r3_supplier_bill_workspace::supplier_bill_workspace_router(procurement_bill_workspace_targets)
                    .map_err(|_| "PRIVATE_API_PROCUREMENT_CONFIGURATION_INVALID")?,
            );
        }

        if !files_command_targets.is_empty() {
            router = router.merge(
                crate::files_wave1b::mounted_router(files_command_targets)
                    .map_err(|_| "PRIVATE_API_FILES_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !project_read_targets.is_empty() {
            router = router.merge(
                erpx_projects_server::public::project_read_http::projects_read_router(
                    project_read_targets,
                )
                .map_err(|_| "PRIVATE_API_PROJECTS_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !projects_targets.is_empty() {
            router = router.merge(
                erpx_projects_server::public::project_wbs_http::projects_router(projects_targets)
                    .map_err(|_| "PRIVATE_API_PROJECTS_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !project_graph_targets.is_empty() {
            router = router.merge(
                erpx_projects_server::public::project_graph_http::project_graph_router(
                    project_graph_targets,
                )
                .map_err(|_| "PRIVATE_API_PROJECTS_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !project_structure_targets.is_empty() {
            router = router.merge(
                erpx_projects_server::public::project_structure_http::project_structure_router(
                    project_structure_targets,
                )
                .map_err(|_| "PRIVATE_API_PROJECTS_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !project_handoff_targets.is_empty() {
            router = router.merge(
                erpx_projects_server::public::project_handoffs_http::handoff_views_router(
                    project_handoff_targets,
                )
                .map_err(|_| "PRIVATE_API_PROJECT_HANDOFFS_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !project_actuals_targets.is_empty() {
            router = router.merge(
                erpx_projects_server::public::project_actuals_http::project_actuals_router(
                    project_actuals_targets,
                )
                .map_err(|_| "PRIVATE_API_PROJECTS_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !project_command_targets.is_empty() {
            router = router.merge(
                erpx_projects_server::public::project_commands_http::project_milestone_commands_router(
                    project_command_targets,
                )
                .map_err(|_| "PRIVATE_API_PROJECTS_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !project_save_targets.is_empty() {
            router = router.merge(
                erpx_projects_server::public::project_save_http::project_save_router(
                    project_save_targets,
                )
                .map_err(|_| "PRIVATE_API_PROJECTS_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !project_attachment_targets.is_empty() {
            router = router.merge(
                erpx_projects_server::public::project_attachment_http::project_attachment_router(
                    project_attachment_targets,
                )
                .map_err(|_| "PRIVATE_API_PROJECTS_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !project_attachment_intake_targets.is_empty() {
            router = router.merge(
                erpx_projects_server::public::project_attachment_intake_http::project_attachment_intake_router(
                    project_attachment_intake_targets,
                )
                .map_err(|_| "PRIVATE_API_PROJECTS_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !project_attachment_read_targets.is_empty() {
            router = router.merge(
                crate::files_link_set::router(
                    project_attachment_read_targets
                        .iter()
                        .map(|target| crate::files_link_set::ProjectLinkSetTarget {
                            host: target.host.clone(),
                            holding_slug: target.holding_slug.clone(),
                            backend: target.backend.clone(),
                        })
                        .collect(),
                )
                .map_err(|_| "PRIVATE_API_FILES_LINK_SET_INVALID")?,
            );
            router = router.merge(
                erpx_projects_server::public::project_attachment_read_http::project_attachment_read_router(
                    project_attachment_read_targets,
                )
                .map_err(|_| "PRIVATE_API_PROJECTS_CONFIGURATION_INVALID")?,
            );
        }
        if !operations_targets.is_empty() {
            router = router.merge(
                erpx_operations_server::public::operations_http::operations_router(
                    operations_targets,
                )
                .map_err(|_| "PRIVATE_API_OPERATIONS_CONFIGURATION_INVALID")?,
            );
        }
        if !people_payroll_targets.is_empty() {
            router = router.merge(
                erpx_people_payroll_server::public::payroll_summary_http::people_payroll_router(
                    people_payroll_targets,
                )
                .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_CONFIGURATION_INVALID")?,
            );
        }
        if !people_payroll_command_targets.is_empty() {
            router = router.merge(
                erpx_people_payroll_server::public::payroll_run_http::people_payroll_command_router(
                    people_payroll_command_targets,
                )
                .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_CONFIGURATION_INVALID")?,
            );
        }
        if !people_payroll_native_companies.is_empty() {
            let test_fallback = matches!(config.profile, Profile::Test);
            let mut people_backend =
                crate::people_commands::PeopleCommandBackend::new(
                    people_payroll_native_companies.clone(),
                );
            if test_fallback {
                people_backend = people_backend.with_default_pool(
                    pools.get(1).cloned().unwrap_or_else(|| pools[0].clone()),
                );
            }
            let backend: Arc<dyn erpx_people_payroll_server::public::native_command_http::NativeCommandHttpBackend> =
                Arc::new(people_backend);
            let default_backend = test_fallback.then(|| backend.clone());
            router = router.merge(
                erpx_people_payroll_server::public::native_command_http::native_command_company_router_with_default(
                    people_payroll_native_companies
                        .keys()
                        .cloned()
                        .map(|company| (company, backend.clone()))
                        .collect(),
                    default_backend,
                )
                .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_NATIVE_CONFIGURATION_INVALID")?,
            );
        }
        #[cfg(feature = "existing-business")]
        if !workforce_targets.is_empty() {
            router = router.merge(
                erpx_people_payroll_server::public::workforce_http::workforce_router(
                    workforce_targets,
                )
                .map_err(|_| "PRIVATE_API_PEOPLE_WORKFORCE_CONFIGURATION_INVALID")?,
            );
        }
        if !asset_targets.is_empty() {
            router = router.merge(
                erpx_assets_server::public::asset_http::asset_router(asset_targets)
                    .map_err(|_| "PRIVATE_API_ASSETS_CONFIGURATION_INVALID")?,
            );
        }
        if !asset_read_targets.is_empty() {
            router = router.merge(
                erpx_assets_server::public::native_asset_read::native_asset_read_router(
                    asset_read_targets,
                )
                .map_err(|_| "PRIVATE_API_ASSETS_READ_CONFIGURATION_INVALID")?,
            );
        }
        if !asset_financial_targets.is_empty() {
            router = router.merge(
                erpx_assets_server::public::financial_assets_http::financial_assets_router(
                    asset_financial_targets,
                )
                .map_err(|_| "PRIVATE_API_ASSETS_FINANCIAL_CONFIGURATION_INVALID")?,
            );
        }
        if !asset_accounting_targets.is_empty() {
            router = router.merge(
                erpx_assets_server::public::asset_accounting_http::asset_accounting_router(
                    asset_accounting_targets,
                )
                .map_err(|_| "PRIVATE_API_ASSETS_ACCOUNTING_CONFIGURATION_INVALID")?,
            );
        }
    }
    if !config.field_service_reads.is_empty() || !config.finance_journal_reads.is_empty() {
        let catalogue = Arc::new(
            current_package_catalogue()
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?,
        );
        let mut reads = Vec::new();
        let mut reserves = Vec::new();
        for (i, holding) in config.holdings.iter().enumerate() {
            let Some(companies) = config
                .field_service_reads
                .get(&holding.registration.holding_id)
            else {
                continue;
            };
            for company in companies {
                let authorizer = Arc::new(
                    HoldingWorkAuthorizer::new(
                        pools[0].clone(),
                        pools[i + 1].clone(),
                        holding.registration.holding_id.clone(),
                        (*config.policy).clone(),
                        clock.clone(),
                        config.holdings_registry.clone(),
                    )
                    .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?,
                );
                let target = (holding.host.clone(), holding.registration.slug.clone());
                if config
                    .field_service_issues
                    .contains(&holding.registration.holding_id)
                {
                    service_issue_targets.insert(target.clone());
                }
                if config
                    .field_service_requests
                    .contains(&holding.registration.holding_id)
                {
                    service_request_targets.insert(target.clone());
                }
                if config
                    .field_service_order_creates
                    .contains(&holding.registration.holding_id)
                {
                    service_order_create_targets.insert(target.clone());
                }
                service_read_targets.insert(target.clone());
                let read_configuration = FieldServiceReservationReadConfiguration::new(
                    FieldServicePartsEnvironment::Development,
                    holding.registration.holding_id.clone(),
                    company.clone(),
                    catalogue.clone(),
                )
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
                let read_configuration = if let Some(files) = config
                    .field_service_initial_counts
                    .get(&holding.registration.holding_id)
                {
                    service_initial_count_targets.insert(target.clone());
                    read_configuration.with_initial_count(files.clone())
                } else {
                    read_configuration
                };
                let read_configuration = if let Some(companies) = config
                    .field_files_companies
                    .get(&holding.registration.holding_id)
                {
                    read_configuration.with_field_attachment_companies(companies.clone())
                } else {
                    read_configuration
                };
                let read_configuration = if config
                    .field_service_stock_setups
                    .contains(&holding.registration.holding_id)
                {
                    service_stock_setup_targets.insert(target.clone());
                    read_configuration.with_stock_setup()
                } else {
                    read_configuration
                };
                let read_configuration = if config
                    .field_service_parts_prerequisites
                    .contains(&holding.registration.holding_id)
                {
                    service_parts_prerequisite_targets.insert(target.clone());
                    read_configuration.with_parts_prerequisites()
                } else {
                    read_configuration
                };
                let read_configuration = if config
                    .field_service_parts_posting_setups
                    .contains(&holding.registration.holding_id)
                {
                    service_parts_posting_targets.insert(target.clone());
                    read_configuration.with_parts_posting_setup()
                } else {
                    read_configuration
                };
                let read_configuration = if config
                    .field_service_requests
                    .contains(&holding.registration.holding_id)
                {
                    read_configuration.with_requests()
                } else {
                    read_configuration
                };
                let read_configuration = if config
                    .field_service_order_creates
                    .contains(&holding.registration.holding_id)
                {
                    read_configuration.with_order_creates()
                } else {
                    read_configuration
                };
                let read_configuration = if config
                    .field_service_issues
                    .contains(&holding.registration.holding_id)
                {
                    read_configuration.with_issues()
                } else {
                    read_configuration
                };
                let read_configuration = if let Some(read_only) = config
                    .field_attachment_links
                    .get(&holding.registration.holding_id)
                {
                    field_attachment_targets.insert(target.clone());
                    read_configuration.with_attachments(*read_only)
                } else {
                    read_configuration
                };
                let read_configuration = if let Some(read_only) = config
                    .field_attachment_binds
                    .get(&holding.registration.holding_id)
                {
                    field_attachment_bind_targets.insert(target.clone());
                    read_configuration.with_attachment_binds(*read_only)
                } else {
                    read_configuration
                };
                let read_configuration = if config
                    .finance_journal_reads
                    .get(&holding.registration.holding_id)
                    .is_some_and(|companies| companies.contains(company))
                {
                    read_configuration.with_attachment_journal_binds(true)
                } else {
                    read_configuration
                };
                let read_configuration = if let Some(operations_company) = config
                    .operations_companies
                    .get(&holding.registration.holding_id)
                    .and_then(|companies| companies.first())
                {
                    read_configuration
                        .with_project_bind(operations_company.clone(), catalogue.clone())
                } else {
                    read_configuration
                };
                let workspace_enabled = config
                    .field_service_workspace_reads
                    .contains(&holding.registration.holding_id);
                if workspace_enabled {
                    service_workspace_targets.insert(target.clone());
                }
                let read_configuration = if workspace_enabled {
                    read_configuration.with_workspace()
                } else {
                    read_configuration
                };
                let read_configuration = if let Some(mode) = config
                    .field_service_source_record_reads
                    .get(&holding.registration.holding_id)
                {
                    service_source_record_targets.insert(target.clone());
                    read_configuration.with_source_record(*mode)
                } else {
                    read_configuration
                };
                let work_enabled = config
                    .field_service_work_reads
                    .contains(&holding.registration.holding_id);
                if work_enabled {
                    service_work_targets.insert(target.clone());
                }
                let read_configuration = if work_enabled {
                    read_configuration.with_work()
                } else {
                    read_configuration
                };
                let detail_enabled = config
                    .field_service_detail_reads
                    .contains(&holding.registration.holding_id);
                if detail_enabled {
                    service_detail_targets.insert(target.clone());
                }
                let read_configuration = if detail_enabled {
                    read_configuration.with_detail()
                } else {
                    read_configuration
                };
                let visit_enabled = config
                    .field_service_visits
                    .contains(&holding.registration.holding_id);
                let completion_enabled = config
                    .field_service_visit_completions
                    .contains(&holding.registration.holding_id);
                let recovery_enabled = config
                    .field_service_visit_recoveries
                    .contains(&holding.registration.holding_id);
                let cancel_enabled = config
                    .field_service_order_cancellations
                    .contains(&holding.registration.holding_id);
                let billing_enabled = config
                    .field_service_billing_releases
                    .contains(&holding.registration.holding_id);
                let agreement_review_enabled = config
                    .field_service_agreement_reviews
                    .contains(&holding.registration.holding_id);
                let agreement_create_enabled = config
                    .field_service_agreement_creates
                    .contains(&holding.registration.holding_id);
                if agreement_create_enabled {
                    service_agreement_create_targets.insert(target.clone());
                }
                let read_configuration = if agreement_create_enabled {
                    read_configuration.with_agreement_creates()
                } else {
                    read_configuration
                };
                if agreement_review_enabled {
                    service_agreement_review_targets.insert(target.clone());
                }
                let read_configuration = if agreement_review_enabled {
                    read_configuration.with_agreement_reviews()
                } else {
                    read_configuration
                };
                if visit_enabled || completion_enabled || recovery_enabled || cancel_enabled {
                    service_visit_targets.insert(target.clone());
                }
                let read_configuration = if visit_enabled {
                    read_configuration.with_visits()
                } else {
                    read_configuration
                };
                let read_configuration = if completion_enabled {
                    read_configuration.with_completions()
                } else {
                    read_configuration
                };
                let read_configuration = if recovery_enabled {
                    read_configuration.with_recoveries()
                } else {
                    read_configuration
                };
                let read_configuration = if cancel_enabled {
                    read_configuration.with_cancellations()
                } else {
                    read_configuration
                };
                if billing_enabled {
                    service_billing_targets.insert(target.clone());
                }
                let read_configuration = if billing_enabled {
                    read_configuration.with_billings()
                } else {
                    read_configuration
                };
                let withdrawal_companies = config
                    .field_files_companies
                    .get(&holding.registration.holding_id)
                    .cloned()
                    .unwrap_or_else(|| BTreeSet::from([company.clone()]));
                let by_company = withdrawal_field_configs
                    .entry(holding.registration.holding_id.clone()).or_default();
                for selected_company in withdrawal_companies {
                    by_company.entry(selected_company).or_insert_with(|| read_configuration.clone());
                }
                reads.push(FieldServiceReservationReadTarget {
                    host: target.0.clone(),
                    holding_slug: target.1.clone(),
                    service: Arc::new(FieldServiceReservationReadService::new(
                        authorizer.clone(),
                        read_configuration,
                        Arc::new(SharedClock(clock.clone())),
                    )),
                });
                let reserve_enabled = config
                    .field_service_reservations
                    .contains(&holding.registration.holding_id);
                let request_enabled = config
                    .field_service_requests
                    .contains(&holding.registration.holding_id);
                let order_create_enabled = config
                    .field_service_order_creates
                    .contains(&holding.registration.holding_id);
                if reserve_enabled
                    || request_enabled
                    || order_create_enabled
                    || visit_enabled
                    || completion_enabled
                    || recovery_enabled
                    || cancel_enabled
                    || billing_enabled
                    || agreement_review_enabled
                    || agreement_create_enabled
                {
                    service_reservation_targets.insert(target.clone());
                    let action = FieldServicePartsConfiguration::new(
                        FieldServicePartsEnvironment::Development,
                        holding.registration.holding_id.clone(),
                        company.clone(),
                        erpx_commercial_server::public::purchases::PackageEnforcementMode::Enforced,
                    )
                    .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
                    let service = Arc::new(FieldServicePartsAdministration::new(
                        authorizer,
                        action,
                        Arc::new(SharedClock(clock.clone())),
                        Arc::new(SharedClock(clock.clone())),
                    ));
                    let issue_enabled = config
                        .field_service_issues
                        .contains(&holding.registration.holding_id);
                    reserves.push(
                        if request_enabled
                            || order_create_enabled
                            || visit_enabled
                            || completion_enabled
                            || recovery_enabled
                            || cancel_enabled
                            || billing_enabled
                            || agreement_review_enabled
                            || agreement_create_enabled
                        {
                            FieldServiceHttpTarget::new_private_creates(
                                target.0,
                                target.1,
                                service,
                                request_enabled.then(|| {
                                    Arc::new(RequestDispatcher {
                                        clock: Arc::new(SharedClock(clock.clone())),
                                    })
                                        as Arc<dyn crate::field_service_parts::OtherPost>
                                }),
                                order_create_enabled.then(|| {
                                    Arc::new(OrderCreateDispatcher {
                                        clock: Arc::new(SharedClock(clock.clone())),
                                    })
                                        as Arc<dyn crate::field_service_parts::OtherPost>
                                }),
                                (
                                    (visit_enabled
                                        || completion_enabled
                                        || recovery_enabled
                                        || cancel_enabled
                                        || billing_enabled)
                                        .then(|| {
                                            Arc::new(crate::field_service_parts::VisitDispatcher {
                                                allow_visits: visit_enabled,
                                                allow_completion: completion_enabled,
                                                allow_recovery: recovery_enabled,
                                                allow_cancel: cancel_enabled,
                                                allow_billing: billing_enabled,
                                                clock: Arc::new(SharedClock(clock.clone())),
                                            })
                                                as Arc<dyn crate::field_service_parts::OtherPost>
                                        }),
                                    agreement_review_enabled.then(|| {
                                        Arc::new(
                                            crate::field_service_parts::AgreementReviewDispatcher {
                                                clock: Arc::new(SharedClock(clock.clone())),
                                            },
                                        )
                                            as Arc<dyn crate::field_service_parts::OtherPost>
                                    }),
                                    agreement_create_enabled.then(|| {
                                        Arc::new(
                                            crate::field_service_parts::AgreementCreateDispatcher {
                                                clock: Arc::new(SharedClock(clock.clone())),
                                            },
                                        )
                                            as Arc<dyn crate::field_service_parts::OtherPost>
                                    }),
                                ),
                                (reserve_enabled, issue_enabled),
                            )
                        } else if issue_enabled {
                            FieldServiceHttpTarget::new_private_parts(target.0, target.1, service)
                        } else {
                            FieldServiceHttpTarget::new_private_reserve(target.0, target.1, service)
                        },
                    );
                }
            }
        }
        // Finance-only companies (in finance_journal_reads but not in
        // field_service_reads) still need a reservation-read target so the
        // attachment-bind handler can resolve their selected company. The
        // router keys targets by host+slug+company, and the journal arm
        // builds its own finance config, so a minimal target suffices.
        for (holding_id, finance_companies) in &config.finance_journal_reads {
            let index = config
                .holdings
                .iter()
                .position(|h| &h.registration.holding_id == holding_id)
                .ok_or("PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?;
            let holding = &config.holdings[index];
            for company in finance_companies {
                if config
                    .field_service_reads
                    .get(holding_id)
                    .is_some_and(|companies| companies.contains(company))
                {
                    continue;
                }
                let authorizer = Arc::new(
                    HoldingWorkAuthorizer::new(
                        pools[0].clone(),
                        pools[index + 1].clone(),
                        holding_id.clone(),
                        (*config.policy).clone(),
                        clock.clone(),
                        config.holdings_registry.clone(),
                    )
                    .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?,
                );
                let read_only = config
                    .field_attachment_binds
                    .get(holding_id)
                    .copied()
                    .unwrap_or(false);
                let read_configuration = FieldServiceReservationReadConfiguration::new(
                    FieldServicePartsEnvironment::Development,
                    holding_id.clone(),
                    company.clone(),
                    catalogue.clone(),
                )
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?
                .with_attachment_binds(read_only)
                .with_attachment_journal_binds(true);
                reads.push(FieldServiceReservationReadTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    service: Arc::new(FieldServiceReservationReadService::new(
                        authorizer,
                        read_configuration,
                        Arc::new(SharedClock(clock.clone())),
                    )),
                });
            }
        }
        if !reads.is_empty() {
            router = router.merge(
                crate::field_service_reservation_read_http::field_service_reservation_read_router_without_shared_withdraw(
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    Arc::new(FieldServiceReadScopeHeaders),
                    reads,
                )
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?,
            );
        }
        if !config.inventory_availability_reads.is_empty() {
            let catalogue = Arc::new(
                current_package_catalogue()
                    .map_err(|_| "PRIVATE_API_INVENTORY_AVAILABILITY_CONFIGURATION_INVALID")?,
            );
            let mut targets = Vec::new();
            let mut stock_targets = Vec::new();
            let mut transit_targets = Vec::new();
            let mut count_targets = Vec::new();
            let mut transfer_targets = Vec::new();
            let mut landed_cost_targets = Vec::new();
            let mut landed_cost_detail_targets = Vec::new();
            let mut count_read_targets = Vec::new();
            let mut initial_read_targets = Vec::new();
            let mut initial_command_targets = Vec::new();
            let mut reorder_read_targets = Vec::new();
            let mut reorder_targets = Vec::new();
            let mut transit_read_targets = Vec::new();
            for (holding_id, companies) in &config.inventory_availability_reads {
                let index = config
                    .holdings
                    .iter()
                    .position(|h| &h.registration.holding_id == holding_id)
                    .ok_or("PRIVATE_API_INVENTORY_AVAILABILITY_CONFIGURATION_INVALID")?;
                let holding = &config.holdings[index];
                let authorizer = Arc::new(
                    HoldingWorkAuthorizer::new(
                        pools[0].clone(),
                        pools[index + 1].clone(),
                        holding_id.clone(),
                        (*config.policy).clone(),
                        clock.clone(),
                        config.holdings_registry.clone(),
                    )
                    .map_err(|_| "PRIVATE_API_INVENTORY_AVAILABILITY_CONFIGURATION_INVALID")?,
                );
                let mut initial_commands: Vec<
                    (CompanyId, Arc<InventoryCountCommand<SharedClock>>),
                > = Vec::new();
                for company in companies {
                    targets.push(InventoryAvailabilityHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        service: Arc::new(InventoryAvailabilityReadService {
                            authorizer: authorizer.clone(),
                            holding: holding_id.clone(),
                            company: company.clone(),
                            catalogue: catalogue.clone(),
                            clock: Arc::new(SharedClock(clock.clone())),
                        }),
                    });
                    stock_targets.push(crate::inventory_stock_http::InventoryStockHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        service: Arc::new(
                            crate::inventory_stock_read::InventoryStockRegisterService {
                                authorizer: authorizer.clone(),
                                holding: holding_id.clone(),
                                company: company.clone(),
                                catalogue: catalogue.clone(),
                                clock: Arc::new(SharedClock(clock.clone())),
                            },
                        ),
                    });
                    transit_targets.push(InventoryTransitHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        command: Arc::new(InventoryTransitCommand {
                            authorizer: authorizer.clone(),
                            holding: holding_id.clone(),
                            company: company.clone(),
                            catalogue: catalogue.clone(),
                            clock: Arc::new(SharedClock(clock.clone())),
                        }),
                    });
                    let service_initial_count = config
                        .field_service_initial_counts
                        .get(holding_id)
                        .map(|files| {
                            (
                                crate::service_initial_physical_stock_sources::ServiceInitialPhysicalStockEnvironment::new(
                                    erpx_pms_server::public::initial_count_modules::InitialCountModuleMode::Development,
                                    "private-development-initial-count".into(),
                                    None,
                                ),
                                files.clone(),
                            )
                        });
                    let initial_count_command = Arc::new(InventoryCountCommand {
                        authorizer: authorizer.clone(),
                        holding: holding_id.clone(),
                        company: company.clone(),
                        catalogue: catalogue.clone(),
                        clock: Arc::new(SharedClock(clock.clone())),
                        environment: service_initial_count
                            .as_ref()
                            .map(|(environment, _)| environment.clone()),
                        files_features: service_initial_count
                            .as_ref()
                            .map(|(_, files)| files.clone()),
                    });
                    initial_commands.push((company.clone(), initial_count_command.clone()));
                    count_targets.push(InventoryCountHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        command: initial_count_command,
                    });
                    transfer_targets.push(InventoryTransferHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        command: Arc::new(InventoryTransferCommand {
                            authorizer: authorizer.clone(),
                            holding: holding_id.clone(),
                            company: company.clone(),
                            catalogue: catalogue.clone(),
                            clock: Arc::new(SharedClock(clock.clone())),
                        }),
                    });
                    landed_cost_targets.push(InventoryLandedCostHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        command: Arc::new(InventoryLandedCostCommand {
                            authorizer: authorizer.clone(),
                            holding: holding_id.clone(),
                            company: company.clone(),
                            catalogue: catalogue.clone(),
                            clock: Arc::new(SharedClock(clock.clone())),
                        }),
                    });
                    landed_cost_detail_targets.push(
                        erpx_inventory_server::public::native_landed_cost_detail::LandedCostDetailTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            backend: Arc::new(InventoryLandedCostDetailBackend {
                                policy: config.policy.clone(),
                                scopes: Arc::new(FieldServiceReadScopeHeaders),
                                authorizer: authorizer.clone(),
                                holding: holding_id.clone(),
                                company: company.clone(),
                                catalogue: catalogue.clone(),
                                clock: Arc::new(SharedClock(clock.clone())),
                            }),
                        },
                    );
                    reorder_read_targets.push(
                        erpx_inventory_server::public::native_reorder_reads::ReorderReadTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                            backend: Arc::new(
                                crate::inventory_reorder_reads::InventoryReorderReadBackend {
                                    policy: config.policy.clone(),
                                    scopes: Arc::new(FieldServiceReadScopeHeaders),
                                    authorizer: authorizer.clone(),
                                    holding: holding_id.clone(),
                                    company: company.clone(),
                                },
                            ),
                        },
                    );
                    reorder_targets.push(InventoryReorderHttpTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        command: Arc::new(InventoryReorderCommand {
                            authorizer: authorizer.clone(),
                            holding: holding_id.clone(),
                            company: company.clone(),
                            clock: Arc::new(SharedClock(clock.clone())),
                        }),
                    });
                }
                transit_read_targets.push((
                    erpx_inventory_server::public::native_transit_reads::TransitTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                    },
                    pools[index + 1].clone(),
                ));
                count_read_targets.push(
                    erpx_inventory_server::public::native_count_reads::CountReadTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        backend: Arc::new(crate::inventory_count_reads::InventoryCountReadService {
                            policy: config.policy.clone(),
                            scopes: Arc::new(FieldServiceReadScopeHeaders),
                            authorizer: authorizer.clone(),
                            holding: holding_id.clone(),
                            companies: companies.iter().cloned().collect(),
                            catalogue: catalogue.clone(),
                            clock: Arc::new(SharedClock(clock.clone())),
                            env: config
                                .field_service_initial_counts
                                .get(holding_id)
                                .map(|_| {
                                    crate::service_initial_physical_stock_sources::ServiceInitialPhysicalStockEnvironment::new(
                                        erpx_pms_server::public::initial_count_modules::InitialCountModuleMode::Development,
                                        "private-development-initial-count".into(),
                                        None,
                                    )
                                }),
                        }),
                    },
                );
                initial_read_targets.push(
                    erpx_inventory_server::public::native_initial_physical_reads::InitialPhysicalReadTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        backend: Arc::new(crate::inventory_initial_physical_reads::InventoryInitialPhysicalReadBackend {
                            policy: config.policy.clone(),
                            scopes: Arc::new(FieldServiceReadScopeHeaders),
                            authorizer: authorizer.clone(),
                            holding: holding_id.clone(),
                            companies: companies.iter().cloned().collect(),
                            catalogue: catalogue.clone(),
                            clock: Arc::new(SharedClock(clock.clone())),
                            commands: initial_commands,
                        }),
                    },
                );
                initial_command_targets.push(
                    erpx_inventory_server::public::native_initial_physical_commands::InitialPhysicalCommandTarget {
                        host: holding.host.clone(),
                        holding_slug: holding.registration.slug.clone(),
                        backend: Arc::new(crate::inventory_initial_physical_commands::InventoryInitialPhysicalCommandBackend {
                            policy: config.policy.clone(),
                            scopes: Arc::new(FieldServiceReadScopeHeaders),
                            authorizer: authorizer.clone(),
                            holding: holding_id.clone(),
                            companies: companies.iter().cloned().collect(),
                            catalogue: catalogue.clone(),
                            clock: Arc::new(SharedClock(clock.clone())),
                        }),
                    },
                );
            }
            router = router.merge(
                inventory_availability_http_router(
                    config.policy.clone(),
                    Arc::new(FieldServiceReadScopeHeaders),
                    targets,
                )
                .map_err(|_| "PRIVATE_API_INVENTORY_AVAILABILITY_CONFIGURATION_INVALID")?,
            );
            if !stock_targets.is_empty() {
                router = router.merge(
                    crate::inventory_stock_http::inventory_stock_http_router(
                        config.policy.clone(),
                        Arc::new(FieldServiceReadScopeHeaders),
                        stock_targets,
                    )
                    .map_err(|_| "PRIVATE_API_INVENTORY_AVAILABILITY_CONFIGURATION_INVALID")?,
                );
            }
            if !transit_read_targets.is_empty() {
                router = router.merge(
                    erpx_inventory_server::public::native_transit_reads::router_for_holdings(
                        transit_read_targets,
                    )
                    .map_err(|_| "PRIVATE_API_INVENTORY_TRANSIT_CONFIGURATION_INVALID")?,
                );
            }
            if !transit_targets.is_empty() {
                router = router.merge(
                    inventory_transit_http_router(
                        config.policy.clone(),
                        Arc::new(FieldServiceReadScopeHeaders),
                        transit_targets,
                    )
                    .map_err(|_| "PRIVATE_API_INVENTORY_TRANSIT_CONFIGURATION_INVALID")?,
                );
            }
            if !count_targets.is_empty() {
                router = router.merge(
                    inventory_count_http_router(
                        config.policy.clone(),
                        Arc::new(FieldServiceReadScopeHeaders),
                        count_targets,
                    )
                    .map_err(|_| "PRIVATE_API_INVENTORY_COUNT_CONFIGURATION_INVALID")?,
                );
            }
            if !initial_command_targets.is_empty() {
                router = router.merge(
                    erpx_inventory_server::public::native_initial_physical_commands::router(
                        initial_command_targets,
                    )
                    .map_err(|_| "PRIVATE_API_INVENTORY_COUNT_CONFIGURATION_INVALID")?,
                );
            }
            if !transfer_targets.is_empty() {
                router = router.merge(
                    inventory_transfer_http_router(
                        config.policy.clone(),
                        Arc::new(FieldServiceReadScopeHeaders),
                        transfer_targets,
                        matches!(config.profile, Profile::Test),
                    )
                    .map_err(|_| "PRIVATE_API_INVENTORY_TRANSFER_CONFIGURATION_INVALID")?,
                );
            }
            if !landed_cost_targets.is_empty() {
                router = router.merge(
                    inventory_landed_cost_http_router(
                        config.policy.clone(),
                        Arc::new(FieldServiceReadScopeHeaders),
                        landed_cost_targets,
                    )
                    .map_err(|_| "PRIVATE_API_INVENTORY_LANDED_COST_CONFIGURATION_INVALID")?,
                );
            }
            if !landed_cost_detail_targets.is_empty() {
                router = router.merge(
                    erpx_inventory_server::public::native_landed_cost_detail::router(
                        landed_cost_detail_targets,
                    )
                    .map_err(|_| "PRIVATE_API_INVENTORY_LANDED_COST_CONFIGURATION_INVALID")?,
                );
            }
            if !count_read_targets.is_empty() {
                router = router.merge(
                    erpx_inventory_server::public::native_count_reads::router(
                        count_read_targets,
                    )
                    .map_err(|_| "PRIVATE_API_INVENTORY_COUNT_READ_CONFIGURATION_INVALID")?,
                );
            }
            if !initial_read_targets.is_empty() {
                router = router.merge(
                    erpx_inventory_server::public::native_initial_physical_reads::router(
                        initial_read_targets,
                    )
                    .map_err(|_| "PRIVATE_API_INVENTORY_COUNT_READ_CONFIGURATION_INVALID")?,
                );
            }
            if !reorder_read_targets.is_empty() {
                router = router.merge(
                    erpx_inventory_server::public::native_reorder_reads::router(
                        reorder_read_targets,
                    )
                    .map_err(|_| "PRIVATE_API_INVENTORY_REORDER_READ_CONFIGURATION_INVALID")?,
                );
            }
            if !reorder_targets.is_empty() {
                router = router.merge(
                    inventory_reorder_http_router(
                        config.policy.clone(),
                        Arc::new(FieldServiceReadScopeHeaders),
                        reorder_targets,
                    )
                    .map_err(|_| "PRIVATE_API_INVENTORY_REORDER_CONFIGURATION_INVALID")?,
                );
            }
        }
        if !reserves.is_empty() {
            router = router.merge(
                field_service_http_router(
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    Arc::new(FieldServiceReadScopeHeaders),
                    reserves,
                )
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?,
            );
        }
    }
    let mut work_roles = Vec::new();
    for (i, holding) in config.holdings.iter().enumerate() {
        service_read_targets.insert((holding.host.clone(), holding.registration.slug.clone()));
        work_roles.push(crate::native_work_roles_http::NativeWorkRoleTarget {
            control: pools[0].clone(),
            host: holding.host.clone(),
            holding_slug: holding.registration.slug.clone(),
            inspector: Arc::new(
                erpx_identity_access_server::public::work_context::HoldingWorkContextInspector::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?,
            ),
        });
    }
    // Product origins are registered aliases for one exact Holding. They use
    // the same Holding inspector; the native Account proof keeps its product
    // audience and the registry resolves it to the Holding binding.
    let product_roles = config
        .products
        .iter()
        .filter_map(|product| {
            let holding = config
                .holdings
                .iter()
                .find(|holding| holding.registration.holding_id == product.holding_id)?;
            let target = work_roles
                .iter()
                .find(|target| target.host == holding.host)?;
            Some(crate::native_work_roles_http::NativeWorkRoleTarget {
                control: target.control.clone(),
                host: product.host.clone(),
                holding_slug: target.holding_slug.clone(),
                inspector: target.inspector.clone(),
            })
        })
        .collect::<Vec<_>>();
    work_roles.extend(product_roles);
    let work_role_targets: BTreeSet<(String, String)> = work_roles
        .iter()
        .map(|target| (target.host.clone(), target.holding_slug.clone()))
        .collect();
    if !work_roles.is_empty() {
        router = router.merge(
            crate::native_work_roles_http::native_work_roles_router_with_selection(
                config.policy.clone(),
                config.holdings_registry.clone(),
                Arc::new(FieldServiceReadScopeHeaders),
                Arc::new(SharedClock(clock.clone())),
                work_roles,
                matches!(config.profile, Profile::OasisDemoStaging | Profile::Development | Profile::Production),
                matches!(config.profile, Profile::OasisDemoStaging | Profile::Development | Profile::Production),
            )
            .map_err(|_| "PRIVATE_API_FIELD_SERVICE_CONFIGURATION_INVALID")?,
        );
    }
    #[cfg(feature = "existing-business")]
    {
        let mut work_card_targets = Vec::new();
        let mut work_snapshot_targets = Vec::new();
        let mut work_home_unread_targets = Vec::new();
        let mut work_report_targets = Vec::new();
        let mut work_navigation_targets = Vec::new();
        let mut page_layout_targets = Vec::new();
        let mut layout_holdings = Vec::new();
        let expense_catalogue = Arc::new(
            current_package_catalogue()
                .map_err(|_| "PRIVATE_API_WORK_PROJECTION_CONFIGURATION_INVALID")?,
        );
        for (i, holding) in config.holdings.iter().enumerate() {
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[i + 1].clone(),
                    holding.registration.holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_WORK_PROJECTION_CONFIGURATION_INVALID")?,
            );
            let work_authorizer = authorizer.clone();
            let unread_authorizer = authorizer.clone();
            let report_authorizer = authorizer.clone();
            let navigation_authorizer = authorizer.clone();
            layout_holdings.push(
                erpx_work_projection_server::public::page_layouts_authority::PgLayoutHolding {
                    slug: holding.registration.slug.clone(),
                    authorizer: authorizer.clone(),
                },
            );
            page_layout_targets.push((
                erpx_work_projection_server::public::native_r3_page_layouts_read::LaneTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: config
                        .policy
                        .holdings
                        .iter()
                        .find(|registered| registered.host == holding.host)
                        .map(|registered| registered.origin.clone())
                        .unwrap_or_else(|| format!("https://{}", holding.host)),
                },
                pools[i + 1].clone(),
            ));
            work_card_targets.push(
                erpx_work_projection_server::public::work_card_preferences_http::WorkCardPreferencesHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: config
                        .policy
                        .holdings
                        .iter()
                        .find(|registered| registered.host == holding.host)
                        .map(|registered| registered.origin.clone())
                        .unwrap_or_else(|| format!("https://{}", holding.host)),
                    backend: Arc::new(
                        crate::work_card_preferences::WorkCardPreferencesBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(
                                crate::work_card_preferences::WorkCardPreferencesService::new(
                                    authorizer,
                                    holding.registration.holding_id.clone(),
                                    Arc::new(SharedClock(clock.clone())),
                                ),
                            ),
                        ),
                    ),
                },
            );
            work_snapshot_targets.push(
                erpx_work_projection_server::public::work_snapshot_http::WorkSnapshotHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: config
                        .policy
                        .holdings
                        .iter()
                        .find(|registered| registered.host == holding.host)
                        .map(|registered| registered.origin.clone())
                        .unwrap_or_else(|| format!("https://{}", holding.host)),
                    backend: Arc::new(crate::native_work_snapshot::NativeWorkSnapshotBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(crate::native_work_snapshot::NativeWorkSnapshotService::new(
                            work_authorizer,
                            crate::native_work_snapshot::NativeWorkSnapshotConfiguration::new(
                                holding.registration.holding_id.clone(),
                                pools[i + 1].clone(),
                                finance_composition_environment(config),
                            ),
                            Arc::new(SharedClock(clock.clone())),
                        )),
                    )),
                },
            );
            work_home_unread_targets.push(
                erpx_work_projection_server::public::work_home_unread_http::WorkHomeUnreadHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: config
                        .policy
                        .holdings
                        .iter()
                        .find(|registered| registered.host == holding.host)
                        .map(|registered| registered.origin.clone())
                        .unwrap_or_else(|| format!("https://{}", holding.host)),
                    backend: Arc::new(
                        crate::native_work_snapshot::NativeWorkHomeUnreadBackend::new(
                            config.policy.clone(),
                            Arc::new(FinanceJournalReadScopeHeaders),
                            Arc::new(
                                crate::native_work_snapshot::NativeWorkHomeUnreadService::new(
                                    unread_authorizer,
                                    crate::native_work_snapshot::NativeWorkHomeUnreadConfiguration::new(
                                        holding.registration.holding_id.clone(),
                                        holding.registration.slug.clone(),
                                    ),
                                    Arc::new(SharedClock(clock.clone())),
                                ),
                            ),
                        ),
                    ),
                },
            );
            work_report_targets.push(
                erpx_work_projection_server::public::work_report_read_http::WorkReportHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: config
                        .policy
                        .holdings
                        .iter()
                        .find(|registered| registered.host == holding.host)
                        .map(|registered| registered.origin.clone())
                        .unwrap_or_else(|| format!("https://{}", holding.host)),
                    backend: Arc::new(crate::native_work_report::NativeWorkReportBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        Arc::new(crate::native_work_report::NativeWorkReportService::new(
                            report_authorizer,
                            crate::native_work_report::NativeWorkReportConfiguration::new(
                                holding.registration.holding_id.clone(),
                            ),
                        )),
                    )),
                },
            );
            work_navigation_targets.push(
                erpx_work_projection_server::public::work_navigation_http::WorkNavigationHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: config
                        .policy
                        .holdings
                        .iter()
                        .find(|registered| registered.host == holding.host)
                        .map(|registered| registered.origin.clone())
                        .unwrap_or_else(|| format!("https://{}", holding.host)),
                    backend: Arc::new(
                        erpx_work_projection_server::public::work_navigation_http::WorkNavigationBackend::new(
                            config.policy.clone(),
                            navigation_authorizer,
                            holding.registration.holding_id.clone(),
                            holding.registration.slug.clone(),
                        )
                        .with_expense_probe(Arc::new(CommercialExpenseProbe::new(
                            expense_catalogue.clone(),
                        )))
                        .with_domain_probe(Arc::new(crate::work_probe::WorkSnapshotProbe::new(
                            pools[i + 1].clone(),
                            finance_composition_environment(config),
                        ))),
                    ),
                },
            );
        }
        if !work_card_targets.is_empty() {
            router = router.merge(
                erpx_work_projection_server::public::work_card_preferences_http::work_card_preferences_router(
                    work_card_targets,
                )
                .map_err(|_| "PRIVATE_API_WORK_PROJECTION_CONFIGURATION_INVALID")?,
            );
        }
        if !work_snapshot_targets.is_empty() {
            router = router.merge(
                erpx_work_projection_server::public::work_snapshot_http::work_snapshot_router(
                    work_snapshot_targets,
                )
                .map_err(|_| "PRIVATE_API_WORK_PROJECTION_CONFIGURATION_INVALID")?,
            );
        }
        if !work_home_unread_targets.is_empty() {
            router = router.merge(
                erpx_work_projection_server::public::work_home_unread_http::work_home_unread_router(
                    work_home_unread_targets,
                )
                .map_err(|_| "PRIVATE_API_WORK_PROJECTION_CONFIGURATION_INVALID")?,
            );
        }
        if !work_report_targets.is_empty() {
            router = router.merge(
                erpx_work_projection_server::public::work_report_read_http::work_report_router(
                    work_report_targets,
                )
                .map_err(|_| "PRIVATE_API_WORK_PROJECTION_CONFIGURATION_INVALID")?,
            );
        }
        if !work_navigation_targets.is_empty() {
            router = router.merge(
                erpx_work_projection_server::public::work_navigation_http::work_navigation_router(
                    work_navigation_targets,
                )
                .map_err(|_| "PRIVATE_API_WORK_PROJECTION_CONFIGURATION_INVALID")?,
            );
        }
        if !page_layout_targets.is_empty() {
            let layout_authority = Arc::new(
                erpx_work_projection_server::public::page_layouts_authority::PgHoldingsLayoutAuthority::new(
                    config.policy.clone(),
                    clock.clone(),
                    layout_holdings,
                    None,
                )
                .map_err(|_| "PRIVATE_API_WORK_PROJECTION_CONFIGURATION_INVALID")?,
            );
            router = router.merge(
                erpx_work_projection_server::public::native_r3_page_layouts_read::router_for_holdings_with_command(
                    page_layout_targets,
                    layout_authority.clone()
                        as Arc<
                            dyn erpx_work_projection_server::public::native_r3_page_layouts_read::PageLayoutsReadAuthority,
                        >,
                    layout_authority
                        as Arc<
                            dyn erpx_work_projection_server::public::native_r3_page_layouts_read::PageLayoutsCommandAuthority,
                        >,
                )
                .map_err(|_| "PRIVATE_API_WORK_PROJECTION_CONFIGURATION_INVALID")?,
            );
        }
        if let Some(erpx_index) = config
            .holdings
            .iter()
            .position(|holding| holding.registration.holding_id.as_str() == "h003")
        {
            let platform_layout_authority = Arc::new(
                erpx_work_projection_server::public::page_layouts_authority::PgPlatformLayoutAuthority::new(
                    pools[0].clone(),
                    pools[erpx_index + 1].clone(),
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    clock.clone(),
                )
                .map_err(|_| "PRIVATE_API_WORK_PROJECTION_CONFIGURATION_INVALID")?,
            );
            router = router.merge(
                erpx_work_projection_server::public::native_r3_platform_page_layouts::router_for_platforms_with_command(
                    vec![
                        "admin.jesadakorn.com".to_owned(),
                        "erpx-internal.jesadakorn.com".to_owned(),
                    ],
                    pools[0].clone(),
                    platform_layout_authority.clone()
                        as Arc<dyn erpx_work_projection_server::public::native_r3_platform_page_layouts::PlatformLayoutAuthority>,
                    platform_layout_authority
                        as Arc<dyn erpx_work_projection_server::public::native_r3_platform_page_layouts::PlatformLayoutCommandAuthority>,
                )
                .map_err(|_| "PRIVATE_API_WORK_PROJECTION_CONFIGURATION_INVALID")?,
            );
        }
        if !config.products.is_empty() {
            let mut switcher_holdings = Vec::new();
            let mut switcher_pools = Vec::new();
            for (i, holding) in config.holdings.iter().enumerate() {
                switcher_holdings.push(
                    erpx_work_projection_server::public::account_switcher::PgAccountSwitcherHolding {
                        slug: holding.registration.slug.clone(),
                        inspector: Arc::new(
                            erpx_identity_access_server::public::work_context::HoldingWorkContextInspector::new(
                                pools[0].clone(),
                                pools[i + 1].clone(),
                                holding.registration.holding_id.clone(),
                                (*config.policy).clone(),
                                clock.clone(),
                                config.holdings_registry.clone(),
                            )
                            .map_err(|_| "PRIVATE_API_WORK_PROJECTION_CONFIGURATION_INVALID")?,
                        ),
                    },
                );
                switcher_pools.push((holding.registration.slug.clone(), pools[i + 1].clone()));
            }
            let switcher_ports = Arc::new(
                erpx_work_projection_server::public::account_switcher::PgAccountSwitcherPorts::for_composition(
                    pools[0].clone(),
                    config.policy.clone(),
                    config.holdings_registry.clone(),
                    clock.clone(),
                    switcher_holdings,
                    switcher_pools,
                    Arc::new(
                        erpx_work_projection_server::public::account_switcher::PgSwitcherPurchaseFactsPort,
                    ),
                    Arc::new(
                        erpx_work_projection_server::public::account_switcher::PgSwitcherModuleAccessPort,
                    ),
                    Arc::new(
                        erpx_work_projection_server::public::account_switcher::PgSwitcherReadinessPort,
                    ),
                    Arc::new(
                        erpx_work_projection_server::public::account_switcher::PgSwitcherStartupEntriesPort,
                    ),
                    Arc::new(
                        erpx_work_projection_server::public::account_switcher::PgSwitcherAdminAvailabilityPort,
                    ),
                    Arc::new(
                        erpx_work_projection_server::public::account_switcher::CatalogueSwitcherLauncherProductsPort,
                    ),
                    erpx_work_projection_server::public::account_switcher::holding_routing_enabled(),
                )
                .map_err(|_| "PRIVATE_API_WORK_PROJECTION_CONFIGURATION_INVALID")?,
            );
            let switcher_backend = Arc::new(
                erpx_work_projection_server::public::account_switcher::LocalAccountSwitcherBackend::new(
                    switcher_ports.clone(),
                    switcher_ports.clone(),
                    switcher_ports.clone(),
                    switcher_ports.clone(),
                    switcher_ports.clone(),
                    switcher_ports.clone(),
                ),
            );
            let switcher_targets = config
                .products
                .iter()
                .map(|product| {
                    erpx_work_projection_server::public::account_switcher::AccountSwitcherTarget {
                        host: product.host.clone(),
                        audience: product.audience.clone(),
                        origin: product.origin.clone(),
                        backend: switcher_backend.clone(),
                    }
                })
                .collect::<Vec<_>>();
            router = router.merge(
                erpx_work_projection_server::public::account_switcher::account_switcher_router(
                    switcher_targets,
                )
                .map_err(|_| "PRIVATE_API_WORK_PROJECTION_CONFIGURATION_INVALID")?,
            );
        }
    }
    if !config.support_ticket_writes.is_empty() {
        let catalogue = Arc::new(
            current_package_catalogue()
                .map_err(|_| "PRIVATE_API_SUPPORT_TICKET_CONFIGURATION_INVALID")?,
        );
        let mut targets = Vec::new();
        let mut read_targets = Vec::new();
        let mut sla_read_targets = Vec::new();
        let mut support_history_targets = Vec::new();
        for (holding_id, company) in &config.support_ticket_writes {
            let index = config
                .holdings
                .iter()
                .position(|h| &h.registration.holding_id == holding_id)
                .ok_or("PRIVATE_API_SUPPORT_TICKET_CONFIGURATION_INVALID")?;
            let holding = &config.holdings[index];
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[index + 1].clone(),
                    holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_SUPPORT_TICKET_CONFIGURATION_INVALID")?,
            );
            let read_service = Arc::new(SupportTicketReadService {
                authorizer: authorizer.clone(),
                holding: holding_id.clone(),
                company: company.clone(),
                catalogue: catalogue.clone(),
                clock: Arc::new(SharedClock(clock.clone())),
            });
            read_targets.push(SupportReadHttpTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
                service: read_service.clone(),
            });
            support_history_targets.push(
                erpx_support_server::public::support_event_history_http::SupportEventHistoryHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: Arc::new(SupportEventHistoryBackend::new(
                        config.policy.clone(),
                        Arc::new(FieldServiceReadScopeHeaders),
                        read_service.clone(),
                    )),
                },
            );
            sla_read_targets.push(
                erpx_support_server::public::sla_policy_read_http::SlaPolicyReadHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: Arc::new(SlaPolicyReadBackend::new(
                        config.policy.clone(),
                        Arc::new(FieldServiceReadScopeHeaders),
                        read_service,
                    )),
                },
            );
            targets.push(SupportTicketHttpTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
                command: Arc::new(SupportTicketCommand {
                    authorizer,
                    holding: holding_id.clone(),
                    company: company.clone(),
                    catalogue: catalogue.clone(),
                    clock: Arc::new(SharedClock(clock.clone())),
                }),
            });
        }
        router = router.merge(
            support_ticket_http_router(
                config.policy.clone(),
                Arc::new(FieldServiceReadScopeHeaders),
                targets,
            )
            .map_err(|_| "PRIVATE_API_SUPPORT_TICKET_CONFIGURATION_INVALID")?,
        );
        router = router.merge(
            support_read_http_router(
                config.policy.clone(),
                config.holdings_registry.clone(),
                Arc::new(FieldServiceReadScopeHeaders),
                read_targets,
            )
            .map_err(|_| "PRIVATE_API_SUPPORT_TICKET_CONFIGURATION_INVALID")?,
        );
        router = router.merge(
            erpx_support_server::public::sla_policy_read_http::sla_policy_read_http_router(
                sla_read_targets,
            )
            .map_err(|_| "PRIVATE_API_SUPPORT_SLA_POLICY_CONFIGURATION_INVALID")?,
        );
        router = router.merge(
            erpx_support_server::public::support_event_history_http::support_event_history_http_router(
                support_history_targets,
            )
            .map_err(|_| "PRIVATE_API_SUPPORT_EVENT_HISTORY_CONFIGURATION_INVALID")?,
        );
    }
    if !config.support_evidence_writes.is_empty() {
        let catalogue = Arc::new(
            current_package_catalogue()
                .map_err(|_| "PRIVATE_API_SUPPORT_EVIDENCE_CONFIGURATION_INVALID")?,
        );
        let mut targets = Vec::new();
        for (holding_id, company) in &config.support_evidence_writes {
            let index = config
                .holdings
                .iter()
                .position(|h| &h.registration.holding_id == holding_id)
                .ok_or("PRIVATE_API_SUPPORT_EVIDENCE_CONFIGURATION_INVALID")?;
            let holding = &config.holdings[index];
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[index + 1].clone(),
                    holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_SUPPORT_EVIDENCE_CONFIGURATION_INVALID")?,
            );
            targets.push(SupportEvidenceHttpTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
                command: Arc::new(SupportEvidenceCommand {
                    authorizer,
                    holding: holding_id.clone(),
                    company: company.clone(),
                    catalogue: catalogue.clone(),
                    clock: Arc::new(SharedClock(clock.clone())),
                }),
            });
        }
        router = router.merge(
            support_evidence_http_router(
                config.policy.clone(),
                Arc::new(FieldServiceReadScopeHeaders),
                targets,
            )
            .map_err(|_| "PRIVATE_API_SUPPORT_EVIDENCE_CONFIGURATION_INVALID")?,
        );
    }
    if !config.support_sla_writes.is_empty() {
        let catalogue = Arc::new(
            current_package_catalogue()
                .map_err(|_| "PRIVATE_API_SUPPORT_SLA_CONFIGURATION_INVALID")?,
        );
        let mut targets = Vec::new();
        for (holding_id, company) in &config.support_sla_writes {
            let index = config
                .holdings
                .iter()
                .position(|h| &h.registration.holding_id == holding_id)
                .ok_or("PRIVATE_API_SUPPORT_SLA_CONFIGURATION_INVALID")?;
            let holding = &config.holdings[index];
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[index + 1].clone(),
                    holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_SUPPORT_SLA_CONFIGURATION_INVALID")?,
            );
            targets.push(SupportSlaHttpTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
                command: Arc::new(SupportSlaCommand {
                    authorizer,
                    holding: holding_id.clone(),
                    company: company.clone(),
                    catalogue: catalogue.clone(),
                    clock: Arc::new(SharedClock(clock.clone())),
                }),
            });
        }
        router = router.merge(
            support_sla_http_router(
                config.policy.clone(),
                Arc::new(FieldServiceReadScopeHeaders),
                targets,
            )
            .map_err(|_| "PRIVATE_API_SUPPORT_SLA_CONFIGURATION_INVALID")?,
        );
    }
    if !config.support_session_writes.is_empty() {
        let catalogue = Arc::new(
            current_package_catalogue()
                .map_err(|_| "PRIVATE_API_SUPPORT_SESSION_CONFIGURATION_INVALID")?,
        );
        let mut targets = Vec::new();
        for (holding_id, company) in &config.support_session_writes {
            let index = config
                .holdings
                .iter()
                .position(|h| &h.registration.holding_id == holding_id)
                .ok_or("PRIVATE_API_SUPPORT_SESSION_CONFIGURATION_INVALID")?;
            let holding = &config.holdings[index];
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[index + 1].clone(),
                    holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_SUPPORT_SESSION_CONFIGURATION_INVALID")?,
            );
            targets.push(SupportSessionHttpTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
                command: Arc::new(SupportSessionCommand {
                    authorizer,
                    holding: holding_id.clone(),
                    company: company.clone(),
                    catalogue: catalogue.clone(),
                    clock: Arc::new(SharedClock(clock.clone())),
                }),
            });
        }
        router = router.merge(
            support_session_http_router(
                config.policy.clone(),
                Arc::new(FieldServiceReadScopeHeaders),
                targets,
            )
            .map_err(|_| "PRIVATE_API_SUPPORT_SESSION_CONFIGURATION_INVALID")?,
        );
    }
    if !config.support_incident_writes.is_empty() {
        let catalogue = Arc::new(
            current_package_catalogue()
                .map_err(|_| "PRIVATE_API_SUPPORT_INCIDENT_CONFIGURATION_INVALID")?,
        );
        let mut targets = Vec::new();
        for (holding_id, company) in &config.support_incident_writes {
            let index = config
                .holdings
                .iter()
                .position(|h| &h.registration.holding_id == holding_id)
                .ok_or("PRIVATE_API_SUPPORT_INCIDENT_CONFIGURATION_INVALID")?;
            let holding = &config.holdings[index];
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[index + 1].clone(),
                    holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_SUPPORT_INCIDENT_CONFIGURATION_INVALID")?,
            );
            targets.push(SupportIncidentHttpTarget {
                host: holding.host.clone(),
                holding_slug: holding.registration.slug.clone(),
                command: Arc::new(SupportIncidentCommand {
                    authorizer,
                    holding: holding_id.clone(),
                    company: company.clone(),
                    catalogue: catalogue.clone(),
                    clock: Arc::new(SharedClock(clock.clone())),
                }),
            });
        }
        router = router.merge(
            support_incident_http_router(
                config.policy.clone(),
                Arc::new(FieldServiceReadScopeHeaders),
                targets,
            )
            .map_err(|_| "PRIVATE_API_SUPPORT_INCIDENT_CONFIGURATION_INVALID")?,
        );
    }
    #[cfg(feature = "files-scan-worker")]
    let (files_router, files_workers, field_files_targets, field_file_writers, finance_withdrawal) =
        field_files::assemble(config, pools, clock.clone()).await?;
    #[cfg(feature = "files-scan-worker")]
    let files_workers = Arc::new(tokio::sync::Mutex::new(files_workers));
    #[cfg(feature = "files-scan-worker")]
    let mut payment_withdrawal = group_finance_withdrawal_bindings(finance_withdrawal.payment);
    #[cfg(feature = "files-scan-worker")]
    let mut journal_withdrawal = group_finance_withdrawal_bindings(finance_withdrawal.journal);
    #[cfg(not(feature = "files-scan-worker"))]
    let mut payment_withdrawal = BTreeMap::<HoldingId, BTreeMap<CompanyId, _>>::new();
    #[cfg(not(feature = "files-scan-worker"))]
    let mut journal_withdrawal = BTreeMap::<HoldingId, BTreeMap<CompanyId, _>>::new();
    #[cfg(feature = "files-scan-worker")]
    let has_field_files_providers = config.field_files_providers.is_some();
    #[cfg(not(feature = "files-scan-worker"))]
    let has_field_files_providers = false;
    #[cfg(feature = "files-scan-worker")]
    let withdrawal_policy = config.field_files_policy;
    #[cfg(not(feature = "files-scan-worker"))]
    let withdrawal_policy = crate::field_attachment_intake_http::FieldIntakePolicy {
        mode: crate::field_attachment_intake_http::FieldIntakeMode::Disabled,
        uploads_frozen: false,
    };
    let legacy_generic_withdrawal = !(
        has_field_files_providers
            || !config.field_service_reads.is_empty()
            || !config.field_attachment_links.is_empty()
            || !config.field_attachment_binds.is_empty()
    );
    let mut withdrawal_targets = Vec::new();
    let mut withdrawal_targets_keys = BTreeSet::new();
    for (index, holding) in config.holdings.iter().enumerate() {
        let holding_id = &holding.registration.holding_id;
        let generic_companies = config.finance_journal_reads.get(holding_id).cloned().unwrap_or_default();
        let field = withdrawal_field_configs.remove(holding_id).unwrap_or_default();
        let payment = payment_withdrawal.remove(holding_id).unwrap_or_default();
        let journal = journal_withdrawal.remove(holding_id).unwrap_or_default();
        let Some(company) = generic_companies.first()
            .or_else(|| field.keys().next())
            .or_else(|| payment.keys().next())
            .or_else(|| journal.keys().next()).cloned() else {
            continue;
        };
        let authorizer = Arc::new(HoldingWorkAuthorizer::new(
            pools[0].clone(),
            pools[index + 1].clone(),
            holding_id.clone(),
            (*config.policy).clone(),
            clock.clone(),
            config.holdings_registry.clone(),
        ).map_err(|_| "PRIVATE_API_FILES_CONFIGURATION_INVALID")?);
        let clock = Arc::new(SharedClock(clock.clone()));
        let service = Arc::new(crate::files::FilesService::new(
            authorizer,
            crate::files::FilesConfiguration::new(holding_id.clone(), holding.registration.slug.clone(), company),
            clock.clone(),
        ));
        let owners = crate::field_upload_http::WithdrawalOwnerBindings {
            holding: holding_id.clone(),
            generic_companies,
            legacy_generic: legacy_generic_withdrawal,
            field,
            payment,
            journal,
            policy: withdrawal_policy,
            clock,
        };
        let backend = crate::files::FilesBackend::new(
            config.policy.clone(),
            Arc::new(FieldServiceReadScopeHeaders),
            service,
        ).with_withdrawal_owners(Arc::new(owners));
        withdrawal_targets_keys.insert((holding.host.clone(), holding.registration.slug.clone()));
        withdrawal_targets.push(erpx_files_server::public::attachment_http::AttachmentReadHttpTarget {
            host: holding.host.clone(),
            holding_slug: holding.registration.slug.clone(),
            origin: format!("https://{}", holding.host),
            backend: Arc::new(backend),
        });
    }
    if !withdrawal_targets.is_empty() {
        router = router.merge(erpx_files_server::public::attachment_http::attachment_withdraw_router(withdrawal_targets)
            .map_err(|_| "PRIVATE_API_FILES_CONFIGURATION_INVALID")?);
    }

    #[cfg(feature = "existing-business")]
    if let Some(core) = shared_content_core {
        #[cfg(feature = "files-scan-worker")]
        let specialized = files_router.clone();
        #[cfg(not(feature = "files-scan-worker"))]
        let specialized = Router::new();
        router = router.merge(crate::shared_link_content::shared_link_content_router(core, specialized));
    }
    #[cfg(feature = "files-scan-worker")]
    {
        router = router.merge(files_router);
    }
    #[cfg(feature = "files-scan-worker")]
    {
        let catalogue = Arc::new(
            current_package_catalogue()
                .map_err(|_| "PRIVATE_API_SUPPORT_FILES_CONFIGURATION_INVALID")?,
        );
        let scanner_ready = !files_workers.lock().await.is_empty();
        let mut targets = Vec::new();
        for (holding_id, company) in &config.support_evidence_writes {
            let index = config
                .holdings
                .iter()
                .position(|h| &h.registration.holding_id == holding_id)
                .ok_or("PRIVATE_API_SUPPORT_FILES_CONFIGURATION_INVALID")?;
            let holding = &config.holdings[index];
            let Some(writer) = field_file_writers.get(holding_id).cloned() else {
                continue;
            };
            let authorizer = Arc::new(
                HoldingWorkAuthorizer::new(
                    pools[0].clone(),
                    pools[index + 1].clone(),
                    holding_id.clone(),
                    (*config.policy).clone(),
                    clock.clone(),
                    config.holdings_registry.clone(),
                )
                .map_err(|_| "PRIVATE_API_SUPPORT_FILES_CONFIGURATION_INVALID")?,
            );
            let service = Arc::new(SupportFilesService::new(
                authorizer,
                crate::files::FilesConfiguration::new(
                    holding.registration.holding_id.clone(),
                    holding.registration.slug.clone(),
                    company.clone(),
                ),
                Arc::new(SharedClock(clock.clone())),
                catalogue.clone(),
                writer,
                erpx_files_server::public::support_attachment_intake::SupportAttachmentIntakeAvailability {
                    uploads_frozen: config.field_files_policy.uploads_frozen,
                    scanner_ready,
                    preview_ready: scanner_ready,
                },
                files_workers.clone(),
            ));
            targets.push(
                erpx_files_server::public::support_attachment_http::SupportAttachmentHttpTarget {
                    host: holding.host.clone(),
                    holding_slug: holding.registration.slug.clone(),
                    origin: format!("https://{}", holding.host),
                    backend: Arc::new(SupportFilesBackend::new(
                        config.policy.clone(),
                        Arc::new(FinanceJournalReadScopeHeaders),
                        service,
                    )),
                },
            );
        }
        if !targets.is_empty() {
            router = router.merge(
                erpx_files_server::public::support_attachment_http::support_attachment_router(
                    targets,
                )
                .map_err(|_| "PRIVATE_API_SUPPORT_FILES_CONFIGURATION_INVALID")?,
            );
        }
    }
    #[cfg(not(feature = "files-scan-worker"))]
    let field_files_targets = BTreeSet::new();
    let service_package_provider_host = if let Some(packages) = &config.service_package_lifecycle {
        let provider = config
            .holdings
            .iter()
            .find(|h| h.registration.holding_id == packages.provider_holding)
            .ok_or("PRIVATE_API_SERVICE_PACKAGE_CONFIGURATION_INVALID")?;
        let targets = config
            .holdings
            .iter()
            .enumerate()
            .filter(|(_, h)| packages.holdings.contains(&h.registration.holding_id))
            .map(
                |(index, h)| crate::field_service_package_http::ServicePackageHttpTarget {
                    holding_id: h.registration.holding_id.clone(),
                    audience: format!(
                        "holding:{}:{}:{}",
                        config.environment,
                        h.registration.holding_id.as_str(),
                        h.host
                    ),
                    write: pools[index + 1].clone(),
                },
            )
            .collect();
        router = router.merge(
            crate::field_service_package_http::service_package_router(
                pools[0].clone(),
                config.policy.clone(),
                config.holdings_registry.clone(),
                Arc::new(SharedClock(clock.clone())),
                provider.host.clone(),
                packages.provider_holding.clone(),
                targets,
                packages.signer.clone(),
            )
            .map_err(|_| "PRIVATE_API_SERVICE_PACKAGE_CONFIGURATION_INVALID")?,
        );
        Some(provider.host.clone())
    } else {
        None
    };
    let state = Arc::new(Boundary {
        field_files_targets,
        generic_attachment_targets,
        withdrawal_targets: withdrawal_targets_keys,
        service_package_provider_host,
        account_mfa: config.account_security_keys.is_some(),
        policy: config.policy.clone(),
        sso_product_hosts: config
            .products
            .iter()
            .map(|product| product.host.clone())
            .collect(),
        test_profile: config.profile == Profile::Test,
        oasis_demo_staging: config.profile == Profile::OasisDemoStaging,
        holding_browser_selection: matches!(config.profile, Profile::Development | Profile::Production),
        loopback: config.listen.to_string(),
        permits: Arc::new(Semaphore::new(config.maximum_requests)),
        timeout: config.request_timeout,
        finance_targets,
        finance_service_invoice_targets,
        finance_service_invoice_post_targets,
        finance_service_receipt_targets,
        finance_post_targets,
        finance_create_targets,
        finance_edit_targets,
        finance_reversal_targets,
        pos_targets: config
            .pos_companies
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        operations_targets: config
            .operations_companies
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        quality_work_context_targets: config
            .operations_companies
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        platform_targets: config
            .platform_administration_companies
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        holding_targets: config
            .holdings
            .iter()
            .map(|h| (h.host.clone(), h.registration.slug.clone()))
            .collect(),
        crm_targets: config
            .crm_companies
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        crm_command_targets: config
            .crm_companies
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        crm_identity_targets: config
            .crm_companies
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        crm_intake_targets: config
            .crm_companies
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        crm_activity_command_targets: config
            .crm_companies
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        crm_activity_workspace_targets: config
            .crm_companies
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        marketing_command_targets: config
            .crm_companies
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        #[cfg(feature = "existing-business")]
        branding_targets: config
            .operations_companies
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        #[cfg(feature = "existing-business")]
        brand_targets: config
            .finance_journal_reads
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        #[cfg(not(feature = "existing-business"))]
        brand_targets: BTreeSet::new(),
        generic_payment_targets: config
            .finance_journal_reads
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        due_draft_targets: config
            .finance_journal_reads
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        bank_targets: config
            .finance_journal_reads
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        bank_workspace_targets: config
            .finance_journal_reads
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        service_read_targets,
        work_role_targets,
        service_workspace_targets,
        service_parts_posting_targets,
        service_parts_prerequisite_targets,
        service_stock_setup_targets,
        service_initial_count_targets,
        field_attachment_targets,
        field_attachment_bind_targets,
        service_work_targets,
        service_source_record_targets,
        service_detail_targets,
        service_reservation_targets,
        service_issue_targets,
        service_request_targets,
        service_order_create_targets,
        service_visit_targets,
        service_billing_targets,
        service_agreement_review_targets,
        service_agreement_create_targets,
        support_ticket_targets: config
            .support_ticket_writes
            .iter()
            .filter_map(|(holding_id, _)| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        support_incident_targets: config
            .support_incident_writes
            .iter()
            .filter_map(|(holding_id, _)| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        support_session_targets: config
            .support_session_writes
            .iter()
            .filter_map(|(holding_id, _)| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        support_sla_targets: config
            .support_sla_writes
            .iter()
            .filter_map(|(holding_id, _)| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        support_evidence_targets: config
            .support_evidence_writes
            .iter()
            .filter_map(|(holding_id, _)| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        support_ticket_portal_targets: {
            #[cfg(feature = "existing-business")]
            {
                config
                    .holdings
                    .iter()
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
                    .collect()
            }
            #[cfg(not(feature = "existing-business"))]
            {
                BTreeSet::new()
            }
        },
        inventory_availability_targets: config
            .inventory_availability_reads
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        inventory_stock_targets: config
            .inventory_availability_reads
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        stock_count_targets: config
            .inventory_availability_reads
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        #[cfg(feature = "existing-business")]
        organization_targets: config
            .operations_companies
            .keys()
            .filter_map(|holding_id| {
                config
                    .holdings
                    .iter()
                    .find(|h| &h.registration.holding_id == holding_id)
                    .map(|h| (h.host.clone(), h.registration.slug.clone()))
            })
            .collect(),
        #[cfg(not(feature = "existing-business"))]
        organization_targets: BTreeSet::new(),
        authority_flow_preview_targets: config
            .holdings
            .iter()
            .map(|h| (h.host.clone(), h.registration.slug.clone()))
            .collect(),
        account_bootstrap: config.account_bootstrap,
        directory_sign_in: directory_sign_in_mounted,
        directory_source: directory_source_mounted,
        directory_connection: directory_connection_mounted,
    });
    let records_search_targets = config.holdings.iter().enumerate().map(|(index, holding)| {
        use erpx_records_server::public::{
            record_search::SearchTarget, record_search_http::RecordSearchBackend,
        };
        let inspector =
            erpx_identity_access_server::public::work_context::HoldingWorkContextInspector::new(
                pools[0].clone(),
                pools[index + 1].clone(),
                holding.registration.holding_id.clone(),
                (*config.policy).clone(),
                clock.clone(),
                config.holdings_registry.clone(),
            ).map_err(|_| "PRIVATE_API_RECORDS_SEARCH_INVALID")?;
        let backend: Arc<dyn RecordSearchBackend> = Arc::new(
            crate::records_search::RecordsSearchBackend::new(
                config.policy.clone(), inspector, clock.clone(),
            ),
        );
        Ok((SearchTarget {
            host: holding.host.clone(),
            holding_slug: holding.registration.slug.clone(),
        }, backend))
    }).collect::<Result<Vec<_>, &'static str>>()?;
    let router = router.merge(
        erpx_records_server::public::record_search_http::router_for_holdings(records_search_targets)
            .map_err(|_| "PRIVATE_API_RECORDS_SEARCH_INVALID")?,
    );
    // The Finance expansion route is Company-keyed, so it needs one pool per
    // Company. A Company registered under several Holdings is not an error for
    // this route: the first registered Holding's pool serves it, which is
    // deterministic and lets the disposable test fixture register the same
    // fixture Company under every leased Holding.
    let mut expansion_pools = BTreeMap::new();
    for (index, holding) in config.holdings.iter().enumerate() {
        if let Some(companies) = config.finance_journal_reads.get(&holding.registration.holding_id) {
            for company in companies {
                expansion_pools
                    .entry(company.as_str().to_owned())
                    .or_insert_with(|| pools[index + 1].clone());
            }
        }
    }
    let router = router.merge(
        erpx_finance_server::public::expansion_close_http::expansion_close_router(Arc::new(
            FinanceExpansionReads(expansion_pools),
        )),
    );
    let router = crate::native_lane_mounts::mount(router, config, pools)?;
    Ok(CheckedAssembly {
        router: router.layer(middleware::from_fn_with_state(state, boundary)),
        #[cfg(feature = "files-scan-worker")]
        files_workers,
    })
}
struct FinanceExpansionReads(BTreeMap<String, DatabasePool>);

impl erpx_finance_server::public::expansion_close_http::ExpansionCloseHttpBackend for FinanceExpansionReads {
    fn pending<'a>(
        &'a self,
        company: &'a str,
        start: &'a str,
        end: &'a str,
    ) -> erpx_finance_server::public::expansion_close_http::ExpansionClosePendingFuture<'a> {
        use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgUnitOfWork, TransactionOptions};
        Box::pin(async move {
            let pool = self.0.get(company).ok_or_else(|| BusinessError::new(
                FailureKind::NotFound, "FINANCE_EXPANSION_COMPANY_NOT_FOUND", "Company is unavailable.",
            ))?;
            let (company, start, end) = (company.to_owned(), start.to_owned(), end.to_owned());
            PgUnitOfWork::new(pool.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let (company, start, end) = (company.clone(), start.clone(), end.clone());
                    Box::pin(async move {
                        erpx_finance_server::public::expansion_close_http::read_expansion_close_pending(
                            connection, &company, &start, &end,
                        ).await.map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(|failure| match failure {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => BusinessError::new(
                        FailureKind::Unavailable, "FINANCE_EXPANSION_CLOSE_UNAVAILABLE",
                        "The expansion-close read is unavailable.",
                    ),
                })
        })
    }
}

#[derive(Clone)]
struct SharedClock(Arc<dyn Clock + Send + Sync>);
impl Clock for SharedClock {
    fn now(&self) -> TimestampMillis {
        self.0.now()
    }
}
struct Boundary {
    service_package_provider_host: Option<String>,
    account_mfa: bool,
    policy: Arc<AccountPolicy>,
    sso_product_hosts: BTreeSet<String>,
    test_profile: bool,
    oasis_demo_staging: bool,
    holding_browser_selection: bool,
    loopback: String,
    permits: Arc<Semaphore>,
    timeout: Duration,
    finance_targets: BTreeSet<(String, String)>,
    finance_service_invoice_targets: BTreeSet<(String, String)>,
    finance_service_invoice_post_targets: BTreeSet<(String, String)>,
    finance_service_receipt_targets: BTreeSet<(String, String)>,
    finance_post_targets: BTreeSet<(String, String)>,
    finance_create_targets: BTreeSet<(String, String)>,
    finance_edit_targets: BTreeSet<(String, String)>,
    finance_reversal_targets: BTreeSet<(String, String)>,
    pos_targets: BTreeSet<(String, String)>,
    operations_targets: BTreeSet<(String, String)>,
    platform_targets: BTreeSet<(String, String)>,
    holding_targets: BTreeSet<(String, String)>,
    crm_targets: BTreeSet<(String, String)>,
    crm_command_targets: BTreeSet<(String, String)>,
    crm_identity_targets: BTreeSet<(String, String)>,
    crm_intake_targets: BTreeSet<(String, String)>,
    crm_activity_command_targets: BTreeSet<(String, String)>,
    crm_activity_workspace_targets: BTreeSet<(String, String)>,
    quality_work_context_targets: BTreeSet<(String, String)>,
    marketing_command_targets: BTreeSet<(String, String)>,
    brand_targets: BTreeSet<(String, String)>,
    branding_targets: BTreeSet<(String, String)>,
    bank_targets: BTreeSet<(String, String)>,
    generic_payment_targets: BTreeSet<(String, String)>,
    due_draft_targets: BTreeSet<(String, String)>,
    bank_workspace_targets: BTreeSet<(String, String)>,
    service_read_targets: BTreeSet<(String, String)>,
    work_role_targets: BTreeSet<(String, String)>,
    service_workspace_targets: BTreeSet<(String, String)>,
    service_parts_posting_targets: BTreeSet<(String, String)>,
    service_parts_prerequisite_targets: BTreeSet<(String, String)>,
    service_stock_setup_targets: BTreeSet<(String, String)>,
    service_initial_count_targets: BTreeSet<(String, String)>,
    field_files_targets: BTreeSet<(String, String)>,
    generic_attachment_targets: BTreeSet<(String, String)>,
    withdrawal_targets: BTreeSet<(String, String)>,
    field_attachment_targets: BTreeSet<(String, String)>,
    field_attachment_bind_targets: BTreeSet<(String, String)>,
    service_work_targets: BTreeSet<(String, String)>,
    service_source_record_targets: BTreeSet<(String, String)>,
    service_detail_targets: BTreeSet<(String, String)>,
    service_reservation_targets: BTreeSet<(String, String)>,
    service_issue_targets: BTreeSet<(String, String)>,
    service_request_targets: BTreeSet<(String, String)>,
    service_order_create_targets: BTreeSet<(String, String)>,
    service_visit_targets: BTreeSet<(String, String)>,
    service_billing_targets: BTreeSet<(String, String)>,
    service_agreement_review_targets: BTreeSet<(String, String)>,
    service_agreement_create_targets: BTreeSet<(String, String)>,
    support_ticket_targets: BTreeSet<(String, String)>,
    support_incident_targets: BTreeSet<(String, String)>,
    support_session_targets: BTreeSet<(String, String)>,
    support_sla_targets: BTreeSet<(String, String)>,
    support_evidence_targets: BTreeSet<(String, String)>,
    support_ticket_portal_targets: BTreeSet<(String, String)>,
    inventory_availability_targets: BTreeSet<(String, String)>,
    inventory_stock_targets: BTreeSet<(String, String)>,
    stock_count_targets: BTreeSet<(String, String)>,
    organization_targets: BTreeSet<(String, String)>,
    authority_flow_preview_targets: BTreeSet<(String, String)>,
    account_bootstrap: bool,
    directory_sign_in: bool,
    directory_source: bool,
    directory_connection: bool,
}
enum BoundaryDenial {
    InvalidAuthority,
    ProxyMetadata,
    NotFound,
}
impl BoundaryDenial {
    fn into_response(self) -> Response {
        match self {
            Self::InvalidAuthority => {
                rejected(StatusCode::BAD_REQUEST, "INVALID_REQUEST_AUTHORITY")
            }
            Self::ProxyMetadata => rejected(StatusCode::FORBIDDEN, "UNTRUSTED_PROXY_METADATA"),
            Self::NotFound => (StatusCode::NOT_FOUND, "Not Found").into_response(),
        }
    }
}
fn validate_request(state: &Boundary, request: &Request) -> Result<(), BoundaryDenial> {
    let mut values = request.headers().get_all(header::HOST).iter();
    let host = values
        .next()
        .and_then(|h| h.to_str().ok())
        .ok_or(BoundaryDenial::InvalidAuthority)?;
    if values.next().is_some()
        || request.uri().authority().is_some()
        || request.uri().scheme().is_some()
        || request.headers().get_all(header::ORIGIN).iter().count() > 1
    {
        return Err(BoundaryDenial::InvalidAuthority);
    }
    if [
        "forwarded",
        "x-forwarded-host",
        "x-forwarded-proto",
        "x-forwarded-port",
        "x-original-host",
    ]
    .iter()
    .any(|h| request.headers().contains_key(*h))
    {
        return Err(BoundaryDenial::ProxyMetadata);
    }
    // System callers (workers, migrations) have no browser WorkContext and
    // cannot set Host from Node fetch. The Company-keyed native command route is
    // therefore reachable on the loopback listener, which is never public.
    let path = request.uri().path();
    if path == erpx_platform_runtime_server::public::native_r3_ready::OPERATOR_READINESS_PATH {
        return if host == state.loopback {
            Ok(())
        } else {
            Err(BoundaryDenial::NotFound)
        };
    }
    let finance_expansion = path.starts_with("/api/v1/companies/")
        && path.ends_with("/finance/expansion-close/pending");
    if finance_expansion && host != state.loopback {
        return Err(BoundaryDenial::NotFound);
    }
    let loopback_system_command = host == state.loopback
        && (path.starts_with("/api/v1/companies/")
            && (path.ends_with("/native-command")
                || path.ends_with("/collaboration/native-command")
                || path.ends_with("/workflow/wave3-command")
                || path.ends_with("/customer-authority/wave3-command")
                || path.ends_with("/collaboration/notification-statement")
                || path.ends_with("/collaboration/owner-write")
                || path.ends_with("/technology/position-gpo")
                || finance_expansion
                || path.ends_with("/finance/owner-write")
                || path.contains("/finance/company-money/"))
            || path.starts_with("/api/v1/holdings/")
                && path.ends_with("/collaboration/notification-statement-by-holding")
            || path.starts_with("/api/v1/holdings/")
                && path.ends_with("/legal/wave3-command-by-holding")
            || path.starts_with("/api/v1/holdings/") && path.ends_with("/workflow/wave3-execute")
            || path.starts_with("/api/v1/holdings/") && path.ends_with("/commercial/owner-write")
            || path.starts_with("/api/v1/holdings/")
                && path.ends_with("/commercial/owner-write-plan")
            || path.starts_with("/api/v1/holdings/") && path.ends_with("/commercial/owner-read")
            || path.starts_with("/api/v1/holdings/") && path.ends_with("/manufacturing/read-plan")
            || path.starts_with("/api/v1/holdings/")
                && path.ends_with("/manufacturing/write-plan")
            || path.starts_with("/api/v1/holdings/") && path.ends_with("/marketing/read-plan")
            || path.starts_with("/api/v1/holdings/") && path.ends_with("/assets/read-plan")
            || path.ends_with("/pos/owner-write")
            || path.ends_with("/organization/owner-write")
            || path.ends_with("/organization/owner-write-plan")
            || path.ends_with("/system/collaboration/owner-write"));
    // Public media content (idx232): booking/forms app hosts embed
    // relative content URLs; their exact Hosts are admitted for this
    // path only. The owner handler still requires an exact
    // registered (host, slug) target before serving bytes.
    let public_content_alias_host = *request.method() == axum::http::Method::GET
        && matches!(
            host,
            "booking-dev-erpx.jesadakorn.com" | "forms-dev-erpx.jesadakorn.com"
        )
        && path.starts_with("/api/public/holdings/")
        && path.contains("/media-publications/")
        && path.ends_with("/content");
    let health_probe_host = *request.method() == axum::http::Method::GET
        && request.uri().path() == "/api/health"
        && matches!(
            host,
            "127.0.0.1:3100"
                | "localhost:3100"
                | "[::1]:3100"
                | "console-dev-erpx.jesadakorn.com"
        );
    if state.policy.audience(host).is_none()
        && !public_content_alias_host
        && !health_probe_host
        && !(host == state.loopback
            && (matches!(request.uri().path(), "/api/health" | "/api/ready")
                || loopback_system_command))
    {
        return Err(BoundaryDenial::NotFound);
    }
    if path == "/api/auth/get-session"
        && !matches!(
            *request.method(),
            axum::http::Method::GET | axum::http::Method::HEAD
        )
    {
        return Err(BoundaryDenial::NotFound);
    }
    let account_mfa = state.account_mfa
        && request.method() == axum::http::Method::POST
        && matches!(
            request.uri().path(),
            "/api/v1/account/iam/mfa/enroll" | "/api/v1/account/iam/mfa/verify"
        );
    let time_preference = path == "/api/v1/account/time-preference";
    let service_packages = state.service_package_provider_host.as_deref() == Some(host)
        && matches!(
            (request.method(), request.uri().path()),
            (
                &axum::http::Method::GET,
                "/api/v1/platform/commercial" | "/api/v1/platform/commercial/packages"
            ) | (
                &axum::http::Method::POST,
                "/api/v1/platform/commercial/packages/preview"
                    | "/api/v1/platform/commercial/packages/apply"
                    | "/api/v1/platform/commercial/legacy-grants/preview"
                    | "/api/v1/platform/commercial/legacy-grants/apply"
            )
        );
    let path_segments = path.split('/').collect::<Vec<_>>();
    let attachment_withdrawal = request.method() == axum::http::Method::POST
        && matches!(path_segments.as_slice(), ["", "api", "v1", "holdings", slug, "attachment-links", id, "withdraw"]
            if !id.is_empty() && state.withdrawal_targets.contains(&(host.to_owned(), (*slug).to_owned())));

    let finance_workspace = match path_segments.as_slice() {
        ["", "api", "v1", "holdings", slug, "finance"]
            if matches!(*request.method(), axum::http::Method::GET | axum::http::Method::HEAD) =>
        {
            state.finance_targets.contains(&(host.to_owned(), (*slug).to_owned()))
        }
        ["", "api", "v1", "holdings", slug, "finance", "journals"]
            if request.method() == axum::http::Method::GET =>
        {
            state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "finance",
            "sales",
            "invoices",
        ] if matches!(
            request.method(),
            &axum::http::Method::GET | &axum::http::Method::POST
        ) =>
        {
            state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        ["", "api", "v1", "holdings", slug, "finance", "field-work"]
            if request.method() == axum::http::Method::GET =>
        {
            let key = (host.to_owned(), (*slug).to_owned());
            state.finance_targets.contains(&key)
                && state.finance_service_invoice_targets.contains(&key)
        }
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "finance",
            "invoices",
            id,
            "workspace",
        ] if !id.is_empty() => state
            .finance_service_invoice_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "finance",
            "journals",
            id,
            "workspace",
        ] if !id.is_empty() => state
            .finance_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        ["", "api", "v1", "holdings", slug, "finance", "journals", id] if !id.is_empty() => {
            state
                .service_issue_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
                && state
                    .finance_targets
                    .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        _ => false,
    };
    let finance_field_journal_flow = matches!(
        request.method(),
        &axum::http::Method::GET | &axum::http::Method::POST
    ) && match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "finance",
            "journals",
            id,
            "flow",
        ] if !id.is_empty() => state
            .finance_service_invoice_post_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let finance_invoice_post = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "invoices",
                id,
                "post" | "flow" | "confirm-no-charge",
            ] if !id.is_empty() => state
                .finance_service_invoice_post_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_receipt_review = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "bank",
                "statements",
                "import",
            ],
        )
        | (&axum::http::Method::POST, ["", "api", "v1", "holdings", slug, "finance", "payments"]) => {
            state
                .finance_service_receipt_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payments",
                _id,
                "workspace" | "runtime",
            ],
        ) => state
            .finance_service_receipt_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "invoices",
                id,
                "payment-runtime",
            ],
        ) if !id.is_empty() => state
            .finance_service_receipt_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "sales",
                "receipts",
                id,
                "workspace" | "runtime",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payments",
                id,
                "approve" | "release" | "confirm",
            ],
        ) if !id.is_empty() => state
            .finance_service_receipt_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let finance_invoice_runtime = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "invoices",
                id,
                "post-runtime",
            ] if !id.is_empty() => state
                .finance_service_invoice_post_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_create = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "finance", "journals"] => state
                .finance_create_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_edit = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journals",
                id,
                "edit",
            ] if !id.is_empty() => state
                .finance_edit_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_post = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journals",
                id,
                "post",
            ] if !id.is_empty() => state
                .finance_post_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_reverse = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journals",
                id,
                "reverse",
            ] if !id.is_empty() => state
                .finance_reversal_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    // Journal operations have separate opt-ins even where they share a router.
    let journal_admission = match (request.method(), path_segments.as_slice()) {
        (&axum::http::Method::POST, ["", "api", "v1", "holdings", _, "finance", "journals"]) => {
            Some(finance_create)
        }
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", _, "finance", "journals", id, operation],
        ) if !id.is_empty() => match *operation {
            "edit" => Some(finance_edit),
            "post" => Some(finance_post),
            "reverse" => Some(finance_reverse),
            _ => None,
        },
        (
            &axum::http::Method::GET | &axum::http::Method::HEAD,
            ["", "api", "v1", "holdings", _, "finance", "journals", id],
        ) if !id.is_empty() => Some(finance_workspace),
        _ => None,
    };
    if journal_admission == Some(false) {
        return Err(BoundaryDenial::NotFound);
    }
    let service_read = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "orders",
            id,
            "detail",
        ] if !id.is_empty() => state
            .service_detail_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "workspace",
        ] => state
            .service_workspace_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "orders",
            id,
            "source-record",
        ] if !id.is_empty() => state
            .service_source_record_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        ["", "api", "v1", "holdings", slug, "field-service", "work"] => state
            .service_work_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            order,
            kind @ ("reservations" | "issues"),
            reservation,
        ] if !order.is_empty()
            && !reservation.is_empty()
            && (kind == &"reservations"
                || state
                    .service_issue_targets
                    .contains(&(host.to_owned(), (*slug).to_owned()))) =>
        {
            state
                .service_read_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "agreements",
            "creates",
            key,
        ] if !key.is_empty() => state
            .service_agreement_create_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "agreements",
            "reviews",
            key,
        ] if !key.is_empty() => state
            .service_agreement_review_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "billings",
            key,
        ] if !key.is_empty() => state
            .service_billing_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "visits",
            key,
        ] if !key.is_empty() => state
            .service_visit_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "requests",
            key,
        ] if !key.is_empty() => state
            .service_request_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "orders",
            key,
        ] if !key.is_empty() => state
            .service_order_create_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let service_parts_posting = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "parts-setup",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "parts-setup",
                "existing",
            ],
        ) => state
            .service_parts_posting_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let service_parts_prerequisite = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "parts-setup",
                "prerequisites",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "parts-setup",
                "charts" | "accounts" | "periods" | "rates",
            ],
        ) => state
            .service_parts_prerequisite_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let service_initial_count = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "initial-physical-stock",
            ],
        )
        | (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "initial-physical-stock",
                _,
            ],
        )
        | (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "initial-physical-stock",
                _,
                "stock-count",
            ],
        )
        | (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "initial-physical-stock",
                _,
                "flow",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "initial-physical-stock",
                _,
                "update" | "submit" | "approve" | "post" | "reject" | "cancel",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "initial-physical-stock",
                _,
                "stock-count",
                "flow" | "submit" | "approve" | "post" | "reject" | "cancel",
            ],
        ) => state
            .service_initial_count_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let service_initial_count =
        service_initial_count && request.uri().path().split('/').nth(7) != Some("masters");
    let service_stock_setup = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "customer-preparation",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "customer-preparation",
                "confirmations",
            ],
        )
        | (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "parts-setup",
                "stock",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "parts-setup",
                "masters",
                "products" | "warehouses",
            ],
        ) => state
            .service_stock_setup_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let service_reserve = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "field-service"] => state
                .service_reservation_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let field_files = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "attachment-sets",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "attachment-sets",
                _,
                "files",
            ],
        )
        | (
            &axum::http::Method::PUT,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "uploads",
                _,
                "content",
            ],
        )
        | (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "attachment-links",
                _,
                "status" | "content",
            ],
        ) => state
            .field_files_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payment-files",
                "attachment-sets",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payment-files",
                "attachment-sets",
                _,
                "files",
            ],
        )
        | (
            &axum::http::Method::PUT,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payment-files",
                "uploads",
                _,
                "content",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payment-files",
                "attachment-links",
                _,
                "withdraw",
            ],
        )
        | (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payment-files",
                "attachment-links",
                _,
                "status" | "content",
            ],
        ) => {
            state
                .field_files_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
                && state
                    .finance_service_receipt_targets
                    .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journal-files",
                "attachment-sets",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journal-files",
                "attachment-sets",
                _,
                "files",
            ],
        )
        | (
            &axum::http::Method::PUT,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journal-files",
                "uploads",
                _,
                "content",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journal-files",
                "attachment-links",
                _,
                "withdraw",
            ],
        )
        | (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journal-files",
                "attachment-links",
                _,
                "status" | "content",
            ],
        ) => {
            state
                .field_files_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
                && state
                    .finance_targets
                    .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "journal-files",
                "attachment-sets",
                _,
                "bind",
            ],
        ) => {
            state
                .field_files_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
                && state
                    .finance_targets
                    .contains(&(host.to_owned(), (*slug).to_owned()))
                && state
                    .field_attachment_bind_targets
                    .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        _ => false,
    };
    let field_attachment = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "attachment-links",
                id,
                "status",
            ],
        )
        | (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "attachment-links",
                id,
                "withdraw",
            ],
        ) if !id.is_empty() => state
            .field_attachment_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let field_attachment_bind = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "attachment-sets",
                id,
                "bind",
            ] if !id.is_empty() => state
                .field_attachment_bind_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let field_operations = matches!(
        request.method(),
        &axum::http::Method::GET | &axum::http::Method::POST
    ) && match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "operations",
        ] => state
            .service_source_record_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "operations",
            id,
        ] => {
            !id.is_empty()
                && state
                    .service_source_record_targets
                    .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        _ => false,
    };
    let field_support = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "support",
                id,
            ] => {
                !id.is_empty()
                    && state
                        .service_source_record_targets
                        .contains(&(host.to_owned(), (*slug).to_owned()))
            }
            _ => false,
        };
    let field_work_roles = matches!(
        request.method(),
        &axum::http::Method::GET | &axum::http::Method::POST
    ) && match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "work-roles",
        ]
        | [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "field-service",
            "work-roles",
            "current"
            | "initialize"
            | "companies"
            | "preferences"
            | "workspace-preference"
            | "access"
            | "context",
        ] => state
            .work_role_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        ["", "api", "v1", "workspace-preference"] => state
            .work_role_targets
            .iter()
            .any(|(target_host, _)| target_host == host),
        ["", "api", "v1", "holdings", slug, "workspace-preference"] => state
            .work_role_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        ["", "api", "v1", "holdings", slug, "assignments", "active"] => {
            (state.oasis_demo_staging && host == OASIS_DEMO_HOLDING_HOST && *slug == "oasis-demo")
                || (state.holding_browser_selection
                    && matches!(*request.method(), axum::http::Method::GET | axum::http::Method::HEAD | axum::http::Method::POST)
                    && state.work_role_targets.contains(&(host.to_owned(), (*slug).to_owned())))
        }
        ["", "api", "v1", "holdings", slug, "companies", "active"] => {
            request.method() == axum::http::Method::POST
                && ((state.oasis_demo_staging && host == OASIS_DEMO_HOLDING_HOST && *slug == "oasis-demo")
                    || (state.holding_browser_selection
                        && state.work_role_targets.contains(&(host.to_owned(), (*slug).to_owned()))))
        }
        _ => false,
    };
    let field_evidence = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "executive-evidence",
                "search" | "open",
            ] => state
                .service_source_record_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let field_collaboration_write = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "collaboration",
            ] => state
                .service_source_record_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let field_collaboration = field_evidence
        || field_collaboration_write
        || request.method() == axum::http::Method::GET
            && match request
                .uri()
                .path()
                .split('/')
                .collect::<Vec<_>>()
                .as_slice()
            {
                [
                    "",
                    "api",
                    "v1",
                    "holdings",
                    slug,
                    "field-service",
                    "collaboration" | "inbox-candidates" | "executive",
                ] => state
                    .service_source_record_targets
                    .contains(&(host.to_owned(), (*slug).to_owned())),
                _ => false,
            };
    let field_inbox_state = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "field-service",
                "inbox",
                id,
                "state",
            ] if !id.is_empty() => state
                .service_source_record_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let test_password_hash = state.test_profile
        && request.method() == axum::http::Method::POST
        && request.uri().path() == "/api/v1/test/account-password-hash";
    let bootstrap = state.account_bootstrap
        && (match (request.method(), request.uri().path()) {
            (&axum::http::Method::POST, "/api/auth/sign-in/email" | "/api/auth/sign-out")
            | (
                &axum::http::Method::GET | &axum::http::Method::DELETE,
                "/api/v1/account/device-accounts",
            )
            | (
                &axum::http::Method::POST,
                "/api/v1/account/device-accounts/initialize"
                | "/api/v1/account/device-accounts/active"
                | "/api/v1/account/device-accounts/sign-in",
            )
            | (
                &axum::http::Method::OPTIONS,
                "/api/v1/account/device-accounts"
                | "/api/v1/account/device-accounts/initialize"
                | "/api/v1/account/device-accounts/active"
                | "/api/v1/account/device-accounts/sign-in",
            ) => {
                host == state.policy.account_host
                    || request.uri().path() == "/api/auth/sign-out"
                        && state.policy.audience(host).is_some()
            }
            (&axum::http::Method::POST, "/api/v1/account/legal-enrollment") => {
                host == state.policy.account_host
            }
            (&axum::http::Method::GET, "/api/auth/verify-email") => {
                host == state.policy.account_host
            }
            (&axum::http::Method::GET, "/sso/authorize") => host == state.policy.account_host,
            (&axum::http::Method::GET, "/sso/start" | "/sso/callback") => {
                (state.oasis_demo_staging && host == OASIS_DEMO_HOLDING_HOST)
                    || state.sso_product_hosts.contains(host)
                    || state
                        .policy
                        .holdings
                        .iter()
                        .any(|holding| holding.host == host)
            }
            _ => false,
        } || request.method() == axum::http::Method::GET
            && request
                .uri()
                .path()
                .starts_with("/api/auth/reset-password/")
            && host == state.policy.account_host);
    if matches!(
        path,
        "/api/auth/sign-in/email" | "/api/auth/sign-out" | "/sso/start" | "/sso/authorize" | "/sso/callback"
    ) && !bootstrap
    {
        return Err(BoundaryDenial::NotFound);
    }
    let directory_sign_in = state.directory_sign_in
        && request.method() == axum::http::Method::POST
        && request.uri().path() == "/api/auth/directory/sign-in"
        && host == state.policy.account_host;
    let support_ticket = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "support"] => state
                .support_ticket_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let support_incident = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "support", "incidents"] => state
                .support_incident_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let support_session = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "support", "sessions"] => state
                .support_session_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let support_sla = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "support", "sla"] => state
                .support_sla_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let support_evidence = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "support", "evidence"] => state
                .support_evidence_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let support_ticket_portal = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "support", "ticket-portal"] => state
                .support_ticket_portal_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "support",
                "ticket-portal",
                binding_id,
                "decisions" | "responses",
            ] if !binding_id.is_empty() => state
                .support_ticket_portal_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "customer-portal",
                slug,
                "tickets",
                binding_id,
                "acknowledgements",
            ] if !binding_id.is_empty() => state
                .support_ticket_portal_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let support_attachment = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "support-attachments",
                "attachment-sets",
            ],
        ) => state
            .support_evidence_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "support-attachments",
                "attachment-sets",
                set_id,
                "files",
            ],
        ) if !set_id.is_empty() => state
            .support_evidence_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::PUT,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "support-attachments",
                "uploads",
                upload_id,
                "content",
            ],
        ) if !upload_id.is_empty() => state
            .support_evidence_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "support-attachments",
                "uploads",
                upload_id,
                "scan",
            ],
        ) if !upload_id.is_empty() => state
            .support_evidence_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let finance_opening_balances = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "opening-balances",
                "preview",
            ]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "opening-balances",
                "import",
            ] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_report = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "finance", "reports"] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_money = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "money", "preference"]
            | ["", "api", "v1", "holdings", slug, "money", "convert"]
            | ["", "api", "v1", "holdings", slug, "money", "rates"]
            | ["", "api", "v1", "holdings", slug, "money", "scales"] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_setup = match *request.method() {
        axum::http::Method::GET => match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "charts",
                _,
                "accounts",
            ] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        },
        axum::http::Method::POST => match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "finance", "charts"]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "charts",
                "import",
            ]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "charts",
                _,
                "accounts",
            ]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "charts",
                _,
                "accounts",
                _,
                "status",
            ]
            | ["", "api", "v1", "holdings", slug, "finance", "periods"] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        },
        _ => false,
    };
    let finance_invoice_read = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "finance", "invoices"]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "invoices",
                "aging",
            ] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_sales_invoice_edit = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "finance", "invoices", id]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "invoices",
                id,
                "void",
            ] if !id.is_empty() => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let finance_sales_receipts = match *request.method() {
        axum::http::Method::GET => match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "sales",
                "receipts",
                _,
            ]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "sales",
                "receipts",
                _,
                "export" | "source-entry",
            ] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        },
        axum::http::Method::POST => match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "sales",
                "receipts",
                _,
                "issue",
            ] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        },
        _ => false,
    };
    let finance_sales_defaults = match request.method() {
        &axum::http::Method::GET | &axum::http::Method::POST => {
            match request
                .uri()
                .path()
                .split('/')
                .collect::<Vec<_>>()
                .as_slice()
            {
                [
                    "",
                    "api",
                    "v1",
                    "holdings",
                    slug,
                    "finance",
                    "sales",
                    "defaults",
                ] => state
                    .finance_targets
                    .contains(&(host.to_owned(), (*slug).to_owned())),
                [
                    "",
                    "api",
                    "v1",
                    "holdings",
                    slug,
                    "finance",
                    "sales",
                    "defaults",
                    _,
                    "decide",
                ] => {
                    request.method() == axum::http::Method::POST
                        && state
                            .finance_targets
                            .contains(&(host.to_owned(), (*slug).to_owned()))
                }
                _ => false,
            }
        }
        _ => false,
    };
    let finance_sales_invoice_create = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "sales",
                "invoices",
            ] => state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let brand = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "brand"],
        ) => state
            .brand_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let branding = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "branding"],
        ) => state
            .branding_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (_, ["", "api", "v1", "holdings", slug, "branding-browser", ..])
            if request.headers().get("x-erpx-api-transport").is_some_and(|value| value == "public") =>
        {
            state.branding_targets.contains(&(host.to_owned(), (*slug).to_owned()))
        }
        _ => false,
    };
    let generic_payment = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payments",
                "generic",
            ],
        ) => state
            .generic_payment_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let finance_due_draft = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "finance", "due-drafts"],
        ) => state
            .due_draft_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "due-drafts",
                id,
                "retry" | "cancel",
            ],
        ) if !id.is_empty() => state
            .due_draft_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let finance_supplier_bill = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            ["", "api", "v1", "holdings", slug, "finance", "payables", id],
        ) if !id.is_empty() => state
            .finance_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (&axum::http::Method::POST, ["", "api", "v1", "holdings", slug, "finance", "payables"]) => {
            state
                .finance_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "finance", "payables", id],
        ) if !id.is_empty() => state
            .finance_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "payables",
                id,
                "post" | "void",
            ],
        ) if !id.is_empty() => state
            .finance_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let finance_period_close = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "periods",
                id,
                "workspace",
            ],
        ) if !id.is_empty() => state
            .finance_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "periods",
                id,
                "begin-close" | "cancel-close" | "close" | "reopen",
            ],
        ) if !id.is_empty() => state
            .finance_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let bank = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "bank",
                "statements",
                "generic-import",
            ],
        ) => state
            .bank_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "finance",
                "bank",
                "transactions",
                id,
                "reconcile",
            ],
        ) if !id.is_empty() => state
            .bank_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (&axum::http::Method::GET, ["", "api", "v1", "holdings", slug, "finance", "bank"]) => state
            .bank_workspace_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let inventory_availability = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "inventory",
                "availability" | "movements",
            ] => state
                .inventory_availability_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let inventory_stock = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "inventory",
                "stock-register",
            ],
        ) => state
            .inventory_stock_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "inventory",
                "receipts",
                id,
            ],
        ) if !id.is_empty() => state
            .inventory_stock_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let stock_counts = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "stock-counts"],
        ) => state
            .stock_count_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "stock-counts", id],
        ) if !id.is_empty() && *id != "page" => state
            .stock_count_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET,
            ["", "api", "v1", "holdings", slug, "stock-counts", "page"],
        ) => state
            .stock_count_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "stock-counts", id, action],
        ) if !id.is_empty() && !action.is_empty() => state
            .stock_count_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "stock-counts", "initial-physical"],
        ) => state
            .stock_count_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET,
            ["", "api", "v1", "holdings", slug, "stock-counts", "initial-physical", id],
        ) if !id.is_empty() => state
            .stock_count_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "stock-counts", "initial-physical", id, "flow"],
        ) if !id.is_empty() => state
            .stock_count_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "stock-counts", "initial-physical", id, action],
        ) if !id.is_empty() && !action.is_empty() && *action != "flow" => state
            .stock_count_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let learning = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            ["", "api", "v1", "holdings", slug, "learning", "workspace"],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "learning",
                "eligibility",
                person,
            ],
        ) if !person.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "learning",
                "assignments",
                id,
            ],
        ) if !id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (&axum::http::Method::POST, ["", "api", "v1", "holdings", slug, "learning", "courses"]) => {
            state
                .organization_targets
                .contains(&(host.to_owned(), (*slug).to_owned()))
        }
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "learning", "courses", id],
        ) if !id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "learning", "assignments"],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "learning",
                "certificates",
                id,
                "revoke",
            ],
        ) if !id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "learning", "executive-metric"],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "learning",
                "benefits",
                "consumption",
            ],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let handbook = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "handbook"],
        )
        | (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "handbook", "editors"],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "handbook", id],
        ) if !id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "handbook", id, "actions"],
        ) if !id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let workflow_approvals = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            ["", "api", "v1", "holdings", slug, "workflow", "approvals"],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "workflow",
                "approvals",
                kind,
                record_id,
                "evidence",
            ],
        ) if !kind.is_empty() && !record_id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let organization_setup = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "people",
                "organization",
                "levels",
            ],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "people",
                "organization",
                "templates",
            ],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "people",
                "organization",
                "templates",
                id,
            ],
        ) if !id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "people",
                "organization",
                "templates",
                id,
                "apply",
            ],
        ) if !id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let organization_nodes = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            ["", "api", "v1", "holdings", slug, "people", "organization"],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "people",
                "organization",
                "changes",
            ],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "people",
                "organization",
                "changes",
                "preview",
            ],
        ) => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "people",
                "organization",
                "changes",
                id,
                "review" | "cancel",
            ],
        ) if !id.is_empty() => state
            .organization_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let operations = matches!(
        *request.method(),
        axum::http::Method::GET | axum::http::Method::POST
    ) && match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", slug, "operations"] => state
            .operations_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let platform_operations = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (&axum::http::Method::GET, ["", "api", "v1", "platform", "operations"]) => state
            .platform_targets
            .iter()
            .any(|(target_host, _)| target_host == host),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "platform",
                "operations",
                "provision" | "recover" | "migrate",
            ],
        ) => state
            .platform_targets
            .iter()
            .any(|(target_host, _)| target_host == host),
        _ => false,
    };
    let platform_layouts = *request.method() == axum::http::Method::GET
        && matches!(
            host,
            "admin.jesadakorn.com" | "erpx-internal.jesadakorn.com"
        )
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "platform", "page-layouts", page] => !page.is_empty(),
            _ => false,
        };
    let people_core_read = *request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "people", "hr-settings"] => state
                .holding_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "people",
                "hire-handoffs",
                id,
                "pay-groups",
            ] => {
                !id.is_empty()
                    && state
                        .holding_targets
                        .contains(&(host.to_owned(), (*slug).to_owned()))
            }
            _ => false,
        };
    let crm = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "crm", ..] => state
                .crm_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let collaboration_feed = matches!(
        request.method(),
        &axum::http::Method::GET | &axum::http::Method::HEAD | &axum::http::Method::POST
    ) && match path.split('/').collect::<Vec<_>>().as_slice() {
        ["", "api", "v1", "holdings", _, "feed"]
        | ["", "api", "v1", "holdings", _, "plugins"]
        | ["", "api", "v1", "holdings", _, "posts", _, "comments"] =>
            state.policy.holdings.iter().any(|holding| holding.host == host),
        _ => false,
    };
    let collaboration_page = request.method() == axum::http::Method::GET
        && matches!(
            path.split('/').collect::<Vec<_>>().as_slice(),
            ["", "api", "v1", "holdings", _, "page"]
                | ["", "api", "v1", "holdings", _, "posts", _, "source-entry"]
        )
        && state
            .policy
            .holdings
            .iter()
            .any(|holding| holding.host == host);
    let crm_sales_report = state.oasis_demo_staging
        && host == OASIS_DEMO_HOLDING_HOST
        && request.method() == axum::http::Method::GET
        && request.uri().path() == "/api/v1/holdings/oasis-demo/reports/sales-crm"
        && state
            .crm_targets
            .contains(&(host.to_owned(), "oasis-demo".to_owned()));
    let crm_marketing_report = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "reports",
                "crm-marketing",
            ] => state
                .crm_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let crm_command = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "crm",
                "leads",
                _,
                "changes",
            ] => state
                .crm_command_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "crm",
                "leads",
                _,
                "opportunity",
                "changes",
            ] => state
                .crm_command_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let crm_identity = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "crm",
                "identity",
                "changes",
            ] => state
                .crm_identity_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let crm_intake = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "crm", "leads"] => state
                .crm_intake_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "crm",
                "leads",
                id,
                "qualification",
                "changes",
            ] if !id.is_empty() => state
                .crm_intake_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let crm_activity_command = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "crm", "activities"] => state
                .crm_activity_command_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "crm",
                "activities",
                id,
                "changes",
            ] if !id.is_empty() => state
                .crm_activity_command_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let crm_activity_workspace = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "crm",
                "activities",
            ]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "crm",
                "activities",
                "work",
            ] => state
                .crm_activity_workspace_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let marketing_command = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "marketing",
                "leads",
                _,
                "changes",
            ] => state
                .marketing_command_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let quality = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "quality", ..] => state.policy.audience(host).is_some(),
        _ => false,
    };
    let quality_work_context = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "quality", "work-context", "work"]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "quality",
                "work-context",
                "holds",
                _,
                "detail-core",
            ] => state
                .quality_work_context_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let authority_flow_preview = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "authority", "flows", "preview"] => state
                .authority_flow_preview_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let pms = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "pms", ..] => state.policy.audience(host).is_some(),
        _ => false,
    };
    let legal = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "legal", ..] => state.policy.audience(host).is_some(),
        _ => false,
    };
    let messaging = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "messaging", ..] => {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let customer_timeline = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "customers", _, "timeline"] => {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let customer_notes = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "customer-notes"] => state.policy.audience(host).is_some(),
        _ => false,
    };
    let customer_activity = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "customers", "activity"] => {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let planning = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "planning", "workspace"] => {
            state.policy.audience(host).is_some()
        }
        ["", "api", "v1", "holdings", _, "planning", "evidence", "search"] => {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let projects = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "projects",
                project_id,
                "wbs",
            ] if !project_id.is_empty() => state.policy.audience(host).is_some(),
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "projects",
                project_id,
                "graph",
            ] if !project_id.is_empty() => state.policy.audience(host).is_some(),
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "projects",
                project_id,
                "attachment-sets",
                ..,
            ] if !project_id.is_empty() => state.policy.audience(host).is_some(),
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "projects",
                project_id,
                "attachment-links",
                ..,
            ] if !project_id.is_empty() => state.policy.audience(host).is_some(),
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "projects",
                project_id,
                "work-logs" | "cost-allocations",
            ] if !project_id.is_empty() => matches!(
                state.policy.audience(host),
                Some(erpx_identity_access_server::public::RequestAudience::Holding { .. })
            ),
            _ => false,
        };
    let benefits = matches!(
        *request.method(),
        axum::http::Method::GET | axum::http::Method::POST
    ) && match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "benefits"] => state.policy.audience(host).is_some(),
        _ => false,
    };
    let account_security = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "account", "security"]
            if matches!(
                *request.method(),
                axum::http::Method::GET | axum::http::Method::POST
            ) =>
        {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let commerce = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::HEAD,
            ["", "api", "v1", "holdings", slug, "commerce", "pending-quotations"],
        ) if !slug.is_empty() => state.policy.holdings.iter().any(|holding| holding.host == host),
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "request-page-currency",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "quality-receipt-origin",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "commerce", "orders"],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "orders",
                order_id,
            ],
        ) if !slug.is_empty() && !order_id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "orders",
                order_id,
                "transition",
            ],
        ) if !slug.is_empty() && !order_id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "orders",
                order_id,
                "reservations",
            ],
        ) if !slug.is_empty() && !order_id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::GET | &axum::http::Method::HEAD | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "sales-service-products",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::GET | &axum::http::Method::HEAD | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "posting-setup",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::GET | &axum::http::Method::HEAD | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "sales-goods-posting-setup",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "posting-setup",
                "charts" | "accounts" | "periods" | "rates",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "sales-posting-setup",
                "charts" | "accounts" | "periods" | "rates" | "defaults",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "commerce",
                "sales-posting-setup",
                "defaults",
                default_id,
                "decide",
            ],
        ) if !slug.is_empty() && !default_id.is_empty() => state.policy.audience(host).is_some(),
        _ => false,
    };
    let pos_owner_write = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (&axum::http::Method::POST, ["", "api", "v1", "holdings", slug, "pos", "owner-write"]) => {
            state
                .policy
                .audience(host)
                .is_some_and(|_| !slug.is_empty())
        }
        _ => false,
    };
    let organization_owner_write = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "organization",
                "owner-write",
            ],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        _ => false,
    };
    let commercial_owner_write = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "commercial", "owner-write"],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "commercial", "owner-write-plan"],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        _ => false,
    };
    let commercial_owner_read = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "commercial", "owner-read"],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        _ => false,
    };
    let manufacturing_owner_read = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "manufacturing", "read-plan"],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        _ => false,
    };
    let marketing_owner_read = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "marketing", "read-plan"],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        _ => false,
    };
    let assets_owner_read = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "assets", "read-plan"],
        ) => state
            .policy
            .audience(host)
            .is_some_and(|_| !slug.is_empty()),
        _ => false,
    };
    let talent = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", _, "talent", "requisitions"],
        ) => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", _, "talent", "requisitions", id],
        ) if !id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", slug, "talent", "candidates", id, "privacy"],
        ) if !slug.is_empty() && !id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::POST,
            ["", "api", "v1", "holdings", _, "talent"],
        ) => state.policy.audience(host).is_some(),
        _ => false,
    };
    let identity_access = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "iam", "assignments"]
            if request.method() == axum::http::Method::GET =>
        {
            state.policy.audience(host).is_some()
        }
        [
            "",
            "api",
            "v1",
            "holdings",
            _,
            "iam",
            "assignments",
            id,
            "revoke",
        ] if request.method() == axum::http::Method::POST && !id.is_empty() => {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let inbox = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", _, "inbox", "summary"]
            | ["", "api", "v1", "holdings", _, "inbox", "notifications"]
            | ["", "api", "v1", "holdings", _, "inbox", "people"]
            | ["", "api", "v1", "holdings", _, "inbox", "notices"] => {
                state.policy.audience(host).is_some()
            }
            ["", "api", "v1", "holdings", _, "inbox", "notices", notice_id]
                if !notice_id.is_empty() =>
            {
                state.policy.audience(host).is_some()
            }
            _ => false,
        };
    let directory_source = state.directory_source
        && request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "iam",
                "connections",
                connection,
                "source",
                "preview",
            ]
            | [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "iam",
                "connections",
                connection,
                "source",
                "reviews",
                _,
                "approve",
            ] if !slug.is_empty() && !connection.is_empty() => {
                state.policy.audience(host).is_some()
            }
            _ => false,
        };
    let technology_directory = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "technology",
                "directory",
                "refresh" | "configure" | "preview" | "submit" | "apply" | "cancel" | "retry",
            ] if !slug.is_empty() => state.policy.audience(host).is_some(),
            _ => false,
        };
    let directory_connection = state.directory_connection
        && request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "iam", "connections"] if !slug.is_empty() => {
                state.policy.audience(host).is_some()
            }
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "iam",
                "connections",
                connection,
                "test" | "activate" | "disable",
            ] if !slug.is_empty() && !connection.is_empty() => {
                state.policy.audience(host).is_some()
            }
            _ => false,
        };
    let ecommerce = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", _, "ecommerce", "catalog"] => {
                state.policy.audience(host).is_some()
            }
            _ => false,
        };
    let procurement = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "procurement",
                "purchase-orders",
                order_id,
                "supplier-promises",
            ],
        ) if !order_id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "supplier-promises",
                order_id,
            ],
        ) if !order_id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "supplier-bills",
                bill_id,
            ],
        ) if !bill_id.is_empty() => state.policy.audience(host).is_some(),
        (
            &axum::http::Method::GET | &axum::http::Method::POST,
            ["", "api", "v1", "holdings", _, "supplier-bills"],
        ) => state.policy.audience(host).is_some(),
        _ => false,
    };
    let manufacturing = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            [
                "",
                "api",
                "v1",
                "holdings",
                _,
                "manufacturing",
                "specifications",
            ] => state.policy.audience(host).is_some(),
            _ => false,
        };
    let agents_root = matches!(*request.method(), axum::http::Method::GET | axum::http::Method::HEAD | axum::http::Method::POST)
        && matches!(state.policy.audience(host), Some(erpx_identity_access_server::public::RequestAudience::Holding { .. }))
        && matches!(path_segments.as_slice(), ["", "api", "v1", "holdings", slug, "agents"] if !slug.is_empty());
    let customer_access = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "customer-access", ..] => {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let sales_review_counts =
        matches!(*request.method(), axum::http::Method::GET | axum::http::Method::HEAD)
            && matches!(state.policy.audience(host), Some(erpx_identity_access_server::public::RequestAudience::Holding { .. }))
            && matches!(
                request.uri().path().split('/').collect::<Vec<_>>().as_slice(),
                ["", "api", "v1", "holdings", slug, "customer-reviews", "counts"] if !slug.is_empty()
            );
    let payroll = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "people", "payroll", ..] => {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let landed_cost_detail = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", _, "landed-costs", id] if !id.is_empty() => {
                state.policy.audience(host).is_some()
            }
            _ => false,
        };
    let holding_people_read = matches!(*request.method(), axum::http::Method::GET | axum::http::Method::HEAD)
        && matches!(state.policy.audience(host), Some(erpx_identity_access_server::public::RequestAudience::Holding { .. }))
        && matches!(
            request.uri().path().split('/').collect::<Vec<_>>().as_slice(),
            ["", "api", "v1", "holdings", slug, "leave", "calendar"]
                | ["", "api", "v1", "holdings", slug, "people-public-directory"] if !slug.is_empty()
        );
    let maintenance = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "maintenance", ..] => {
            state.policy.audience(host).is_some()
        }
        _ => false,
    };
    let assets = match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["", "api", "v1", "holdings", _, "assets", ..] => state.policy.audience(host).is_some(),
        _ => false,
    };
    let pos_command = request.method() == axum::http::Method::POST
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "pos", "cash", "create"] => state
                .pos_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "pos",
                "commands",
                operation,
            ] if !operation.is_empty() => state
                .pos_targets
                .contains(&(host.to_owned(), (*slug).to_owned())),
            _ => false,
        };
    let work_card_preferences = matches!(
        request.method(),
        &axum::http::Method::GET | &axum::http::Method::POST
    ) && match request
        .uri()
        .path()
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "work",
            "card-preferences",
        ] if !slug.is_empty() => state.policy.audience(host).is_some(),
        _ => false,
    };
    let work_navigation = matches!(
        request.method(),
        &axum::http::Method::GET | &axum::http::Method::HEAD | &axum::http::Method::POST
    ) && matches!(
        request.uri().path().split('/').collect::<Vec<_>>().as_slice(),
        ["", "api", "v1", "holdings", slug, "navigation"] if !slug.is_empty()
    )
        && state.policy.audience(host).is_some();
    let work_snapshot = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "work", "native-snapshot"] if !slug.is_empty() => {
                state.policy.audience(host).is_some()
            }
            _ => false,
        };
    let work_home_unread = request.method() == axum::http::Method::GET
        && match request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["", "api", "v1", "holdings", slug, "work", "home-unread"] if !slug.is_empty() => {
                state.policy.audience(host).is_some()
            }
            _ => false,
        };
    let executive_generate = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "executive",
                report_id,
                "generate",
            ],
        ) if !slug.is_empty() && !report_id.is_empty() => state.policy.audience(host).is_some(),
        _ => false,
    };
    let executive_cancel = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::POST,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "executive",
                report_id,
                "cancel",
            ],
        ) if !slug.is_empty() && !report_id.is_empty() => state.policy.audience(host).is_some(),
        _ => false,
    };
    let executive_jobs = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            [
                "",
                "api",
                "v1",
                "holdings",
                slug,
                "executive",
                report_id,
                "jobs",
            ],
        ) if !slug.is_empty() && !report_id.is_empty() => state.policy.audience(host).is_some(),
        _ => false,
    };
    let generic_attachment_reads = match (
        request.method(),
        request
            .uri()
            .path()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice(),
    ) {
        (
            &axum::http::Method::GET,
            ["", "api", "v1", "holdings", slug, "attachment-sets"],
        ) => state
            .generic_attachment_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        (
            &axum::http::Method::GET,
            ["", "api", "v1", "holdings", slug, "attachment-links", id, "content"],
        )
        | (
            &axum::http::Method::GET,
            ["", "api", "v1", "holdings", slug, "attachments", id, "content"],
        ) if !id.is_empty() => state
            .generic_attachment_targets
            .contains(&(host.to_owned(), (*slug).to_owned())),
        _ => false,
    };
    let allowed = (matches!(
        request.uri().path(),
        "/api/auth/get-session" | "/api/health" | "/api/ready"
    ) || account_mfa
        || time_preference
        || pos_command
        || operations
        || platform_operations
        || platform_layouts
        || people_core_read
        || crm
        || crm_sales_report
        || crm_marketing_report
        || collaboration_feed
        || collaboration_page
        || crm_command
        || crm_identity
        || crm_intake
        || crm_activity_command
        || crm_activity_workspace
        || marketing_command
        || maintenance
        || assets
        || payroll
        || landed_cost_detail
        || holding_people_read
        || agents_root
        || attachment_withdrawal
        || generic_attachment_reads
        || quality
        || quality_work_context
        || authority_flow_preview
        || pms
        || legal
        || messaging
        || customer_timeline
        || customer_notes
        || customer_activity
        || planning
        || manufacturing
        || procurement
        || ecommerce
        || identity_access
        || inbox
        || projects
        || talent
        || benefits
        || account_security
        || commerce
        || executive_generate
        || executive_cancel
        || executive_jobs
        || commercial_owner_write
        || commercial_owner_read
        || manufacturing_owner_read
        || marketing_owner_read
        || assets_owner_read
        || organization_owner_write
        || pos_owner_write
        || customer_access
        || sales_review_counts
        || service_packages
        || field_work_roles
        || work_card_preferences
        || work_navigation
        || work_snapshot
        || work_home_unread
        || field_operations
        || field_support
        || field_collaboration
        || field_inbox_state
        || support_ticket
        || support_incident
        || support_session
        || support_sla
        || support_evidence
        || support_ticket_portal
        || support_attachment
        || inventory_availability
        || inventory_stock
        || stock_counts
        || organization_nodes
        || organization_setup
        || workflow_approvals
        || handbook
        || learning
        || brand
        || branding
        || bank
        || generic_payment
        || finance_due_draft
        || finance_supplier_bill
        || finance_period_close
        || finance_workspace
        || finance_invoice_read
        || finance_opening_balances
        || finance_report
        || finance_money
        || finance_setup
        || finance_sales_invoice_create
        || finance_sales_invoice_edit
        || finance_sales_defaults
        || finance_sales_receipts
        || finance_invoice_runtime
        || finance_field_journal_flow
        || finance_invoice_post
        || finance_receipt_review
        || finance_post
        || finance_create
        || finance_edit
        || finance_reverse
        || service_read
        || service_parts_posting
        || service_parts_prerequisite
        || service_stock_setup
        || service_initial_count
        || service_reserve
        || field_files
        || field_attachment
        || field_attachment_bind
        || test_password_hash
        || bootstrap
        || directory_sign_in
        || directory_source
        || technology_directory
        || directory_connection)
        || !(test_password_hash
            || bootstrap
            || directory_sign_in
            || directory_source
            || directory_connection
            || account_mfa
            || time_preference
            || service_packages
            || field_work_roles
            || field_inbox_state
            || field_evidence
            || field_collaboration_write
            || collaboration_feed && request.method() == axum::http::Method::POST
            || field_operations
            || crm_command
            || crm_identity
            || crm_intake
            || marketing_command
            || support_ticket
            || support_incident
            || support_session
            || support_sla
            || support_evidence
            || authority_flow_preview
            || support_ticket_portal
            || support_attachment
            || organization_setup
            || workflow_approvals
            || handbook
            || learning
            || brand
            || bank
            || generic_payment
            || finance_due_draft
            || finance_supplier_bill
            || finance_period_close
            || finance_field_journal_flow
            || finance_invoice_post
            || finance_receipt_review
            || finance_post
            || finance_create
            || finance_edit
            || finance_reverse
            || finance_opening_balances
            || finance_setup
            || finance_money
            || finance_sales_invoice_create
            || finance_sales_invoice_edit
            || finance_sales_defaults
            || finance_sales_receipts
            || service_reserve
            || service_parts_posting
            || service_parts_prerequisite
            || service_stock_setup
            || service_initial_count
            || field_files
            || field_attachment
            || field_attachment_bind
            || generic_attachment_reads)
        || request.method() == axum::http::Method::POST
            && request.uri().path().ends_with("/customer-360/read-plan")
        || request.method() == axum::http::Method::GET
        || request.method() == axum::http::Method::HEAD;
    if !allowed {
        return Err(BoundaryDenial::NotFound);
    }
    Ok(())
}
async fn boundary(State(state): State<Arc<Boundary>>, request: Request, next: Next) -> Response {
    if let Err(denial) = validate_request(&state, &request) {
        return private(denial.into_response());
    }
    let Ok(permit) = state.permits.clone().try_acquire_owned() else {
        return private(rejected(
            StatusCode::SERVICE_UNAVAILABLE,
            "PRIVATE_API_BUSY",
        ));
    };
    let result = tokio::time::timeout(state.timeout, next.run(request)).await;
    drop(permit);
    private(result.unwrap_or_else(|_| {
        rejected(
            StatusCode::SERVICE_UNAVAILABLE,
            "PRIVATE_API_REQUEST_TIMEOUT",
        )
    }))
}
fn rejected(status: StatusCode, code: &'static str) -> Response {
    (status,axum::Json(serde_json::json!({"error":{"code":code,"message":"The private API request is unavailable."}}))).into_response()
}
fn private(mut response: Response) -> Response {
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

/// Explicit CLI assembly only. This does not install or select the native API
/// for any gateway/Next process, and the mandatory configuration remains leased
/// disposable Development configuration even when this feature is compiled.
/// One native Support SLA drain over the configured Holding databases. The
/// caller supplies a reviewed development configuration; no HTTP route or TS
/// worker is involved.
pub async fn run_support_sla_drain_file(path: &Path) -> Result<String, &'static str> {
    run_support_sla_drain_file_with_profile(path, Profile::Development).await
}

async fn run_support_sla_drain_file_with_profile(
    path: &Path,
    profile: Profile,
) -> Result<String, &'static str> {
    let configuration = DevelopmentApiConfiguration::read_configuration_file(path, profile)?;
    let limits = PoolLimits {
        max_connections: 3,
        acquire_timeout: Duration::from_secs(5),
    };
    let control = configuration
        .control
        .connect(limits)
        .await
        .map_err(|_| "PRIVATE_API_DATABASE_UNAVAILABLE")?;
    let mut pools = vec![control];
    for holding in &configuration.holdings {
        pools.push(
            holding
                .database
                .connect(limits)
                .await
                .map_err(|_| "PRIVATE_API_DATABASE_UNAVAILABLE")?,
        );
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "SUPPORT_SLA_CLOCK_UNAVAILABLE")?
        .as_millis() as i64;
    let mut total = 0_i64;
    for (holding_id, company) in &configuration.support_sla_writes {
        let index = configuration
            .holdings
            .iter()
            .position(|h| &h.registration.holding_id == holding_id)
            .ok_or("PRIVATE_API_SUPPORT_SLA_CONFIGURATION_INVALID")?;
        let mut tx = pools[index + 1]
            .raw()
            .begin()
            .await
            .map_err(|_| "PRIVATE_API_DATABASE_UNAVAILABLE")?;
        total += drain_support_sla(&mut tx, company, now)
            .await
            .map_err(|_| "SUPPORT_SLA_DRAIN_FAILED")?;
        tx.commit()
            .await
            .map_err(|_| "PRIVATE_API_DATABASE_UNAVAILABLE")?;
    }
    Ok(format!(r#"{{"drained":{total}}}"#))
}

/// Durable Support SLA worker. Reuses the owner schedule and the one-shot
/// drain; each tick reopens the reviewed configuration and rechecks the
/// purchase, and a failure backs off without stopping the supervisor.
pub async fn run_support_sla_worker_file(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), &'static str> {
    let now = SystemAccountClock.now().get();
    let mut schedule = SlaDrainSchedule::start(now, DEFAULT_INTERVAL_MS)
        .map_err(|_| "SUPPORT_SLA_SCHEDULE_INVALID")?;
    let mut shutdown = Box::pin(shutdown);
    loop {
        let now = SystemAccountClock.now().get();
        let delay = schedule.next_delay_ms(now);
        if delay > 0 {
            tokio::select! {
                _ = &mut shutdown => return Ok(()),
                _ = tokio::time::sleep(Duration::from_millis(delay as u64)) => continue,
            }
        }
        let outcome = run_sla_drain_tick(&mut schedule, now, |_| async {
            run_support_sla_drain_file_with_profile(path, Profile::Production)
                .await
                .map(|_| 0_i64)
        })
        .await;
        if let Err(error) = outcome {
            eprintln!("production Support SLA worker tick failed: {error}; retrying");
        }
        let next = schedule.next_delay_ms(SystemAccountClock.now().get());
        if next > 0 {
            tokio::select! {
                _ = &mut shutdown => return Ok(()),
                _ = tokio::time::sleep(Duration::from_millis(next as u64)) => {}
            }
        }
    }
}

pub async fn run_development_api_file(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), &'static str> {
    let configuration = DevelopmentApiConfiguration::from_file(path)?;
    let runtime = assemble_development_api(
        configuration,
        Arc::new(SystemAccountClock),
        Arc::new(SystemAuthenticationSecrets),
    )
    .await?;
    let listener = match tokio::net::TcpListener::bind(runtime.listen_address()).await {
        Ok(listener) => listener,
        Err(_) => {
            runtime.close().await;
            return Err("PRIVATE_API_LISTEN_FAILED");
        }
    };
    eprintln!(
        "Private development session API listening on {}; readiness remains unavailable.",
        runtime.listen_address()
    );
    let result = axum::serve(listener, runtime.router())
        .with_graceful_shutdown(shutdown)
        .await;
    runtime.close().await;
    result.map_err(|_| "PRIVATE_API_HTTP_FAILED")
}

/// Default-off native POS Stripe worker. It is a separate bounded ticker; the
/// API process only mounts the HMAC webhook and realm-aware POS commands.
/// One service runs per configured realm (H004 and, when configured, H001).
pub async fn run_pos_stripe_worker_file(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), &'static str> {
    let config = DevelopmentApiConfiguration::from_file(path)?;
    let stripes = pos_stripe_runtime_configs()?;
    if stripes.is_empty() {
        return Err("PRIVATE_API_POS_STRIPE_CONFIGURATION_INVALID");
    }
    let limits = PoolLimits {
        max_connections: 3,
        acquire_timeout: Duration::from_secs(5),
    };
    let control = config
        .control
        .connect(limits)
        .await
        .map_err(|_| "PRIVATE_API_DATABASE_UNAVAILABLE")?;
    let clock = Arc::new(SystemAccountClock);
    let mut services = Vec::new();
    for stripe in stripes {
        let index = config
            .holdings
            .iter()
            .position(|holding| holding.registration.holding_id == stripe.holding)
            .ok_or("PRIVATE_API_POS_STRIPE_CONFIGURATION_INVALID")?;
        let pool = config.holdings[index]
            .database
            .connect(limits)
            .await
            .map_err(|_| "PRIVATE_API_DATABASE_UNAVAILABLE")?;
        let queued = Arc::new(
            erpx_identity_access_server::public::effective_authority::PgQueuedWorkAuthorizer::new(
                control.clone(),
                pool.clone(),
                stripe.holding.clone(),
                clock.clone(),
                config.holdings_registry.clone(),
            ),
        );
        let provider = Arc::new(
            match stripe.live_secret_key {
                Some(live_secret_key) => {
                    erpx_pos_server::public::stripe_provider::StripeApiClient::live(
                        live_secret_key,
                    )
                }
                None => erpx_pos_server::public::stripe_provider::StripeApiClient::test(
                    stripe.secret_key,
                ),
            }
            .map_err(|_| "PRIVATE_API_POS_STRIPE_CONFIGURATION_INVALID")?,
        );
        services.push(crate::pos_stripe::PosStripeService::new(
            stripe.holding,
            stripe.company,
            pool,
            queued,
            provider,
            clock.clone(),
        ));
    }
    let mut shutdown = Box::pin(shutdown);
    loop {
        tokio::select! {
            _ = &mut shutdown => return Ok(()),
            _ = tokio::time::sleep(Duration::from_secs(2)) => {
                for service in &services {
                    if service.run_once(8).await.is_err() {
                        eprintln!("pos Stripe worker cycle failed; retrying");
                    }
                }
            }
        }
    }
}

pub async fn run_oasis_demo_staging_api_file(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), &'static str> {
    let configuration = DevelopmentApiConfiguration::read_configuration_file(path, Profile::OasisDemoStaging)?;
    let runtime = assemble_development_api(
        configuration,
        Arc::new(SystemAccountClock),
        Arc::new(SystemAuthenticationSecrets),
    ).await?;
    let listener = match tokio::net::TcpListener::bind(runtime.listen_address()).await {
        Ok(listener) => listener,
        Err(_) => {
            runtime.close().await;
            return Err("OASIS_DEMO_STAGING_LISTEN_FAILED");
        }
    };
    let result = axum::serve(listener, runtime.router()).with_graceful_shutdown(shutdown).await;
    runtime.close().await;
    result.map_err(|_| "OASIS_DEMO_STAGING_HTTP_FAILED")
}

/// Assemble the private test API from the exact disposable test databases.
/// The same owner routers, Account authority and boundary checks used by
/// development are mounted; only the database binding and environment label
/// differ.
pub async fn run_test_api_file(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), &'static str> {
    let configuration = DevelopmentApiConfiguration::from_test_file(path)?;
    let runtime = assemble_development_api(
        configuration,
        Arc::new(SystemAccountClock),
        Arc::new(SystemAuthenticationSecrets),
    )
    .await?;
    let listener = match tokio::net::TcpListener::bind(runtime.listen_address()).await {
        Ok(listener) => listener,
        Err(_) => {
            runtime.close().await;
            return Err("PRIVATE_API_LISTEN_FAILED");
        }
    };
    eprintln!(
        "Private test session API listening on {}; readiness remains unavailable.",
        runtime.listen_address()
    );
    let result = axum::serve(listener, runtime.router())
        .with_graceful_shutdown(shutdown)
        .await;
    runtime.close().await;
    result.map_err(|_| "PRIVATE_API_HTTP_FAILED")
}

/// Assemble the private production business API from an explicit durable
/// configuration. The same owner routers, Account authority and migration
/// inventory checks used by development are mounted; only the database binding
/// and environment label differ.
pub async fn assemble_production_api(
    config: DevelopmentApiConfiguration,
    clock: Arc<dyn Clock + Send + Sync>,
    secrets: Arc<dyn AuthenticationSecrets>,
) -> Result<DevelopmentApiRuntime, &'static str> {
    if config.profile != Profile::Production {
        return Err("EXPLICIT_PRIVATE_PRODUCTION_API_REQUIRED");
    }
    assemble_development_api(config, clock, secrets).await
}

/// Operator entry for the private production runtime. It binds loopback only
/// and never discovers or modifies the installed service.
pub async fn run_production_api_file(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), &'static str> {
    let configuration = DevelopmentApiConfiguration::from_production_file(path)?;
    let runtime = assemble_production_api(
        configuration,
        Arc::new(SystemAccountClock),
        Arc::new(SystemAuthenticationSecrets),
    )
    .await?;
    let listener = match tokio::net::TcpListener::bind(runtime.listen_address()).await {
        Ok(listener) => listener,
        Err(_) => {
            runtime.close().await;
            return Err("PRIVATE_PRODUCTION_LISTEN_FAILED");
        }
    };
    eprintln!(
        "Private production API listening on {}; readiness remains unavailable.",
        runtime.listen_address()
    );
    let result = axum::serve(listener, runtime.router())
        .with_graceful_shutdown(shutdown)
        .await;
    runtime.close().await;
    result.map_err(|_| "PRIVATE_PRODUCTION_HTTP_FAILED")
}

/// The scoped worker uses the same reviewed Holding registry as the API. Each
/// projection database is explicit, separately leased and HoldingRead-migrated.
pub async fn run_service_count_worker_file(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), &'static str> {
    run_outbox_worker_file(path, shutdown, false, None, Profile::Development).await
}
/// Native position-move apply worker. Drains the reviewed scheduled moves for
/// every registered Holding on a 5s tick; the retained TypeScript drain is
/// retired only after this process is running in the deployment.
pub async fn run_position_move_worker_file(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), &'static str> {
    let config = DevelopmentApiConfiguration::read_configuration_file(path, Profile::Development)?;
    if config.holdings.is_empty() {
        return Err("POSITION_MOVE_WORKER_TARGET_REQUIRED");
    }
    let limits = PoolLimits {
        max_connections: 2,
        acquire_timeout: Duration::from_secs(5),
    };
    let mut pools = Vec::new();
    for holding in &config.holdings {
        let pool = holding
            .database
            .connect(limits)
            .await
            .map_err(|_| "POSITION_MOVE_WORKER_DATABASE_UNAVAILABLE")?;
        pools.push((holding.registration.holding_id.clone(), pool));
    }
    let mut shutdown = std::pin::pin!(shutdown);
    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            _ = tokio::time::sleep(Duration::from_secs(5)) => {}
        }
        let now = SystemAccountClock.now().get();
        for (holding, pool) in &pools {
            match erpx_organization_server::public::position_moves::drain_due_position_moves(
                pool.clone(),
                now,
            )
            .await
            {
                Ok(processed) if processed > 0 => {
                    eprintln!(
                        "{{\"event\":\"position_move_drain\",\"holding\":\"{}\",\"processed\":{processed}}}",
                        holding.as_str()
                    );
                }
                Ok(_) => {}
                Err(error) => {
                    eprintln!(
                        "{{\"event\":\"position_move_drain_failed\",\"holding\":\"{}\",\"code\":\"{}\"}}",
                        holding.as_str(),
                        error.code
                    );
                }
            }
        }
    }
    Ok(())
}

/// Native scheduled routine occurrence worker. Drains one bounded 20-occurrence
/// pass for every registered Holding on a 5s tick. The retained TypeScript
/// scheduler drain is retired only after this process is running in deployment.
pub async fn run_routine_occurrence_worker_file(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), &'static str> {
    run_routine_occurrence_worker_with_profile(path, Profile::Development, shutdown).await
}

pub(crate) async fn run_routine_occurrence_worker_with_profile(
    path: &Path,
    profile: Profile,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), &'static str> {
    let config = DevelopmentApiConfiguration::read_configuration_file(path, profile)?;
    if config.holdings.is_empty() {
        return Err("ROUTINE_OCCURRENCE_WORKER_TARGET_REQUIRED");
    }
    let limits = PoolLimits {
        max_connections: 3,
        acquire_timeout: Duration::from_secs(5),
    };
    let mut pools = Vec::new();
    for holding in &config.holdings {
        let pool = holding
            .database
            .connect(limits)
            .await
            .map_err(|_| "ROUTINE_OCCURRENCE_WORKER_DATABASE_UNAVAILABLE")?;
        pools.push((holding.registration.holding_id.clone(), pool));
    }
    let production = profile == Profile::Production;
    let mut shutdown = std::pin::pin!(shutdown);
    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            _ = tokio::time::sleep(Duration::from_secs(5)) => {}
        }
        let now = SystemAccountClock.now().get();
        for (holding, pool) in &pools {
            match crate::routine_commands::run_routine_occurrence_pass(
                pool.clone(),
                holding.clone(),
                now,
                20,
                production,
            )
            .await
            {
                Ok(pass) if pass.generated > 0 || pass.examined > 0 => {
                    eprintln!(
                        "{{\"event\":\"routine_occurrence_drain\",\"holding\":\"{}\",\"generated\":{},\"examined\":{}}}",
                        holding.as_str(),
                        pass.generated,
                        pass.examined
                    );
                }
                Ok(_) => {}
                Err(error) => {
                    let code = match &error {
                        erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                            error,
                        ) => error.code,
                        erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(
                            error,
                        ) => error.code,
                    };
                    eprintln!(
                        "{{\"event\":\"routine_occurrence_drain_failed\",\"holding\":\"{}\",\"code\":\"{}\"}}",
                        holding.as_str(),
                        code
                    );
                }
            }
        }
    }
    for (_, pool) in pools {
        pool.close().await;
    }
    Ok(())
}

pub async fn run_field_dependency_worker_file(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), &'static str> {
    run_outbox_worker_file(path, shutdown, true, None, Profile::Development)
        .await
        .map_err(|code| match code {
            "COUNT_WORKER_DISTINCT_READ_DATABASE_REQUIRED" => {
                "FIELD_WORKER_DISTINCT_READ_DATABASE_REQUIRED"
            }
            "COUNT_WORKER_SCHEMA_UNAVAILABLE" => "FIELD_WORKER_SCHEMA_UNAVAILABLE",
            "COUNT_WORKER_DATABASE_UNAVAILABLE" => "FIELD_WORKER_DATABASE_UNAVAILABLE",
            "COUNT_WORKER_SCHEMA_MISMATCH" => "FIELD_WORKER_SCHEMA_MISMATCH",
            "COUNT_WORKER_BINDINGS_MISMATCH" => "FIELD_WORKER_BINDINGS_MISMATCH",
            "COUNT_WORKER_QUERY_CANCEL_FAILED" => "FIELD_WORKER_QUERY_CANCEL_FAILED",
            "COUNT_WORKER_CLOSE_TIMEOUT" => "FIELD_WORKER_CLOSE_TIMEOUT",
            other => other,
        })
}
struct FieldDependencyRetry {
    holding: HoldingId,
    event: String,
    dead_at: i64,
    reason: String,
}
/// Operator-only process entry, admitted by the same private configuration,
/// enforced Holding registry and migration checks as the native worker.
pub async fn retry_field_dependency_worker_file(
    path: &Path,
    holding: &str,
    event: &str,
    dead_at: i64,
    reason: &str,
) -> Result<(), &'static str> {
    let holding = HoldingId::new(holding).map_err(|_| "FIELD_RETRY_HOLDING_INVALID")?;
    if event.is_empty()
        || event.len() > 180
        || reason.trim().chars().count() < 3
        || reason.len() > 2000
    {
        return Err("FIELD_RETRY_INPUT_INVALID");
    }
    run_outbox_worker_file(
        path,
        std::future::ready(()),
        true,
        Some(FieldDependencyRetry {
            holding,
            event: event.into(),
            dead_at,
            reason: reason.into(),
        }),
        Profile::Development,
    )
    .await
}
async fn run_outbox_worker_file(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
    field: bool,
    retry: Option<FieldDependencyRetry>,
    profile: Profile,
) -> Result<(), &'static str> {
    let config = DevelopmentApiConfiguration::read_configuration_file(path, profile)?;
    if field {
        if !config.field_service_source_record_reads.values().any(|m| {
            matches!(
                m,
                crate::field_service_source_record::SourceRecordMode::Enforced
            )
        }) {
            return Err("FIELD_WORKER_ENFORCED_SOURCE_TARGET_REQUIRED");
        }
    } else if config.field_service_initial_counts.is_empty() {
        return Err("COUNT_WORKER_TARGET_REQUIRED");
    }
    if let Some(target) = &retry
        && (!field
            || !config
                .holdings
                .iter()
                .any(|h| h.registration.holding_id == target.holding)
            || !matches!(
                config
                    .field_service_source_record_reads
                    .get(&target.holding),
                Some(crate::field_service_source_record::SourceRecordMode::Enforced)
            ))
    {
        return Err("FIELD_RETRY_ENFORCED_HOLDING_REQUIRED");
    }
    // Startup and admission share the same explicit Holding partition. A
    // registered but shadow/disabled Holding must never be drained implicitly.
    let selected = |id: &HoldingId| {
        if field {
            matches!(
                config.field_service_source_record_reads.get(id),
                Some(crate::field_service_source_record::SourceRecordMode::Enforced)
            ) && retry.as_ref().is_none_or(|target| target.holding == *id)
        } else {
            config.field_service_initial_counts.contains_key(id)
        }
    };
    for holding in &config.holdings {
        if selected(&holding.registration.holding_id) && holding.read_database.is_none() {
            return Err("COUNT_WORKER_DISTINCT_READ_DATABASE_REQUIRED");
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");
    let control_files = load_migrations(&root, MigrationTrack::Control)
        .await
        .map_err(|_| "COUNT_WORKER_SCHEMA_UNAVAILABLE")?;
    let write_files = load_migrations(&root, MigrationTrack::HoldingWrite)
        .await
        .map_err(|_| "COUNT_WORKER_SCHEMA_UNAVAILABLE")?;
    let read_files = load_migrations(&root, MigrationTrack::HoldingRead)
        .await
        .map_err(|_| "COUNT_WORKER_SCHEMA_UNAVAILABLE")?;
    let limits = PoolLimits {
        max_connections: 3,
        acquire_timeout: Duration::from_secs(5),
    };
    let control = config
        .control
        .connect(limits)
        .await
        .map_err(|_| "COUNT_WORKER_DATABASE_UNAVAILABLE")?;
    let mut opened = vec![control.clone()];
    let mut worker_names = Vec::<String>::new();
    let run_id = uuid::Uuid::new_v4().simple().to_string();
    let result = async {
        attest_worker_database(&control, WorkerAttestationRequest {
            expected_database: config.control.durable_identity().map(|(database, _)| database.as_str()),
            track: MigrationTrack::Control,
            files: &control_files,
        }).await.map_err(|_| "COUNT_WORKER_SCHEMA_MISMATCH")?;
        let registry = config.holdings_registry.clone();
        PgRequestLease::new(control.clone()).run(move |c| Box::pin(async move {
            lock_holding_binding_sources(c).await?;
            registry.verify_startup(c).await
        })).await.map_err(|_| "COUNT_WORKER_BINDINGS_MISMATCH")?;
        let mut pairs = Vec::new();
        #[cfg(feature="field-push-worker")]
        let mut push_targets=Vec::new();
        #[cfg(feature="field-push-worker")]
        let mut generic_targets=Vec::new();
        for holding in &config.holdings {
            if !selected(&holding.registration.holding_id) { continue; }
            let kind=if field{"field"}else{"count"};
            let write_name = format!("erpx-{kind}-{run_id}-w-{}", holding.registration.holding_id.as_str());
            let read_name = format!("erpx-{kind}-{run_id}-r-{}", holding.registration.holding_id.as_str());
            let write = holding.database.connect_named(limits, &write_name).await.map_err(|_| "COUNT_WORKER_DATABASE_UNAVAILABLE")?;
            opened.push(write.clone());
            worker_names.push(write_name);
            let read = holding.read_database.as_ref().ok_or("COUNT_WORKER_DISTINCT_READ_DATABASE_REQUIRED")?
                .connect_named(limits, &read_name).await.map_err(|_| "COUNT_WORKER_DATABASE_UNAVAILABLE")?;
            opened.push(read.clone());
            worker_names.push(read_name);
            attest_worker_database(&write, WorkerAttestationRequest {
                expected_database: holding.database.durable_identity().map(|(database, _)| database.as_str()),
                track: MigrationTrack::HoldingWrite,
                files: &write_files,
            }).await.map_err(|_| "COUNT_WORKER_SCHEMA_MISMATCH")?;
            attest_worker_database(&read, WorkerAttestationRequest {
                expected_database: holding.read_database.as_ref().and_then(|value| value.durable_identity()).map(|(database, _)| database.as_str()),
                track: MigrationTrack::HoldingRead,
                files: &read_files,
            }).await.map_err(|_| "COUNT_WORKER_SCHEMA_MISMATCH")?;
            #[cfg(feature="field-push-worker")]
            if field {push_targets.push(crate::field_push_worker::FieldPushTarget{
                control:control.raw().clone(),holding:write.raw().clone(),
                audience:format!("holding:{}:{}:{}",config.environment,holding.registration.holding_id.as_str(),holding.host),
                origin:format!("https://{}",holding.host),
                environment:config.environment.clone(),
            });}
            #[cfg(feature="field-push-worker")]
            generic_targets.push(erpx_collaboration_server::public::generic_push_worker::GenericPushTarget{
                control:control.raw().clone(),holding:write.raw().clone(),
                audience:format!("holding:{}:{}:{}",config.environment,holding.registration.holding_id.as_str(),holding.host),
                origin:format!("https://{}",holding.host),
                environment:config.environment.clone(),
            });
            pairs.push((write.raw().clone(), read.raw().clone()));
        }
        if let Some(target)=&retry {
            if pairs.len()!=1{return Err("FIELD_RETRY_EXACT_HOLDING_REQUIRED");}
            let mut c=pairs[0].0.acquire().await.map_err(|_|"FIELD_RETRY_DATABASE_UNAVAILABLE")?;
            let (owned,eligible)=crate::field_dependency_worker::predicates();
            use erpx_platform_shared_server::public::Clock;
            let now=erpx_identity_access_server::public::SystemAccountClock.now().get();
            let audit=format!("native-field-retry-{}",uuid::Uuid::new_v4());
            let applied=erpx_workflow_server::public::service_count_outbox::retry_owned_dead_letter(
                &mut c,&owned,&eligible,erpx_workflow_server::public::service_count_outbox::DeadLetterRetry{
                    event_id:&target.event,dead_letter_at:target.dead_at,now,holding_id:target.holding.as_str(),reason:&target.reason,audit_id:&audit,
                },
            ).await.map_err(|_|"FIELD_RETRY_FAILED")?;
            if !applied{return Err("FIELD_RETRY_NOT_CURRENT_OR_ELIGIBLE");}
        }else if field {
            #[cfg(feature="field-push-worker")]
            {
                let provider=crate::field_push_worker::configured_provider()?;
                if provider.is_none(){eprintln!("FIELD_PUSH_DISABLED: configuration absent; pending jobs retained");}
                let generic_provider=erpx_collaboration_server::public::generic_push_worker::configured_provider()?;
                if generic_provider.is_none(){eprintln!("GENERIC_PUSH_DISABLED: configuration absent; pending jobs retained");}
                let push=async {
                    loop {
                        if let Some(provider)=provider.as_ref(){
                            for target in &push_targets {
                                if crate::field_push_worker::run_once(target,Some(provider),&erpx_identity_access_server::public::SystemAccountClock).await.is_err(){
                                    eprintln!("FIELD_PUSH_TURN_UNAVAILABLE");
                                }
                            }
                        }
                        if let Some(provider)=generic_provider.as_ref(){
                            for target in &generic_targets {
                                if erpx_collaboration_server::public::generic_push_worker::run_once(target,Some(provider),&erpx_identity_access_server::public::SystemAccountClock).await.is_err(){
                                    eprintln!("GENERIC_PUSH_TURN_UNAVAILABLE");
                                }
                            }
                        }
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                };
                tokio::select!{_=shutdown=>{},_=crate::field_dependency_worker::run(pairs,std::future::pending())=>{},_=push=>{}}
            }
            #[cfg(not(feature="field-push-worker"))]
            crate::field_dependency_worker::run(pairs,shutdown).await;
        }else{
            #[cfg(feature="field-push-worker")]
            {
                let generic_provider=erpx_collaboration_server::public::generic_push_worker::configured_provider()?;
                if generic_provider.is_none(){eprintln!("GENERIC_PUSH_DISABLED: configuration absent; pending jobs retained");}
                let push=async {
                    loop {
                        if let Some(provider)=generic_provider.as_ref(){
                            for target in &generic_targets {
                                if erpx_collaboration_server::public::generic_push_worker::run_once(target,Some(provider),&erpx_identity_access_server::public::SystemAccountClock).await.is_err(){
                                    eprintln!("GENERIC_PUSH_TURN_UNAVAILABLE");
                                }
                            }
                        }
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                };
                tokio::select!{_=shutdown=>{},_=crate::service_count_worker::run(pairs,std::future::pending())=>{},_=push=>{}}
            }
            #[cfg(not(feature="field-push-worker"))]
            crate::service_count_worker::run(pairs, shutdown).await;
        }
        Ok(())
    }.await;
    // A dropped SQLx future can leave a backend waiting on a table lock. Cancel
    // only queries carrying this unguessable worker-run identity, using Control
    // so an occupied Holding pool cannot prevent shutdown. Never terminate a
    // backend or cancel another process's query.
    if !worker_names.is_empty() {
        let cancelled = tokio::time::timeout(Duration::from_secs(2),
            sqlx::query("SELECT pg_cancel_backend(pid) FROM pg_stat_activity WHERE application_name=ANY($1) AND usename=current_user AND backend_type='client backend' AND state='active' AND pid<>pg_backend_pid()")
                .bind(&worker_names).fetch_all(control.raw())).await;
        if !matches!(cancelled, Ok(Ok(_))) {
            return Err("COUNT_WORKER_QUERY_CANCEL_FAILED");
        }
    }
    tokio::time::timeout(Duration::from_secs(2), async {
        for pool in opened {
            pool.close().await;
        }
    })
    .await
    .map_err(|_| "COUNT_WORKER_CLOSE_TIMEOUT")?;
    result
}

#[cfg(feature = "files-scan-worker")]
fn group_finance_withdrawal_bindings(
    configs: Vec<crate::finance_journal_create::FinanceJournalCreateConfiguration>,
) -> BTreeMap<HoldingId, BTreeMap<CompanyId, crate::finance_journal_create::FinanceJournalCreateConfiguration>> {
    let mut grouped = BTreeMap::<HoldingId, BTreeMap<CompanyId, _>>::new();
    for config in configs {
        grouped.entry(config.holding.clone()).or_default().insert(config.company.clone(), config);
    }
    grouped
}

#[cfg(feature = "files-scan-worker")]
mod field_files;

#[cfg(feature = "files-scan-worker")]
pub async fn run_field_files_worker_file(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send,
) -> Result<(), &'static str> {
    run_field_files_worker_file_with_profile(path, shutdown, Profile::Development).await
}
#[cfg(feature = "files-scan-worker")]
async fn run_field_files_worker_file_with_profile(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send,
    profile: Profile,
) -> Result<(), &'static str> {
    field_files::run_workers(
        DevelopmentApiConfiguration::read_configuration_file(path, profile)?,
        shutdown,
    )
    .await
}
#[cfg(feature = "files-scan-worker")]
pub async fn run_production_files_worker_file(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send,
) -> Result<(), &'static str> {
    run_field_files_worker_file_with_profile(path, shutdown, Profile::Production).await
}

/// Durable private production Field worker supervisor. Each worker claims its
/// own durable PostgreSQL work; a worker that stops is restarted after a
/// bounded delay until the operator shuts the process down. The supervisor
/// never discovers targets: the explicit production document owns the Holding
/// partition.
/// Production supervisor for the native Organization position-move drain.
/// Mirrors the development `position-move-worker` loop (5s cadence, per
/// registered Holding) and stops with the shared worker watch channel.
async fn run_position_move_supervisor(
    databases: Vec<crate::runtime_database::RuntimeDatabase>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) {
    let limits = PoolLimits {
        max_connections: 2,
        acquire_timeout: Duration::from_secs(5),
    };
    let mut pools = Vec::new();
    for database in databases {
        match database.connect(limits).await {
            Ok(pool) => pools.push(pool),
            Err(_) => {
                eprintln!("production position-move worker unavailable; restarting");
                return;
            }
        }
    }
    loop {
        if *stop.borrow() {
            return;
        }
        let now = SystemAccountClock.now().get();
        for pool in &pools {
            match erpx_organization_server::public::position_moves::drain_due_position_moves(
                pool.clone(),
                now,
            )
            .await
            {
                Ok(processed) if processed > 0 => {
                    eprintln!("{{\"event\":\"position_move_drain\",\"processed\":{processed}}}")
                }
                Ok(_) => {}
                Err(error) => eprintln!(
                    "{{\"event\":\"position_move_drain_failed\",\"code\":\"{}\"}}",
                    error.code
                ),
            }
        }
        tokio::select! {
            _ = stop.changed() => return,
            _ = tokio::time::sleep(Duration::from_secs(5)) => {}
        }
    }
}

/// Native Workflow projection outbox worker entrypoint. Only the ported
/// projection families are claimed; every other family stays with the retained
/// TS supervisor through the static `owned` predicate.
pub async fn run_workflow_projection_worker_file(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), &'static str> {
    run_workflow_projection_worker_with_profile(path, Profile::Development, shutdown).await
}

pub(crate) async fn run_workflow_projection_worker_with_profile(
    path: &Path,
    profile: Profile,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), &'static str> {
    let config = DevelopmentApiConfiguration::read_configuration_file(path, profile)?;
    if config.holdings.is_empty() {
        return Err("WORKFLOW_PROJECTION_TARGET_REQUIRED");
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");
    let write_files = load_migrations(&root, MigrationTrack::HoldingWrite)
        .await
        .map_err(|_| "WORKFLOW_PROJECTION_SCHEMA_UNAVAILABLE")?;
    let read_files = load_migrations(&root, MigrationTrack::HoldingRead)
        .await
        .map_err(|_| "WORKFLOW_PROJECTION_SCHEMA_UNAVAILABLE")?;
    let limits = PoolLimits {
        max_connections: 3,
        acquire_timeout: Duration::from_secs(5),
    };
    let control = config
        .control
        .connect(limits)
        .await
        .map_err(|_| "WORKFLOW_PROJECTION_DATABASE_UNAVAILABLE")?;
    let run_id = uuid::Uuid::new_v4().simple().to_string();
    let mut opened = vec![control.clone()];
    let clock: Arc<dyn Clock + Send + Sync> = Arc::new(SystemAccountClock);
    let result = async {
        let mut holdings = Vec::with_capacity(config.holdings.len());
        for holding in &config.holdings {
            let id = holding.registration.holding_id.as_str();
            let name = format!("erpx-workflow-projection-{run_id}-{id}");
            let write = holding
                .database
                .connect_named(limits, &format!("{name}-w"))
                .await
                .map_err(|_| "WORKFLOW_PROJECTION_DATABASE_UNAVAILABLE")?;
            opened.push(write.clone());
            let read_database = holding
                .read_database
                .as_ref()
                .ok_or("WORKFLOW_PROJECTION_READ_DATABASE_REQUIRED")?;
            let read = read_database
                .connect_named(limits, &format!("{name}-r"))
                .await
                .map_err(|_| "WORKFLOW_PROJECTION_DATABASE_UNAVAILABLE")?;
            opened.push(read.clone());
            let proof = crate::workflow_projection_worker::attest_projection_holding(
                &write,
                id,
                holding
                    .database
                    .durable_identity()
                    .map(|(database, _)| database.as_str()),
                &write_files,
            )
            .await?;
            attest_worker_database(&read, WorkerAttestationRequest {
                expected_database: read_database
                    .durable_identity()
                    .map(|(database, _)| database.as_str()),
                track: MigrationTrack::HoldingRead,
                files: &read_files,
            })
            .await
            .map_err(|_| "WORKFLOW_PROJECTION_READ_SCHEMA_MISMATCH")?;
            holdings.push(crate::workflow_projection_worker::ProjectionHolding {
                holding_id: id.to_owned(),
                holding_slug: holding.registration.slug.clone(),
                write,
                read,
                attestation: proof,
            });
        }
        crate::workflow_projection_worker::record_projection_attestation(
            &control,
            holdings.clone(),
            clock.clone(),
        )
        .await?;
        crate::workflow_projection_worker::run_workflow_projection_supervisor(
            holdings, clock, shutdown,
        )
        .await
    }
    .await;
    for pool in opened {
        pool.close().await;
    }
    result
}

pub async fn run_production_workers_file(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), &'static str> {
    let config = DevelopmentApiConfiguration::from_production_file(path)?;
    if !config
        .field_service_source_record_reads
        .values()
        .any(|mode| {
            matches!(
                mode,
                crate::field_service_source_record::SourceRecordMode::Enforced
            )
        })
    {
        return Err("FIELD_WORKER_ENFORCED_SOURCE_TARGET_REQUIRED");
    }
    let (stop_sender, stop) = tokio::sync::watch::channel(false);
    let mut handles = Vec::new();
    {
        let path = path.to_owned();
        let mut stop = stop.clone();
        handles.push(tokio::spawn(async move {
            loop {
                if *stop.borrow() {
                    return Ok::<(), &'static str>(());
                }
                let mut worker_stop = stop.clone();
                let result = run_outbox_worker_file(
                    &path,
                    async move {
                        let _ = worker_stop.changed().await;
                    },
                    true,
                    None,
                    Profile::Production,
                )
                .await;
                if *stop.borrow() {
                    return Ok(());
                }
                if let Err(code) = result {
                    eprintln!("production Field dependency worker stopped: {code}; restarting");
                }
                tokio::select! {
                    _ = stop.changed() => return Ok(()),
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                }
            }
        }));
    }
    #[cfg(feature = "files-scan-worker")]
    if config.field_files_providers.is_some() {
        let path = path.to_owned();
        let mut stop = stop.clone();
        handles.push(tokio::spawn(async move {
            loop {
                if *stop.borrow() {
                    return Ok::<(), &'static str>(());
                }
                let mut worker_stop = stop.clone();
                let result = run_field_files_worker_file_with_profile(
                    &path,
                    async move {
                        let _ = worker_stop.changed().await;
                    },
                    Profile::Production,
                )
                .await;
                if *stop.borrow() {
                    return Ok(());
                }
                if let Err(code) = result {
                    eprintln!("production Field files worker stopped: {code}; restarting");
                }
                tokio::select! {
                    _ = stop.changed() => return Ok(()),
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                }
            }
        }));
    }
    if !config.field_service_initial_counts.is_empty() {
        let path = path.to_owned();
        let mut stop = stop.clone();
        handles.push(tokio::spawn(async move {
            loop {
                if *stop.borrow() {
                    return Ok::<(), &'static str>(());
                }
                let mut worker_stop = stop.clone();
                let result = run_outbox_worker_file(
                    &path,
                    async move {
                        let _ = worker_stop.changed().await;
                    },
                    false,
                    None,
                    Profile::Production,
                )
                .await;
                if *stop.borrow() {
                    return Ok(());
                }
                if let Err(code) = result {
                    eprintln!("production Field count worker stopped: {code}; restarting");
                }
                tokio::select! {
                    _ = stop.changed() => return Ok(()),
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                }
            }
        }));
    }
    if !config.holdings.is_empty() {
        let databases = config
            .holdings
            .iter()
            .map(|holding| holding.database.clone())
            .collect::<Vec<_>>();
        let mut stop = stop.clone();
        handles.push(tokio::spawn(async move {
            run_position_move_supervisor(databases, stop).await;
            Ok::<(), &'static str>(())
        }));
    }
    if !config.holdings.is_empty() {
        let databases = config
            .holdings
            .iter()
            .map(|holding| holding.database.clone())
            .collect::<Vec<_>>();
        let stop = stop.clone();
        handles.push(tokio::spawn(async move {
            crate::quality_alert_worker::run(databases, stop).await;
            Ok::<(), &'static str>(())
        }));
    }
    if !config.holdings.is_empty() {
        let databases = config
            .holdings
            .iter()
            .map(|holding| holding.database.clone())
            .collect::<Vec<_>>();
        let stop = stop.clone();
        handles.push(tokio::spawn(async move {
            crate::identity_access_review_alerts::run(databases, stop).await;
            Ok::<(), &'static str>(())
        }));
    }
    if !config.holdings.is_empty() {
        let databases = config
            .holdings
            .iter()
            .map(|holding| holding.database.clone())
            .collect::<Vec<_>>();
        let stop = stop.clone();
        handles.push(tokio::spawn(async move {
            crate::staff_task_alert_worker::run(databases, stop).await;
            Ok::<(), &'static str>(())
        }));
    }
    if !config.holdings.is_empty() {
        let path = path.to_owned();
        let mut stop = stop.clone();
        handles.push(tokio::spawn(async move {
            loop {
                if *stop.borrow() {
                    return Ok::<(), &'static str>(());
                }
                let mut worker_stop = stop.clone();
                let result = run_routine_occurrence_worker_with_profile(
                    &path,
                    Profile::Production,
                    async move {
                        let _ = worker_stop.changed().await;
                    },
                )
                .await;
                if *stop.borrow() {
                    return Ok(());
                }
                if let Err(code) = result {
                    eprintln!("production routine occurrence worker stopped: {code}; restarting");
                }
                tokio::select! {
                    _ = stop.changed() => return Ok(()),
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                }
            }
        }));
    }
    if !config.holdings.is_empty() {
        let path = path.to_owned();
        let mut stop = stop.clone();
        handles.push(tokio::spawn(async move {
            loop {
                if *stop.borrow() {
                    return Ok::<(), &'static str>(());
                }
                let mut worker_stop = stop.clone();
                let result = run_workflow_projection_worker_with_profile(
                    &path,
                    Profile::Production,
                    async move {
                        let _ = worker_stop.changed().await;
                    },
                )
                .await;
                if *stop.borrow() {
                    return Ok(());
                }
                if let Err(code) = result {
                    eprintln!("production workflow projection worker stopped: {code}; restarting");
                }
                tokio::select! {
                    _ = stop.changed() => return Ok(()),
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                }
            }
        }));
    }
    shutdown.await;
    let _ = stop_sender.send(true);
    let mut first_error = None;
    for handle in handles {
        match handle.await {
            Ok(Ok(())) => {}
            Ok(Err(code)) => {
                if first_error.is_none() {
                    first_error = Some(code);
                }
            }
            Err(_) => {
                if first_error.is_none() {
                    first_error = Some("PRODUCTION_WORKER_PANICKED");
                }
            }
        }
    }
    first_error.map_or(Ok(()), Err)
}

#[cfg(test)]
mod legal_enrollment_tests {
    use super::hmac_sha256;
    #[test]
    fn hmac_matches_node_vector() {
        use base64::Engine;
        let secret = b"test-secret-private-local-fixtures-only-2026";
        let data = b"eyJhbGciOiJIUzI1NiJ9.eyJzbHVnIjoiaDAwMSIsInNoYXJlSWQiOiJzaGFyZS0xIiwiYXVkIjoiZXJweC1sZWdhbC1lbnJvbGxtZW50IiwiaWF0IjoxNzAwMDAwMDAwLCJleHAiOjE3MDAwMDM2MDB9";
        assert_eq!(
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(hmac_sha256(secret, data)),
            "Ae-5Aa5p-PhWzJcHwonGJlg4MIjyeARMceX2G8vGg6M"
        );
    }
}

#[cfg(test)]
mod control_read_configuration_tests {
    use super::*;

    fn database(url: &str) -> DatabaseDocument {
        serde_json::from_value(serde_json::json!({ "url": url }))
            .expect("database document must decode")
    }

    #[test]
    fn control_read_must_not_alias_the_control_database() {
        let control = database("postgresql://erpx_dev_control_app@127.0.0.1:5432/erpx_dev_control");
        assert!(!control_read_aliases_control(&control, None));
        assert!(control_read_aliases_control(
            &control,
            Some(&database(&control.url))
        ));
        assert!(!control_read_aliases_control(
            &control,
            Some(&database(
                "postgresql://erpx_dev_control_read_app@127.0.0.1:5432/erpx_dev_control_read"
            ))
        ));
    }
}

#[cfg(test)]
mod directory_configuration_tests {
    use super::DevelopmentApiConfiguration;

    fn document() -> serde_json::Value {
        let database = |token: &str| serde_json::json!({"url":format!("postgres://erpx_test_admin:synthetic@127.0.0.1:5432/erpx_dev_rust_{token}"),"leaseToken":token});
        serde_json::json!({
            "version":1,"mode":"development","transport":"direct-loopback",
            "listen":"127.0.0.1:43117","accountHost":"account.example.test",
            "requireEmailVerification":true,"passwordWorkers":1,
            "maximumRequests":8,"requestTimeoutMs":5000,
            "control":database("00000000000000000000000000000000"),
            "holdings":[
                {"holdingId":"h001","slug":"acme","host":"acme.example.test","writeBinding":"HOLDING_H001_DB","readBinding":"HOLDING_H001_READ_DB","filesBinding":"HOLDING_H001_FILES","database":database("11111111111111111111111111111111")},
                {"holdingId":"h002","slug":"northstar","host":"northstar.example.test","writeBinding":"HOLDING_H002_DB","readBinding":"HOLDING_H002_READ_DB","filesBinding":"HOLDING_H002_FILES","database":database("22222222222222222222222222222222")}
            ]
        })
    }

    fn configured() -> serde_json::Value {
        let mut document = document();
        document["directoryProfiles"] = "/run/erpx/directory-profiles.json".into();
        document["directoryProvenanceKeys"] =
            serde_json::json!([{"id": "current", "keyHex": "07".repeat(32)}]);
        document
    }

    #[test]
    fn absent_or_partial_directory_configuration_never_mounts() {
        let parsed = DevelopmentApiConfiguration::parse(&document().to_string()).unwrap();
        assert!(parsed.directory.is_none());
        for key in ["directoryProfiles", "directoryProvenanceKeys"] {
            let mut partial = document();
            let configured = configured();
            partial[key] = configured[key].clone();
            let parsed = DevelopmentApiConfiguration::parse(&partial.to_string()).unwrap();
            assert!(parsed.directory.is_none(), "{key} alone must not mount");
        }
    }

    #[cfg(feature = "directory-ldaps")]
    #[test]
    fn an_explicit_absolute_profile_and_provenance_ring_configure_the_router() {
        let parsed = DevelopmentApiConfiguration::parse(&configured().to_string()).unwrap();
        let directory = parsed.directory.expect("directory configuration");
        assert_eq!(
            directory.profiles,
            std::path::Path::new("/run/erpx/directory-profiles.json")
        );
        assert_eq!(
            directory.provenance_keys,
            vec![("current".to_owned(), [7u8; 32])]
        );
    }

    #[cfg(not(feature = "directory-ldaps"))]
    #[test]
    fn a_configured_directory_requires_the_compiled_feature() {
        assert_eq!(
            DevelopmentApiConfiguration::parse(&configured().to_string()).err(),
            Some("PRIVATE_API_DIRECTORY_FEATURE_REQUIRED")
        );
    }

    #[cfg(feature = "directory-ldaps")]
    #[test]
    fn relative_profile_bad_keys_and_duplicates_are_rejected() {
        for (field, value) in [
            ("directoryProfiles", "relative/directory-profiles.json"),
            ("directoryProvenanceKeys", ""),
        ] {
            let mut document = configured();
            document[field] = value.into();
            assert!(
                DevelopmentApiConfiguration::parse(&document.to_string()).is_err(),
                "{field}"
            );
        }
        for keys in [
            serde_json::json!([]),
            serde_json::json!([{"id": "current", "keyHex": "07"}]),
            serde_json::json!([{"id": "current", "keyHex": "zz".repeat(32)}]),
            serde_json::json!([
                {"id": "current", "keyHex": "07".repeat(32)},
                {"id": "current", "keyHex": "08".repeat(32)}
            ]),
            serde_json::json!([{"id": "bad id", "keyHex": "07".repeat(32)}]),
        ] {
            let mut document = configured();
            document["directoryProvenanceKeys"] = keys;
            assert!(
                DevelopmentApiConfiguration::parse(&document.to_string()).is_err(),
                "{document}"
            );
        }
    }
}
