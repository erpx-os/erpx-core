//! Native executive reads: the Ezze demo aggregates/documents/narrative port
//! and the retained metric-source drilldown (`metricSourceQuery`,
//! `metricSourceSelection`, `readMetricSources`).
//!
//! SQL fragments for metric sources are byte-faithful to the retired
//! TypeScript builders in `adapters/executive/metric-sources.ts`. The Ezze
//! narrative HTTP call stays behind an injected [`EzzeNarrativeTransport`]
//! port; composition owns the HTTP client, credential session and endpoint.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgPool, Row};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

/// Error surface for these reads; HTTP status selection belongs to the caller.
pub type Error = BusinessError;

fn unavailable(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

/// Minimal work-context view consumed by the Ezze gate. Composition builds it
/// from the verified session/selection; this crate owns no IAM authority.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct WorkContext {
    #[serde(rename = "holdingId", default)]
    pub holding_id: String,
    #[serde(rename = "companyId", default)]
    pub company_id: String,
    #[serde(rename = "branchId", default)]
    pub branch_id: Option<String>,
    #[serde(rename = "departmentId", default)]
    pub department_id: Option<String>,
    #[serde(rename = "userId", default)]
    pub user_id: String,
    #[serde(rename = "role", default)]
    pub role: String,
    #[serde(rename = "assignmentScope", default)]
    pub assignment_scope: Option<String>,
    /// Explicit effective permissions when present; `None` falls back to the
    /// role grant, mirroring the TypeScript `hasPermission` projection.
    #[serde(rename = "permissions", default)]
    pub permissions: Option<Vec<String>>,
}

/// Catalog rows for the three Ezze permissions (availability, permitted
/// scopes, granting roles), mirroring `hasPermission` in identity-access-ui.
fn permission_granted(actor: &WorkContext, permission: &str) -> bool {
    let (scopes, roles): (&[&str], &[&str]) = match permission {
        "pos.read" => (
            &["holding", "branch"],
            &[
                "holding_owner",
                "pos_cashier",
                "pos_server",
                "pos_kitchen",
                "pos_manager",
            ],
        ),
        "finance.read" => (
            &[],
            &[
                "holding_owner",
                "finance_preparer",
                "finance_approver",
                "treasury",
                "auditor",
            ],
        ),
        "people.read" => (&[], &["holding_owner", "hr_admin", "people_manager"]),
        _ => return false,
    };
    if !scopes.is_empty() {
        if let Some(scope) = actor.assignment_scope.as_deref() {
            if !scope.is_empty() && !scopes.contains(&scope) {
                return false;
            }
        }
    }
    match &actor.permissions {
        Some(granted) => granted.iter().any(|p| p == permission),
        None => roles.contains(&actor.role.as_str()),
    }
}

fn absent(value: &Option<String>) -> bool {
    value.as_deref().is_none_or(|v| v.is_empty())
}

/// Ezze demo gate: development only, exact host, holding/company/branch
/// selection, the demo owner identity, holding-owner role and all three
/// read permissions.
pub fn can_view_ezze_demo(actor: &WorkContext, host: Option<&str>, dev: bool) -> bool {
    dev && host == Some("ezze-dev.jesadakorn.com")
        && actor.holding_id == "h004"
        && actor.company_id == "ezze-co"
        && (absent(&actor.branch_id) || actor.branch_id.as_deref() == Some("ezze-main"))
        && absent(&actor.department_id)
        && actor.user_id == "usr_ezze_owner"
        && actor.role == "holding_owner"
        && ["pos.read", "finance.read", "people.read"]
            .iter()
            .all(|p| permission_granted(actor, p))
}

fn dev_mode() -> bool {
    std::env::var("NODE_ENV").as_deref() == Ok("development")
}

fn access_required() -> Error {
    forbidden("EZZE_DEMO_ACCESS_REQUIRED", "Ezze demo access is required.")
}

/// Synthetic Ezze demo aggregates; amounts are USD minor units.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EzzeMetrics {
    pub sales_count: i64,
    pub sales_minor: i64,
    pub staff_count: i64,
    pub receivable_count: i64,
    pub receivable_minor: i64,
    pub payable_count: i64,
    pub payable_minor: i64,
    pub updated_at: i64,
}

/// Read the Ezze demo aggregates from the holding pool. `SUM` casts keep the
/// `bigint` minor columns decodable as `i64` (PostgreSQL `SUM(bigint)` is
/// numeric); binds are `$1` company and `$2` branch, reused per subquery.
pub async fn read_ezze_metrics(
    pool: &PgPool,
    actor: &WorkContext,
    host: Option<&str>,
) -> Result<EzzeMetrics, Error> {
    if !can_view_ezze_demo(actor, host, dev_mode()) {
        return Err(access_required());
    }
    let row = sqlx::query(
        "SELECT \
         (SELECT COUNT(*) FROM pos_sales WHERE company_id=$1 AND branch_id=$2 AND state='completed' AND currency='USD') AS sales_count, \
         (SELECT COALESCE(SUM(total_minor),0)::bigint FROM pos_sales WHERE company_id=$1 AND branch_id=$2 AND state='completed' AND currency='USD') AS sales_minor, \
         (SELECT COUNT(DISTINCT person_id) FROM hr_engagements WHERE company_id=$1 AND branch_id=$2 AND status='active') AS staff_count, \
         COUNT(*) FILTER(WHERE kind='receivable') AS receivable_count, \
         COALESCE(SUM(total_minor) FILTER(WHERE kind='receivable'),0)::bigint AS receivable_minor, \
         COUNT(*) FILTER(WHERE kind='payable') AS payable_count, \
         COALESCE(SUM(total_minor) FILTER(WHERE kind='payable'),0)::bigint AS payable_minor \
         FROM finance_invoices WHERE company_id=$1 AND status='draft' AND currency='USD'",
    )
    .bind("ezze-co")
    .bind("ezze-main")
    .fetch_one(pool)
    .await
    .map_err(|_| unavailable("EZZE_METRICS_UNAVAILABLE", "Ezze metrics are unavailable."))?;
    let get = |name: &str| row.try_get::<i64, _>(name);
    let updated_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    Ok(EzzeMetrics {
        sales_count: get("sales_count").map_err(|_| {
            unavailable("EZZE_METRICS_UNAVAILABLE", "Ezze metrics are unavailable.")
        })?,
        sales_minor: get("sales_minor").map_err(|_| {
            unavailable("EZZE_METRICS_UNAVAILABLE", "Ezze metrics are unavailable.")
        })?,
        staff_count: get("staff_count").map_err(|_| {
            unavailable("EZZE_METRICS_UNAVAILABLE", "Ezze metrics are unavailable.")
        })?,
        receivable_count: get("receivable_count").map_err(|_| {
            unavailable("EZZE_METRICS_UNAVAILABLE", "Ezze metrics are unavailable.")
        })?,
        receivable_minor: get("receivable_minor").map_err(|_| {
            unavailable("EZZE_METRICS_UNAVAILABLE", "Ezze metrics are unavailable.")
        })?,
        payable_count: get("payable_count").map_err(|_| {
            unavailable("EZZE_METRICS_UNAVAILABLE", "Ezze metrics are unavailable.")
        })?,
        payable_minor: get("payable_minor").map_err(|_| {
            unavailable("EZZE_METRICS_UNAVAILABLE", "Ezze metrics are unavailable.")
        })?,
        updated_at,
    })
}

