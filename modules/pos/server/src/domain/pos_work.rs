//! Portable POS work-queue row policy.
//!
//! Native successor of the retained TypeScript `posWork` mapping
//! (`application/pos.ts`) over the four approval-queue owner reads
//! retired in `adapters/owner_writes.rs` (`readPosCashMovements2`,
//! `readPosRefunds3`, `readPosShifts1`, `readPosJobs1`). Each row
//! carries exactly the facts that mapping reads and derives the exact
//! presentation it emitted — titles, details, hrefs, statuses, update
//! times, the `todo` queue and the `approval`/`team` relationships.
//! Presentation order is the retained concatenation order: cash
//! movements, refunds, closed shifts, then exception jobs. There is
//! no due date, next action, blocker or responsible queue in the
//! retained mapping, so none is invented here.
//!
//! The purchase overlay of the retained `posWork` adapter
//! (`adapters/pos.ts`, the `pos.sales` facts) is a pure function of
//! the row: without history the source contributes nothing; with
//! `settle_existing = false` every row loses its action and waits.
//! `new_work` was never consulted by that overlay and changes
//! nothing here. The retained adapter appended room-charge reversal
//! rows (`roomChargeReversalWork(actor, "pos")`) after these rows and
//! applied the same drain overlay to the combined list; that queue
//! already has its own native port (`native_room_charges`) and stays
//! a Work Projection binding concern, not part of this port.

use crate::domain::read::{MAX_SAFE_INTEGER, PosReadActor};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId, TimestampMillis};

pub const PERMISSION_POS_APPROVE: &str = "pos.approve";

pub fn source_invalid_work() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_WORK_SOURCE_INVALID",
        "The POS work source is not available.",
    )
}

impl PosReadActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Retained work-context guards the workspace read policy does not
    /// share: the `pos` module gate and expiry. Permission scope
    /// (`pos.approve`, no department) is the retained `posWork` guard
    /// and is applied by the application before this check, returning
    /// an empty queue instead of an error.
    pub fn require_work(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        if !self.modules.iter().any(|value| value == "pos") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "POS_MODULE_FORBIDDEN",
                "Your current role cannot access POS.",
            ));
        }
        if self.expires_at <= 0 || now.get() >= self.expires_at {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your selected work context changed. Review the current workspace and role.",
            ));
        }
        Ok(())
    }
}

/// One POS approval-queue row, as projected by the four retired
/// `posWork` owner reads. Only the columns the retained mapping reads
/// are retained.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PosWorkRow {
    Cash {
        id: String,
        reason: String,
        created_at: i64,
    },
    Refund {
        id: String,
        reason: String,
        state: String,
        created_at: i64,
    },
    Shift {
        id: String,
        state: String,
        variance_minor: Option<i64>,
        closed_at: Option<i64>,
    },
    Job {
        id: String,
        state: String,
        last_error: Option<String>,
        created_at: i64,
    },
}

fn stamp(value: i64) -> bool {
    (0..=MAX_SAFE_INTEGER).contains(&value)
}

/// Retained `Number(minor) / 100` detail formatting, computed exactly:
/// `Number(null) = 0`, so a missing variance reads `Variance 0`.
fn variance_detail(variance_minor: Option<i64>) -> String {
    let minor = variance_minor.unwrap_or(0);
    let sign = if minor < 0 { "-" } else { "" };
    let magnitude = minor.unsigned_abs();
    let whole = magnitude / 100;
    let fraction = magnitude % 100;
    if fraction == 0 {
        format!("Variance {sign}{whole}")
    } else if fraction % 10 == 0 {
        format!("Variance {sign}{whole}.{}", fraction / 10)
    } else {
        format!("Variance {sign}{whole}.{fraction:02}")
    }
}

impl PosWorkRow {
    pub fn id(&self) -> &str {
        match self {
            Self::Cash { id, .. }
            | Self::Refund { id, .. }
            | Self::Shift { id, .. }
            | Self::Job { id, .. } => id,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Cash { .. } => "cash",
            Self::Refund { .. } => "refund",
            Self::Shift { .. } => "shift",
            Self::Job { .. } => "job",
        }
    }

