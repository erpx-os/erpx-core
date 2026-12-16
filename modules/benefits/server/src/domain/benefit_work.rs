//! Native Benefits election work-queue row policy.
//!
//! This is the native successor of the retained TypeScript `benefitWork`
//! (`adapters/benefits-native-read.ts`) over the native workspace elections
//! read: the workspace actor policy, `people.benefits` history entitlement,
//! worker resolution, reviewer/self scope and People legal-name projection
//! are applied by the application use case exactly as the workspace read
//! applied them; this module validates the election rows (including the
//! per-election `acknowledged_by` the workspace list does not carry) and
//! pre-filters `released`/`cancelled` before the retained
//! `benefitWorkItems` mapping (`domain/benefits.ts`) is applied verbatim:
//! review statuses, can-act, queue, relationships, title/detail/href and
//! next action.
//!
//! Purchase facts stay binding-supplied: the caller supplies the
//! [`BenefitsPurchaseControls`] (or, at the Work Projection probe, only its
//! settle-existing fact) and this module applies the retained redaction
//! byte-for-byte — without settle-existing authority the items stay visible
//! but lose their action fact, their `todo` queue and their `approval`
//! relationship. A purchase without history contributes no items at all
//! ([`purchase_visible`]); the application use case additionally maps the
//! workspace history refusal itself to an empty queue.
//!
//! Branch/department never scope these rows: the retained workspace
//! elections read is Company-scoped and then reviewer- (all Company
//! persons) or self-scoped (the actor's current worker Person), exactly
//! like the workspace it is derived from. The workforce branch/department
//! scope belongs to the generic record-purchases `visible()` policy, not
//! to `benefitWork`.
//!
//! The dependent leg below is the retained workspace dependents read
//! those election rows were carried alongside: always scoped to the
//! actor's current worker Person (never reviewer-widened), every status
//! retained, with the sensitive-policy owner rules (`benefit_dependent`
//! read = owner or document reader, write = owner while `pending`)
//! exposed as row facts rather than a new scope authority. Branch/
//! department scoping stays with the Files sensitive-policy family
//! point read, which is a different surface from this work read.

use crate::domain::workspace::{
    ordered, source_invalid, too_large, valid_identifier, valid_name, BenefitDependentRow,
    BenefitElectionRow, BenefitsActor, BenefitsPurchaseControls, BenefitsWorker, DEPENDENT_LIMIT,
    ELECTION_LIMIT, NAME_LIMIT,
};
use erpx_platform_shared_server::public::BusinessError;
use std::collections::BTreeSet;

/// One active election work row: the validated workspace election plus the
/// per-election acknowledger the workspace list projection omits. This is
/// field-for-field the row the Work Projection `benefit_rows` probe
/// consumes (`BenefitElectionWorkRow` there wraps the same
/// [`BenefitElectionRow`]).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BenefitWorkElectionRow {
    pub election: BenefitElectionRow,
    pub acknowledged_by: Option<String>,
}

/// The bound work read: the active election rows plus the workspace
/// purchase settle-existing fact. `None` is disabled enforcement (or no
/// purchase requirement), which the retained redaction leaves untouched.
#[derive(Clone, Debug, PartialEq)]
pub struct BenefitWorkRows {
    pub rows: Vec<BenefitWorkElectionRow>,
    pub settle_existing: Option<bool>,
}

impl BenefitWorkRows {
    pub fn empty(settle_existing: Option<bool>) -> Self {
        Self {
            rows: Vec::new(),
            settle_existing,
        }
    }
}

/// One validated dependent work row: the workspace dependent row the
/// retained TypeScript `benefitWork` read carried server-side. The
/// retained adapter emitted no dependent work *items*; dependents fed
/// only its `actorPerson` derivation (`dependents[0].person_id`, the
/// actor's current worker Person, since the workspace dependent read is
/// always self-scoped) and the sensitive-policy owner rules below. This
/// row therefore exposes the retained dependent transition/proof facts
/// for a Work Projection mapper instead of inventing a retained item
/// type or id.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BenefitWorkDependentRow {
    pub dependent: BenefitDependentRow,
}