/// One Ezze example invoice line as stored for the demo documents.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EzzeDocumentLine {
    pub id: String,
    pub number: String,
    pub party: String,
    pub date: String,
    pub kind: String,
    pub status: String,
    pub total_minor: i64,
    pub description: String,
    pub quantity_millis: i64,
    pub unit_price_minor: i64,
    pub line_total_minor: i64,
}

impl Serialize for EzzeDocumentLine {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut m = s.serialize_map(Some(11))?;
        m.serialize_entry("id", &self.id)?;
        m.serialize_entry("number", &self.number)?;
        m.serialize_entry("party", &self.party)?;
        m.serialize_entry("date", &self.date)?;
        m.serialize_entry("kind", &self.kind)?;
        m.serialize_entry("status", &self.status)?;
        m.serialize_entry("totalMinor", &self.total_minor)?;
        m.serialize_entry("description", &self.description)?;
        m.serialize_entry("quantityMillis", &self.quantity_millis)?;
        m.serialize_entry("unitPriceMinor", &self.unit_price_minor)?;
        m.serialize_entry("lineTotalMinor", &self.line_total_minor)?;
        m.end()
    }
}

/// A grouped Ezze example document: first line as header plus all lines.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct EzzeDocument {
    pub header: EzzeDocumentLine,
    pub lines: Vec<EzzeDocumentLine>,
}

/// Read the three seeded Ezze example invoices, grouped by invoice in
/// first-seen (kind, number, ordinal) order.
pub async fn read_ezze_example_documents(
    pool: &PgPool,
    actor: &WorkContext,
    host: Option<&str>,
) -> Result<Vec<EzzeDocument>, Error> {
    if !can_view_ezze_demo(actor, host, dev_mode()) {
        return Err(access_required());
    }
    let rows = sqlx::query(
        "SELECT i.id, i.invoice_number AS number, p.name AS party, \
         i.invoice_date::text AS date, i.kind, i.status, \
         i.total_minor AS total_minor, l.description, \
         l.quantity_millis, l.unit_price_minor, l.total_minor AS line_total_minor \
         FROM finance_invoices i \
         JOIN finance_parties p ON p.id=i.party_id AND p.company_id=i.company_id \
         JOIN finance_invoice_line_versions l ON l.invoice_id=i.id AND l.company_id=i.company_id AND l.source_version=i.line_revision \
         WHERE i.company_id=$1 AND i.currency='USD' AND i.created_by=$2 AND i.id IN ($3,$4,$5) \
         ORDER BY i.kind DESC, i.invoice_number, l.ordinal",
    )
    .bind("ezze-co")
    .bind(&actor.user_id)
    .bind("ezze-demo-invoice-catering")
    .bind("ezze-demo-invoice-delivery")
    .bind("ezze-demo-invoice-seafood")
    .fetch_all(pool)
    .await
    .map_err(|_| unavailable("EZZE_DOCUMENTS_UNAVAILABLE", "Ezze documents are unavailable."))?;
    let mut documents: Vec<EzzeDocument> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for row in &rows {
        let get = |name: &str| row.try_get::<String, _>(name);
        let get_i = |name: &str| row.try_get::<i64, _>(name);
        let line = EzzeDocumentLine {
            id: get("id").map_err(|_| {
                unavailable(
                    "EZZE_DOCUMENTS_UNAVAILABLE",
                    "Ezze documents are unavailable.",
                )
            })?,
            number: get("number").map_err(|_| {
                unavailable(
                    "EZZE_DOCUMENTS_UNAVAILABLE",
                    "Ezze documents are unavailable.",
                )
            })?,
            party: get("party").map_err(|_| {
                unavailable(
                    "EZZE_DOCUMENTS_UNAVAILABLE",
                    "Ezze documents are unavailable.",
                )
            })?,
            date: get("date").map_err(|_| {
                unavailable(
                    "EZZE_DOCUMENTS_UNAVAILABLE",
                    "Ezze documents are unavailable.",
                )
            })?,
            kind: get("kind").map_err(|_| {
                unavailable(
                    "EZZE_DOCUMENTS_UNAVAILABLE",
                    "Ezze documents are unavailable.",
                )
            })?,
            status: get("status").map_err(|_| {
                unavailable(
                    "EZZE_DOCUMENTS_UNAVAILABLE",
                    "Ezze documents are unavailable.",
                )
            })?,
            total_minor: get_i("total_minor").map_err(|_| {
                unavailable(
                    "EZZE_DOCUMENTS_UNAVAILABLE",
                    "Ezze documents are unavailable.",
                )
            })?,
            description: get("description").map_err(|_| {
                unavailable(
                    "EZZE_DOCUMENTS_UNAVAILABLE",
                    "Ezze documents are unavailable.",
                )
            })?,
            quantity_millis: get_i("quantity_millis").map_err(|_| {
                unavailable(
                    "EZZE_DOCUMENTS_UNAVAILABLE",
                    "Ezze documents are unavailable.",
                )
            })?,
            unit_price_minor: get_i("unit_price_minor").map_err(|_| {
                unavailable(
                    "EZZE_DOCUMENTS_UNAVAILABLE",
                    "Ezze documents are unavailable.",
                )
            })?,
            line_total_minor: get_i("line_total_minor").map_err(|_| {
                unavailable(
                    "EZZE_DOCUMENTS_UNAVAILABLE",
                    "Ezze documents are unavailable.",
                )
            })?,
        };
        match index.get(&line.id).copied() {
            Some(at) => documents[at].lines.push(line),
            None => {
                index.insert(line.id.clone(), documents.len());
                documents.push(EzzeDocument {
                    header: line.clone(),
                    lines: vec![line],
                });
            }
        }
    }
    Ok(documents)
}

