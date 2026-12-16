//! Pg binding for the native R3 People HR-settings route: the landed
//! `native_r3_hr_settings` HTTP router owns transport, query parsing and
//! envelope; this adapter implements its `HrSettingsDataPort` by running
//! the `application::native_r3_people_hr_settings` assembly over the
//! landed Pg reads. People-owned SQL executes in the landed readers
//! (`PgHrRepository` hr/lane-8 reads, `PgPeopleCoreRead` pay-group
//! options, `PgStaffLevelsRead` levels); cross-owner objects stay ports
//! in [`CrossPorts`], failing closed (`unavailable`) until composition
//! supplies them. Owner-local ports bound here: [`PgTemplates`]
//! (People-owned adopted-templates read), [`PgPurchaseControls`]
//! (Commercial purchase facts behind the retained
//! `peoplePurchaseControls`, actor-bound) and
//! [`PgGatedLeaveAdministration`] (the retained purchase + authority
//! gate from `application::leave_gate` over the ungated
//! [`PgLeaveAdministration`] inner read; composition supplies only the
//! operations authority port). [`PgPeopleHrSettings::bind`] defaults
//! templates and purchase controls to these Pg impls when composition
//! does not override them, defaults `directory_options` to
//! [`PgHrSettingsDirectoryOptions`] (the explorer Pg read), and never
//! binds the gated leave read (it
//! needs the cross-owner authority port). [`PgHrSettingsLifecycle`]
//! serves both lifecycle ports by delegating to the landed explorer
//! `PgPeopleExplorerPorts::lifecycle` read (same retained assembly)
//! and merging the retained `purchases` wrap; without a composition
//! GPO-rules binding it fails closed `unavailable`.

use crate::adapters::native_r3_hr_settings::{
    HrFuture as HrTransportFuture, HrRepositoryPort, HrSettingsDataPort, PgHrRepository,
};
use crate::adapters::native_r3_leave_admin::{LeaveAdminRead, PgLeaveAdminRead};
use crate::adapters::native_r3_people_core::{
    LifecyclePort as CoreLifecyclePort, PeopleCoreActor, PeopleCoreRead, PgPeopleCoreRead,
};
use crate::adapters::native_r3_people_explorer_detail::PgPeopleExplorerPorts;
use crate::adapters::native_r3_staff::{PgStaffLevelsRead, StaffLevelsRead};
use crate::application::leave_gate::{self, PgPurchase};
use crate::application::native_r3_people_explorer_detail::{
    GpoRulesPort, PeopleExplorerPorts as ExplorerPorts,
};
use crate::application::native_r3_people_hr_settings as app;
use crate::domain::leave_gate::GateActor;
use crate::domain::native_r3_people_explorer_detail::PeopleExplorerActor;
use crate::domain::native_r3_people_hr_settings as dom;
use erpx_commercial_server::public::people_purchase_controls::{
    PeopleControlsActor, PgPeoplePurchaseControls, people_enforcement_mode,
};
use erpx_commercial_server::public::purchases::{CommercialCatalogue, current_package_catalogue};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::{Value, json};
use sqlx::Row;
use std::sync::{Arc, OnceLock};

