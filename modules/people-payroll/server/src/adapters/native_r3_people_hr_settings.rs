//! Pg binding for the native R3 People HR-settings route: the landed
//! `native_r3_hr_settings` HTTP router owns transport, query parsing and
//! envelope; this adapter implements its `HrSettingsDataPort` by running
//! the `application::native_r3_people_hr_settings` assembly over the
//! landed Pg reads. People-owned SQL executes in the landed readers
//! (`PgHrRepository` hr/lane-8 reads, `PgPeopleCoreRead` pay-group
//! options, `PgStaffLevelsRead` levels); cross-owner objects stay ports
//! in [`CrossPorts`], failing closed (`unavailable`) until composition
//! supplies them. The ungated leave-administration inner read is exposed
//! as [`PgLeaveAdministration`] for composition to wrap behind the
//! retained purchase + company-authority gate (`application::leave_gate`);
//! [`PgPeopleHrSettings::bind`] deliberately leaves it unbound.

use crate::adapters::native_r3_hr_settings::{
    HrFuture as HrTransportFuture, HrRepositoryPort, HrSettingsDataPort, PgHrRepository,
};
use crate::adapters::native_r3_leave_admin::{LeaveAdminRead, PgLeaveAdminRead};
use crate::adapters::native_r3_people_core::{PeopleCoreRead, PgPeopleCoreRead};
use crate::adapters::native_r3_staff::{PgStaffLevelsRead, StaffLevelsRead};
use crate::application::native_r3_people_hr_settings as app;
use crate::domain::native_r3_people_hr_settings as dom;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use serde_json::Value;
use std::sync::Arc;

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
/// `bind` wires the People-owned Pg reads (repository + staff levels)
/// and leaves cross-owner ports to composition.
pub struct PgPeopleHrSettings {
    ports: app::HrSettingsPorts,
}

impl PgPeopleHrSettings {
    pub fn bind(pool: DatabasePool, cross: CrossPorts) -> Self {
        Self {
            ports: app::HrSettingsPorts {
                repository: Arc::new(PgHrSettingsRepository::new(pool.clone())),
                staff_levels: Some(Arc::new(PgStaffLevels::new(pool))),
                company_authority: cross.company_authority,
                leave_defaults: cross.leave_defaults,
                leave_administration: cross.leave_administration,
                organization: cross.organization,
                templates: cross.templates,
                lifecycle: cross.lifecycle,
                iam: cross.iam,
                directory_options: cross.directory_options,
                staff_settings: cross.staff_settings,
                purchase_controls: cross.purchase_controls,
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
}
