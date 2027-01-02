use erpx_client::wire::{command_key as wire_command_key, escape, valid_command_key};
use erpx_client::{ContextIdentity, Transport};
use serde_json::Value;

use super::{
    Access, ChartRef, FinanceError, HttpFinancePort, STALE_SCOPE, access_of_body, chart_of,
    context_user_id, data_of, invoice_page_context_of, opt_text, req_minor, req_text,
    row_company_scoped, valid_date,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountingProfile {
    pub id: String,
    pub statutory_chart_id: String,
    pub chart_name: String,
    pub base_currency: String,
    pub standard: String,
    pub fiscal_start_month: i64,
    pub effective_date: String,
    pub eligibility_evidence: String,
    pub policy_evidence: String,
    pub tax_basis: String,
    pub inventory_policy: String,
    pub depreciation_policy: String,
    pub status: String,
    pub version: i64,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub review_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountingProfileWorkspace {
    pub profiles: Vec<AccountingProfile>,
    pub charts: Vec<ChartRef>,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountingProfilePrepareInput {
    pub statutory_chart_id: String,
    pub fiscal_start_month: i64,
    pub effective_date: String,
    pub eligibility_evidence: String,
    pub policy_evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedAccountingProfile {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedAccountingProfile {
    pub id: String,
    pub status: String,
    pub version: i64,
}

pub const PROFILE_STANDARD: &str = "TFRS for NPAEs";
pub const PROFILE_TAX_BASIS: &str = "current_tax";
pub const PROFILE_INVENTORY_POLICY: &str = "moving_average";
pub const PROFILE_DEPRECIATION_POLICY: &str = "straight_line";

pub fn profile_action(action: &str) -> Option<&'static str> {
    match action.trim() {
        "approve" => Some("approve"),
        "reject" => Some("reject"),
        _ => None,
    }
}

fn profile_evidence(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if !(10..=4000).contains(&trimmed.encode_utf16().count()) {
        return Err("Give evidence of at least 10 characters (at most 4,000).".into());
    }
    Ok(trimmed.to_owned())
}

pub fn validate_profile_prepare(input: &AccountingProfilePrepareInput) -> Result<(), String> {
    let bad = || "Review the statutory accounting profile details.".to_owned();
    let chart = input.statutory_chart_id.trim();
    if chart.is_empty() || chart.encode_utf16().count() > 128 {
        return Err(bad());
    }
    if !(1..=12).contains(&input.fiscal_start_month) {
        return Err("Choose a fiscal start month from 1 to 12.".into());
    }
    if !valid_date(input.effective_date.trim()) {
        return Err(bad());
    }
    profile_evidence(&input.eligibility_evidence).map_err(|_| bad())?;
    profile_evidence(&input.policy_evidence).map_err(|_| bad())?;
    Ok(())
}

pub fn profile_prepare_body(input: &AccountingProfilePrepareInput) -> Result<String, String> {
    validate_profile_prepare(input)?;
    Ok(serde_json::json!({
        "statutoryChartId": input.statutory_chart_id.trim(),
        "standard": PROFILE_STANDARD,
        "fiscalStartMonth": input.fiscal_start_month,
        "effectiveDate": input.effective_date.trim(),
        "eligibilityEvidence": profile_evidence(&input.eligibility_evidence)?,
        "policyEvidence": profile_evidence(&input.policy_evidence)?,
        "taxBasis": PROFILE_TAX_BASIS,
        "inventoryPolicy": PROFILE_INVENTORY_POLICY,
        "depreciationPolicy": PROFILE_DEPRECIATION_POLICY,
    })
    .to_string())
}

pub fn profile_prepare_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-accounting-profile-prepare", &[nonce]))
}

pub fn validate_profile_decision(expected_version: i64, reason: &str) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the accounting profile, then decide it again.".into());
    }
    profile_evidence(reason).map(|_| ())
}

pub fn profile_decision_body(expected_version: i64, reason: &str) -> Result<String, String> {
    validate_profile_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": profile_evidence(reason)?,
    })
    .to_string())
}

