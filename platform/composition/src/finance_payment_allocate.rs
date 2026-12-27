use crate::finance_journal_create::{FinanceJournalCreateConfiguration, Ids};
use crate::finance_journal_review::{command_actor, finance_actor};
use crate::finance_service_receipt_create::ReceiptSources;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, PgCompanyPurchaseReader, PurchaseRequest,
    PurchaseWitness,
};
use erpx_finance_server::public::payment_correction::{
    PaymentAllocationInput, allocate_payment, lock_payment_correction_sources,
};
use erpx_finance_server::public::service_receipt::service_receipt_amount;
use erpx_identity_access_server::public::{
    DeviceProof,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use erpx_workflow_server::public::commands::*;
use sqlx::PgConnection;
use std::sync::Arc;
type Error = PgTransactionError<BusinessError>;
const MAX_SAFE: i64 = 9_007_199_254_740_991;
#[derive(Clone)]
pub struct PaymentAllocateWire {
    input: PaymentAllocationInput,
    normalized: CommandJson,
}
impl PaymentAllocateWire {
    pub fn input(&self) -> &PaymentAllocationInput {
        &self.input
    }
    pub fn normalized(&self) -> &CommandJson {
        &self.normalized
    }
}
pub fn normalize_payment_allocate(body: &[u8]) -> Result<PaymentAllocateWire, BusinessError> {
    let invalid = || BusinessError::invalid("VALIDATION_FAILED", "Invalid payment allocation.");
    let body = std::str::from_utf8(body).map_err(|_| invalid())?;
    let body = body.strip_prefix('\u{feff}').unwrap_or(body);
    let doc = CommandJson::parse(body)
        .map_err(|_| BusinessError::invalid("INVALID_JSON", "Request body must be valid JSON."))?;
    let input: PaymentAllocationInput = serde_json::from_str(body).map_err(|_| invalid())?;
    if doc.object_keys()?.is_none_or(|keys| keys.len() != 3)
        || !(1..=MAX_SAFE).contains(&input.expected_version)
        || input.invoice_id.trim().is_empty()
        || input.invoice_id.encode_utf16().count() > 200
        || input.invoice_id.chars().any(char::is_control)
    {
        return Err(invalid());
    }
    let number = input.expected_version;
    let invoice_raw = doc.property("invoiceId")?.ok_or_else(invalid)?;
    let amount_raw = doc.property("amount")?.ok_or_else(invalid)?;
    let normalized = CommandJson::parse(&format!(
        "{{\"invoiceId\":{},\"amount\":{},\"expectedVersion\":{number}}}",
        invoice_raw.as_str(),
        amount_raw.as_str()
    ))?;
    Ok(PaymentAllocateWire {
        input,
        normalized,
    })
}
fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAYMENT_SOURCE_CHANGED",
        "The payment changed before the allocation committed.",
    )
}
#[derive(Clone)]
struct Sources;
impl HoldingWorkSourcePreparation for Sources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            ReceiptSources.prepare(c).await?;
            lock_payment_correction_sources(c).await
        })
    }
}
fn allocate_purpose(disposition: CommandDisposition) -> CapabilityPurpose {
    if disposition == CommandDisposition::Replay {
        CapabilityPurpose::History
    } else {
        CapabilityPurpose::SettleExisting
    }
}
struct AllocateAuthority<'a, C> {
    current: &'a AuthorizedWorkContext,
    config: &'a FinanceJournalCreateConfiguration,
    clock: &'a C,
    purchase: Option<(CapabilityPurpose, PurchaseWitness)>,
}
impl<C: Clock + Send + Sync> PgCommandAuthority for AllocateAuthority<'_, C> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        Sources.prepare(c).await
    }
    async fn authorize(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        let scope = self.current.selection().workspace();
        if self.current.holding_id() != &self.config.holding
            || scope.company_id != self.config.company
            || scope.branch_id.is_some()
            || scope.department_id.is_some()
        {
            return Err(changed().into());
        }
        self.current.require_permission("finance.write")?;
        erpx_identity_access_server::public::selected_command_authority::require_selected_actor_current(
            c,
            self.current,
            self.clock.now().get(),
        )
        .await?;
        Ok(command_actor(self.current)?)
    }
    async fn verify_command(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        request: &WorkflowRequest,
        disposition: CommandDisposition,
    ) -> Result<(), Error> {
        self.authorize(c, request).await?;
        let purpose = allocate_purpose(disposition);
        let mut reader = PgCompanyPurchaseReader::new(
            self.config.holding.clone(),
            self.config.company.clone(),
            c,
            &self.config.catalogue,
        );
        if let Some((cached, witness)) = &self.purchase {
            if *cached != purpose {
                return Err(changed().into());
            }
            reader
                .revalidate(witness, self.clock.now())
                .await?
                .require_allowed()?;
            return Ok(());
        }
        let found = reader
            .inspect(
                &PurchaseRequest {
                    capabilities: vec!["finance.banking".into()],
                    purpose,
                    mode: PackageEnforcementMode::Enforced,
                },
                self.clock.now(),
            )
            .await?;
        found.require_allowed()?;
        self.purchase = Some((purpose, found.witness));
        Ok(())
    }
}
struct Effects<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: &'a C,
    input: PaymentAllocationInput,
    amount_minor: Option<i64>,
    applied: bool,
}
impl<C: Clock + Send + Sync> PgOwnerCommandEffects for Effects<'_, C> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        Sources.prepare(c).await
    }
    async fn prepare(
        &mut self,
        _: &mut PgConnection,
        _: &CommandActor,
        r: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let amount = service_receipt_amount(&self.input.amount)?;
        if amount <= 0 || self.input.expected_version <= 0 || self.input.invoice_id.is_empty() {
            return Err(BusinessError::invalid(
                "INVALID_ALLOCATION",
                "Allocation must be positive.",
            )
            .into());
        }
        let version = self
            .input
            .expected_version
            .checked_add(1)
            .filter(|v| *v <= MAX_SAFE)
            .ok_or_else(changed)?;
        self.amount_minor = Some(amount);
        let allocated = format!("{}.{:02}", amount / 100, amount % 100);
        let result = serde_json::json!({"paymentId": r.record_id, "invoiceId": self.input.invoice_id, "allocated": allocated});
        Ok(WorkflowOutput {
            version,
            result: CommandJson::from_serializable(&result)?,
            event_scope: None,
        })
    }
    async fn apply(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        r: &WorkflowRequest,
    ) -> Result<(), Error> {
        allocate_payment(
            c,
            &finance_actor(self.current),
            &r.record_id,
            &self.input,
            &r.key,
            self.clock.now().get(),
        )
        .await?;
        self.applied = true;
        Ok(())
    }
    async fn retain(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        r: &WorkflowRequest,
    ) -> Result<(), Error> {
        let amount = self.amount_minor.ok_or_else(changed)?;
        if !self.applied {
            return Err(changed().into());
        }
        let retained: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM finance_allocations WHERE id=$1 AND company_id=$2 AND payment_id=$3 AND invoice_id=$4 AND amount_minor=$5)",
        )
        .bind(format!("allocation-{}", r.key))
        .bind(finance_actor(self.current).company_id.as_str().to_owned())
        .bind(&r.record_id)
        .bind(&self.input.invoice_id)
        .bind(amount)
        .fetch_one(&mut *c)
        .await?;
        if !retained {
            return Err(changed().into());
        }
        Ok(())
    }
}
#[allow(clippy::too_many_arguments)]
pub async fn execute_payment_allocate<C, F, P>(
    authorizer: &HoldingWorkAuthorizer,
    host: &str,
    proof: DeviceProof,
    selection: F,
    config: FinanceJournalCreateConfiguration,
    clock: Arc<C>,
    prepare: P,
) -> Result<CommandJson, Error>
where
    C: Clock + Send + Sync + 'static,
    F: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    P: Fn() -> Result<(String, String, PaymentAllocateWire), BusinessError>
        + Clone
        + Send
        + Sync
        + 'static,
{
    let company = config.company.clone();
    authorizer
        .execute_with_sources_deferred(
            host,
            proof,
            move || {
                let mut s = selection()?;
                if s.company_id != company || s.branch_slug.is_some() || s.department_slug.is_some() {
                    return Err(changed());
                }
                s.mutation = true;
                Ok(s)
            },
            WorkAuthorizationRequest {
                permission: "finance.write".into(),
                module: Some("finance".into()),
                destination: "finance/payments".into(),
                api: true,
            },
            Sources,
            move |c, current| {
                let config = config.clone();
                let clock = clock.clone();
                let prepare = prepare.clone();
                Box::pin(async move {
                    let (key, id, wire) = prepare()?;
                    validate_key(&key)?;
                    let input = wire.input;
                    let mut auth = AllocateAuthority {
                        current,
                        config: &config,
                        clock: clock.as_ref(),
                        purchase: None,
                    };
                    let request = WorkflowRequest {
                        key,
                        operation: "finance.payment.allocate".into(),
                        record_id: id,
                        input: wire.normalized,
                    };
                    let mut effects = Effects {
                        current,
                        clock: clock.as_ref(),
                        input,
                        amount_minor: None,
                        applied: false,
                    };
                    let mut ids = Ids;
                    let outcome = PgCommandLedger::new(
                        config.company.clone(),
                        c,
                        &mut auth,
                        clock.as_ref(),
                        &mut ids,
                    )
                    .execute(&request, &mut effects)
                    .await?;
                    if !outcome.replayed {
                        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                            .execute(&mut *c)
                            .await?;
                        effects
                            .retain(c, &command_actor(current)?, &request)
                            .await?;
                        auth.verify_command(
                            c,
                            &command_actor(current)?,
                            &request,
                            CommandDisposition::Execute,
                        )
                        .await
                        .map_err(|error| match error {
                            PgTransactionError::Business(e)
                                if matches!(
                                    e.code,
                                    "WORK_ROLE_UNAVAILABLE" | "QUEUED_AUTHORITY_CHANGED"
                                ) =>
                            {
                                BusinessError::new(
                                    FailureKind::Forbidden,
                                    "FINANCE_ACCESS_CHANGED",
                                    "The current Finance authority changed before the allocation committed.",
                                )
                                .into()
                            }
                            other => other,
                        })?;
                    }
                    Ok(outcome.result)
                })
            },
        )
        .await
}
