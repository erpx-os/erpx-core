use erpx_client::wire::{command_key as wire_command_key, escape, valid_command_key};
use erpx_client::Transport;
use serde_json::Value;

use super::{
    Access, FinanceError, HttpFinancePort, access_of_body, context_user_id, data_of, opt_text,
    req_minor, req_text, valid_date,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YearClosing {
    pub id: String,
    pub chart_id: String,
    pub start_date: String,
    pub end_date: String,
    pub period_id: String,
    pub retained_earnings_account_id: String,
    pub profit_minor: i64,
    pub status: String,
    pub journal_id: Option<String>,
    pub reason: String,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YearClosingAccount {
    pub id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YearClosingWorkspace {
    pub closings: Vec<YearClosing>,
    pub accounts: Vec<YearClosingAccount>,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YearClosingPrepareInput {
    pub chart_id: String,
    pub start_date: String,
    pub end_date: String,
    pub period_id: String,
    pub retained_earnings_account_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedYearClosing {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub profit_minor: i64,
    pub source_fingerprint: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedYearClosing {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub profit_minor: i64,
    pub journal_id: Option<String>,
}

pub fn year_action(action: &str) -> Option<&'static str> {
    match action.trim() {
        "post" => Some("post"),
        "reject" => Some("reject"),
        "cancel" => Some("cancel"),
        _ => None,
    }
}

fn year_closing_of(row: &Value) -> Option<YearClosing> {
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "draft" | "posted" | "rejected" | "cancelled"
    ) {
        return None;
    }
    Some(YearClosing {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        chart_id: req_text(row, "chart_id").filter(|value| !value.is_empty())?,
        start_date: req_text(row, "start_date").filter(|value| valid_date(value))?,
        end_date: req_text(row, "end_date").filter(|value| valid_date(value))?,
        period_id: req_text(row, "period_id").filter(|value| !value.is_empty())?,
        retained_earnings_account_id: req_text(row, "retained_earnings_account_id")
            .filter(|value| !value.is_empty())?,
        profit_minor: req_minor(row, "profit_minor")?,
        status,
        journal_id: opt_text(row, "journal_id")?,
        reason: req_text(row, "reason")?,
        prepared_by: req_text(row, "prepared_by").filter(|value| !value.is_empty())?,
        reviewed_by: opt_text(row, "reviewed_by")?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
    })
}

pub(super) fn year_closing_account_of(row: &Value) -> Option<YearClosingAccount> {
    Some(YearClosingAccount {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        code: req_text(row, "code")?,
        name: req_text(row, "name")?,
        category: req_text(row, "category")?,
        status: req_text(row, "status")?,
    })
}

fn year_closing_workspace_of(
    data: &Value,
    chart_id: &str,
    access: Access,
    current_user_id: Option<String>,
) -> Result<YearClosingWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed year closing workspace".into());
    let rows = |key: &str| {
        data.get(key)
            .and_then(Value::as_array)
            .ok_or_else(|| FinanceError::Unavailable(format!("missing year closing {key} list")))
    };
    let closings = rows("closings")?
        .iter()
        .map(|row| year_closing_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<YearClosing>, FinanceError>>()?;
    if closings.iter().any(|item| item.chart_id != chart_id) {
        return Err(malformed());
    }
    let accounts = rows("accounts")?
        .iter()
        .map(|row| year_closing_account_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<YearClosingAccount>, FinanceError>>()?;
    Ok(YearClosingWorkspace {
        closings,
        accounts,
        access,
        current_user_id,
    })
}

fn prepared_year_closing_of(data: &Value) -> Result<PreparedYearClosing, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared year closing".into());
    let prepared = PreparedYearClosing {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        profit_minor: req_minor(data, "profitMinor").ok_or_else(malformed)?,
        source_fingerprint: req_text(data, "sourceFingerprint")
            .filter(|value| value.len() == 64)
            .ok_or_else(malformed)?,
    };
    if prepared.status != "draft" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn decided_year_closing_of(
    data: &Value,
    id: &str,
    action: &'static str,
    expected_version: i64,
) -> Result<DecidedYearClosing, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed year closing decision".into());
    let decided = DecidedYearClosing {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        profit_minor: req_minor(data, "profitMinor").ok_or_else(malformed)?,
        journal_id: opt_text(data, "journalId").ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let (status, posted) = match action {
        "post" => ("posted", true),
        "reject" => ("rejected", false),
        _ => ("cancelled", false),
    };
    if decided.id != id
        || decided.status != status
        || decided.version != wanted
        || decided
            .journal_id
            .as_deref()
            .is_some_and(|value| value.is_empty())
        || posted != decided.journal_id.is_some()
    {
        return Err(malformed());
    }
    Ok(decided)
}

fn year_reason(reason: &str) -> Result<String, String> {
    let trimmed = reason.trim();
    if !(10..=4000).contains(&trimmed.encode_utf16().count()) {
        return Err("Give a reason of at least 10 characters (at most 4,000).".into());
    }
    Ok(trimmed.to_owned())
}

pub fn validate_year_closing_prepare(input: &YearClosingPrepareInput) -> Result<(), String> {
    let bad = || "Review the fiscal closing details.".to_owned();
    if input.chart_id.trim().is_empty()
        || input.period_id.trim().is_empty()
        || input.retained_earnings_account_id.trim().is_empty()
    {
        return Err(bad());
    }
    if !valid_date(input.start_date.trim()) || !valid_date(input.end_date.trim()) {
        return Err(bad());
    }
    if input.end_date.trim() <= input.start_date.trim() {
        return Err("The fiscal closing end date must follow its start date.".into());
    }
    year_reason(&input.reason).map(|_| ()).map_err(|_| bad())
}

pub fn year_closing_prepare_body(input: &YearClosingPrepareInput) -> Result<String, String> {
    validate_year_closing_prepare(input)?;
    Ok(serde_json::json!({
        "chartId": input.chart_id.trim(),
        "startDate": input.start_date.trim(),
        "endDate": input.end_date.trim(),
        "periodId": input.period_id.trim(),
        "retainedEarningsAccountId": input.retained_earnings_account_id.trim(),
        "reason": year_reason(&input.reason)?,
    })
    .to_string())
}

pub fn year_closing_prepare_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-year-closing-prepare", &[nonce]))
}

pub fn validate_year_closing_decision(expected_version: i64, reason: &str) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the fiscal closing, then decide it again.".into());
    }
    year_reason(reason).map(|_| ())
}

pub fn year_closing_decision_body(expected_version: i64, reason: &str) -> Result<String, String> {
    validate_year_closing_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": year_reason(reason)?,
    })
    .to_string())
}

