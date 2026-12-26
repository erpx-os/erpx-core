//! Portable customer follow-up work row policy.
//!
//! Native successor of the retained TypeScript `customerFollowupWork`
//! composition (`adapters/followups.ts`) over the `list` owner read
//! (`domain/followups.ts` `customerFollowupWorkItems`): each row carries
//! exactly the facts that mapping reads — follow-up id, customer name,
//! next action, status, update time, due date, owner id/name, owner
//! eligibility and creator — and derives the exact presentation it
//! emitted (`customer_followup` type, `Customer follow-up · <customer>`
//! title, `/customer-followups/<id>` href, `todo`/`waiting`/`completed`
//! queue, responsible queue and the ineligible-owner blocker).
//!
//! The enforced-purchase overlay of the retained adapter
//! (`filterFollowupPurchasedWork` in `adapters/followup-purchases.ts`)
//! is kept as pure functions here: the caller supplies the per-order-kind
//! purchase facts and the filter read's per-row fact, and
//! [`CustomerFollowupWorkRow::filtered_presentation`] reproduces the
//! retained keep/redact decision byte-for-byte (drop is the caller's
//! lookup miss). `new_work` was never consulted by that overlay for
//! existing rows and changes nothing here.

use crate::domain::followups::valid_due_date;
use erpx_platform_shared_server::public::json_numbers::MAX_SAFE_INTEGER;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub fn source_invalid_work() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_FOLLOWUP_WORK_SOURCE_INVALID",
        "The customer follow-up work source is not available.",
    )
}

/// Retained work-item type of every row this port emits.
pub const WORK_TYPE: &str = "customer_followup";

/// Retained blocker for an open follow-up whose assigned owner is no
/// longer eligible.
pub const OWNER_INELIGIBLE_BLOCKER: &str =
    "Assigned owner is no longer eligible; a sales manager must reassign with a reason";

/// Retained next action of a non-open follow-up.
pub const RECORDED_NEXT_ACTION: &str = "Contact outcome recorded";

/// Retained next action after enforced-purchase redaction.
pub const REDACTED_NEXT_ACTION: &str = "Review retained customer follow-up";

/// Retained responsible queue when the owner has no display name.
pub const DEFAULT_RESPONSIBLE_QUEUE: &str = "Assigned sales colleague";

/// Retained order-kind capability for quotation sources.
pub const CAPABILITY_QUOTES: &str = "sales.quotes";
/// Retained order-kind capability for sales-order sources.
pub const CAPABILITY_ORDERS: &str = "sales.orders";

fn bounded_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 512 && !value.chars().any(char::is_control)
}

/// Epoch milliseconds of `due_dateT00:00:00Z` — the retained
/// `Date.parse(due_date + 'T00:00:00Z')`. `None` only for an invalid
/// calendar date, which [`CustomerFollowupWorkRow::validate_source`]
/// rejects before presentation.
pub fn due_at_ms(due_date: &str) -> Option<i64> {
    if !valid_due_date(due_date) {
        return None;
    }
    let year: i64 = due_date[0..4].parse().ok()?;
    let month: i64 = due_date[5..7].parse().ok()?;
    let day: i64 = due_date[8..10].parse().ok()?;
    let y_adj = if month <= 2 { year - 1 } else { year };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400_000)
}

/// One customer follow-up work row, as projected by the `list` reads
/// (`RD_FOLLOWUP_LIST_*`). Only the columns the retained work mapping
/// reads are retained; order/branch/department scope stays in the SQL.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CustomerFollowupWorkRow {
    pub id: String,
    pub customer_name: String,
    pub next_action: String,
    pub status: String,
    pub updated_at: i64,
    pub due_date: String,
    pub owner_id: String,
    pub owner_name: Option<String>,
    pub owner_eligible: bool,
    pub created_by: String,
}

