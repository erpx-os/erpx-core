use erpx_client::wire::{command_key as wire_command_key, escape, valid_command_key};
use erpx_client::{ContextIdentity, Transport};
use serde_json::Value;

use super::{
    Access, FinanceError, HttpFinancePort, STALE_SCOPE, access_of_body, context_user_id,
    data_of, opt_text, req_minor, req_text, valid_date,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodRef {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodPage {
    pub items: Vec<PeriodRef>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodClosePeriod {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub close_version: i64,
    pub close_started_by: Option<String>,
    pub closed_by: Option<String>,
    pub reconciliation_hash: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PeriodCloseReadiness {
    pub draft_journals: i64,
    pub draft_invoices: i64,
    pub unmatched_bank: i64,
    pub open_manufacturing: i64,
    pub pending_calculations: i64,
}

impl PeriodCloseReadiness {
    pub fn total(&self) -> i64 {
        self.draft_journals
            + self.draft_invoices
            + self.unmatched_bank
            + self.open_manufacturing
            + self.pending_calculations
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloseReconciliation {
    pub kind: String,
    pub account_id: String,
    pub account_code: String,
    pub account_name: String,
    pub chart_name: String,
    pub currency: String,
    pub ledger_minor: i64,
    pub source_minor: i64,
    pub difference_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodCloseWorkspace {
    pub period: PeriodClosePeriod,
    pub readiness: PeriodCloseReadiness,
    pub pending_tax: i64,
    pub pending_source_tasks: i64,
    pub supplier_bills: i64,
    pub supplier_bank: i64,
    pub refunds: i64,
    pub reconciliations: Vec<CloseReconciliation>,
    pub vat_ready: Option<bool>,
    pub reconciliation_ready: bool,
    pub blockers: i64,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodCloseResult {
    pub id: String,
    pub state: String,
    pub version: i64,
    pub reconciliation_hash: String,
    pub readiness: PeriodCloseReadiness,
    pub reconciliations: Vec<CloseReconciliation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodCreateInput {
    pub name: String,
    pub start_date: String,
    pub end_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedPeriod {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: i64,
}

pub(super) fn period_of(row: &Value) -> Option<PeriodRef> {
    let id = req_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    Some(PeriodRef {
        id,
        name: req_text(row, "name")?,
        start_date: req_text(row, "start_date")?,
        end_date: req_text(row, "end_date")?,
        state: req_text(row, "state")?,
    })
}

pub fn period_action(action: &str) -> Option<&'static str> {
    match action.trim() {
        "begin" => Some("begin"),
        "cancel" => Some("cancel"),
        "close" => Some("close"),
        "reopen" => Some("reopen"),
        _ => None,
    }
}

fn period_close_period_of(row: &Value) -> Option<PeriodClosePeriod> {
    let state = req_text(row, "state")?;
    if !matches!(state.as_str(), "open" | "closing" | "closed") {
        return None;
    }
    Some(PeriodClosePeriod {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        name: req_text(row, "name")?,
        start_date: req_text(row, "start_date").filter(|value| valid_date(value))?,
        end_date: req_text(row, "end_date").filter(|value| valid_date(value))?,
        state,
        close_version: req_minor(row, "close_version").filter(|value| *value >= 0)?,
        close_started_by: opt_text(row, "close_started_by")?,
        closed_by: opt_text(row, "closed_by")?,
        reconciliation_hash: opt_text(row, "reconciliation_hash")?,
    })
}

fn period_readiness_of(data: &Value) -> Option<PeriodCloseReadiness> {
    let count = |key: &str| req_minor(data, key).filter(|value| *value >= 0);
    Some(PeriodCloseReadiness {
        draft_journals: count("draftJournals")?,
        draft_invoices: count("draftInvoices")?,
        unmatched_bank: count("unmatchedBank")?,
        open_manufacturing: count("openManufacturing")?,
        pending_calculations: count("pendingCalculations")?,
    })
}

fn close_reconciliation_of(row: &Value) -> Option<CloseReconciliation> {
    Some(CloseReconciliation {
        kind: req_text(row, "kind").filter(|value| !value.is_empty())?,
        account_id: req_text(row, "accountId").filter(|value| !value.is_empty())?,
        account_code: req_text(row, "accountCode")?,
        account_name: req_text(row, "accountName")?,
        chart_name: req_text(row, "chartName")?,
        currency: req_text(row, "currency")?,
        ledger_minor: req_minor(row, "ledgerMinor")?,
        source_minor: req_minor(row, "sourceMinor")?,
        difference_minor: req_minor(row, "differenceMinor")?,
    })
}

fn close_reconciliations_of(
    data: &Value,
) -> Result<Vec<CloseReconciliation>, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed close reconciliation".into());
    data.get("reconciliations")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?
        .iter()
        .map(|row| close_reconciliation_of(row).ok_or_else(malformed))
        .collect()
}

fn period_close_workspace_of(
    data: &Value,
    id: &str,
    company: Option<&str>,
    access: Access,
    current_user_id: Option<String>,
) -> Result<PeriodCloseWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed period close workspace".into());
    let period_row = data.get("period").ok_or_else(malformed)?;
    let period_company = req_text(period_row, "company_id")
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?;
    if company.is_some_and(|wanted| wanted != period_company) {
        return Err(malformed());
    }
    let period = period_close_period_of(period_row).ok_or_else(malformed)?;
    if period.id != id {
        return Err(malformed());
    }
    let readiness = data
        .get("readiness")
        .and_then(period_readiness_of)
        .ok_or_else(malformed)?;
    let count = |key: &str| {
        req_minor(data, key)
            .filter(|value| *value >= 0)
            .ok_or_else(malformed)
    };
    let pending_tax = count("pendingTax")?;
    let pending_source_tasks = count("pendingSourceTasks")?;
    let vat_ready = match data.get("vat") {
        Some(Value::Null) | None => None,
        Some(row) => Some(
            row.get("ready")
                .and_then(Value::as_bool)
                .ok_or_else(malformed)?,
        ),
    };
    let reconciliation_ready = data
        .get("reconciliationReady")
        .and_then(Value::as_bool)
        .ok_or_else(malformed)?;
    let blockers = count("blockers")?;
    let wanted = readiness.total() + pending_tax + pending_source_tasks + i64::from(!reconciliation_ready);
    if blockers != wanted {
        return Err(malformed());
    }
    Ok(PeriodCloseWorkspace {
        period,
        readiness,
        pending_tax,
        pending_source_tasks,
        supplier_bills: count("supplierBills")?,
        supplier_bank: count("supplierBank")?,
        refunds: count("refunds")?,
        reconciliations: close_reconciliations_of(data)?,
        vat_ready,
        reconciliation_ready,
        blockers,
        access,
        current_user_id,
    })
}

fn period_close_result_of(
    data: &Value,
    id: &str,
    action: &str,
    expected_version: Option<i64>,
) -> Result<PeriodCloseResult, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed period close result".into());
    let result = PeriodCloseResult {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        state: req_text(data, "state").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        reconciliation_hash: req_text(data, "reconciliationHash").ok_or_else(malformed)?,
        readiness: data
            .get("readiness")
            .and_then(period_readiness_of)
            .ok_or_else(malformed)?,
        reconciliations: close_reconciliations_of(data)?,
    };
    let wanted_state = match period_action(action) {
        Some("begin") => "closing",
        Some("close") => "closed",
        Some("cancel" | "reopen") => "open",
        _ => return Err(malformed()),
    };
    let version_ok = match expected_version {
        Some(expected) => expected
            .checked_add(1)
            .is_some_and(|wanted| wanted == result.version),
        None => true,
    };
    if result.id != id || result.state != wanted_state || !version_ok {
        return Err(malformed());
    }
    Ok(result)
}

fn created_period_of(
    data: &Value,
    input: &PeriodCreateInput,
) -> Result<CreatedPeriod, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed created period".into());
    let created = CreatedPeriod {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        name: req_text(data, "name").ok_or_else(malformed)?,
        start_date: req_text(data, "startDate").ok_or_else(malformed)?,
        end_date: req_text(data, "endDate").ok_or_else(malformed)?,
        state: req_text(data, "state").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 0)
            .ok_or_else(malformed)?,
    };
    if created.name != input.name.trim()
        || created.start_date != input.start_date.trim()
        || created.end_date != input.end_date.trim()
        || created.state != "open"
    {
        return Err(malformed());
    }
    Ok(created)
}

pub fn validate_period_create(input: &PeriodCreateInput) -> Result<(), String> {
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err("Use a period name of at most 100 characters.".into());
    }
    if !valid_date(input.start_date.trim()) || !valid_date(input.end_date.trim()) {
        return Err("Use valid start and end dates (YYYY-MM-DD).".into());
    }
    if input.end_date.trim() < input.start_date.trim() {
        return Err("The period end date must not precede its start date.".into());
    }
    Ok(())
}

pub fn period_create_body(input: &PeriodCreateInput) -> Result<String, String> {
    validate_period_create(input)?;
    Ok(serde_json::json!({
        "name": input.name.trim(),
        "startDate": input.start_date.trim(),
        "endDate": input.end_date.trim(),
    })
    .to_string())
}

pub fn period_create_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-period-create", &[nonce]))
}

pub fn validate_period_cancel(expected_version: i64, reason: &str) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the period close, then cancel it again.".into());
    }
    if !(3..=2000).contains(&reason.trim().chars().count()) {
        return Err("Give a cancellation reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn period_cancel_body(expected_version: i64, reason: &str) -> Result<String, String> {
    validate_period_cancel(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn validate_period_proof(expected_version: i64, proof: &str) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the period close, then decide it again.".into());
    }
    let trimmed = proof.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 2000 {
        return Err("Record review evidence of at most 2,000 characters.".into());
    }
    Ok(())
}

pub fn period_proof_body(expected_version: i64, proof: &str) -> Result<String, String> {
    validate_period_proof(expected_version, proof)?;
    Ok(serde_json::json!({
        "proof": proof.trim(),
        "expectedVersion": expected_version,
    })
    .to_string())
}

pub fn period_decision_key(action: &str, nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let scope = match period_action(action)? {
        "begin" => "finance-period-begin",
        "cancel" => "finance-period-cancel",
        "close" => "finance-period-close",
        _ => "finance-period-reopen",
    };
    Some(wire_command_key(scope, &[nonce]))
}

impl<T: Transport> HttpFinancePort<T> {
    pub(super) fn periods_all_page(&self) -> Result<PeriodPage, FinanceError> {
        let reply = self.get("/periods")?;
        let data = data_of(&reply.body)?;
        let rows = data
            .as_array()
            .ok_or_else(|| FinanceError::Unavailable("missing period list".into()))?;
        let items = rows
            .iter()
            .map(|row| {
                period_of(row)
                    .ok_or_else(|| FinanceError::Unavailable("malformed period row".into()))
            })
            .collect::<Result<Vec<PeriodRef>, FinanceError>>()?;
        Ok(PeriodPage {
            items,
            access: access_of_body(&reply.body).unwrap_or_default(),
        })
    }

    pub(super) fn period_close_workspace_load(
        &self,
        id: &str,
    ) -> Result<PeriodCloseWorkspace, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("period id is required".into()));
        }
        let held = self.held_context();
        let company = held.as_ref().map(|held| held.company().to_owned());
        let stamp = ContextIdentity::stamp_with_user(&held, self.context_user.as_deref());
        let suffix = format!("/periods/{}/workspace", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["PERIOD_NOT_FOUND"])? else {
            return Err(FinanceError::NotFound);
        };
        let data = data_of(&reply.body)?;
        let workspace = period_close_workspace_of(
            &data,
            id,
            company.as_deref(),
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )?;
        if self.stamp_live(&stamp) {
            Ok(workspace)
        } else {
            Err(FinanceError::Unavailable(STALE_SCOPE.into()))
        }
    }

    pub(super) fn period_create_call(
        &self,
        input: &PeriodCreateInput,
        key: &str,
    ) -> Result<CreatedPeriod, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = period_create_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/periods", &body, &extra)?;
        created_period_of(&data_of(&reply.body)?, input)
    }

    pub(super) fn period_begin_call(
        &self,
        id: &str,
        key: &str,
    ) -> Result<PeriodCloseResult, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("period id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let suffix = format!("/periods/{}/begin-close", escape(id));
        let reply = self.post(&suffix, "", &extra)?;
        period_close_result_of(&data_of(&reply.body)?, id, "begin", None)
    }

    pub(super) fn period_cancel_call(
        &self,
        id: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<PeriodCloseResult, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("period id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body =
            period_cancel_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let suffix = format!("/periods/{}/cancel-close", escape(id));
        let reply = self.post(&suffix, &body, &extra)?;
        period_close_result_of(
            &data_of(&reply.body)?,
            id,
            "cancel",
            Some(expected_version),
        )
    }

    pub(super) fn period_proof_call(
        &self,
        id: &str,
        proof: &str,
        expected_version: i64,
        key: &str,
        close: bool,
    ) -> Result<PeriodCloseResult, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("period id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body =
            period_proof_body(expected_version, proof).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let suffix = format!(
            "/periods/{}/{}",
            escape(id),
            if close { "close" } else { "reopen" }
        );
        let reply = self.post(&suffix, &body, &extra)?;
        period_close_result_of(
            &data_of(&reply.body)?,
            id,
            if close { "close" } else { "reopen" },
            Some(expected_version),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{FinancePort, Fut, Invoice, InvoicePage, Journal, JournalPage};
    use erpx_client::{Context, Transport, TransportResponse};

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

    struct Switch {
        slot: std::sync::Arc<std::sync::Mutex<Option<Context>>>,
        next: Option<Context>,
        status: u16,
        body: String,
        fail: bool,
    }

    impl Transport for Switch {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            *self.slot.lock().expect("lock") = self.next.clone();
            if self.fail {
                return Err("network down".into());
            }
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
            *self.slot.lock().expect("lock") = self.next.clone();
            if self.fail {
                return Err("network down".into());
            }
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

    fn period_input() -> PeriodCreateInput {
        PeriodCreateInput {
            name: "  April 2026  ".to_owned(),
            start_date: "2026-04-01".to_owned(),
            end_date: "2026-04-30".to_owned(),
        }
    }

    fn period_workspace_body() -> String {
        r#"{"data":{"period":{"id":"period-1","company_id":"company-1","name":"April 2026","start_date":"2026-04-01","end_date":"2026-04-30","state":"closing","close_version":2,"closed_by":null,"closed_at":null,"created_at":1700000000,"close_started_by":"preparer-1","reconciliation_hash":"hash-1"},"readiness":{"draftJournals":0,"draftInvoices":0,"unmatchedBank":0,"openManufacturing":0,"pendingCalculations":0},"pendingTax":1,"pendingSourceTasks":2,"supplierBills":3,"supplierBank":4,"refunds":5,"reconciliations":[{"kind":"bank","accountId":"acct-1","accountCode":"1000","accountName":"Cash","chartName":"Main","currency":"THB","ledgerMinor":500,"sourceMinor":400,"differenceMinor":100,"source":{}}],"vat":{"profileId":"profile-1","chartId":"chart-1","effectiveDate":"2026-01-01","endDate":"2026-04-30","rows":[],"missing":0,"pendingCorrections":0,"ready":true},"reconciliationReady":false,"blockers":4},"context":{"userId":"reviewer-1","role":"accountant","permissions":["finance.read","finance.write","finance.approve"]}}"#
            .to_owned()
    }

    #[test]
    fn period_workspace_parses_rows_and_rejects_malformed() {
        let body = period_workspace_body();
        let parsed = data_of(&body).expect("envelope");
        let workspace = period_close_workspace_of(
            &parsed,
            "period-1",
            Some("company-1"),
            Access::none(),
            Some("reviewer-1".to_owned()),
        )
        .expect("workspace");
        assert_eq!(workspace.period.state, "closing");
        assert_eq!(workspace.period.close_version, 2);
        assert_eq!(workspace.period.close_started_by.as_deref(), Some("preparer-1"));
        assert_eq!(workspace.period.closed_by, None);
        assert_eq!(workspace.pending_tax, 1);
        assert_eq!(workspace.pending_source_tasks, 2);
        assert_eq!(workspace.supplier_bills, 3);
        assert_eq!(workspace.supplier_bank, 4);
        assert_eq!(workspace.refunds, 5);
        assert_eq!(workspace.reconciliations.len(), 1);
        assert_eq!(workspace.reconciliations[0].difference_minor, 100);
        assert_eq!(workspace.vat_ready, Some(true));
        assert!(!workspace.reconciliation_ready);
        assert_eq!(workspace.blockers, 4);
        assert!(
            period_close_workspace_of(&parsed, "period-2", Some("company-1"), Access::none(), None)
                .is_err()
        );
        assert!(
            period_close_workspace_of(&parsed, "period-1", Some("company-2"), Access::none(), None)
                .is_err()
        );
        let mut no_company = parsed.clone();
        no_company["period"]
            .as_object_mut()
            .expect("period object")
            .remove("company_id");
        assert!(
            period_close_workspace_of(&no_company, "period-1", None, Access::none(), None).is_err()
        );
        let mut split = parsed.clone();
        split["blockers"] = Value::from(3);
        assert!(
            period_close_workspace_of(&split, "period-1", Some("company-1"), Access::none(), None)
                .is_err()
        );
        let mut bad_state = parsed.clone();
        bad_state["period"]["state"] = Value::from("archived");
        assert!(
            period_close_workspace_of(&bad_state, "period-1", Some("company-1"), Access::none(), None)
                .is_err()
        );
        let mut negative = parsed.clone();
        negative["readiness"]["draftJournals"] = Value::from(-1);
        assert!(
            period_close_workspace_of(&negative, "period-1", Some("company-1"), Access::none(), None)
                .is_err()
        );
    }

    #[test]
    fn period_bodies_and_validation_mirror_server() {
        assert_eq!(
            period_create_body(&period_input()).expect("create body"),
            r#"{"endDate":"2026-04-30","name":"April 2026","startDate":"2026-04-01"}"#
        );
        assert_eq!(
            period_cancel_body(2, "  Preparation was premature  ").expect("cancel body"),
            r#"{"expectedVersion":2,"reason":"Preparation was premature"}"#
        );
        assert_eq!(
            period_proof_body(2, "  Reviewed ledgers and evidence  ").expect("proof body"),
            r#"{"expectedVersion":2,"proof":"Reviewed ledgers and evidence"}"#
        );
        let mut long_name = period_input();
        long_name.name = "x".repeat(101);
        assert!(validate_period_create(&long_name).is_err());
        let mut blank_name = period_input();
        blank_name.name = "   ".to_owned();
        assert!(validate_period_create(&blank_name).is_err());
        let mut reversed = period_input();
        reversed.end_date = "2026-03-31".to_owned();
        assert!(validate_period_create(&reversed).is_err());
        let mut bad_date = period_input();
        bad_date.start_date = "2026-02-30".to_owned();
        assert!(validate_period_create(&bad_date).is_err());
        assert!(validate_period_cancel(0, "Valid reason here").is_err());
        assert!(validate_period_cancel(1, "  ab ").is_err());
        assert!(validate_period_cancel(1, "\u{1F600}\u{1F600}").is_err());
        assert!(validate_period_cancel(1, "\u{1F600}\u{1F600}\u{1F600}").is_ok());
        assert!(validate_period_proof(1, "   ").is_err());
        assert!(validate_period_proof(1, &"x".repeat(2001)).is_err());
        assert!(validate_period_proof(1, &"x".repeat(2000)).is_ok());
        assert!(validate_period_proof(0, "Evidence recorded").is_err());
    }

    #[test]
    fn period_keys_use_nonce_shape() {
        for action in ["begin", "cancel", "close", "reopen"] {
            let key = period_decision_key(action, "0123456789abcdef0123456789abcdef")
                .expect("decision key");
            assert!(valid_command_key(&key), "{key}");
        }
        let create = period_create_key("0123456789abcdef0123456789abcdef").expect("create key");
        assert!(valid_command_key(&create), "{create}");
        assert!(period_decision_key("bogus", "0123456789abcdef0123456789abcdef").is_none());
        assert!(period_decision_key("close", "short").is_none());
        assert!(period_create_key("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz").is_none());
        assert_eq!(period_action(" close "), Some("close"));
        assert_eq!(period_action("bogus"), None);
    }

    #[test]
    fn period_result_parses_and_rejects_mismatch() {
        let closing = serde_json::json!({
            "id": "period-1",
            "state": "closing",
            "version": 1,
            "reconciliationHash": "hash-1",
            "readiness": {
                "draftJournals": 0,
                "draftInvoices": 0,
                "unmatchedBank": 0,
                "openManufacturing": 0,
                "pendingCalculations": 0
            },
            "reconciliations": []
        });
        let begun = period_close_result_of(&closing, "period-1", "begin", None).expect("begun");
        assert_eq!(begun.state, "closing");
        assert_eq!(begun.version, 1);
        assert!(period_close_result_of(&closing, "period-1", "close", Some(1)).is_err());
        assert!(period_close_result_of(&closing, "period-2", "begin", None).is_err());
        assert!(period_close_result_of(&closing, "period-1", "bogus", None).is_err());
    }

    struct PeriodGetFake {
        status: u16,
        body: String,
        seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Transport for PeriodGetFake {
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
    fn period_workspace_http_gets_workspace_and_parses() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            PeriodGetFake {
                status: 200,
                body: period_workspace_body(),
                seen: seen.clone(),
            },
        );
        let workspace = run(port.get_period_close_workspace("period-1")).expect("workspace");
        assert_eq!(workspace.period.id, "period-1");
        assert!(workspace.access.write && workspace.access.approve);
        assert_eq!(workspace.current_user_id.as_deref(), Some("reviewer-1"));
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].ends_with("/finance/periods/period-1/workspace"));
    }

    #[test]
    fn period_workspace_rejects_wrong_company_and_stale_switch() {
        fn held(company: &str, assignment: &str) -> Context {
            Context::new(company, assignment, 1, 1, Some("bkk".to_owned()), None)
                .expect("context")
        }
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let matching = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            PeriodGetFake {
                status: 200,
                body: period_workspace_body(),
                seen: seen.clone(),
            },
        )
        .with_context(held("company-1", "asg-1"));
        assert_eq!(
            run(matching.get_period_close_workspace("period-1"))
                .expect("matching workspace")
                .period
                .id,
            "period-1"
        );
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let wrong = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            PeriodGetFake {
                status: 200,
                body: period_workspace_body(),
                seen: seen.clone(),
            },
        )
        .with_context(held("company-2", "asg-1"));
        assert!(matches!(
            run(wrong.get_period_close_workspace("period-1")).expect_err("wrong company"),
            FinanceError::Unavailable(_)
        ));
        let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(held("company-1", "asg-a"))));
        let stale = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Switch {
                slot: slot.clone(),
                next: Some(held("company-2", "asg-b")),
                status: 200,
                body: period_workspace_body(),
                fail: false,
            },
        )
        .with_shared_context(slot)
        .with_context_user("u-1");
        assert_eq!(
            run(stale.get_period_close_workspace("period-1")).expect_err("stale workspace"),
            FinanceError::Unavailable(STALE_SCOPE.into())
        );
    }

    #[test]
    fn period_http_create_begin_cancel_close_reopen_shapes() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"period-new","name":"April 2026","startDate":"2026-04-01","endDate":"2026-04-30","state":"open","companyId":"company-1","version":0},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let create_key = period_create_key("0123456789abcdef0123456789abcdef").expect("key");
        let created = run(port.create_period(&period_input(), &create_key)).expect("created");
        assert_eq!(created.state, "open");
        assert_eq!(created.id, "period-new");
        {
            let calls = seen.lock().expect("lock");
            assert_eq!(calls.len(), 1);
            assert!(calls[0].0.ends_with("/finance/periods"));
            assert_eq!(calls[0].2, create_key);
            assert_eq!(
                calls[0].1,
                r#"{"endDate":"2026-04-30","name":"April 2026","startDate":"2026-04-01"}"#
            );
        }
        for (action, state, version) in [
            ("begin", "closing", 1),
            ("cancel", "open", 3),
            ("close", "closed", 3),
            ("reopen", "open", 3),
        ] {
            let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let result_body = format!(
                r#"{{"data":{{"id":"period-1","state":"{state}","version":{version},"reconciliationHash":"hash-1","readiness":{{"draftJournals":0,"draftInvoices":0,"unmatchedBank":0,"openManufacturing":0,"pendingCalculations":0}},"reconciliations":[]}},"context":{{}}}}"#
            );
            let port = HttpFinancePort::new(
                "http://bank.test",
                "acme",
                Vec::new(),
                Fake {
                    status: 200,
                    body: result_body,
                    seen: seen.clone(),
                },
            );
            let key = period_decision_key(action, "0123456789abcdef0123456789abcdef")
                .expect("decision key");
            let decided = match action {
                "begin" => run(port.begin_period_close("period-1", &key)).expect("begun"),
                "cancel" => run(port.cancel_period_close(
                    "period-1",
                    2,
                    "Preparation was premature",
                    &key,
                ))
                .expect("cancelled"),
                "close" => run(port.close_period(
                    "period-1",
                    "Reviewed ledgers and evidence",
                    2,
                    &key,
                ))
                .expect("closed"),
                _ => run(port.reopen_period(
                    "period-1",
                    "Reviewed ledgers and evidence",
                    2,
                    &key,
                ))
                .expect("reopened"),
            };
            assert_eq!(decided.state, state);
            assert_eq!(decided.version, version);
            let suffix = match action {
                "begin" => "/finance/periods/period-1/begin-close",
                "cancel" => "/finance/periods/period-1/cancel-close",
                "close" => "/finance/periods/period-1/close",
                _ => "/finance/periods/period-1/reopen",
            };
            let calls = seen.lock().expect("lock");
            assert_eq!(calls.len(), 1);
            assert!(calls[0].0.ends_with(suffix), "{}", calls[0].0);
            assert_eq!(calls[0].2, key);
            if action == "begin" {
                assert_eq!(calls[0].1, "");
            } else if action == "cancel" {
                assert_eq!(
                    calls[0].1,
                    r#"{"expectedVersion":2,"reason":"Preparation was premature"}"#
                );
            } else {
                assert_eq!(
                    calls[0].1,
                    r#"{"expectedVersion":2,"proof":"Reviewed ledgers and evidence"}"#
                );
            }
        }
    }

    #[test]
    fn period_http_rejects_before_transport_and_denies() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 403,
                body: r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No write permission."}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = period_decision_key("close", "0123456789abcdef0123456789abcdef").expect("key");
        assert!(matches!(
            run(port.close_period("period-1", "  ", 2, &key)).expect_err("blank proof"),
            FinanceError::Invalid(_)
        ));
        assert!(matches!(
            run(port.close_period("period-1", "Reviewed evidence", 2, "bad-key"))
                .expect_err("bad key"),
            FinanceError::Invalid(_)
        ));
        assert!(matches!(
            run(port.cancel_period_close(" ", 2, "Preparation was premature", &key))
                .expect_err("blank id"),
            FinanceError::Invalid(_)
        ));
        assert_eq!(seen.lock().expect("lock").len(), 0);
        assert!(matches!(
            run(port.close_period("period-1", "Reviewed evidence", 2, &key))
                .expect_err("denied"),
            FinanceError::Forbidden(_)
        ));
        assert_eq!(seen.lock().expect("lock").len(), 1);
    }

    #[test]
    fn period_defaults_unavailable_not_fabricated() {
        let key = period_decision_key("begin", "0123456789abcdef0123456789abcdef").expect("key");
        assert!(matches!(
            run(SummaryOnly.list_periods_all()).expect_err("default list"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.get_period_close_workspace("period-1"))
                .expect_err("default workspace"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.create_period(
                &period_input(),
                &period_create_key("0123456789abcdef0123456789abcdef").expect("key")
            ))
            .expect_err("default create"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.begin_period_close("period-1", &key))
                .expect_err("default begin"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.close_period("period-1", "Reviewed evidence", 2, &key))
                .expect_err("default close"),
            FinanceError::Unavailable(_)
        ));
    }
}
