//! Portable Procurement work-queue row policy.
//!
//! Native successor of the retained TypeScript `rfqWork` and
//! `supplierPromiseWork` mappings (`domain/rfqs.ts` `rfqWorkItems`,
//! `domain/supplier-promises.ts` `promiseWorkItems`) over the owner
//! work-row reads (`RD_RFQ_WORK_ROWS`, `RD_PROMISE_WORK_ROWS` in
//! `adapters/native_read_sql.rs`). Each row carries exactly the facts
//! those mappings read and derives the exact presentation they
//! emitted.
//!
//! RFQ rows: `Supplier quotation reviews` in Work Projection
//! (`!beta` job, production module `procurement`). Visibility is the
//! retained gate chain: `commerce.read` (an actor without it gets an
//! empty queue), then the owner read's Company/branch/department
//! scope. `canAct` additionally needs `commerce.purchase`, and in
//! `review` also `commerce.approve` plus independence from the
//! creator, submitter and selected-offer recorder, judged through
//! the actor's same-person ids ([`ProcurementWorkActor::same_person`],
//! the retained `samePerson(actor, id)` with `actor.userId` or a
//! merged `personUserIds` entry; `null` never matches).
//!
//! Supplier-promise rows: `Supplier confirmations` (`!beta`, module
//! `procurement`). Same read gate; `canAct` needs
//! `commerce.purchase`.
//!
//! The purchase overlay of the retained adapters
//! (`procurementPurchaseAccess`, capability `supply.purchasing`) is
//! kept as pure functions of the row: a purchase without history
//! contributes no rows ([`purchase_visible`]); an RFQ purchase
//! without new work, and a promise purchase that cannot settle
//! existing work, drain every row to `canAct = false` in the
//! `waiting` queue. The overlay never rewrites `actionKind` or
//! `relationships`, which keep their base values. `None` means
//! disabled enforcement, which leaves the rows untouched. The
//! `!beta` job skips and the production `procurement` module gate
//! stay Work Projection binding concerns.

use super::valid_date;
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};

const MAX_SAFE: i64 = 9_007_199_254_740_991;

pub fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROCUREMENT_WORK_SOURCE_INVALID",
        "The Procurement work source is not available.",
    )
}

/// Retained work-item type of every RFQ row.
pub const RFQ_WORK_TYPE: &str = "procurement_rfq";

/// Retained work-item type of every supplier-promise row.
pub const PROMISE_WORK_TYPE: &str = "supplier_promise";

/// Account-derived facts for the selected work context. Composition
/// builds this from the current assignment; nothing is accepted from
/// the request. `same_person_ids` carries the merged-identity user
/// ids beyond `user_id` (the retained `iam.personUserIds` fact) used
/// by the RFQ independence check.
#[derive(Clone, Debug)]
pub struct ProcurementWorkActor {
    pub user_id: String,
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub department_id: Option<RecordId>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub same_person_ids: Vec<String>,
    pub expires_at: i64,
}

impl ProcurementWorkActor {
    fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Retained `commerce.read` fact: without it both work sources
    /// return an empty queue.
    pub fn can_read(&self) -> bool {
        self.has("commerce.read")
    }

    /// Retained `commerce.purchase` fact behind every row's `canAct`.
    pub fn can_purchase(&self) -> bool {
        self.has("commerce.purchase")
    }

    /// Retained `commerce.approve` fact behind RFQ review `canAct`.
    pub fn can_approve(&self) -> bool {
        self.has("commerce.approve")
    }

    /// Retained `samePerson(actor, id)`: `null`/missing never
    /// matches; a string matches the actor's own user id or one of
    /// the merged person user ids.
    pub fn same_person(&self, id: Option<&str>) -> bool {
        id.is_some_and(|id| {
            id == self.user_id || self.same_person_ids.iter().any(|value| value == id)
        })
    }

    /// Owner read gate shared by the Procurement reads:
    /// `commerce.read`, the `procurement` module, and a fresh
    /// selected context.
    pub fn require_read(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        if !self.can_read() {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant purchasing read access.",
            ));
        }
        if !self.modules.iter().any(|value| value == "procurement") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "MODULE_FORBIDDEN",
                "Your current role cannot access Procurement.",
            ));
        }
        if now.get() >= self.expires_at {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your selected work context changed. Review the current workspace and role.",
            ));
        }
        Ok(())
    }
}

/// The `supply.purchasing` purchase facts the retained work adapters
/// consulted (`procurementPurchaseAccess`). `None` at the call site
/// means disabled enforcement, which leaves the rows untouched.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcurementPurchasingAccess {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// Retained history gate shared by both adapters: a purchase without
/// history contributes no items at all.
pub fn purchase_visible(purchase: Option<&ProcurementPurchasingAccess>) -> bool {
    purchase.is_none_or(|purchase| purchase.history)
}