/// Subscriber chat-completions endpoint used by the TypeScript carrier.
pub const EZZE_NARRATIVE_URL: &str = "https://opencode.ai/inference/go/openai/v1/chat/completions";
/// Model consumed by the composition-owned transport implementation.
pub const EZZE_NARRATIVE_MODEL: &str = "hy4-flash-free";
/// System prompt sent verbatim by [`generate_ezze_narrative`].
pub const EZZE_NARRATIVE_SYSTEM: &str = "Write a concise English briefing for a sushi restaurant manager in one plain-text paragraph. Use only the supplied synthetic demo aggregates. Amounts are in US dollars. Sales are completed all-time and drafts are company-wide. Never present draft invoices as paid or infer trends from this snapshot.";

/// HTTP response handed back by an [`EzzeNarrativeTransport`] implementation.
#[derive(Clone, Debug)]
pub struct EzzeNarrativeResponse {
    pub status: u16,
    pub body: String,
}

/// Injected transport port for the subscriber narrative call. Composition
/// implements this with its HTTP client (bearer credential, JSON body with
/// [`EZZE_NARRATIVE_MODEL`] and `max_tokens: 550`, `redirect: error`, 15s
/// timeout, `no-store`); this crate performs no network I/O itself.
pub trait EzzeNarrativeTransport: Send + Sync {
    fn complete<'a>(
        &'a self,
        credential: &'a str,
        session: &'a str,
        system: &'a str,
        user: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<EzzeNarrativeResponse, ()>> + Send + 'a>>;
}

/// Narrative outcome mirroring the TypeScript discriminated union.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum EzzeNarrative {
    Missing,
    Unauthorized,
    Unavailable,
    Generated { content: String },
}

fn go_credential() -> Option<String> {
    use std::os::unix::fs::PermissionsExt;
    let base = match std::env::var_os("XDG_DATA_HOME") {
        Some(v) if !v.is_empty() => std::path::PathBuf::from(v),
        _ => std::path::PathBuf::from(std::env::var_os("HOME")?)
            .join(".local")
            .join("share"),
    };
    let path = base.join("opencode").join("auth.json");
    let meta = std::fs::metadata(&path).ok()?;
    if meta.permissions().mode() & 0o077 != 0 {
        return None;
    }
    let text = std::fs::read_to_string(&path).ok()?;
    let root: Value = serde_json::from_str(&text).ok()?;
    let provider = root.get("opencode-go")?;
    if provider.get("type")?.as_str()? != "api" {
        return None;
    }
    let key = provider.get("key")?.as_str()?.trim();
    if key.is_empty() {
        None
    } else {
        Some(key.to_owned())
    }
}

fn session_id() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        return "00000000-0000-4000-8000-000000000000".to_owned();
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    )
}

/// Generate the Ezze briefing through the injected transport. Missing file
/// credential, transport failure, non-2xx (except 401) and empty content all
/// degrade to the TypeScript status union instead of errors.
pub async fn generate_ezze_narrative(
    actor: &WorkContext,
    host: Option<&str>,
    metrics: &EzzeMetrics,
    transport: &dyn EzzeNarrativeTransport,
) -> Result<EzzeNarrative, Error> {
    if !can_view_ezze_demo(actor, host, dev_mode()) {
        return Err(access_required());
    }
    let Some(credential) = go_credential() else {
        return Ok(EzzeNarrative::Missing);
    };
    let user = serde_json::json!({
        "completedSales": metrics.sales_count,
        "completedSalesUsd": metrics.sales_minor as f64 / 100.0,
        "activeStaff": metrics.staff_count,
        "draftReceivables": metrics.receivable_count,
        "draftReceivablesUsd": metrics.receivable_minor as f64 / 100.0,
        "draftPayables": metrics.payable_count,
        "draftPayablesUsd": metrics.payable_minor as f64 / 100.0,
    })
    .to_string();
    let session = session_id();
    let response = transport
        .complete(&credential, &session, EZZE_NARRATIVE_SYSTEM, &user)
        .await;
    let Ok(response) = response else {
        return Ok(EzzeNarrative::Unavailable);
    };
    if response.status == 401 {
        return Ok(EzzeNarrative::Unauthorized);
    }
    if !(200..300).contains(&response.status) {
        return Ok(EzzeNarrative::Unavailable);
    }
    let Ok(body) = serde_json::from_str::<Value>(&response.body) else {
        return Ok(EzzeNarrative::Unavailable);
    };
    let content = body
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("message"))
        .and_then(|message| message.get("content"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if content.is_empty() {
        return Ok(EzzeNarrative::Unavailable);
    }
    Ok(EzzeNarrative::Generated {
        content: content.chars().take(2400).collect(),
    })
}

/// One raw aggregate row as produced for a metric query, before formatting.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct RawMetricRow {
    pub label: String,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub value: Option<Value>,
    #[serde(default)]
    pub numerator: Option<Value>,
    #[serde(default)]
    pub denominator: Option<Value>,
    #[serde(default)]
    pub total: Option<Value>,
    #[serde(default)]
    pub count_value: Option<Value>,
    #[serde(default)]
    pub partial_count: Option<Value>,
    #[serde(default)]
    pub configured_count: Option<Value>,
}

/// Selected drilldown group: exact aggregate label, optional quantity unit,
/// page size 30, optional single-record selection.
#[derive(Clone, Debug, Deserialize)]
pub struct MetricSourceGroup {
    pub label: String,
    #[serde(default)]
    pub unit: Option<String>,
    pub page: i64,
    #[serde(rename = "recordId", default)]
    pub record_id: Option<String>,
}

/// One source row exposed by a drilldown page.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct MetricSourceRow {
    pub id: String,
    pub facts: Value,
    pub owner_kind: Option<String>,
    pub owner_id: Option<String>,
    pub owner_args: Option<Value>,
}

/// Page header row: selected group name, reported total and description.
#[derive(Clone, Debug, Serialize)]
pub struct MetricSourcePageRow {
    pub name: String,
    pub reported_total: Option<String>,
    pub description: String,
}