/// Lane-8 list reads return bare row arrays; tolerate the retained
/// `{results: [...]}` wrapper so either landed shape serves the assembly.
fn rows_of(value: Value) -> Vec<Value> {
    match value {
        Value::Array(rows) => rows,
        Value::Object(mut map) => match map.remove("results") {
            Some(Value::Array(rows)) => rows,
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// People-owned repository over the landed Pg readers.
pub struct PgHrSettingsRepository {
    hr: PgHrRepository,
    core: PgPeopleCoreRead,
}

impl PgHrSettingsRepository {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            hr: PgHrRepository::new(pool.clone()),
            core: PgPeopleCoreRead::new(pool),
        }
    }
}

impl app::HrSettingsRepository for PgHrSettingsRepository {
    fn holidays<'a>(&'a self, company_id: &'a str) -> app::HrSettingsFuture<'a, Vec<Value>> {
        self.hr.holidays(company_id)
    }

    fn engagement<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> app::HrSettingsFuture<'a, Value> {
        self.hr
            .engagement(company_id, engagement_id, branch_id, department_id)
    }

    fn assignments<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
    ) -> app::HrSettingsFuture<'a, Vec<Value>> {
        self.hr.assignments(company_id, engagement_id)
    }

    fn policies<'a>(&'a self, company_id: &'a str) -> app::HrSettingsFuture<'a, Vec<Value>> {
        self.hr.policies(company_id)
    }

    fn calendars<'a>(&'a self, company_id: &'a str) -> app::HrSettingsFuture<'a, Vec<Value>> {
        self.hr.calendars(company_id)
    }

    fn eligibility<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
    ) -> app::HrSettingsFuture<'a, Value> {
        self.hr.eligibility(company_id, engagement_id)
    }

    fn affected_people<'a>(
        &'a self,
        company_id: &'a str,
        engagement_ids: &'a [String],
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> app::HrSettingsFuture<'a, Vec<Value>> {
        let fut = self
            .hr
            .affected_people(company_id, engagement_ids, branch_id, department_id);
        Box::pin(async move { fut.await.map(rows_of) })
    }

    fn future_shifts<'a>(
        &'a self,
        company_id: &'a str,
        engagement_ids: &'a [String],
        now_ms: i64,
    ) -> app::HrSettingsFuture<'a, Vec<Value>> {
        let fut = self.hr.future_shifts(company_id, engagement_ids, now_ms);
        Box::pin(async move { fut.await.map(rows_of) })
    }

    fn future_leaves<'a>(
        &'a self,
        company_id: &'a str,
        today: &'a str,
        engagement_ids: &'a [String],
    ) -> app::HrSettingsFuture<'a, Vec<Value>> {
        self.hr.future_leaves(company_id, today, engagement_ids)
    }

    fn current_policies<'a>(
        &'a self,
        company_id: &'a str,
        engagement_ids: &'a [String],
        today: &'a str,
    ) -> app::HrSettingsFuture<'a, Vec<Value>> {
        let fut = self.hr.current_policies(company_id, engagement_ids, today);
        Box::pin(async move { fut.await.map(rows_of) })
    }

    fn engagement_pay_groups<'a>(
        &'a self,
        company_id: &'a str,
        engagement_ids: &'a [String],
    ) -> app::HrSettingsFuture<'a, Vec<Value>> {
        let fut = self.hr.pay_groups(company_id, engagement_ids);
        Box::pin(async move { fut.await.map(rows_of) })
    }

    fn pay_group_options<'a>(
        &'a self,
        company_id: &'a str,
    ) -> app::HrSettingsFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let options = self.core.pay_group_options(company_id).await?;
            let value = serde_json::to_value(options).map_err(|_| dom::unavailable())?;
            Ok(rows_of(value))
        })
    }
}

/// Staff-levels shim over the landed `PgStaffLevelsRead` (company-scoped
/// levels rows behind the retained `staffSettings(actor).levels`).
pub struct PgStaffLevels {
    read: PgStaffLevelsRead,
}

impl PgStaffLevels {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            read: PgStaffLevelsRead::new(pool),
        }
    }
}

impl app::StaffLevelsPort for PgStaffLevels {
    fn levels<'a>(
        &'a self,
        actor: &'a dom::HrSettingsActor,
    ) -> app::HrSettingsFuture<'a, Vec<Value>> {
        let company = actor.company_id.clone();
        Box::pin(async move { self.read.levels(&company).await })
    }
}

/// Ungated leave-administration inner read over `PgLeaveAdminRead`.
/// Composition must wrap this behind the retained purchase + authority
/// gate before the `leave`/`calendars` topics can be gateway-pinned.
pub struct PgLeaveAdministration {
    read: PgLeaveAdminRead,
}

impl PgLeaveAdministration {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            read: PgLeaveAdminRead::new(pool),
        }
    }
}