    pub fn validate_source(&self) -> Result<(), BusinessError> {
        let valid = RecordId::new(self.id()).is_ok()
            && match self {
                Self::Cash { created_at, .. } => stamp(*created_at),
                Self::Refund {
                    state, created_at, ..
                } => state == "requested" && stamp(*created_at),
                Self::Shift {
                    state,
                    variance_minor,
                    closed_at,
                    ..
                } => {
                    state == "closed"
                        && variance_minor.is_none_or(|value| {
                            (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&value)
                        })
                        && closed_at.is_none_or(|value| stamp(value))
                }
                Self::Job {
                    state, created_at, ..
                } => state == "exception" && stamp(*created_at),
            };
        if valid {
            Ok(())
        } else {
            Err(source_invalid_work())
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            Self::Cash { .. } => "POS · Review cash drawer",
            Self::Refund { .. } => "POS · Review refund request",
            Self::Shift { .. } => "POS · Review closed shift",
            Self::Job { .. } => "POS · Payment item requires review",
        }
    }

    /// Retained detail: cash/refund reason, `Variance <minor/100>` for
    /// shifts, and the job's last error (`String(last_error ?? '')`).
    pub fn detail(&self) -> String {
        match self {
            Self::Cash { reason, .. } | Self::Refund { reason, .. } => reason.clone(),
            Self::Shift { variance_minor, .. } => variance_detail(*variance_minor),
            Self::Job { last_error, .. } => last_error.clone().unwrap_or_default(),
        }
    }

    pub fn href(&self) -> &'static str {
        match self {
            Self::Cash { .. } | Self::Shift { .. } => "/pos?tab=shifts&queue=approval",
            Self::Refund { .. } => "/pos?tab=history&queue=approval",
            Self::Job { .. } => "/pos?tab=reports",
        }
    }

    /// Retained status: `requested` for cash (no state column),
    /// the row state for refunds/shifts, `exception` for jobs.
    pub fn status(&self) -> String {
        match self {
            Self::Cash { .. } => "requested".to_owned(),
            Self::Refund { state, .. } | Self::Shift { state, .. } | Self::Job { state, .. } => {
                state.clone()
            }
        }
    }

    /// Retained `updatedAt`: created time, except shifts use
    /// `Number(closed_at)` — a missing close time reads as `0`.
    pub fn updated_at(&self) -> i64 {
        match self {
            Self::Cash { created_at, .. }
            | Self::Refund { created_at, .. }
            | Self::Job { created_at, .. } => *created_at,
            Self::Shift { closed_at, .. } => closed_at.unwrap_or(0),
        }
    }

    /// Retained base fact: every mapped item is actionable (`canAct`
    /// unset, read as true) in the `todo` queue.
    pub fn can_act(&self) -> bool {
        true
    }

    pub fn queue(&self) -> &'static str {
        "todo"
    }

    pub fn relationship(&self) -> &'static str {
        match self {
            Self::Job { .. } => "team",
            _ => "approval",
        }
    }

    /// The exact presentation facts the retained mapping emitted.
    /// The retained item has no due date, next action, blocker,
    /// responsible queue or action kind, so none is invented; a
    /// Work Projection mapper must not derive any from this record.
    pub fn presentation(&self) -> PosWorkPresentation {
        PosWorkPresentation {
            title: self.title().to_owned(),
            detail: self.detail(),
            href: self.href().to_owned(),
            status: self.status(),
            updated_at: self.updated_at(),
            queue: self.queue().to_owned(),
            relationship: self.relationship().to_owned(),
        }
    }

    /// Purchase-redacted action fact, mirroring the retained
    /// `posWork` overlay: with a `pos.sales` purchase that cannot
    /// settle existing work, every row loses its action.
    pub fn purchase_can_act(&self, purchase: Option<&PosSalesPurchase>) -> bool {
        self.can_act() && purchase.is_none_or(|purchase| purchase.settle_existing)
    }

    /// Purchase-redacted queue, mirroring the retained overlay:
    /// draining purchases wait, everything else keeps `todo`.
    pub fn purchase_queue(&self, purchase: Option<&PosSalesPurchase>) -> &'static str {
        match purchase {
            Some(purchase) if !purchase.settle_existing => "waiting",
            _ => self.queue(),
        }
    }
}

