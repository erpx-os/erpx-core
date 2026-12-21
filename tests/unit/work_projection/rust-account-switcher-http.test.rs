//! Native Account switcher HTTP contract, mirroring the TS adapter gates in
//! `modules/work-projection/server/src/adapters/account-switcher.ts`:
//! unknown Host 404, focus-check envelope, denied provider read -> null,
//! origin 403, content-type 415, oversize 413, schema 422, account 409,
//! provider CAS 409 before idempotency 422, workspace/front CAS 409s and the
//! same-host vs handoff href rule.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, Response, StatusCode, body::to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_work_projection_server::public::account_switcher::{
    AccountSwitcherBackend, AccountSwitcherFuture, AccountSwitcherHttpState, AccountSwitcherTarget,
    FrontRoleScope, HoldingWorkspaceScope, ProviderChoice, ProviderContext, SwitcherPageAccess,
    SwitcherRole, SwitcherRoleVersion, SwitcherRoles, SwitcherUser, SwitcherWorkspace,
    SwitcherWorkspaceKind, account_switcher_router, holding_front_ui_url, holding_ui_url,
    parse_holding_route_internal,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

const HOST: &str = "sales.erpxbrowser.test:3102";
const ORIGIN: &str = "http://127.0.0.1:3102";
const ADMIN_HOST: &str = "admin.erpxbrowser.test:3102";
const ADMIN_ORIGIN: &str = "http://127.0.0.1:3103";
const HEX64: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn work_workspace() -> SwitcherWorkspace {
    SwitcherWorkspace {
        key: "https://sales.example.test/launch?app=sales".into(),
        label: "Acme · Acme Co · Sales".into(),
        kind: SwitcherWorkspaceKind::Work,
        holding: "Acme".into(),
        company: "Acme Co".into(),
        workspace: "Acme Co".into(),
        branch: None,
        scope: HoldingWorkspaceScope::Holding {
            holding_slug: "acme".into(),
        },
        purchase_purpose: Some("new-work".into()),
        source_record: false,
        management: false,
        product_id: "sales".into(),
        company_id: "company-1".into(),
        target: "/holdings/acme/sales/orders".into(),
    }
}

fn manufacturing_workspace() -> SwitcherWorkspace {
    SwitcherWorkspace {
        key: "https://manufacturing.example.test/launch?app=manufacturing".into(),
        label: "Acme · Acme Co · Manufacturing".into(),
        kind: SwitcherWorkspaceKind::Work,
        holding: "Acme".into(),
        company: "Acme Co".into(),
        workspace: "Acme Co".into(),
        branch: None,
        scope: HoldingWorkspaceScope::Holding {
            holding_slug: "acme".into(),
        },
        purchase_purpose: Some("new-work".into()),
        source_record: false,
        management: false,
        product_id: "manufacturing".into(),
        company_id: "company-1".into(),
        target: "/holdings/acme/production/orders".into(),
    }
}

fn front_workspace() -> SwitcherWorkspace {
    SwitcherWorkspace {
        key: "https://pos.example.test/launch?app=pos".into(),
        label: "Acme · Acme Co · POS".into(),
        kind: SwitcherWorkspaceKind::Front,
        holding: "Acme".into(),
        company: "Acme Co".into(),
        workspace: "Acme Co".into(),
        branch: None,
        scope: HoldingWorkspaceScope::Department {
            holding_slug: "acme".into(),
            branch_slug: Some("pos".into()),
            department_slug: "counter-1".into(),
        },
        purchase_purpose: Some("history".into()),
        source_record: true,
        management: false,
        product_id: "pos".into(),
        company_id: "company-1".into(),
        target: "/acme/pos/counter-1/orders".into(),
    }
}

struct Fake {
    calls: Arc<Mutex<Vec<String>>>,
    provider_denied: bool,
    page_denied: bool,
    page_choose_role: bool,
    with_manufacturing: bool,
    holding_slug: Option<String>,
}

