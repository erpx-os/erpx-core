use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use sqlx::Row;
use std::collections::{BTreeMap, BTreeSet};
use std::{future::Future, pin::Pin, sync::Arc};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TodayCounters {
    pub draft_invoices: i64,
    pub overdue_receivables: i64,
    pub due_payables: i64,
    pub draft_journals: i64,
    pub pending_payments: i64,
    pub unmatched_bank: i64,
    pub ready_ai_proposals: i64,
    pub closing_periods: i64,
    pub expired_open_periods: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueAmount {
    pub kind: String,
    pub currency: String,
    pub amount_minor: i64,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TodayAmount {
    pub currency: String,
    pub amount_minor: i64,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FinanceAttention {
    pub id: String,
    pub label: String,
    pub description: String,
    pub count: i64,
    pub amount_minor: Option<i64>,
    pub currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amounts: Option<Vec<TodayAmount>>,
    pub href: String,
    pub tone: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FinanceToday {
    pub can_approve: bool,
    pub can_pay: bool,
    pub can_prepare: bool,
    pub currency: Option<String>,
    pub total_attention: i64,
    pub attention: Vec<FinanceAttention>,
}

#[derive(Clone, Debug, Serialize)]
pub struct FinanceTodayResponse {
    pub data: FinanceToday,
}

fn attention(
    id: &str,
    label: &str,
    description: &str,
    count: i64,
    currency: &Option<String>,
    href: &str,
    tone: &str,
) -> FinanceAttention {
    FinanceAttention {
        id: id.to_owned(),
        label: label.to_owned(),
        description: description.to_owned(),
        count,
        amount_minor: None,
        currency: currency.clone(),
        amounts: None,
        href: href.to_owned(),
        tone: tone.to_owned(),
    }
}

pub fn today_of(
    counters: &TodayCounters,
    due: &[DueAmount],
    currency: Option<String>,
    can_write: bool,
    can_approve: bool,
    can_pay: bool,
) -> FinanceToday {
    let mut items = vec![
        attention(
            "invoice-review",
            "Documents to review",
            "Review the party, dates, tax, and accounts before approval",
            counters.draft_invoices,
            &currency,
            "finance/invoices?status=draft",
            "attention",
        ),
        attention(
            "journal-review",
            "Journals to post",
            "Journals prepared for independent approval",
            counters.draft_journals,
            &currency,
            "finance/accounting?status=draft",
            "attention",
        ),
        attention(
            "receivable-overdue",
            "Overdue receivables",
            "Follow up collection and record the contact evidence",
            counters.overdue_receivables,
            &currency,
            "finance/invoices?kind=receivable&queue=open",
            "urgent",
        ),
        attention(
            "payable-due",
            "Due payables",
            "Schedule payment for approved obligations",
            counters.due_payables,
            &currency,
            "finance/invoices?kind=payable&queue=open",
            "urgent",
        ),
        attention(
            "payment-review",
            "Payment obligations",
            "Review approval, export, and bank confirmation across every source",
            counters.pending_payments,
            &currency,
            "finance/payments",
            "attention",
        ),
        attention(
            "bank-unmatched",
            "Unreconciled bank items",
            "Match bank evidence to receipts and payments",
            counters.unmatched_bank,
            &currency,
            "finance/bank",
            "attention",
        ),
        attention(
            "ai-review",
            "AI proposals to review",
            "Open evidence, compare the proposal, and accept or correct it",
            counters.ready_ai_proposals,
            &currency,
            "expenses",
            "normal",
        ),
        attention(
            "period-close",
            "Period-close work",
            "Resolve blockers and collect close evidence",
            counters.closing_periods + counters.expired_open_periods,
            &currency,
            "finance/close",
            "urgent",
        ),
    ];
    items.retain(|item| match item.id.as_str() {
        "payment-review" => can_pay,
        "journal-review" | "period-close" => can_write,
        _ => true,
    });
    for item in &mut items {
        let kind = match item.id.as_str() {
            "receivable-overdue" => Some("receivable"),
            "payable-due" => Some("payable"),
            _ => None,
        };
        let Some(kind) = kind else { continue };
        let amounts: Vec<TodayAmount> = due
            .iter()
            .filter(|row| row.kind == kind)
            .map(|row| TodayAmount {
                currency: row.currency.clone(),
                amount_minor: row.amount_minor,
            })
            .collect();
        item.amount_minor = match amounts.as_slice() {
            [only] => Some(only.amount_minor),
            _ => None,
        };
        item.currency = match amounts.as_slice() {
            [only] => Some(only.currency.clone()),
            _ => None,
        };
        item.amounts = Some(amounts);
    }
    let total_attention = items.iter().map(|item| item.count).sum();
    FinanceToday {
        can_approve,
        can_pay,
        can_prepare: can_write,
        currency,
        total_attention,
        attention: items,
    }
}

const SQL_TODAY_COUNTERS: &str = "SELECT\n      (SELECT count(*) FROM finance_invoices WHERE company_id=? AND status='draft') draft_invoices,\n      (SELECT count(*) FROM finance_invoices WHERE company_id=? AND kind='receivable' AND status IN ('posted','partially_paid') AND outstanding_minor>0 AND due_date<?) overdue_receivables,\n      (SELECT count(*) FROM finance_invoices WHERE company_id=? AND kind='payable' AND status IN ('posted','partially_paid') AND outstanding_minor>0 AND due_date<=?) due_payables,\n      (SELECT count(*) FROM finance_journals WHERE company_id=? AND status IN ('draft','in_review')) draft_journals,\n      ((SELECT count(*) FROM finance_payments WHERE company_id=? AND status NOT IN ('settled','voided') AND outstanding_minor>0)\n        + (SELECT count(*) FROM finance_supplier_batches b WHERE b.company_id=? AND b.status IN ('draft','approved','exported') AND (b.status IN ('draft','approved') OR EXISTS (SELECT 1 FROM finance_supplier_instructions i WHERE i.batch_id=b.id AND i.status IN ('exported','unknown','failed'))))\n        + (SELECT count(*) FROM finance_refund_obligations WHERE company_id=? AND status IN ('pending','approved') AND outstanding_minor>0)\n        + (SELECT count(*) FROM hr_payment_batches b WHERE b.company_id=? AND b.status IN ('draft','approved','exported','partially_settled'))) pending_payments,\n      (SELECT count(*) FROM finance_bank_transactions WHERE company_id=? AND match_status<>'matched') unmatched_bank,\n      (SELECT count(*) FROM expense_ai_proposals WHERE company_id=? AND state='ready') ready_ai_proposals,\n      (SELECT count(*) FROM finance_periods WHERE company_id=? AND state='closing') closing_periods,\n      (SELECT count(*) FROM finance_periods WHERE company_id=? AND state='open' AND end_date<?) expired_open_periods";

const SQL_TODAY_DUE_AMOUNTS: &str = "SELECT kind,currency,SUM(outstanding_minor)::bigint amount_minor FROM finance_invoices\n    WHERE company_id=? AND status IN ('posted','partially_paid') AND outstanding_minor>0\n      AND ((kind='receivable' AND due_date<?) OR (kind='payable' AND due_date<=?))\n    GROUP BY kind,currency ORDER BY kind,currency";

const SQL_TODAY_FIRST_CURRENCY: &str =
    "SELECT base_currency FROM finance_charts WHERE company_id=? ORDER BY created_at LIMIT 1";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_TODAY_UNAVAILABLE",
        "The Finance today read is unavailable.",
    )
}

pub type FinanceTodayReadFuture<'a> =
    Pin<Box<dyn Future<Output = Result<FinanceToday, BusinessError>> + Send + 'a>>;

pub trait FinanceTodayRead: Send + Sync {
    fn today<'a>(
        &'a self,
        company: &'a str,
        as_of: Option<&'a str>,
        can_write: bool,
        can_approve: bool,
        can_pay: bool,
    ) -> FinanceTodayReadFuture<'a>;
}

pub struct PgFinanceTodayRead {
    pool: DatabasePool,
}

impl PgFinanceTodayRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl FinanceTodayRead for PgFinanceTodayRead {
    fn today<'a>(
        &'a self,
        company: &'a str,
        as_of: Option<&'a str>,
        can_write: bool,
        can_approve: bool,
        can_pay: bool,
    ) -> FinanceTodayReadFuture<'a> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        let as_of = as_of.map(str::to_owned);
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let as_of = as_of.clone();
                Box::pin(async move {
                    let today: String = match as_of {
                        Some(day) => day,
                        None => {
                            sqlx::query_scalar(
                                "SELECT (now() AT TIME ZONE 'UTC')::date::text",
                            )
                            .fetch_one(&mut *connection)
                            .await?
                        }
                    };
                    let row = sqlx::query(SQL_TODAY_COUNTERS)
                        .bind(company.as_str())
                        .bind(company.as_str())
                        .bind(today.as_str())
                        .bind(company.as_str())
                        .bind(today.as_str())
                        .bind(company.as_str())
                        .bind(company.as_str())
                        .bind(company.as_str())
                        .bind(company.as_str())
                        .bind(company.as_str())
                        .bind(company.as_str())
                        .bind(company.as_str())
                        .bind(company.as_str())
                        .bind(company.as_str())
                        .bind(today.as_str())
                        .fetch_one(&mut *connection)
                        .await?;
                    let counters = TodayCounters {
                        draft_invoices: row.try_get("draft_invoices")?,
                        overdue_receivables: row.try_get("overdue_receivables")?,
                        due_payables: row.try_get("due_payables")?,
                        draft_journals: row.try_get("draft_journals")?,
                        pending_payments: row.try_get("pending_payments")?,
                        unmatched_bank: row.try_get("unmatched_bank")?,
                        ready_ai_proposals: row.try_get("ready_ai_proposals")?,
                        closing_periods: row.try_get("closing_periods")?,
                        expired_open_periods: row.try_get("expired_open_periods")?,
                    };
                    let due_rows = sqlx::query(SQL_TODAY_DUE_AMOUNTS)
                        .bind(company.as_str())
                        .bind(today.as_str())
                        .bind(today.as_str())
                        .fetch_all(&mut *connection)
                        .await?;
                    let mut due = Vec::with_capacity(due_rows.len());
                    for row in &due_rows {
                        due.push(DueAmount {
                            kind: row.try_get("kind")?,
                            currency: row.try_get("currency")?,
                            amount_minor: row.try_get("amount_minor")?,
                        });
                    }
                    let currency: Option<String> =
                        sqlx::query_scalar(SQL_TODAY_FIRST_CURRENCY)
                            .bind(company.as_str())
                            .fetch_optional(&mut *connection)
                            .await?;
                    Ok(today_of(
                        &counters, &due, currency, can_write, can_approve, can_pay,
                    ))
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FinanceTodayQuery {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub as_of: Option<String>,
}

pub type FinanceTodayHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceTodayHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub query: FinanceTodayQuery,
}

pub trait FinanceTodayHttpBackend: Send + Sync {
    fn today<'a>(
        &'a self,
        request: FinanceTodayHttpRequest<'a>,
    ) -> FinanceTodayHttpFuture<'a, FinanceToday>;
}

pub struct FinanceTodayHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn FinanceTodayHttpBackend>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceTodayOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceTodayHttpState {
    targets: BTreeMap<(String, String), FinanceTodayHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceTodayHttpTarget,
    host: &'a str,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn query_invalid() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_TODAY_QUERY_INVALID",
        "The Finance today read takes an optional asOf date only.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(query_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| query_invalid()))
        .transpose()
}

fn valid_origin(origin: &str, host: &str, policy: FinanceTodayOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceTodayOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
}

fn valid_as_of(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return false;
    }
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    (1..=12).contains(&month) && (1..=31).contains(&day)
}

