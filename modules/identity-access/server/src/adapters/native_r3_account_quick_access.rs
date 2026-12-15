//! Native backend for `GET|POST /api/v1/account/quick-access/{area}` (R3).
//!
//! The HTTP ingress already exists as
//! `crate::adapters::account_entry_http::account_quick_access_router`
//! (registered Host targets, `serviceCommandBody` guards, the strict
//! preference schema, `{data}` envelope, `Cache-Control: private, no-store`);
//! this module supplies only the missing composition backend behind its
//! `AccountQuickAccessBackend` trait, executing the retired
//! `account-quick-access-request.ts` order exactly:
//!
//! 1. session + workspace choices (`currentSession`, `workspaceChoices`),
//! 2. work-role only: validate `from` (`safeReturnPath`, holdings pathname),
//!    resolve `workRoleOptions`, reject a foreign access identity with 401
//!    `SESSION_REVOKED`, then derive `account-work-role` + `workspaceBase`,
//! 3. preference read/save through the composition ports, reply pinned by
//!    the exact `preference(data, true)` rule (`domain` module).
//!
//! No SQL, session minting or scope inference lives here: the ports are
//! composition-bound (session/choices authority, work-role options over the
//! organization/work-projection owners, and the native session-preference
//! transaction that owns the `quick_access_preferences` rows).
use crate::adapters::account_entry_http::{
    AccountEntryFuture, AccountQuickAccessBackend, AccountQuickAccessCommand,
    AccountQuickAccessRequest, AccountQuickAccessTarget, account_quick_access_router,
};
use crate::adapters::native_r3_quick_access_ports::{
    AccountQuickAccessArea, WorkspaceScope, account_quick_access_available_ids,
    work_role_scope_from_return_path, workspace_base,
};
use crate::domain::native_r3_account_quick_access::{
    DerivedScope, QuickAccessChange, WorkRoleScopeFacts, check_work_role_actor, derive_scope,
    pin_preference,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, Router};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::sync::Arc;

/// Session and workspace-choice facts (`currentSession` + `workspaceChoices`:
/// only whether any choice exists feeds the item catalogue).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QuickAccessSessionFacts {
    pub user_id: String,
    pub has_workspace: bool,
}

/// Work-role option facts (`workRoleOptions` over the validated scope): the
/// access identity to compare with the session user and whether any option
/// exists (`hasRoles`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QuickAccessWorkRoleFacts {
    pub access_user_id: String,
    pub has_options: bool,
}

pub type AccountQuickAccessPortsFuture<'a, T> = AccountEntryFuture<'a, T>;

/// Composition-bound authority and preference ports. Error codes/messages
/// from the underlying owners surface verbatim, exactly as the retired
/// TypeScript request relayed them.
pub trait AccountQuickAccessPorts: Send + Sync {
    fn session_facts<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
    ) -> AccountQuickAccessPortsFuture<'a, QuickAccessSessionFacts>;
    fn work_role_facts<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        scope: &'a WorkspaceScope,
    ) -> AccountQuickAccessPortsFuture<'a, QuickAccessWorkRoleFacts>;
    fn read_preference<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        user_id: &'a str,
        scope: &'a DerivedScope,
    ) -> AccountQuickAccessPortsFuture<'a, Value>;
    fn save_preference<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        user_id: &'a str,
        scope: &'a DerivedScope,
        change: &'a QuickAccessChange,
    ) -> AccountQuickAccessPortsFuture<'a, Value>;
}

/// `AccountQuickAccessBackend` over the composition ports, in retired
/// request order (session/choices first, work-role scope second).
pub struct NativeR3AccountQuickAccessBackend {
    ports: Arc<dyn AccountQuickAccessPorts>,
}

impl NativeR3AccountQuickAccessBackend {
    pub fn new(ports: Arc<dyn AccountQuickAccessPorts>) -> Self {
        Self { ports }
    }
}