/// The bound dependent work read: the actor's own validated dependent
/// rows (every retained status, in workspace order) plus the workspace
/// purchase settle-existing fact. `None` is disabled enforcement (or no
/// purchase requirement), which the retained redaction leaves untouched.
#[derive(Clone, Debug, PartialEq)]
pub struct BenefitDependentWorkRows {
    pub rows: Vec<BenefitWorkDependentRow>,
    pub settle_existing: Option<bool>,
}

impl BenefitDependentWorkRows {
    pub fn empty(settle_existing: Option<bool>) -> Self {
        Self {
            rows: Vec::new(),
            settle_existing,
        }
    }
}

/// The retained `actorPerson` dependents leg: the first dependent row's
/// Person (workspace order), when the actor has any dependent. `None`
/// mirrors the hand-off to the retained elections fallback, which the
/// native election work port replaces with direct worker resolution.
pub fn dependent_actor_person_id(rows: &[BenefitWorkDependentRow]) -> Option<&str> {
    rows.first().map(|row| row.dependent.person_id.as_str())
}

/// Retained `benefitWork` pre-filter: `released` and `cancelled` elections
/// never reach the work mapping. Applied after workspace validation, so an
/// invalid terminal row still fails the read closed exactly as the native
/// workspace read failed before `benefitWork` filtered it.
pub fn is_work_status(status: &str) -> bool {
    status != "released" && status != "cancelled"
}

impl BenefitWorkElectionRow {
    /// Retained review statuses (`submitted`/`acknowledged`): these carry
    /// the `approval` relationship and the reviewer can-act rule.
    pub fn is_review(&self) -> bool {
        matches!(self.election.status.as_str(), "submitted" | "acknowledged")
    }

    /// Retained `canAct`: review rows are actionable by a reviewer who has
    /// not already acknowledged this election; other rows are actionable
    /// only by their own Person (`actor_person_id` is the Work Projection
    /// caller's current Person, `""` when the actor has none, mirroring
    /// the retained Rust mapper).
    pub fn can_act(&self, actor_person_id: &str, actor_user_id: &str, can_review: bool) -> bool {
        if self.is_review() {
            can_review
                && (self.election.status != "acknowledged"
                    || self.acknowledged_by.as_deref() != Some(actor_user_id))
        } else {
            self.election.person_id == actor_person_id
        }
    }

    pub fn queue(
        &self,
        actor_person_id: &str,
        actor_user_id: &str,
        can_review: bool,
    ) -> &'static str {
        if self.can_act(actor_person_id, actor_user_id, can_review) {
            "todo"
        } else {
            "waiting"
        }
    }

    /// Retained relationships: `requested` for the actor's own Person,
    /// `team` otherwise, plus `approval` on review rows.
    pub fn relationships(&self, actor_person_id: &str) -> Vec<&'static str> {
        let mut values = vec![if self.election.person_id == actor_person_id {
            "requested"
        } else {
            "team"
        }];
        if self.is_review() {
            values.push("approval");
        }
        values
    }

    pub fn title(&self) -> String {
        format!("Benefits · {}", self.election.plan_name)
    }

    pub fn detail(&self) -> String {
        format!("{} · {}", self.election.employee_name, self.election.status)
    }

    pub fn href(&self) -> String {
        format!("/benefits/{}", self.election.id)
    }

    pub fn next_action(&self) -> &'static str {
        match self.election.status.as_str() {
            "elected" => "Submit election",
            "submitted" => "Record provider acknowledgement",
            _ => "Release payroll input",
        }
    }

    /// The exact presentation fields the retained mapping emitted. The
    /// retained item set no `dueAt`, `responsibleQueue` or `blocker`, so
    /// `due_at`/`blocker` stay `None` and no responsible queue is invented;
    /// a Work Projection mapper that populates its presentation record
    /// must derive any responsible-queue label from
    /// [`Self::relationships`]/[`Self::queue`] itself.
    pub fn presentation(&self) -> BenefitWorkPresentation {
        BenefitWorkPresentation {
            title: self.title(),
            detail: self.detail(),
            status: self.election.status.clone(),
            due_at: None,
            next_action: self.next_action().to_owned(),
            blocker: None,
            href: self.href(),
        }
    }

    /// Purchase-redacted action fact, mirroring the retained `benefitWork`
    /// overlay: with a purchase lacking settle-existing authority every
    /// row loses its action fact.
    pub fn purchase_can_act(
        &self,
        actor_person_id: &str,
        actor_user_id: &str,
        can_review: bool,
        purchase: Option<&BenefitsPurchaseControls>,
    ) -> bool {
        if purchase_contribution_redacted(purchase) {
            false
        } else {
            self.can_act(actor_person_id, actor_user_id, can_review)
        }
    }

    /// Purchase-redacted queue: redacted rows always wait.
    pub fn purchase_queue(
        &self,
        actor_person_id: &str,
        actor_user_id: &str,
        can_review: bool,
        purchase: Option<&BenefitsPurchaseControls>,
    ) -> &'static str {
        if purchase_contribution_redacted(purchase) {
            "waiting"
        } else {
            self.queue(actor_person_id, actor_user_id, can_review)
        }
    }

    /// Purchase-redacted relationships: redaction strips `approval` and
    /// keeps the `requested`/`team` base relationship.
    pub fn purchase_relationships(
        &self,
        actor_person_id: &str,
        purchase: Option<&BenefitsPurchaseControls>,
    ) -> Vec<&'static str> {
        let mut values = self.relationships(actor_person_id);
        if purchase_contribution_redacted(purchase) {
            values.retain(|value| *value != "approval");
        }
        values
    }
}

