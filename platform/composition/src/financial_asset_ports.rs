//! Composition ports for the Finance asset-accounting unit
//! (`PgAssetAccountingPortsOptions` + `AssetPostingPrerequisitePort`).
//!
//! One struct implements all five cross-owner ports on the caller's
//! serializable unit connection, mirroring the TS units in
//! `finance-assets.ts` / `assets-financial-unit.ts`:
//! authorization revalidation, journal planning + persistence via
//! `PgJournalStore`, money snapshots, reviewed book-policy disposals and
//! the Workflow reviewed-decision effect. Reference setups (chart,
//! account, period, rate) persist on this port's own serializable unit
//! over the Holding pool, mirroring the Finance setup writers and the
//! `money.rate.confirm` owner-write plan.
//!
//! The asset actor carries only user/company ids, so queued-authority
//! revalidation resolves the caller's current holding-scope assignment
//! (and `finance.*` permission where the TS unit checked one) on the
//! unit connection via `iam_assignment_active` / `iam_role_allows`
//! instead of trusting the minted actor alone. The synchronous
//! authorization port has no connection; it binds the actor to the
//! configured target Company and defers permission proof to the async
//! ports on the unit connection.
use std::collections::BTreeMap;
use std::sync::Arc;

use erpx_assets_server::public::asset_accounting_http::{
    ASSETS_ACCOUNTING_UNAVAILABLE_CODE, ASSETS_ACCOUNTING_UNAVAILABLE_MESSAGE,
};
use erpx_finance_server::public::asset_accounting::{
    AssetAccountingActor, AssetAuthorizationPort, AssetDecisionPort, AssetDecisionRecord,
    AssetJournalPort,
    AssetMoneyPort, AssetPermission, AssetPolicyDisposal, AssetPolicyDisposalInput,
    AssetPolicyDisposalPort, AssetPortFuture, AssetPostingPrerequisitePort, AssetPostingSetupKind,
    AssetPostingSetupRequest, JournalPreparationInput, MoneySnapshotInput as AssetMoneyInput,
    PolicyDisposalStatus, PreparedJournal,
};
use erpx_finance_server::public::money_snapshot::{
    MoneySnapshotInput as FinanceMoneyInput, lock_money_snapshot_sources, prepare_money_snapshot,
};
use erpx_finance_server::public::{
    FinanceActor, FinanceCollation, JournalAuthority, JournalDraft, JournalError, JournalLineInput,
    JournalPreparation, JournalStatus, PgJournalPreparation, PgJournalStore,
    embedded_currency_rules, prepare_journal,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
    TimestampMillis, UserId,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, PgPool};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        ASSETS_ACCOUNTING_UNAVAILABLE_CODE,
        ASSETS_ACCOUNTING_UNAVAILABLE_MESSAGE,
    )
}

fn company_finance_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_FINANCE_REQUIRED",
        "Use a current Company Finance assignment for Asset recognition and disposal.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ASSET_CHANGED",
        "Reload and review the current asset revision.",
    )
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn map_business<T>(r: Result<T, PgTransactionError<BusinessError>>) -> Result<T, BusinessError> {
    r.map_err(|e| match e {
        PgTransactionError::Business(b) => b,
        PgTransactionError::Persistence(_) => unavailable(),
    })
}

fn map_journal<T>(r: Result<T, PgTransactionError<JournalError>>) -> Result<T, BusinessError> {
    r.map_err(|e| match e {
        PgTransactionError::Business(b) => {
            // `BusinessError` messages are `&'static str`; keep the exact
            // domain wording for the static journal codes.
            let message = match b.code {
                "CHART_NOT_FOUND" => "Active chart not found.",
                "ACCOUNT_INVALID" => {
                    "Every posting account must be active and belong to this chart."
                }
                "PERIOD_CLOSED" => "The accounting period does not accept postings.",
                "PERIOD_NOT_FOUND" => "Accounting period not found.",
                "DATE_OUTSIDE_PERIOD" => "Entry date is outside the accounting period.",
                "OPENING_BALANCE_EXISTS" => {
                    "Reverse or finish the existing opening balance before importing another one."
                }
                _ => "The Finance journal could not be prepared.",
            };
            BusinessError::new(b.kind, b.code, message)
        }
        PgTransactionError::Persistence(_) => unavailable(),
    })
}

struct ClockRef(Arc<dyn Clock + Send + Sync>);

impl Clock for ClockRef {
    fn now(&self) -> TimestampMillis {
        self.0.now()
    }
}

/// Current holding-scope assignment for one user/Company on the unit
/// connection, optionally requiring a Finance permission the TS unit
/// revalidated (`finance.read` / `finance.write` / `finance.approve`).
async fn resolve_assignment(
    connection: &mut PgConnection,
    user_id: &str,
    company_id: &str,
    now: i64,
    permission: Option<&str>,
) -> Result<Option<String>, BusinessError> {
    let row: Option<String> = if let Some(permission) = permission {
        sqlx::query_scalar(
            "SELECT a.id::text FROM assignments a \
             WHERE a.user_id=$1 AND a.company_id=$2 AND a.scope_kind='holding' \
             AND a.revoked_at IS NULL AND iam_assignment_active(a.id,$3) \
             AND iam_role_allows(a.role,a.company_id,$4) \
             ORDER BY a.valid_until DESC LIMIT 1",
        )
        .bind(user_id)
        .bind(company_id)
        .bind(now)
        .bind(permission)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?
    } else {
        sqlx::query_scalar(
            "SELECT a.id::text FROM assignments a \
             WHERE a.user_id=$1 AND a.company_id=$2 AND a.scope_kind='holding' \
             AND a.revoked_at IS NULL AND iam_assignment_active(a.id,$3) \
             ORDER BY a.valid_until DESC LIMIT 1",
        )
        .bind(user_id)
        .bind(company_id)
        .bind(now)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?
    };
    Ok(row)
}

