//! Production `CompositionPorts` binding for the native R3 payroll
//! deferred reads (`native_r3_payroll_deferred::router`):
//! `GET .../people/payroll/runs/{id}/readiness`,
//! `GET .../people/payroll/runs/{id}/other-liabilities`,
//! `GET .../people/{id}`.
//!
//! Lead integration: create
//! `platform/composition/src/people_payroll_deferred_ports.rs` with this
//! file verbatim, add
//! `#[cfg(feature = "existing-business")] pub mod people_payroll_deferred_ports;`
//! to `platform/composition/src/lib.rs`, and apply the company-parameter
//! amendment in benefit-company-amendment.rs (the slice trait must carry
//! the Company so the Benefits owner read can stay Company-scoped).
//! The PDA mount block is in final-mount-paste-block.rs Block 2.
//!
//! Every port below is a real owner read over the Holding pool; none
//! fabricates facts. Purchase/enforcement mode is the People mode
//! (`ERPX_PEOPLE_PACKAGE_ENFORCEMENT` via the Commercial owner's
//! `people_enforcement_mode`, the Rust mirror of TS
//! `peoplePackageEnforcementMode`), matching the retained wrappers:
//! `withPayrollPurchasedRead` (history check) for readiness and
//! other-liabilities, `payrollPurchasedAccess` for the settle flag, and
//! `workforcePurchaseControls` for the `people/{id}` merge. The retained
//! current-authority rechecks (`requirePayrollCurrentAuthority` /
//! `requirePeopleCurrentAuthority`) need the full request actor, which
//! the deferred traits do not carry; like the slice's documented
//! gateway-trusted posture they are omitted here and remain a lead
//! decision (see REPORT.md). The owner-local Thai-evidence and
//! adjustment ports need no binding: the slice router builds
//! `PgThaiEvidencePort` / `PgPayrollAdjustmentPort` /
//! `PgPayrollDeferredRead` from the same pool.

use erpx_benefits_server::public::native_lane_32::{
    PayrollInputRead, PayrollInputsRequest, PgPayrollInputRead,
};
use erpx_commercial_server::public::capability_decision::{
    PgCapabilityDecisionReader, PurchasedAccess as CommercialAccess,
};
use erpx_commercial_server::public::people_purchase_controls::people_enforcement_mode;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, current_package_catalogue,
};
use erpx_finance_server::public::native_finance_read::{NativeReadStatement, read_statement};
use erpx_people_payroll_server::public::native_r3_payroll_deferred::{
    CompositionPorts, DeferredFuture, EnforcementPort, OtherSource, PayrollBenefitSourcePort,
    PayrollOtherFinancePort, PayrollOtherFinanceState, PurchasedAccess as DeferredAccess,
    PurchasedAccessPort, Purpose, WorkforcePurchasePort, js_stringify, posting_missing,
    remittance_source_changed, unavailable,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use serde_json::{Map, Value, json};
use sqlx::Row;
use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

type TxError = PgTransactionError<BusinessError>;

/// `now` for Commercial decisions; the deferred traits carry no clock,
/// so each call samples the system clock exactly like the retained
/// `Date.now()` reads.
fn now_ms() -> TimestampMillis {
    TimestampMillis::new(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or_default(),
    )
}

fn invalid_bind() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_DEFERRED_BIND_INVALID",
        "Use one bounded People Payroll deferred-read selection.",
    )
}

fn map_tx(error: TxError) -> BusinessError {
    match error {
        TxError::Business(error) => error,
        TxError::Persistence(_) => unavailable(),
    }
}

fn purpose_of(purpose: Purpose) -> CapabilityPurpose {
    match purpose {
        Purpose::History => CapabilityPurpose::History,
        Purpose::SettleExisting => CapabilityPurpose::SettleExisting,
        Purpose::NewWork => CapabilityPurpose::NewWork,
    }
}

/// One Commercial decision over the caller's Holding pool. Disabled mode
/// reads no facts inside the reader (explicit disabled contract);
/// shadow observes and allows; enforced refuses with the package code.

