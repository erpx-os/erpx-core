//! Portable Talent work-queue row policy.
//!
//! This is the native successor of the retained TypeScript
//! `talentWorkItems` mapping (`domain/talent.ts`) over the rows of the
//! `talent_rd_work_applications` owner read. The row carries exactly the
//! facts that mapping reads — application id, candidate name, job title,
//! status, owner, owner-eligibility witness and update time — and derives
//! the exact presentation fields it emitted: `Talent · <candidate>`,
//! `<job> · <status>`, `/talent/<id>`, the `todo`/`waiting` queue, the
//! `assigned`/`team` relationship, the eligibility blocker and the
//! status-derived next action. There is no due date in the retained
//! mapping, so none is invented here.
//!
//! The purchase overlay of the retained `talentWork` adapter (the
//! `recruit.applications` new-work/settle-existing/history facts) is kept
//! as a pure function of the row: the caller supplies the purchase facts,
//! this module applies the retained redaction byte-for-byte.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "TALENT_WORK_SOURCE_INVALID",
        "The Talent work source is not available.",
    )
}

/// The retained blocker shown when the application's owner assignment is
/// no longer eligible.
pub const OWNER_INELIGIBLE_BLOCKER: &str =
    "Owner is no longer eligible; a Talent reviewer must reassign this application.";

/// One open Talent application work row, as projected by the
/// `talent_rd_work_applications` read (`SELECT a.*, r.job_title,
/// c.legal_name candidate_name, … owner_eligible`). Only the columns the
/// retained work mapping reads are retained; `owner_eligible` is the
/// integer CASE witness decoded to a boolean.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TalentWorkRow {
    pub id: String,
    pub candidate_name: String,
    pub job_title: String,
    pub status: String,
    pub owner_id: String,
    pub owner_eligible: bool,
    pub updated_at: i64,
}

impl TalentWorkRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        if self.id.is_empty()
            || self.candidate_name.is_empty()
            || self.job_title.is_empty()
            || self.owner_id.is_empty()
            || self.updated_at < 0
            || !matches!(
                self.status.as_str(),
                "applied" | "interview" | "selected" | "offered"
            )
        {
            return Err(source_invalid());
        }
        Ok(())
    }

    pub fn is_owner(&self, actor_user_id: &str) -> bool {
        self.owner_id == actor_user_id
    }

    /// Retained `canAct`: the actor owns the application and the owner is
    /// still eligible.
    pub fn can_act(&self, actor_user_id: &str) -> bool {
        self.is_owner(actor_user_id) && self.owner_eligible
    }

    /// Retained queue: owner-assigned work is `todo`, everything else
    /// waits in the team queue. Owner-ineligible work assigned to the
    /// actor is therefore `todo` but not actionable.
    pub fn queue(&self, actor_user_id: &str) -> &'static str {
        if self.is_owner(actor_user_id) {
            "todo"
        } else {
            "waiting"
        }
    }

    pub fn relationship(&self, actor_user_id: &str) -> &'static str {
        if self.is_owner(actor_user_id) {
            "assigned"
        } else {
            "team"
        }
    }

    pub fn title(&self) -> String {
        format!("Talent · {}", self.candidate_name)
    }

    pub fn detail(&self) -> String {
        format!("{} · {}", self.job_title, self.status)
    }

    pub fn href(&self) -> String {
        format!("/talent/{}", self.id)
    }

    pub fn next_action(&self) -> &'static str {
        match self.status.as_str() {
            "applied" => "Schedule interview",
            "interview" => "Record proposal",
            _ => "Complete offer",
        }
    }

    pub fn blocker(&self) -> Option<&'static str> {
        if self.owner_eligible {
            None
        } else {
            Some(OWNER_INELIGIBLE_BLOCKER)
        }
    }

    /// The exact presentation facts the retained mapping emitted. The
    /// retained item has no `dueAt` and no `responsibleQueue`, so
    /// `due_at` stays `None` and no responsible queue is invented; a
    /// Work Projection mapper that populates its presentation record
    /// must derive any responsible-queue label from
    /// [`Self::relationship`]/[`Self::queue`] itself.
    pub fn presentation(&self) -> TalentWorkPresentation {
        TalentWorkPresentation {
            title: self.title(),
            detail: self.detail(),
            status: self.status.clone(),
            due_at: None,
            next_action: self.next_action().to_owned(),
            blocker: self.blocker().map(str::to_owned),
            href: self.href(),
        }
    }

    /// Purchase-redacted action fact, mirroring the retained
    /// `talentWork` overlay: with a `recruit.applications` purchase the
    /// base fact survives only for settle-existing work when the row is
    /// `offered`, and only for new work otherwise.
    pub fn purchase_can_act(
        &self,
        actor_user_id: &str,
        purchase: Option<&TalentApplicationsPurchase>,
    ) -> bool {
        let base = self.can_act(actor_user_id);
        match purchase {
            None => base,
            Some(purchase) => {
                base && if self.status == "offered" {
                    purchase.settle_existing
                } else {
                    purchase.new_work
                }
            }
        }
    }

    /// Purchase-redacted queue, mirroring the retained overlay: without
    /// new-work authority every non-`offered` row waits, including the
    /// owner's own todo row.
    pub fn purchase_queue(
        &self,
        actor_user_id: &str,
        purchase: Option<&TalentApplicationsPurchase>,
    ) -> &'static str {
        match purchase {
            Some(purchase) if !purchase.new_work && self.status != "offered" => "waiting",
            _ => self.queue(actor_user_id),
        }
    }
}