/// Bound journal authority: only the exact resolved actor and draft the
/// composition prepared may authorize (sibling `BoundJournal` shape).
struct AssetJournalAuthority {
    actor: FinanceActor,
    draft: JournalDraft,
}

impl JournalAuthority for AssetJournalAuthority {
    type Error = PgTransactionError<JournalError>;

    async fn authorize(
        &mut self,
        actor: &FinanceActor,
        draft: &JournalDraft,
    ) -> Result<(), Self::Error> {
        let lines = draft.lines.len() == self.draft.lines.len()
            && draft.lines.iter().zip(&self.draft.lines).all(|(a, b)| {
                a.account_id == b.account_id
                    && a.debit == b.debit
                    && a.credit == b.credit
                    && a.description == b.description
                    && a.dimensions == b.dimensions
            });
        if actor != &self.actor
            || !lines
            || draft.chart_id != self.draft.chart_id
            || draft.period_id != self.draft.period_id
            || draft.entry_date != self.draft.entry_date
            || draft.currency != self.draft.currency
            || draft.fx_rate != self.draft.fx_rate
            || draft.memo != self.draft.memo
            || draft.source_type != self.draft.source_type
            || draft.source_id != self.draft.source_id
            || draft.is_opening
        {
            return Err(JournalError {
                kind: FailureKind::Forbidden,
                code: "FINANCE_CURRENT_AUTHORITY_REQUIRED",
                message: "Choose the current authorized Finance workspace.".into(),
            }
            .into());
        }
        Ok(())
    }
}

fn to_draft(input: &JournalPreparationInput) -> JournalDraft {
    JournalDraft {
        chart_id: input.chart_id.clone(),
        period_id: input.period_id.clone(),
        entry_date: input.entry_date.clone(),
        currency: input.currency.clone(),
        fx_rate: None,
        is_opening: input.is_opening,
        memo: input.memo.clone(),
        source_type: input.source_type.clone(),
        source_id: Some(input.source_id.clone()),
        lines: input
            .lines
            .iter()
            .map(|line| JournalLineInput {
                account_id: line.account_id.clone(),
                description: None,
                debit: line.debit.clone(),
                credit: line.credit.clone(),
                dimensions: Some(line.dimensions.clone()),
            })
            .collect(),
    }
}

/// All five cross-owner ports plus posting-setup persistence for one
/// registered Holding (company resolved from the actor per call, so a
/// single instance serves every company of the Holding).
pub struct FinancialAssetPorts {
    holding: HoldingId,
    clock: Arc<dyn Clock + Send + Sync>,
    pool: PgPool,
}

impl FinancialAssetPorts {
    pub fn new(holding: HoldingId, clock: Arc<dyn Clock + Send + Sync>, pool: PgPool) -> Self {
        Self {
            holding,
            clock,
            pool,
        }
    }

    async fn finance_actor(
        &self,
        connection: &mut PgConnection,
        actor: &AssetAccountingActor,
        permission: &str,
    ) -> Result<FinanceActor, BusinessError> {
        let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
        let assignment = resolve_assignment(
            connection,
            &actor.user_id,
            &actor.company_id,
            self.clock.now().get(),
            Some(permission),
        )
        .await?
        .ok_or_else(company_finance_required)?;
        Ok(FinanceActor {
            user_id: UserId::new(actor.user_id.clone()).map_err(|_| unavailable())?,
            holding_id: self.holding.clone(),
            company_id: company,
            assignment_id: AssignmentId::new(assignment).map_err(|_| unavailable())?,
        })
    }

    async fn prepare_journal_on(
        &self,
        connection: &mut PgConnection,
        actor: &FinanceActor,
        draft: &JournalDraft,
        key: &str,
        persist: bool,
    ) -> Result<JournalPreparation, BusinessError> {
        let rules = embedded_currency_rules().map_err(|_| unavailable())?;
        let collation = FinanceCollation::english().map_err(|_| unavailable())?;
        let clock = ClockRef(self.clock.clone());
        let command_key = CommandKey::new(key.to_owned()).map_err(|_| unavailable())?;
        let plan = {
            let mut authority = AssetJournalAuthority {
                actor: actor.clone(),
                draft: draft.clone(),
            };
            let mut ports = map_journal(PgJournalPreparation::new(
                connection,
                actor,
                &mut authority,
                &clock,
                &rules,
                &collation,
            ))?;
            map_journal(
                prepare_journal(
                    &mut ports,
                    actor,
                    draft,
                    &command_key,
                    JournalStatus::Posted,
                )
                .await,
            )?
        };
        if persist {
            let mut store = PgJournalStore::new(
                actor.holding_id.clone(),
                actor.company_id.clone(),
                connection,
            );
            map_journal(store.persist(&plan).await)?;
        }
        Ok(plan)
    }
}

impl AssetAuthorizationPort for FinancialAssetPorts {
    fn require(
        &self,
        actor: &AssetAccountingActor,
        permission: AssetPermission,
    ) -> Result<AssetAccountingActor, BusinessError> {
        if actor.user_id.is_empty() {
            return Err(BusinessError::new(
                FailureKind::Unauthenticated,
                "UNAUTHENTICATED",
                "Sign in to continue.",
            ));
        }
        let required = match permission {
            AssetPermission::Read => "finance.read",
            AssetPermission::Write => "finance.write",
            AssetPermission::Approve => "finance.approve",
        };
        if !actor.permissions.iter().any(|value| value == required) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            ));
        }
        Ok(actor.clone())
    }
}

