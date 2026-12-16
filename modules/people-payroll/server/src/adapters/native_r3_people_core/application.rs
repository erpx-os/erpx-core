//! Query ports and owner-side shaping for the native R3 People core slices.
//! No SQL lives here: the Postgres adapter owns every statement, and the owner
//! DTOs/invariants live in `domain`.

use super::domain::{
    HrHoliday, PayGroupOption, company_scope_required, forbidden, invalid, unavailable, valid_id,
};
use crate::adapters::native_r3_staff::{StaffDefaultsPort, StaffLevelsRead};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value, json};
use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

pub type CoreFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner store for the SQL-backed People core reads. Composition supplies the
/// Pg implementation; owner-local tests inject a probe.
pub trait PeopleCoreRead: Send + Sync {
    fn today(&self) -> CoreFuture<'_, String>;
    fn pay_group_options(&self, company: &str) -> CoreFuture<'_, Vec<PayGroupOption>>;
    fn engagement(
        &self,
        company: &str,
        engagement: &str,
        branch: Option<&str>,
        department: Option<&str>,
    ) -> CoreFuture<'_, Option<super::domain::HrEngagement>>;
    fn assignments(
        &self,
        company: &str,
        engagement: &str,
    ) -> CoreFuture<'_, Vec<super::domain::HrAssignment>>;
    fn policies(&self, company: &str) -> CoreFuture<'_, Vec<super::domain::HrPolicy>>;
    fn calendars(&self, company: &str) -> CoreFuture<'_, Vec<super::domain::HrCalendar>>;
    fn eligibility(
        &self,
        company: &str,
        engagement: &str,
    ) -> CoreFuture<'_, Option<super::domain::HrEligibility>>;
    fn affected_people(
        &self,
        company: &str,
        ids: &str,
        branch: Option<&str>,
        department: Option<&str>,
    ) -> CoreFuture<'_, Vec<super::domain::HrAffectedPerson>>;
    fn future_shifts(
        &self,
        company: &str,
        ids: &str,
        now_ms: i64,
    ) -> CoreFuture<'_, Vec<super::domain::HrShiftTotal>>;
    fn future_leaves(
        &self,
        company: &str,
        today: &str,
        ids: &str,
    ) -> CoreFuture<'_, Vec<super::domain::HrPersonTotal>>;
    fn current_policies(
        &self,
        company: &str,
        ids: &str,
        today: &str,
    ) -> CoreFuture<'_, Vec<super::domain::HrCurrentPolicy>>;
    fn engagement_groups(
        &self,
        company: &str,
        ids: &str,
    ) -> CoreFuture<'_, Vec<super::domain::HrEngagementGroup>>;
    fn hire_source(
        &self,
        company: &str,
        handoff: &str,
    ) -> CoreFuture<'_, Option<super::domain::HireSource>>;
    fn hire_receipt(
        &self,
        company: &str,
        handoff: &str,
    ) -> CoreFuture<'_, Option<super::domain::HireReceipt>>;
    fn same_currency_groups(
        &self,
        company: &str,
        currency: &str,
    ) -> CoreFuture<'_, Vec<PayGroupOption>>;
    fn matching_people(
        &self,
        company: &str,
        email: &str,
    ) -> CoreFuture<'_, Vec<super::domain::HirePerson>>;
    fn offer_application(&self, company: &str, offer: &str) -> CoreFuture<'_, Option<String>>;
    fn holidays(&self, company: &str) -> CoreFuture<'_, Vec<HrHoliday>>;
}

/// Selected-workspace actor for the people-core cross-owner ports: the
/// `WorkContext`/`IamActor` fields the retained branches bind or read.
/// `None` binds SQL NULL (fail-closed miss), exactly as a NULL bind does
/// in TS; never synthesized.
#[derive(Clone, Debug, Default)]
pub struct PeopleCoreActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: Option<String>,
    pub role: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub holding_id: Option<String>,
    pub permissions: Vec<String>,
    /// `authority.sessionId` (`iamActorFromWork`); only the IAM overview
    /// consumes it. No bounded header minted yet — stays `None` until the
    /// gateway renders one; `PgIamOverview` keeps its empty-session posture.
    pub session_id: Option<String>,
}

/// Operations company-authority gate behind the `levels` topic.
pub trait CompanyAuthorityPort: Send + Sync {
    fn require_company_authority(&self, actor: &PeopleCoreActor) -> CoreFuture<'_, ()>;
}

/// Retained `leaveAdministration(actor)` data object (leave/calendars topics).
pub trait LeaveAdministrationPort: Send + Sync {
    fn administration(&self, actor: &PeopleCoreActor) -> CoreFuture<'_, Value>;
}

/// Organization overview object (`templates`, `nodes`, `positions` fields).
pub trait OrganizationOverviewPort: Send + Sync {
    fn overview(&self, actor: &PeopleCoreActor) -> CoreFuture<'_, Value>;
}

/// Retained `peopleTemplatesData` holding result.
pub trait TemplatesPort: Send + Sync {
    fn templates(&self, actor: &PeopleCoreActor) -> CoreFuture<'_, Value>;
}

/// Retained `peopleLifecycleData` result; the owner reads its `settings`.
pub trait LifecyclePort: Send + Sync {
    fn lifecycle(&self, actor: &PeopleCoreActor) -> CoreFuture<'_, Value>;
}

/// Retained `iamOverview` object (`users`, `assignments`, `roles` fields).
pub trait IamOverviewPort: Send + Sync {
    fn overview(&self, actor: &PeopleCoreActor) -> CoreFuture<'_, Value>;
}