impl BenefitWorkDependentRow {
    pub fn is_pending(&self) -> bool {
        self.dependent.status == "pending"
    }

    /// The sensitive-policy owner fact (`benefit_dependent_scope`
    /// `is_owner`): the row belongs to the caller's current Person.
    /// Validated work rows are always the actor's own, so this is true
    /// exactly when the caller passes the worker Person it resolved.
    pub fn is_owner(&self, actor_person_id: &str) -> bool {
        self.dependent.person_id == actor_person_id
    }

    /// The retained owner write rule for dependent proof attachment
    /// (`benefit_dependent_scope` write leg and the workspace proof
    /// panel): the owner may manage proof only while `pending`.
    /// Reviewer document managers retain their own sensitive-policy leg
    /// and are not represented here.
    pub fn owner_can_write_proof(&self, actor_person_id: &str) -> bool {
        self.is_owner(actor_person_id) && self.is_pending()
    }

    /// Retained reviewer action on a dependent row, mirroring the
    /// workspace transition gates (`benefitActionAllowed`): `pending`
    /// rows can be verified/rejected by a reviewer other than their
    /// creator (independent review), and `verified` rows can be removed
    /// by a reviewer. The rows are already self-validated, so the
    /// reviewer right does not depend on the Person match; the
    /// parameter keeps the election mapper's call shape.
    pub fn can_act(&self, _actor_person_id: &str, actor_user_id: &str, can_review: bool) -> bool {
        if !can_review {
            return false;
        }
        match self.dependent.status.as_str() {
            "pending" => self.dependent.created_by != actor_user_id,
            "verified" => true,
            _ => false,
        }
    }