impl CustomerFollowupWorkRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        if !bounded_id(&self.id)
            || !matches!(self.status.as_str(), "open" | "completed" | "cancelled")
            || !(0..=MAX_SAFE_INTEGER).contains(&self.updated_at)
            || !valid_due_date(&self.due_date)
            || !bounded_id(&self.owner_id)
            || !bounded_id(&self.created_by)
        {
            return Err(source_invalid_work());
        }
        Ok(())
    }

    pub fn is_open(&self) -> bool {
        self.status == "open"
    }

    /// Retained `canAct`: open, owner still eligible, the actor owns the
    /// follow-up and holds `commerce.sales`.
    pub fn can_act(&self, actor_id: &str, can_sell: bool) -> bool {
        self.is_open() && self.owner_eligible && self.owner_id == actor_id && can_sell
    }

    /// Retained queue: completed when not open, `todo` when actionable,
    /// otherwise `waiting`.
    pub fn queue(&self, actor_id: &str, can_sell: bool) -> &'static str {
        if !self.is_open() {
            "completed"
        } else if self.can_act(actor_id, can_sell) {
            "todo"
        } else {
            "waiting"
        }
    }

    /// Retained single relationship: `assigned` to the owner, `requested`
    /// by the creator, else `team`.
    pub fn relationship(&self, actor_id: &str) -> &'static str {
        if self.owner_id == actor_id {
            "assigned"
        } else if self.created_by == actor_id {
            "requested"
        } else {
            "team"
        }
    }

    pub fn responsible_queue(&self) -> String {
        // `String(owner_name ?? 'Assigned sales colleague')`: only a
        // missing name falls back; an empty name stays empty.
        self.owner_name
            .clone()
            .unwrap_or_else(|| DEFAULT_RESPONSIBLE_QUEUE.to_owned())
    }

    pub fn next_action_text(&self) -> String {
        if self.is_open() {
            self.next_action.clone()
        } else {
            RECORDED_NEXT_ACTION.to_owned()
        }
    }

    pub fn blocker(&self) -> Option<&'static str> {
        if self.is_open() && !self.owner_eligible {
            Some(OWNER_INELIGIBLE_BLOCKER)
        } else {
            None
        }
    }

    /// The exact presentation facts of the retained base mapping. The
    /// retained item sets no `actionKind` and no flow, so none is
    /// invented; a Work Projection mapper must not derive any here.
    pub fn presentation(&self, actor_id: &str, can_sell: bool) -> CustomerFollowupWorkPresentation {
        CustomerFollowupWorkPresentation {
            id: self.id.clone(),
            work_type: WORK_TYPE,
            title: format!("Customer follow-up · {}", self.customer_name),
            detail: self.next_action.clone(),
            href: format!("/customer-followups/{}", self.id),
            status: self.status.clone(),
            updated_at: self.updated_at,
            queue: self.queue(actor_id, can_sell),
            can_act: self.can_act(actor_id, can_sell),
            action_kind: None,
            responsible_queue: self.responsible_queue(),
            next_action: self.next_action_text(),
            due_at: due_at_ms(&self.due_date),
            blocker: self.blocker(),
            relationships: vec![self.relationship(actor_id)],
        }
    }

    /// The retained enforced-purchase presentation: the row survives
    /// unchanged only when the filter read grants action for it and the
    /// purchase for its order kind settles existing work. Otherwise
    /// exactly the retained redaction applies — no action, `work`
    /// action kind, `waiting` (completed stays completed), the review
    /// next action, and `assigned`/`approval` relationships removed.
    /// Rows absent from the filter read are dropped by the caller.
    pub fn filtered_presentation(
        &self,
        actor_id: &str,
        can_sell: bool,
        fact: &CustomerFollowupPurchaseFilterFact,
        purchases: &CustomerFollowupWorkPurchases,
    ) -> CustomerFollowupWorkPresentation {
        let mut shown = self.presentation(actor_id, can_sell);
        let settle_existing = purchases
            .for_order_kind(&fact.order_kind)
            .is_some_and(|purchase| purchase.settle_existing);
        if fact.can_act && settle_existing {
            return shown;
        }
        shown.can_act = false;
        shown.action_kind = Some("work");
        if shown.queue != "completed" {
            shown.queue = "waiting";
        }
        shown.next_action = REDACTED_NEXT_ACTION.to_owned();
        shown
            .relationships
            .retain(|value| !matches!(*value, "assigned" | "approval"));
        shown
    }
}

/// The presentation fields of one retained customer follow-up work item.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CustomerFollowupWorkPresentation {
    pub id: String,
    pub work_type: &'static str,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: &'static str,
    pub can_act: bool,
    pub action_kind: Option<&'static str>,
    pub responsible_queue: String,
    pub next_action: String,
    pub due_at: Option<i64>,
    pub blocker: Option<&'static str>,
    pub relationships: Vec<&'static str>,
}

/// One capability's purchase facts the retained adapter consulted.
/// `new_work` is carried for the binding's completeness; the enforced
/// work overlay never consulted it for existing rows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FollowupCapabilityPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// The `sales.quotes` / `sales.orders` purchase facts for the company.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CustomerFollowupWorkPurchases {
    pub quotes: FollowupCapabilityPurchase,
    pub orders: FollowupCapabilityPurchase,
}

impl CustomerFollowupWorkPurchases {
    /// Retained aggregate history: either capability's history suffices
    /// for the source to contribute at all.
    pub fn history(&self) -> bool {
        self.quotes.history || self.orders.history
    }