fn text_ok(value: &str) -> bool {
    !value.is_empty() && value.trim() == value && value.chars().count() <= 2_000
}

fn stamp_ok(value: i64) -> bool {
    (0..=MAX_SAFE).contains(&value)
}

fn person_ok(value: &Option<String>) -> bool {
    value.as_ref().is_none_or(|id| RecordId::new(id).is_ok())
}

/// JavaScript `Number(milli) / 1000` rendered back to a string for a
/// validated safe-integer milli: whole units when the remainder is
/// zero, otherwise the exact three-digit fraction with trailing
/// zeros trimmed (`1500 -> "1.5"`, `10 -> "0.01"`, `1 -> "0.001"`).
fn milli_units(milli: i64) -> String {
    let units = milli / 1000;
    let remainder = milli % 1000;
    if remainder == 0 {
        return units.to_string();
    }
    let fraction = format!("{remainder:03}");
    format!("{units}.{}", fraction.trim_end_matches('0'))
}

/// Days from 1970-01-01 for a valid `YYYY-MM-DD` date (Howard
/// Hinnant's days-from-civil), so `due_at` is the retained
/// `Date.parse(date + 'T00:00:00Z')` epoch-millisecond value.
fn epoch_millis(date: &str) -> i64 {
    let parse = |range: std::ops::Range<usize>| date[range].parse::<i64>().unwrap_or(0);
    let (year, month, day) = (parse(0..4), parse(5..7), parse(8..10));
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468) * 86_400_000
}

/// One RFQ work row, as projected by `RD_RFQ_WORK_ROWS`
/// (`r.*`, the selected offer's `recorded_by` as `offer_recorder`,
/// `source_ready`, `eligible_count`). Only the columns the retained
/// `rfqWorkItems` mapping reads are retained; the SQL already
/// excludes `ordered`/`cancelled`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RfqWorkRow {
    pub id: String,
    pub title: String,
    pub demand_evidence: String,
    pub status: String,
    pub updated_at: i64,
    pub needed_date: String,
    pub created_by: Option<String>,
    pub submitted_by: Option<String>,
    pub offer_recorder: Option<String>,
    pub source_ready: bool,
    pub eligible_count: i64,
}

impl RfqWorkRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        let valid = RecordId::new(&self.id).is_ok()
            && text_ok(&self.title)
            && text_ok(&self.demand_evidence)
            && matches!(self.status.as_str(), "collecting" | "review" | "approved")
            && stamp_ok(self.updated_at)
            && valid_date(&self.needed_date)
            && person_ok(&self.created_by)
            && person_ok(&self.submitted_by)
            && person_ok(&self.offer_recorder)
            && stamp_ok(self.eligible_count);
        if valid { Ok(()) } else { Err(source_invalid()) }
    }

    pub fn is_review(&self) -> bool {
        self.status == "review"
    }

    /// Retained `canAct` before any purchase overlay:
    /// `canPurchase && (!review || (canApprove && none of
    /// created_by/submitted_by/offer_recorder is the same person))`.
    pub fn can_act(&self, actor: &ProcurementWorkActor) -> bool {
        actor.can_purchase()
            && (!self.is_review()
                || (actor.can_approve()
                    && !actor.same_person(self.created_by.as_deref())
                    && !actor.same_person(self.submitted_by.as_deref())
                    && !actor.same_person(self.offer_recorder.as_deref())))
    }

    /// Retained `actionKind`: `approval` only for an actionable
    /// review row, else `work`.
    pub fn action_kind(&self, actor: &ProcurementWorkActor) -> &'static str {
        if self.is_review() && self.can_act(actor) {
            "approval"
        } else {
            "work"
        }
    }

    pub fn queue(&self, actor: &ProcurementWorkActor) -> &'static str {
        if self.can_act(actor) {
            "todo"
        } else {
            "waiting"
        }
    }

    pub fn relationship(&self, actor: &ProcurementWorkActor) -> &'static str {
        if self.can_act(actor) {
            "assigned"
        } else {
            "team"
        }
    }

    pub fn title_text(&self) -> String {
        format!("Supplier quotations · {}", self.title)
    }

    pub fn href(&self) -> String {
        format!("/procurement-rfqs/{}", self.id)
    }

    /// Retained `dueAt`: `Date.parse(needed_date + 'T00:00:00Z')`.
    pub fn due_at(&self) -> i64 {
        epoch_millis(&self.needed_date)
    }

    pub fn responsible_queue(&self) -> &'static str {
        if self.is_review() {
            "Independent purchasing manager"
        } else {
            "Purchasing team"
        }
    }

    /// Retained next action, in the retained precedence: an unready
    /// source requisition first, then review, then approved, then
    /// collecting.
    pub fn next_action(&self) -> &'static str {
        if !self.source_ready {
            "Resolve the source requisition or cancel this quotation request"
        } else if self.is_review() {
            "Independently review supplier comparison and award"
        } else if self.status == "approved" {
            "Create purchase order from approved offer"
        } else {
            "Collect quotations and propose an award"
        }
    }

    /// Retained blocker: an unready source masks the eligible-
    /// recipient check.
    pub fn blocker(&self) -> Option<&'static str> {
        if !self.source_ready {
            Some("Source requisition is no longer approved and ready with the same demand")
        } else if self.eligible_count > 0 {
            None
        } else {
            Some(
                "No eligible recipient; Company administrator must repair purchasing role coverage",
            )
        }
    }

    /// The exact presentation facts the retained mapping emitted.
    pub fn presentation(&self, actor: &ProcurementWorkActor) -> RfqWorkPresentation {
        RfqWorkPresentation {
            item_type: RFQ_WORK_TYPE.to_owned(),
            title: self.title_text(),
            detail: self.demand_evidence.clone(),
            href: self.href(),
            status: self.status.clone(),
            updated_at: self.updated_at,
            queue: self.queue(actor).to_owned(),
            can_act: self.can_act(actor),
            action_kind: self.action_kind(actor).to_owned(),
            due_at: self.due_at(),
            responsible_queue: self.responsible_queue().to_owned(),
            next_action: self.next_action().to_owned(),
            blocker: self.blocker().map(str::to_owned),
            relationship: self.relationship(actor).to_owned(),
        }
    }

    /// Purchase-redacted action fact, mirroring the retained
    /// `rfqWork` overlay: with a `supply.purchasing` purchase that
    /// allows no new work the row loses its action. History
    /// visibility is the caller's separate first stage
    /// ([`purchase_visible`]); `None` leaves the row untouched.
    pub fn purchase_can_act(
        &self,
        actor: &ProcurementWorkActor,
        purchase: Option<&ProcurementPurchasingAccess>,
    ) -> bool {
        self.can_act(actor) && purchase.is_none_or(|purchase| purchase.new_work)
    }

    /// Purchase-redacted queue, mirroring the retained overlay:
    /// purchases without new work wait, everything else keeps its
    /// base queue.
    pub fn purchase_queue(
        &self,
        actor: &ProcurementWorkActor,
        purchase: Option<&ProcurementPurchasingAccess>,
    ) -> &'static str {
        match purchase {
            Some(purchase) if !purchase.new_work => "waiting",
            _ => self.queue(actor),
        }
    }
}

