use erpx_client::wire::{command_key as wire_command_key, escape, valid_command_key};
use erpx_client::Transport;
use serde_json::Value;

use super::{
    Access, FinanceError, HttpFinancePort, STALE_SCOPE, access_of_body, data_of,
    invoice_page_context_of, opt_str, req_minor, req_text, valid_date,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueDraft {
    pub id: String,
    pub kind: String,
    pub source_id: String,
    pub run_on: String,
    pub status: String,
    pub version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueDraftPage {
    pub items: Vec<DueDraft>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueDraftScheduleInput {
    pub kind: String,
    pub source_id: String,
    pub run_on: String,
    pub input_json: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduledDueDraft {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedDueDraft {
    pub id: String,
    pub status: String,
    pub version: i64,
}

fn due_draft_of(row: &Value) -> Option<DueDraft> {
    let kind = req_text(row, "kind")?;
    if !matches!(
        kind.as_str(),
        "billing" | "recognition" | "asset_depreciation" | "instrument_payment"
    ) {
        return None;
    }
    let run_on = req_text(row, "run_on").filter(|value| valid_date(value))?;
    Some(DueDraft {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        kind,
        source_id: req_text(row, "source_id").filter(|value| !value.is_empty())?,
        run_on,
        status: req_text(row, "status").filter(|value| !value.is_empty())?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        reason: opt_str(row, "reason")?,
    })
}

fn scheduled_due_of(data: &Value) -> Result<ScheduledDueDraft, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed scheduled due draft".into());
    let scheduled = ScheduledDueDraft {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    if scheduled.status != "scheduled" || scheduled.version != 1 {
        return Err(malformed());
    }
    Ok(scheduled)
}

fn decided_due_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    retry: bool,
) -> Result<DecidedDueDraft, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed due draft decision".into());
    let decided = DecidedDueDraft {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let want_status = if retry { "scheduled" } else { "cancelled" };
    if decided.id != id || decided.status != want_status || decided.version != wanted {
        return Err(malformed());
    }
    Ok(decided)
}

pub fn validate_due_schedule(input: &DueDraftScheduleInput) -> Result<(), String> {
    if !matches!(
        input.kind.as_str(),
        "billing" | "recognition" | "asset_depreciation" | "instrument_payment"
    ) {
        return Err("Choose a supported draft workflow.".into());
    }
    if input.source_id.trim().is_empty() {
        return Err("Choose a draft source.".into());
    }
    if !valid_date(&input.run_on) {
        return Err("Choose a valid run date.".into());
    }
    if !(3..=2000).contains(&input.reason.trim().encode_utf16().count()) {
        return Err("State the draft reason.".into());
    }
    let payload: Value = serde_json::from_str(&input.input_json)
        .map_err(|_| "The draft input must be valid JSON.".to_owned())?;
    if !payload.is_object() {
        return Err("The draft input must be valid JSON.".into());
    }
    if input.kind == "recognition" {
        let bound = payload
            .get("billingRunId")
            .and_then(Value::as_str)
            .unwrap_or("");
        if bound != input.source_id.trim() {
            return Err("Recognition must use the selected billing run.".into());
        }
    }
    if let Some(expected) = payload.get("expectedVersion") {
        let valid = match expected {
            Value::Null => true,
            Value::Number(_) => expected.as_i64().is_some_and(|value| value > 0),
            _ => false,
        };
        if !valid {
            return Err("Choose the current source version.".into());
        }
    }
    Ok(())
}

pub fn due_schedule_body(input: &DueDraftScheduleInput) -> Result<String, String> {
    validate_due_schedule(input)?;
    let payload: Value = serde_json::from_str(&input.input_json)
        .map_err(|_| "The draft input must be valid JSON.".to_owned())?;
    Ok(serde_json::json!({
        "kind": input.kind,
        "sourceId": input.source_id.trim(),
        "runOn": input.run_on,
        "input": payload,
        "reason": input.reason.trim(),
    })
    .to_string())
}

pub fn due_schedule_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-due-schedule", &[nonce]))
}

pub fn validate_due_decision(expected_version: i64, reason: &str) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the due draft, then decide it again.".into());
    }
    if !(3..=2000).contains(&reason.trim().encode_utf16().count()) {
        return Err("Give a decision reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn due_decision_body(expected_version: i64, reason: &str) -> Result<String, String> {
    validate_due_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn due_decision_key(retry: bool, nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key(
        if retry {
            "finance-due-retry"
        } else {
            "finance-due-cancel"
        },
        &[nonce],
    ))
}

impl<T: Transport> HttpFinancePort<T> {
    pub(super) fn due_page(&self) -> Result<DueDraftPage, FinanceError> {
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company().to_owned());
        let user = self.context_user.clone();
        let reply = self.get("/due-drafts")?;
        invoice_page_context_of(&reply.body, company.as_deref(), user.as_deref())?;
        let data = data_of(&reply.body)?;
        let rows = data
            .as_array()
            .ok_or_else(|| FinanceError::Unavailable("missing due draft list".into()))?;
        for row in rows {
            match row.get("company_id") {
                None | Some(Value::Null) => {}
                Some(Value::String(owner)) if !owner.is_empty() => {
                    if company.as_deref().is_some_and(|want| want != owner.as_str()) {
                        return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
                    }
                }
                _ => {
                    return Err(FinanceError::Unavailable("malformed due draft row".into()));
                }
            }
        }
        let items = rows
            .iter()
            .map(|row| {
                due_draft_of(row)
                    .ok_or_else(|| FinanceError::Unavailable("malformed due draft row".into()))
            })
            .collect::<Result<Vec<DueDraft>, FinanceError>>()?;
        Ok(DueDraftPage {
            items,
            access: access_of_body(&reply.body).unwrap_or_default(),
        })
    }

    pub(super) fn schedule_due(
        &self,
        input: &DueDraftScheduleInput,
        key: &str,
    ) -> Result<ScheduledDueDraft, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = due_schedule_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/due-drafts", &body, &extra)?;
        scheduled_due_of(&data_of(&reply.body)?)
    }

    pub(super) fn due_decision(
        &self,
        id: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
        retry: bool,
    ) -> Result<DecidedDueDraft, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("due draft id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = due_decision_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let suffix = format!(
            "/due-drafts/{}/{}",
            escape(id),
            if retry { "retry" } else { "cancel" }
        );
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        decided_due_of(&data_of(&reply.body)?, id, expected_version, retry)
    }
}