    pub fn queue(
        &self,
        actor_person_id: &str,
        actor_user_id: &str,
        can_review: bool,
    ) -> &'static str {
        if self.can_act(actor_person_id, actor_user_id, can_review) {
            "todo"
        } else {
            "waiting"
        }
    }

    /// Retained relationships, mirroring the election mapping: `requested`
    /// for the actor's own Person, `team` otherwise, plus `approval`
    /// while the dependent awaits verification (`pending`).
    pub fn relationships(&self, actor_person_id: &str) -> Vec<&'static str> {
        let mut values = vec![if self.is_owner(actor_person_id) {
            "requested"
        } else {
            "team"
        }];
        if self.is_pending() {
            values.push("approval");
        }
        values
    }

    pub fn title(&self) -> String {
        format!("Benefits · {}", self.dependent.name)
    }

    pub fn detail(&self) -> String {
        format!(
            "{} · {}",
            self.dependent.relationship, self.dependent.status
        )
    }

    /// Dependents have no retained detail route (the election detail is
    /// the only `/benefits/{id}` page); their surface is the enrollment
    /// workspace.
    pub fn href(&self) -> String {
        "/benefits".to_owned()
    }

    /// Next-action labels are the retained dependent transition labels
    /// (`Verify dependent` / `Remove dependent`); terminal rows have no
    /// retained dependent action.
    pub fn next_action(&self) -> &'static str {
        match self.dependent.status.as_str() {
            "pending" => "Verify dependent",
            "verified" => "Remove dependent",
            _ => "No further action",
        }
    }

    /// The presentation fields a Work Projection mapper can consume
    /// without re-deriving owner facts. `due_at`/`blocker` stay `None`,
    /// exactly as the retained election mapping never set them.
    pub fn presentation(&self) -> BenefitDependentWorkPresentation {
        BenefitDependentWorkPresentation {
            title: self.title(),
            detail: self.detail(),
            status: self.dependent.status.clone(),
            due_at: None,
            next_action: self.next_action().to_owned(),
            blocker: None,
            href: self.href(),
        }
    }

    /// Purchase-redacted action fact: existing dependent actions require
    /// settle-existing authority (`benefitActionAllowed`), so a purchase
    /// without it always loses the action fact.
    pub fn purchase_can_act(
        &self,
        actor_person_id: &str,
        actor_user_id: &str,
        can_review: bool,
        purchase: Option<&BenefitsPurchaseControls>,
    ) -> bool {
        if purchase_contribution_redacted(purchase) {
            false
        } else {
            self.can_act(actor_person_id, actor_user_id, can_review)
        }
    }

    pub fn purchase_queue(
        &self,
        actor_person_id: &str,
        actor_user_id: &str,
        can_review: bool,
        purchase: Option<&BenefitsPurchaseControls>,
    ) -> &'static str {
        if purchase_contribution_redacted(purchase) {
            "waiting"
        } else {
            self.queue(actor_person_id, actor_user_id, can_review)
        }
    }

    pub fn purchase_relationships(
        &self,
        actor_person_id: &str,
        purchase: Option<&BenefitsPurchaseControls>,
    ) -> Vec<&'static str> {
        let mut values = self.relationships(actor_person_id);
        if purchase_contribution_redacted(purchase) {
            values.retain(|value| *value != "approval");
        }
        values
    }
}

/// The presentation fields of one dependent work row. `due_at` and
/// `blocker` are always `None`: no retained mapping set them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BenefitDependentWorkPresentation {
    pub title: String,
    pub detail: String,
    pub status: String,
    pub due_at: Option<i64>,
    pub next_action: String,
    pub blocker: Option<String>,
    pub href: String,
}

/// The presentation fields of one retained benefit work item. `due_at` and
/// `blocker` are always `None`: the retained mapping never set them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BenefitWorkPresentation {
    pub title: String,
    pub detail: String,
    pub status: String,
    pub due_at: Option<i64>,
    pub next_action: String,
    pub blocker: Option<String>,
    pub href: String,
}

fn purchase_contribution_redacted(purchase: Option<&BenefitsPurchaseControls>) -> bool {
    purchase.is_some_and(|purchase| !purchase.settle_existing)
}

/// Retained history gate: a purchase without history contributes no items
/// at all. `None` (disabled enforcement) leaves the rows untouched.
pub fn purchase_visible(purchase: Option<&BenefitsPurchaseControls>) -> bool {
    purchase.is_none_or(|purchase| purchase.history)
}

/// The settle-existing fact a Work Projection binding supplies from the
/// same purchase controls: `None` leaves the retained redaction untouched.
pub fn settle_existing_of(purchase: Option<&BenefitsPurchaseControls>) -> Option<bool> {
    purchase.map(|purchase| purchase.settle_existing)
}

/// Fill the work-row employee names through the People legal-name port.
/// Exactly one current name for every distinct election Person is
/// required, mirroring the workspace projection.
pub(crate) fn apply_work_employee_names(
    rows: &mut [BenefitWorkElectionRow],
    names: Vec<(String, String)>,
) -> Result<(), BusinessError> {
    let mut requested = BTreeSet::new();
    for row in rows.iter() {
        requested.insert(row.election.person_id.clone());
    }
    if names.len() != requested.len() {
        return Err(source_invalid());
    }
    let mut resolved = std::collections::BTreeMap::new();
    for (person_id, name) in names {
        if !requested.contains(&person_id)
            || !valid_name(&name, NAME_LIMIT)
            || resolved.insert(person_id, name).is_some()
        {
            return Err(source_invalid());
        }
    }
    for row in rows.iter_mut() {
        let Some(name) = resolved.get(&row.election.person_id) else {
            return Err(source_invalid());
        };
        row.election.employee_name = name.clone();
    }
    Ok(())
}