/// The presentation fields of one retained RFQ work item.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RfqWorkPresentation {
    pub item_type: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub action_kind: String,
    pub due_at: i64,
    pub responsible_queue: String,
    pub next_action: String,
    pub blocker: Option<String>,
    pub relationship: String,
}

/// One consolidated RFQ work item: the retained base presentation
/// with the retained `supply.purchasing` drain overlay applied to
/// `queue`/`can_act` only. Mirroring the retained adapter map
/// (`{...item, canAct: false, queue: "waiting"}`), the drain never
/// rewrites `action_kind` or `relationship`: a drained actionable
/// review row keeps `actionKind: "approval"` and its base
/// relationship while waiting with `canAct: false`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RfqWorkItem {
    pub id: String,
    pub item_type: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub action_kind: String,
    pub due_at: i64,
    pub responsible_queue: String,
    pub next_action: String,
    pub blocker: Option<String>,
    pub relationship: String,
}

/// Map one row with its resolved `supply.purchasing` purchase fact
/// (`None` = enforcement disabled). History visibility is the
/// caller's first stage ([`purchase_visible`], applied by
/// [`rfq_work_items`]).
pub fn rfq_work_item(
    row: &RfqWorkRow,
    actor: &ProcurementWorkActor,
    purchase: Option<&ProcurementPurchasingAccess>,
) -> RfqWorkItem {
    let base = row.presentation(actor);
    RfqWorkItem {
        id: row.id.clone(),
        item_type: base.item_type,
        title: base.title,
        detail: base.detail,
        href: base.href,
        status: base.status,
        updated_at: base.updated_at,
        queue: row.purchase_queue(actor, purchase).to_owned(),
        can_act: row.purchase_can_act(actor, purchase),
        action_kind: base.action_kind,
        due_at: base.due_at,
        responsible_queue: base.responsible_queue,
        next_action: base.next_action,
        blocker: base.blocker,
        relationship: base.relationship,
    }
}

/// Map scoped rows to work items, applying the retained purchase
/// stages in order: a purchase without history contributes no items
/// at all; otherwise the new-work drain rewrites
/// `canAct`/`queue` per [`rfq_work_item`]. Row order is preserved
/// exactly as the owner read returned it (`needed_date`).
pub fn rfq_work_items(
    rows: &[RfqWorkRow],
    actor: &ProcurementWorkActor,
    purchase: Option<&ProcurementPurchasingAccess>,
) -> Vec<RfqWorkItem> {
    if !purchase_visible(purchase) {
        return Vec::new();
    }
    rows.iter()
        .map(|row| rfq_work_item(row, actor, purchase))
        .collect()
}