// ── PurchasedAccessPort (people.payroll / people.directory checks) ─────

pub(crate) struct PeoplePurchase {
    pool: DatabasePool,
    catalogue: Arc<CommercialCatalogue>,
}

impl PeoplePurchase {
    pub(crate) fn new(pool: DatabasePool, catalogue: Arc<CommercialCatalogue>) -> Self {
        Self { pool, catalogue }
    }
}

impl PurchasedAccessPort for PeoplePurchase {
    fn require<'a>(
        &'a self,
        company: &'a str,
        capability: &'a str,
        purpose: Purpose,
    ) -> DeferredFuture<'a, ()> {
        let pool = self.pool.clone();
        let catalogue = self.catalogue.clone();
        let (company, capability) = (company.to_owned(), capability.to_owned());
        let purpose = purpose_of(purpose);
        Box::pin(async move {
            let mode = people_enforcement_mode()?;
            let mut connection = pool.raw().acquire().await.map_err(|_| unavailable())?;
            let company_id = CompanyId::new(company).map_err(|_| invalid_bind())?;
            let mut reader =
                PgCapabilityDecisionReader::new(company_id, &mut connection, &catalogue);
            reader
                .require(&capability, purpose, mode, now_ms())
                .await
                .map(|_| ())
                .map_err(map_tx)
        })
    }

    fn access<'a>(
        &'a self,
        company: &'a str,
        capability: &'a str,
    ) -> DeferredFuture<'a, DeferredAccess> {
        let pool = self.pool.clone();
        let catalogue = self.catalogue.clone();
        let (company, capability) = (company.to_owned(), capability.to_owned());
        Box::pin(async move {
            let mode = people_enforcement_mode()?;
            let mut connection = pool.raw().acquire().await.map_err(|_| unavailable())?;
            let company_id = CompanyId::new(company).map_err(|_| invalid_bind())?;
            let mut reader =
                PgCapabilityDecisionReader::new(company_id, &mut connection, &catalogue);
            let access: CommercialAccess =
                reader.access(&capability, mode, now_ms()).await.map_err(map_tx)?;
            // The deferred slice consumes only `settle_existing`
            // (other-liabilities `canRemit`); `revision` carries no
            // consumer there, so it records only whether the Commercial
            // revision string is present (always true outside defects).
            Ok(DeferredAccess {
                new_work: access.new_work,
                settle_existing: access.settle_existing,
                history: access.history,
                revision: !access.revision.is_empty(),
            })
        })
    }
}

// ── EnforcementPort (people/{id} enforced/open statement pair) ─────────

pub(crate) struct PeopleEnforcement;

impl EnforcementPort for PeopleEnforcement {
    fn enforced<'a>(&'a self) -> DeferredFuture<'a, bool> {
        Box::pin(async move { Ok(people_enforcement_mode()? == PackageEnforcementMode::Enforced) })
    }
}

// ── WorkforcePurchasePort (people.workforce controls for people/{id}) ──

pub(crate) struct PeopleWorkforcePurchase {
    pool: DatabasePool,
    catalogue: Arc<CommercialCatalogue>,
}

impl PeopleWorkforcePurchase {
    pub(crate) fn new(pool: DatabasePool, catalogue: Arc<CommercialCatalogue>) -> Self {
        Self { pool, catalogue }
    }
}

