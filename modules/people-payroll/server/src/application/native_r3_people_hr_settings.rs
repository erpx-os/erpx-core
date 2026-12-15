//! Branch assembly for `GET .../people/hr-settings`, function-for-function
//! over the retained `application/people-hr-settings.ts`
//! (`peopleHrSettingsData`, `peopleWorkingTimeData`,
//! `peoplePositionWorkingTimeData`, `peopleNewPersonData`,
//! `peopleMoveWorkImpact`) plus the retained adapters merge
//! (`peoplePurchaseControls` into the editor payload). No SQL lives here:
//! the People-owned repository reads execute in `adapters` over the landed
//! Pg reads; cross-owner objects (company authority, staff settings,
//! organization defaults/overview, leave administration, IAM overview,
//! directory options, templates, lifecycle, purchase controls) are ports
//! composition supplies. A missing required port fails closed with
//! `unavailable`, never a TS fallback. Error precedence mirrors TS:
//! `fullCompany` first for topics, then per-branch `need`, then ports.

use crate::domain::native_r3_people_hr_settings::{
    HrQuery, HrSettingsActor, bangkok_today, engagement_not_found, engagement_not_found_impact,
    full_company, normalize_workweek, position_not_found, require_permissions, unavailable,
    visible_topics,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Map, Value, json};
use std::{future::Future, pin::Pin, sync::Arc};

pub type HrSettingsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// People-owned repository reads behind the retained `PeopleHrRepository`.
/// Row collections return retained row objects; `engagement` and
/// `eligibility` return the retained row object or `null`. List reads
/// return bare row arrays (adapters unwrap the lane-8 `{results}` shape).
pub trait HrSettingsRepository: Send + Sync {
    fn holidays<'a>(&'a self, company_id: &'a str) -> HrSettingsFuture<'a, Vec<Value>>;
    fn engagement<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> HrSettingsFuture<'a, Value>;
    fn assignments<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
    ) -> HrSettingsFuture<'a, Vec<Value>>;
    fn policies<'a>(&'a self, company_id: &'a str) -> HrSettingsFuture<'a, Vec<Value>>;
    fn calendars<'a>(&'a self, company_id: &'a str) -> HrSettingsFuture<'a, Vec<Value>>;
    fn eligibility<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
    ) -> HrSettingsFuture<'a, Value>;
    fn affected_people<'a>(
        &'a self,
        company_id: &'a str,
        engagement_ids: &'a [String],
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> HrSettingsFuture<'a, Vec<Value>>;
    fn future_shifts<'a>(
        &'a self,
        company_id: &'a str,
        engagement_ids: &'a [String],
        now_ms: i64,
    ) -> HrSettingsFuture<'a, Vec<Value>>;
    fn future_leaves<'a>(
        &'a self,
        company_id: &'a str,
        today: &'a str,
        engagement_ids: &'a [String],
    ) -> HrSettingsFuture<'a, Vec<Value>>;
    fn current_policies<'a>(
        &'a self,
        company_id: &'a str,
        engagement_ids: &'a [String],
        today: &'a str,
    ) -> HrSettingsFuture<'a, Vec<Value>>;
    fn engagement_pay_groups<'a>(
        &'a self,
        company_id: &'a str,
        engagement_ids: &'a [String],
    ) -> HrSettingsFuture<'a, Vec<Value>>;
    /// Retained `nativePayGroups(actor)` pay-group options for the
    /// `pay-groups` topic.
    fn pay_group_options<'a>(&'a self, company_id: &'a str) -> HrSettingsFuture<'a, Vec<Value>>;
}

/// Operations `requireCompanyAuthority` behind the `levels` topic. Denial
/// surfaces from the port as 403 `COMPANY_AUTHORITY_REQUIRED`.
pub trait CompanyAuthorityPort: Send + Sync {
    fn require_company_authority<'a>(
        &'a self,
        actor: &'a HrSettingsActor,
    ) -> HrSettingsFuture<'a, ()>;
}

/// Retained `staffSettings(actor).levels` rows.
pub trait StaffLevelsPort: Send + Sync {
    fn levels<'a>(&'a self, actor: &'a HrSettingsActor) -> HrSettingsFuture<'a, Vec<Value>>;
}