/// Validate the workspace election rows exactly as `validate_workspace`
/// did (Company scope, self/reviewer scope, row shapes, deterministic
/// `updated_at DESC, id` order, uniqueness and the `ELECTION_LIMIT`
/// bound), validate each `acknowledged_by`, then retain only the active
/// work statuses in the workspace order.
pub fn validate_work_rows(
    actor: &BenefitsActor,
    worker: Option<&BenefitsWorker>,
    reviewer: bool,
    rows: Vec<BenefitWorkElectionRow>,
) -> Result<Vec<BenefitWorkElectionRow>, BusinessError> {
    if rows.len() > ELECTION_LIMIT {
        return Err(too_large());
    }
    if !ordered(
        &rows,
        |row| row.election.updated_at,
        |row| row.election.id.as_str(),
    ) {
        return Err(source_invalid());
    }
    let mut seen = BTreeSet::new();
    for row in &rows {
        row.election.validate(actor, worker, reviewer)?;
        if row
            .acknowledged_by
            .as_deref()
            .is_some_and(|value| !valid_identifier(value))
            || !seen.insert(row.election.id.clone())
        {
            return Err(source_invalid());
        }
    }
    Ok(rows
        .into_iter()
        .filter(|row| is_work_status(&row.election.status))
        .collect())
}

