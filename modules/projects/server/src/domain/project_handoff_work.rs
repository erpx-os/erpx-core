//! Pure Projects handoff work-row policy.
//!
//! Native successor of the retained TypeScript `projectHandoffWork`
//! (`application/structure.ts`) over the lane 27 `HANDOFF_WORK` owner read:
//! the row carries exactly the facts that read projects (handoff id/version,
//! project id/title/lifecycle, recipient, preparer, status and the two
//! timestamps), and derives the exact presentation fields the retained
//! mapping emitted — `Project handoff · <status>`, the project title, the
//! `/projects/<id>#project-structure` href, the
//! `completed`/`todo`/`waiting` queue, the `approval`/`requested`
//! relationship and the status/action-derived next action. Applicability is
//! the retained deny-to-empty gate in retained order: `records.read`, the
//! `projects` module and a current selected-work authority, each mapping to
//! an empty row list rather than an error. Branch/department are carried on
//! the actor but never scope these rows, matching the retained read, whose
//! only predicates are Company, recipient-or-preparer and project
//! owner-or-member, all enforced by the owner SQL. The retained
//! `projects.handover` purchase overlay (history gate, settle-existing
//! downgrade of `canAct` and the `todo` queue) is kept as pure functions of
//! the row, mirroring the retained `projectHandoffWork` adapter.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use std::sync::Arc;

pub fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROJECT_HANDOFF_WORK_SOURCE_INVALID",
        "The Projects handoff work source is not available.",
    )
}

/// Retained next actions, byte-for-byte from the TypeScript mapping.
pub const NEXT_ACTION_REVIEW: &str = "Review completed project and accept or request correction";
pub const NEXT_ACTION_AWAIT: &str = "Await independent receiving review";
/// Retained constant presentation facts of every handoff work item.
pub const SOURCE_LABEL: &str = "Project handoff";
pub const RESPONSIBLE_QUEUE: &str = "Receiving project member";

/// Bounded identity check mirroring the lane 27 row invariant
/// (`check_handoff_work`): a registered RecordId shape with no SQL or path
/// metacharacters.
fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && RecordId::new(value).is_ok()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.:".contains(&byte))
}

/// `encodeURIComponent` byte-for-byte: the unescaped set is
/// `A-Za-z0-9 - _ . ! ~ * ' ( )`; every other UTF-8 byte becomes uppercase
/// `%XX`. Project ids are bounded RecordIds, so only `:` is affected in
/// practice, but the encoder is general.
fn encode_uri_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*'
            | b'\'' | b'(' | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Current selected-work actor facts for the handoff work read. Composition
/// builds this from its authorized work context on the caller's transaction:
/// `current_authority` is the retained `currentWorkAuthority` witness (the
/// selected assignment is still current for this user/role) and
/// `same_person` is the IAM person-equivalence predicate. Branch/department
/// are carried for parity with the selected context but are not applied by
/// the retained read; see the module docs.
pub struct ProjectHandoffWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub current_authority: bool,
    pub same_person: Arc<dyn Fn(&str) -> bool + Send + Sync>,
}

impl ProjectHandoffWorkActor {
    fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    pub fn can_read_records(&self) -> bool {
        self.has("records.read")
    }

    pub fn can_write_records(&self) -> bool {
        self.has("records.write")
    }

    pub fn has_projects_module(&self) -> bool {
        self.modules.iter().any(|value| value == "projects")
    }

    /// Retained deny-to-empty gate, in retained order: no `records.read`,
    /// no `projects` module access, or no current selected-work authority
    /// contributes no rows. Branch/department never deny: the retained read
    /// has no branch/department predicate.
    pub fn work_rows_denied(&self) -> bool {
        !self.can_read_records() || !self.has_projects_module() || !self.current_authority
    }

    pub fn same_person(&self, user_id: &str) -> bool {
        (self.same_person)(user_id)
    }
}