/// The presentation fields of one retained Talent work item. `due_at` is
/// always `None`: the retained mapping never set a due date.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TalentWorkPresentation {
    pub title: String,
    pub detail: String,
    pub status: String,
    pub due_at: Option<i64>,
    pub next_action: String,
    pub blocker: Option<String>,
    pub href: String,
}

/// The `recruit.applications` purchase facts the retained `talentWork`
/// adapter consulted. `None` at the call site means disabled enforcement
/// or no purchase requirement, which leaves the rows untouched.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TalentApplicationsPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// Retained history gate: a purchase without history contributes no
/// items at all.
pub fn purchase_visible(purchase: Option<&TalentApplicationsPurchase>) -> bool {
    purchase.is_none_or(|purchase| purchase.history)
}

/// The WorkItem `type` the retained mapper stamps on every row.
pub const TALENT_WORK_TYPE: &str = "talent_application";

/// The exact presentation row of the retained `talentWorkItems` mapping
/// plus the retained `talentWork` purchase overlay, consolidated so a
/// Work Projection binding cannot drop a field: `queue`/`can_act` are
/// the purchase-redacted facts ([`TalentWorkRow::purchase_queue`] /
/// [`TalentWorkRow::purchase_can_act`]). The retained item carries no
/// `dueAt`, `responsibleQueue` or `actionKind`, so none is invented.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TalentWorkItem {
    pub id: String,
    pub kind: &'static str,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: &'static str,
    pub can_act: bool,
    pub blocker: Option<&'static str>,
    pub next_action: &'static str,
    pub relationships: Vec<&'static str>,
}

/// Byte-exact mapping of one row to its work item. `purchase` is the
/// resolved `recruit.applications` fact (`None` = enforcement disabled);
/// callers gate on [`purchase_visible`] first (see [`talent_work_items`]).
pub fn talent_work_item(
    row: &TalentWorkRow,
    actor_user_id: &str,
    purchase: Option<&TalentApplicationsPurchase>,
) -> TalentWorkItem {
    let presentation = row.presentation();
    TalentWorkItem {
        id: row.id.clone(),
        kind: TALENT_WORK_TYPE,
        title: presentation.title,
        detail: presentation.detail,
        href: presentation.href,
        status: presentation.status,
        updated_at: row.updated_at,
        queue: row.purchase_queue(actor_user_id, purchase),
        can_act: row.purchase_can_act(actor_user_id, purchase),
        blocker: row.blocker(),
        next_action: row.next_action(),
        relationships: vec![row.relationship(actor_user_id)],
    }
}

