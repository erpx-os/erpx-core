//! Receipt-verifying wrapper for the Projects `[[...path]]` catch-all
//! backend (`project_catchall_http` router, `project_catchall_backend`
//! delegating adapter).
//!
//! On the retained TS path the loopback client
//! (`native-project-commands.ts`) accepts only the exact native receipt:
//! `{id, version}`, plus `state` for work-log save/review and milestone
//! transition; a safe-integer version >= 1; an identifier-shaped id
//! (non-empty, at most 200 bytes, no `/` or `\`); the expected id (the
//! record id when present, else the `project-` / `milestone-` /
//! `project-time-` create prefix); and the owner state enums. A mismatch
//! answers 503, never a partial success.
//!
//! The native router replaces that loopback hop, so this wrapper carries
//! the same verification owner-locally around any
//! [`ProjectsCatchallBackend`]: reads and inner errors pass through
//! untouched; command values are verified before they reach the router.
//! Verification failure answers the catch-all unavailable error
//! (`PROJECTS_CATCHALL_UNAVAILABLE`, 503), mirroring the loopback client.
//!
//! Wiring (lead, composition): wrap the delegating backend per Holding —
//! `ReceiptVerifyingProjectsCatchallBackend { inner: Arc::new(DelegatingProjectsCatchallBackend { .. }) }`
//! — and mount that as the `projects_catchall_router` target backend.

use crate::catchall::adapters_project_catchall_http::{
    ProjectsCatchallBackend, ProjectsCatchallCommandKind, ProjectsCatchallCommandRequest,
    ProjectsCatchallFuture, ProjectsCatchallReadRequest,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::sync::Arc;

/// Largest exact integer the TS receipt check accepts (`Number.MAX_SAFE_INTEGER`).
const MAX_SAFE: i64 = 9_007_199_254_740_991;

fn invalid_receipt() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROJECTS_CATCHALL_UNAVAILABLE",
        "The Projects catch-all receipt is invalid.",
    )
}

enum Expect<'a> {
    Exact(&'a str),
    Prefix(&'static str),
    Any,
}

/// The loopback client's expected-id rule for one command kind.
fn expect<'a>(
    kind: ProjectsCatchallCommandKind,
    project_id: Option<&'a str>,
    record_id: Option<&'a str>,
) -> Expect<'a> {
    if let Some(record_id) = record_id {
        return Expect::Exact(record_id);
    }
    match kind {
        ProjectsCatchallCommandKind::ProjectSave => match project_id {
            Some(project_id) => Expect::Exact(project_id),
            None => Expect::Prefix("project-"),
        },
        ProjectsCatchallCommandKind::WorkLogSave => Expect::Prefix("project-time-"),
        ProjectsCatchallCommandKind::MilestoneSave => Expect::Prefix("milestone-"),
        ProjectsCatchallCommandKind::MilestoneTransition
        | ProjectsCatchallCommandKind::WorkLogReview => Expect::Any,
    }
}

fn verify(
    kind: ProjectsCatchallCommandKind,
    project_id: Option<&str>,
    record_id: Option<&str>,
    value: &Value,
) -> Result<(), BusinessError> {
    let receipt = value.as_object().ok_or_else(invalid_receipt)?;
    let with_state = matches!(
        kind,
        ProjectsCatchallCommandKind::MilestoneTransition
            | ProjectsCatchallCommandKind::WorkLogSave
            | ProjectsCatchallCommandKind::WorkLogReview
    );
    let keys: &[&str] = if with_state {
        &["id", "version", "state"]
    } else {
        &["id", "version"]
    };
    if receipt.len() != keys.len() || keys.iter().any(|key| !receipt.contains_key(*key)) {
        return Err(invalid_receipt());
    }
    let id = receipt["id"].as_str().ok_or_else(invalid_receipt)?;
    if id.is_empty() || id.chars().count() > 200 || id.contains('/') || id.contains('\\') {
        return Err(invalid_receipt());
    }
    let version_ok = receipt["version"]
        .as_i64()
        .is_some_and(|version| (1..=MAX_SAFE).contains(&version));
    if !version_ok {
        return Err(invalid_receipt());
    }
    match expect(kind, project_id, record_id) {
        Expect::Exact(expected) if id != expected => return Err(invalid_receipt()),
        Expect::Prefix(prefix) if !id.starts_with(prefix) => return Err(invalid_receipt()),
        _ => {}
    }
    if with_state {
        let state = receipt["state"].as_str().ok_or_else(invalid_receipt)?;
        let allowed: &[&str] = match kind {
            ProjectsCatchallCommandKind::MilestoneTransition => {
                &["planned", "in_progress", "completed", "cancelled"]
            }
            _ => &["submitted", "approved", "rejected"],
        };
        if state.chars().count() > 40 || !allowed.contains(&state) {
            return Err(invalid_receipt());
        }
    }
    Ok(())
}