impl Fake {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            calls: Arc::new(Mutex::new(Vec::new())),
            provider_denied: true,
            page_denied: false,
            page_choose_role: false,
            with_manufacturing: false,
            holding_slug: None,
        })
    }
    fn record(&self, call: &str) {
        self.calls.lock().unwrap().push(call.to_owned());
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl AccountSwitcherBackend for Fake {
    fn session_user<'a>(&'a self, _: &'a HeaderMap) -> AccountSwitcherFuture<'a, SwitcherUser> {
        Box::pin(async move {
            self.record("session_user");
            Ok(SwitcherUser {
                id: "user-1".into(),
                name: "Ada".into(),
                email: "ada@example.test".into(),
            })
        })
    }

    fn workspaces<'a>(
        &'a self,
        _: &'a HeaderMap,
    ) -> AccountSwitcherFuture<'a, Vec<SwitcherWorkspace>> {
        Box::pin(async move {
            self.record("workspaces");
            let mut choices = vec![work_workspace(), front_workspace()];
            if self.with_manufacturing {
                choices.push(manufacturing_workspace());
            }
            Ok(choices)
        })
    }

    fn front_role_state<'a>(
        &'a self,
        _: &'a HeaderMap,
        scope: &'a FrontRoleScope,
    ) -> AccountSwitcherFuture<'a, SwitcherRoles> {
        Box::pin(async move {
            self.record(&format!(
                "front_role_state:{}:{}:{}",
                scope.holding, scope.app, scope.location
            ));
            Ok(SwitcherRoles {
                roles: vec![SwitcherRole {
                    id: "assignment-front".into(),
                    label: "Cashier".into(),
                    version: SwitcherRoleVersion::Number(4),
                    selected: false,
                }],
                revision: 2,
            })
        })
    }

    fn work_role_choices<'a>(
        &'a self,
        _: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
    ) -> AccountSwitcherFuture<'a, SwitcherRoles> {
        Box::pin(async move {
            self.record(&format!("work_role_choices:{}", workspace.product_id));
            Ok(SwitcherRoles {
                roles: vec![SwitcherRole {
                    id: "assignment-work".into(),
                    label: "Seller".into(),
                    version: SwitcherRoleVersion::Number(7),
                    selected: true,
                }],
                revision: 9,
            })
        })
    }

    fn provider_read<'a>(&'a self, _: &'a HeaderMap) -> AccountSwitcherFuture<'a, ProviderContext> {
        Box::pin(async move {
            self.record("provider_read");
            if self.provider_denied {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "PROVIDER_FORBIDDEN",
                    "No Platform roles.",
                ));
            }
            Ok(ProviderContext {
                account_key: "account-key".into(),
                context_key: "context-key".into(),
                selected_id: "assignment-provider".into(),
                revision: 5,
                choices: vec![ProviderChoice {
                    id: "assignment-provider".into(),
                    label: "Platform owner".into(),
                    version: HEX64.into(),
                }],
            })
        })
    }

    fn select_provider<'a>(
        &'a self,
        _: &'a HeaderMap,
        assignment_id: &'a str,
        key: &'a str,
    ) -> AccountSwitcherFuture<'a, ()> {
        Box::pin(async move {
            self.record(&format!("select_provider:{assignment_id}:{key}"));
            Ok(())
        })
    }

    fn select_front_role<'a>(
        &'a self,
        _: &'a HeaderMap,
        scope: &'a FrontRoleScope,
        assignment_id: &'a str,
        version: i64,
        revision: i64,
    ) -> AccountSwitcherFuture<'a, ()> {
        Box::pin(async move {
            self.record(&format!(
                "select_front_role:{}:{}:{version}:{revision}",
                scope.app, assignment_id
            ));
            Ok(())
        })
    }

    fn select_admin_role<'a>(
        &'a self,
        _: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        assignment_id: &'a str,
        revision: i64,
        version: i64,
    ) -> AccountSwitcherFuture<'a, ()> {
        Box::pin(async move {
            self.record(&format!(
                "select_admin_role:{}:{assignment_id}:{revision}:{version}",
                workspace.product_id
            ));
            Ok(())
        })
    }

    fn select_product_role<'a>(
        &'a self,
        _: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        assignment_id: &'a str,
        revision: i64,
        version: i64,
    ) -> AccountSwitcherFuture<'a, ()> {
        Box::pin(async move {
            self.record(&format!(
                "select_product_role:{}:{assignment_id}:{revision}:{version}",
                workspace.product_id
            ));
            Ok(())
        })
    }

    fn product_handoff(&self, product_id: &str, path: &str) -> Option<String> {
        Some(format!(
            "https://{product_id}.example.test/sso/start?next={path}"
        ))
    }

    fn product_page_access<'a>(
        &'a self,
        _: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        path: &'a str,
    ) -> AccountSwitcherFuture<'a, SwitcherPageAccess> {
        Box::pin(async move {
            self.record(&format!(
                "product_page_access:{}:{path}",
                workspace.product_id
            ));
            if self.page_denied {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "PRODUCT_ROLE_REQUIRED",
                    "None of your current roles can open this product page in this workspace.",
                ));
            }
            Ok(SwitcherPageAccess {
                target: if self.page_choose_role {
                    None
                } else {
                    Some(path.to_owned())
                },
                choose_role: format!(
                    "/choose-work-role?companyId={}&next={path}",
                    workspace.company_id
                ),
            })
        })
    }

    fn admin_page_access<'a>(
        &'a self,
        _: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        path: &'a str,
    ) -> AccountSwitcherFuture<'a, SwitcherPageAccess> {
        Box::pin(async move {
            self.record(&format!("admin_page_access:{path}"));
            if self.page_denied {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "ADMIN_ROLE_REQUIRED",
                    "None of your current roles can open this Admin page in this workspace.",
                ));
            }
            Ok(SwitcherPageAccess {
                target: if self.page_choose_role {
                    None
                } else {
                    Some(path.to_owned())
                },
                choose_role: format!(
                    "/admin/choose-work-role?companyId={}&next={path}",
                    workspace.company_id
                ),
            })
        })
    }

    fn holding_host_for_host(&self, _host: &str) -> Option<String> {
        self.holding_slug.clone()
    }

    fn parse_holding_route(&self, holding_slug: &str, pathname: &str) -> Option<String> {
        parse_holding_route_internal(holding_slug, pathname, false)
    }

    fn holding_ui_url(&self, value: &str, company: Option<&str>) -> Option<String> {
        holding_ui_url(value, company, false)
    }

    fn holding_front_ui_url(&self, value: &str, app: &str) -> Option<String> {
        holding_front_ui_url(value, app, false)
    }
}

