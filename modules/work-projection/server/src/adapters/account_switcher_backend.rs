//! Owner-local composition of the nine `AccountSwitcherBackend` legs from
//! six small bound ports. Composition implements each port from the ports
//! that already exist elsewhere (identity session facts, organization
//! workspace choices, identity/composition native work roles, the V13
//! provider-context port and configured product origins); this adapter
//! owns only the switcher mapping, freshness and selection-input rules
//! from `domain::account_switcher` / `application::account_switcher`.
//!
//! Binding map for the lead:
//! - `session_user`: identity session port -> [`SessionActor`] facts.
//! - `workspaces`: TS product/admin launcher enumeration -> raw choices.
//! - `front_role_state` / `select_front_role`: composition
//!   `native_work_roles::execute` (Inspect / Select) facts.
//! - `work_role_choices` / `select_admin_role` / `select_product_role`:
//!   composition `native_work_roles::execute_workspace`, with the
//!   workspace validated first by `admin_workspace_target` /
//!   `product_workspace_target`.
//! - `provider_read` / `select_provider`: V13 identity
//!   `ProviderContextPort` seed/selection.
//! - `product_handoff`: configured product origin (platform product-hosts
//!   rules stay platform-owned; the SSO wrap lives in the application fn).
use crate::adapters::account_switcher_http::{
    AccountSwitcherBackend, AccountSwitcherFuture, FrontRoleScope, ProviderContext,
    SwitcherPageAccess, SwitcherRoles, SwitcherUser, SwitcherWorkspace, SwitcherWorkspaceKind,
};
use crate::application::account_switcher::{
    FrontRoleSelection, FrontSelection, front_role_selection, front_role_state, product_handoff,
    provider_context, session_user,
};
use crate::domain::account_switcher::{
    AdminLaunchChoice, FrontRoleOption, ProductLaunchChoice, ProviderChoice, SessionActor,
    WorkRoleOption,
    form_encode, switcher_workspaces, work_roles,
};
use erpx_identity_access_server::public::provider_context::{
    ProviderContextSeed, ProviderContextSelection, provider_context_selection,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use std::sync::Arc;

/// Raw facts behind `front_role_state`, plus the access facts the Front
/// selection command needs (TS `state.access`, account-switcher `:100`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontRoleFacts {
    pub options: Vec<FrontRoleOption>,
    pub selection: Option<FrontSelection>,
    pub now: i64,
    pub access_user_id: String,
    pub access_session_id: String,
    /// Company of the resolved access. The router trait carries only the
    /// holding/app/location scope, so the bound port supplies the company
    /// it resolved (TS `workspace.companyId` / `access.scope.companyId`).
    pub access_company_id: String,
    pub access_expires_at: i64,
}

/// Raw admin/product role read behind `work_role_choices`; the port has
/// already validated the workspace target with the domain target fns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawWorkRoles {
    pub options: Vec<WorkRoleOption>,
    pub selected_id: Option<String>,
    pub revision: i64,
}

pub trait SwitcherSessionPort: Send + Sync {
    fn session_actor<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> AccountSwitcherFuture<'a, SessionActor>;
}

pub trait SwitcherLauncherPort: Send + Sync {
    fn launch_choices<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> AccountSwitcherFuture<'a, (Vec<ProductLaunchChoice>, Vec<AdminLaunchChoice>)>;
}

pub trait SwitcherFrontRolePort: Send + Sync {
    fn front_facts<'a>(
        &'a self,
        headers: &'a HeaderMap,
        scope: &'a FrontRoleScope,
    ) -> AccountSwitcherFuture<'a, FrontRoleFacts>;
    fn select_front_role<'a>(
        &'a self,
        headers: &'a HeaderMap,
        selection: &'a FrontRoleSelection,
    ) -> AccountSwitcherFuture<'a, ()>;
}

