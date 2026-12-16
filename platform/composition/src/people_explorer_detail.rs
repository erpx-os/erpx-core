//! People explorer-detail composition assembly (register [5]): lifecycle +
//! editorNodes legs bound, aggregate fail-closed until remaining legs bind.

use erpx_brand_server::public::branding::{
    BrandActor, BrandPresentationContext, PgBranding, list_brand_profiles,
};
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::people_purchase_controls::{
    PeopleControlsActor, PgPeoplePurchaseControls, SQL_PEOPLE_CURRENT_ALLOWED_PG,
    people_enforcement_mode,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode,
};
use erpx_identity_access_server::public::queued_iam_authority::{
    CapturedIamAuthority, QueuedIamAuthority, require_queued_iam_authority,
};
use erpx_operations_server::public::native_lane_28::LEVEL_HISTORY_SQL;
use erpx_operations_server::public::native_people_core_ports::{
    AuthorityRoles, DEFAULT_AUTHORITY_PERMISSION, PgPeopleCorePorts,
};
use erpx_organization_server::public::authority_overview::{
    AuthorityOverviewActorInput, AuthorityOverviewActorRead, PgAuthorityOverviewActorRead,
    compute_overview_actor,
};
use erpx_organization_server::public::native_r3_authority::{
    AuthorityOverviewRead, PgAuthorityOverviewRead, project_overview,
};
use erpx_organization_server::public::organization_owner_write::owner_statement;
use erpx_organization_server::public::organization_work::{
    OrganizationWorkActor, PgOrganizationWork, can_read_organization_changes,
};
use erpx_people_payroll_server::public::native_pay_group_options::{
    PayGroupOptionsRead, PgPayGroupOptionsRead,
};
use erpx_people_payroll_server::public::native_r3_explorer_detail::{
    unavailable, valid_id, ExplorerActor, ExplorerDetailPort, ExplorerFuture, SelectionFacts,
    SelectionKind,
};
use erpx_people_payroll_server::public::native_r3_people_core::{
    CoreFuture, DirectoryOptionsPort, LifecyclePort, PeopleCoreActor, PgDirectoryOptions,
};
use erpx_people_payroll_server::public::native_read_sql::read_statement;
use erpx_people_payroll_server::public::people_lifecycle_data::{
    PeopleLifecycleDataActor, PeopleLifecycleDataPort, PgPeopleLifecycleData,
};
use erpx_people_payroll_server::public::people_person_detail::{
    PersonDetailActor, PersonDetailPort, PgPersonDetail,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, TimestampMillis, UserId,
};
use erpx_workflow_server::public::commands::{CommandActor, CommandField};
use serde_json::{Map, Value, json};
use sqlx::{Column, Row};
use std::collections::BTreeMap;
use std::sync::Arc;

pub struct PeopleExplorerDetail {
    pool: DatabasePool,
    lifecycle: Arc<dyn PeopleLifecycleDataPort>,
    directory_options: Arc<PgDirectoryOptions>,
    organization: Arc<PgOrganizationSearch>,
    person: Arc<PgPersonDetail>,
    staff: Arc<PgPeopleCorePorts>,
    pay_groups: Arc<PgPayGroupOptionsRead>,
    branding: Arc<BrandingBind>,
    administration: Arc<AdministrationBind>,
    authority: Arc<AuthorityBind>,
    purchased: Arc<PurchasedPeopleRead>,
}

impl PeopleExplorerDetail {
    /// Full aggregate constructor (assembly): every leg bound;
    /// `detail()` computes on-gate values only and slice-A http
    /// re-gates, exactly as TS application gates then returns.
    #[allow(clippy::too_many_arguments)]
    pub fn bind(
        pool: DatabasePool,
        lifecycle: Arc<dyn PeopleLifecycleDataPort>,
        directory_options: Arc<PgDirectoryOptions>,
        organization: Arc<PgOrganizationSearch>,
        person: Arc<PgPersonDetail>,
        staff: Arc<PgPeopleCorePorts>,
        pay_groups: Arc<PgPayGroupOptionsRead>,
        branding: Arc<BrandingBind>,
        administration: Arc<AdministrationBind>,
        authority: Arc<AuthorityBind>,
        purchased: Arc<PurchasedPeopleRead>,
    ) -> Self {
        Self {
            pool,
            lifecycle,
            directory_options,
            organization,
            person,
            staff,
            pay_groups,
            branding,
            administration,
            authority,
            purchased,
        }
    }

    /// Convenience constructor for the lead's PDA block (file 04):
    /// builds both Pg legs over the holding pool.
    /// PURCHASES: None on this path, deliberately. The purchases merge
    /// needs PurchaseControlsPort over a PeopleCoreActor carrying the
    /// verified `role` (binds $3; NULL = fail-closed miss,
    /// people_purchase_controls.rs:67-82). Slice-A W1 now carries the
    /// verified role on ExplorerActor and `lifecycle_actor` passes it
    /// through, but this constructor still binds no controls port:
    /// PgPurchases needs the catalogue, which `bind_pg` does not take
    /// (r63d04 draft 05 hoists it at the PDA mount). None omits the
    /// optional `purchases` key (file 01 bind doc); detail() still
    /// fails closed overall, so no client-visible gap opens. Never
    /// synthesize a role here.

    pub fn bind_pg(
        holding: DatabasePool,
        _control: DatabasePool,
        catalogue: Arc<CommercialCatalogue>,
        holding_id: String,
        holding_name: Option<String>,
    ) -> Self {
        // Lifecycle purchases stay None: PurchasedPeopleRead merges the
        // controls key (no double merge). ReportingIssues is bound
        // (`CanonicalReportingIssues`); LivePermissions is bound
        // (`PgLivePermissions` over the landed public
        // `require_queued_iam_authority` loader on this Holding pool).
        let pay_groups = Arc::new(PgPayGroupOptionsRead::new(holding.clone()));
        Self::bind(
            holding.clone(),
            Arc::new(PgPeopleLifecycleData::bind(holding.clone(), None)),
            Arc::new(PgDirectoryOptions::new(holding.clone())),
            Arc::new(PgOrganizationSearch::new(
                holding.clone(),
                pay_groups.clone(),
                Some(Arc::new(CanonicalReportingIssues)),
            )),
            Arc::new(PgPersonDetail::new(holding.clone())),
            Arc::new(PgPeopleCorePorts::new(holding.clone())),
            pay_groups,
            Arc::new(BrandingBind::new(holding.clone(), holding_id, holding_name)),
            Arc::new(AdministrationBind::new(holding.clone())),
            Arc::new(AuthorityBind::new(holding.clone())),
            Arc::new(PurchasedPeopleRead::new(
                holding.clone(),
                catalogue,
                Some(Arc::new(PgLivePermissions::new(holding.clone()))),
            )),
        )
    }

    fn lifecycle_actor(actor: &ExplorerActor) -> PeopleLifecycleDataActor {
        // ExplorerActor fields: domain.rs (widened). holding_id stays
        // None: the file-01 GPO leg is company-keyed direct SQL (no
        // holding needed). role passes through the verified W1 value;
        // absent header -> None -> NULL bind -> purchases miss
        // (fail-closed, people_purchase_controls.rs:67-82).
        PeopleLifecycleDataActor {
            company_id: actor.company_id.clone(),
            user_id: actor.user_id.clone(),
            assignment_id: Some(actor.assignment_id.clone()),
            role: actor.role.clone(),
            holding_id: None,
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: actor.permissions.clone(),
        }
    }


    fn core_actor(actor: &ExplorerActor) -> PeopleCoreActor {
        // Projection precedent: people_access_data.rs:48-64 +
        // r62c01/02B. W1 role and W4 session pass through verified;
        // DirectoryOptionsPort itself reads only
        // company/branch/department.
        PeopleCoreActor {
            company_id: actor.company_id.clone(),
            user_id: actor.user_id.clone(),
            assignment_id: Some(actor.assignment_id.clone()),
            role: actor.role.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            holding_id: None,
            permissions: actor.permissions.clone(),
            session_id: actor.session_id.clone(),
        }
    }