impl WorkforcePurchasePort for PeopleWorkforcePurchase {
    fn workforce_purchase<'a>(
        &'a self,
        company: &'a str,
        _user: &'a str,
    ) -> DeferredFuture<'a, Option<Value>> {
        let pool = self.pool.clone();
        let catalogue = self.catalogue.clone();
        let company = company.to_owned();
        Box::pin(async move {
            // TS `workforcePurchaseControls`: undefined in disabled mode
            // (the slice then omits the key); otherwise one
            // `people.workforce` access observation. The retained
            // current-authority recheck needs the full actor, which this
            // trait does not carry (see module doc).
            let mode = people_enforcement_mode()?;
            if mode == PackageEnforcementMode::Disabled {
                return Ok(None);
            }
            let mut connection = pool.raw().acquire().await.map_err(|_| unavailable())?;
            let company_id = CompanyId::new(company).map_err(|_| invalid_bind())?;
            let mut reader =
                PgCapabilityDecisionReader::new(company_id, &mut connection, &catalogue);
            let access: CommercialAccess =
                reader.access("people.workforce", mode, now_ms()).await.map_err(map_tx)?;
            Ok(Some(json!({
                "newWork": access.new_work,
                "settleExisting": access.settle_existing,
                "history": access.history,
                "revision": access.revision,
            })))
        })
    }
}

// ── PayrollBenefitSourcePort (Benefits released payroll inputs) ────────

pub(crate) struct PgBenefitSource {
    pool: DatabasePool,
}

impl PgBenefitSource {
    pub(crate) fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PayrollBenefitSourcePort for PgBenefitSource {
    fn benefit_inputs<'a>(
        &'a self,
        company: &'a str,
        engagement: &'a str,
        currency: &'a str,
        period_end: &'a str,
        period_start: &'a str,
    ) -> DeferredFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let request = PayrollInputsRequest {
            company_id: company.to_owned(),
            engagement_id: engagement.to_owned(),
            currency: currency.to_owned(),
            period_end: period_end.to_owned(),
            period_start: period_start.to_owned(),
        };
        Box::pin(async move {
            request.validate()?;
            let facts = PgPayrollInputRead::new(pool).released(&request).await?;
            // `PayrollInputFact` serializes with the exact TS
            // `PayrollInputRow` keys (id, plan_name,
            // employee_deduction_minor, employer_cost_minor,
            // source_election_version); the slice deep-compares these
            // rows against the stored snapshot `benefitInputs`.
            facts
                .iter()
                .map(serde_json::to_value)
                .collect::<Result<Vec<Value>, _>>()
                .map_err(|_| unavailable())
        })
    }
}

// ── PayrollOtherFinancePort (finance_rd_payroll_other_* state) ─────────

/// Renumber retained `?` placeholders to `$1..$n` outside single-quoted
/// strings (precedent: `executive_reads::renumber` in the runtime
/// server crate). The eleven statements executed below carry binds only;
/// no literal `?` occurs outside quotes in them.
fn renumber(sql: &str) -> String {
    let bytes = sql.as_bytes();
    let mut out = String::with_capacity(sql.len());
    let mut quoted = false;
    let mut n = 0usize;
    let mut seg = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\'' {
            if quoted && bytes.get(i + 1) == Some(&b'\'') {
                i += 2;
                continue;
            }
            quoted = !quoted;
            i += 1;
            continue;
        }
        if b == b'?' && !quoted {
            out.push_str(&sql[seg..i]);
            n += 1;
            out.push_str(&format!("${n}"));
            i += 1;
            seg = i;
            continue;
        }
        i += 1;
    }
    out.push_str(&sql[seg..]);
    out
}

fn statement(kind: &str) -> Result<&'static NativeReadStatement, TxError> {
    read_statement(kind).ok_or_else(|| TxError::Business(unavailable()))
}

fn db_err() -> TxError {
    TxError::Business(unavailable())
}

/// Every `image` row parsed back to a JSON value, mirroring the TS
/// `nativeRows` helper (`JSON.parse(row.image)`).
async fn image_list(
    connection: &mut sqlx::PgConnection,
    kind: &str,
    binds: &[&str],
) -> Result<Vec<Value>, TxError> {
    let planned = statement(kind)?;
    if planned.bind_count != binds.len() {
        return Err(db_err());
    }
    let mut query = sqlx::query(sqlx::AssertSqlSafe(renumber(planned.sql)));
    for bind in binds {
        query = query.bind(*bind);
    }
    let rows = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| db_err())?;
    rows.iter()
        .map(|row| {
            let image: String = row.try_get("image").map_err(|_| db_err())?;
            serde_json::from_str(&image).map_err(|_| db_err())
        })
        .collect()
}

