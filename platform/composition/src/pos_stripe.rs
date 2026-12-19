//! Native POS Stripe composition. Provider calls and verified settlement are
//! separate from the current user's authorization to initiate new side effects.
use erpx_identity_access_server::public::effective_authority::{
    PgQueuedWorkSourcePort, QueuedWorkBinding,
};
use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
use erpx_platform_shared_server::public::BusinessError;
use erpx_pos_server::public::stripe::{
    CurrentStripeDispatchSource, LeasedStripeWork, PgStripeWorkRepository, StoreResult,
};
use sqlx::PgConnection;
#[derive(Clone)]
pub struct PosStripeQueuedSource {
    job: LeasedStripeWork,
}
impl PosStripeQueuedSource {
    pub fn new(job: LeasedStripeWork) -> Self {
        Self { job }
    }
}
impl PgQueuedWorkSourcePort for PosStripeQueuedSource {
    type Source = CurrentStripeDispatchSource;
    fn load_source<'c>(
        &'c self,
        connection: &'c mut PgConnection,
        now: i64,
    ) -> PgWorkFuture<'c, Self::Source, BusinessError> {
        Box::pin(async move {
            PgStripeWorkRepository::new(connection)
                .capture_dispatch_source(&self.job, now)
                .await
        })
    }
    fn binding(&self, source: &Self::Source) -> Result<QueuedWorkBinding, BusinessError> {
        QueuedWorkBinding::parse(source.binding_json())
    }
    fn require_current<'c>(
        &'c self,
        connection: &'c mut PgConnection,
        source: &'c Self::Source,
        now: i64,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            PgStripeWorkRepository::new(connection)
                .require_dispatch_source(source, now)
                .await
        })
    }
}