    pub fn for_order_kind(&self, order_kind: &str) -> Option<&FollowupCapabilityPurchase> {
        match order_kind {
            "quote" => Some(&self.quotes),
            "sales" => Some(&self.orders),
            _ => None,
        }
    }
}

/// Retained history gate: a purchase without any history contributes no
/// items at all. `None` means disabled enforcement, which leaves the
/// source untouched.
pub fn purchase_visible(purchases: Option<&CustomerFollowupWorkPurchases>) -> bool {
    purchases.is_none_or(|purchases| purchases.history())
}

/// One row of the enforced purchase-filter read (`RD_FOLLOWUP_FILTER_*`):
/// the follow-up's order kind and whether the current assignment may act
/// on it. Rows the filter read does not return are dropped upstream.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CustomerFollowupPurchaseFilterFact {
    pub id: String,
    pub order_kind: String,
    pub can_act: bool,
}

impl CustomerFollowupPurchaseFilterFact {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        if !bounded_id(&self.id) || !matches!(self.order_kind.as_str(), "quote" | "sales") {
            return Err(source_invalid_work());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(status: &str, owner_eligible: bool) -> CustomerFollowupWorkRow {
        CustomerFollowupWorkRow {
            id: "followup-1".into(),
            customer_name: "Anong Customer".into(),
            next_action: "Call to clarify installation".into(),
            status: status.into(),
            updated_at: 100,
            due_date: "2026-09-22".into(),
            owner_id: "owner".into(),
            owner_name: Some("Olga Owner".into()),
            owner_eligible,
            created_by: "creator".into(),
        }
    }

    #[test]
    fn presentation_matches_customer_followup_work_items_exactly() {
        let shown = row("open", true).presentation("owner", true);
        assert_eq!(shown.id, "followup-1");
        assert_eq!(shown.work_type, "customer_followup");
        assert_eq!(shown.title, "Customer follow-up · Anong Customer");
        assert_eq!(shown.detail, "Call to clarify installation");
        assert_eq!(shown.href, "/customer-followups/followup-1");
        assert_eq!(shown.status, "open");
        assert_eq!(shown.updated_at, 100);
        assert_eq!(shown.queue, "todo");
        assert!(shown.can_act);
        assert_eq!(shown.action_kind, None);
        assert_eq!(shown.responsible_queue, "Olga Owner");
        assert_eq!(shown.next_action, "Call to clarify installation");
        assert_eq!(shown.due_at, Some(1_790_035_200_000));
        assert_eq!(shown.blocker, None);
        assert_eq!(shown.relationships, vec!["assigned"]);
    }

    #[test]
    fn queue_relationship_and_blocker_follow_owner_eligibility_and_actor() {
        let open = row("open", true);
        // Another colleague: waiting/team; the creator: waiting/requested.
        assert_eq!(open.presentation("other", true).queue, "waiting");
        assert_eq!(open.presentation("other", true).relationships, vec!["team"]);
        assert_eq!(
            open.presentation("creator", true).relationships,
            vec!["requested"]
        );
        // Owner without `commerce.sales` waits but stays assigned.
        let no_sell = open.presentation("owner", false);
        assert_eq!(no_sell.queue, "waiting");
        assert!(!no_sell.can_act);
        assert_eq!(no_sell.relationships, vec!["assigned"]);
        // Ineligible owner: waiting with the retained blocker.
        let stuck = row("open", false).presentation("owner", true);
        assert_eq!(stuck.queue, "waiting");
        assert!(!stuck.can_act);
        assert_eq!(stuck.blocker, Some(OWNER_INELIGIBLE_BLOCKER));
    }

    #[test]
    fn non_open_rows_complete_with_recorded_outcome_and_no_blocker() {
        for status in ["completed", "cancelled"] {
            let shown = row(status, false).presentation("owner", true);
            assert_eq!(shown.queue, "completed", "{status}");
            assert!(!shown.can_act);
            assert_eq!(shown.next_action, "Contact outcome recorded");
            assert_eq!(shown.blocker, None);
            assert_eq!(shown.detail, "Call to clarify installation");
        }
    }

    #[test]
    fn responsible_queue_defaults_only_for_a_missing_name() {
        let mut bare = row("open", true);
        bare.owner_name = None;
        assert_eq!(bare.responsible_queue(), "Assigned sales colleague");
        bare.owner_name = Some(String::new());
        assert_eq!(bare.responsible_queue(), "");
    }