impl AssetJournalPort for FinancialAssetPorts {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AssetAccountingActor,
        input: &'a JournalPreparationInput,
        key: &'a str,
    ) -> AssetPortFuture<'a, PreparedJournal> {
        Box::pin(async move {
            let finance_actor = self
                .finance_actor(connection, actor, "finance.read")
                .await?;
            let draft = to_draft(input);
            let plan = self
                .prepare_journal_on(connection, &finance_actor, &draft, key, true)
                .await?;
            Ok(PreparedJournal {
                journal_id: plan.journal_id().to_owned(),
            })
        })
    }
}

impl AssetMoneyPort for FinancialAssetPorts {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AssetAccountingActor,
        input: &'a AssetMoneyInput,
    ) -> AssetPortFuture<'a, ()> {
        Box::pin(async move {
            let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
            let amount_units: i64 = input.amount_units.parse().map_err(|_| {
                BusinessError::invalid(
                    "MONEY_SNAPSHOT_INVALID",
                    "Provide valid Money snapshot facts.",
                )
            })?;
            // Finance owns the money utility fences; the snapshot unit
            // refuses to prepare or persist without them (pos_effects
            // precedent).
            map_business(lock_money_snapshot_sources(connection).await)?;
            let clock = ClockRef(self.clock.clone());
            let prepared = map_business(
                prepare_money_snapshot(
                    connection,
                    &company,
                    FinanceMoneyInput {
                        source_type: input.source_type.clone(),
                        source_id: input.source_id.clone(),
                        amount_kind: input.amount_kind.clone(),
                        transaction_date: input.transaction_date.clone(),
                        currency: input.currency.clone(),
                        currency_scale: Some(i64::from(input.currency_scale)),
                        amount_units,
                    },
                    &clock,
                )
                .await,
            )?;
            map_business(prepared.persist(connection).await).map(|_| ())
        })
    }
}

impl AssetDecisionPort for FinancialAssetPorts {
    fn record<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AssetAccountingActor,
        record: AssetDecisionRecord<'a>,
    ) -> AssetPortFuture<'a, ()> {
        let AssetDecisionRecord {
            decision_id,
            key,
            record_id,
            action,
            reviewed_version,
            decision_hash,
            now,
        } = record;
        Box::pin(async move {
            let assignment = resolve_assignment(
                connection,
                &actor.user_id,
                &actor.company_id,
                self.clock.now().get(),
                None,
            )
            .await?
            .ok_or_else(company_finance_required)?;
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM decision_evidence WHERE id=$1 OR command_id=$2)",
            )
            .bind(decision_id)
            .bind(key)
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
            if exists {
                return Err(changed());
            }
            sqlx::query(
                "INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,\
                 assignment_id,reviewed_version,input_digest,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
            )
            .bind(decision_id)
            .bind(key)
            .bind(record_id)
            .bind(action)
            .bind(&actor.user_id)
            .bind(&assignment)
            .bind(reviewed_version)
            .bind(decision_hash)
            .bind(now)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
            Ok(())
        })
    }
}