pub fn profile_decision_key(action: &str, nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let scope = match profile_action(action)? {
        "approve" => "finance-accounting-profile-approve",
        _ => "finance-accounting-profile-reject",
    };
    Some(wire_command_key(scope, &[nonce]))
}

fn accounting_profile_of(row: &Value) -> Option<AccountingProfile> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "draft" | "approved" | "rejected") {
        return None;
    }
    let fiscal_start_month = req_minor(row, "fiscal_start_month")?;
    if !(1..=12).contains(&fiscal_start_month) {
        return None;
    }
    let effective_date = req_text(row, "effective_date")?;
    if !valid_date(&effective_date) {
        return None;
    }
    Some(AccountingProfile {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        statutory_chart_id: req_text(row, "statutory_chart_id")
            .filter(|value| !value.is_empty())?,
        chart_name: req_text(row, "chart_name").filter(|value| !value.is_empty())?,
        base_currency: req_text(row, "base_currency").filter(|value| !value.is_empty())?,
        standard: req_text(row, "standard").filter(|value| !value.is_empty())?,
        fiscal_start_month,
        effective_date,
        eligibility_evidence: req_text(row, "eligibility_evidence")
            .filter(|value| !value.is_empty())?,
        policy_evidence: req_text(row, "policy_evidence").filter(|value| !value.is_empty())?,
        tax_basis: req_text(row, "tax_basis").filter(|value| !value.is_empty())?,
        inventory_policy: req_text(row, "inventory_policy").filter(|value| !value.is_empty())?,
        depreciation_policy: req_text(row, "depreciation_policy")
            .filter(|value| !value.is_empty())?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        prepared_by: req_text(row, "prepared_by").filter(|value| !value.is_empty())?,
        reviewed_by: opt_text(row, "reviewed_by")?,
        review_reason: opt_text(row, "review_reason")?,
    })
}