/// The presentation fields of one retained POS work item.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosWorkPresentation {
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub relationship: String,
}

/// The `pos.sales` purchase facts the retained `posWork` adapter
/// consulted. `None` at the call site means disabled enforcement,
/// which leaves the rows untouched. `new_work` is carried for the
/// binding's completeness; the retained overlay never consulted it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PosSalesPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// Retained history gate: a purchase without history contributes no
/// items at all.
pub fn purchase_visible(purchase: Option<&PosSalesPurchase>) -> bool {
    purchase.is_none_or(|purchase| purchase.history)
}

/// The WorkItem `type` the retained mapping stamps on every row,
/// regardless of queue category.
pub const WORK_TYPE: &str = "pos";

/// The exact presentation row of the retained `posWork` mapping plus
/// the retained `pos.sales` drain overlay, consolidated so a Work
/// Projection binding cannot drop a field: `kind` is the retained
/// WorkItem type (`"pos"` for every category), `category` keeps the
/// queue discriminator (`cash`/`refund`/`shift`/`job`), and
/// `queue`/`can_act` are the purchase-redacted facts. The retained
/// item carries no blocker, due date, next action, responsible queue
/// or action kind, so none is invented here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosWorkItem {
    pub id: String,
    pub kind: &'static str,
    pub category: &'static str,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: &'static str,
    pub can_act: bool,
    pub relationships: Vec<&'static str>,
}

/// Map one row to its work item. `purchase` is the resolved `pos.sales`
/// fact (`None` = enforcement disabled); callers gate on
/// [`purchase_visible`] first (see [`pos_work_items`]).
pub fn pos_work_item(row: &PosWorkRow, purchase: Option<&PosSalesPurchase>) -> PosWorkItem {
    let presentation = row.presentation();
    PosWorkItem {
        id: row.id().to_owned(),
        kind: WORK_TYPE,
        category: row.kind(),
        title: presentation.title,
        detail: presentation.detail,
        href: presentation.href,
        status: presentation.status,
        updated_at: presentation.updated_at,
        queue: row.purchase_queue(purchase),
        can_act: row.purchase_can_act(purchase),
        relationships: vec![row.relationship()],
    }
}

