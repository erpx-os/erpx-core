//! Composition `SocialHandoverFactsSource` for the collaboration
//! handover view (`GET /feed/handovers`, public `GET /handover`).
//!
//! Landing (lead applies, draft only in this lane):
//! - save as `platform/composition/src/collaboration_handover_facts.rs`
//! - add `#[cfg(feature = "existing-business")] pub mod collaboration_handover_facts;`
//!   beside `pub mod collaboration;` in `platform/composition/src/lib.rs`
//! - wrap the PDA social backend with `SocialHandoverBackend::new`
//!   (paste block in this lane's `REPORT.md`)
//!
//! Signed methods (`snapshot`, `pms_source_version`) resolve the
//! gateway proof and workspace selection from `headers` through the
//! holding authorizer, mirroring `SocialBackend::context` plus
//! `NativeWorkSnapshotService`; the header actor ids are cross-checked
//! against the sealed context, never trusted as authority. The pool
//! methods (`planned_task_ids`, `staff_people`, `pms_recipients`)
//! carry no proof in the trait, so they read on pooled Holding
//! connections exactly as the retained TS ports did
//! (`readDailyPlan`, `staffPeople(companyId)`,
//! `pmsSourceRecipients(actor)`).

use crate::business_http::BusinessScopeSlugs;
use erpx_collaboration_server::public::social_http::{
    HandoverActor, HandoverFactsFuture, HandoverPerson, HandoverSnapshotItem, HandoverStaffPerson,
    SocialHandoverFactsSource,
};
use erpx_commercial_server::public::capability_decision::{
    PgCapabilityDecisionReader, purchased_access,
};
use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, current_package_catalogue,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request},
    control_read_plan::{PC_PMS_SOURCE_RECIPIENTS, plan},
    effective_authority::{
        HoldingWorkAuthorizer, HoldingWorkSourcePreparation, WorkAuthorizationRequest,
        WorkPermissionRequirement,
    },
    pms_social_event_recipients::pms_social_source_readable,
    work_context::HoldingWorkspaceRequest,
};
use erpx_people_payroll_server::public::staff_facts::staff_people;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_pms_server::public::pms_social_event::pms_social_source_for_company;
use erpx_work_projection_server::public::handover_snapshot::{
    HandoverPlannedIdsSource, HandoverSnapshotSource, PgHandoverPlannedIds, PgHandoverSnapshot,
};
use erpx_work_projection_server::public::work_snapshot_read::DomainWorkProbe;
use sqlx::{PgConnection, Row as _};
use std::sync::Arc;

fn scope_error() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COLLABORATION_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COLLABORATION_HANDOVER_UNAVAILABLE",
        "The Collaboration handover facts are unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// No-op source fence for the signed handover units, mirroring
/// `CollaborationSources` in `collaboration.rs`.
#[derive(Clone, Copy)]
struct HandoverSources;

impl HoldingWorkSourcePreparation for HandoverSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

/// `ERPX_PMS_PACKAGE_ENFORCEMENT` mode, mirroring the social-home
/// `enforcement` gate in `collaboration_social_home.rs`.
fn pms_enforcement_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let mode = match std::env::var("ERPX_PMS_PACKAGE_ENFORCEMENT").as_deref() {
        Ok("shadow") => PackageEnforcementMode::Shadow,
        Ok("enforced") => PackageEnforcementMode::Enforced,
        Ok("disabled") | Err(std::env::VarError::NotPresent) => PackageEnforcementMode::Disabled,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").ok().as_deref() != Some("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

/// Retained PMS purchase gate (`readPurchasedAccess` history for
/// `pms.front-desk`): disabled/shadow pass, enforced requires the
/// history decision. `purchased_access` owns that decision.
async fn pms_history(
    connection: &mut PgConnection,
    company: &CompanyId,
    now: i64,
) -> Result<bool, BusinessError> {
    let mode = pms_enforcement_mode()?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(true);
    }
    let catalogue = current_package_catalogue()?;
    let mut reader = PgCapabilityDecisionReader::new(company.clone(), connection, &catalogue);
    let facts = reader.facts().await.map_err(business)?;
    Ok(purchased_access(
        &catalogue,
        &facts,
        company.as_str(),
        "pms.front-desk",
        mode,
        TimestampMillis::new(now),
    )?
    .history)
}

