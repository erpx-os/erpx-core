use serde_json::Value;

use crate::port::{CustomerError, Doc};
use crate::intent_keys::mint_key;

pub const MAX_PINS: usize = 6;

const MAX_PIN_UNITS: usize = 200;
const MAX_SAFE: i64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickAccess {
    pub pinned_ids: Vec<String>,
    pub version: i64,
}

pub fn pin_id_of(doc: &Doc) -> String {
    format!("order:{}", doc.id)
}

fn valid_pin(pin: &str) -> bool {
    !pin.is_empty()
        && pin.encode_utf16().count() <= MAX_PIN_UNITS
        && !pin.chars().any(char::is_control)
}

pub fn valid_pins(pins: &[String]) -> bool {
    if pins.len() > MAX_PINS {
        return false;
    }
    let mut seen: Vec<&String> = Vec::new();
    for pin in pins {
        if !valid_pin(pin) || seen.contains(&pin) {
            return false;
        }
        seen.push(pin);
    }
    true
}

pub fn pins_error(pins: &[String]) -> Option<String> {
    if pins.len() > MAX_PINS {
        Some("Choose at most 6 documents for quick access.".to_owned())
    } else if valid_pins(pins) {
        None
    } else {
        Some("Quick access includes an invalid document.".to_owned())
    }
}

pub fn toggle_pin(selected: &[String], pin_id: &str) -> Vec<String> {
    let mut next = selected.to_vec();
    if let Some(pos) = next.iter().position(|seen| seen == pin_id) {
        next.remove(pos);
    } else if next.len() < MAX_PINS {
        next.push(pin_id.to_owned());
    }
    next
}

pub fn pins_dirty(saved: &[String], selected: &[String]) -> bool {
    saved.len() != selected.len() || saved.iter().any(|pin| !selected.contains(pin))
}

pub(crate) fn bad_quick() -> CustomerError {
    CustomerError::Unavailable("invalid quick-access preference".into())
}

pub(crate) fn quick_access_of(data: &Value) -> Result<QuickAccess, CustomerError> {
    let bad = bad_quick;
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .filter(|value| (0..=MAX_SAFE).contains(value))
        .ok_or_else(bad)?;
    let raw = data.get("pinnedIds").ok_or_else(bad)?;
    let pinned_ids = match raw {
        Value::Null => Vec::new(),
        Value::Array(rows) => {
            let mut out = Vec::new();
            for row in rows {
                let pin = row
                    .as_str()
                    .filter(|seen| valid_pin(seen))
                    .ok_or_else(bad)?;
                out.push(pin.to_owned());
            }
            out
        }
        _ => return Err(bad()),
    };
    if !valid_pins(&pinned_ids) {
        return Err(bad());
    }
    Ok(QuickAccess {
        pinned_ids,
        version,
    })
}

