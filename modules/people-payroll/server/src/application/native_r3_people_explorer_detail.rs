//! Ports and orchestration for the native explorer-detail read. Mirrors
//! `application/people-explorer-detail.ts` branch for branch: selection
//! (with Holding authorize) first, tab gating, then each retained section
//! read behind its exact role/workspace gate. The retained `prepare` step
//! (opening the holding write database) is pool binding here, so it has
//! no port. Branch values travel as JSON so composition can bind each
//! cross-owner read without reshaping the retained payload.

use crate::domain::native_r3_people_explorer_detail::{
    PeopleExplorerActor, PeopleExplorerKind, effective_archived, item_not_found,
    people_explorer_tabs, tab_forbidden,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Map, Value, json};
use std::{future::Future, pin::Pin, sync::Arc};

pub type PeopleExplorerFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Facts selection resolution establishes before tabs are gated: the
/// item's company and, for a person selection, its person/engagement ids
/// (retained `selected.person`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeopleExplorerFacts {
    pub company_id: String,
    pub person_id: Option<String>,
    pub engagement_id: Option<String>,
}

/// Retained organization search: change fields reach this search only on
/// the Changes/Settings sections; `person` is the selected engagement id.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PeopleExplorerSearch {
    pub person: Option<String>,
    pub department: Option<String>,
    pub team: Option<String>,
    pub tab: String,
    pub changes: Vec<(String, String)>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeopleExplorerDetailRequest<'a> {
    pub actor: &'a PeopleExplorerActor,
    pub binding_id: &'a str,
    pub holding_slug: &'a str,
    pub kind: PeopleExplorerKind,
    pub id: &'a str,
    pub tab: &'a str,
    pub archived: bool,
    pub changes: &'a [(String, String)],
}

/// Retained `PeopleExplorerPorts`, one method per TS port.
pub trait PeopleExplorerPorts: Send + Sync {
    /// Retained `holdingDirectorySelection`: Holding scope + assignment
    /// authorize, then the per-kind selection read. `archived` arrives
    /// already gated by `people.manage` at the orchestrator.
    fn selection<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
        binding_id: &'a str,
        kind: PeopleExplorerKind,
        id: &'a str,
        archived: bool,
    ) -> PeopleExplorerFuture<'a, Option<PeopleExplorerFacts>>;
    fn organization<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
        search: &'a PeopleExplorerSearch,
    ) -> PeopleExplorerFuture<'a, Value>;
    fn person<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
        person_id: &'a str,
        engagement_id: &'a str,
    ) -> PeopleExplorerFuture<'a, Value>;
    fn directory_options<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value>;
    fn staff<'a>(&'a self, actor: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value>;
    fn payroll<'a>(&'a self, actor: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value>;
    fn lifecycle<'a>(&'a self, actor: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value>;
    fn branding<'a>(&'a self, actor: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value>;
    fn administration<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value>;
    fn authority<'a>(&'a self, actor: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value>;
    fn history<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
        engagement_id: Option<&'a str>,
    ) -> PeopleExplorerFuture<'a, Value>;
}

/// Retained `organizationOverview(write, actor, search)` (Organization
/// owner). The full overview object travels as JSON.
pub trait OrganizationOverviewPort: Send + Sync {
    fn overview<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
        search: &'a PeopleExplorerSearch,
    ) -> PeopleExplorerFuture<'a, Value>;
}

/// Retained `staffSettings(write, actor)` (Operations owner):
/// `{levels, people, departments, canManage}`.
pub trait StaffSettingsPort: Send + Sync {
    fn staff_settings<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value>;
}

/// Retained `nativeListBrandProfiles(actor)` (Brand owner):
/// `{holding, branches, storefront}`.
pub trait BrandProfilesPort: Send + Sync {
    fn brand_profiles<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value>;
}

/// Retained `administrationAccess(actor)` (platform runtime owner).
/// Only `owner`/`manageOrganization` are consumed by the explorer
/// branding projection; the binding returns the full access object.
pub trait AdministrationAccessPort: Send + Sync {
    fn administration_access<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value>;
}

