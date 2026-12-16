//! Composition backend for the native POS Stripe Connect OAuth pair
//! (`POST pos/connection/oauth`, `GET pos/connect/callback`), mirroring
//! TS `oauthUrl` + `finishPosOAuth` + `bindAccount`
//! (`modules/pos/server/src/application/pos-stripe.ts`) step for step
//! over the owner primitives in `adapters/stripe.rs`. Session authority
//! comes from `PosBackend`'s authorizer contexts (begin = mutation
//! selection, callback = plain session), never from headers alone.
use crate::pos::{PosBackend, PosCommandSources};
use erpx_identity_access_server::public::effective_authority::{
    AuthorizedWorkContext, WorkAuthorizationRequest, WorkPermissionRequirement,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use erpx_pos_server::public::commands::{PgPosCommandRepository, PosCommandRepository};
use erpx_pos_server::public::stripe::{
    OAUTH_STATE_TTL_MS, OAuthConnectionBind, PgStripeWorkRepository, StripeAccountProfile,
    StripeMode, oauth_authorize_url,
};
use erpx_pos_server::public::stripe_oauth_http::{
    PosStripeOAuthBeginReceipt, PosStripeOAuthBeginRequest, PosStripeOAuthFinishRequest,
    PosStripeOAuthHttpBackend, PosStripeOAuthHttpFuture,
};
use erpx_pos_server::public::stripe_provider::{
    StripeApiClient, StripeProviderPort, StripeProviderRequest,
};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_STRIPE_UNAVAILABLE",
        "The native Stripe owner is unavailable.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        _ => unavailable(),
    }
}

/// TS `oauthUrl`/`finishPosOAuth` production gate: in production the
/// live gate env must be exactly `true`, in both modes.
fn require_live_gate() -> Result<(), BusinessError> {
    if std::env::var("NODE_ENV").ok().as_deref() == Some("production")
        && std::env::var("POS_STRIPE_LIVE_ENABLED").ok().as_deref() != Some("true")
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "POS_PROVIDER_COMING_SOON",
            "Enable the Stripe production gate before connecting live accounts",
        ));
    }
    Ok(())
}

fn company_settings() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "POS_COMPANY_SETTINGS",
        "Select a company area",
    )
}

fn oauth_access() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: WorkPermissionRequirement::AnyOf(vec![
            "pos.payments.configure".into(),
            "finance.approve".into(),
        ]),
        module: Some("pos".into()),
        destination: "pos".into(),
        api: true,
    }
}

/// Per-Holding OAuth backend over the shared `PosBackend` session
/// authorizer. `test_api`/`live_api` are built once from the PDA stripe
/// runtime secrets; a missing credential fails closed per request with
/// the TS `POS_STRIPE_{TEST,LIVE}_CONFIGURATION_REQUIRED` 503.
pub struct PosStripeOAuthBackend<C: Clock + Send + Sync + 'static> {
    backend: Arc<PosBackend<C>>,
    holding_slug: String,
    origin: String,
    pool: DatabasePool,
    control: DatabasePool,
    test_api: Option<Arc<StripeApiClient>>,
    live_api: Option<Arc<StripeApiClient>>,
    test_client_id: Option<String>,
    live_client_id: Option<String>,
}

