//! Native R3 domain contract and scan for the routing-attention route
//! (`GET /api/v1/holdings/{holdingSlug}/routing-attention`).
//!
//! Exact port of the retained TS stack behind that handler:
//! `domain/routing-attention.ts` (`routingQuerySchema`), the scan in
//! `application/routing-attention.ts` (`routingAttention` +
//! `requireRoutingManager`), and the row/flow projections the scan reads.
//! Owner rows, Company authority, flow access and flow resolution stay
//! behind [`RoutingPorts`]; the adapters file executes the owner-page SQL
//! and composition binds the authority/access/resolution ports. This file
//! owns no SQL, session or pool state.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, future::Future, pin::Pin};

pub type RoutingFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The retained `flowKinds` set, in retained order.
pub const FLOW_KINDS: [&str; 11] = [
    "expense",
    "leave",
    "staff_task",
    "request",
    "stock_count",
    "transfer",
    "order",
    "invoice",
    "journal",
    "payroll",
    "record",
];

/// One retained flow kind. Only these values pass the query schema.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FlowKind {
    Expense,
    Leave,
    StaffTask,
    Request,
    StockCount,
    Transfer,
    Order,
    Invoice,
    Journal,
    Payroll,
    Record,
}

impl FlowKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Expense => "expense",
            Self::Leave => "leave",
            Self::StaffTask => "staff_task",
            Self::Request => "request",
            Self::StockCount => "stock_count",
            Self::Transfer => "transfer",
            Self::Order => "order",
            Self::Invoice => "invoice",
            Self::Journal => "journal",
            Self::Payroll => "payroll",
            Self::Record => "record",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        FLOW_KINDS
            .iter()
            .position(|kind| *kind == value)
            .map(|index| {
                [
                    Self::Expense,
                    Self::Leave,
                    Self::StaffTask,
                    Self::Request,
                    Self::StockCount,
                    Self::Transfer,
                    Self::Order,
                    Self::Invoice,
                    Self::Journal,
                    Self::Payroll,
                    Self::Record,
                ][index]
            })
    }
}

pub const MAX_AFTER: usize = 180;
pub const DEFAULT_LIMIT: i64 = 25;
pub const MIN_LIMIT: i64 = 1;
pub const MAX_LIMIT: i64 = 50;

/// The owner page size; a short page ends the scan.
pub const PAGE_SIZE: usize = 100;

/// The validated `routingQuerySchema` output.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoutingQuery {
    pub kind: FlowKind,
    pub after: String,
    pub limit: i64,
}

fn query_invalid() -> BusinessError {
    BusinessError::invalid(
        "ROUTING_QUERY_INVALID",
        "Check the routing scan query and try again.",
    )
}

/// Coerce one JSON value exactly like `z.coerce.number()` (`Number(value)`).
fn coerce_number(value: &serde_json::Value) -> Option<f64> {
    match value {
        serde_json::Value::Number(number) => number.as_f64(),
        serde_json::Value::String(text) => parse_js_number(text),
        serde_json::Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        serde_json::Value::Null => Some(0.0),
        _ => None,
    }
}

/// JavaScript `Number(string)` for the query-string shapes that reach here.
fn parse_js_number(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Some(0.0);
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0b", 2),
        ("0B", 2),
        ("0o", 8),
        ("0O", 8),
    ] {
        if let Some(digits) = trimmed.strip_prefix(prefix) {
            return i64::from_str_radix(digits, radix)
                .ok()
                .map(|value| value as f64);
        }
    }
    let (sign, digits) = match trimmed.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    if matches!(digits, "Infinity" | "infinity") {
        return Some(sign * f64::INFINITY);
    }
    if matches!(digits, "NaN") {
        return Some(f64::NAN);
    }
    trimmed.parse::<f64>().ok()
}

/// Count UTF-16 code units like JavaScript string length (`z.string().max`).
fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