impl app::LeaveAdministrationPort for PgLeaveAdministration {
    fn administration<'a>(
        &'a self,
        actor: &'a dom::HrSettingsActor,
    ) -> app::HrSettingsFuture<'a, Value> {
        let company = actor.company_id.clone();
        Box::pin(async move { self.read.administration(&company).await })
    }
}

fn shared_catalogue() -> Option<Arc<CommercialCatalogue>> {
    static CATALOGUE: OnceLock<Result<Arc<CommercialCatalogue>, String>> = OnceLock::new();
    CATALOGUE
        .get_or_init(|| {
            current_package_catalogue()
                .map(Arc::new)
                .map_err(|e| e.code.to_owned())
        })
        .as_ref()
        .ok()
        .cloned()
}

fn gate_actor(actor: &dom::HrSettingsActor) -> GateActor {
    GateActor {
        assignment_id: actor.assignment_id.clone(),
        user_id: actor.user_id.clone(),
        role: actor.role.clone(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
    }
}

/// Inner-read shim: the gate's [`leave_gate::InnerPort`] over the
/// ungated [`PgLeaveAdministration`] (company-scoped read only).
struct LeaveInner {
    inner: PgLeaveAdministration,
}

impl leave_gate::InnerPort for LeaveInner {
    fn administration(&self, actor: &GateActor) -> leave_gate::GateFuture<'_, Value> {
        let company = actor.company_id.clone();
        Box::pin(async move { self.inner.read.administration(&company).await })
    }
}

/// Gated leave administration: retained purchase legs (`PgPurchase`,
/// legs 1-2) + operations company authority (leg 3, composition port)
/// + ungated inner read (leg 4), in TS order via
/// [`leave_gate::gated_administration`]. Composition passes this as
/// `CrossPorts::leave_administration` with its authority port
/// (`require_leave_policy` at `leave.policy.manage`); until then the
/// `leave`/`calendars` topics fail closed 503.
pub struct PgGatedLeaveAdministration {
    purchase: Option<PgPurchase>,
    authority: Arc<dyn leave_gate::AuthorityPort>,
    inner: LeaveInner,
}

impl PgGatedLeaveAdministration {
    pub fn new(pool: DatabasePool, authority: Arc<dyn leave_gate::AuthorityPort>) -> Self {
        Self {
            purchase: shared_catalogue().map(|catalogue| PgPurchase::new(pool.clone(), catalogue)),
            authority,
            inner: LeaveInner {
                inner: PgLeaveAdministration::new(pool),
            },
        }
    }
}

impl app::LeaveAdministrationPort for PgGatedLeaveAdministration {
    fn administration<'a>(
        &'a self,
        actor: &'a dom::HrSettingsActor,
    ) -> app::HrSettingsFuture<'a, Value> {
        let gate = gate_actor(actor);
        Box::pin(async move {
            let mode = people_enforcement_mode().map_err(|_| dom::unavailable())?;
            let purchase = self.purchase.as_ref().ok_or_else(dom::unavailable)?;
            leave_gate::gated_administration(
                mode,
                &gate,
                purchase,
                self.authority.as_ref(),
                &self.inner,
            )
            .await
        })
    }
}

fn controls_actor(actor: &dom::HrSettingsActor) -> PeopleControlsActor {
    PeopleControlsActor {
        assignment_id: actor.assignment_id.clone(),
        user_id: actor.user_id.clone(),
        role: actor.role.clone(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
    }
}

/// Retained `peoplePurchaseControls(actor)` over the Commercial Pg
/// reader (actor-bound entry; disabled reads no facts, enforced runs
/// the current-authority read then one shared purchase snapshot).
/// Construction resolves the checked-in catalogue once; on failure the
/// port is absent and the editor branch fails closed.
pub struct PgPurchaseControls {
    reader: PgPeoplePurchaseControls,
}

impl PgPurchaseControls {
    pub fn new(pool: DatabasePool) -> Option<Self> {
        PgPeoplePurchaseControls::with_current_catalogue(pool)
            .ok()
            .map(|reader| Self { reader })
    }
}

impl app::PurchaseControlsPort for PgPurchaseControls {
    fn purchase_controls<'a>(
        &'a self,
        actor: &'a dom::HrSettingsActor,
    ) -> app::HrSettingsFuture<'a, Value> {
        let controls = controls_actor(actor);
        let now = TimestampMillis::new(app::now_ms());
        Box::pin(async move {
            self.reader
                .purchase_controls_for_actor(&controls, now)
                .await
        })
    }
}