pub fn year_closing_decision_key(action: &str, nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let scope = match year_action(action)? {
        "post" => "finance-year-closing-post",
        "reject" => "finance-year-closing-reject",
        _ => "finance-year-closing-cancel",
    };
    Some(wire_command_key(scope, &[nonce]))
}

impl<T: Transport> HttpFinancePort<T> {
    pub(super) fn year_workspace(&self, chart_id: &str) -> Result<YearClosingWorkspace, FinanceError> {
        let chart_id = chart_id.trim();
        if chart_id.is_empty() {
            return Err(FinanceError::Invalid("chart is required".into()));
        }
        let suffix = format!("/year-closings?chartId={}", escape(chart_id));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        year_closing_workspace_of(
            &data,
            chart_id,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )
    }

    pub(super) fn year_prepare(
        &self,
        input: &YearClosingPrepareInput,
        key: &str,
    ) -> Result<PreparedYearClosing, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = year_closing_prepare_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/year-closings", &body, &extra)?;
        prepared_year_closing_of(&data_of(&reply.body)?)
    }

    pub(super) fn year_decide(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedYearClosing, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("year closing id is required".into()));
        }
        let action = year_action(action)
            .ok_or_else(|| FinanceError::Invalid("unknown year closing action".into()))?;
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body =
            year_closing_decision_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let suffix = format!("/year-closings/{}/{action}", escape(id));
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        decided_year_closing_of(&data_of(&reply.body)?, id, action, expected_version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{FinancePort, Fut, Invoice, InvoicePage, Journal, JournalPage};
    use erpx_client::{Transport, TransportResponse};

    fn data(body: &str) -> Value {
        data_of(body).expect("envelope")
    }

    struct Fake {
        status: u16,
        body: String,
        seen: std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>,
    }

    impl Transport for Fake {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Err("get is not used here".into())
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            let key = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            self.seen
                .lock()
                .expect("lock")
                .push((url.to_owned(), body.to_owned(), key));
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used here".into())
        }
    }

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        use std::task::{Context as TaskContext, Poll, Waker};
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    struct SummaryOnly;

    impl FinancePort for SummaryOnly {
        fn list_invoices<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, InvoicePage> {
            Box::pin(async move {
                Ok(InvoicePage {
                    items: Vec::new(),
                    next_cursor: None,
                    access: Access::none(),
                })
            })
        }

        fn get_invoice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Invoice>> {
            Box::pin(async move {
                Ok(Some(Invoice {
                    id: id.to_owned(),
                    number: "INV-1".into(),
                    counterparty: "Acme".into(),
                    total_minor: 500,
                    currency: "THB".into(),
                    state: "draft".into(),
                    due_date: None,
                    outstanding_minor: None,
                }))
            })
        }

        fn list_journals<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, JournalPage> {
            Box::pin(async move {
                Ok(JournalPage {
                    items: Vec::new(),
                    next_cursor: None,
                    access: Access::none(),
                })
            })
        }

        fn get_journal<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Journal>> {
            Box::pin(async move { Ok(None) })
        }
    }

    fn year_input() -> YearClosingPrepareInput {
        YearClosingPrepareInput {
            chart_id: "chart-1".to_owned(),
            start_date: "2026-04-01".to_owned(),
            end_date: "2027-03-31".to_owned(),
            period_id: "period-1".to_owned(),
            retained_earnings_account_id: "account-1".to_owned(),
            reason: "Close the fiscal year now".to_owned(),
        }
    }

    fn year_workspace_body() -> String {
        serde_json::json!({
            "data": {
                "packages": [],
                "closings": [{
                    "id": "closing-1",
                    "company_id": "company-1",
                    "chart_id": "chart-1",
                    "profile_id": "profile-1",
                    "profile_version": 1,
                    "start_date": "2026-04-01",
                    "end_date": "2027-03-31",
                    "period_id": "period-1",
                    "retained_earnings_account_id": "account-1",
                    "source_revision": 3,
                    "source_fingerprint": "a".repeat(64),
                    "snapshot_json": "{}",
                    "profit_minor": 12500,
                    "status": "draft",
                    "journal_id": null,
                    "reason": "Close the fiscal year now",
                    "prepared_by": "user-1",
                    "reviewed_by": null,
                    "review_reason": null,
                    "reviewed_at": null,
                    "version": 1,
                    "created_at": 10,
                    "updated_at": 10
                }],
                "accounts": [
                    {"id": "account-1", "code": "3200", "name": "Retained earnings", "category": "equity", "status": "active"},
                    {"id": "account-2", "code": "4000", "name": "Revenue", "category": "revenue", "status": "active"}
                ]
            },
            "context": {"role": "accountant", "userId": "user-2", "permissions": ["finance.read", "finance.write", "finance.approve"]}
        })
        .to_string()
    }

    #[test]
    fn year_workspace_parses_rows_and_rejects_malformed() {
        let body = year_workspace_body();
        let workspace = year_closing_workspace_of(
            &data(&body),
            "chart-1",
            access_of_body(&body).expect("access"),
            context_user_id(&body),
        )
        .expect("workspace");
        assert_eq!(workspace.closings.len(), 1);
        assert_eq!(workspace.closings[0].profit_minor, 12500);
        assert_eq!(workspace.closings[0].journal_id, None);
        assert_eq!(workspace.closings[0].prepared_by, "user-1");
        assert_eq!(workspace.accounts.len(), 2);
        assert!(workspace.access.read && workspace.access.write && workspace.access.approve);
        assert_eq!(workspace.current_user_id.as_deref(), Some("user-2"));
        let mut bad = data(&body);
        bad["closings"][0]["status"] = serde_json::json!("bogus");
        assert!(matches!(
            year_closing_workspace_of(&bad, "chart-1", Access::none(), None)
                .expect_err("bad status"),
            FinanceError::Unavailable(_)
        ));
        let mut wrong_chart = data(&body);
        wrong_chart["closings"][0]["chart_id"] = serde_json::json!("chart-2");
        assert!(matches!(
            year_closing_workspace_of(&wrong_chart, "chart-1", Access::none(), None)
                .expect_err("wrong chart"),
            FinanceError::Unavailable(_)
        ));
        let mut missing = data(&body);
        missing.as_object_mut().expect("object").remove("accounts");
        assert!(matches!(
            year_closing_workspace_of(&missing, "chart-1", Access::none(), None)
                .expect_err("missing accounts"),
            FinanceError::Unavailable(_)
        ));
    }

    struct YearGetFake {
        status: u16,
        body: String,
        seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Transport for YearGetFake {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.seen.lock().expect("lock").push(url.to_owned());
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used here".into())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used here".into())
        }
    }

    #[test]
    fn year_workspace_gets_chart_query_and_parses() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            YearGetFake {
                status: 200,
                body: year_workspace_body(),
                seen: seen.clone(),
            },
        );
        let workspace = run(port.get_year_closing_workspace("chart-1")).expect("workspace");
        assert_eq!(workspace.closings.len(), 1);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].ends_with("/finance/year-closings?chartId=chart-1"));
        assert!(matches!(
            run(port.get_year_closing_workspace("  ")).expect_err("empty chart"),
            FinanceError::Invalid(_)
        ));
    }

    #[test]
    fn year_prepare_body_validation_and_key() {
        let input = year_input();
        assert_eq!(
            year_closing_prepare_body(&input).expect("body"),
            r#"{"chartId":"chart-1","endDate":"2027-03-31","periodId":"period-1","reason":"Close the fiscal year now","retainedEarningsAccountId":"account-1","startDate":"2026-04-01"}"#
        );
        let mut short_reason = year_input();
        short_reason.reason = "Too short".to_owned();
        assert!(year_closing_prepare_body(&short_reason).is_err());
        let mut same_range = year_input();
        same_range.end_date = same_range.start_date.clone();
        assert!(year_closing_prepare_body(&same_range).is_err());
        let mut bad_date = year_input();
        bad_date.start_date = "2026-02-30".to_owned();
        assert!(year_closing_prepare_body(&bad_date).is_err());
        let mut no_period = year_input();
        no_period.period_id = String::new();
        assert!(year_closing_prepare_body(&no_period).is_err());
        let key = year_closing_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(valid_command_key(&key));
        assert!(year_closing_prepare_key("short").is_none());
    }

    #[test]
    fn year_decision_body_key_and_action() {
        assert_eq!(
            year_closing_decision_body(1, "  Independent review complete  ").expect("body"),
            r#"{"expectedVersion":1,"reason":"Independent review complete"}"#
        );
        assert!(year_closing_decision_body(0, "Independent review complete").is_err());
        assert!(year_closing_decision_body(1, "Short").is_err());
        let nonce = "0123456789abcdef0123456789abcdef";
        let post = year_closing_decision_key("post", nonce).expect("post key");
        let reject = year_closing_decision_key("reject", nonce).expect("reject key");
        let cancel = year_closing_decision_key("cancel", nonce).expect("cancel key");
        assert_ne!(post, reject);
        assert_ne!(reject, cancel);
        assert!(year_closing_decision_key("bogus", nonce).is_none());
        assert!(year_closing_decision_key("post", "short").is_none());
        assert_eq!(year_action(" post "), Some("post"));
        assert_eq!(year_action("bogus"), None);
    }

    #[test]
    fn year_prepare_posts_body_and_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let body = format!(
            r#"{{"data":{{"id":"closing-1","status":"draft","version":1,"profitMinor":12500,"sourceFingerprint":"{}"}},"context":{{}}}}"#,
            "a".repeat(64)
        );
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body,
                seen: seen.clone(),
            },
        );
        let key = year_closing_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        let prepared = run(port.prepare_year_closing(&year_input(), &key)).expect("prepared");
        assert_eq!(prepared.status, "draft");
        assert_eq!(prepared.profit_minor, 12500);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/year-closings"));
        assert_eq!(calls[0].2, key);
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(sent["chartId"], "chart-1");
        assert_eq!(sent["retainedEarningsAccountId"], "account-1");
    }

    #[test]
    fn year_prepare_rejections_stay_local_and_denied() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 403,
                body: r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"No write permission."}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = year_closing_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(matches!(
            run(port.prepare_year_closing(&year_input(), &key)).expect_err("denied"),
            FinanceError::Forbidden(_)
        ));
        let mut bad = year_input();
        bad.reason = "Short".to_owned();
        assert!(matches!(
            run(port.prepare_year_closing(&bad, &key)).expect_err("invalid stays local"),
            FinanceError::Invalid(_)
        ));
        assert_eq!(seen.lock().expect("lock").len(), 1);
    }

    #[test]
    fn year_decide_posts_each_action_and_rejects_mismatch() {
        for (action, status, journal) in [
            ("post", "posted", r#""journal-1""#),
            ("reject", "rejected", "null"),
            ("cancel", "cancelled", "null"),
        ] {
            let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let port = HttpFinancePort::new(
                "http://bank.test",
                "acme",
                Vec::new(),
                Fake {
                    status: 200,
                    body: format!(
                        r#"{{"data":{{"id":"closing-1","status":"{status}","version":2,"profitMinor":12500,"journalId":{journal}}},"context":{{}}}}"#
                    ),
                    seen: seen.clone(),
                },
            );
            let key =
                year_closing_decision_key(action, "0123456789abcdef0123456789abcdef").expect("key");
            let decided = run(port.decide_year_closing(
                "closing-1",
                action,
                1,
                "Independent review complete",
                &key,
            ))
            .expect("decided");
            assert_eq!(decided.status, status);
            assert_eq!(decided.version, 2);
            let calls = seen.lock().expect("lock");
            assert_eq!(calls.len(), 1);
            assert!(
                calls[0]
                    .0
                    .ends_with(&format!("/finance/year-closings/closing-1/{action}"))
            );
            assert_eq!(calls[0].2, key);
        }
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"closing-1","status":"posted","version":2,"profitMinor":12500,"journalId":null},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key =
            year_closing_decision_key("post", "0123456789abcdef0123456789abcdef").expect("key");
        assert!(matches!(
            run(port.decide_year_closing(
                "closing-1",
                "post",
                1,
                "Independent review complete",
                &key,
            ))
            .expect_err("posted without journal is malformed"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(port.decide_year_closing(
                "closing-1",
                "bogus",
                1,
                "Independent review complete",
                &key,
            ))
            .expect_err("bogus action stays local"),
            FinanceError::Invalid(_)
        ));
        assert_eq!(seen.lock().expect("lock").len(), 1);
    }

    #[test]
    fn year_defaults_unavailable_not_fabricated() {
        let key = year_closing_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(matches!(
            run(SummaryOnly.get_year_closing_workspace("chart-1")).expect_err("default workspace"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.prepare_year_closing(&year_input(), &key))
                .expect_err("default prepare"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.decide_year_closing(
                "closing-1",
                "post",
                1,
                "Independent review complete",
                &key,
            ))
            .expect_err("default decide"),
            FinanceError::Unavailable(_)
        ));
    }
}