    /// Retained lifecycle gate, proven twice: TS
    /// application/people-explorer-detail.ts:36 and slice-A
    /// http.rs:387-392. Sent only when can_manage && local &&
    /// ((restricted && (employment||history)) || settings).
    fn lifecycle_on_gate(actor: &ExplorerActor, facts: &SelectionFacts, tab: &str) -> bool {
        let local = facts.company_id == actor.company_id;
        let restricted = facts.person_id.is_some()
            && local
            && (actor.can_manage() || actor.can_read_pay());
        let on = |name: &str| tab.eq_ignore_ascii_case(name);
        actor.can_manage()
            && local
            && ((restricted && (on("employment") || on("history"))) || on("settings"))
    }

    /// Retained editorNodes gate, proven twice: TS
    /// application/people-explorer-detail.ts:33 and slice-A
    /// http.rs:380-383 (`restricted && can_manage && tab=="profile"`,
    /// else `[]`). Same restricted/local projection as above.
    fn editor_nodes_on_gate(actor: &ExplorerActor, facts: &SelectionFacts, tab: &str) -> bool {
        let local = facts.company_id == actor.company_id;
        let restricted = facts.person_id.is_some()
            && local
            && (actor.can_manage() || actor.can_read_pay());
        actor.can_manage() && restricted && tab.eq_ignore_ascii_case("profile")
    }
}

impl ExplorerDetailPort for PeopleExplorerDetail {
    fn detail<'a>(
        &'a self,
        actor: &'a ExplorerActor,
        kind: SelectionKind,
        _id: &'a str,
        facts: &'a SelectionFacts,
        tab: &'a str,
        _archived: bool,
        changes: &'a [(String, String)],
    ) -> ExplorerFuture<'a, Value> {
        Box::pin(async move {
            // Gates verbatim from TS application/people-explorer-detail
            // .ts:20-40 (slice-A http re-gates identically, retained).
            let local = facts.company_id == actor.company_id;
            let can_manage = actor.can_manage();
            let can_read_pay = actor.can_read_pay();
            let restricted = facts.person_id.is_some()
                && local
                && (can_manage || can_read_pay);
            let on = |name: &str| tab.eq_ignore_ascii_case(name);
            // organization: errors propagate (no catch, :21).
            let organization = if local
                && (can_manage
                    || (can_read_pay
                        && kind == SelectionKind::Position
                        && on("compensation")))
            {
                self.organization.organization_search(actor, changes).await?
            } else {
                Value::Null
            };
            // privatePerson: any Err -> Null (catch, :32 — including
            // purchased-read denials, retained TS behavior). Pay-only
            // trim stays in slice-A http (retained).
            let private_person = if restricted {
                let person_id = facts.person_id.as_deref().unwrap_or("");
                match self
                    .purchased
                    .gated_person(
                        actor,
                        self.person.as_ref(),
                        person_id,
                        facts.engagement_id.as_deref(),
                    )
                    .await
                {
                    Ok(value) => value,
                    Err(_) => Value::Null,
                }
            } else {
                Value::Null
            };
            // editorNodes: retained gate/helper (bare array on-gate).
            let editor_nodes = if Self::editor_nodes_on_gate(actor, facts, tab) {
                self.directory_options
                    .options(&Self::core_actor(actor))
                    .await?
            } else {
                json!([])
            };
            // staffOptions: errors propagate (:34 no catch).
            let staff_options = if restricted && can_manage && on("profile") {
                self.staff
                    .staff_settings(&actor.assignment_id, &actor.company_id)
                    .await?
            } else {
                Value::Null
            };
            // groups: Err -> [] (catch, :35).
            let groups = if restricted && on("compensation") {
                match self.pay_groups.options(&actor.company_id).await {
                    Ok(groups) => Value::Array(
                        groups
                            .iter()
                            .map(|group| {
                                json!({
                                    "id": group.id,
                                    "name": group.name,
                                    "currency": group.currency,
                                    "frequency": group.frequency,
                                })
                            })
                            .collect(),
                    ),
                    Err(_) => json!([]),
                }
            } else {
                json!([])
            };
            // lifecycle: purchased wrapper; errors propagate (:36).
            let lifecycle = if Self::lifecycle_on_gate(actor, facts, tab) {
                self.purchased
                    .gated_lifecycle(actor, self.lifecycle.as_ref(), &Self::lifecycle_actor(actor))
                    .await?
            } else {
                Value::Null
            };
            // branding + administration: Promise.all propagate (:37);
            // props only when organization is non-null (:41-48; http
            // re-gates organization_empty, retained). base is
            // canonicalUiHref("/holdings/{slug}") = identity here
            // (slice-B branding_props precedent); slug is the widened
            // actor holding_slug (route Path, r65f02 W5).
            let branding = if can_manage && local && on("settings") {
                let profiles = self.branding.branding(actor).await?;
                let admin = self.administration.administration(actor).await?;
                if organization.is_null() {
                    Value::Null
                } else {
                    let flag = |key: &str| {
                        admin.get(key).and_then(Value::as_bool).unwrap_or(false)
                    };
                    let manage_organization = flag("manageOrganization");
                    let mut out = Map::new();
                    out.insert(
                        "base".to_owned(),
                        json!(format!("/holdings/{}", actor.holding_slug)),
                    );
                    if let Some(profile) = profiles.as_object() {
                        for (key, value) in profile {
                            out.insert(key.clone(), value.clone());
                        }
                    }
                    out.insert("canHolding".to_owned(), json!(flag("owner")));
                    out.insert("canBranches".to_owned(), json!(manage_organization));
                    out.insert(
                        "canStorefront".to_owned(),
                        json!(
                            manage_organization
                                && actor.scope_kind.as_deref() == Some("holding")
                        ),
                    );
                    out.insert(
                        "canReviewPublications".to_owned(),
                        json!(actor.has("records.review") || actor.has("commerce.approve")),
                    );
                    Value::Object(out)
                }
            } else {
                Value::Null
            };
            // authority: errors propagate (:38 no catch).
            let authority = if can_manage
                && local
                && matches!(kind, SelectionKind::Department | SelectionKind::Team)
            {
                self.authority.authority(actor).await?
            } else {
                Value::Null
            };
            // history: AFTER person (:40), engagement from the returned
            // person row (slice-B history precedent); errors propagate.
            let history = if on("history") && !private_person.is_null() {
                match private_person
                    .get("person")
                    .and_then(|person| person.get("engagement_id"))
                    .and_then(Value::as_str)
                {
                    Some(engagement) if valid_id(engagement) => {
                        let mut connection =
                            self.pool.raw().acquire().await.map_err(|_| unavailable())?;
                        let rows = sqlx::query(LEVEL_HISTORY_SQL)
                            .bind(engagement)
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        let mut out = Vec::with_capacity(rows.len());
                        for row in &rows {
                            out.push(json!({
                                "created_at": row
                                    .try_get::<i64, _>("created_at")
                                    .map_err(|_| unavailable())?,
                                "reason": row
                                    .try_get::<String, _>("reason")
                                    .map_err(|_| unavailable())?,
                                "level_name": row
                                    .try_get::<Option<String>, _>("level_name")
                                    .map_err(|_| unavailable())?,
                                "previous_level_name": row
                                    .try_get::<Option<String>, _>("previous_level_name")
                                    .map_err(|_| unavailable())?,
                            }));
                        }
                        Value::Array(out)
                    }
                    _ => json!([]),
                }
            } else {
                json!([])
            };
            let mut out = Map::new();
            out.insert("organization".to_owned(), organization);
            out.insert("privatePerson".to_owned(), private_person);
            out.insert("groups".to_owned(), groups);
            out.insert("editorNodes".to_owned(), editor_nodes);
            out.insert("staffOptions".to_owned(), staff_options);
            out.insert("lifecycle".to_owned(), lifecycle);
            out.insert("history".to_owned(), history);
            out.insert("branding".to_owned(), branding);
            out.insert("authority".to_owned(), authority);
            Ok(Value::Object(out))
        })
    }
}

