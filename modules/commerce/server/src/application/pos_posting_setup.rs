//! POS posting-setup read assembler: exact successor of TS
//! `posPostingSetup` (`adapters/pos-posting-setup.ts:53-64`).
//!
//! Gate order mirrors TS: (1) pre-transaction authority shape gate ->
//! `authority-required` unavailable view with no port calls; (2) leases
//! port; (3) Finance authority port (`requirePosStartupFinanceAuthority`,
//! errors propagate, never the unavailable shape); (4) enforced purchases
//! for [`POS_CAPABILITIES`] — any missing `history` ->
//! `purchase-required` unavailable view; (5) current mapping row (the
//! caller's `current` future, which the Pg wrapper backs with the
//! existing `current_mapping` fn) + sources port; (6) authority drift
//! re-read — the 9-element authority image differs ->
//! `409 POS_POSTING_CONTEXT_CHANGED`; (7) final per-capability
//! `history` purchase recheck (errors propagate).
//!
//! Binding map for the lead composition mount:
//! - leases: `companyPurchaseReadLocks[0]` batch +
//!   `posStartupCommerceReadLocks` + `posStartupSourceReadLocks` +
//!   `posStartupInventorySourceLocks` + `posStartupFinanceReadLocks`,
//!   then `lockQueuedCommandAuthority` + `lockScheduledFeatureSources`
//!   (TS `leases(database, companyId)` read branch), on the caller's
//!   Holding write transaction.
//! - finance authority: `requirePosStartupFinanceAuthority` (holding
//!   scope, `finance.read` + `finance.write`, queued-authority
//!   re-resolution, `pos`/`inventory`/`finance` production modules).
//!   `PosPostingActor.authority` is TS `actor.authority ?? null` and
//!   `iam` is TS `actor.iam`, both verbatim JSON fed to the image.
//! - purchases: `readPurchasedAccesses('enforced', …)` /
//!   `checkPurchasedCapability(…, 'history')` for [`POS_CAPABILITIES`],
//!   in that order.
//! - sources: `posStartupFinanceState` + `posStartupDocumentState` +
//!   `posStartupSourceState` + `posStartupInventoryState`; each port
//!   row keeps its TS `image` string verbatim.
use crate::domain::posting_setup::{MAPPING_FIELDS, conflict};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_pos_server::public::startup_http::{
    ExpectedSalesDefaults, MappingUnavailable, PostingConfiguration, PostingSetupView,
    StartupAccount, StartupChart,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::future::Future;

/// TS `capabilities` (adapters/pos-posting-setup.ts:30), in TS order.
pub const POS_CAPABILITIES: [&str; 3] =
    ["pos.sales", "inventory.stock-core", "finance.pos-posting"];

pub type PosPostingFuture<'a, T> =
    std::pin::Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_POS_POSTING_SETUP_UNAVAILABLE",
        "The POS posting setup is unavailable.",
    )
}

/// Resolved WorkContext facts for one POS posting-setup read.
/// Composition builds this from the session; the assembler never
/// mints it. `authority` is TS `actor.authority ?? null` verbatim.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosPostingActor {
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Value,
    pub iam: Value,
    /// TS `actor.scope.kind === 'holding'`.
    pub holding_scope: bool,
    pub finance_read: bool,
    pub finance_write: bool,
}

/// TS `actor.authority` rendered in TS insertion order
/// `{sessionId,revision,assignmentVersion}` (`native-account-context.ts`).
/// `serde_json::Map` sorts keys alphabetically without `preserve_order`,
/// so the object is rendered field by field, never via `to_string`
/// (finance `json_authority` precedent).
fn json_authority(value: &Value) -> String {
    match value {
        Value::Object(fields) => {
            let session = match fields.get("sessionId") {
                Some(Value::String(session)) => serde_json::to_string(session).unwrap_or_default(),
                _ => "null".to_owned(),
            };
            let number = |key: &str| match fields.get(key) {
                Some(Value::Number(number)) => number.to_string(),
                _ => "null".to_owned(),
            };
            format!(
                "{{\"sessionId\":{},\"revision\":{},\"assignmentVersion\":{}}}",
                session,
                number("revision"),
                number("assignmentVersion")
            )
        }
        other => serde_json::to_string(other).unwrap_or_else(|_| "null".to_owned()),
    }
}

/// TS `actor.iam` rendered in `createIamAuthority` insertion order
/// (`authority.ts:35`) with `queuedAssignmentVersion` appended last
/// (`queued-command-authority.ts:33`): `personUserIds, emergencyUntil,
/// roleRevision, identityVersion, permissions, hrAppointmentVersion?,
/// grantablePermissions, principalId, personId, freshUntil,
/// queuedAssignmentVersion?`. Mandatory fields render explicit `null`
/// when absent; the two optional-tail fields are omitted when absent
/// (TS `undefined`-drop, matching `CommandIamProjection`).
fn json_iam(value: &Value) -> String {
    match value {
        Value::Object(fields) => {
            let field = |key: &str| fields.get(key).cloned().unwrap_or(Value::Null).to_string();
            let mut parts = vec![
                format!("\"personUserIds\":{}", field("personUserIds")),
                format!("\"emergencyUntil\":{}", field("emergencyUntil")),
                format!("\"roleRevision\":{}", field("roleRevision")),
                format!("\"identityVersion\":{}", field("identityVersion")),
                format!("\"permissions\":{}", field("permissions")),
            ];
            if let Some(hr) = fields.get("hrAppointmentVersion") {
                parts.push(format!("\"hrAppointmentVersion\":{hr}"));
            }
            parts.push(format!(
                "\"grantablePermissions\":{}",
                field("grantablePermissions")
            ));
            parts.push(format!("\"principalId\":{}", field("principalId")));
            parts.push(format!("\"personId\":{}", field("personId")));
            parts.push(format!("\"freshUntil\":{}", field("freshUntil")));
            if let Some(queued) = fields.get("queuedAssignmentVersion") {
                parts.push(format!("\"queuedAssignmentVersion\":{queued}"));
            }
            format!("{{{}}}", parts.join(","))
        }
        other => serde_json::to_string(other).unwrap_or_else(|_| "null".to_owned()),
    }
}