/// Drilldown page over one aggregate group.
#[derive(Clone, Debug, Serialize)]
pub struct MetricSourcePage {
    pub row: MetricSourcePageRow,
    pub rows: Vec<MetricSourceRow>,
    pub page: i64,
    #[serde(rename = "hasNext")]
    pub has_next: bool,
}

/// Resolved selection: exact labels to match, or the bounded Other remainder.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MetricSourceSelection {
    pub other: bool,
    pub labels: Vec<String>,
}

/// Select the exact group exposed by the aggregate, including its bounded
/// Other remainder (first 99 labels when the raw set exceeds 100 rows).
pub fn metric_source_selection(
    sel: &MetricSourceGroup,
    raw: &[RawMetricRow],
) -> Result<MetricSourceSelection, Error> {
    let matching = raw.iter().any(|row| {
        row.label == sel.label
            && sel
                .unit
                .as_ref()
                .is_none_or(|u| Some(u) == row.unit.as_ref())
    });
    let other = sel.label == "Other" && !matching && raw.len() > 100;
    if !matching && !other {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "METRIC_GROUP_NOT_FOUND",
            "The selected group is no longer in this report.",
        ));
    }
    Ok(MetricSourceSelection {
        other,
        labels: if other {
            raw.iter().take(99).map(|row| row.label.clone()).collect()
        } else {
            vec![sel.label.clone()]
        },
    })
}

/// Closed per-metric source projection: base alias, optional id and owner
/// expressions, optional extra predicate. Byte-faithful to the TypeScript
/// `projections` table; unlisted metrics have no source drilldown.
struct Projection {
    alias: &'static str,
    id: Option<&'static str>,
    owner: Option<&'static str>,
    owner_id: Option<&'static str>,
    extra: Option<&'static str>,
}

const fn proj(
    alias: &'static str,
    id: Option<&'static str>,
    owner: Option<&'static str>,
    owner_id: Option<&'static str>,
    extra: Option<&'static str>,
) -> Projection {
    Projection {
        alias,
        id,
        owner,
        owner_id,
        extra,
    }
}

fn projection(metric: &str) -> Option<Projection> {
    Some(match metric {
        "receivables" | "payables" | "invoiced-sales" => {
            proj("finance_invoices", None, Some("invoice"), None, None)
        }
        "sales-orders"
        | "purchase-orders"
        | "open-po-receipts"
        | "sales-fulfillment-rate"
        | "sales-cancellations"
        | "sales-cancellation-value" => proj("o", None, Some("order"), None, None),
        "cash-receipts" => proj("p", None, Some("payment"), None, None),
        "close-blockers" => proj(
            "latest",
            None,
            Some("finance_period"),
            Some("latest.period_id"),
            None,
        ),
        "invoice-match-exceptions" => proj("latest", None, Some("supplier_bill"), None, None),
        "headcount" => proj(
            "e",
            Some("e.effective_person_id"),
            Some("person"),
            Some("e.effective_person_id"),
            None,
        ),
        "approved-leave-duration" => proj("l", None, Some("leave"), None, None),
        "authorized-overtime-duration" => proj("o", None, Some("overtime"), None, None),
        "payroll-summary" => proj("r", None, Some("payroll_run"), None, None),
        "my-tasks"
        | "open-operations-exceptions"
        | "exception-resolution-time"
        | "operations-escalations" => proj("t", None, Some("staff_task"), None, None),
        "inventory" => proj(
            "s",
            Some("s.product_id||':'||s.warehouse_id"),
            Some("stock_position"),
            Some("s.product_id"),
            None,
        ),
        "available-stock" => proj(
            "positions",
            Some("product_id||':'||warehouse_id"),
            Some("stock_position"),
            Some("product_id"),
            None,
        ),
        "inventory-shortages" => proj(
            "positions",
            None,
            Some("reorder_policy"),
            None,
            Some("available_milli<reorder_point_milli"),
        ),
        "inventory-movements" => proj("l", None, Some("inventory_movement"), None, None),
        "pos-sales" => proj("s", None, Some("pos_sale"), None, None),
        "net-pos-sales" => proj("x", None, Some("pos_sale"), Some("x.sale_id"), None),
        "pos-payment-mix" => proj("p", None, Some("pos_sale"), Some("s.id"), None),
        "hotel-rooms" | "hotel-occupancy" | "hotel-night-audit-blockers" => {
            proj("r", None, None, None, None)
        }
        "hotel-adr" | "hotel-revpar" => proj("n", None, None, None, None),
        "hotel-guest-account-balance" => proj("f", None, None, None, None),
        "projects" => proj("p", None, Some("project"), None, None),
        "overdue-project-milestones" | "project-dependency-blockers" => {
            proj("m", None, Some("project"), Some("p.id"), None)
        }
        "project-actual-hours" => proj("l", None, Some("project"), Some("p.id"), None),
        "project-posted-cost" => proj("a", None, Some("journal"), Some("j.id"), None),
        "routines" => proj("t", None, Some("routine_template"), None, None),
        "active-customers" => proj("finance_parties", None, Some("party"), None, None),
        "recent-customer-activity" | "collaboration-thread-activity" => {
            proj("e", None, None, None, None)
        }
        "duplicate-reviews-pending" => proj(
            "customer_duplicate_reviews",
            None,
            Some("customer_duplicate"),
            None,
            None,
        ),
        "identity-change-events" => proj("e", None, Some("customer_identity"), Some("c.id"), None),
        "open-support-tickets" | "overdue-support-sla" => {
            proj("t", None, Some("support_ticket"), None, None)
        }
        "active-support-incidents" => proj("t", None, Some("support_incident"), None, None),
        "active-assets" | "asset-condition-location" | "asset-retirements" => {
            proj("a", None, Some("asset"), None, None)
        }
        "open-work-orders" | "blocked-maintenance" => {
            proj("w", None, Some("maintenance"), None, None)
        }
        "asset-downtime" => proj(
            "s",
            Some("s.asset_id"),
            Some("asset"),
            Some("s.asset_id"),
            None,
        ),
        "quality-holds" | "quality-releases" | "inspection-pass-rate" => {
            proj("h", None, Some("quality_hold"), None, None)
        }
        "opportunity-pipeline" => proj("v", None, Some("crm_lead"), Some("l.id"), None),
        "overdue-followups" => proj("c", None, Some("customer_followup"), None, None),
        "brand-profiles" | "brand-profile-updates" => {
            proj("p", Some("p.scope_kind||':'||p.scope_id"), None, None, None)
        }
        "active-assignments" => proj("x", None, None, None, None),
        "pending-access-reviews" => proj("i", None, None, None, None),
        "active-organization-nodes" => proj("n", None, None, None, None),
        "pending-structure-changes" => proj("c", None, None, None, None),
        "marketing-lead-candidates" | "marketing-engagement-events" => {
            proj("c", None, Some("marketing_candidate"), None, None)
        }
        "completed-manufacturing-orders"
        | "manufacturing-orders-with-scrap"
        | "production-cost" => proj("o", None, Some("manufacturing_order"), None, None),
        "planning-shortage-scenarios"
        | "proposed-planning-recommendations"
        | "capacity-feasible-recommendations" => {
            proj("s", None, Some("planning_scenario"), None, None)
        }
        "open-ecommerce-carts" => proj("c", None, Some("ecommerce_cart"), None, None),
        "completed-ecommerce-checkouts" => proj("x", None, Some("ecommerce_checkout"), None, None),
        "ecommerce-return-links" => proj("r", None, Some("ecommerce_checkout"), Some("x.id"), None),
        "ecommerce-fulfillment-links" => {
            proj("l", None, Some("ecommerce_checkout"), Some("x.id"), None)
        }
        "active-benefit-elections" => proj("e", None, Some("benefit_enrollment"), None, None),
        "published-benefit-plans" => proj("benefit_plans", None, Some("benefit_plan"), None, None),
        "learning-completions" | "overdue-required-learning" => {
            proj("a", None, Some("learning_assignment"), None, None)
        }
        "open-requisitions" => proj("r", None, Some("talent_requisition"), None, None),
        "application-stage-counts" => proj("a", None, Some("talent_application"), None, None),
        "approved-agent-versions" => proj("v", None, Some("agent_version"), None, None),
        "agent-invocation-outcomes" => proj("e", None, None, None, None),
        "legal-records" | "legal-contract-value" | "legal-exposure" => {
            proj("i", None, Some("legal"), None, None)
        }
        "active-legal-obligations" => proj("s", None, Some("legal"), Some("i.id"), None),
        "active-legal-holds" => proj("h", None, Some("legal"), Some("i.id"), None),
        "active-subscriptions" => proj("subscriptions", None, None, None, None),
        "overdue-invoices" => proj("i", None, None, None, None),
        _ => return None,
    })
}