// -- Organization search-shaped leg (r63d04 draft 01) -------------------------
// Full `organizationOverview(actor, search)` port
// (modules/organization application/organization.ts:36-59) over registry
// kinds only: org kinds via public `owner_statement` (organization
// public/organization_owner_write.rs), people-payroll RD kinds via
// public `read_statement`. `?` -> `$n` renumbering only; every SQL,
// decode or parse miss fails closed `unavailable()`, never a partial
// overview. Actor fields role/assignment_scope/scope_kind are the r65f02
// widened ExplorerActor fields (land r65f02 first); absent scope reads
// as no change-queue access, never a guessed holding scope.

/// Bound pure port: retained `reportingIssues(person, people,
/// positions, today)` (organization-ui lib re-export) lives on
/// `CanonicalReportingIssues` below; `bind_pg` injects it.
/// Constructors passing `None` keep the fail-closed posture:
/// `organization_search` errors before shaping.
pub trait ReportingIssuesPort: Send + Sync {
    fn reporting_issues(
        &self,
        person: &Value,
        people: &[Value],
        positions: &[Value],
        today: &str,
    ) -> Vec<String>;
}

/// Canonical `reportingIssues` pure port over roster `Value` rows:
/// retained `modules/organization/ui/src/lib/organization-domain.ts`
/// lines 51-72, messages and push order verbatim. Typed siblings at
/// HEAD (organization `domain/access.rs` over `AccessPerson`,
/// people-payroll `spending_users.rs` over `RosterPerson`) read the
/// same roster rows; this port reads only the fields the retained fn
/// reads, by name, so no decode defaults can widen a check. TS
/// truthiness pinned: `level_number` null-or-0 is unassigned,
/// empty-string id/branch/department/end_date read as absent,
/// `is_ceo` any nonzero number (or `true`) counts, `active` must be 1.
pub struct CanonicalReportingIssues;

fn reporting_int(value: &Value, key: &str) -> Option<i64> {
    value
        .get(key)
        .and_then(|field| field.as_i64().or_else(|| field.as_bool().map(i64::from)))
}

fn reporting_level(value: &Value) -> Option<i64> {
    reporting_int(value, "level_number").filter(|level| *level != 0)
}

fn reporting_text(value: &Value, key: &str) -> Option<String> {
    opt_text(value, key).filter(|text| !text.is_empty())
}

fn reporting_flag(value: &Value, key: &str) -> bool {
    match value.get(key) {
        Some(Value::Bool(flag)) => *flag,
        Some(field) => field.as_i64().is_some_and(|number| number != 0),
        None => false,
    }
}

impl ReportingIssuesPort for CanonicalReportingIssues {
    fn reporting_issues(
        &self,
        person: &Value,
        people: &[Value],
        positions: &[Value],
        today: &str,
    ) -> Vec<String> {
        let mut issues = Vec::new();
        let position_id = reporting_text(person, "position_id");
        let position = position_id.as_deref().and_then(|id| {
            positions.iter().find(|candidate| {
                opt_text(candidate, "id").as_deref() == Some(id)
                    && reporting_int(candidate, "active") == Some(1)
            })
        });
        if reporting_level(person).is_none() {
            issues.push("Assign one of the six staff levels.".to_owned());
        }
        if position.is_none() {
            issues.push("Assign an active position.".to_owned());
        }
        if let Some(position) = position {
            let placement_mismatch = opt_text(position, "company_id")
                != opt_text(person, "company_id")
                || reporting_text(position, "branch_id").is_some_and(|branch| {
                    opt_text(person, "branch_id").as_deref() != Some(branch.as_str())
                })
                || reporting_text(position, "department_id")
                    .is_some_and(|department| {
                        opt_text(person, "department_id").as_deref()
                            != Some(department.as_str())
                    });
            if placement_mismatch {
                issues.push("Position does not match staff placement.".to_owned());
            }
            if reporting_flag(position, "is_ceo") && reporting_level(person) != Some(1) {
                issues.push("The CEO must have Level 1.".to_owned());
            }
        }
        let Some(manager_person_id) = reporting_text(person, "manager_person_id") else {
            if !position.is_some_and(|position| reporting_flag(position, "is_ceo")) {
                issues.push("Assign a reporting manager.".to_owned());
            }
            return issues;
        };
        let mut seen = std::collections::BTreeSet::from([
            opt_text(person, "person_id").unwrap_or_default(),
        ]);
        let mut current = person;
        let mut wanted = Some(manager_person_id);
        while let Some(manager_id) = wanted {
            if seen.contains(&manager_id) {
                issues.push("Correct the circular reporting relationship.".to_owned());
                break;
            }
            seen.insert(manager_id.clone());
            let managers: Vec<&Value> = people
                .iter()
                .filter(|candidate| {
                    opt_text(candidate, "person_id").as_deref() == Some(manager_id.as_str())
                        && opt_text(candidate, "status").as_deref() == Some("active")
                        && opt_text(candidate, "person_status").as_deref() == Some("active")
                        && opt_text(candidate, "start_date").unwrap_or_default().as_str()
                            <= today
                        && reporting_text(candidate, "end_date")
                            .is_none_or(|end| end.as_str() >= today)
                })
                .collect();
            let manager = (managers.len() == 1)
                .then(|| managers[0])
                .filter(|manager| {
                    opt_text(manager, "company_id") == opt_text(person, "company_id")
                });
            let Some(manager) = manager else {
                issues.push(
                    "The reporting manager needs one active engagement in this company."
                        .to_owned(),
                );
                break;
            };
            if reporting_level(manager).is_none()
                || reporting_level(current).is_none()
                || reporting_level(manager) >= reporting_level(current)
            {
                issues.push(
                    "The reporting manager must have a more senior level.".to_owned(),
                );
            }
            current = manager;
            wanted = reporting_text(current, "manager_person_id");
        }
        issues
    }
}

pub struct PgOrganizationSearch {
    pool: DatabasePool,
    pay_groups: Arc<PgPayGroupOptionsRead>,
    reporting: Option<Arc<dyn ReportingIssuesPort>>,
}

impl PgOrganizationSearch {
    pub fn new(
        pool: DatabasePool,
        pay_groups: Arc<PgPayGroupOptionsRead>,
        reporting: Option<Arc<dyn ReportingIssuesPort>>,
    ) -> Self {
        Self { pool, pay_groups, reporting }
    }
}

fn now_ms() -> i64 {
    // Precedent: people_lifecycle_data.rs now_ms (TS clock: Date.now).
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// UTC `YYYY-MM-DD` for `now_ms` (TS `toISOString().slice(0,10)`),
/// Howard Hinnant civil-from-days; no clock crate needed.
fn today_iso(now: i64) -> String {
    let days = now.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn column_value(row: &sqlx::postgres::PgRow, name: &str) -> Value {
    if let Ok(Some(value)) = row.try_get::<Option<String>, _>(name) {
        return Value::String(value);
    }
    if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(name) {
        return json!(value);
    }
    if let Ok(Some(value)) = row.try_get::<Option<bool>, _>(name) {
        return json!(value);
    }
    if let Ok(Some(value)) = row.try_get::<Option<f64>, _>(name) {
        return json!(value);
    }
    if let Ok(Some(value)) = row.try_get::<Option<Value>, _>(name) {
        return value;
    }
    Value::Null
}

fn rows_value(rows: Vec<sqlx::postgres::PgRow>) -> Vec<Value> {
    rows.into_iter()
        .map(|row| {
            let mut object = Map::new();
            for column in row.columns() {
                object.insert(column.name().to_owned(), column_value(&row, column.name()));
            }
            Value::Object(object)
        })
        .collect()
}

fn query_with_values(
    sql: String,
    values: &[Value],
) -> sqlx::query::Query<'_, sqlx::Postgres, sqlx::postgres::PgArguments> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(numbered(&sql)));
    for value in values {
        query = match value {
            Value::String(text) => query.bind(text.clone()),
            Value::Number(number) => {
                if let Some(int) = number.as_i64() {
                    query.bind(int)
                } else if let Some(float) = number.as_f64() {
                    query.bind(float)
                } else {
                    query.bind(None::<String>)
                }
            }
            Value::Bool(flag) => query.bind(*flag),
            _ => query.bind(None::<String>),
        };
    }
    query
}

/// One organization registry kind on the caller connection. The returned
/// bound values govern (owner_statement validates the `?` count).
async fn fetch_owner(
    connection: &mut sqlx::PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Vec<sqlx::postgres::PgRow>, BusinessError> {
    let (sql, bound) = owner_statement(kind, values).map_err(|_| unavailable())?;
    query_with_values(sql, &bound)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())
}

/// One people-payroll RD kind on the caller connection.
async fn fetch_rd(
    connection: &mut sqlx::PgConnection,
    kind: &str,
    binds: &[Option<String>],
) -> Result<Vec<sqlx::postgres::PgRow>, BusinessError> {
    let statement = read_statement(kind).ok_or_else(unavailable)?;
    if statement.sql.matches('?').count() != binds.len() {
        return Err(unavailable());
    }
    let mut query = sqlx::query(sqlx::AssertSqlSafe(numbered(statement.sql)));
    for value in binds {
        query = query.bind(value.as_deref());
    }
    query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())
}