pub trait SwitcherWorkRolePort: Send + Sync {
    fn work_roles<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
    ) -> AccountSwitcherFuture<'a, RawWorkRoles>;
    fn select_admin_role<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        assignment_id: &'a str,
        revision: i64,
        version: i64,
    ) -> AccountSwitcherFuture<'a, ()>;
    fn select_product_role<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        assignment_id: &'a str,
        revision: i64,
        version: i64,
    ) -> AccountSwitcherFuture<'a, ()>;
    fn product_page_access<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        path: &'a str,
    ) -> AccountSwitcherFuture<'a, SwitcherPageAccess> {
        Box::pin(async move {
            let mut scoped = workspace.clone();
            scoped.target = path.to_owned();
            let raw = self.work_roles(headers, &scoped).await?;
            Ok(SwitcherPageAccess {
                target: raw.selected_id.map(|_| path.to_owned()),
                choose_role: format!(
                    "/choose-work-role?companyId={}&next={}",
                    workspace.company_id,
                    form_encode(path)
                ),
            })
        })
    }
    fn admin_page_access<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        path: &'a str,
    ) -> AccountSwitcherFuture<'a, SwitcherPageAccess> {
        Box::pin(async move {
            let mut scoped = workspace.clone();
            scoped.target = path.to_owned();
            let raw = self.work_roles(headers, &scoped).await?;
            Ok(SwitcherPageAccess {
                target: raw.selected_id.map(|_| path.to_owned()),
                choose_role: format!(
                    "/admin/choose-work-role?companyId={}&next={}",
                    workspace.company_id,
                    form_encode(path)
                ),
            })
        })
    }
}

fn value_pathname(value: &str) -> &str {
    let path = value.split(['?', '#']).next().unwrap_or_default();
    match path.split_once("://") {
        Some((_, rest)) => match rest.find('/') {
            Some(index) => &rest[index..],
            None => "/",
        },
        None => path,
    }
}

fn holdings_value_slug(value: &str) -> String {
    let segments: Vec<&str> = value_pathname(value)
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    if segments.first() == Some(&"holdings") {
        segments.get(1).copied().unwrap_or_default().to_owned()
    } else {
        String::new()
    }
}

fn front_value_slug(value: &str) -> String {
    let mut segments = value_pathname(value)
        .split('/')
        .filter(|part| !part.is_empty());
    let first = segments.next().unwrap_or_default();
    if first == "front" {
        segments.next().unwrap_or_default().to_owned()
    } else {
        first.to_owned()
    }
}

pub trait SwitcherProviderPort: Send + Sync {
    fn provider_seed<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> AccountSwitcherFuture<'a, ProviderContextSeed>;
    fn select_provider<'a>(
        &'a self,
        headers: &'a HeaderMap,
        selection: &'a ProviderContextSelection,
        key: &'a str,
    ) -> AccountSwitcherFuture<'a, ()>;
}

/// Configured origin per product key; `None` renders no handoff, exactly
/// as an unconfigured TS `configuredProductOrigin` did.
pub trait SwitcherOriginPort: Send + Sync {
    fn product_origin(&self, product_id: &str) -> Option<String>;
}

/// The nine router legs composed from the six bound ports above.
pub struct LocalAccountSwitcherBackend {
    pub session: Arc<dyn SwitcherSessionPort>,
    pub launchers: Arc<dyn SwitcherLauncherPort>,
    pub front_roles: Arc<dyn SwitcherFrontRolePort>,
    pub work_roles: Arc<dyn SwitcherWorkRolePort>,
    pub provider: Arc<dyn SwitcherProviderPort>,
    pub origins: Arc<dyn SwitcherOriginPort>,
}

impl LocalAccountSwitcherBackend {
    pub fn new(
        session: Arc<dyn SwitcherSessionPort>,
        launchers: Arc<dyn SwitcherLauncherPort>,
        front_roles: Arc<dyn SwitcherFrontRolePort>,
        work_roles: Arc<dyn SwitcherWorkRolePort>,
        provider: Arc<dyn SwitcherProviderPort>,
        origins: Arc<dyn SwitcherOriginPort>,
    ) -> Self {
        Self {
            session,
            launchers,
            front_roles,
            work_roles,
            provider,
            origins,
        }
    }
}