/// Top-level SQL words with byte offsets: quoted strings and nested
/// parentheses are skipped, exactly as the TypeScript `topWords` scanner.
fn top_words(sql: &str) -> Vec<(String, usize)> {
    let bytes = sql.as_bytes();
    let mut depth: i32 = 0;
    let mut quoted = false;
    let mut words: Vec<(String, usize)> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\'' {
            if quoted && bytes.get(i + 1) == Some(&b'\'') {
                i += 1;
                i += 1;
                continue;
            }
            quoted = !quoted;
            i += 1;
            continue;
        }
        if quoted {
            i += 1;
            continue;
        }
        if b == b'(' {
            depth += 1;
            i += 1;
            continue;
        }
        if b == b')' {
            depth -= 1;
            i += 1;
            continue;
        }
        if depth == 0 && (b.is_ascii_alphabetic() || b == b'_') {
            let start = i;
            let mut end = i + 1;
            while end < bytes.len() && (bytes[end].is_ascii_alphabetic() || bytes[end] == b'_') {
                end += 1;
            }
            words.push((sql[start..end].to_ascii_uppercase(), start));
            i = end;
            continue;
        }
        i += 1;
    }
    words
}

/// Extract the grouping expression before a trailing `label` alias:
/// `/^([\s\S]+?)\s+label(?:\s*,|\s*$)/i`, earliest lazy match.
fn label_expression(selection: &str) -> Option<String> {
    let bytes = selection.as_bytes();
    let needle = b"label";
    let mut i = 1;
    while i + needle.len() <= bytes.len() {
        if bytes[i..i + needle.len()].eq_ignore_ascii_case(needle)
            && bytes[i - 1].is_ascii_whitespace()
        {
            let mut j = i + needle.len();
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j == bytes.len() || bytes[j] == b',' {
                let label = selection[..i].trim_end();
                if !label.is_empty() {
                    return Some(label.to_owned());
                }
            }
        }
        i += 1;
    }
    None
}

const FACT_FIELDS: &[&str] = &[
    "id",
    "number",
    "journal_number",
    "code",
    "sku",
    "name",
    "title",
    "description",
    "status",
    "state",
    "version",
    "currency",
    "unit",
    "kind",
    "date",
    "entry_date",
    "invoice_date",
    "business_date",
    "movement_date",
    "start_date",
    "end_date",
    "due_date",
    "pay_date",
    "created_at",
    "updated_at",
    "amount_minor",
    "total_minor",
    "outstanding_minor",
    "net_minor",
    "quantity_milli",
    "warehouse_name",
    "product_name",
    "available_milli",
    "reorder_point_milli",
    "roomMetrics",
    "roomRevenueMinor",
    "reason",
    "reference",
    "plan",
    "asset_code",
    "asset_name",
    "segment_start",
    "segment_end",
    "capacity",
    "sold",
    "valid_metrics",
];