fn parse_query(raw: Option<&str>) -> Result<FinanceTodayQuery, BusinessError> {
    let mut query = FinanceTodayQuery::default();
    let Some(raw) = raw.filter(|value| !value.is_empty()) else {
        return Ok(query);
    };
    let mut seen = BTreeSet::new();
    for pair in raw.split('&') {
        let (key, value) = pair.split_once('=').ok_or_else(query_invalid)?;
        if key.chars().any(char::is_control)
            || value.chars().any(char::is_control)
            || !seen.insert(key.to_owned())
        {
            return Err(query_invalid());
        }
        match key {
            "asOf" if valid_as_of(value) => query.as_of = Some(value.to_owned()),
            _ => return Err(query_invalid()),
        }
    }
    Ok(query)
}

fn status_code(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status_code(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(body: impl Serialize) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

impl FinanceTodayHttpState {
    pub fn new(targets: Vec<FinanceTodayHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceTodayOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceTodayHttpTarget>,
        policy: FinanceTodayOriginPolicy,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || target.host.contains('/')
                || target.host.contains(':')
                || !valid_origin(&target.origin, &target.host, policy)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "FINANCE_TODAY_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    pub async fn today(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self.today_inner(headers, holding_slug, query_raw).await {
            Ok(data) => bounded(FinanceTodayResponse { data }),
            Err(error) => error_response(error),
        }
    }

    async fn today_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<FinanceToday, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        let query = parse_query(query_raw)?;
        target
            .target
            .backend
            .today(FinanceTodayHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                query,
            })
            .await
    }
}