impl RoutingQuery {
    /// Parse the retained schema: missing fields take the defaults, explicit
    /// `null` is invalid (Zod defaults apply to `undefined`, not `null`),
    /// and unknown fields are stripped like the non-strict object schema.
    pub fn parse(input: &serde_json::Value) -> Result<Self, BusinessError> {
        let object = input.as_object().ok_or_else(query_invalid)?;
        let kind = match object.get("kind") {
            None => FlowKind::Expense,
            Some(serde_json::Value::String(value)) => {
                FlowKind::parse(value).ok_or_else(query_invalid)?
            }
            Some(_) => return Err(query_invalid()),
        };
        let after = match object.get("after") {
            None => String::new(),
            Some(serde_json::Value::String(value)) => {
                if utf16_len(value) > MAX_AFTER {
                    return Err(query_invalid());
                }
                value.clone()
            }
            Some(_) => return Err(query_invalid()),
        };
        let limit = match object.get("limit") {
            None => DEFAULT_LIMIT,
            Some(value) => {
                let number = coerce_number(value).ok_or_else(query_invalid)?;
                if !number.is_finite() || number.fract() != 0.0 {
                    return Err(query_invalid());
                }
                let limit = number as i64;
                if !(MIN_LIMIT..=MAX_LIMIT).contains(&limit) {
                    return Err(query_invalid());
                }
                limit
            }
        };
        Ok(Self { kind, after, limit })
    }
}

/// One owner page row, projected to the fields the scan reads.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingRow {
    pub id: String,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub source_type: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub number: Option<String>,
    #[serde(default)]
    pub invoice_number: Option<String>,
    #[serde(default)]
    pub journal_number: Option<String>,
    #[serde(default)]
    pub merchant: Option<String>,
    #[serde(default)]
    pub pay_date: Option<String>,
}

impl RoutingRow {
    /// Retained `row.title || row.number || ... || row.id` fallback.
    pub fn display_title(&self) -> String {
        [
            &self.title,
            &self.number,
            &self.invoice_number,
            &self.journal_number,
            &self.merchant,
            &self.pay_date,
        ]
        .into_iter()
        .flatten()
        .find(|value| !value.is_empty())
        .cloned()
        .unwrap_or_else(|| self.id.clone())
    }
}

/// The subset of a resolved flow view the scan consumes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoutingFlow {
    pub state: String,
    pub blocker: String,
    pub can_manage: bool,
    pub action: Option<String>,
    pub team: Option<String>,
    pub record_version: i64,
    pub route_version: i64,
}

/// One returned attention item.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingItem {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub state: String,
    pub blocker: String,
    pub action: Option<String>,
    pub team: Option<String>,
    pub record_version: i64,
    pub route_version: i64,
}

/// The retained route payload (`coverage: 'named_flow'`).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingPage {
    pub kind: String,
    pub items: Vec<RoutingItem>,
    pub next_after: Option<String>,
    pub checked_at: i64,
    pub coverage: String,
}

/// The retained `WorkContext` projection the manager gate reads.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoutingActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl RoutingActor {
    pub fn new(
        user_id: impl Into<String>,
        company_id: impl Into<String>,
        branch_id: Option<String>,
        department_id: Option<String>,
    ) -> Self {
        Self {
            user_id: user_id.into(),
            company_id: company_id.into(),
            branch_id,
            department_id,
        }
    }
}

/// Owner ports for one scan. Composition binds `company_authority` to the
/// Company organization-management predicate, `flow_access` to the per-kind
/// owner detail readers, and `resolve_flow` to the workflow flow resolver;
/// `rows` runs the owner-page SQL (adapters file).
pub trait RoutingPorts: Send {
    fn rows<'a>(
        &'a mut self,
        company_id: &'a str,
        after: &'a str,
        query: &'a RoutingQuery,
    ) -> RoutingFuture<'a, Vec<RoutingRow>>;
    fn company_authority<'a>(&'a mut self, actor: &'a RoutingActor) -> RoutingFuture<'a, bool>;
    fn flow_access<'a>(
        &'a mut self,
        actor: &'a RoutingActor,
        kind: FlowKind,
        id: &'a str,
    ) -> RoutingFuture<'a, ()>;
    fn resolve_flow<'a>(
        &'a mut self,
        actor: &'a RoutingActor,
        kind: FlowKind,
        id: &'a str,
    ) -> RoutingFuture<'a, RoutingFlow>;
}