impl AccountSwitcherBackend for LocalAccountSwitcherBackend {
    fn session_user<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> AccountSwitcherFuture<'a, SwitcherUser> {
        Box::pin(async move {
            let actor = self.session.session_actor(headers).await?;
            session_user(&actor)
        })
    }

    fn workspaces<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> AccountSwitcherFuture<'a, Vec<SwitcherWorkspace>> {
        Box::pin(async move {
            let (products, admins) = self.launchers.launch_choices(headers).await?;
            Ok(switcher_workspaces(&products, &admins))
        })
    }

    fn front_role_state<'a>(
        &'a self,
        headers: &'a HeaderMap,
        scope: &'a FrontRoleScope,
    ) -> AccountSwitcherFuture<'a, SwitcherRoles> {
        Box::pin(async move {
            let facts = self.front_roles.front_facts(headers, scope).await?;
            Ok(front_role_state(
                &facts.options,
                facts.selection.as_ref(),
                facts.now,
            ))
        })
    }

    fn work_role_choices<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
    ) -> AccountSwitcherFuture<'a, SwitcherRoles> {
        Box::pin(async move {
            match workspace.kind {
                SwitcherWorkspaceKind::Front => {
                    let scope = crate::adapters::account_switcher_http::front_parts(workspace)?;
                    self.front_role_state(headers, &scope).await
                }
                SwitcherWorkspaceKind::Admin | SwitcherWorkspaceKind::Work => {
                    let raw = self.work_roles.work_roles(headers, workspace).await?;
                    Ok(work_roles(
                        &raw.options,
                        raw.selected_id.as_deref(),
                        raw.revision,
                    ))
                }
            }
        })
    }

    fn provider_read<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> AccountSwitcherFuture<'a, ProviderContext> {
        Box::pin(async move {
            let seed = self.provider.provider_seed(headers).await?;
            let seed = ProviderContext {
                account_key: seed.account_key.clone(),
                context_key: seed.context_key.clone(),
                selected_id: seed.selected_id.clone(),
                revision: seed.revision,
                choices: seed
                    .choices
                    .iter()
                    .map(|choice| ProviderChoice {
                        id: choice.id.clone(),
                        label: choice.label.clone(),
                        version: choice.version.clone(),
                    })
                    .collect(),
            };
            Ok(provider_context(&seed))
        })
    }

    fn select_provider<'a>(
        &'a self,
        headers: &'a HeaderMap,
        assignment_id: &'a str,
        idempotency_key: &'a str,
    ) -> AccountSwitcherFuture<'a, ()> {
        Box::pin(async move {
            let seed = self.provider.provider_seed(headers).await?;
            let selection = provider_context_selection(&seed, assignment_id)?;
            self.provider
                .select_provider(headers, &selection, idempotency_key)
                .await
        })
    }

    fn select_front_role<'a>(
        &'a self,
        headers: &'a HeaderMap,
        scope: &'a FrontRoleScope,
        assignment_id: &'a str,
        version: i64,
        revision: i64,
    ) -> AccountSwitcherFuture<'a, ()> {
        Box::pin(async move {
            // Re-read the access facts the selection command carries (TS
            // reuses the state read made for its CAS check in :97-100).
            let facts = self.front_roles.front_facts(headers, scope).await?;
            let selection = front_role_selection(
                &facts.access_user_id,
                &facts.access_session_id,
                &facts.access_company_id,
                assignment_id,
                version,
                revision,
                facts.access_expires_at,
            )?;
            self.front_roles
                .select_front_role(headers, &selection)
                .await
        })
    }

    fn select_admin_role<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        assignment_id: &'a str,
        revision: i64,
        version: i64,
    ) -> AccountSwitcherFuture<'a, ()> {
        Box::pin(async move {
            self.work_roles
                .select_admin_role(headers, workspace, assignment_id, revision, version)
                .await
        })
    }

    fn select_product_role<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        assignment_id: &'a str,
        revision: i64,
        version: i64,
    ) -> AccountSwitcherFuture<'a, ()> {
        Box::pin(async move {
            self.work_roles
                .select_product_role(headers, workspace, assignment_id, revision, version)
                .await
        })
    }

    fn product_handoff(&self, product_id: &str, path: &str) -> Option<String> {
        let origin = self.origins.product_origin(product_id);
        product_handoff(origin.as_deref(), product_id, path)
    }

    fn product_page_access<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        path: &'a str,
    ) -> AccountSwitcherFuture<'a, SwitcherPageAccess> {
        self.work_roles.product_page_access(headers, workspace, path)
    }

    fn admin_page_access<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        path: &'a str,
    ) -> AccountSwitcherFuture<'a, SwitcherPageAccess> {
        self.work_roles.admin_page_access(headers, workspace, path)
    }

    fn holding_host_for_host(&self, host: &str) -> Option<String> {
        if crate::adapters::account_switcher_launcher_ports::holding_routing_enabled() {
            crate::adapters::account_switcher_launcher_ports::holding_slug_for_host(host)
                .map(str::to_owned)
        } else {
            None
        }
    }

    fn parse_holding_route(&self, holding_slug: &str, pathname: &str) -> Option<String> {
        crate::adapters::account_switcher_launcher_ports::parse_holding_route_internal(
            holding_slug,
            pathname,
            crate::adapters::account_switcher_launcher_ports::company_address_routing(
                holding_slug,
            ),
        )
    }

    fn holding_ui_url(&self, value: &str, company: Option<&str>) -> Option<String> {
        crate::adapters::account_switcher_launcher_ports::holding_ui_url(
            value,
            company,
            crate::adapters::account_switcher_launcher_ports::company_address_routing(
                &holdings_value_slug(value),
            ),
        )
    }

    fn holding_front_ui_url(&self, value: &str, app: &str) -> Option<String> {
        crate::adapters::account_switcher_launcher_ports::holding_front_ui_url(
            value,
            app,
            crate::adapters::account_switcher_launcher_ports::company_address_routing(
                &front_value_slug(value),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::account_switcher_http::SwitcherWorkspaceKind;
    use erpx_identity_access_server::public::provider_context::ProviderContextChoice;
    use std::sync::Mutex;

    struct FakeSession;
    impl SwitcherSessionPort for FakeSession {
        fn session_actor<'a>(
            &'a self,
            _: &'a HeaderMap,
        ) -> AccountSwitcherFuture<'a, SessionActor> {
            Box::pin(async move {
                Ok(SessionActor {
                    id: "user-1".into(),
                    name: "Ada".into(),
                    email: "ada@example.test".into(),
                })
            })
        }
    }

    struct FakeLaunchers;
    impl SwitcherLauncherPort for FakeLaunchers {
        fn launch_choices<'a>(
            &'a self,
            _: &'a HeaderMap,
        ) -> AccountSwitcherFuture<'a, (Vec<ProductLaunchChoice>, Vec<AdminLaunchChoice>)> {
            Box::pin(async move {
                Ok((
                    vec![ProductLaunchChoice {
                        holding: "Acme".into(),
                        company: "Acme Co".into(),
                        workspace: "Acme Co".into(),
                        branch: None,
                        scope: crate::domain::account_switcher::HoldingWorkspaceScope::Holding {
                            holding_slug: "acme".into(),
                        },
                        company_id: "c1".into(),
                        product_id: "sales".into(),
                        product_label: "Sales".into(),
                        shell_front: false,
                        purchase_purpose: "new-work".into(),
                        source_record: false,
                        href: "https://sales.test/sso/start?next=%2Flaunch%3FcompanyId%3Dc1%26next%3D%252Fholdings%252Facme%252Fsales%252Forders".into(),
                    }],
                    vec![],
                ))
            })
        }
    }

    struct FakeFront {
        selected: Arc<Mutex<Option<FrontRoleSelection>>>,
    }
    impl SwitcherFrontRolePort for FakeFront {
        fn front_facts<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a FrontRoleScope,
        ) -> AccountSwitcherFuture<'a, FrontRoleFacts> {
            Box::pin(async move {
                Ok(FrontRoleFacts {
                    options: vec![FrontRoleOption {
                        id: "a1".into(),
                        label: None,
                        role: "cashier".into(),
                        version: Some(2),
                    }],
                    selection: Some(FrontSelection {
                        assignment_id: "a1".into(),
                        assignment_version: 2,
                        revision: 3,
                        expires_at: 100,
                    }),
                    now: 50,
                    access_user_id: "user-1".into(),
                    access_session_id: "sess-1".into(),
                    access_company_id: "c1".into(),
                    access_expires_at: 100,
                })
            })
        }
        fn select_front_role<'a>(
            &'a self,
            _: &'a HeaderMap,
            selection: &'a FrontRoleSelection,
        ) -> AccountSwitcherFuture<'a, ()> {
            Box::pin(async move {
                *self.selected.lock().unwrap() = Some(selection.clone());
                Ok(())
            })
        }
    }

    struct FakeWork;
    impl SwitcherWorkRolePort for FakeWork {
        fn work_roles<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a SwitcherWorkspace,
        ) -> AccountSwitcherFuture<'a, RawWorkRoles> {
            Box::pin(async move {
                Ok(RawWorkRoles {
                    options: vec![WorkRoleOption {
                        assignment_id: "w1".into(),
                        label: "Sales lead".into(),
                        assignment_version: 7,
                    }],
                    selected_id: Some("w1".into()),
                    revision: 2,
                })
            })
        }
        fn select_admin_role<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a SwitcherWorkspace,
            _: &'a str,
            _: i64,
            _: i64,
        ) -> AccountSwitcherFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn select_product_role<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a SwitcherWorkspace,
            _: &'a str,
            _: i64,
            _: i64,
        ) -> AccountSwitcherFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }

    struct FakeProvider {
        selected: Arc<Mutex<Option<ProviderContextSelection>>>,
    }
    fn seed() -> ProviderContextSeed {
        ProviderContextSeed {
            account_key: "user-1".into(),
            context_key: "ctx".into(),
            selected_id: "p1".into(),
            revision: 3,
            choices: vec![ProviderContextChoice {
                id: "p2".into(),
                label: "Two".into(),
                version: "v2".into(),
            }],
        }
    }
    impl SwitcherProviderPort for FakeProvider {
        fn provider_seed<'a>(
            &'a self,
            _: &'a HeaderMap,
        ) -> AccountSwitcherFuture<'a, ProviderContextSeed> {
            Box::pin(async move { Ok(seed()) })
        }
        fn select_provider<'a>(
            &'a self,
            _: &'a HeaderMap,
            selection: &'a ProviderContextSelection,
            _: &'a str,
        ) -> AccountSwitcherFuture<'a, ()> {
            Box::pin(async move {
                *self.selected.lock().unwrap() = Some(selection.clone());
                Ok(())
            })
        }
    }

    struct FakeOrigins;
    impl SwitcherOriginPort for FakeOrigins {
        fn product_origin(&self, product_id: &str) -> Option<String> {
            (product_id == "sales").then(|| "https://sales.test".to_owned())
        }
    }

    fn backend() -> (
        LocalAccountSwitcherBackend,
        Arc<Mutex<Option<FrontRoleSelection>>>,
        Arc<Mutex<Option<ProviderContextSelection>>>,
    ) {
        let front_selected = Arc::new(Mutex::new(None));
        let provider_selected = Arc::new(Mutex::new(None));
        let backend = LocalAccountSwitcherBackend::new(
            Arc::new(FakeSession),
            Arc::new(FakeLaunchers),
            Arc::new(FakeFront {
                selected: front_selected.clone(),
            }),
            Arc::new(FakeWork),
            Arc::new(FakeProvider {
                selected: provider_selected.clone(),
            }),
            Arc::new(FakeOrigins),
        );
        (backend, front_selected, provider_selected)
    }

    #[tokio::test]
    async fn local_backend_maps_all_legs() {
        let (backend, front_selected, provider_selected) = backend();
        let headers = HeaderMap::new();

        let user = backend.session_user(&headers).await.unwrap();
        assert_eq!(user.email, "ada@example.test");

        let workspaces = backend.workspaces(&headers).await.unwrap();
        assert_eq!(workspaces[0].target, "/holdings/acme/sales/orders");
        assert_eq!(workspaces[0].kind, SwitcherWorkspaceKind::Work);

        let scope = FrontRoleScope {
            holding: "acme".into(),
            app: "pos".into(),
            location: "holding".into(),
            company_id: "c1".into(),
        };
        let front = backend.front_role_state(&headers, &scope).await.unwrap();
        assert!(front.roles[0].selected);
        assert_eq!(front.revision, 3);

        backend
            .select_front_role(&headers, &scope, "a1", 2, 3)
            .await
            .unwrap();
        let sent = front_selected.lock().unwrap().clone().unwrap();
        assert_eq!(sent.company_id, "c1");
        assert_eq!(sent.session_id, "sess-1");
        assert_eq!(sent.expires_at, 100);

        let work_workspace = workspaces[0].clone();
        let roles = backend
            .work_role_choices(&headers, &work_workspace)
            .await
            .unwrap();
        assert!(roles.roles[0].selected);
        assert_eq!(roles.revision, 2);
        backend
            .select_product_role(&headers, &work_workspace, "w1", 2, 7)
            .await
            .unwrap();

        let provider = backend.provider_read(&headers).await.unwrap();
        assert_eq!(provider.selected_id, "p1");
        backend
            .select_provider(&headers, "p2", "key-123456")
            .await
            .unwrap();
        let sent = provider_selected.lock().unwrap().clone().unwrap();
        assert_eq!(sent.choice_version, "v2");
        assert_eq!(sent.expected_revision, 3);

        assert_eq!(
            backend.product_handoff("sales", "/holdings/acme/sales/orders"),
            Some("https://sales.test/sso/start?next=%2Fholdings%2Facme%2Fsales%2Forders".into())
        );
        assert_eq!(backend.product_handoff("admin", "/provider"), None);
    }
}