async fn image_scalar(
    connection: &mut sqlx::PgConnection,
    kind: &str,
    binds: &[&str],
) -> Result<Option<Value>, TxError> {
    let planned = statement(kind)?;
    if planned.bind_count != binds.len() {
        return Err(db_err());
    }
    let mut query = sqlx::query(sqlx::AssertSqlSafe(renumber(planned.sql)));
    for bind in binds {
        query = query.bind(*bind);
    }
    let row = query
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| db_err())?;
    row.map(|row| {
        let image: String = row.try_get("image").map_err(|_| db_err())?;
        serde_json::from_str(&image).map_err(|_| db_err())
    })
    .transpose()
}

/// Text column as the slice consumes it. String columns decode directly;
/// a JSON-typed column decodes to a value whose string form is the JSON
/// text (the slice parses `result_json` / `authority_json` / `statement`
/// / `movement` back with `serde_json::from_str`).
fn text_column(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<String>, TxError> {
    if let Ok(Some(text)) = row.try_get::<Option<String>, _>(column) {
        return Ok(Some(text));
    }
    if let Ok(Some(value)) = row.try_get::<Option<Value>, _>(column) {
        return Ok(Some(match value {
            Value::String(text) => text,
            other => other.to_string(),
        }));
    }
    // A present-but-undecodable column is undecodable in both shapes;
    // only a genuine SQL NULL reaches here as Ok(None) above. Re-probe
    // the string shape to distinguish NULL from a decode failure.
    row.try_get::<Option<String>, _>(column)
        .map_err(|_| db_err())
}

fn required_text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, TxError> {
    text_column(row, column)?.ok_or_else(|| TxError::Business(remittance_source_changed()))
}

/// Raw `finance_rd_payroll_other_bank_evidence` rows as the slice's
/// `other_retained_evidence` consumes them: text fields the slice parses
/// itself (`result_json`, `statement`, `movement`, `authority_json`),
/// plus `command_id` / `actor_id` identity strings.
async fn evidence_rows(
    connection: &mut sqlx::PgConnection,
    company: &str,
    run_id: &str,
) -> Result<Vec<Value>, TxError> {
    let planned = statement("finance_rd_payroll_other_bank_evidence")?;
    if planned.bind_count != 2 {
        return Err(db_err());
    }
    let rows = sqlx::query(sqlx::AssertSqlSafe(renumber(planned.sql)))
        .bind(company)
        .bind(run_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| db_err())?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        let mut object = Map::new();
        for column in ["command_id", "actor_id", "request_hash"] {
            object.insert(
                column.to_owned(),
                Value::String(required_text(row, column)?),
            );
        }
        for column in ["result_json", "authority_json", "statement", "movement"] {
            object.insert(
                column.to_owned(),
                Value::String(required_text(row, column)?),
            );
        }
        let ignored = text_column(row, "ignored_receipts")?;
        object.insert(
            "ignored_receipts".to_owned(),
            ignored.map(Value::String).unwrap_or(Value::Null),
        );
        out.push(Value::Object(object));
    }
    Ok(out)
}

fn header_text(header: &Value, field: &str) -> Option<String> {
    match header.get(field) {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Number(number)) => Some(number.to_string()),
        _ => None,
    }
}

pub(crate) struct PgOtherFinance {
    pool: DatabasePool,
}

