//! POS startup session port: adapts PDA inbound account requests +
//! Holding work authorization to the owner startup session port.

use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{HoldingWorkAuthorizer, WorkAuthorizationRequest},
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_finance_server::public::stock_master_money::{
    prepare_stock_master_product_money, read_stock_master_product_money,
};
use erpx_pos_server::public::startup_commands_http::{
    StartupProductMoneyEvidence, StartupProductMoneyPort,
};
use erpx_pos_server::public::startup_http::{
    StartupPortFuture, StartupSessionPort, StartupSessionRequest,
};
use sqlx::PgConnection;
use erpx_pos_server::public::startup_workspace::StartupWorkspaceActor;
use std::sync::Arc;

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_STARTUP_UNAVAILABLE",
        "The native POS startup service is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub struct StartupSessionAdapter {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn crate::http_scope::BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding: HoldingId,
    company: CompanyId,
}

impl StartupSessionAdapter {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn crate::http_scope::BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        company: CompanyId,
    ) -> Self {
        Self { policy, scopes, authorizer, holding, company }
    }
}

impl StartupSessionPort for StartupSessionAdapter {
    fn actor<'a>(
        &'a self,
        request: StartupSessionRequest<'a>,
    ) -> StartupPortFuture<'a, StartupWorkspaceActor> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)
                .map_err(|e| e)?; // LEAD-CHECK error spontaneity (BusinessError)
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = HoldingWorkspaceRequest {
                company_id: self.company.clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            };
            let holding = self.holding.clone();
            let company = self.company.clone();
            self.authorizer
                .execute(
                    request.host,
                    inbound.into_proof(),
                    selection,
                    WorkAuthorizationRequest {
                        permission: "pos.read".into(),
                        module: Some("pos".into()),
                        destination: "pos".into(),
                        api: true,
                    },
                    move |_connection, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        Box::pin(async move {
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        if current.holding_id() != &holding
                            || workspace.company_id != company
                        {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "POS_STARTUP_SCOPE_MISMATCH",
                                "The authorized Company does not match this POS startup target.",
                            )
                            .into());
                        }
                        let iam = current.command_iam_metadata();
                        Ok(StartupWorkspaceActor {
                            company_id: workspace.company_id.as_str().to_owned(),
                            branch_id: workspace.branch_id.as_ref().map(|v| v.as_str().to_owned()),
                            department_id: workspace.department_id.as_ref().map(|v| v.as_str().to_owned()),
                            user_id: current.user_id().as_str().to_owned(),
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            authority: Some(serde_json::json!({
                                "sessionId": current.session_id().as_str(),
                                "revision": selected.revision(),
                                "assignmentVersion": assignment.version,
                            })),
                            iam: Some(serde_json::json!({
                                "personUserIds": iam.person_user_ids.iter().map(|u| u.as_str()).collect::<Vec<_>>(),
                                "emergencyUntil": iam.emergency_until,
                                "roleRevision": iam.role_revision,
                                "identityVersion": iam.identity_version,
                                "permissions": iam.permissions,
                                "hrAppointmentVersion": iam.hr_appointment_version,
                                "grantablePermissions": iam.grantable_permissions,
                                "principalId": iam.principal_id,
                                "personId": iam.person_id.as_ref().map(|v| v.as_str()),
                                "freshUntil": iam.fresh_until,
                            })),
                            permissions: iam.permissions.clone(),
                        })
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}

struct CapturedClock(i64);

impl Clock for CapturedClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(self.0)
    }
}

fn product_money_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "POS_STARTUP_SOURCE_CHANGED",
        "The original POS mapping, master or price source changed before completion.",
    )
}

fn product_money_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_STARTUP_UNAVAILABLE",
        "The native POS startup service is unavailable.",
    )
}

fn product_money_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => {
            if error.code == "SERVICE_INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED" {
                product_money_changed()
            } else {
                error
            }
        }
        PgTransactionError::Persistence(_) => product_money_unavailable(),
    }
}

/// Composition binding of the Finance stock-master product-money
/// producer for the POS startup `products` action. One stateless
/// instance per PDA target is enough (`Arc::new(...)` at the push).
pub struct FinanceProductMoneyAdapter;