impl PosPostingActor {
    /// TS 9-element `authorityImage` (adapters/pos-posting-setup.ts:35)
    /// — includes `holdingId`, unlike the POS workspace 8-element image.
    /// Nested `authority`/`iam` render in TS insertion order by hand, so
    /// the bytes match `JSON.stringify` in any `serde_json` build.
    pub fn authority_image(&self) -> String {
        let opt_string = |value: &Option<String>| match value {
            Some(value) => serde_json::to_string(value).unwrap_or_default(),
            None => "null".to_owned(),
        };
        format!(
            "[{},{},{},{},{},{},{},{},{}]",
            serde_json::to_string(&self.holding_id).unwrap_or_default(),
            serde_json::to_string(&self.company_id).unwrap_or_default(),
            opt_string(&self.branch_id),
            opt_string(&self.department_id),
            serde_json::to_string(&self.user_id).unwrap_or_default(),
            serde_json::to_string(&self.assignment_id).unwrap_or_default(),
            serde_json::to_string(&self.role).unwrap_or_default(),
            json_authority(&self.authority),
            json_iam(&self.iam),
        )
    }
}

/// JS truthiness for optional id fields: absent or empty is falsy.
fn present(id: &Option<String>) -> bool {
    matches!(id, Some(s) if !s.is_empty())
}

/// One purchased capability's TS `readPurchasedAccesses` facts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PurchasedAccess {
    pub history: bool,
    pub new_work: bool,
}

/// One raw Finance chart reference row (`references.charts`, unfiltered).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosFinanceChart {
    pub id: String,
    pub name: String,
    pub base_currency: String,
    pub status: String,
}

/// One raw Finance account reference row (`references.accounts`,
/// unfiltered). `currency: None` is the TS non-string currency.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosFinanceAccount {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: Option<String>,
    pub control_kind: String,
    pub status: String,
}

/// TS `posStartupFinanceState` reduced to the fields the read consumes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosFinanceState {
    pub charts: Vec<PosFinanceChart>,
    pub accounts: Vec<PosFinanceAccount>,
    /// TS `expectedSalesDefaults` (`{id, version}` or null).
    pub expected_sales_defaults: Option<(String, i64)>,
    /// TS `!!state.finance.defaults`.
    pub has_defaults: bool,
    pub history_invalid: bool,
    pub defaults_blocked: bool,
    /// TS `finance.image` string, verbatim.
    pub image: String,
}

/// TS `posStartupDocumentState` (`manufacturingPostingDocumentState`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosDocumentState {
    pub history: bool,
    pub goods: bool,
    /// TS `documents.image` string, verbatim.
    pub image: String,
}

/// TS production/stock startup source state (`{economics, image}`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosEconomicsState {
    pub economics: bool,
    /// TS state `image` string, verbatim.
    pub image: String,
}

/// The four owner source states of TS `sources()`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosPostingSources {
    pub finance: PosFinanceState,
    pub documents: PosDocumentState,
    pub production: PosEconomicsState,
    pub stock: PosEconomicsState,
}

impl PosPostingSources {
    /// TS `JSON.stringify([finance.image, documents.image,
    /// production.image, stock.image])`.
    pub fn image(&self) -> String {
        json!([
            self.finance.image,
            self.documents.image,
            self.production.image,
            self.stock.image,
        ])
        .to_string()
    }
}

/// Leases port: TS `leases(database, companyId)` read branch. The
/// default fails closed.
pub trait PosPostingLeasesPort: Send + Sync {
    fn leases<'a>(&'a self, _company_id: &'a str) -> PosPostingFuture<'a, ()> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Fail-closed leases port: the trait default, verbatim.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenyPosPostingLeases;

impl PosPostingLeasesPort for DenyPosPostingLeases {}

/// Finance authority port: TS `requirePosStartupFinanceAuthority`.
/// Called twice per read (initial + drift recheck, both from the
/// incoming actor); errors propagate. The default fails closed.
pub trait PosPostingFinanceAuthorityPort: Send + Sync {
    fn require<'a>(&'a self, _actor: &'a PosPostingActor) -> PosPostingFuture<'a, PosPostingActor> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Fail-closed finance authority port: the trait default, verbatim.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenyPosPostingFinanceAuthority;

impl PosPostingFinanceAuthorityPort for DenyPosPostingFinanceAuthority {}

/// Purchase port for [`POS_CAPABILITIES`], in TS order. The default
/// fails closed.
pub trait PosPostingPurchasesPort: Send + Sync {
    /// TS `readPurchasedAccesses(database, 'enforced', …)`; index `i`
    /// is the access for `POS_CAPABILITIES[i]`.
    fn read_enforced<'a>(
        &'a self,
        _company_id: &'a str,
    ) -> PosPostingFuture<'a, Vec<PurchasedAccess>> {
        Box::pin(async { Err(unavailable()) })
    }
    /// TS `checkPurchasedCapability(…, purpose: 'history')` re-check.
    fn check_history<'a>(
        &'a self,
        _company_id: &'a str,
        _capability: &'a str,
    ) -> PosPostingFuture<'a, ()> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Fail-closed purchase port: the trait defaults, verbatim.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenyPosPostingPurchases;