fn opt_text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn json_opt(value: &Option<String>) -> Value {
    match value {
        Some(text) => json!(text),
        None => Value::Null,
    }
}

/// Retained `organizationChangeFiltersSchema` (domain/organization.ts:
/// 19-24) catch-defaults per field, read from the slice-A `changes`
/// pairs (http already bounds lengths and restricts to Changes/Settings
/// tabs). Returns (changeId, changeState, changeQuery, changePage)
/// BEFORE the application changeId reset (:45, applied by the caller).
fn parse_filters(changes: &[(String, String)]) -> (Option<String>, String, String, i64) {
    let get = |name: &str| {
        changes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    let change_id = get("changeId")
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .map(str::to_owned);
    let state_raw = get("changeState").unwrap_or("").trim();
    let change_state = if matches!(
        state_raw,
        "open" | "all" | "draft" | "submitted" | "rejected" | "applied" | "cancelled"
    ) {
        state_raw.to_owned()
    } else {
        "open".to_owned()
    };
    let change_query = match get("changeQuery") {
        Some(value) if value.trim().len() <= 120 => value.trim().to_owned(),
        _ => String::new(),
    };
    let change_page = match get("changePage").and_then(|value| value.trim().parse::<i64>().ok()) {
        Some(page) if (1..=100_000).contains(&page) => page,
        _ => 1,
    };
    (change_id, change_state, change_query, change_page)
}

/// Retained `changeSelection` search term (adapters/organization.ts:52):
/// `%` + backslash-escaped query + `%`.
fn escape_like(query: &str) -> String {
    let mut out = String::with_capacity(query.len() + 2);
    for ch in query.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

impl PgOrganizationSearch {
    /// `organization_search(actor, changes)`: shaping order verbatim from
    /// application/organization.ts:37-58. PIN-SAME-PERSON: `canReview`
    /// uses user-id equality only; retained `iam.personUserIds` aliases
    /// have no slice-A header source (REPORT B5) and read as unmatched.
    pub async fn organization_search(
        &self,
        actor: &ExplorerActor,
        changes: &[(String, String)],
    ) -> Result<Value, BusinessError> {
        let reporting = self.reporting.as_ref().ok_or_else(unavailable)?;
        let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
        let company = actor.company_id.clone();
        let can_manage = actor.has("organization.manage");
        let can_read_hr = actor.has("people.manage");
        let can_see_pay = actor.has("people.compensation.read");
        let now = now_ms();
        let today = today_iso(now);
        let branch = actor.branch_id.clone();
        let department = actor.department_id.clone();
        // Roster (company-wide SQL; windows shape in Rust, :37-38,55).
        let people_all = rows_value(
            fetch_owner(&mut connection, "org_readrosterpeople", &[json!(company)]).await?,
        );
        let positions_all = rows_value(
            fetch_owner(&mut connection, "org_readrosterpositions", &[json!(company)]).await?,
        );
        let visible = |person: &Value| {
            (branch.is_none() || opt_text(person, "branch_id").as_deref() == branch.as_deref())
                && (department.is_none()
                    || opt_text(person, "department_id").as_deref() == department.as_deref())
        };
        let nodes = rows_value(
            fetch_owner(
                &mut connection,
                "org_read_visible_nodes",
                &[
                    json!(company),
                    json_opt(&branch),
                    json_opt(&branch),
                    json_opt(&branch),
                    json_opt(&department),
                    json_opt(&department),
                ],
            )
            .await?,
        );
        let levels = rows_value(
            fetch_owner(&mut connection, "org_access_read_levels", &[json!(company)]).await?,
        );
        let templates = if can_manage {
            let rows = rows_value(
                fetch_owner(&mut connection, "org_access_read_templates", &[json!(company)])
                    .await?,
            );
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                let positions_json = opt_text(row, "positions_json").ok_or_else(unavailable)?;
                let positions: Value =
                    serde_json::from_str(&positions_json).map_err(|_| unavailable())?;
                out.push(json!({
                    "id": row.get("id").cloned().unwrap_or(Value::Null),
                    "name": row.get("name").cloned().unwrap_or(Value::Null),
                    "version": row.get("version").cloned().unwrap_or(Value::Null),
                    "positions": positions,
                }));
            }
            out
        } else {
            Vec::new()
        };
        let authorized_channel_nodes: Vec<Value> = fetch_rd(
            &mut connection,
            "people_payroll_rd_org_channel_member",
            &[Some(company.clone()), Some(actor.user_id.clone())],
        )
        .await?
        .iter()
        .map(|row| {
            row.try_get::<Option<String>, _>("id")
                .ok()
                .flatten()
                .map(Value::String)
                .unwrap_or(Value::Null)
        })
        .collect();
        let manager_grants = if can_manage {
            rows_value(
                fetch_owner(
                    &mut connection,
                    "org_read_spending_manager_grants",
                    &[json!(company), json!(now), json!(now)],
                )
                .await?,
            )
        } else {
            Vec::new()
        };
        // Retained managerIssues (:43), verbatim message.
        let manager_issues = |person: &Value| -> Vec<String> {
            if !can_manage {
                return Vec::new();
            }
            let person_id = opt_text(person, "person_id");
            let user_id = opt_text(person, "user_id");
            let blocked = people_all.iter().any(|report| {
                opt_text(report, "manager_person_id") == person_id
                    && report.get("status").and_then(Value::as_str) == Some("active")
                    && visible(report)
                    && !manager_grants.iter().any(|grant| {
                        opt_text(grant, "user_id") == user_id
                            && (opt_text(grant, "scope_kind").as_deref() == Some("holding")
                                || (opt_text(grant, "scope_kind").as_deref() == Some("branch")
                                    && opt_text(grant, "scope_node_id")
                                        == opt_text(report, "branch_id"))
                                || (opt_text(grant, "scope_kind").as_deref()
                                    == Some("department")
                                    && opt_text(grant, "scope_node_id")
                                        == opt_text(report, "department_id")))
                    })
            });
            if blocked {
                vec!["People Manager access is missing for one or more reporting teams. Open the profile and review scoped role assignments.".to_owned()]
            } else {
                Vec::new()
            }
        };
        // canManageUnits (:41): pure scope predicate && fresh assignment
        // (organization_work public port; role None binds "" -> miss).
        let scope_ok = erpx_organization_server::public::organization_work::can_read_organization_change_scope(
            can_manage,
            actor.assignment_scope.as_deref().unwrap_or(""),
            actor.scope_kind.as_deref().unwrap_or(""),
        );
        let can_manage_units = if scope_ok {
            let work_actor = OrganizationWorkActor {
                can_manage,
                assignment_scope: actor.assignment_scope.clone().unwrap_or_default(),
                scope_kind: actor.scope_kind.clone().unwrap_or_default(),
                company_id: company.clone(),
                user_id: actor.user_id.clone(),
                person_user_ids: Vec::new(),
            };
            let mut repo = PgOrganizationWork::new(
                &mut *connection,
                work_actor.clone(),
                actor.assignment_id.clone(),
                actor.role.clone().unwrap_or_default(),
            );
            can_read_organization_changes(&mut repo, &work_actor)
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => unavailable(),
                })?
        } else {
            false
        };
        let (change_id, mut change_state, mut change_query, requested_page) =
            parse_filters(changes);
        if change_id.is_some() {
            change_state = "all".to_owned();
            change_query = String::new();
        }
        let page_size: i64 = 20;
        let total: i64 = if can_manage_units {
            let search = format!("%{}%", escape_like(&change_query));
            let state_value: Value = if change_state == "open" || change_state == "all" {
                Value::Null
            } else {
                json!(change_state)
            };
            let args: Vec<Value> = vec![
                json_opt(&change_id),
                json_opt(&change_id),
                json!(change_state),
                json!(change_state),
                state_value,
                json!(search),
                json!(search),
            ];
            let mut binds = vec![json!(company)];
            binds.extend(args.iter().cloned());
            let rows = fetch_owner(&mut connection, "org_read_change_total", &binds).await?;
            rows.first()
                .and_then(|row| row.try_get::<Option<i64>, _>("total").ok().flatten())
                .unwrap_or(0)
        } else {
            0
        };
        let pages = ((total + page_size - 1) / page_size).max(1);
        let page = requested_page.min(pages);
        let mut node_changes: Vec<Value> = if can_manage_units {
            let search = format!("%{}%", escape_like(&change_query));
            let state_value: Value = if change_state == "open" || change_state == "all" {
                Value::Null
            } else {
                json!(change_state)
            };
            let mut binds = vec![json!(actor.user_id), json!(company)];
            binds.extend([
                json_opt(&change_id),
                json_opt(&change_id),
                json!(change_state),
                json!(change_state),
                state_value,
                json!(search),
                json!(search),
                json!(page_size),
                json!((page - 1) * page_size),
            ]);
            rows_value(fetch_owner(&mut connection, "org_read_change_list", &binds).await?)
        } else {
            Vec::new()
        };
        if !node_changes.is_empty() {
            let ids: Vec<Value> = node_changes
                .iter()
                .map(|change| change.get("id").cloned().unwrap_or(Value::Null))
                .collect();
            let ids_json = serde_json::to_string(&ids).map_err(|_| unavailable())?;
            let event_rows = rows_value(
                fetch_owner(
                    &mut connection,
                    "org_read_change_events",
                    &[json!(company), json!(ids_json)],
                )
                .await?,
            );
            let names: BTreeMap<String, String> = fetch_rd(
                &mut connection,
                "people_payroll_rd_work_report_people",
                &[Some(company.clone())],
            )
            .await?
            .iter()
            .filter_map(|row| {
                let user_id = row.try_get::<Option<String>, _>("user_id").ok().flatten()?;
                let legal_name = row
                    .try_get::<Option<String>, _>("legal_name")
                    .ok()
                    .flatten()?;
                Some((user_id, legal_name))
            })
            .collect();
            for change in &mut node_changes {
                let requested_by = opt_text(change, "requested_by");
                let same_person = requested_by.as_deref() == Some(actor.user_id.as_str());
                let independent = change
                    .get("independent_reviewer")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let can_review = change.get("state").and_then(Value::as_str)
                    == Some("submitted")
                    && independent
                    && !same_person;
                let change_id_value = change.get("id").cloned().unwrap_or(Value::Null);
                let events: Vec<Value> = event_rows
                    .iter()
                    .filter(|event| event.get("change_id") == Some(&change_id_value))
                    .map(|event| {
                        let snapshot_json =
                            opt_text(event, "snapshot_json").unwrap_or_default();
                        let reason = serde_json::from_str::<Value>(&snapshot_json)
                            .ok()
                            .and_then(|snapshot| snapshot.get("reason").cloned())
                            .unwrap_or(Value::Null);
                        let actor_id = opt_text(event, "actor_id").unwrap_or_default();
                        let actor_name =
                            names.get(&actor_id).cloned().unwrap_or_else(|| actor_id.clone());
                        json!({
                            "action": event.get("action").cloned().unwrap_or(Value::Null),
                            "actor_name": actor_name,
                            "version": event.get("version").cloned().unwrap_or(Value::Null),
                            "created_at": event.get("created_at").cloned().unwrap_or(Value::Null),
                            "reason": reason,
                        })
                    })
                    .collect();
                if let Some(object) = change.as_object_mut() {
                    object.insert("canReview".to_owned(), json!(can_review));
                    object.insert("events".to_owned(), Value::Array(events));
                }
            }
        }
        // Monthly pay-group options (id/name/currency), canSeeDefaultPay only.
        let monthly_groups: Vec<Value> = if can_see_pay {
            let options = self.pay_groups.options(&company).await?;
            options
                .iter()
                .filter(|group| group.frequency == "monthly")
                .map(|group| {
                    json!({"id": group.id, "name": group.name, "currency": group.currency})
                })
                .collect()
        } else {
            Vec::new()
        };
        let monthly_names: BTreeMap<String, String> = monthly_groups
            .iter()
            .filter_map(|group| Some((opt_text(group, "id")?, opt_text(group, "name")?)))
            .collect();
        // Defaults (staff-defaults catalog :19-27): leave always; pay only
        // when canSeeDefaultPay, with {} monthly-name fallback "".
        let leave_defaults = rows_value(
            fetch_rd(
                &mut connection,
                "people_payroll_rd_org_leave_default_catalog",
                &[Some(company.clone())],
            )
            .await?,
        );
        let pay_defaults: Vec<Value> = if can_see_pay {
            let mut rows = rows_value(
                fetch_owner(
                    &mut connection,
                    "staff_default_catalog_pay",
                    &[
                        json!(company),
                        json_opt(&branch),
                        json_opt(&branch),
                        json_opt(&department),
                        json_opt(&department),
                    ],
                )
                .await?,
            );
            for row in &mut rows {
                let name = opt_text(row, "pay_group_id")
                    .and_then(|id| monthly_names.get(&id).cloned())
                    .unwrap_or_default();
                if let Some(object) = row.as_object_mut() {
                    object.insert("pay_group_name".to_owned(), json!(name));
                }
            }
            rows
        } else {
            Vec::new()
        };
        // Spending template (canManage only; key ABSENT off-gate, :55).
        let spending_template: Option<Value> = if can_manage {
            let rows = fetch_owner(
                &mut connection,
                "spending_template_read",
                &[json!(company)],
            )
            .await?;
            match rows_value(rows).into_iter().next() {
                Some(row) => {
                    let exceptions_json =
                        opt_text(&row, "exceptions_json").ok_or_else(unavailable)?;
                    let exceptions: Value = serde_json::from_str(&exceptions_json)
                        .map_err(|_| unavailable())?;
                    Some(json!({
                        "version": row.get("version").cloned().unwrap_or(Value::Null),
                        "exceptions": exceptions,
                        "reason": row.get("reason").cloned().unwrap_or(Value::Null),
                    }))
                }
                None => Some(json!({
                    "version": 1,
                    "exceptions": [],
                    "reason": "Company default: reporting supervisor, Accounting, posting and Finance payment.",
                })),
            }
        } else {
            None
        };
        let positions: Vec<Value> = positions_all
            .iter()
            .cloned()
            .filter(|position| {
                (branch.is_none()
                    || opt_text(position, "branch_id").is_none()
                    || opt_text(position, "branch_id").as_deref() == branch.as_deref())
                    && (department.is_none()
                        || opt_text(position, "department_id").is_none()
                        || opt_text(position, "department_id").as_deref()
                            == department.as_deref())
            })
            .collect();
        let people: Vec<Value> = people_all
            .iter()
            .filter(|person| visible(person))
            .map(|person| {
                let mut issues = reporting.reporting_issues(person, &people_all, &positions_all, &today);
                issues.extend(manager_issues(person));
                let mut shaped = person.clone();
                if let Some(object) = shaped.as_object_mut() {
                    if !can_read_hr {
                        object.insert("email".to_owned(), Value::Null);
                        object.insert("start_date".to_owned(), json!(""));
                        object.insert("end_date".to_owned(), Value::Null);
                    }
                    object.insert(
                        "issues".to_owned(),
                        Value::Array(issues.into_iter().map(Value::String).collect()),
                    );
                }
                shaped
            })
            .collect();
        let mut out = Map::new();
        out.insert(
            "authorizedChannelNodes".to_owned(),
            Value::Array(authorized_channel_nodes),
        );
        if let Some(spending) = spending_template {
            out.insert("spendingTemplate".to_owned(), spending);
        }
        out.insert(
            "canManageSpending".to_owned(),
            json!(can_manage && actor.assignment_scope.as_deref() == Some("holding")),
        );
        out.insert("positions".to_owned(), Value::Array(positions));
        out.insert("people".to_owned(), Value::Array(people));
        out.insert("nodes".to_owned(), Value::Array(nodes));
        out.insert("levels".to_owned(), Value::Array(levels));
        out.insert("templates".to_owned(), Value::Array(templates));
        out.insert("nodeChanges".to_owned(), Value::Array(node_changes));
        out.insert(
            "changeQueue".to_owned(),
            json!({
                "recordId": json_opt(&change_id),
                "state": change_state,
                "query": change_query,
                "page": page,
                "pageSize": page_size,
                "total": total,
                "pages": pages,
            }),
        );
        out.insert("actorId".to_owned(), json!(actor.user_id));
        out.insert("canManage".to_owned(), json!(can_manage));
        out.insert("canManageUnits".to_owned(), json!(can_manage_units));
        out.insert(
            "defaults".to_owned(),
            json!({"pay": pay_defaults, "leave": leave_defaults}),
        );
        out.insert("monthlyPayGroups".to_owned(), Value::Array(monthly_groups));
        Ok(Value::Object(out))
    }
}

