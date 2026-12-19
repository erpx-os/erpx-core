//! Native Control preference composition. Identity supplies the actual Account
//! proof; Work Projection alone reads/writes navigation preferences. Preferences
//! are selectors only: every later Work request rechecks Company/grant authority.
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof,
    account_control_scope::{HoldingAccountControlScope, verify_holding_account_control},
    account_holding_bindings::ConfiguredHoldingRegistry,
    work_context::HoldingWorkContextInspector,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use erpx_work_projection_server::public::account_workspace_preferences::{
    AccountCompanyPreference, AccountWorkspacePreference, CurrentAccountWorkspacePreferences,
    lock_account_workspace_preferences, read_account_workspace_preferences,
};
use std::sync::Arc;
type Error = PgTransactionError<BusinessError>;
#[derive(serde::Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct NativeAccountPreferences {
    pub holding_id: String,
    pub holding_slug: String,
    pub holding_name: String,
    pub user_id: String,
    pub session_id: String,
    pub workspace: Option<AccountWorkspacePreference>,
    pub company: Option<AccountCompanyPreference>,
}
fn view(
    account: &HoldingAccountControlScope,
    p: &CurrentAccountWorkspacePreferences,
) -> Result<NativeAccountPreferences, Error> {
    Ok(NativeAccountPreferences {
        holding_id: account.holding_id().as_str().into(),
        holding_slug: account.holding_slug().into(),
        holding_name: account.holding_name().into(),
        user_id: account.user_id().as_str().into(),
        session_id: account.session().id.clone(),
        workspace: p.workspace()?,
        company: p.company()?,
    })
}
fn has_eligible(state: &crate::native_work_roles::NativeWorkRoleState, company_id: &str) -> bool {
    state.options.iter().any(|option| {
        option.company_id == company_id
            && match option.scope_kind {
                "holding" => true,
                "branch" => {
                    option.scope_node_id.is_some()
                        && option.scope_node_id.as_deref() == state.branch_id.as_deref()
                }
                "department" => {
                    option.scope_node_id.is_some()
                        && option.scope_node_id.as_deref() == state.department_id.as_deref()
                }
                _ => false,
            }
    })
}
fn fresh_has(
    choices: &[erpx_identity_access_server::public::account_companies::AccountCompanyChoice],
    company: &str,
) -> bool {
    choices.iter().any(|choice| choice.id == company)
}
#[derive(Clone)]
pub struct NativeAccountPreferenceService<C> {
    pub control: DatabasePool,
    pub inspector: Arc<HoldingWorkContextInspector>,
    pub policy: Arc<AccountPolicy>,
    pub registry: Arc<ConfiguredHoldingRegistry>,
    pub clock: Arc<C>,
}
impl<C: Clock + Send + Sync + 'static> NativeAccountPreferenceService<C> {
    pub async fn read(
        &self,
        host: String,
        proof: DeviceProof,
    ) -> Result<NativeAccountPreferences, Error> {
        let policy = self.policy.clone();
        let registry = self.registry.clone();
        let clock = self.clock.clone();
        PgUnitOfWork::new(self.control.clone())
            .run(TransactionOptions::default(), move |c| {
                let policy = policy.clone();
                let registry = registry.clone();
                let proof = proof.clone();
                let host = host.clone();
                let clock = clock.clone();
                Box::pin(async move {
                    lock_account_workspace_preferences(c, false).await?;
                    let account = verify_holding_account_control(
                        c,
                        &host,
                        proof,
                        (*policy).clone(),
                        registry,
                        clock.now().get(),
                    )
                    .await?;
                    let preferences = read_account_workspace_preferences(
                        c,
                        account.user_id(),
                        account.holding_id(),
                    )
                    .await?;
                    preferences.require_current(c).await?;
                    account.require_current(c, clock.now().get()).await?;
                    view(&account, &preferences)
                })
            })
            .await
    }
    pub async fn select_company(
        &self,
        host: String,
        proof: DeviceProof,
        company: String,
        lineage: Option<(Option<String>, Option<String>, Option<String>)>,
    ) -> Result<NativeAccountPreferences, Error> {
        if let Some((branch_slug, department_slug, selected_company)) = &lineage {
            let derived = selected_company
                .clone()
                .filter(|selected| !selected.is_empty())
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "COMPANY_CONTEXT_REQUIRED",
                        "Reload the current Company workspace.",
                    )
                })?;
            let roles = crate::native_work_roles::execute(
                &self.inspector,
                &host,
                proof.clone(),
                erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest {
                    company_id: erpx_platform_shared_server::public::CompanyId::new(
                        derived.clone(),
                    )?,
                    branch_slug: branch_slug.clone(),
                    department_slug: department_slug.clone(),
                    expected: None,
                    mutation: false,
                },
                self.clock.clone(),
                crate::native_work_roles::WorkRoleAction::Inspect,
            )
            .await?;
            if !has_eligible(&roles, &derived) {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "WORKSPACE_UNAVAILABLE",
                    "That workspace is unavailable.",
                )
                .into());
            }
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "COMPANY_DERIVED_FROM_LINEAGE",
                "Local workspaces derive Company from their organization lineage.",
            )
            .into());
        }
        let policy = self.policy.clone();
        let registry = self.registry.clone();
        let clock = self.clock.clone();
        let inspector = self.inspector.clone();
        let host_arg = host.clone();
        inspector
            .with_holding_account_and_control_write(
                &host_arg,
                proof.clone(),
                CompanyPreferenceSources,
                move |holding_c, control_c, account| {
                    let policy = policy.clone();
                    let registry = registry.clone();
                    let proof = proof.clone();
                    let host = host.clone();
                    let clock = clock.clone();
                    let company = company.clone();
                    Box::pin(async move {
                        lock_account_workspace_preferences(control_c, true).await?;
                        let control_account = verify_holding_account_control(
                            control_c,
                            &host,
                            proof,
                            (*policy).clone(),
                            registry,
                            clock.now().get(),
                        )
                        .await?;
                        if account.user_id().as_str() != control_account.user_id().as_str()
                            || account.session_id().as_str()
                                != control_account.session().id.as_str()
                            || account.holding_id().as_str()
                                != control_account.holding_id().as_str()
                        {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "COMPANY_UNAVAILABLE",
                                "That Company is not available in this Holding.",
                            )
                            .into());
                        }
                        let preferences = read_account_workspace_preferences(
                            control_c,
                            control_account.user_id(),
                            control_account.holding_id(),
                        )
                        .await?;
                        control_account
                            .require_current(control_c, clock.now().get())
                            .await?;
                        let fresh =
                            erpx_identity_access_server::public::account_companies::read_account_companies(
                                holding_c,
                                account,
                                clock.now().get(),
                            )
                            .await?;
                        if !fresh_has(&fresh, &company) {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "COMPANY_UNAVAILABLE",
                                "That Company is not available in this Holding.",
                            )
                            .into());
                        }
                        let path =
                            format!("/holdings/{}/home", control_account.holding_slug());
                        let saved = preferences
                            .remember_workspace(
                                control_c,
                                &path,
                                Some(&company),
                                clock.now().get(),
                            )
                            .await?;
                        sqlx::raw_sql("SET CONSTRAINTS ALL IMMEDIATE")
                            .execute(&mut *control_c)
                            .await?;
                        saved.require_current(control_c).await?;
                        control_account
                            .require_current(control_c, clock.now().get())
                            .await?;
                        account.require_current(holding_c, clock.now().get()).await?;
                        view(&control_account, &saved)
                    })
                },
            )
            .await
    }
}

