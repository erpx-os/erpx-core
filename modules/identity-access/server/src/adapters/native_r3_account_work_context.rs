//! Native owner backend for `GET /api/v1/account/work-context`.
//!
//! Implements the existing entry-router port
//! (`account_entry_http::AccountWorkContextBackend`, already mounted
//! behind the TS native bridge) with the owner decision in
//! `domain/native_r3_account_work_context.rs` (exact port of
//! `application/account-work-context.ts`). This adapter owns only the
//! retained route's company-cookie side effect, ported from the
//! pre-native route handler: when the resolved `current` is a holding
//! scope, bind its slug to a Holding id and set
//! `erpx_company_<holdingId>=<companyId>` (the router serializes the
//! cookie); an inactive/removed Holding (`HOLDING_NOT_FOUND`) is
//! swallowed with no cookie so the recovery evidence still returns,
//! exactly like the retained route. Session, choices, platform
//! context, account access, selection storage and assignment choices
//! stay behind the domain ports, bound by composition; the slug
//! binding stays behind [`WorkContextHoldingBinding`].
use crate::adapters::account_entry_http::{
    AccountEntryFuture, AccountWorkContextBackend, AccountWorkContextRequest,
    AccountWorkContextResponse, WorkContextCookie,
};
use crate::domain::native_r3_account_work_context::{
    WorkContextInput, WorkContextPorts, resolve_work_context,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// Slug-to-Holding binding future (composition resolves it from the
/// holdings registry, like the retained `holdingBindingBySlug`).
pub type HoldingBindingFuture<'a> =
    Pin<Box<dyn Future<Output = Result<String, BusinessError>> + Send + 'a>>;

/// Composition-bound Holding binding lookup. The inactive/removed
/// case is `HOLDING_NOT_FOUND` (bare-error encoding
/// `code == message`, as the retained route checked the message).
pub trait WorkContextHoldingBinding: Send + Sync {
    fn holding_id_by_slug<'a>(&'a self, slug: &'a str) -> HoldingBindingFuture<'a>;
}

fn system_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

/// Owner backend: domain ports + holding binding + clock.
pub struct NativeAccountWorkContextBackend {
    ports: Arc<dyn WorkContextPorts>,
    holding_binding: Arc<dyn WorkContextHoldingBinding>,
    now_ms: fn() -> i64,
}

impl NativeAccountWorkContextBackend {
    pub fn new(
        ports: Arc<dyn WorkContextPorts>,
        holding_binding: Arc<dyn WorkContextHoldingBinding>,
    ) -> Self {
        Self::with_now(ports, holding_binding, system_now_ms)
    }

    pub fn with_now(
        ports: Arc<dyn WorkContextPorts>,
        holding_binding: Arc<dyn WorkContextHoldingBinding>,
        now_ms: fn() -> i64,
    ) -> Self {
        Self {
            ports,
            holding_binding,
            now_ms,
        }
    }
}

/// Company-cookie outcome from a resolved payload (retained route
/// parity): a non-platform `current` binds slug → Holding id; the
/// `HOLDING_NOT_FOUND` case yields no cookie instead of an error,
/// every other binding error propagates.
async fn company_cookie(
    binding: &dyn WorkContextHoldingBinding,
    data: &Value,
) -> Result<Option<WorkContextCookie>, BusinessError> {
    let Some(current) = data.get("current") else {
        return Ok(None);
    };
    if current.get("kind").and_then(Value::as_str) == Some("platform") {
        return Ok(None);
    }
    let (Some(slug), Some(company_id)) = (
        current.get("holdingSlug").and_then(Value::as_str),
        current.get("companyId").and_then(Value::as_str),
    ) else {
        // `current` minted by the decision always carries both; a
        // malformed shape sets no cookie instead of failing the read.
        return Ok(None);
    };
    match binding.holding_id_by_slug(slug).await {
        Ok(holding_id) => Ok(Some(WorkContextCookie {
            holding_id,
            company_id: company_id.to_owned(),
        })),
        Err(error) if error.code == "HOLDING_NOT_FOUND" || error.message == "HOLDING_NOT_FOUND" => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

impl AccountWorkContextBackend for NativeAccountWorkContextBackend {
    fn execute<'a>(
        &'a self,
        request: AccountWorkContextRequest<'a>,
    ) -> AccountEntryFuture<'a, AccountWorkContextResponse> {
        Box::pin(async move {
            let data = resolve_work_context(
                self.ports.as_ref(),
                request.headers,
                &WorkContextInput {
                    from: request.from.clone(),
                    company_id: request.company_id.clone(),
                },
                (self.now_ms)(),
            )
            .await?;
            let cookie = company_cookie(self.holding_binding.as_ref(), &data).await?;
            Ok(AccountWorkContextResponse { data, cookie })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_quick_access_ports::WorkspaceScope;
    use crate::domain::native_r3_account_work_context::{
        AccountAccessFacts, ActiveSelection, PlatformFacts, ResolvedScope, SessionUser,
        WorkContextFuture,
    };
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::json;
    use std::sync::Mutex;

    const NOW: i64 = 1_700_000_000_000;

    struct StubBinding {
        calls: Mutex<Vec<String>>,
        result: Option<Result<String, BusinessError>>,
    }

    impl StubBinding {
        fn ok(holding_id: &str) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                result: Some(Ok(holding_id.to_owned())),
            }
        }

        fn err(error: BusinessError) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                result: Some(Err(error)),
            }
        }
    }

    impl WorkContextHoldingBinding for StubBinding {
        fn holding_id_by_slug<'a>(&'a self, slug: &'a str) -> HoldingBindingFuture<'a> {
            self.calls.lock().unwrap().push(slug.to_owned());
            let scripted = self.result.clone().expect("binding scripted");
            Box::pin(async move { scripted })
        }
    }

    fn holding_current() -> Value {
        json!({"kind": "holding", "holdingSlug": "acme", "companyId": "c1"})
    }

    #[tokio::test]
    async fn cookie_binds_holding_slug_to_company() {
        let binding = StubBinding::ok("h001");
        let data = json!({"current": holding_current()});
        let cookie = company_cookie(&binding, &data).await.unwrap().unwrap();
        assert_eq!(cookie.holding_id, "h001");
        assert_eq!(cookie.company_id, "c1");
        assert_eq!(binding.calls.lock().unwrap().as_slice(), ["acme"]);
    }

    #[tokio::test]
    async fn inactive_holding_is_swallowed_without_cookie() {
        let binding = StubBinding::err(BusinessError::invalid(
            "HOLDING_NOT_FOUND",
            "HOLDING_NOT_FOUND",
        ));
        let data = json!({"current": holding_current()});
        assert!(company_cookie(&binding, &data).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn other_binding_errors_propagate() {
        let binding = StubBinding::err(BusinessError::new(
            FailureKind::Unavailable,
            "REGISTRY_DOWN",
            "Unavailable.",
        ));
        let data = json!({"current": holding_current()});
        let error = company_cookie(&binding, &data).await.unwrap_err();
        assert_eq!(error.code, "REGISTRY_DOWN");
    }

    #[tokio::test]
    async fn platform_or_absent_current_never_binds() {
        let binding = StubBinding::ok("h001");
        let platform = json!({"current": {"kind": "platform"}});
        assert!(company_cookie(&binding, &platform).await.unwrap().is_none());
        let absent = json!({"status": "forbidden"});
        assert!(company_cookie(&binding, &absent).await.unwrap().is_none());
        assert!(binding.calls.lock().unwrap().is_empty());
    }

    struct StubPorts {
        platform: Option<Result<PlatformFacts, BusinessError>>,
        access: Option<Result<AccountAccessFacts, BusinessError>>,
        selection: Option<Result<Option<ActiveSelection>, BusinessError>>,
    }

    impl WorkContextPorts for StubPorts {
        fn session<'a>(&'a self, _headers: &'a HeaderMap) -> WorkContextFuture<'a, SessionUser> {
            Box::pin(async move {
                Ok(SessionUser {
                    id: "u1".to_owned(),
                    name: "New account".to_owned(),
                    email: "context@example.test".to_owned(),
                })
            })
        }

        fn choices<'a>(&'a self, _headers: &'a HeaderMap) -> WorkContextFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn manage<'a>(&'a self, _headers: &'a HeaderMap) -> WorkContextFuture<'a, bool> {
            Box::pin(async move { Ok(false) })
        }

        fn platform<'a>(&'a self, _headers: &'a HeaderMap) -> WorkContextFuture<'a, PlatformFacts> {
            let scripted = self.platform.clone().expect("platform scripted");
            Box::pin(async move { scripted })
        }

        fn access<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _scope: &'a WorkspaceScope,
            _company_id: Option<&'a str>,
        ) -> WorkContextFuture<'a, AccountAccessFacts> {
            let scripted = self.access.clone().expect("access scripted");
            Box::pin(async move { scripted })
        }

        fn selection<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _input: &'a crate::domain::native_r3_account_work_context::SelectionInput,
            _assignments: &'a [Value],
            _eligible: &'a [Value],
        ) -> WorkContextFuture<'a, Option<ActiveSelection>> {
            let scripted = self.selection.clone().expect("selection scripted");
            Box::pin(async move { scripted })
        }

        fn assignment_choices<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _holding_id: &'a str,
            _assignment_id: &'a str,
        ) -> WorkContextFuture<'a, Vec<Value>> {
            Box::pin(async move { Err(BusinessError::invalid("UNSCRIPTED", "Not expected.")) })
        }
    }

    #[tokio::test]
    async fn backend_ready_holding_sets_company_cookie() {
        let assignment = json!({
            "id": "a1",
            "role": "employee",
            "companyId": "c1",
            "branchId": null,
            "modules": [],
            "scopeKind": "holding",
            "scopeNodeId": null,
            "version": 1,
        });
        let ports = Arc::new(StubPorts {
            platform: None,
            access: Some(Ok(AccountAccessFacts {
                session_id: "s1".to_owned(),
                user_id: "u1".to_owned(),
                expires_at: NOW + 60_000,
                scope: ResolvedScope::Holding {
                    holding_id: "h001".to_owned(),
                    holding_slug: "acme".to_owned(),
                    company_id: "c1".to_owned(),
                },
                assignments: vec![assignment],
            })),
            selection: Some(Ok(Some(ActiveSelection {
                assignment_id: Some("a1".to_owned()),
                assignment_version: Some(1),
                revision: 1,
                expires_at: NOW + 1_000,
            }))),
        });
        let backend = NativeAccountWorkContextBackend::with_now(
            ports,
            Arc::new(StubBinding::ok("h001")),
            || NOW,
        );
        let headers = HeaderMap::new();
        let response = backend
            .execute(AccountWorkContextRequest {
                host: "account.example.test",
                headers: &headers,
                from: "/holdings/acme/people".to_owned(),
                company_id: Some("c1".to_owned()),
            })
            .await
            .unwrap();
        assert_eq!(response.data["status"], "ready");
        let cookie = response.cookie.unwrap();
        assert_eq!(cookie.holding_id, "h001");
        assert_eq!(cookie.company_id, "c1");
    }

    #[tokio::test]
    async fn backend_platform_ready_sets_no_cookie() {
        let ports = Arc::new(StubPorts {
            platform: Some(Ok(PlatformFacts {
                user_id: "u1".to_owned(),
                assignment_id: "pa1".to_owned(),
                assignments: Vec::new(),
            })),
            access: None,
            selection: None,
        });
        let binding = Arc::new(StubBinding::ok("h001"));
        let backend = NativeAccountWorkContextBackend::with_now(ports, binding.clone(), || NOW);
        let headers = HeaderMap::new();
        let response = backend
            .execute(AccountWorkContextRequest {
                host: "account.example.test",
                headers: &headers,
                from: "/platform/home".to_owned(),
                company_id: None,
            })
            .await
            .unwrap();
        assert_eq!(response.data["status"], "ready");
        assert_eq!(response.data["context"]["companyId"], "platform");
        assert!(response.cookie.is_none());
        assert!(binding.calls.lock().unwrap().is_empty());
    }
}