fn state(backend: Arc<Fake>) -> AccountSwitcherHttpState {
    AccountSwitcherHttpState::new(vec![
        AccountSwitcherTarget {
            host: HOST.into(),
            audience: "sales".into(),
            origin: ORIGIN.into(),
            backend: backend.clone(),
        },
        AccountSwitcherTarget {
            host: ADMIN_HOST.into(),
            audience: "admin".into(),
            origin: ADMIN_ORIGIN.into(),
            backend,
        },
    ])
    .unwrap()
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Runtime::new().unwrap().block_on(future)
}

fn headers(host: &str, origin: Option<&str>) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert("host", host.parse().unwrap());
    if let Some(origin) = origin {
        headers.insert("origin", origin.parse().unwrap());
    }
    headers
}

fn post_headers(host: &str, origin: &str, key: Option<&str>) -> HeaderMap {
    let mut headers = headers(host, Some(origin));
    headers.insert("content-type", "application/json".parse().unwrap());
    if let Some(key) = key {
        headers.insert("idempotency-key", key.parse().unwrap());
    }
    headers
}

async fn body(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn selection(workspace_key: &str, assignment_id: &str, revision: i64, version: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "workspaceKey": workspace_key,
        "assignmentId": assignment_id,
        "revision": revision,
        "version": version,
        "accountKey": "user-1",
    }))
    .unwrap()
}

#[test]
fn unknown_host_is_404_even_for_focus_check() {
    let fake = Fake::new();
    let state = state(fake.clone());
    let response = block_on(state.context(&headers("unknown.test", None), Some("check=1")));
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    let value = block_on(body(response));
    assert_eq!(value["error"]["code"], "NOT_FOUND");
    assert!(fake.calls().is_empty());
}

#[test]
fn focus_check_returns_only_the_user_without_enumerating_workspaces() {
    let fake = Fake::new();
    let state = state(fake.clone());
    let response = block_on(state.context(&headers(HOST, None), Some("check=1")));
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    assert_eq!(response.headers()["referrer-policy"], "no-referrer");
    let value = block_on(body(response));
    assert_eq!(value["data"]["user"]["id"], "user-1");
    assert!(value["data"]["workspaces"].is_null());
    assert_eq!(fake.calls(), ["session_user"]);
}