// -- Branding bind + administration shaping + authority bind (r63d04/03) -----
// A. Branding EXISTS (brand PgBranding + list_brand_profiles); bind only.
// B. Administration shaping MISSING at HEAD; pure port below over the
//    operations company-authority fact (three calls, verbatim sections).
// C. Authority EXISTS (PgAuthorityOverviewRead + actor read +
//    project_overview); bind only, BARE projection (no envelope).
// Actor widening fields (beta/scope_kind/role/assignment_scope/modules)
// are r65f02's (land first); unbound beta/scope fails closed here.

/// B. Retained `administrationAccess`
/// (platform/runtime application/administration.ts:6): owner /
/// companyManager / manageAiProviders via company authority,
/// managePeople = beta ? owner : people.manage, sections verbatim.
/// Explorer consumes {owner, manageOrganization} but the full
/// AdminAccess returns for parity. Default companyManager permission
/// is `organization.manage` (staff-policy.ts default roles string).
pub struct AdministrationBind {
    ports: PgPeopleCorePorts,
}

impl AdministrationBind {
    pub fn new(pool: DatabasePool) -> Self {
        Self { ports: PgPeopleCorePorts::new(pool) }
    }

    pub async fn administration(
        &self,
        actor: &ExplorerActor,
    ) -> Result<Value, BusinessError> {
        let beta = actor.beta.ok_or_else(unavailable)?;
        let scope_kind = actor.scope_kind.as_deref().ok_or_else(unavailable)?;
        let assignment = actor.assignment_id.as_str();
        let company = actor.company_id.as_str();
        let now = now_ms();
        let owner = self
            .ports
            .company_authority_at(
                assignment,
                company,
                AuthorityRoles::Roles(&["holding_owner"]),
                now,
            )
            .await?;
        let company_manager = self
            .ports
            .company_authority_at(
                assignment,
                company,
                AuthorityRoles::Permission(DEFAULT_AUTHORITY_PERMISSION),
                now,
            )
            .await?;
        let manage_ai_providers = self
            .ports
            .company_authority_at(
                assignment,
                company,
                AuthorityRoles::Roles(&["holding_owner", "it_admin"]),
                now,
            )
            .await?;
        let manage_people = if beta { owner } else { actor.can_manage() };
        let manage_organization = company_manager;
        let holding_workspace = scope_kind == "holding";
        let mut sections: Vec<Value> = Vec::new();
        if manage_people {
            sections.push(json!("people"));
        }
        if manage_organization || (beta && owner) {
            sections.push(json!("organization"));
        }
        if holding_workspace && (!beta || company_manager) {
            sections.push(json!("approvals"));
        }
        if holding_workspace && owner {
            sections.push(json!("usage"));
        }
        if holding_workspace && manage_ai_providers {
            if owner {
                sections.push(json!("ai"));
            } else {
                sections.insert(0, json!("ai"));
            }
        }
        if actor.has_module("brand") && actor.has("records.read") {
            sections.push(json!("brand"));
        }
        sections.push(json!("feedback"));
        Ok(json!({
            "sections": sections,
            "managePeople": manage_people,
            "manageOrganization": manage_organization,
            "owner": owner,
            "manageAiProviders": manage_ai_providers,
        }))
    }
}

