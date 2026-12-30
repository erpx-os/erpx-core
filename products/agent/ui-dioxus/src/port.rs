pub mod bodies;
pub mod http;
pub mod parse;
pub mod types;
pub mod validate;

pub use crate::port::bodies::{
    generate_body, generate_key, permission_impact_body, permission_impact_key, publish_body,
    publish_key, review_body, review_key, submission_body, submission_key, workspace_generate_body,
    workspace_generate_key, workspace_publication_body, workspace_publication_key,
    workspace_reopen_body, workspace_reopen_key, workspace_submission_key,
};
pub use crate::port::http::HttpMenuEditorPort;
pub use crate::port::types::{
    AffectedField, DECISIONS, DEFAULT_SYNTHETIC_ROWS, FUNDINGS, Fut, GenerateInput,
    GenerationRecord, InvocationEvidence, MAX_INSTRUCTION_CHARS, MAX_INVOCATIONS,
    MAX_RESPONSE_BYTES, MAX_SYNTHETIC_ROWS, MenuDefinition, MenuDraftProvenance, MenuDraftRecord,
    MenuEditorError, MenuEditorPort, MenuField, MenuFieldRule, MenuStorage,
    PUBLISHED_WORKSPACE_UNAVAILABLE, PendingReview, PermissionImpact, PermissionImpactChange,
    PermissionImpactInput, PublishGate, PublishInput, REVIEW_DECISIONS, ReviewInput,
    SubmissionGuard, SubmissionInput, SubmissionReceipt, SubmissionRow,
    WORKSPACE_GENERATION_FEATURE, WorkspaceDocument, WorkspaceDraftPreview,
    WorkspaceDraftProvenance, WorkspaceDraftRecord, WorkspaceDraftReopen, WorkspaceGenerateInput,
    WorkspaceGenerationRecord, WorkspaceNode, WorkspacePage, WorkspacePropValue,
    WorkspacePublicationInput, WorkspacePublicationReceipt, WorkspaceReopenInput,
    WorkspaceSubmissionInput,
};
#[cfg(test)]
pub(crate) use crate::port::types::{MAX_ID_CHARS, SAFE_INT};
pub(crate) use crate::port::validate::definition_value;
pub use crate::port::validate::{
    menu_id_ok, parse_definition, parse_workspace_document, validate_definition,
    validate_workspace_document,
};
#[cfg(test)]
use erpx_client::{Context, Transport, TransportResponse};
#[cfg(test)]
use serde_json::Value;
#[cfg(test)]
use std::collections::BTreeSet;
#[cfg(test)]
use std::future::Future;

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_client::wire::valid_command_key;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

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

    #[derive(Clone)]
    struct Stub {
        calls: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        replies: Arc<Mutex<VecDeque<TransportResponse>>>,
    }

    impl Stub {
        fn new(replies: Vec<TransportResponse>) -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                replies: Arc::new(Mutex::new(replies.into_iter().collect())),
            }
        }

        fn next(
            &self,
            method: &str,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls lock").push((
                method.to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            self.replies
                .lock()
                .expect("replies lock")
                .pop_front()
                .ok_or_else(|| "no stub reply".to_owned())
        }
    }

    impl Transport for Stub {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.next("GET", url, headers, "")
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("POST", url, headers, body)
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("PATCH", url, headers, body)
        }
    }

    struct Flip {
        guard: SubmissionGuard,
        calls: Arc<Mutex<Vec<String>>>,
        body: String,
    }

    impl Transport for Flip {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Err("unused".to_owned())
        }

        fn post(
            &self,
            url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls lock").push(url.to_owned());
            self.guard.invalidate();
            Ok(TransportResponse {
                status: 200,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unused".to_owned())
        }
    }

    fn reply(status: u16, body: &str) -> TransportResponse {
        TransportResponse {
            status,
            body: body.to_owned(),
        }
    }

    fn source() -> Value {
        serde_json::json!({
            "id": "shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 2,
            "state": "draft",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note"},
                {"name": "hours", "label": "Hours", "kind": "number", "required": false, "extensionField": "shift.hours"}
            ]
        })
    }

    fn keys_of(body: &Value) -> BTreeSet<String> {
        body.as_object()
            .expect("body object")
            .keys()
            .cloned()
            .collect()
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn generate_body_is_closed_and_trims_instruction() {
        let omitted = generate_body(&GenerateInput {
            source: source(),
            instruction: "  Draft a shift record menu  ".to_owned(),
            synthetic_row_count: None,
        })
        .expect("generate body");
        assert_eq!(
            keys_of(&omitted),
            BTreeSet::from(["instruction".to_owned(), "source".to_owned()])
        );
        assert_eq!(omitted["instruction"], "Draft a shift record menu");
        let counted = generate_body(&GenerateInput {
            source: source(),
            instruction: "Draft".to_owned(),
            synthetic_row_count: Some(5),
        })
        .expect("generate body with count");
        assert_eq!(
            keys_of(&counted),
            BTreeSet::from([
                "instruction".to_owned(),
                "source".to_owned(),
                "syntheticRowCount".to_owned()
            ])
        );
        assert_eq!(counted["syntheticRowCount"], 5);
        for claim in ["actorId", "companyId", "hasPublishPermission", "funding"] {
            assert!(omitted.get(claim).is_none(), "closed body leaked {claim}");
        }
    }

    #[test]
    fn generate_body_rejects_blank_instruction_and_count_overflow() {
        for instruction in ["", "   "] {
            let error = generate_body(&GenerateInput {
                source: source(),
                instruction: instruction.to_owned(),
                synthetic_row_count: None,
            })
            .expect_err("blank instruction rejected");
            assert!(matches!(error, MenuEditorError::Invalid(_)));
        }
        let long = "x".repeat(MAX_INSTRUCTION_CHARS + 1);
        assert!(
            generate_body(&GenerateInput {
                source: source(),
                instruction: long,
                synthetic_row_count: None,
            })
            .is_err()
        );
        for count in [-1, MAX_SYNTHETIC_ROWS + 1] {
            assert!(
                generate_body(&GenerateInput {
                    source: source(),
                    instruction: "Draft".to_owned(),
                    synthetic_row_count: Some(count),
                })
                .is_err()
            );
        }
        for count in [0, MAX_SYNTHETIC_ROWS] {
            assert!(
                generate_body(&GenerateInput {
                    source: source(),
                    instruction: "Draft".to_owned(),
                    synthetic_row_count: Some(count),
                })
                .is_ok()
            );
        }
    }

    #[test]
    fn publish_and_review_bodies_are_closed() {
        let initial = publish_body(
            &PublishInput {
                draft: source(),
                decision: "publish-approved".to_owned(),
                version_in_use: None,
            },
            true,
        )
        .expect("initial body");
        assert_eq!(
            keys_of(&initial),
            BTreeSet::from(["decision".to_owned(), "draft".to_owned()])
        );
        assert!(
            publish_body(
                &PublishInput {
                    draft: source(),
                    decision: "publish-approved".to_owned(),
                    version_in_use: None,
                },
                false,
            )
            .is_err()
        );
        let publish = publish_body(
            &PublishInput {
                draft: source(),
                decision: "sent-for-review".to_owned(),
                version_in_use: Some(2),
            },
            false,
        )
        .expect("publish body");
        assert_eq!(
            keys_of(&publish),
            BTreeSet::from([
                "decision".to_owned(),
                "draft".to_owned(),
                "versionInUse".to_owned()
            ])
        );
        assert_eq!(publish["versionInUse"], 2);
        assert!(
            publish_body(
                &PublishInput {
                    draft: source(),
                    decision: "approved".to_owned(),
                    version_in_use: Some(2),
                },
                false,
            )
            .is_err()
        );
        assert!(
            publish_body(
                &PublishInput {
                    draft: source(),
                    decision: "pending".to_owned(),
                    version_in_use: Some(-1),
                },
                false,
            )
            .is_err()
        );
        let review = review_body(&ReviewInput {
            decision: "publish-denied".to_owned(),
            version_in_use: 2,
        })
        .expect("review body");
        assert_eq!(
            keys_of(&review),
            BTreeSet::from(["decision".to_owned(), "versionInUse".to_owned()])
        );
        for decision in ["pending", "sent-for-review"] {
            assert!(
                review_body(&ReviewInput {
                    decision: decision.to_owned(),
                    version_in_use: 2,
                })
                .is_err()
            );
        }
    }

    #[test]
    fn submission_body_is_closed_and_bounded() {
        let body = submission_body(&SubmissionInput {
            expected_version: 2,
            values: serde_json::json!({"note": "done", "hours": 4}),
        })
        .expect("submission body");
        assert_eq!(
            keys_of(&body),
            BTreeSet::from(["expectedVersion".to_owned(), "values".to_owned()])
        );
        assert_eq!(body["expectedVersion"], 2);
        assert!(
            submission_body(&SubmissionInput {
                expected_version: 0,
                values: serde_json::json!({"note": "done"}),
            })
            .is_err()
        );
        assert!(
            submission_body(&SubmissionInput {
                expected_version: 2,
                values: serde_json::json!({"Bad Name": "done"}),
            })
            .is_err()
        );
        assert!(
            submission_body(&SubmissionInput {
                expected_version: 2,
                values: serde_json::json!(["note"]),
            })
            .is_err()
        );
    }

    #[test]
    fn keys_hold_across_retry_and_separate_bodies() {
        let body = generate_body(&GenerateInput {
            source: source(),
            instruction: "Draft".to_owned(),
            synthetic_row_count: Some(2),
        })
        .expect("body")
        .to_string();
        let first = generate_key(&body);
        assert_eq!(first, generate_key(&body));
        assert!(valid_command_key(&first));
        let other = generate_body(&GenerateInput {
            source: source(),
            instruction: "Draft a different menu".to_owned(),
            synthetic_row_count: Some(2),
        })
        .expect("other body")
        .to_string();
        assert_ne!(first, generate_key(&other));
        assert_eq!(publish_key(true, &body), publish_key(true, &body));
        assert_ne!(publish_key(true, &body), publish_key(false, &body));
        assert_eq!(
            review_key("shift-record", &body),
            review_key("shift-record", &body)
        );
        assert_ne!(
            review_key("shift-record", &body),
            review_key("other-menu", &body)
        );
        assert_eq!(
            submission_key("shift-record", &body),
            submission_key("shift-record", &body)
        );
    }

    fn generation_reply() -> String {
        r#"{"data":{"draft":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":2,"state":"draft","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","required":true,"extensionField":"shift.note"},{"name":"hours","label":"Hours","kind":"number","required":false,"extensionField":"shift.hours"}]},"provenance":{"snapshotId":"snap-1","funding":"byok","provider":"prov","model":"m1","feature":"menu-generation","connectionId":null,"revision":3,"settingsVersion":1,"sourceVersion":2}},"funding":"byok","provider":"prov","model":"m1","inputTokens":120,"outputTokens":45}}"#
            .to_owned()
    }

    fn gate_reply() -> String {
        r#"{"data":{"assessment":{"menuId":"shift-record","companyId":"company","publishedVersion":2,"draftVersion":3,"impact":{"level":"medium","reasons":["field-added"]},"contentHash":"abc"},"decision":"publish-approved","actorId":"actor-1","hasPublishPermission":true,"versionInUse":2,"outcome":"allowed","reason":"approved-to-publish"}}"#
            .to_owned()
    }

    #[test]
    fn generate_posts_origin_key_and_checks_receipt() {
        let stub = Stub::new(vec![reply(200, &generation_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let record = run(port.generate(&GenerateInput {
            source: source(),
            instruction: "Draft".to_owned(),
            synthetic_row_count: Some(2),
        }))
        .expect("generation record");
        assert_eq!(record.funding, "byok");
        assert_eq!(record.provider, "prov");
        assert_eq!(record.model, "m1");
        assert_eq!(record.input_tokens, 120);
        assert_eq!(record.output_tokens, 45);
        assert_eq!(record.draft.definition.id, "shift-record");
        assert_eq!(record.draft.definition.fields.len(), 2);
        assert_eq!(record.draft.provenance.source_version, 2);
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        let (method, url, headers, body) = &calls[0];
        assert_eq!(method, "POST");
        assert_eq!(
            url,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/generate"
        );
        assert_eq!(header(headers, "origin"), Some("http://127.0.0.1:4100"));
        assert_eq!(
            header(headers, "idempotency-key"),
            Some(generate_key(body).as_str())
        );
        assert!(valid_command_key(
            header(headers, "idempotency-key").expect("key")
        ));
    }

    #[test]
    fn send_headers_strip_context_claims_but_keep_selector_cookie_and_derived_origin() {
        let stub = Stub::new(vec![reply(200, &generation_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-context-company".to_owned(), "forged".to_owned()),
                ("X-ERPX-Context-Actor".to_owned(), "forged".to_owned()),
                ("x-erpx-requested-company".to_owned(), "company".to_owned()),
                ("cookie".to_owned(), "session=1".to_owned()),
                ("origin".to_owned(), "https://evil.example".to_owned()),
            ],
            stub,
        );
        run(port.generate(&GenerateInput {
            source: source(),
            instruction: "Draft".to_owned(),
            synthetic_row_count: None,
        }))
        .expect("generation record");
        let calls = seen.calls.lock().expect("calls");
        let headers = &calls[0].2;
        assert!(
            headers
                .iter()
                .all(|(name, _)| !name.to_ascii_lowercase().starts_with("x-erpx-context-"))
        );
        assert_eq!(header(headers, "x-erpx-requested-company"), Some("company"));
        assert_eq!(header(headers, "cookie"), Some("session=1"));
        assert_eq!(header(headers, "origin"), Some("http://127.0.0.1:4100"));
    }

    #[test]
    fn send_headers_strip_stale_workspace_scope_and_dedupe_requested_company() {
        let stub = Stub::new(vec![reply(200, &generation_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                (
                    "x-erpx-workspace-branch".to_owned(),
                    "stale-branch".to_owned(),
                ),
                (
                    "X-ERPX-Workspace-Department".to_owned(),
                    "stale-department".to_owned(),
                ),
                ("x-erpx-requested-company".to_owned(), "stale-co".to_owned()),
                ("authorization".to_owned(), "Bearer token".to_owned()),
                ("cookie".to_owned(), "session=1".to_owned()),
                ("x-erpx-requested-company".to_owned(), "company".to_owned()),
            ],
            stub,
        );
        run(port.generate(&GenerateInput {
            source: source(),
            instruction: "Draft".to_owned(),
            synthetic_row_count: None,
        }))
        .expect("generation record");
        let calls = seen.calls.lock().expect("calls");
        let headers = &calls[0].2;
        assert_eq!(header(headers, "x-erpx-workspace-branch"), None);
        assert_eq!(header(headers, "x-erpx-workspace-department"), None);
        let requested: Vec<&str> = headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-requested-company"))
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(requested, vec!["company"]);
        assert_eq!(header(headers, "authorization"), Some("Bearer token"));
        assert_eq!(header(headers, "cookie"), Some("session=1"));
    }

    #[test]
    fn send_headers_strip_stale_context_record_on_get_and_post() {
        let held = || {
            vec![
                ("X-ERPX-CONTEXT-RECORD".to_owned(), "stale-1".to_owned()),
                ("x-erpx-context-record".to_owned(), "stale-2".to_owned()),
                ("X-ErPx-CoNtExT-ReCoRd".to_owned(), "stale-3".to_owned()),
                ("x-erpx-context-company".to_owned(), "forged".to_owned()),
                ("authorization".to_owned(), "Bearer token".to_owned()),
                ("cookie".to_owned(), "session=1".to_owned()),
                ("x-erpx-requested-company".to_owned(), "stale-co".to_owned()),
                ("x-erpx-requested-company".to_owned(), "company".to_owned()),
            ]
        };
        fn records<'a>(headers: &'a [(String, String)]) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-record"))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        let assert_clean = |headers: &[(String, String)]| {
            assert_eq!(records(headers), Vec::<&str>::new());
            assert!(
                headers
                    .iter()
                    .all(|(name, _)| !name.to_ascii_lowercase().starts_with("x-erpx-context-"))
            );
            assert_eq!(header(headers, "authorization"), Some("Bearer token"));
            assert_eq!(header(headers, "cookie"), Some("session=1"));
            assert_eq!(header(headers, "x-erpx-requested-company"), Some("company"));
            assert_eq!(header(headers, "origin"), Some("http://127.0.0.1:4100"));
        };
        let stub = Stub::new(vec![reply(200, &generation_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", held(), stub);
        run(port.generate(&GenerateInput {
            source: source(),
            instruction: "Draft".to_owned(),
            synthetic_row_count: None,
        }))
        .expect("generation record");
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls[0].0, "POST");
        assert_clean(&calls[0].2);
        assert!(header(&calls[0].2, "idempotency-key").is_some());
        drop(calls);
        let pending = r#"{"data":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":3,"state":"draft","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","required":true,"extensionField":"shift.note"}]},"gate":{"assessment":{"menuId":"shift-record","companyId":"company","publishedVersion":2,"draftVersion":3,"impact":{"level":"low","reasons":["title-changed"]},"contentHash":"abc"},"decision":"pending","actorId":null,"hasPublishPermission":true,"versionInUse":2,"outcome":"requires-review","reason":"awaiting-decision"}}}"#;
        let stub = Stub::new(vec![reply(200, pending)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", held(), stub);
        run(port.pending_review("shift-record")).expect("pending review");
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls[0].0, "GET");
        assert_clean(&calls[0].2);
        assert_eq!(header(&calls[0].2, "idempotency-key"), None);
    }

    #[test]
    fn generate_denial_surfaces_permission_code() {
        let denied = r#"{"error":{"code":"MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED","message":"Generating a supplementary menu draft requires menu publish permission."}}"#;
        let stub = Stub::new(vec![reply(403, denied)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error = run(port.generate(&GenerateInput {
            source: source(),
            instruction: "Draft".to_owned(),
            synthetic_row_count: None,
        }))
        .expect_err("denial");
        assert!(matches!(error, MenuEditorError::Forbidden(_)), "{error:?}");
        assert!(
            error
                .to_string()
                .contains("MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED")
        );
        assert!(
            error
                .to_string()
                .contains("requires menu publish permission")
        );
    }

    #[test]
    fn publish_gate_parsed_and_unknown_outcome_rejected() {
        let stub = Stub::new(vec![reply(200, &gate_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let gate = run(port.publish(&PublishInput {
            draft: source(),
            decision: "publish-approved".to_owned(),
            version_in_use: Some(2),
        }))
        .expect("gate");
        assert_eq!(gate.outcome, "allowed");
        assert_eq!(gate.reason, "approved-to-publish");
        assert_eq!(gate.published_version, 2);
        assert_eq!(gate.draft_version, 3);
        assert_eq!(gate.reasons, vec!["field-added".to_owned()]);
        let calls = seen.calls.lock().expect("calls");
        assert!(calls[0].1.ends_with("/agent/supplementary-menus/publish"));
        assert_eq!(header(&calls[0].2, "origin"), Some("http://127.0.0.1:4100"));
        drop(calls);
        let bogus = gate_reply().replace("\"allowed\"", "\"published\"");
        let stub = Stub::new(vec![reply(200, &bogus)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error = run(port.publish(&PublishInput {
            draft: source(),
            decision: "publish-approved".to_owned(),
            version_in_use: Some(2),
        }))
        .expect_err("unknown outcome");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
    }

    #[test]
    fn publish_gate_parses_money_write_denied_reason() {
        let body = gate_reply()
            .replace("\"allowed\"", "\"denied\"")
            .replace("\"approved-to-publish\"", "\"money-write-denied\"");
        let stub = Stub::new(vec![reply(200, &body)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let gate = run(port.publish(&PublishInput {
            draft: source(),
            decision: "publish-approved".to_owned(),
            version_in_use: Some(2),
        }))
        .expect("money denied gate");
        assert_eq!(gate.outcome, "denied");
        assert_eq!(gate.reason, "money-write-denied");
    }

    #[test]
    fn publish_gate_rejects_allowed_without_approval_proof() {
        let publish = |body: String| {
            let stub = Stub::new(vec![reply(200, &body)]);
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
            run(port.publish(&PublishInput {
                draft: source(),
                decision: "publish-approved".to_owned(),
                version_in_use: Some(2),
            }))
        };
        for body in [
            gate_reply().replace("\"approved-to-publish\"", "\"publish-denied\""),
            gate_reply().replace(
                "\"decision\":\"publish-approved\"",
                "\"decision\":\"pending\"",
            ),
            gate_reply().replace(
                "\"hasPublishPermission\":true",
                "\"hasPublishPermission\":false",
            ),
            gate_reply().replace("\"actorId\":\"actor-1\"", "\"actorId\":null"),
            gate_reply().replace("\"actorId\":\"actor-1\"", "\"actorId\":\"  \""),
            gate_reply().replace("\"versionInUse\":2", "\"versionInUse\":9"),
        ] {
            let error = publish(body).expect_err("allowed without approval proof rejected");
            assert!(
                matches!(error, MenuEditorError::Unavailable(_)),
                "{error:?}"
            );
        }
        for reason in [
            "approval-route-not-satisfied",
            "self-approval-denied",
            "invalid-approval-routes",
        ] {
            let denied_reason = format!("\"{reason}\"");
            let body = gate_reply()
                .replace("\"allowed\"", "\"denied\"")
                .replace("\"approved-to-publish\"", denied_reason.as_str());
            let gate = publish(body).expect("approval-route denial parsed");
            assert_eq!(gate.outcome, "denied");
            assert_eq!(gate.reason, reason);
        }
    }

    #[test]
    fn reply_from_other_company_never_enters_scope() {
        let held = || {
            vec![
                (
                    "x-erpx-requested-company".to_owned(),
                    "other-company".to_owned(),
                ),
                ("x-erpx-requested-company".to_owned(), "company".to_owned()),
            ]
        };
        let input = || PublishInput {
            draft: source(),
            decision: "publish-approved".to_owned(),
            version_in_use: Some(2),
        };
        let stub = Stub::new(vec![reply(200, &gate_reply())]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", held(), stub);
        assert!(run(port.publish(&input())).is_ok());
        for body in [
            gate_reply().replace(
                "\"companyId\":\"company\"",
                "\"companyId\":\"other-company\"",
            ),
            gate_reply().replace("\"menuId\":\"shift-record\"", "\"menuId\":\"other-menu\""),
        ] {
            let stub = Stub::new(vec![reply(200, &body)]);
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", held(), stub);
            let error = run(port.publish(&input())).expect_err("foreign gate rejected");
            assert!(
                matches!(error, MenuEditorError::Unavailable(_)),
                "{error:?}"
            );
            assert!(!error.to_string().contains("other-company"));
        }
        let pending = r#"{"data":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":3,"state":"draft","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","required":true,"extensionField":"shift.note"}]},"gate":{"assessment":{"menuId":"shift-record","companyId":"company","publishedVersion":2,"draftVersion":3,"impact":{"level":"low","reasons":["title-changed"]},"contentHash":"abc"},"decision":"pending","actorId":null,"hasPublishPermission":true,"versionInUse":2,"outcome":"requires-review","reason":"awaiting-decision"}}}"#;
        let foreign_pending = pending.replace(
            "\"companyId\":\"company\"",
            "\"companyId\":\"other-company\"",
        );
        let stub = Stub::new(vec![reply(200, &foreign_pending)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", held(), stub);
        let error = run(port.pending_review("shift-record")).expect_err("foreign pending rejected");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        assert!(!error.to_string().contains("other-company"));
        let receipt = r#"{"data":{"menuId":"shift-record","companyId":"company","version":2,"collection":"ext_shift_records","values":{"note":"done"},"extensionValues":{"shift.note":"done"}}}"#;
        let foreign_receipt = receipt.replace(
            "\"companyId\":\"company\"",
            "\"companyId\":\"other-company\"",
        );
        let stub = Stub::new(vec![reply(200, &foreign_receipt)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", held(), stub);
        let error = run(port.submit(
            "shift-record",
            &SubmissionInput {
                expected_version: 2,
                values: serde_json::json!({"note": "done"}),
            },
        ))
        .expect_err("foreign receipt rejected");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        let rows = r#"{"data":{"items":[{"id":7,"menuId":"shift-record","companyId":"company","version":2,"actorId":"actor-1","values":{"note":"done"}}]}}"#;
        let foreign_rows = rows.replace(
            "\"companyId\":\"company\"",
            "\"companyId\":\"other-company\"",
        );
        let stub = Stub::new(vec![reply(200, &foreign_rows)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", held(), stub);
        let error =
            run(port.list_submissions("shift-record", 2)).expect_err("foreign rows rejected");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
    }

    #[test]
    fn pending_review_parses_definition_and_gate() {
        let body = r#"{"data":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":3,"state":"draft","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","required":true,"extensionField":"shift.note"}]},"gate":{"assessment":{"menuId":"shift-record","companyId":"company","publishedVersion":2,"draftVersion":3,"impact":{"level":"low","reasons":["title-changed"]},"contentHash":"abc"},"decision":"pending","actorId":null,"hasPublishPermission":true,"versionInUse":2,"outcome":"requires-review","reason":"awaiting-decision"}}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let pending = run(port.pending_review("shift-record")).expect("pending review");
        assert_eq!(pending.definition.version, 3);
        assert_eq!(pending.definition.fields.len(), 1);
        assert_eq!(pending.gate.outcome, "requires-review");
        assert_eq!(pending.gate.version_in_use, 2);
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/shift-record/pending-review"));
        assert_eq!(header(&calls[0].2, "origin"), Some("http://127.0.0.1:4100"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), None);
    }

    #[test]
    fn pending_review_parses_disabled_definition_state() {
        let body = r#"{"data":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":3,"state":"disabled","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","required":true,"extensionField":"shift.note"}]},"gate":{"assessment":{"menuId":"shift-record","companyId":"company","publishedVersion":2,"draftVersion":3,"impact":{"level":"low","reasons":["title-changed"]},"contentHash":"abc"},"decision":"pending","actorId":null,"hasPublishPermission":true,"versionInUse":2,"outcome":"requires-review","reason":"awaiting-decision"}}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let pending = run(port.pending_review("shift-record")).expect("pending review");
        assert_eq!(pending.definition.state, "disabled");
    }

    #[test]
    fn submission_posts_and_checks_receipt() {
        let body = r#"{"data":{"menuId":"shift-record","companyId":"company","version":2,"collection":"ext_shift_records","values":{"note":"done","hours":4},"extensionValues":{"shift.note":"done","shift.hours":4}}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let receipt = run(port.submit(
            "shift-record",
            &SubmissionInput {
                expected_version: 2,
                values: serde_json::json!({"note": "done", "hours": 4}),
            },
        ))
        .expect("receipt");
        assert_eq!(receipt.version, 2);
        assert_eq!(receipt.collection, "ext_shift_records");
        assert_eq!(receipt.values["note"], "done");
        let calls = seen.calls.lock().expect("calls");
        assert!(calls[0].1.ends_with("/shift-record/submissions"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(sent["expectedVersion"], 2);
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some(submission_key("shift-record", &calls[0].3).as_str())
        );
        drop(calls);
        let mismatched = body.replace("\"version\":2", "\"version\":3");
        let stub = Stub::new(vec![reply(200, &mismatched)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error = run(port.submit(
            "shift-record",
            &SubmissionInput {
                expected_version: 2,
                values: serde_json::json!({"note": "done"}),
            },
        ))
        .expect_err("version mismatch");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        let core_bound = body.replace(
            "\"collection\":\"ext_shift_records\"",
            "\"collection\":\"records.core\"",
        );
        let stub = Stub::new(vec![reply(200, &core_bound)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error = run(port.submit(
            "shift-record",
            &SubmissionInput {
                expected_version: 2,
                values: serde_json::json!({"note": "done"}),
            },
        ))
        .expect_err("core collection receipt");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
    }

    fn workspace_context() -> Context {
        Context::new(
            "company",
            "assignment-1",
            1,
            1,
            Some("main".to_owned()),
            None,
        )
        .expect("workspace context")
    }

    fn workspace_input() -> WorkspaceSubmissionInput {
        WorkspaceSubmissionInput {
            workspace: "hr".to_owned(),
            form: "leave-form".to_owned(),
            expected_menu_version: 3,
            expected_document_version: 7,
            values: serde_json::json!({"note": "done", "days": 2}),
            nonce: "nonce-1".to_owned(),
        }
    }

    #[test]
    fn workspace_submission_unconfigured_writes_nothing() {
        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error = run(port.submit_workspace_form(&workspace_input()))
            .expect_err("unconfigured workspace submission");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        assert!(seen.calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn workspace_submission_posts_exact_wire_shape_and_actor() {
        let body = r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-requested-company".to_owned(), "company".to_owned()),
                ("x-erpx-context-company".to_owned(), "forged".to_owned()),
                ("x-erpx-receipt-version".to_owned(), "1".to_owned()),
                ("cookie".to_owned(), "session=1".to_owned()),
            ],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        let receipt = run(port.submit_workspace_form(&workspace_input())).expect("receipt");
        assert_eq!(receipt.menu_id, "leave-menu");
        assert_eq!(receipt.company_id, "company");
        assert_eq!(receipt.version, 3);
        assert_eq!(receipt.collection, "ext_leave");
        assert!(
            receipt
                .values
                .as_object()
                .is_some_and(|values| values.is_empty())
        );
        assert!(
            receipt
                .extension_values
                .as_object()
                .is_some_and(|values| values.is_empty())
        );
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/workspaces/hr/forms/leave-form/submissions"
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(
            keys_of(&sent),
            BTreeSet::from([
                "expectedDocumentVersion".to_owned(),
                "expectedMenuVersion".to_owned(),
                "values".to_owned(),
            ])
        );
        assert_eq!(sent["expectedMenuVersion"], 3);
        assert_eq!(sent["expectedDocumentVersion"], 7);
        assert_eq!(sent["values"]["days"], 2);
        let headers = &calls[0].2;
        assert_eq!(
            header(headers, "idempotency-key"),
            Some(
                workspace_submission_key("acme", "hr", "leave-form", "nonce-1", &calls[0].3)
                    .as_str()
            )
        );
        assert_eq!(
            headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-receipt-version"))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            vec!["2"]
        );
        assert_eq!(header(headers, "x-erpx-context-user"), Some("actor-1"));
        assert_eq!(header(headers, "x-erpx-context-company"), Some("company"));
        assert_eq!(
            header(headers, "x-erpx-context-assignment"),
            Some("assignment-1")
        );
        assert_eq!(header(headers, "x-erpx-workspace-branch"), Some("main"));
        assert_eq!(header(headers, "cookie"), Some("session=1"));
    }

    #[test]
    fn workspace_submission_rejects_scope_version_and_conflict_without_write() {
        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let scoped = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-requested-company".to_owned(), "other".to_owned())],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(scoped.submit_workspace_form(&workspace_input()))
            .expect_err("company scope mismatch");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let mut bad = workspace_input();
        bad.expected_document_version = 0;
        let error = run(port.submit_workspace_form(&bad)).expect_err("bad document version");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![reply(
            409,
            r#"{"error":{"code":"VERSION_CONFLICT","message":"stale"}}"#,
        )]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(port.submit_workspace_form(&workspace_input()))
            .expect_err("conflicting workspace submission");
        assert!(matches!(error, MenuEditorError::Conflict(_)), "{error:?}");

        let stale = r#"{"data":{"menuId":"leave-menu","companyId":"company","version":9,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#;
        let stub = Stub::new(vec![reply(200, stale)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error =
            run(port.submit_workspace_form(&workspace_input())).expect_err("stale receipt version");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );

        for stale in [
            r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"other","formId":"leave-form","actorId":"actor-1"}}"#,
            r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"other-form","actorId":"actor-1"}}"#,
            r#"{"data":{"menuId":"leave-menu","companyId":"other-company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#,
        ] {
            let stub = Stub::new(vec![reply(200, stale)]);
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
                .with_workspace_actor(workspace_context(), "actor-1");
            let error = run(port.submit_workspace_form(&workspace_input()))
                .expect_err("stale receipt scope");
            assert!(
                matches!(error, MenuEditorError::Unavailable(_)),
                "{error:?}"
            );
        }
    }

    #[test]
    fn workspace_submission_key_binds_payload_and_rejects_blank_nonce() {
        let ok = r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#;
        let stub = Stub::new(vec![reply(200, ok), reply(200, ok), reply(200, ok)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        run(port.submit_workspace_form(&workspace_input())).expect("first receipt");
        run(port.submit_workspace_form(&workspace_input())).expect("retry receipt");
        let mut edited = workspace_input();
        edited.values = serde_json::json!({"note": "done", "days": 3});
        run(port.submit_workspace_form(&edited)).expect("edited receipt");
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls.len(), 3);
        let keys: Vec<Option<String>> = calls
            .iter()
            .map(|call| header(&call.2, "idempotency-key").map(str::to_owned))
            .collect();
        assert_eq!(keys[0], keys[1]);
        assert_ne!(keys[0], keys[2]);
        drop(calls);
        for nonce in ["", "  "] {
            let mut blank = workspace_input();
            blank.nonce = nonce.to_owned();
            let error = run(port.submit_workspace_form(&blank)).expect_err("blank nonce");
            assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        }
        assert_eq!(seen.calls.lock().expect("calls").len(), 3);
        drop(seen);

        let stale = r#"{"data":{"menuId":"leave-menu","companyId":"company","version":9,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#;
        let stub = Stub::new(vec![reply(200, stale)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error =
            run(port.submit_workspace_form(&workspace_input())).expect_err("malformed success");
        let sent = serde_json::json!({
            "expectedDocumentVersion": 7,
            "expectedMenuVersion": 3,
            "values": serde_json::json!({"note": "done", "days": 2}),
        })
        .to_string();
        let key = workspace_submission_key("acme", "hr", "leave-form", "nonce-1", &sent);
        let needle = format!("idempotency-key {key}");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains(needle.as_str())),
            "{error:?}"
        );
    }

    #[test]
    fn workspace_submission_rejects_malformed_proof_without_downgrade() {
        let sent = serde_json::json!({
            "expectedDocumentVersion": 7,
            "expectedMenuVersion": 3,
            "values": serde_json::json!({"note": "done", "days": 2}),
        })
        .to_string();
        let key = workspace_submission_key("acme", "hr", "leave-form", "nonce-1", &sent);
        let needle = format!("idempotency-key {key}");
        for malformed in [
            r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form"}}"#,
            r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-2"}}"#,
            r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1","unexpected":true}}"#,
            r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"records.core","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#,
            r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"_core_records","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#,
            r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"Ext_Leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#,
        ] {
            let stub = Stub::new(vec![reply(200, malformed)]);
            let seen = stub.clone();
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
                .with_workspace_actor(workspace_context(), "actor-1");
            let error = run(port.submit_workspace_form(&workspace_input()))
                .expect_err("malformed proof rejected");
            assert!(
                matches!(&error, MenuEditorError::Unavailable(message) if message.contains(needle.as_str())),
                "{error:?}"
            );
            let calls = seen.calls.lock().expect("calls");
            assert_eq!(calls.len(), 1);
            assert_eq!(header(&calls[0].2, "x-erpx-receipt-version"), Some("2"));
            drop(calls);
        }
    }

    #[test]
    fn workspace_submission_failure_returns_no_receipt() {
        let sent = serde_json::json!({
            "expectedDocumentVersion": 7,
            "expectedMenuVersion": 3,
            "values": serde_json::json!({"note": "done", "days": 2}),
        })
        .to_string();
        let key = workspace_submission_key("acme", "hr", "leave-form", "nonce-1", &sent);
        let needle = format!("idempotency-key {key}");
        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(port.submit_workspace_form(&workspace_input()))
            .expect_err("transport failure yields no receipt");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains(needle.as_str())),
            "{error:?}"
        );
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
        drop(seen);
        let stub = Stub::new(vec![reply(
            422,
            r#"{"error":{"code":"VALIDATION_FAILED","message":"bad values"}}"#,
        )]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(port.submit_workspace_form(&workspace_input()))
            .expect_err("invalid submission yields no receipt");
        assert!(
            matches!(&error, MenuEditorError::Invalid(message) if message.contains(needle.as_str())),
            "{error:?}"
        );
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
    }

    #[test]
    fn workspace_submission_unknown_session_expiry_keeps_outcome_unknown() {
        let sent = serde_json::json!({
            "expectedDocumentVersion": 7,
            "expectedMenuVersion": 3,
            "values": serde_json::json!({"note": "done", "days": 2}),
        })
        .to_string();
        let key = workspace_submission_key("acme", "hr", "leave-form", "nonce-1", &sent);
        let needle = format!("idempotency-key {key}");
        let stub = Stub::new(vec![reply(
            503,
            r#"{"error":{"code":"SESSION_EXPIRED","message":"session gone"}}"#,
        )]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(port.submit_workspace_form(&workspace_input()))
            .expect_err("unknown session expiry after write attempt");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains(needle.as_str())),
            "{error:?}"
        );
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
        drop(seen);
        let stub = Stub::new(vec![reply(
            401,
            r#"{"error":{"code":"SESSION_EXPIRED","message":"session gone"}}"#,
        )]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(port.submit_workspace_form(&workspace_input()))
            .expect_err("rejected session expiry");
        assert!(matches!(error, MenuEditorError::Unauthorized), "{error:?}");
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
    }

    #[test]
    fn workspace_submission_guard_blocks_stale_and_allows_current() {
        let ok = r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#;
        let stub = Stub::new(vec![reply(200, ok)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let guard = port.submission_guard();
        let stamp = guard.stamp();
        assert!(guard.is_current(stamp));
        let receipt = run(port.submit_workspace_form_if_current(&workspace_input(), &guard, stamp))
            .expect("current guarded receipt");
        assert_eq!(receipt.version, 3);
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
        drop(seen);
        let before = guard.stamp();
        port.invalidate_submissions();
        assert_ne!(guard.stamp(), before);
        assert!(!guard.is_current(before));

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let guard = port.submission_guard();
        let stamp = guard.stamp();
        guard.invalidate();
        let error = run(port.submit_workspace_form_if_current(&workspace_input(), &guard, stamp))
            .expect_err("stale guarded submission");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains("stale or malformed submission receipt")),
            "{error:?}"
        );
        assert!(seen.calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn workspace_submission_guard_rejects_response_after_invalidation_during_post() {
        let ok = r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#;
        let guard = SubmissionGuard::new();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let flip = Flip {
            guard: guard.clone(),
            calls: calls.clone(),
            body: ok.to_owned(),
        };
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], flip)
            .with_workspace_actor(workspace_context(), "actor-1")
            .with_submission_guard(guard.clone());
        let error = run(port.submit_workspace_form(&workspace_input()))
            .expect_err("response after invalidation rejected");
        let sent = serde_json::json!({
            "expectedDocumentVersion": 7,
            "expectedMenuVersion": 3,
            "values": serde_json::json!({"note": "done", "days": 2}),
        })
        .to_string();
        let key = workspace_submission_key("acme", "hr", "leave-form", "nonce-1", &sent);
        let needle = format!("idempotency-key {key}");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains("stale or malformed submission receipt") && message.contains(needle.as_str())),
            "{error:?}"
        );
        assert_eq!(calls.lock().expect("calls").len(), 1);
    }

    #[test]
    fn published_workspace_gets_scoped_envelope_url_and_fails_closed() {
        let envelope = r#"{"menuVersion":3,"pageId":"page-main","document":{"id":"workspace-shift","title":"Shift workspace","version":1,"pages":[{"id":"page-main","title":"Main","route":"ext/shift-record","nodes":[{"kind":"form","id":"node-form","label":"Shift note","fieldIds":["note"]}]}]}}"#;
        let body = format!("{{\"data\":{envelope}}}");
        let stub = Stub::new(vec![reply(200, &body)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-requested-company".to_owned(), "company".to_owned()),
                ("x-erpx-context-company".to_owned(), "forged".to_owned()),
                ("cookie".to_owned(), "session=1".to_owned()),
            ],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        let wire = port
            .published_workspace("shift-record")
            .expect("published workspace");
        assert_eq!(
            serde_json::from_str::<Value>(&wire).expect("wire value"),
            serde_json::from_str::<Value>(envelope).expect("envelope value")
        );
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/shift-record/published/workspace"
        );
        assert_eq!(
            header(&calls[0].2, "x-erpx-requested-company"),
            Some("company")
        );
        assert_eq!(header(&calls[0].2, "cookie"), Some("session=1"));
        assert_eq!(header(&calls[0].2, "origin"), Some("http://127.0.0.1:4100"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), None);
        assert!(
            calls[0]
                .2
                .iter()
                .all(|(name, _)| !name.to_ascii_lowercase().starts_with("x-erpx-context-"))
        );
        drop(calls);
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-requested-company".to_owned(), "company".to_owned())],
            stub,
        );
        assert_eq!(
            port.published_workspace("shift-record"),
            Err(PUBLISHED_WORKSPACE_UNAVAILABLE.to_owned())
        );
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![(
                "x-erpx-requested-company".to_owned(),
                "other-company".to_owned(),
            )],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        assert_eq!(
            port.published_workspace("shift-record"),
            Err(PUBLISHED_WORKSPACE_UNAVAILABLE.to_owned())
        );
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#,
        )]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        assert_eq!(
            port.published_workspace("shift-record"),
            Err(PUBLISHED_WORKSPACE_UNAVAILABLE.to_owned())
        );

        let absent = envelope.replace("\"pageId\":\"page-main\"", "\"pageId\":\"page-absent\"");
        let stub = Stub::new(vec![reply(200, &format!("{{\"data\":{absent}}}"))]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        assert_eq!(
            port.published_workspace("shift-record"),
            Err(PUBLISHED_WORKSPACE_UNAVAILABLE.to_owned())
        );

        assert_eq!(
            Down.published_workspace("shift-record"),
            Err(PUBLISHED_WORKSPACE_UNAVAILABLE.to_owned())
        );
    }

    #[test]
    fn submission_rows_checked_against_version() {
        let body = r#"{"data":{"items":[{"id":7,"menuId":"shift-record","companyId":"company","version":2,"actorId":"actor-1","values":{"note":"done"}}]}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let rows = run(port.list_submissions("shift-record", 2)).expect("rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, 7);
        assert_eq!(rows[0].actor_id, "actor-1");
        let calls = seen.calls.lock().expect("calls");
        assert!(calls[0].1.ends_with("/shift-record/submissions?version=2"));
        drop(calls);
        let wrong = body.replace("\"version\":2", "\"version\":9");
        let stub = Stub::new(vec![reply(200, &wrong)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error =
            run(port.list_submissions("shift-record", 2)).expect_err("row version mismatch");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        assert!(run(port.list_submissions("shift-record", 0)).is_err());
    }

    #[test]
    fn parse_definition_rejects_core_bindings() {
        let mut core_collection = source();
        core_collection["storage"]["collection"] = serde_json::json!("core_shift_records");
        assert!(parse_definition(&core_collection).is_err());
        let mut core_field = source();
        core_field["fields"][0]["extensionField"] = serde_json::json!("core.note");
        assert!(parse_definition(&core_field).is_err());
        let mut bad_kind = source();
        bad_kind["fields"][0]["kind"] = serde_json::json!("richtext");
        assert!(parse_definition(&bad_kind).is_err());
        let mut duplicate = source();
        duplicate["fields"][1]["name"] = serde_json::json!("note");
        assert!(parse_definition(&duplicate).is_err());
        for extension_field in ["shift.core.note", "shift.note.core"] {
            let mut nested = source();
            nested["fields"][0]["extensionField"] = serde_json::json!(extension_field);
            assert!(parse_definition(&nested).is_err(), "{extension_field}");
        }
        let mut nested_collection = source();
        nested_collection["storage"]["collection"] = serde_json::json!("records.core");
        assert!(parse_definition(&nested_collection).is_err());
        let mut ext_collection = source();
        ext_collection["storage"]["collection"] = serde_json::json!("ext_core_records");
        assert!(parse_definition(&ext_collection).is_ok());
        assert!(parse_definition(&source()).is_ok());
    }

    #[test]
    fn duplicate_binding_copy_omits_approved() {
        let mut duplicate = source();
        duplicate["fields"][1]["extensionField"] = serde_json::json!("shift.note");
        let error = parse_definition(&duplicate).expect_err("duplicate binding rejected");
        match error {
            MenuEditorError::Invalid(message) => {
                assert_eq!(
                    message,
                    "Provide a distinct extension field for every supplementary menu field."
                );
                assert!(!message.contains("approved"));
            }
            other => panic!("unexpected error {other:?}"),
        }
        let mut deferred = source();
        deferred["fields"][0]["extensionField"] = serde_json::json!("custom.note");
        assert!(parse_definition(&deferred).is_ok());
    }

    struct Down;

    impl MenuEditorPort for Down {}

    #[test]
    fn default_port_methods_are_unavailable() {
        let port = Down;
        let error = run(port.generate(&GenerateInput {
            source: source(),
            instruction: "Draft".to_owned(),
            synthetic_row_count: None,
        }))
        .expect_err("unavailable");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        let error = run(port.pending_review("shift-record")).expect_err("unavailable");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        let error = run(port.permission_impact(
            "shift-record",
            &PermissionImpactInput {
                definition: source(),
            },
        ))
        .expect_err("unavailable");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
    }

    fn impact_reply() -> String {
        r#"{"data":{"menuId":"shift-record","companyId":"company","assessment":{"menuId":"shift-record","companyId":"company","publishedVersion":2,"draftVersion":3,"impact":{"level":"high","reasons":["audience-narrowed"]},"contentHash":"abc"},"affectedFields":[{"name":"note","sensitive":false,"added":false,"removed":false,"readLost":["*"],"readGained":["managers"],"writeLost":["*"],"writeGained":["managers"],"exportLost":["*"],"exportGained":["managers"]},{"name":"amount","sensitive":true,"added":true,"removed":false,"readLost":[],"readGained":["managers"],"writeLost":[],"writeGained":["managers"],"exportLost":[],"exportGained":["managers"]}],"deniedByChange":[{"field":"note","action":"write","sensitive":false,"tags":["*"]}],"gainedByChange":[{"field":"note","action":"write","sensitive":false,"tags":["managers"]},{"field":"amount","action":"write","sensitive":true,"tags":["managers"]}],"affectedRecords":1,"recordsExamined":2}}"#
            .to_owned()
    }

    #[test]
    fn permission_impact_body_is_closed() {
        let body = permission_impact_body(&PermissionImpactInput {
            definition: source(),
        })
        .expect("impact body");
        assert_eq!(keys_of(&body), BTreeSet::from(["definition".to_owned()]));
        assert_eq!(body["definition"]["id"], "shift-record");
        let mut forged = source();
        forged["actorId"] = serde_json::json!("forged");
        assert!(permission_impact_body(&PermissionImpactInput { definition: forged }).is_err());
    }

    #[test]
    fn permission_impact_posts_and_parses() {
        let stub = Stub::new(vec![reply(200, &impact_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let impact = run(port.permission_impact(
            "shift-record",
            &PermissionImpactInput {
                definition: source(),
            },
        ))
        .expect("impact");
        assert_eq!(impact.menu_id, "shift-record");
        assert_eq!(impact.company_id, "company");
        assert_eq!(impact.published_version, 2);
        assert_eq!(impact.draft_version, 3);
        assert_eq!(impact.impact_level, "high");
        assert_eq!(impact.reasons, vec!["audience-narrowed".to_owned()]);
        assert_eq!(impact.affected_fields.len(), 2);
        assert!(impact.affected_fields[1].sensitive && impact.affected_fields[1].added);
        assert_eq!(impact.denied_by_change[0].tags, vec!["*".to_owned()]);
        assert_eq!(impact.gained_by_change[1].field, "amount");
        assert!(impact.gained_by_change[1].sensitive);
        assert_eq!(impact.affected_records, 1);
        assert_eq!(impact.records_examined, 2);
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.ends_with("/shift-record/permission-impact"));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some(permission_impact_key("shift-record", &calls[0].3).as_str())
        );
        assert_eq!(header(&calls[0].2, "origin"), Some("http://127.0.0.1:4100"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(keys_of(&sent), BTreeSet::from(["definition".to_owned()]));
        drop(calls);
        let wrong_menu =
            impact_reply().replace("\"menuId\":\"shift-record\"", "\"menuId\":\"other\"");
        let stub = Stub::new(vec![reply(200, &wrong_menu)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error = run(port.permission_impact(
            "shift-record",
            &PermissionImpactInput {
                definition: source(),
            },
        ))
        .expect_err("menu mismatch");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        let bogus_action = impact_reply().replace("\"action\":\"write\"", "\"action\":\"publish\"");
        let stub = Stub::new(vec![reply(200, &bogus_action)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error = run(port.permission_impact(
            "shift-record",
            &PermissionImpactInput {
                definition: source(),
            },
        ))
        .expect_err("unknown action");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
    }

    fn workspace_document() -> Value {
        serde_json::json!({
            "id": "shift-workspace",
            "companyId": "company",
            "title": "Shift workspace",
            "version": 1,
            "state": "draft",
            "menuId": "shift-record",
            "pages": [{
                "id": "shift-main",
                "title": "Main",
                "route": "shifts/main",
                "children": [{
                    "id": "node-note",
                    "component": "menu_field_value",
                    "field": "note",
                    "label": "Note",
                    "children": [{
                        "id": "node-text",
                        "component": "text",
                        "text": "Shift notes"
                    }]
                }]
            }]
        })
    }

    fn workspace_generate_input() -> WorkspaceGenerateInput {
        WorkspaceGenerateInput {
            source: source(),
            workspace_draft: workspace_document(),
            instruction: "Draft a shift workspace".to_owned(),
            synthetic_row_count: None,
        }
    }

    fn workspace_reply() -> String {
        r#"{"data":{"workspaceDraft":{"definition":{"id":"shift-workspace","companyId":"company","title":"Shift workspace","version":1,"state":"draft","menuId":"shift-record","pages":[{"id":"shift-main","title":"Main","route":"shifts/main","children":[{"id":"node-note","component":"menu_field_value","field":"note","label":"Note"}]}]},"provenance":{"snapshotId":"snap-1","funding":"byok","provider":"prov","model":"m1","feature":"workspace-generation","connectionId":null,"revision":3,"settingsVersion":1,"sourceVersion":1,"menuVersion":2}}}}"#
            .to_owned()
    }

    #[test]
    fn workspace_generate_body_is_closed_and_requires_draft() {
        let body = workspace_generate_body(&workspace_generate_input()).expect("workspace body");
        assert_eq!(
            keys_of(&body),
            BTreeSet::from([
                "instruction".to_owned(),
                "source".to_owned(),
                "workspaceDraft".to_owned()
            ])
        );
        assert_eq!(body["workspaceDraft"]["id"], "shift-workspace");
        assert_eq!(body["workspaceDraft"]["pages"][0]["route"], "shifts/main");
        let counted = workspace_generate_body(&WorkspaceGenerateInput {
            synthetic_row_count: Some(3),
            ..workspace_generate_input()
        })
        .expect("workspace body with count");
        assert_eq!(counted["syntheticRowCount"], 3);
        for claim in ["actorId", "companyId", "hasPublishPermission", "funding"] {
            assert!(body.get(claim).is_none(), "closed body leaked {claim}");
        }
        let mut unknown = workspace_document();
        unknown["actorId"] = serde_json::json!("forged");
        assert!(
            workspace_generate_body(&WorkspaceGenerateInput {
                workspace_draft: unknown,
                ..workspace_generate_input()
            })
            .is_err()
        );
        let mut unbound = workspace_document();
        unbound["pages"][0]["children"][0]["field"] = serde_json::json!("amount");
        assert!(
            workspace_generate_body(&WorkspaceGenerateInput {
                workspace_draft: unbound,
                ..workspace_generate_input()
            })
            .is_err()
        );
        let mut core_route = workspace_document();
        core_route["pages"][0]["route"] = serde_json::json!("core/main");
        assert!(
            workspace_generate_body(&WorkspaceGenerateInput {
                workspace_draft: core_route,
                ..workspace_generate_input()
            })
            .is_err()
        );
        let mut wrong_menu = workspace_document();
        wrong_menu["menuId"] = serde_json::json!("other-menu");
        assert!(
            workspace_generate_body(&WorkspaceGenerateInput {
                workspace_draft: wrong_menu,
                ..workspace_generate_input()
            })
            .is_err()
        );
        let mut raw_props = workspace_document();
        raw_props["pages"][0]["children"][0]["props"] =
            serde_json::json!({"rows": [{"note": "secret"}]});
        assert!(
            workspace_generate_body(&WorkspaceGenerateInput {
                workspace_draft: raw_props,
                ..workspace_generate_input()
            })
            .is_err()
        );
    }

    #[test]
    fn workspace_generate_posts_and_parses() {
        let stub = Stub::new(vec![reply(200, &workspace_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let record =
            run(port.generate_workspace(&workspace_generate_input())).expect("workspace draft");
        assert_eq!(record.draft.definition.id, "shift-workspace");
        assert_eq!(record.draft.definition.state, "draft");
        assert_eq!(
            record.draft.provenance.feature,
            WORKSPACE_GENERATION_FEATURE
        );
        assert_eq!(record.draft.provenance.funding, "byok");
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/generate"
        );
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some(workspace_generate_key(&calls[0].3).as_str())
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(
            keys_of(&sent),
            BTreeSet::from([
                "instruction".to_owned(),
                "source".to_owned(),
                "workspaceDraft".to_owned()
            ])
        );
        drop(calls);
        for forged in [
            workspace_reply().replace("\"state\":\"draft\"", "\"state\":\"published\""),
            workspace_reply().replace(
                "\"version\":1,\"state\":\"draft\"",
                "\"version\":9,\"state\":\"draft\"",
            ),
            workspace_reply().replace("\"menuId\":\"shift-record\"", "\"menuId\":\"other\""),
            workspace_reply().replace("\"funding\":\"byok\"", "\"funding\":\"stolen\""),
            workspace_reply().replace(
                "\"feature\":\"workspace-generation\"",
                "\"feature\":\"menu-generation\"",
            ),
            workspace_reply().replace("\"sourceVersion\":1", "\"sourceVersion\":7"),
            generation_reply(),
        ] {
            let stub = Stub::new(vec![reply(200, &forged)]);
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
            let error = run(port.generate_workspace(&workspace_generate_input()))
                .expect_err("invalid workspace draft rejected");
            assert!(
                matches!(error, MenuEditorError::Unavailable(_)),
                "{error:?}"
            );
        }
    }

    fn evidence_reply() -> String {
        serde_json::json!({
            "data": {
                "invocations": [{
                    "id": "ai-1",
                    "session_id": "as-1",
                    "turn_id": "turn-1",
                    "company_id": "company",
                    "user_id": "user-1",
                    "agent_version_id": "av-1",
                    "question_digest": "q".repeat(64),
                    "sources_digest": "s".repeat(64),
                    "outcome": "succeeded",
                    "input_tokens": 12,
                    "output_tokens": 3,
                    "error": null,
                    "created_at": 1700000000000i64
                }, {
                    "id": "ai-2",
                    "turn_id": "turn-2",
                    "company_id": "company",
                    "agent_version_id": null,
                    "outcome": "failed",
                    "created_at": 1700000001000i64
                }],
                "sessions": []
            }
        })
        .to_string()
    }

    #[test]
    fn invocation_evidence_gets_scoped_url_and_parses_rows() {
        let stub = Stub::new(vec![reply(200, &evidence_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-requested-company".to_owned(), "company".to_owned())],
            stub,
        );
        let rows = run(port.invocation_evidence()).expect("evidence rows");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "ai-1");
        assert_eq!(rows[0].outcome, "succeeded");
        assert_eq!(rows[0].turn_id, "turn-1");
        assert_eq!(rows[0].created_at, 1700000000000);
        assert_eq!(rows[0].agent_version_id.as_deref(), Some("av-1"));
        assert_eq!(rows[1].agent_version_id, None);
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agents?view=evidence"
        );
        assert_eq!(header(&calls[0].2, "origin"), Some("http://127.0.0.1:4100"));
    }

    #[test]
    fn invocation_evidence_rejects_bad_outcome_scope_and_overflow() {
        for forged in [
            evidence_reply().replace("\"succeeded\"", "\"cancelled\""),
            evidence_reply().replace("\"company\"", "\"other\""),
            evidence_reply().replace("\"ai-1\"", "\"ai-2\""),
        ] {
            let stub = Stub::new(vec![reply(200, &forged)]);
            let port = HttpMenuEditorPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![("x-erpx-requested-company".to_owned(), "company".to_owned())],
                stub,
            );
            let error = run(port.invocation_evidence()).expect_err("malformed evidence rejected");
            assert!(
                matches!(error, MenuEditorError::Unavailable(_)),
                "{error:?}"
            );
        }
        let many: Vec<Value> = (0..=MAX_INVOCATIONS)
            .map(|n| serde_json::json!({"id": format!("ai-{n}"), "turn_id": "t", "company_id": "company", "agent_version_id": null, "outcome": "failed", "created_at": 1}))
            .collect();
        let body = serde_json::json!({"data": {"invocations": many}}).to_string();
        let stub = Stub::new(vec![reply(200, &body)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert!(run(port.invocation_evidence()).is_err());
    }

    #[test]
    fn default_invocation_evidence_is_unavailable() {
        let port = Down;
        let error = run(port.invocation_evidence()).expect_err("unavailable");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
    }

    #[test]
    fn default_workspace_generate_is_unavailable() {
        let port = Down;
        let error =
            run(port.generate_workspace(&workspace_generate_input())).expect_err("unavailable");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
    }

    fn publication_input() -> WorkspacePublicationInput {
        WorkspacePublicationInput {
            workspace: "hr".to_owned(),
            candidate_version: 3,
            expected_pointer_version: 2,
        }
    }

    fn publication_reply() -> String {
        r#"{"data":{"companyId":"company","workspaceId":"hr","menuId":"leave-menu","candidateVersion":3,"candidateHash":"candidate-hash","baselineVersion":2,"baselineHash":"baseline-hash","pointerVersion":3,"actorId":"actor-1"}}"#
            .to_owned()
    }

    fn publication_key_for(input: &WorkspacePublicationInput, rollback: bool) -> String {
        let body = workspace_publication_body(input)
            .expect("publication body")
            .to_string();
        workspace_publication_key(rollback, "acme", &input.workspace, &body)
    }

    #[test]
    fn workspace_publication_body_is_closed_and_bounded() {
        let body = workspace_publication_body(&publication_input()).expect("body");
        assert_eq!(
            keys_of(&body),
            BTreeSet::from([
                "candidateVersion".to_owned(),
                "expectedPointerVersion".to_owned()
            ])
        );
        assert_eq!(body["candidateVersion"], 3);
        assert_eq!(body["expectedPointerVersion"], 2);
        for claim in ["actorId", "companyId", "workspaceId", "rollback"] {
            assert!(body.get(claim).is_none(), "closed body leaked {claim}");
        }
        let mut edge = publication_input();
        edge.candidate_version = SAFE_INT;
        edge.expected_pointer_version = SAFE_INT;
        assert!(workspace_publication_body(&edge).is_ok());
        for candidate_version in [0, -1, SAFE_INT + 1] {
            let mut bad = publication_input();
            bad.candidate_version = candidate_version;
            assert!(
                workspace_publication_body(&bad).is_err(),
                "candidate {candidate_version}"
            );
        }
        for expected_pointer_version in [-1, SAFE_INT + 1] {
            let mut bad = publication_input();
            bad.expected_pointer_version = expected_pointer_version;
            assert!(
                workspace_publication_body(&bad).is_err(),
                "pointer {expected_pointer_version}"
            );
        }
        for workspace in ["", "  ", "hr ", "a/b", "a b", "a?b"] {
            let mut bad = publication_input();
            bad.workspace = workspace.to_owned();
            assert!(
                workspace_publication_body(&bad).is_err(),
                "workspace {workspace:?}"
            );
        }
        let mut long = publication_input();
        long.workspace = "x".repeat(MAX_ID_CHARS + 1);
        assert!(workspace_publication_body(&long).is_err());
    }

    #[test]
    fn workspace_publication_key_binds_operation_holding_workspace_and_body() {
        let input = publication_input();
        let body = workspace_publication_body(&input)
            .expect("body")
            .to_string();
        let key = workspace_publication_key(false, "acme", &input.workspace, &body);
        assert_eq!(key, workspace_publication_key(false, "acme", "hr", &body));
        assert!(valid_command_key(&key));
        assert_ne!(
            key,
            workspace_publication_key(true, "acme", &input.workspace, &body)
        );
        assert_ne!(
            key,
            workspace_publication_key(false, "other", &input.workspace, &body)
        );
        assert_ne!(
            key,
            workspace_publication_key(false, "acme", "other", &body)
        );
        assert_ne!(key, workspace_publication_key(false, "acme", "hr", "{}"));
    }

    #[test]
    fn publish_workspace_posts_exact_contract_and_parses_receipt() {
        let input = publication_input();
        let stub = Stub::new(vec![reply(200, &publication_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-requested-company".to_owned(), "company".to_owned()),
                ("x-erpx-context-company".to_owned(), "forged".to_owned()),
                ("x-erpx-context-user".to_owned(), "forged".to_owned()),
                ("origin".to_owned(), "https://evil.example".to_owned()),
                ("x-erpx-receipt-version".to_owned(), "1".to_owned()),
                (
                    "x-erpx-workspace-branch".to_owned(),
                    "stale-branch".to_owned(),
                ),
                ("cookie".to_owned(), "session=1".to_owned()),
            ],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        let receipt = run(port.publish_workspace(&input)).expect("publication receipt");
        assert_eq!(receipt.company_id, "company");
        assert_eq!(receipt.workspace_id, "hr");
        assert_eq!(receipt.menu_id, "leave-menu");
        assert_eq!(receipt.candidate_version, 3);
        assert_eq!(receipt.candidate_hash, "candidate-hash");
        assert_eq!(receipt.baseline_version, 2);
        assert_eq!(receipt.baseline_hash, "baseline-hash");
        assert_eq!(receipt.pointer_version, 3);
        assert_eq!(receipt.actor_id, "actor-1");
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/workspaces/hr/publications"
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(
            keys_of(&sent),
            BTreeSet::from([
                "candidateVersion".to_owned(),
                "expectedPointerVersion".to_owned()
            ])
        );
        assert_eq!(sent["candidateVersion"], 3);
        assert_eq!(sent["expectedPointerVersion"], 2);
        let headers = &calls[0].2;
        assert_eq!(
            header(headers, "idempotency-key"),
            Some(publication_key_for(&input, false).as_str())
        );
        assert_eq!(header(headers, "content-type"), Some("application/json"));
        assert_eq!(header(headers, "origin"), Some("http://127.0.0.1:4100"));
        assert_eq!(header(headers, "x-erpx-receipt-version"), None);
        assert_eq!(
            headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            vec!["company"]
        );
        assert_eq!(header(headers, "x-erpx-context-user"), Some("actor-1"));
        assert_eq!(
            header(headers, "x-erpx-context-assignment"),
            Some("assignment-1")
        );
        assert_eq!(header(headers, "x-erpx-workspace-branch"), Some("main"));
        assert_eq!(header(headers, "cookie"), Some("session=1"));
    }

    #[test]
    fn rollback_workspace_posts_to_rollbacks_and_parses_receipt() {
        let input = WorkspacePublicationInput {
            workspace: "hr".to_owned(),
            candidate_version: 1,
            expected_pointer_version: 2,
        };
        let body = r#"{"data":{"companyId":"company","workspaceId":"hr","menuId":"leave-menu","candidateVersion":1,"candidateHash":"baseline-hash","baselineVersion":2,"baselineHash":"candidate-hash","pointerVersion":3,"actorId":"actor-1"}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let receipt = run(port.rollback_workspace(&input)).expect("rollback receipt");
        assert_eq!(receipt.candidate_version, 1);
        assert_eq!(receipt.baseline_version, 2);
        assert_eq!(receipt.pointer_version, 3);
        assert_eq!(receipt.workspace_id, "hr");
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/workspaces/hr/rollbacks"
        );
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some(publication_key_for(&input, true).as_str())
        );
    }

    #[test]
    fn workspace_publication_unconfigured_scope_and_input_write_nothing() {
        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        for rollback in [false, true] {
            let error = if rollback {
                run(port.rollback_workspace(&publication_input()))
            } else {
                run(port.publish_workspace(&publication_input()))
            }
            .expect_err("unconfigured publication");
            assert!(
                matches!(error, MenuEditorError::Unavailable(_)),
                "{error:?}"
            );
        }
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let scoped = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-requested-company".to_owned(), "other".to_owned())],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(scoped.publish_workspace(&publication_input()))
            .expect_err("company scope mismatch");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let padded = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), " actor-1");
        let error = run(padded.publish_workspace(&publication_input())).expect_err("padded actor");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let mut bad_version = publication_input();
        bad_version.candidate_version = 0;
        let error = run(port.publish_workspace(&bad_version)).expect_err("bad candidate");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        let mut bad_workspace = publication_input();
        bad_workspace.workspace = "a/b".to_owned();
        let error = run(port.rollback_workspace(&bad_workspace)).expect_err("bad workspace");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn workspace_publication_rejects_stale_receipts_without_leaking() {
        let input = publication_input();
        let needle = format!("idempotency-key {}", publication_key_for(&input, false));
        let good = publication_reply();
        for stale in [
            good.replace("\"workspaceId\":\"hr\"", "\"workspaceId\":\"other\""),
            good.replace("\"companyId\":\"company\"", "\"companyId\":\"other\""),
            good.replace("\"actorId\":\"actor-1\"", "\"actorId\":\"actor-2\""),
            good.replace("\"candidateVersion\":3", "\"candidateVersion\":2"),
            good.replace("\"pointerVersion\":3", "\"pointerVersion\":4"),
            good.replace(
                "\"candidateHash\":\"candidate-hash\"",
                "\"candidateHash\":\" \"",
            ),
            good.replace(
                "\"actorId\":\"actor-1\"}}",
                "\"actorId\":\"actor-1\",\"unexpected\":true}}",
            ),
        ] {
            let stub = Stub::new(vec![reply(200, &stale)]);
            let seen = stub.clone();
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
                .with_workspace_actor(workspace_context(), "actor-1");
            let error = run(port.publish_workspace(&input)).expect_err("stale receipt");
            assert!(
                matches!(&error, MenuEditorError::Unavailable(message) if message.contains(needle.as_str())),
                "{error:?}"
            );
            assert_eq!(seen.calls.lock().expect("calls").len(), 1);
            drop(seen);
        }
    }

    #[test]
    fn workspace_publication_error_mapping_keeps_code_and_key() {
        let input = publication_input();
        let needle = format!("idempotency-key {}", publication_key_for(&input, false));
        for (status, body, kind, code) in [
            (
                403,
                r#"{"error":{"code":"WORKSPACE_PUBLICATION_ACTOR_FORBIDDEN","message":"Use the authenticated user."}}"#,
                "forbidden",
                "WORKSPACE_PUBLICATION_ACTOR_FORBIDDEN",
            ),
            (
                403,
                r#"{"error":{"code":"WORKSPACE_PUBLICATION_SCOPE_REQUIRED","message":"Use the current Company."}}"#,
                "forbidden",
                "WORKSPACE_PUBLICATION_SCOPE_REQUIRED",
            ),
            (
                409,
                r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"Your work role changed."}}"#,
                "conflict",
                "WORK_CONTEXT_CHANGED",
            ),
            (
                422,
                r#"{"error":{"code":"WORKSPACE_PUBLICATION_HTTP_INVALID","message":"Provide bounded workspace publication versions."}}"#,
                "invalid",
                "WORKSPACE_PUBLICATION_HTTP_INVALID",
            ),
            (
                404,
                r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
                "not-found",
                "NOT_FOUND",
            ),
            (
                401,
                r#"{"error":{"code":"SESSION_EXPIRED","message":"session gone"}}"#,
                "unauthorized",
                "SESSION_EXPIRED",
            ),
            (
                503,
                r#"{"error":{"code":"SESSION_EXPIRED","message":"session gone"}}"#,
                "unavailable",
                "SESSION_EXPIRED",
            ),
        ] {
            let stub = Stub::new(vec![reply(status, body)]);
            let seen = stub.clone();
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
                .with_workspace_actor(workspace_context(), "actor-1");
            let error = run(port.publish_workspace(&input)).expect_err("publication error");
            match kind {
                "forbidden" => assert!(
                    matches!(&error, MenuEditorError::Forbidden(message) if message.contains(code) && message.contains(needle.as_str())),
                    "{error:?}"
                ),
                "conflict" => assert!(
                    matches!(&error, MenuEditorError::Conflict(message) if message.contains(code) && message.contains(needle.as_str())),
                    "{error:?}"
                ),
                "invalid" => assert!(
                    matches!(&error, MenuEditorError::Invalid(message) if message.contains(code) && message.contains(needle.as_str())),
                    "{error:?}"
                ),
                "not-found" => {
                    assert!(matches!(error, MenuEditorError::NotFound), "{error:?}")
                }
                "unauthorized" => {
                    assert!(matches!(error, MenuEditorError::Unauthorized), "{error:?}")
                }
                _ => assert!(
                    matches!(&error, MenuEditorError::Unavailable(message) if message.contains(code) && message.contains(needle.as_str())),
                    "{error:?}"
                ),
            }
            assert_eq!(seen.calls.lock().expect("calls").len(), 1);
            drop(seen);
        }
        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(port.publish_workspace(&input)).expect_err("transport failure");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains(needle.as_str())),
            "{error:?}"
        );
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
    }

    #[test]
    fn workspace_publication_guard_blocks_stale_and_allows_current() {
        let input = publication_input();
        let stub = Stub::new(vec![reply(200, &publication_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let guard = port.submission_guard();
        let stamp = guard.stamp();
        let receipt = run(port.publish_workspace_if_current(&input, &guard, stamp))
            .expect("current guarded receipt");
        assert_eq!(receipt.pointer_version, 3);
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
        drop(seen);
        let stub = Stub::new(vec![reply(
            200,
            &publication_reply().replace("\"candidateVersion\":3", "\"candidateVersion\":1"),
        )]);
        let seen = stub.clone();
        let rollback_input = WorkspacePublicationInput {
            workspace: "hr".to_owned(),
            candidate_version: 1,
            expected_pointer_version: 2,
        };
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let guard = port.submission_guard();
        let stamp = guard.stamp();
        let receipt = run(port.rollback_workspace_if_current(&rollback_input, &guard, stamp))
            .expect("current guarded rollback");
        assert_eq!(receipt.candidate_version, 1);
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
        drop(seen);
        let before = guard.stamp();
        port.invalidate_submissions();
        assert_ne!(guard.stamp(), before);
        assert!(!guard.is_current(before));

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let guard = port.submission_guard();
        let stamp = guard.stamp();
        guard.invalidate();
        let error = run(port.publish_workspace_if_current(&input, &guard, stamp))
            .expect_err("stale guarded publication");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains("stale or malformed submission receipt")),
            "{error:?}"
        );
        let error = run(port.rollback_workspace_if_current(&input, &guard, stamp))
            .expect_err("stale guarded rollback");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains("stale or malformed submission receipt")),
            "{error:?}"
        );
        assert!(seen.calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn workspace_publication_guard_rejects_response_after_invalidation_during_post() {
        let input = publication_input();
        let guard = SubmissionGuard::new();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let flip = Flip {
            guard: guard.clone(),
            calls: calls.clone(),
            body: publication_reply(),
        };
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], flip)
            .with_workspace_actor(workspace_context(), "actor-1")
            .with_submission_guard(guard.clone());
        let error =
            run(port.publish_workspace(&input)).expect_err("response after invalidation rejected");
        let needle = format!("idempotency-key {}", publication_key_for(&input, false));
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains("stale or malformed submission receipt") && message.contains(needle.as_str())),
            "{error:?}"
        );
        assert_eq!(calls.lock().expect("calls").len(), 1);
    }

    #[test]
    fn default_workspace_publication_methods_are_unavailable() {
        let port = Down;
        let error = run(port.publish_workspace(&publication_input())).expect_err("unavailable");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        let error = run(port.rollback_workspace(&publication_input())).expect_err("unavailable");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
    }

    fn reopen_input() -> WorkspaceReopenInput {
        WorkspaceReopenInput {
            workspace: "hr".to_owned(),
            candidate_version: 2,
        }
    }

    fn reopen_reply() -> String {
        r#"{"data":{"companyId":"company","workspaceId":"hr","menuId":"leave-menu","version":2,"document":{"id":"hr","companyId":"company","title":"HR workspace","version":2,"state":"draft","menuId":"leave-menu","pages":[{"id":"page-main","title":"Main","route":"ext/hr","children":[{"id":"node-1","component":"section","label":"Details"}]}]},"createdBy":"actor-1","createdAt":10,"actorId":"actor-1"}}"#
            .to_owned()
    }

    fn reopen_key_for(input: &WorkspaceReopenInput) -> String {
        let body = workspace_reopen_body(input)
            .expect("reopen body")
            .to_string();
        workspace_reopen_key("acme", &input.workspace, &body)
    }

    fn preview_envelope() -> &'static str {
        r#"{"id":"hr","title":"HR workspace","version":2,"pages":[{"id":"page-main","title":"Main","route":"ext/hr","nodes":[{"kind":"text","id":"node-1","label":"Details","text":"Shift note"}]}]}"#
    }

    #[test]
    fn workspace_reopen_body_is_closed_and_bounded() {
        let body = workspace_reopen_body(&reopen_input()).expect("reopen body");
        assert_eq!(
            keys_of(&body),
            BTreeSet::from(["candidateVersion".to_owned()])
        );
        assert_eq!(body["candidateVersion"], 2);
        for claim in [
            "actorId",
            "companyId",
            "workspaceId",
            "expectedPointerVersion",
        ] {
            assert!(body.get(claim).is_none(), "closed body leaked {claim}");
        }
        let key = workspace_reopen_key("acme", "hr", &body.to_string());
        assert!(valid_command_key(&key));
        assert_ne!(key, workspace_reopen_key("other", "hr", &body.to_string()));
        assert_ne!(
            key,
            workspace_reopen_key("acme", "other", &body.to_string())
        );
        assert_ne!(key, workspace_reopen_key("acme", "hr", "{}"));
        for candidate_version in [0, -1, SAFE_INT + 1] {
            let mut bad = reopen_input();
            bad.candidate_version = candidate_version;
            assert!(
                workspace_reopen_body(&bad).is_err(),
                "candidate {candidate_version}"
            );
        }
        for workspace in ["", "  ", "hr ", "a/b", "a b", "a?b"] {
            let mut bad = reopen_input();
            bad.workspace = workspace.to_owned();
            assert!(
                workspace_reopen_body(&bad).is_err(),
                "workspace {workspace:?}"
            );
        }
        let mut edge = reopen_input();
        edge.candidate_version = SAFE_INT;
        assert!(workspace_reopen_body(&edge).is_ok());
    }

    #[test]
    fn reopen_workspace_draft_posts_exact_contract_and_parses_document() {
        let input = reopen_input();
        let stub = Stub::new(vec![reply(200, &reopen_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-requested-company".to_owned(), "company".to_owned()),
                ("x-erpx-context-company".to_owned(), "forged".to_owned()),
                ("origin".to_owned(), "https://evil.example".to_owned()),
                ("x-erpx-receipt-version".to_owned(), "1".to_owned()),
                (
                    "x-erpx-workspace-branch".to_owned(),
                    "stale-branch".to_owned(),
                ),
                ("cookie".to_owned(), "session=1".to_owned()),
            ],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        let reopened = run(port.reopen_workspace_draft(&input)).expect("reopened draft");
        assert_eq!(reopened.company_id, "company");
        assert_eq!(reopened.workspace_id, "hr");
        assert_eq!(reopened.menu_id, "leave-menu");
        assert_eq!(reopened.version, 2);
        assert_eq!(reopened.created_by, "actor-1");
        assert_eq!(reopened.created_at, 10);
        assert_eq!(reopened.actor_id, "actor-1");
        assert_eq!(reopened.document.id, "hr");
        assert_eq!(reopened.document.state, "draft");
        assert_eq!(reopened.document.version, 2);
        assert_eq!(reopened.document.pages[0].route, "ext/hr");
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/workspaces/hr/reopens"
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(
            keys_of(&sent),
            BTreeSet::from(["candidateVersion".to_owned()])
        );
        assert_eq!(sent["candidateVersion"], 2);
        let headers = &calls[0].2;
        assert_eq!(
            header(headers, "idempotency-key"),
            Some(reopen_key_for(&input).as_str())
        );
        assert_eq!(header(headers, "content-type"), Some("application/json"));
        assert_eq!(header(headers, "origin"), Some("http://127.0.0.1:4100"));
        assert_eq!(header(headers, "x-erpx-receipt-version"), None);
        assert_eq!(
            headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            vec!["company"]
        );
        assert_eq!(header(headers, "x-erpx-context-user"), Some("actor-1"));
        assert_eq!(
            header(headers, "x-erpx-context-assignment"),
            Some("assignment-1")
        );
        assert_eq!(header(headers, "x-erpx-workspace-branch"), Some("main"));
        assert_eq!(header(headers, "cookie"), Some("session=1"));
    }

    #[test]
    fn workspace_preview_gets_versioned_url_and_returns_wire() {
        let body = format!("{{\"data\":{}}}", preview_envelope());
        let stub = Stub::new(vec![reply(200, &body)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-requested-company".to_owned(), "company".to_owned()),
                ("x-erpx-context-company".to_owned(), "forged".to_owned()),
                ("cookie".to_owned(), "session=1".to_owned()),
            ],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        let preview = run(port.workspace_preview("leave-menu", 2)).expect("draft preview");
        assert_eq!(preview.version, 2);
        assert_eq!(
            serde_json::from_str::<Value>(&preview.wire).expect("preview wire"),
            serde_json::from_str::<Value>(preview_envelope()).expect("preview envelope")
        );
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/leave-menu/workspace-preview?version=2"
        );
        assert_eq!(calls[0].3, "");
        assert_eq!(header(&calls[0].2, "idempotency-key"), None);
        assert_eq!(
            header(&calls[0].2, "x-erpx-requested-company"),
            Some("company")
        );
        assert_eq!(header(&calls[0].2, "cookie"), Some("session=1"));
        assert_eq!(header(&calls[0].2, "origin"), Some("http://127.0.0.1:4100"));
        assert!(
            calls[0]
                .2
                .iter()
                .all(|(name, _)| !name.to_ascii_lowercase().starts_with("x-erpx-context-"))
        );
    }

    #[test]
    fn draft_preview_and_reopen_unconfigured_scope_and_input_write_nothing() {
        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error =
            run(port.reopen_workspace_draft(&reopen_input())).expect_err("unconfigured reopen");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        let error = run(port.workspace_preview("leave-menu", 2)).expect_err("unconfigured preview");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let scoped = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-requested-company".to_owned(), "other".to_owned())],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        let error =
            run(scoped.reopen_workspace_draft(&reopen_input())).expect_err("reopen scope mismatch");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        let error =
            run(scoped.workspace_preview("leave-menu", 2)).expect_err("preview scope mismatch");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let padded = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), " actor-1");
        let error =
            run(padded.reopen_workspace_draft(&reopen_input())).expect_err("reopen padded actor");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        let error =
            run(padded.workspace_preview("leave-menu", 2)).expect_err("preview padded actor");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        for version in [0, -1, SAFE_INT + 1] {
            let error = run(port.workspace_preview("leave-menu", version))
                .expect_err("bad preview version");
            assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        }
        let mut bad_version = reopen_input();
        bad_version.candidate_version = 0;
        let error = run(port.reopen_workspace_draft(&bad_version)).expect_err("bad reopen");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        let mut bad_workspace = reopen_input();
        bad_workspace.workspace = "a/b".to_owned();
        let error = run(port.reopen_workspace_draft(&bad_workspace)).expect_err("bad workspace");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn workspace_reopen_rejects_stale_receipts_without_leaking() {
        let input = reopen_input();
        let needle = format!("idempotency-key {}", reopen_key_for(&input));
        let good = reopen_reply();
        for stale in [
            good.replace("\"workspaceId\":\"hr\"", "\"workspaceId\":\"other\""),
            good.replace("\"companyId\":\"company\"", "\"companyId\":\"other\""),
            good.replace("\"createdBy\":\"actor-1\"", "\"createdBy\":\"actor-2\""),
            good.replace("\"actorId\":\"actor-1\"", "\"actorId\":\"actor-2\""),
            good.replace("\"version\":2,\"document\"", "\"version\":3,\"document\""),
            good.replace("\"createdAt\":10", "\"createdAt\":0"),
            good.replace("\"state\":\"draft\"", "\"state\":\"published\""),
            good.replace(
                "\"menuId\":\"leave-menu\",\"pages\"",
                "\"menuId\":\"other-menu\",\"pages\"",
            ),
            good.replace(
                "\"actorId\":\"actor-1\"}}",
                "\"actorId\":\"actor-1\",\"unexpected\":true}}",
            ),
        ] {
            let stub = Stub::new(vec![reply(200, &stale)]);
            let seen = stub.clone();
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
                .with_workspace_actor(workspace_context(), "actor-1");
            let error = run(port.reopen_workspace_draft(&input)).expect_err("stale reopen");
            assert!(
                matches!(&error, MenuEditorError::Unavailable(message) if message.contains(needle.as_str())),
                "{error:?}"
            );
            assert_eq!(seen.calls.lock().expect("calls").len(), 1);
            drop(seen);
        }
    }

    #[test]
    fn workspace_reopen_error_mapping_keeps_code_and_key() {
        let input = reopen_input();
        let needle = format!("idempotency-key {}", reopen_key_for(&input));
        for (status, body, kind, code) in [
            (
                403,
                r#"{"error":{"code":"WORKSPACE_DRAFT_ACTOR_FORBIDDEN","message":"Reopen only your own saved draft."}}"#,
                "forbidden",
                "WORKSPACE_DRAFT_ACTOR_FORBIDDEN",
            ),
            (
                409,
                r#"{"error":{"code":"WORKSPACE_DRAFT_NOT_REOPENABLE","message":"Reopen only a saved draft."}}"#,
                "conflict",
                "WORKSPACE_DRAFT_NOT_REOPENABLE",
            ),
            (
                422,
                r#"{"error":{"code":"WORKSPACE_PUBLICATION_HTTP_INVALID","message":"Provide a bounded workspace draft version."}}"#,
                "invalid",
                "WORKSPACE_PUBLICATION_HTTP_INVALID",
            ),
            (
                404,
                r#"{"error":{"code":"WORKSPACE_DRAFT_NOT_FOUND","message":"Not found."}}"#,
                "not-found",
                "WORKSPACE_DRAFT_NOT_FOUND",
            ),
            (
                401,
                r#"{"error":{"code":"SESSION_EXPIRED","message":"session gone"}}"#,
                "unauthorized",
                "SESSION_EXPIRED",
            ),
        ] {
            let stub = Stub::new(vec![reply(status, body)]);
            let seen = stub.clone();
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
                .with_workspace_actor(workspace_context(), "actor-1");
            let error = run(port.reopen_workspace_draft(&input)).expect_err("reopen error");
            match kind {
                "forbidden" => assert!(
                    matches!(&error, MenuEditorError::Forbidden(message) if message.contains(code) && message.contains(needle.as_str())),
                    "{error:?}"
                ),
                "conflict" => assert!(
                    matches!(&error, MenuEditorError::Conflict(message) if message.contains(code) && message.contains(needle.as_str())),
                    "{error:?}"
                ),
                "invalid" => assert!(
                    matches!(&error, MenuEditorError::Invalid(message) if message.contains(code) && message.contains(needle.as_str())),
                    "{error:?}"
                ),
                "not-found" => {
                    assert!(matches!(error, MenuEditorError::NotFound), "{error:?}")
                }
                _ => {
                    assert!(matches!(error, MenuEditorError::Unauthorized), "{error:?}")
                }
            }
            assert_eq!(seen.calls.lock().expect("calls").len(), 1);
            drop(seen);
        }
    }

    #[test]
    fn workspace_preview_rejects_stale_version_and_maps_not_found() {
        let envelope = preview_envelope();
        for stale in [
            envelope.replace("\"version\":2", "\"version\":3"),
            envelope.replace("\"id\":\"hr\"", "\"id\":\"\""),
            envelope.replace(
                "\"version\":2,\"pages\"",
                "\"version\":2,\"unexpected\":true,\"pages\"",
            ),
        ] {
            let stub = Stub::new(vec![reply(200, &format!("{{\"data\":{stale}}}"))]);
            let seen = stub.clone();
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
                .with_workspace_actor(workspace_context(), "actor-1");
            let error = run(port.workspace_preview("leave-menu", 2)).expect_err("stale preview");
            assert!(
                matches!(error, MenuEditorError::Unavailable(_)),
                "{error:?}"
            );
            assert_eq!(seen.calls.lock().expect("calls").len(), 1);
            drop(seen);
        }
        let stub = Stub::new(vec![reply(
            404,
            r#"{"error":{"code":"MENU_WORKSPACE_PREVIEW_NOT_FOUND","message":"Not found."}}"#,
        )]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(port.workspace_preview("leave-menu", 2)).expect_err("preview not found");
        assert!(matches!(error, MenuEditorError::NotFound), "{error:?}");
    }

    #[test]
    fn draft_preview_and_reopen_guards_block_stale_and_allow_current() {
        let input = reopen_input();
        let stub = Stub::new(vec![reply(200, &reopen_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let guard = port.submission_guard();
        let stamp = guard.stamp();
        let reopened = run(port.reopen_workspace_draft_if_current(&input, &guard, stamp))
            .expect("current guarded reopen");
        assert_eq!(reopened.version, 2);
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
        drop(seen);

        let stub = Stub::new(vec![reply(
            200,
            &format!("{{\"data\":{}}}", preview_envelope()),
        )]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let guard = port.submission_guard();
        let stamp = guard.stamp();
        let preview = run(port.workspace_preview_if_current("leave-menu", 2, &guard, stamp))
            .expect("current guarded preview");
        assert_eq!(preview.version, 2);
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let guard = port.submission_guard();
        let stamp = guard.stamp();
        guard.invalidate();
        let error = run(port.reopen_workspace_draft_if_current(&input, &guard, stamp))
            .expect_err("stale guarded reopen");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains("stale or malformed submission receipt")),
            "{error:?}"
        );
        let error = run(port.workspace_preview_if_current("leave-menu", 2, &guard, stamp))
            .expect_err("stale guarded preview");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains("stale or malformed submission receipt")),
            "{error:?}"
        );
        assert!(seen.calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn workspace_reopen_guard_rejects_response_after_invalidation_during_post() {
        let input = reopen_input();
        let guard = SubmissionGuard::new();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let flip = Flip {
            guard: guard.clone(),
            calls: calls.clone(),
            body: reopen_reply(),
        };
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], flip)
            .with_workspace_actor(workspace_context(), "actor-1")
            .with_submission_guard(guard.clone());
        let error = run(port.reopen_workspace_draft(&input))
            .expect_err("reopen response after invalidation rejected");
        let needle = format!("idempotency-key {}", reopen_key_for(&input));
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains("stale or malformed submission receipt") && message.contains(needle.as_str())),
            "{error:?}"
        );
        assert_eq!(calls.lock().expect("calls").len(), 1);
    }

    #[test]
    fn default_workspace_preview_and_reopen_are_unavailable() {
        let port = Down;
        let error = run(port.workspace_preview("leave-menu", 2)).expect_err("unavailable");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        let error = run(port.reopen_workspace_draft(&reopen_input())).expect_err("unavailable");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
    }
}