/// Renumber planner `?` placeholders to `$n`, mirroring
/// `legacy_placeholders` in `commercial.rs`.
fn legacy_placeholders(sql: &str) -> String {
    let mut index = 0usize;
    sql.chars()
        .map(|character| {
            if character == '?' {
                index += 1;
                format!("${index}")
            } else {
                character.to_string()
            }
        })
        .collect()
}

fn bind_plan_value<'q>(
    query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    value: &'q serde_json::Value,
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    match value {
        serde_json::Value::String(text) => query.bind(text.as_str()),
        serde_json::Value::Number(number) => {
            if let Some(i) = number.as_i64() {
                query.bind(i)
            } else {
                query.bind(number.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::Bool(flag) => query.bind(*flag),
        _ => query.bind(Option::<String>::None),
    }
}

/// Retained `pmsSourceRecipients` rows (`pc_pms_source_recipients`
/// binds: company, user, now x4, branch, branch) on the Holding
/// connection, as the TS `executeNativeAll(holdingDb, ...)` ran them.
async fn pms_recipient_rows(
    connection: &mut PgConnection,
    actor: &HandoverActor,
    now: i64,
) -> Result<Vec<HandoverPerson>, BusinessError> {
    let branch = match &actor.branch_id {
        Some(branch) => serde_json::Value::String(branch.clone()),
        None => serde_json::Value::Null,
    };
    let values = vec![
        serde_json::Value::String(actor.company_id.clone()),
        serde_json::Value::String(actor.user_id.clone()),
        serde_json::Value::Number(now.into()),
        serde_json::Value::Number(now.into()),
        serde_json::Value::Number(now.into()),
        serde_json::Value::Number(now.into()),
        branch.clone(),
        branch,
    ];
    let planned = plan(PC_PMS_SOURCE_RECIPIENTS, &values)?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(legacy_placeholders(planned.sql)));
    for value in &planned.values {
        query = bind_plan_value(query, value);
    }
    let rows = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    rows.into_iter()
        .map(|row| {
            Ok(HandoverPerson {
                id: row.try_get("id").map_err(|_| unavailable())?,
                name: row.try_get("name").map_err(|_| unavailable())?,
            })
        })
        .collect()
}

/// Composition facts source bound beside `SocialService` in PDA.
/// `probe` is the composition domain probe (`WorkSnapshotProbe` at
/// PDA wiring); `None` keeps probe sources explicit unavailable
/// labels inside the snapshot, never fake-empty rows.
pub struct HandoverFactsSource<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding: HoldingId,
    company: CompanyId,
    pool: DatabasePool,
    clock: Arc<C>,
    snapshot_source: Arc<PgHandoverSnapshot>,
    planned_source: PgHandoverPlannedIds,
}

impl<C: Clock + Send + Sync + 'static> HandoverFactsSource<C> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        company: CompanyId,
        pool: DatabasePool,
        probe: Option<Arc<dyn DomainWorkProbe>>,
        clock: Arc<C>,
    ) -> Self {
        Self {
            policy,
            scopes,
            authorizer,
            holding,
            company,
            planned_source: PgHandoverPlannedIds::new(pool.clone()),
            pool,
            clock,
            snapshot_source: Arc::new(PgHandoverSnapshot::new(probe)),
        }
    }

    /// Gateway proof + workspace selection from the signed headers,
    /// mirroring `SocialBackend::context` (rendered read when the
    /// gateway rendered the company context, configured-company read
    /// otherwise). No actor id is accepted here.
    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch_slug, department_slug) = self.scopes.slugs(headers)?;
        let captured = CapturedHoldingMutation::capture(headers, branch_slug, department_slug);
        let selection = if headers.contains_key("x-erpx-context-company") {
            captured.resolve_rendered_read()?
        } else {
            captured.resolve_read(self.company.clone())?
        };
        Ok((inbound.into_proof(), selection))
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: WorkPermissionRequirement::SelectedAssignment,
            module: None,
            destination: "work/handover".into(),
            api: true,
        }
    }
}