/// [`ProjectsCatchallBackend`] verifying each command receipt against the
/// loopback client's rules before returning it.
pub struct ReceiptVerifyingProjectsCatchallBackend {
    pub inner: Arc<dyn ProjectsCatchallBackend>,
}

impl ProjectsCatchallBackend for ReceiptVerifyingProjectsCatchallBackend {
    fn read<'a>(
        &'a self,
        request: ProjectsCatchallReadRequest<'a>,
    ) -> ProjectsCatchallFuture<'a, Value> {
        Box::pin(async move { self.inner.read(request).await })
    }

    fn command<'a>(
        &'a self,
        request: ProjectsCatchallCommandRequest<'a>,
    ) -> ProjectsCatchallFuture<'a, Value> {
        Box::pin(async move {
            let (kind, project_id, record_id) =
                (request.kind, request.project_id, request.record_id);
            let value = self.inner.command(request).await?;
            verify(kind, project_id, record_id, &value)?;
            Ok(value)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catchall::adapters_project_catchall_http::ProjectsCatchallReadKind;
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use serde_json::json;

    struct Fake {
        receipt: Value,
        fail_code: Option<&'static str>,
    }

    impl ProjectsCatchallBackend for Fake {
        fn read<'a>(
            &'a self,
            _request: ProjectsCatchallReadRequest<'a>,
        ) -> ProjectsCatchallFuture<'a, Value> {
            Box::pin(async move { Ok(json!({"anything": true})) })
        }

        fn command<'a>(
            &'a self,
            _request: ProjectsCatchallCommandRequest<'a>,
        ) -> ProjectsCatchallFuture<'a, Value> {
            let receipt = self.receipt.clone();
            let fail_code = self.fail_code;
            Box::pin(async move {
                match fail_code {
                    Some(code) => Err(BusinessError::new(
                        FailureKind::NotFound,
                        code,
                        "Inner failure.",
                    )),
                    None => Ok(receipt),
                }
            })
        }
    }

    fn backend(receipt: Value) -> ReceiptVerifyingProjectsCatchallBackend {
        ReceiptVerifyingProjectsCatchallBackend {
            inner: Arc::new(Fake {
                receipt,
                fail_code: None,
            }),
        }
    }

    async fn run(
        backend: &ReceiptVerifyingProjectsCatchallBackend,
        kind: ProjectsCatchallCommandKind,
        project_id: Option<&str>,
        record_id: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let headers = HeaderMap::new();
        let input = json!({});
        backend
            .command(ProjectsCatchallCommandRequest {
                host: "acme.jesadakorn.com",
                holding_slug: "acme",
                headers: &headers,
                kind,
                project_id,
                record_id,
                key: "key-1",
                input: &input,
            })
            .await
    }

    #[tokio::test]
    async fn valid_receipts_pass_for_every_kind() {
        use ProjectsCatchallCommandKind as K;
        let cases: Vec<(Value, K, Option<&str>, Option<&str>)> = vec![
            // project.save create (prefix) and edit (exact).
            (
                json!({"id": "project-9", "version": 1}),
                K::ProjectSave,
                None,
                None,
            ),
            (
                json!({"id": "project-9", "version": 2}),
                K::ProjectSave,
                Some("project-9"),
                None,
            ),
            // milestone.save create (prefix) and edit (exact).
            (
                json!({"id": "milestone-9", "version": 1}),
                K::MilestoneSave,
                Some("project-9"),
                None,
            ),
            (
                json!({"id": "milestone-9", "version": 3}),
                K::MilestoneSave,
                Some("project-9"),
                Some("milestone-9"),
            ),
            // milestone.transition carries state.
            (
                json!({"id": "milestone-9", "version": 2, "state": "completed"}),
                K::MilestoneTransition,
                Some("project-9"),
                Some("milestone-9"),
            ),
            // work-log.save create prefix + state; review exact + state.
            (
                json!({"id": "project-time-9", "version": 1, "state": "submitted"}),
                K::WorkLogSave,
                Some("project-9"),
                None,
            ),
            (
                json!({"id": "log-9", "version": 2, "state": "rejected"}),
                K::WorkLogReview,
                Some("project-9"),
                Some("log-9"),
            ),
        ];
        for (receipt, kind, project_id, record_id) in cases {
            let value = run(&backend(receipt.clone()), kind, project_id, record_id)
                .await
                .unwrap();
            assert_eq!(value, receipt);
        }
    }

    #[tokio::test]
    async fn invalid_receipts_become_unavailable() {
        use ProjectsCatchallCommandKind as K;
        let cases: Vec<(Value, K, Option<&str>, Option<&str>)> = vec![
            // Extra key, and state where the loopback client allows none.
            (
                json!({"id": "project-9", "version": 1, "extra": 1}),
                K::ProjectSave,
                None,
                None,
            ),
            (
                json!({"id": "project-9", "version": 1, "state": "active"}),
                K::ProjectSave,
                None,
                None,
            ),
            // Missing state on a with-state kind.
            (
                json!({"id": "project-time-9", "version": 1}),
                K::WorkLogSave,
                Some("project-9"),
                None,
            ),
            // State outside each owner enum.
            (
                json!({"id": "project-time-9", "version": 1, "state": "pending"}),
                K::WorkLogSave,
                Some("project-9"),
                None,
            ),
            (
                json!({"id": "milestone-9", "version": 2, "state": "done"}),
                K::MilestoneTransition,
                Some("project-9"),
                Some("milestone-9"),
            ),
            // Version must be a safe integer >= 1.
            (
                json!({"id": "project-9", "version": 0}),
                K::ProjectSave,
                None,
                None,
            ),
            (
                json!({"id": "project-9", "version": 1.5}),
                K::ProjectSave,
                None,
                None,
            ),
            (
                json!({"id": "project-9", "version": 9_007_199_254_740_992_i64}),
                K::ProjectSave,
                None,
                None,
            ),
            // Id must be identifier-shaped.
            (json!({"id": "", "version": 1}), K::ProjectSave, None, None),
            (json!({"id": 7, "version": 1}), K::ProjectSave, None, None),
            (
                json!({"id": "log\\9", "version": 2, "state": "approved"}),
                K::WorkLogReview,
                Some("project-9"),
                Some("log-9"),
            ),
            // Expected-id rule: create prefixes and exact record ids.
            (
                json!({"id": "work-9", "version": 1, "state": "submitted"}),
                K::WorkLogSave,
                Some("project-9"),
                None,
            ),
            (
                json!({"id": "other-9", "version": 1}),
                K::MilestoneSave,
                Some("project-9"),
                None,
            ),
            (
                json!({"id": "milestone-8", "version": 2, "state": "planned"}),
                K::MilestoneTransition,
                Some("project-9"),
                Some("milestone-9"),
            ),
            (
                json!({"id": "project-8", "version": 2}),
                K::ProjectSave,
                Some("project-9"),
                None,
            ),
            // Not a receipt object at all.
            (json!(["project-9"]), K::ProjectSave, None, None),
        ];
        for (receipt, kind, project_id, record_id) in cases {
            let error = run(&backend(receipt), kind, project_id, record_id)
                .await
                .unwrap_err();
            assert_eq!(error.code, "PROJECTS_CATCHALL_UNAVAILABLE");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
    }

    #[tokio::test]
    async fn reads_and_inner_errors_pass_through() {
        use ProjectsCatchallCommandKind as K;
        let headers = HeaderMap::new();
        let value = backend(json!({}))
            .read(ProjectsCatchallReadRequest {
                host: "acme.jesadakorn.com",
                holding_slug: "acme",
                headers: &headers,
                kind: ProjectsCatchallReadKind::List,
            })
            .await
            .unwrap();
        assert_eq!(value, json!({"anything": true}));

        let failing = ReceiptVerifyingProjectsCatchallBackend {
            inner: Arc::new(Fake {
                receipt: json!({}),
                fail_code: Some("PROJECT_NOT_FOUND"),
            }),
        };
        let error = run(&failing, K::ProjectSave, None, None).await.unwrap_err();
        assert_eq!(error.code, "PROJECT_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
    }
}