/// Retained `appointmentOverview(write, actor)` (Organization owner):
/// department-authority seats/history/policies/departments projection.
pub trait AppointmentOverviewPort: Send + Sync {
    fn appointment_overview<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value>;
}

/// Retained `workforcePurchaseControls(actor)` attach on `getPerson`
/// (Commercial owner). The binding owns enforcement-mode resolution:
/// `Ok(None)` omits the `workforcePurchase` key (TS `disabled` mode),
/// `Ok(Some(controls))` attaches `{newWork, settleExisting, history,
/// revision}`, and `Err` propagates exactly as the TS authority read
/// did (the explorer orchestrator swallows person errors to null).
pub trait WorkforcePurchaseControlsPort: Send + Sync {
    fn workforce_purchase_controls<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Option<Value>>;
}

/// Retained `effectiveGpoRules(actor)` rows for the lifecycle GPO
/// decoration (Identity Access owner, HTTP transport in TS). Each row
/// carries `id`, `position_id`, `connection_id` and
/// `directory_config_status`. Absent binding fails the lifecycle
/// branch closed; no empty-rules fallback is fabricated.
pub trait GpoRulesPort: Send + Sync {
    fn effective_gpo_rules<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Vec<Value>>;
}

/// Cross-owner bindings for `bounded_people_explorer_ports`. Every
/// field is optional: a missing binding fails its branch closed with
/// `unavailable` (never a TS fallback), except workforce controls,
/// whose absence omits the attach key (TS `disabled` parity).
#[derive(Clone, Default)]
pub struct PeopleExplorerBindings {
    pub organization: Option<Arc<dyn OrganizationOverviewPort>>,
    pub staff: Option<Arc<dyn StaffSettingsPort>>,
    pub branding: Option<Arc<dyn BrandProfilesPort>>,
    pub administration: Option<Arc<dyn AdministrationAccessPort>>,
    pub authority: Option<Arc<dyn AppointmentOverviewPort>>,
    pub workforce_purchase_controls: Option<Arc<dyn WorkforcePurchaseControlsPort>>,
    pub gpo_rules: Option<Arc<dyn GpoRulesPort>>,
}

fn on(tab: &str, name: &str) -> bool {
    tab.eq_ignore_ascii_case(name)
}

/// Retained pay-only person subset: a reader without `people.manage`
/// keeps only identity/pay-group fields and no leave/time detail.
fn pay_only_person(detail: Value) -> Value {
    let mut detail = match detail {
        Value::Object(map) => map,
        _ => return Value::Null,
    };
    if let Some(person) = detail.get_mut("person").and_then(Value::as_object_mut) {
        person.retain(|key, _| {
            matches!(
                key.as_str(),
                "id" | "engagement_id" | "engagement_version" | "pay_group_id" | "currency"
            )
        });
    }
    detail.insert("leave".to_owned(), json!([]));
    detail.insert("time".to_owned(), json!([]));
    detail.insert("recommendedPay".to_owned(), Value::Null);
    detail.insert("recommendedLeave".to_owned(), Value::Null);
    detail.insert("leaveAssignment".to_owned(), Value::Null);
    Value::Object(detail)
}

/// Retained: pay and private contact fields are sent only for the
/// authorized Compensation section.
fn strip_pay_fields(private_person: &mut Value) {
    if let Some(person) = private_person
        .get_mut("person")
        .and_then(Value::as_object_mut)
    {
        for key in [
            "base_amount_minor",
            "hourly_rate_minor",
            "compensation_effective_from",
            "pay_frequency",
        ] {
            person.remove(key);
        }
    }
    if let Some(object) = private_person.as_object_mut() {
        object.insert("revisions".to_owned(), json!([]));
        object.insert("recommendedPay".to_owned(), Value::Null);
    }
}