fn vstr(v: &Value, key: &str) -> Option<String> {
    match v.get(key)? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn vi64(v: &Value, key: &str) -> Option<i64> {
    match v.get(key)? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

/// A stored JSON fact may arrive as a JSON value (jsonb column) or as
/// JSON text (text column); normalize both like TS `JSON.parse(String(..))`.
fn field_json(v: &Value, key: &str) -> Option<Value> {
    match v.get(key)? {
        Value::String(s) => serde_json::from_str(s).ok(),
        other => Some(other.clone()),
    }
}

fn decimal2_minor(value: &str) -> Option<i128> {
    let (sign, digits) = match value.trim().strip_prefix('-') {
        Some(rest) => (-1i128, rest),
        None => (1i128, value.trim()),
    };
    let (whole, fraction) = match digits.split_once('.') {
        Some((w, f)) => (w, f),
        None => (digits, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || fraction.len() > 2
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let whole: i128 = whole.parse().ok()?;
    let fraction: i128 = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<i128>().ok()? * if fraction.len() == 1 { 10 } else { 1 }
    };
    Some(sign * (whole * 100 + fraction))
}

fn minor_decimal(minor: i128) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

struct PolicyBook {
    chart_id: String,
    cost_account: String,
    accumulated_account: String,
    expense_account: String,
    rule_id: Option<String>,
}

impl AssetPolicyDisposalPort for FinancialAssetPorts {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AssetAccountingActor,
        asset_id: &'a str,
        input: &'a AssetPolicyDisposalInput,
        key: &'a str,
        status: PolicyDisposalStatus,
    ) -> AssetPortFuture<'a, AssetPolicyDisposal> {
        Box::pin(async move {
            let company = actor.company_id.clone();
            // TS `prepareAssetPolicyDisposal`: no active book policy
            // means the primary-book disposal stands alone.
            let p: Option<Value> = sqlx::query_scalar(
                "SELECT to_jsonb(e) FROM finance_asset_policy_editions e \
                 WHERE asset_id=$1 AND company_id=$2 AND status='active'",
            )
            .bind(asset_id)
            .bind(&company)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
            let Some(p) = p else {
                return Ok(AssetPolicyDisposal::default());
            };
            let a: Option<Value> = sqlx::query_scalar(
                "SELECT to_jsonb(x) FROM (SELECT a.*,c.chart_id FROM finance_assets a \
                 JOIN finance_accounts c ON c.id=a.account_id \
                 WHERE a.id=$1 AND a.company_id=$2 AND a.status='in_service') x",
            )
            .bind(asset_id)
            .bind(&company)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
            let Some(a) = a else {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "ASSET_NOT_RECOGNIZED",
                    "The asset carrying value is unavailable for disposal.",
                ));
            };
            let pending_run: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM finance_asset_policy_runs WHERE asset_id=$1 AND status='draft')",
            )
            .bind(asset_id)
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
            let pending_policy: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM finance_asset_policy_editions WHERE asset_id=$1 AND status='draft')",
            )
            .bind(asset_id)
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
            if pending_run || pending_policy {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "ASSET_POLICY_PENDING",
                    "Decide depreciation and policy drafts before disposal.",
                ));
            }
            let content = field_json(&p, "content_json").ok_or_else(unavailable)?;
            let definition_charts: Vec<String> = content
                .get("books")
                .and_then(Value::as_array)
                .map(|books| {
                    books
                        .iter()
                        .filter_map(|b| b.get("chartId").and_then(Value::as_str).map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let dimensions: BTreeMap<String, String> = content
                .get("dimensions")
                .and_then(Value::as_object)
                .map(|object| {
                    object
                        .iter()
                        .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
                        .collect()
                })
                .unwrap_or_default();
            let legacy: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM finance_asset_depreciations WHERE asset_id=$1",
            )
            .bind(asset_id)
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
            let history: Vec<Value> = sqlx::query_scalar(
                "SELECT to_jsonb(r) FROM finance_asset_policy_runs r \
                 WHERE asset_id=$1 AND status='posted' ORDER BY ordinal",
            )
            .bind(asset_id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
            for (i, row) in history.iter().enumerate() {
                if vi64(row, "ordinal") != Some(legacy + i as i64 + 1) {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "ASSET_POLICY_HISTORY_CHANGED",
                        "Reconcile the posted depreciation sequence first.",
                    ));
                }
            }
            let a_chart = vstr(&a, "chart_id").ok_or_else(unavailable)?;
            let a_currency = vstr(&a, "currency").ok_or_else(unavailable)?;
            let a_cost_account = vstr(&a, "account_id").unwrap_or_default();
            let a_accum_account = vstr(&a, "depreciation_account_id").unwrap_or_default();
            let a_expense_account = vstr(&a, "depreciation_expense_account_id").unwrap_or_default();
            let rules: Vec<Value> = sqlx::query_scalar(
                "SELECT to_jsonb(x) FROM (SELECT DISTINCT ON (secondary_chart_id) \
                 id,secondary_chart_id,effective_date FROM finance_book_rules \
                 WHERE company_id=$1 AND primary_chart_id=$2 AND status='approved' \
                 AND effective_date<=$3::date ORDER BY secondary_chart_id,effective_date DESC) x",
            )
            .bind(&company)
            .bind(&a_chart)
            .bind(&input.entry_date)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
            let mut expected_charts = vec![a_chart.clone()];
            for rule in &rules {
                expected_charts.push(vstr(rule, "secondary_chart_id").unwrap_or_default());
            }
            if definition_charts.len() != expected_charts.len()
                || definition_charts
                    .iter()
                    .any(|id| !expected_charts.contains(id))
            {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "ASSET_ALL_BOOK_POLICIES_REQUIRED",
                    "Review a depreciation policy for the primary book and every enabled secondary book.",
                ));
            }
            let mut books = vec![PolicyBook {
                chart_id: a_chart.clone(),
                cost_account: a_cost_account.clone(),
                accumulated_account: a_accum_account.clone(),
                expense_account: a_expense_account.clone(),
                rule_id: None,
            }];
            for rule in &rules {
                let rule_id = vstr(rule, "id").ok_or_else(unavailable)?;
                let mappings: Vec<Value> = sqlx::query_scalar(
                    "SELECT to_jsonb(m) FROM finance_book_account_mappings m \
                     WHERE rule_id=$1 AND primary_account_id IN ($2,$3,$4) ORDER BY primary_account_id",
                )
                .bind(&rule_id)
                .bind(&a_cost_account)
                .bind(&a_accum_account)
                .bind(&a_expense_account)
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
                if mappings.len() != 3 {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "ASSET_BOOK_MAPPING_REQUIRED",
                        "Complete every book's asset mappings.",
                    ));
                }
                let secondary = |primary: &str| -> Result<String, BusinessError> {
                    mappings
                        .iter()
                        .find(|m| vstr(m, "primary_account_id").as_deref() == Some(primary))
                        .and_then(|m| vstr(m, "secondary_account_id"))
                        .ok_or_else(|| {
                            BusinessError::new(
                                FailureKind::Conflict,
                                "ASSET_BOOK_MAPPING_REQUIRED",
                                "Complete every book's asset mappings.",
                            )
                        })
                };
                books.push(PolicyBook {
                    chart_id: vstr(rule, "secondary_chart_id").ok_or_else(unavailable)?,
                    cost_account: secondary(&a_cost_account)?,
                    accumulated_account: secondary(&a_accum_account)?,
                    expense_account: secondary(&a_expense_account)?,
                    rule_id: Some(rule_id),
                });
            }
            let account_ids: Vec<String> = books
                .iter()
                .flat_map(|b| {
                    [
                        b.cost_account.clone(),
                        b.accumulated_account.clone(),
                        b.expense_account.clone(),
                    ]
                })
                .collect();
            let accounts: Vec<Value> = sqlx::query_scalar(
                "SELECT to_jsonb(x) FROM (SELECT a.id,a.version,a.category,a.control_kind,a.currency,\
                 c.status chart_status,c.base_currency FROM finance_accounts a \
                 JOIN finance_charts c ON c.id=a.chart_id \
                 WHERE a.company_id=$1 AND a.status='active' \
                 AND a.id IN (SELECT jsonb_array_elements_text($2::jsonb))) x ORDER BY x.id",
            )
            .bind(&company)
            .bind(serde_json::to_string(&account_ids).map_err(|_| unavailable())?)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
            let account_by_id = |id: &str| {
                accounts
                    .iter()
                    .find(|r| vstr(r, "id").as_deref() == Some(id))
            };
            let books_invalid = accounts.len() != account_ids.len()
                || accounts.iter().any(|r| {
                    vstr(r, "currency").as_deref() != Some(a_currency.as_str())
                        || vstr(r, "base_currency").as_deref() != Some(a_currency.as_str())
                        || vstr(r, "chart_status").as_deref() != Some("active")
                        || vstr(r, "control_kind").as_deref() != Some("none")
                })
                || books.iter().any(|b| {
                    account_by_id(&b.cost_account)
                        .and_then(|r| vstr(r, "category"))
                        .as_deref()
                        != Some("asset")
                        || account_by_id(&b.accumulated_account)
                            .and_then(|r| vstr(r, "category"))
                            .as_deref()
                            != Some("asset")
                        || account_by_id(&b.expense_account)
                            .and_then(|r| vstr(r, "category"))
                            .as_deref()
                            != Some("expense")
                });
            if books_invalid {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "ASSET_BOOK_ACCOUNT_CHANGED",
                    "Use active same-currency noncontrol asset and expense accounts in every book.",
                ));
            }
            let book_json = json!({
                "books": books.iter().map(|b| json!({
                    "chartId": b.chart_id,
                    "costAccount": b.cost_account,
                    "accumulatedAccount": b.accumulated_account,
                    "expenseAccount": b.expense_account,
                    "ruleId": b.rule_id,
                })).collect::<Vec<_>>(),
                "rules": rules,
                "accounts": accounts,
            });
            let last = history.last();
            if let Some(last) = last
                && vstr(last, "entry_date").is_some_and(|d| d > input.entry_date)
            {
                return Err(BusinessError::new(
                    FailureKind::InvalidInput,
                    "ASSET_DISPOSAL_DATE",
                    "Disposal cannot precede retained book depreciation.",
                ));
            }
            let carried: Vec<(String, String)> = {
                let source = match last {
                    Some(row) => field_json(row, "result_json"),
                    None => field_json(&p, "basis_json"),
                };
                match source.and_then(|v| {
                    v.get("books").and_then(Value::as_array).map(|books| {
                        books
                            .iter()
                            .filter_map(|b| {
                                Some((
                                    b.get("chartId")?.as_str()?.to_owned(),
                                    match b.get("accumulated")? {
                                        Value::String(s) => s.clone(),
                                        other => other.to_string(),
                                    },
                                ))
                            })
                            .collect::<Vec<_>>()
                    })
                }) {
                    Some(books) => books,
                    None => definition_charts
                        .iter()
                        .map(|chart| (chart.clone(), "0.00".to_owned()))
                        .collect(),
                }
            };
            let primary_accum =
                i128::from(vi64(&a, "accumulated_depreciation_minor").ok_or_else(unavailable)?);
            let primary_gain = i128::from(input.proceeds_minor)
                - i128::from(vi64(&a, "cost_minor").ok_or_else(unavailable)?)
                + primary_accum;
            let finance_actor = self
                .finance_actor(connection, actor, "finance.read")
                .await?;
            let persist = matches!(status, PolicyDisposalStatus::Posted);
            let mut journal_ids: Vec<String> = Vec::new();
            let mut mapping_evidence: Vec<Value> = Vec::new();
            for book in books.iter().filter(|b| b.rule_id.is_some()) {
                let rule_id = book.rule_id.clone().ok_or_else(unavailable)?;
                let retained = carried
                    .iter()
                    .find(|(chart, _)| chart == &book.chart_id)
                    .map(|(_, amount)| amount.clone())
                    .ok_or_else(|| {
                        BusinessError::new(
                            FailureKind::Conflict,
                            "ASSET_BOOK_CARRYING_REQUIRED",
                            "Review the asset's secondary-book carrying value before disposal.",
                        )
                    })?;
                let delta = decimal2_minor(&retained).ok_or_else(unavailable)? - primary_accum;
                let secondary_gain = primary_gain + delta;
                let maps: Vec<Value> = sqlx::query_scalar(
                    "SELECT to_jsonb(x) FROM (SELECT m.primary_account_id,m.secondary_account_id,\
                     a.version,a.status FROM finance_book_account_mappings m \
                     JOIN finance_accounts a ON a.id=m.secondary_account_id \
                     WHERE m.rule_id=$1 AND m.primary_account_id IN ($2,$3) ORDER BY m.primary_account_id) x",
                )
                .bind(&rule_id)
                .bind(&input.gain_account_id)
                .bind(&input.loss_account_id)
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
                if maps.len() != 2
                    || maps
                        .iter()
                        .any(|m| vstr(m, "status").as_deref() != Some("active"))
                {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "ASSET_DISPOSAL_BOOK_MAPPING_REQUIRED",
                        "Map the disposal gain and loss accounts in each book.",
                    ));
                }
                let secondary_of = |primary: &str| -> Result<String, BusinessError> {
                    maps.iter()
                        .find(|m| vstr(m, "primary_account_id").as_deref() == Some(primary))
                        .and_then(|m| vstr(m, "secondary_account_id"))
                        .ok_or_else(|| {
                            BusinessError::new(
                                FailureKind::Conflict,
                                "ASSET_DISPOSAL_BOOK_MAPPING_REQUIRED",
                                "Map the disposal gain and loss accounts in each book.",
                            )
                        })
                };
                mapping_evidence.push(Value::Array(maps.clone()));
                let gain_secondary = secondary_of(&input.gain_account_id)?;
                let loss_secondary = secondary_of(&input.loss_account_id)?;
                let mut balances: Vec<(String, i128)> = Vec::new();
                let mut add = |account: &str, amount: i128| {
                    if let Some((_, value)) = balances.iter_mut().find(|(id, _)| id == account) {
                        *value += amount;
                    } else {
                        balances.push((account.to_owned(), amount));
                    }
                };
                add(&book.accumulated_account, delta);
                if primary_gain > 0 {
                    add(&gain_secondary, primary_gain);
                } else if primary_gain < 0 {
                    add(&loss_secondary, primary_gain);
                }
                if secondary_gain > 0 {
                    add(&gain_secondary, -secondary_gain);
                } else if secondary_gain < 0 {
                    add(&loss_secondary, -secondary_gain);
                }
                let lines: Vec<JournalLineInput> = balances
                    .into_iter()
                    .filter(|(_, amount)| *amount != 0)
                    .map(|(account_id, amount)| JournalLineInput {
                        account_id,
                        description: None,
                        debit: minor_decimal(if amount > 0 { amount } else { 0 }),
                        credit: minor_decimal(if amount < 0 { -amount } else { 0 }),
                        dimensions: Some(dimensions.clone()),
                    })
                    .collect();
                if lines.is_empty() {
                    continue;
                }
                let draft = JournalDraft {
                    chart_id: book.chart_id.clone(),
                    period_id: input.period_id.clone(),
                    entry_date: input.entry_date.clone(),
                    currency: a_currency.clone(),
                    fx_rate: None,
                    is_opening: false,
                    memo: "Retire secondary-book asset carrying value".to_owned(),
                    source_type: "book_adjustment".to_owned(),
                    source_id: Some(input.id.clone()),
                    lines,
                };
                let journal_key = format!("{key}:disposal:{}", journal_ids.len());
                let plan = self
                    .prepare_journal_on(connection, &finance_actor, &draft, &journal_key, persist)
                    .await?;
                journal_ids.push(plan.journal_id().to_owned());
            }
            let hash_input = json!({
                "p": p,
                "a": a,
                "book": book_json,
                "history": history,
                "mappingEvidence": mapping_evidence,
                "input": {
                    "id": input.id,
                    "periodId": input.period_id,
                    "entryDate": input.entry_date,
                    "proceeds": input.proceeds_minor,
                    "gainAccountId": input.gain_account_id,
                    "lossAccountId": input.loss_account_id,
                },
            });
            let hash = hex::encode(Sha256::digest(
                serde_json::to_string(&hash_input)
                    .map_err(|_| unavailable())?
                    .as_bytes(),
            ));
            Ok(AssetPolicyDisposal {
                hash: Some(hash),
                dimensions,
                journal_ids,
            })
        })
    }
}

