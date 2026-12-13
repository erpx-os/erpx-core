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
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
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

struct SearchRead<'c> {
    holding: &'c mut PgConnection,
    control: &'c mut PgConnection,
    guards: RecordSearchGuards<'c>,
}

impl RecordSearchRead for SearchRead<'_> {
    fn records<'a>(
        &'a mut self,
        actor: &'a SearchActor,
        query: &'a SearchQuery,
    ) -> SearchFuture<'a, Vec<RecordHit>> {
        Box::pin(read_search_candidates(
            self.holding,
            actor,
            query,
            &self.guards,
        ))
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