/// Retained branding props: profile fields spread, administration flags
/// projected, storefront limited to Holding-scope actors.
fn branding_props(
    branch: &Value,
    access: &Value,
    actor: &PeopleExplorerActor,
    slug: &str,
) -> Value {
    let mut out = Map::new();
    // `canonicalUiHref("/holdings/{slug}")` is the identity for a bare
    // workspace base (no workspace path remains to rewrite).
    out.insert("base".to_owned(), json!(format!("/holdings/{slug}")));
    if let Some(profile) = branch.as_object() {
        for (key, value) in profile {
            out.insert(key.clone(), value.clone());
        }
    }
    let flag = |key: &str| access.get(key).and_then(Value::as_bool).unwrap_or(false);
    let manage_organization = flag("manageOrganization");
    out.insert("canHolding".to_owned(), json!(flag("owner")));
    out.insert("canBranches".to_owned(), json!(manage_organization));
    out.insert(
        "canStorefront".to_owned(),
        json!(manage_organization && actor.scope_kind() == Some("holding")),
    );
    out.insert(
        "canReviewPublications".to_owned(),
        json!(actor.has("records.review") || actor.has("commerce.approve")),
    );
    Value::Object(out)
}

/// Retained `peopleExplorerDetail` orchestration. Branch reads run only
/// behind their retained gates; the person read swallows errors to null
/// and the payroll read to `[]`, exactly as the TS `Promise.all` arms did.
pub async fn people_explorer_detail<P: PeopleExplorerPorts + ?Sized>(
    ports: &P,
    request: PeopleExplorerDetailRequest<'_>,
) -> Result<Value, BusinessError> {
    let PeopleExplorerDetailRequest {
        actor,
        binding_id,
        holding_slug,
        kind,
        id,
        tab: tab_raw,
        archived,
        changes,
    } = request;
    let can_manage = actor.can_manage();
    let facts = ports
        .selection(
            actor,
            binding_id,
            kind,
            id,
            effective_archived(archived, can_manage),
        )
        .await?
        .ok_or_else(item_not_found)?;
    let local = facts.company_id == actor.company_id;
    let can_read_pay = actor.can_read_pay();
    let tabs = people_explorer_tabs(kind, local && can_manage, local && can_read_pay);
    let tab = tabs
        .iter()
        .find(|candidate| candidate.eq_ignore_ascii_case(tab_raw))
        .ok_or_else(tab_forbidden)?
        .to_owned();
    let search = PeopleExplorerSearch {
        person: facts.engagement_id.clone(),
        department: (kind == PeopleExplorerKind::Department).then(|| id.to_owned()),
        team: (kind == PeopleExplorerKind::Team).then(|| id.to_owned()),
        tab: tab.to_ascii_lowercase(),
        changes: if on(tab, "changes") || on(tab, "settings") {
            changes.to_vec()
        } else {
            Vec::new()
        },
    };
    let selected_person = facts.person_id.is_some();
    let restricted_detail = selected_person && local && (can_manage || can_read_pay);
    let organization = if local
        && (can_manage
            || (can_read_pay && kind == PeopleExplorerKind::Position && on(tab, "compensation")))
    {
        ports.organization(actor, &search).await?
    } else {
        Value::Null
    };
    let mut private_person = if restricted_detail {
        match ports
            .person(
                actor,
                facts.person_id.as_deref().unwrap_or_default(),
                facts.engagement_id.as_deref().unwrap_or_default(),
            )
            .await
        {
            Ok(detail) if can_manage => detail,
            Ok(detail) => pay_only_person(detail),
            Err(_) => Value::Null,
        }
    } else {
        Value::Null
    };
    let editor_nodes = if restricted_detail && can_manage && on(tab, "profile") {
        ports.directory_options(actor).await?
    } else {
        json!([])
    };
    let staff_options = if restricted_detail && can_manage && on(tab, "profile") {
        ports.staff(actor).await?
    } else {
        Value::Null
    };
    let groups = if restricted_detail && on(tab, "compensation") {
        ports.payroll(actor).await.unwrap_or_else(|_| json!([]))
    } else {
        json!([])
    };
    let lifecycle = if can_manage
        && local
        && ((restricted_detail && (on(tab, "employment") || on(tab, "history")))
            || on(tab, "settings"))
    {
        ports.lifecycle(actor).await?
    } else {
        Value::Null
    };
    let branding = if can_manage && local && on(tab, "settings") {
        let branch = ports.branding(actor).await?;
        let access = ports.administration(actor).await?;
        Some((branch, access))
    } else {
        None
    };
    let authority = if can_manage && local && (search.department.is_some() || search.team.is_some())
    {
        ports.authority(actor).await?
    } else {
        Value::Null
    };
    let history = if !private_person.is_null() && on(tab, "history") {
        let engagement = private_person
            .get("person")
            .and_then(|person| person.get("engagement_id"))
            .and_then(Value::as_str);
        ports.history(actor, engagement).await?
    } else {
        json!([])
    };
    let branding = match (&branding, &organization) {
        (Some((branch, access)), organization) if !organization.is_null() => {
            branding_props(branch, access, actor, holding_slug)
        }
        _ => Value::Null,
    };
    if !private_person.is_null() && !on(tab, "compensation") {
        strip_pay_fields(&mut private_person);
    }
    let mut out = Map::new();
    out.insert(
        "selection".to_owned(),
        json!({"kind": kind.as_str(), "id": id}),
    );
    out.insert("tab".to_owned(), json!(tab));
    out.insert("tabs".to_owned(), json!(tabs));
    out.insert("privatePerson".to_owned(), private_person);
    out.insert("organization".to_owned(), organization);
    out.insert("groups".to_owned(), groups);
    out.insert("editorNodes".to_owned(), editor_nodes);
    out.insert("staffOptions".to_owned(), staff_options);
    out.insert("lifecycle".to_owned(), lifecycle);
    out.insert("history".to_owned(), history);
    out.insert("branding".to_owned(), branding);
    out.insert("authority".to_owned(), authority);
    Ok(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::native_r3_people_explorer_detail::unavailable;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Fake {
        facts: Option<PeopleExplorerFacts>,
        calls: Arc<Mutex<Vec<String>>>,
        archived: Arc<Mutex<Vec<bool>>>,
        changes: Arc<Mutex<Vec<(String, String)>>>,
        fail_person: bool,
        fail_payroll: bool,
    }

    impl Fake {
        fn mark(&self, name: &str) {
            self.calls.lock().unwrap().push(name.to_owned());
        }
        fn called(&self, name: &str) -> bool {
            self.calls.lock().unwrap().iter().any(|c| c == name)
        }
    }

    impl PeopleExplorerPorts for Fake {
        fn selection<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
            _: &'a str,
            _: PeopleExplorerKind,
            _: &'a str,
            archived: bool,
        ) -> PeopleExplorerFuture<'a, Option<PeopleExplorerFacts>> {
            self.archived.lock().unwrap().push(archived);
            let facts = self.facts.clone();
            Box::pin(async move { Ok(facts) })
        }
        fn organization<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
            search: &'a PeopleExplorerSearch,
        ) -> PeopleExplorerFuture<'a, Value> {
            self.mark("organization");
            *self.changes.lock().unwrap() = search.changes.clone();
            Box::pin(async move { Ok(json!({"id": "org-1"})) })
        }
        fn person<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
            _: &'a str,
            _: &'a str,
        ) -> PeopleExplorerFuture<'a, Value> {
            self.mark("person");
            let fail = self.fail_person;
            Box::pin(async move {
                if fail {
                    Err(unavailable())
                } else {
                    Ok(json!({
                        "person": {"id": "p-1", "engagement_id": "e-1", "engagement_version": 3,
                            "pay_group_id": "g-1", "currency": "THB", "base_amount_minor": 100,
                            "hourly_rate_minor": 5, "compensation_effective_from": "2026-01-01",
                            "pay_frequency": "monthly", "legal_name": "Ada"},
                        "revisions": [{"id": "r-1"}], "recommendedPay": {"amount": 100},
                        "leave": [{"id": "l-1"}], "time": [{"id": "t-1"}]
                    }))
                }
            })
        }
        fn directory_options<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
        ) -> PeopleExplorerFuture<'a, Value> {
            self.mark("directoryOptions");
            Box::pin(async move { Ok(json!([{"id": "n-1"}])) })
        }
        fn staff<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
            self.mark("staff");
            Box::pin(async move { Ok(json!({"levels": []})) })
        }
        fn payroll<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
            self.mark("payroll");
            let fail = self.fail_payroll;
            Box::pin(async move {
                if fail {
                    Err(unavailable())
                } else {
                    Ok(json!([{"id": "g-1"}]))
                }
            })
        }
        fn lifecycle<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
            self.mark("lifecycle");
            Box::pin(async move { Ok(json!({"settings": {}})) })
        }
        fn branding<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
            self.mark("branding");
            Box::pin(async move { Ok(json!({"brandName": "Acme"})) })
        }
        fn administration<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
        ) -> PeopleExplorerFuture<'a, Value> {
            self.mark("administration");
            Box::pin(async move { Ok(json!({"owner": true, "manageOrganization": true})) })
        }
        fn authority<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
            self.mark("authority");
            Box::pin(async move { Ok(json!({"id": "seat-1"})) })
        }
        fn history<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
            engagement: Option<&'a str>,
        ) -> PeopleExplorerFuture<'a, Value> {
            self.mark("history");
            let engagement = engagement.map(str::to_owned);
            Box::pin(async move { Ok(json!([{"engagement_id": engagement}])) })
        }
    }

    fn actor(permissions: &[&str]) -> PeopleExplorerActor {
        PeopleExplorerActor {
            holding_id: "h-1".into(),
            scope_holding_id: Some("h-1".into()),
            scope_company_id: Some("c-1".into()),
            company_id: "c-1".into(),
            user_id: "u-1".into(),
            assignment_id: "a-1".into(),
            role: Some("holding_owner".into()),
            assignment_scope: Some("holding".into()),
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
            branch_id: None,
            department_id: None,
        }
    }

    fn person_facts() -> PeopleExplorerFacts {
        PeopleExplorerFacts {
            company_id: "c-1".into(),
            person_id: Some("p-1".into()),
            engagement_id: Some("e-1".into()),
        }
    }

    #[tokio::test]
    async fn manage_profile_strips_pay_and_gates_sections() {
        let fake = Fake {
            facts: Some(person_facts()),
            ..Fake::default()
        };
        let who = actor(&["people.manage"]);
        let detail = people_explorer_detail(
            &fake,
            PeopleExplorerDetailRequest {
                actor: &who,
                binding_id: "h-1",
                holding_slug: "acme",
                kind: PeopleExplorerKind::Person,
                id: "e-1",
                tab: "profile",
                archived: false,
                changes: &[],
            },
        )
        .await
        .unwrap();
        assert_eq!(detail["tab"], json!("Profile"));
        assert!(fake.called("organization"));
        assert!(fake.called("directoryOptions"));
        assert!(fake.called("staff"));
        assert!(!fake.called("lifecycle"));
        assert!(!fake.called("history"));
        let person = &detail["privatePerson"]["person"];
        assert!(person.get("base_amount_minor").is_none());
        assert!(person.get("pay_frequency").is_none());
        assert_eq!(detail["privatePerson"]["revisions"], json!([]));
        assert_eq!(detail["privatePerson"]["recommendedPay"], Value::Null);
        assert_eq!(detail["groups"], json!([]));
    }

    #[tokio::test]
    async fn pay_only_compensation_gets_subset_and_groups() {
        let fake = Fake {
            facts: Some(person_facts()),
            ..Fake::default()
        };
        let who = actor(&["people.compensation.read"]);
        let detail = people_explorer_detail(
            &fake,
            PeopleExplorerDetailRequest {
                actor: &who,
                binding_id: "h-1",
                holding_slug: "acme",
                kind: PeopleExplorerKind::Person,
                id: "e-1",
                tab: "Compensation",
                archived: true,
                changes: &[],
            },
        )
        .await
        .unwrap();
        // Archived selections are manage-gated before the port runs.
        assert_eq!(*fake.archived.lock().unwrap(), vec![false]);
        assert!(fake.called("payroll"));
        assert!(!fake.called("organization"));
        assert!(!fake.called("directoryOptions"));
        let person = &detail["privatePerson"]["person"];
        assert_eq!(person["currency"], json!("THB"));
        assert!(person.get("legal_name").is_none());
        assert!(person.get("base_amount_minor").is_none());
        assert_eq!(detail["privatePerson"]["leave"], json!([]));
        assert_eq!(detail["privatePerson"]["time"], json!([]));
        assert_eq!(detail["privatePerson"]["recommendedLeave"], Value::Null);
        // Retained subset keeps detail revisions on Compensation.
        assert_eq!(detail["privatePerson"]["revisions"], json!([{"id": "r-1"}]));
        assert_eq!(detail["groups"], json!([{"id": "g-1"}]));
    }

    #[tokio::test]
    async fn settings_branding_props_and_change_forwarding() {
        let fake = Fake {
            facts: Some(PeopleExplorerFacts {
                company_id: "c-1".into(),
                person_id: None,
                engagement_id: None,
            }),
            ..Fake::default()
        };
        let who = actor(&["people.manage", "records.review"]);
        let changes = vec![("changeId".to_owned(), "change-1".to_owned())];
        let detail = people_explorer_detail(
            &fake,
            PeopleExplorerDetailRequest {
                actor: &who,
                binding_id: "h-1",
                holding_slug: "acme",
                kind: PeopleExplorerKind::Company,
                id: "c-1",
                tab: "settings",
                archived: false,
                changes: &changes,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            detail["branding"],
            json!({"base": "/holdings/acme", "brandName": "Acme", "canHolding": true,
                "canBranches": true, "canStorefront": true, "canReviewPublications": true})
        );
        assert!(fake.called("lifecycle"));
        assert_eq!(
            *fake.changes.lock().unwrap(),
            vec![("changeId".to_owned(), "change-1".to_owned())]
        );
        assert_eq!(detail["authority"], Value::Null);
    }

    #[tokio::test]
    async fn item_not_found_tab_forbidden_and_swallowed_reads() {
        let who = actor(&["people.manage"]);
        let missing = Fake::default();
        let error = people_explorer_detail(
            &missing,
            PeopleExplorerDetailRequest {
                actor: &who,
                binding_id: "h-1",
                holding_slug: "acme",
                kind: PeopleExplorerKind::Person,
                id: "e-9",
                tab: "profile",
                archived: false,
                changes: &[],
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "EXPLORER_ITEM_NOT_FOUND");

        let fake = Fake {
            facts: Some(person_facts()),
            fail_person: true,
            fail_payroll: true,
            ..Fake::default()
        };
        let pay_only = actor(&["people.compensation.read"]);
        let error = people_explorer_detail(
            &fake,
            PeopleExplorerDetailRequest {
                actor: &pay_only,
                binding_id: "h-1",
                holding_slug: "acme",
                kind: PeopleExplorerKind::Person,
                id: "e-1",
                tab: "history",
                archived: false,
                changes: &[],
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "EXPLORER_TAB_FORBIDDEN");

        let detail = people_explorer_detail(
            &fake,
            PeopleExplorerDetailRequest {
                actor: &pay_only,
                binding_id: "h-1",
                holding_slug: "acme",
                kind: PeopleExplorerKind::Person,
                id: "e-1",
                tab: "compensation",
                archived: false,
                changes: &[],
            },
        )
        .await
        .unwrap();
        assert_eq!(detail["privatePerson"], Value::Null);
        assert_eq!(detail["groups"], json!([]));
    }
}