/// A. Branding bind over the brand owner. PIN-NAME: holding display
/// name has no PDA source at HEAD (ConfiguredAccountHolding carries id +
/// slug only; TS HTTP forwards x-erpx-holding-name). `holding_name:
/// None` fails closed until the gateway mints it (REPORT B-pin). PIN-
/// BASE: workspace API base is holding-level `/api/v1/holdings/{slug}`;
/// branch/department slug bases (composition branding.rs
/// workspace_api_base) need slugs slice-A does not carry. Owner
/// `authorize()` inside list_brand_profiles re-verifies Brand authority.
pub struct BrandingBind {
    pool: DatabasePool,
    holding_id: String,
    holding_name: Option<String>,
}

impl BrandingBind {
    pub fn new(pool: DatabasePool, holding_id: String, holding_name: Option<String>) -> Self {
        Self { pool, holding_id, holding_name }
    }

    pub async fn branding(&self, actor: &ExplorerActor) -> Result<Value, BusinessError> {
        let holding_name = actor
            .holding_name
            .as_deref()
            .or(self.holding_name.as_deref())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .ok_or_else(unavailable)?;
        let role = actor.role.clone().ok_or_else(unavailable)?;
        let scope = actor.assignment_scope.clone().ok_or_else(unavailable)?;
        let command = CommandActor {
            user_id: UserId::new(actor.user_id.as_str()).map_err(|_| unavailable())?,
            assignment_id: AssignmentId::new(actor.assignment_id.as_str())
                .map_err(|_| unavailable())?,
            role,
            company_id: CompanyId::new(actor.company_id.as_str())
                .map_err(|_| unavailable())?,
            branch_id: match &actor.branch_id {
                Some(value) => CommandField::Value(value.clone()),
                None => CommandField::Null,
            },
            department_id: match &actor.department_id {
                Some(value) => CommandField::Value(value.clone()),
                None => CommandField::Null,
            },
            // No session/revision headers on this path (B4); authority
            // stays Omitted, never synthesized. The owner authorize read
            // re-derives assignment authority from verified fields.
            authority: CommandField::Omitted,
            iam: CommandField::Omitted,
            assignment_scope_kind: scope,
            assignment_scope_node_id: None,
        };
        let brand_actor = BrandActor::new(
            self.holding_id.clone(),
            command,
            actor.modules.clone(),
            actor.permissions.clone(),
        );
        let context = BrandPresentationContext::new(
            holding_name,
            &actor.holding_slug,
            &format!("/api/v1/holdings/{}", actor.holding_slug),
            erpx_files_server::public::attachment_features::attachments_v2_readable(),
        )
        .map_err(|_| unavailable())?;
        let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
        let mut ports = PgBranding::new(&mut *connection, &brand_actor, now_ms());
        let profiles = list_brand_profiles(&mut ports, &context)
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })?;
        serde_json::to_value(profiles).map_err(|_| unavailable())
    }
}

/// C. Authority bind: facts + actor facts + bare projection. `is_owner`
/// is the authority_overview.rs:39-49 short-circuit via the widened
/// actor helper; unproven role/scope fails closed (never default false
/// for a holding owner, which would narrow seats).
pub struct AuthorityBind {
    pool: DatabasePool,
}