/// Organization `defaultCatalog(actor).leave` for the `levels` topic.
pub trait LeaveDefaultsPort: Send + Sync {
    fn leave_defaults<'a>(&'a self, actor: &'a HrSettingsActor) -> HrSettingsFuture<'a, Value>;
}

/// Retained gated `leaveAdministration(actor)` object for `leave` /
/// `calendars` topics. The application names no permission here; the
/// purchase + authority gates live behind this port, as in TS.
pub trait LeaveAdministrationPort: Send + Sync {
    fn administration<'a>(&'a self, actor: &'a HrSettingsActor) -> HrSettingsFuture<'a, Value>;
}

/// Organization overview object (`templates`, `nodes`, `positions`).
pub trait OrganizationPort: Send + Sync {
    fn overview<'a>(&'a self, actor: &'a HrSettingsActor) -> HrSettingsFuture<'a, Value>;
}

/// Retained `peopleTemplatesData(actor)` holding result.
pub trait TemplatesPort: Send + Sync {
    fn templates<'a>(&'a self, actor: &'a HrSettingsActor) -> HrSettingsFuture<'a, Value>;
}

/// Retained `peopleLifecycleData(actor)` result; the branch reads `settings`.
pub trait LifecyclePort: Send + Sync {
    fn lifecycle<'a>(&'a self, actor: &'a HrSettingsActor) -> HrSettingsFuture<'a, Value>;
}

/// Retained `iamOverview(actor)` object (`users`, `assignments`, `roles`).
pub trait IamPort: Send + Sync {
    fn overview<'a>(&'a self, actor: &'a HrSettingsActor) -> HrSettingsFuture<'a, Value>;
}

/// Retained `directoryOptions(actor)` editor nodes.
pub trait DirectoryOptionsPort: Send + Sync {
    fn options<'a>(&'a self, actor: &'a HrSettingsActor) -> HrSettingsFuture<'a, Value>;
}

/// Retained full `staffSettings(actor)` object behind the editor branch.
pub trait StaffSettingsPort: Send + Sync {
    fn staff_settings<'a>(&'a self, actor: &'a HrSettingsActor) -> HrSettingsFuture<'a, Value>;
}

/// Retained `peoplePurchaseControls(actor)` merged into the editor branch
/// by the adapters layer. Required, as in TS: a missing port fails closed.
pub trait PurchaseControlsPort: Send + Sync {
    fn purchase_controls<'a>(&'a self, actor: &'a HrSettingsActor) -> HrSettingsFuture<'a, Value>;
}

/// All ports one HR-settings dispatch needs. Cross-owner fields are
/// optional so composition can fail closed per branch (`unavailable`)
/// until each owner port is supplied; the repository is always required.
pub struct HrSettingsPorts {
    pub repository: Arc<dyn HrSettingsRepository>,
    pub company_authority: Option<Arc<dyn CompanyAuthorityPort>>,
    pub staff_levels: Option<Arc<dyn StaffLevelsPort>>,
    pub leave_defaults: Option<Arc<dyn LeaveDefaultsPort>>,
    pub leave_administration: Option<Arc<dyn LeaveAdministrationPort>>,
    pub organization: Option<Arc<dyn OrganizationPort>>,
    pub templates: Option<Arc<dyn TemplatesPort>>,
    pub lifecycle: Option<Arc<dyn LifecyclePort>>,
    pub iam: Option<Arc<dyn IamPort>>,
    pub directory_options: Option<Arc<dyn DirectoryOptionsPort>>,
    pub staff_settings: Option<Arc<dyn StaffSettingsPort>>,
    pub purchase_controls: Option<Arc<dyn PurchaseControlsPort>>,
}

