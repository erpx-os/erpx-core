//! Records search on the Holding transaction which validated the current Work selection.
use crate::records::{finance_accounting_history, finance_enforcement_mode, package_mode};
use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, lock_commercial_authority_sources,
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    account_work_presentation::{
        lock_account_work_presentation_sources, read_account_work_presentation,
    },
    effective_authority::HoldingWorkSourcePreparation,
    records_principal_search::{active_assignment_on, search_principals_on},
    work_context::HoldingWorkContextInspector,
};
use erpx_records_server::public::{
    manufacturing_record_scope::{
        ManufacturingRecordScopeActor, ManufacturingRecordScopeSurface,
        manufacturing_source_read_scope,
    },
    record_search::{
        OwnerPredicate, PrincipalHit, RecordHit, RecordSearchGuards, RecordSearchRead,
        SearchActor, SearchFuture, SearchQuery, SearchResponse, execute_search,
        read_search_candidates, request_invalid, unavailable, valid_slug,
    },
    record_search_http::RecordSearchBackend,
    talent_record_scope::{
        TalentRecordScopeActor, TalentRecordScopeSurface, talent_source_read_scope,
    },
};
use erpx_platform_runtime_server::public::{
    http_support::HeaderMap,
    postgres::{PgTransactionError, PgWorkFuture},
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, TimestampMillis,
};
use sqlx::PgConnection;
use std::sync::Arc;

#[derive(Clone)]
struct SearchSources;

impl HoldingWorkSourcePreparation for SearchSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async {
            lock_commercial_authority_sources(connection).await?;
            lock_account_work_presentation_sources(connection).await
        })
    }
}

/// Expense fence ports (NV016): settlement locks, queued-authority
/// leases, company purchase read locks past the writer fence
/// (`companyPurchaseReadLocks(...).slice(1)` = advisory + grant rows),
/// and the deferred-effects flush. `expense_from_database` stays the
/// owner default — the search fence never calls it (`require_` only).
struct ExpenseSearchPorts;

impl erpx_people_payroll_server::public::expense_records_search::ExpenseRecordsSearchPorts
    for ExpenseSearchPorts
{
    fn lock_settlement_sources<'a>(
        &'a self,
        connection: &'a mut PgConnection,
    ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { lock_commercial_authority_sources(connection).await })
    }

    fn lock_queued_command_authority<'a>(
        &'a self,
        connection: &'a mut PgConnection,
    ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            erpx_identity_access_server::public::queued_command_lock::lock_queued_command_authority(
                connection,
            )
            .await
        })
    }

    fn lock_company_purchase_reads<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let company = CompanyId::new(company_id).map_err(PgTransactionError::from)?;
            erpx_commercial_server::public::purchase_command_boundary::lock_company_purchase_advisory_sources(
                connection,
                &company,
            )
            .await
        })
    }

    fn flush_deferred_effects<'a>(
        &'a self,
        connection: &'a mut PgConnection,
    ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            erpx_finance_server::public::finance_deferred_effects::flush_finance_deferred_effects(
                connection,
            )
            .await
        })
    }
}

/// Fence callback: computes the expense B22 predicate from the leased
/// unit (owner parts via NV027 renderers; mode from the people gate)
/// and runs the candidates under the precomputed guards. Deviation
/// (NV016 surgical option): finance/learning history predicates are
/// computed before the fence leases inside the same transaction —
/// values are identical absent a concurrent commit mid-statement.
struct ExpenseSearchRun<'a, 'c> {
    guards: &'a RecordSearchGuards<'c>,
    actor: &'a SearchActor,
    query: &'a SearchQuery,
    expense_actor: &'a erpx_people_payroll_server::public::expense_records_search::WorkforceRecordScopeActor,
    unit_key: &'a str,
    company_id: &'a str,
}

impl erpx_people_payroll_server::public::expense_records_search::ExpenseRecordsSearchRun<
    Vec<RecordHit>,
> for ExpenseSearchRun<'_, '_>
{
    fn run_records_search<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        unit: Option<
            &'a erpx_people_payroll_server::public::expense_records_search::ExpenseRecordReadUnit,
        >,
    ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<
        'a,
        Vec<RecordHit>,
        BusinessError,
    > {
        Box::pin(async move {
            use erpx_people_payroll_server::public::expense_records_search as expense;
            let mode = package_mode("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")?;
            let parts = expense::expense_source_scope_parts(self.expense_actor);
            let unit = unit.filter(|unit| unit.matches(self.unit_key, self.company_id));
            let scope = expense::expense_source_read_scope_for_mode(
                mode,
                expense::ExpenseRecordSurface::Records,
                &parts,
                unit,
            );
            let mut predicates = vec![OwnerPredicate {
                sql: scope.where_sql,
                binds: scope.args,
            }];
            predicates.extend(
                self.guards
                    .owner_predicates
                    .iter()
                    .map(|predicate| OwnerPredicate {
                        sql: predicate.sql.clone(),
                        binds: predicate.binds.clone(),
                    }),
            );
            let guards = RecordSearchGuards {
                field_probe: self.guards.field_probe,
                finance_predicate: self.guards.finance_predicate,
                assignment_role: self.guards.assignment_role,
                now_ms: self.guards.now_ms,
                owner_predicates: predicates,
            };
            read_search_candidates(connection, self.actor, self.query, &guards)
                .await
                .map_err(PgTransactionError::from)
        })
    }
}