use erpx_finance_server::public::{
    FinanceActor, pos_sources::lock_pos_finance_sources, pos_sources::read_open_period_for_date,
};
use erpx_identity_access_server::public::effective_authority::{
    PgQueuedWorkAuthorizer, WorkAuthorizationRequest, WorkPermissionRequirement,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis, UserId,
};
use erpx_pos_server::public::commands::{
    PgPosCommandRepository, PosCommandRepository, settle_native_stripe_payment,
    settle_native_stripe_refund,
};
use erpx_pos_server::public::stripe::{
    StripePaymentEvidence, StripeRefundEvidence, StripeWork, StripeWorkAuthority,
    StripeWorkOutcome, StripeWorkPayload, perform_stripe_work,
};
use erpx_pos_server::public::stripe_provider::{
    StripeFuture, StripeProviderPort, StripeProviderRequest,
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
fn source_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "POS_STRIPE_SOURCE_CHANGED",
        "The original native provider source changed.",
    )
}
struct CurrentStripeAuthority<C> {
    pool: DatabasePool,
    authorizer: Arc<PgQueuedWorkAuthorizer>,
    job: LeasedStripeWork,
    clock: Arc<C>,
}
impl<C: Clock + Send + Sync + 'static> CurrentStripeAuthority<C> {
    fn check(&self, payload: &StripeWorkPayload) -> Result<(), BusinessError> {
        if payload != &self.job.payload {
            return Err(source_changed());
        }
        Ok(())
    }
}
impl<C: Clock + Send + Sync + 'static> StripeWorkAuthority for CurrentStripeAuthority<C> {
    fn require_current<'a>(&'a self, payload: &'a StripeWorkPayload) -> StripeFuture<'a, ()> {
        Box::pin(async move {
            self.check(payload)?;
            let permission = match &payload.work {
                StripeWork::Connect { .. }
                | StripeWork::Refresh { .. }
                | StripeWork::BalanceSync { .. }
                | StripeWork::Settlement { .. } => {
                    WorkPermissionRequirement::AnyOf(vec![
                        "pos.payments.configure".into(),
                        "finance.approve".into(),
                    ])
                }
                StripeWork::Refund { .. } => "pos.approve".into(),
                StripeWork::Checkout { .. }
                | StripeWork::PromptPay { .. }
                | StripeWork::CheckPayment { .. }
                | StripeWork::CancelPayment { .. }
                | StripeWork::CheckRefund { .. } => "pos.sell".into(),
            };
            self.authorizer
                .execute(
                    PosStripeQueuedSource::new(self.job.clone()),
                    WorkAuthorizationRequest {
                        permission,
                        module: Some("pos".into()),
                        destination: "pos".into(),
                        api: true,
                    },
                    |_connection, _current, _source| Box::pin(async { Ok(()) }),
                )
                .await
                .map_err(|error|{let error=business(error);if error.kind==FailureKind::Unavailable {error}else{BusinessError::new(FailureKind::Forbidden,"QUEUED_AUTHORITY_CHANGED","The original provider authority is no longer current. Submit a fresh authorized recovery request.")}})
        })
    }
    fn require_owned<'a>(&'a self, payload: &'a StripeWorkPayload) -> StripeFuture<'a, ()> {
        Box::pin(async move {
            self.check(payload)?;
            // Parse the original native producer witness, without pretending that its
            // expired user session authorizes new money movement. Read-only settlement
            // recovery is bound to the actual private POS job and lease below.
            let binding = QueuedWorkBinding::parse(&payload.actor.binding_json)?;
            if binding.company_id.as_str() != payload.actor.company_id
                || binding.holding_id.as_str() != payload.actor.holding_id
            {
                return Err(source_changed());
            }
            let job = self.job.clone();
            let now = self.clock.now().get();
            PgUnitOfWork::new(self.pool.clone())
                .run::<(), BusinessError, _>(TransactionOptions::default(), move |c| {
                    let job = job.clone();
                    Box::pin(async move {
                        let mut r = PgStripeWorkRepository::new(c);
                        let source = r.capture_dispatch_source(&job, now).await?;
                        r.require_dispatch_source(&source, now).await
                    })
                })
                .await
                .map_err(business)
        })
    }
    fn renew<'a>(&'a self, payload: &'a StripeWorkPayload) -> StripeFuture<'a, ()> {
        Box::pin(async move {
            self.check(payload)?;
            let job = self.job.clone();
            let now = self.clock.now().get();
            PgUnitOfWork::new(self.pool.clone())
                .run::<(), BusinessError, _>(TransactionOptions::default(), move |c| {
                    let job = job.clone();
                    Box::pin(async move { PgStripeWorkRepository::new(c).renew(&job, now).await })
                })
                .await
                .map_err(business)
        })
    }
    fn retain_request<'a>(
        &'a self,
        payload: &'a StripeWorkPayload,
        request: &'a StripeProviderRequest,
    ) -> StripeFuture<'a, StripeProviderRequest> {
        Box::pin(async move {
            self.require_current(payload).await?;
            let job = self.job.clone();
            let request = request.clone();
            let now = self.clock.now().get();
            PgUnitOfWork::new(self.pool.clone())
                .run::<StripeProviderRequest, BusinessError, _>(
                    TransactionOptions::default(),
                    move |c| {
                        let job = job.clone();
                        let request = request.clone();
                        Box::pin(async move {
                            PgStripeWorkRepository::new(c)
                                .retain_request(&job, &request, now)
                                .await
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}
#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StripeCycleResult {
    pub claimed: usize,
    pub completed: usize,
    pub deferred: usize,
    pub errors: Vec<StripeJobFailure>,
}
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StripeJobFailure {
    pub job_id: String,
    pub code: String,
}
pub struct PosStripeService<P, C> {
    holding: HoldingId,
    company: CompanyId,
    pool: DatabasePool,
    queued: Arc<PgQueuedWorkAuthorizer>,
    provider: Arc<P>,
    clock: Arc<C>,
}
impl<P: StripeProviderPort + 'static, C: Clock + Send + Sync + 'static> PosStripeService<P, C> {
    pub fn new(
        holding: HoldingId,
        company: CompanyId,
        pool: DatabasePool,
        queued: Arc<PgQueuedWorkAuthorizer>,
        provider: Arc<P>,
        clock: Arc<C>,
    ) -> Self {
        Self {
            holding,
            company,
            pool,
            queued,
            provider,
            clock,
        }
    }
    pub async fn run_once(&self, limit: usize) -> Result<StripeCycleResult, Error> {
        if limit == 0 || limit > 8 {
            return Err(BusinessError::invalid(
                "POS_STRIPE_CYCLE_INVALID",
                "Use a bounded native Stripe cycle.",
            )
            .into());
        }
        let mut result = StripeCycleResult::default();
        for _ in 0..limit {
            let company = self.company.as_str().to_owned();
            let now = self.clock.now().get();
            let job = PgUnitOfWork::new(self.pool.clone())
                .run::<Option<LeasedStripeWork>, BusinessError, _>(
                    TransactionOptions::default(),
                    move |c| {
                        let company = company.clone();
                        Box::pin(async move {
                            let token: String =
                                sqlx::query_scalar("SELECT gen_random_uuid()::text")
                                    .fetch_one(&mut *c)
                                    .await?;
                            PgStripeWorkRepository::new(c)
                                .lease(&company, &token, now)
                                .await
                        })
                    },
                )
                .await?;
            let Some(job) = job else { break };
            result.claimed += 1;
            if job.payload.actor.holding_id != self.holding.as_str()
                || job.payload.actor.company_id != self.company.as_str()
            {
                return Err(source_changed().into());
            }
            let stored = {
                let j = job.clone();
                let now = self.clock.now().get();
                PgUnitOfWork::new(self.pool.clone())
                    .run::<Option<StripePaymentEvidence>, BusinessError, _>(
                        TransactionOptions::default(),
                        move |c| {
                            let j = j.clone();
                            Box::pin(async move {
                                PgStripeWorkRepository::new(c)
                                    .stored_paid_evidence(&j, now)
                                    .await
                            })
                        },
                    )
                    .await?
            };
            let stored_refund = {
                let j = job.clone();
                let now = self.clock.now().get();
                PgUnitOfWork::new(self.pool.clone())
                    .run::<Option<String>, BusinessError, _>(
                        TransactionOptions::default(),
                        move |c| {
                            let j = j.clone();
                            Box::pin(async move {
                                PgStripeWorkRepository::new(c)
                                    .stored_refund_success(&j, now)
                                    .await
                            })
                        },
                    )
                    .await?
            };
            let outcome = if let Some(provider_id) = stored_refund {
                Ok(StripeWorkOutcome::Refund {
                    provider_id,
                    state: StripeRefundEvidence::Succeeded,
                })
            } else if let Some(paid) = stored {
                Ok(StripeWorkOutcome::Checkout(paid))
            } else {
                let authority = CurrentStripeAuthority {
                    pool: self.pool.clone(),
                    authorizer: self.queued.clone(),
                    job: job.clone(),
                    clock: self.clock.clone(),
                };
                perform_stripe_work(
                    self.provider.as_ref(),
                    &authority,
                    &job,
                    self.clock.now().get(),
                )
                .await
            };
            let applied = match outcome {
                Ok(outcome) => self.apply(&job, outcome).await,
                Err(error) => Err(error.into()),
            };
            match applied {
                Ok(deferred) => {
                    if deferred {
                        result.deferred += 1
                    } else {
                        result.completed += 1
                    }
                }
                Err(error) => {
                    let error = business(error);
                    let code = error.code.to_owned();
                    let j = job.clone();
                    let c = code.clone();
                    let now = self.clock.now().get();
                    PgUnitOfWork::new(self.pool.clone())
                        .run::<(), BusinessError, _>(TransactionOptions::default(), move |conn| {
                            let j = j.clone();
                            let code = c.clone();
                            Box::pin(async move {
                                PgStripeWorkRepository::new(conn)
                                    .retry(&j, &code, now)
                                    .await
                            })
                        })
                        .await?;
                    result.errors.push(StripeJobFailure {
                        job_id: job.id.clone(),
                        code,
                    });
                }
            }
        }
        // The existing native complete-sale producer uses the same real owner ports
        // and immutable invoice/receipt capture as cashier completion.
        crate::pos_stripe_worker::run_once_at(&self.pool, self.holding.as_str(), self.clock.now())
            .await
            .map_err(|_| unavailable())?;
        Ok(result)
    }
    async fn apply(
        &self,
        job: &LeasedStripeWork,
        outcome: StripeWorkOutcome,
    ) -> Result<bool, Error> {
        match outcome {
            StripeWorkOutcome::Connection {
                profile,
                onboarding_url,
                expires_at,
            } => {
                let j = job.clone();
                let now = self.clock.now().get();
                PgUnitOfWork::new(self.pool.clone()).run::<(),BusinessError,_>(TransactionOptions::default(),move|c|{let j=j.clone();let p=profile.clone();let url=onboarding_url.clone();Box::pin(async move{let mut r=PgStripeWorkRepository::new(c);r.save_connection(&j,&p,now).await?;r.store_result(&j,&StoreResult{kind:"connection",source_id:&j.payload.actor.company_id,account:&p.account_id,provider_id:&p.account_id,evidence:&serde_json::json!({"profile":p,"onboardingUrl":url,"expiresAt":expires_at}),now}).await?;r.complete(&j,now).await})}).await?;
                Ok(false)
            }
            StripeWorkOutcome::Checkout(evidence @ StripePaymentEvidence::Paid { .. }) => {
                let j = job.clone();
                let e = evidence.clone();
                let now = self.clock.now().get();
                PgUnitOfWork::new(self.pool.clone())
                    .run::<(), BusinessError, _>(TransactionOptions::default(), move |c| {
                        let j = j.clone();
                        let e = e.clone();
                        Box::pin(async move {
                            PgStripeWorkRepository::new(c)
                                .record_paid_evidence(&j, &e, now)
                                .await
                        })
                    })
                    .await?;
                self.apply_paid(job, evidence).await?;
                Ok(false)
            }
            StripeWorkOutcome::Checkout(evidence @ StripePaymentEvidence::Open { .. })
                if matches!(
                    job.payload.work,
                    StripeWork::Checkout { .. } | StripeWork::PromptPay { .. }
                ) =>
            {
                let j = job.clone();
                let now = self.clock.now().get();
                PgUnitOfWork::new(self.pool.clone())
                    .run::<(), BusinessError, _>(TransactionOptions::default(), move |c| {
                        let j = j.clone();
                        let evidence = evidence.clone();
                        Box::pin(async move {
                            let mut r = PgStripeWorkRepository::new(c);
                            r.record_open_checkout(&j, &evidence, now).await?;
                            r.complete(&j, now).await
                        })
                    })
                    .await?;
                Ok(false)
            }
            StripeWorkOutcome::Checkout(evidence @ StripePaymentEvidence::PromptPayOpen { .. }) => {
                let j = job.clone();
                let now = self.clock.now().get();
                PgUnitOfWork::new(self.pool.clone())
                    .run::<(), BusinessError, _>(TransactionOptions::default(), move |c| {
                        let j = j.clone();
                        let evidence = evidence.clone();
                        Box::pin(async move {
                            let mut r = PgStripeWorkRepository::new(c);
                            r.record_promptpay_evidence(&j, &evidence, now).await?;
                            r.complete(&j, now).await
                        })
                    })
                    .await?;
                Ok(false)
            }
            StripeWorkOutcome::Checkout(
                evidence @ StripePaymentEvidence::PromptPayCancelled { .. },
            ) => {
                let j = job.clone();
                let now = self.clock.now().get();
                PgUnitOfWork::new(self.pool.clone())
                    .run::<(), BusinessError, _>(TransactionOptions::default(), move |c| {
                        let j = j.clone();
                        let evidence = evidence.clone();
                        Box::pin(async move {
                            let mut r = PgStripeWorkRepository::new(c);
                            r.record_promptpay_evidence(&j, &evidence, now).await?;
                            r.complete(&j, now).await
                        })
                    })
                    .await?;
                Ok(false)
            }
            StripeWorkOutcome::Checkout(StripePaymentEvidence::Expired { session_id }) => {
                let j = job.clone();
                let now = self.clock.now().get();
                PgUnitOfWork::new(self.pool.clone())
                    .run::<(), BusinessError, _>(TransactionOptions::default(), move |c| {
                        let j = j.clone();
                        let id = session_id.clone();
                        Box::pin(async move {
                            let mut r = PgStripeWorkRepository::new(c);
                            r.record_expired_checkout(&j, &id, now).await?;
                            r.complete(&j, now).await
                        })
                    })
                    .await?;
                Ok(false)
            }
            StripeWorkOutcome::Checkout(StripePaymentEvidence::Pending { session_id })
                if matches!(
                    job.payload.work,
                    StripeWork::Checkout { .. } | StripeWork::PromptPay { .. }
                ) =>
            {
                let j = job.clone();
                let now = self.clock.now().get();
                PgUnitOfWork::new(self.pool.clone())
                    .run::<(), BusinessError, _>(TransactionOptions::default(), move |c| {
                        let j = j.clone();
                        let session = session_id.clone();
                        Box::pin(async move {
                            let mut r = PgStripeWorkRepository::new(c);
                            r.record_pending_checkout(&j, &session, now).await?;
                            r.complete(&j, now).await
                        })
                    })
                    .await?;
                Ok(false)
            }
            StripeWorkOutcome::Checkout(
                StripePaymentEvidence::Open { .. } | StripePaymentEvidence::Pending { .. },
            ) => {
                let j = job.clone();
                let now = self.clock.now().get();
                PgUnitOfWork::new(self.pool.clone())
                    .run::<(), BusinessError, _>(TransactionOptions::default(), move |c| {
                        let j = j.clone();
                        Box::pin(async move { PgStripeWorkRepository::new(c).defer(&j, now).await })
                    })
                    .await?;
                Ok(true)
            }
            StripeWorkOutcome::BalanceSync {
                account_id,
                mode,
                pages,
            } => {
                let j = job.clone();
                let now = self.clock.now().get();
                PgUnitOfWork::new(self.pool.clone()).run::<(),BusinessError,_>(TransactionOptions::default(),move|c|{let j=j.clone();let account_id=account_id.clone();Box::pin(async move{let mut r=PgStripeWorkRepository::new(c);r.store_result(&j,&StoreResult{kind:"balance_sync",source_id:&j.payload.actor.company_id,account:&account_id,provider_id:&account_id,evidence:&serde_json::json!({"accountId":account_id,"mode":mode,"pages":pages}),now}).await?;r.complete(&j,now).await})}).await?;
                Ok(false)
            }
            StripeWorkOutcome::Refund { provider_id, state } => {
                let j = job.clone();
                let id = provider_id.clone();
                let now = self.clock.now().get();
                PgUnitOfWork::new(self.pool.clone())
                    .run::<(), BusinessError, _>(TransactionOptions::default(), move |c| {
                        let j = j.clone();
                        let id = id.clone();
                        Box::pin(async move {
                            PgStripeWorkRepository::new(c)
                                .record_refund_evidence(&j, &id, state, now)
                                .await
                        })
                    })
                    .await?;
                if state == StripeRefundEvidence::Succeeded {
                    self.apply_refund(job, &provider_id).await?;
                    return Ok(false);
                }
                let j = job.clone();
                let now = self.clock.now().get();
                let pending = state == StripeRefundEvidence::Pending
                    && matches!(j.payload.work, StripeWork::CheckRefund { .. });
                PgUnitOfWork::new(self.pool.clone())
                    .run::<(), BusinessError, _>(TransactionOptions::default(), move |c| {
                        let j = j.clone();
                        Box::pin(async move {
                            let mut r = PgStripeWorkRepository::new(c);
                            if pending {
                                r.defer(&j, now).await
                            } else {
                                r.complete(&j, now).await
                            }
                        })
                    })
                    .await?;
                Ok(pending)
            }
            StripeWorkOutcome::Settlement {
                account_id,
                mode,
                event_type,
                object_id,
                status,
                amount_minor,
                balance_transactions,
                payout_items,
                manual_balance_transaction,
            } => {
                // TS settlement()/balanceTransaction() persistence
                // (owner_writes stripe_writepossettlements1-4_180/192/205/237):
                // balance rows first (unmapped vs recorded by BT ownership),
                // manual payouts unmapped, then the payout/dispute row.
                // Finance journals are not posted here yet (journal_id NULL).
                let j = job.clone();
                let account_id = account_id.clone();
                let event_type = event_type.clone();
                let object_id = object_id.clone();
                let status = status.clone();
                let balance_transactions = balance_transactions.clone();
                let payout_items = payout_items.clone();
                let manual_balance_transaction = manual_balance_transaction.clone();
                let now = self.clock.now().get();
                PgUnitOfWork::new(self.pool.clone())
                    .run::<(), BusinessError, _>(TransactionOptions::default(), move |c| {
                        let j = j.clone();
                        let account_id = account_id.clone();
                        let event_type = event_type.clone();
                        let object_id = object_id.clone();
                        let status = status.clone();
                        let balance_transactions = balance_transactions.clone();
                        let payout_items = payout_items.clone();
                        let manual_balance_transaction = manual_balance_transaction.clone();
                        Box::pin(async move {
                            let company = j.payload.actor.company_id.clone();
                            let evidence = serde_json::json!({
                                "accountId": account_id.clone(),
                                "eventType": event_type.clone(),
                                "objectId": object_id.clone(),
                                "status": status.clone(),
                                "amountMinor": amount_minor,
                                "balanceTransactions": balance_transactions.clone(),
                                "payoutItems": payout_items.clone(),
                                "manualBalanceTransaction": manual_balance_transaction.clone(),
                            });
                            {
                                let mut r = PgStripeWorkRepository::new(c);
                                r.store_result(&j, &StoreResult{kind:"settlement",source_id:&company,account:&account_id,provider_id:&object_id,evidence:&evidence,now}).await?;
                            }
                            for bt in &balance_transactions {
                                let bt_id = bt.get("id").and_then(serde_json::Value::as_str).ok_or_else(source_changed)?;
                                let existing: Option<String> = sqlx::query_scalar("SELECT state FROM pos_settlements WHERE company_id=$1 AND account_id=$2 AND livemode=$3 AND kind='balance' AND provider_id=$4").bind(&company).bind(&account_id).bind(mode.live()).bind(bt_id).fetch_optional(&mut *c).await.map_err(|_| source_changed())?;
                                if existing.as_deref().is_some_and(|state| state != "unmapped") {
                                    continue;
                                }
                                let amount = bt.get("amount").and_then(serde_json::Value::as_i64).ok_or_else(source_changed)?;
                                let fee = bt.get("fee").and_then(serde_json::Value::as_i64).ok_or_else(source_changed)?;
                                let source = bt.get("source").and_then(serde_json::Value::as_str).unwrap_or("");
                                let mut owned = bt.get("type").and_then(serde_json::Value::as_str) == Some("stripe_fee") || source.starts_with("dp_");
                                if !owned && (source.starts_with("re_") || source.starts_with("pyr_")) {
                                    owned = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM pos_refund_payments rp JOIN pos_payments p ON p.id=rp.payment_id WHERE rp.provider_id=$1 AND p.company_id=$2 AND p.stripe_account=$3 AND p.livemode=$4").bind(source).bind(&company).bind(&account_id).bind(mode.live()).fetch_one(&mut *c).await.map_err(|_| source_changed())? > 0;
                                }
                                let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text").fetch_one(&mut *c).await.map_err(|_| source_changed())?;
                                if owned {
                                    let details = serde_json::json!({"source": bt.get("source").cloned().unwrap_or(serde_json::Value::Null), "net": bt.get("net").cloned().unwrap_or(serde_json::Value::Null), "type": bt.get("type").cloned().unwrap_or(serde_json::Value::Null), "created": bt.get("created").cloned().unwrap_or(serde_json::Value::Null)}).to_string();
                                    sqlx::query("INSERT INTO pos_settlements(id,company_id,account_id,livemode,kind,provider_id,amount_minor,fee_minor,currency,state,details_json,journal_id,created_at) VALUES($1,$2,$3,$4,'balance',$5,$6,$7,'THB','recorded',$8,$9,$10) ON CONFLICT(account_id,livemode,kind,provider_id) DO UPDATE SET state='recorded',journal_id=excluded.journal_id,details_json=excluded.details_json WHERE pos_settlements.state='unmapped'").bind(id).bind(&company).bind(&account_id).bind(mode.live()).bind(bt_id).bind(amount).bind(fee).bind(details).bind(None::<String>).bind(now).execute(&mut *c).await.map_err(|_| source_changed())?;
                                } else {
                                    let details = serde_json::json!({"source": source, "net": bt.get("net").cloned().unwrap_or(serde_json::Value::Null), "type": bt.get("type").cloned().unwrap_or(serde_json::Value::Null)}).to_string();
                                    sqlx::query("INSERT INTO pos_settlements(id,company_id,account_id,livemode,kind,provider_id,amount_minor,fee_minor,currency,state,details_json,created_at) VALUES($1,$2,$3,$4,'balance',$5,$6,$7,'THB','unmapped',$8,$9) ON CONFLICT(account_id,livemode,kind,provider_id) DO NOTHING").bind(id).bind(&company).bind(&account_id).bind(mode.live()).bind(bt_id).bind(amount).bind(fee).bind(details).bind(now).execute(&mut *c).await.map_err(|_| source_changed())?;
                                }
                            }
                            if let Some(manual) = &manual_balance_transaction {
                                let bt_id = manual.get("id").and_then(serde_json::Value::as_str).ok_or_else(source_changed)?;
                                let amount = amount_minor.ok_or_else(source_changed)?;
                                let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text").fetch_one(&mut *c).await.map_err(|_| source_changed())?;
                                let details = serde_json::json!({"status": "paid", "manualPayout": true, "automatic": false, "net": -amount, "balanceTransaction": bt_id, "reconciliationMode": "balance", "items": null}).to_string();
                                sqlx::query("INSERT INTO pos_settlements(id,company_id,account_id,livemode,kind,provider_id,amount_minor,fee_minor,currency,state,details_json,created_at) VALUES($1,$2,$3,$4,'payout',$5,$6,0,'THB','unmapped',$7,$8) ON CONFLICT(account_id,livemode,kind,provider_id) DO UPDATE SET state='unmapped',details_json=excluded.details_json WHERE pos_settlements.journal_id IS NULL").bind(id).bind(&company).bind(&account_id).bind(mode.live()).bind(&object_id).bind(amount).bind(details).bind(now).execute(&mut *c).await.map_err(|_| source_changed())?;
                            } else if let (Some(status), Some(amount)) = (status.as_deref(), amount_minor) {
                                if event_type.starts_with("payout.") && status == "paid" {
                                    for item in &payout_items {
                                        if let Some(item_id) = item.get("id").and_then(serde_json::Value::as_str) {
                                            let state: Option<String> = sqlx::query_scalar("SELECT state FROM pos_settlements WHERE account_id=$1 AND livemode=$2 AND kind='balance' AND provider_id=$3").bind(&account_id).bind(mode.live()).bind(item_id).fetch_optional(&mut *c).await.map_err(|_| source_changed())?;
                                            if state.as_deref() == Some("unmapped") {
                                                return Err(BusinessError::invalid("POS_EXTERNAL_BALANCE_REVIEW", "A payout balance transaction is not mapped to an owned payment.").into());
                                            }
                                        }
                                    }
                                }
                                let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text").fetch_one(&mut *c).await.map_err(|_| source_changed())?;
                                let kind = if event_type.starts_with("payout.") { "payout" } else { "dispute" };
                                let details = if payout_items.is_empty() { serde_json::json!({"status": status}).to_string() } else { serde_json::json!({"items": &payout_items, "status": status}).to_string() };
                                sqlx::query("INSERT INTO pos_settlements(id,company_id,account_id,livemode,kind,provider_id,amount_minor,currency,state,details_json,journal_id,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,'THB',$8,$9,$10,$11) ON CONFLICT(account_id,livemode,kind,provider_id) DO UPDATE SET state=excluded.state,details_json=excluded.details_json,journal_id=COALESCE(excluded.journal_id,pos_settlements.journal_id)").bind(id).bind(&company).bind(&account_id).bind(mode.live()).bind(kind).bind(&object_id).bind(amount).bind(status).bind(details).bind(None::<String>).bind(now).execute(&mut *c).await.map_err(|_| source_changed())?;
                            }
                            {
                                let mut r = PgStripeWorkRepository::new(c);
                                r.complete(&j, now).await?;
                            }
                            Ok(())
                        })
                    })
                    .await?;
                Ok(false)
            }
        }
    }
    async fn apply_refund(&self, job: &LeasedStripeWork, provider_id: &str) -> Result<(), Error> {
        let j = job.clone();
        let provider_id = provider_id.to_owned();
        let clock = self.clock.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        PgUnitOfWork::new(self.pool.clone())
            .run::<(), BusinessError, _>(TransactionOptions::default(), move |c| {
                let j = j.clone();
                let provider_id = provider_id.clone();
                let clock = clock.clone();
                let holding = holding.clone();
                let company = company.clone();
                Box::pin(async move {
                    lock_pos_finance_sources(c).await?;
                    let now = clock.now();
                    let date = PgStripeWorkRepository::new(c)
                        .refund_business_date(&j, now.get())
                        .await?;
                    let open = read_open_period_for_date(c, company.as_str(), &date)
                        .await?
                        .is_some();
                    let mut finance =
                        crate::pos::PosFinanceQueue::stripe_receipt(company.clone(), date, open);
                    let (payment, rp, amount) = match &j.payload.work {
                        StripeWork::Refund {
                            payment,
                            refund_payment_id,
                            amount_minor,
                            ..
                        }
                        | StripeWork::CheckRefund {
                            payment,
                            refund_payment_id,
                            amount_minor,
                            ..
                        } => (payment, refund_payment_id, *amount_minor),
                        _ => return Err(source_changed().into()),
                    };
                    let mut repository = PgPosCommandRepository::new(c);
                    settle_native_stripe_refund(
                        payment,
                        rp,
                        &provider_id,
                        amount,
                        &mut repository,
                        &mut finance,
                        now,
                    )
                    .await?;
                    drop(repository);
                    let actor = FinanceActor {
                        user_id: UserId::new("system:stripe").map_err(|_| source_changed())?,
                        holding_id: holding,
                        company_id: company,
                        assignment_id: AssignmentId::new("system:stripe")
                            .map_err(|_| source_changed())?,
                    };
                    finance.flush_stripe(c, clock.as_ref(), &actor).await?;
                    PgStripeWorkRepository::new(c)
                        .complete(&j, now.get())
                        .await?;
                    Ok(())
                })
            })
            .await
    }
    async fn apply_paid(
        &self,
        job: &LeasedStripeWork,
        evidence: StripePaymentEvidence,
    ) -> Result<(), Error> {
        let payment = job
            .payload
            .work
            .payment()
            .ok_or_else(source_changed)?
            .clone();
        let j = job.clone();
        let clock = self.clock.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        PgUnitOfWork::new(self.pool.clone()).run::<(),BusinessError,_>(TransactionOptions::default(),move|c|{let payment=payment.clone();let j=j.clone();let evidence=evidence.clone();let clock=clock.clone();let holding=holding.clone();let company=company.clone();Box::pin(async move{
   lock_pos_finance_sources(c).await?;
   let now=clock.now();PgStripeWorkRepository::new(c).require_lease(&j,now.get()).await?;
   let StripePaymentEvidence::Paid{paid_at,..}=&evidence else{return Err(source_changed().into())};
   let mut repository=PgPosCommandRepository::new(c);let date=repository.business_date(&company,TimestampMillis::new(*paid_at)).await?;drop(repository);
   let open=read_open_period_for_date(c,company.as_str(),&date).await?.is_some();let mut finance=crate::pos::PosFinanceQueue::stripe_receipt(company.clone(),date.clone(),open);
   let mut repository=PgPosCommandRepository::new(c);settle_native_stripe_payment(&payment,&evidence,&mut repository,&mut finance,now).await?;drop(repository);
   let actor=FinanceActor{user_id:UserId::new("system:stripe").map_err(|_|source_changed())?,holding_id:holding,company_id:company.clone(),assignment_id:AssignmentId::new("system:stripe").map_err(|_|source_changed())?};
   finance.flush_stripe(c,clock.as_ref(),&actor).await?;
   let complete:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pos_sales s WHERE s.id=$1 AND s.company_id=$2 AND s.state='payment_pending' AND (SELECT COALESCE(SUM(p.amount_minor-p.refunded_minor),0) FROM pos_payments p WHERE p.sale_id=s.id AND p.company_id=s.company_id AND p.state='succeeded')=s.total_minor AND NOT EXISTS(SELECT 1 FROM pos_payments p WHERE p.sale_id=s.id AND p.state IN ('requested','pending')))")
       .bind(&payment.sale_id).bind(&payment.company_id).fetch_one(&mut *c).await?;
   if complete {
       let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
           .fetch_one(&mut *c)
           .await?;
       let payload = serde_json::json!({"accountingDate": date}).to_string();
       sqlx::query(
           "INSERT INTO pos_jobs(id,company_id,kind,record_id,state,payload_json,created_at)
            VALUES($1,$2,'complete_sale',$3,'pending',$4,$5)
            ON CONFLICT(kind,record_id) DO NOTHING",
       )
       .bind(id)
       .bind(&payment.company_id)
       .bind(&payment.sale_id)
       .bind(payload)
       .bind(now.get())
       .execute(&mut *c)
       .await?;
   }
   PgStripeWorkRepository::new(c).complete(&j,now.get()).await?;Ok(())
  })}).await
    }
}

/// The webhook can enqueue only owned GET recovery. Signature verification is
/// performed by the public owner ingress before this repository is opened.
pub struct PosStripeWebhookService<C> {
    pub pool: DatabasePool,
    pub company: CompanyId,
    pub clock: Arc<C>,
}
impl<C: Clock + Send + Sync + 'static> erpx_pos_server::public::stripe::PosStripeWebhookBackend
    for PosStripeWebhookService<C>
{
    fn accept<'a>(
        &'a self,
        event: &'a erpx_pos_server::public::stripe::VerifiedStripeEvent,
    ) -> StripeFuture<'a, ()> {
        Box::pin(async move {
            let event = event.clone();
            let company = self.company.as_str().to_owned();
            let now = self.clock.now().get();
            PgUnitOfWork::new(self.pool.clone())
                .run::<(), BusinessError, _>(TransactionOptions::default(), move |c| {
                    let event = event.clone();
                    let company = company.clone();
                    Box::pin(async move {
                        PgStripeWorkRepository::new(c)
                            .accept_webhook(&company, &event, now)
                            .await
                    })
                })
                .await
                .map_err(business)
        })
    }
}

/// Host-level (top-level path) Stripe webhook route lookup over the
/// control pool `pos_stripe_routes` table (r16w03 cutover).
pub struct PosStripeHostRouteService {
    pub control: DatabasePool,
}

impl erpx_pos_server::public::stripe::StripeAccountRoutePort for PosStripeHostRouteService {
    fn route<'a>(
        &'a self,
        account_id: &'a str,
        mode: erpx_pos_server::public::stripe::StripeMode,
    ) -> erpx_pos_server::public::stripe::StripeFuture<
        'a,
        Option<erpx_pos_server::public::stripe::StripeAccountRoute>,
    > {
        Box::pin(async move {
            let raw = self.control.raw().clone();
            let row = sqlx::query_scalar::<_, (String, String)>(
                "SELECT holding_id,company_id FROM pos_stripe_routes WHERE account_id=$1 AND livemode=$2",
            )
            .bind(account_id)
            .bind(mode.live())
            .fetch_optional(&raw)
            .await
            .map_err(|_| unavailable())?;
            Ok(row.map(|(holding_id, company_id)| {
                erpx_pos_server::public::stripe::StripeAccountRoute {
                    holding_id,
                    company_id,
                }
            }))
        })
    }
}