/// One supplier-promise work row, as projected by
/// `RD_PROMISE_WORK_ROWS` (`o.*` plus `followup_date`, `outstanding`,
/// `promised`, `candidates`). Only the columns the retained
/// `promiseWorkItems` mapping reads are retained; the SQL already
/// restricts to purchase orders in `confirmed`/`partially_fulfilled`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupplierPromiseWorkRow {
    pub id: String,
    pub number: String,
    pub updated_at: i64,
    pub due_date: String,
    pub followup_date: String,
    pub outstanding_milli: i64,
    pub promised_milli: i64,
    pub candidates: i64,
}

impl SupplierPromiseWorkRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        let valid = RecordId::new(&self.id).is_ok()
            && text_ok(&self.number)
            && stamp_ok(self.updated_at)
            && valid_date(&self.due_date)
            && valid_date(&self.followup_date)
            && stamp_ok(self.outstanding_milli)
            && stamp_ok(self.promised_milli)
            && stamp_ok(self.candidates);
        if valid { Ok(()) } else { Err(source_invalid()) }
    }

    /// Retained `max(0, outstanding - promised)`.
    pub fn unconfirmed_milli(&self) -> i64 {
        (self.outstanding_milli - self.promised_milli).max(0)
    }

    /// Retained `canAct` before any purchase overlay: the purchase
    /// permission alone.
    pub fn can_act(&self, actor: &ProcurementWorkActor) -> bool {
        actor.can_purchase()
    }

    pub fn queue(&self, actor: &ProcurementWorkActor) -> &'static str {
        if self.can_act(actor) {
            "todo"
        } else {
            "waiting"
        }
    }

    pub fn relationship(&self, actor: &ProcurementWorkActor) -> &'static str {
        if self.can_act(actor) {
            "assigned"
        } else {
            "team"
        }
    }

    /// Retained status: `awaiting_supplier_confirmation` while any
    /// outstanding quantity is unconfirmed, else
    /// `awaiting_receipt`.
    pub fn status(&self) -> &'static str {
        if self.unconfirmed_milli() > 0 {
            "awaiting_supplier_confirmation"
        } else {
            "awaiting_receipt"
        }
    }

    pub fn title_text(&self) -> String {
        format!("Supplier follow-up · {}", self.number)
    }

    /// Retained detail: `${outstanding/1000} outstanding ·
    /// ${unconfirmed/1000} not confirmed by supplier`, with the
    /// JavaScript quotient rendered exactly.
    pub fn detail(&self) -> String {
        format!(
            "{} outstanding · {} not confirmed by supplier",
            milli_units(self.outstanding_milli),
            milli_units(self.unconfirmed_milli())
        )
    }

    pub fn href(&self) -> String {
        format!("/commerce/orders/{}#supplier-promises", self.id)
    }

    /// Retained `dueAt` date choice: the order due date wins only
    /// while unconfirmed quantities remain and it precedes the
    /// follow-up date; otherwise the follow-up date.
    pub fn due_date_text(&self) -> &str {
        if self.unconfirmed_milli() > 0 && self.due_date < self.followup_date {
            &self.due_date
        } else {
            &self.followup_date
        }
    }

    /// Retained `dueAt`: `Date.parse(<chosen date> + 'T00:00:00Z')`.
    pub fn due_at(&self) -> i64 {
        epoch_millis(self.due_date_text())
    }

    pub fn responsible_queue(&self) -> &'static str {
        "Purchasing team"
    }

    pub fn next_action(&self) -> &'static str {
        if self.unconfirmed_milli() > 0 {
            "Obtain supplier confirmation for remaining quantities"
        } else {
            "Follow up promised delivery and actual receipts"
        }
    }

    pub fn blocker(&self) -> Option<&'static str> {
        if self.candidates > 0 {
            None
        } else {
            Some("No eligible purchasing operator; Company administrator must repair role coverage")
        }
    }

    /// The exact presentation fields the retained mapping emitted.
    /// It sets no `actionKind`, so none is invented here.
    pub fn presentation(&self, actor: &ProcurementWorkActor) -> SupplierPromiseWorkPresentation {
        SupplierPromiseWorkPresentation {
            item_type: PROMISE_WORK_TYPE.to_owned(),
            title: self.title_text(),
            detail: self.detail(),
            href: self.href(),
            status: self.status().to_owned(),
            updated_at: self.updated_at,
            queue: self.queue(actor).to_owned(),
            can_act: self.can_act(actor),
            due_at: self.due_at(),
            responsible_queue: self.responsible_queue().to_owned(),
            next_action: self.next_action().to_owned(),
            blocker: self.blocker().map(str::to_owned),
            relationship: self.relationship(actor).to_owned(),
        }
    }

    /// Purchase-redacted action fact, mirroring the retained
    /// `supplierPromiseWork` overlay: with a `supply.purchasing`
    /// purchase that cannot settle existing work the row loses its
    /// action. History visibility is the caller's separate first
    /// stage ([`purchase_visible`]); `None` leaves the row untouched.
    pub fn purchase_can_act(
        &self,
        actor: &ProcurementWorkActor,
        purchase: Option<&ProcurementPurchasingAccess>,
    ) -> bool {
        self.can_act(actor) && purchase.is_none_or(|purchase| purchase.settle_existing)
    }

    /// Purchase-redacted queue, mirroring the retained overlay:
    /// purchases that cannot settle existing work wait, everything
    /// else keeps its base queue.
    pub fn purchase_queue(
        &self,
        actor: &ProcurementWorkActor,
        purchase: Option<&ProcurementPurchasingAccess>,
    ) -> &'static str {
        match purchase {
            Some(purchase) if !purchase.settle_existing => "waiting",
            _ => self.queue(actor),
        }
    }
}