fn manager_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ROUTING_MANAGER_REQUIRED",
        "Use an active Company organization-management assignment to inspect routing.",
    )
}

/// Refuse a branch/department-scoped or non-Company actor.
pub async fn require_routing_manager(
    ports: &mut impl RoutingPorts,
    actor: &RoutingActor,
) -> Result<(), BusinessError> {
    if actor.branch_id.is_some()
        || actor.department_id.is_some()
        || !ports.company_authority(actor).await?
    {
        return Err(manager_required());
    }
    Ok(())
}

fn skipped(error: &BusinessError) -> bool {
    matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
}

/// Run one scan for the validated query: keep reading owner pages until a
/// short page or the limit overflow, so an old blocker is found after many
/// newer documents. Archived rows advance the cursor but never emit;
/// Forbidden/NotFound flow access skips the row; any other access or
/// resolution error aborts the scan.
pub async fn routing_attention(
    ports: &mut impl RoutingPorts,
    actor: &RoutingActor,
    input: &serde_json::Value,
    checked_at: i64,
) -> Result<RoutingPage, BusinessError> {
    let query = RoutingQuery::parse(input)?;
    require_routing_manager(ports, actor).await?;
    let limit = usize::try_from(query.limit).unwrap_or(usize::MAX);
    let mut items = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut after = query.after.clone();
    let mut exhausted = false;
    while !exhausted && items.len() <= limit {
        let rows = ports.rows(&actor.company_id, &after, &query).await?;
        if rows.is_empty() {
            break;
        }
        let page_len = rows.len();
        let cursor_before = after.clone();
        let mut last_id: Option<String> = None;
        for row in rows {
            let id = row.id.clone();
            after.clone_from(&id);
            last_id = Some(id.clone());
            if !seen.insert(id.clone()) {
                continue;
            }
            if row.archived {
                continue;
            }
            match ports.flow_access(actor, query.kind, &id).await {
                Ok(()) => {}
                Err(error) if skipped(&error) => continue,
                Err(error) => return Err(error),
            }
            // Expense payables are routed by the expense owner, not the
            // generic invoice workflow (checked after flow access, as TS).
            if query.kind == FlowKind::Invoice
                && row.source_type.as_deref() == Some("expense_claim")
            {
                continue;
            }
            let flow = ports.resolve_flow(actor, query.kind, &id).await?;
            if !flow.can_manage || flow.blocker.is_empty() {
                continue;
            }
            items.push(RoutingItem {
                id: id.clone(),
                kind: query.kind.as_str().to_owned(),
                title: row.display_title(),
                state: flow.state,
                blocker: flow.blocker,
                action: flow.action,
                team: flow.team,
                record_version: flow.record_version,
                route_version: flow.route_version,
            });
            if items.len() > limit {
                break;
            }
        }
        exhausted = page_len < PAGE_SIZE || last_id.as_deref() == Some(cursor_before.as_str());
    }
    let more = items.len() > limit;
    let visible: Vec<RoutingItem> = items.into_iter().take(limit).collect();
    let next_after = if more {
        visible.last().map(|item| item.id.clone())
    } else {
        None
    };
    Ok(RoutingPage {
        kind: query.kind.as_str().to_owned(),
        items: visible,
        next_after,
        checked_at,
        coverage: "named_flow".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::{HashMap, VecDeque};

    #[test]
    fn query_defaults_and_coercion_match_the_schema() {
        assert_eq!(
            RoutingQuery::parse(&json!({})).unwrap(),
            RoutingQuery {
                kind: FlowKind::Expense,
                after: String::new(),
                limit: 25
            }
        );
        assert_eq!(
            RoutingQuery::parse(&json!({"kind": "invoice", "after": "abc", "limit": "10"}))
                .unwrap()
                .limit,
            10
        );
        assert_eq!(
            RoutingQuery::parse(&json!({"limit": "0x10"}))
                .unwrap()
                .limit,
            16
        );
        for limit in [
            json!(0),
            json!(51),
            json!(1.5),
            json!("many"),
            json!(null),
            json!(""),
        ] {
            assert_eq!(
                RoutingQuery::parse(&json!({ "limit": limit }))
                    .unwrap_err()
                    .code,
                "ROUTING_QUERY_INVALID"
            );
        }
        for input in [
            json!({"kind": "bogus"}),
            json!({"after": 7}),
            json!({"after": "x".repeat(181)}),
            json!("expense"),
        ] {
            assert_eq!(
                RoutingQuery::parse(&input).unwrap_err().code,
                "ROUTING_QUERY_INVALID"
            );
        }
        // Unknown fields are stripped like the retained non-strict object.
        assert_eq!(
            RoutingQuery::parse(&json!({"kind": "leave", "extra": true}))
                .unwrap()
                .kind,
            FlowKind::Leave
        );
    }

    #[test]
    fn display_title_uses_the_truthy_fallback_order() {
        let mut row = RoutingRow {
            id: "id".into(),
            title: Some(String::new()),
            number: Some("EXP-1".into()),
            invoice_number: Some("INV-1".into()),
            ..Default::default()
        };
        assert_eq!(row.display_title(), "EXP-1");
        row.number = None;
        assert_eq!(row.display_title(), "INV-1");
        row.invoice_number = None;
        assert_eq!(row.display_title(), "id");
    }

    #[derive(Default)]
    struct Scripted {
        pages: VecDeque<Vec<RoutingRow>>,
        authority: bool,
        access: HashMap<String, FailureKind>,
        flows: HashMap<String, RoutingFlow>,
        authority_calls: usize,
        access_calls: HashMap<String, usize>,
        resolve_calls: HashMap<String, usize>,
        seen_after: Vec<String>,
    }

    impl Scripted {
        fn flow(can_manage: bool, blocker: &str) -> RoutingFlow {
            RoutingFlow {
                state: "draft".into(),
                blocker: blocker.into(),
                can_manage,
                action: Some("Approve".into()),
                team: Some("Company".into()),
                record_version: 3,
                route_version: 1,
            }
        }
    }

    impl RoutingPorts for Scripted {
        fn rows<'a>(
            &'a mut self,
            _company_id: &'a str,
            after: &'a str,
            _query: &'a RoutingQuery,
        ) -> RoutingFuture<'a, Vec<RoutingRow>> {
            self.seen_after.push(after.to_owned());
            Box::pin(async move { Ok(self.pages.pop_front().unwrap_or_default()) })
        }
        fn company_authority<'a>(
            &'a mut self,
            _actor: &'a RoutingActor,
        ) -> RoutingFuture<'a, bool> {
            self.authority_calls += 1;
            Box::pin(async move { Ok(self.authority) })
        }
        fn flow_access<'a>(
            &'a mut self,
            _actor: &'a RoutingActor,
            _kind: FlowKind,
            id: &'a str,
        ) -> RoutingFuture<'a, ()> {
            *self.access_calls.entry(id.to_owned()).or_default() += 1;
            let error = self
                .access
                .get(id)
                .map(|kind| BusinessError::new(*kind, "FLOW_ACCESS", "The flow read was refused."));
            Box::pin(async move { error.map_or(Ok(()), Err) })
        }
        fn resolve_flow<'a>(
            &'a mut self,
            _actor: &'a RoutingActor,
            _kind: FlowKind,
            id: &'a str,
        ) -> RoutingFuture<'a, RoutingFlow> {
            *self.resolve_calls.entry(id.to_owned()).or_default() += 1;
            let flow = self
                .flows
                .get(id)
                .cloned()
                .unwrap_or_else(|| Scripted::flow(true, "No eligible staff member."));
            Box::pin(async move { Ok(flow) })
        }
    }

    fn actor() -> RoutingActor {
        RoutingActor::new("owner", "company", None, None)
    }
    fn row(id: &str) -> RoutingRow {
        RoutingRow {
            id: id.into(),
            title: Some(format!("Document {id}")),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn manager_gate_and_query_order_match_ts() {
        let mut ports = Scripted {
            authority: true,
            ..Scripted::default()
        };
        let error = routing_attention(
            &mut ports,
            &RoutingActor::new("owner", "company", Some("branch".into()), None),
            &json!({}),
            1,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ROUTING_MANAGER_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);

        let mut ports = Scripted::default();
        let error = routing_attention(&mut ports, &actor(), &json!({}), 1)
            .await
            .unwrap_err();
        assert_eq!(error.code, "ROUTING_MANAGER_REQUIRED");

        // Invalid query fails before authority is read.
        let mut ports = Scripted {
            authority: true,
            ..Scripted::default()
        };
        let error = routing_attention(&mut ports, &actor(), &json!({"limit": 0}), 1)
            .await
            .unwrap_err();
        assert_eq!(error.code, "ROUTING_QUERY_INVALID");
        assert_eq!(ports.authority_calls, 0);
    }

    #[tokio::test]
    async fn scan_skips_archived_denied_expense_claim_and_unmanaged() {
        let mut ports = Scripted {
            authority: true,
            ..Scripted::default()
        };
        let mut archived = row("a-archived");
        archived.archived = true;
        let mut expense_claim = row("b-expense");
        expense_claim.source_type = Some("expense_claim".into());
        ports.pages.push_back(vec![
            archived,
            row("c-forbidden"),
            row("d-missing"),
            expense_claim,
            row("e-unmanaged"),
            row("f-clear"),
            row("g-blocked"),
        ]);
        ports
            .access
            .insert("c-forbidden".into(), FailureKind::Forbidden);
        ports
            .access
            .insert("d-missing".into(), FailureKind::NotFound);
        ports
            .flows
            .insert("e-unmanaged".into(), Scripted::flow(false, "Hidden."));
        ports
            .flows
            .insert("f-clear".into(), Scripted::flow(true, ""));

        let page = routing_attention(&mut ports, &actor(), &json!({"kind": "invoice"}), 7)
            .await
            .unwrap();
        assert_eq!(page.kind, "invoice");
        assert_eq!(page.coverage, "named_flow");
        assert_eq!(page.checked_at, 7);
        assert_eq!(
            page.items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            ["g-blocked"]
        );
        assert_eq!(page.items[0].title, "Document g-blocked");
        assert_eq!(page.items[0].action.as_deref(), Some("Approve"));
        assert_eq!(page.items[0].team.as_deref(), Some("Company"));
        assert_eq!(page.items[0].record_version, 3);
        assert_eq!(page.items[0].route_version, 1);
        assert_eq!(page.next_after, None);
    }

    #[tokio::test]
    async fn scan_propagates_non_skip_access_errors() {
        let mut ports = Scripted {
            authority: true,
            ..Scripted::default()
        };
        ports.pages.push_back(vec![row("a")]);
        ports.access.insert("a".into(), FailureKind::Unavailable);
        let error = routing_attention(&mut ports, &actor(), &json!({}), 1)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FLOW_ACCESS");
    }

    #[tokio::test]
    async fn overflow_cursor_and_long_scan_match_ts() {
        let mut ports = Scripted {
            authority: true,
            ..Scripted::default()
        };
        ports.pages.push_back(vec![row("a"), row("b"), row("c")]);
        let page = routing_attention(&mut ports, &actor(), &json!({"limit": 1}), 1)
            .await
            .unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "a");
        assert_eq!(page.next_after.as_deref(), Some("a"));

        // A full 100-row page of archived rows does not stop the scan.
        let mut ports = Scripted {
            authority: true,
            ..Scripted::default()
        };
        let mut first: Vec<RoutingRow> = (0..100)
            .map(|index| {
                let mut entry = row(&format!("{index:03}"));
                entry.archived = true;
                entry
            })
            .collect();
        first.push(row("old-blocker"));
        ports.pages.push_back(first);
        let page = routing_attention(&mut ports, &actor(), &json!({}), 1)
            .await
            .unwrap();
        assert_eq!(
            page.items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            ["old-blocker"]
        );
        assert_eq!(ports.seen_after, ["", "old-blocker"]);
    }

    #[tokio::test]
    async fn page_serializes_the_camel_case_wire_shape() {
        let mut ports = Scripted {
            authority: true,
            ..Scripted::default()
        };
        ports.pages.push_back(vec![row("a")]);
        let page = routing_attention(&mut ports, &actor(), &json!({"limit": 1}), 9)
            .await
            .unwrap();
        let value = serde_json::to_value(&page).unwrap();
        assert_eq!(value["kind"], "expense");
        assert_eq!(value["coverage"], "named_flow");
        assert_eq!(value["checkedAt"], 9);
        assert_eq!(value["nextAfter"], serde_json::Value::Null);
        assert_eq!(value["items"][0]["recordVersion"], 3);
        assert_eq!(value["items"][0]["routeVersion"], 1);
    }

    #[tokio::test]
    async fn replayed_rows_do_not_duplicate_visible_blockers() {
        let mut ports = Scripted {
            authority: true,
            ..Scripted::default()
        };
        let mut first: Vec<RoutingRow> = (0..99)
            .map(|index| {
                let mut entry = row(&format!("f{index:03}"));
                entry.archived = true;
                entry
            })
            .collect();
        first.push(row("m-blocker"));
        ports.pages.push_back(first);
        ports.pages.push_back(vec![row("m-blocker"), row("n-blocker"), row("n-blocker")]);
        let page = routing_attention(&mut ports, &actor(), &json!({}), 1)
            .await
            .unwrap();
        assert_eq!(
            page.items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            ["m-blocker", "n-blocker"]
        );
        assert_eq!(ports.access_calls.get("m-blocker"), Some(&1));
        assert_eq!(ports.resolve_calls.get("m-blocker"), Some(&1));
        assert_eq!(ports.resolve_calls.get("n-blocker"), Some(&1));
        assert_eq!(ports.seen_after, ["", "m-blocker"]);
    }

    #[tokio::test]
    async fn full_page_repeated_cursor_terminates_on_last_row_without_duplicates() {
        let mut ports = Scripted {
            authority: true,
            ..Scripted::default()
        };
        let mut first = vec![row("z-archived")];
        first[0].archived = true;
        for index in 1..99 {
            let mut entry = row(&format!("f{index:03}"));
            entry.archived = true;
            first.push(entry);
        }
        first.push(row("m-blocker"));
        ports.pages.push_back(first.clone());
        ports.pages.push_back(first);
        ports.pages.push_back(vec![row("zz-blocker")]);
        let page = routing_attention(&mut ports, &actor(), &json!({}), 1)
            .await
            .unwrap();
        assert_eq!(
            page.items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            ["m-blocker"]
        );
        assert_eq!(ports.access_calls.get("m-blocker"), Some(&1));
        assert_eq!(ports.resolve_calls.get("m-blocker"), Some(&1));
        assert_eq!(ports.seen_after, ["", "m-blocker"]);
    }
}