impl PosPostingPurchasesPort for DenyPosPostingPurchases {}

/// Sources port: TS `sources(database, actor)` four owner reads. The
/// default fails closed.
pub trait PosPostingSourcesPort: Send + Sync {
    fn read<'a>(&'a self, _actor: &'a PosPostingActor) -> PosPostingFuture<'a, PosPostingSources> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Fail-closed sources port: the trait default, verbatim.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenyPosPostingSources;

impl PosPostingSourcesPort for DenyPosPostingSources {}

/// TS `refusal(state)` (adapters/pos-posting-setup.ts:51). Evaluated
/// only when no configuration exists.
fn refusal(state: &PosPostingSources) -> Option<MappingUnavailable> {
    if state.documents.goods
        || state.production.economics
        || state.stock.economics
        || state.finance.history_invalid
    {
        Some(MappingUnavailable::HistoryRequiresReview)
    } else if state.finance.defaults_blocked
        || (state.documents.history && !state.finance.has_defaults)
    {
        Some(MappingUnavailable::SalesDefaultsRequired)
    } else {
        None
    }
}

/// TS `!!configuration && charts.find(id).base_currency !== currency`
/// over the **unfiltered** chart list; a missing chart is unsupported.
fn unsupported_existing_mapping(
    charts: &[PosFinanceChart],
    configuration: &PostingConfiguration,
) -> bool {
    match charts.iter().find(|row| row.id == configuration.chart_id) {
        Some(row) => row.base_currency != configuration.currency,
        None => true,
    }
}

fn field(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// Conversion from the `current_mapping` camelCase `Value` row to the
/// typed POS `PostingConfiguration`, in `MAPPING_FIELDS` order.
pub fn configuration_from_value(value: &Value) -> PostingConfiguration {
    PostingConfiguration {
        chart_id: field(value, "chartId"),
        currency: field(value, "currency"),
        receivable_account_id: field(value, "receivableAccountId"),
        payable_account_id: field(value, "payableAccountId"),
        revenue_account_id: field(value, "revenueAccountId"),
        inventory_account_id: field(value, "inventoryAccountId"),
        clearing_account_id: field(value, "clearingAccountId"),
        cogs_account_id: field(value, "cogsAccountId"),
        input_tax_account_id: field(value, "inputTaxAccountId"),
        output_tax_account_id: field(value, "outputTaxAccountId"),
        cash_account_id: field(value, "cashAccountId"),
    }
}

/// `JSON.stringify(configuration)` in TS `columns` field order, built
/// by hand: serde_json maps do not preserve insertion order here, and
/// the context-key tuple is byte-load-bearing for the initialize pin.
/// Non-string fields serialize as `null` (the row is all strings).
pub fn configuration_json(configuration: &Value) -> String {
    let parts: Vec<String> = MAPPING_FIELDS
        .iter()
        .map(|name| {
            let rendered = match configuration.get(*name) {
                Some(Value::String(s)) => serde_json::to_string(s).unwrap_or_default(),
                _ => "null".to_owned(),
            };
            format!("\"{name}\":{rendered}")
        })
        .collect();
    format!("{{{}}}", parts.join(","))
}

fn expected_defaults_json(expected: &Option<(String, i64)>) -> String {
    match expected {
        None => "null".to_owned(),
        Some((id, version)) => format!(
            "{{\"id\":{},\"version\":{version}}}",
            serde_json::to_string(id).unwrap_or_default()
        ),
    }
}

/// TS `contextKey` (adapters/pos-posting-setup.ts:50): hex SHA-256 of
/// `JSON.stringify([authorityImage, state.image,
/// expectedSalesDefaults, configuration])`.
pub fn context_key(
    authority_image: &str,
    state_image: &str,
    expected_sales_defaults: &Option<(String, i64)>,
    configuration: Option<&Value>,
) -> String {
    let payload = format!(
        "[{},{},{},{}]",
        serde_json::to_string(authority_image).unwrap_or_default(),
        serde_json::to_string(state_image).unwrap_or_default(),
        expected_defaults_json(expected_sales_defaults),
        configuration
            .map(configuration_json)
            .unwrap_or_else(|| "null".to_owned()),
    );
    let mut hasher = Sha256::new();
    hasher.update(payload.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The POS posting-setup read. `current` is polled exactly once, at
/// the TS `current()` step (after the purchase gate, before sources);
/// the Pg wrapper backs it with `current_mapping` on the caller's
/// serializable unit. Authority/purchase drift errors propagate; the
/// two TS early returns are the unavailable views.
pub async fn assemble<L, A, P, S, Fut>(
    actor: &PosPostingActor,
    leases: &L,
    finance_authority: &A,
    purchases: &P,
    sources: &S,
    current: Fut,
) -> Result<PostingSetupView, BusinessError>
where
    L: PosPostingLeasesPort,
    A: PosPostingFinanceAuthorityPort,
    P: PosPostingPurchasesPort,
    S: PosPostingSourcesPort,
    Fut: Future<Output = Result<Option<Value>, BusinessError>>,
{
    // Gate 1 (pre-transaction): no port is touched on failure.
    if !actor.holding_scope
        || present(&actor.branch_id)
        || present(&actor.department_id)
        || !actor.finance_read
        || !actor.finance_write
    {
        return Ok(PostingSetupView::unavailable(
            actor.company_id.clone(),
            MappingUnavailable::AuthorityRequired,
        ));
    }
    leases.leases(&actor.company_id).await?;
    let authority = finance_authority.require(actor).await?;
    let access = purchases.read_enforced(&actor.company_id).await?;
    // A wrong-length list cannot prove every capability's history.
    if access.len() != POS_CAPABILITIES.len() || !access.iter().all(|a| a.history) {
        return Ok(PostingSetupView::unavailable(
            actor.company_id.clone(),
            MappingUnavailable::PurchaseRequired,
        ));
    }
    let configuration_raw = current.await?;
    let configuration = configuration_raw.as_ref().map(configuration_from_value);
    let state = sources.read(actor).await?;
    let unsupported = configuration
        .as_ref()
        .is_some_and(|c| unsupported_existing_mapping(&state.finance.charts, c));
    let reason = if configuration.is_none() {
        refusal(&state)
    } else {
        None
    };
    let again = finance_authority.require(actor).await?;
    if authority.authority_image() != again.authority_image() {
        return Err(conflict(
            "POS_POSTING_CONTEXT_CHANGED",
            "Current Company Finance authority changed while reading POS posting setup.",
        ));
    }
    for capability in POS_CAPABILITIES {
        purchases
            .check_history(&actor.company_id, capability)
            .await?;
    }
    let state_image = state.image();
    Ok(PostingSetupView {
        company_id: actor.company_id.clone(),
        available: true,
        configured: Some(configuration.is_some()),
        version: Some(if configuration.is_some() { 1 } else { 0 }),
        can_configure: configuration.is_none()
            && reason.is_none()
            && access.iter().all(|a| a.new_work),
        context_key: Some(context_key(
            &authority.authority_image(),
            &state_image,
            &state.finance.expected_sales_defaults,
            configuration_raw.as_ref(),
        )),
        configuration,
        charts: state
            .finance
            .charts
            .iter()
            .filter(|row| row.status == "active")
            .map(|row| StartupChart {
                id: row.id.clone(),
                name: row.name.clone(),
                base_currency: row.base_currency.clone(),
            })
            .collect(),
        accounts: state
            .finance
            .accounts
            .iter()
            .filter(|row| row.status == "active" && row.currency.is_some())
            .map(|row| StartupAccount {
                id: row.id.clone(),
                chart_id: row.chart_id.clone(),
                code: row.code.clone(),
                name: row.name.clone(),
                category: row.category.clone(),
                currency: row.currency.clone().unwrap_or_default(),
                control_kind: row.control_kind.clone(),
            })
            .collect(),
        expected_sales_defaults: state.finance.expected_sales_defaults.as_ref().map(
            |(id, version)| ExpectedSalesDefaults {
                id: id.clone(),
                version: *version,
            },
        ),
        requires_approved_defaults: state.documents.history,
        unsupported_existing_mapping: unsupported,
        unavailable_reason: reason,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Log(Arc<Mutex<Vec<String>>>);

    impl Log {
        fn push(&self, entry: &str) {
            self.0.lock().unwrap().push(entry.to_owned());
        }
        fn get(&self) -> Vec<String> {
            self.0.lock().unwrap().clone()
        }
    }

    #[derive(Clone)]
    struct FakeLeases {
        log: Log,
        fail: bool,
    }

    impl PosPostingLeasesPort for FakeLeases {
        fn leases<'a>(&'a self, _company_id: &'a str) -> PosPostingFuture<'a, ()> {
            Box::pin(async move {
                self.log.push("leases");
                if self.fail {
                    Err(unavailable())
                } else {
                    Ok(())
                }
            })
        }
    }

    #[derive(Clone)]
    struct FakeAuthority {
        log: Log,
        queue: Arc<Mutex<VecDeque<PosPostingActor>>>,
        fail_first: bool,
    }

    impl FakeAuthority {
        fn two(first: PosPostingActor, second: PosPostingActor, log: Log) -> Self {
            Self {
                log,
                queue: Arc::new(Mutex::new(VecDeque::from([first, second]))),
                fail_first: false,
            }
        }
        fn same(actor: &PosPostingActor, log: Log) -> Self {
            Self::two(actor.clone(), actor.clone(), log)
        }
    }

    impl PosPostingFinanceAuthorityPort for FakeAuthority {
        fn require<'a>(
            &'a self,
            _actor: &'a PosPostingActor,
        ) -> PosPostingFuture<'a, PosPostingActor> {
            Box::pin(async move {
                self.log.push("authority");
                if self.fail_first {
                    return Err(unavailable());
                }
                Ok(self
                    .queue
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("queued actor"))
            })
        }
    }

    #[derive(Clone)]
    struct FakePurchases {
        log: Log,
        accesses: Vec<PurchasedAccess>,
        fail_check: bool,
    }

    impl PosPostingPurchasesPort for FakePurchases {
        fn read_enforced<'a>(
            &'a self,
            _company_id: &'a str,
        ) -> PosPostingFuture<'a, Vec<PurchasedAccess>> {
            Box::pin(async move {
                self.log.push("purchases.read");
                Ok(self.accesses.clone())
            })
        }
        fn check_history<'a>(
            &'a self,
            _company_id: &'a str,
            capability: &'a str,
        ) -> PosPostingFuture<'a, ()> {
            Box::pin(async move {
                self.log.push(&format!("purchases.check:{capability}"));
                if self.fail_check {
                    Err(unavailable())
                } else {
                    Ok(())
                }
            })
        }
    }

