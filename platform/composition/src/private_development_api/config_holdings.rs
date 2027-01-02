use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(
    not(feature = "existing-business"),
    allow(
        dead_code,
        reason = "Decoded only to reject unavailable graph webhook wiring in this build"
    )
)]
pub(super) struct GraphWebhookDocument {
    holding_id: String,
    company_id: String,
    secret_env: String,
    subscriptions: Vec<GraphWebhookSubscriptionDocument>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(
    not(feature = "existing-business"),
    allow(
        dead_code,
        reason = "Decoded only to reject unavailable graph webhook wiring in this build"
    )
)]
struct GraphWebhookSubscriptionDocument {
    id: String,
    event_type: String,
    company_id: String,
    product: String,
    workflow: String,
    start_node: String,
}
#[cfg(feature = "existing-business")]
pub(super) struct GraphWebhookConfiguration {
    pub(super) holding: HoldingId,
    pub(super) secret: String,
    pub(super) subscriptions: Vec<crate::graph_event::EventSubscription>,
}
#[cfg(feature = "existing-business")]
pub(super) fn graph_webhook_configuration(
    input: GraphWebhookDocument,
    ids: &BTreeSet<String>,
    secret: Option<String>,
) -> Result<GraphWebhookConfiguration, &'static str> {
    const INVALID: &str = "PRIVATE_API_GRAPH_WEBHOOK_CONFIGURATION_INVALID";
    let holding = HoldingId::new(&input.holding_id).map_err(|_| INVALID)?;
    let company = CompanyId::new(&input.company_id).map_err(|_| INVALID)?;
    if !ids.contains(&input.holding_id)
        || input.subscriptions.is_empty()
        || input.subscriptions.len() > 64
    {
        return Err(INVALID);
    }
    let secret_env_valid = input.secret_env.len() <= 128
        && input
            .secret_env
            .strip_prefix("ERPX_GRAPH_WEBHOOK_")
            .is_some_and(|suffix| {
                !suffix.is_empty()
                    && suffix
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
            });
    if !secret_env_valid {
        return Err(INVALID);
    }
    let secret = secret.ok_or(INVALID)?;
    crate::graph_webhook::GraphWebhookSecret::new(secret.clone()).map_err(|_| INVALID)?;
    let mut subscriptions = Vec::new();
    for subscription in input.subscriptions {
        let subscription = crate::graph_event::EventSubscription {
            id: subscription.id,
            event_type: subscription.event_type,
            company: CompanyId::new(&subscription.company_id).map_err(|_| INVALID)?,
            product: subscription.product,
            workflow: subscription.workflow,
            start_node: subscription.start_node,
        };
        if subscription.company != company {
            return Err(INVALID);
        }
        subscription.validate().map_err(|_| INVALID)?;
        subscriptions.push(subscription);
    }
    crate::graph_event::EventSubscriptions::new(subscriptions.clone())
        .map_err(|_| INVALID)?;
    Ok(GraphWebhookConfiguration {
        holding,
        secret,
        subscriptions,
    })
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
pub(super) struct DirectoryConfiguration {
    pub(super) profiles: std::path::PathBuf,
    pub(super) provenance_keys: Vec<(String, [u8; 32])>,
}
/// Default-off native POS Stripe runtime. Each exact realm and its test
/// or live credentials are supplied only by the process environment; absence
/// of the enable flag keeps the previous surface unchanged. The unprefixed
/// `ERPX_POS_STRIPE_*` set remains the H004/Ezze realm; the
/// `ERPX_POS_STRIPE_H001_*` set mounts H001/Acme beside it.
pub(super) struct PosStripeRuntimeConfig {
    pub(super) holding: HoldingId,
    pub(super) company: CompanyId,
    pub(super) realm: erpx_pos_server::public::stripe::StripeRealm,
    pub(super) secret_key: String,
    pub(super) webhook_secret: String,
    pub(super) test_secret_key: Option<String>,
    pub(super) live_secret_key: Option<String>,
    live_webhook_secret: Option<String>,
    pub(super) test_client_id: Option<String>,
    pub(super) live_client_id: Option<String>,
}
struct PosStripeRealmSpec {
    prefix: &'static str,
    secret_key: &'static str,
    webhook_secret: &'static str,
    live_secret_key: &'static str,
    live_webhook_secret: &'static str,
    test_client_id: &'static str,
    live_client_id: &'static str,
    holding_id: &'static str,
    company_id: &'static str,
    holding_slug: &'static str,
    company_slug: &'static str,
    origin: &'static str,
    account_country: &'static str,
    settlement_currency: &'static str,
}
pub(super) fn pos_stripe_runtime_configs() -> Result<Vec<PosStripeRuntimeConfig>, &'static str> {
    if std::env::var("ERPX_POS_STRIPE_RUNTIME_ENABLED")
        .ok()
        .as_deref()
        != Some("true")
    {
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
            test_client_id: "POS_STRIPE_TEST_CLIENT_ID",
            live_client_id: "POS_STRIPE_LIVE_CLIENT_ID",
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
            test_client_id: "POS_STRIPE_H001_TEST_CLIENT_ID",
            live_client_id: "POS_STRIPE_H001_LIVE_CLIENT_ID",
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
        let read_optional = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        let test_secret_key = read_optional(spec.secret_key);
        let test_webhook_secret = read_optional(spec.webhook_secret);
        let live_secret_key = read_optional(spec.live_secret_key);
        let live_webhook_secret = read_optional(spec.live_webhook_secret);
        let test_client_id = read_optional(spec.test_client_id);
        let live_client_id = read_optional(spec.live_client_id);
        let raw_test_secret_key = test_secret_key.clone();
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
            test_secret_key: raw_test_secret_key,
            live_secret_key,
            live_webhook_secret,
            test_client_id,
            live_client_id,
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
pub(super) struct NativeTalentHolding {
    pub(super) host: String,
    pub(super) holding_slug: String,
    pub(super) holding: HoldingId,
}
pub(super) fn native_talent_holdings() -> Result<Vec<NativeTalentHolding>, &'static str> {
    const INVALID: &str = "PRIVATE_API_TALENT_CONFIGURATION_INVALID";
    let raw = match std::env::var("ERPX_NATIVE_TALENT_CONFIG") {
        Ok(raw) => raw,
        Err(std::env::VarError::NotPresent) => return Ok(Vec::new()),
        Err(_) => return Err(INVALID),
    };
    let doc: NativeTalentConfigurationDocument = serde_json::from_str(&raw).map_err(|_| INVALID)?;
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
        || matches!(
            port,
            3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080
        )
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
            || !holding
                .holding_slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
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
pub(super) struct NativePmsRefundContextHolding {
    host: String,
    holding_slug: String,
    holding: HoldingId,
}
pub(super) fn native_pms_refund_context_holdings() -> Result<Vec<NativePmsRefundContextHolding>, &'static str>
{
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
        || matches!(
            port,
            3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080
        )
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
            || !holding
                .holding_slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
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
pub(super) struct NativeAccountProfileConfiguration {
    pub(super) host: String,
    pub(super) holding_slug: String,
}
pub(super) fn native_account_profile_configuration()
-> Result<Option<NativeAccountProfileConfiguration>, &'static str> {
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
        || matches!(
            port,
            3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080
        )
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
        || !doc
            .holding_slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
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
pub(super) struct NativeMarketingPublicHolding {
    pub(super) host: String,
    pub(super) holding_slug: String,
    pub(super) holding: HoldingId,
    pub(super) company: CompanyId,
}
pub(super) fn native_marketing_public_holdings() -> Result<Vec<NativeMarketingPublicHolding>, &'static str> {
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
        || matches!(
            port,
            3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080
        )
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
            || !holding
                .holding_slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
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
pub(super) struct NativeCustomerPortalHolding {
    pub(super) host: String,
    pub(super) holding_slug: String,
    pub(super) holding: Option<HoldingId>,
}
pub(super) fn native_customer_portal_holdings() -> Result<Vec<NativeCustomerPortalHolding>, &'static str> {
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
        || matches!(
            port,
            3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080
        )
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
            && slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    };
    if let Some(holdings) = doc.holdings {
        if doc.host.is_some()
            || doc.holding_slug.is_some()
            || holdings.is_empty()
            || holdings.len() > 64
        {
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
pub(super) struct NativeLegalPortalHolding {
    pub(super) host: String,
    pub(super) holding_slug: String,
    pub(super) holding: HoldingId,
}
pub(super) fn native_legal_portal_holdings() -> Result<Vec<NativeLegalPortalHolding>, &'static str> {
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
        || matches!(
            port,
            3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080
        )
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
            || !holding
                .holding_slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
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
pub(super) struct ConfigurationDocument {
    version: u8,
    mode: String,
    transport: String,
    #[serde(default)]
    environment: Option<String>,
    pub(super) listen: String,
    pub(super) account_host: String,
    require_email_verification: bool,
    password_workers: usize,
    maximum_requests: usize,
    request_timeout_ms: u64,
    control: DatabaseDocument,
    #[serde(default, rename = "controlRead")]
    control_read: Option<DatabaseDocument>,
    pub(super) holdings: Vec<HoldingDocument>,
    #[serde(default)]
    pub(super) product_origins: Vec<ProductOriginDocument>,
    #[serde(default)]
    finance_journal_reads: Vec<FinanceReadDocument>,
    #[serde(default)]
    pos_companies: Option<Vec<FinanceReadDocument>>,
    #[serde(default)]
    crm_companies: Option<Vec<FinanceReadDocument>>,
    #[serde(default)]
    operations_companies: Vec<FinanceReadDocument>,
    #[serde(default)]
    files_companies: Vec<FinanceReadDocument>,
    #[serde(default)]
    legal_companies: Vec<FinanceReadDocument>,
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
    graph_publication_companies: Vec<FinanceReadDocument>,
    #[serde(default)]
    graph_webhook: Option<GraphWebhookDocument>,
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
    finance_journal_creates: Option<Vec<String>>,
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
    inventory_availability_reads: Option<Vec<FinanceReadDocument>>,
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
    #[serde(default)]
    supplementary_menu_extension_fields: Vec<SupplementaryExtensionFieldsDocument>,
    #[serde(default)]
    workspace_query_bindings: Vec<WorkspaceQueryBindingDocument>,
    #[serde(default)]
    workspace_submission_targets: Vec<FinanceReadDocument>,
    #[serde(default)]
    web_bundle_dir: Option<String>,
    #[serde(default)]
    finance_workflow_manifest: Option<String>,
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
        let browser_run = std::env::var("ERPX_BROWSER_SIMULATION_RUN_ID").ok();
        Self::parse_profile_with_browser_run(json, profile, browser_run.as_deref())
    }
    pub(super) fn parse_profile_with_browser_run(
        json: &str,
        profile: Profile,
        browser_run: Option<&str>,
    ) -> Result<Self, &'static str> {
        Self::parse_profile_with_browser_run_inner(json, profile, browser_run, false)
    }
    pub(super) fn parse_profile_with_browser_run_inner(
        json: &str,
        profile: Profile,
        browser_run: Option<&str>,
        synthetic_tls_fixture: bool,
    ) -> Result<Self, &'static str> {
        if json.len() > 32 * 1024 {
            return Err("PRIVATE_API_CONFIGURATION_INVALID");
        }
        let doc: ConfigurationDocument =
            serde_json::from_str(json).map_err(|_| "PRIVATE_API_CONFIGURATION_INVALID")?;
        if doc.holdings.iter().any(|holding| {
            (matches!(holding.product_databases_isolated, Some(true))
                && holding.product_databases.is_empty())
                || (matches!(holding.product_databases_isolated, Some(false))
                    && !holding.product_databases.is_empty())
        }) {
            return Err("SCOPED_PRODUCT_DATABASE_INVALID");
        }
        if profile != Profile::Development
            && profile != Profile::Test
            && doc
                .holdings
                .iter()
                .any(|holding| !holding.product_databases.is_empty())
        {
            return Err("SCOPED_PRODUCT_DATABASE_INVALID");
        }
        #[cfg(not(feature = "finance-field-write"))]
        if !doc.finance_journal_posts.is_empty()
            || !doc.finance_field_service_journal_posts.is_empty()
            || doc
                .finance_journal_creates
                .as_ref()
                .is_some_and(|creates| !creates.is_empty())
            || !doc.finance_journal_edits.is_empty()
            || !doc.finance_journal_reversals.is_empty()
        {
            return Err("PRIVATE_API_FINANCE_CONFIGURATION_INVALID");
        }
        if doc.graph_webhook.is_some()
            && (profile != Profile::Development || !cfg!(feature = "existing-business"))
        {
            return Err("PRIVATE_API_GRAPH_WEBHOOK_CONFIGURATION_INVALID");
        }
        let web_bundle_dir = match &doc.web_bundle_dir {
            Some(raw) => {
                if profile != Profile::Development {
                    return Err("LOCAL_WEB_BUNDLE_CONFIGURATION_INVALID");
                }
                let path = std::path::PathBuf::from(raw);
                if !path.is_absolute() {
                    return Err("LOCAL_WEB_BUNDLE_CONFIGURATION_INVALID");
                }
                Some(path)
            }
            None => None,
        };
        let finance_workflow_manifest = match &doc.finance_workflow_manifest {
            Some(raw) => {
                let path = std::path::PathBuf::from(raw);
                if !path.is_absolute() {
                    return Err("PRIVATE_API_FINANCE_WORKFLOW_MANIFEST_INVALID");
                }
                Some(path)
            }
            None => None,
        };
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
        if synthetic_tls_fixture
            && (profile != Profile::Development
                || doc.account_host != "account.erpxbrowser.test:3102"
                || doc.listen != "127.0.0.1:3102"
                || !doc.product_origins.is_empty()
                || doc.holdings.len() != 3
                || ![
                    ("h001", "acme", "acme.erpxbrowser.test:3102"),
                    ("h002", "northstar", "northstar.erpxbrowser.test:3102"),
                    ("h003", "erpx", "admin.erpxbrowser.test:3102"),
                ]
                .iter()
                .all(|(holding_id, slug, host)| {
                    doc.holdings.iter().any(|holding| {
                        holding.holding_id == *holding_id
                            && holding.slug == *slug
                            && holding.host == *host
                    })
                }))
        {
            return Err("SYNTHETIC_TLS_FIXTURE_CONFIGURATION_INVALID");
        }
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
        let mut scoped_leases = false;
        if profile == Profile::Development {
            let mut leased_slots = usize::from(doc.control.lease_token.is_some())
                + usize::from(
                    doc.control_read
                        .as_ref()
                        .is_some_and(|database| database.lease_token.is_some()),
                );
            for holding in &doc.holdings {
                leased_slots += usize::from(holding.database.lease_token.is_some());
                leased_slots += usize::from(
                    holding
                        .read_database
                        .as_ref()
                        .is_some_and(|database| database.lease_token.is_some()),
                );
                leased_slots += usize::from(
                    holding
                        .projection_database
                        .as_ref()
                        .is_some_and(|database| database.lease_token.is_some()),
                );
            }
            scoped_leases = leased_slots >= 1;
        }
        let control = runtime_database(
            &doc.control,
            profile,
            "EXACT_LEASED_API_DATABASE_REQUIRED",
            browser_run,
            scoped_leases.then_some("control_db"),
        )?;
        let control_read = doc
            .control_read
            .as_ref()
            .map(|document| {
                runtime_database(
                    document,
                    profile,
                    "EXACT_LEASED_API_DATABASE_REQUIRED",
                    browser_run,
                    scoped_leases.then_some("control_read_db"),
                )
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
        if profile == Profile::Development {
            check_development_database(
                &control,
                &doc.control,
                "erpx_dev_control",
                "app",
                "control_db",
                browser_run,
            )?;
            if let (Some(read), Some(document)) = (&control_read, doc.control_read.as_ref()) {
                check_development_database(
                    read,
                    document,
                    "erpx_dev_control_read",
                    "app",
                    "control_read_db",
                    browser_run,
                )?;
            }
        }
        let mut tokens = BTreeSet::new();
        if let Some(token) = &doc.control.lease_token {
            tokens.insert(token.clone());
        }
        if let Some(token) = doc
            .control_read
            .as_ref()
            .and_then(|database| database.lease_token.as_ref())
        {
            if !tokens.insert(token.clone()) {
                return Err("DISTINCT_EXACT_API_HOLDINGS_REQUIRED");
            }
        }
        let mut urls = BTreeSet::from([doc.control.url.clone()]);
        let mut ids = BTreeSet::new();
        let mut slugs = BTreeSet::new();
        let mut hosts = BTreeSet::from([doc.account_host.clone()]);
        let mut writes = BTreeSet::new();
        let mut holdings = Vec::new();
        let mut scoped_names: BTreeSet<String> = BTreeSet::new();
        for name in [
            control.database_name(),
            control_read
                .as_ref()
                .and_then(|database| database.database_name()),
        ]
        .into_iter()
        .flatten()
        {
            scoped_names.insert(name.to_owned());
        }
        let origin_scheme = if synthetic_tls_fixture || !browser_loopback {
            "https"
        } else {
            "http"
        };
        let mut origins = Vec::new();
        for h in doc.holdings {
            let holding_id =
                HoldingId::new(&h.holding_id).map_err(|_| "PRIVATE_API_HOLDING_INVALID")?;
            let write_slot = format!("{}_db", h.holding_id);
            let database = runtime_database(
                &h.database,
                profile,
                "EXACT_LEASED_API_DATABASE_REQUIRED",
                browser_run,
                scoped_leases.then_some(write_slot.as_str()),
            )?;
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
                    check_development_database(
                        &database,
                        &h.database,
                        &format!("erpx_dev_{}_write", h.holding_id),
                        "app",
                        &format!("{}_db", h.holding_id),
                        browser_run,
                    )?;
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
                    let read_slot = format!("{}_read_db", h.holding_id);
                    let selected = runtime_database(
                        &read,
                        profile,
                        "EXACT_LEASED_API_DATABASE_REQUIRED",
                        browser_run,
                        scoped_leases.then_some(read_slot.as_str()),
                    )?;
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
                            check_development_database(
                                &selected,
                                &read,
                                &format!("erpx_dev_{}_read", h.holding_id),
                                "app",
                                &format!("{}_read_db", h.holding_id),
                                browser_run,
                            )?;
                        }
                        Profile::OasisDemoStaging => {
                            check_oasis_database(&selected, &h.holding_id, "read")?
                        }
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
                    let projection_slot = format!("{}_read_db", h.holding_id);
                    let selected = runtime_database(
                        &projection,
                        profile,
                        "EXACT_LEASED_API_DATABASE_REQUIRED",
                        browser_run,
                        scoped_leases.then_some(projection_slot.as_str()),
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
                            check_development_database(
                                &selected,
                                &projection,
                                &format!("erpx_dev_{}_read", h.holding_id),
                                "jobs",
                                &format!("{}_read_db", h.holding_id),
                                browser_run,
                            )?;
                        }
                        Profile::OasisDemoStaging => {
                            return Err("OASIS_DEMO_PROJECTION_DATABASE_UNSUPPORTED");
                        }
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
            for name in [
                database.database_name(),
                read_database
                    .as_ref()
                    .and_then(|selected| selected.database_name()),
                projection_database
                    .as_ref()
                    .and_then(|selected| selected.database_name()),
            ]
            .into_iter()
            .flatten()
            {
                scoped_names.insert(name.to_owned());
            }
            let mut test_product_databases = Vec::new();
            let product_databases = if h.product_databases.is_empty() {
                Vec::new()
            } else if profile == Profile::Test {
                for entry in &h.product_databases {
                    if crate::module_assembly::canonical_product_modules(&entry.product).is_none()
                        || test_product_databases
                            .iter()
                            .any(|(product, _)| product == &entry.product)
                        || !urls.insert(entry.database.url.clone())
                    {
                        return Err("SCOPED_PRODUCT_DATABASE_INVALID");
                    }
                    let selected = runtime_database(
                        &entry.database,
                        profile,
                        "EXACT_TEST_DATABASE_REQUIRED",
                        browser_run,
                        None,
                    )?;
                    let name = selected
                        .database_name()
                        .ok_or("SCOPED_PRODUCT_DATABASE_INVALID")?;
                    if !name.ends_with(&format!("_{}_{}_db", h.holding_id, entry.product))
                        || !scoped_names.insert(name.to_owned())
                    {
                        return Err("SCOPED_PRODUCT_DATABASE_INVALID");
                    }
                    test_product_databases.push((entry.product.clone(), selected));
                }
                Vec::new()
            } else {
                if profile != Profile::Development || !h.database.direct {
                    return Err("SCOPED_PRODUCT_DATABASE_INVALID");
                }
                let mut selected = Vec::new();
                for entry in &h.product_databases {
                    if selected
                        .iter()
                        .any(|binding: &ScopedProductDatabaseBinding| {
                            binding.scope().product() == entry.product
                        })
                    {
                        return Err("SCOPED_PRODUCT_DATABASE_INVALID");
                    }
                    let binding = scoped_product_binding(&h.holding_id, entry)?;
                    let name = binding
                        .database_name()
                        .ok_or("SCOPED_PRODUCT_DATABASE_INVALID")?
                        .to_owned();
                    if !scoped_names.insert(name) {
                        return Err("SCOPED_PRODUCT_DATABASE_INVALID");
                    }
                    for other in [&database, &control] {
                        binding
                            .require_distinct_from(other)
                            .map_err(|_| "SCOPED_PRODUCT_DATABASE_INVALID")?;
                    }
                    if let Some(other) = &read_database {
                        binding
                            .require_distinct_from(other)
                            .map_err(|_| "SCOPED_PRODUCT_DATABASE_INVALID")?;
                    }
                    if let Some(other) = &projection_database {
                        binding
                            .require_distinct_from(other)
                            .map_err(|_| "SCOPED_PRODUCT_DATABASE_INVALID")?;
                    }
                    if let Some(other) = &control_read {
                        binding
                            .require_distinct_from(other)
                            .map_err(|_| "SCOPED_PRODUCT_DATABASE_INVALID")?;
                    }
                    selected.push(binding);
                }
                selected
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
                product_databases,
                test_product_databases,
                product_databases_isolated: h.product_databases_isolated,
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
        let mut pos_command_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>> = BTreeMap::new();
        match doc.pos_companies {
            Some(reads) => {
                for read in reads {
                    let holding = HoldingId::new(&read.holding_id)
                        .map_err(|_| "PRIVATE_API_POS_CONFIGURATION_INVALID")?;
                    let company = CompanyId::new(&read.company_id)
                        .map_err(|_| "PRIVATE_API_POS_CONFIGURATION_INVALID")?;
                    if !ids.contains(&read.holding_id)
                        || !pos_companies
                            .entry(holding.clone())
                            .or_default()
                            .insert(company.clone())
                    {
                        return Err("PRIVATE_API_POS_CONFIGURATION_INVALID");
                    }
                    pos_command_companies
                        .entry(holding)
                        .or_default()
                        .insert(company);
                }
            }
            None if matches!(profile, Profile::Development) => {
                for (holding, companies) in &finance_journal_reads {
                    if !companies.is_empty() {
                        pos_companies.insert(holding.clone(), companies.clone());
                    }
                    if companies.len() == 1 {
                        pos_command_companies.insert(holding.clone(), companies.clone());
                    }
                }
            }
            None => {}
        }
        let mut crm_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>> = BTreeMap::new();
        match doc.crm_companies {
            Some(reads) => {
                for read in reads {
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
            }
            None if matches!(profile, Profile::Development) => {
                for (holding, companies) in &finance_journal_reads {
                    if companies.len() == 1 {
                        crm_companies.insert(holding.clone(), companies.clone());
                    }
                }
            }
            None => {}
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
        let mut files_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>> =
            BTreeMap::new();
        if profile != Profile::Test && !doc.files_companies.is_empty() {
            return Err("PRIVATE_API_FILES_CONFIGURATION_INVALID");
        }
        for read in doc.files_companies {
            let holding = HoldingId::new(&read.holding_id)
                .map_err(|_| "PRIVATE_API_FILES_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&read.company_id)
                .map_err(|_| "PRIVATE_API_FILES_CONFIGURATION_INVALID")?;
            if !ids.contains(&read.holding_id)
                || !files_companies
                    .entry(holding)
                    .or_default()
                    .insert(company)
            {
                return Err("PRIVATE_API_FILES_CONFIGURATION_INVALID");
            }
        }
        let mut legal_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>> = BTreeMap::new();
        for read in doc.legal_companies {
            let holding = HoldingId::new(&read.holding_id)
                .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&read.company_id)
                .map_err(|_| "PRIVATE_API_LEGAL_CONFIGURATION_INVALID")?;
            if !ids.contains(&read.holding_id)
                || !legal_companies
                    .entry(holding)
                    .or_default()
                    .insert(company)
            {
                return Err("PRIVATE_API_LEGAL_CONFIGURATION_INVALID");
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
        let platform_billing_forecast_holdings = doc
            .platform_billing_forecast_holdings
            .map(|customers| {
                let mut unique = BTreeSet::new();
                for id in customers {
                    if id == "h003" || !ids.contains(&id) {
                        return Err("PRIVATE_API_PLATFORM_BILLING_FORECAST_CONFIGURATION_INVALID");
                    }
                    let id = HoldingId::new(&id).map_err(
                        |_| "PRIVATE_API_PLATFORM_BILLING_FORECAST_CONFIGURATION_INVALID",
                    )?;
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
        #[cfg(feature = "existing-business")]
        let mut graph_publication_companies: BTreeMap<HoldingId, BTreeSet<CompanyId>> =
            BTreeMap::new();
        #[cfg(feature = "existing-business")]
        for read in doc.graph_publication_companies {
            let holding = HoldingId::new(&read.holding_id)
                .map_err(|_| "PRIVATE_API_GRAPH_PUBLICATION_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&read.company_id)
                .map_err(|_| "PRIVATE_API_GRAPH_PUBLICATION_CONFIGURATION_INVALID")?;
            if !ids.contains(&read.holding_id)
                || !graph_publication_companies
                    .entry(holding)
                    .or_default()
                    .insert(company)
            {
                return Err("PRIVATE_API_GRAPH_PUBLICATION_CONFIGURATION_INVALID");
            }
        }
        #[cfg(feature = "existing-business")]
        let graph_webhook = match doc.graph_webhook {
            None => None,
            Some(input) => {
                let secret = std::env::var(&input.secret_env).ok();
                Some(graph_webhook_configuration(input, &ids, secret)?)
            }
        };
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
        match doc.finance_journal_creates {
            Some(creates) => {
                for id in creates {
                    let holding = HoldingId::new(id)
                        .map_err(|_| "PRIVATE_API_FINANCE_CONFIGURATION_INVALID")?;
                    if !finance_journal_reads.contains_key(&holding)
                        || !finance_journal_creates.insert(holding)
                    {
                        return Err("PRIVATE_API_FINANCE_CONFIGURATION_INVALID");
                    }
                }
            }
            None if matches!(profile, Profile::Development) => {
                finance_journal_creates.extend(
                    finance_journal_reads
                        .iter()
                        .filter(|(_, companies)| companies.len() == 1)
                        .map(|(holding, _)| holding.clone()),
                );
            }
            None => {}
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
        let mut seeded = BTreeSet::new();
        if field_service_reads.is_empty() && matches!(profile, Profile::Development) {
            for (holding, companies) in &finance_journal_reads {
                if !companies.is_empty() {
                    field_service_reads.insert(holding.clone(), companies.clone());
                    seeded.insert(holding.clone());
                }
            }
        }
        let inv_exact = doc.inventory_availability_reads.as_ref().is_some_and(|reads| {
            reads.len() == 1
                && reads[0].holding_id == "h001"
                && reads[0].company_id == "company"
        });
        let mut inventory_availability_reads: BTreeMap<HoldingId, BTreeSet<CompanyId>> =
            BTreeMap::new();
        match doc.inventory_availability_reads {
            Some(reads) => {
                for read in reads {
                    let holding = HoldingId::new(&read.holding_id).map_err(|_| {
                        "PRIVATE_API_INVENTORY_AVAILABILITY_CONFIGURATION_INVALID"
                    })?;
                    let company = CompanyId::new(&read.company_id).map_err(|_| {
                        "PRIVATE_API_INVENTORY_AVAILABILITY_CONFIGURATION_INVALID"
                    })?;
                    if !ids.contains(&read.holding_id)
                        || !inventory_availability_reads
                            .entry(holding)
                            .or_default()
                            .insert(company)
                    {
                        return Err("PRIVATE_API_INVENTORY_AVAILABILITY_CONFIGURATION_INVALID");
                    }
                }
            }
            None if matches!(profile, Profile::Development) => {
                for (holding, companies) in &finance_journal_reads {
                    if !companies.is_empty() {
                        inventory_availability_reads
                            .insert(holding.clone(), companies.clone());
                    }
                }
            }
            None => {}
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
            && !(synthetic_tls_fixture
                && matches!(profile, Profile::Development)
                && inv_exact)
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
        let mut supplementary_menu_extension_fields: BTreeMap<
            (HoldingId, CompanyId),
            BTreeSet<String>,
        > = BTreeMap::new();
        if doc.supplementary_menu_extension_fields.len() > 64 {
            return Err("PRIVATE_API_SUPPLEMENTARY_MENU_CONFIGURATION_INVALID");
        }
        for entry in doc.supplementary_menu_extension_fields {
            let holding = HoldingId::new(&entry.holding_id)
                .map_err(|_| "PRIVATE_API_SUPPLEMENTARY_MENU_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&entry.company_id)
                .map_err(|_| "PRIVATE_API_SUPPLEMENTARY_MENU_CONFIGURATION_INVALID")?;
            if !ids.contains(&entry.holding_id)
                || entry.extension_fields.is_empty()
                || entry.extension_fields.len()
                    > crate::agent_supplementary_menu::MAX_APPROVED_FIELDS
            {
                return Err("PRIVATE_API_SUPPLEMENTARY_MENU_CONFIGURATION_INVALID");
            }
            let mut fields = BTreeSet::new();
            for field in entry.extension_fields {
                if !crate::agent_supplementary_menu::valid_extension_field(&field)
                    || !fields.insert(field)
                {
                    return Err("PRIVATE_API_SUPPLEMENTARY_MENU_CONFIGURATION_INVALID");
                }
            }
            if supplementary_menu_extension_fields
                .insert((holding, company), fields)
                .is_some()
            {
                return Err("PRIVATE_API_SUPPLEMENTARY_MENU_CONFIGURATION_INVALID");
            }
        }
        #[cfg(not(feature = "existing-business"))]
        if !doc.workspace_query_bindings.is_empty() {
            return Err("PRIVATE_API_WORKSPACE_QUERY_CONFIGURATION_INVALID");
        }
        #[cfg(feature = "existing-business")]
        let mut workspace_query_bindings: BTreeMap<
            (HoldingId, CompanyId),
            BTreeMap<crate::workspace_query::Target, crate::workspace_query::WorkspaceBindingKey>,
        > = BTreeMap::new();
        #[cfg(feature = "existing-business")]
        if doc.workspace_query_bindings.len() > 64 {
            return Err("PRIVATE_API_WORKSPACE_QUERY_CONFIGURATION_INVALID");
        }
        #[cfg(feature = "existing-business")]
        for entry in doc.workspace_query_bindings {
            let holding = HoldingId::new(&entry.holding_id)
                .map_err(|_| "PRIVATE_API_WORKSPACE_QUERY_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&entry.company_id)
                .map_err(|_| "PRIVATE_API_WORKSPACE_QUERY_CONFIGURATION_INVALID")?;
            if !ids.contains(&entry.holding_id)
                || entry.bindings.is_empty()
                || !workspace_query_key_valid(&entry.workspace_id)
                || !supplementary_menu_extension_fields
                    .get(&(holding.clone(), company.clone()))
                    .is_some_and(|fields| !fields.is_empty())
            {
                return Err("PRIVATE_API_WORKSPACE_QUERY_CONFIGURATION_INVALID");
            }
            let supported = [
                crate::workspace_query::pms::PmsOwnerQuery::target(),
                crate::workspace_query::people::PeopleOwnerQuery::target(),
                crate::workspace_query::projects::ProjectsOwnerQuery::target(),
                crate::workspace_query::crm::CrmOwnerQuery::target(),
                crate::workspace_query::procurement::ProcurementOwnerQuery::target(),
                crate::workspace_query::sales::SalesOwnerQuery::target(
                    erpx_sales_server::public::sales_documents::SalesDocumentKind::Quote,
                ),
                crate::workspace_query::sales::SalesOwnerQuery::target(
                    erpx_sales_server::public::sales_documents::SalesDocumentKind::Sales,
                ),
                crate::workspace_query::support::SupportOwnerQuery::target(),
                crate::workspace_query::finance::FinanceOwnerQuery::target(),
                crate::workspace_query::pos::PosOwnerQuery::target(),
            ];
            let mut bindings = BTreeMap::new();
            let mut menus = BTreeSet::new();
            for binding in entry.bindings {
                let target = crate::workspace_query::Target {
                    app: binding.app,
                    module: binding.module,
                    record_type: binding.record_type,
                };
                if !supported.iter().any(|known| known == &target)
                    || !workspace_query_key_valid(&binding.menu_id)
                    || !menus.insert(binding.menu_id.clone())
                    || bindings
                        .insert(
                            target,
                            crate::workspace_query::WorkspaceBindingKey {
                                workspace_id: entry.workspace_id.clone(),
                                menu_id: binding.menu_id,
                            },
                        )
                        .is_some()
                {
                    return Err("PRIVATE_API_WORKSPACE_QUERY_CONFIGURATION_INVALID");
                }
            }
            if workspace_query_bindings
                .insert((holding, company), bindings)
                .is_some()
            {
                return Err("PRIVATE_API_WORKSPACE_QUERY_CONFIGURATION_INVALID");
            }
        }
        #[cfg(not(feature = "existing-business"))]
        if !doc.workspace_submission_targets.is_empty() {
            return Err("PRIVATE_API_WORKSPACE_SUBMISSION_CONFIGURATION_INVALID");
        }
        #[cfg(feature = "existing-business")]
        let mut workspace_submission_targets: BTreeSet<(HoldingId, CompanyId)> = BTreeSet::new();
        #[cfg(feature = "existing-business")]
        if doc.workspace_submission_targets.len() > 64 {
            return Err("PRIVATE_API_WORKSPACE_SUBMISSION_CONFIGURATION_INVALID");
        }
        #[cfg(feature = "existing-business")]
        for entry in doc.workspace_submission_targets {
            let holding = HoldingId::new(&entry.holding_id)
                .map_err(|_| "PRIVATE_API_WORKSPACE_SUBMISSION_CONFIGURATION_INVALID")?;
            let company = CompanyId::new(&entry.company_id)
                .map_err(|_| "PRIVATE_API_WORKSPACE_SUBMISSION_CONFIGURATION_INVALID")?;
            if !ids.contains(&entry.holding_id)
                || !supplementary_menu_extension_fields
                    .get(&(holding.clone(), company.clone()))
                    .is_some_and(|fields| !fields.is_empty())
                || !workspace_submission_targets.insert((holding, company))
            {
                return Err("PRIVATE_API_WORKSPACE_SUBMISSION_CONFIGURATION_INVALID");
            }
        }
        let products = policy.products.clone();
        let field_service_parts_posting_reads: BTreeSet<HoldingId> =
            field_service_reads.keys().cloned().collect();
        let field_service_parts_prerequisite_reads: BTreeSet<HoldingId> =
            field_service_reads.keys().cloned().collect();
        let field_service_stock_reads: BTreeSet<HoldingId> =
            field_service_reads.keys().cloned().collect();
        for holding in field_service_reads.keys() {
            field_service_source_record_reads
                .entry(holding.clone())
                .or_insert(crate::field_service_source_record::SourceRecordMode::Enforced);
        }
        if matches!(profile, Profile::Development) {
            for holding in &seeded {
                field_attachment_binds.entry(holding.clone()).or_insert(false);
            }
            if field_service_workspace_reads.is_empty() {
                field_service_workspace_reads.extend(field_service_reads.keys().cloned());
            }
            if field_service_work_reads.is_empty() {
                field_service_work_reads.extend(field_service_reads.keys().cloned());
            }
            if field_service_detail_reads.is_empty() {
                field_service_detail_reads.extend(field_service_reads.keys().cloned());
            }
        }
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
            pos_command_companies,
            crm_companies,
            operations_companies,
            files_companies,
            legal_companies,
            commerce_companies,
            assets_companies,
            platform_administration_companies,
            platform_billing_forecast_holdings,
            maintenance_companies,
            #[cfg(feature = "existing-business")]
            graph_publication_companies,
            #[cfg(feature = "existing-business")]
            graph_webhook,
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
            synthetic_tls_fixture,
            field_service_workspace_reads,
            field_service_parts_posting_setups,
            field_service_parts_prerequisites,
            field_service_stock_setups,
            field_service_parts_posting_reads,
            field_service_parts_prerequisite_reads,
            field_service_stock_reads,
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
            local_health: profile == Profile::Test || synthetic_tls_fixture,
            installation: None,
            supplementary_menu_extension_fields,
            #[cfg(feature = "existing-business")]
            workspace_query_bindings,
            #[cfg(feature = "existing-business")]
            workspace_submission_targets,
            web_bundle_dir,
            finance_workflow_manifest,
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
    pub(super) fn read_configuration_file(path: &Path, profile: Profile) -> Result<Self, &'static str> {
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
    pub fn web_bundle_dir(&self) -> Option<&Path> {
        self.web_bundle_dir.as_deref()
    }
    pub fn finance_workflow_manifest(&self) -> Option<&Path> {
        self.finance_workflow_manifest.as_deref()
    }
}

#[cfg(test)]
mod supplementary_extension_fields_tests {
    use super::super::DevelopmentApiConfiguration;

    fn document() -> serde_json::Value {
        let database = |name: &str| serde_json::json!({"url":format!("postgres://{name}_app:synthetic@127.0.0.1:5432/{name}"),"direct":true});
        serde_json::json!({
            "version":1,"mode":"development","transport":"direct-loopback",
            "listen":"127.0.0.1:43117","accountHost":"account.example.test",
            "requireEmailVerification":true,"passwordWorkers":1,
            "maximumRequests":8,"requestTimeoutMs":5000,
            "control":database("erpx_dev_control"),
            "holdings":[
                {"holdingId":"h001","slug":"acme","host":"acme.example.test","writeBinding":"HOLDING_H001_DB","readBinding":"HOLDING_H001_READ_DB","filesBinding":"HOLDING_H001_FILES","database":database("erpx_dev_h001_write")},
                {"holdingId":"h002","slug":"northstar","host":"northstar.example.test","writeBinding":"HOLDING_H002_DB","readBinding":"HOLDING_H002_READ_DB","filesBinding":"HOLDING_H002_FILES","database":database("erpx_dev_h002_write")}
            ]
        })
    }

    fn configured(fields: serde_json::Value) -> String {
        let mut document = document();
        document["supplementaryMenuExtensionFields"] = fields;
        document.to_string()
    }

    #[test]
    fn absent_allowlist_defaults_empty() {
        let parsed = DevelopmentApiConfiguration::parse(&document().to_string()).unwrap();
        assert!(parsed.supplementary_menu_extension_fields.is_empty());
        assert!(parsed.supplementary_menu_approved().is_empty());
    }

    #[test]
    fn exact_holding_and_company_scope_is_parsed() {
        let parsed = DevelopmentApiConfiguration::parse(&configured(serde_json::json!([
            {"holdingId":"h001","companyId":"co-1","extensionFields":["shift.note","shift.extra"]}
        ])))
        .unwrap();
        let scoped = parsed.supplementary_menu_approved();
        assert_eq!(scoped.len(), 1);
        assert_eq!(
            scoped.get(&("acme".to_owned(), "co-1".to_owned())),
            Some(&std::collections::BTreeSet::from([
                "shift.extra".to_owned(),
                "shift.note".to_owned()
            ]))
        );
        assert!(!scoped.contains_key(&("acme".to_owned(), "co-2".to_owned())));
        assert!(!scoped.contains_key(&("northstar".to_owned(), "co-1".to_owned())));
    }

    #[test]
    fn core_malformed_duplicate_and_unknown_scope_are_rejected() {
        for fields in [
            serde_json::json!([{"holdingId":"h001","companyId":"co-1","extensionFields":["core.shift.note"]}]),
            serde_json::json!([{"holdingId":"h001","companyId":"co-1","extensionFields":["core_shift_note"]}]),
            serde_json::json!([{"holdingId":"h001","companyId":"co-1","extensionFields":["core-shift.note"]}]),
            serde_json::json!([{"holdingId":"h001","companyId":"co-1","extensionFields":["Shift.Note"]}]),
            serde_json::json!([{"holdingId":"h001","companyId":"co-1","extensionFields":["shift..note"]}]),
            serde_json::json!([{"holdingId":"h001","companyId":"co-1","extensionFields":["shift.note-"]}]),
            serde_json::json!([{"holdingId":"h001","companyId":"co-1","extensionFields":[""]}]),
            serde_json::json!([{"holdingId":"h001","companyId":"co-1","extensionFields":[]}]),
            serde_json::json!([{"holdingId":"h001","companyId":"co-1","extensionFields":["shift.note","shift.note"]}]),
            serde_json::json!([{"holdingId":"h003","companyId":"co-1","extensionFields":["shift.note"]}]),
            serde_json::json!([
                {"holdingId":"h001","companyId":"co-1","extensionFields":["shift.note"]},
                {"holdingId":"h001","companyId":"co-1","extensionFields":["shift.extra"]}
            ]),
        ] {
            assert_eq!(
                DevelopmentApiConfiguration::parse(&configured(fields)).err(),
                Some("PRIVATE_API_SUPPLEMENTARY_MENU_CONFIGURATION_INVALID")
            );
        }
        let long = format!("shift.{}", "n".repeat(76));
        assert_eq!(
            DevelopmentApiConfiguration::parse(&configured(serde_json::json!([
                {"holdingId":"h001","companyId":"co-1","extensionFields":[long]}
            ])))
            .err(),
            Some("PRIVATE_API_SUPPLEMENTARY_MENU_CONFIGURATION_INVALID")
        );
    }
}

#[cfg(all(test, feature = "existing-business"))]
mod workspace_submission_configuration_tests {
    use super::super::*;
    const INVALID: &str = "PRIVATE_API_WORKSPACE_SUBMISSION_CONFIGURATION_INVALID";

    fn document() -> serde_json::Value {
        let database = |name: &str| serde_json::json!({"url":format!("postgres://{name}_app:synthetic@127.0.0.1:5432/{name}"),"direct":true});
        serde_json::json!({
            "version":1,"mode":"development","transport":"direct-loopback",
            "listen":"127.0.0.1:43117","accountHost":"account.example.test",
            "requireEmailVerification":true,"passwordWorkers":1,
            "maximumRequests":8,"requestTimeoutMs":5000,
            "control":database("erpx_dev_control"),
            "holdings":[
                {"holdingId":"h001","slug":"acme","host":"acme.example.test","writeBinding":"HOLDING_H001_DB","readBinding":"HOLDING_H001_READ_DB","filesBinding":"HOLDING_H001_FILES","database":database("erpx_dev_h001_write")},
                {"holdingId":"h002","slug":"northstar","host":"northstar.example.test","writeBinding":"HOLDING_H002_DB","readBinding":"HOLDING_H002_READ_DB","filesBinding":"HOLDING_H002_FILES","database":database("erpx_dev_h002_write")}
            ]
        })
    }

    fn target(holding_id: &str, company_id: &str) -> serde_json::Value {
        serde_json::json!({"holdingId":holding_id,"companyId":company_id})
    }

    fn fields() -> serde_json::Value {
        serde_json::json!([{"holdingId":"h001","companyId":"co-1","extensionFields":["shift.note"]}])
    }

    fn configured(supplementary: serde_json::Value, targets: serde_json::Value) -> String {
        let mut document = document();
        document["supplementaryMenuExtensionFields"] = supplementary;
        document["workspaceSubmissionTargets"] = targets;
        document.to_string()
    }

    fn matched(targets: serde_json::Value) -> String {
        configured(fields(), targets)
    }

    fn parse(document: String) -> Result<DevelopmentApiConfiguration, &'static str> {
        DevelopmentApiConfiguration::parse(&document)
    }

    #[test]
    fn absent_targets_leave_every_holding_unconfigured() {
        let parsed = parse(document().to_string()).unwrap();
        assert!(parsed.workspace_submission_targets.is_empty());
        let parsed = parse(matched(serde_json::json!([]))).unwrap();
        assert!(parsed.workspace_submission_targets.is_empty());
    }

    #[test]
    fn query_bindings_do_not_grant_submission_targets() {
        let mut document = document();
        document["supplementaryMenuExtensionFields"] = fields();
        document["workspaceQueryBindings"] = serde_json::json!([{
            "holdingId":"h001","companyId":"co-1","workspaceId":"workspace-1",
            "bindings":[{"app":"pms","module":"pms","recordType":"booking","menuId":"menu-pms"}]
        }]);
        let parsed = parse(document.to_string()).unwrap();
        assert_eq!(parsed.workspace_query_bindings.len(), 1);
        assert!(parsed.workspace_submission_targets.is_empty());
    }

    #[test]
    fn exact_opt_in_target_is_parsed_for_the_exact_tenant_only() {
        let parsed = parse(matched(serde_json::json!([target("h001", "co-1")]))).unwrap();
        assert_eq!(
            parsed.workspace_submission_targets,
            BTreeSet::from([(
                HoldingId::new("h001").unwrap(),
                CompanyId::new("co-1").unwrap(),
            )])
        );
        assert!(!parsed.workspace_submission_targets.contains(&(
            HoldingId::new("h001").unwrap(),
            CompanyId::new("co-2").unwrap(),
        )));
        assert!(!parsed.workspace_submission_targets.contains(&(
            HoldingId::new("h002").unwrap(),
            CompanyId::new("co-1").unwrap(),
        )));
    }

    #[test]
    fn duplicate_and_unregistered_targets_are_denied() {
        for document in [
            matched(serde_json::json!([
                target("h001", "co-1"),
                target("h001", "co-1"),
            ])),
            matched(serde_json::json!([target("h003", "co-1")])),
            matched(serde_json::json!([target("h001", "co-2")])),
            matched(serde_json::json!([target("h002", "co-1")])),
        ] {
            assert_eq!(parse(document).err(), Some(INVALID));
        }
    }

    #[test]
    fn target_without_matching_tenant_fields_is_denied() {
        for document in [
            configured(
                serde_json::json!([{"holdingId":"h001","companyId":"co-2","extensionFields":["shift.note"]}]),
                serde_json::json!([target("h001", "co-1")]),
            ),
            configured(
                serde_json::json!([{"holdingId":"h002","companyId":"co-1","extensionFields":["shift.note"]}]),
                serde_json::json!([target("h001", "co-1")]),
            ),
            configured(
                serde_json::json!([]),
                serde_json::json!([target("h001", "co-1")]),
            ),
        ] {
            assert_eq!(parse(document).err(), Some(INVALID));
        }
    }

    #[test]
    fn configured_target_admits_exact_submission_post() {
        let targets = BTreeSet::from([("acme.example.test".to_owned(), "acme".to_owned())]);
        assert!(workspace_submission_admits(
            "POST",
            "/api/v1/holdings/acme/workspaces/workspace-1/forms/form-1/submissions",
            "acme.example.test",
            &targets,
        ));
    }

    #[test]
    fn missing_target_and_malformed_paths_are_denied() {
        let targets = BTreeSet::from([("acme.example.test".to_owned(), "acme".to_owned())]);
        let path = "/api/v1/holdings/acme/workspaces/workspace-1/forms/form-1/submissions";
        let trailing = format!("{path}/");
        let nested = format!("{path}/7");
        for (method, denied_path, host) in [
            ("POST", path, "northstar.example.test"),
            (
                "POST",
                "/api/v1/holdings/northstar/workspaces/workspace-1/forms/form-1/submissions",
                "acme.example.test",
            ),
            ("GET", path, "acme.example.test"),
            (
                "POST",
                "/api/v1/holdings/acme/workspaces//forms/form-1/submissions",
                "acme.example.test",
            ),
            (
                "POST",
                "/api/v1/holdings/acme/workspaces/workspace-1/forms//submissions",
                "acme.example.test",
            ),
            (
                "POST",
                "/api/v1/holdings//workspaces/workspace-1/forms/form-1/submissions",
                "acme.example.test",
            ),
            ("POST", &trailing, "acme.example.test"),
            ("POST", &nested, "acme.example.test"),
            (
                "POST",
                "/api/v1/holdings/acme/workspaces/workspace-1/forms/form-1",
                "acme.example.test",
            ),
        ] {
            assert!(
                !workspace_submission_admits(method, denied_path, host, &targets),
                "{method} {denied_path} {host}"
            );
        }
        assert!(!workspace_submission_admits(
            "POST",
            path,
            "acme.example.test",
            &BTreeSet::new(),
        ));
    }
}