/// Rewrite one trusted metric SELECT into its source drilldown query.
/// Byte-faithful to `metricSourceQuery`: `?` binds stay positional for the
/// caller-visible prefix/body and are renumbered by [`read_metric_sources`].
pub fn metric_source_query(metric: &str, sql: &str, unit: Option<&str>) -> Result<String, Error> {
    let projection = projection(metric).ok_or_else(|| {
        BusinessError::new(
            FailureKind::InvalidInput,
            "METRIC_SOURCES_UNAVAILABLE",
            "Sources are unavailable for this metric.",
        )
    })?;
    let owned;
    let sql: &str = if metric == "exception-resolution-time" {
        let head = match sql.find(", grouped AS") {
            Some(at) => &sql[..at],
            // JavaScript `slice(0, indexOf(...))` with no match drops one char.
            None => &sql[..sql.len().saturating_sub(1)],
        };
        let label = if sql.contains("to_char(to_timestamp(t.updated_at") {
            "to_char(to_timestamp(t.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM')"
        } else {
            "'Median overdue time to completion'"
        };
        owned =
            format!("{head} SELECT {label} label,count(*) value FROM visible_tasks t GROUP BY 1");
        &owned
    } else {
        sql
    };
    let words = top_words(sql);
    let select = words.iter().find(|(w, _)| w == "SELECT").map(|w| w.1);
    let from = words
        .iter()
        .find(|(w, at)| w == "FROM" && *at > select.unwrap_or(0))
        .map(|w| w.1);
    let (Some(select_at), Some(from_at)) = (select, from) else {
        return Err(unavailable(
            "METRIC_SOURCE_QUERY_INVALID",
            "The metric source query could not be read.",
        ));
    };
    let tail = words
        .iter()
        .find(|(w, at)| ["GROUP", "ORDER", "LIMIT"].contains(&w.as_str()) && *at > from_at)
        .map(|w| w.1)
        .unwrap_or(sql.len());
    let selection = sql[select_at + 6..from_at].trim();
    let Some(label) = label_expression(selection) else {
        return Err(unavailable(
            "METRIC_SOURCE_LABEL_INVALID",
            "The metric grouping could not be read.",
        ));
    };
    let label_expression = if metric == "available-stock" || metric == "inventory-shortages" {
        "group_label".to_owned()
    } else if label.len() > 5 && label[..4].eq_ignore_ascii_case("min(") && label.ends_with(')') {
        label[4..label.len() - 1].to_owned()
    } else {
        label
    };
    let id = match projection.id {
        Some(v) => v.to_owned(),
        None => format!("{}.id", projection.alias),
    };
    let pairs = FACT_FIELDS
        .iter()
        .map(|key| format!("'{key}',to_jsonb({})->'{key}'", projection.alias))
        .collect::<Vec<_>>()
        .join(",");
    let facts = format!("jsonb_strip_nulls(jsonb_build_object({pairs}))");
    let owner = projection
        .owner
        .map(|o| format!("'{o}'"))
        .unwrap_or_else(|| "NULL::text".to_owned());
    let owner_id = if projection.owner.is_some() {
        format!("{}::text", projection.owner_id.unwrap_or(id.as_str()))
    } else {
        // Faithful to the template: `NULL::text` plus the `::text` suffix.
        "NULL::text::text".to_owned()
    };
    let owner_args = if projection.owner == Some("stock_position") {
        let warehouse = if projection.alias == "positions" {
            "warehouse_id"
        } else {
            "s.warehouse_id"
        };
        format!("jsonb_build_object('warehouseId',{warehouse})")
    } else {
        "NULL::jsonb".to_owned()
    };
    let body = &sql[from_at..tail];
    let extra = match projection.extra {
        Some(extra) => {
            let has_where = words
                .iter()
                .any(|(w, at)| w == "WHERE" && *at > from_at && *at < tail);
            format!(" {} {extra}", if has_where { "AND" } else { "WHERE" })
        }
        None => String::new(),
    };
    let unit_fragment = if unit.is_some() {
        let source = if projection.alias == "positions" {
            "unit".to_owned()
        } else if metric == "inventory-movements" {
            "p.unit".to_owned()
        } else if metric == "approved-leave-duration" {
            "'days'".to_owned()
        } else {
            "''".to_owned()
        };
        format!(",{source} source_unit")
    } else {
        String::new()
    };
    Ok(format!(
        "{} SELECT DISTINCT {label_expression} group_label,{id}::text id,{facts} facts,{owner} owner_kind,{owner_id} owner_id,{owner_args} owner_args{unit_fragment} {body}{extra}",
        &sql[..select_at],
        id = id,
    ))
}

/// Renumber `?` placeholders to `$1..$n` outside single-quoted strings, in
/// bind order. The retained TypeScript SQL uses `?`; sqlx/PostgreSQL uses `$n`.
fn renumber(sql: &str) -> String {
    let bytes = sql.as_bytes();
    let mut out = String::with_capacity(sql.len());
    let mut quoted = false;
    let mut n = 0usize;
    let mut seg = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\'' {
            if quoted && bytes.get(i + 1) == Some(&b'\'') {
                i += 2;
                continue;
            }
            quoted = !quoted;
            i += 1;
            continue;
        }
        if b == b'?' && !quoted {
            out.push_str(&sql[seg..i]);
            n += 1;
            out.push_str(&format!("${n}"));
            i += 1;
            seg = i;
            continue;
        }
        i += 1;
    }
    out.push_str(&sql[seg..]);
    out
}

fn bind_value<'a>(
    mut query: sqlx::query::Query<'a, sqlx::Postgres, sqlx::postgres::PgArguments>,
    value: Value,
) -> sqlx::query::Query<'a, sqlx::Postgres, sqlx::postgres::PgArguments> {
    query = match value {
        Value::String(s) => query.bind(s),
        Value::Bool(b) => query.bind(b),
        Value::Number(n) => {
            if let Some(v) = n.as_i64() {
                query.bind(v)
            } else if let Some(v) = n.as_u64() {
                query.bind(v as i64)
            } else {
                query.bind(n.as_f64().unwrap_or(0.0))
            }
        }
        Value::Null => query.bind(Option::<String>::None),
        other => query.bind(other.to_string()),
    };
    query
}

fn json_column(row: &sqlx::postgres::PgRow, name: &str) -> Option<Value> {
    if let Ok(v) = row.try_get::<Value, _>(name) {
        return Some(v);
    }
    let text: String = row.try_get(name).ok()?;
    serde_json::from_str(&text).ok()
}

/// Injected `(owner, kind, breakdown)` -> SQL+values resolver port,
/// mirroring [`EzzeNarrativeTransport`]: composition implements it from
/// per-owner public facades (none is reachable from this crate, which
/// depends on no owner crate); `breakdown` is for facades whose builder
/// needs it (ecommerce `build_query`). `None` from a resolver means no
/// facade covers the pair.
pub trait MetricSourceResolver: Send + Sync {
    fn resolve(
        &self,
        owner: &str,
        kind: &str,
        breakdown: Option<&str>,
    ) -> Option<(String, Vec<Value>)>;
}

/// Metric-source dispatch request. Required `owner`+`kind` resolve
/// through [`MetricSourceResolver`].
#[derive(Clone, Debug, Deserialize)]
pub struct MetricSourcesDispatchRequest {
    pub metric: String,
    pub owner: String,
    pub kind: String,
    #[serde(default)]
    pub breakdown: Option<String>,
    #[serde(default)]
    pub values: Vec<Value>,
    pub selection: MetricSourceGroup,
    #[serde(default)]
    pub raw: Vec<RawMetricRow>,
    pub description: String,
    #[serde(default)]
    pub reported: Option<String>,
}