/// One consolidated supplier-promise work item: the retained base
/// presentation with the retained `supply.purchasing` settle drain
/// applied to `queue`/`can_act` only (`{...item, canAct: false,
/// queue: "waiting"}`). The retained promise mapping sets no
/// `actionKind`, and the drain never rewrites `relationship`, so a
/// drained item keeps its base relationship (including `assigned`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupplierPromiseWorkItem {
    pub id: String,
    pub item_type: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub due_at: i64,
    pub responsible_queue: String,
    pub next_action: String,
    pub blocker: Option<String>,
    pub relationship: String,
}

/// Map one row with its resolved `supply.purchasing` purchase fact
/// (`None` = enforcement disabled). History visibility is the
/// caller's first stage ([`purchase_visible`], applied by
/// [`supplier_promise_work_items`]).
pub fn supplier_promise_work_item(
    row: &SupplierPromiseWorkRow,
    actor: &ProcurementWorkActor,
    purchase: Option<&ProcurementPurchasingAccess>,
) -> SupplierPromiseWorkItem {
    let base = row.presentation(actor);
    SupplierPromiseWorkItem {
        id: row.id.clone(),
        item_type: base.item_type,
        title: base.title,
        detail: base.detail,
        href: base.href,
        status: base.status,
        updated_at: base.updated_at,
        queue: row.purchase_queue(actor, purchase).to_owned(),
        can_act: row.purchase_can_act(actor, purchase),
        due_at: base.due_at,
        responsible_queue: base.responsible_queue,
        next_action: base.next_action,
        blocker: base.blocker,
        relationship: base.relationship,
    }
}

/// Map scoped rows to work items, applying the retained purchase
/// stages in order: a purchase without history contributes no items
/// at all; otherwise the settle-existing drain rewrites
/// `canAct`/`queue` per [`supplier_promise_work_item`]. Row order is
/// preserved exactly as the owner read returned it (`due_date, id`).
pub fn supplier_promise_work_items(
    rows: &[SupplierPromiseWorkRow],
    actor: &ProcurementWorkActor,
    purchase: Option<&ProcurementPurchasingAccess>,
) -> Vec<SupplierPromiseWorkItem> {
    if !purchase_visible(purchase) {
        return Vec::new();
    }
    rows.iter()
        .map(|row| supplier_promise_work_item(row, actor, purchase))
        .collect()
}