impl<C: Clock + Send + Sync + 'static> SocialHandoverFactsSource for HandoverFactsSource<C> {
    fn snapshot<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        actor: &'a HandoverActor,
        now_ms: i64,
    ) -> HandoverFactsFuture<'a, (Vec<HandoverSnapshotItem>, Vec<String>)> {
        Box::pin(async move {
            let (proof, selection) = self.context(headers)?;
            if selection.company_id.as_str() != actor.company_id {
                return Err(scope_error());
            }
            let holding = self.holding.clone();
            let company_id = actor.company_id.clone();
            let user_id = actor.user_id.clone();
            let snapshot_source = self.snapshot_source.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    host,
                    proof,
                    move || Ok(selection),
                    Self::access(),
                    HandoverSources,
                    move |connection, current| {
                        let holding = holding.clone();
                        let company_id = company_id.clone();
                        let user_id = user_id.clone();
                        let snapshot_source = snapshot_source.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id.as_str() != company_id
                                || current.user_id().as_str() != user_id
                            {
                                return Err(PgTransactionError::Business(scope_error()));
                            }
                            snapshot_source
                                .snapshot(connection, current, TimestampMillis::new(now_ms))
                                .await
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }

    fn planned_task_ids<'a>(
        &'a self,
        actor: &'a HandoverActor,
        date: &'a str,
        snapshot: &'a [HandoverSnapshotItem],
    ) -> HandoverFactsFuture<'a, Vec<String>> {
        let company_id = actor.company_id.clone();
        let user_id = actor.user_id.clone();
        let date = date.to_owned();
        let snapshot = snapshot.to_vec();
        Box::pin(async move {
            self.planned_source
                .planned_task_ids(&company_id, &user_id, &date, &snapshot)
                .await
        })
    }

    fn staff_people<'a>(
        &'a self,
        actor: &'a HandoverActor,
    ) -> HandoverFactsFuture<'a, Vec<HandoverStaffPerson>> {
        Box::pin(async move {
            let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
            let people = staff_people(&mut connection, &actor.company_id).await?;
            Ok(people
                .into_iter()
                .map(|person| HandoverStaffPerson {
                    user_id: person.user_id,
                    legal_name: person.legal_name,
                    branch_id: person.branch_id,
                    department_id: person.department_id,
                })
                .collect())
        })
    }

    fn pms_recipients<'a>(
        &'a self,
        actor: &'a HandoverActor,
    ) -> HandoverFactsFuture<'a, Vec<HandoverPerson>> {
        Box::pin(async move {
            let company = CompanyId::new(actor.company_id.clone())?;
            let now = self.clock.now().get();
            let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
            if !pms_history(&mut connection, &company, now).await? {
                return Ok(Vec::new());
            }
            pms_recipient_rows(&mut connection, actor, now).await
        })
    }

    fn pms_source_version<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        actor: &'a HandoverActor,
        id: &'a str,
    ) -> HandoverFactsFuture<'a, Option<i64>> {
        Box::pin(async move {
            let (proof, selection) = self.context(headers)?;
            if selection.company_id.as_str() != actor.company_id {
                return Err(scope_error());
            }
            let holding = self.holding.clone();
            let company_id = actor.company_id.clone();
            let user_id = actor.user_id.clone();
            let clock = self.clock.clone();
            let id = id.to_owned();
            self.authorizer
                .execute_with_sources_deferred(
                    host,
                    proof,
                    move || Ok(selection),
                    Self::access(),
                    HandoverSources,
                    move |connection, current| {
                        let holding = holding.clone();
                        let company_id = company_id.clone();
                        let user_id = user_id.clone();
                        let clock = clock.clone();
                        let id = id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id.as_str() != company_id
                                || current.user_id().as_str() != user_id
                            {
                                return Err(PgTransactionError::Business(scope_error()));
                            }
                            // Retained 404 skip: no `pms.read`, no PMS
                            // purchase history, or unreadable source all
                            // drop only this item (assembler contract).
                            if !current.has_permission("pms.read") {
                                return Ok(None);
                            }
                            let company = current.selection().workspace().company_id.clone();
                            let now = clock.now().get();
                            if !pms_history(connection, &company, now).await.map_err(PgTransactionError::Business)? {
                                return Ok(None);
                            }
                            let assignment_id =
                                current.selection().assignment().id.as_str().to_owned();
                            if !pms_social_source_readable(
                                connection,
                                &company_id,
                                &id,
                                &user_id,
                                Some(&assignment_id),
                            )
                            .await.map_err(PgTransactionError::Business)?
                            {
                                return Ok(None);
                            }
                            Ok(pms_social_source_for_company(connection, &id, &company_id)
                                .await.map_err(PgTransactionError::Business)?
                                .map(|source| source.version))
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}