    #[test]
    fn due_at_is_the_utc_midnight_epoch_of_the_due_date() {
        assert_eq!(due_at_ms("1970-01-01"), Some(0));
        assert_eq!(due_at_ms("2026-01-01"), Some(1_767_225_600_000));
        assert_eq!(due_at_ms("2026-09-22"), Some(1_790_035_200_000));
        assert_eq!(due_at_ms("2024-02-29"), Some(1_709_164_800_000));
        assert_eq!(due_at_ms("2026-02-29"), None);
        assert_eq!(due_at_ms("22-09-2026"), None);
    }

    #[test]
    fn source_validation_rejects_unexpected_status_stamps_and_dates() {
        assert!(row("open", true).validate_source().is_ok());
        let cases = [
            CustomerFollowupWorkRow {
                status: "pending".into(),
                ..row("open", true)
            },
            CustomerFollowupWorkRow {
                updated_at: -1,
                ..row("open", true)
            },
            CustomerFollowupWorkRow {
                updated_at: MAX_SAFE_INTEGER + 1,
                ..row("open", true)
            },
            CustomerFollowupWorkRow {
                due_date: "2026-13-01".into(),
                ..row("open", true)
            },
            CustomerFollowupWorkRow {
                id: String::new(),
                ..row("open", true)
            },
            CustomerFollowupWorkRow {
                owner_id: "own\ter".into(),
                ..row("open", true)
            },
        ];
        for bad in cases {
            assert_eq!(bad.validate_source(), Err(source_invalid_work()), "{bad:?}");
        }
    }

    fn purchases(quotes_settle: bool, orders_settle: bool) -> CustomerFollowupWorkPurchases {
        CustomerFollowupWorkPurchases {
            quotes: FollowupCapabilityPurchase {
                new_work: true,
                settle_existing: quotes_settle,
                history: true,
            },
            orders: FollowupCapabilityPurchase {
                new_work: true,
                settle_existing: orders_settle,
                history: true,
            },
        }
    }

    fn fact(id: &str, order_kind: &str, can_act: bool) -> CustomerFollowupPurchaseFilterFact {
        CustomerFollowupPurchaseFilterFact {
            id: id.into(),
            order_kind: order_kind.into(),
            can_act,
        }
    }

    #[test]
    fn purchase_overlay_keeps_only_granted_settle_existing_rows() {
        let draining = purchases(true, false);
        let open = row("open", true);
        // Granted + settleable (quote): unchanged base presentation.
        let kept = open.filtered_presentation(
            "owner",
            true,
            &fact("followup-1", "quote", true),
            &draining,
        );
        assert_eq!(kept, open.presentation("owner", true));
        // Granted but the sales purchase drains: redacted.
        let drained = open.filtered_presentation(
            "owner",
            true,
            &fact("followup-1", "sales", true),
            &draining,
        );
        assert!(!drained.can_act);
        assert_eq!(drained.action_kind, Some("work"));
        assert_eq!(drained.queue, "waiting");
        assert_eq!(drained.next_action, "Review retained customer follow-up");
        assert!(drained.relationships.is_empty());
        // Filter refusal redacts even when the purchase settles.
        let refused = open.filtered_presentation(
            "owner",
            true,
            &fact("followup-1", "quote", false),
            &draining,
        );
        assert!(!refused.can_act);
        assert_eq!(refused.queue, "waiting");
        // A creator relationship survives redaction; completed stays completed.
        let by_creator = open.filtered_presentation(
            "creator",
            true,
            &fact("followup-1", "sales", true),
            &draining,
        );
        assert_eq!(by_creator.relationships, vec!["requested"]);
        let done = row("completed", true).filtered_presentation(
            "owner",
            true,
            &fact("followup-1", "sales", false),
            &draining,
        );
        assert_eq!(done.queue, "completed");
        assert_eq!(done.next_action, "Review retained customer follow-up");
    }

    #[test]
    fn purchase_visibility_is_any_capability_history() {
        assert!(purchase_visible(None));
        let cap = |history: bool| FollowupCapabilityPurchase {
            new_work: false,
            settle_existing: false,
            history,
        };
        assert!(!purchase_visible(Some(&CustomerFollowupWorkPurchases {
            quotes: cap(false),
            orders: cap(false),
        })));
        assert!(purchase_visible(Some(&CustomerFollowupWorkPurchases {
            quotes: cap(true),
            orders: cap(false),
        })));
        assert!(purchase_visible(Some(&CustomerFollowupWorkPurchases {
            quotes: cap(false),
            orders: cap(true),
        })));
        let both = purchases(true, true);
        assert_eq!(both.for_order_kind("quote"), Some(&both.quotes));
        assert_eq!(both.for_order_kind("sales"), Some(&both.orders));
        assert_eq!(both.for_order_kind("invoice"), None);
    }
}