struct SearchRead<'c> {
    holding: &'c mut PgConnection,
    control: &'c mut PgConnection,
    guards: RecordSearchGuards<'c>,
    expense_bundle: erpx_people_payroll_server::public::expense_records_search::ExpenseRecordSearchActor,
    expense_actor: erpx_people_payroll_server::public::expense_records_search::WorkforceRecordScopeActor,
    expense_now: TimestampMillis,
}

impl RecordSearchRead for SearchRead<'_> {
    fn records<'a>(
        &'a mut self,
        actor: &'a SearchActor,
        query: &'a SearchQuery,
    ) -> SearchFuture<'a, Vec<RecordHit>> {
        Box::pin(async move {
            use erpx_people_payroll_server::public::expense_records_search as expense;
            let SearchRead {
                holding,
                guards,
                expense_bundle,
                expense_actor,
                expense_now,
                ..
            } = self;
            let run = ExpenseSearchRun {
                guards,
                actor,
                query,
                expense_actor,
                unit_key: &expense_bundle.unit_key,
                company_id: &expense_bundle.purchase.company_id,
            };
            expense::with_expense_workspace_record_read(
                holding,
                &ExpenseSearchPorts,
                &run,
                Some(expense_bundle),
                None,
                *expense_now,
            )
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }

    fn principal_hits<'a>(
        &'a mut self,
        needle: &'a str,
        now: i64,
    ) -> SearchFuture<'a, Vec<PrincipalHit>> {
        Box::pin(async move {
            let mut hits = Vec::new();
            for (target_id, label) in search_principals_on(self.control, needle).await? {
                if active_assignment_on(self.holding, &target_id, now).await? {
                    hits.push(PrincipalHit { target_id, label });
                }
            }
            Ok(hits)
        })
    }
}

pub(crate) struct RecordsSearchBackend {
    policy: Arc<AccountPolicy>,
    inspector: HoldingWorkContextInspector,
    clock: Arc<dyn Clock + Send + Sync>,
    field_probe: &'static str,
}

impl RecordsSearchBackend {
    pub(crate) fn new(
        policy: Arc<AccountPolicy>,
        inspector: HoldingWorkContextInspector,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            policy,
            inspector,
            clock,
            field_probe: erpx_field_service_server::public::record_probe::field_record_probe(
                "sourceReadScopeProbe",
            ),
        }
    }
}

fn slug(headers: &HeaderMap, name: &'static str) -> Result<Option<String>, BusinessError> {
    unique_request_header(headers, name)?
        .map(|value| {
            valid_slug(value)
                .then(|| value.to_owned())
                .ok_or_else(request_invalid)
        })
        .transpose()
}