impl AuthorityBind {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub async fn authority(&self, actor: &ExplorerActor) -> Result<Value, BusinessError> {
        if actor.role.is_none() || actor.assignment_scope.is_none() {
            return Err(unavailable());
        }
        let input = AuthorityOverviewActorInput {
            company_id: actor.company_id.clone(),
            user_id: actor.user_id.clone(),
            is_owner: actor.is_holding_owner(),
        };
        let reader = PgAuthorityOverviewRead::new(self.pool.clone());
        let facts = reader.read(&input.company_id).await?;
        let actor_reader = PgAuthorityOverviewActorRead::new(self.pool.clone());
        let actor_facts = actor_reader.read_actor_facts(&input, now_ms()).await?;
        let computed = compute_overview_actor(&input, &actor_facts, &facts);
        Ok(project_overview(facts, &computed))
    }
}

// -- Purchased-read wrapper (r63d04 draft 05) --------------------------------
// Rust successor of TS `withPeoplePurchasedRead`
// (people-payroll adapters/people-purchases.ts:43-49) for the only two
// wrapped explorer legs: lifecycle (adapters/people-lifecycle.ts:332)
// and person (adapters/people-payroll.ts:393). All other legs stay
// unwrapped, exactly as TS. Disabled mode runs legs verbatim with no
// capability/current/live reads (dev-default parity exact). Error
// precedence: package code -> PEOPLE_ACCESS_CHANGED -> inner
// (leave_gate.rs:5-7). Guard writes are read-equivalent-skipped
// (leave_gate PgPurchase posture); PIN-DOUBLE-CURRENT: TS runs
// current() again inside the merges (:96, workforce :51); this wrapper
// runs it once in `check` (people_purchase_controls re-checks in the
// lifecycle merge regardless) — lead parity-tests at land.

/// Retained `loadIamAuthority` live permissions (iam-store),
/// bound by `PgLivePermissions` below over the landed public
/// queued loader; unbound (`None`) in non-disabled modes fails
/// closed `unavailable()` in `check()`.
pub trait LivePermissionsPort: Send + Sync {
    fn live_permissions<'a>(
        &'a self,
        actor: &'a ExplorerActor,
    ) -> ExplorerFuture<'a, Vec<String>>;
}

/// Holding-pool `loadIamAuthority` read (retained
/// people-purchases.ts:47-48): the landed public permission-free
/// queued loader on this pool (registered IAM-authority plan on
/// Holding tables, `createIamAuthority` denials in retained order).
/// `CapturedIamAuthority::default()` skips every step-6 comparison;
/// step 7 skipped (`permission: None`). Returns the effective live
/// list; `check()` intersects it with the verified header
/// permissions. Missing/empty role fails closed `unavailable()`.
pub struct PgLivePermissions {
    pool: DatabasePool,
}

impl PgLivePermissions {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl LivePermissionsPort for PgLivePermissions {
    fn live_permissions<'a>(
        &'a self,
        actor: &'a ExplorerActor,
    ) -> ExplorerFuture<'a, Vec<String>> {
        Box::pin(async move {
            let role = actor
                .role
                .as_deref()
                .filter(|role| !role.is_empty())
                .ok_or_else(unavailable)?;
            let mut connection = self
                .pool
                .raw()
                .acquire()
                .await
                .map_err(|_| unavailable())?;
            let current = require_queued_iam_authority(
                &mut *connection,
                &QueuedIamAuthority {
                    company_id: &actor.company_id,
                    user_id: &actor.user_id,
                    role,
                    session_id: actor.session_id.as_deref(),
                    captured: CapturedIamAuthority::default(),
                    permission: None,
                    scope: None,
                },
                now_ms(),
            )
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })?;
            Ok(current.permissions)
        })
    }
}

pub struct PurchasedPeopleRead {
    pool: DatabasePool,
    catalogue: Arc<CommercialCatalogue>,
    live: Option<Arc<dyn LivePermissionsPort>>,
}

fn permission_required() -> BusinessError {
    // Retained requirePermission (identity-access application/
    // permissions.ts): 403 PERMISSION_REQUIRED before any SQL.
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

fn access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PEOPLE_ACCESS_CHANGED",
        "Choose a current authorized People work role.",
    )
}

impl PurchasedPeopleRead {
    pub fn new(
        pool: DatabasePool,
        catalogue: Arc<CommercialCatalogue>,
        live: Option<Arc<dyn LivePermissionsPort>>,
    ) -> Self {
        Self { pool, catalogue, live }
    }

    /// Legs 1-3 (capability require, current-allowed, live intersect).
    /// Returns (mode, narrowed permissions): header permissions filtered
    /// by live permissions (grantablePermissions has no explorer
    /// consumer; both retained ports read `permissions` only).
    async fn check(
        &self,
        actor: &ExplorerActor,
        capability: &str,
        permission: Option<&str>,
    ) -> Result<(PackageEnforcementMode, Vec<String>), BusinessError> {
        let mode = people_enforcement_mode()?;
        if mode == PackageEnforcementMode::Disabled {
            return Ok((mode, actor.permissions.clone()));
        }
        if let Some(required) = permission {
            if !actor.has(required) {
                return Err(permission_required());
            }
        }
        let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
        let company =
            CompanyId::new(actor.company_id.as_str()).map_err(|_| unavailable())?;
        PgCapabilityDecisionReader::new(company, &mut *connection, &self.catalogue)
            .require(
                capability,
                CapabilityPurpose::History,
                mode,
                TimestampMillis::new(now_ms()),
            )
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })?;
        // Role None binds SQL NULL -> miss -> 403 (fail-closed;
        // people_purchase_controls.rs:67-82).
        let allowed: bool = sqlx::query_scalar(SQL_PEOPLE_CURRENT_ALLOWED_PG)
            .bind(actor.assignment_id.as_str())
            .bind(actor.user_id.as_str())
            .bind(actor.role.as_deref())
            .bind(actor.company_id.as_str())
            .bind(actor.branch_id.as_deref())
            .bind(actor.department_id.as_deref())
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?
            .unwrap_or(false);
        if !allowed {
            return Err(access_changed());
        }
        let live = self.live.as_ref().ok_or_else(unavailable)?;
        let live_permissions = live.live_permissions(actor).await?;
        let narrowed = actor
            .permissions
            .iter()
            .filter(|permission| live_permissions.contains(permission))
            .cloned()
            .collect();
        Ok((mode, narrowed))
    }

    /// Lifecycle arm (adapters/people-lifecycle.ts:332-333): hrView
    /// picks people.lifecycle/people.manage else
    /// foundation.identity/none; purchases merge after inner (always,
    /// disabled included) via the commercial actor entry. The inner
    /// lifecycle port binds purchases None on this path (no double
    /// merge); the wrapper owns the key.
    pub async fn gated_lifecycle(
        &self,
        actor: &ExplorerActor,
        lifecycle: &dyn PeopleLifecycleDataPort,
        inner: &PeopleLifecycleDataActor,
    ) -> Result<Value, BusinessError> {
        let (capability, permission) = if actor.can_manage() {
            ("people.lifecycle", Some("people.manage"))
        } else {
            ("foundation.identity", None)
        };
        let (_mode, narrowed) = self.check(actor, capability, permission).await?;
        let mut narrowed_actor = inner.clone();
        narrowed_actor.permissions = narrowed;
        let mut data = lifecycle.lifecycle_data(&narrowed_actor).await?;
        let controls_actor = PeopleControlsActor {
            assignment_id: Some(actor.assignment_id.clone()),
            user_id: actor.user_id.clone(),
            role: actor.role.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
        };
        let controls = PgPeoplePurchaseControls::with_current_catalogue(self.pool.clone())
            .map_err(|_| unavailable())?;
        let purchases = controls
            .people_purchase_controls(&controls_actor, TimestampMillis::new(now_ms()))
            .await?;
        match data.as_object_mut() {
            Some(object) => {
                object.insert("purchases".to_owned(), purchases);
                Ok(data)
            }
            None => Err(unavailable()),
        }
    }

    /// Person arm (adapters/people-payroll.ts:393): people.directory
    /// capability, no permission arg; workforcePurchase merged iff
    /// non-disabled (workforce-purchases.ts:51 minimal object).
    pub async fn gated_person(
        &self,
        actor: &ExplorerActor,
        person: &dyn PersonDetailPort,
        person_id: &str,
        engagement_id: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let (mode, narrowed) = self.check(actor, "people.directory", None).await?;
        let detail_actor = PersonDetailActor {
            company_id: actor.company_id.clone(),
            user_id: actor.user_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: narrowed,
            enforced: mode == PackageEnforcementMode::Enforced,
        };
        let mut data = person
            .person_detail(&detail_actor, person_id, engagement_id)
            .await?;
        if mode != PackageEnforcementMode::Disabled {
            let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
            let company =
                CompanyId::new(actor.company_id.as_str()).map_err(|_| unavailable())?;
            let access = PgCapabilityDecisionReader::new(
                company,
                &mut *connection,
                &self.catalogue,
            )
            .access(
                "people.workforce",
                mode,
                TimestampMillis::new(now_ms()),
            )
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })?;
            let workforce = json!({
                "newWork": access.new_work,
                "settleExisting": access.settle_existing,
                "history": access.history,
                "revision": access.revision,
            });
            match data.as_object_mut() {
                Some(object) => {
                    object.insert("workforcePurchase".to_owned(), workforce);
                }
                None => return Err(unavailable()),
            }
        }
        Ok(data)
    }
}

