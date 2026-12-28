use crate::finance_journal_create::{FinanceJournalCreateConfiguration, Ids};
use crate::finance_journal_review::{command_actor, finance_actor};
use crate::finance_service_receipt_create::ReceiptSources;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, PgCompanyPurchaseReader, PurchaseRequest,
    PurchaseWitness,
};
use erpx_finance_server::public::payment_correction::{
    PaymentReversalInput, lock_payment_correction_sources, reverse_payment,
};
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
pub struct PaymentReverseWire {
    input: PaymentReversalInput,
    normalized: CommandJson,
}
impl PaymentReverseWire {
    pub fn input(&self) -> &PaymentReversalInput {
        &self.input
    }
    pub fn normalized(&self) -> &CommandJson {
        &self.normalized
    }
}
fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if !value.is_ascii() || bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits =
        |range: std::ops::Range<usize>| value[range].bytes().all(|byte| byte.is_ascii_digit());
    if !(digits(0..4) && digits(5..7) && digits(8..10)) {
        return false;
    }
    let year: i64 = value[0..4].parse().unwrap_or(0);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        31,
        30,
        31,
        31,
        30,
        31,
        31,
    ];
    day <= days[(month - 1) as usize]
}
fn reversal_shape(input: &PaymentReversalInput) -> bool {
    (1..=MAX_SAFE).contains(&input.expected_version)
        && !input.period_id.trim().is_empty()
        && valid_date(&input.entry_date)
        && (3..=500).contains(&input.reason.trim().chars().count())
}
pub fn normalize_payment_reverse(body: &[u8]) -> Result<PaymentReverseWire, BusinessError> {
    let invalid = || BusinessError::invalid("VALIDATION_FAILED", "Invalid payment reversal.");
    let body = std::str::from_utf8(body).map_err(|_| invalid())?;
    let body = body.strip_prefix('\u{feff}').unwrap_or(body);
    let doc = CommandJson::parse(body)
        .map_err(|_| BusinessError::invalid("INVALID_JSON", "Request body must be valid JSON."))?;
    let input: PaymentReversalInput = serde_json::from_str(body).map_err(|_| invalid())?;
    if doc.object_keys()?.is_none_or(|keys| keys.len() != 4)
        || !reversal_shape(&input)
        || input.period_id.encode_utf16().count() > 200
        || input.period_id.chars().any(char::is_control)
    {
        return Err(invalid());
    }
    let number = input.expected_version;
    let period_raw = doc.property("periodId")?.ok_or_else(invalid)?;
    let date_raw = doc.property("entryDate")?.ok_or_else(invalid)?;
    let reason_raw = doc.property("reason")?.ok_or_else(invalid)?;
    let normalized = CommandJson::parse(&format!(
        "{{\"expectedVersion\":{number},\"periodId\":{},\"entryDate\":{},\"reason\":{}}}",
        period_raw.as_str(),
        date_raw.as_str(),
        reason_raw.as_str()
    ))?;
    Ok(PaymentReverseWire { input, normalized })
}
fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAYMENT_SOURCE_CHANGED",
        "The payment changed before the reversal committed.",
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
fn reverse_purpose(disposition: CommandDisposition) -> CapabilityPurpose {
    if disposition == CommandDisposition::Replay {
        CapabilityPurpose::History
    } else {
        CapabilityPurpose::SettleExisting
    }
}
struct ReverseAuthority<'a, C> {
    current: &'a AuthorizedWorkContext,
    config: &'a FinanceJournalCreateConfiguration,
    clock: &'a C,
    purchase: Option<(CapabilityPurpose, PurchaseWitness)>,
}
impl<C: Clock + Send + Sync> PgCommandAuthority for ReverseAuthority<'_, C> {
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
        self.current.require_permission("finance.read")?;
        if !self.current.has_permission("finance.approve") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "INDEPENDENT_CORRECTION_REQUIRED",
                "A different finance approver must reverse the payment.",
            )
            .into());
        }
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
        let purpose = reverse_purpose(disposition);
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
    input: PaymentReversalInput,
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
        c: &mut PgConnection,
        _: &CommandActor,
        r: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        if !reversal_shape(&self.input) {
            return Err(BusinessError::invalid(
                "PAYMENT_REVERSAL_INVALID",
                "A reversal needs an open period, an entry date and a reason.",
            )
            .into());
        }
        let version = self
            .input
            .expected_version
            .checked_add(1)
            .filter(|v| *v <= MAX_SAFE)
            .ok_or_else(changed)?;
        let company = finance_actor(self.current).company_id.as_str().to_owned();
        let creator: Option<String> = sqlx::query_scalar(
            "SELECT created_by FROM finance_payments WHERE id=$1 AND company_id=$2",
        )
        .bind(&r.record_id)
        .bind(company.as_str())
        .fetch_optional(&mut *c)
        .await?;
        if creator
            .as_deref()
            .is_some_and(|id| self.current.same_person_user_raw(id))
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "INDEPENDENT_CORRECTION_REQUIRED",
                "A different finance approver must reverse the payment.",
            )
            .into());
        }
        let fx: Option<String> = sqlx::query_scalar::<_, Option<String>>(
            "SELECT fx_journal_id FROM finance_payments WHERE id=$1 AND company_id=$2",
        )
        .bind(&r.record_id)
        .bind(company.as_str())
        .fetch_optional(&mut *c)
        .await?
        .flatten();
        let restored: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM finance_allocations a JOIN finance_invoices i ON i.id=a.invoice_id AND i.company_id=a.company_id WHERE a.payment_id=$1 AND a.company_id=$2",
        )
        .bind(&r.record_id)
        .bind(company.as_str())
        .fetch_one(&mut *c)
        .await?;
        let fx_reversal = fx
            .as_ref()
            .map(|_| format!("payment-fx-reversal-{}", r.key));
        let result = serde_json::json!({
            "id": r.record_id,
            "status": "voided",
            "version": version,
            "reversalJournalId": format!("payment-reversal-{}", r.key),
            "fxReversalJournalId": fx_reversal,
            "restoredAllocations": restored
        });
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
        reverse_payment(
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
        if !self.applied {
            return Err(changed().into());
        }
        let company = finance_actor(self.current).company_id.as_str().to_owned();
        let version = self
            .input
            .expected_version
            .checked_add(1)
            .filter(|v| *v <= MAX_SAFE)
            .ok_or_else(changed)?;
        let retained: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM finance_payment_reversals WHERE id=$1 \
             AND payment_id=$2 AND reversal_journal_id=$3)",
        )
        .bind(format!("payment-correction-{}", r.key))
        .bind(&r.record_id)
        .bind(format!("payment-reversal-{}", r.key))
        .fetch_one(&mut *c)
        .await?;
        let voided: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM finance_payments WHERE id=$1 AND company_id=$2 \
             AND status='voided' AND version=$3)",
        )
        .bind(&r.record_id)
        .bind(company.as_str())
        .bind(version)
        .fetch_one(&mut *c)
        .await?;
        if !retained || !voided {
            return Err(changed().into());
        }
        Ok(())
    }
}
#[allow(clippy::too_many_arguments)]
pub async fn execute_payment_reverse<C, F, P>(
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
    P: Fn() -> Result<(String, String, PaymentReverseWire), BusinessError>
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
                    let mut auth = ReverseAuthority {
                        current,
                        config: &config,
                        clock: clock.as_ref(),
                        purchase: None,
                    };
                    let request = WorkflowRequest {
                        key,
                        operation: "finance.payment.reverse".into(),
                        record_id: id,
                        input: wire.normalized,
                    };
                    let mut effects = Effects {
                        current,
                        clock: clock.as_ref(),
                        input,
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
                                    "The current Finance authority changed before the reversal committed.",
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