impl RecordSearchBackend for RecordsSearchBackend {
    fn search<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        query: &'a SearchQuery,
    ) -> SearchFuture<'a, SearchResponse> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ));
            }
            let headers = headers.clone();
            let query = query.clone();
            let clock = self.clock.clone();
            let field_probe = self.field_probe;
            self.inspector
                .with_holding_account_and_control(
                    host,
                    inbound.into_proof(),
                    SearchSources,
                    move |connection, control, account| {
                        let headers = headers.clone();
                        let query = query.clone();
                        let clock = clock.clone();
                        Box::pin(async move {
                            let selection = CapturedHoldingMutation::capture(
                                &headers,
                                slug(&headers, "x-erpx-workspace-branch")?,
                                slug(&headers, "x-erpx-workspace-department")?,
                            )
                            .resolve_rendered_read()?;
                            let scope = account.workspace(selection);
                            let search_time = clock.now();
                            let now = search_time.get();
                            let presentation = read_account_work_presentation(
                                connection,
                                &scope,
                                "records/search",
                                true,
                                now,
                            )
                            .await?;
                            let current = &presentation.context;
                            let selected = current.selection();
                            let workspace = selected.workspace();
                            let actor = SearchActor {
                                user_id: current.user_id().as_str().to_owned(),
                                assignment_id: selected.assignment().id.as_str().to_owned(),
                                company_id: workspace.company_id.as_str().to_owned(),
                                branch_id: workspace
                                    .branch_id
                                    .as_ref()
                                    .map(|id| id.as_str().to_owned()),
                                department_id: workspace
                                    .department_id
                                    .as_ref()
                                    .map(|id| id.as_str().to_owned()),
                                modules: current
                                    .modules()
                                    .iter()
                                    .filter(|module| crate::records::known_module(module))
                                    .cloned()
                                    .collect(),
                            };
                            let finance_mode = finance_enforcement_mode()?;
                            let finance_predicate = if actor.modules.iter().any(|module| module == "finance") {
                                let accounting_history = finance_accounting_history(
                                    connection,
                                    &workspace.company_id,
                                    finance_mode,
                                    search_time,
                                )
                                .await?
                                .allowed;
                                erpx_finance_server::public::records_search_policy::records_search_finance_predicate(
                                    finance_mode == PackageEnforcementMode::Enforced,
                                    accounting_history,
                                    std::env::var("NODE_ENV").as_deref() == Ok("production"),
                                )
                            } else {
                                "TRUE".to_owned()
                            };
                            // Enforced Talent/Manufacturing source scopes,
                            // mirroring the retained TS `talentScope` /
                            // `manufacturingScope` splices: disabled and
                            // shadow modes admit TRUE (the retained shadow
                            // purchased-access telemetry reads stay with
                            // the TS caller; admission is unchanged).
                            let mut owner_predicates = Vec::new();
                            if package_mode("ERPX_TALENT_PACKAGE_ENFORCEMENT")?
                                == PackageEnforcementMode::Enforced
                            {
                                let permitted = actor.modules.iter().any(|module| module == "talent")
                                    && current
                                        .permissions()
                                        .iter()
                                        .any(|permission| permission == "records.read")
                                    && current
                                        .permissions()
                                        .iter()
                                        .any(|permission| permission == "records.review");
                                let scope = talent_source_read_scope(
                                    &TalentRecordScopeActor {
                                        company_id: Some(actor.company_id.as_str()),
                                        branch_id: actor.branch_id.as_deref(),
                                        department_id: actor.department_id.as_deref(),
                                        assignment_id: &actor.assignment_id,
                                        user_id: &actor.user_id,
                                        role: &selected.assignment().role,
                                    },
                                    TalentRecordScopeSurface::Records,
                                    permitted,
                                );
                                owner_predicates.push(OwnerPredicate {
                                    sql: scope.where_clause,
                                    binds: scope.args,
                                });
                            }
                            if package_mode("ERPX_MANUFACTURING_PACKAGE_ENFORCEMENT")?
                                == PackageEnforcementMode::Enforced
                            {
                                let modules_json = serde_json::json!(actor.modules).to_string();
                                let scope = manufacturing_source_read_scope(
                                    &ManufacturingRecordScopeActor {
                                        department_id: actor.department_id.as_deref(),
                                        branch_id: actor.branch_id.as_deref(),
                                        assignment_id: &actor.assignment_id,
                                        user_id: &actor.user_id,
                                        role: &selected.assignment().role,
                                        modules_json: &modules_json,
                                    },
                                    ManufacturingRecordScopeSurface::Records,
                                    true,
                                );
                                owner_predicates.push(OwnerPredicate {
                                    sql: scope.where_clause,
                                    binds: scope.args,
                                });
                            }
                            // Enforced followups source scope (B18):
                            // commerce mode only; kind by commerce.read,
                            // seven projection binds (branch x2, dept x2,
                            // assignment, user, role) per TS
                            // followupProjectionScope.
                            if package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?
                                == PackageEnforcementMode::Enforced
                            {
                                let permitted = current
                                    .permissions()
                                    .iter()
                                    .any(|permission| permission == "commerce.read");
                                let kind = if permitted {
                                    erpx_sales_server::public::native_sales_read_sql::RD_FOLLOWUP_SOURCE_SCOPE_RECORDS_READ
                                } else {
                                    erpx_sales_server::public::native_sales_read_sql::RD_FOLLOWUP_SOURCE_SCOPE_RECORDS_DENY
                                };
                                let statement =
                                    erpx_sales_server::public::native_sales_read_sql::read_statement(
                                        kind,
                                    )
                                    .ok_or_else(unavailable)?;
                                owner_predicates.push(OwnerPredicate {
                                    sql: statement.sql.to_owned(),
                                    binds: vec![
                                        actor.branch_id.clone(),
                                        actor.branch_id.clone(),
                                        actor.department_id.clone(),
                                        actor.department_id.clone(),
                                        Some(actor.assignment_id.clone()),
                                        Some(actor.user_id.clone()),
                                        Some(selected.assignment().role.clone()),
                                    ],
                                });
                            }
                            // Enforced quality source scope (B9):
                            // commerce mode only; department-scoped or
                            // non-quality.read actors see NOT(relevant),
                            // others NOT(relevant) OR visible (branch x2,
                            // assignment, user, role binds), per TS
                            // qualitySourceReadScope.
                            if package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?
                                == PackageEnforcementMode::Enforced
                            {
                                let relevant = erpx_quality_server::public::native_quality_read::plan_statement(
                                    erpx_quality_server::public::native_quality_read::RD_RECORD_SOURCE_RELEVANT_RECORDS,
                                )
                                .ok_or_else(unavailable)?;
                                let restricted = actor.department_id.is_some()
                                    || !current
                                        .permissions()
                                        .iter()
                                        .any(|permission| permission == "quality.read");
                                if restricted {
                                    owner_predicates.push(OwnerPredicate {
                                        sql: format!("NOT ({})", relevant.sql),
                                        binds: Vec::new(),
                                    });
                                } else {
                                    let visible = erpx_quality_server::public::native_quality_read::plan_statement(
                                        erpx_quality_server::public::native_quality_read::RD_RECORD_SOURCE_VISIBLE_RECORDS,
                                    )
                                    .ok_or_else(unavailable)?;
                                    owner_predicates.push(OwnerPredicate {
                                        sql: format!("(NOT ({}) OR {})", relevant.sql, visible.sql),
                                        binds: vec![
                                            actor.branch_id.clone(),
                                            actor.branch_id.clone(),
                                            Some(actor.assignment_id.clone()),
                                            Some(actor.user_id.clone()),
                                            Some(selected.assignment().role.clone()),
                                        ],
                                    });
                                }
                            }
                            // Enforced procurement source scope (B6):
                            // commerce mode only; NOT(actual procurement
                            // source) OR rfqVisible OR billVisible, with
                            // per-permission assignment scopes and the
                            // supply.purchasing history purchase, per TS
                            // procurementSourceReadScope.
                            if package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?
                                == PackageEnforcementMode::Enforced
                            {
                                use erpx_procurement_server::public::native_procurement_read as procurement_read;
                                let fragment = |kind: &str| -> Result<String, BusinessError> {
                                    procurement_read::fragment_statement(kind)
                                        .map(|statement| statement.sql.to_owned())
                                        .ok_or_else(unavailable)
                                };
                                let purchase = |alias: &str| -> Result<String, BusinessError> {
                                    let (sql, _) =
                                        erpx_commercial_server::public::owner_read::plan_dynamic(
                                            erpx_commercial_server::public::owner_read::PURCHASE_CAPABILITY_PREDICATE_EVAL,
                                            &[
                                                serde_json::json!(format!("{alias}.company_id")),
                                                serde_json::json!("supply.purchasing"),
                                                serde_json::json!("history"),
                                                serde_json::json!("procurement_source_clock.now_ms"),
                                            ],
                                        )
                                        .ok_or_else(unavailable)?;
                                    Ok(format!("EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE {sql})"))
                                };
                                let assignment = |alias: &str, permission: &str| {
                                    format!("EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id={alias}.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'{permission}')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id={alias}.branch_id OR g.scope_kind='department' AND g.scope_node_id={alias}.department_id))")
                                };
                                let source_scope = |alias: &str,
                                                    permission: &str|
                                 -> Result<(String, Vec<Option<String>>), BusinessError> {
                                    let permitted = current
                                        .permissions()
                                        .iter()
                                        .any(|value| value == permission);
                                    if !permitted {
                                        return Ok(("FALSE".to_owned(), Vec::new()));
                                    }
                                    Ok((
                                        format!(
                                            "{alias}.company_id=? AND (?::text IS NULL OR {alias}.branch_id=?) AND (?::text IS NULL OR {alias}.department_id=?) AND {} AND {}",
                                            assignment(alias, permission),
                                            purchase(alias)?,
                                        ),
                                        vec![
                                            Some(actor.company_id.clone()),
                                            actor.branch_id.clone(),
                                            actor.branch_id.clone(),
                                            actor.department_id.clone(),
                                            actor.department_id.clone(),
                                            Some(actor.assignment_id.clone()),
                                            Some(actor.user_id.clone()),
                                            Some(selected.assignment().role.clone()),
                                        ],
                                    ))
                                };
                                let (rfq_where, rfq_args) =
                                    source_scope("procurement_source", "commerce.read")?;
                                let rfq_visible = format!(
                                    "{}workspace_records.id AND procurement_source.company_id=workspace_records.company_id AND {})",
                                    fragment(procurement_read::FRAG_SOURCE_VISIBLE_RFQ)?,
                                    rfq_where,
                                );
                                let (bill_where, bill_args) =
                                    source_scope("procurement_bill_source", "finance.read")?;
                                let bill_visible = format!(
                                    "{}workspace_records.id AND procurement_bill_source.company_id=workspace_records.company_id AND ({}) AND {})",
                                    fragment(procurement_read::FRAG_SOURCE_VISIBLE_BILL)?,
                                    bill_where,
                                    fragment(
                                        procurement_read::FRAG_SUPPLIER_BILL_OWNER_BILL_SOURCE
                                    )?,
                                );
                                let mut binds = rfq_args;
                                binds.extend(bill_args);
                                owner_predicates.push(OwnerPredicate {
                                    sql: format!(
                                        "(NOT(module_id='procurement' AND (EXISTS{}workspace_records.id) OR EXISTS{}workspace_records.id)) OR {} OR {})",
                                        fragment(procurement_read::FRAG_ACTUAL_SOURCE_RFQ)?,
                                        fragment(procurement_read::FRAG_ACTUAL_SOURCE_BILL)?,
                                        rfq_visible,
                                        bill_visible,
                                    ),
                                    binds,
                                });
                            }
                            // Enforced assets source scope (B11): assets
                            // mode only; NOT(actual asset/maintenance
                            // sources) OR per-kind visible, with denied
                            // kinds for actors without records.read or the
                            // kind module, per TS assetSourceReadScope.
                            if package_mode("ERPX_ASSETS_PACKAGE_ENFORCEMENT")?
                                == PackageEnforcementMode::Enforced
                            {
                                use erpx_assets_server::public::native_read as assets_read;
                                let has_records_read = current
                                    .permissions()
                                    .iter()
                                    .any(|permission| permission == "records.read");
                                let bind_value = |field: assets_read::BindField| {
                                    match field {
                                        assets_read::BindField::CompanyId => {
                                            Ok(Some(actor.company_id.clone()))
                                        }
                                        assets_read::BindField::BranchId => {
                                            Ok(actor.branch_id.clone())
                                        }
                                        assets_read::BindField::DepartmentId => {
                                            Ok(actor.department_id.clone())
                                        }
                                        assets_read::BindField::AssignmentId => {
                                            Ok(Some(actor.assignment_id.clone()))
                                        }
                                        assets_read::BindField::UserId => {
                                            Ok(Some(actor.user_id.clone()))
                                        }
                                        assets_read::BindField::Role => {
                                            Ok(Some(selected.assignment().role.clone()))
                                        }
                                        _ => Err(unavailable()),
                                    }
                                };
                                let planned = |kind: &str,
                                               with_binds: bool|
                                 -> Result<(String, Vec<Option<String>>), BusinessError> {
                                    let plan = assets_read::plan(kind).ok_or_else(unavailable)?;
                                    let binds = if with_binds {
                                        plan.binds
                                            .iter()
                                            .map(|field| bind_value(*field))
                                            .collect::<Result<Vec<_>, _>>()?
                                    } else {
                                        Vec::new()
                                    };
                                    Ok((plan.sql.to_owned(), binds))
                                };
                                let sources = [
                                    (
                                        assets_read::PD_VISIBLE_RECORDS_ASSET,
                                        assets_read::PD_DENIED_RECORDS_ASSET,
                                        assets_read::PD_ACTUAL_ASSET,
                                        "assets",
                                    ),
                                    (
                                        assets_read::PD_VISIBLE_RECORDS_MAINTENANCE_WORK,
                                        assets_read::PD_DENIED_RECORDS_MAINTENANCE_WORK,
                                        assets_read::PD_ACTUAL_MAINTENANCE_WORK,
                                        "maintenance",
                                    ),
                                    (
                                        assets_read::PD_VISIBLE_RECORDS_MAINTENANCE_PLAN,
                                        assets_read::PD_DENIED_RECORDS_MAINTENANCE_PLAN,
                                        assets_read::PD_ACTUAL_MAINTENANCE_PLAN,
                                        "maintenance",
                                    ),
                                ];
                                let mut actuals = Vec::new();
                                let mut visibles = Vec::new();
                                let mut binds = Vec::new();
                                for (visible_kind, denied_kind, actual_kind, module) in sources {
                                    let denied = !has_records_read
                                        || !actor.modules.iter().any(|value| value == module);
                                    let (sql, args) = planned(
                                        if denied { denied_kind } else { visible_kind },
                                        !denied,
                                    )?;
                                    visibles.push(sql);
                                    binds.extend(args);
                                    actuals.push(planned(actual_kind, false)?.0);
                                }
                                owner_predicates.push(OwnerPredicate {
                                    sql: format!(
                                        "(NOT((module_id='assets' AND {}) OR (module_id='maintenance' AND {}) OR (module_id='maintenance' AND {})) OR {} OR {} OR {})",
                                        actuals[0], actuals[1], actuals[2], visibles[0],
                                        visibles[1], visibles[2],
                                    ),
                                    binds,
                                });
                            }
                            // Enforced projects source scope (B8): projects
                            // mode only; NOT(native project source) OR
                            // visible (kind by records.read x finance.read,
                            // user/assignment/role/branch/dept binds), plus
                            // the projects.wbs history generic gate, per TS
                            // projectSourceReadScope (records surface).
                            if package_mode("ERPX_PROJECTS_PACKAGE_ENFORCEMENT")?
                                == PackageEnforcementMode::Enforced
                            {
                                use erpx_operations_server::public::native_operations_read as operations_read;
                                let records_perm = current
                                    .permissions()
                                    .iter()
                                    .any(|permission| permission == "records.read");
                                let finance_perm = current
                                    .permissions()
                                    .iter()
                                    .any(|permission| permission == "finance.read");
                                let kind = match (records_perm, finance_perm) {
                                    (true, true) => operations_read::RD_PROJECT_VISIBLE_SOURCE_RECORDS_RECORDS_FINANCE,
                                    (true, false) => operations_read::RD_PROJECT_VISIBLE_SOURCE_RECORDS_RECORDS,
                                    (false, true) => operations_read::RD_PROJECT_VISIBLE_SOURCE_RECORDS_FINANCE,
                                    (false, false) => operations_read::RD_PROJECT_VISIBLE_SOURCE_RECORDS_NONE,
                                };
                                let visible = operations_read::read_statement(kind)
                                    .ok_or_else(unavailable)?;
                                let wbs_history = crate::records::capability_history(
                                    connection,
                                    &workspace.company_id,
                                    "projects.wbs",
                                    PackageEnforcementMode::Enforced,
                                    search_time,
                                )
                                .await
                                .map_err(|_| unavailable())?
                                .allowed;
                                owner_predicates.push(OwnerPredicate {
                                    sql: format!(
                                        "(NOT (EXISTS(SELECT 1 FROM ({}) project_source_identity WHERE project_source_identity.id=workspace_records.id)) OR {}) AND (module_id<>'projects' OR {})",
                                        erpx_projects_server::public::evaluation_read_sources::native_sources(),
                                        visible.sql,
                                        if wbs_history { "TRUE" } else { "FALSE" },
                                    ),
                                    binds: vec![
                                        Some(actor.user_id.clone()),
                                        Some(actor.assignment_id.clone()),
                                        Some(selected.assignment().role.clone()),
                                        actor.branch_id.clone(),
                                        actor.department_id.clone(),
                                    ],
                                });
                            }
                            // Enforced legal source scope (B15): legal
                            // mode only; NOT(actual legal source) OR the
                            // owner visibility scope, per TS
                            // legalSourceReadScope (records surface).
                            if package_mode("ERPX_LEGAL_PACKAGE_ENFORCEMENT")?
                                == PackageEnforcementMode::Enforced
                            {
                                let scheduled =
                                    erpx_pms_server::public::feature_availability::scheduled_feature_predicate(
                                        "legal_native.company_id",
                                        "legal",
                                    );
                                let (sql, binds) =
                                    erpx_legal_server::public::legal_source_read_scope::legal_source_read_scope(
                                        &erpx_legal_server::public::legal_source_read_scope::LegalSourceReadActor {
                                            company_id: actor.company_id.clone(),
                                            branch_id: actor.branch_id.clone(),
                                            department_id: actor.department_id.clone(),
                                            assignment_id: actor.assignment_id.clone(),
                                            user_id: actor.user_id.clone(),
                                            role: selected.assignment().role.clone(),
                                            permissions: current.permissions().to_vec(),
                                            modules: actor.modules.clone(),
                                        },
                                        &scheduled,
                                    )?;
                                owner_predicates.push(OwnerPredicate { sql, binds });
                            }
                            // Enforced marketing source scope (B17):
                            // commerce mode only; NOT(actual marketing
                            // source) OR the purchase scope (branch/dept,
                            // records.read+module gate, sales.marketing
                            // history, record-scope authority, module
                            // member), per TS marketingSourceReadScope.
                            if package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?
                                == PackageEnforcementMode::Enforced
                            {
                                let (sql, binds) =
                                    erpx_marketing_server::public::record_purchases::marketing_source_read_scope(
                                        &erpx_marketing_server::public::record_purchases::SourceReadActor {
                                            company_id: actor.company_id.as_str(),
                                            branch_id: actor.branch_id.as_deref(),
                                            department_id: actor.department_id.as_deref(),
                                            assignment_id: actor.assignment_id.as_str(),
                                            user_id: actor.user_id.as_str(),
                                            role: selected.assignment().role.as_str(),
                                            permissions: current.permissions().to_vec(),
                                            modules: actor.modules.clone(),
                                        },
                                    );
                                owner_predicates.push(OwnerPredicate { sql, binds });
                            }
                            // Enforced payroll source scope (B3): people
                            // mode only; NOT(actual payroll source) OR the
                            // per-kind visible union with people.payroll
                            // history, per TS payrollSourceReadScopeBase.
                            // The TS expense sub-frag (B22) is AND-ed
                            // first by the fence callback (NV016/NV027).
                            if package_mode("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")?
                                == PackageEnforcementMode::Enforced
                            {
                                let (sql, binds) =
                                    erpx_people_payroll_server::public::payroll_record_scope::payroll_source_read_scope_base_records(
                                        &erpx_people_payroll_server::public::payroll_record_scope::PayrollRecordScopeActor {
                                            company_id: actor.company_id.clone(),
                                            branch_id: actor.branch_id.clone(),
                                            department_id: actor.department_id.clone(),
                                            assignment_id: actor.assignment_id.clone(),
                                            user_id: actor.user_id.clone(),
                                            role: selected.assignment().role.clone(),
                                            permissions: current.permissions().to_vec(),
                                        },
                                    );
                                owner_predicates.push(OwnerPredicate { sql, binds });
                            }
                            // Enforced learning source scope (B10): people
                            // mode only; actual-source NOT OR visible with
                            // per-capability history bools read on this
                            // connection, plus the learn.assignments
                            // generic gate, per TS learningSourceReadScope.
                            if package_mode("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")?
                                == PackageEnforcementMode::Enforced
                            {
                                let history_courses = crate::records::capability_history(
                                    connection,
                                    &workspace.company_id,
                                    "learn.courses",
                                    PackageEnforcementMode::Enforced,
                                    search_time,
                                )
                                .await
                                .map_err(|_| unavailable())?
                                .allowed;
                                let history_assignments = crate::records::capability_history(
                                    connection,
                                    &workspace.company_id,
                                    "learn.assignments",
                                    PackageEnforcementMode::Enforced,
                                    search_time,
                                )
                                .await
                                .map_err(|_| unavailable())?
                                .allowed;
                                let history_results = crate::records::capability_history(
                                    connection,
                                    &workspace.company_id,
                                    "learn.results",
                                    PackageEnforcementMode::Enforced,
                                    search_time,
                                )
                                .await
                                .map_err(|_| unavailable())?
                                .allowed;
                                let history_certificates = crate::records::capability_history(
                                    connection,
                                    &workspace.company_id,
                                    "learn.certificates",
                                    PackageEnforcementMode::Enforced,
                                    search_time,
                                )
                                .await
                                .map_err(|_| unavailable())?
                                .allowed;
                                let (sql, binds) =
                                    erpx_learning_server::public::record_scope::learning_source_read_scope(
                                        &erpx_learning_server::public::record_scope::LearningRecordScopeActor {
                                            company_id: actor.company_id.clone(),
                                            branch_id: actor.branch_id.clone(),
                                            department_id: actor.department_id.clone(),
                                            assignment_id: actor.assignment_id.clone(),
                                            user_id: actor.user_id.clone(),
                                            role: selected.assignment().role.clone(),
                                            permissions: current.permissions().to_vec(),
                                            modules: actor.modules.clone(),
                                            history_courses,
                                            history_assignments,
                                            history_results,
                                            history_certificates,
                                            scheduled: erpx_pms_server::public::feature_availability::scheduled_feature_predicate(
                                                "learning_source.company_id",
                                                "learning",
                                            ),
                                        },
                                    );
                                owner_predicates.push(OwnerPredicate { sql, binds });
                            }
                            // Enforced count source scope (B5): commerce
                            // mode only; NOT(relevant inventory count) OR
                            // the authority/purchase visible scope, per TS
                            // countSourceReadScope (records surface).
                            if package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?
                                == PackageEnforcementMode::Enforced
                            {
                                let (sql, binds) =
                                    erpx_inventory_server::public::count_record_purchase::count_source_read_scope_records_enforced(
                                        &erpx_inventory_server::public::count_record_purchase::CountRecordActor {
                                            company_id: actor.company_id.clone(),
                                            branch_id: actor.branch_id.clone(),
                                            department_id: actor.department_id.clone(),
                                            assignment_id: actor.assignment_id.clone(),
                                            user_id: actor.user_id.clone(),
                                            role: selected.assignment().role.clone(),
                                            permissions: current.permissions().to_vec(),
                                        },
                                    );
                                owner_predicates.push(OwnerPredicate { sql, binds });
                            }
                            // Enforced CRM source scope (B16): commerce
                            // mode only; NOT(actual CRM source) OR visible
                            // (commerce.read + sales.crm history + scoped
                            // branch/dept or created_by/scoped-lead +
                            // assignment + guest-link clause), per TS
                            // crmSourceReadScope (records surface).
                            if package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?
                                == PackageEnforcementMode::Enforced
                            {
                                let (sql, binds) =
                                    erpx_crm_server::public::record_source_scope::crm_records_source_scope(
                                        &erpx_crm_server::public::record_source_scope::CrmRecordSourceActor {
                                            company_id: actor.company_id.clone(),
                                            branch_id: actor.branch_id.clone(),
                                            department_id: actor.department_id.clone(),
                                            assignment_id: actor.assignment_id.clone(),
                                            user_id: actor.user_id.clone(),
                                            role: selected.assignment().role.clone(),
                                            permissions: current.permissions().to_vec(),
                                            modules: actor.modules.clone(),
                                        },
                                    );
                                owner_predicates.push(OwnerPredicate { sql, binds });
                            }
                            // Enforced commerce source scope (B2):
                            // commerce mode only; NOT(sales/procurement
                            // order) OR the kind-purchase visible scope,
                            // NOT(relevant) alone without commerce.read,
                            // per TS commerceSourceReadScope (records).
                            if package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?
                                == PackageEnforcementMode::Enforced
                            {
                                let (sql, binds) =
                                    erpx_commerce_server::public::record_purchases::commerce_records_source_scope(
                                        &erpx_commerce_server::public::record_purchases::CommerceRecordsSourceActor {
                                            company_id: actor.company_id.clone(),
                                            branch_id: actor.branch_id.clone(),
                                            department_id: actor.department_id.clone(),
                                            assignment_id: actor.assignment_id.clone(),
                                            user_id: actor.user_id.clone(),
                                            role: selected.assignment().role.clone(),
                                            permissions: current.permissions().to_vec(),
                                        },
                                    );
                                owner_predicates.push(OwnerPredicate { sql, binds });
                            }
                            // Enforced transfer + landed-cost source
                            // scopes (B7/B12): commerce mode only; each
                            // NOT(relevant) OR visible (assignment +
                            // history purchases), per TS
                            // transfer/landed-cost record purchases.
                            if package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?
                                == PackageEnforcementMode::Enforced
                            {
                                let (sql, binds) =
                                    erpx_inventory_server::public::transfer_record_purchase::transfer_source_read_scope_records_enforced(
                                        &erpx_inventory_server::public::transfer_record_purchase::TransferRecordActor {
                                            company_id: actor.company_id.clone(),
                                            branch_id: actor.branch_id.clone(),
                                            department_id: actor.department_id.clone(),
                                            assignment_id: actor.assignment_id.clone(),
                                            user_id: actor.user_id.clone(),
                                            role: selected.assignment().role.clone(),
                                            permissions: current.permissions().to_vec(),
                                        },
                                    );
                                owner_predicates.push(OwnerPredicate { sql, binds });
                                let (sql, binds) =
                                    erpx_inventory_server::public::landed_cost_record_purchase::landed_cost_source_read_scope_records_enforced(
                                        &erpx_inventory_server::public::landed_cost_record_purchase::LandedCostRecordActor {
                                            company_id: actor.company_id.clone(),
                                            branch_id: actor.branch_id.clone(),
                                            department_id: actor.department_id.clone(),
                                            assignment_id: actor.assignment_id.clone(),
                                            user_id: actor.user_id.clone(),
                                            role: selected.assignment().role.clone(),
                                            permissions: current.permissions().to_vec(),
                                        },
                                    );
                                owner_predicates.push(OwnerPredicate { sql, binds });
                            }
                            // Enforced people + workforce source scopes
                            // (B4/B19): people mode only; NOT(actual
                            // people_payroll source) OR per-kind visible
                            // unions with directory/lifecycle/workforce
                            // history, per TS record purchases. Workforce
                            // binds the no-authority current-assignment
                            // shape: the search presentation carries no
                            // session authority revision (NV016 risk 1).
                            if package_mode("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")?
                                == PackageEnforcementMode::Enforced
                            {
                                let (sql, binds) =
                                    erpx_people_payroll_server::public::people_record_scope::people_source_read_scope_records(
                                        &erpx_people_payroll_server::public::people_record_scope::PeopleRecordScopeActor {
                                            company_id: actor.company_id.clone(),
                                            branch_id: actor.branch_id.clone(),
                                            department_id: actor.department_id.clone(),
                                            assignment_id: actor.assignment_id.clone(),
                                            user_id: actor.user_id.clone(),
                                            role: selected.assignment().role.clone(),
                                            permissions: current.permissions().to_vec(),
                                        },
                                    );
                                owner_predicates.push(OwnerPredicate { sql, binds });
                                let iam = &presentation.iam;
                                let (sql, binds) =
                                    erpx_people_payroll_server::public::workforce_record_scope::workforce_source_read_scope_records(
                                        &erpx_people_payroll_server::public::workforce_record_scope::WorkforceRecordScopeActor {
                                            company_id: actor.company_id.clone(),
                                            branch_id: actor.branch_id.clone(),
                                            department_id: actor.department_id.clone(),
                                            assignment_id: actor.assignment_id.clone(),
                                            user_id: actor.user_id.clone(),
                                            role: selected.assignment().role.clone(),
                                            permissions: current.permissions().to_vec(),
                                            authority: None,
                                            queued_assignment_version: None,
                                            role_revision: Some(iam.role_revision),
                                            identity_version: Some(iam.identity_version),
                                            emergency_until: iam.emergency_until,
                                            hr_appointment_version: iam.hr_appointment_version,
                                        },
                                    );
                                owner_predicates.push(OwnerPredicate { sql, binds });
                            }
                            // Enforced benefits source scope (B20):
                            // people mode only; owner-planned fragment by
                            // perm/rev/current-shape with the scheduled
                            // splice, per TS benefitSourceReadScope.
                            // Binds the no-authority current shape (search
                            // presentation has no session authority).
                            if package_mode("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")?
                                == PackageEnforcementMode::Enforced
                            {
                                let iam = &presentation.iam;
                                let scheduled =
                                    erpx_pms_server::public::feature_availability::scheduled_feature_predicate(
                                        "benefit_source.company_id",
                                        "benefits",
                                    );
                                let (sql, binds) =
                                    erpx_benefits_server::public::benefit_source_read_scope::benefit_source_read_scope_records(
                                        &erpx_benefits_server::public::benefit_source_read_scope::BenefitSourceReadScopeActor {
                                            company_id: actor.company_id.clone(),
                                            branch_id: actor.branch_id.clone(),
                                            department_id: actor.department_id.clone(),
                                            assignment_id: actor.assignment_id.clone(),
                                            user_id: actor.user_id.clone(),
                                            role: selected.assignment().role.clone(),
                                            permissions: current.permissions().to_vec(),
                                            modules: actor.modules.clone(),
                                            authority: None,
                                            queued_assignment_version: None,
                                            role_revision: Some(iam.role_revision),
                                            identity_version: Some(iam.identity_version),
                                            emergency_until: iam.emergency_until,
                                            hr_appointment_version: iam.hr_appointment_version,
                                        },
                                        &scheduled,
                                    )?;
                                owner_predicates.push(OwnerPredicate { sql, binds });
                            }
                            // Expense fence bundle (B22, NV016): purchase
                            // actor without authority context (search
                            // presentation carries none), workforce actor
                            // per expenses_r3 precedent, hashed unit key.
                            let expense_bundle = {
                                use erpx_people_payroll_server::public::expense_records_search as expense;
                                use erpx_people_payroll_server::public::workforce::WorkforceCommandActor;
                                let assignment = selected.assignment();
                                let iam = &presentation.iam;
                                let unit_key = {
                                    use sha2::Digest as _;
                                    let canonical = serde_json::json!({
                                        "assignmentId": assignment.id.as_str(),
                                        "assignmentVersion": assignment.version,
                                        "branchId": actor.branch_id.as_deref(),
                                        "companyId": actor.company_id.as_str(),
                                        "departmentId": actor.department_id.as_deref(),
                                        "holdingId": current.holding_id().as_str(),
                                        "revision": selected.revision(),
                                        "roleRevision": iam.role_revision,
                                        "userId": actor.user_id.as_str(),
                                    })
                                    .to_string();
                                    hex::encode(sha2::Sha256::digest(canonical.as_bytes()))
                                };
                                expense::ExpenseRecordSearchActor {
                                    purchase: erpx_people_payroll_server::public::expense_route::ExpensePurchaseAuthorityActor {
                                        user_id: actor.user_id.clone(),
                                        assignment_id: actor.assignment_id.clone(),
                                        role: assignment.role.clone(),
                                        company_id: actor.company_id.clone(),
                                        branch_id: actor.branch_id.clone(),
                                        department_id: actor.department_id.clone(),
                                        has_authority_context: false,
                                        session_id: None,
                                        authority_revision: None,
                                        assignment_version: Some(assignment.version),
                                        role_revision: Some(iam.role_revision),
                                        identity_version: Some(iam.identity_version),
                                        emergency_until: iam.emergency_until,
                                    },
                                    workforce: WorkforceCommandActor {
                                        user_id: actor.user_id.clone(),
                                        holding_id: current.holding_id().clone(),
                                        company_id: workspace.company_id.clone(),
                                        branch_id: workspace.branch_id.clone(),
                                        department_id: workspace.department_id.clone(),
                                        assignment_id: actor.assignment_id.clone(),
                                        role: assignment.role.clone(),
                                        permissions: iam.permissions.clone(),
                                        work_context: unit_key.clone(),
                                        expires_at: current.expires_at(),
                                        beta: presentation.beta,
                                    },
                                    unit_key,
                                }
                            };
                            let expense_actor = {
                                let iam = &presentation.iam;
                                erpx_people_payroll_server::public::expense_records_search::WorkforceRecordScopeActor {
                                    company_id: actor.company_id.clone(),
                                    branch_id: actor.branch_id.clone(),
                                    department_id: actor.department_id.clone(),
                                    assignment_id: actor.assignment_id.clone(),
                                    user_id: actor.user_id.clone(),
                                    role: selected.assignment().role.clone(),
                                    permissions: iam.permissions.clone(),
                                    authority: None,
                                    queued_assignment_version: None,
                                    role_revision: Some(iam.role_revision),
                                    identity_version: Some(iam.identity_version),
                                    emergency_until: iam.emergency_until,
                                    hr_appointment_version: iam.hr_appointment_version,
                                }
                            };
                            let mut read = SearchRead {
                                holding: connection,
                                control,
                                guards: RecordSearchGuards {
                                    field_probe,
                                    finance_predicate: &finance_predicate,
                                    assignment_role: &selected.assignment().role,
                                    now_ms: now,
                                    owner_predicates,
                                },
                                expense_bundle,
                                expense_actor,
                                expense_now: search_time,
                            };
                            let result = execute_search(&mut read, &actor, &query, now).await?;
                            if clock.now().get() >= current.expires_at() {
                                return Err(BusinessError::new(
                                    FailureKind::Conflict,
                                    "WORK_CONTEXT_CHANGED",
                                    "Your work role changed. Reload and try again.",
                                )
                                .into());
                            }
                            scope.require_current(connection, clock.now().get()).await?;
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => unavailable(),
                })
        })
    }
}