fn resolved_source(
    request: &MetricSourcesDispatchRequest,
    resolver: Option<&dyn MetricSourceResolver>,
) -> Result<(String, Vec<Value>), Error> {
    let owner = (!request.owner.is_empty()).then_some(request.owner.as_str());
    let kind = (!request.kind.is_empty()).then_some(request.kind.as_str());
    let breakdown = request.breakdown.as_deref().filter(|v| !v.is_empty());
    match (owner, kind) {
        (Some(owner), Some(kind)) => resolver
            .and_then(|r| r.resolve(owner, kind, breakdown))
            .ok_or_else(|| {
                unavailable(
                    "METRIC_SOURCE_RESOLVER_UNAVAILABLE",
                    "Metric source resolver facade is unavailable for this owner and kind.",
                )
            }),
        _ => Err(BusinessError::new(
            FailureKind::InvalidInput,
            "METRIC_SOURCE_OWNER_KIND_INCOMPLETE",
            "Owner and kind must both be supplied.",
        )),
    }
}

/// Dispatch on required `owner`/`kind` (resolver gap:
/// `METRIC_SOURCE_RESOLVER_UNAVAILABLE`); resolved SQL+values go to
/// unchanged [`read_metric_sources`].
pub async fn dispatch_metric_sources(
    pool: &PgPool,
    request: &MetricSourcesDispatchRequest,
    resolver: Option<&dyn MetricSourceResolver>,
) -> Result<MetricSourcePage, Error> {
    let (sql, values) = resolved_source(request, resolver)?;
    read_metric_sources(
        pool,
        &request.metric,
        &sql,
        &values,
        &request.selection,
        &request.raw,
        &request.description,
        request.reported.as_deref(),
    )
    .await
}