#[derive(Clone)]
struct CompanyPreferenceSources;
impl erpx_identity_access_server::public::effective_authority::HoldingWorkSourcePreparation
    for CompanyPreferenceSources
{
    fn prepare<'c>(
        &'c self,
        c: &'c mut sqlx::PgConnection,
    ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            erpx_identity_access_server::public::account_companies::lock_account_company_sources(c)
                .await
        })
    }
}
#[derive(Clone)]
struct WorkspaceSources;
impl erpx_identity_access_server::public::effective_authority::HoldingWorkSourcePreparation
    for WorkspaceSources
{
    fn prepare<'c>(
        &'c self,
        c: &'c mut sqlx::PgConnection,
    ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            erpx_identity_access_server::public::account_work_presentation::lock_account_work_presentation_sources(c).await
        })
    }
}
impl<C: Clock + Send + Sync + 'static> NativeAccountPreferenceService<C> {
    pub async fn remember_workspace(
        &self,
        host: String,
        proof: DeviceProof,
        path: String,
        requested: erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest,
    ) -> Result<NativeAccountPreferences, Error> {
        let policy = self.policy.clone();
        let registry = self.registry.clone();
        let clock = self.clock.clone();
        let inspector = self.inspector.clone();
        PgUnitOfWork::new(self.control.clone()).run(TransactionOptions::default(),move|c|{let policy=policy.clone();let registry=registry.clone();let proof=proof.clone();let host=host.clone();let clock=clock.clone();let inspector=inspector.clone();let path=path.clone();let requested=requested.clone();Box::pin(async move{
   let account=verify_holding_account_control(c,&host,proof.clone(),(*policy).clone(),registry,clock.now().get()).await?;
   let selectors=erpx_work_projection_server::public::workspace_preference::workspace_preference_scope(&path,account.holding_slug())?;
   if selectors.branch_slug!=requested.branch_slug||selectors.department_slug!=requested.department_slug{return Err(BusinessError::new(FailureKind::Conflict,"WORK_CONTEXT_CHANGED","Review the current requested workspace.").into());}
   let observed_clock=clock.clone();
   let (holding,user,session,company,deadline)=inspector.with_account_work(&host,proof,requested,WorkspaceSources,move|h,scope|{let clock=observed_clock.clone();Box::pin(async move{
    let presentation=erpx_identity_access_server::public::account_work_presentation::read_account_work_presentation(h,scope,"home",false,clock.now().get()).await?;
    scope.require_current(h,clock.now().get()).await?;
    Ok((scope.request().holding_id.as_str().to_owned(),scope.request().user_id.as_str().to_owned(),scope.request().session_id.as_str().to_owned(),scope.request().company_id.as_str().to_owned(),presentation.context.expires_at()))
   })}).await?;
   if holding!=account.holding_id().as_str()||user!=account.user_id().as_str()||session!=account.session().id||clock.now().get()>=deadline{return Err(BusinessError::new(FailureKind::Conflict,"WORK_CONTEXT_CHANGED","Review your current selected workspace.").into());}
   lock_account_workspace_preferences(c,true).await?;
   let preferences=read_account_workspace_preferences(c,account.user_id(),account.holding_id()).await?;
   account.require_current(c,clock.now().get()).await?;
   let saved=preferences.remember_workspace(c,&path,Some(&company),clock.now().get()).await?;
   sqlx::raw_sql("SET CONSTRAINTS ALL IMMEDIATE").execute(&mut *c).await?;
   saved.require_current(c).await?;account.require_current(c,clock.now().get()).await?;
   if clock.now().get()>=deadline{return Err(BusinessError::new(FailureKind::Conflict,"WORK_CONTEXT_CHANGED","Review your current selected workspace.").into());}
   view(&account,&saved)
  })}).await
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::{
        HoldingOrigin,
        account_holding_bindings::{ConfiguredAccountHolding, ConfiguredHoldingRegistry},
        work_context::HoldingWorkContextInspector,
    };
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PgTransactionError, PoolLimits, connect_pool_lazy,
    };
    use erpx_platform_shared_server::public::{HoldingId, TimestampMillis};
    use std::time::Duration;
    struct FixedClock;
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(1_700_000_000_000)
        }
    }
    fn service() -> NativeAccountPreferenceService<FixedClock> {
        let policy = Arc::new(AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![HoldingOrigin {
                origin: "https://acme.example.test".into(),
                host: "acme.example.test".into(),
                audience: "holding:development:h001:acme.example.test".into(),
            }],
            products: Vec::new(),
        });
        let registry = Arc::new(
            ConfiguredHoldingRegistry::new(
                &policy,
                vec![ConfiguredAccountHolding {
                    holding_id: HoldingId::new("h001").unwrap(),
                    slug: "acme".into(),
                    write_binding: "HOLDING_H001_DB".into(),
                    read_binding: "HOLDING_H001_READ_DB".into(),
                    files_binding: "HOLDING_H001_FILES".into(),
                }],
            )
            .unwrap(),
        );
        let limits = PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_millis(200),
        };
        let pool = || {
            connect_pool_lazy(
                &DatabaseConfig::from_url("postgres://erpx_test_admin@127.0.0.1:1/postgres")
                    .unwrap(),
                limits,
            )
            .unwrap()
        };
        let control = pool();
        let inspector_clock: Arc<dyn Clock + Send + Sync> = Arc::new(FixedClock);
        let inspector = Arc::new(
            HoldingWorkContextInspector::new(
                control.clone(),
                pool(),
                HoldingId::new("h001").unwrap(),
                (*policy).clone(),
                inspector_clock,
                registry.clone(),
            )
            .unwrap(),
        );
        NativeAccountPreferenceService {
            control,
            inspector,
            policy,
            registry,
            clock: Arc::new(FixedClock),
        }
    }
    #[tokio::test]
    async fn lineage_without_company_fails_before_opening_preference_unit() {
        let proof = DeviceProof {
            browser: None,
            active: None,
            saved: Vec::new(),
        };
        let result = service()
            .select_company(
                "acme.example.test".into(),
                proof,
                String::new(),
                Some((None, None, None)),
            )
            .await;
        let Err(PgTransactionError::Business(error)) = result else {
            panic!("expected business refusal before any database unit");
        };
        assert_eq!(error.code, "COMPANY_CONTEXT_REQUIRED");
    }
    fn option(
        scope_kind: &'static str,
        company_id: &str,
        scope_node_id: Option<&str>,
    ) -> crate::native_work_roles::NativeWorkRoleOption {
        crate::native_work_roles::NativeWorkRoleOption {
            id: "a-1".into(),
            version: 0,
            role: "role".into(),
            company_id: company_id.into(),
            branch_id: None,
            modules: Vec::new(),
            scope_kind,
            scope_node_id: scope_node_id.map(str::to_owned),
            label: String::new(),
            valid_until: 0,
            branch_slug: None,
            department_slug: None,
        }
    }
    fn state(
        options: Vec<crate::native_work_roles::NativeWorkRoleOption>,
        branch_id: Option<&str>,
        department_id: Option<&str>,
    ) -> crate::native_work_roles::NativeWorkRoleState {
        crate::native_work_roles::NativeWorkRoleState {
            holding_name: String::new(),
            holding_id: "h001".into(),
            company_id: "c-1".into(),
            user_id: "u-1".into(),
            session_id: "s-1".into(),
            expires_at: 0,
            company_name: String::new(),
            company_slug: String::new(),
            branch_name: None,
            department_name: None,
            workspaces: Vec::new(),
            context: None,
            options,
            selection: None,
            valid: false,
            branch_id: branch_id.map(str::to_owned),
            department_id: department_id.map(str::to_owned),
            branch_slug: None,
            department_slug: None,
        }
    }
    fn choice(
        id: &str,
    ) -> erpx_identity_access_server::public::account_companies::AccountCompanyChoice {
        erpx_identity_access_server::public::account_companies::AccountCompanyChoice {
            id: id.into(),
            slug: format!("{id}-slug"),
            name: id.into(),
        }
    }
    #[test]
    fn has_eligible_requires_lineage_scope_match() {
        assert!(has_eligible(
            &state(
                vec![option("holding", "c-1", None)],
                Some("b-2"),
                Some("d-2")
            ),
            "c-1"
        ));
        assert!(!has_eligible(
            &state(
                vec![option("branch", "c-1", Some("b-1"))],
                Some("b-2"),
                None
            ),
            "c-1"
        ));
        assert!(has_eligible(
            &state(
                vec![option("branch", "c-1", Some("b-2"))],
                Some("b-2"),
                None
            ),
            "c-1"
        ));
        assert!(!has_eligible(
            &state(
                vec![option("department", "c-1", Some("d-1"))],
                None,
                Some("d-2")
            ),
            "c-1"
        ));
        assert!(has_eligible(
            &state(
                vec![option("department", "c-1", Some("d-2"))],
                None,
                Some("d-2")
            ),
            "c-1"
        ));
        assert!(!has_eligible(
            &state(vec![option("holding", "c-2", None)], None, None),
            "c-1"
        ));
        assert!(!has_eligible(
            &state(vec![option("branch", "c-1", None)], Some("b-2"), None),
            "c-1"
        ));
        assert!(!has_eligible(&state(Vec::new(), None, None), "c-1"));
    }
    #[test]
    fn fresh_has_fails_closed_when_grant_is_gone() {
        assert!(fresh_has(&[choice("c-1")], "c-1"));
        assert!(!fresh_has(&[choice("c-1")], "c-2"));
        assert!(!fresh_has(&[], "c-1"));
    }
    #[tokio::test]
    async fn lineage_empty_company_fails_before_opening_preference_unit() {
        let proof = DeviceProof {
            browser: None,
            active: None,
            saved: Vec::new(),
        };
        let result = service()
            .select_company(
                "acme.example.test".into(),
                proof,
                String::new(),
                Some((None, None, Some(String::new()))),
            )
            .await;
        let Err(PgTransactionError::Business(error)) = result else {
            panic!("expected business refusal before any database unit");
        };
        assert_eq!(error.code, "COMPANY_CONTEXT_REQUIRED");
    }
}