/// One handoff work row, as projected by the lane 27 `HANDOFF_WORK` read
/// (`staff_project_handoffs` joined to `staff_projects`). Field names and
/// nullability are the retained repository row shape.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectHandoffWorkRow {
    pub id: String,
    pub version: i64,
    pub project_id: String,
    pub recipient_id: String,
    pub prepared_by: String,
    pub status: String,
    pub prepared_at: i64,
    pub decided_at: Option<i64>,
    pub title: String,
    pub lifecycle_status: String,
}

impl ProjectHandoffWorkRow {
    /// The lane 27 `check_handoff_work` invariant, unchanged: bounded ids,
    /// retained status/lifecycle vocabularies, version and timestamps.
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.id)
            || !valid_id(&self.project_id)
            || !valid_id(&self.recipient_id)
            || !valid_id(&self.prepared_by)
            || !matches!(
                self.status.as_str(),
                "pending" | "accepted" | "rejected" | "cancelled"
            )
            || !matches!(
                self.lifecycle_status.as_str(),
                "active" | "handoff_pending" | "completed" | "cancelled"
            )
            || self.version < 1
            || self.prepared_at < 0
        {
            return Err(source_invalid());
        }
        Ok(())
    }

    /// Retained `updatedAt`: the decision time once decided, else the
    /// preparation time.
    pub fn updated_at(&self) -> i64 {
        self.decided_at.unwrap_or(self.prepared_at)
    }

    pub fn href(&self) -> String {
        format!(
            "/projects/{}#project-structure",
            encode_uri_component(&self.project_id)
        )
    }

    pub fn detail(&self) -> String {
        format!("Project handoff · {}", self.status)
    }

    /// Retained `canAct`: a pending handoff on a project still awaiting
    /// handoff, addressed to this person, prepared by someone else, with
    /// `records.write` on the selected context.
    pub fn can_act(&self, actor: &ProjectHandoffWorkActor) -> bool {
        self.status == "pending"
            && self.lifecycle_status == "handoff_pending"
            && actor.same_person(&self.recipient_id)
            && !actor.same_person(&self.prepared_by)
            && actor.can_write_records()
    }

    /// Retained queue: decided handoffs are `completed`; an actionable
    /// pending handoff is `todo`; every other pending handoff waits.
    pub fn queue(&self, actor: &ProjectHandoffWorkActor) -> &'static str {
        if self.status != "pending" {
            "completed"
        } else if self.can_act(actor) {
            "todo"
        } else {
            "waiting"
        }
    }

    /// Retained relationship: the recipient side is `approval` (independent
    /// receiving review), the preparer side is `requested`.
    pub fn relationship(&self, actor: &ProjectHandoffWorkActor) -> &'static str {
        if actor.same_person(&self.recipient_id) {
            "approval"
        } else {
            "requested"
        }
    }

    /// The exact presentation facts the retained mapping emitted before the
    /// purchase overlay. `next_action` follows the base `can_act`, matching
    /// the retained overlay, which never rewrote it.
    pub fn presentation(
        &self,
        actor: &ProjectHandoffWorkActor,
    ) -> ProjectHandoffWorkPresentation {
        let can_act = self.can_act(actor);
        ProjectHandoffWorkPresentation {
            title: self.title.clone(),
            detail: self.detail(),
            status: self.status.clone(),
            updated_at: self.updated_at(),
            queue: self.queue(actor),
            can_act,
            href: self.href(),
            next_action: if can_act {
                NEXT_ACTION_REVIEW
            } else {
                NEXT_ACTION_AWAIT
            }
            .to_owned(),
            responsible_queue: RESPONSIBLE_QUEUE.to_owned(),
            relationship: self.relationship(actor),
        }
    }

    /// Purchase-redacted action fact, mirroring the retained adapter
    /// overlay: with a `projects.handover` purchase that cannot settle
    /// existing work, nothing is actionable; without a purchase requirement
    /// the base fact survives.
    pub fn purchase_can_act(
        &self,
        actor: &ProjectHandoffWorkActor,
        purchase: Option<&ProjectsHandoverPurchase>,
    ) -> bool {
        let base = self.can_act(actor);
        match purchase {
            None => base,
            Some(purchase) => base && purchase.settle_existing,
        }
    }

    /// Purchase-redacted queue, mirroring the retained overlay: without
    /// settle-existing authority a `todo` row waits; `completed` and
    /// `waiting` rows are unchanged.
    pub fn purchase_queue(
        &self,
        actor: &ProjectHandoffWorkActor,
        purchase: Option<&ProjectsHandoverPurchase>,
    ) -> &'static str {
        match purchase {
            Some(purchase) if !purchase.settle_existing && self.queue(actor) == "todo" => {
                "waiting"
            }
            _ => self.queue(actor),
        }
    }
}