/// Retained `people_payroll_rd_holding_templates_adopted` plan
/// (`$n` renumbering of the TS `?` binds `[companyId, holdingId]`),
/// explicit columns instead of `t.*`.
pub const SQL_HOLDING_TEMPLATES_ADOPTED_PG: &str = "SELECT t.id,t.name,t.version,t.definition::text definition_text,a.template_version adopted_version FROM people_holding_templates t LEFT JOIN people_template_adoptions a ON a.template_id=t.id AND a.company_id=$1 WHERE t.holding_id=$2 ORDER BY t.name";

fn holding_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "HOLDING_REQUIRED",
        "Choose a Company within a Holding.",
    )
}

fn template_holding<'a>(actor: &'a dom::HrSettingsActor) -> Result<&'a str, BusinessError> {
    actor.holding_id.as_deref().ok_or_else(holding_required)
}

fn parse_definition(text: Option<String>) -> Result<Value, BusinessError> {
    match text {
        None => Ok(Value::Null),
        Some(text) => serde_json::from_str(&text).map_err(|_| dom::unavailable()),
    }
}

/// Retained `peopleTemplatesData(actor)` holding object over the
/// People-owned adopted-templates read. A missing holding id is the
/// retained 403 `HOLDING_REQUIRED` (the landed transport carries no
/// holding id today, so PDA reads fail closed with that code until
/// composition supplies one); `definition` JSON text parses exactly
/// as the TS `parseDefinition` step, malformed text fails closed 503
/// where TS would throw.
pub struct PgTemplates {
    pool: DatabasePool,
}

impl PgTemplates {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl app::TemplatesPort for PgTemplates {
    fn templates<'a>(
        &'a self,
        actor: &'a dom::HrSettingsActor,
    ) -> app::HrSettingsFuture<'a, Value> {
        let holding = template_holding(actor).map(str::to_owned);
        let company = actor.company_id.clone();
        let can_publish = actor.has("iam.roles.manage");
        let can_adopt = actor.has("organization.manage");
        Box::pin(async move {
            let holding = holding?;
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_HOLDING_TEMPLATES_ADOPTED_PG))
                .bind(&company)
                .bind(&holding)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| dom::unavailable())?;
            let mut templates = Vec::with_capacity(rows.len());
            for row in &rows {
                let definition: Option<String> = row
                    .try_get("definition_text")
                    .map_err(|_| dom::unavailable())?;
                let adopted: Option<i64> = row
                    .try_get("adopted_version")
                    .map_err(|_| dom::unavailable())?;
                templates.push(json!({
                    "id": row.try_get::<String, _>("id").map_err(|_| dom::unavailable())?,
                    "name": row.try_get::<String, _>("name").map_err(|_| dom::unavailable())?,
                    "version": row.try_get::<i64, _>("version").map_err(|_| dom::unavailable())?,
                    "definition": parse_definition(definition)?,
                    "adoptedVersion": adopted,
                }));
            }
            Ok(json!({
                "templates": templates,
                "canPublish": can_publish,
                "canAdopt": can_adopt,
            }))
        })
    }
}

/// Explorer Pg failures keep the hr-settings envelope code: only the
/// explorer unavailable code is remapped; business errors pass through.
fn map_explorer_error(error: BusinessError) -> BusinessError {
    if error.code == "PEOPLE_PAYROLL_EXPLORER_DETAIL_UNAVAILABLE" {
        dom::unavailable()
    } else {
        error
    }
}

fn explorer_actor(actor: &dom::HrSettingsActor) -> PeopleExplorerActor {
    PeopleExplorerActor {
        holding_id: actor.holding_id.clone().unwrap_or_default(),
        scope_holding_id: actor.holding_id.clone(),
        scope_company_id: Some(actor.company_id.clone()),
        company_id: actor.company_id.clone(),
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone().unwrap_or_default(),
        role: actor.role.clone(),
        assignment_scope: None,
        permissions: actor.permissions.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
    }
}

