use erpx_client::wire::{command_key as wire_command_key, escape, valid_command_key};
use erpx_client::{ContextIdentity, Transport};
use serde_json::Value;

use super::periods::period_of;
use super::{
    Access, FinanceError, HttpFinancePort, PeriodRef, STALE_SCOPE, access_of_body,
    context_user_id, data_of, opt_text, req_minor, req_text, rows_of,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalcRun {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub version: i64,
    pub currency: String,
    pub currency_scale: i64,
    pub policy_id: Option<String>,
    pub policy_version: i64,
    pub period_id: Option<String>,
    pub source_hash: String,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub approved_by: Option<String>,
    pub journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalcCount {
    pub kind: String,
    pub status: String,
    pub count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalcLabel {
    pub kind: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalcEvent {
    pub id: String,
    pub run_id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub result_hash: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineWorkspace {
    pub runs: Vec<CalcRun>,
    pub counts: Vec<CalcCount>,
    pub periods: Vec<PeriodRef>,
    pub labels: Vec<CalcLabel>,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalcDetail {
    pub run: CalcRun,
    pub input: String,
    pub result: String,
    pub explanation: String,
    pub engine: Option<String>,
    pub events: Vec<CalcEvent>,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedCalc {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalculationCreateInput {
    pub kind: String,
    pub currency: String,
    pub currency_scale: i64,
    pub period_id: Option<String>,
    pub policy_version: i64,
    pub input_json: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedCalc {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub version: i64,
    pub source_hash: String,
    pub result_json: String,
}

pub fn calc_action(action: &str) -> Option<&'static str> {
    match action.trim() {
        "review" => Some("review"),
        "approve" => Some("approve"),
        "reject" => Some("reject"),
        _ => None,
    }
}

fn calc_kind_ok(kind: &str) -> bool {
    matches!(
        kind,
        "allocation"
            | "cash_flow"
            | "consolidation"
            | "thai_statutory"
            | "manufacturing_cost"
            | "reconciliation"
    )
}

fn calc_run_of(row: &Value) -> Option<CalcRun> {
    let kind = req_text(row, "kind")?;
    if !calc_kind_ok(&kind) {
        return None;
    }
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "prepared" | "reviewed" | "approved" | "stale" | "posted" | "published" | "rejected"
    ) {
        return None;
    }
    Some(CalcRun {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        kind,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        currency: req_text(row, "currency").filter(|value| !value.is_empty())?,
        currency_scale: req_minor(row, "currency_scale").filter(|value| (0..=12).contains(value))?,
        policy_id: opt_text(row, "policy_id")?,
        policy_version: req_minor(row, "policy_version").filter(|value| *value >= 1)?,
        period_id: opt_text(row, "period_id")?,
        source_hash: req_text(row, "source_hash")?,
        prepared_by: req_text(row, "prepared_by").filter(|value| !value.is_empty())?,
        reviewed_by: opt_text(row, "reviewed_by")?,
        approved_by: opt_text(row, "approved_by")?,
        journal_id: opt_text(row, "journal_id")?,
    })
}

fn calc_count_of(row: &Value) -> Option<CalcCount> {
    let kind = req_text(row, "kind")?;
    if !calc_kind_ok(&kind) {
        return None;
    }
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "prepared" | "reviewed" | "approved" | "stale" | "posted" | "published" | "rejected"
    ) {
        return None;
    }
    Some(CalcCount {
        kind,
        status,
        count: req_minor(row, "count").filter(|value| *value >= 1)?,
    })
}

fn calc_labels_of(data: &Value) -> Option<Vec<CalcLabel>> {
    let object = data.get("labels")?.as_object()?;
    let mut labels = Vec::with_capacity(object.len());
    for (kind, value) in object {
        if !calc_kind_ok(kind) {
            return None;
        }
        let label = value.as_str().filter(|item| !item.is_empty())?;
        labels.push(CalcLabel {
            kind: kind.clone(),
            label: label.to_owned(),
        });
    }
    labels.sort_by(|left, right| left.kind.cmp(&right.kind));
    if labels.len() != 6 {
        return None;
    }
    Some(labels)
}

fn engine_workspace_of(
    data: &Value,
    access: Access,
    current_user_id: Option<String>,
) -> Result<EngineWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed engine workspace".into());
    let runs = rows_of(data, "runs", "calculation run")?
        .iter()
        .map(|row| calc_run_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<CalcRun>, FinanceError>>()?;
    let counts = rows_of(data, "counts", "calculation count")?
        .iter()
        .map(|row| calc_count_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<CalcCount>, FinanceError>>()?;
    let periods = rows_of(data, "periods", "period")?
        .iter()
        .map(|row| period_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<PeriodRef>, FinanceError>>()?;
    let labels = calc_labels_of(data).ok_or_else(malformed)?;
    Ok(EngineWorkspace {
        runs,
        counts,
        periods,
        labels,
        access,
        current_user_id,
    })
}

fn calc_event_of(row: &Value) -> Option<CalcEvent> {
    Some(CalcEvent {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        run_id: req_text(row, "run_id").filter(|value| !value.is_empty())?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        action: req_text(row, "action").filter(|value| !value.is_empty())?,
        actor_id: req_text(row, "actor_id").filter(|value| !value.is_empty())?,
        reason: req_text(row, "reason")?,
        result_hash: req_text(row, "result_hash")?,
        created_at: req_minor(row, "created_at")?,
    })
}

fn calc_detail_of(
    data: &Value,
    id: &str,
    company: Option<&str>,
    access: Access,
    current_user_id: Option<String>,
) -> Result<CalcDetail, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed calculation run detail".into());
    let run = calc_run_of(data).ok_or_else(malformed)?;
    if run.id != id {
        return Err(malformed());
    }
    let owner = req_text(data, "company_id")
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?;
    if company.is_some_and(|wanted| wanted != owner.as_str()) {
        return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
    }
    let text_of = |key: &str| {
        data.get(key)
            .filter(|value| !matches!(value, Value::Null))
            .map(Value::to_string)
            .ok_or_else(malformed)
    };
    let input = text_of("input")?;
    let result = text_of("result")?;
    let explanation_value = data.get("explanation").cloned().ok_or_else(malformed)?;
    if matches!(explanation_value, Value::Null) {
        return Err(malformed());
    }
    let engine = explanation_value
        .get("engine")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let mut events = Vec::new();
    for row in rows_of(data, "events", "calculation event")? {
        let event = calc_event_of(row).ok_or_else(malformed)?;
        if event.run_id != id || events.iter().any(|seen: &CalcEvent| seen.id == event.id) {
            return Err(malformed());
        }
        events.push(event);
    }
    Ok(CalcDetail {
        run,
        input,
        result,
        explanation: explanation_value.to_string(),
        engine,
        events,
        access,
        current_user_id,
    })
}

fn decided_calc_of(
    data: &Value,
    id: &str,
    action: &str,
    expected_version: i64,
) -> Result<DecidedCalc, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed calculation decision".into());
    let decided = DecidedCalc {
        id: req_text(data, "id").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version").filter(|value| *value >= 1).ok_or_else(malformed)?,
    };
    let wanted_status = match calc_action(action) {
        Some("review") => "reviewed",
        Some("approve") => "approved",
        Some("reject") => "rejected",
        _ => return Err(malformed()),
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if decided.id != id || decided.status != wanted_status || decided.version != wanted {
        return Err(malformed());
    }
    Ok(decided)
}

pub fn validate_calc_decision(expected_version: i64, reason: &str) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the calculation run, then decide it again.".into());
    }
    if !(3..=1000).contains(&reason.trim().chars().count()) {
        return Err("Give a decision reason of at least 3 characters (at most 1,000).".into());
    }
    Ok(())
}

pub fn calc_decision_body(expected_version: i64, reason: &str) -> Result<String, String> {
    validate_calc_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn calc_decision_key(action: &str, nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let scope = match calc_action(action)? {
        "review" => "finance-calculation-review",
        "approve" => "finance-calculation-approve",
        _ => "finance-calculation-reject",
    };
    Some(wire_command_key(scope, &[nonce]))
}

fn calc_dec_text<'a>(object: &'a Value, key: &str) -> Option<&'a str> {
    object.get(key).and_then(Value::as_str)
}

fn calc_valid_decimal(value: &str, nonnegative: bool) -> bool {
    if nonnegative && value.starts_with('-') {
        return false;
    }
    let digits = value.strip_prefix('-').unwrap_or(value);
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (digits, None),
    };
    !whole.is_empty()
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && match fraction {
            Some(fraction) => {
                !fraction.is_empty() && fraction.bytes().all(|byte| byte.is_ascii_digit())
            }
            None => true,
        }
}

fn calc_valid_quantity(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn calc_dec_req(object: &Value, key: &str, nonnegative: bool) -> bool {
    calc_dec_text(object, key).is_some_and(|value| calc_valid_decimal(value, nonnegative))
}

fn calc_dec_opt(object: &Value, key: &str, nonnegative: bool) -> bool {
    match object.get(key) {
        None | Some(Value::Null) => true,
        Some(Value::String(value)) => calc_valid_decimal(value, nonnegative),
        Some(_) => false,
    }
}

fn calc_qty_req(object: &Value, key: &str) -> bool {
    calc_dec_text(object, key).is_some_and(calc_valid_quantity)
}

fn calc_bps_req(object: &Value, key: &str) -> bool {
    object
        .get(key)
        .and_then(Value::as_i64)
        .is_some_and(|value| (0..=10_000).contains(&value))
}

pub fn validate_calc_create(input: &CalculationCreateInput) -> Result<(), String> {
    let bad = || "Review the calculation run details.".to_owned();
    let kind = input.kind.trim();
    if !calc_kind_ok(kind) {
        return Err(bad());
    }
    if input.currency.trim().encode_utf16().count() != 3 {
        return Err(bad());
    }
    if !(0..=12).contains(&input.currency_scale) {
        return Err(bad());
    }
    if input.policy_version < 1 {
        return Err(bad());
    }
    let parsed: Value = serde_json::from_str(&input.input_json).map_err(|_| bad())?;
    if !parsed.is_object() {
        return Err(bad());
    }
    let object = &parsed;
    let valid = match kind {
        "allocation" => {
            calc_dec_req(object, "total", false)
                && object
                    .get("weights")
                    .and_then(Value::as_array)
                    .is_some_and(|rows| {
                        !rows.is_empty()
                            && rows.iter().all(|row| {
                                calc_dec_text(row, "key")
                                    .is_some_and(|value| !value.is_empty())
                                    && calc_dec_text(row, "weight")
                                        .is_some_and(|value| calc_valid_decimal(value, true))
                            })
                    })
        }
        "cash_flow" => [
            "openingCash",
            "closingCash",
            "profit",
            "nonCashAdjustments",
            "workingCapitalChange",
            "investing",
            "financing",
            "fxEffect",
        ]
        .iter()
        .all(|key| calc_dec_req(object, key, false)),
        "consolidation" => {
            calc_dec_req(object, "consideration", false)
                && calc_dec_req(object, "fairValueNetAssets", false)
                && calc_bps_req(object, "parentBps")
                && calc_bps_req(object, "associateBps")
                && [
                    "previousInterest",
                    "nciFairValue",
                    "openingNci",
                    "subsidiaryProfit",
                    "subsidiaryOci",
                    "subsidiaryDividends",
                    "nciOwnershipChange",
                    "associateOpening",
                    "associateProfit",
                    "associateOci",
                    "associateDividends",
                    "associateImpairment",
                ]
                .iter()
                .all(|key| calc_dec_opt(object, key, false))
        }
        "thai_statutory" => {
            calc_dec_req(object, "outputVat", true)
                && calc_dec_req(object, "inputVat", true)
                && [
                    "disallowedInputVat",
                    "priorCredit",
                    "pnd3Withholding",
                    "pnd53Withholding",
                    "pp36Vat",
                    "pnd54Withholding",
                ]
                .iter()
                .all(|key| calc_dec_opt(object, key, true))
        }
        "manufacturing_cost" => {
            calc_qty_req(object, "openingQuantityMilli")
                && calc_dec_req(object, "openingValue", true)
                && calc_dec_req(object, "labor", true)
                && calc_dec_req(object, "overhead", true)
                && calc_dec_req(object, "abnormalScrapCost", true)
                && calc_qty_req(object, "outputQuantityMilli")
                && ["receipts", "issues"].iter().all(|key| match object.get(*key) {
                    None | Some(Value::Null) => true,
                    Some(Value::Array(rows)) => rows.iter().all(|row| {
                        calc_dec_text(row, "quantityMilli")
                            .is_some_and(calc_valid_quantity)
                            && (*key == "issues"
                                || calc_dec_text(row, "value")
                                    .is_some_and(|value| calc_valid_decimal(value, true)))
                    }),
                    Some(_) => false,
                })
        }
        "reconciliation" => {
            calc_dec_req(object, "bankAmount", false)
                && object
                    .get("allocations")
                    .and_then(Value::as_array)
                    .is_some_and(|rows| {
                        !rows.is_empty()
                            && rows.iter().all(|row| {
                                calc_dec_text(row, "reference")
                                    .is_some_and(|value| !value.is_empty())
                                    && calc_dec_text(row, "amount")
                                        .is_some_and(|value| calc_valid_decimal(value, false))
                            })
                    })
        }
        _ => false,
    };
    if !valid {
        return Err(bad());
    }
    Ok(())
}

pub fn calc_create_body(input: &CalculationCreateInput) -> Result<String, String> {
    validate_calc_create(input)?;
    let parsed: Value = serde_json::from_str(&input.input_json)
        .map_err(|_| "Review the calculation run details.".to_owned())?;
    let period_id = input
        .period_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    Ok(serde_json::json!({
        "kind": input.kind.trim(),
        "currency": input.currency.trim().to_uppercase(),
        "currencyScale": input.currency_scale,
        "periodId": period_id,
        "policyVersion": input.policy_version,
        "input": parsed,
    })
    .to_string())
}

pub fn calc_create_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-calculation-create", &[nonce]))
}

fn created_calc_of(
    data: &Value,
    input: &CalculationCreateInput,
) -> Result<CreatedCalc, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed created calculation run".into());
    let created = CreatedCalc {
        id: req_text(data, "id").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        kind: req_text(data, "kind").ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version").filter(|value| *value >= 1).ok_or_else(malformed)?,
        source_hash: req_text(data, "sourceHash")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        result_json: data
            .get("result")
            .filter(|value| !matches!(value, Value::Null))
            .map(Value::to_string)
            .ok_or_else(malformed)?,
    };
    if created.kind != input.kind.trim() || created.status != "prepared" || created.version != 1 {
        return Err(malformed());
    }
    Ok(created)
}

impl<T: Transport> HttpFinancePort<T> {
    pub(super) fn engine_workspace_load(&self) -> Result<EngineWorkspace, FinanceError> {
        let reply = self.get("/engines")?;
        let data = data_of(&reply.body)?;
        engine_workspace_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )
    }

    pub(super) fn calc_detail_load(&self, id: &str) -> Result<Option<CalcDetail>, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("calculation run id is required".into()));
        }
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company().to_owned());
        let stamp = ContextIdentity::stamp_with_user(&held, self.context_user.as_deref());
        let suffix = format!("/calculation-runs/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["CALCULATION_NOT_FOUND"])? else {
            return Ok(None);
        };
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        let data = data_of(&reply.body)?;
        Ok(Some(calc_detail_of(
            &data,
            id,
            company.as_deref(),
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )?))
    }

    pub(super) fn calc_decide_call(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedCalc, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("calculation run id is required".into()));
        }
        let action = calc_action(action)
            .ok_or_else(|| FinanceError::Invalid("unknown calculation action".into()))?;
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body =
            calc_decision_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let suffix = format!("/calculation-runs/{}/{action}", escape(id));
        let reply = self.post(&suffix, &body, &extra)?;
        decided_calc_of(&data_of(&reply.body)?, id, action, expected_version)
    }

    pub(super) fn calc_create_call(
        &self,
        input: &CalculationCreateInput,
        key: &str,
    ) -> Result<CreatedCalc, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = calc_create_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/calculation-runs", &body, &extra)?;
        created_calc_of(&data_of(&reply.body)?, input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{FinancePort, Fut, Invoice, InvoicePage, Journal, JournalPage, STALE_SCOPE};
    use erpx_client::wire::valid_command_key;
    use erpx_client::{Transport, TransportResponse};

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

    struct QueueFake {
        replies: std::sync::Arc<
            std::sync::Mutex<std::collections::VecDeque<Result<TransportResponse, String>>>,
        >,
        seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Transport for QueueFake {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.seen.lock().expect("lock").push(url.to_owned());
            self.replies
                .lock()
                .expect("lock")
                .pop_front()
                .unwrap_or_else(|| Err("no reply queued".into()))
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

    fn reply(body: &str) -> Result<TransportResponse, String> {
        Ok(TransportResponse {
            status: 200,
            body: body.to_owned(),
        })
    }

    fn err_reply(status: u16, code: &str, message: &str) -> Result<TransportResponse, String> {
        Ok(TransportResponse {
            status,
            body: serde_json::json!({"error": {"code": code, "message": message}}).to_string(),
        })
    }

    fn get_port(
        replies: Vec<Result<TransportResponse, String>>,
    ) -> (
        HttpFinancePort<QueueFake>,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    ) {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            QueueFake {
                replies: std::sync::Arc::new(std::sync::Mutex::new(replies.into_iter().collect())),
                seen: seen.clone(),
            },
        );
        (port, seen)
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

    fn calc_engine_body() -> String {
        serde_json::json!({
            "data": {
                "runs": [{
                    "id": "run-1", "kind": "allocation", "status": "prepared", "version": 1,
                    "currency": "THB", "currency_scale": 2, "policy_id": null,
                    "policy_version": 1, "period_id": "period-1", "source_hash": "hash-1",
                    "prepared_by": "preparer-1", "reviewed_by": null, "approved_by": null,
                    "journal_id": null
                }],
                "counts": [{"kind": "allocation", "status": "prepared", "count": 1}],
                "periods": [{
                    "id": "period-1", "name": "April 2026", "start_date": "2026-04-01",
                    "end_date": "2026-04-30", "state": "open"
                }],
                "labels": {
                    "allocation": "Allocation", "cash_flow": "Cash flow",
                    "consolidation": "NCI / Equity / Goodwill",
                    "thai_statutory": "Thai statutory",
                    "manufacturing_cost": "Manufacturing cost",
                    "reconciliation": "Reconciliation"
                }
            },
            "context": {
                "userId": "reviewer-1", "role": "accountant",
                "permissions": ["finance.read", "finance.write", "finance.approve"]
            }
        })
        .to_string()
    }

    fn calc_detail_body(status: &str, version: i64, engine: &str) -> String {
        serde_json::json!({
            "data": {
                "id": "run-1", "company_id": "company-1", "kind": "allocation", "status": status, "version": version,
                "currency": "THB", "currency_scale": 2, "policy_id": null,
                "policy_version": 1, "period_id": "period-1", "source_hash": "hash-1",
                "prepared_by": "preparer-1", "reviewed_by": null, "approved_by": null,
                "journal_id": null,
                "input": {"total": "100.00"},
                "result": {"allocated": {}},
                "explanation": {"engine": engine},
                "events": [{
                    "id": "evt-1", "run_id": "run-1", "version": 1, "action": "prepare",
                    "actor_id": "preparer-1", "reason": "Prepared allocation",
                    "result_hash": "hash-1", "created_at": 1700000000_i64
                }]
            },
            "context": {
                "userId": "reviewer-1", "role": "accountant",
                "permissions": ["finance.read", "finance.write", "finance.approve"]
            }
        })
        .to_string()
    }

    #[test]
    fn calc_engine_workspace_http_parse_and_shape() {
        let (port, seen) = get_port(vec![reply(&calc_engine_body())]);
        let workspace = run(port.get_engine_workspace()).expect("workspace");
        assert_eq!(workspace.runs.len(), 1);
        assert_eq!(workspace.runs[0].kind, "allocation");
        assert_eq!(workspace.runs[0].prepared_by, "preparer-1");
        assert_eq!(workspace.runs[0].period_id.as_deref(), Some("period-1"));
        assert_eq!(workspace.counts.len(), 1);
        assert_eq!(workspace.counts[0].count, 1);
        assert_eq!(workspace.periods.len(), 1);
        assert_eq!(workspace.labels.len(), 6);
        assert_eq!(workspace.labels[0].kind, "allocation");
        assert_eq!(workspace.labels[0].label, "Allocation");
        assert!(workspace.access.write && workspace.access.approve);
        assert_eq!(workspace.current_user_id.as_deref(), Some("reviewer-1"));
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].ends_with("/finance/engines"));
    }

    #[test]
    fn calc_engine_workspace_malformed_and_denied() {
        let mut bad: Value = serde_json::from_str(&calc_engine_body()).expect("body");
        bad["data"]["runs"][0]["kind"] = Value::String("bogus".into());
        let (port, _) = get_port(vec![reply(&bad.to_string())]);
        assert!(matches!(
            run(port.get_engine_workspace()).expect_err("bad kind"),
            FinanceError::Unavailable(_)
        ));
        let mut bad_labels: Value = serde_json::from_str(&calc_engine_body()).expect("body");
        bad_labels["data"]["labels"]["allocation"] = Value::String(String::new());
        let (port, _) = get_port(vec![reply(&bad_labels.to_string())]);
        assert!(matches!(
            run(port.get_engine_workspace()).expect_err("bad labels"),
            FinanceError::Unavailable(_)
        ));
        let (port, _) = get_port(vec![err_reply(403, "FINANCE_PERMISSION_REQUIRED", "Finance read permission is required.")]);
        assert!(matches!(
            run(port.get_engine_workspace()).expect_err("denied"),
            FinanceError::Forbidden(_)
        ));
    }

    #[test]
    fn calc_detail_http_parse_not_found_and_generic_404() {
        let (port, seen) = get_port(vec![reply(&calc_detail_body("reviewed", 2, "allocation-v1"))]);
        let detail = run(port.get_calc_detail("run-1")).expect("read").expect("found");
        assert_eq!(detail.run.status, "reviewed");
        assert_eq!(detail.run.version, 2);
        assert_eq!(detail.engine.as_deref(), Some("allocation-v1"));
        assert_eq!(detail.events.len(), 1);
        assert_eq!(detail.events[0].action, "prepare");
        assert_eq!(detail.current_user_id.as_deref(), Some("reviewer-1"));
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/calculation-runs/run-1"));
        let (port, _) = get_port(vec![err_reply(404, "CALCULATION_NOT_FOUND", "Calculation run not found.")]);
        assert_eq!(run(port.get_calc_detail("run-1")).expect("missing"), None);
        let (port, _) = get_port(vec![err_reply(404, "NOT_FOUND", "Not found.")]);
        assert!(run(port.get_calc_detail("run-1")).is_err());
    }

    #[test]
    fn calc_detail_tenant_permission_and_duplicate_events() {
        let scoped = |reply: Result<TransportResponse, String>| {
            let (port, _seen) = get_port(vec![reply]);
            port.with_context(
                erpx_client::Context::new("company-1", "asg-1", 1, 1, None, None)
                    .expect("context"),
            )
            .with_context_user("reviewer-1")
        };
        let own = scoped(reply(&calc_detail_body("reviewed", 2, "allocation-v1")));
        let detail = run(own.get_calc_detail("run-1"))
            .expect("own company read")
            .expect("found");
        assert_eq!(detail.run.id, "run-1");
        assert!(detail.access.read);
        let mut foreign_body: Value =
            serde_json::from_str(&calc_detail_body("reviewed", 2, "allocation-v1")).expect("body");
        foreign_body["data"]["company_id"] = Value::String("company-2".into());
        let foreign = scoped(reply(&foreign_body.to_string()));
        assert_eq!(
            run(foreign.get_calc_detail("run-1")).expect_err("foreign company"),
            FinanceError::Unavailable(STALE_SCOPE.into())
        );
        let mut duplicate_body: Value =
            serde_json::from_str(&calc_detail_body("reviewed", 2, "allocation-v1")).expect("body");
        let event = duplicate_body["data"]["events"][0].clone();
        duplicate_body["data"]["events"]
            .as_array_mut()
            .expect("events")
            .push(event);
        let duplicate = scoped(reply(&duplicate_body.to_string()));
        assert!(matches!(
            run(duplicate.get_calc_detail("run-1")).expect_err("duplicate event"),
            FinanceError::Unavailable(_)
        ));
        let denied = scoped(err_reply(
            403,
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        ));
        assert_eq!(
            run(denied.get_calc_detail("run-1")).expect_err("denied"),
            FinanceError::Forbidden("Finance read permission is required.".to_owned())
        );
    }

    #[test]
    fn calc_decide_http_posts_exact_shape() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"run-1","status":"reviewed","version":2},"context":{}}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        let key = calc_decision_key("review", "0123456789abcdef0123456789abcdef").expect("key");
        let decided = run(port.decide_calc("run-1", "review", 1, "  Reviewed the allocation now  ", &key)).expect("decided");
        assert_eq!(decided.status, "reviewed");
        assert_eq!(decided.version, 2);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/calculation-runs/run-1/review"));
        assert_eq!(calls[0].1, r#"{"expectedVersion":1,"reason":"Reviewed the allocation now"}"#);
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn calc_decide_rejects_before_transport_denies_and_bad_receipt() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 403,
                body: r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access."}}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        let key = calc_decision_key("approve", "0123456789abcdef0123456789abcdef").expect("key");
        for outcome in [
            run(port.decide_calc("run-1", "approve", 1, "  ", &key)),
            run(port.decide_calc("run-1", "approve", 1, "ab", &key)),
            run(port.decide_calc("run-1", "approve", 0, "Reviewed the allocation now", &key)),
            run(port.decide_calc(" ", "approve", 1, "Reviewed the allocation now", &key)),
            run(port.decide_calc("run-1", "post", 1, "Reviewed the allocation now", &key)),
            run(port.decide_calc("run-1", "approve", 1, "Reviewed the allocation now", "bad-key")),
        ] {
            assert!(matches!(outcome, Err(FinanceError::Invalid(_))));
        }
        assert_eq!(seen.lock().expect("lock").len(), 0);
        assert!(matches!(
            run(port.decide_calc("run-1", "approve", 1, "Reviewed the allocation now", &key)).expect_err("denied"),
            FinanceError::Forbidden(_)
        ));
        assert_eq!(seen.lock().expect("lock").len(), 1);
        let seen2 = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let wrong = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"run-1","status":"reviewed","version":2},"context":{}}"#.to_owned(),
                seen: seen2,
            },
        );
        assert!(matches!(
            run(wrong.decide_calc("run-1", "approve", 1, "Reviewed the allocation now", &key)).expect_err("wrong status"),
            FinanceError::Unavailable(_)
        ));
    }

    fn calc_create_input() -> CalculationCreateInput {
        CalculationCreateInput {
            kind: "cash_flow".to_owned(),
            currency: "thb".to_owned(),
            currency_scale: 2,
            period_id: Some("period-1".to_owned()),
            policy_version: 1,
            input_json: r#"{"openingCash":"0","closingCash":"10.00","profit":"10.00","nonCashAdjustments":"0","workingCapitalChange":"0","investing":"0","financing":"0","fxEffect":"0"}"#.to_owned(),
        }
    }

    #[test]
    fn calc_create_body_and_validation() {
        let input = calc_create_input();
        let body: Value =
            serde_json::from_str(&calc_create_body(&input).expect("body")).expect("json");
        assert_eq!(body["kind"], "cash_flow");
        assert_eq!(body["currency"], "THB");
        assert_eq!(body["currencyScale"], 2);
        assert_eq!(body["periodId"], "period-1");
        assert_eq!(body["policyVersion"], 1);
        assert_eq!(body["input"]["closingCash"], "10.00");
        let mut no_period = calc_create_input();
        no_period.period_id = None;
        let body: Value =
            serde_json::from_str(&calc_create_body(&no_period).expect("body")).expect("json");
        assert!(body["periodId"].is_null());
        assert!(calc_create_key("0123456789abcdef0123456789abcdef").is_some());
        assert!(calc_create_key("short").is_none());
        let mut bad = calc_create_input();
        bad.currency = "TH".to_owned();
        assert!(validate_calc_create(&bad).is_err());
        let mut bad = calc_create_input();
        bad.currency_scale = 13;
        assert!(validate_calc_create(&bad).is_err());
        let mut bad = calc_create_input();
        bad.policy_version = 0;
        assert!(validate_calc_create(&bad).is_err());
        let mut bad = calc_create_input();
        bad.kind = "bogus".to_owned();
        assert!(validate_calc_create(&bad).is_err());
        let mut bad = calc_create_input();
        bad.input_json = r#"{"openingCash":"x"}"#.to_owned();
        assert!(validate_calc_create(&bad).is_err());
        let mut thai = calc_create_input();
        thai.kind = "thai_statutory".to_owned();
        thai.input_json = r#"{"outputVat":"-1","inputVat":"0"}"#.to_owned();
        assert!(validate_calc_create(&thai).is_err());
        let mut consolidation = calc_create_input();
        consolidation.kind = "consolidation".to_owned();
        consolidation.input_json =
            r#"{"consideration":"100","fairValueNetAssets":"80","parentBps":11000,"associateBps":3000}"#
                .to_owned();
        assert!(validate_calc_create(&consolidation).is_err());
        consolidation.input_json =
            r#"{"consideration":"100","fairValueNetAssets":"80","parentBps":8000,"associateBps":3000}"#
                .to_owned();
        assert!(validate_calc_create(&consolidation).is_ok());
        let mut allocation = calc_create_input();
        allocation.kind = "allocation".to_owned();
        allocation.input_json =
            r#"{"total":"100.00","weights":[{"key":"A","weight":"-1"}]}"#.to_owned();
        assert!(validate_calc_create(&allocation).is_err());
    }

    #[test]
    fn calc_create_http_posts_exact_shape() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"run-9","kind":"cash_flow","status":"prepared","version":1,"sourceHash":"hash-9","result":{"closingCash":"10.00"}},"context":{}}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        let key = calc_create_key("0123456789abcdef0123456789abcdef").expect("key");
        let created = run(port.create_calc_run(&calc_create_input(), &key)).expect("created");
        assert_eq!(created.id, "run-9");
        assert_eq!(created.kind, "cash_flow");
        assert_eq!(created.status, "prepared");
        assert_eq!(created.version, 1);
        assert_eq!(created.source_hash, "hash-9");
        assert!(created.result_json.contains("10.00"));
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/calculation-runs"), "{}", calls[0].0);
        assert_eq!(calls[0].2, key);
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(sent["kind"], "cash_flow");
        assert_eq!(sent["currency"], "THB");
        assert_eq!(sent["periodId"], "period-1");
        assert_eq!(sent["policyVersion"], 1);
        assert_eq!(sent["input"]["profit"], "10.00");
    }

    #[test]
    fn calc_create_rejects_before_transport_and_bad_receipt() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 403,
                body: r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access."}}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        let key = calc_create_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(matches!(
            run(port.create_calc_run(&calc_create_input(), "bad-key")).expect_err("bad key"),
            FinanceError::Invalid(_)
        ));
        let mut bad = calc_create_input();
        bad.currency = "TOOLONG".to_owned();
        assert!(matches!(
            run(port.create_calc_run(&bad, &key)).expect_err("bad currency"),
            FinanceError::Invalid(_)
        ));
        assert_eq!(seen.lock().expect("lock").len(), 0);
        assert!(matches!(
            run(port.create_calc_run(&calc_create_input(), &key)).expect_err("denied"),
            FinanceError::Forbidden(_)
        ));
        assert_eq!(seen.lock().expect("lock").len(), 1);
        let wrong = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"run-9","kind":"allocation","status":"prepared","version":1,"sourceHash":"hash-9","result":{}}"#.to_owned(),
                seen: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            },
        );
        assert!(matches!(
            run(wrong.create_calc_run(&calc_create_input(), &key)).expect_err("wrong kind"),
            FinanceError::Unavailable(_)
        ));
    }

    #[test]
    fn calc_create_default_is_unavailable_not_fabricated() {
        let error = run(SummaryOnly.create_calc_run(
            &calc_create_input(),
            &calc_create_key("0123456789abcdef0123456789abcdef").expect("key"),
        ))
        .expect_err("default create must fail");
        assert!(matches!(error, FinanceError::Unavailable(_)));
    }

    #[test]
    fn calc_validation_keys_and_defaults() {
        assert!(validate_calc_decision(1, "abc").is_ok());
        assert!(validate_calc_decision(0, "Reviewed now").is_err());
        assert!(validate_calc_decision(1, "ab").is_err());
        assert!(validate_calc_decision(1, &"x".repeat(1001)).is_err());
        assert_eq!(calc_action("bogus"), None);
        let review = calc_decision_key("review", "0123456789abcdef0123456789abcdef").expect("key");
        assert!(valid_command_key(&review));
        assert_ne!(review, calc_decision_key("approve", "0123456789abcdef0123456789abcdef").expect("key"));
        assert_eq!(calc_decision_key("review", "short"), None);
        assert_eq!(calc_decision_key("post", "0123456789abcdef0123456789abcdef"), None);
        assert!(matches!(
            run(SummaryOnly.get_engine_workspace()).expect_err("default workspace"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.get_calc_detail("run-1")).expect_err("default detail"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.decide_calc("run-1", "review", 1, "Reviewed the allocation now", &review)).expect_err("default decide"),
            FinanceError::Unavailable(_)
        ));
    }
}