fn prepared_profile_of(data: &Value) -> Result<PreparedAccountingProfile, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared accounting profile".into());
    let prepared = PreparedAccountingProfile {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    if prepared.status != "draft" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn decided_profile_of(
    data: &Value,
    id: &str,
    action: &'static str,
    expected_version: i64,
) -> Result<DecidedAccountingProfile, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed accounting profile decision".into());
    let decided = DecidedAccountingProfile {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let status = match action {
        "approve" => "approved",
        _ => "rejected",
    };
    if decided.id != id || decided.status != status || decided.version != wanted {
        return Err(malformed());
    }
    Ok(decided)
}

impl<T: Transport> HttpFinancePort<T> {
    pub(super) fn profile_workspace_load(&self) -> Result<AccountingProfileWorkspace, FinanceError> {
        let malformed = || FinanceError::Unavailable("malformed accounting profile workspace".into());
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company().to_owned());
        let user = self.context_user.clone();
        let stamp = ContextIdentity::stamp_with_user(&held, user.as_deref());
        let profiles_reply = self.get("/accounting-profiles")?;
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        invoice_page_context_of(&profiles_reply.body, company.as_deref(), user.as_deref())?;
        let profiles_data = data_of(&profiles_reply.body)?;
        let profile_rows = profiles_data
            .as_array()
            .ok_or_else(|| FinanceError::Unavailable("missing accounting profile list".into()))?;
        for row in profile_rows {
            row_company_scoped(row, company.as_deref(), "accounting profile row")?;
        }
        let profiles = profile_rows
            .iter()
            .map(|row| accounting_profile_of(row).ok_or_else(malformed))
            .collect::<Result<Vec<AccountingProfile>, FinanceError>>()?;
        let charts_reply = self.get("/charts")?;
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        invoice_page_context_of(&charts_reply.body, company.as_deref(), user.as_deref())?;
        let charts_data = data_of(&charts_reply.body)?;
        let chart_rows = charts_data
            .as_array()
            .ok_or_else(|| FinanceError::Unavailable("missing chart list".into()))?;
        let mut charts = Vec::new();
        for row in chart_rows {
            let chart = chart_of(row).ok_or_else(malformed)?;
            if chart.status == "active" {
                charts.push(chart);
            }
        }
        Ok(AccountingProfileWorkspace {
            profiles,
            charts,
            access: access_of_body(&profiles_reply.body)
                .or_else(|| access_of_body(&charts_reply.body))
                .unwrap_or_default(),
            current_user_id: context_user_id(&profiles_reply.body)
                .or_else(|| context_user_id(&charts_reply.body)),
        })
    }

    pub(super) fn profile_prepare_call(
        &self,
        input: &AccountingProfilePrepareInput,
        key: &str,
    ) -> Result<PreparedAccountingProfile, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = profile_prepare_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/accounting-profiles", &body, &extra)?;
        prepared_profile_of(&data_of(&reply.body)?)
    }

    pub(super) fn profile_decide_call(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedAccountingProfile, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("accounting profile id is required".into()));
        }
        let action = profile_action(action)
            .ok_or_else(|| FinanceError::Invalid("unknown accounting profile action".into()))?;
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = profile_decision_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let suffix = format!("/accounting-profiles/{}/{action}", escape(id));
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        decided_profile_of(&data_of(&reply.body)?, id, action, expected_version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{FinancePort, Fut, Invoice, InvoicePage, Journal, JournalPage};
    use erpx_client::{Context, Transport, TransportResponse};

    fn profile_input() -> AccountingProfilePrepareInput {
        AccountingProfilePrepareInput {
            statutory_chart_id: "chart-1".to_owned(),
            fiscal_start_month: 1,
            effective_date: "2026-01-01".to_owned(),
            eligibility_evidence: "Thai NPAEs eligibility confirmed".to_owned(),
            policy_evidence: "Company accounting policies approved.".to_owned(),
        }
    }

    fn profile_row_body() -> String {
        r#"{"id":"profile-1","company_id":"company-1","statutory_chart_id":"chart-1","chart_name":"Main ledger","base_currency":"THB","standard":"TFRS for NPAEs","fiscal_start_month":1,"effective_date":"2026-01-01","eligibility_evidence":"Thai NPAEs eligibility confirmed","policy_evidence":"Company accounting policies approved.","tax_basis":"current_tax","inventory_policy":"moving_average","depreciation_policy":"straight_line","status":"draft","version":1,"prepared_by":"preparer-1","reviewed_by":null,"review_reason":null,"created_at":1700000000,"reviewed_at":null}"#.to_owned()
    }

    struct ProfileGetFake {
        profiles: String,
        charts: String,
        seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Transport for ProfileGetFake {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.seen.lock().expect("lock").push(url.to_owned());
            let body = if url.ends_with("/finance/accounting-profiles") {
                self.profiles.clone()
            } else {
                self.charts.clone()
            };
            Ok(TransportResponse { status: 200, body })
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

    #[test]
    fn profile_workspace_gets_profiles_and_charts_and_parses() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let profiles = format!(
            r#"{{"data":[{}],"context":{{"userId":"reviewer-1","role":"accountant","permissions":["finance.read","finance.write","finance.approve"]}}}}"#,
            profile_row_body()
        );
        let charts = r#"{"data":[{"id":"chart-1","name":"Main ledger","base_currency":"THB","status":"active"},{"id":"chart-2","name":"Old ledger","base_currency":"THB","status":"archived"}]}"#.to_owned();
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            ProfileGetFake {
                profiles,
                charts,
                seen: seen.clone(),
            },
        );
        let workspace = run(port.get_accounting_profile_workspace()).expect("workspace");
        assert_eq!(workspace.profiles.len(), 1);
        assert_eq!(workspace.profiles[0].chart_name, "Main ledger");
        assert_eq!(workspace.profiles[0].prepared_by, "preparer-1");
        assert_eq!(workspace.charts.len(), 1);
        assert_eq!(workspace.current_user_id.as_deref(), Some("reviewer-1"));
        assert!(workspace.access.write && workspace.access.approve);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 2);
        assert!(calls[0].ends_with("/finance/accounting-profiles"));
        assert!(calls[1].ends_with("/finance/charts"));
    }

    #[test]
    fn profile_workspace_rejects_malformed_rows() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let bad = profile_row_body().replace(r#""fiscal_start_month":1"#, r#""fiscal_start_month":13"#);
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            ProfileGetFake {
                profiles: format!(r#"{{"data":[{bad}]}}"#),
                charts: r#"{"data":[]}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        assert!(matches!(
            run(port.get_accounting_profile_workspace()).expect_err("malformed month"),
            FinanceError::Unavailable(_)
        ));
    }

    #[test]
    fn profile_workspace_rejects_foreign_company_user_and_row_replies() {
        let stale = FinanceError::Unavailable(STALE_SCOPE.into());
        let charts = r#"{"data":[{"id":"chart-1","name":"Main ledger","base_currency":"THB","status":"active"}]}"#.to_owned();
        let held = || {
            Context::new("company-1", "asg-1", 1, 1, None, None).expect("context")
        };
        let foreign_company = format!(
            r#"{{"data":[{}],"context":{{"companyId":"co-b","userId":"reviewer-1","permissions":["finance.read"]}}}}"#,
            profile_row_body()
        );
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            ProfileGetFake {
                profiles: foreign_company,
                charts: charts.clone(),
                seen: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            },
        )
        .with_context(held())
        .with_context_user("reviewer-1");
        assert_eq!(
            run(port.get_accounting_profile_workspace()).expect_err("foreign company envelope"),
            stale
        );
        let foreign_user = format!(
            r#"{{"data":[{}],"context":{{"companyId":"company-1","userId":"u-2","permissions":["finance.read"]}}}}"#,
            profile_row_body()
        );
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            ProfileGetFake {
                profiles: foreign_user,
                charts: charts.clone(),
                seen: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            },
        )
        .with_context(held())
        .with_context_user("u-1");
        assert_eq!(
            run(port.get_accounting_profile_workspace()).expect_err("foreign user envelope"),
            stale
        );
        let foreign_row = profile_row_body().replace(
            r#""company_id":"company-1""#,
            r#""company_id":"co-b""#,
        );
        let matched_envelope = format!(
            r#"{{"data":[{foreign_row}],"context":{{"companyId":"company-1","userId":"reviewer-1","permissions":["finance.read"]}}}}"#
        );
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            ProfileGetFake {
                profiles: matched_envelope,
                charts,
                seen: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            },
        )
        .with_context(held())
        .with_context_user("reviewer-1");
        assert_eq!(
            run(port.get_accounting_profile_workspace()).expect_err("foreign profile row"),
            stale
        );
    }

    #[test]
    fn profile_prepare_body_validation_and_key() {
        let input = profile_input();
        assert_eq!(
            profile_prepare_body(&input).expect("body"),
            r#"{"depreciationPolicy":"straight_line","effectiveDate":"2026-01-01","eligibilityEvidence":"Thai NPAEs eligibility confirmed","fiscalStartMonth":1,"inventoryPolicy":"moving_average","policyEvidence":"Company accounting policies approved.","standard":"TFRS for NPAEs","statutoryChartId":"chart-1","taxBasis":"current_tax"}"#
        );
        let mut bad_month = profile_input();
        bad_month.fiscal_start_month = 13;
        assert!(profile_prepare_body(&bad_month).is_err());
        let mut bad_date = profile_input();
        bad_date.effective_date = "2026-02-30".to_owned();
        assert!(profile_prepare_body(&bad_date).is_err());
        let mut short_evidence = profile_input();
        short_evidence.eligibility_evidence = "Short".to_owned();
        assert!(profile_prepare_body(&short_evidence).is_err());
        let mut no_chart = profile_input();
        no_chart.statutory_chart_id = String::new();
        assert!(profile_prepare_body(&no_chart).is_err());
        let key = profile_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(valid_command_key(&key));
        assert!(profile_prepare_key("short").is_none());
    }

    #[test]
    fn profile_decision_body_key_and_action() {
        assert_eq!(
            profile_decision_body(1, "  Independent review complete  ").expect("body"),
            r#"{"expectedVersion":1,"reason":"Independent review complete"}"#
        );
        assert!(profile_decision_body(0, "Independent review complete").is_err());
        assert!(profile_decision_body(1, "Short").is_err());
        let nonce = "0123456789abcdef0123456789abcdef";
        let approve = profile_decision_key("approve", nonce).expect("approve key");
        let reject = profile_decision_key("reject", nonce).expect("reject key");
        assert_ne!(approve, reject);
        assert!(profile_decision_key("bogus", nonce).is_none());
        assert!(profile_decision_key("approve", "short").is_none());
        assert_eq!(profile_action(" approve "), Some("approve"));
        assert_eq!(profile_action("post"), None);
    }

    #[test]
    fn profile_prepare_posts_body_and_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"accounting-profile-key-1","status":"draft","version":1},"context":{}}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        let key = profile_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        let prepared = run(port.prepare_accounting_profile(&profile_input(), &key)).expect("prepared");
        assert_eq!(prepared.status, "draft");
        assert_eq!(prepared.version, 1);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/accounting-profiles"));
        assert_eq!(calls[0].2, key);
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(sent["statutoryChartId"], "chart-1");
        assert_eq!(sent["standard"], "TFRS for NPAEs");
        assert_eq!(sent["taxBasis"], "current_tax");
        assert_eq!(sent["inventoryPolicy"], "moving_average");
        assert_eq!(sent["depreciationPolicy"], "straight_line");
    }

    #[test]
    fn profile_prepare_rejections_stay_local_and_denied() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 403,
                body: r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No write permission."}}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        let key = profile_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(matches!(
            run(port.prepare_accounting_profile(&profile_input(), &key)).expect_err("denied"),
            FinanceError::Forbidden(_)
        ));
        let mut bad = profile_input();
        bad.policy_evidence = "Short".to_owned();
        assert!(matches!(
            run(port.prepare_accounting_profile(&bad, &key)).expect_err("invalid stays local"),
            FinanceError::Invalid(_)
        ));
        assert_eq!(seen.lock().expect("lock").len(), 1);
    }

    #[test]
    fn profile_decide_posts_each_action_and_rejects_mismatch() {
        for (action, status) in [("approve", "approved"), ("reject", "rejected")] {
            let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let port = HttpFinancePort::new(
                "http://bank.test",
                "acme",
                Vec::new(),
                Fake {
                    status: 200,
                    body: format!(
                        r#"{{"data":{{"id":"profile-1","status":"{status}","version":2}},"context":{{}}}}"#
                    ),
                    seen: seen.clone(),
                },
            );
            let key = profile_decision_key(action, "0123456789abcdef0123456789abcdef").expect("key");
            let decided = run(port.decide_accounting_profile(
                "profile-1",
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
            assert!(calls[0]
                .0
                .ends_with(&format!("/finance/accounting-profiles/profile-1/{action}")));
            assert_eq!(calls[0].2, key);
        }
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"profile-1","status":"approved","version":3},"context":{}}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        let key = profile_decision_key("approve", "0123456789abcdef0123456789abcdef").expect("key");
        assert!(matches!(
            run(port.decide_accounting_profile(
                "profile-1",
                "approve",
                1,
                "Independent review complete",
                &key,
            ))
            .expect_err("wrong version is malformed"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(port.decide_accounting_profile(
                "profile-1",
                "post",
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
    fn profile_defaults_unavailable_not_fabricated() {
        let key = profile_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(matches!(
            run(SummaryOnly.get_accounting_profile_workspace()).expect_err("default workspace"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.prepare_accounting_profile(&profile_input(), &key))
                .expect_err("default prepare"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.decide_accounting_profile(
                "profile-1",
                "approve",
                1,
                "Independent review complete",
                &key,
            ))
            .expect_err("default decide"),
            FinanceError::Unavailable(_)
        ));
    }
}