#[test]
fn full_context_maps_workspace_roles_and_denied_provider_to_null() {
    let fake = Fake::new();
    let state = state(fake.clone());
    let query = format!(
        "workspace={}",
        front_workspace()
            .key
            .replace(':', "%3A")
            .replace('/', "%2F")
            .replace('?', "%3F")
            .replace('=', "%3D")
    );
    let response = block_on(state.context(&headers(HOST, None), Some(&query)));
    assert_eq!(response.status(), StatusCode::OK);
    let value = block_on(body(response));
    assert_eq!(value["data"]["workspaces"].as_array().unwrap().len(), 2);
    assert_eq!(value["data"]["workspace"]["productId"], "pos");
    assert_eq!(value["data"]["workspace"]["kind"], "front");
    assert_eq!(value["data"]["workspace"]["holding"], "Acme");
    assert_eq!(value["data"]["workspace"]["company"], "Acme Co");
    assert_eq!(value["data"]["workspace"]["workspace"], "Acme Co");
    assert_eq!(value["data"]["workspace"]["scope"]["kind"], "department");
    assert_eq!(value["data"]["workspace"]["scope"]["holdingSlug"], "acme");
    assert_eq!(value["data"]["workspace"]["scope"]["branchSlug"], "pos");
    assert_eq!(value["data"]["workspace"]["scope"]["departmentSlug"], "counter-1");
    assert_eq!(value["data"]["workspace"]["purchasePurpose"], "history");
    assert_eq!(value["data"]["workspace"]["sourceRecord"], true);
    assert_eq!(value["data"]["workspaces"][0]["purchasePurpose"], "new-work");
    assert_eq!(value["data"]["workspaces"][0]["sourceRecord"], false);
    assert_eq!(value["data"]["roles"][0]["id"], "assignment-front");
    assert_eq!(value["data"]["roles"][0]["version"], 4);
    assert_eq!(value["data"]["revision"], 2);
    assert!(value["data"]["provider"].is_null());
    assert!(
        fake.calls()
            .contains(&"front_role_state:acme:pos:counter-1/orders".to_owned()),
        "calls: {:?}",
        fake.calls()
    );
}

#[test]
fn provider_read_failure_beyond_denied_propagates() {
    struct Broken;
    impl AccountSwitcherBackend for Broken {
        fn session_user<'a>(&'a self, _: &'a HeaderMap) -> AccountSwitcherFuture<'a, SwitcherUser> {
            Box::pin(async {
                Ok(SwitcherUser {
                    id: "user-1".into(),
                    name: "Ada".into(),
                    email: "ada@example.test".into(),
                })
            })
        }
        fn workspaces<'a>(
            &'a self,
            _: &'a HeaderMap,
        ) -> AccountSwitcherFuture<'a, Vec<SwitcherWorkspace>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn front_role_state<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a FrontRoleScope,
        ) -> AccountSwitcherFuture<'a, SwitcherRoles> {
            Box::pin(async move { unreachable!() })
        }
        fn work_role_choices<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a SwitcherWorkspace,
        ) -> AccountSwitcherFuture<'a, SwitcherRoles> {
            Box::pin(async move { unreachable!() })
        }
        fn provider_read<'a>(
            &'a self,
            _: &'a HeaderMap,
        ) -> AccountSwitcherFuture<'a, ProviderContext> {
            Box::pin(async move {
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "PROVIDER_UNAVAILABLE",
                    "Provider store unavailable.",
                ))
            })
        }
        fn select_provider<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a str,
            _: &'a str,
        ) -> AccountSwitcherFuture<'a, ()> {
            Box::pin(async move { unreachable!() })
        }
        fn select_front_role<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a FrontRoleScope,
            _: &'a str,
            _: i64,
            _: i64,
        ) -> AccountSwitcherFuture<'a, ()> {
            Box::pin(async move { unreachable!() })
        }
        fn select_admin_role<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a SwitcherWorkspace,
            _: &'a str,
            _: i64,
            _: i64,
        ) -> AccountSwitcherFuture<'a, ()> {
            Box::pin(async move { unreachable!() })
        }
        fn select_product_role<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a SwitcherWorkspace,
            _: &'a str,
            _: i64,
            _: i64,
        ) -> AccountSwitcherFuture<'a, ()> {
            Box::pin(async move { unreachable!() })
        }
        fn product_handoff(&self, _: &str, _: &str) -> Option<String> {
            None
        }
        fn product_page_access<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a SwitcherWorkspace,
            _: &'a str,
        ) -> AccountSwitcherFuture<'a, SwitcherPageAccess> {
            Box::pin(async move { unreachable!() })
        }
        fn admin_page_access<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a SwitcherWorkspace,
            _: &'a str,
        ) -> AccountSwitcherFuture<'a, SwitcherPageAccess> {
            Box::pin(async move { unreachable!() })
        }
    }
    let state = AccountSwitcherHttpState::new(vec![AccountSwitcherTarget {
        host: HOST.into(),
        audience: "sales".into(),
        origin: ORIGIN.into(),
        backend: Arc::new(Broken),
    }])
    .unwrap();
    let response = block_on(state.context(&headers(HOST, None), None));
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let value = block_on(body(response));
    assert_eq!(value["error"]["code"], "PROVIDER_UNAVAILABLE");
}