/// People-core adapter: lets bind_people_core_ports flip
/// `lifecycle: None` -> `Some(...)` (people_hr_settings_bind.rs:269
/// at fc347cccea) over the file-01 impl. PeopleCoreActor fields:
/// native_r3_people_core/application.rs:103-116; LifecyclePort
/// trait :139-141 (Fake-only impl at HEAD :889). r64e03: `role`
/// passes through (people-core http parses x-erpx-context-role,
/// native_r3_people_core/http.rs:22,277) so the purchases merge
/// inside lifecycle_data keeps the verified role on this path.
pub struct LifecycleCoreAdapter(pub Arc<dyn PeopleLifecycleDataPort>);

impl LifecyclePort for LifecycleCoreAdapter {
    fn lifecycle(&self, actor: &PeopleCoreActor) -> CoreFuture<'_, Value> {
        let actor = PeopleLifecycleDataActor {
            company_id: actor.company_id.clone(),
            user_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            role: actor.role.clone(),
            holding_id: actor.holding_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: actor.permissions.clone(),
        };
        let port = self.0.clone();
        Box::pin(async move { port.lifecycle_data(&actor).await })
    }
}

#[cfg(test)]
mod reporting_issues_tests {
    use super::*;

    fn person(
        id: &str,
        level: Option<i64>,
        manager: Option<&str>,
        position: Option<&str>,
    ) -> Value {
        json!({
            "person_id": id,
            "company_id": "co-1",
            "branch_id": Value::Null,
            "department_id": Value::Null,
            "position_id": position,
            "manager_person_id": manager,
            "level_number": level,
            "status": "active",
            "person_status": "active",
            "start_date": "2026-01-01",
            "end_date": Value::Null,
        })
    }

    fn position(id: &str, is_ceo: i64) -> Value {
        json!({
            "id": id,
            "company_id": "co-1",
            "branch_id": Value::Null,
            "department_id": Value::Null,
            "is_ceo": is_ceo,
            "active": 1,
        })
    }

    fn issues(person: &Value, people: &[Value], positions: &[Value]) -> Vec<String> {
        CanonicalReportingIssues.reporting_issues(person, people, positions, "2026-01-15")
    }

    #[test]
    fn clean_chain_is_empty() {
        let positions = vec![position("pos-ceo", 1), position("pos-staff", 0)];
        let boss = person("p-boss", Some(1), None, Some("pos-ceo"));
        let fin = person("p-fin", Some(3), Some("p-boss"), Some("pos-staff"));
        let people = vec![boss.clone(), fin.clone()];
        assert!(issues(&boss, &people, &positions).is_empty());
        assert!(issues(&fin, &people, &positions).is_empty());
    }

    #[test]
    fn bare_person_keeps_retained_issue_order() {
        let positions = vec![position("pos-staff", 0)];
        let bare = person("p-bare", None, None, None);
        let people = vec![bare.clone()];
        assert_eq!(
            issues(&bare, &people, &positions),
            [
                "Assign one of the six staff levels.",
                "Assign an active position.",
                "Assign a reporting manager."
            ]
        );
    }

    #[test]
    fn zero_level_counts_as_unassigned() {
        let positions = vec![position("pos-ceo", 1), position("pos-staff", 0)];
        let boss = person("p-boss", Some(1), None, Some("pos-ceo"));
        let zero = person("p-zero", Some(0), Some("p-boss"), Some("pos-staff"));
        let people = vec![boss, zero.clone()];
        assert_eq!(
            issues(&zero, &people, &positions),
            [
                "Assign one of the six staff levels.",
                "The reporting manager must have a more senior level."
            ]
        );
    }

    #[test]
    fn ceo_position_requires_level_1() {
        let positions = vec![position("pos-ceo", 1)];
        let wrong = person("p-ceo2", Some(2), None, Some("pos-ceo"));
        let people = vec![wrong.clone()];
        assert_eq!(
            issues(&wrong, &people, &positions),
            ["The CEO must have Level 1."]
        );
    }

    #[test]
    fn equal_level_manager_is_not_more_senior() {
        let positions = vec![position("pos-ceo", 1), position("pos-staff", 0)];
        let boss = person("p-boss", Some(1), None, Some("pos-ceo"));
        let peer = person("p-peer", Some(1), Some("p-boss"), Some("pos-staff"));
        let people = vec![boss, peer.clone()];
        assert_eq!(
            issues(&peer, &people, &positions),
            ["The reporting manager must have a more senior level."]
        );
    }

    #[test]
    fn missing_or_ended_manager_needs_one_active_engagement() {
        let positions = vec![position("pos-ceo", 1), position("pos-staff", 0)];
        let mut boss = person("p-boss", Some(1), None, Some("pos-ceo"));
        let orphan = person("p-or", Some(2), Some("p-ghost"), Some("pos-staff"));
        let people = vec![boss.clone(), orphan.clone()];
        assert_eq!(
            issues(&orphan, &people, &positions),
            ["The reporting manager needs one active engagement in this company."]
        );
        boss["end_date"] = json!("2025-12-31");
        let ended = person("p-jun", Some(3), Some("p-boss"), Some("pos-staff"));
        let people = vec![boss, ended.clone()];
        assert_eq!(
            issues(&ended, &people, &positions),
            ["The reporting manager needs one active engagement in this company."]
        );
    }

    #[test]
    fn circular_pair_stops_with_cycle_issue() {
        let positions = vec![position("pos-ceo", 1), position("pos-staff", 0)];
        let a = person("p-a", Some(2), Some("p-b"), Some("pos-staff"));
        let b = person("p-b", Some(1), Some("p-a"), Some("pos-ceo"));
        let people = vec![a.clone(), b];
        assert!(issues(&a, &people, &positions)
            .contains(&"Correct the circular reporting relationship.".to_owned()));
    }

    #[test]
    fn position_branch_mismatch_is_placement_issue() {
        let mut staff = position("pos-staff", 0);
        staff["branch_id"] = json!("north");
        let positions = vec![position("pos-ceo", 1), staff];
        let boss = person("p-boss", Some(1), None, Some("pos-ceo"));
        let fin = person("p-fin", Some(3), Some("p-boss"), Some("pos-staff"));
        let people = vec![boss, fin.clone()];
        assert_eq!(
            issues(&fin, &people, &positions),
            ["Position does not match staff placement."]
        );
    }

    #[test]
    fn bool_flags_from_column_value_count_as_1_and_truthy() {
        let ceo = json!({
            "id": "pos-ceo", "company_id": "co-1",
            "branch_id": Value::Null, "department_id": Value::Null,
            "is_ceo": true, "active": true,
        });
        let positions = vec![ceo];
        let boss = person("p-boss", Some(1), None, Some("pos-ceo"));
        let people = vec![boss.clone()];
        assert!(issues(&boss, &people, &positions).is_empty());
    }
}