impl AccountQuickAccessBackend for NativeR3AccountQuickAccessBackend {
    fn execute<'a>(
        &'a self,
        request: AccountQuickAccessRequest<'a>,
    ) -> AccountEntryFuture<'a, Value> {
        Box::pin(async move {
            let command = request.command;
            let (area, from) = match &command {
                AccountQuickAccessCommand::Read { area, from } => (*area, from.clone()),
                AccountQuickAccessCommand::Save { area, from, .. } => (*area, from.clone()),
            };
            let facts = self
                .ports
                .session_facts(request.host, request.headers)
                .await?;
            let work_role = if area == AccountQuickAccessArea::WorkRole {
                let scope = work_role_scope_from_return_path(from.as_deref())?;
                let live = self
                    .ports
                    .work_role_facts(request.host, request.headers, &scope)
                    .await?;
                check_work_role_actor(&live.access_user_id, &facts.user_id)?;
                Some(WorkRoleScopeFacts {
                    context_key: workspace_base(&scope),
                    has_roles: live.has_options,
                })
            } else {
                None
            };
            // `hasRoles` is passed only on the work-role branch, exactly as
            // the retired request computed the items.
            let has_roles = work_role.as_ref().is_some_and(|live| live.has_roles);
            let available_ids =
                account_quick_access_available_ids(area, facts.has_workspace, has_roles);
            let scope = derive_scope(area.as_str(), available_ids, work_role.as_ref())?;
            let reply = match command {
                AccountQuickAccessCommand::Read { .. } => {
                    self.ports
                        .read_preference(request.host, request.headers, &facts.user_id, &scope)
                        .await?
                }
                AccountQuickAccessCommand::Save {
                    pinned_ids,
                    expected_version,
                    idempotency_key,
                    ..
                } => {
                    let change = QuickAccessChange {
                        pinned_ids,
                        expected_version,
                        request_key: idempotency_key,
                    };
                    self.ports
                        .save_preference(
                            request.host,
                            request.headers,
                            &facts.user_id,
                            &scope,
                            &change,
                        )
                        .await?
                }
            };
            Ok(pin_preference(&reply)?.into_value())
        })
    }
}