impl<C: Clock + Send + Sync + 'static> PosStripeOAuthBackend<C> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        backend: Arc<PosBackend<C>>,
        holding_slug: String,
        origin: String,
        pool: DatabasePool,
        control: DatabasePool,
        test_secret: Option<String>,
        live_secret: Option<String>,
        test_client_id: Option<String>,
        live_client_id: Option<String>,
    ) -> Result<Self, BusinessError> {
        let build = |secret: Option<String>, live: bool| -> Result<Option<Arc<StripeApiClient>>, BusinessError> {
            match secret {
                None => Ok(None),
                Some(secret) => Ok(Some(Arc::new(if live {
                    StripeApiClient::live(secret)?
                } else {
                    StripeApiClient::test(secret)?
                }))),
            }
        };
        Ok(Self {
            backend,
            holding_slug,
            origin,
            pool,
            control,
            test_api: build(test_secret, false)?,
            live_api: build(live_secret, true)?,
            test_client_id: test_client_id.filter(|v| !v.is_empty()),
            live_client_id: live_client_id.filter(|v| !v.is_empty()),
        })
    }

    fn api(&self, livemode: bool) -> Result<&StripeApiClient, BusinessError> {
        match (livemode, (&self.live_api, &self.test_api)) {
            (true, (Some(api), _)) => Ok(api),
            (false, (_, Some(api))) => Ok(api),
            (true, _) => Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_STRIPE_LIVE_CONFIGURATION_REQUIRED",
                "Configure the Stripe POS live credential.",
            )),
            (false, _) => Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_STRIPE_TEST_CONFIGURATION_REQUIRED",
                "Configure the Stripe POS sandbox credential.",
            )),
        }
    }

    fn callback_url(&self, holding_slug: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/pos/connect/callback",
            self.origin.trim_end_matches('/'),
            holding_slug
        )
    }

    /// TS route redirect: relative settings path under the current
    /// origin (owner router accepts `/…` redirects; the gateway serves
    /// the holding UI on the same origin).
    fn settings_handoff(&self, holding_slug: &str) -> String {
        format!("/holdings/{holding_slug}/settings/stripe")
    }

}

/// Holding/company scope + company-settings fence (branch/department
/// forbidden), applied inside authorizer units (TS `finishPosOAuth`
/// order, minus the router-owned h004 fence).
fn require_company_scope(
    current: &AuthorizedWorkContext,
    holding: &HoldingId,
    company: &CompanyId,
) -> Result<(), BusinessError> {
    let workspace = current.selection().workspace();
    if current.holding_id() != holding || &workspace.company_id != company {
        return Err(company_settings());
    }
    if workspace.branch_id.is_some() || workspace.department_id.is_some() {
        return Err(company_settings());
    }
    Ok(())
}