/// Host webhook backend: per-holding pool dispatch to the owner
/// `accept_host_webhook` legacy-accept transaction.
pub struct PosStripeHostWebhookService {
    pub pools: std::collections::BTreeMap<String, DatabasePool>,
    pub clock: std::sync::Arc<dyn erpx_platform_shared_server::public::Clock + Send + Sync>,
}

impl erpx_pos_server::public::stripe::HostStripeWebhookBackend for PosStripeHostWebhookService {
    fn accept<'a>(
        &'a self,
        event: &'a erpx_pos_server::public::stripe::VerifiedStripeEvent,
        route: &'a erpx_pos_server::public::stripe::StripeAccountRoute,
    ) -> erpx_pos_server::public::stripe::StripeFuture<'a, ()> {
        Box::pin(async move {
            let pool = self.pools.get(&route.holding_id).cloned().ok_or_else(|| {
                BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                )
            })?;
            let event = event.clone();
            let company = route.company_id.clone();
            let now = self.clock.now().get();
            PgUnitOfWork::new(pool)
                .run::<(), BusinessError, _>(TransactionOptions::default(), move |c| {
                    let event = event.clone();
                    let company = company.clone();
                    Box::pin(async move {
                        PgStripeWorkRepository::new(c)
                            .accept_host_webhook(&company, &event, now)
                            .await
                    })
                })
                .await
                .map_err(business)
        })
    }
}