fn istr(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn setup_operation(kind: AssetPostingSetupKind) -> &'static str {
    match kind {
        AssetPostingSetupKind::Chart => "finance.chart.create",
        AssetPostingSetupKind::Account => "finance.account.create",
        AssetPostingSetupKind::Period => "finance.period.create",
        AssetPostingSetupKind::Rate => "money.rate.confirm",
    }
}

fn setup_permission(kind: AssetPostingSetupKind) -> &'static str {
    match kind {
        AssetPostingSetupKind::Rate => "finance.approve",
        _ => "finance.write",
    }
}

fn receipt_hash(key: &str, operation: &str, record_id: &str, wrapper: &Value) -> String {
    let payload = json!({
        "key": key,
        "operation": operation,
        "recordId": record_id,
        "input": wrapper,
    })
    .to_string();
    hex::encode(Sha256::digest(payload.as_bytes()))
}

async fn setup_replay(
    connection: &mut PgConnection,
    key: &str,
    operation: &str,
    wrapper: &Value,
) -> Result<Option<Value>, BusinessError> {
    let row: Option<(String, String, String, Option<Value>)> = sqlx::query_as(
        "SELECT operation,request_hash,record_id,result_json FROM command_receipts \
         WHERE command_id=$1 FOR UPDATE",
    )
    .bind(key)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let Some((saved_operation, saved_hash, record_id, result)) = row else {
        return Ok(None);
    };
    if saved_operation != operation
        || saved_hash != receipt_hash(key, operation, &record_id, wrapper)
    {
        return Err(conflict(
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        ));
    }
    match result {
        Some(Value::String(text)) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|_| unavailable()),
        Some(other) => Ok(Some(other)),
        None => Err(unavailable()),
    }
}