/// Retained `directoryOptions(actor)` editor nodes.
pub trait DirectoryOptionsPort: Send + Sync {
    fn options(&self, actor: &PeopleCoreActor) -> CoreFuture<'_, Value>;
}

/// Retained full `staffSettings(actor)` object behind the editor branch.
pub trait StaffSettingsPort: Send + Sync {
    fn staff_settings(&self, actor: &PeopleCoreActor) -> CoreFuture<'_, Value>;
}

/// Retained `peoplePurchaseControls(actor)` object merged into the editor
/// branch. Optional: when composition supplies no port the key is omitted,
/// matching the prior owner shape.
pub trait PurchaseControlsPort: Send + Sync {
    fn purchase_controls(&self, actor: &PeopleCoreActor) -> CoreFuture<'_, Value>;
}

/// Cross-owner ports for the HR settings branches this crate does not own
/// SQL for. A missing port fails closed with `unavailable`, never a fallback.
#[derive(Clone, Default)]
pub struct PeopleCorePorts {
    pub company_authority: Option<Arc<dyn CompanyAuthorityPort>>,
    pub levels: Option<Arc<dyn StaffLevelsRead>>,
    pub leave_defaults: Option<Arc<dyn StaffDefaultsPort>>,
    pub leave_administration: Option<Arc<dyn LeaveAdministrationPort>>,
    pub organization: Option<Arc<dyn OrganizationOverviewPort>>,
    pub templates: Option<Arc<dyn TemplatesPort>>,
    pub lifecycle: Option<Arc<dyn LifecyclePort>>,
    pub iam: Option<Arc<dyn IamOverviewPort>>,
    pub directory_options: Option<Arc<dyn DirectoryOptionsPort>>,
    pub staff_settings: Option<Arc<dyn StaffSettingsPort>>,
    pub purchase_controls: Option<Arc<dyn PurchaseControlsPort>>,
}

fn need_port<T: ?Sized>(port: &Option<Arc<T>>) -> Result<&Arc<T>, BusinessError> {
    port.as_ref().ok_or_else(unavailable)
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or_default()
}

fn has(permissions: &[String], permission: &str) -> bool {
    permissions.iter().any(|item| item == permission)
}

fn hr_forbidden() -> BusinessError {
    forbidden(
        "HR_SETTINGS_FORBIDDEN",
        "Your role cannot access this HR setting.",
    )
}

fn need_both(permissions: &[String]) -> Result<(), BusinessError> {
    if has(permissions, "people.manage") && has(permissions, "organization.manage") {
        Ok(())
    } else {
        Err(hr_forbidden())
    }
}

fn need_people_manage(permissions: &[String]) -> Result<(), BusinessError> {
    if has(permissions, "people.manage") {
        Ok(())
    } else {
        Err(hr_forbidden())
    }
}

/// IAM lifecycle owners: active holding assignments whose role can manage
/// the directory, projected to `{id, name}` in overview order.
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
                    .is_some_and(|permissions| {
                        permissions
                            .iter()
                            .any(|item| item == "iam.directory.manage")
                    })
        })
    };
    users
        .iter()
        .filter(|user| {
            let Some(id) = user.get("id") else {
                return false;
            };
            assignments.iter().any(|assignment| {
                assignment.get("user_id") == Some(id)
                    && assignment.get("active") == Some(&json!(true))
                    && assignment.get("scope_kind").and_then(Value::as_str) == Some("holding")
                    && assignment.get("role").is_some_and(managing)
            })
        })
        .filter_map(|user| {
            Some(json!({
                "id": user.get("id")?,
                "name": user.get("name")?,
            }))
        })
        .collect()
}

/// One validated HR settings selection. Mutually exclusive branches are
/// rejected by the HTTP layer before this value is constructed.
#[derive(Clone, Debug)]
pub struct HrInput {
    pub company: String,
    pub user: String,
    pub assignment: Option<String>,
    pub role: Option<String>,
    pub holding: Option<String>,
    pub branch: Option<String>,
    pub department: Option<String>,
    pub permissions: Vec<String>,
    pub topic: Option<String>,
    pub editor: bool,
    pub engagement: Option<String>,
    pub position: Option<String>,
    pub impact: Vec<String>,
}

impl HrInput {
    /// Field-for-field map onto the cross-owner port actor. `session_id`
    /// stays `None`: no bounded header is minted for it yet.
    pub fn actor(&self) -> PeopleCoreActor {
        PeopleCoreActor {
            company_id: self.company.clone(),
            user_id: self.user.clone(),
            assignment_id: self.assignment.clone(),
            role: self.role.clone(),
            branch_id: self.branch.clone(),
            department_id: self.department.clone(),
            holding_id: self.holding.clone(),
            permissions: self.permissions.clone(),
            session_id: None,
        }
    }
}

fn not_found(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, code, message)
}

/// Exact `{topic, ...}` payloads for the HR settings branches. The
/// no-port overload keeps owner-SQL branches working; cross-owner branches
/// fail closed until composition supplies `PeopleCorePorts`.
pub async fn hr_settings_data(
    store: &dyn PeopleCoreRead,
    input: &HrInput,
) -> Result<Value, BusinessError> {
    hr_settings_data_with_ports(store, &PeopleCorePorts::default(), input).await
}