/// Map scoped rows to work items, applying the retained history gate:
/// a purchase without `history` contributes no items at all (the
/// retained adapter returned `[]` before reading rows). Row order is
/// preserved exactly as the owner read returned it (cash, refunds,
/// shifts, jobs). Room-charge reversal rows are not mapped here; the
/// binding appends them from the `native_room_charges` port and
/// applies the same drain overlay (see the public module docs).
pub fn pos_work_items(
    rows: &[PosWorkRow],
    purchase: Option<&PosSalesPurchase>,
) -> Vec<PosWorkItem> {
    if !purchase_visible(purchase) {
        return Vec::new();
    }
    rows.iter()
        .map(|row| pos_work_item(row, purchase))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cash() -> PosWorkRow {
        PosWorkRow::Cash {
            id: "move-1".into(),
            reason: "float".into(),
            created_at: 100,
        }
    }

    fn refund() -> PosWorkRow {
        PosWorkRow::Refund {
            id: "refund-1".into(),
            reason: "review".into(),
            state: "requested".into(),
            created_at: 90,
        }
    }

    fn shift(variance_minor: Option<i64>, closed_at: Option<i64>) -> PosWorkRow {
        PosWorkRow::Shift {
            id: "shift-1".into(),
            state: "closed".into(),
            variance_minor,
            closed_at,
        }
    }

    fn job() -> PosWorkRow {
        PosWorkRow::Job {
            id: "job-1".into(),
            state: "exception".into(),
            last_error: Some("provider down".into()),
            created_at: 80,
        }
    }

    #[test]
    fn presentation_matches_pos_work_exactly() {
        let shown = cash().presentation();
        assert_eq!(shown.title, "POS · Review cash drawer");
        assert_eq!(shown.detail, "float");
        assert_eq!(shown.href, "/pos?tab=shifts&queue=approval");
        assert_eq!(shown.status, "requested");
        assert_eq!(shown.updated_at, 100);
        assert_eq!(shown.queue, "todo");
        assert_eq!(shown.relationship, "approval");
        assert!(cash().can_act());
        assert_eq!(cash().kind(), "cash");

        let shown = refund().presentation();
        assert_eq!(shown.title, "POS · Review refund request");
        assert_eq!(shown.detail, "review");
        assert_eq!(shown.href, "/pos?tab=history&queue=approval");
        assert_eq!(shown.status, "requested");
        assert_eq!(shown.updated_at, 90);
        assert_eq!(shown.relationship, "approval");

        let shown = shift(Some(150), Some(70)).presentation();
        assert_eq!(shown.title, "POS · Review closed shift");
        assert_eq!(shown.detail, "Variance 1.5");
        assert_eq!(shown.href, "/pos?tab=shifts&queue=approval");
        assert_eq!(shown.status, "closed");
        assert_eq!(shown.updated_at, 70);

        let shown = job().presentation();
        assert_eq!(shown.title, "POS · Payment item requires review");
        assert_eq!(shown.detail, "provider down");
        assert_eq!(shown.href, "/pos?tab=reports");
        assert_eq!(shown.status, "exception");
        assert_eq!(shown.updated_at, 80);
        assert_eq!(shown.relationship, "team");
    }

    #[test]
    fn variance_and_missing_timestamps_follow_js_number_semantics() {
        assert_eq!(shift(None, None).detail(), "Variance 0");
        assert_eq!(shift(None, None).updated_at(), 0);
        assert_eq!(shift(Some(100), Some(1)).detail(), "Variance 1");
        assert_eq!(shift(Some(105), Some(1)).detail(), "Variance 1.05");
        assert_eq!(shift(Some(110), Some(1)).detail(), "Variance 1.1");
        assert_eq!(shift(Some(-50), Some(1)).detail(), "Variance -0.5");
        assert_eq!(shift(Some(-5), Some(1)).detail(), "Variance -0.05");
        let bare = PosWorkRow::Job {
            id: "job-1".into(),
            state: "exception".into(),
            last_error: None,
            created_at: 80,
        };
        assert_eq!(bare.detail(), "");
    }

    #[test]
    fn purchase_overlay_matches_pos_work_redaction() {
        let draining = PosSalesPurchase {
            new_work: false,
            settle_existing: false,
            history: true,
        };
        for row in [cash(), refund(), shift(Some(0), Some(1)), job()] {
            assert!(!row.purchase_can_act(Some(&draining)));
            assert_eq!(row.purchase_queue(Some(&draining)), "waiting");
            assert!(row.purchase_can_act(None));
            assert_eq!(row.purchase_queue(None), "todo");
        }
        // `new_work = false` alone never drained POS rows: only
        // `settle_existing` gates the overlay.
        let no_new = PosSalesPurchase {
            settle_existing: true,
            ..draining
        };
        assert!(cash().purchase_can_act(Some(&no_new)));
        assert_eq!(cash().purchase_queue(Some(&no_new)), "todo");
        assert!(purchase_visible(None));
        assert!(purchase_visible(Some(&draining)));
        assert!(!purchase_visible(Some(&PosSalesPurchase {
            history: false,
            ..draining
        })));
    }

    #[test]
    fn consolidated_item_matches_the_retained_mapping_and_drain_overlay() {
        let item = pos_work_item(&cash(), None);
        assert_eq!(item.id, "move-1");
        assert_eq!(item.kind, "pos");
        assert_eq!(item.category, "cash");
        assert_eq!(item.title, "POS · Review cash drawer");
        assert_eq!(item.detail, "float");
        assert_eq!(item.href, "/pos?tab=shifts&queue=approval");
        assert_eq!(item.status, "requested");
        assert_eq!(item.updated_at, 100);
        assert_eq!(item.queue, "todo");
        assert!(item.can_act);
        assert_eq!(item.relationships, ["approval"]);

        let job_item = pos_work_item(&job(), None);
        assert_eq!(job_item.kind, "pos");
        assert_eq!(job_item.category, "job");
        assert_eq!(job_item.relationships, ["team"]);
        assert_eq!(job_item.href, "/pos?tab=reports");

        // Draining purchase (settle_existing=false): every category
        // waits and loses its action; new_work alone changes nothing.
        let draining = PosSalesPurchase {
            new_work: false,
            settle_existing: false,
            history: true,
        };
        for row in [cash(), refund(), shift(Some(150), Some(70)), job()] {
            let item = pos_work_item(&row, Some(&draining));
            assert_eq!(item.queue, "waiting", "{row:?}");
            assert!(!item.can_act, "{row:?}");
            assert_eq!(item.kind, "pos");
        }
        let no_new = PosSalesPurchase {
            settle_existing: true,
            ..draining
        };
        assert!(pos_work_item(&cash(), Some(&no_new)).can_act);

        // History gate: no items at all without history.
        let historyless = PosSalesPurchase {
            history: false,
            ..draining
        };
        assert!(pos_work_items(&[cash(), job()], Some(&historyless)).is_empty());
        assert_eq!(pos_work_items(&[cash(), job()], None).len(), 2);
        assert_eq!(
            pos_work_items(&[cash(), job()], Some(&draining))
                .iter()
                .map(|item| item.category)
                .collect::<Vec<_>>(),
            ["cash", "job"]
        );
    }

    #[test]
    fn source_validation_rejects_unexpected_states_and_stamps() {
        for row in [cash(), refund(), shift(None, None), job()] {
            assert!(row.validate_source().is_ok(), "{row:?}");
        }
        for bad in [
            PosWorkRow::Cash {
                id: String::new(),
                reason: "float".into(),
                created_at: 100,
            },
            PosWorkRow::Cash {
                id: "move-1".into(),
                reason: "float".into(),
                created_at: -1,
            },
            PosWorkRow::Refund {
                id: "refund-1".into(),
                reason: "review".into(),
                state: "approved".into(),
                created_at: 90,
            },
            PosWorkRow::Shift {
                id: "shift-1".into(),
                state: "open".into(),
                variance_minor: None,
                closed_at: None,
            },
            PosWorkRow::Shift {
                id: "shift-1".into(),
                state: "closed".into(),
                variance_minor: None,
                closed_at: Some(-1),
            },
            PosWorkRow::Job {
                id: "job-1".into(),
                state: "pending".into(),
                last_error: None,
                created_at: 80,
            },
        ] {
            assert_eq!(bad.validate_source(), Err(source_invalid_work()), "{bad:?}");
        }
    }

    #[test]
    fn work_guard_requires_module_and_fresh_context() {
        let now = TimestampMillis::new(1_000);
        let mut actor = PosReadActor {
            user_id: "manager".into(),
            company_id: erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
            branch_id: None,
            department_id: None,
            permissions: vec!["pos.approve".into()],
            modules: vec!["pos".into()],
            expires_at: 2_000,
        };
        assert!(actor.has_permission(PERMISSION_POS_APPROVE));
        assert!(actor.require_work(now).is_ok());
        actor.modules.clear();
        assert_eq!(
            actor.require_work(now).unwrap_err().code,
            "POS_MODULE_FORBIDDEN"
        );
        actor.modules.push("pos".into());
        actor.expires_at = 1_000;
        assert_eq!(
            actor.require_work(now).unwrap_err().code,
            "WORK_CONTEXT_CHANGED"
        );
    }
}