#[test]
fn role_selection_rejects_wrong_origin_before_any_backend_read() {
    let fake = Fake::new();
    let state = state(fake.clone());
    let payload = selection("provider", "assignment-provider", 5, json!(HEX64));
    let response = block_on(state.select_role(
        &post_headers(HOST, "https://evil.test", Some("role-key-123")),
        Some(&payload),
    ));
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let value = block_on(body(response));
    assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
    assert!(fake.calls().is_empty());

    // Missing Origin is also forbidden (TS compares against the exact origin).
    let response = block_on(state.select_role(&headers(HOST, None), Some(&payload)));
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[test]
fn role_selection_requires_json_content_type_then_bounded_body() {
    let fake = Fake::new();
    let state = state(fake.clone());
    let payload = selection("provider", "assignment-provider", 5, json!(HEX64));

    let mut plain = post_headers(HOST, ORIGIN, None);
    plain.insert("content-type", "text/plain".parse().unwrap());
    let response = block_on(state.select_role(&plain, Some(&payload)));
    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let value = block_on(body(response));
    assert_eq!(value["error"]["code"], "JSON_REQUIRED");

    // Transport oversize (None) is 413 only after origin + content-type pass.
    let response = block_on(state.select_role(&post_headers(HOST, ORIGIN, None), None));
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let value = block_on(body(response));
    assert_eq!(value["error"]["code"], "REQUEST_TOO_LARGE");

    let response =
        block_on(state.select_role(&post_headers(HOST, ORIGIN, None), Some(b"not json")));
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let value = block_on(body(response));
    assert_eq!(value["error"]["code"], "VALIDATION_FAILED");
    assert!(fake.calls().is_empty());
}

#[test]
fn role_selection_rejects_changed_account() {
    let fake = Fake::new();
    let state = state(fake.clone());
    let payload = serde_json::to_vec(&json!({
        "workspaceKey": "provider",
        "assignmentId": "assignment-provider",
        "revision": 5,
        "version": HEX64,
        "accountKey": "someone-else",
    }))
    .unwrap();
    let response = block_on(state.select_role(
        &post_headers(HOST, ORIGIN, Some("role-key-123")),
        Some(&payload),
    ));
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let value = block_on(body(response));
    assert_eq!(value["error"]["code"], "ACCOUNT_CHANGED");
    assert_eq!(fake.calls(), ["session_user"]);
}

#[test]
fn provider_cas_fails_before_idempotency_key_validation() {
    let fake = Arc::new(Fake {
        calls: Arc::new(Mutex::new(Vec::new())),
        provider_denied: false,
        page_denied: false,
        page_choose_role: false,
        with_manufacturing: false,
        holding_slug: None,
    });
    let state = state(fake.clone());
    // Stale revision + missing key: TS checks CAS first (:86-87).
    let payload = selection("provider", "assignment-provider", 4, json!(HEX64));
    let response = block_on(state.select_role(&post_headers(HOST, ORIGIN, None), Some(&payload)));
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let value = block_on(body(response));
    assert_eq!(value["error"]["code"], "PROVIDER_CONTEXT_CHANGED");
    assert!(
        !fake
            .calls()
            .iter()
            .any(|call| call.starts_with("select_provider")),
        "calls: {:?}",
        fake.calls()
    );
}

#[test]
fn provider_selection_requires_captured_key_then_selects() {
    let fake = Fake::new();
    let state = AccountSwitcherHttpState::new(vec![AccountSwitcherTarget {
        host: HOST.into(),
        audience: "sales".into(),
        origin: ORIGIN.into(),
        backend: {
            let clone = Fake {
                calls: fake.calls.clone(),
                provider_denied: false,
                page_denied: false,
                page_choose_role: false,
                with_manufacturing: false,
                holding_slug: None,
            };
            Arc::new(clone)
        },
    }])
    .unwrap();
    let payload = selection("provider", "assignment-provider", 5, json!(HEX64));

    let response = block_on(state.select_role(&post_headers(HOST, ORIGIN, None), Some(&payload)));
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let value = block_on(body(response));
    assert_eq!(value["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");

    let response = block_on(state.select_role(
        &post_headers(HOST, ORIGIN, Some("role-key-123")),
        Some(&payload),
    ));
    assert_eq!(response.status(), StatusCode::OK);
    let value = block_on(body(response));
    assert_eq!(
        value["data"]["href"],
        "https://admin.example.test/sso/start?next=/provider"
    );
    assert!(
        fake.calls()
            .contains(&"select_provider:assignment-provider:role-key-123".to_owned()),
        "calls: {:?}",
        fake.calls()
    );
}

#[test]
fn provider_selection_on_admin_audience_stays_on_host() {
    let fake = Arc::new(Fake {
        calls: Arc::new(Mutex::new(Vec::new())),
        provider_denied: false,
        page_denied: false,
        page_choose_role: false,
        with_manufacturing: false,
        holding_slug: None,
    });
    let state = AccountSwitcherHttpState::new(vec![AccountSwitcherTarget {
        host: ADMIN_HOST.into(),
        audience: "admin".into(),
        origin: ADMIN_ORIGIN.into(),
        backend: fake,
    }])
    .unwrap();
    let payload = selection("provider", "assignment-provider", 5, json!(HEX64));
    let response = block_on(state.select_role(
        &post_headers(ADMIN_HOST, ADMIN_ORIGIN, Some("role-key-123")),
        Some(&payload),
    ));
    assert_eq!(response.status(), StatusCode::OK);
    let value = block_on(body(response));
    assert_eq!(value["data"]["href"], "/provider");
}

#[test]
fn work_selection_requires_known_workspace_and_numeric_version() {
    let fake = Fake::new();
    let state = state(fake.clone());

    let payload = selection(
        "https://unknown.test/launch",
        "assignment-work",
        9,
        json!(7),
    );
    let response = block_on(state.select_role(
        &post_headers(HOST, ORIGIN, Some("role-key-123")),
        Some(&payload),
    ));
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let value = block_on(body(response));
    assert_eq!(value["error"]["code"], "WORK_CONTEXT_CHANGED");
    assert_eq!(
        value["error"]["message"],
        "Your workspace access changed. Review the current choices."
    );

    let payload = selection(&work_workspace().key, "assignment-work", 9, json!(HEX64));
    let response = block_on(state.select_role(
        &post_headers(HOST, ORIGIN, Some("role-key-123")),
        Some(&payload),
    ));
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let value = block_on(body(response));
    assert_eq!(value["error"]["code"], "WORK_CONTEXT_CHANGED");
}

#[test]
fn work_selection_same_host_keeps_target_and_cross_host_handoffs_off() {
    let fake = Fake::new();
    let state = state(fake.clone());
    let payload = selection(&work_workspace().key, "assignment-work", 9, json!(7));
    let response = block_on(state.select_role(
        &post_headers(HOST, ORIGIN, Some("role-key-123")),
        Some(&payload),
    ));
    assert_eq!(response.status(), StatusCode::OK);
    let value = block_on(body(response));
    assert_eq!(value["data"]["href"], "/holdings/acme/sales/orders");
    assert!(
        fake.calls()
            .contains(&"select_product_role:sales:assignment-work:9:7".to_owned()),
        "calls: {:?}",
        fake.calls()
    );
}

#[test]
fn front_selection_checks_daily_option_before_selecting() {
    let fake = Fake::new();
    let state = state(fake.clone());

    let stale = selection(&front_workspace().key, "assignment-front", 2, json!(3));
    let response = block_on(state.select_role(
        &post_headers(HOST, ORIGIN, Some("role-key-123")),
        Some(&stale),
    ));
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let value = block_on(body(response));
    assert_eq!(value["error"]["code"], "WORK_CONTEXT_CHANGED");
    assert_eq!(value["error"]["message"], "Review the current daily roles.");

    let current = selection(&front_workspace().key, "assignment-front", 2, json!(4));
    let response = block_on(state.select_role(
        &post_headers(HOST, ORIGIN, Some("role-key-123")),
        Some(&current),
    ));
    assert_eq!(response.status(), StatusCode::OK);
    let value = block_on(body(response));
    // Audience is sales, product is pos: cross-host handoff href.
    assert_eq!(
        value["data"]["href"],
        "https://pos.example.test/sso/start?next=/acme/pos/counter-1/orders"
    );
    assert!(
        fake.calls()
            .contains(&"select_front_role:pos:assignment-front:4:2".to_owned()),
        "calls: {:?}",
        fake.calls()
    );
}

const MFG_HOST: &str = "manufacturing.erpxbrowser.test:3102";
const MFG_ORIGIN: &str = "http://127.0.0.1:3104";
const APPS_HANDOFF: &str = "https://apps.example.test/sso/start?next=/";

fn cont_fake(
    page_denied: bool,
    page_choose_role: bool,
    provider_denied: bool,
    holding_slug: Option<&str>,
) -> Arc<Fake> {
    Arc::new(Fake {
        calls: Arc::new(Mutex::new(Vec::new())),
        provider_denied,
        page_denied,
        page_choose_role,
        with_manufacturing: true,
        holding_slug: holding_slug.map(str::to_owned),
    })
}

fn continue_state(backend: Arc<Fake>) -> AccountSwitcherHttpState {
    AccountSwitcherHttpState::new(vec![
        AccountSwitcherTarget {
            host: HOST.into(),
            audience: "sales".into(),
            origin: ORIGIN.into(),
            backend: backend.clone(),
        },
        AccountSwitcherTarget {
            host: ADMIN_HOST.into(),
            audience: "admin".into(),
            origin: ADMIN_ORIGIN.into(),
            backend: backend.clone(),
        },
        AccountSwitcherTarget {
            host: MFG_HOST.into(),
            audience: "manufacturing".into(),
            origin: MFG_ORIGIN.into(),
            backend,
        },
    ])
    .unwrap()
}

fn enc(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                encoded.push(byte as char)
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

fn continue_query(next: &str, extra: &str) -> String {
    let base = format!("next={}", enc(next));
    if extra.is_empty() {
        base
    } else {
        format!("{base}&{extra}")
    }
}

async fn body_string(response: Response) -> String {
    let bytes = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn location_of(response: &Response) -> String {
    response.headers()["location"].to_str().unwrap().to_owned()
}

#[test]
fn continue_valid_manufacturing_target_redirects_303() {
    let fake = cont_fake(false, false, true, None);
    let state = continue_state(fake.clone());
    let query = continue_query(
        "/holdings/acme/production/orders/123",
        "companyId=company-1",
    );
    let response = block_on(state.account_continue(&headers(MFG_HOST, None), Some(&query)));
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        location_of(&response),
        format!("{MFG_ORIGIN}/holdings/acme/production/orders/123")
    );
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    assert_eq!(response.headers()["referrer-policy"], "no-referrer");
    assert!(
        fake.calls().contains(
            &"product_page_access:manufacturing:/holdings/acme/production/orders/123".to_owned()
        ),
        "calls: {:?}",
        fake.calls()
    );
    assert!(
        !fake.calls().iter().any(|call| call.starts_with("select_")),
        "calls: {:?}",
        fake.calls()
    );
}

#[test]
fn continue_denied_and_cross_holding_fall_back_without_entry() {
    let fake = cont_fake(true, false, true, None);
    let state = continue_state(fake.clone());
    let query = continue_query(
        "/holdings/acme/production/orders/123",
        "companyId=company-1",
    );
    let response = block_on(state.account_continue(&headers(MFG_HOST, None), Some(&query)));
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location_of(&response), APPS_HANDOFF);
    assert!(
        !fake.calls().iter().any(|call| call.starts_with("select_")),
        "calls: {:?}",
        fake.calls()
    );

    let fake = cont_fake(false, false, true, Some("acme"));
    let state = continue_state(fake.clone());
    let query = continue_query(
        "/holdings/northstar/production/orders/123",
        "companyId=company-1",
    );
    let response = block_on(state.account_continue(&headers(MFG_HOST, None), Some(&query)));
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location_of(&response), APPS_HANDOFF);
    assert!(
        !fake
            .calls()
            .iter()
            .any(|call| call.starts_with("product_page_access")),
        "calls: {:?}",
        fake.calls()
    );
}

#[test]
fn continue_resume_ok_false_and_fallback_false() {
    let fake = cont_fake(false, false, true, None);
    let state = continue_state(fake.clone());
    let query = continue_query("/holdings/acme/production/orders", "resume=1&account=user-1");
    let response = block_on(state.account_continue(&headers(MFG_HOST, None), Some(&query)));
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/html"),
        "content-type: {:?}",
        response.headers()["content-type"]
    );
    let csp = response.headers()["content-security-policy"]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(csp.contains(&format!("frame-ancestors {MFG_ORIGIN}")), "csp: {csp}");
    let nonce = csp
        .split("nonce-")
        .nth(1)
        .and_then(|rest| rest.split('\'').next())
        .unwrap_or_default()
        .to_owned();
    assert!(!nonce.is_empty(), "csp: {csp}");
    let text = block_on(body_string(response));
    assert!(text.contains(&format!("nonce=\"{nonce}\"")), "body: {text}");
    assert!(text.contains("\"erpx:account-resumed\""), "body: {text}");
    assert!(text.contains("\"ok\":true"), "body: {text}");
    assert!(text.contains("\"userId\":\"user-1\""), "body: {text}");

    let query = continue_query("/holdings/acme/production/orders", "resume=1&account=someone-else");
    let response = block_on(state.account_continue(&headers(MFG_HOST, None), Some(&query)));
    assert_eq!(response.status(), StatusCode::OK);
    let text = block_on(body_string(response));
    assert!(text.contains("\"ok\":false"), "body: {text}");

    let fake = cont_fake(true, false, true, None);
    let state = continue_state(fake.clone());
    let query = continue_query("/holdings/acme/production/orders", "resume=1&account=user-1");
    let response = block_on(state.account_continue(&headers(MFG_HOST, None), Some(&query)));
    assert_eq!(response.status(), StatusCode::OK);
    let text = block_on(body_string(response));
    assert!(text.contains("\"ok\":false"), "body: {text}");
}