pub(crate) fn save_body(pins: &[String], expected_version: i64) -> Result<String, CustomerError> {
    if !(0..=MAX_SAFE).contains(&expected_version) {
        return Err(CustomerError::Invalid(
            "Quick access version is missing. Refresh quick access, then try again.".into(),
        ));
    }
    if let Some(message) = pins_error(pins) {
        return Err(CustomerError::Invalid(message));
    }
    Ok(serde_json::json!({
        "pinnedIds": pins,
        "expectedVersion": expected_version
    })
    .to_string())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickIntent {
    pub pins: Vec<String>,
    pub expected_version: i64,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickView {
    Ready,
    Sending,
    Saved(QuickAccess),
    Failed(CustomerError),
}

pub fn quick_view_for(
    intent: Option<&QuickIntent>,
    local: Option<&CustomerError>,
    result: Option<&Result<Option<QuickAccess>, CustomerError>>,
) -> QuickView {
    if let Some(intent) = intent {
        return match result {
            None => QuickView::Sending,
            Some(Ok(Some(outcome))) => {
                if outcome.pinned_ids == intent.pins {
                    QuickView::Saved(outcome.clone())
                } else {
                    QuickView::Failed(bad_quick())
                }
            }
            Some(Ok(None)) => QuickView::Sending,
            Some(Err(error)) => QuickView::Failed(error.clone()),
        };
    }
    match local {
        Some(error) => QuickView::Failed(error.clone()),
        None => QuickView::Ready,
    }
}

pub fn quick_key() -> Option<String> {
    mint_key("pin")
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::future::Future;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

    use erpx_client::{Context, Transport, TransportResponse};

    use crate::port::{CustomerPort, HttpCustomerPort};

    use super::*;

    const KEY: &str = "pin-test-key-0001";

    fn run<T>(future: impl Future<Output = T>) -> T {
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

    #[derive(Clone, Default)]
    struct Rec {
        replies: Arc<Mutex<VecDeque<(u16, String)>>>,
        calls: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        down: Arc<Option<String>>,
    }

    impl Rec {
        fn push(&self, status: u16, body: &str) {
            self.replies
                .lock()
                .unwrap()
                .push_back((status, body.to_owned()));
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl Transport for Rec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls.lock().unwrap().push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            if let Some(message) = self.down.as_ref() {
                return Err(message.clone());
            }
            let (status, body) = self
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| "no reply queued".to_owned())?;
            Ok(TransportResponse { status, body })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().unwrap().push((
                "POST".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            if let Some(message) = self.down.as_ref() {
                return Err(message.clone());
            }
            let (status, reply) = self
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| "no reply queued".to_owned())?;
            Ok(TransportResponse {
                status,
                body: reply,
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used".to_owned())
        }
    }

    fn ctx() -> Context {
        Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
    }

    fn http_port(rec: Rec) -> HttpCustomerPort<Rec> {
        HttpCustomerPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                (
                    "origin".to_owned(),
                    "https://acme.jesadakorn.com".to_owned(),
                ),
                (
                    "x-erpx-context-company".to_owned(),
                    "stale".to_owned(),
                ),
            ],
            rec,
        )
        .with_context(ctx())
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn header_count(headers: &[(String, String)], name: &str) -> usize {
        headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .count()
    }

    fn doc(id: &str) -> Doc {
        Doc {
            id: id.to_owned(),
            number: "INV-9".to_owned(),
            kind: "invoice".to_owned(),
            state: "shared".to_owned(),
            due_date: "2026-01-15".to_owned(),
            currency: "THB".to_owned(),
            shared_files: 0,
            binding_version: 1,
            order_id: "o1".to_owned(),
            fulfillments: Vec::new(),
            pending_refunds: Vec::new(),
            actions: Vec::new(),
        }
    }

    #[test]
    fn pin_id_and_toggle_helpers() {
        assert_eq!(pin_id_of(&doc("b1")), "order:b1");
        let none: Vec<String> = Vec::new();
        assert_eq!(toggle_pin(&none, "order:b1"), vec!["order:b1"]);
        assert_eq!(
            toggle_pin(&["order:b1".to_owned()], "order:b1"),
            Vec::<String>::new()
        );
        let full: Vec<String> = (0..6).map(|index| format!("order:b{index}")).collect();
        assert_eq!(toggle_pin(&full, "order:new"), full);
        let mut at_cap = full.clone();
        at_cap.remove(0);
        assert_eq!(toggle_pin(&full, &full[0].clone()).len(), 5);
        assert_eq!(toggle_pin(&at_cap, "order:new").len(), 6);
        assert!(!pins_dirty(&full, &full));
        let mut swapped = full.clone();
        swapped[0] = "order:other".to_owned();
        assert!(pins_dirty(&full, &swapped));
        let mut reordered = full.clone();
        reordered.reverse();
        assert!(!pins_dirty(&full, &reordered));
        assert!(pins_dirty(&full, &at_cap));
    }

    #[test]
    fn quick_view_transitions() {
        let saved = QuickAccess {
            pinned_ids: vec!["order:b1".to_owned()],
            version: 2,
        };
        let intent = QuickIntent {
            pins: saved.pinned_ids.clone(),
            expected_version: 1,
            key: KEY.to_owned(),
        };
        assert_eq!(quick_view_for(None, None, None), QuickView::Ready);
        assert_eq!(
            quick_view_for(
                None,
                Some(&CustomerError::Unavailable("x".to_owned())),
                None
            ),
            QuickView::Failed(CustomerError::Unavailable("x".to_owned()))
        );
        assert_eq!(quick_view_for(Some(&intent), None, None), QuickView::Sending);
        assert_eq!(
            quick_view_for(Some(&intent), None, Some(&Ok(None))),
            QuickView::Sending
        );
        assert_eq!(
            quick_view_for(Some(&intent), None, Some(&Ok(Some(saved.clone())))),
            QuickView::Saved(saved.clone())
        );
        let other = QuickAccess {
            pinned_ids: vec!["order:b2".to_owned()],
            version: 2,
        };
        assert_eq!(
            quick_view_for(Some(&intent), None, Some(&Ok(Some(other)))),
            QuickView::Failed(bad_quick())
        );
        assert_eq!(
            quick_view_for(
                Some(&intent),
                None,
                Some(&Err(CustomerError::Conflict("stale".to_owned())))
            ),
            QuickView::Failed(CustomerError::Conflict("stale".to_owned()))
        );
    }

    #[test]
    fn http_list_parses_and_scopes_request() {
        let rec = Rec::default();
        rec.push(
            200,
            r#"{"data":{"pinnedIds":["order:b1","order:b2"],"version":2}}"#,
        );
        let port = http_port(rec.clone());
        let got = run(port.list_quick_access()).expect("quick access");
        assert_eq!(got.pinned_ids, vec!["order:b1", "order:b2"]);
        assert_eq!(got.version, 2);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/customer-portal/acme/quick-access"
        );
        assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
        assert_eq!(
            header_count(&calls[0].2, "x-erpx-context-company"),
            1
        );
    }

    #[test]
    fn http_list_null_pins_are_empty() {
        let rec = Rec::default();
        rec.push(200, r#"{"data":{"pinnedIds":null,"version":0}}"#);
        let port = http_port(rec);
        let got = run(port.list_quick_access()).expect("quick access");
        assert!(got.pinned_ids.is_empty());
        assert_eq!(got.version, 0);
    }

    #[test]
    fn http_list_denied_malformed_and_down() {
        let rec = Rec::default();
        rec.push(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        );
        let port = http_port(rec);
        assert_eq!(
            run(port.list_quick_access()),
            Err(CustomerError::Unauthorized)
        );
        let rec = Rec::default();
        rec.push(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
        );
        let port = http_port(rec);
        assert_eq!(
            run(port.list_quick_access()),
            Err(CustomerError::NotFound)
        );
        for body in [
            r#"{"data":{"pinnedIds":["order:b1","order:b1"],"version":1}}"#,
            r#"{"data":{"pinnedIds":["order:b1","order:b2","order:b3","order:b4","order:b5","order:b6","order:b7"],"version":1}}"#,
            r#"{"data":{"pinnedIds":[],"version":-1}}"#,
            r#"{"data":{"pinnedIds":[],"version":"1"}}"#,
            r#"{"data":{"version":1}}"#,
            r#"{"data":{"pinnedIds":"order:b1","version":1}}"#,
            r#"{"data":{"pinnedIds":[1],"version":1}}"#,
            r#"{"data":{"pinnedIds":[""],"version":1}}"#,
        ] {
            let rec = Rec::default();
            rec.push(200, body);
            let port = http_port(rec);
            assert_eq!(
                run(port.list_quick_access()),
                Err(bad_quick()),
                "body must fail closed: {body}"
            );
        }
        let rec = Rec {
            down: Arc::new(Some("connection refused".to_owned())),
            ..Rec::default()
        };
        let port = http_port(rec);
        assert_eq!(
            run(port.list_quick_access()),
            Err(CustomerError::Unavailable(
                "connection refused".to_owned()
            ))
        );
    }

    #[test]
    fn http_save_sends_exact_body_key_and_origin() {
        let rec = Rec::default();
        rec.push(
            200,
            r#"{"data":{"pinnedIds":["order:b1"],"version":3}}"#,
        );
        let port = http_port(rec.clone());
        let pins = vec!["order:b1".to_owned()];
        let got = run(port.save_quick_access(&pins, 2, KEY)).expect("saved quick access");
        assert_eq!(got.pinned_ids, pins);
        assert_eq!(got.version, 3);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/customer-portal/acme/quick-access"
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body json");
        assert_eq!(
            sent,
            serde_json::json!({"pinnedIds": ["order:b1"], "expectedVersion": 2})
        );
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(KEY));
        assert_eq!(
            header(&calls[0].2, "origin"),
            Some("https://acme.jesadakorn.com")
        );
        assert_eq!(header_count(&calls[0].2, "origin"), 1);
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    }

    #[test]
    fn http_save_empty_pins_clear_selection() {
        let rec = Rec::default();
        rec.push(200, r#"{"data":{"pinnedIds":[],"version":4}}"#);
        let port = http_port(rec.clone());
        let got = run(port.save_quick_access(&[], 3, KEY)).expect("cleared quick access");
        assert!(got.pinned_ids.is_empty());
        assert_eq!(got.version, 4);
        let calls = rec.calls();
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body json");
        assert_eq!(
            sent,
            serde_json::json!({"pinnedIds": [], "expectedVersion": 3})
        );
    }

    #[test]
    fn http_save_mismatch_conflict_and_denied() {
        let rec = Rec::default();
        rec.push(
            200,
            r#"{"data":{"pinnedIds":["order:b2"],"version":3}}"#,
        );
        let port = http_port(rec);
        let pins = vec!["order:b1".to_owned()];
        assert_eq!(
            run(port.save_quick_access(&pins, 2, KEY)),
            Err(bad_quick())
        );
        let rec = Rec::default();
        rec.push(
            409,
            r#"{"error":{"code":"VERSION_CONFLICT","message":"stale version"}}"#,
        );
        let port = http_port(rec);
        assert_eq!(
            run(port.save_quick_access(&pins, 2, KEY)),
            Err(CustomerError::Conflict("stale version".to_owned()))
        );
        let rec = Rec::default();
        rec.push(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        );
        let port = http_port(rec);
        assert_eq!(
            run(port.save_quick_access(&pins, 2, KEY)),
            Err(CustomerError::Unauthorized)
        );
        let rec = Rec::default();
        rec.push(
            422,
            r#"{"error":{"code":"INPUT_INVALID","message":"bad pins"}}"#,
        );
        let port = http_port(rec);
        assert_eq!(
            run(port.save_quick_access(&pins, 2, KEY)),
            Err(CustomerError::Invalid("bad pins".to_owned()))
        );
    }

    #[test]
    fn http_save_local_validation_makes_no_call() {
        let pins = vec!["order:b1".to_owned()];
        let rec = Rec::default();
        let port = http_port(rec.clone());
        assert_eq!(
            run(port.save_quick_access(&pins, 2, "x")),
            Err(CustomerError::Invalid(
                "Use a valid Idempotency-Key for this action.".to_owned()
            ))
        );
        assert!(rec.calls().is_empty());
        let rec = Rec::default();
        let port = http_port(rec.clone());
        assert_eq!(
            run(port.save_quick_access(&pins, -1, KEY)),
            Err(CustomerError::Invalid(
                "Quick access version is missing. Refresh quick access, then try again."
                    .to_owned()
            ))
        );
        assert!(rec.calls().is_empty());
        let many: Vec<String> = (0..7).map(|index| format!("order:b{index}")).collect();
        let rec = Rec::default();
        let port = http_port(rec.clone());
        assert_eq!(
            run(port.save_quick_access(&many, 0, KEY)),
            Err(CustomerError::Invalid(
                "Choose at most 6 documents for quick access.".to_owned()
            ))
        );
        assert!(rec.calls().is_empty());
        let dup = vec!["order:b1".to_owned(), "order:b1".to_owned()];
        let rec = Rec::default();
        let port = http_port(rec.clone());
        assert_eq!(
            run(port.save_quick_access(&dup, 0, KEY)),
            Err(CustomerError::Invalid(
                "Quick access includes an invalid document.".to_owned()
            ))
        );
        assert!(rec.calls().is_empty());
        let long = vec!["a".repeat(201)];
        let rec = Rec::default();
        let port = http_port(rec.clone());
        assert_eq!(
            run(port.save_quick_access(&long, 0, KEY)),
            Err(CustomerError::Invalid(
                "Quick access includes an invalid document.".to_owned()
            ))
        );
        assert!(rec.calls().is_empty());
        let rec = Rec::default();
        let port = HttpCustomerPort::new("http://127.0.0.1:4100", "", Vec::new(), rec.clone())
            .with_context(ctx());
        assert_eq!(
            run(port.save_quick_access(&pins, 0, KEY)),
            Err(CustomerError::Invalid(
                "holding slug is required".to_owned()
            ))
        );
        assert!(rec.calls().is_empty());
        let rec = Rec::default();
        let port = HttpCustomerPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_context(ctx());
        assert_eq!(
            run(port.save_quick_access(&pins, 0, KEY)),
            Err(CustomerError::Invalid(
                "Quick access needs the application origin. Reload the page, then try again."
                    .to_owned()
            ))
        );
        assert!(rec.calls().is_empty());
    }
}