async fn today_handler(
    State(state): State<Arc<FinanceTodayHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .today(&parts.headers, &slug, parts.uri.query())
        .await
}

pub fn finance_today_http_router(
    targets: Vec<FinanceTodayHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_today_http_router_with_origin_policy(targets, FinanceTodayOriginPolicy::Production)
}

pub fn finance_today_http_router_with_origin_policy(
    targets: Vec<FinanceTodayHttpTarget>,
    policy: FinanceTodayOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceTodayHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/today",
            get(today_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::to_bytes;

    fn sample_counters() -> TodayCounters {
        TodayCounters {
            draft_invoices: 3,
            overdue_receivables: 2,
            due_payables: 4,
            draft_journals: 5,
            pending_payments: 6,
            unmatched_bank: 7,
            ready_ai_proposals: 8,
            closing_periods: 1,
            expired_open_periods: 2,
        }
    }

    #[test]
    fn today_hides_pay_and_write_gated_items_from_read_only() {
        let today = today_of(
            &sample_counters(),
            &[],
            Some("THB".to_owned()),
            false,
            false,
            false,
        );
        let ids: Vec<&str> = today.attention.iter().map(|item| item.id.as_str()).collect();
        assert!(!ids.contains(&"payment-review"));
        assert!(!ids.contains(&"journal-review"));
        assert!(!ids.contains(&"period-close"));
        assert!(!today.can_prepare && !today.can_pay && !today.can_approve);
        assert_eq!(today.total_attention, 3 + 2 + 4 + 7 + 8);
    }

    #[test]
    fn today_groups_due_amounts_per_currency_without_cross_currency_scalar() {
        let due = vec![
            DueAmount {
                kind: "receivable".to_owned(),
                currency: "THB".to_owned(),
                amount_minor: 10_000,
            },
            DueAmount {
                kind: "receivable".to_owned(),
                currency: "USD".to_owned(),
                amount_minor: 20_000,
            },
            DueAmount {
                kind: "payable".to_owned(),
                currency: "THB".to_owned(),
                amount_minor: 5_000,
            },
        ];
        let today = today_of(
            &sample_counters(),
            &due,
            Some("THB".to_owned()),
            true,
            true,
            true,
        );
        let receivable = today
            .attention
            .iter()
            .find(|item| item.id == "receivable-overdue")
            .expect("receivable");
        assert_eq!(receivable.currency, None);
        assert_eq!(receivable.amount_minor, None);
        assert_eq!(receivable.amounts.as_ref().expect("amounts").len(), 2);
        let payable = today
            .attention
            .iter()
            .find(|item| item.id == "payable-due")
            .expect("payable");
        assert_eq!(payable.currency.as_deref(), Some("THB"));
        assert_eq!(payable.amount_minor, Some(5_000));
    }

    #[test]
    fn today_leaves_empty_due_amounts_unlabelled() {
        let today = today_of(
            &sample_counters(),
            &[],
            Some("THB".to_owned()),
            true,
            true,
            true,
        );
        let receivable = today
            .attention
            .iter()
            .find(|item| item.id == "receivable-overdue")
            .expect("receivable");
        assert_eq!(receivable.amounts, Some(Vec::new()));
        assert_eq!(receivable.currency, None);
        assert_eq!(receivable.amount_minor, None);
        assert_eq!(today.total_attention, 3 + 5 + 2 + 4 + 6 + 7 + 8 + 3);
        assert_eq!(today.currency.as_deref(), Some("THB"));
    }

    #[test]
    fn parse_query_accepts_only_optional_as_of() {
        assert!(parse_query(None).is_ok());
        assert!(parse_query(Some("")).is_ok());
        assert_eq!(
            parse_query(Some("asOf=2026-09-30")).expect("asOf").as_of.as_deref(),
            Some("2026-09-30")
        );
        for raw in [
            "asOf=2026-13-01",
            "asOf=2026-09-32",
            "asOf=30-09-2026",
            "asOf=",
            "view=actions",
            "asOf=2026-09-30&asOf=2026-09-30",
        ] {
            let error = parse_query(Some(raw)).unwrap_err();
            assert_eq!(error.code, "FINANCE_TODAY_QUERY_INVALID", "{raw}");
        }
    }

    struct FakeBackend {
        today: FinanceToday,
        error: Option<(FailureKind, &'static str, &'static str)>,
    }

    impl FinanceTodayHttpBackend for FakeBackend {
        fn today<'a>(
            &'a self,
            _request: FinanceTodayHttpRequest<'a>,
        ) -> FinanceTodayHttpFuture<'a, FinanceToday> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => {
                    let today = self.today.clone();
                    Box::pin(async move { Ok(today) })
                }
            }
        }
    }

    fn sample_today() -> FinanceToday {
        FinanceToday {
            can_approve: false,
            can_pay: false,
            can_prepare: true,
            currency: Some("THB".to_owned()),
            total_attention: 2,
            attention: vec![FinanceAttention {
                id: "receivable-overdue".to_owned(),
                label: "Overdue receivables".to_owned(),
                description: "Follow up collection and record the contact evidence".to_owned(),
                count: 2,
                amount_minor: Some(10_000),
                currency: Some("THB".to_owned()),
                amounts: Some(vec![TodayAmount {
                    currency: "THB".to_owned(),
                    amount_minor: 10_000,
                }]),
                href: "finance/invoices?kind=receivable&queue=open".to_owned(),
                tone: "urgent".to_owned(),
            }],
        }
    }

    fn fake_state(backend: FakeBackend) -> FinanceTodayHttpState {
        FinanceTodayHttpState::new(vec![FinanceTodayHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(backend),
        }])
        .unwrap()
    }

    fn headers(host: Option<&str>, origin: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(host) = host {
            headers.insert("host", HeaderValue::from_str(host).unwrap());
        }
        if let Some(origin) = origin {
            headers.insert("origin", HeaderValue::from_str(origin).unwrap());
        }
        headers
    }

    async fn body_text(response: Response) -> (StatusCode, HeaderMap, String) {
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    const GOOD_HOST: Option<&str> = Some("acme.jesadakorn.com");
    const GOOD_ORIGIN: Option<&str> = Some("https://acme.jesadakorn.com");

    #[test]
    fn state_rejects_duplicate_and_misorigined_targets() {
        let target = || FinanceTodayHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(FakeBackend {
                today: sample_today(),
                error: None,
            }),
        };
        assert!(FinanceTodayHttpState::new(vec![target()]).is_ok());
        let duplicate = match FinanceTodayHttpState::new(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(duplicate.code, "FINANCE_TODAY_HTTP_CONFIGURATION_INVALID");
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match FinanceTodayHttpState::new(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(error.code, "FINANCE_TODAY_HTTP_CONFIGURATION_INVALID");
        assert!(finance_today_http_router(vec![target()]).is_ok());
    }

    #[tokio::test]
    async fn success_pins_exact_body_and_no_store_headers() {
        let state = fake_state(FakeBackend {
            today: sample_today(),
            error: None,
        });
        let (status, headers, body) = body_text(
            state
                .today(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":{"canApprove":false,"canPay":false,"canPrepare":true,"currency":"THB","totalAttention":2,"attention":[{"id":"receivable-overdue","label":"Overdue receivables","description":"Follow up collection and record the contact evidence","count":2,"amountMinor":10000,"currency":"THB","amounts":[{"currency":"THB","amountMinor":10000}],"href":"finance/invoices?kind=receivable&queue=open","tone":"urgent"}]}}"#
        );
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
    }

    #[tokio::test]
    async fn transport_errors_pin_exact_status_and_body() {
        let state = fake_state(FakeBackend {
            today: sample_today(),
            error: None,
        });
        let cases: Vec<(HeaderMap, &str, Option<&str>, StatusCode, &str)> = vec![
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "other",
                None,
                StatusCode::NOT_FOUND,
                r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
            ),
            (
                headers(GOOD_HOST, Some("https://evil.example.com")),
                "acme",
                None,
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#,
            ),
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "acme",
                Some("view=team"),
                StatusCode::UNPROCESSABLE_ENTITY,
                r#"{"error":{"code":"FINANCE_TODAY_QUERY_INVALID","message":"The Finance today read takes an optional asOf date only."}}"#,
            ),
        ];
        for (request_headers, slug, query, want_status, want_body) in cases {
            let (status, _headers, body) =
                body_text(state.today(&request_headers, slug, query).await).await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
    }
}