impl PgOtherFinance {
    pub(crate) fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PayrollOtherFinancePort for PgOtherFinance {
    fn finance_state<'a>(
        &'a self,
        company: &'a str,
        source: &'a OtherSource,
    ) -> DeferredFuture<'a, PayrollOtherFinanceState> {
        let pool = self.pool.clone();
        let company = company.to_owned();
        let journal_id = source.journal_id.clone();
        let run_id = source.run_id();
        let currency = source.currency();
        Box::pin(async move {
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    let journal_id = journal_id.clone();
                    let run_id = run_id.clone();
                    let currency = currency.clone();
                    Box::pin(async move {
                        // TS `payrollOtherFinanceState`
                        // (`payroll-other-remittance-facts.ts:11-28`):
                        // header first (missing = retained 409), then
                        // lines + the eight reference groups,
                        // remittances and bank evidence over the same
                        // Holding pool. Kind strings are the Finance
                        // owner's registered `finance_rd_*` contracts.
                        let Some(header) = image_scalar(
                            connection,
                            "finance_rd_payroll_other_journal_image",
                            &[&journal_id, &company, &run_id, &currency],
                        )
                        .await?
                        else {
                            return Err(TxError::Business(posting_missing(
                                "Use the original posted Payroll accrual journal.",
                            )));
                        };
                        let chart_id = header_text(&header, "chart_id").ok_or_else(db_err)?;
                        let lines = image_list(
                            connection,
                            "finance_rd_payroll_journal_line_image",
                            &[&journal_id],
                        )
                        .await?;
                        let charts = image_list(
                            connection,
                            "finance_rd_payroll_other_charts",
                            &[&chart_id, &company],
                        )
                        .await?;
                        let accounts = image_list(
                            connection,
                            "finance_rd_payroll_other_accounts",
                            &[&chart_id, &company],
                        )
                        .await?;
                        let periods =
                            image_list(connection, "finance_rd_payroll_other_periods", &[&company])
                                .await?;
                        let money =
                            image_list(connection, "finance_rd_payroll_other_money", &[&company])
                                .await?;
                        let scales =
                            image_list(connection, "finance_rd_payroll_other_scales", &[&company])
                                .await?;
                        let rates =
                            image_list(connection, "finance_rd_payroll_other_rates", &[&company])
                                .await?;
                        let rules =
                            image_list(connection, "finance_rd_payroll_other_rules", &[&company])
                                .await?;
                        let mappings = image_list(
                            connection,
                            "finance_rd_payroll_other_mappings",
                            &[&company],
                        )
                        .await?;
                        let remittances = image_list(
                            connection,
                            "finance_rd_payroll_other_remittances",
                            &[&company, &run_id],
                        )
                        .await?;
                        let evidence = evidence_rows(connection, &company, &run_id).await?;
                        let references = json!({
                            "charts": charts,
                            "accounts": accounts,
                            "periods": periods,
                            "money": money,
                            "scales": scales,
                            "rates": rates,
                            "rules": rules,
                            "mappings": mappings,
                        });
                        let accrual_image = js_stringify(&json!([header.clone(), lines.clone()]));
                        let reference_image = js_stringify(&references);
                        Ok(PayrollOtherFinanceState {
                            header,
                            lines,
                            accounts,
                            periods,
                            remittances,
                            evidence,
                            reference_image,
                            accrual_image,
                        })
                    })
                })
                .await
                .map_err(map_tx)
        })
    }
}

// ── Production bundle ───────────────────────────────────────────────────

/// The real per-Holding `CompositionPorts`: Benefits and Finance Pg
/// readers over `pool`, Commercial purchase/workforce decisions over
/// `pool` with the checked-in catalogue, People enforcement mode from
/// the environment. A catalogue failure fails the whole bundle closed
/// (the PDA mount then skips this Holding's deferred target instead of
/// mounting the documented `CompositionPorts::default()` deviation).
pub(crate) fn production_ports(pool: DatabasePool) -> Result<CompositionPorts, BusinessError> {
    let catalogue = Arc::new(current_package_catalogue()?);
    Ok(CompositionPorts {
        benefits: Some(Arc::new(PgBenefitSource::new(pool.clone()))),
        finance: Some(Arc::new(PgOtherFinance::new(pool.clone()))),
        purchase: Some(Arc::new(PeoplePurchase::new(
            pool.clone(),
            catalogue.clone(),
        ))),
        enforcement: Some(Arc::new(PeopleEnforcement)),
        workforce_purchase: Some(Arc::new(PeopleWorkforcePurchase::new(pool, catalogue))),
    })
}