#[test]
fn continue_open_redirect_next_lands_on_root() {
    let fake = cont_fake(false, false, true, None);
    let state = continue_state(fake.clone());
    for next in ["https://evil.test/x", "//evil.test/x", "/sso/start?next=/holdings/acme/home"] {
        let query = continue_query(next, "");
        let response = block_on(state.account_continue(&headers(MFG_HOST, None), Some(&query)));
        assert_eq!(response.status(), StatusCode::SEE_OTHER, "next: {next}");
        assert_eq!(location_of(&response), format!("{MFG_ORIGIN}/"), "next: {next}");
    }
}

#[test]
fn continue_choose_role_when_no_live_selection() {
    let fake = cont_fake(false, true, true, None);
    let state = continue_state(fake.clone());
    let query = continue_query(
        "/holdings/acme/production/orders/123",
        "companyId=company-1",
    );
    let response = block_on(state.account_continue(&headers(MFG_HOST, None), Some(&query)));
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        location_of(&response),
        format!(
            "{MFG_ORIGIN}/choose-work-role?companyId=company-1&next=/holdings/acme/production/orders/123"
        )
    );
}

#[test]
fn continue_holding_final_rewrite_to_holding_host() {
    let fake = cont_fake(false, false, true, Some("acme"));
    let state = continue_state(fake.clone());
    let query = continue_query(
        "/holdings/acme/production/orders/123",
        "companyId=company-1",
    );
    let response = block_on(state.account_continue(&headers(MFG_HOST, None), Some(&query)));
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        location_of(&response),
        "https://acme.jesadakorn.com/manufacturing/orders/123?company=company-1"
    );
}

#[test]
fn continue_admin_provider_read_then_from_and_denied_fallback() {
    let fake = cont_fake(false, false, false, None);
    let allowed_state = state(fake.clone());
    let query = continue_query("/provider", "");
    let response =
        block_on(allowed_state.account_continue(&headers(ADMIN_HOST, None), Some(&query)));
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location_of(&response), format!("{ADMIN_ORIGIN}/provider"));
    assert!(
        fake.calls().contains(&"provider_read".to_owned()),
        "calls: {:?}",
        fake.calls()
    );

    let fake = cont_fake(false, false, true, None);
    let denied_state = state(fake.clone());
    let response = block_on(denied_state.account_continue(&headers(ADMIN_HOST, None), Some(&query)));
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location_of(&response), APPS_HANDOFF);
}

#[test]
fn router_builds_and_rejects_duplicate_hosts() {
    let fake = Fake::new();
    let target = || AccountSwitcherTarget {
        host: HOST.into(),
        audience: "sales".into(),
        origin: ORIGIN.into(),
        backend: fake.clone(),
    };
    assert!(account_switcher_router(vec![target()]).is_ok());
    assert!(account_switcher_router(vec![target(), target()]).is_err());
}