struct Receipt<'a> {
    key: &'a str,
    operation: &'a str,
    actor: &'a AssetAccountingActor,
    hash: &'a str,
    record_id: &'a str,
    result: &'a Value,
    now: i64,
}

async fn write_receipt(
    connection: &mut PgConnection,
    receipt: Receipt<'_>,
) -> Result<(), BusinessError> {
    let Receipt {
        key,
        operation,
        actor,
        hash,
        record_id,
        result,
        now,
    } = receipt;
    let authority = json!({
        "companyId": actor.company_id,
        "userId": actor.user_id,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,\
         result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(key)
    .bind(operation)
    .bind(&actor.user_id)
    .bind(hash)
    .bind(record_id)
    .bind(result.to_string())
    .bind(now)
    .bind(authority)
    .execute(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    Ok(())
}

const SETUP_BEGIN: &str = "BEGIN ISOLATION LEVEL SERIALIZABLE";

impl AssetPostingPrerequisitePort for FinancialAssetPorts {
    fn confirm<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        request: &'a AssetPostingSetupRequest,
        key: &'a str,
    ) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let operation = setup_operation(request.kind);
            let permission = setup_permission(request.kind);
            let wrapper = json!({
                "expectedVersion": 0,
                "contextKey": request.context_key,
                "input": request.input,
            });
            let now = self.clock.now().get();
            let mut connection = self.pool.acquire().await.map_err(|_| unavailable())?;
            let mut tx = connection
                .begin_with(SETUP_BEGIN)
                .await
                .map_err(|_| unavailable())?;
            let outcome = self
                .confirm_in_tx(
                    &mut *tx,
                    actor,
                    request,
                    key,
                    operation,
                    permission,
                    &wrapper,
                    now,
                )
                .await;
            match outcome {
                Ok(result) => {
                    tx.commit().await.map_err(|_| unavailable())?;
                    Ok(result)
                }
                Err(error) => {
                    let _ = tx.rollback().await;
                    Err(error)
                }
            }
        })
    }
}