/// Build the account quick-access router over exact distinct registered
/// targets. Façade over the existing entry ingress
/// (`account_entry_http::account_quick_access_router`); lead mounts exactly
/// one of the two names, never both.
pub fn native_r3_account_quick_access_router(
    targets: Vec<AccountQuickAccessTarget>,
) -> Result<Router, BusinessError> {
    account_quick_access_router(targets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{Request, StatusCode, header};
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::json;
    use std::sync::Mutex;
    use tower::ServiceExt;

    type Seen = Arc<Mutex<Vec<String>>>;

    struct Ports {
        seen: Seen,
        access_user_id: String,
        reply: Value,
    }

    impl Ports {
        fn new(access_user_id: &str, reply: Value) -> Self {
            Self {
                seen: Arc::new(Mutex::new(Vec::new())),
                access_user_id: access_user_id.to_owned(),
                reply,
            }
        }
    }

    impl AccountQuickAccessPorts for Ports {
        fn session_facts<'a>(
            &'a self,
            host: &'a str,
            _headers: &'a HeaderMap,
        ) -> AccountQuickAccessPortsFuture<'a, QuickAccessSessionFacts> {
            self.seen.lock().unwrap().push(format!("session|{host}"));
            Box::pin(async move {
                Ok(QuickAccessSessionFacts {
                    user_id: "user-1".to_owned(),
                    has_workspace: true,
                })
            })
        }

        fn work_role_facts<'a>(
            &'a self,
            _host: &'a str,
            _headers: &'a HeaderMap,
            scope: &'a WorkspaceScope,
        ) -> AccountQuickAccessPortsFuture<'a, QuickAccessWorkRoleFacts> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("work-role|{}", workspace_base(scope)));
            let access_user_id = self.access_user_id.clone();
            Box::pin(async move {
                Ok(QuickAccessWorkRoleFacts {
                    access_user_id,
                    has_options: true,
                })
            })
        }

        fn read_preference<'a>(
            &'a self,
            _host: &'a str,
            _headers: &'a HeaderMap,
            user_id: &'a str,
            scope: &'a DerivedScope,
        ) -> AccountQuickAccessPortsFuture<'a, Value> {
            self.seen.lock().unwrap().push(format!(
                "read|{user_id}|{}|{}|{}",
                scope.surface,
                scope.context_key,
                scope.available_ids.join(",")
            ));
            let reply = self.reply.clone();
            Box::pin(async move { Ok(reply) })
        }

        fn save_preference<'a>(
            &'a self,
            _host: &'a str,
            _headers: &'a HeaderMap,
            user_id: &'a str,
            scope: &'a DerivedScope,
            change: &'a QuickAccessChange,
        ) -> AccountQuickAccessPortsFuture<'a, Value> {
            self.seen.lock().unwrap().push(format!(
                "save|{user_id}|{}|{}|{:?}|{}|{}",
                scope.surface,
                scope.context_key,
                change.pinned_ids,
                change.expected_version,
                change.request_key
            ));
            let reply = self.reply.clone();
            Box::pin(async move { Ok(reply) })
        }
    }

    fn backend(ports: Arc<Ports>) -> NativeR3AccountQuickAccessBackend {
        NativeR3AccountQuickAccessBackend::new(ports)
    }

    async fn execute(
        backend: &NativeR3AccountQuickAccessBackend,
        command: AccountQuickAccessCommand,
    ) -> Result<Value, BusinessError> {
        backend
            .execute(AccountQuickAccessRequest {
                host: "account.example.test",
                headers: &HeaderMap::new(),
                command,
            })
            .await
    }

    #[tokio::test]
    async fn read_my_access_derives_default_scope_and_pins_reply() {
        let ports = Arc::new(Ports::new(
            "user-1",
            json!({"pinnedIds": ["roles"], "version": 2}),
        ));
        let seen = ports.seen.clone();
        let value = execute(
            &backend(ports),
            AccountQuickAccessCommand::Read {
                area: AccountQuickAccessArea::MyAccess,
                from: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(value, json!({"pinnedIds": ["roles"], "version": 2}));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "session|account.example.test",
                "read|user-1|account-my-access|account|roles,security,workspace",
            ]
        );
    }

    #[tokio::test]
    async fn read_work_role_derives_validated_scope() {
        let ports = Arc::new(Ports::new(
            "user-1",
            json!({"pinnedIds": null, "version": 0}),
        ));
        let seen = ports.seen.clone();
        let value = execute(
            &backend(ports),
            AccountQuickAccessCommand::Read {
                area: AccountQuickAccessArea::WorkRole,
                from: Some("/holdings/acme/branches/east/home".to_owned()),
            },
        )
        .await
        .unwrap();
        assert_eq!(value, json!({"pinnedIds": null, "version": 0}));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "session|account.example.test",
                "work-role|/holdings/acme/branches/east",
                "read|user-1|account-work-role|/holdings/acme/branches/east|choose-role,workspaces,access,security",
            ]
        );
    }

    #[tokio::test]
    async fn read_work_role_rejects_invalid_from_after_session() {
        let ports = Arc::new(Ports::new(
            "user-1",
            json!({"pinnedIds": null, "version": 0}),
        ));
        let seen = ports.seen.clone();
        let error = execute(
            &backend(ports),
            AccountQuickAccessCommand::Read {
                area: AccountQuickAccessArea::WorkRole,
                from: Some("/platform/home".to_owned()),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "INVALID_RETURN_PATH");
        assert_eq!(error.message, "Choose a valid workspace page.");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["session|account.example.test"]
        );
    }

    #[tokio::test]
    async fn read_work_role_rejects_foreign_access_identity() {
        let ports = Arc::new(Ports::new(
            "user-2",
            json!({"pinnedIds": null, "version": 0}),
        ));
        let seen = ports.seen.clone();
        let error = execute(
            &backend(ports),
            AccountQuickAccessCommand::Read {
                area: AccountQuickAccessArea::WorkRole,
                from: Some("/holdings/acme/home".to_owned()),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "SESSION_REVOKED");
        assert_eq!(error.message, "The current personal account changed.");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["session|account.example.test", "work-role|/holdings/acme",]
        );
    }

    #[tokio::test]
    async fn save_forwards_change_and_key_and_pins_reply() {
        let ports = Arc::new(Ports::new(
            "user-1",
            json!({"pinnedIds": ["access"], "version": 1}),
        ));
        let seen = ports.seen.clone();
        let value = execute(
            &backend(ports),
            AccountQuickAccessCommand::Save {
                area: AccountQuickAccessArea::Security,
                pinned_ids: None,
                expected_version: 0,
                idempotency_key: "account-save-001".to_owned(),
                from: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(value, json!({"pinnedIds": ["access"], "version": 1}));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "session|account.example.test",
                "save|user-1|account-security|account|None|0|account-save-001",
            ]
        );
    }

    #[tokio::test]
    async fn drifted_reply_fails_closed() {
        let ports = Arc::new(Ports::new(
            "user-1",
            json!({"pinnedIds": ["a", "a"], "version": 1}),
        ));
        let error = execute(
            &backend(ports),
            AccountQuickAccessCommand::Read {
                area: AccountQuickAccessArea::Security,
                from: None,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "NATIVE_ACCOUNT_ENTRY_RESPONSE_INVALID");
    }

    #[tokio::test]
    async fn router_façade_serves_exact_area_route() {
        let ports = Arc::new(Ports::new(
            "user-1",
            json!({"pinnedIds": ["access"], "version": 1}),
        ));
        let target = AccountQuickAccessTarget {
            host: "account.example.test".to_owned(),
            origin: "https://account.example.test".to_owned(),
            backend: Arc::new(backend(ports)),
        };
        let router = native_r3_account_quick_access_router(vec![target]).unwrap();
        let unknown = router
            .oneshot(
                Request::builder()
                    .uri("/api/v1/account/quick-access/unknown")
                    .header(header::HOST, "account.example.test")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
        let known = native_r3_account_quick_access_router(vec![AccountQuickAccessTarget {
            host: "account.example.test".to_owned(),
            origin: "https://account.example.test".to_owned(),
            backend: Arc::new(backend(Arc::new(Ports::new(
                "user-1",
                json!({"pinnedIds": ["access"], "version": 1}),
            )))),
        }])
        .unwrap()
        .oneshot(
            Request::builder()
                .uri("/api/v1/account/quick-access/my-access")
                .header(header::HOST, "account.example.test")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(known.status(), StatusCode::OK);
        assert_eq!(
            known.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
    }
}