impl StartupProductMoneyPort for FinanceProductMoneyAdapter {
    fn snapshot<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company: &'a str,
        product_id: &'a str,
        currency: &'a str,
        amount_minor: i64,
        captured_at_ms: i64,
    ) -> StartupPortFuture<'a, StartupProductMoneyEvidence> {
        Box::pin(async move {
            let company = CompanyId::new(company).map_err(|_| product_money_unavailable())?;
            // TS order inside saveMaster: quote (snapshotMoney plan)
            // is computed before the product insert; the snapshot
            // statement executes at commit. The POS port calls this
            // after its product INSERT + readback match, still on
            // the same unit: `master_write_leases` holds
            // company_fx_rates/company_currency_scales SHARE and
            // money_transaction_snapshots SRE, so no quote fact can
            // drift between the two points, and `persist` re-runs
            // `require_before` (unit, quote, snapshot-absent).
            // LEAD-CHECK: if strict TS statement order is required,
            // split prepare/persist behind the port instead (the
            // producer exposes both stages); observable behaviour
            // on one serializable unit is identical either way.
            let prepared = prepare_stock_master_product_money(
                c,
                &company,
                product_id,
                currency,
                amount_minor,
                &CapturedClock(captured_at_ms),
            )
            .await
            .map_err(product_money_business)?;
            // Retained has no evidence accessor at HEAD; capture
            // from Prepared before persist consumes it.
            let evidence = prepared.evidence().clone();
            prepared.persist(c).await.map_err(product_money_business)?;
            Ok(StartupProductMoneyEvidence {
                transaction_date: evidence.transaction_date,
                currency: evidence.currency,
                currency_scale: evidence.currency_scale,
                amount_units: evidence.amount_units,
                usd_units: evidence.usd_units,
                fx_rate_id: evidence.fx_rate_id,
                used_latest_fallback: evidence.used_latest_fallback,
            })
        })
    }

    fn require_current<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company: &'a str,
        product_id: &'a str,
        evidence: &'a StartupProductMoneyEvidence,
    ) -> StartupPortFuture<'a, ()> {
        Box::pin(async move {
            let company = CompanyId::new(company).map_err(|_| product_money_unavailable())?;
            // TS `posStartupProductMoneyMatches(rows, companyId, id,
            // createdMoney)`: exactly one native-quote row
            // (`commerce_product_revision` / `{id}:1` / `unit_price`,
            // all carried/original provenance fields null), company
            // match, and every planned field equal; `captured_at`
            // need only be a safe integer.
            let current = read_stock_master_product_money(c, &company, product_id)
                .await
                .map_err(product_money_business)?;
            let Some(image) = current.evidence() else {
                return Err(product_money_changed());
            };
            let rows: Vec<serde_json::Value> =
                serde_json::from_str(image).map_err(|_| product_money_changed())?;
            let [row] = rows.as_slice() else {
                return Err(product_money_changed());
            };
            let text = |field: &str| row.get(field).and_then(serde_json::Value::as_str);
            let native_quote = [
                "original_source_type",
                "original_source_id",
                "original_amount_kind",
                "carried_source_type",
                "carried_source_id",
                "carried_amount_kind",
                "carried_allocation_offset_units",
            ]
            .iter()
            .all(|field| row.get(field).is_some_and(serde_json::Value::is_null));
            let captured_safe = row
                .get("captured_at")
                .and_then(serde_json::Value::as_i64)
                .is_some_and(|at| (-9_007_199_254_740_991..=9_007_199_254_740_991).contains(&at));
            // LEAD-CHECK: `replay_image` (finance) emits full-row
            // jsonb; numeric columns may surface as JSON numbers.
            // `amount_units`/`usd_units`/`currency_scale` compares
            // below accept number-or-string via `text_or_number`.
            let num_text = |field: &str| -> Option<String> {
                match row.get(field) {
                    Some(serde_json::Value::String(s)) => Some(s.clone()),
                    Some(serde_json::Value::Number(n)) => Some(n.to_string()),
                    _ => None,
                }
            };
            if !native_quote
                || !captured_safe
                || text("company_id") != Some(company.as_str())
                || text("source_type") != Some("commerce_product_revision")
                || text("source_id") != Some(&format!("{product_id}:1"))
                || text("amount_kind") != Some("unit_price")
                || text("transaction_date") != Some(evidence.transaction_date.as_str())
                || text("currency") != Some(evidence.currency.as_str())
                || num_text("currency_scale") != Some(evidence.currency_scale.to_string())
                || num_text("amount_units") != Some(evidence.amount_units.clone())
                || num_text("usd_units") != Some(evidence.usd_units.clone())
                || row.get("fx_rate_id").and_then(serde_json::Value::as_str)
                    != evidence.fx_rate_id.as_deref()
                || row
                    .get("used_latest_fallback")
                    .and_then(serde_json::Value::as_bool)
                    != Some(evidence.used_latest_fallback)
            {
                return Err(product_money_changed());
            }
            Ok(())
        })
    }
}