fn hr_actor(actor: &PeopleCoreActor) -> dom::HrSettingsActor {
    dom::HrSettingsActor {
        company_id: actor.company_id.clone(),
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        holding_id: actor.holding_id.clone(),
        role: actor.role.clone(),
        permissions: actor.permissions.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
    }
}

/// Retained `peopleLifecycleData(actor)` over the landed explorer Pg
/// read (positions+GPO decoration, packages, cases, tasks, settings,
/// roster with preparation/GPO delivery derivation, GPO accounts/jobs,
/// managers, nodes, clearance owners), plus the retained adapters
/// `purchases` wrap (`peoplePurchaseControls`). The readable gate and
/// the absent-GPO fail-closed posture are the explorer read's own.
/// `new` binds no GPO rules (composition supplies them via
/// `with_gpo_rules`/`with_bindings`); purchases default to
/// [`PgPurchaseControls`] and stay absent only when its catalogue
/// cannot resolve (the editor branch then fails closed at its own
/// purchases port, as before).
pub struct PgHrSettingsLifecycle {
    inner: PgPeopleExplorerPorts,
    purchases: Option<Arc<dyn app::PurchaseControlsPort>>,
}

impl PgHrSettingsLifecycle {
    pub fn new(pool: DatabasePool) -> Self {
        Self::with_bindings(
            pool.clone(),
            None,
            PgPurchaseControls::new(pool)
                .map(|controls| Arc::new(controls) as Arc<dyn app::PurchaseControlsPort>),
        )
    }

    pub fn with_gpo_rules(pool: DatabasePool, gpo_rules: Arc<dyn GpoRulesPort>) -> Self {
        Self::with_bindings(
            pool.clone(),
            Some(gpo_rules),
            PgPurchaseControls::new(pool)
                .map(|controls| Arc::new(controls) as Arc<dyn app::PurchaseControlsPort>),
        )
    }

    pub fn with_bindings(
        pool: DatabasePool,
        gpo_rules: Option<Arc<dyn GpoRulesPort>>,
        purchases: Option<Arc<dyn app::PurchaseControlsPort>>,
    ) -> Self {
        Self {
            inner: PgPeopleExplorerPorts::with_person_bindings(pool, None, gpo_rules),
            purchases,
        }
    }

    async fn load(&self, actor: &dom::HrSettingsActor) -> Result<Value, BusinessError> {
        let converted = explorer_actor(actor);
        let mut data = self
            .inner
            .lifecycle(&converted)
            .await
            .map_err(map_explorer_error)?;
        if let Some(purchases) = &self.purchases {
            let controls = purchases.purchase_controls(actor).await?;
            match data.as_object_mut() {
                Some(object) => {
                    object.insert("purchases".into(), controls);
                }
                None => return Err(dom::unavailable()),
            }
        }
        Ok(data)
    }
}

impl app::LifecyclePort for PgHrSettingsLifecycle {
    fn lifecycle<'a>(
        &'a self,
        actor: &'a dom::HrSettingsActor,
    ) -> app::HrSettingsFuture<'a, Value> {
        Box::pin(async move { self.load(actor).await })
    }
}

impl CoreLifecyclePort for PgHrSettingsLifecycle {
    fn lifecycle(
        &self,
        actor: &PeopleCoreActor,
    ) -> crate::adapters::native_r3_people_core::CoreFuture<'_, Value> {
        let actor = hr_actor(actor);
        Box::pin(async move { self.load(&actor).await })
    }
}

/// Retained `directoryOptions(actor)` editor nodes over the landed
/// explorer Pg read (same retained `people_directory_nodes` plan and
/// company/branch/department binds as the explorer `editorNodes`
/// branch; returns the bare node row array, as the retained
/// application does). [`PgPeopleHrSettings::bind`] defaults to this
/// impl; composition may override with the Organization port.
pub struct PgHrSettingsDirectoryOptions {
    inner: PgPeopleExplorerPorts,
}