/// Read one drilldown page: resolve the selection, rewrite the trusted
/// aggregate SQL, then page its sources (31 fetched, `has_next` past 30).
#[allow(clippy::too_many_arguments)]
pub async fn read_metric_sources(
    pool: &PgPool,
    metric: &str,
    sql: &str,
    values: &[Value],
    sel: &MetricSourceGroup,
    raw: &[RawMetricRow],
    description: &str,
    reported: Option<&str>,
) -> Result<MetricSourcePage, Error> {
    let selection = metric_source_selection(sel, raw)?;
    let query = metric_source_query(metric, sql, sel.unit.as_deref())?;
    let conditions = if selection.other {
        format!(
            "group_label NOT IN ({})",
            raw.iter()
                .take(99)
                .map(|_| "?")
                .collect::<Vec<_>>()
                .join(",")
        )
    } else {
        "group_label=?".to_owned()
    };
    let mut binds: Vec<Value> = values.to_vec();
    binds.extend(selection.labels.iter().map(|l| Value::String(l.clone())));
    if let Some(unit) = &sel.unit {
        binds.push(Value::String(unit.clone()));
    }
    if let Some(record_id) = &sel.record_id {
        binds.push(Value::String(record_id.clone()));
    } else {
        binds.push(Value::from((sel.page - 1) * 30));
    }
    let statement = format!(
        "SELECT id,facts,owner_kind,owner_id,owner_args FROM ({query}) sources WHERE {conditions}{unit_clause}{record_clause} ORDER BY id LIMIT {limit}",
        unit_clause = if sel.unit.is_some() {
            " AND source_unit=?"
        } else {
            ""
        },
        record_clause = if sel.record_id.is_some() {
            " AND id=?"
        } else {
            ""
        },
        limit = if sel.record_id.is_some() {
            "1"
        } else {
            "31 OFFSET ?"
        },
    );
    // Audited dynamic SQL: every fragment comes from the closed projection
    // table or the trusted metric SQL; all values stay positional binds.
    let mut exec = sqlx::query(AssertSqlSafe(renumber(&statement)));
    for value in binds {
        exec = bind_value(exec, value);
    }
    let stored = exec.fetch_all(pool).await.map_err(|_| {
        unavailable(
            "METRIC_SOURCES_UNAVAILABLE",
            "Sources are unavailable for this metric.",
        )
    })?;
    let rows = stored
        .iter()
        .map(|row| {
            let id = row.try_get::<String, _>("id").unwrap_or_default();
            let facts = json_column(row, "facts").unwrap_or(Value::Null);
            let owner_kind = row
                .try_get::<Option<String>, _>("owner_kind")
                .unwrap_or(None);
            let owner_id = row.try_get::<Option<String>, _>("owner_id").unwrap_or(None);
            let owner_args = json_column(row, "owner_args");
            MetricSourceRow {
                id,
                facts,
                owner_kind,
                owner_id,
                owner_args,
            }
        })
        .collect::<Vec<_>>();
    let has_next = rows.len() > 30;
    Ok(MetricSourcePage {
        row: MetricSourcePageRow {
            name: sel.label.clone(),
            reported_total: reported.map(str::to_owned),
            description: description.to_owned(),
        },
        rows,
        page: sel.page,
        has_next,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo_actor() -> WorkContext {
        WorkContext {
            holding_id: "h004".into(),
            company_id: "ezze-co".into(),
            branch_id: None,
            department_id: None,
            user_id: "usr_ezze_owner".into(),
            role: "holding_owner".into(),
            assignment_scope: None,
            permissions: None,
        }
    }

    #[test]
    fn ezze_gate_requires_dev_host_and_owner() {
        let actor = demo_actor();
        assert!(can_view_ezze_demo(
            &actor,
            Some("ezze-dev.jesadakorn.com"),
            true
        ));
        assert!(!can_view_ezze_demo(
            &actor,
            Some("ezze-dev.jesadakorn.com"),
            false
        ));
        assert!(!can_view_ezze_demo(&actor, Some("other.example.com"), true));
        assert!(!can_view_ezze_demo(&actor, None, true));
        let mut dept = demo_actor();
        dept.department_id = Some("kitchen".into());
        assert!(!can_view_ezze_demo(
            &dept,
            Some("ezze-dev.jesadakorn.com"),
            true
        ));
        let mut branch = demo_actor();
        branch.branch_id = Some("other".into());
        assert!(!can_view_ezze_demo(
            &branch,
            Some("ezze-dev.jesadakorn.com"),
            true
        ));
        let mut scoped = demo_actor();
        scoped.assignment_scope = Some("department".into());
        assert!(!can_view_ezze_demo(
            &scoped,
            Some("ezze-dev.jesadakorn.com"),
            true
        ));
        let mut explicit = demo_actor();
        explicit.permissions = Some(vec!["pos.read".into()]);
        assert!(!can_view_ezze_demo(
            &explicit,
            Some("ezze-dev.jesadakorn.com"),
            true
        ));
    }

    #[test]
    fn selection_matches_exact_and_other_remainder() {
        let raw: Vec<RawMetricRow> = (0..105)
            .map(|i| RawMetricRow {
                label: format!("L{i}"),
                ..Default::default()
            })
            .collect();
        let exact = MetricSourceGroup {
            label: "L3".into(),
            unit: None,
            page: 1,
            record_id: None,
        };
        let picked = metric_source_selection(&exact, &raw).unwrap();
        assert!(!picked.other && picked.labels == ["L3"]);
        let other = MetricSourceGroup {
            label: "Other".into(),
            unit: None,
            page: 1,
            record_id: None,
        };
        let picked = metric_source_selection(&other, &raw).unwrap();
        assert!(picked.other && picked.labels.len() == 99 && picked.labels[0] == "L0");
        let missing = MetricSourceGroup {
            label: "Nope".into(),
            unit: None,
            page: 1,
            record_id: None,
        };
        let err = metric_source_selection(&missing, &raw).unwrap_err();
        assert_eq!(err.code, "METRIC_GROUP_NOT_FOUND");
    }

    #[test]
    fn query_rewrite_is_byte_faithful_for_receivables() {
        let sql = "SELECT kind AS label, count(*) value FROM finance_invoices WHERE company_id=? GROUP BY 1 ORDER BY 1";
        let out = metric_source_query("receivables", sql, None).unwrap();
        assert!(
            out.starts_with(" SELECT DISTINCT kind AS group_label,finance_invoices.id::text id,"),
            "{out}"
        );
        assert!(out.contains("facts,'invoice' owner_kind,finance_invoices.id::text owner_id,NULL::jsonb owner_args "), "{out}");
        assert!(
            out.ends_with("FROM finance_invoices WHERE company_id=? "),
            "{out}"
        );
        assert!(!out.contains("source_unit"), "{out}");
    }

    #[test]
    fn query_rewrite_strips_min_and_adds_unit() {
        let sql = "SELECT min(month) label, sum(x) value FROM t GROUP BY 1";
        let out = metric_source_query("inventory-movements", sql, Some("kg")).unwrap();
        assert!(
            out.contains("SELECT DISTINCT month group_label,l.id::text id,"),
            "{out}"
        );
        assert!(
            out.contains("owner_args,p.unit source_unit FROM t "),
            "{out}"
        );
    }

    #[test]
    fn query_rewrite_rejects_unknown_metric_and_bad_label() {
        assert_eq!(
            metric_source_query("nope", "SELECT a label FROM t", None)
                .unwrap_err()
                .code,
            "METRIC_SOURCES_UNAVAILABLE"
        );
        assert_eq!(
            metric_source_query("receivables", "SELECT a FROM t", None)
                .unwrap_err()
                .code,
            "METRIC_SOURCE_LABEL_INVALID"
        );
        assert_eq!(
            metric_source_query("receivables", "not a query", None)
                .unwrap_err()
                .code,
            "METRIC_SOURCE_QUERY_INVALID"
        );
    }

    #[test]
    fn renumber_skips_quoted_questions() {
        assert_eq!(
            renumber("SELECT '?' , a FROM t WHERE b=? AND c='x''?' AND d=?"),
            "SELECT '?' , a FROM t WHERE b=$1 AND c='x''?' AND d=$2"
        );
    }

    fn dispatch_request(owner: &str, kind: &str) -> MetricSourcesDispatchRequest {
        MetricSourcesDispatchRequest {
            metric: "receivables".into(),
            owner: owner.into(),
            kind: kind.into(),
            breakdown: None,
            values: vec![Value::String("h004".into())],
            selection: MetricSourceGroup {
                label: "open".into(),
                unit: None,
                page: 1,
                record_id: None,
            },
            raw: Vec::new(),
            description: "d".into(),
            reported: None,
        }
    }

    struct FakeResolver;
    impl MetricSourceResolver for FakeResolver {
        fn resolve(
            &self,
            owner: &str,
            kind: &str,
            breakdown: Option<&str>,
        ) -> Option<(String, Vec<Value>)> {
            (owner == "finance" && kind == "receivables").then(|| {
                (
                    format!("SELECT {}", breakdown.unwrap_or("resolved")),
                    vec![Value::String("h004".into())],
                )
            })
        }
    }

    #[test]
    fn dispatch_resolves_owner_kind() {
        let mut req = dispatch_request("finance", "receivables");
        let (sql, values) = resolved_source(&req, Some(&FakeResolver)).unwrap();
        assert_eq!(sql, "SELECT resolved");
        assert_eq!(values, vec![Value::String("h004".into())]);
        req.breakdown = Some("month".into());
        assert_eq!(
            resolved_source(&req, Some(&FakeResolver)).unwrap().0,
            "SELECT month"
        );
    }

    #[test]
    fn dispatch_reports_resolver_gap_and_incomplete_pair() {
        let req = dispatch_request("maintenance", "open-work-orders");
        assert_eq!(
            resolved_source(&req, Some(&FakeResolver)).unwrap_err().code,
            "METRIC_SOURCE_RESOLVER_UNAVAILABLE"
        );
        assert_eq!(
            resolved_source(&req, None).unwrap_err().code,
            "METRIC_SOURCE_RESOLVER_UNAVAILABLE"
        );
        let req = dispatch_request("finance", "");
        assert_eq!(
            resolved_source(&req, Some(&FakeResolver)).unwrap_err().code,
            "METRIC_SOURCE_OWNER_KIND_INCOMPLETE"
        );
        let req = dispatch_request("", "");
        assert_eq!(
            resolved_source(&req, None).unwrap_err().code,
            "METRIC_SOURCE_OWNER_KIND_INCOMPLETE"
        );
    }

    #[test]
    fn narrative_serializes_status_union() {
        assert_eq!(
            serde_json::to_string(&EzzeNarrative::Missing).unwrap(),
            "{\"status\":\"missing\"}"
        );
        assert_eq!(
            serde_json::to_string(&EzzeNarrative::Generated {
                content: "hi".into()
            })
            .unwrap(),
            "{\"status\":\"generated\",\"content\":\"hi\"}"
        );
    }
}