/// The presentation fields of one retained handoff work item. The retained
/// `source` fact `{kind:'project_handoff', id, version, label, href}` is
/// composed by the mapper from the row's `id`/`version`/`href()` and
/// [`SOURCE_LABEL`]; `type:'project_handoff'` and `actionKind:'approval'`
/// are constants of the mapping.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectHandoffWorkPresentation {
    pub title: String,
    pub detail: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: &'static str,
    pub can_act: bool,
    pub href: String,
    pub next_action: String,
    pub responsible_queue: String,
    pub relationship: &'static str,
}

/// The `projects.handover` purchase facts the retained adapter consulted.
/// `None` at the call site means disabled enforcement or no purchase
/// requirement, which leaves the rows untouched. `new_work` is carried for
/// parity with the capability facts; the retained work overlay never
/// consulted it (it gates new handoffs, not existing work rows).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProjectsHandoverPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// Retained history gate: a purchase without history contributes no items
/// at all.
pub fn purchase_visible(purchase: Option<&ProjectsHandoverPurchase>) -> bool {
    purchase.is_none_or(|purchase| purchase.history)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(permissions: &[&str], modules: &[&str], current: bool) -> ProjectHandoffWorkActor {
        ProjectHandoffWorkActor {
            user_id: "head".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("department-1".into()),
            permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
            modules: modules.iter().map(|value| (*value).to_owned()).collect(),
            current_authority: current,
            same_person: Arc::new(|value| value == "head"),
        }
    }

    fn allowed() -> ProjectHandoffWorkActor {
        actor(&["records.read", "records.write"], &["projects"], true)
    }

    fn row(status: &str, lifecycle: &str) -> ProjectHandoffWorkRow {
        ProjectHandoffWorkRow {
            id: "handoff-1".into(),
            version: 2,
            project_id: "project-1".into(),
            recipient_id: "head".into(),
            prepared_by: "owner".into(),
            status: status.into(),
            prepared_at: 100,
            decided_at: None,
            title: "Project Alpha".into(),
            lifecycle_status: lifecycle.into(),
        }
    }

    #[test]
    fn presentation_matches_project_handoff_work_exactly() {
        let shown = row("pending", "handoff_pending").presentation(&allowed());
        assert_eq!(shown.title, "Project Alpha");
        assert_eq!(shown.detail, "Project handoff · pending");
        assert_eq!(shown.status, "pending");
        assert_eq!(shown.updated_at, 100);
        assert_eq!(shown.queue, "todo");
        assert!(shown.can_act);
        assert_eq!(shown.href, "/projects/project-1#project-structure");
        assert_eq!(
            shown.next_action,
            "Review completed project and accept or request correction"
        );
        assert_eq!(shown.responsible_queue, "Receiving project member");
        assert_eq!(shown.relationship, "approval");
    }

    #[test]
    fn preparer_and_decided_rows_present_as_waiting_and_completed() {
        let preparer = ProjectHandoffWorkActor {
            same_person: Arc::new(|value| value == "owner"),
            ..allowed()
        };
        let shown = row("pending", "handoff_pending").presentation(&preparer);
        assert!(!shown.can_act);
        assert_eq!(shown.queue, "waiting");
        assert_eq!(
            shown.next_action,
            "Await independent receiving review"
        );
        assert_eq!(shown.relationship, "requested");

        let mut decided = row("accepted", "completed");
        decided.decided_at = Some(250);
        let shown = decided.presentation(&allowed());
        assert!(!shown.can_act);
        assert_eq!(shown.queue, "completed");
        assert_eq!(shown.updated_at, 250);
        assert_eq!(shown.detail, "Project handoff · accepted");
    }

    #[test]
    fn can_act_requires_pending_handoff_pending_write_and_independence() {
        let pending = row("pending", "handoff_pending");
        assert!(pending.can_act(&allowed()));
        // Not yet actually handed off.
        assert!(!row("pending", "active").can_act(&allowed()));
        assert_eq!(row("pending", "active").queue(&allowed()), "waiting");
        // No write permission on the selected context.
        let reader = actor(&["records.read"], &["projects"], true);
        assert!(!pending.can_act(&reader));
        // Self-prepared handoff is never independently actionable.
        let mut self_prepared = pending;
        self_prepared.prepared_by = "head".into();
        assert!(!self_prepared.can_act(&allowed()));
        // Decided handoffs never act.
        assert!(!row("rejected", "handoff_pending").can_act(&allowed()));
    }

    #[test]
    fn href_percent_encodes_toward_ts_encode_uri_component() {
        let mut colon = row("pending", "handoff_pending");
        colon.project_id = "project:1".into();
        assert_eq!(colon.href(), "/projects/project%3A1#project-structure");
        let mut plain = row("pending", "handoff_pending");
        plain.project_id = "project-1_x.y".into();
        assert_eq!(plain.href(), "/projects/project-1_x.y#project-structure");
    }

    #[test]
    fn deny_gate_is_read_module_and_current_authority_only() {
        assert!(!allowed().work_rows_denied());
        assert!(actor(&["records.write"], &["projects"], true).work_rows_denied());
        assert!(actor(&["records.read"], &["finance"], true).work_rows_denied());
        assert!(actor(&["records.read"], &["projects"], false).work_rows_denied());
        // Branch/department scope never denies: the retained read has no
        // branch/department predicate (allowed() carries both).
        let scoped = ProjectHandoffWorkActor {
            branch_id: Some("other-branch".into()),
            department_id: Some("other-department".into()),
            ..allowed()
        };
        assert!(!scoped.work_rows_denied());
    }

    #[test]
    fn purchase_overlay_matches_talent_style_settle_existing_redaction() {
        let pending = row("pending", "handoff_pending");
        let accepted = row("accepted", "completed");
        let draining = ProjectsHandoverPurchase {
            new_work: false,
            settle_existing: false,
            history: true,
        };
        assert!(purchase_visible(None));
        assert!(purchase_visible(Some(&draining)));
        assert!(!purchase_visible(Some(&ProjectsHandoverPurchase {
            history: false,
            ..draining
        })));
        // Draining purchase: no action, and the todo queue waits.
        assert!(!pending.purchase_can_act(&allowed(), Some(&draining)));
        assert_eq!(
            pending.purchase_queue(&allowed(), Some(&draining)),
            "waiting"
        );
        // Decided rows keep their completed queue either way.
        assert_eq!(
            accepted.purchase_queue(&allowed(), Some(&draining)),
            "completed"
        );
        // Settling purchase and no purchase requirement leave both facts.
        let settling = ProjectsHandoverPurchase {
            settle_existing: true,
            ..draining
        };
        assert!(pending.purchase_can_act(&allowed(), Some(&settling)));
        assert_eq!(pending.purchase_queue(&allowed(), Some(&settling)), "todo");
        assert!(pending.purchase_can_act(&allowed(), None));
        assert_eq!(pending.purchase_queue(&allowed(), None), "todo");
    }

    #[test]
    fn source_validation_rejects_malformed_rows() {
        assert!(row("pending", "handoff_pending").validate_source().is_ok());
        for bad in [
            row("archived", "handoff_pending"),
            row("pending", "archived"),
            ProjectHandoffWorkRow {
                id: String::new(),
                ..row("pending", "handoff_pending")
            },
            ProjectHandoffWorkRow {
                project_id: "bad/id".into(),
                ..row("pending", "handoff_pending")
            },
            ProjectHandoffWorkRow {
                version: 0,
                ..row("pending", "handoff_pending")
            },
            ProjectHandoffWorkRow {
                prepared_at: -1,
                ..row("pending", "handoff_pending")
            },
        ] {
            assert_eq!(bad.validate_source(), Err(source_invalid()));
        }
    }
}