impl PgHrSettingsDirectoryOptions {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            inner: PgPeopleExplorerPorts::new(pool),
        }
    }
}

impl app::DirectoryOptionsPort for PgHrSettingsDirectoryOptions {
    fn options<'a>(&'a self, actor: &'a dom::HrSettingsActor) -> app::HrSettingsFuture<'a, Value> {
        let converted = explorer_actor(actor);
        Box::pin(async move {
            self.inner
                .directory_options(&converted)
                .await
                .map_err(map_explorer_error)
        })
    }
}

/// Cross-owner ports composition supplies per Holding. Every field is
/// optional; a branch needing a missing port fails closed.
#[derive(Default)]
pub struct CrossPorts {
    pub company_authority: Option<Arc<dyn app::CompanyAuthorityPort>>,
    pub leave_defaults: Option<Arc<dyn app::LeaveDefaultsPort>>,
    pub leave_administration: Option<Arc<dyn app::LeaveAdministrationPort>>,
    pub organization: Option<Arc<dyn app::OrganizationPort>>,
    pub templates: Option<Arc<dyn app::TemplatesPort>>,
    pub lifecycle: Option<Arc<dyn app::LifecyclePort>>,
    pub iam: Option<Arc<dyn app::IamPort>>,
    pub directory_options: Option<Arc<dyn app::DirectoryOptionsPort>>,
    pub staff_settings: Option<Arc<dyn app::StaffSettingsPort>>,
    pub purchase_controls: Option<Arc<dyn app::PurchaseControlsPort>>,
}

/// `HrSettingsDataPort` for the landed `native_r3_hr_settings` router.
/// `bind` wires the People-owned Pg reads (repository + staff levels),
/// defaults `templates` to [`PgTemplates`] and `purchase_controls` to
/// [`PgPurchaseControls`] when composition does not override them (both
/// catalogue/DB failures leave the port absent, failing closed),
/// defaults `lifecycle` to [`PgHrSettingsLifecycle::new`] (fail-closed
/// `unavailable` until composition binds GPO rules), defaults
/// `directory_options` to [`PgHrSettingsDirectoryOptions`], and leaves
/// the remaining cross-owner ports to composition.
pub struct PgPeopleHrSettings {
    ports: app::HrSettingsPorts,
}

impl PgPeopleHrSettings {
    pub fn bind(pool: DatabasePool, cross: CrossPorts) -> Self {
        let templates = cross
            .templates
            .unwrap_or_else(|| Arc::new(PgTemplates::new(pool.clone())));
        let purchase_controls: Option<Arc<dyn app::PurchaseControlsPort>> =
            cross.purchase_controls.or_else(|| {
                PgPurchaseControls::new(pool.clone())
                    .map(|controls| Arc::new(controls) as Arc<dyn app::PurchaseControlsPort>)
            });
        let lifecycle = cross.lifecycle.unwrap_or_else(|| {
            Arc::new(PgHrSettingsLifecycle::new(pool.clone())) as Arc<dyn app::LifecyclePort>
        });
        let directory_options: Arc<dyn app::DirectoryOptionsPort> = cross
            .directory_options
            .unwrap_or_else(|| Arc::new(PgHrSettingsDirectoryOptions::new(pool.clone())));
        Self {
            ports: app::HrSettingsPorts {
                repository: Arc::new(PgHrSettingsRepository::new(pool.clone())),
                staff_levels: Some(Arc::new(PgStaffLevels::new(pool))),
                company_authority: cross.company_authority,
                leave_defaults: cross.leave_defaults,
                leave_administration: cross.leave_administration,
                organization: cross.organization,
                templates: Some(templates),
                lifecycle: Some(lifecycle),
                iam: cross.iam,
                directory_options: Some(directory_options),
                staff_settings: cross.staff_settings,
                purchase_controls,
            },
        }
    }

    /// Assembly ports, for direct callers (presenter replacement reads).
    pub fn ports(&self) -> &app::HrSettingsPorts {
        &self.ports
    }
}

