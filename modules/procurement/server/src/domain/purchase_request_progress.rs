use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct ProgressActor {
    pub user_id: String,
    pub holding_slug: String,
    pub company_id: CompanyId,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub person_user_ids: Vec<String>,
    pub role: String,
    pub role_revision: i64,
    pub assignment_id: String,
    pub permissions: Vec<String>,
    pub expires_at: i64,
}

impl ProgressActor {
    fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    pub fn can_purchase(&self) -> bool {
        self.has("commerce.read")
    }

    pub fn can_finance(&self) -> bool {
        self.has("finance.read")
    }

    pub fn require_holding(&self, holding_slug: &str) -> Result<(), BusinessError> {
        if self.holding_slug != holding_slug {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PURCHASE_REQUEST_PROGRESS_FORBIDDEN",
                "Use the actor holding for purchase request progress.",
            ));
        }
        Ok(())
    }

    pub fn require_role_revision(&self, published: i64) -> Result<(), BusinessError> {
        if published != self.role_revision {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your selected work context changed. Review the current workspace and role.",
            ));
        }
        Ok(())
    }

    pub fn require_active(&self, now: TimestampMillis) -> Result<(), BusinessError> {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgressRequest {
    pub id: String,
    pub kind: String,
    pub state: String,
    pub blocked_reason: Option<String>,
    pub approval_json: String,
    pub items_json: String,
    pub purchase_order_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProgressRfq {
    pub id: String,
    pub status: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProgressOrder {
    pub id: String,
    pub number: String,
    pub state: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProgressQuantities {
    pub ordered_milli: i64,
    pub received_milli: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProgressBills {
    pub bill_count: i64,
    pub posted_count: i64,
    pub invoice_count: i64,
    pub paid_count: i64,
    pub matched_receipt_count: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProgressPayments {
    pub instruction_count: i64,
    pub confirmed_count: i64,
    pub batch_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProgressAllocation {
    pub ordinal: i64,
    pub allocated_milli: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProgressFacts {
    pub rfqs: Vec<ProgressRfq>,
    pub orders: Vec<ProgressOrder>,
    pub quantities: Option<ProgressQuantities>,
    pub receipt_count: i64,
    pub bills: Option<ProgressBills>,
    pub payments: Option<ProgressPayments>,
    pub allocations: Vec<ProgressAllocation>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProgressState {
    Complete,
    Current,
    Waiting,
    Blocked,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProgressStep {
    pub id: &'static str,
    pub label: &'static str,
    pub state: ProgressState,
    pub detail: String,
    pub href: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PurchaseRequestProgress {
    pub steps: Vec<ProgressStep>,
    pub completed: usize,
    pub total: usize,
}

fn invalid_source() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PURCHASE_REQUEST_PROGRESS_INVALID",
        "The purchase request progress source is invalid.",
    )
}

fn state_for_request(state: &str, approved: bool) -> ProgressState {
    if matches!(state, "rejected" | "cancelled") {
        ProgressState::Blocked
    } else if approved {
        ProgressState::Complete
    } else if matches!(state, "draft" | "returned") {
        ProgressState::Waiting
    } else {
        ProgressState::Current
    }
}

fn parse_quantity_milli(value: &str) -> Option<i64> {
    let (negative, digits) = match value.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, value.strip_prefix('+').unwrap_or(value)),
    };
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (digits, ""),
    };
    if whole.is_empty() && fraction.is_empty() {
        return None;
    }
    if !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let mut padded = fraction.to_owned();
    let mut round_up = false;
    if padded.len() > 3 {
        round_up = padded.as_bytes()[3] >= b'5';
        padded.truncate(3);
    }
    while padded.len() < 3 {
        padded.push('0');
    }
    let fraction_milli: i64 = padded.parse().ok()?;
    let whole_value = if whole.is_empty() {
        0i64
    } else {
        whole.parse::<i64>().ok()?
    };
    let exact = whole_value
        .checked_mul(1000)?
        .checked_add(fraction_milli)?
        .checked_add(i64::from(round_up))?;
    Some(if negative { -exact } else { exact })
}

fn quantity_milli(value: &str) -> i64 {
    parse_quantity_milli(value).unwrap_or(i64::MIN)
}

fn format_units(milli: i64) -> String {
    let sign = if milli < 0 { "-" } else { "" };
    let magnitude = milli.unsigned_abs();
    let whole = magnitude / 1000;
    let fraction = magnitude % 1000;
    if fraction == 0 {
        format!("{sign}{whole}")
    } else {
        let mut digits = format!("{fraction:03}");
        while digits.ends_with('0') {
            digits.pop();
        }
        format!("{sign}{whole}.{digits}")
    }
}

fn spaced(value: &str) -> String {
    value.replace('_', " ")
}

pub fn project_purchase_progress(
    request: &ProgressRequest,
    facts: &ProgressFacts,
    can_purchase: bool,
    can_finance: bool,
) -> Result<PurchaseRequestProgress, BusinessError> {
    let approval: serde_json::Value =
        serde_json::from_str(&request.approval_json).map_err(|_| invalid_source())?;
    let approved = approval.get("decision").and_then(|value| value.as_str()) == Some("approved");
    let items: Vec<serde_json::Value> =
        serde_json::from_str(&request.items_json).map_err(|_| invalid_source())?;
    let allocated: HashMap<i64, i64> = facts
        .allocations
        .iter()
        .map(|row| (row.ordinal, row.allocated_milli))
        .collect();
    let fully_allocated = !items.is_empty()
        && items.iter().enumerate().all(|(index, item)| {
            let quantity = item.get("quantity").and_then(|value| value.as_str()).unwrap_or("");
            quantity_milli(quantity) == *allocated.get(&(index as i64)).unwrap_or(&0)
        });
    let quantities = facts.quantities.clone().unwrap_or_default();
    let bills = facts.bills.clone().unwrap_or_default();
    let payments = facts.payments.clone().unwrap_or_default();
    let rfq = facts.rfqs.first();
    let order = facts.orders.first();
    let order_placed = !facts.orders.is_empty()
        && facts.orders.iter().all(|current| {
            matches!(
                current.state.as_str(),
                "confirmed" | "partially_fulfilled" | "fulfilled" | "invoiced"
            )
        });
    let receiving_complete = quantities.ordered_milli > 0
        && quantities.received_milli == quantities.ordered_milli;
    let invoice_complete = facts.receipt_count > 0
        && bills.matched_receipt_count == facts.receipt_count
        && bills.bill_count > 0
        && bills.posted_count == bills.bill_count;
    let payment_complete = bills.invoice_count > 0 && bills.paid_count == bills.invoice_count;

    let approval_detail = if approved {
        "Company spending approval is complete.".to_owned()
    } else if let Some(reason) = request.blocked_reason.as_deref().filter(|value| !value.is_empty()) {
        reason.to_owned()
    } else {
        "Waiting for the current approval step.".to_owned()
    };
    let sourcing_detail = match rfq {
        Some(current) => format!(
            "{} quotation request{}; approved demand is {}allocated. Latest is {}.",
            facts.rfqs.len(),
            if facts.rfqs.len() == 1 { "" } else { "s" },
            if fully_allocated { "fully " } else { "partially " },
            spaced(&current.status)
        ),
        None if approved => {
            "Purchasing can map the approved items and collect supplier offers.".to_owned()
        }
        None => "Starts after spending approval.".to_owned(),
    };
    let order_detail = match order {
        Some(current) => format!(
            "{} linked purchase order{}; latest {} is {}.",
            facts.orders.len(),
            if facts.orders.len() == 1 { "" } else { "s" },
            current.number,
            spaced(&current.state)
        ),
        None => "No purchase order has been linked yet.".to_owned(),
    };
    let receiving_detail = match order {
        Some(_) => format!(
            "{} of {} units received across {} receipt{}.",
            format_units(quantities.received_milli),
            format_units(quantities.ordered_milli),
            facts.receipt_count,
            if facts.receipt_count == 1 { "" } else { "s" }
        ),
        None => "Starts after the purchase order is approved.".to_owned(),
    };
    let invoice_detail = if bills.bill_count > 0 {
        format!(
            "{} of {} receipts covered by {} of {} posted supplier invoice{}.",
            bills.matched_receipt_count,
            facts.receipt_count,
            bills.posted_count,
            bills.bill_count,
            if bills.bill_count == 1 { "" } else { "s" }
        )
    } else if facts.receipt_count > 0 {
        "Finance can match the supplier invoice to the receipt.".to_owned()
    } else {
        "Starts after goods are received.".to_owned()
    };
    let payment_detail = if payment_complete {
        "All linked payable invoices are settled.".to_owned()
    } else if payments.instruction_count > 0 {
        format!(
            "{} of {} payment instruction{} confirmed against bank evidence.",
            payments.confirmed_count,
            payments.instruction_count,
            if payments.instruction_count == 1 { "" } else { "s" }
        )
    } else if invoice_complete {
        "Finance can prepare an independently approved payment batch.".to_owned()
    } else {
        "Starts after the supplier invoice is posted.".to_owned()
    };

    let steps = vec![
        ProgressStep {
            id: "approval",
            label: "Request approval",
            state: state_for_request(&request.state, approved),
            detail: approval_detail,
            href: None,
        },
        ProgressStep {
            id: "sourcing",
            label: "Supplier quotations",
            state: if fully_allocated
                && !facts.rfqs.is_empty()
                && facts.rfqs.iter().all(|current| current.status == "ordered")
            {
                ProgressState::Complete
            } else if rfq.is_some() || approved {
                ProgressState::Current
            } else {
                ProgressState::Waiting
            },
            detail: sourcing_detail,
            href: match (rfq, can_purchase) {
                (Some(current), true) => Some(format!("/procurement-rfqs/{}", current.id)),
                _ => None,
            },
        },
        ProgressStep {
            id: "order",
            label: "Purchase order",
            state: if order_placed {
                ProgressState::Complete
            } else if order.is_some() {
                ProgressState::Current
            } else {
                ProgressState::Waiting
            },
            detail: order_detail,
            href: match (order, can_purchase) {
                (Some(current), true) => Some(format!("/commerce/orders/{}", current.id)),
                _ => None,
            },
        },
        ProgressStep {
            id: "receiving",
            label: "Goods receipt",
            state: if receiving_complete {
                ProgressState::Complete
            } else if order_placed || quantities.received_milli > 0 {
                ProgressState::Current
            } else {
                ProgressState::Waiting
            },
            detail: receiving_detail,
            href: match (order, can_purchase) {
                (Some(current), true) => Some(format!("/commerce/orders/{}", current.id)),
                _ => None,
            },
        },
        ProgressStep {
            id: "invoice",
            label: "Supplier invoice and posting",
            state: if invoice_complete {
                ProgressState::Complete
            } else if bills.bill_count > 0 || facts.receipt_count > 0 {
                ProgressState::Current
            } else {
                ProgressState::Waiting
            },
            detail: invoice_detail,
            href: if can_finance {
                Some("/supplier-bills".to_owned())
            } else {
                None
            },
        },
        ProgressStep {
            id: "payment",
            label: "Supplier payment",
            state: if payment_complete {
                ProgressState::Complete
            } else if payments.instruction_count > 0 || invoice_complete {
                ProgressState::Current
            } else {
                ProgressState::Waiting
            },
            detail: payment_detail,
            href: if can_finance {
                Some(match &payments.batch_id {
                    Some(batch_id) => format!("/finance/supplier-batches/{batch_id}"),
                    None => "/finance/supplier-batches".to_owned(),
                })
            } else {
                None
            },
        },
    ];
    let completed = steps
        .iter()
        .filter(|step| step.state == ProgressState::Complete)
        .count();
    Ok(PurchaseRequestProgress {
        total: steps.len(),
        completed,
        steps,
    })
}