    #[derive(Clone)]
    struct FakeSources {
        log: Log,
        state: PosPostingSources,
    }

    impl PosPostingSourcesPort for FakeSources {
        fn read<'a>(
            &'a self,
            _actor: &'a PosPostingActor,
        ) -> PosPostingFuture<'a, PosPostingSources> {
            Box::pin(async move {
                self.log.push("sources");
                Ok(self.state.clone())
            })
        }
    }

    fn actor() -> PosPostingActor {
        PosPostingActor {
            holding_id: "h1".into(),
            company_id: "c1".into(),
            branch_id: None,
            department_id: None,
            user_id: "u1".into(),
            assignment_id: "a1".into(),
            role: "finance_manager".into(),
            authority: Value::Null,
            iam: Value::Null,
            holding_scope: true,
            finance_read: true,
            finance_write: true,
        }
    }

    fn chart(id: &str, base_currency: &str, status: &str) -> PosFinanceChart {
        PosFinanceChart {
            id: id.into(),
            name: format!("Chart {id}"),
            base_currency: base_currency.into(),
            status: status.into(),
        }
    }

    fn account(id: &str, currency: Option<&str>, status: &str) -> PosFinanceAccount {
        PosFinanceAccount {
            id: id.into(),
            chart_id: "chart-1".into(),
            code: format!("CODE-{id}"),
            name: format!("Account {id}"),
            category: "asset".into(),
            currency: currency.map(str::to_owned),
            control_kind: "cash".into(),
            status: status.into(),
        }
    }

    fn sources() -> PosPostingSources {
        PosPostingSources {
            finance: PosFinanceState {
                charts: vec![
                    chart("chart-1", "THB", "active"),
                    chart("chart-2", "USD", "archived"),
                ],
                accounts: vec![
                    account("acc-1", Some("THB"), "active"),
                    account("acc-2", None, "active"),
                    account("acc-3", Some("THB"), "archived"),
                ],
                expected_sales_defaults: Some(("d1".into(), 2)),
                has_defaults: true,
                history_invalid: false,
                defaults_blocked: false,
                image: "fin-image".into(),
            },
            documents: PosDocumentState {
                history: false,
                goods: false,
                image: "doc-image".into(),
            },
            production: PosEconomicsState {
                economics: false,
                image: "prod-image".into(),
            },
            stock: PosEconomicsState {
                economics: false,
                image: "stock-image".into(),
            },
        }
    }

    fn configuration_value() -> Value {
        json!({
            "chartId": "chart-1", "currency": "THB",
            "receivableAccountId": "a1", "payableAccountId": "a2",
            "revenueAccountId": "a3", "inventoryAccountId": "a4",
            "clearingAccountId": "a5", "cogsAccountId": "a6",
            "inputTaxAccountId": "a7", "outputTaxAccountId": "a8",
            "cashAccountId": "a9"
        })
    }

    fn full_access() -> Vec<PurchasedAccess> {
        vec![
            PurchasedAccess {
                history: true,
                new_work: true,
            },
            PurchasedAccess {
                history: true,
                new_work: true,
            },
            PurchasedAccess {
                history: true,
                new_work: true,
            },
        ]
    }

    struct Rig {
        log: Log,
        leases: FakeLeases,
        authority: FakeAuthority,
        purchases: FakePurchases,
        sources: FakeSources,
    }

    impl Rig {
        fn new(actor: &PosPostingActor, state: PosPostingSources) -> Self {
            let log = Log::default();
            Self {
                leases: FakeLeases {
                    log: log.clone(),
                    fail: false,
                },
                authority: FakeAuthority::same(actor, log.clone()),
                purchases: FakePurchases {
                    log: log.clone(),
                    accesses: full_access(),
                    fail_check: false,
                },
                sources: FakeSources {
                    log: log.clone(),
                    state,
                },
                log,
            }
        }

        async fn run(
            &self,
            actor: &PosPostingActor,
            configuration: Option<Value>,
        ) -> Result<PostingSetupView, BusinessError> {
            let log = self.log.clone();
            let current = async move {
                log.push("current");
                Ok::<Option<Value>, BusinessError>(configuration)
            };
            assemble(
                actor,
                &self.leases,
                &self.authority,
                &self.purchases,
                &self.sources,
                current,
            )
            .await
        }
    }

    fn sha256_hex(payload: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(payload.as_bytes());
        hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    #[tokio::test]
    async fn gate1_authority_required_touches_no_port() {
        let mut variants = Vec::new();
        let mut a = actor();
        a.holding_scope = false;
        variants.push(a);
        let mut a = actor();
        a.branch_id = Some("b1".into());
        variants.push(a);
        let mut a = actor();
        a.department_id = Some("d1".into());
        variants.push(a);
        let mut a = actor();
        a.finance_read = false;
        variants.push(a);
        let mut a = actor();
        a.finance_write = false;
        variants.push(a);
        for variant in variants {
            let rig = Rig::new(&actor(), sources());
            let view = rig.run(&variant, None).await.unwrap();
            assert_eq!(
                view.value(),
                json!({
                    "companyId": "c1", "available": false, "configured": null,
                    "version": null, "canConfigure": false, "contextKey": null,
                    "configuration": null, "charts": [], "accounts": [],
                    "expectedSalesDefaults": null, "requiresApprovedDefaults": false,
                    "unsupportedExistingMapping": false,
                    "unavailableReason": "authority-required"
                })
            );
            assert!(rig.log.get().is_empty(), "gate1 must not touch ports");
        }
    }

    #[tokio::test]
    async fn gate1_empty_branch_id_is_js_falsy_and_passes() {
        let mut a = actor();
        a.branch_id = Some(String::new());
        a.department_id = Some(String::new());
        let rig = Rig::new(&a, sources());
        let view = rig.run(&a, None).await.unwrap();
        assert!(view.available);
        assert_eq!(rig.log.get()[0], "leases");
    }

    #[tokio::test]
    async fn purchase_required_stops_before_current_and_sources() {
        let a = actor();
        let rig = Rig::new(&a, sources());
        let mut accesses = full_access();
        accesses[1].history = false;
        let rig = Rig {
            purchases: FakePurchases {
                accesses,
                ..rig.purchases.clone()
            },
            ..rig
        };
        let view = rig.run(&a, Some(configuration_value())).await.unwrap();
        assert!(!view.available);
        assert_eq!(
            view.unavailable_reason,
            Some(MappingUnavailable::PurchaseRequired)
        );
        assert_eq!(view.configured, None);
        assert_eq!(rig.log.get(), ["leases", "authority", "purchases.read"]);
    }

    #[tokio::test]
    async fn happy_unconfigured_full_order_and_exact_context_key() {
        let a = actor();
        let rig = Rig::new(&a, sources());
        let view = rig.run(&a, None).await.unwrap();
        assert_eq!(
            rig.log.get(),
            [
                "leases",
                "authority",
                "purchases.read",
                "current",
                "sources",
                "authority",
                "purchases.check:pos.sales",
                "purchases.check:inventory.stock-core",
                "purchases.check:finance.pos-posting"
            ]
        );
        assert!(view.available);
        assert_eq!(view.configured, Some(false));
        assert_eq!(view.version, Some(0));
        assert!(view.can_configure);
        assert_eq!(view.unavailable_reason, None);
        assert!(!view.unsupported_existing_mapping);
        assert!(!view.requires_approved_defaults);
        assert_eq!(
            view.expected_sales_defaults,
            Some(ExpectedSalesDefaults {
                id: "d1".into(),
                version: 2
            })
        );
        // Charts: active only. Accounts: active with string currency only.
        assert_eq!(view.charts.len(), 1);
        assert_eq!(view.charts[0].id, "chart-1");
        assert_eq!(view.accounts.len(), 1);
        assert_eq!(view.accounts[0].id, "acc-1");
        assert_eq!(view.accounts[0].currency, "THB");
        // Independent context-key recomputation (TS tuple, hand-built).
        let authority_image =
            "[\"h1\",\"c1\",null,null,\"u1\",\"a1\",\"finance_manager\",null,null]";
        let state_image = "[\"fin-image\",\"doc-image\",\"prod-image\",\"stock-image\"]";
        let payload = json!([
            authority_image,
            state_image,
            json!({"id": "d1", "version": 2}),
            Value::Null
        ])
        .to_string();
        assert_eq!(
            view.context_key.as_deref(),
            Some(sha256_hex(&payload).as_str())
        );
    }

    #[tokio::test]
    async fn configured_view_uses_typed_row_and_suppresses_refusal() {
        let a = actor();
        let mut state = sources();
        // Refusal inputs are present but a configured mapping wins (TS
        // `reason = configuration ? null : refusal(state)`).
        state.documents.goods = true;
        state.documents.history = true;
        let rig = Rig::new(&a, state);
        let view = rig.run(&a, Some(configuration_value())).await.unwrap();
        assert_eq!(view.configured, Some(true));
        assert_eq!(view.version, Some(1));
        assert!(!view.can_configure);
        assert_eq!(view.unavailable_reason, None);
        assert!(!view.unsupported_existing_mapping);
        assert!(view.requires_approved_defaults);
        let configuration = view.configuration.expect("typed configuration");
        assert_eq!(configuration.chart_id, "chart-1");
        assert_eq!(configuration.currency, "THB");
        assert_eq!(configuration.receivable_account_id, "a1");
        assert_eq!(configuration.payable_account_id, "a2");
        assert_eq!(configuration.revenue_account_id, "a3");
        assert_eq!(configuration.inventory_account_id, "a4");
        assert_eq!(configuration.clearing_account_id, "a5");
        assert_eq!(configuration.cogs_account_id, "a6");
        assert_eq!(configuration.input_tax_account_id, "a7");
        assert_eq!(configuration.output_tax_account_id, "a8");
        assert_eq!(configuration.cash_account_id, "a9");
    }

    #[tokio::test]
    async fn unsupported_existing_mapping_unfiltered_lookup() {
        let a = actor();
        // Chart present, base currency differs -> unsupported.
        let mut state = sources();
        state.finance.charts[0].base_currency = "USD".into();
        let rig = Rig::new(&a, state);
        let view = rig.run(&a, Some(configuration_value())).await.unwrap();
        assert!(view.unsupported_existing_mapping);
        // Chart missing entirely -> unsupported (TS `undefined !== currency`).
        let mut state = sources();
        state.finance.charts.clear();
        let rig = Rig::new(&a, state);
        let view = rig.run(&a, Some(configuration_value())).await.unwrap();
        assert!(view.unsupported_existing_mapping);
        assert!(view.charts.is_empty());
        // Unsupported lookup sees inactive charts too (unfiltered), while
        // the view list stays active-only.
        let mut state = sources();
        state.finance.charts[0].status = "archived".into();
        let rig = Rig::new(&a, state);
        let view = rig.run(&a, Some(configuration_value())).await.unwrap();
        assert!(!view.unsupported_existing_mapping);
        assert!(view.charts.is_empty());
    }

    #[tokio::test]
    async fn refusal_precedence_unconfigured() {
        let a = actor();
        let cases: Vec<(
            Box<dyn Fn(&mut PosPostingSources)>,
            Option<MappingUnavailable>,
            bool,
        )> = vec![
            (
                Box::new(|s| s.documents.goods = true),
                Some(MappingUnavailable::HistoryRequiresReview),
                false,
            ),
            (
                Box::new(|s| s.production.economics = true),
                Some(MappingUnavailable::HistoryRequiresReview),
                false,
            ),
            (
                Box::new(|s| s.stock.economics = true),
                Some(MappingUnavailable::HistoryRequiresReview),
                false,
            ),
            (
                Box::new(|s| s.finance.history_invalid = true),
                Some(MappingUnavailable::HistoryRequiresReview),
                false,
            ),
            (
                Box::new(|s| s.finance.defaults_blocked = true),
                Some(MappingUnavailable::SalesDefaultsRequired),
                false,
            ),
            (
                Box::new(|s| {
                    s.documents.history = true;
                    s.finance.has_defaults = false;
                }),
                Some(MappingUnavailable::SalesDefaultsRequired),
                true,
            ),
            (Box::new(|s| s.documents.history = true), None, true),
            (Box::new(|_| {}), None, false),
        ];
        for (mutate, reason, requires_defaults) in cases {
            let mut state = sources();
            mutate(&mut state);
            let rig = Rig::new(&a, state);
            let view = rig.run(&a, None).await.unwrap();
            assert!(view.available);
            assert_eq!(view.unavailable_reason, reason);
            assert_eq!(view.requires_approved_defaults, requires_defaults);
            assert_eq!(view.can_configure, reason.is_none());
        }
    }

    #[tokio::test]
    async fn can_configure_requires_every_new_work() {
        let a = actor();
        let base = Rig::new(&a, sources());
        let mut accesses = full_access();
        accesses[2].new_work = false;
        let rig = Rig {
            purchases: FakePurchases {
                accesses,
                ..base.purchases.clone()
            },
            ..base
        };
        let view = rig.run(&a, None).await.unwrap();
        assert!(view.available);
        assert!(!view.can_configure);
        assert_eq!(view.unavailable_reason, None);
    }

    #[tokio::test]
    async fn authority_drift_is_409_before_purchase_recheck() {
        let a = actor();
        let mut drifted = a.clone();
        drifted.role = "other_role".into();
        let mut rig = Rig::new(&a, sources());
        rig.authority = FakeAuthority::two(a.clone(), drifted, rig.log.clone());
        let error = rig.run(&a, None).await.unwrap_err();
        assert_eq!(error.code, "POS_POSTING_CONTEXT_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(
            rig.log.get(),
            [
                "leases",
                "authority",
                "purchases.read",
                "current",
                "sources",
                "authority"
            ]
        );
    }

    #[tokio::test]
    async fn port_errors_propagate_in_ts_order() {
        let a = actor();
        // Leases fail: nothing else runs.
        let base = Rig::new(&a, sources());
        let rig = Rig {
            leases: FakeLeases {
                log: base.log.clone(),
                fail: true,
            },
            ..base
        };
        assert!(rig.run(&a, None).await.is_err());
        assert_eq!(rig.log.get(), ["leases"]);
        // First authority require fails: purchases/sources never run.
        let base = Rig::new(&a, sources());
        let mut authority = FakeAuthority::same(&a, base.log.clone());
        authority.fail_first = true;
        let rig = Rig { authority, ..base };
        assert!(rig.run(&a, None).await.is_err());
        assert_eq!(rig.log.get(), ["leases", "authority"]);
        // Final purchase recheck fails after drift check passes.
        let base = Rig::new(&a, sources());
        let rig = Rig {
            purchases: FakePurchases {
                fail_check: true,
                ..base.purchases.clone()
            },
            ..base
        };
        assert!(rig.run(&a, None).await.is_err());
        assert_eq!(rig.log.get().last().unwrap(), "purchases.check:pos.sales");
    }

    #[tokio::test]
    async fn wrong_length_access_list_is_purchase_required() {
        let a = actor();
        let base = Rig::new(&a, sources());
        let rig = Rig {
            purchases: FakePurchases {
                accesses: full_access()[..2].to_vec(),
                ..base.purchases.clone()
            },
            ..base
        };
        let view = rig.run(&a, None).await.unwrap();
        assert_eq!(
            view.unavailable_reason,
            Some(MappingUnavailable::PurchaseRequired)
        );
    }

    #[tokio::test]
    async fn deny_ports_fail_closed() {
        let a = actor();
        assert!(DenyPosPostingLeases.leases("c1").await.is_err());
        assert!(DenyPosPostingFinanceAuthority.require(&a).await.is_err());
        assert!(DenyPosPostingPurchases.read_enforced("c1").await.is_err());
        assert!(
            DenyPosPostingPurchases
                .check_history("c1", "pos.sales")
                .await
                .is_err()
        );
        assert!(DenyPosPostingSources.read(&a).await.is_err());
    }

    #[test]
    fn authority_image_is_nine_element_ts_shape() {
        assert_eq!(
            actor().authority_image(),
            "[\"h1\",\"c1\",null,null,\"u1\",\"a1\",\"finance_manager\",null,null]"
        );
        let mut with_scope = actor();
        with_scope.branch_id = Some("b1".into());
        with_scope.authority = json!({"k": 1});
        // `json_authority` precedent: unknown fields drop, known fields
        // render explicit null when absent/mistyped.
        assert_eq!(
            with_scope.authority_image(),
            "[\"h1\",\"c1\",\"b1\",null,\"u1\",\"a1\",\"finance_manager\",\
             {\"sessionId\":null,\"revision\":null,\"assignmentVersion\":null},null]"
        );
    }

    #[test]
    fn authority_image_and_context_key_match_ts_pin() {
        // Packet §3.1 canonical actor: TS insertion order, no
        // `hrAppointmentVersion` (undefined-drop).
        let mut pinned = actor();
        pinned.holding_id = "holding-1".into();
        pinned.company_id = "company-1".into();
        pinned.user_id = "user-1".into();
        pinned.assignment_id = "asg-1".into();
        pinned.role = "finance".into();
        pinned.authority = json!({
            "sessionId": "sess-1", "revision": 7, "assignmentVersion": 4,
        });
        pinned.iam = json!({
            "personUserIds": ["user-1"],
            "emergencyUntil": Value::Null,
            "roleRevision": 3,
            "identityVersion": 2,
            "permissions": ["finance.read", "finance.write"],
            "grantablePermissions": ["finance.read", "finance.write"],
            "principalId": "local:user-1",
            "personId": Value::Null,
            "freshUntil": Value::Null,
            "queuedAssignmentVersion": 5,
        });
        let image = pinned.authority_image();
        assert_eq!(
            image,
            "[\"holding-1\",\"company-1\",null,null,\"user-1\",\"asg-1\",\"finance\",\
             {\"sessionId\":\"sess-1\",\"revision\":7,\"assignmentVersion\":4},\
             {\"personUserIds\":[\"user-1\"],\"emergencyUntil\":null,\"roleRevision\":3,\
             \"identityVersion\":2,\"permissions\":[\"finance.read\",\"finance.write\"],\
             \"grantablePermissions\":[\"finance.read\",\"finance.write\"],\
             \"principalId\":\"local:user-1\",\"personId\":null,\"freshUntil\":null,\
             \"queuedAssignmentVersion\":5}]"
        );
        assert_eq!(
            context_key(
                &image,
                "[\"fin-img\",\"doc-img\",\"prod-img\",\"stock-img\"]",
                &None,
                None,
            ),
            "450313d1899aaefb11ed7a8b3f8c5a9bfb7fee6901641b0fdfd926eb3dad3fb4"
        );
        // Present hrAppointmentVersion lands between permissions and
        // grantablePermissions (TS order), never sorted after freshUntil.
        let mut with_hr = pinned.clone();
        with_hr.iam["hrAppointmentVersion"] = json!(9);
        assert!(with_hr.authority_image().contains(
            "\"permissions\":[\"finance.read\",\"finance.write\"],\
             \"hrAppointmentVersion\":9,\"grantablePermissions\""
        ));
    }

    #[test]
    fn configuration_json_keeps_ts_field_order() {
        assert_eq!(
            configuration_json(&configuration_value()),
            "{\"chartId\":\"chart-1\",\"currency\":\"THB\",\"receivableAccountId\":\"a1\",\
             \"payableAccountId\":\"a2\",\"revenueAccountId\":\"a3\",\"inventoryAccountId\":\"a4\",\
             \"clearingAccountId\":\"a5\",\"cogsAccountId\":\"a6\",\"inputTaxAccountId\":\"a7\",\
             \"outputTaxAccountId\":\"a8\",\"cashAccountId\":\"a9\"}"
        );
        // Missing/non-string fields render null, never panic.
        let sparse = json!({"chartId": 7});
        assert!(configuration_json(&sparse).starts_with("{\"chartId\":null,"));
    }

    #[test]
    fn context_key_matches_hand_built_ts_tuple() {
        let payload = json!([
            "img",
            "state",
            json!({"id": "d1", "version": 2}),
            Value::Null
        ])
        .to_string();
        assert_eq!(
            context_key("img", "state", &Some(("d1".into(), 2)), None),
            sha256_hex(&payload)
        );
        let raw = configuration_value();
        let manual = format!("[\"img\",\"state\",null,{}]", configuration_json(&raw));
        assert_eq!(
            context_key("img", "state", &None, Some(&raw)),
            sha256_hex(&manual)
        );
    }
}