/// The presentation fields of one retained supplier-promise work item.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupplierPromiseWorkPresentation {
    pub item_type: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub due_at: i64,
    pub responsible_queue: String,
    pub next_action: String,
    pub blocker: Option<String>,
    pub relationship: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    fn actor(permissions: &[&str]) -> ProcurementWorkActor {
        ProcurementWorkActor {
            user_id: "manager".into(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: None,
            department_id: None,
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            modules: vec!["procurement".into()],
            same_person_ids: Vec::new(),
            expires_at: NOW.get() + 60_000,
        }
    }

    fn rfq(status: &str) -> RfqWorkRow {
        RfqWorkRow {
            id: "rfq-1".into(),
            title: "Steel brackets".into(),
            demand_evidence: "Production needs brackets".into(),
            status: status.into(),
            updated_at: 100,
            needed_date: "2026-09-06".into(),
            created_by: Some("owner".into()),
            submitted_by: Some("buyer".into()),
            offer_recorder: Some("recorder".into()),
            source_ready: true,
            eligible_count: 1,
        }
    }

    fn promise(outstanding: i64, promised: i64) -> SupplierPromiseWorkRow {
        SupplierPromiseWorkRow {
            id: "order-1".into(),
            number: "PO-100".into(),
            updated_at: 200,
            due_date: "2026-09-05".into(),
            followup_date: "2026-09-08".into(),
            outstanding_milli: outstanding,
            promised_milli: promised,
            candidates: 1,
        }
    }

    #[test]
    fn rfq_presentation_matches_rfq_work_exactly() {
        let buyer = actor(&["commerce.read", "commerce.purchase", "commerce.approve"]);
        let collecting = rfq("collecting").presentation(&buyer);
        assert_eq!(collecting.item_type, "procurement_rfq");
        assert_eq!(collecting.title, "Supplier quotations · Steel brackets");
        assert_eq!(collecting.detail, "Production needs brackets");
        assert_eq!(collecting.href, "/procurement-rfqs/rfq-1");
        assert_eq!(collecting.status, "collecting");
        assert_eq!(collecting.updated_at, 100);
        assert_eq!(collecting.queue, "todo");
        assert!(collecting.can_act);
        assert_eq!(collecting.action_kind, "work");
        assert_eq!(collecting.due_at, 1_788_652_800_000);
        assert_eq!(collecting.responsible_queue, "Purchasing team");
        assert_eq!(
            collecting.next_action,
            "Collect quotations and propose an award"
        );
        assert_eq!(collecting.blocker, None);
        assert_eq!(collecting.relationship, "assigned");

        let approved = rfq("approved");
        assert_eq!(
            approved.next_action(),
            "Create purchase order from approved offer"
        );
        assert_eq!(approved.action_kind(&buyer), "work");
    }

    #[test]
    fn rfq_review_requires_an_independent_approver() {
        let approver = actor(&["commerce.read", "commerce.purchase", "commerce.approve"]);
        let review = rfq("review");
        let independent = review.presentation(&approver);
        assert!(independent.can_act);
        assert_eq!(independent.action_kind, "approval");
        assert_eq!(independent.queue, "todo");
        assert_eq!(independent.relationship, "assigned");
        assert_eq!(
            independent.responsible_queue,
            "Independent purchasing manager"
        );
        assert_eq!(
            independent.next_action,
            "Independently review supplier comparison and award"
        );

        // Creator, submitter and offer recorder are each excluded,
        // through either the actor id or a merged person id.
        for who in ["owner", "buyer", "recorder"] {
            let mut same = approver.clone();
            same.same_person_ids = vec![who.into()];
            let row = review.presentation(&same);
            assert!(!row.can_act, "{who} must not act");
            assert_eq!(row.action_kind, "work");
            assert_eq!(row.queue, "waiting");
            assert_eq!(row.relationship, "team");
            // The responsible queue stays the review queue regardless.
            assert_eq!(row.responsible_queue, "Independent purchasing manager");
        }
        let mut self_actor = approver.clone();
        self_actor.user_id = "recorder".into();
        assert!(!review.can_act(&self_actor));

        // Without commerce.approve a review row never acts; without
        // commerce.purchase no row acts.
        assert!(!review.can_act(&actor(&["commerce.read", "commerce.purchase"])));
        assert!(!rfq("collecting").can_act(&actor(&["commerce.read", "commerce.approve"])));
        assert!(rfq("approved").can_act(&approver));
    }

    #[test]
    fn rfq_blocker_and_next_action_follow_source_readiness_first() {
        let mut blocked = rfq("review");
        blocked.source_ready = false;
        blocked.eligible_count = 0;
        assert_eq!(
            blocked.next_action(),
            "Resolve the source requisition or cancel this quotation request"
        );
        assert_eq!(
            blocked.blocker(),
            Some("Source requisition is no longer approved and ready with the same demand")
        );

        let mut uncovered = rfq("collecting");
        uncovered.eligible_count = 0;
        assert_eq!(
            uncovered.blocker(),
            Some(
                "No eligible recipient; Company administrator must repair purchasing role coverage"
            )
        );
        assert_eq!(
            uncovered.next_action(),
            "Collect quotations and propose an award"
        );
    }

    #[test]
    fn promise_presentation_matches_supplier_promise_work_exactly() {
        let buyer = actor(&["commerce.read", "commerce.purchase"]);
        let open = promise(6_000, 4_000).presentation(&buyer);
        assert_eq!(open.item_type, "supplier_promise");
        assert_eq!(open.title, "Supplier follow-up · PO-100");
        assert_eq!(open.detail, "6 outstanding · 2 not confirmed by supplier");
        assert_eq!(open.href, "/commerce/orders/order-1#supplier-promises");
        assert_eq!(open.status, "awaiting_supplier_confirmation");
        assert_eq!(open.updated_at, 200);
        assert_eq!(open.queue, "todo");
        assert!(open.can_act);
        assert_eq!(open.responsible_queue, "Purchasing team");
        assert_eq!(
            open.next_action,
            "Obtain supplier confirmation for remaining quantities"
        );
        assert_eq!(open.blocker, None);
        assert_eq!(open.relationship, "assigned");
        // Unconfirmed remains and due (09-05) precedes follow-up
        // (09-08): the due date wins.
        assert_eq!(open.due_at, 1_788_566_400_000);

        let covered = promise(6_000, 6_000).presentation(&buyer);
        assert_eq!(covered.status, "awaiting_receipt");
        assert_eq!(
            covered.detail,
            "6 outstanding · 0 not confirmed by supplier"
        );
        assert_eq!(
            covered.next_action,
            "Follow up promised delivery and actual receipts"
        );
        // Fully promised: the follow-up date is used.
        assert_eq!(covered.due_at, 1_788_825_600_000);

        // Over-promised clamps unconfirmed at zero, like the mapping.
        let over = promise(1_500, 2_000);
        assert_eq!(over.unconfirmed_milli(), 0);
        assert_eq!(
            over.detail(),
            "1.5 outstanding · 0 not confirmed by supplier"
        );
        assert_eq!(over.status(), "awaiting_receipt");

        let mut uncovered = promise(10, 0);
        uncovered.candidates = 0;
        assert_eq!(
            uncovered.detail(),
            "0.01 outstanding · 0.01 not confirmed by supplier"
        );
        assert_eq!(
            uncovered.blocker(),
            Some(
                "No eligible purchasing operator; Company administrator must repair role coverage"
            )
        );
        // Read-only actors wait with the team relationship.
        let viewer = actor(&["commerce.read"]);
        assert_eq!(promise(6_000, 4_000).queue(&viewer), "waiting");
        assert_eq!(promise(6_000, 4_000).relationship(&viewer), "team");
        assert!(!promise(6_000, 4_000).can_act(&viewer));
    }

    #[test]
    fn due_dates_render_the_js_epoch_millis() {
        assert_eq!(epoch_millis("1970-01-01"), 0);
        assert_eq!(epoch_millis("1970-01-02"), 86_400_000);
        assert_eq!(epoch_millis("2026-09-05"), 1_788_566_400_000);
        assert_eq!(epoch_millis("2026-09-06"), 1_788_652_800_000);
        assert_eq!(epoch_millis("2026-09-08"), 1_788_825_600_000);
        // Leap day follows the Gregorian calendar.
        assert_eq!(epoch_millis("2024-02-29"), 1_709_164_800_000);
    }

    #[test]
    fn purchase_overlays_match_the_retained_adapters() {
        let buyer = actor(&["commerce.read", "commerce.purchase", "commerce.approve"]);
        let draining = ProcurementPurchasingAccess {
            new_work: false,
            settle_existing: true,
            history: true,
        };
        // RFQ drains on new_work; history gates both sources.
        let review = rfq("review");
        assert!(review.can_act(&buyer));
        assert!(!review.purchase_can_act(&buyer, Some(&draining)));
        assert_eq!(review.purchase_queue(&buyer, Some(&draining)), "waiting");
        assert!(review.purchase_can_act(&buyer, None));
        assert_eq!(review.purchase_queue(&buyer, None), "todo");
        // The overlay never rewrites actionKind/relationships: they
        // keep their base (actionable) values.
        assert_eq!(review.action_kind(&buyer), "approval");
        assert_eq!(review.relationship(&buyer), "assigned");

        // Promise drains on settle_existing, not new_work.
        let open = promise(6_000, 0);
        assert!(open.purchase_can_act(&buyer, Some(&draining)));
        assert_eq!(open.purchase_queue(&buyer, Some(&draining)), "todo");
        let settling_gone = ProcurementPurchasingAccess {
            settle_existing: false,
            ..draining
        };
        assert!(!open.purchase_can_act(&buyer, Some(&settling_gone)));
        assert_eq!(open.purchase_queue(&buyer, Some(&settling_gone)), "waiting");
        assert!(open.purchase_can_act(&buyer, None));

        assert!(purchase_visible(None));
        assert!(purchase_visible(Some(&draining)));
        assert!(!purchase_visible(Some(&ProcurementPurchasingAccess {
            history: false,
            ..draining
        })));
    }

    #[test]
    fn consolidated_rfq_items_apply_history_and_drain_without_rewriting_kind() {
        let buyer = actor(&["commerce.read", "commerce.purchase", "commerce.approve"]);
        let rows = vec![rfq("collecting"), rfq("review")];

        let base = rfq_work_items(&rows, &buyer, None);
        assert_eq!(base.len(), 2);
        assert_eq!(base[0].item_type, "procurement_rfq");
        assert_eq!(base[0].title, "Supplier quotations · Steel brackets");
        assert_eq!(base[1].action_kind, "approval");
        assert!(base[1].can_act);

        // Retained drain quirk: canAct/queue rewrite only. A drained
        // actionable review keeps actionKind "approval" and the base
        // "assigned" relationship while waiting.
        let draining = ProcurementPurchasingAccess {
            new_work: false,
            settle_existing: true,
            history: true,
        };
        let drained = rfq_work_items(&rows, &buyer, Some(&draining));
        assert!(
            drained
                .iter()
                .all(|item| !item.can_act && item.queue == "waiting")
        );
        assert_eq!(drained[1].action_kind, "approval");
        assert_eq!(drained[1].relationship, "assigned");
        assert_eq!(drained[0].action_kind, "work");

        // History gate: no items at all without history.
        let historyless = ProcurementPurchasingAccess {
            history: false,
            ..draining
        };
        assert!(rfq_work_items(&rows, &buyer, Some(&historyless)).is_empty());
    }

    #[test]
    fn consolidated_promise_items_apply_history_and_settle_drain() {
        let buyer = actor(&["commerce.read", "commerce.purchase"]);
        let rows = vec![promise(6_000, 4_000), promise(6_000, 6_000)];

        let base = supplier_promise_work_items(&rows, &buyer, None);
        assert_eq!(base.len(), 2);
        assert_eq!(base[0].id, "order-1");
        assert_eq!(base[0].item_type, "supplier_promise");
        assert_eq!(base[0].status, "awaiting_supplier_confirmation");
        assert!(base[0].can_act);
        assert_eq!(base[0].queue, "todo");
        assert_eq!(base[0].relationship, "assigned");
        assert_eq!(base[1].status, "awaiting_receipt");

        // Retained drain: settle_existing=false rewrites canAct/queue
        // only — the base relationship ("assigned") survives, and
        // new_work=false alone (settle kept) changes nothing.
        let settling_gone = ProcurementPurchasingAccess {
            new_work: true,
            settle_existing: false,
            history: true,
        };
        let drained = supplier_promise_work_items(&rows, &buyer, Some(&settling_gone));
        assert!(
            drained
                .iter()
                .all(|item| !item.can_act && item.queue == "waiting")
        );
        assert!(drained.iter().all(|item| item.relationship == "assigned"));
        let no_new = ProcurementPurchasingAccess {
            new_work: false,
            settle_existing: true,
            history: true,
        };
        assert!(
            supplier_promise_work_items(&rows, &buyer, Some(&no_new))
                .iter()
                .all(|item| item.can_act)
        );

        // History gate: no items at all without history.
        let historyless = ProcurementPurchasingAccess {
            history: false,
            ..settling_gone
        };
        assert!(supplier_promise_work_items(&rows, &buyer, Some(&historyless)).is_empty());
    }

    #[test]
    fn source_validation_rejects_terminal_or_malformed_rows() {
        assert!(rfq("collecting").validate_source().is_ok());
        assert!(rfq("review").validate_source().is_ok());
        assert!(promise(0, 0).validate_source().is_ok());
        for bad in [
            rfq("ordered"),
            rfq("cancelled"),
            RfqWorkRow {
                needed_date: "2026-02-30".into(),
                ..rfq("review")
            },
            RfqWorkRow {
                eligible_count: -1,
                ..rfq("review")
            },
            RfqWorkRow {
                id: String::new(),
                ..rfq("review")
            },
            RfqWorkRow {
                title: " padded ".into(),
                ..rfq("review")
            },
        ] {
            assert_eq!(bad.validate_source(), Err(source_invalid()), "{bad:?}");
        }
        for bad in [
            SupplierPromiseWorkRow {
                outstanding_milli: -1,
                ..promise(1, 0)
            },
            SupplierPromiseWorkRow {
                followup_date: "not-a-date".into(),
                ..promise(1, 0)
            },
            SupplierPromiseWorkRow {
                updated_at: MAX_SAFE + 1,
                ..promise(1, 0)
            },
        ] {
            assert_eq!(bad.validate_source(), Err(source_invalid()), "{bad:?}");
        }
    }

    #[test]
    fn actor_gate_requires_read_module_and_freshness() {
        assert!(actor(&["commerce.read"]).require_read(NOW).is_ok());
        let denied = actor(&["commerce.purchase"]).require_read(NOW).unwrap_err();
        assert_eq!(denied.kind, FailureKind::Forbidden);
        assert_eq!(denied.code, "PERMISSION_REQUIRED");

        let mut foreign = actor(&["commerce.read"]);
        foreign.modules = vec!["finance".into()];
        let denied = foreign.require_read(NOW).unwrap_err();
        assert_eq!(denied.code, "MODULE_FORBIDDEN");

        let mut stale = actor(&["commerce.read"]);
        stale.expires_at = NOW.get();
        let denied = stale.require_read(NOW).unwrap_err();
        assert_eq!(denied.kind, FailureKind::Conflict);
        assert_eq!(denied.code, "WORK_CONTEXT_CHANGED");

        // samePerson: null never matches, own id and merged ids do.
        let mut same = actor(&["commerce.read"]);
        assert!(!same.same_person(None));
        assert!(same.same_person(Some("manager")));
        assert!(!same.same_person(Some("owner")));
        same.same_person_ids = vec!["owner".into()];
        assert!(same.same_person(Some("owner")));
    }
}