fn need<T: ?Sized>(port: &Option<Arc<T>>) -> Result<&Arc<T>, BusinessError> {
    port.as_ref().ok_or_else(unavailable)
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// IAM lifecycle owners: users with an active holding assignment whose
/// role includes `iam.directory.manage`, projected to `{id, name}` in
/// overview order (retained `lifecycle` branch filter).
fn lifecycle_owners(iam: &Value) -> Vec<Value> {
    let Some(users) = iam.get("users").and_then(Value::as_array) else {
        return Vec::new();
    };
    let assignments = iam
        .get("assignments")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let roles = iam
        .get("roles")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let managing = |role_id: &Value| {
        roles.iter().any(|role| {
            role.get("id") == Some(role_id)
                && role
                    .get("permissions")
                    .and_then(Value::as_array)
                    .is_some_and(|ps| ps.iter().any(|p| p == "iam.directory.manage"))
        })
    };
    users
        .iter()
        .filter(|user| {
            let Some(id) = user.get("id") else {
                return false;
            };
            assignments.iter().any(|a| {
                a.get("user_id") == Some(id)
                    && a.get("active") == Some(&json!(true))
                    && a.get("scope_kind").and_then(Value::as_str) == Some("holding")
                    && a.get("role").is_some_and(managing)
            })
        })
        .filter_map(|user| Some(json!({"id": user.get("id")?, "name": user.get("name")?})))
        .collect()
}

/// Retained `peopleHrSettingsData(actor, topic?)`.
pub async fn people_hr_settings_data(
    ports: &HrSettingsPorts,
    actor: &HrSettingsActor,
    topic: Option<&str>,
) -> Result<Value, BusinessError> {
    full_company(actor)?;
    let Some(topic) = topic else {
        return Ok(json!({"topics": visible_topics(actor)}));
    };
    let company = actor.company_id.as_str();
    match topic {
        "levels" => {
            require_permissions(actor, &["people.manage", "organization.manage"])?;
            need(&ports.company_authority)?
                .require_company_authority(actor)
                .await?;
            let levels = need(&ports.staff_levels)?.levels(actor).await?;
            let defaults = need(&ports.leave_defaults)?.leave_defaults(actor).await?;
            Ok(json!({"topic": "levels", "levels": levels, "defaults": defaults}))
        }
        "leave" | "calendars" => {
            let data = need(&ports.leave_administration)?
                .administration(actor)
                .await?;
            let holidays = ports.repository.holidays(company).await?;
            let mut object = match data {
                Value::Object(map) => map,
                _ => return Err(unavailable()),
            };
            object.insert("topic".into(), json!(topic));
            object.insert("holidays".into(), json!(holidays));
            Ok(Value::Object(object))
        }
        "pay-groups" => {
            let groups = ports.repository.pay_group_options(company).await?;
            Ok(json!({
                "topic": "pay-groups",
                "groups": groups,
                "canManage": actor.has("payroll.prepare"),
            }))
        }
        "templates" => {
            require_permissions(actor, &["people.manage", "organization.manage"])?;
            let organization = need(&ports.organization)?.overview(actor).await?;
            let holding = need(&ports.templates)?.templates(actor).await?;
            Ok(json!({
                "topic": "templates",
                "templates": organization.get("templates").cloned().unwrap_or(Value::Null),
                "nodes": organization.get("nodes").cloned().unwrap_or(Value::Null),
                "holding": holding,
            }))
        }
        "lifecycle" => {
            require_permissions(actor, &["people.manage", "organization.manage"])?;
            let lifecycle = need(&ports.lifecycle)?.lifecycle(actor).await?;
            let owners = if actor.has("iam.read") {
                let iam = need(&ports.iam)?.overview(actor).await?;
                lifecycle_owners(&iam)
            } else {
                Vec::new()
            };
            Ok(json!({
                "topic": "lifecycle",
                "settings": lifecycle.get("settings").cloned().unwrap_or(Value::Null),
                "owners": owners,
            }))
        }
        _ => Err(crate::domain::native_r3_people_hr_settings::invalid_hr_setting()),
    }
}

/// Retained `peopleWorkingTimeData(actor, engagementId)`.
pub async fn people_working_time_data(
    ports: &HrSettingsPorts,
    actor: &HrSettingsActor,
    engagement_id: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    require_permissions(actor, &["people.manage"])?;
    let company = actor.company_id.as_str();
    let engagement = ports
        .repository
        .engagement(
            company,
            engagement_id,
            actor.branch_id.as_deref(),
            actor.department_id.as_deref(),
        )
        .await?;
    if engagement.is_null() {
        return Err(engagement_not_found());
    }
    let assignments = ports.repository.assignments(company, engagement_id).await?;
    let policies = ports.repository.policies(company).await?;
    let calendars = ports.repository.calendars(company).await?;
    let eligibility = ports.repository.eligibility(company, engagement_id).await?;
    let assignments = assignments
        .into_iter()
        .map(|row| {
            let mut row = match row {
                Value::Object(map) => map,
                other => return Ok(other),
            };
            if let Some(raw) = row.get("workweek_json").cloned() {
                let decoded = normalize_workweek(&raw)?;
                row.insert("workweek_json".into(), decoded);
            }
            Ok(Value::Object(row))
        })
        .collect::<Result<Vec<Value>, BusinessError>>()?;
    Ok(json!({
        "assignments": assignments,
        "policies": policies,
        "calendars": calendars,
        "eligibility": eligibility,
        "canManage": actor.branch_id.is_none()
            && actor.department_id.is_none()
            && actor.has("leave.policy.manage"),
        "asOf": bangkok_today(now),
    }))
}

/// Retained `peoplePositionWorkingTimeData(actor, positionId)`.
pub async fn people_position_working_time_data(
    ports: &HrSettingsPorts,
    actor: &HrSettingsActor,
    position_id: &str,
) -> Result<Value, BusinessError> {
    require_permissions(actor, &["people.manage", "organization.manage"])?;
    let organization = need(&ports.organization)?.overview(actor).await?;
    let position = organization
        .get("positions")
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(position_id))
        })
        .cloned()
        .ok_or_else(position_not_found)?;
    Ok(json!({"position": position}))
}