/// Map scoped rows to work items, applying the retained history gate:
/// a purchase without `history` contributes no items at all (the
/// retained `talentWork` returned `[]` before reading rows). Row
/// order is preserved exactly as the owner read returned it.
pub fn talent_work_items(
    rows: &[TalentWorkRow],
    actor_user_id: &str,
    purchase: Option<&TalentApplicationsPurchase>,
) -> Vec<TalentWorkItem> {
    if !purchase_visible(purchase) {
        return Vec::new();
    }
    rows.iter()
        .map(|row| talent_work_item(row, actor_user_id, purchase))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(status: &str, owner: &str, eligible: bool) -> TalentWorkRow {
        TalentWorkRow {
            id: "app-1".into(),
            candidate_name: "Anong Candidate".into(),
            job_title: "Service specialist".into(),
            status: status.into(),
            owner_id: owner.into(),
            owner_eligible: eligible,
            updated_at: 100,
        }
    }

    #[test]
    fn presentation_matches_talent_work_items_exactly() {
        let own = row("applied", "recruiter", true);
        let shown = own.presentation();
        assert_eq!(shown.title, "Talent · Anong Candidate");
        assert_eq!(shown.detail, "Service specialist · applied");
        assert_eq!(shown.status, "applied");
        assert_eq!(shown.due_at, None);
        assert_eq!(shown.next_action, "Schedule interview");
        assert_eq!(shown.blocker, None);
        assert_eq!(shown.href, "/talent/app-1");
        assert_eq!(own.queue("recruiter"), "todo");
        assert!(own.can_act("recruiter"));
        assert_eq!(own.relationship("recruiter"), "assigned");

        let team = row("interview", "recruiter", true);
        assert_eq!(team.next_action(), "Record proposal");
        assert_eq!(team.queue("reviewer"), "waiting");
        assert!(!team.can_act("reviewer"));
        assert_eq!(team.relationship("reviewer"), "team");

        assert_eq!(
            row("selected", "recruiter", true).next_action(),
            "Complete offer"
        );
        assert_eq!(
            row("offered", "recruiter", true).next_action(),
            "Complete offer"
        );
    }

    #[test]
    fn ineligible_owner_is_todo_for_the_owner_but_blocked() {
        let stuck = row("interview", "learner", false);
        assert_eq!(stuck.queue("learner"), "todo");
        assert!(!stuck.can_act("learner"));
        assert_eq!(
            stuck.blocker(),
            Some("Owner is no longer eligible; a Talent reviewer must reassign this application.")
        );
        assert_eq!(stuck.relationship("learner"), "assigned");
        assert!(row("applied", "learner", true).blocker().is_none());
    }

    #[test]
    fn purchase_overlay_matches_talent_work_redaction() {
        let applied = row("applied", "recruiter", true);
        let offered = row("offered", "recruiter", true);
        let draining = TalentApplicationsPurchase {
            new_work: false,
            settle_existing: true,
            history: true,
        };
        assert!(purchase_visible(None));
        assert!(purchase_visible(Some(&draining)));
        assert!(!purchase_visible(Some(&TalentApplicationsPurchase {
            history: false,
            ..draining
        })));
        // Draining: new work loses its action and its todo queue.
        assert!(!applied.purchase_can_act("recruiter", Some(&draining)));
        assert_eq!(
            applied.purchase_queue("recruiter", Some(&draining)),
            "waiting"
        );
        // Offered rows settle existing work and keep their queue.
        assert!(offered.purchase_can_act("recruiter", Some(&draining)));
        assert_eq!(offered.purchase_queue("recruiter", Some(&draining)), "todo");
        // No purchase requirement leaves both facts untouched.
        assert!(applied.purchase_can_act("recruiter", None));
        assert_eq!(applied.purchase_queue("recruiter", None), "todo");
    }

    #[test]
    fn consolidated_item_matches_the_retained_mapping_and_purchase_overlay() {
        let own = row("selected", "recruiter", true);
        let item = talent_work_item(&own, "recruiter", None);
        assert_eq!(item.id, "app-1");
        assert_eq!(item.kind, "talent_application");
        assert_eq!(item.title, "Talent · Anong Candidate");
        assert_eq!(item.detail, "Service specialist · selected");
        assert_eq!(item.href, "/talent/app-1");
        assert_eq!(item.status, "selected");
        assert_eq!(item.updated_at, 100);
        assert_eq!(item.queue, "todo");
        assert!(item.can_act);
        assert_eq!(item.blocker, None);
        assert_eq!(item.next_action, "Complete offer");
        assert_eq!(item.relationships, ["assigned"]);

        let team = talent_work_item(&own, "reviewer", None);
        assert_eq!(team.queue, "waiting");
        assert!(!team.can_act);
        assert_eq!(team.relationships, ["team"]);

        // Draining purchase: applied loses action+todo, offered settles
        // existing work and keeps both.
        let draining = TalentApplicationsPurchase {
            new_work: false,
            settle_existing: true,
            history: true,
        };
        let applied = talent_work_item(
            &row("applied", "recruiter", true),
            "recruiter",
            Some(&draining),
        );
        assert_eq!(applied.queue, "waiting");
        assert!(!applied.can_act);
        let offered = talent_work_item(
            &row("offered", "recruiter", true),
            "recruiter",
            Some(&draining),
        );
        assert_eq!(offered.queue, "todo");
        assert!(offered.can_act);
        assert_eq!(offered.next_action, "Complete offer");

        // History gate: no items at all without history.
        let historyless = TalentApplicationsPurchase {
            history: false,
            ..draining
        };
        assert!(talent_work_items(&[own.clone()], "recruiter", Some(&historyless)).is_empty());
        assert_eq!(talent_work_items(&[own], "recruiter", None).len(), 1);
    }

    #[test]
    fn source_validation_rejects_terminal_or_malformed_rows() {
        assert!(row("applied", "recruiter", true).validate_source().is_ok());
        for bad in [
            row("accepted", "recruiter", true),
            row("rejected", "recruiter", true),
            row("withdrawn", "recruiter", true),
            TalentWorkRow {
                id: String::new(),
                ..row("applied", "recruiter", true)
            },
            TalentWorkRow {
                owner_id: String::new(),
                ..row("applied", "recruiter", true)
            },
            TalentWorkRow {
                updated_at: -1,
                ..row("applied", "recruiter", true)
            },
        ] {
            assert_eq!(bad.validate_source(), Err(source_invalid()));
        }
    }
}