impl<C: Clock + Send + Sync + 'static> PosStripeOAuthHttpBackend for PosStripeOAuthBackend<C> {
    fn company_id(&self) -> &str {
        self.backend.service().company().as_str()
    }

    fn sandbox_native_only(&self) -> bool {
        self.backend.service().holding().as_str() == "h004"
    }

    fn begin_oauth<'a>(
        &'a self,
        request: PosStripeOAuthBeginRequest<'a>,
    ) -> PosStripeOAuthHttpFuture<'a, PosStripeOAuthBeginReceipt> {
        Box::pin(async move {
            let (proof, selection) = self.backend.mutation_context(request.headers)?;
            let service = self.backend.service().clone();
            let holding = service.holding().clone();
            let company = service.company().clone();
            let clock = service.clock().clone();
            let key = request.key.to_owned();
            let livemode = request.livemode;
            service
                .authorizer()
                .execute_with_sources(
                    request.host,
                    proof,
                    selection,
                    oauth_access(),
                    PosCommandSources,
                    move |connection, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let clock = clock.clone();
                        let key = key.clone();
                        Box::pin(async move {
                            require_company_scope(current, &holding, &company).map_err(PgTransactionError::Business)?;
                            let now = clock.now();
                            let user_id = current.user_id().clone();
                            // Idempotent receipt wrapper over pos_receipts
                            // (TS `posCommand(connection.oauth)`): replay
                            // returns the minted state, never a second row.
                            let mut repo = PgPosCommandRepository::new(connection);
                            let identity = format!(
                                "pos-stripe-oauth:{}:{}:{}",
                                company.as_str(),
                                user_id.as_str(),
                                livemode
                            );
                            let hash = repo.digest(&identity).await?;
                            let existing = repo.receipt(&key).await?;
                            drop(repo);
                            if let Some(receipt) = existing {
                                if receipt.request_hash != hash {
                                    return Err(PgTransactionError::Business(
                                        BusinessError::new(
                                            FailureKind::Conflict,
                                            "IDEMPOTENCY_CONFLICT",
                                            "Command number is already used for other data.",
                                        ),
                                    ));
                                }
                                let stored: serde_json::Value =
                                    serde_json::from_str(&receipt.result_json)
                                        .map_err(|_| PgTransactionError::Business(unavailable()))?;
                                let state_id = stored
                                    .get("id")
                                    .and_then(serde_json::Value::as_str)
                                    .unwrap_or_default()
                                    .to_owned();
                                let stored_live = stored
                                    .get("livemode")
                                    .and_then(serde_json::Value::as_bool)
                                    .unwrap_or(false);
                                if state_id.is_empty() || stored_live != livemode {
                                    return Err(PgTransactionError::Business(unavailable()));
                                }
                                return Ok(PosStripeOAuthBeginReceipt {
                                    state_id,
                                    livemode,
                                });
                            }
                            let state_id = uuid::Uuid::new_v4().to_string();
                            PgStripeWorkRepository::new(connection)
                                .create_oauth_state(
                                    &state_id,
                                    company.as_str(),
                                    user_id.as_str(),
                                    now.get() + OAUTH_STATE_TTL_MS,
                                    livemode,
                                )
                                .await?;
                            let result_json = serde_json::json!({
                                "id": state_id, "livemode": livemode
                            })
                            .to_string();
                            let inserted = PgPosCommandRepository::new(connection)
                                .insert_receipt(&key, &company, &hash, &result_json, now)
                                .await?;
                            if !inserted {
                                // Concurrent replay won the PK race; the
                                // unit aborts and a retry replays its receipt.
                                return Err(PgTransactionError::Business(unavailable()));
                            }
                            Ok(PosStripeOAuthBeginReceipt { state_id, livemode })
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }

    fn oauth_url(
        &self,
        holding_slug: &str,
        state: &str,
        livemode: bool,
    ) -> Result<String, BusinessError> {
        require_live_gate()?;
        // Secret presence first (TS `provider.secret(live)`), then the
        // domain client-id/URL validation (`POS_STRIPE_OAUTH_NOT_CONFIGURED`).
        let _ = self.api(livemode)?;
        let client_id = match livemode {
            true => self.live_client_id.as_deref().unwrap_or_default(),
            false => self.test_client_id.as_deref().unwrap_or_default(),
        };
        oauth_authorize_url(client_id, &self.callback_url(holding_slug), state)
    }

    fn finish_oauth<'a>(
        &'a self,
        request: PosStripeOAuthFinishRequest<'a>,
    ) -> PosStripeOAuthHttpFuture<'a, String> {
        Box::pin(async move {
            let (proof, selection) = self.backend.session_context(request.headers)?;
            let service = self.backend.service().clone();
            let holding = service.holding().clone();
            let company = service.company().clone();
            let clock = service.clock().clone();
            let state_id = request.state.to_owned();
            let code = request.code.to_owned();
            // Phase 0: authorize + claim exactly once, COMMIT before the
            // non-idempotent provider exchange (TS finishPosOAuth).
            let (claimed_livemode, actor_user_id, claimed_at): (bool, String, i64) = service
                .authorizer()
                .execute_with_sources(
                    request.host,
                    proof,
                    selection,
                    oauth_access(),
                    PosCommandSources,
                    move |connection, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let clock = clock.clone();
                        let state_id = state_id.clone();
                        Box::pin(async move {
                            require_live_gate().map_err(PgTransactionError::Business)?;
                            require_company_scope(current, &holding, &company).map_err(PgTransactionError::Business)?;
                            let now = clock.now().get();
                            let user_id = current.user_id().clone();
                            let mut repo = PgStripeWorkRepository::new(connection);
                            let state = repo
                                .read_oauth_state(
                                    &state_id,
                                    company.as_str(),
                                    user_id.as_str(),
                                    now,
                                )
                                .await?
                                .ok_or_else(|| {
                                    PgTransactionError::Business(BusinessError::invalid(
                                        "POS_OAUTH_STATE",
                                        "The confirmation link expired. Connect again.",
                                    ))
                                })?;
                            repo.claim_oauth_state(&state_id, now).await?;
                            Ok((state.livemode, user_id.as_str().to_owned(), now))
                        })
                    },
                )
                .await
                .map_err(business)?;

            // Phase 1: exchange outside any transaction. The client
            // enforces its own mode (`POS_STRIPE_MODE`); never retry —
            // the code is single-use and the state is already claimed.
            let api = self.api(claimed_livemode)?;
            let exchange = api.exchange_oauth_code(&code).await?;
            if exchange.livemode != claimed_livemode {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "POS_STRIPE_MODE",
                    "Account mode does not match",
                ));
            }
            let account_id = exchange.account_id;
            let mode = if claimed_livemode {
                StripeMode::Live
            } else {
                StripeMode::Test
            };

            // Phase 2: connect-profile fetch (TS bindAccount): TH country
            // gate, country spec, profile facts, external THB bank
            // readiness, payout interval, requirements JSON.
            let account = api
                .execute(&StripeProviderRequest::account(&account_id, mode)?)
                .await?;
            if account.get("country").and_then(serde_json::Value::as_str) != Some("TH") {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "POS_STRIPE_COUNTRY",
                    "This version supports Stripe accounts in Thailand",
                ));
            }
            let spec = api
                .execute(&StripeProviderRequest::country("TH", mode)?)
                .await?;
            let profile = StripeAccountProfile::from_provider(&account, &spec, &account_id)?;
            let banks = api
                .execute(&StripeProviderRequest::external_accounts(&account_id, mode)?)
                .await?;
            let thb_bank_ready = banks
                .get("data")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|rows| {
                    rows.iter().any(|bank| {
                        bank.get("currency").and_then(serde_json::Value::as_str)
                            == Some("thb")
                            && !matches!(
                                bank.get("status").and_then(serde_json::Value::as_str),
                                Some("errored") | Some("verification_failed")
                            )
                    })
                });
            let payout_interval = account
                .get("settings")
                .and_then(|s| s.get("payouts"))
                .and_then(|p| p.get("schedule"))
                .and_then(|s| s.get("interval"))
                .and_then(serde_json::Value::as_str)
                .filter(|v| !v.is_empty() && v.len() <= 32)
                .map(str::to_owned);
            let requirements_json = serde_json::json!({
                "currently_due": account.get("requirements")
                    .and_then(|r| r.get("currently_due")).cloned().unwrap_or(serde_json::Value::Array(vec![])),
                "pending_verification": account.get("requirements")
                    .and_then(|r| r.get("pending_verification")).cloned().unwrap_or(serde_json::Value::Array(vec![])),
            })
            .to_string();
            self.finish_bind(
                claimed_livemode,
                claimed_at,
                actor_user_id,
                account_id,
                profile,
                requirements_json,
                payout_interval,
                thb_bank_ready,
            )
            .await
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PosStripeOAuthBackend<C> {
    /// Phases 3–4 of finish (TS `bindAccount` tail + `db.audit`):
    /// control-plane route check/write, then the POS-owned bind with
    /// the `connection.connected` audit in one serializable unit.
    #[allow(clippy::too_many_arguments)]
    async fn finish_bind(
        &self,
        livemode: bool,
        claimed_at: i64,
        actor_user_id: String,
        account_id: String,
        profile: StripeAccountProfile,
        requirements_json: String,
        payout_interval: Option<String>,
        thb_bank_ready: bool,
    ) -> Result<String, BusinessError> {
        let service = self.backend.service();
        let holding_id = service.holding().as_str().to_owned();
        let company_id = service.company().as_str().to_owned();
        // Phase 3: platform control-plane route (pos_stripe_routes).
        {
            let holding_id = holding_id.clone();
            let company_id = company_id.clone();
            let account_id = account_id.clone();
            PgUnitOfWork::new(self.control.clone())
                .run::<(), BusinessError, _>(TransactionOptions::default(), move |c| {
                    let holding_id = holding_id.clone();
                    let company_id = company_id.clone();
                    let account_id = account_id.clone();
                    Box::pin(async move {
                        let existing: Option<(String, String)> = sqlx::query_as(
                            "SELECT holding_id,company_id FROM pos_stripe_routes WHERE account_id=$1 AND livemode=$2",
                        )
                        .bind(&account_id)
                        .bind(livemode)
                        .fetch_optional(&mut *c)
                        .await
                        .map_err(|_| PgTransactionError::Business(unavailable()))?;
                        if let Some((h, co)) = &existing {
                            if h != &holding_id || co != &company_id {
                                return Err(PgTransactionError::Business(BusinessError::new(
                                    FailureKind::Conflict,
                                    "POS_STRIPE_ACCOUNT_BOUND",
                                    "This Stripe account is already connected to another company",
                                )));
                            }
                        }
                        if existing.is_none() {
                            sqlx::query(
                                "INSERT INTO pos_stripe_routes VALUES($1,$2,$3,$4,$5) ON CONFLICT(account_id,livemode) DO NOTHING",
                            )
                            .bind(&account_id)
                            .bind(livemode)
                            .bind(&holding_id)
                            .bind(&company_id)
                            .bind(claimed_at)
                            .execute(&mut *c)
                            .await
                            .map_err(|_| PgTransactionError::Business(unavailable()))?;
                        }
                        let route: Option<(String, String)> = sqlx::query_as(
                            "SELECT holding_id,company_id FROM pos_stripe_routes WHERE account_id=$1 AND livemode=$2",
                        )
                        .bind(&account_id)
                        .bind(livemode)
                        .fetch_optional(&mut *c)
                        .await
                        .map_err(|_| PgTransactionError::Business(unavailable()))?;
                        match route {
                            Some((h, co)) if h == holding_id && co == company_id => Ok(()),
                            _ => Err(PgTransactionError::Business(BusinessError::new(
                                FailureKind::Conflict,
                                "POS_STRIPE_ACCOUNT_BOUND",
                                "This Stripe account is already connected to another company",
                            ))),
                        }
                    })
                })
                .await
                .map_err(business)?;
        }

        // Phase 4: POS-owned bind + audit in one serializable unit.
        let now = service.clock().now();
        let bind = OAuthConnectionBind {
            account_id: account_id.clone(),
            livemode,
            charges_enabled: profile.charges_enabled,
            payouts_enabled: profile.payouts_enabled,
            card_enabled: profile.card_enabled,
            promptpay_enabled: profile.promptpay_enabled,
            requirements_json,
            payout_interval,
            thb_bank_ready,
        };
        PgUnitOfWork::new(self.pool.clone())
            .run::<(), BusinessError, _>(TransactionOptions::default(), move |c| {
                let company_id = company_id.clone();
                let actor_user_id = actor_user_id.clone();
                let bind = bind.clone();
                Box::pin(async move {
                    PgStripeWorkRepository::new(c)
                        .bind_oauth_connection(&company_id, &bind, now.get())
                        .await?;
                    sqlx::query(
                        "INSERT INTO pos_audit(id,company_id,branch_id,actor_id,operation,record_id,details_json,created_at) VALUES(gen_random_uuid()::text,$1,NULL,$2,'connection.connected',$3,$4,$5)",
                    )
                    .bind(&company_id)
                    .bind(&actor_user_id)
                    .bind(&bind.account_id)
                    .bind(serde_json::json!({"livemode": bind.livemode}).to_string())
                    .bind(now.get())
                    .execute(&mut *c)
                    .await
                    .map_err(|_| PgTransactionError::Business(unavailable()))?;
                    Ok(())
                })
            })
            .await
            .map_err(business)?;
        Ok(self.settings_handoff(&self.holding_slug))
    }
}