fn convert_actor(actor: &crate::adapters::native_r3_hr_settings::HrActor) -> dom::HrSettingsActor {
    dom::HrSettingsActor {
        company_id: actor.company_id.clone(),
        user_id: actor.user_id.clone(),
        assignment_id: Some(actor.assignment_id.clone()),
        holding_id: None,
        role: None,
        permissions: actor.permissions.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
    }
}

fn convert_query(query: &crate::adapters::native_r3_hr_settings::HrQuery) -> dom::HrQuery {
    use crate::adapters::native_r3_hr_settings::HrQuery as Transport;
    match query {
        Transport::Topics => dom::HrQuery::Topics,
        Transport::Topic(topic) => dom::HrQuery::Topic(topic.clone()),
        Transport::Editor => dom::HrQuery::Editor,
        Transport::Engagement(id) => dom::HrQuery::Engagement(id.clone()),
        Transport::Position(id) => dom::HrQuery::Position(id.clone()),
        Transport::Impact(ids) => dom::HrQuery::Impact(ids.clone()),
    }
}

impl HrSettingsDataPort for PgPeopleHrSettings {
    fn data<'a>(
        &'a self,
        actor: &'a crate::adapters::native_r3_hr_settings::HrActor,
        query: &'a crate::adapters::native_r3_hr_settings::HrQuery,
    ) -> HrTransportFuture<'a, Value> {
        let actor = convert_actor(actor);
        let query = convert_query(query);
        let ports = &self.ports;
        Box::pin(async move { app::hr_settings_data(ports, &actor, &query, app::now_ms()).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rows_of_unwraps_lane8_shapes() {
        assert_eq!(rows_of(json!([{"a": 1}])), vec![json!({"a": 1})]);
        assert_eq!(
            rows_of(json!({"results": [{"a": 1}]})),
            vec![json!({"a": 1})]
        );
        assert!(rows_of(json!({"other": []})).is_empty());
        assert!(rows_of(Value::Null).is_empty());
    }

    #[test]
    fn controls_and_gate_actors_convert_field_for_field() {
        let actor = dom::HrSettingsActor {
            company_id: "acme-co".into(),
            user_id: "u-1".into(),
            assignment_id: Some("a-1".into()),
            holding_id: Some("h-1".into()),
            role: Some("hr-admin".into()),
            permissions: vec!["people.manage".into()],
            branch_id: Some("b-1".into()),
            department_id: None,
        };
        let controls = controls_actor(&actor);
        assert_eq!(controls.assignment_id.as_deref(), Some("a-1"));
        assert_eq!(controls.role.as_deref(), Some("hr-admin"));
        assert_eq!(controls.branch_id.as_deref(), Some("b-1"));
        assert_eq!(controls.department_id, None);
        let gate = gate_actor(&actor);
        assert_eq!(gate.assignment_id.as_deref(), Some("a-1"));
        assert_eq!(gate.company_id, "acme-co");
        assert_eq!(template_holding(&actor).unwrap(), "h-1");
        let no_holding = dom::HrSettingsActor {
            holding_id: None,
            ..actor.clone()
        };
        let error = template_holding(&no_holding).unwrap_err();
        assert_eq!(error.code, "HOLDING_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(
            parse_definition(Some("{\"a\":1}".into())).unwrap(),
            json!({"a": 1})
        );
        assert_eq!(parse_definition(None).unwrap(), Value::Null);
        assert!(parse_definition(Some("not json".into())).is_err());
        assert!(SQL_HOLDING_TEMPLATES_ADOPTED_PG.contains("company_id=$1"));
        assert!(SQL_HOLDING_TEMPLATES_ADOPTED_PG.contains("holding_id=$2"));
        assert!(!SQL_HOLDING_TEMPLATES_ADOPTED_PG.contains('?'));
    }

    #[test]
    fn transport_types_convert_field_for_field() {
        let actor = crate::adapters::native_r3_hr_settings::HrActor {
            company_id: "acme-co".into(),
            user_id: "u-1".into(),
            assignment_id: "a-1".into(),
            permissions: vec!["people.manage".into()],
            branch_id: Some("b-1".into()),
            department_id: None,
        };
        let converted = convert_actor(&actor);
        assert_eq!(converted.company_id, "acme-co");
        assert_eq!(converted.assignment_id.as_deref(), Some("a-1"));
        assert_eq!(converted.branch_id.as_deref(), Some("b-1"));
        assert_eq!(
            convert_query(&crate::adapters::native_r3_hr_settings::HrQuery::Impact(
                vec!["e-1".into()],
            )),
            dom::HrQuery::Impact(vec!["e-1".into()])
        );
    }

    #[test]
    fn lifecycle_actors_convert_field_for_field() {
        let actor = dom::HrSettingsActor {
            company_id: "acme-co".into(),
            user_id: "u-1".into(),
            assignment_id: Some("a-1".into()),
            holding_id: Some("h-1".into()),
            role: Some("hr-admin".into()),
            permissions: vec!["people.manage".into()],
            branch_id: Some("b-1".into()),
            department_id: None,
        };
        let converted = explorer_actor(&actor);
        assert_eq!(converted.holding_id, "h-1");
        assert_eq!(converted.scope_holding_id.as_deref(), Some("h-1"));
        assert_eq!(converted.scope_company_id.as_deref(), Some("acme-co"));
        assert_eq!(converted.company_id, "acme-co");
        assert_eq!(converted.user_id, "u-1");
        assert_eq!(converted.assignment_id, "a-1");
        assert_eq!(converted.role.as_deref(), Some("hr-admin"));
        assert_eq!(converted.permissions, vec!["people.manage".to_owned()]);
        assert_eq!(converted.branch_id.as_deref(), Some("b-1"));
        assert_eq!(converted.department_id, None);
        let bare = explorer_actor(&dom::HrSettingsActor::default());
        assert_eq!(bare.holding_id, "");
        assert_eq!(bare.assignment_id, "");
        let core = PeopleCoreActor {
            company_id: "acme-co".into(),
            user_id: "u-1".into(),
            assignment_id: Some("a-1".into()),
            role: Some("hr-admin".into()),
            branch_id: Some("b-1".into()),
            department_id: Some("d-1".into()),
            holding_id: Some("h-1".into()),
            permissions: vec!["iam.read".into()],
            session_id: Some("s-1".into()),
        };
        let converted = hr_actor(&core);
        assert_eq!(converted.company_id, "acme-co");
        assert_eq!(converted.assignment_id.as_deref(), Some("a-1"));
        assert_eq!(converted.holding_id.as_deref(), Some("h-1"));
        assert_eq!(converted.role.as_deref(), Some("hr-admin"));
        assert_eq!(converted.branch_id.as_deref(), Some("b-1"));
        assert_eq!(converted.department_id.as_deref(), Some("d-1"));
        assert_eq!(converted.permissions, vec!["iam.read".to_owned()]);
    }

    #[tokio::test]
    async fn bind_defaults_directory_options_and_leaves_cross_owner_ports_unbound() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let pool = connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://127.0.0.1:1/erpx_test").unwrap(),
            PoolLimits::default(),
        )
        .unwrap();
        let bound = PgPeopleHrSettings::bind(pool, CrossPorts::default());
        let ports = bound.ports();
        // Owner-local default: present without composition. Cross-owner
        // legs stay absent and fail closed (editor branch 503s on the
        // staff/organization ports, never a fabricated payload).
        assert!(ports.directory_options.is_some());
        assert!(ports.staff_settings.is_none());
        assert!(ports.organization.is_none());
        assert!(ports.company_authority.is_none());
        // The default reaches the Pg read: a lazy pool that cannot
        // connect maps to the retained unavailable code, not a panic
        // or an empty success.
        let actor = dom::HrSettingsActor {
            company_id: "acme-co".into(),
            ..dom::HrSettingsActor::default()
        };
        let error = ports
            .directory_options
            .as_ref()
            .unwrap()
            .options(&actor)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PEOPLE_PAYROLL_HR_SETTINGS_UNAVAILABLE");
    }
}