impl FinancialAssetPorts {
    #[allow(clippy::too_many_arguments)]
    async fn confirm_in_tx(
        &self,
        connection: &mut PgConnection,
        actor: &AssetAccountingActor,
        request: &AssetPostingSetupRequest,
        key: &str,
        operation: &str,
        permission: &str,
        wrapper: &Value,
        now: i64,
    ) -> Result<Value, BusinessError> {
        resolve_assignment(
            connection,
            &actor.user_id,
            &actor.company_id,
            now,
            Some(permission),
        )
        .await?
        .ok_or_else(company_finance_required)?;
        map_business(
            erpx_finance_server::public::finance_setup::lock_finance_setup_sources(connection)
                .await,
        )?;
        if let Some(result) = setup_replay(connection, key, operation, wrapper).await? {
            return Ok(result);
        }
        let input = &request.input;
        let company = &actor.company_id;
        let (record_id, result) = match request.kind {
            AssetPostingSetupKind::Chart => {
                let id = format!("chart-{key}");
                let name = istr(input, "name").ok_or_else(unavailable)?;
                let base = istr(input, "baseCurrency").ok_or_else(unavailable)?;
                let basis = istr(input, "accountingBasis").unwrap_or_else(|| "IFRS".to_owned());
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM finance_charts WHERE company_id=$1 AND name=$2)",
                )
                .bind(company)
                .bind(&name)
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
                if exists {
                    return Err(conflict(
                        "CHART_EXISTS",
                        "A chart with this name already exists in the Company.",
                    ));
                }
                sqlx::query(
                    "INSERT INTO finance_charts(id,company_id,name,base_currency,accounting_basis,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$7)",
                )
                .bind(&id)
                .bind(company)
                .bind(&name)
                .bind(&base)
                .bind(&basis)
                .bind(&actor.user_id)
                .bind(now)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
                let result = json!({
                    "id": id, "name": name, "baseCurrency": base,
                    "accountingBasis": basis, "companyId": company, "version": 1,
                });
                (id, result)
            }
            AssetPostingSetupKind::Account => {
                let id = format!("acct-{key}");
                let chart_id = istr(input, "chart_id")
                    .or_else(|| istr(input, "chartId"))
                    .ok_or_else(unavailable)?;
                let code = istr(input, "code").ok_or_else(unavailable)?;
                let name = istr(input, "name").ok_or_else(unavailable)?;
                let category = istr(input, "category").ok_or_else(unavailable)?;
                let control_kind = istr(input, "control_kind")
                    .or_else(|| istr(input, "controlKind"))
                    .unwrap_or_else(|| "none".to_owned());
                let is_control_input = input
                    .get("isControl")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let base_currency: Option<String> = sqlx::query_scalar(
                    "SELECT base_currency FROM finance_charts WHERE id=$1 AND company_id=$2 FOR SHARE",
                )
                .bind(&chart_id)
                .bind(company)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
                let base_currency = base_currency.ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::NotFound,
                        "CHART_NOT_FOUND",
                        "Ledger not found in this Company.",
                    )
                })?;
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM finance_accounts WHERE chart_id=$1 AND code=$2)",
                )
                .bind(&chart_id)
                .bind(&code)
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
                if exists {
                    return Err(conflict(
                        "ACCOUNT_CODE_EXISTS",
                        "This account code already exists in the chart.",
                    ));
                }
                let currency = istr(input, "currency").unwrap_or_else(|| base_currency.clone());
                let parent_id = istr(input, "parentId").or_else(|| istr(input, "parent_id"));
                let is_control = is_control_input || control_kind != "none";
                sqlx::query(
                    "INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,parent_id,currency,is_control,control_kind,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$11)",
                )
                .bind(&id)
                .bind(&chart_id)
                .bind(company)
                .bind(&code)
                .bind(&name)
                .bind(&category)
                .bind(parent_id.as_deref())
                .bind(&currency)
                .bind(i64::from(is_control))
                .bind(&control_kind)
                .bind(now)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
                let result = json!({
                    "id": id, "chartId": chart_id, "code": code, "name": name,
                    "category": category, "currency": currency, "isControl": is_control,
                    "controlKind": control_kind, "companyId": company, "version": 1,
                });
                (id, result)
            }
            AssetPostingSetupKind::Period => {
                let id = format!("period-{key}");
                let name = istr(input, "name").ok_or_else(unavailable)?;
                let start = istr(input, "startDate")
                    .or_else(|| istr(input, "start_date"))
                    .ok_or_else(unavailable)?;
                let end = istr(input, "endDate")
                    .or_else(|| istr(input, "end_date"))
                    .ok_or_else(unavailable)?;
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM finance_periods WHERE company_id=$1 AND start_date=$2 AND end_date=$3)",
                )
                .bind(company)
                .bind(&start)
                .bind(&end)
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
                if exists {
                    return Err(conflict(
                        "PERIOD_EXISTS",
                        "A period with this date range already exists.",
                    ));
                }
                sqlx::query(
                    "INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES($1,$2,$3,$4,$5,$6)",
                )
                .bind(&id)
                .bind(company)
                .bind(&name)
                .bind(&start)
                .bind(&end)
                .bind(now)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
                let result = json!({
                    "id": id, "name": name, "startDate": start, "endDate": end,
                    "state": "open", "companyId": company, "version": 0,
                });
                (id, result)
            }
            AssetPostingSetupKind::Rate => {
                let currency = istr(input, "currency").ok_or_else(unavailable)?;
                let effective = istr(input, "effectiveDate")
                    .or_else(|| istr(input, "effective_date"))
                    .ok_or_else(unavailable)?;
                let quote = istr(input, "currencyPerUsd")
                    .or_else(|| istr(input, "currency_per_usd"))
                    .ok_or_else(unavailable)?;
                let note = istr(input, "note").unwrap_or_default();
                if !quote.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
                    return Err(BusinessError::invalid(
                        "INVALID_FX_RATE",
                        "The manual rate must be positive.",
                    ));
                }
                let id = format!("fx-{}", uuid::Uuid::new_v4());
                sqlx::query(
                    "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES($1,$2,$3,$4::date,$5::numeric,$6,$7,$8)",
                )
                .bind(&id)
                .bind(company)
                .bind(&currency)
                .bind(&effective)
                .bind(&quote)
                .bind(&actor.user_id)
                .bind(now)
                .bind(&note)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
                let result = json!({
                    "id": id, "currency": currency, "effectiveDate": effective,
                    "currencyPerUsd": quote, "confirmedAt": now,
                });
                (id, result)
            }
        };
        let hash = receipt_hash(key, operation, &record_id, wrapper);
        write_receipt(
            connection,
            Receipt {
                key,
                operation,
                actor,
                hash: &hash,
                record_id: &record_id,
                result: &result,
                now,
            },
        )
        .await?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AssetAuthorizationPort, AssetPermission, Clock, FailureKind, FinancialAssetPorts,
        HoldingId, SETUP_BEGIN, TimestampMillis, decimal2_minor, minor_decimal,
    };
    use erpx_finance_server::public::asset_accounting::{
        AssetAccountingActor, AssetAccountingPorts, PgAssetAccountingPorts,
        PgAssetAccountingPortsOptions,
    };
    use std::sync::Arc;

    struct FixedClock;

    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(1_700_000_000_000)
        }
    }

    fn ports() -> FinancialAssetPorts {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://127.0.0.1:1/erpx_financial_asset_ports_test")
            .expect("lazy pool");
        FinancialAssetPorts::new(HoldingId::new("holding-1").unwrap(), Arc::new(FixedClock), pool)
    }

    fn actor(permissions: &[&str]) -> AssetAccountingActor {
        let mut actor = AssetAccountingActor::new("user-1", "company-1");
        actor.permissions = permissions.iter().map(|value| value.to_string()).collect();
        actor
    }

    #[test]
    fn setup_begin_is_serializable() {
        assert_eq!(SETUP_BEGIN, "BEGIN ISOLATION LEVEL SERIALIZABLE");
    }

    #[test]
    fn decimal2_minor_parses_scale_two_amounts() {
        assert_eq!(decimal2_minor("0.00"), Some(0));
        assert_eq!(decimal2_minor("123.45"), Some(12345));
        assert_eq!(decimal2_minor("-7.5"), Some(-750));
        assert_eq!(decimal2_minor("10"), Some(1000));
        assert_eq!(decimal2_minor("0.001"), None);
        assert_eq!(decimal2_minor("abc"), None);
        assert_eq!(decimal2_minor(""), None);
    }

    #[test]
    fn minor_decimal_formats_scale_two_amounts() {
        assert_eq!(minor_decimal(0), "0.00");
        assert_eq!(minor_decimal(12345), "123.45");
        assert_eq!(minor_decimal(-750), "-7.50");
        assert_eq!(minor_decimal(5), "0.05");
    }

    #[tokio::test]
    async fn empty_user_is_unauthenticated_before_permission_checks() {
        let mut actor = actor(&["finance.read", "finance.write", "finance.approve"]);
        actor.user_id.clear();
        let error = ports().require(&actor, AssetPermission::Write).unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");
    }

    #[tokio::test]
    async fn write_is_denied_without_finance_write() {
        for actor in [
            AssetAccountingActor::new("user-1", "company-1"),
            actor(&["finance.read"]),
            actor(&["finance.approve"]),
        ] {
            let error = ports().require(&actor, AssetPermission::Write).unwrap_err();
            assert_eq!(error.code, "PERMISSION_REQUIRED");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
    }

    #[tokio::test]
    async fn approve_is_denied_without_finance_approve() {
        let error = ports()
            .require(&actor(&["finance.read", "finance.write"]), AssetPermission::Approve)
            .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[tokio::test]
    async fn read_is_denied_without_finance_read() {
        let error = ports()
            .require(&actor(&["finance.write"]), AssetPermission::Read)
            .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
    }

    #[tokio::test]
    async fn matching_permission_allows_read_write_and_approve() {
        let cases = [
            (AssetPermission::Read, "finance.read"),
            (AssetPermission::Write, "finance.write"),
            (AssetPermission::Approve, "finance.approve"),
        ];
        for (permission, granted) in cases {
            let actor = actor(&[granted]);
            assert_eq!(ports().require(&actor, permission).unwrap(), actor, "{granted}");
        }
    }

    #[tokio::test]
    async fn pg_asset_ports_delegate_require_to_financial_asset_ports() {
        let authorization: Arc<dyn AssetAuthorizationPort> = Arc::new(ports());
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://127.0.0.1:1/erpx_financial_asset_ports_test")
            .expect("lazy pool");
        let pg_ports = PgAssetAccountingPorts::new(
            pool,
            PgAssetAccountingPortsOptions {
                authorization: Some(authorization),
                ..Default::default()
            },
        );
        let denied = actor(&["records.read"]);
        let error = AssetAccountingPorts::require(&pg_ports, &denied, AssetPermission::Write)
            .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let allowed = actor(&["finance.write"]);
        assert_eq!(
            AssetAccountingPorts::require(&pg_ports, &allowed, AssetPermission::Write).unwrap(),
            allowed
        );
        let error = AssetAccountingPorts::require(&pg_ports, &allowed, AssetPermission::Approve)
            .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }
}