pub async fn hr_settings_data_with_ports(
    store: &dyn PeopleCoreRead,
    ports: &PeopleCorePorts,
    input: &HrInput,
) -> Result<Value, BusinessError> {
    let company = input.company.as_str();
    let user = input.user.as_str();
    if !valid_id(company) || !valid_id(user) {
        return Err(invalid());
    }
    let actor = input.actor();
    // Retained `fullCompany` gate: topics and the topic list are Company-wide.
    let company_wide = input.topic.is_some()
        || (!input.editor
            && input.engagement.is_none()
            && input.position.is_none()
            && input.impact.is_empty());
    if company_wide && (input.branch.is_some() || input.department.is_some()) {
        return Err(company_scope_required());
    }

    if let Some(topic) = input.topic.as_deref() {
        return match topic {
            "pay-groups" => Ok(json!({
                "topic": "pay-groups",
                "groups": store.pay_group_options(company).await?,
                "canManage": has(&input.permissions, "payroll.prepare"),
            })),
            "levels" => {
                need_both(&input.permissions)?;
                need_port(&ports.company_authority)?
                    .require_company_authority(&actor)
                    .await?;
                let levels = need_port(&ports.levels)?.levels(company).await?;
                let defaults = need_port(&ports.leave_defaults)?
                    .leave_defaults(company)
                    .await?;
                Ok(json!({
                    "topic": "levels",
                    "levels": levels,
                    "defaults": defaults,
                }))
            }
            "leave" | "calendars" => {
                let data = need_port(&ports.leave_administration)?
                    .administration(&actor)
                    .await?;
                let holidays = store.holidays(company).await?;
                let mut object = match data {
                    Value::Object(map) => map,
                    _ => return Err(unavailable()),
                };
                object.insert("topic".into(), json!(topic));
                object.insert("holidays".into(), json!(holidays));
                Ok(Value::Object(object))
            }
            "templates" => {
                need_both(&input.permissions)?;
                let organization = need_port(&ports.organization)?.overview(&actor).await?;
                let holding = need_port(&ports.templates)?.templates(&actor).await?;
                Ok(json!({
                    "topic": "templates",
                    "templates": organization.get("templates").cloned().unwrap_or(Value::Null),
                    "nodes": organization.get("nodes").cloned().unwrap_or(Value::Null),
                    "holding": holding,
                }))
            }
            "lifecycle" => {
                need_both(&input.permissions)?;
                let lifecycle = need_port(&ports.lifecycle)?.lifecycle(&actor).await?;
                let owners = if has(&input.permissions, "iam.read") {
                    let iam = need_port(&ports.iam)?.overview(&actor).await?;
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
            _ => Err(invalid()),
        };
    }

    if input.editor {
        need_people_manage(&input.permissions)?;
        let editor_nodes = need_port(&ports.directory_options)?.options(&actor).await?;
        let staff_options = need_port(&ports.staff_settings)?
            .staff_settings(&actor)
            .await?;
        let organization = if has(&input.permissions, "organization.manage") {
            need_port(&ports.organization)?.overview(&actor).await?
        } else {
            Value::Null
        };
        let lifecycle = need_port(&ports.lifecycle)?.lifecycle(&actor).await?;
        let mut data = Map::new();
        data.insert("editorNodes".into(), editor_nodes);
        data.insert("staffOptions".into(), staff_options);
        data.insert("organization".into(), organization);
        data.insert("lifecycle".into(), lifecycle);
        if let Some(purchase_controls) = &ports.purchase_controls {
            data.insert(
                "purchases".into(),
                purchase_controls.purchase_controls(&actor).await?,
            );
        }
        return Ok(Value::Object(data));
    }
    if let Some(position) = input.position.as_deref() {
        if !valid_id(position) {
            return Err(invalid());
        }
        need_both(&input.permissions)?;
        let organization = need_port(&ports.organization)?.overview(&actor).await?;
        let found = organization
            .get("positions")
            .and_then(Value::as_array)
            .and_then(|rows| {
                rows.iter()
                    .find(|row| row.get("id").and_then(Value::as_str) == Some(position))
            })
            .cloned()
            .ok_or_else(|| {
                not_found(
                    "POSITION_NOT_FOUND",
                    "This position is outside your workspace.",
                )
            })?;
        return Ok(json!({ "position": found }));
    }

    if let Some(engagement) = input.engagement.as_deref() {
        if !valid_id(engagement) || !has(&input.permissions, "people.manage") {
            return Err(if !valid_id(engagement) {
                invalid()
            } else {
                forbidden(
                    "HR_SETTINGS_FORBIDDEN",
                    "Your role cannot access this HR setting.",
                )
            });
        }
        let found = store
            .engagement(
                company,
                engagement,
                input.branch.as_deref(),
                input.department.as_deref(),
            )
            .await?
            .ok_or_else(|| {
                not_found(
                    "ENGAGEMENT_NOT_FOUND",
                    "This staff engagement is outside your workspace.",
                )
            })?;
        let _ = found;
        let assignments = store.assignments(company, engagement).await?;
        let policies = store.policies(company).await?;
        let calendars = store.calendars(company).await?;
        let eligibility = store.eligibility(company, engagement).await?;
        let today = store.today().await?;
        return Ok(json!({
            "assignments": assignments,
            "policies": policies,
            "calendars": calendars,
            "eligibility": eligibility,
            "canManage": input.branch.is_none()
                && input.department.is_none()
                && has(&input.permissions, "leave.policy.manage"),
            "asOf": today,
        }));
    }

    if !input.impact.is_empty() {
        if !has(&input.permissions, "people.manage") || !valid_impact_ids(&input.impact) {
            return Err(if !valid_impact_ids(&input.impact) {
                invalid()
            } else {
                forbidden(
                    "HR_SETTINGS_FORBIDDEN",
                    "Your role cannot access this HR setting.",
                )
            });
        }
        // Retained: duplicate engagement ids collapse before the count check.
        let mut deduped: Vec<String> = Vec::new();
        for id in &input.impact {
            if !deduped.contains(id) {
                deduped.push(id.clone());
            }
        }
        let ids = deduped.join(",");
        let today = store.today().await?;
        let people = store
            .affected_people(
                company,
                &ids,
                input.branch.as_deref(),
                input.department.as_deref(),
            )
            .await?;
        if people.len() != deduped.len() {
            return Err(not_found(
                "ENGAGEMENT_NOT_FOUND",
                "Affected staff are no longer available in this workspace. Refresh the move before confirming.",
            ));
        }
        let can_read_roster = ["roster.read", "roster.manage", "roster.approve"]
            .iter()
            .any(|permission| has(&input.permissions, permission));
        let can_read_pay = ["people.compensation.read", "people.compensation.payroll"]
            .iter()
            .any(|permission| has(&input.permissions, permission));
        let shifts = store.future_shifts(company, &ids, now_ms()).await?;
        let leaves = store.future_leaves(company, &today, &ids).await?;
        let policies = store.current_policies(company, &ids, &today).await?;
        let groups = store.engagement_groups(company, &ids).await?;
        let rows = people
            .into_iter()
            .map(|person| {
                let policy = policies
                    .iter()
                    .find(|item| item.engagement_id == person.engagement_id);
                let mut row = Map::new();
                row.insert("engagementId".into(), json!(person.engagement_id));
                row.insert("name".into(), json!(person.name));
                row.insert(
                    "upcomingShifts".into(),
                    if can_read_roster {
                        json!(
                            shifts
                                .iter()
                                .find(|item| item.engagement_id == person.engagement_id)
                                .map(|item| item.total)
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
                            .find(|item| item.person_id == person.person_id)
                            .map(|item| item.total)
                            .unwrap_or(0)
                    ),
                );
                row.insert(
                    "policy".into(),
                    policy.map(|item| json!(item.policy)).unwrap_or(Value::Null),
                );
                row.insert(
                    "calendar".into(),
                    policy
                        .and_then(|item| item.calendar.clone())
                        .map(Value::String)
                        .unwrap_or(Value::Null),
                );
                if can_read_pay {
                    row.insert(
                        "payGroup".into(),
                        groups
                            .iter()
                            .find(|item| item.engagement_id == person.engagement_id)
                            .and_then(|item| item.name.clone())
                            .map(Value::String)
                            .unwrap_or(Value::Null),
                    );
                }
                Value::Object(row)
            })
            .collect::<Vec<_>>();
        return Ok(json!({ "people": rows }));
    }

    // No topic and no staff selection: the permission-filtered topic list.
    let topics = super::domain::HR_TOPICS
        .iter()
        .filter(|topic| match **topic {
            "pay-groups" => has(&input.permissions, "people.payroll.details"),
            "leave" | "calendars" => has(&input.permissions, "leave.policy.manage"),
            _ => {
                has(&input.permissions, "people.manage")
                    && has(&input.permissions, "organization.manage")
            }
        })
        .copied()
        .collect::<Vec<_>>();
    Ok(json!({ "topics": topics }))
}

fn valid_impact_ids(ids: &[String]) -> bool {
    !ids.is_empty() && ids.len() <= super::domain::MAX_IDS && ids.iter().all(|id| valid_id(id))
}

/// Exact `{data: ...}` payload of `GET .../hire-handoffs/{id}/pay-groups`.
/// Purchase gating and `canCreatePayGroup` stay with the owner/coordinator.
pub async fn hire_pay_group_workspace(
    store: &dyn PeopleCoreRead,
    company: &str,
    handoff: &str,
    branch: Option<&str>,
    department: Option<&str>,
    permissions: &[String],
) -> Result<Value, BusinessError> {
    if !valid_id(company) || !valid_id(handoff) {
        return Err(invalid());
    }
    if !has(permissions, "people.manage") {
        return Err(forbidden(
            "HR_SETTINGS_FORBIDDEN",
            "Your role cannot access this HR setting.",
        ));
    }
    if branch.is_some() || department.is_some() {
        return Err(forbidden(
            "COMPANY_HR_SCOPE_REQUIRED",
            "Use a Company HR assignment for the handoff.",
        ));
    }

    let source = store
        .hire_source(company, handoff)
        .await?
        .ok_or_else(|| not_found("HIRE_HANDOFF_NOT_FOUND", "Accepted hire handoff not found."))?;
    if source.offer_status != "accepted" || source.source_offer_version > source.offer_version {
        return Err(not_found(
            "HIRE_HANDOFF_NOT_FOUND",
            "Accepted hire handoff not found.",
        ));
    }
    let receipt = store.hire_receipt(company, handoff).await?;
    let consumed = receipt.is_some();
    let groups = if consumed {
        Vec::new()
    } else {
        store
            .same_currency_groups(company, &source.currency)
            .await?
    };
    let people = if consumed {
        Vec::new()
    } else {
        store.matching_people(company, &source.email).await?
    };
    let today = store.today().await?;
    let eligible = source.offer_version == source.source_offer_version
        && source.candidate_status == "active"
        && source.retention_until >= today
        && !source.consent_evidence.trim().is_empty()
        && source
            .accepted_evidence
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty());

    let mut data = Map::new();
    data.insert("companyId".into(), json!(company));
    let mut handoff_row = Map::new();
    handoff_row.insert("id".into(), json!(source.id));
    // TS parity (`hire-handoff-workspace.ts`): a missing offer row yields
    // `null` at runtime, not an empty string.
    handoff_row.insert(
        "applicationId".into(),
        match store
            .offer_application(company, &source.offer_id)
            .await?
        {
            Some(application_id) => json!(application_id),
            None => Value::Null,
        },
    );
    handoff_row.insert("offerVersion".into(), json!(source.offer_version));
    handoff_row.insert("candidateVersion".into(), json!(source.candidate_version));
    handoff_row.insert("legalName".into(), json!(source.legal_name));
    handoff_row.insert("email".into(), json!(source.email));
    handoff_row.insert("jobTitle".into(), json!(source.job_title));
    handoff_row.insert("currency".into(), json!(source.currency));
    handoff_row.insert("baseAmountMinor".into(), json!(source.base_amount_minor));
    handoff_row.insert("startDate".into(), json!(source.start_date));
    data.insert("handoff".into(), Value::Object(handoff_row));
    // TS parity: the retained workspace always carries `receipt`
    // (`null` when unconsumed); the talent UI validator rejects a
    // missing key (`receipt === null || row(receipt)`).
    data.insert(
        "receipt".into(),
        match receipt {
            Some(receipt) => json!(receipt),
            None => Value::Null,
        },
    );
    data.insert("payGroups".into(), json!(groups));
    data.insert("people".into(), json!(people));
    data.insert("canConsume".into(), json!(!consumed && eligible));
    Ok(Value::Object(data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_people_core::domain::{
        HrAffectedPerson, HrCalendar, HrEligibility, HrPersonTotal, HrPolicy, HrShiftTotal,
        PayGroupOption, unavailable,
    };

    struct Probe;

    impl PeopleCoreRead for Probe {
        fn today(&self) -> CoreFuture<'_, String> {
            Box::pin(async { Ok("2026-11-28".into()) })
        }
        fn pay_group_options(&self, _: &str) -> CoreFuture<'_, Vec<PayGroupOption>> {
            Box::pin(async {
                Ok(vec![PayGroupOption {
                    id: "pg-1".into(),
                    name: "Standard".into(),
                    currency: "THB".into(),
                    frequency: "monthly".into(),
                }])
            })
        }
        fn engagement(
            &self,
            _: &str,
            _: &str,
            _: Option<&str>,
            _: Option<&str>,
        ) -> CoreFuture<'_, Option<super::super::domain::HrEngagement>> {
            Box::pin(async { Err(unavailable()) })
        }
        fn assignments(
            &self,
            _: &str,
            _: &str,
        ) -> CoreFuture<'_, Vec<super::super::domain::HrAssignment>> {
            Box::pin(async { Err(unavailable()) })
        }
        fn policies(&self, _: &str) -> CoreFuture<'_, Vec<HrPolicy>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn calendars(&self, _: &str) -> CoreFuture<'_, Vec<HrCalendar>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn eligibility(&self, _: &str, _: &str) -> CoreFuture<'_, Option<HrEligibility>> {
            Box::pin(async { Ok(None) })
        }
        fn affected_people(
            &self,
            _: &str,
            _: &str,
            _: Option<&str>,
            _: Option<&str>,
        ) -> CoreFuture<'_, Vec<HrAffectedPerson>> {
            Box::pin(async {
                Ok(vec![HrAffectedPerson {
                    engagement_id: "e-1".into(),
                    person_id: "p-1".into(),
                    name: "Ada".into(),
                }])
            })
        }
        fn future_shifts(&self, _: &str, _: &str, _: i64) -> CoreFuture<'_, Vec<HrShiftTotal>> {
            Box::pin(async {
                Ok(vec![HrShiftTotal {
                    engagement_id: "e-1".into(),
                    total: 2,
                }])
            })
        }
        fn future_leaves(&self, _: &str, _: &str, _: &str) -> CoreFuture<'_, Vec<HrPersonTotal>> {
            Box::pin(async {
                Ok(vec![HrPersonTotal {
                    person_id: "p-1".into(),
                    total: 1,
                }])
            })
        }
        fn current_policies(
            &self,
            _: &str,
            _: &str,
            _: &str,
        ) -> CoreFuture<'_, Vec<super::super::domain::HrCurrentPolicy>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn engagement_groups(
            &self,
            _: &str,
            _: &str,
        ) -> CoreFuture<'_, Vec<super::super::domain::HrEngagementGroup>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn hire_source(
            &self,
            _: &str,
            _: &str,
        ) -> CoreFuture<'_, Option<super::super::domain::HireSource>> {
            Box::pin(async { Err(unavailable()) })
        }
        fn hire_receipt(
            &self,
            _: &str,
            _: &str,
        ) -> CoreFuture<'_, Option<super::super::domain::HireReceipt>> {
            Box::pin(async { Err(unavailable()) })
        }
        fn same_currency_groups(&self, _: &str, _: &str) -> CoreFuture<'_, Vec<PayGroupOption>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn matching_people(
            &self,
            _: &str,
            _: &str,
        ) -> CoreFuture<'_, Vec<super::super::domain::HirePerson>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn offer_application(&self, _: &str, _: &str) -> CoreFuture<'_, Option<String>> {
            Box::pin(async { Ok(None) })
        }
        fn holidays(&self, _: &str) -> CoreFuture<'_, Vec<HrHoliday>> {
            Box::pin(async {
                Ok(vec![HrHoliday {
                    id: "h-1".into(),
                    calendar_id: "c-1".into(),
                    holiday_date: "2026-01-01".into(),
                    name: "New Year".into(),
                }])
            })
        }
    }

    /// Eligible accepted-hire source with no receipt and no offer row,
    /// for the `receipt: null` / `applicationId: null` TS-parity shape.
    struct HireProbe;

    impl PeopleCoreRead for HireProbe {
        fn today(&self) -> CoreFuture<'_, String> {
            Box::pin(async { Ok("2026-11-28".into()) })
        }
        fn pay_group_options(&self, _: &str) -> CoreFuture<'_, Vec<PayGroupOption>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn engagement(
            &self,
            _: &str,
            _: &str,
            _: Option<&str>,
            _: Option<&str>,
        ) -> CoreFuture<'_, Option<super::super::domain::HrEngagement>> {
            Box::pin(async { Ok(None) })
        }
        fn assignments(
            &self,
            _: &str,
            _: &str,
        ) -> CoreFuture<'_, Vec<super::super::domain::HrAssignment>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn policies(&self, _: &str) -> CoreFuture<'_, Vec<HrPolicy>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn calendars(&self, _: &str) -> CoreFuture<'_, Vec<super::super::domain::HrCalendar>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn eligibility(&self, _: &str, _: &str) -> CoreFuture<'_, Option<super::super::domain::HrEligibility>> {
            Box::pin(async { Ok(None) })
        }
        fn affected_people(
            &self,
            _: &str,
            _: &str,
            _: Option<&str>,
            _: Option<&str>,
        ) -> CoreFuture<'_, Vec<HrAffectedPerson>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn future_shifts(&self, _: &str, _: &str, _: i64) -> CoreFuture<'_, Vec<HrShiftTotal>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn future_leaves(&self, _: &str, _: &str, _: &str) -> CoreFuture<'_, Vec<super::super::domain::HrPersonTotal>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn current_policies(
            &self,
            _: &str,
            _: &str,
            _: &str,
        ) -> CoreFuture<'_, Vec<super::super::domain::HrCurrentPolicy>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn engagement_groups(
            &self,
            _: &str,
            _: &str,
        ) -> CoreFuture<'_, Vec<super::super::domain::HrEngagementGroup>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn hire_source(
            &self,
            _: &str,
            _: &str,
        ) -> CoreFuture<'_, Option<super::super::domain::HireSource>> {
            Box::pin(async {
                Ok(Some(super::super::domain::HireSource {
                    id: "handoff-1".into(),
                    offer_id: "offer-1".into(),
                    application_id: None,
                    offer_version: 4,
                    candidate_version: 1,
                    legal_name: "Ada".into(),
                    email: "ada@example.test".into(),
                    job_title: "Lead".into(),
                    currency: "THB".into(),
                    base_amount_minor: 4500000,
                    start_date: "2026-12-01".into(),
                    offer_status: "accepted".into(),
                    source_offer_version: 4,
                    candidate_status: "active".into(),
                    retention_until: "2027-01-01".into(),
                    consent_evidence: "consent".into(),
                    accepted_evidence: Some("accepted".into()),
                }))
            })
        }
        fn hire_receipt(
            &self,
            _: &str,
            _: &str,
        ) -> CoreFuture<'_, Option<super::super::domain::HireReceipt>> {
            Box::pin(async { Ok(None) })
        }
        fn same_currency_groups(&self, _: &str, _: &str) -> CoreFuture<'_, Vec<PayGroupOption>> {
            Box::pin(async {
                Ok(vec![PayGroupOption {
                    id: "pg-1".into(),
                    name: "Standard".into(),
                    currency: "THB".into(),
                    frequency: "monthly".into(),
                }])
            })
        }
        fn matching_people(&self, _: &str, _: &str) -> CoreFuture<'_, Vec<super::super::domain::HirePerson>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn offer_application(&self, _: &str, _: &str) -> CoreFuture<'_, Option<String>> {
            Box::pin(async { Ok(None) })
        }
        fn holidays(&self, _: &str) -> CoreFuture<'_, Vec<HrHoliday>> {
            Box::pin(async { Ok(vec![]) })
        }
    }

    struct FakePorts;

    impl CompanyAuthorityPort for FakePorts {
        fn require_company_authority(&self, _: &PeopleCoreActor) -> CoreFuture<'_, ()> {
            Box::pin(async { Ok(()) })
        }
    }
    impl LeaveAdministrationPort for FakePorts {
        fn administration(&self, _: &PeopleCoreActor) -> CoreFuture<'_, Value> {
            Box::pin(async { Ok(json!({"policies": [], "source": "leave"})) })
        }
    }
    impl OrganizationOverviewPort for FakePorts {
        fn overview(&self, _: &PeopleCoreActor) -> CoreFuture<'_, Value> {
            Box::pin(async {
                Ok(json!({
                    "templates": [{"id": "t-1"}],
                    "nodes": [{"id": "n-1"}],
                    "positions": [{"id": "pos-1", "name": "Lead"}],
                }))
            })
        }
    }
    impl TemplatesPort for FakePorts {
        fn templates(&self, _: &PeopleCoreActor) -> CoreFuture<'_, Value> {
            Box::pin(async { Ok(json!({"holdingTemplates": []})) })
        }
    }
    impl LifecyclePort for FakePorts {
        fn lifecycle(&self, _: &PeopleCoreActor) -> CoreFuture<'_, Value> {
            Box::pin(async { Ok(json!({"settings": {"review": true}})) })
        }
    }
    impl IamOverviewPort for FakePorts {
        fn overview(&self, _: &PeopleCoreActor) -> CoreFuture<'_, Value> {
            Box::pin(async {
                Ok(json!({
                    "users": [{"id": "u-1", "name": "Ada"}, {"id": "u-2", "name": "Ben"}],
                    "assignments": [
                        {"user_id": "u-1", "active": true, "scope_kind": "holding", "role": "r-1"},
                        {"user_id": "u-2", "active": true, "scope_kind": "company", "role": "r-1"},
                    ],
                    "roles": [{"id": "r-1", "permissions": ["iam.directory.manage"]}],
                }))
            })
        }
    }
    impl DirectoryOptionsPort for FakePorts {
        fn options(&self, _: &PeopleCoreActor) -> CoreFuture<'_, Value> {
            Box::pin(async { Ok(json!({"nodes": []})) })
        }
    }
    impl StaffSettingsPort for FakePorts {
        fn staff_settings(&self, _: &PeopleCoreActor) -> CoreFuture<'_, Value> {
            Box::pin(async { Ok(json!({"levels": []})) })
        }
    }
    impl PurchaseControlsPort for FakePorts {
        fn purchase_controls(&self, _: &PeopleCoreActor) -> CoreFuture<'_, Value> {
            Box::pin(async { Ok(json!({"directory": true})) })
        }
    }
    impl StaffLevelsRead for FakePorts {
        fn levels<'a>(
            &'a self,
            _: &'a str,
        ) -> crate::adapters::native_r3_staff::StaffFuture<'a, Vec<Value>> {
            Box::pin(async { Ok(vec![json!({"id": "lv-1"})]) })
        }
    }
    impl StaffDefaultsPort for FakePorts {
        fn leave_defaults<'a>(
            &'a self,
            _: &'a str,
        ) -> crate::adapters::native_r3_staff::StaffFuture<'a, Value> {
            Box::pin(async { Ok(json!({"x": 1})) })
        }
    }

    fn fake_ports() -> PeopleCorePorts {
        let fake: Arc<FakePorts> = Arc::new(FakePorts);
        PeopleCorePorts {
            company_authority: Some(fake.clone()),
            levels: Some(fake.clone()),
            leave_defaults: Some(fake.clone()),
            leave_administration: Some(fake.clone()),
            organization: Some(fake.clone()),
            templates: Some(fake.clone()),
            lifecycle: Some(fake.clone()),
            iam: Some(fake.clone()),
            directory_options: Some(fake.clone()),
            staff_settings: Some(fake.clone()),
            purchase_controls: Some(fake),
        }
    }

    fn input() -> HrInput {
        HrInput {
            company: "acme-co".into(),
            user: "usr-1".into(),
            assignment: Some("asg-1".into()),
            role: Some("hr_admin".into()),
            holding: Some("hold-1".into()),
            branch: None,
            department: None,
            permissions: vec![
                "people.manage".into(),
                "organization.manage".into(),
                "people.payroll.details".into(),
                "payroll.prepare".into(),
            ],
            topic: None,
            editor: false,
            engagement: None,
            position: None,
            impact: vec![],
        }
    }

    #[tokio::test]
    async fn topic_list_is_permission_filtered() {
        let data = hr_settings_data(&Probe, &input()).await.unwrap();
        assert_eq!(data["topics"][0], json!("levels"));
        assert!(
            data["topics"]
                .as_array()
                .is_some_and(|rows| rows.len() == 4)
        );
    }

    #[tokio::test]
    async fn pay_groups_topic_keeps_exact_shape() {
        let mut value = input();
        value.topic = Some("pay-groups".into());
        let data = hr_settings_data(&Probe, &value).await.unwrap();
        assert_eq!(data["topic"], json!("pay-groups"));
        assert_eq!(data["groups"][0]["currency"], json!("THB"));
        assert_eq!(data["groups"][0]["id"], json!("pg-1"));
        assert_eq!(data["canManage"], json!(true));
    }

    #[tokio::test]
    async fn levels_topic_gates_both_permissions_and_shapes() {
        let mut value = input();
        value.topic = Some("levels".into());
        let ports = fake_ports();
        let data = hr_settings_data_with_ports(&Probe, &ports, &value)
            .await
            .unwrap();
        assert_eq!(data["topic"], json!("levels"));
        assert_eq!(data["levels"][0]["id"], json!("lv-1"));
        assert_eq!(data["defaults"]["x"], json!(1));
        value
            .permissions
            .retain(|item| item != "organization.manage");
        let error = hr_settings_data_with_ports(&Probe, &ports, &value)
            .await
            .unwrap_err();
        assert_eq!(error.code, "HR_SETTINGS_FORBIDDEN");
    }

    #[tokio::test]
    async fn leave_topic_merges_administration_and_holidays() {
        let mut value = input();
        value.branch = Some("br-1".into());
        value.topic = Some("leave".into());
        let error = hr_settings_data_with_ports(&Probe, &fake_ports(), &value)
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMPANY_SCOPE_REQUIRED");
        value.branch = None;
        let data = hr_settings_data_with_ports(&Probe, &fake_ports(), &value)
            .await
            .unwrap();
        assert_eq!(data["topic"], json!("leave"));
        assert_eq!(data["source"], json!("leave"));
        assert_eq!(data["holidays"][0]["holiday_date"], json!("2026-01-01"));
        assert_eq!(data["holidays"][0]["calendar_id"], json!("c-1"));
    }

    #[tokio::test]
    async fn templates_lifecycle_editor_and_position_shapes() {
        let ports = fake_ports();
        let mut value = input();
        value.topic = Some("templates".into());
        let data = hr_settings_data_with_ports(&Probe, &ports, &value)
            .await
            .unwrap();
        assert_eq!(data["templates"][0]["id"], json!("t-1"));
        assert_eq!(data["nodes"][0]["id"], json!("n-1"));
        assert_eq!(data["holding"]["holdingTemplates"], json!([]));

        value.topic = Some("lifecycle".into());
        let data = hr_settings_data_with_ports(&Probe, &ports, &value)
            .await
            .unwrap();
        assert_eq!(data["settings"]["review"], json!(true));
        assert_eq!(data["owners"], json!([]));
        value.permissions.push("iam.read".into());
        let data = hr_settings_data_with_ports(&Probe, &ports, &value)
            .await
            .unwrap();
        assert_eq!(data["owners"], json!([{"id": "u-1", "name": "Ada"}]));

        let mut editor = input();
        editor.editor = true;
        editor
            .permissions
            .retain(|item| item != "organization.manage");
        let data = hr_settings_data_with_ports(&Probe, &ports, &editor)
            .await
            .unwrap();
        assert_eq!(data["editorNodes"]["nodes"], json!([]));
        assert_eq!(data["organization"], Value::Null);
        assert_eq!(data["lifecycle"]["settings"]["review"], json!(true));
        assert_eq!(data["purchases"]["directory"], json!(true));

        let mut position = input();
        position.position = Some("pos-1".into());
        let data = hr_settings_data_with_ports(&Probe, &ports, &position)
            .await
            .unwrap();
        assert_eq!(data["position"]["name"], json!("Lead"));
        position.position = Some("pos-9".into());
        let error = hr_settings_data_with_ports(&Probe, &ports, &position)
            .await
            .unwrap_err();
        assert_eq!(error.code, "POSITION_NOT_FOUND");
    }

    #[tokio::test]
    async fn missing_ports_fail_closed_unavailable() {
        let mut value = input();
        value.topic = Some("templates".into());
        let error = hr_settings_data(&Probe, &value).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    struct CaptureTemplates(Arc<std::sync::Mutex<Option<PeopleCoreActor>>>);

    impl TemplatesPort for CaptureTemplates {
        fn templates(&self, actor: &PeopleCoreActor) -> CoreFuture<'_, Value> {
            *self.0.lock().unwrap() = Some(actor.clone());
            Box::pin(async { Ok(json!({"holdingTemplates": []})) })
        }
    }

    #[tokio::test]
    async fn actor_reaches_templates_port_with_holding_and_permissions() {
        let captured = Arc::new(std::sync::Mutex::new(None));
        let ports = PeopleCorePorts {
            organization: Some(Arc::new(FakePorts)),
            templates: Some(Arc::new(CaptureTemplates(captured.clone()))),
            ..Default::default()
        };
        let mut value = input();
        value.topic = Some("templates".into());
        let data = hr_settings_data_with_ports(&Probe, &ports, &value)
            .await
            .unwrap();
        assert_eq!(data["topic"], json!("templates"));
        let actor = captured
            .lock()
            .unwrap()
            .clone()
            .expect("templates port called");
        assert_eq!(actor.company_id, "acme-co");
        assert_eq!(actor.user_id, "usr-1");
        assert_eq!(actor.assignment_id.as_deref(), Some("asg-1"));
        assert_eq!(actor.role.as_deref(), Some("hr_admin"));
        assert_eq!(actor.holding_id.as_deref(), Some("hold-1"));
        assert_eq!(actor.branch_id, None);
        assert_eq!(actor.department_id, None);
        assert_eq!(actor.session_id, None);
        assert_eq!(actor.permissions, value.permissions);
    }

    #[tokio::test]
    async fn impact_requires_exact_staff_count() {
        let mut value = input();
        value.impact = vec!["e-1".into(), "e-2".into()];
        let error = hr_settings_data(&Probe, &value).await.unwrap_err();
        assert_eq!(error.code, "ENGAGEMENT_NOT_FOUND");
    }

    #[tokio::test]
    async fn impact_duplicate_ids_collapse_before_count_check() {
        let mut value = input();
        value.impact = vec!["e-1".into(), "e-1".into()];
        let data = hr_settings_data(&Probe, &value).await.unwrap();
        assert_eq!(data["people"][0]["engagementId"], json!("e-1"));
        assert_eq!(data["people"][0]["upcomingShifts"], Value::Null);
        assert_eq!(data["people"][0]["upcomingLeave"], json!(1));
    }

    #[tokio::test]
    async fn hire_workspace_carries_null_receipt_and_application() {
        // TS parity: unconsumed receipt is present-and-null (the talent
        // validator accepts only `null` or a row), and a missing offer
        // row yields `applicationId: null`, not "".
        let data = hire_pay_group_workspace(
            &HireProbe,
            "acme-co",
            "handoff-1",
            None,
            None,
            &["people.manage".to_owned()],
        )
        .await
        .unwrap();
        assert_eq!(data["receipt"], Value::Null);
        assert_eq!(data["handoff"]["applicationId"], Value::Null);
        assert_eq!(data["handoff"]["id"], json!("handoff-1"));
        assert_eq!(data["canConsume"], json!(true));
        assert_eq!(data["payGroups"][0]["id"], json!("pg-1"));
    }
}