/// Validate the workspace dependent rows exactly as `validate_workspace`
/// did for its dependents leg (Company scope, the current worker's own
/// Person — dependents are never reviewer-widened — row shapes,
/// deterministic `updated_at DESC, id` order, uniqueness and the
/// `DEPENDENT_LIMIT` bound). Unlike elections there is no status
/// pre-filter: the retained workspace returned every dependent status
/// and `actorPerson` read the first row, so every validated row is
/// retained here in workspace order.
pub fn validate_dependent_work_rows(
    actor: &BenefitsActor,
    worker: Option<&BenefitsWorker>,
    rows: Vec<BenefitWorkDependentRow>,
) -> Result<Vec<BenefitWorkDependentRow>, BusinessError> {
    if rows.len() > DEPENDENT_LIMIT {
        return Err(too_large());
    }
    if !ordered(
        &rows,
        |row| row.dependent.updated_at,
        |row| row.dependent.id.as_str(),
    ) {
        return Err(source_invalid());
    }
    let mut seen = BTreeSet::new();
    for row in &rows {
        row.dependent.validate(actor, worker)?;
        if !seen.insert(row.dependent.id.clone()) {
            return Err(source_invalid());
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::workspace::BenefitsActor;
    use erpx_platform_shared_server::public::CompanyId;

    fn actor() -> BenefitsActor {
        BenefitsActor {
            user_id: "actor-user".into(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: None,
            department_id: None,
            permissions: vec!["records.read".into(), "benefits.review".into()],
            modules: vec!["benefits".into()],
            work_context: "a".repeat(64),
            expires_at: i64::MAX,
        }
    }

    fn worker() -> BenefitsWorker {
        BenefitsWorker {
            person_id: "person-owner".into(),
            engagement_id: "engagement-owner".into(),
        }
    }

    fn row(
        status: &str,
        person_id: &str,
        acknowledged_by: Option<&str>,
        updated_at: i64,
    ) -> BenefitWorkElectionRow {
        BenefitWorkElectionRow {
            election: BenefitElectionRow {
                id: format!("election-{status}-{person_id}"),
                company_id: "company".into(),
                person_id: person_id.into(),
                engagement_id: "engagement-owner".into(),
                plan_id: "plan-family".into(),
                plan_name: "Family medical plan".into(),
                employee_name: "Synthetic Owner".into(),
                plan_version: 1,
                window_id: "window-annual".into(),
                window_version: 1,
                coverage_type: "family".into(),
                currency: "THB".into(),
                employee_deduction_minor: 12_550,
                employer_cost_minor: 30_000,
                effective_from: "2027-01-01".into(),
                effective_to: Some("2027-12-31".into()),
                status: status.into(),
                version: 1,
                created_at: 10,
                updated_at,
            },
            acknowledged_by: acknowledged_by.map(str::to_owned),
        }
    }

    #[test]
    fn presentation_and_mapping_match_benefit_work_items_exactly() {
        let elected = row("elected", "person-owner", None, 50);
        let shown = elected.presentation();
        assert_eq!(shown.title, "Benefits · Family medical plan");
        assert_eq!(shown.detail, "Synthetic Owner · elected");
        assert_eq!(shown.status, "elected");
        assert_eq!(shown.due_at, None);
        assert_eq!(shown.next_action, "Submit election");
        assert_eq!(shown.blocker, None);
        assert_eq!(shown.href, format!("/benefits/{}", elected.election.id));
        assert!(elected.can_act("person-owner", "actor-user", false));
        assert_eq!(elected.queue("person-owner", "actor-user", false), "todo");
        assert_eq!(elected.relationships("person-owner"), vec!["requested"]);
        assert!(!elected.can_act("person-other", "actor-user", false));
        assert_eq!(elected.relationships("person-other"), vec!["team"]);

        let submitted = row("submitted", "person-other", None, 40);
        assert_eq!(submitted.next_action(), "Record provider acknowledgement");
        assert!(submitted.can_act("person-owner", "actor-user", true));
        assert!(!submitted.can_act("person-owner", "actor-user", false));
        assert_eq!(
            submitted.relationships("person-owner"),
            vec!["team", "approval"]
        );
        assert_eq!(submitted.queue("person-owner", "actor-user", true), "todo");

        let acknowledged = row("acknowledged", "person-other", Some("actor-user"), 30);
        assert_eq!(acknowledged.next_action(), "Release payroll input");
        // The reviewer who already acknowledged cannot act again.
        assert!(!acknowledged.can_act("person-owner", "actor-user", true));
        let acknowledged_other = row("acknowledged", "person-other", Some("someone-else"), 30);
        assert!(acknowledged_other.can_act("person-owner", "actor-user", true));
        let acknowledged_none = row("acknowledged", "person-other", None, 30);
        assert!(acknowledged_none.can_act("person-owner", "actor-user", true));
        assert_eq!(
            acknowledged.relationships("person-other"),
            vec!["requested", "approval"]
        );
    }

    #[test]
    fn purchase_redaction_matches_benefit_work_overlay() {
        let draining = BenefitsPurchaseControls {
            new_work: true,
            settle_existing: false,
            history: true,
            revision: "7".into(),
        };
        let submitted = row("submitted", "person-owner", None, 40);
        assert!(purchase_visible(None));
        assert!(purchase_visible(Some(&draining)));
        assert!(!purchase_visible(Some(&BenefitsPurchaseControls {
            history: false,
            ..draining.clone()
        })));
        assert_eq!(settle_existing_of(None), None);
        assert_eq!(settle_existing_of(Some(&draining)), Some(false));

        assert!(!submitted.purchase_can_act("person-owner", "actor-user", true, Some(&draining)));
        assert_eq!(
            submitted.purchase_queue("person-owner", "actor-user", true, Some(&draining)),
            "waiting"
        );
        assert_eq!(
            submitted.purchase_relationships("person-owner", Some(&draining)),
            vec!["requested"]
        );

        let settled = BenefitsPurchaseControls {
            settle_existing: true,
            ..draining
        };
        for purchase in [None, Some(&settled)] {
            assert!(submitted.purchase_can_act("person-owner", "actor-user", true, purchase));
            assert_eq!(
                submitted.purchase_queue("person-owner", "actor-user", true, purchase),
                "todo"
            );
            assert_eq!(
                submitted.purchase_relationships("person-owner", purchase),
                vec!["requested", "approval"]
            );
        }
    }

    #[test]
    fn validation_filters_released_and_cancelled_after_workspace_checks() {
        let rows = vec![
            row("elected", "person-owner", None, 50),
            row("released", "person-owner", Some("reviewer"), 40),
            row("cancelled", "person-owner", None, 30),
            row("acknowledged", "person-owner", Some("reviewer"), 20),
        ];
        let active = validate_work_rows(&actor(), Some(&worker()), false, rows).unwrap();
        assert_eq!(
            active
                .iter()
                .map(|row| row.election.status.as_str())
                .collect::<Vec<_>>(),
            vec!["elected", "acknowledged"]
        );
        assert!(!is_work_status("released"));
        assert!(!is_work_status("cancelled"));
        assert!(is_work_status("elected"));

        // A malformed terminal row still fails closed, as the workspace did.
        let mut bad = row("released", "person-owner", None, 40);
        bad.election.currency = "thb".into();
        assert_eq!(
            validate_work_rows(&actor(), Some(&worker()), false, vec![bad]),
            Err(source_invalid())
        );

        let mut foreign = row("elected", "person-other", None, 50);
        foreign.election.company_id = "foreign".into();
        assert!(validate_work_rows(&actor(), Some(&worker()), true, vec![foreign]).is_err());

        let mut bad_ack = row("acknowledged", "person-owner", Some(""), 50);
        bad_ack.acknowledged_by = Some(String::new());
        assert_eq!(
            validate_work_rows(&actor(), Some(&worker()), false, vec![bad_ack]),
            Err(source_invalid())
        );

        let unordered = vec![
            row("elected", "person-owner", None, 40),
            row("elected", "person-owner", None, 50),
        ];
        assert_eq!(
            validate_work_rows(&actor(), Some(&worker()), false, unordered),
            Err(source_invalid())
        );

        let duplicate = vec![
            row("elected", "person-owner", None, 50),
            row("elected", "person-owner", None, 40),
        ];
        // Same generated id: uniqueness fails before the status filter.
        assert_eq!(
            validate_work_rows(&actor(), Some(&worker()), false, duplicate),
            Err(source_invalid())
        );
    }

    fn dependent(
        status: &str,
        person_id: &str,
        created_by: &str,
        updated_at: i64,
    ) -> BenefitWorkDependentRow {
        BenefitWorkDependentRow {
            dependent: BenefitDependentRow {
                id: format!("dependent-{status}-{person_id}"),
                company_id: "company".into(),
                person_id: person_id.into(),
                name: "Synthetic Child".into(),
                relationship: "child".into(),
                birth_date: "2018-01-01".into(),
                status: status.into(),
                version: 1,
                created_by: created_by.into(),
                reviewed_by: None,
                created_at: 10,
                updated_at,
            },
        }
    }

    #[test]
    fn dependent_presentation_and_owner_rules_match_retained_facts() {
        let pending = dependent("pending", "person-owner", "someone-else", 50);
        let shown = pending.presentation();
        assert_eq!(shown.title, "Benefits · Synthetic Child");
        assert_eq!(shown.detail, "child · pending");
        assert_eq!(shown.status, "pending");
        assert_eq!(shown.due_at, None);
        assert_eq!(shown.next_action, "Verify dependent");
        assert_eq!(shown.blocker, None);
        assert_eq!(shown.href, "/benefits");
        assert!(pending.is_owner("person-owner"));
        assert!(!pending.is_owner("person-other"));
        assert!(pending.is_owner("person-owner"));
        // Sensitive-policy owner write leg: owner proof only while pending.
        assert!(pending.owner_can_write_proof("person-owner"));
        assert!(!pending.owner_can_write_proof("person-other"));
        assert_eq!(
            pending.relationships("person-owner"),
            vec!["requested", "approval"]
        );
        assert_eq!(pending.relationships(""), vec!["team", "approval"]);
        // Independent reviewer who did not create the row can act.
        assert!(pending.can_act("person-owner", "actor-user", true));
        assert_eq!(pending.queue("person-owner", "actor-user", true), "todo");
        assert!(!pending.can_act("person-owner", "actor-user", false));

        // The creator cannot verify their own dependent (independent review).
        let own_pending = dependent("pending", "person-owner", "actor-user", 50);
        assert!(!own_pending.can_act("person-owner", "actor-user", true));
        assert_eq!(
            own_pending.queue("person-owner", "actor-user", true),
            "waiting"
        );

        let verified = dependent("verified", "person-owner", "actor-user", 40);
        assert_eq!(verified.next_action(), "Remove dependent");
        assert!(verified.can_act("person-owner", "actor-user", true));
        assert!(!verified.owner_can_write_proof("person-owner"));
        assert_eq!(verified.relationships("person-owner"), vec!["requested"]);

        for status in ["rejected", "removed"] {
            let terminal = dependent(status, "person-owner", "someone-else", 30);
            assert_eq!(terminal.next_action(), "No further action");
            assert!(!terminal.can_act("person-owner", "actor-user", true));
            assert!(!terminal.owner_can_write_proof("person-owner"));
        }
    }

    #[test]
    fn dependent_actor_person_is_the_first_workspace_row() {
        let rows = vec![
            dependent("pending", "person-owner", "someone-else", 50),
            dependent("verified", "person-owner", "someone-else", 40),
        ];
        assert_eq!(dependent_actor_person_id(&rows), Some("person-owner"));
        assert_eq!(dependent_actor_person_id(&[]), None);
    }

    #[test]
    fn dependent_purchase_redaction_matches_existing_action_gate() {
        let draining = BenefitsPurchaseControls {
            new_work: true,
            settle_existing: false,
            history: true,
            revision: "7".into(),
        };
        let pending = dependent("pending", "person-owner", "someone-else", 50);
        assert!(!pending.purchase_can_act("person-owner", "actor-user", true, Some(&draining)));
        assert_eq!(
            pending.purchase_queue("person-owner", "actor-user", true, Some(&draining)),
            "waiting"
        );
        assert_eq!(
            pending.purchase_relationships("person-owner", Some(&draining)),
            vec!["requested"]
        );
        for purchase in [
            None,
            Some(&BenefitsPurchaseControls {
                settle_existing: true,
                ..draining.clone()
            }),
        ] {
            assert!(pending.purchase_can_act("person-owner", "actor-user", true, purchase));
            assert_eq!(
                pending.purchase_relationships("person-owner", purchase),
                vec!["requested", "approval"]
            );
        }
    }

    #[test]
    fn dependent_validation_is_self_scoped_unfiltered_and_bounded() {
        let rows = vec![
            dependent("pending", "person-owner", "someone-else", 50),
            dependent("removed", "person-owner", "someone-else", 40),
            dependent("rejected", "person-owner", "someone-else", 30),
        ];
        let kept = validate_dependent_work_rows(&actor(), Some(&worker()), rows).unwrap();
        assert_eq!(kept.len(), 3);

        // No worker: the retained dependent validation fails closed.
        assert_eq!(
            validate_dependent_work_rows(
                &actor(),
                None,
                vec![dependent("pending", "person-owner", "someone-else", 50)]
            ),
            Err(source_invalid())
        );
        // Another Person's dependent is out of the self scope, reviewer or not.
        assert!(validate_dependent_work_rows(
            &actor(),
            Some(&worker()),
            vec![dependent("pending", "person-other", "someone-else", 50)]
        )
        .is_err());
        let mut foreign = dependent("pending", "person-owner", "someone-else", 50);
        foreign.dependent.company_id = "foreign".into();
        assert!(validate_dependent_work_rows(&actor(), Some(&worker()), vec![foreign]).is_err());

        // A malformed terminal row still fails closed (no status filter).
        let mut bad = dependent("removed", "person-owner", "someone-else", 50);
        bad.dependent.birth_date = "2018-02-30".into();
        assert_eq!(
            validate_dependent_work_rows(&actor(), Some(&worker()), vec![bad]),
            Err(source_invalid())
        );

        let unordered = vec![
            dependent("pending", "person-owner", "someone-else", 40),
            dependent("verified", "person-owner", "someone-else", 50),
        ];
        assert_eq!(
            validate_dependent_work_rows(&actor(), Some(&worker()), unordered),
            Err(source_invalid())
        );
        let duplicate = vec![
            dependent("pending", "person-owner", "someone-else", 50),
            dependent("pending", "person-owner", "someone-else", 40),
        ];
        assert_eq!(
            validate_dependent_work_rows(&actor(), Some(&worker()), duplicate),
            Err(source_invalid())
        );

        let too_many = (0..=DEPENDENT_LIMIT)
            .map(|index| {
                let mut row = dependent(
                    "pending",
                    "person-owner",
                    "someone-else",
                    1_000 - index as i64,
                );
                row.dependent.id = format!("dependent-{index:04}");
                row
            })
            .collect::<Vec<_>>();
        assert!(validate_dependent_work_rows(&actor(), Some(&worker()), too_many).is_err());
    }
}