#[cfg(test)]
mod tests {
    use crate::port::{FinanceError, FinancePort, HttpFinancePort, STALE_SCOPE};
    use erpx_client::{Context, Transport, TransportResponse};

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

    #[test]
    fn due_list_binds_tenant_context_and_rows() {
        let authorized = |company_id: &str, context_company: &str| {
            let body = format!(
                r#"{{"data":[{{"id":"due-1","company_id":"{company_id}","kind":"billing","source_id":"src-1","run_on":"2026-03-01","status":"scheduled","version":1,"reason":""}}],"context":{{"companyId":"{context_company}","userId":"u-1","permissions":["finance.read","finance.write"]}}}}"#
            );
            let (port, _seen) = get_port(vec![reply(&body)]);
            port.with_context(
                Context::new("co-a", "asg-a", 1, 1, None, None).expect("context"),
            )
            .with_context_user("u-1")
        };
        let page = run(authorized("co-a", "co-a").list_due_drafts()).expect("due list");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "due-1");
        assert!(page.access.read && page.access.can_write());
        let stale = FinanceError::Unavailable(STALE_SCOPE.into());
        assert_eq!(
            run(authorized("co-b", "co-a").list_due_drafts()).expect_err("foreign row"),
            stale
        );
        assert_eq!(
            run(authorized("co-a", "co-b").list_due_drafts()).expect_err("foreign context"),
            stale
        );
    }
}