/// Retained `peopleNewPersonData(actor)` plus the adapters-layer
/// `peoplePurchaseControls(actor)` merge.
pub async fn people_new_person_data(
    ports: &HrSettingsPorts,
    actor: &HrSettingsActor,
) -> Result<Value, BusinessError> {
    require_permissions(actor, &["people.manage"])?;
    let editor_nodes = need(&ports.directory_options)?.options(actor).await?;
    let staff_options = need(&ports.staff_settings)?.staff_settings(actor).await?;
    let organization = if actor.has("organization.manage") {
        need(&ports.organization)?.overview(actor).await?
    } else {
        Value::Null
    };
    let lifecycle = need(&ports.lifecycle)?.lifecycle(actor).await?;
    let purchases = need(&ports.purchase_controls)?
        .purchase_controls(actor)
        .await?;
    Ok(json!({
        "editorNodes": editor_nodes,
        "staffOptions": staff_options,
        "organization": organization,
        "lifecycle": lifecycle,
        "purchases": purchases,
    }))
}

fn find_by_engagement<'a>(rows: &'a [Value], id: &str) -> Option<&'a Value> {
    rows.iter()
        .find(|row| row.get("engagement_id").and_then(Value::as_str) == Some(id))
}

/// Retained `peopleMoveWorkImpact(actor, engagementIds)`.
pub async fn people_move_work_impact(
    ports: &HrSettingsPorts,
    actor: &HrSettingsActor,
    engagement_ids: &[String],
    now: i64,
) -> Result<Value, BusinessError> {
    require_permissions(actor, &["people.manage"])?;
    let company = actor.company_id.as_str();
    let mut ids: Vec<String> = Vec::new();
    for id in engagement_ids {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    let people = ports
        .repository
        .affected_people(
            company,
            &ids,
            actor.branch_id.as_deref(),
            actor.department_id.as_deref(),
        )
        .await?;
    if people.len() != ids.len() {
        return Err(engagement_not_found_impact());
    }
    let today = bangkok_today(now);
    let can_read_roster = ["roster.read", "roster.manage", "roster.approve"]
        .iter()
        .any(|p| actor.has(p));
    let can_read_pay = ["people.compensation.read", "people.compensation.payroll"]
        .iter()
        .any(|p| actor.has(p));
    let shifts = if can_read_roster {
        ports.repository.future_shifts(company, &ids, now).await?
    } else {
        Vec::new()
    };
    let leaves = ports
        .repository
        .future_leaves(company, &today, &ids)
        .await?;
    let policies = ports
        .repository
        .current_policies(company, &ids, &today)
        .await?;
    let groups = if can_read_pay {
        ports
            .repository
            .engagement_pay_groups(company, &ids)
            .await?
    } else {
        Vec::new()
    };
    let rows = people
        .into_iter()
        .map(|person| {
            let engagement_id = person
                .get("engagement_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let person_id = person
                .get("person_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let policy_row = find_by_engagement(&policies, engagement_id);
            let mut row = Map::new();
            row.insert("engagementId".into(), json!(engagement_id));
            row.insert(
                "name".into(),
                person.get("name").cloned().unwrap_or(Value::Null),
            );
            row.insert(
                "upcomingShifts".into(),
                if can_read_roster {
                    json!(
                        find_by_engagement(&shifts, engagement_id)
                            .and_then(|r| r.get("total"))
                            .and_then(Value::as_i64)
                            .unwrap_or(0)
                    )
                } else {
                    Value::Null
                },
            );
            row.insert(
                "upcomingLeave".into(),
                json!(
                    leaves
                        .iter()
                        .find(|r| r.get("person_id").and_then(Value::as_str) == Some(person_id))
                        .and_then(|r| r.get("total"))
                        .and_then(Value::as_i64)
                        .unwrap_or(0)
                ),
            );
            row.insert(
                "policy".into(),
                policy_row
                    .and_then(|r| r.get("policy"))
                    .cloned()
                    .unwrap_or(Value::Null),
            );
            row.insert(
                "calendar".into(),
                policy_row
                    .and_then(|r| r.get("calendar"))
                    .cloned()
                    .unwrap_or(Value::Null),
            );
            if can_read_pay {
                row.insert(
                    "payGroup".into(),
                    find_by_engagement(&groups, engagement_id)
                        .and_then(|r| r.get("name"))
                        .cloned()
                        .unwrap_or(Value::Null),
                );
            }
            Value::Object(row)
        })
        .collect::<Vec<_>>();
    Ok(json!({"people": rows}))
}

/// Route dispatch (retained `route.ts` branch order): editor, impact,
/// engagement, position, then topics. `now` is the injected clock reading.
pub async fn hr_settings_data(
    ports: &HrSettingsPorts,
    actor: &HrSettingsActor,
    query: &HrQuery,
    now: i64,
) -> Result<Value, BusinessError> {
    match query {
        HrQuery::Editor => people_new_person_data(ports, actor).await,
        HrQuery::Impact(ids) => people_move_work_impact(ports, actor, ids, now).await,
        HrQuery::Engagement(id) => people_working_time_data(ports, actor, id, now).await,
        HrQuery::Position(id) => people_position_working_time_data(ports, actor, id).await,
        HrQuery::Topic(topic) => people_hr_settings_data(ports, actor, Some(topic)).await,
        HrQuery::Topics => people_hr_settings_data(ports, actor, None).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::native_r3_people_hr_settings::HrSettingsActor;
    use std::sync::Mutex;

    // 2026-01-01T20:00:00Z; Bangkok date is 2026-01-02.
    const NOW: i64 = 1_767_297_600_000;

    fn actor(permissions: &[&str]) -> HrSettingsActor {
        HrSettingsActor {
            company_id: "acme-co".into(),
            user_id: "u-1".into(),
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
            ..Default::default()
        }
    }

    #[derive(Default)]
    struct FakeRepo {
        engagement: Mutex<Option<Value>>,
        assignments: Mutex<Vec<Value>>,
        affected: Mutex<Vec<Value>>,
        leaves: Mutex<Vec<Value>>,
        policies_now: Mutex<Vec<Value>>,
    }

    impl FakeRepo {
        fn one() -> Self {
            Self {
                engagement: Mutex::new(Some(json!({
                    "id": "engagement", "person_id": "person",
                    "branch_id": null, "department_id": null,
                }))),
                assignments: Mutex::new(vec![json!({
                    "id": "working-time", "policy_version_id": "policy",
                    "holiday_calendar_id": null, "effective_from": "2025-01-01",
                    "effective_to": null, "version": 1, "policy": "Weekdays",
                    "workweek_json": "[1,2,3,4,5]", "timezone": "Asia/Bangkok",
                    "calendar": null,
                })]),
                affected: Mutex::new(vec![json!({
                    "engagement_id": "one", "person_id": "person", "name": "Person",
                })]),
                ..Default::default()
            }
        }
    }

    impl HrSettingsRepository for FakeRepo {
        fn holidays<'a>(&'a self, _: &'a str) -> HrSettingsFuture<'a, Vec<Value>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn engagement<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: Option<&'a str>,
            _: Option<&'a str>,
        ) -> HrSettingsFuture<'a, Value> {
            Box::pin(async move {
                Ok(self
                    .engagement
                    .lock()
                    .unwrap()
                    .clone()
                    .unwrap_or(Value::Null))
            })
        }
        fn assignments<'a>(&'a self, _: &'a str, _: &'a str) -> HrSettingsFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(self.assignments.lock().unwrap().clone()) })
        }
        fn policies<'a>(&'a self, _: &'a str) -> HrSettingsFuture<'a, Vec<Value>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn calendars<'a>(&'a self, _: &'a str) -> HrSettingsFuture<'a, Vec<Value>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn eligibility<'a>(&'a self, _: &'a str, _: &'a str) -> HrSettingsFuture<'a, Value> {
            Box::pin(async { Ok(Value::Null) })
        }
        fn affected_people<'a>(
            &'a self,
            _: &'a str,
            _: &'a [String],
            _: Option<&'a str>,
            _: Option<&'a str>,
        ) -> HrSettingsFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(self.affected.lock().unwrap().clone()) })
        }
        fn future_shifts<'a>(
            &'a self,
            _: &'a str,
            _: &'a [String],
            _: i64,
        ) -> HrSettingsFuture<'a, Vec<Value>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn future_leaves<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a [String],
        ) -> HrSettingsFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(self.leaves.lock().unwrap().clone()) })
        }
        fn current_policies<'a>(
            &'a self,
            _: &'a str,
            _: &'a [String],
            _: &'a str,
        ) -> HrSettingsFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(self.policies_now.lock().unwrap().clone()) })
        }
        fn engagement_pay_groups<'a>(
            &'a self,
            _: &'a str,
            _: &'a [String],
        ) -> HrSettingsFuture<'a, Vec<Value>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn pay_group_options<'a>(&'a self, _: &'a str) -> HrSettingsFuture<'a, Vec<Value>> {
            Box::pin(async { Ok(vec![json!({"id": "pg-1"})]) })
        }
    }

    fn ports(repo: FakeRepo) -> HrSettingsPorts {
        HrSettingsPorts {
            repository: Arc::new(repo),
            company_authority: None,
            staff_levels: None,
            leave_defaults: None,
            leave_administration: None,
            organization: None,
            templates: None,
            lifecycle: None,
            iam: None,
            directory_options: None,
            staff_settings: None,
            purchase_controls: None,
        }
    }

    #[tokio::test]
    async fn scoped_workspace_cannot_discover_topics() {
        let mut scoped = actor(&["people.manage"]);
        scoped.department_id = Some("department".into());
        let error = people_hr_settings_data(&ports(FakeRepo::default()), &scoped, None)
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMPANY_SCOPE_REQUIRED");
    }

    #[tokio::test]
    async fn working_time_stops_when_engagement_is_outside_workspace() {
        let repo = FakeRepo {
            engagement: Mutex::new(None),
            ..FakeRepo::one()
        };
        let error =
            people_working_time_data(&ports(repo), &actor(&["people.manage"]), "foreign", NOW)
                .await
                .unwrap_err();
        assert_eq!(error.code, "ENGAGEMENT_NOT_FOUND");
    }

    #[tokio::test]
    async fn workweek_decodes_and_bangkok_date_uses_injected_clock() {
        let who = actor(&["people.manage", "leave.policy.manage"]);
        let result = people_working_time_data(&ports(FakeRepo::one()), &who, "engagement", NOW)
            .await
            .unwrap();
        assert_eq!(
            result["assignments"][0]["workweek_json"],
            json!([1, 2, 3, 4, 5])
        );
        assert_eq!(result["asOf"], "2026-01-02");
        assert_eq!(result["canManage"], json!(true));
    }

    #[tokio::test]
    async fn move_cannot_omit_an_inaccessible_engagement() {
        let ids = vec!["one".to_owned(), "two".to_owned()];
        let error = people_move_work_impact(
            &ports(FakeRepo::one()),
            &actor(&["people.manage"]),
            &ids,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ENGAGEMENT_NOT_FOUND");
    }

    #[tokio::test]
    async fn move_excludes_roster_and_pay_projections_without_permissions() {
        let ids = vec!["one".to_owned(), "one".to_owned()];
        let result = people_move_work_impact(
            &ports(FakeRepo::one()),
            &actor(&["people.manage"]),
            &ids,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(
            result["people"],
            json!([{
                "engagementId": "one", "name": "Person", "upcomingShifts": null,
                "upcomingLeave": 0, "policy": null, "calendar": null,
            }])
        );
    }
}
