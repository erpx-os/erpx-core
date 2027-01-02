//! PostgreSQL adapter for native POS register-session, bill, void and refund
//! commands. All SQL is POS-owned; cross-owner journals, parties, stock and
//! hotel facts remain caller-supplied ports.
use crate::application::commands::{PosCommandRepository, PosFuture};
use crate::domain::commands::{
    CashApproveInput, CatalogSaveInput, PosActor, PosBootstrapCommerceSettings,
    PosBootstrapWarehouse, PosCashMovement, PosCommand, PosExceptionJob,
    PosFulfillment, PosFulfillmentInsert, PosFulfillmentReturnFacts, PosFulfillmentSplitFacts,
    PosFulfillmentStock, PosLine, PosLineDetail, PosLineDiscountRow, PosLineInsert,
    PosLineOptionsUpdate, PosLineSplitRow, PosPayment, PosPaymentInsert, PosPaymentRefundRow,
    PosReceipt, PosRefund, PosRefundDetail, PosRefundLineRow, PosRefundPaymentFacts, PosRegister,
    PosSale, PosSettings, PosSettledPayment, PosSettlementFacts, PosShift, RefundRequestInput,
    RegisterSaveInput, SaleCreateInput, SettingsSaveInput, SettingsSchedulesInput,
    image_unavailable,
};
use crate::domain::commands::{
    PosConsumptionPart, PosFulfillmentReservation, PosKitchenFulfillment,
};
use crate::domain::commands::{PosInvoiceLine, SaleGuestsInput, SettingsServicePolicyInput};
use crate::domain::service_policy::{
    PosRefundChargeBasis, PosSaleCharge, PosServiceChargeAmounts, PosServicePolicy,
    service_charge_amounts,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;
type Fut<'a, T> = PosFuture<'a, T, Error>;

pub struct FinanceChart {
    pub id: String,
    pub company_id: String,
    pub base_currency: String,
    pub status: String,
}

pub struct FinanceAccount {
    pub id: String,
    pub chart_id: String,
    pub company_id: String,
    pub code: String,
    pub category: String,
    pub currency: Option<String>,
    pub control_kind: String,
    pub status: String,
}

pub struct FinanceParty {
    pub company_id: String,
    pub kind: String,
    pub status: String,
    pub name: String,
    pub phone: Option<String>,
    pub notification_email: Option<String>,
}

pub struct FinanceFacts {
    pub charts: Vec<FinanceChart>,
    pub accounts: Vec<FinanceAccount>,
    pub parties: Vec<FinanceParty>,
}

pub enum FinanceWrite {
    Customer {
        customer_id: String,
        company: CompanyId,
        code: String,
        name: String,
        currency: String,
        phone: Option<String>,
        email: Option<String>,
        address_json: String,
        now: TimestampMillis,
    },
    BootstrapAccount {
        account_id: String,
        chart_id: String,
        company: CompanyId,
        code: String,
        name: String,
        category: String,
        currency: Option<String>,
        is_control: bool,
        control_kind: String,
        now: TimestampMillis,
    },
}

#[allow(dead_code)]
enum FinanceSource {
    Unbound,
    Legacy,
    Supplied(FinanceFacts),
}

impl Default for FinanceSource {
    fn default() -> Self {
        Self::Legacy
    }
}

fn supplied_duplicate_party<'a>(
    facts: &'a FinanceFacts,
    company: &str,
    name: &str,
    phone_digits: &str,
    email: &str,
) -> Option<&'a FinanceParty> {
    facts.parties.iter().find(|party| {
        party.company_id == company
            && party.kind == "customer"
            && party.status == "active"
            && (party.name.trim().to_lowercase() == name.to_lowercase()
                || (!phone_digits.is_empty()
                    && party
                        .phone
                        .as_deref()
                        .unwrap_or_default()
                        .chars()
                        .filter(|character| character.is_ascii_digit())
                        .collect::<String>()
                        == phone_digits)
                || (!email.is_empty()
                    && party.notification_email.as_deref().is_some_and(|stored| {
                        stored.to_lowercase() == email.to_lowercase()
                    })))
    })
}

fn split_finance_required() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_SPLIT_PORT_REQUIRED",
        "The split POS Finance port is not bound.",
    )
    .into()
}

pub struct PgPosCommandRepository<'c> {
    connection: &'c mut PgConnection,
    sale_documents: Vec<crate::domain::commands::PosSaleDocumentRequest>,
    stripe_realm: Option<crate::domain::stripe::StripeRealm>,
    stripe_binding: Option<String>,
    finance_source: FinanceSource,
    finance_writes: Vec<FinanceWrite>,
}

impl<'c> PgPosCommandRepository<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self {
            connection,
            sale_documents: Vec::new(),
            stripe_realm: None,
            stripe_binding: None,
            finance_source: FinanceSource::default(),
            finance_writes: Vec::new(),
        }
    }
    pub fn with_stripe_binding(mut self, binding: String) -> Self {
        self.stripe_binding = Some(binding);
        self
    }
    pub fn with_stripe_realm(mut self, realm: Option<crate::domain::stripe::StripeRealm>) -> Self {
        self.stripe_realm = realm;
        self
    }
    pub fn with_legacy_finance(mut self) -> Self {
        self.finance_source = FinanceSource::Legacy;
        self
    }
    pub fn with_finance_facts(mut self, facts: FinanceFacts) -> Self {
        self.finance_source = FinanceSource::Supplied(facts);
        self
    }
    pub fn take_sale_documents(&mut self) -> Vec<crate::domain::commands::PosSaleDocumentRequest> {
        std::mem::take(&mut self.sale_documents)
    }
    pub fn take_finance_writes(&mut self) -> Vec<FinanceWrite> {
        std::mem::take(&mut self.finance_writes)
    }
    fn legacy_finance(&self) -> bool {
        matches!(self.finance_source, FinanceSource::Legacy)
    }
    fn supplied_finance(&self) -> bool {
        matches!(self.finance_source, FinanceSource::Supplied(_))
    }
    async fn ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction()
            || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
                .fetch_one(&mut *self.connection)
                .await?
                != "serializable"
        {
            return Err(PersistenceError::new("POS_COMMAND_SERIALIZABLE_REQUIRED").into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct PosSaleTotals {
    subtotal: i64,
    tax: i64,
    discount: i64,
    total: i64,
}
impl PgPosCommandRepository<'_> {
    async fn read_charge(&mut self, sale_id: &str) -> Result<Option<PosSaleCharge>, Error> {
        self.ready().await?;
        let row=sqlx::query("SELECT sale_id,policy_json,guest_count,label,base_minor,subtotal_minor,tax_minor,total_minor FROM pos_sale_charges WHERE sale_id=$1").bind(sale_id).fetch_optional(&mut *self.connection).await?;
        row.map(|r| {
            Ok(PosSaleCharge {
                sale_id: r.try_get("sale_id")?,
                policy: PosServicePolicy::parse(&r.try_get::<String, _>("policy_json")?)?,
                guest_count: i64::from(r.try_get::<i32, _>("guest_count")?),
                label: r.try_get("label")?,
                amounts: PosServiceChargeAmounts {
                    base_minor: r.try_get("base_minor")?,
                    subtotal_minor: r.try_get("subtotal_minor")?,
                    tax_minor: r.try_get("tax_minor")?,
                    total_minor: r.try_get("total_minor")?,
                },
            })
        })
        .transpose()
    }
    async fn insert_charge_snapshot(
        &mut self,
        id: &str,
        company: &CompanyId,
        settings: &PosSettings,
        guests: i64,
        now: TimestampMillis,
    ) -> Result<(), Error> {
        let approved = settings
            .accounting_approved_by
            .as_deref()
            .filter(|x| !x.is_empty())
            .ok_or_else(crate::domain::commands::accounting_review_required)?;
        let raw:Option<String>=sqlx::query_scalar("SELECT service_policy_json FROM pos_settings WHERE company_id=$1 AND version=$2 AND accounting_approved_by=$3").bind(company.as_str()).bind(settings.version).bind(approved).fetch_optional(&mut *self.connection).await?;
        let raw = raw.ok_or_else(crate::domain::commands::version_conflict)?;
        let policy = PosServicePolicy::parse(&raw)?;
        let rate = if policy.rate_bps % 100 == 0 {
            (policy.rate_bps / 100).to_string()
        } else {
            format!("{}.{:02}", policy.rate_bps / 100, policy.rate_bps % 100)
                .trim_end_matches('0')
                .to_owned()
        };
        let label = format!("Mandatory gratuity ({rate}%)");
        sqlx::query("INSERT INTO pos_sale_charges(sale_id,company_id,policy_json,policy_settings_version,approved_by,label,guest_count,revenue_account_id,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$9)")
            .bind(id).bind(company.as_str()).bind(raw).bind(settings.version).bind(approved).bind(label).bind(i32::try_from(guests).map_err(|_|crate::domain::commands::source_invalid())?).bind(policy.revenue_account_id).bind(now.get()).execute(&mut *self.connection).await?;
        Ok(())
    }
    async fn reprice_sale(
        &mut self,
        sale_id: &str,
        now: TimestampMillis,
    ) -> Result<PosSaleTotals, Error> {
        let (subtotal,tax,discount):(i64,i64,i64)=sqlx::query_as("SELECT COALESCE(SUM(subtotal_minor),0)::bigint,COALESCE(SUM(tax_minor),0)::bigint,COALESCE(SUM(discount_minor),0)::bigint FROM pos_lines WHERE sale_id=$1").bind(sale_id).fetch_one(&mut *self.connection).await?;
        let mut charge_subtotal = 0;
        let mut charge_tax = 0;
        if let Some(charge) = self.read_charge(sale_id).await? {
            let (guests, mode): (i64, String) =
                sqlx::query_as("SELECT guests,service_mode FROM pos_sales WHERE id=$1")
                    .bind(sale_id)
                    .fetch_one(&mut *self.connection)
                    .await?;
            let amounts = service_charge_amounts(&charge.policy, subtotal, tax, guests, &mode)?;
            sqlx::query("UPDATE pos_sale_charges SET guest_count=$1,base_minor=$2,subtotal_minor=$3,tax_minor=$4,total_minor=$5,updated_at=$6 WHERE sale_id=$7")
                .bind(i32::try_from(guests).map_err(|_|crate::domain::commands::source_invalid())?).bind(amounts.base_minor).bind(amounts.subtotal_minor).bind(amounts.tax_minor).bind(amounts.total_minor).bind(now.get()).bind(sale_id).execute(&mut *self.connection).await?;
            charge_subtotal = amounts.subtotal_minor;
            charge_tax = amounts.tax_minor;
        }
        let safe = |a: i64, b: i64| {
            a.checked_add(b)
                .filter(|n| (0..=9_007_199_254_740_991).contains(n))
                .ok_or_else(crate::domain::commands::source_invalid)
        };
        let subtotal = safe(subtotal, charge_subtotal)?;
        let tax = safe(tax, charge_tax)?;
        let total = safe(subtotal, tax)?;
        Ok(PosSaleTotals {
            subtotal,
            tax,
            discount,
            total,
        })
    }
}

impl PosCommandRepository for PgPosCommandRepository<'_> {
    type Error = Error;

    fn queue_stripe_connection<'a>(
        &'a mut self,
        actor: &'a PosActor,
        operation: crate::domain::commands::PosOperation,
        legacy_job_id: Option<&'a str>,
        livemode: bool,
        now: TimestampMillis,
    ) -> Fut<'a, String> {
        Box::pin(async move {
            self.ready().await?;
            let realm = self.stripe_realm.clone().ok_or_else(|| {
                BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Unavailable,
                    "POS_STRIPE_NOT_CONFIGURED",
                    "The native provider is not mounted.",
                )
            })?;
            realm.validate()?;
            let binding = self
                .stripe_binding
                .clone()
                .ok_or_else(crate::domain::stripe::provider_mismatch)?;
            if actor.branch_id.is_some()
                || realm.company_id != actor.company_id.as_str()
                || realm.holding_id != actor.holding_id.as_str()
            {
                return Err(crate::domain::stripe::provider_mismatch().into());
            }
            let existing: Option<(Option<String>, bool, bool)> = sqlx::query_as(
                "SELECT account_id,livemode,native_profile_json IS NOT NULL FROM pos_connections WHERE company_id=$1 FOR UPDATE",
            )
            .bind(actor.company_id.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            if legacy_job_id.is_some()
                && !existing.as_ref().is_some_and(|(_, _, verified)| *verified)
            {
                return Err(BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Conflict,
                    "POS_STRIPE_NATIVE_PROFILE_REQUIRED",
                    "Verify the Stripe connection before moving a legacy refresh.",
                )
                .into());
            }
            let (account, mode) = match existing {
                Some((id, live, _)) => (
                    id,
                    if live {
                        crate::domain::stripe::StripeMode::Live
                    } else {
                        crate::domain::stripe::StripeMode::Test
                    },
                ),
                None => (
                    None,
                    if livemode {
                        crate::domain::stripe::StripeMode::Live
                    } else {
                        crate::domain::stripe::StripeMode::Test
                    },
                ),
            };
            if mode.live() != livemode {
                return Err(crate::domain::stripe::provider_mismatch().into());
            }
            if operation == crate::domain::commands::PosOperation::ConnectionRefresh
                && account.is_none()
            {
                return Err(BusinessError::invalid(
                    "POS_STRIPE_NOT_READY",
                    "Create the native provider connection first.",
                )
                .into());
            }
            let id = self.new_id().await?;
            let work = if let Some(account_id) = account {
                crate::application::stripe::StripeWork::Refresh {
                    account_id,
                    holding_slug: realm.holding_slug.clone(),
                    return_url: realm.settings_return()?,
                    mode,
                }
            } else {
                crate::application::stripe::StripeWork::Connect {
                    country: realm.account_country.clone(),
                    settlement_currency: realm.settlement_currency.clone(),
                    holding_slug: realm.holding_slug.clone(),
                    return_url: realm.settings_return()?,
                    mode,
                }
            };
            let payload = crate::application::stripe::StripeWorkPayload {
                version: 1,
                actor: crate::application::stripe::StripeJobActor {
                    binding_json: binding,
                    user_id: actor.user_id.as_str().into(),
                    assignment_id: actor.assignment_id.as_str().into(),
                    holding_id: actor.holding_id.as_str().into(),
                    company_id: actor.company_id.as_str().into(),
                    branch_id: None,
                },
                work,
            };
            // A new current producer can recover an exception through a child;
            // the original actor/binding and captured provider request stay immutable.
            let previous: Option<(String, String, i64)> = if matches!(
                payload.work,
                crate::application::stripe::StripeWork::Connect { .. }
            ) {
                sqlx::query_as("SELECT id,payload_json,created_at FROM pos_jobs WHERE company_id=$1 AND kind='stripe_native_connect' ORDER BY created_at DESC,id DESC LIMIT 1 FOR UPDATE").bind(actor.company_id.as_str()).fetch_optional(&mut *self.connection).await?
            } else {
                None
            };
            if let Some((parent, body, created)) = &previous {
                let source: crate::application::stripe::StripeWorkPayload =
                    serde_json::from_str(body)
                        .map_err(|_| crate::domain::stripe::provider_mismatch())?;
                source.validate()?;
                if source.work != payload.work {
                    return Err(crate::domain::stripe::provider_mismatch().into());
                }
                let attempted:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pos_stripe_provider_requests WHERE job_id=$1 AND step='create_account')").bind(parent).fetch_one(&mut *self.connection).await?;
                if attempted
                    && now.get().saturating_sub(*created)
                        >= crate::domain::stripe::MAX_PROVIDER_AGE_MS
                {
                    return Err(BusinessError::new(erpx_platform_shared_server::public::FailureKind::Conflict,"POS_PROVIDER_LOOKUP_REQUIRED","Review the original Stripe account attempt before creating another connection.").into());
                }
            }
            let record = if matches!(
                payload.work,
                crate::application::stripe::StripeWork::Connect { .. }
            ) && previous.is_none()
            {
                actor.company_id.as_str().to_owned()
            } else {
                id.clone()
            };
            let active:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pos_jobs WHERE company_id=$1 AND kind IN('stripe_native_connect','stripe_native_refresh') AND state IN('pending','running'))").bind(actor.company_id.as_str()).fetch_one(&mut *self.connection).await?;
            if active {
                return Err(BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Conflict,
                    "POS_PROVIDER_ACTION_PENDING",
                    "The original provider setup is still being processed.",
                )
                .into());
            }
            let mut repository =
                crate::adapters::stripe::PgStripeWorkRepository::new(self.connection);
            if let Some(legacy_job_id) = legacy_job_id {
                repository
                    .retire_unattempted_legacy_refresh(legacy_job_id, &payload)
                    .await?;
            }
            let result = repository
                .enqueue(&id, &record, &payload, now.get())
                .await?;
            if let Some((parent, _, _)) = previous {
                sqlx::query("INSERT INTO pos_stripe_provider_requests(job_id,step,company_id,api_version,request_json,captured_at) SELECT $1,step,company_id,api_version,request_json,captured_at FROM pos_stripe_provider_requests WHERE job_id=$2 AND step='create_account'").bind(&id).bind(parent).execute(&mut *self.connection).await?;
            }
            Ok(result)
        })
    }
    fn queue_stripe_action<'a>(
        &'a mut self,
        actor: &'a PosActor,
        input: &'a crate::domain::commands::StripePaymentActionInput,
        operation: crate::domain::commands::PosOperation,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            if !self.native_stripe_enabled() {
                return Err(BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Unavailable,
                    "POS_STRIPE_NOT_CONFIGURED",
                    "The native provider is not mounted.",
                )
                .into());
            }
            let binding = self
                .stripe_binding
                .clone()
                .ok_or_else(crate::domain::stripe::provider_mismatch)?;
            let row=sqlx::query("SELECT p.provider_id,p.version,p.method,p.payer_email FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id WHERE p.id=$1 AND p.company_id=$2 AND s.company_id=$2 AND ($3::text IS NULL OR s.branch_id=$3) FOR UPDATE OF p,s").bind(&input.id).bind(actor.company_id.as_str()).bind(actor.branch_id.as_ref().map(|b|b.as_str())).fetch_optional(&mut *self.connection).await?.ok_or_else(crate::domain::commands::not_found)?;
            if row.try_get::<i64, _>("version")? != input.expected_version {
                return Err(crate::domain::commands::version_conflict().into());
            }
            let parent=sqlx::query("SELECT id,payload_json,state FROM pos_jobs WHERE company_id=$1 AND kind IN('stripe_native_checkout','stripe_native_promptpay') AND payload_json::jsonb->'work'->'payment'->>'paymentId'=$2 ORDER BY created_at,id LIMIT 1 FOR UPDATE")
                .bind(actor.company_id.as_str()).bind(&input.id).fetch_optional(&mut *self.connection).await?.ok_or_else(||BusinessError::invalid("POS_NATIVE_PROVIDER_RECOVERY_REQUIRED","This older provider attempt needs its original owner recovery flow."))?;
            let original: crate::application::stripe::StripeWorkPayload =
                serde_json::from_str(&parent.try_get::<String, _>("payload_json")?)
                    .map_err(|_| crate::domain::stripe::provider_mismatch())?;
            original.validate()?;
            let (mut payment, return_url) = match original.work {
                crate::application::stripe::StripeWork::Checkout {
                    payment,
                    return_url,
                } => (payment, Some(return_url)),
                crate::application::stripe::StripeWork::PromptPay { payment } => (payment, None),
                _ => return Err(crate::domain::stripe::provider_mismatch().into()),
            };
            payment.provider_id = row.try_get("provider_id")?;
            if payment.company_id != actor.company_id.as_str()
                || payment.holding_id != actor.holding_id.as_str()
            {
                return Err(crate::domain::stripe::provider_mismatch().into());
            }
            // TS pos-core.ts:1452-1456 complete retry-payer gate, checked
            // against stored facts the application row does not carry.
            if let Some(email) = &input.payer_email {
                if operation != crate::domain::commands::PosOperation::PaymentRetry
                    || row.try_get::<String, _>("method")? != "stripe_promptpay"
                    || row.try_get::<Option<String>, _>("provider_id")?.is_some()
                    || row.try_get::<Option<String>, _>("payer_email")?.is_some()
                    || parent.try_get::<String, _>("state")? != "exception"
                {
                    return Err(BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::Conflict,
                        "POS_PAYMENT_LOCKED",
                        "Review the original payment before changing the payer details.",
                    )
                    .into());
                }
                let updated=sqlx::query("UPDATE pos_payments SET payer_email=$1,updated_at=$2 WHERE id=$3 AND company_id=$4 AND payer_email IS NULL").bind(email).bind(now.get()).bind(&input.id).bind(actor.company_id.as_str()).execute(&mut *self.connection).await?.rows_affected();
                if updated != 1 {
                    return Err(crate::domain::commands::version_conflict().into());
                }
                payment.payer_email = Some(email.clone());
                payment.validate()?;
            }
            let cancel = operation == crate::domain::commands::PosOperation::PaymentCancel;
            let work = if cancel {
                if payment.provider_id.is_none() {
                    return Err(BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::Conflict,
                        "POS_PROVIDER_LOOKUP_REQUIRED",
                        "Confirm the original Checkout before cancelling it.",
                    )
                    .into());
                }
                crate::application::stripe::StripeWork::CancelPayment { payment }
            } else if payment.provider_id.is_some() {
                crate::application::stripe::StripeWork::CheckPayment { payment }
            } else {
                if now.get().saturating_sub(payment.created_at)
                    >= crate::domain::stripe::MAX_PROVIDER_AGE_MS
                {
                    return Err(BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::Conflict,
                        "POS_PROVIDER_LOOKUP_REQUIRED",
                        "Review the original provider attempt before another charge.",
                    )
                    .into());
                }
                if payment.method == "stripe_promptpay" {
                    crate::application::stripe::StripeWork::PromptPay { payment }
                } else {
                    crate::application::stripe::StripeWork::Checkout {
                        payment,
                        return_url: return_url
                            .ok_or_else(crate::domain::stripe::provider_mismatch)?,
                    }
                }
            };
            let active:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pos_jobs WHERE company_id=$1 AND kind IN('stripe_native_checkout','stripe_native_promptpay','stripe_native_cancel') AND state IN('pending','running') AND payload_json::jsonb->'work'->'payment'->>'paymentId'=$2)")
                .bind(actor.company_id.as_str()).bind(&input.id).fetch_one(&mut *self.connection).await?;
            if active {
                return Err(BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Conflict,
                    "POS_PROVIDER_ACTION_PENDING",
                    "The original provider request is still being processed.",
                )
                .into());
            }
            let payload = crate::application::stripe::StripeWorkPayload {
                version: 1,
                actor: crate::application::stripe::StripeJobActor {
                    binding_json: binding,
                    user_id: actor.user_id.as_str().into(),
                    assignment_id: actor.assignment_id.as_str().into(),
                    holding_id: actor.holding_id.as_str().into(),
                    company_id: actor.company_id.as_str().into(),
                    branch_id: actor.branch_id.as_ref().map(|b| b.as_str().to_owned()),
                },
                work,
            };
            let id = self.new_id().await?;
            let record = format!("{}:action:{}", input.id, input.expected_version + 1);
            crate::adapters::stripe::PgStripeWorkRepository::new(self.connection)
                .enqueue(&id, &record, &payload, now.get())
                .await?;
            let copy_step = match &payload.work {
                crate::application::stripe::StripeWork::Checkout { .. } => Some("create_checkout"),
                crate::application::stripe::StripeWork::PromptPay { .. } => {
                    Some("create_promptpay")
                }
                _ => None,
            };
            if let Some(step) = copy_step {
                sqlx::query("INSERT INTO pos_stripe_provider_requests(job_id,step,company_id,api_version,request_json,captured_at) SELECT $1,step,company_id,api_version,request_json,captured_at FROM pos_stripe_provider_requests WHERE job_id=$2 AND step=$3")
                    .bind(&id).bind(parent.try_get::<String,_>("id")?).bind(step).execute(&mut *self.connection).await?;
            }
            let count=sqlx::query("UPDATE pos_payments SET version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3 AND version=$4").bind(now.get()).bind(&input.id).bind(actor.company_id.as_str()).bind(input.expected_version).execute(&mut *self.connection).await?.rows_affected();
            if count != 1 {
                return Err(crate::domain::commands::version_conflict().into());
            }
            Ok(())
        })
    }
    fn queue_native_stripe_refund<'a>(
        &'a mut self,
        actor: &'a PosActor,
        refund_id: &'a str,
        refund_payment_id: &'a str,
        payment_id: &'a str,
        amount: i64,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            if !self.native_stripe_enabled() {
                return Err(crate::domain::stripe::provider_mismatch().into());
            }
            let binding = self
                .stripe_binding
                .clone()
                .ok_or_else(crate::domain::stripe::provider_mismatch)?;
            let row=sqlx::query("SELECT p.provider_id,p.stripe_account,p.livemode,p.amount_minor,p.refunded_minor,p.state FROM pos_payments p JOIN pos_refunds r ON r.sale_id=p.sale_id WHERE p.id=$1 AND p.company_id=$2 AND r.id=$3 AND r.company_id=p.company_id AND r.state='requested' FOR UPDATE OF p,r")
        .bind(payment_id).bind(actor.company_id.as_str()).bind(refund_id).fetch_optional(&mut *self.connection).await?.ok_or_else(crate::domain::stripe::provider_mismatch)?;
            if row.try_get::<String, _>("state")? != "succeeded"
                || amount <= 0
                || row.try_get::<i64, _>("amount_minor")?
                    - row.try_get::<i64, _>("refunded_minor")?
                    < amount
            {
                return Err(crate::domain::stripe::provider_mismatch().into());
            }
            let proof=sqlx::query("SELECT j.payload_json,r.evidence_json FROM pos_stripe_provider_results r JOIN pos_jobs j ON j.id=r.job_id WHERE r.source_id=$1 AND r.company_id=$2 AND r.account_id=$3 AND r.livemode=$4 AND r.provider_id=$5 AND r.evidence_json->>'state'='paid' ORDER BY r.verified_at,j.id LIMIT 1")
       .bind(payment_id).bind(actor.company_id.as_str()).bind(row.try_get::<Option<String>,_>("stripe_account")?.ok_or_else(crate::domain::stripe::provider_mismatch)?).bind(row.try_get::<bool,_>("livemode")?).bind(row.try_get::<Option<String>,_>("provider_id")?.ok_or_else(crate::domain::stripe::provider_mismatch)?).fetch_optional(&mut *self.connection).await?.ok_or_else(crate::domain::stripe::provider_mismatch)?;
            let original: crate::application::stripe::StripeWorkPayload =
                serde_json::from_str(&proof.try_get::<String, _>("payload_json")?)
                    .map_err(|_| crate::domain::stripe::provider_mismatch())?;
            original.validate()?;
            let mut payment = original
                .work
                .payment()
                .ok_or_else(crate::domain::stripe::provider_mismatch)?
                .clone();
            payment.provider_id = row.try_get("provider_id")?;
            if payment.payment_id != payment_id
                || payment.company_id != actor.company_id.as_str()
                || payment.holding_id != actor.holding_id.as_str()
                || payment.amount_minor != row.try_get::<i64, _>("amount_minor")?
            {
                return Err(crate::domain::stripe::provider_mismatch().into());
            }
            let evidence: serde_json::Value = proof.try_get("evidence_json")?;
            let intent = evidence
                .get("paymentIntentId")
                .and_then(serde_json::Value::as_str)
                .filter(|id| crate::domain::stripe::stripe_id(id, "pi_"))
                .ok_or_else(crate::domain::stripe::provider_mismatch)?
                .to_owned();
            let payload = crate::application::stripe::StripeWorkPayload {
                version: 1,
                actor: crate::application::stripe::StripeJobActor {
                    binding_json: binding,
                    user_id: actor.user_id.as_str().into(),
                    assignment_id: actor.assignment_id.as_str().into(),
                    holding_id: actor.holding_id.as_str().into(),
                    company_id: actor.company_id.as_str().into(),
                    branch_id: actor.branch_id.as_ref().map(|b| b.as_str().to_owned()),
                },
                work: crate::application::stripe::StripeWork::Refund {
                    payment,
                    refund_payment_id: refund_payment_id.into(),
                    payment_intent_id: intent,
                    amount_minor: amount,
                    refund_instructions_attempts: Vec::new(),
                },
            };
            payload.validate()?;
            sqlx::query("INSERT INTO pos_refund_payments(id,refund_id,payment_id,amount_minor,state) VALUES($1,$2,$3,$4,'requested')").bind(refund_payment_id).bind(refund_id).bind(payment_id).bind(amount).execute(&mut *self.connection).await?;
            let id = self.new_id().await?;
            crate::adapters::stripe::PgStripeWorkRepository::new(self.connection)
                .enqueue(&id, refund_payment_id, &payload, now.get())
                .await?;
            Ok(())
        })
    }
    fn require_native_stripe_refund<'a>(
        &'a mut self,
        payment: &'a crate::domain::stripe::StripePaymentSnapshot,
        refund_payment_id: &'a str,
        provider_id: &'a str,
        amount: i64,
    ) -> Fut<'a, crate::domain::stripe::StripeRefundPaymentFacts> {
        Box::pin(async move {
            self.ready().await?;
            let row=sqlx::query("SELECT rp.refund_id,rp.state,rp.amount_minor,rp.native_finance_payment_id FROM pos_refund_payments rp JOIN pos_payments p ON p.id=rp.payment_id JOIN pos_refunds f ON f.id=rp.refund_id WHERE rp.id=$1 AND p.id=$2 AND p.sale_id=$3 AND p.company_id=$4 AND f.company_id=$4 AND f.sale_id=p.sale_id AND p.stripe_account=$5 AND p.livemode=$6 AND rp.provider_id=$7 AND rp.amount_minor=$8 AND EXISTS(SELECT 1 FROM pos_stripe_provider_results r WHERE r.company_id=p.company_id AND r.source_id=rp.id AND r.account_id=p.stripe_account AND r.livemode=p.livemode AND r.provider_id=rp.provider_id AND r.evidence_json->>'state'='succeeded' AND r.evidence_json->>'paymentId'=p.id AND (r.evidence_json->>'amountMinor')::bigint=rp.amount_minor AND r.evidence_json->>'currency'=$9) FOR UPDATE OF rp,p,f")
       .bind(refund_payment_id).bind(&payment.payment_id).bind(&payment.sale_id).bind(&payment.company_id).bind(&payment.account_id).bind(payment.mode.live()).bind(provider_id).bind(amount).bind(&payment.currency).fetch_optional(&mut *self.connection).await?.ok_or_else(crate::domain::stripe::provider_mismatch)?;
            Ok(crate::domain::stripe::StripeRefundPaymentFacts {
                refund_id: row.try_get("refund_id")?,
                state: row.try_get("state")?,
                amount_minor: row.try_get("amount_minor")?,
                finance_payment_id: row.try_get("native_finance_payment_id")?,
            })
        })
    }
    fn settle_native_refund<'a>(
        &'a mut self,
        refund_payment_id: &'a str,
        finance_id: &'a str,
        _now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let refund:String=sqlx::query_scalar("UPDATE pos_refund_payments SET state='succeeded',native_finance_payment_id=$1 WHERE id=$2 AND state IN('requested','pending') RETURNING refund_id").bind(finance_id).bind(refund_payment_id).fetch_one(&mut *self.connection).await?;
            sqlx::query("UPDATE pos_refunds SET state='completed',version=version+1 WHERE id=$1 AND state='processing' AND NOT EXISTS(SELECT 1 FROM pos_refund_payments WHERE refund_id=$1 AND state<>'succeeded')").bind(refund).execute(&mut *self.connection).await?;
            Ok(())
        })
    }
    fn require_native_stripe_paid<'a>(
        &'a mut self,
        payment: &'a crate::domain::stripe::StripePaymentSnapshot,
        session: &'a str,
        intent: &'a str,
        paid_at: i64,
    ) -> Fut<'a, crate::domain::stripe::StripePaidPaymentFacts> {
        Box::pin(async move {
            self.ready().await?;
            let row=sqlx::query("SELECT p.id,p.sale_id,p.state,p.amount_minor,p.version,p.finance_payment_id FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id WHERE p.id=$1 AND p.sale_id=$2 AND p.company_id=$3 AND s.company_id=$3 AND s.branch_id=$4 AND s.currency=$5 AND p.method IN('stripe_card','stripe_promptpay') AND p.stripe_account=$6 AND p.livemode=$7 AND p.provider_id=$8 AND p.amount_minor=$9 AND p.provider_received_at=$10 AND EXISTS(SELECT 1 FROM pos_stripe_provider_results r JOIN pos_jobs j ON j.id=r.job_id WHERE r.company_id=p.company_id AND r.source_id=p.id AND r.account_id=p.stripe_account AND r.livemode=p.livemode AND r.provider_id=p.provider_id AND r.evidence_json->>'state'='paid' AND r.evidence_json->>'paymentIntentId'=$11 AND r.evidence_json->>'currency'=s.currency AND (r.evidence_json->>'amountMinor')::bigint=p.amount_minor AND (r.evidence_json->>'paidAt')::bigint=p.provider_received_at AND j.payload_json::jsonb->'actor'->>'holdingId'=$12) FOR UPDATE OF p,s")
                .bind(&payment.payment_id).bind(&payment.sale_id).bind(&payment.company_id).bind(&payment.branch_id).bind(&payment.currency).bind(&payment.account_id).bind(payment.mode.live()).bind(session).bind(payment.amount_minor).bind(paid_at).bind(intent).bind(&payment.holding_id).fetch_optional(&mut *self.connection).await?.ok_or_else(crate::domain::stripe::provider_mismatch)?;
            Ok(crate::domain::stripe::StripePaidPaymentFacts {
                id: row.try_get("id")?,
                sale_id: row.try_get("sale_id")?,
                state: row.try_get("state")?,
                amount_minor: row.try_get("amount_minor")?,
                version: row.try_get("version")?,
                finance_payment_id: row.try_get("finance_payment_id")?,
            })
        })
    }
    fn native_stripe_enabled(&self) -> bool {
        self.stripe_realm.is_some() && self.stripe_binding.is_some()
    }
    fn native_stripe_connection<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> Fut<'a, crate::domain::stripe::StripeConnectionSnapshot> {
        Box::pin(async move {
            self.ready().await?;
            let realm = self.stripe_realm.as_ref().ok_or_else(|| {
                BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Unavailable,
                    "POS_STRIPE_NOT_CONFIGURED",
                    "The native Stripe provider is not configured.",
                )
            })?;
            realm.validate()?;
            if realm.company_id != company.as_str() {
                return Err(crate::domain::stripe::provider_mismatch().into());
            }
            let row=sqlx::query("SELECT account_id,livemode,version,native_profile_json,native_profile_verified_at FROM pos_connections WHERE company_id=$1 AND state='ready' FOR UPDATE").bind(company.as_str()).fetch_optional(&mut *self.connection).await?.ok_or_else(||BusinessError::invalid("POS_STRIPE_NOT_READY","Complete the native Stripe account setup."))?;
            let bytes = row
                .try_get::<Option<String>, _>("native_profile_json")?
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "POS_STRIPE_NOT_READY",
                        "Refresh the connected account through the native provider.",
                    )
                })?;
            let profile: crate::domain::stripe::StripeAccountProfile = serde_json::from_str(&bytes)
                .map_err(|_| crate::domain::stripe::provider_mismatch())?;
            if row.try_get::<Option<String>, _>("account_id")?.as_deref()
                != Some(profile.account_id.as_str())
                || row
                    .try_get::<Option<i64>, _>("native_profile_verified_at")?
                    .is_none()
            {
                return Err(crate::domain::stripe::provider_mismatch().into());
            }
            Ok(crate::domain::stripe::StripeConnectionSnapshot {
                profile,
                mode: if row.try_get::<bool, _>("livemode")? {
                    crate::domain::stripe::StripeMode::Live
                } else {
                    crate::domain::stripe::StripeMode::Test
                },
                version: row.try_get("version")?,
            })
        })
    }
    fn queue_stripe_checkout<'a>(
        &'a mut self,
        actor: &'a PosActor,
        sale: &'a PosSale,
        payment_id: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let realm = self.stripe_realm.clone().ok_or_else(|| {
                BusinessError::invalid(
                    "POS_STRIPE_NOT_CONFIGURED",
                    "The native Stripe provider is not configured.",
                )
            })?;
            realm.validate()?;
            if realm.holding_id != actor.holding_id.as_str()
                || realm.company_id != actor.company_id.as_str()
                || sale.company_id != actor.company_id.as_str()
            {
                return Err(crate::domain::stripe::provider_mismatch().into());
            }
            let connection = self.native_stripe_connection(&actor.company_id).await?;
            let row=sqlx::query("SELECT amount_minor,method,payer_email FROM pos_payments WHERE id=$1 AND company_id=$2 AND sale_id=$3 AND state='requested' FOR UPDATE").bind(payment_id).bind(actor.company_id.as_str()).bind(&sale.id).fetch_optional(&mut *self.connection).await?.ok_or_else(crate::domain::stripe::provider_mismatch)?;
            let method: String = row.try_get("method")?;
            if !matches!(method.as_str(), "stripe_card" | "stripe_promptpay") {
                return Err(crate::domain::stripe::provider_mismatch().into());
            }
            let payment = crate::domain::stripe::StripePaymentSnapshot {
                payment_id: payment_id.into(),
                sale_id: sale.id.clone(),
                company_id: sale.company_id.clone(),
                holding_id: realm.holding_id.clone(),
                holding_slug: realm.holding_slug.clone(),
                branch_id: sale.branch_id.clone(),
                account_id: connection.profile.account_id.clone(),
                mode: connection.mode,
                currency: sale.currency.clone(),
                amount_minor: row.try_get("amount_minor")?,
                sale_number: sale.number.clone(),
                created_at: now.get(),
                provider_id: None,
                method,
                payer_email: row.try_get("payer_email")?,
            };
            payment.validate()?;
            let payload = crate::application::stripe::StripeWorkPayload {
                version: 1,
                actor: crate::application::stripe::StripeJobActor {
                    binding_json: self
                        .stripe_binding
                        .clone()
                        .ok_or_else(crate::domain::stripe::provider_mismatch)?,
                    user_id: actor.user_id.as_str().into(),
                    assignment_id: actor.assignment_id.as_str().into(),
                    holding_id: actor.holding_id.as_str().into(),
                    company_id: actor.company_id.as_str().into(),
                    branch_id: actor.branch_id.as_ref().map(|b| b.as_str().to_owned()),
                },
                work: if payment.method == "stripe_promptpay" {
                    crate::application::stripe::StripeWork::PromptPay { payment }
                } else {
                    crate::application::stripe::StripeWork::Checkout {
                        payment,
                        return_url: realm.sale_return(&sale.id)?,
                    }
                },
            };
            sqlx::query("UPDATE pos_payments SET stripe_account=$1,livemode=$2 WHERE id=$3 AND company_id=$4").bind(&connection.profile.account_id).bind(connection.mode.live()).bind(payment_id).bind(actor.company_id.as_str()).execute(&mut *self.connection).await?;
            let id = self.new_id().await?;
            crate::adapters::stripe::PgStripeWorkRepository::new(self.connection)
                .enqueue(&id, payment_id, &payload, now.get())
                .await?;
            Ok(())
        })
    }
    fn kitchen_fulfillment<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> Fut<'a, Option<PosKitchenFulfillment>> {
        Box::pin(async move {
            self.ready().await?;
            let row=sqlx::query("SELECT f.id,f.company_id,f.branch_id,f.warehouse_id,f.quantity_milli,f.kind,f.state,f.recipe_json,f.accounts_json,f.currency,f.business_date,f.cost_minor,f.reserved,f.version FROM pos_fulfillments f WHERE f.id=$1 AND f.company_id=$2 FOR UPDATE OF f")
                .bind(id).bind(company.as_str()).fetch_optional(&mut *self.connection).await?;
            let Some(r) = row else { return Ok(None) };
            let property_ids=sqlx::query_scalar::<_,String>("SELECT DISTINCT r.property_id FROM pos_lines l JOIN pos_sales s ON s.id=l.sale_id JOIN pos_registers r ON r.id=s.register_id WHERE l.fulfillment_id=$1 AND s.company_id=$2 AND r.property_id IS NOT NULL ORDER BY r.property_id")
                .bind(id).bind(company.as_str()).fetch_all(&mut *self.connection).await?;
            let creator_ids=sqlx::query_scalar::<_,String>("SELECT DISTINCT s.created_by FROM pos_lines l JOIN pos_sales s ON s.id=l.sale_id WHERE l.fulfillment_id=$1 AND s.company_id=$2 ORDER BY s.created_by")
                .bind(id).bind(company.as_str()).fetch_all(&mut *self.connection).await?;
            let starter_id=sqlx::query_scalar::<_,String>("SELECT actor_id FROM pos_audit WHERE record_id=$1 AND company_id=$2 AND operation='kitchen.start' ORDER BY created_at DESC,id DESC LIMIT 1")
                .bind(id).bind(company.as_str()).fetch_optional(&mut *self.connection).await?;
            let paid_unreturned=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM pos_lines l JOIN pos_sales s ON s.id=l.sale_id WHERE l.fulfillment_id=$1 AND s.company_id=$2 AND ((s.state='completed' AND l.returned_milli<l.quantity_milli) OR (s.state<>'completed' AND EXISTS(SELECT 1 FROM pos_payments p WHERE p.sale_id=s.id AND p.company_id=s.company_id AND p.state='succeeded' AND p.amount_minor>p.refunded_minor))))")
                .bind(id).bind(company.as_str()).fetch_one(&mut *self.connection).await?;
            Ok(Some(PosKitchenFulfillment {
                id: r.try_get("id")?,
                company_id: r.try_get("company_id")?,
                branch_id: r.try_get("branch_id")?,
                warehouse_id: r.try_get("warehouse_id")?,
                quantity_milli: r.try_get("quantity_milli")?,
                kind: r.try_get("kind")?,
                state: r.try_get("state")?,
                recipe_json: r.try_get("recipe_json")?,
                accounts_json: r.try_get("accounts_json")?,
                currency: r.try_get("currency")?,
                business_date: r.try_get("business_date")?,
                cost_minor: r.try_get("cost_minor")?,
                reserved: r.try_get("reserved")?,
                version: r.try_get("version")?,
                property_ids,
                creator_ids,
                starter_id,
                paid_unreturned,
            }))
        })
    }
    fn fulfillment_reservations<'a>(
        &'a mut self,
        id: &'a str,
    ) -> Fut<'a, Vec<PosFulfillmentReservation>> {
        Box::pin(async move {
            self.ready().await?;
            let rows=sqlx::query("SELECT warehouse_id,product_id,quantity_milli FROM pos_reservations WHERE fulfillment_id=$1 ORDER BY product_id FOR UPDATE").bind(id).fetch_all(&mut *self.connection).await?;
            rows.into_iter()
                .map(|r| {
                    Ok(PosFulfillmentReservation {
                        warehouse_id: r.try_get("warehouse_id")?,
                        product_id: r.try_get("product_id")?,
                        quantity_milli: r.try_get("quantity_milli")?,
                    })
                })
                .collect()
        })
    }
    fn transition_kitchen<'a>(
        &'a mut self,
        f: &'a PosKitchenFulfillment,
        state: &'a str,
        cost: i64,
        reserved: bool,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query("UPDATE pos_fulfillments SET state=$1,cost_minor=$2,reserved=$3,version=version+1 WHERE id=$4 AND company_id=$5 AND branch_id=$6 AND version=$7 AND state=$8")
                .bind(state).bind(cost).bind(reserved).bind(&f.id).bind(&f.company_id).bind(&f.branch_id).bind(f.version).bind(&f.state).execute(&mut *self.connection).await?.rows_affected()==1)
        })
    }
    fn insert_kitchen_stock_move<'a>(
        &'a mut self,
        id: &'a str,
        f: &'a PosKitchenFulfillment,
        part: &'a PosConsumptionPart,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("INSERT INTO pos_stock_moves(id,company_id,warehouse_id,product_id,fulfillment_id,source_id,source_number,kind,quantity_milli,value_minor,movement_date,created_at) VALUES($1,$2,$3,$4,$5,$5,$6,'kitchen',$7,$8,$9,$10)")
                .bind(id).bind(&f.company_id).bind(&part.warehouse_id).bind(&part.product_id).bind(&f.id).bind(format!("POS-{}",f.id)).bind(-part.quantity_milli).bind(-part.expected_value_minor).bind(&f.business_date).bind(now.get()).execute(&mut *self.connection).await?;
            Ok(())
        })
    }
    fn digest<'a>(&'a mut self, value: &'a str) -> Fut<'a, String> {
        Box::pin(async move {
            self.ready().await?;
            Ok(
                sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
                    .bind(value)
                    .fetch_one(&mut *self.connection)
                    .await?,
            )
        })
    }
    fn receipt<'a>(&'a mut self, key: &'a str) -> Fut<'a, Option<PosReceipt>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query("SELECT request_hash,result_json FROM pos_receipts WHERE id=$1")
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.map(|row| {
                Ok::<_, Error>(PosReceipt {
                    request_hash: row.try_get("request_hash")?,
                    result_json: row.try_get("result_json")?,
                })
            })
            .transpose()
        })
    }
    fn insert_receipt<'a>(
        &'a mut self,
        key: &'a str,
        company: &'a CompanyId,
        request_hash: &'a str,
        result_json: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "INSERT INTO pos_receipts(id,company_id,request_hash,result_json,created_at) \
                 VALUES($1,$2,$3,$4,$5) ON CONFLICT(id) DO NOTHING",
            )
            .bind(key)
            .bind(company.as_str())
            .bind(request_hash)
            .bind(result_json)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }
    fn audit<'a>(
        &'a mut self,
        actor: &'a PosActor,
        operation: &'a str,
        record_id: &'a str,
        input: &'a str,
        result: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let details = serde_json::json!({
                "input": serde_json::from_str::<serde_json::Value>(input).unwrap_or(serde_json::Value::Null),
                "result": serde_json::from_str::<serde_json::Value>(result).unwrap_or(serde_json::Value::Null),
                "assignmentId": actor.assignment_id.as_str(),
            })
            .to_string();
            sqlx::query(
                "INSERT INTO pos_audit(id,company_id,branch_id,actor_id,operation,record_id,details_json,created_at) \
                 VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(actor.company_id.as_str())
            .bind(actor.branch_id.as_ref().map(|value| value.as_str()))
            .bind(actor.user_id.as_str())
            .bind(operation)
            .bind(record_id)
            .bind(details)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn new_id(&mut self) -> Fut<'_, String> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar("SELECT gen_random_uuid()::text")
                .fetch_one(&mut *self.connection)
                .await?)
        })
    }
    fn business_date<'a>(
        &'a mut self,
        company: &'a CompanyId,
        now: TimestampMillis,
    ) -> Fut<'a, String> {
        Box::pin(async move {
            self.ready().await?;
            crate::adapters::read::company_business_date(self.connection, company, now).await
        })
    }
    fn business_local_time<'a>(
        &'a mut self,
        company: &'a CompanyId,
        now: TimestampMillis,
    ) -> Fut<'a, crate::domain::schedule::PosMenuLocalTime> {
        Box::pin(async move {
            self.ready().await?;
            let row:Option<(i32,i32)>=sqlx::query_as("SELECT (extract(isodow FROM company_clock.stamp)::int-1),(extract(hour FROM company_clock.stamp)::int*60+extract(minute FROM company_clock.stamp)::int) FROM pos_settings s JOIN pg_timezone_names z ON z.name=s.timezone CROSS JOIN LATERAL(SELECT to_timestamp($2::bigint::double precision/1000.0) AT TIME ZONE z.name stamp) company_clock WHERE s.company_id=$1")
                .bind(company.as_str()).bind(now.get()).fetch_optional(&mut *self.connection).await?;
            let (weekday, minute) = row.ok_or_else(|| {
                BusinessError::invalid(
                    "POS_TIMEZONE_INVALID",
                    "Choose a valid Company IANA timezone.",
                )
            })?;
            Ok(crate::domain::schedule::PosMenuLocalTime {
                weekday: crate::domain::schedule::PosMenuWeekday::from_monday_index(weekday as u8)
                    .ok_or_else(crate::domain::commands::source_invalid)?,
                minute: u16::try_from(minute)
                    .map_err(|_| crate::domain::commands::source_invalid())?,
            })
        })
    }
    fn save_schedule_profiles<'a>(
        &'a mut self,
        company: &'a CompanyId,
        input: &'a SettingsSchedulesInput,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let profiles =
                crate::domain::schedule::parse_menu_schedule_profiles(&input.profiles_json)?;
            let references:Vec<String>=sqlx::query_scalar("SELECT DISTINCT schedule_json::jsonb->>'profileId' FROM pos_catalog WHERE company_id=$1 AND schedule_json::jsonb->>'profileId' IS NOT NULL")
                .bind(company.as_str()).fetch_all(&mut *self.connection).await?;
            if references.iter().any(|id| !profiles.contains_key(id)) {
                return Err(BusinessError::invalid(
                    "POS_SCHEDULE_PROFILE_IN_USE",
                    "Keep every schedule profile used by the catalogue.",
                )
                .into());
            }
            Ok(sqlx::query("UPDATE pos_settings SET catalogue_schedules_json=$1,version=version+1 WHERE company_id=$2 AND version=$3")
                .bind(&input.profiles_json).bind(company.as_str()).bind(input.expected_version).execute(&mut *self.connection).await?.rows_affected()==1)
        })
    }
    fn save_service_policy<'a>(
        &'a mut self,
        company: &'a CompanyId,
        input: &'a SettingsServicePolicyInput,
        actor: &'a PosActor,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            input.policy.validate()?;
            let policy = serde_json::to_string(&input.policy)
                .map_err(|_| crate::domain::commands::source_invalid())?;
            Ok(sqlx::query("UPDATE pos_settings SET service_policy_json=$1,accounting_prepared_by=$2,accounting_approved_by=NULL,version=version+1 WHERE company_id=$3 AND version=$4")
                .bind(policy).bind(actor.user_id.as_str()).bind(company.as_str()).bind(input.expected_version).execute(&mut *self.connection).await?.rows_affected()==1)
        })
    }
    fn invoice_menu_lines<'a>(
        &'a mut self,
        sale_id: &'a str,
        revenue_account: &'a str,
    ) -> Fut<'a, Vec<PosInvoiceLine>> {
        Box::pin(async move {
            self.ready().await?;
            let rows:Vec<serde_json::Value>=sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT id,product_id,name,quantity_milli,price_minor,tax_bps,tax_inclusive,discount_minor,bill_discount_minor,subtotal_minor,tax_minor,modifiers_json,note FROM pos_lines WHERE sale_id=$1 ORDER BY id LIMIT 201) r").bind(sale_id).fetch_all(&mut *self.connection).await?;
            if rows.is_empty() || rows.len() > 200 {
                return Err(crate::domain::commands::source_invalid().into());
            }
            rows.into_iter()
                .map(|r| {
                    let text = |k: &str| {
                        r[k].as_str()
                            .map(str::to_owned)
                            .ok_or_else(crate::domain::commands::source_invalid)
                    };
                    let num = |k: &str| {
                        r[k].as_i64()
                            .ok_or_else(crate::domain::commands::source_invalid)
                    };
                    Ok(PosInvoiceLine {
                        source_line_id: text("id")?,
                        description: text("name")?,
                        quantity_milli: num("quantity_milli")?,
                        unit_price_minor: num("price_minor")?,
                        tax_bps: num("tax_bps")?,
                        subtotal_minor: num("subtotal_minor")?,
                        tax_minor: num("tax_minor")?,
                        account_id: revenue_account.to_owned(),
                        source_snapshot: r,
                    })
                })
                .collect()
        })
    }
    fn service_policy<'a>(&'a mut self, company: &'a CompanyId) -> Fut<'a, PosServicePolicy> {
        Box::pin(async move {
            self.ready().await?;
            let raw: Option<String> = sqlx::query_scalar(
                "SELECT service_policy_json FROM pos_settings WHERE company_id=$1",
            )
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            match raw {
                Some(raw) => Ok(PosServicePolicy::parse(&raw)?),
                None => Ok(PosServicePolicy::default()),
            }
        })
    }
    fn sale_charge<'a>(&'a mut self, sale_id: &'a str) -> Fut<'a, Option<PosSaleCharge>> {
        Box::pin(async move { self.read_charge(sale_id).await })
    }
    fn set_sale_guests<'a>(
        &'a mut self,
        input: &'a SaleGuestsInput,
        now: TimestampMillis,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let rows=sqlx::query("UPDATE pos_sales SET guests=$1 WHERE id=$2 AND version=$3 AND state IN ('open','held') AND NOT EXISTS(SELECT 1 FROM pos_payments p WHERE p.sale_id=$2 AND (p.state IN ('requested','pending','exception') OR (p.state='succeeded' AND p.amount_minor>p.refunded_minor)))")
                .bind(input.guests).bind(&input.id).bind(input.expected_version).execute(&mut *self.connection).await?.rows_affected();
            if rows != 1 {
                return Ok(false);
            }
            self.refresh_sale(&input.id, now).await
        })
    }
    fn refund_charge_basis<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> Fut<'a, Option<PosRefundChargeBasis>> {
        Box::pin(async move {
            let Some(charge) = self.read_charge(sale_id).await? else {
                return Ok(None);
            };
            let original: i64 = sqlx::query_scalar(
                "SELECT COALESCE(SUM(subtotal_minor),0)::bigint FROM pos_lines WHERE sale_id=$1",
            )
            .bind(sale_id)
            .fetch_one(&mut *self.connection)
            .await?;
            let (reserved,subtotal,tax):(i64,i64,i64)=sqlx::query_as("SELECT COALESCE(SUM(r.amount_minor-r.tax_minor-COALESCE(c.subtotal_minor,0)),0)::bigint,COALESCE(SUM(c.subtotal_minor),0)::bigint,COALESCE(SUM(c.tax_minor),0)::bigint FROM pos_refunds r LEFT JOIN pos_refund_charges c ON c.refund_id=r.id WHERE r.sale_id=$1 AND r.kind='sale' AND r.state NOT IN ('rejected','cancelled')")
                .bind(sale_id).fetch_one(&mut *self.connection).await?;
            Ok(Some(PosRefundChargeBasis {
                charge,
                original_menu_minor: original,
                reserved_menu_minor: reserved,
                reserved_charge_subtotal_minor: subtotal,
                reserved_charge_tax_minor: tax,
            }))
        })
    }
    fn save_refund_charge<'a>(
        &'a mut self,
        refund_id: &'a str,
        sale_id: &'a str,
        amounts: &'a PosServiceChargeAmounts,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            if amounts.total_minor == 0 {
                return Ok(());
            }
            self.ready().await?;
            let rows=sqlx::query("INSERT INTO pos_refund_charges(refund_id,sale_id,company_id,subtotal_minor,tax_minor,revenue_account_id,created_at) SELECT $1,c.sale_id,c.company_id,$2,$3,c.revenue_account_id,$4 FROM pos_sale_charges c JOIN pos_refunds r ON r.id=$1 AND r.sale_id=c.sale_id AND r.company_id=c.company_id WHERE c.sale_id=$5 AND c.revenue_account_id IS NOT NULL")
                .bind(refund_id).bind(amounts.subtotal_minor).bind(amounts.tax_minor).bind(now.get()).bind(sale_id).execute(&mut *self.connection).await?.rows_affected();
            if rows != 1 {
                return Err(crate::domain::commands::source_invalid().into());
            }
            Ok(())
        })
    }
    fn refund_charge<'a>(
        &'a mut self,
        refund_id: &'a str,
    ) -> Fut<'a, Option<(PosServiceChargeAmounts, String)>> {
        Box::pin(async move {
            self.ready().await?;
            let row=sqlx::query("SELECT subtotal_minor,tax_minor,revenue_account_id FROM pos_refund_charges WHERE refund_id=$1").bind(refund_id).fetch_optional(&mut *self.connection).await?;
            row.map(|r| {
                let subtotal: i64 = r.try_get("subtotal_minor")?;
                let tax: i64 = r.try_get("tax_minor")?;
                Ok((
                    PosServiceChargeAmounts {
                        base_minor: 0,
                        subtotal_minor: subtotal,
                        tax_minor: tax,
                        total_minor: subtotal + tax,
                    },
                    r.try_get("revenue_account_id")?,
                ))
            })
            .transpose()
        })
    }
    fn same_person<'a>(
        &'a mut self,
        company: &'a CompanyId,
        left: &'a str,
        right: &'a str,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            Ok(
                sqlx::query_scalar("SELECT COALESCE(iam_same_person($1,$2,$3),false)")
                    .bind(left)
                    .bind(right)
                    .bind(company.as_str())
                    .fetch_one(&mut *self.connection)
                    .await?,
            )
        })
    }

    fn queue_sale_document<'a>(
        &'a mut self,
        request: &'a crate::domain::commands::PosSaleDocumentRequest,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            if !self.sale_documents.is_empty() {
                return Err(BusinessError::invalid(
                    "POS_RECEIPT_CAPTURE_INVALID",
                    "One completed sale document is required.",
                )
                .into());
            }
            self.sale_documents.push(request.clone());
            Ok(())
        })
    }
    fn settings<'a>(&'a mut self, company: &'a CompanyId) -> Fut<'a, Option<PosSettings>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT enabled,currency,cashier_discount_bps,accounts_json,accounting_approved_by,accounting_prepared_by,catalogue_schedules_json,version \
                 FROM pos_settings WHERE company_id=$1",
            )
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosSettings {
                    catalogue_schedules_json: row.try_get("catalogue_schedules_json")?,
                    enabled: row.try_get("enabled")?,
                    currency: row.try_get("currency")?,
                    cashier_discount_bps: row.try_get("cashier_discount_bps")?,
                    accounts_json: row.try_get("accounts_json")?,
                    accounting_approved_by: row.try_get("accounting_approved_by")?,
                    accounting_prepared_by: row.try_get("accounting_prepared_by")?,
                    version: row.try_get("version")?,
                })
            })
            .transpose()
        })
    }
    fn save_catalog<'a>(
        &'a mut self,
        actor: &'a PosActor,
        input: &'a CatalogSaveInput,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let previous: Option<(String, i64)> = sqlx::query_as(
                "SELECT company_id,version FROM pos_catalog WHERE product_id=$1 FOR UPDATE",
            )
            .bind(&input.product_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            if previous
                .as_ref()
                .is_some_and(|(company, _)| company != actor.company_id.as_str())
            {
                return Err(crate::domain::commands::not_found().into());
            }
            if previous.as_ref().map_or(0, |(_, version)| *version) != input.expected_version {
                return Ok(false);
            }
            let register_ids = match &input.register_ids {
                Some(ids) => Some(ids.clone()),
                None if previous.is_none() => Some(sqlx::query_scalar::<_, String>("SELECT id FROM pos_registers WHERE company_id=$1 AND ($2<>'recipe' OR mode='restaurant') ORDER BY id FOR SHARE")
                    .bind(actor.company_id.as_str()).bind(&input.kind).fetch_all(&mut *self.connection).await?),
                None => None,
            };
            let ids_to_validate = match &register_ids {
                Some(ids) => ids.clone(),
                None => sqlx::query_scalar::<_, String>("SELECT register_id FROM pos_register_catalog WHERE product_id=$1 ORDER BY register_id FOR SHARE")
                    .bind(&input.product_id).fetch_all(&mut *self.connection).await?,
            };
            let ids = &ids_to_validate;
            let registers: Vec<(String, String)> = sqlx::query_as(
                "SELECT id,mode FROM pos_registers WHERE company_id=$1 AND id=ANY($2) FOR SHARE",
            )
            .bind(actor.company_id.as_str())
            .bind(ids)
            .fetch_all(&mut *self.connection)
            .await?;
            if registers.len() != ids.len() {
                return Err(BusinessError::invalid(
                    "POS_REGISTER_INVALID",
                    "Choose registers in this Company.",
                )
                .into());
            }
            if input.kind == "recipe" && registers.iter().any(|(_, mode)| mode != "restaurant") {
                return Err(BusinessError::invalid(
                    "POS_RESTAURANT_REQUIRED",
                    "Recipe menus require restaurant registers.",
                )
                .into());
            }
            let barcode = if input.barcode.is_empty() {
                None
            } else {
                Some(input.barcode.as_str())
            };
            if previous.is_none() {
                sqlx::query("INSERT INTO pos_catalog(product_id,company_id,barcode,category,kind,station,recipe_json,modifiers_json,tax_inclusive,enabled,schedule_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,COALESCE($11,'{}'))")
                    .bind(&input.product_id).bind(actor.company_id.as_str()).bind(barcode).bind(&input.category).bind(&input.kind).bind(&input.station).bind(&input.recipe_json).bind(&input.modifiers_json).bind(input.tax_inclusive).bind(input.enabled).bind(input.schedule_json.as_deref())
                    .execute(&mut *self.connection).await?;
            } else {
                let changed = sqlx::query("UPDATE pos_catalog SET barcode=$3,category=$4,kind=$5,station=$6,recipe_json=$7,modifiers_json=$8,tax_inclusive=$9,enabled=$10,image_id=CASE WHEN $11 THEN NULL ELSE image_id END,schedule_json=COALESCE($13,schedule_json),version=version+1 WHERE product_id=$1 AND company_id=$2 AND version=$12")
                    .bind(&input.product_id).bind(actor.company_id.as_str()).bind(barcode).bind(&input.category).bind(&input.kind).bind(&input.station).bind(&input.recipe_json).bind(&input.modifiers_json).bind(input.tax_inclusive).bind(input.enabled).bind(input.image_specified).bind(input.expected_version).bind(input.schedule_json.as_deref())
                    .execute(&mut *self.connection).await?.rows_affected();
                if changed != 1 {
                    return Ok(false);
                }
            }
            if let Some(ids) = register_ids {
                sqlx::query("DELETE FROM pos_register_catalog WHERE product_id=$1 AND NOT(register_id=ANY($2))")
                    .bind(&input.product_id)
                    .bind(&ids)
                    .execute(&mut *self.connection)
                    .await?;
                for id in ids {
                    sqlx::query(
                        "INSERT INTO pos_register_catalog(register_id,product_id) VALUES($1,$2) ON CONFLICT(register_id,product_id) DO NOTHING",
                    )
                    .bind(id)
                    .bind(&input.product_id)
                    .execute(&mut *self.connection)
                    .await?;
                }
            }
            Ok(true)
        })
    }
    fn catalog_image_version<'a>(
        &'a mut self,
        company: &'a CompanyId,
        product_id: &'a str,
    ) -> Fut<'a, Option<i64>> {
        Box::pin(async move {
            self.ready().await?;
            // core_readposcatalog1lock_549 (owner_writes.rs).
            Ok(sqlx::query_scalar::<_, i64>(
                "SELECT version FROM pos_catalog WHERE product_id=$1 AND company_id=$2 FOR UPDATE",
            )
            .bind(product_id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?)
        })
    }
    fn catalog_in_branch<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch_id: &'a str,
        product_id: &'a str,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            // core_readposregistercatalog_524 (owner_writes.rs).
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM pos_register_catalog rc JOIN pos_registers r ON r.id=rc.register_id WHERE rc.product_id=$1 AND r.branch_id=$2 AND r.company_id=$3)",
            )
            .bind(product_id)
            .bind(branch_id)
            .bind(company.as_str())
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn require_catalog_image_source<'a>(
        &'a mut self,
        actor: &'a PosActor,
        product_id: &'a str,
        image_id: &'a str,
        _command_key: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // PG form of PRODUCT_IMAGE_SOURCE_LOCK
            // (read_tail_r34_reads.rs, kind pos_lock_product_image_source).
            // The files draft-bind step (pos-image-source.ts:72-78) has no
            // Rust port in this crate yet, so draft sets fail closed with
            // the TS bound-state error until composition binds it.
            let row: Option<(String, String)> = sqlx::query_as(
                "SELECT set_row.state,link.state FROM pos_product_images image \
                 JOIN attachments source ON source.id=image.attachment_source_id AND source.company_id=image.company_id \
                 AND source.owner_type='product' AND source.owner_id=image.product_id AND source.source_state='available' \
                 AND source.checksum_sha256=image.sha256 AND source.object_key=image.object_key \
                 JOIN attachment_links link ON link.id=image.attachment_link_id AND link.attachment_id=source.id \
                 JOIN attachment_sets set_row ON set_row.id=image.attachment_set_id AND link.set_id=set_row.id \
                 AND set_row.company_id=image.company_id AND set_row.target_type='product' AND set_row.target_id=image.product_id \
                 AND set_row.purpose_key='product_image' AND set_row.component_kind='record' \
                 WHERE image.id=$1 AND image.company_id=$2 AND image.product_id=$3 \
                 FOR SHARE OF image,source,link,set_row",
            )
            .bind(image_id)
            .bind(actor.company_id.as_str())
            .bind(product_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            match row {
                Some((set_state, link_state)) if set_state == "bound" && link_state == "bound" => {
                    Ok(())
                }
                Some(_) => Err(image_unavailable(
                    "Product image has no current bound File Source.",
                )
                .into()),
                None => Err(image_unavailable(
                    "Product image is unavailable until its File Source passes scanning.",
                )
                .into()),
            }
        })
    }
    fn set_catalog_image<'a>(
        &'a mut self,
        company: &'a CompanyId,
        product_id: &'a str,
        image_id: &'a str,
        expected_version: i64,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            // core_writeposcatalog1_271 plus the company/version guard the
            // application branch read above (same pattern as save_catalog).
            let changed = sqlx::query(
                "UPDATE pos_catalog SET image_id=$1,version=version+1 WHERE product_id=$2 AND company_id=$3 AND version=$4",
            )
            .bind(image_id)
            .bind(product_id)
            .bind(company.as_str())
            .bind(expected_version)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }
    fn pos_customer_duplicate_name<'a>(
        &'a mut self,
        company: &'a CompanyId,
        name: &'a str,
        phone_digits: &'a str,
        email: &'a str,
    ) -> Fut<'a, Option<String>> {
        Box::pin(async move {
            self.ready().await?;
            if self.legacy_finance() {
            // finance_rd_pos_customer_by_contact ($n form).
            Ok(sqlx::query_scalar::<_, String>(
                "SELECT name FROM finance_parties WHERE company_id=$1 AND kind='customer' AND status='active' \
                 AND (lower(trim(name))=lower($2) OR ($3<>'' AND regexp_replace(COALESCE(phone,''),'[^0-9]','','g')=$4) \
                 OR ($5<>'' AND lower(notification_email)=lower($6))) LIMIT 1",
            )
            .bind(company.as_str())
            .bind(name)
            .bind(phone_digits)
            .bind(phone_digits)
            .bind(email)
            .bind(email)
            .fetch_optional(&mut *self.connection)
            .await?)
            } else {
                match &self.finance_source {
                    FinanceSource::Supplied(facts) => Ok(supplied_duplicate_party(
                        facts,
                        company.as_str(),
                        name,
                        phone_digits,
                        email,
                    )
                    .map(|party| party.name.clone())),
                    _ => Err(split_finance_required()),
                }
            }
        })
    }
    fn insert_pos_customer<'a>(
        &'a mut self,
        customer_id: &'a str,
        company: &'a CompanyId,
        code: &'a str,
        name: &'a str,
        currency: &'a str,
        phone: Option<&'a str>,
        email: Option<&'a str>,
        address_json: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            if self.legacy_finance() {
            // finance_pos_party ($n form).
            sqlx::query(
                "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,phone,notification_email,address_json,created_at,updated_at) \
                 VALUES($1,$2,'customer',$3,$4,$5,'active',$6,$7,$8::jsonb,$9,$10)",
            )
            .bind(customer_id)
            .bind(company.as_str())
            .bind(code)
            .bind(name)
            .bind(currency)
            .bind(phone)
            .bind(email)
            .bind(address_json)
            .bind(now.get())
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
            } else if self.supplied_finance() {
                self.finance_writes.push(FinanceWrite::Customer {
                    customer_id: customer_id.to_owned(),
                    company: company.clone(),
                    code: code.to_owned(),
                    name: name.to_owned(),
                    currency: currency.to_owned(),
                    phone: phone.map(str::to_owned),
                    email: email.map(str::to_owned),
                    address_json: address_json.to_owned(),
                    now,
                });
                Ok(())
            } else {
                Err(split_finance_required())
            }
        })
    }
    fn bootstrap_company_exists<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            // org_lock_pos_company.
            Ok(sqlx::query_scalar::<_, String>(
                "SELECT id FROM organization_nodes WHERE id=$1 AND kind='company' FOR UPDATE",
            )
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?
            .is_some())
        })
    }
    fn bootstrap_settings_exists<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            // core_readpossettings2lock_546.
            Ok(sqlx::query_scalar::<_, String>(
                "SELECT company_id FROM pos_settings WHERE company_id=$1 FOR UPDATE",
            )
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?
            .is_some())
        })
    }
    fn bootstrap_registers<'a>(
        &'a mut self,
        company: &'a CompanyId,
        mode: &'a str,
    ) -> Fut<'a, Vec<PosRegister>> {
        Box::pin(async move {
            self.ready().await?;
            // core_readposregisters1lock_547.
            let rows = sqlx::query(
                "SELECT id,company_id,branch_id,warehouse_id,name,mode,active,property_id \
                 FROM pos_registers WHERE company_id=$1 AND mode=$2 ORDER BY name,id FOR UPDATE",
            )
            .bind(company.as_str())
            .bind(mode)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.into_iter()
                .map(|row| {
                    Ok::<_, Error>(PosRegister {
                        id: row.try_get("id")?,
                        company_id: row.try_get("company_id")?,
                        branch_id: row.try_get("branch_id")?,
                        warehouse_id: row.try_get("warehouse_id")?,
                        name: row.try_get("name")?,
                        mode: row.try_get("mode")?,
                        active: row.try_get("active")?,
                        property_id: row.try_get("property_id")?,
                    })
                })
                .collect()
        })
    }
    fn bootstrap_commerce_settings<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> Fut<'a, Option<PosBootstrapCommerceSettings>> {
        Box::pin(async move {
            self.ready().await?;
            // commerce_lock_settings_row_update.
            let row = sqlx::query(
                "SELECT chart_id,currency,cash_account_id,receivable_account_id,revenue_account_id,output_tax_account_id,inventory_account_id,cogs_account_id \
                 FROM commerce_settings WHERE company_id=$1 FOR UPDATE",
            )
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosBootstrapCommerceSettings {
                    chart_id: row.try_get("chart_id")?,
                    currency: row.try_get("currency")?,
                    cash_account_id: row.try_get("cash_account_id")?,
                    receivable_account_id: row.try_get("receivable_account_id")?,
                    revenue_account_id: row.try_get("revenue_account_id")?,
                    output_tax_account_id: row.try_get("output_tax_account_id")?,
                    inventory_account_id: row.try_get("inventory_account_id")?,
                    cogs_account_id: row.try_get("cogs_account_id")?,
                })
            })
            .transpose()
        })
    }
    fn bootstrap_chart_currency<'a>(
        &'a mut self,
        chart_id: &'a str,
        company: &'a CompanyId,
    ) -> Fut<'a, Option<String>> {
        Box::pin(async move {
            self.ready().await?;
            if self.legacy_finance() {
            // finance_lock_charts_base_rows.
            Ok(sqlx::query_scalar::<_, String>(
                "SELECT base_currency FROM finance_charts WHERE id=$1 AND company_id=$2 AND status='active' FOR SHARE",
            )
            .bind(chart_id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?)
            } else {
                match &self.finance_source {
                    FinanceSource::Supplied(facts) => Ok(facts
                        .charts
                        .iter()
                        .find(|chart| {
                            chart.id == chart_id
                                && chart.company_id == company.as_str()
                                && chart.status == "active"
                        })
                        .map(|chart| chart.base_currency.clone())),
                    _ => Err(split_finance_required()),
                }
            }
        })
    }
    fn bootstrap_account_exists<'a>(
        &'a mut self,
        account_id: &'a str,
        company: &'a CompanyId,
        chart_id: &'a str,
        category: &'a str,
        currency: &'a str,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            if self.legacy_finance() {
            // finance_lock_pos_account_by_id_rows.
            Ok(sqlx::query_scalar::<_, String>(
                "SELECT id FROM finance_accounts WHERE id=$1 AND company_id=$2 AND chart_id=$3 AND category=$4 \
                 AND status='active' AND (currency IS NULL OR currency=$5) FOR SHARE",
            )
            .bind(account_id)
            .bind(company.as_str())
            .bind(chart_id)
            .bind(category)
            .bind(currency)
            .fetch_optional(&mut *self.connection)
            .await?
            .is_some())
            } else {
                match &self.finance_source {
                    FinanceSource::Supplied(facts) => Ok(facts.accounts.iter().any(|account| {
                        account.id == account_id
                            && account.company_id == company.as_str()
                            && account.chart_id == chart_id
                            && account.category == category
                            && account.status == "active"
                            && account
                                .currency
                                .as_deref()
                                .map_or(true, |stored| stored == currency)
                    })),
                    _ => Err(split_finance_required()),
                }
            }
        })
    }
    fn bootstrap_warehouse_in_branch<'a>(
        &'a mut self,
        warehouse_id: &'a str,
        company: &'a CompanyId,
        branch_id: &'a str,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            // commerce_lock_warehouse_active_share.
            Ok(sqlx::query_scalar::<_, String>(
                "SELECT id FROM commerce_warehouses WHERE id=$1 AND company_id=$2 AND branch_id=$3 AND status='active' FOR SHARE",
            )
            .bind(warehouse_id)
            .bind(company.as_str())
            .bind(branch_id)
            .fetch_optional(&mut *self.connection)
            .await?
            .is_some())
        })
    }
    fn bootstrap_warehouses<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> Fut<'a, Vec<PosBootstrapWarehouse>> {
        Box::pin(async move {
            self.ready().await?;
            // commerce_lock_warehouses_active_share.
            let rows: Vec<(String, String)> = sqlx::query_as(
                "SELECT id,branch_id FROM commerce_warehouses WHERE company_id=$1 AND status='active' ORDER BY name,id FOR SHARE",
            )
            .bind(company.as_str())
            .fetch_all(&mut *self.connection)
            .await?;
            Ok(rows
                .into_iter()
                .map(|(id, branch_id)| PosBootstrapWarehouse { id, branch_id })
                .collect())
        })
    }
    fn bootstrap_bank_accounts<'a>(
        &'a mut self,
        company: &'a CompanyId,
        chart_id: &'a str,
        currency: &'a str,
    ) -> Fut<'a, Vec<String>> {
        Box::pin(async move {
            self.ready().await?;
            if self.legacy_finance() {
            // finance_lock_pos_bank_accounts_rowu.
            Ok(sqlx::query_scalar::<_, String>(
                "SELECT id FROM finance_accounts WHERE company_id=$1 AND chart_id=$2 AND category='asset' \
                 AND control_kind='bank' AND status='active' AND (currency IS NULL OR currency=$3) ORDER BY code,id FOR UPDATE",
            )
            .bind(company.as_str())
            .bind(chart_id)
            .bind(currency)
            .fetch_all(&mut *self.connection)
            .await?)
            } else {
                match &self.finance_source {
                    FinanceSource::Supplied(facts) => {
                        let mut accounts: Vec<&FinanceAccount> = facts
                            .accounts
                            .iter()
                            .filter(|account| {
                                account.company_id == company.as_str()
                                    && account.chart_id == chart_id
                                    && account.category == "asset"
                                    && account.control_kind == "bank"
                                    && account.status == "active"
                                    && account
                                        .currency
                                        .as_deref()
                                        .map_or(true, |stored| stored == currency)
                            })
                            .collect();
                        accounts.sort_by(|left, right| {
                            (left.code.as_str(), left.id.as_str())
                                .cmp(&(right.code.as_str(), right.id.as_str()))
                        });
                        Ok(accounts
                            .into_iter()
                            .map(|account| account.id.clone())
                            .collect())
                    }
                    _ => Err(split_finance_required()),
                }
            }
        })
    }
    fn bootstrap_account_code_exists<'a>(
        &'a mut self,
        chart_id: &'a str,
        code: &'a str,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            if self.legacy_finance() {
            // finance_rd_pos_account_id_by_chart_code.
            Ok(sqlx::query_scalar::<_, String>(
                "SELECT id FROM finance_accounts WHERE chart_id=$1 AND code=$2",
            )
            .bind(chart_id)
            .bind(code)
            .fetch_optional(&mut *self.connection)
            .await?
            .is_some())
            } else {
                match &self.finance_source {
                    FinanceSource::Supplied(facts) => Ok(facts
                        .accounts
                        .iter()
                        .any(|account| account.chart_id == chart_id && account.code == code)),
                    _ => Err(split_finance_required()),
                }
            }
        })
    }
    fn insert_bootstrap_account<'a>(
        &'a mut self,
        account_id: &'a str,
        chart_id: &'a str,
        company: &'a CompanyId,
        code: &'a str,
        name: &'a str,
        category: &'a str,
        currency: Option<&'a str>,
        is_control: bool,
        control_kind: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            if self.legacy_finance() {
            // pos_account_insert ($n form).
            sqlx::query(
                "INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,control_kind,created_at,updated_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
            )
            .bind(account_id)
            .bind(chart_id)
            .bind(company.as_str())
            .bind(code)
            .bind(name)
            .bind(category)
            .bind(currency)
            .bind(i64::from(is_control))
            .bind(control_kind)
            .bind(now.get())
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
            } else if self.supplied_finance() {
                self.finance_writes.push(FinanceWrite::BootstrapAccount {
                    account_id: account_id.to_owned(),
                    chart_id: chart_id.to_owned(),
                    company: company.clone(),
                    code: code.to_owned(),
                    name: name.to_owned(),
                    category: category.to_owned(),
                    currency: currency.map(str::to_owned),
                    is_control,
                    control_kind: control_kind.to_owned(),
                    now,
                });
                Ok(())
            } else {
                Err(split_finance_required())
            }
        })
    }
    fn bootstrap_register_name_exists<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch_id: &'a str,
        name: &'a str,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            // pos_core_register_by_name.
            Ok(sqlx::query_scalar::<_, String>(
                "SELECT id FROM pos_registers WHERE company_id=$1 AND branch_id=$2 AND name=$3",
            )
            .bind(company.as_str())
            .bind(branch_id)
            .bind(name)
            .fetch_optional(&mut *self.connection)
            .await?
            .is_some())
        })
    }
    fn insert_bootstrap_settings<'a>(
        &'a mut self,
        company: &'a CompanyId,
        currency: &'a str,
        accounts_json: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // core_writepossettings1_198.
            sqlx::query(
                "INSERT INTO pos_settings(company_id,enabled,currency,timezone,accounts_json,cashier_discount_bps) VALUES($1,true,$2,'Asia/Bangkok',$3,0)",
            )
            .bind(company.as_str())
            .bind(currency)
            .bind(accounts_json)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn insert_bootstrap_register<'a>(
        &'a mut self,
        register_id: &'a str,
        company: &'a CompanyId,
        branch_id: &'a str,
        warehouse_id: &'a str,
        name: &'a str,
        mode: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // core_writeposregisters1_206.
            sqlx::query(
                "INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode,active) VALUES($1,$2,$3,$4,$5,$6,true)",
            )
            .bind(register_id)
            .bind(company.as_str())
            .bind(branch_id)
            .bind(warehouse_id)
            .bind(name)
            .bind(mode)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn prepare_bootstrap_accounting<'a>(
        &'a mut self,
        company: &'a CompanyId,
        accounts_json: &'a str,
        prepared_by: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // core_prepareaccounting_43.
            sqlx::query(
                "UPDATE pos_settings SET accounts_json=$1,accounting_prepared_by=$2,accounting_approved_by=NULL WHERE company_id=$3",
            )
            .bind(accounts_json)
            .bind(prepared_by)
            .bind(company.as_str())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn save_register<'a>(
        &'a mut self,
        actor: &'a PosActor,
        input: &'a RegisterSaveInput,
        id: &'a str,
        branch: &'a str,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let changed = if input.id.is_some() {
                sqlx::query("UPDATE pos_registers SET warehouse_id=$2,branch_id=$3,name=$4,mode=$5,active=$6,version=version+1 WHERE id=$1 AND company_id=$7 AND version=$8")
                    .bind(id).bind(&input.warehouse_id).bind(branch).bind(&input.name).bind(&input.mode).bind(input.active).bind(actor.company_id.as_str()).bind(input.expected_version)
                    .execute(&mut *self.connection).await?.rows_affected()
            } else {
                sqlx::query("INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode,active) VALUES($1,$2,$3,$4,$5,$6,$7)")
                    .bind(id).bind(actor.company_id.as_str()).bind(branch).bind(&input.warehouse_id).bind(&input.name).bind(&input.mode).bind(input.active)
                    .execute(&mut *self.connection).await?.rows_affected()
            };
            Ok(changed == 1)
        })
    }
    fn save_settings<'a>(
        &'a mut self,
        actor: &'a PosActor,
        input: &'a SettingsSaveInput,
        enabled: bool,
        cashier_discount_bps: i64,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let valid_timezone: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_timezone_names WHERE name=$1)")
                    .bind(&input.timezone)
                    .fetch_one(&mut *self.connection)
                    .await?;
            if !valid_timezone {
                return Err(BusinessError::invalid(
                    "POS_TIMEZONE_INVALID",
                    "Choose a valid IANA timezone.",
                )
                .into());
            }
            let open_shift: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM pos_settings s WHERE s.company_id=$1 AND (s.timezone<>$2 OR s.currency<>$3) AND EXISTS(SELECT 1 FROM pos_shifts sh WHERE sh.company_id=s.company_id AND sh.state='open'))",
            ).bind(actor.company_id.as_str()).bind(&input.timezone).bind(&input.currency)
                .fetch_one(&mut *self.connection).await?;
            if open_shift {
                return Err(BusinessError::invalid(
                    "POS_REGISTER_OPEN",
                    "Close cash sessions before changing the business timezone or currency.",
                )
                .into());
            }
            let changed = sqlx::query(
                "INSERT INTO pos_settings(company_id,enabled,currency,timezone,accounts_json,cashier_discount_bps,accounting_prepared_by,accounting_approved_by) VALUES($1,$2,$3,$4,$5,$6,$7,NULL) ON CONFLICT(company_id) DO UPDATE SET enabled=EXCLUDED.enabled,currency=EXCLUDED.currency,timezone=EXCLUDED.timezone,accounts_json=EXCLUDED.accounts_json,cashier_discount_bps=EXCLUDED.cashier_discount_bps,accounting_prepared_by=EXCLUDED.accounting_prepared_by,accounting_approved_by=NULL,version=pos_settings.version+1 WHERE pos_settings.version=$8",
            ).bind(actor.company_id.as_str()).bind(enabled).bind(&input.currency)
                .bind(&input.timezone).bind(&input.accounts_json).bind(cashier_discount_bps)
                .bind(actor.user_id.as_str()).bind(input.expected_version)
                .execute(&mut *self.connection).await?.rows_affected();
            Ok(changed == 1)
        })
    }
    fn save_operational_settings<'a>(
        &'a mut self,
        company: &'a CompanyId,
        expected_version: i64,
        enabled: bool,
        cashier_discount_bps: i64,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "UPDATE pos_settings SET enabled=$2,cashier_discount_bps=$3,version=version+1 \
                 WHERE company_id=$1 AND version=$4",
            )
            .bind(company.as_str())
            .bind(enabled)
            .bind(cashier_discount_bps)
            .bind(expected_version)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }
    fn approve_accounting<'a>(
        &'a mut self,
        company: &'a CompanyId,
        approved_by: &'a str,
        expected_version: i64,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "UPDATE pos_settings SET accounting_approved_by=$2,version=version+1 \
                 WHERE company_id=$1 AND version=$3",
            )
            .bind(company.as_str())
            .bind(approved_by)
            .bind(expected_version)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }
    fn table_name_exists<'a>(&'a mut self, register_id: &'a str, name: &'a str) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM pos_tables WHERE register_id=$1 AND name=$2)",
            )
            .bind(register_id)
            .bind(name)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn insert_table<'a>(
        &'a mut self,
        id: &'a str,
        register_id: &'a str,
        name: &'a str,
        seats: i64,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("INSERT INTO pos_tables(id,register_id,name,seats) VALUES($1,$2,$3,$4)")
                .bind(id)
                .bind(register_id)
                .bind(name)
                .bind(seats)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn approve_discount<'a>(
        &'a mut self,
        sale_id: &'a str,
        expected_version: i64,
        approved_by: &'a str,
        reason: &'a str,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "UPDATE pos_sales SET discount_approved_by=$2,discount_reason=$3,version=version+1 \
                 WHERE id=$1 AND version=$4",
            )
            .bind(sale_id)
            .bind(approved_by)
            .bind(reason)
            .bind(expected_version)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }
    fn register<'a>(
        &'a mut self,
        company: &'a CompanyId,
        register_id: &'a str,
    ) -> Fut<'a, Option<PosRegister>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT id,company_id,branch_id,warehouse_id,name,mode,active,property_id \
                 FROM pos_registers WHERE id=$1 AND company_id=$2",
            )
            .bind(register_id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosRegister {
                    id: row.try_get("id")?,
                    company_id: row.try_get("company_id")?,
                    branch_id: row.try_get("branch_id")?,
                    warehouse_id: row.try_get("warehouse_id")?,
                    name: row.try_get("name")?,
                    mode: row.try_get("mode")?,
                    active: row.try_get("active")?,
                    property_id: row.try_get("property_id")?,
                })
            })
            .transpose()
        })
    }
    fn shift<'a>(
        &'a mut self,
        company: &'a CompanyId,
        shift_id: &'a str,
    ) -> Fut<'a, Option<PosShift>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT id,register_id,company_id,branch_id,business_date,opened_by,opening_minor,state,\
                 counted_minor,expected_minor,variance_minor,closed_by,version \
                 FROM pos_shifts WHERE id=$1 AND company_id=$2 FOR UPDATE",
            )
            .bind(shift_id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosShift {
                    id: row.try_get("id")?,
                    register_id: row.try_get("register_id")?,
                    company_id: row.try_get("company_id")?,
                    branch_id: row.try_get("branch_id")?,
                    business_date: row.try_get("business_date")?,
                    opened_by: row.try_get("opened_by")?,
                    opening_minor: row.try_get("opening_minor")?,
                    state: row.try_get("state")?,
                    counted_minor: row.try_get("counted_minor")?,
                    expected_minor: row.try_get("expected_minor")?,
                    variance_minor: row.try_get("variance_minor")?,
                    closed_by: row.try_get("closed_by")?,
                    version: row.try_get("version")?,
                })
            })
            .transpose()
        })
    }
    fn shift_open_exists<'a>(&'a mut self, register_id: &'a str) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM pos_shifts WHERE register_id=$1 AND state='open')",
            )
            .bind(register_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn day_writable<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch_id: &'a str,
        business_date: &'a str,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT NOT EXISTS(SELECT 1 FROM pos_day_closes \
                 WHERE company_id=$1 AND branch_id=$2 AND business_date=$3 AND state='prepared')",
            )
            .bind(company.as_str())
            .bind(branch_id)
            .bind(business_date)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn insert_shift<'a>(
        &'a mut self,
        id: &'a str,
        register: &'a PosRegister,
        actor: &'a PosActor,
        opening_minor: i64,
        business_date: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO pos_shifts(id,register_id,company_id,branch_id,opened_by,opened_at,opening_minor,business_date) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
            )
            .bind(id)
            .bind(&register.id)
            .bind(&register.company_id)
            .bind(&register.branch_id)
            .bind(actor.user_id.as_str())
            .bind(now.get())
            .bind(opening_minor)
            .bind(business_date)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn open_sales<'a>(&'a mut self, shift_id: &'a str) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM pos_sales WHERE shift_id=$1 AND state IN ('open','held','payment_pending'))",
            )
            .bind(shift_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn unapproved_cash<'a>(&'a mut self, shift_id: &'a str) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM pos_cash_movements WHERE shift_id=$1 AND approved_by IS NULL)",
            )
            .bind(shift_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn cash_sales<'a>(&'a mut self, shift_id: &'a str) -> Fut<'a, i64> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar(
                "SELECT COALESCE(SUM(p.amount_minor),0)::bigint FROM pos_payments p \
                 JOIN pos_sales s ON s.id=p.sale_id \
                 WHERE s.shift_id=$1 AND p.method='cash' AND p.state='succeeded'",
            )
            .bind(shift_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn cash_refunds<'a>(&'a mut self, shift_id: &'a str) -> Fut<'a, i64> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar(
                "SELECT COALESCE(SUM(rp.amount_minor),0)::bigint FROM pos_refund_payments rp \
                 JOIN pos_payments p ON p.id=rp.payment_id JOIN pos_refunds r ON r.id=rp.refund_id \
                 WHERE r.payout_shift_id=$1 AND p.method='cash' AND rp.state='succeeded'",
            )
            .bind(shift_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn approved_movements<'a>(&'a mut self, shift_id: &'a str) -> Fut<'a, i64> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar(
                "SELECT COALESCE(SUM(amount_minor),0)::bigint FROM pos_cash_movements \
                 WHERE shift_id=$1 AND approved_by IS NOT NULL",
            )
            .bind(shift_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn close_shift<'a>(
        &'a mut self,
        shift_id: &'a str,
        expected_version: i64,
        counted_minor: i64,
        expected_minor: i64,
        variance_minor: i64,
        denominations: Option<&'a str>,
        actor: &'a PosActor,
        now: TimestampMillis,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "UPDATE pos_shifts SET state='closed',counted_minor=$3,expected_minor=$4,\
                 variance_minor=$5,closed_at=$6,closed_by=$7,denominations_json=($8::text)::jsonb,version=version+1 \
                 WHERE id=$1 AND version=$2 AND state='open'",
            )
            .bind(shift_id)
            .bind(expected_version)
            .bind(counted_minor)
            .bind(expected_minor)
            .bind(variance_minor)
            .bind(now.get())
            .bind(actor.user_id.as_str())
            .bind(denominations)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }
    fn cash_movement<'a>(
        &'a mut self,
        shift_id: &'a str,
        movement_id: &'a str,
    ) -> Fut<'a, Option<PosCashMovement>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT id,shift_id,amount_minor,created_by,approved_by \
                 FROM pos_cash_movements WHERE id=$1 AND shift_id=$2 FOR UPDATE",
            )
            .bind(movement_id)
            .bind(shift_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosCashMovement {
                    id: row.try_get("id")?,
                    shift_id: row.try_get("shift_id")?,
                    amount_minor: row.try_get("amount_minor")?,
                    created_by: row.try_get("created_by")?,
                    approved_by: row.try_get("approved_by")?,
                })
            })
            .transpose()
        })
    }
    fn approve_cash<'a>(
        &'a mut self,
        movement_id: &'a str,
        expected_version: i64,
        actor: &'a PosActor,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "UPDATE pos_cash_movements SET approved_by=$3 \
                 WHERE id=$1 AND approved_by IS NULL AND shift_id IN \
                 (SELECT id FROM pos_shifts WHERE id=(SELECT shift_id FROM pos_cash_movements WHERE id=$1) AND version=$2 AND state='open')",
            )
            .bind(movement_id)
            .bind(expected_version)
            .bind(actor.user_id.as_str())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }
    fn bump_shift<'a>(&'a mut self, shift_id: &'a str, expected_version: i64) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "UPDATE pos_shifts SET version=version+1 WHERE id=$1 AND version=$2 AND state='open'",
            )
            .bind(shift_id)
            .bind(expected_version)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }
    fn review_shift<'a>(
        &'a mut self,
        shift_id: &'a str,
        expected_version: i64,
        actor: &'a PosActor,
        reason: &'a str,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "UPDATE pos_shifts SET state='reviewed',reviewed_by=$3,review_reason=$4,version=version+1 \
                 WHERE id=$1 AND version=$2 AND state='closed'",
            )
            .bind(shift_id)
            .bind(expected_version)
            .bind(actor.user_id.as_str())
            .bind(reason)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }
    fn insert_posting<'a>(
        &'a mut self,
        source_key: &'a str,
        company: &'a CompanyId,
        journal_id: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO pos_postings(source_key,company_id,journal_id) VALUES($1,$2,$3) \
                 ON CONFLICT(source_key) DO NOTHING",
            )
            .bind(source_key)
            .bind(company.as_str())
            .bind(journal_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn sale<'a>(
        &'a mut self,
        company: &'a CompanyId,
        sale_id: &'a str,
    ) -> Fut<'a, Option<PosSale>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT id,company_id,branch_id,register_id,shift_id,number,party_id,issuer_json,currency,business_date,service_mode,state,\
                 subtotal_minor,tax_minor,discount_minor,total_minor,created_by,version,accounts_json,discount_approved_by,discount_requested_by,invoice_id \
                 FROM pos_sales WHERE id=$1 AND company_id=$2 FOR UPDATE",
            )
            .bind(sale_id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosSale {
                    id: row.try_get("id")?,
                    company_id: row.try_get("company_id")?,
                    branch_id: row.try_get("branch_id")?,
                    register_id: row.try_get("register_id")?,
                    shift_id: row.try_get("shift_id")?,
                    number: row.try_get("number")?,
                    party_id: row.try_get("party_id")?,
                    issuer_json: row.try_get("issuer_json")?,
                    currency: row.try_get("currency")?,
                    business_date: row.try_get("business_date")?,
                    service_mode: row.try_get("service_mode")?,
                    state: row.try_get("state")?,
                    subtotal_minor: row.try_get("subtotal_minor")?,
                    tax_minor: row.try_get("tax_minor")?,
                    discount_minor: row.try_get("discount_minor")?,
                    total_minor: row.try_get("total_minor")?,
                    created_by: row.try_get("created_by")?,
                    version: row.try_get("version")?,
                    accounts_json: row.try_get("accounts_json")?,
                    discount_approved_by: row.try_get("discount_approved_by")?,
                    discount_requested_by: row.try_get("discount_requested_by")?,
                    invoice_id: row.try_get("invoice_id")?,
                })
            })
            .transpose()
        })
    }
    fn sale_lines<'a>(&'a mut self, sale_id: &'a str) -> Fut<'a, Vec<PosLine>> {
        Box::pin(async move {
            self.ready().await?;
            let rows = sqlx::query(
                "SELECT id,sale_id,quantity_milli,subtotal_minor,tax_minor,returned_milli,price_minor \
                 FROM pos_lines WHERE sale_id=$1 ORDER BY id",
            )
            .bind(sale_id)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.into_iter()
                .map(|row| {
                    Ok(PosLine {
                        id: row.try_get("id")?,
                        sale_id: row.try_get("sale_id")?,
                        quantity_milli: row.try_get("quantity_milli")?,
                        subtotal_minor: row.try_get("subtotal_minor")?,
                        tax_minor: row.try_get("tax_minor")?,
                        returned_milli: row.try_get("returned_milli")?,
                        price_minor: row.try_get("price_minor")?,
                    })
                })
                .collect::<Result<Vec<_>, sqlx::Error>>()
                .map_err(Into::into)
        })
    }
    fn payment_started<'a>(&'a mut self, sale_id: &'a str) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM pos_payments WHERE sale_id=$1 AND \
                 (state IN ('requested','pending','exception') OR (state='succeeded' AND amount_minor>refunded_minor)))",
            )
            .bind(sale_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn set_sale_state<'a>(
        &'a mut self,
        sale_id: &'a str,
        expected_version: i64,
        state: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let totals = self.reprice_sale(sale_id, now).await?;
            Ok(sqlx::query("UPDATE pos_sales SET state=$1,subtotal_minor=$2,tax_minor=$3,discount_minor=$4,total_minor=$5,version=version+1,updated_at=$6 WHERE id=$7 AND version=$8")
                .bind(state).bind(totals.subtotal).bind(totals.tax).bind(totals.discount).bind(totals.total).bind(now.get()).bind(sale_id).bind(expected_version).execute(&mut *self.connection).await?.rows_affected()==1)
        })
    }
    fn sale_fulfillments<'a>(&'a mut self, sale_id: &'a str) -> Fut<'a, Vec<PosFulfillment>> {
        Box::pin(async move {
            self.ready().await?;
            let rows = sqlx::query(
                "SELECT f.id,f.state,f.kind FROM pos_fulfillments f \
                 WHERE f.id IN (SELECT fulfillment_id FROM pos_lines WHERE sale_id=$1) FOR UPDATE OF f",
            )
            .bind(sale_id)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.into_iter()
                .map(|row| {
                    Ok(PosFulfillment {
                        id: row.try_get("id")?,
                        state: row.try_get("state")?,
                        kind: row.try_get("kind")?,
                    })
                })
                .collect::<Result<Vec<_>, sqlx::Error>>()
                .map_err(Into::into)
        })
    }
    fn fulfillment_shared<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        sale_id: &'a str,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM pos_lines WHERE fulfillment_id=$1 AND sale_id<>$2)",
            )
            .bind(fulfillment_id)
            .bind(sale_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn cancel_fulfillment<'a>(&'a mut self, fulfillment_id: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("DELETE FROM pos_reservations WHERE fulfillment_id=$1")
                .bind(fulfillment_id)
                .execute(&mut *self.connection)
                .await?;
            sqlx::query(
                "UPDATE pos_fulfillments SET state='cancelled',reserved=false,version=version+1 WHERE id=$1",
            )
            .bind(fulfillment_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn cancel_sale<'a>(
        &'a mut self,
        sale_id: &'a str,
        expected_version: i64,
        now: TimestampMillis,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "UPDATE pos_sales SET state='cancelled',table_id=NULL,version=version+1,updated_at=$3 \
                 WHERE id=$1 AND version=$2",
            )
            .bind(sale_id)
            .bind(expected_version)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }
    fn table_exists<'a>(&'a mut self, register_id: &'a str, table_id: &'a str) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM pos_tables WHERE id=$1 AND register_id=$2)",
            )
            .bind(table_id)
            .bind(register_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn insert_sale<'a>(
        &'a mut self,
        id: &'a str,
        shift: &'a PosShift,
        register: &'a PosRegister,
        settings: &'a PosSettings,
        input: &'a SaleCreateInput,
        number: &'a str,
        issuer_json: &'a str,
        actor: &'a PosActor,
        business_date: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO pos_sales(id,company_id,branch_id,register_id,shift_id,number,currency,business_date,\
                 party_id,table_id,guests,service_mode,created_by,created_at,updated_at,accounts_json,issuer_json) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$14,$15,$16)",
            )
            .bind(id)
            .bind(&shift.company_id)
            .bind(&shift.branch_id)
            .bind(&register.id)
            .bind(&shift.id)
            .bind(number)
            .bind(&settings.currency)
            .bind(business_date)
            .bind(input.party_id.as_deref())
            .bind(input.table_id.as_deref())
            .bind(input.guests)
            .bind(&input.service_mode)
            .bind(actor.user_id.as_str())
            .bind(now.get())
            .bind(&settings.accounts_json)
            .bind(issuer_json)
            .execute(&mut *self.connection)
            .await?;
            self.insert_charge_snapshot(id, &actor.company_id, settings, input.guests, now)
                .await?;
            Ok(())
        })
    }
    fn insert_fulfillment<'a>(&'a mut self, fulfillment: &'a PosFulfillmentInsert) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO pos_fulfillments(id,company_id,branch_id,warehouse_id,product_id,quantity_milli,kind,station,note,recipe_json,accounts_json,currency,business_date,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,(extract(epoch from clock_timestamp())*1000)::bigint)",
            )
            .bind(&fulfillment.id)
            .bind(&fulfillment.company_id)
            .bind(&fulfillment.branch_id)
            .bind(&fulfillment.warehouse_id)
            .bind(&fulfillment.product_id)
            .bind(fulfillment.quantity_milli)
            .bind(&fulfillment.kind)
            .bind(&fulfillment.station)
            .bind(&fulfillment.note)
            .bind(&fulfillment.recipe_json)
            .bind(&fulfillment.accounts_json)
            .bind(&fulfillment.currency)
            .bind(&fulfillment.business_date)
            .bind(erpx_platform_shared_server::public::TimestampMillis::new(0).get())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn insert_line<'a>(&'a mut self, line: &'a PosLineInsert) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO pos_lines(id,sale_id,fulfillment_id,product_id,name,quantity_milli,price_minor,tax_bps,tax_inclusive,discount_minor,subtotal_minor,tax_minor,modifiers_json,note) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)",
            )
            .bind(&line.id)
            .bind(&line.sale_id)
            .bind(&line.fulfillment_id)
            .bind(&line.product_id)
            .bind(&line.name)
            .bind(line.quantity_milli)
            .bind(line.price_minor)
            .bind(line.tax_bps)
            .bind(line.tax_inclusive)
            .bind(line.discount_minor)
            .bind(line.subtotal_minor)
            .bind(line.tax_minor)
            .bind(&line.modifiers_json)
            .bind(&line.note)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn refresh_sale<'a>(&'a mut self, sale_id: &'a str, now: TimestampMillis) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let totals = self.reprice_sale(sale_id, now).await?;
            Ok(sqlx::query("UPDATE pos_sales SET subtotal_minor=$1,tax_minor=$2,discount_minor=$3,total_minor=$4,version=version+1,updated_at=$5,discount_approved_by=NULL,discount_reason=NULL WHERE id=$6")
                .bind(totals.subtotal).bind(totals.tax).bind(totals.discount).bind(totals.total).bind(now.get()).bind(sale_id).execute(&mut *self.connection).await?.rows_affected()==1)
        })
    }
    fn sale_line<'a>(
        &'a mut self,
        sale_id: &'a str,
        line_id: &'a str,
    ) -> Fut<'a, Option<PosLineDetail>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT l.id,l.product_id,l.quantity_milli,l.fulfillment_id,l.price_minor,l.tax_bps,l.tax_inclusive,l.discount_minor,l.bill_discount_minor,l.note,f.state fulfillment_state FROM pos_lines l JOIN pos_fulfillments f ON f.id=l.fulfillment_id WHERE l.id=$1 AND l.sale_id=$2 FOR UPDATE OF l,f",
            )
            .bind(line_id)
            .bind(sale_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosLineDetail {
                    quantity_milli: row.try_get("quantity_milli")?,
                    id: row.try_get("id")?,
                    product_id: row.try_get("product_id")?,
                    fulfillment_id: row.try_get("fulfillment_id")?,
                    price_minor: row.try_get("price_minor")?,
                    tax_bps: row.try_get("tax_bps")?,
                    tax_inclusive: row.try_get("tax_inclusive")?,
                    discount_minor: row.try_get("discount_minor")?,
                    bill_discount_minor: row.try_get("bill_discount_minor")?,
                    note: row.try_get("note")?,
                    fulfillment_state: row.try_get("fulfillment_state")?,
                })
            })
            .transpose()
        })
    }
    fn replace_line_options<'a>(&'a mut self, input: &'a PosLineOptionsUpdate) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let changed=sqlx::query("UPDATE pos_fulfillments f SET kind=$2,station=$3,quantity_milli=$4,note=$5,recipe_json=$6,version=version+1 WHERE f.id=$1 AND f.state='draft' AND f.reserved=false AND EXISTS(SELECT 1 FROM pos_lines l WHERE l.id=$7 AND l.sale_id=$8 AND l.fulfillment_id=f.id AND l.product_id=$9)")
                .bind(&input.fulfillment_id).bind(&input.kind).bind(&input.station).bind(input.quantity_milli).bind(&input.note).bind(&input.recipe_json).bind(&input.line_id).bind(&input.sale_id).bind(&input.product_id)
                .execute(&mut *self.connection).await?.rows_affected();
            if changed != 1 {
                return Ok(false);
            }
            let changed=sqlx::query("UPDATE pos_lines SET name=$1,quantity_milli=$2,price_minor=$3,tax_bps=$4,tax_inclusive=$5,discount_minor=$6,subtotal_minor=$7,tax_minor=$8,modifiers_json=$9,note=$10 WHERE id=$11 AND sale_id=$12 AND fulfillment_id=$13")
                .bind(&input.name).bind(input.quantity_milli).bind(input.price_minor).bind(input.tax_bps).bind(input.tax_inclusive).bind(input.discount_minor).bind(input.subtotal_minor).bind(input.tax_minor).bind(&input.modifiers_json).bind(&input.note).bind(&input.line_id).bind(&input.sale_id).bind(&input.fulfillment_id)
                .execute(&mut *self.connection).await?.rows_affected();
            Ok(changed == 1)
        })
    }
    fn update_fulfillment<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        quantity_milli: i64,
        note: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_fulfillments SET quantity_milli=$1,note=$2,version=version+1 WHERE id=$3")
                .bind(quantity_milli)
                .bind(note)
                .bind(fulfillment_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn update_line<'a>(
        &'a mut self,
        line_id: &'a str,
        quantity_milli: i64,
        discount_minor: i64,
        subtotal_minor: i64,
        tax_minor: i64,
        note: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_lines SET quantity_milli=$1,discount_minor=$2,subtotal_minor=$3,tax_minor=$4,note=$5 WHERE id=$6")
                .bind(quantity_milli)
                .bind(discount_minor)
                .bind(subtotal_minor)
                .bind(tax_minor)
                .bind(note)
                .bind(line_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn set_sale_party<'a>(
        &'a mut self,
        sale_id: &'a str,
        party_id: Option<&'a str>,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_sales SET party_id=$1 WHERE id=$2")
                .bind(party_id)
                .bind(sale_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn set_sale_table<'a>(&'a mut self, sale_id: &'a str, table_id: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_sales SET table_id=$1 WHERE id=$2")
                .bind(table_id)
                .bind(sale_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn delete_reservations<'a>(&'a mut self, fulfillment_id: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("DELETE FROM pos_reservations WHERE fulfillment_id=$1")
                .bind(fulfillment_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn delete_line<'a>(&'a mut self, line_id: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("DELETE FROM pos_lines WHERE id=$1")
                .bind(line_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn sale_lines_discount<'a>(&'a mut self, sale_id: &'a str) -> Fut<'a, Vec<PosLineDiscountRow>> {
        Box::pin(async move {
            self.ready().await?;
            let rows = sqlx::query(
                "SELECT id,quantity_milli,price_minor,tax_bps,tax_inclusive,discount_minor,bill_discount_minor FROM pos_lines WHERE sale_id=$1 ORDER BY id FOR UPDATE",
            )
            .bind(sale_id)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.into_iter()
                .map(|row| {
                    Ok(PosLineDiscountRow {
                        id: row.try_get("id")?,
                        quantity_milli: row.try_get("quantity_milli")?,
                        price_minor: row.try_get("price_minor")?,
                        tax_bps: row.try_get("tax_bps")?,
                        tax_inclusive: row.try_get("tax_inclusive")?,
                        discount_minor: row.try_get("discount_minor")?,
                        bill_discount_minor: row.try_get("bill_discount_minor")?,
                    })
                })
                .collect()
        })
    }
    fn update_line_discount<'a>(
        &'a mut self,
        line_id: &'a str,
        discount_minor: i64,
        bill_discount_minor: i64,
        subtotal_minor: i64,
        tax_minor: i64,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_lines SET discount_minor=$1,bill_discount_minor=$2,subtotal_minor=$3,tax_minor=$4 WHERE id=$5")
                .bind(discount_minor)
                .bind(bill_discount_minor)
                .bind(subtotal_minor)
                .bind(tax_minor)
                .bind(line_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn move_lines<'a>(&'a mut self, target_id: &'a str, source_id: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_lines SET sale_id=$1 WHERE sale_id=$2")
                .bind(target_id)
                .bind(source_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn mark_merged<'a>(&'a mut self, sale_id: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_sales SET state='merged',table_id=NULL WHERE id=$1")
                .bind(sale_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn sale_line_split<'a>(
        &'a mut self,
        sale_id: &'a str,
        line_id: &'a str,
    ) -> Fut<'a, Option<PosLineSplitRow>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT id,fulfillment_id,quantity_milli,subtotal_minor,tax_minor,discount_minor,bill_discount_minor FROM pos_lines WHERE id=$1 AND sale_id=$2 FOR UPDATE",
            )
            .bind(line_id)
            .bind(sale_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosLineSplitRow {
                    id: row.try_get("id")?,
                    fulfillment_id: row.try_get("fulfillment_id")?,
                    quantity_milli: row.try_get("quantity_milli")?,
                    subtotal_minor: row.try_get("subtotal_minor")?,
                    tax_minor: row.try_get("tax_minor")?,
                    discount_minor: row.try_get("discount_minor")?,
                    bill_discount_minor: row.try_get("bill_discount_minor")?,
                })
            })
            .transpose()
        })
    }
    fn fulfillment_split<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
    ) -> Fut<'a, Option<PosFulfillmentSplitFacts>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT kind,state,reserved FROM pos_fulfillments WHERE id=$1 FOR UPDATE",
            )
            .bind(fulfillment_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosFulfillmentSplitFacts {
                    kind: row.try_get("kind")?,
                    state: row.try_get("state")?,
                    reserved: row.try_get("reserved")?,
                })
            })
            .transpose()
        })
    }
    fn create_split_sale<'a>(
        &'a mut self,
        target_id: &'a str,
        source_id: &'a str,
        number: &'a str,
        user: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO pos_sales(id,company_id,branch_id,register_id,shift_id,number,currency,business_date,party_id,guests,service_mode,created_by,created_at,updated_at,accounts_json,issuer_json,discount_requested_by) SELECT $1,company_id,branch_id,register_id,shift_id,$2,currency,business_date,party_id,guests,service_mode,$3,$4,$4,accounts_json,issuer_json,$3 FROM pos_sales WHERE id=$5",
            )
            .bind(target_id)
            .bind(number)
            .bind(user)
            .bind(now.get())
            .bind(source_id)
            .execute(&mut *self.connection)
            .await?;
            sqlx::query("INSERT INTO pos_sale_charges(sale_id,company_id,policy_json,policy_settings_version,approved_by,label,guest_count,revenue_account_id,created_at,updated_at) SELECT $1,company_id,policy_json,policy_settings_version,approved_by,label,guest_count,revenue_account_id,$2,$2 FROM pos_sale_charges WHERE sale_id=$3")
                .bind(target_id).bind(now.get()).bind(source_id).execute(&mut *self.connection).await?;
            Ok(())
        })
    }
    fn move_line_to_sale<'a>(&'a mut self, target_id: &'a str, line_id: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_lines SET sale_id=$1 WHERE id=$2")
                .bind(target_id)
                .bind(line_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn create_split_fulfillment<'a>(
        &'a mut self,
        new_id: &'a str,
        source_id: &'a str,
        quantity_milli: i64,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO pos_fulfillments(id,company_id,branch_id,warehouse_id,product_id,quantity_milli,kind,station,note,recipe_json,accounts_json,currency,business_date,created_at) SELECT $1,company_id,branch_id,warehouse_id,product_id,$2,kind,station,note,recipe_json,accounts_json,currency,business_date,$3 FROM pos_fulfillments WHERE id=$4",
            )
            .bind(new_id)
            .bind(quantity_milli)
            .bind(now.get())
            .bind(source_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn reduce_fulfillment<'a>(
        &'a mut self,
        source_id: &'a str,
        quantity_milli: i64,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_fulfillments SET quantity_milli=quantity_milli-$1,version=version+1 WHERE id=$2")
                .bind(quantity_milli)
                .bind(source_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn create_split_line<'a>(
        &'a mut self,
        new_line_id: &'a str,
        target_id: &'a str,
        new_fulfillment_id: &'a str,
        source_line_id: &'a str,
        quantity_milli: i64,
        discount_minor: i64,
        bill_discount_minor: i64,
        subtotal_minor: i64,
        tax_minor: i64,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO pos_lines(id,sale_id,fulfillment_id,product_id,name,quantity_milli,price_minor,tax_bps,tax_inclusive,discount_minor,bill_discount_minor,subtotal_minor,tax_minor,modifiers_json,note) SELECT $1,$2,$3,product_id,name,$4,price_minor,tax_bps,tax_inclusive,$5,$6,$7,$8,modifiers_json,note FROM pos_lines WHERE id=$9",
            )
            .bind(new_line_id)
            .bind(target_id)
            .bind(new_fulfillment_id)
            .bind(quantity_milli)
            .bind(discount_minor)
            .bind(bill_discount_minor)
            .bind(subtotal_minor)
            .bind(tax_minor)
            .bind(source_line_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn reduce_line<'a>(
        &'a mut self,
        line_id: &'a str,
        quantity_milli: i64,
        subtotal_minor: i64,
        tax_minor: i64,
        discount_minor: i64,
        bill_discount_minor: i64,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_lines SET quantity_milli=quantity_milli-$1,subtotal_minor=subtotal_minor-$2,tax_minor=tax_minor-$3,discount_minor=discount_minor-$4,bill_discount_minor=bill_discount_minor-$5 WHERE id=$6")
                .bind(quantity_milli)
                .bind(subtotal_minor)
                .bind(tax_minor)
                .bind(discount_minor)
                .bind(bill_discount_minor)
                .bind(line_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn payment_reserved<'a>(&'a mut self, sale_id: &'a str) -> Fut<'a, i64> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar(
                "SELECT COALESCE(SUM(amount_minor-refunded_minor),0)::bigint FROM pos_payments WHERE sale_id=$1 AND state IN ('requested','pending','succeeded','exception')",
            )
            .bind(sale_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn sale_gross<'a>(&'a mut self, sale_id: &'a str) -> Fut<'a, i64> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar(
                "SELECT COALESCE(SUM(subtotal_minor+tax_minor+discount_minor),0)::bigint FROM pos_lines WHERE sale_id=$1",
            )
            .bind(sale_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn sale_fulfillment_stock<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> Fut<'a, Vec<PosFulfillmentStock>> {
        Box::pin(async move {
            self.ready().await?;
            let rows = sqlx::query(
                "SELECT f.id,f.warehouse_id,f.product_id,f.quantity_milli,f.kind,f.recipe_json,f.state,f.reserved FROM pos_fulfillments f WHERE f.id IN (SELECT fulfillment_id FROM pos_lines WHERE sale_id=$1) FOR UPDATE OF f",
            )
            .bind(sale_id)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.into_iter()
                .map(|row| {
                    Ok(PosFulfillmentStock {
                        id: row.try_get("id")?,
                        warehouse_id: row.try_get("warehouse_id")?,
                        product_id: row.try_get("product_id")?,
                        quantity_milli: row.try_get("quantity_milli")?,
                        kind: row.try_get("kind")?,
                        recipe_json: row.try_get("recipe_json")?,
                        state: row.try_get("state")?,
                        reserved: row.try_get("reserved")?,
                    })
                })
                .collect()
        })
    }
    fn insert_payment<'a>(&'a mut self, payment: &'a PosPaymentInsert) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let state = if payment.method == "transfer" {
                "pending"
            } else {
                "requested"
            };
            sqlx::query(
                "INSERT INTO pos_payments(id,sale_id,company_id,method,amount_minor,tendered_minor,reference,payer_email,state,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$11)",
            )
            .bind(&payment.id)
            .bind(&payment.sale_id)
            .bind(&payment.company_id)
            .bind(&payment.method)
            .bind(payment.amount_minor)
            .bind(payment.tendered_minor)
            .bind(&payment.reference)
            .bind(&payment.payer_email)
            .bind(state)
            .bind(&payment.created_by)
            .bind(payment.now.get())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn settle_payment<'a>(&'a mut self, payment_id: &'a str, now: TimestampMillis) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_payments SET state='succeeded',version=version+1,updated_at=$1 WHERE id=$2")
                .bind(now.get())
                .bind(payment_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn attach_finance_payment<'a>(
        &'a mut self,
        payment_id: &'a str,
        finance_payment_id: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_payments SET finance_payment_id=$1 WHERE id=$2")
                .bind(finance_payment_id)
                .bind(payment_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn reserve_stock<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        warehouse_id: &'a str,
        product_id: &'a str,
        quantity_milli: i64,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("INSERT INTO pos_reservations(fulfillment_id,warehouse_id,product_id,quantity_milli) VALUES($1,$2,$3,$4)")
                .bind(fulfillment_id)
                .bind(warehouse_id)
                .bind(product_id)
                .bind(quantity_milli)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn mark_fulfillment_reserved<'a>(&'a mut self, fulfillment_id: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_fulfillments SET reserved=true WHERE id=$1")
                .bind(fulfillment_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn bump_payment_pending<'a>(
        &'a mut self,
        sale_id: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let rows = sqlx::query("UPDATE pos_sales SET state='payment_pending',version=version+1,updated_at=$1 WHERE id=$2")
                .bind(now.get())
                .bind(sale_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(rows.rows_affected() == 1)
        })
    }
    fn sale_paid_total<'a>(&'a mut self, sale_id: &'a str) -> Fut<'a, i64> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar(
                "SELECT COALESCE(SUM(amount_minor-refunded_minor),0)::bigint FROM pos_payments WHERE sale_id=$1 AND state='succeeded'",
            )
            .bind(sale_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn sale_pending_payments<'a>(&'a mut self, sale_id: &'a str) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM pos_payments WHERE sale_id=$1 AND state IN ('requested','pending'))",
            )
            .bind(sale_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn delete_reservation<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        product_id: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("DELETE FROM pos_reservations WHERE fulfillment_id=$1 AND product_id=$2")
                .bind(fulfillment_id)
                .bind(product_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn insert_stock_move<'a>(
        &'a mut self,
        id: &'a str,
        company_id: &'a str,
        fulfillment_id: &'a str,
        warehouse_id: &'a str,
        product_id: &'a str,
        quantity_milli: i64,
        value_minor: i64,
        movement_date: &'a str,
        source_number: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO pos_stock_moves(id,company_id,warehouse_id,product_id,fulfillment_id,source_id,source_number,kind,quantity_milli,value_minor,movement_date,created_at) VALUES($1,$2,$3,$4,$5,$5,$6,'sale',$7,$8,$9,$10)",
            )
            .bind(id)
            .bind(company_id)
            .bind(warehouse_id)
            .bind(product_id)
            .bind(fulfillment_id)
            .bind(source_number)
            .bind(-quantity_milli)
            .bind(-value_minor)
            .bind(movement_date)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn mark_fulfillment_delivered<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        cost_minor: i64,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_fulfillments SET state='delivered',cost_minor=$1,version=version+1 WHERE id=$2")
                .bind(cost_minor)
                .bind(fulfillment_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn complete_sale<'a>(&'a mut self, sale_id: &'a str, now: TimestampMillis) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let rows = sqlx::query("UPDATE pos_sales SET state='completed',table_id=NULL,version=version+1,updated_at=$1 WHERE id=$2")
                .bind(now.get())
                .bind(sale_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(rows.rows_affected() == 1)
        })
    }
    fn attach_invoice<'a>(&'a mut self, sale_id: &'a str, invoice_id: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_sales SET invoice_id=$1 WHERE id=$2")
                .bind(invoice_id)
                .bind(sale_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn payment<'a>(
        &'a mut self,
        company: &'a CompanyId,
        payment_id: &'a str,
    ) -> Fut<'a, Option<PosPayment>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT id,sale_id,method,state,amount_minor,reference,created_by,version,finance_payment_id FROM pos_payments WHERE id=$1 AND company_id=$2 FOR UPDATE",
            )
            .bind(payment_id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosPayment {
                    id: row.try_get("id")?,
                    sale_id: row.try_get("sale_id")?,
                    method: row.try_get("method")?,
                    state: row.try_get("state")?,
                    amount_minor: row.try_get("amount_minor")?,
                    reference: row.try_get("reference")?,
                    created_by: row.try_get("created_by")?,
                    version: row.try_get("version")?,
                    finance_payment_id: row.try_get("finance_payment_id")?,
                })
            })
            .transpose()
        })
    }
    fn cancel_payment<'a>(&'a mut self, payment_id: &'a str, now: TimestampMillis) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_payments SET state='cancelled',version=version+1,updated_at=$1 WHERE id=$2")
                .bind(now.get())
                .bind(payment_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn reopen_sale<'a>(
        &'a mut self,
        sale_id: &'a str,
        state: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let rows = sqlx::query(
                "UPDATE pos_sales SET state=$1,version=version+1,updated_at=$2 WHERE id=$3",
            )
            .bind(state)
            .bind(now.get())
            .bind(sale_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(rows.rows_affected() == 1)
        })
    }
    fn refund_detail<'a>(
        &'a mut self,
        company: &'a CompanyId,
        refund_id: &'a str,
    ) -> Fut<'a, Option<PosRefundDetail>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT id,sale_id,company_id,branch_id,kind,state,lines_json,amount_minor,tax_minor,accounting_date,requested_by,payout_shift_id,version FROM pos_refunds WHERE id=$1 AND company_id=$2 FOR UPDATE",
            )
            .bind(refund_id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosRefundDetail {
                    id: row.try_get("id")?,
                    sale_id: row.try_get("sale_id")?,
                    company_id: row.try_get("company_id")?,
                    branch_id: row.try_get("branch_id")?,
                    kind: row.try_get("kind")?,
                    state: row.try_get("state")?,
                    lines_json: row.try_get("lines_json")?,
                    amount_minor: row.try_get("amount_minor")?,
                    tax_minor: row.try_get("tax_minor")?,
                    accounting_date: row.try_get("accounting_date")?,
                    requested_by: row.try_get("requested_by")?,
                    payout_shift_id: row.try_get("payout_shift_id")?,
                    version: row.try_get("version")?,
                })
            })
            .transpose()
        })
    }
    fn sale_open_refunds<'a>(
        &'a mut self,
        company: &'a CompanyId,
        sale_id: &'a str,
    ) -> Fut<'a, Vec<PosRefundDetail>> {
        Box::pin(async move {
            self.ready().await?;
            let branch_id: String = sqlx::query_scalar(
                "SELECT branch_id FROM pos_sales WHERE id=$1 AND company_id=$2 FOR UPDATE",
            )
            .bind(sale_id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?
            .ok_or_else(crate::domain::commands::not_found)?;
            let rows = sqlx::query(
                "SELECT id,sale_id,company_id,branch_id,kind,state,lines_json,amount_minor,tax_minor,accounting_date,requested_by,payout_shift_id,version FROM pos_refunds WHERE sale_id=$1 AND company_id=$2 AND branch_id=$3 AND state IN ('requested','approved','processing','exception') ORDER BY created_at,id",
            )
            .bind(sale_id)
            .bind(company.as_str())
            .bind(&branch_id)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.into_iter()
                .map(|row| {
                    Ok::<_, Error>(PosRefundDetail {
                        id: row.try_get("id")?,
                        sale_id: row.try_get("sale_id")?,
                        company_id: row.try_get("company_id")?,
                        branch_id: row.try_get("branch_id")?,
                        kind: row.try_get("kind")?,
                        state: row.try_get("state")?,
                        lines_json: row.try_get("lines_json")?,
                        amount_minor: row.try_get("amount_minor")?,
                        tax_minor: row.try_get("tax_minor")?,
                        accounting_date: row.try_get("accounting_date")?,
                        requested_by: row.try_get("requested_by")?,
                        payout_shift_id: row.try_get("payout_shift_id")?,
                        version: row.try_get("version")?,
                    })
                })
                .collect()
        })
    }
    fn sale_succeeded_payments<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> Fut<'a, Vec<PosPaymentRefundRow>> {
        Box::pin(async move {
            self.ready().await?;
            let rows = sqlx::query(
                "SELECT id,method,amount_minor,refunded_minor FROM pos_payments WHERE sale_id=$1 AND state='succeeded' ORDER BY created_at DESC,id FOR UPDATE",
            )
            .bind(sale_id)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.into_iter()
                .map(|row| {
                    Ok(PosPaymentRefundRow {
                        id: row.try_get("id")?,
                        method: row.try_get("method")?,
                        amount_minor: row.try_get("amount_minor")?,
                        refunded_minor: row.try_get("refunded_minor")?,
                    })
                })
                .collect()
        })
    }
    fn sale_settled_payments<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> Fut<'a, Vec<PosSettledPayment>> {
        Box::pin(async move {
            self.ready().await?;
            let rows = sqlx::query(
                "SELECT id,finance_payment_id,amount_minor,refunded_minor FROM pos_payments \
                 WHERE sale_id=$1 AND state='succeeded' AND amount_minor>refunded_minor \
                 ORDER BY created_at DESC,id FOR UPDATE",
            )
            .bind(sale_id)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.into_iter()
                .map(|row| {
                    Ok(PosSettledPayment {
                        id: row.try_get("id")?,
                        finance_payment_id: row.try_get("finance_payment_id")?,
                        amount_minor: row.try_get("amount_minor")?,
                        refunded_minor: row.try_get("refunded_minor")?,
                    })
                })
                .collect()
        })
    }
    fn refund_line<'a>(
        &'a mut self,
        sale_id: &'a str,
        line_id: &'a str,
    ) -> Fut<'a, Option<PosRefundLineRow>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT id,fulfillment_id,quantity_milli,returned_milli,subtotal_minor,tax_minor FROM pos_lines WHERE id=$1 AND sale_id=$2 FOR UPDATE",
            )
            .bind(line_id)
            .bind(sale_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosRefundLineRow {
                    id: row.try_get("id")?,
                    fulfillment_id: row.try_get("fulfillment_id")?,
                    quantity_milli: row.try_get("quantity_milli")?,
                    returned_milli: row.try_get("returned_milli")?,
                    subtotal_minor: row.try_get("subtotal_minor")?,
                    tax_minor: row.try_get("tax_minor")?,
                })
            })
            .transpose()
        })
    }
    fn fulfillment_return_facts<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
    ) -> Fut<'a, Option<PosFulfillmentReturnFacts>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT id,kind,state,quantity_milli,cost_minor,warehouse_id,product_id FROM pos_fulfillments WHERE id=$1 FOR UPDATE",
            )
            .bind(fulfillment_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosFulfillmentReturnFacts {
                    fulfillment_id: row.try_get("id")?,
                    kind: row.try_get("kind")?,
                    state: row.try_get("state")?,
                    quantity_milli: row.try_get("quantity_milli")?,
                    cost_minor: row.try_get("cost_minor")?,
                    warehouse_id: row.try_get("warehouse_id")?,
                    product_id: row.try_get("product_id")?,
                })
            })
            .transpose()
        })
    }
    fn update_line_return<'a>(
        &'a mut self,
        line_id: &'a str,
        quantity_milli: i64,
        value_minor: i64,
        tax_minor: i64,
        cost_minor: i64,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_lines SET returned_milli=returned_milli+$1,refunded_minor=refunded_minor+$2,refunded_tax_minor=refunded_tax_minor+$3,returned_cost_minor=returned_cost_minor+$4 WHERE id=$5")
                .bind(quantity_milli)
                .bind(value_minor)
                .bind(tax_minor)
                .bind(cost_minor)
                .bind(line_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn insert_stock_return<'a>(
        &'a mut self,
        id: &'a str,
        company_id: &'a str,
        fulfillment_id: &'a str,
        warehouse_id: &'a str,
        product_id: &'a str,
        quantity_milli: i64,
        value_minor: i64,
        movement_date: &'a str,
        source_id: &'a str,
        source_number: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO pos_stock_moves(id,company_id,warehouse_id,product_id,fulfillment_id,source_id,source_number,kind,quantity_milli,value_minor,movement_date,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,'return',$8,$9,$10,$11)",
            )
            .bind(id)
            .bind(company_id)
            .bind(warehouse_id)
            .bind(product_id)
            .bind(fulfillment_id)
            .bind(source_id)
            .bind(source_number)
            .bind(quantity_milli)
            .bind(value_minor)
            .bind(movement_date)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn insert_refund_payment<'a>(
        &'a mut self,
        id: &'a str,
        refund_id: &'a str,
        payment_id: &'a str,
        amount_minor: i64,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("INSERT INTO pos_refund_payments(id,refund_id,payment_id,amount_minor,state) VALUES($1,$2,$3,$4,'succeeded')")
                .bind(id)
                .bind(refund_id)
                .bind(payment_id)
                .bind(amount_minor)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn bump_payment_refunded<'a>(
        &'a mut self,
        payment_id: &'a str,
        amount_minor: i64,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE pos_payments SET refunded_minor=refunded_minor+$1,version=version+1,updated_at=$2 WHERE id=$3")
                .bind(amount_minor)
                .bind(now.get())
                .bind(payment_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn complete_refund<'a>(
        &'a mut self,
        refund_id: &'a str,
        actor_id: &'a str,
        _now: TimestampMillis,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let rows = sqlx::query("UPDATE pos_refunds SET state=CASE WHEN EXISTS(SELECT 1 FROM pos_refund_payments WHERE refund_id=$2 AND state<>'succeeded') THEN 'processing' ELSE 'completed' END,approved_by=$1,version=version+1 WHERE id=$2")
                .bind(actor_id)
                .bind(refund_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(rows.rows_affected() == 1)
        })
    }
    fn company_hotel_registers<'a>(&'a mut self, company: &'a CompanyId) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM pos_registers WHERE company_id=$1 AND property_id IS NOT NULL)",
            )
            .bind(company.as_str())
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn prepared_day_close<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch_id: &'a str,
        business_date: &'a str,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM pos_day_closes \
                 WHERE company_id=$1 AND branch_id=$2 AND business_date=$3 AND state='prepared')",
            )
            .bind(company.as_str())
            .bind(branch_id)
            .bind(business_date)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn insert_refund<'a>(
        &'a mut self,
        id: &'a str,
        sale: &'a PosSale,
        input: &'a RefundRequestInput,
        kind: &'a str,
        lines_json: &'a str,
        amount_minor: i64,
        tax_minor: i64,
        accounting_date: &'a str,
        actor: &'a PosActor,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO pos_refunds(id,sale_id,company_id,branch_id,payout_shift_id,kind,reason,lines_json,\
                 amount_minor,requested_by,created_at,accounting_date,tax_minor) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
            )
            .bind(id)
            .bind(&sale.id)
            .bind(&sale.company_id)
            .bind(&sale.branch_id)
            .bind(input.payout_shift_id.as_deref())
            .bind(kind)
            .bind(&input.reason)
            .bind(lines_json)
            .bind(amount_minor)
            .bind(actor.user_id.as_str())
            .bind(now.get())
            .bind(accounting_date)
            .bind(tax_minor)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn refund<'a>(
        &'a mut self,
        company: &'a CompanyId,
        refund_id: &'a str,
    ) -> Fut<'a, Option<PosRefund>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT id,sale_id,company_id,branch_id,state,requested_by,version \
                 FROM pos_refunds WHERE id=$1 AND company_id=$2 FOR UPDATE",
            )
            .bind(refund_id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosRefund {
                    id: row.try_get("id")?,
                    sale_id: row.try_get("sale_id")?,
                    company_id: row.try_get("company_id")?,
                    branch_id: row.try_get("branch_id")?,
                    state: row.try_get("state")?,
                    requested_by: row.try_get("requested_by")?,
                    version: row.try_get("version")?,
                })
            })
            .transpose()
        })
    }
    fn reject_refund<'a>(
        &'a mut self,
        refund_id: &'a str,
        expected_version: i64,
        actor: &'a PosActor,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "UPDATE pos_refunds SET state='rejected',approved_by=$3,version=version+1 \
                 WHERE id=$1 AND version=$2 AND state='requested'",
            )
            .bind(refund_id)
            .bind(expected_version)
            .bind(actor.user_id.as_str())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }
    fn exception_job<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> Fut<'a, Option<PosExceptionJob>> {
        Box::pin(async move {
            self.ready().await?;
            // Owner-write kind core_readposjobs2lock_555: same predicate and
            // lock, narrowed to the columns the handler reads.
            let row = sqlx::query(
                "SELECT id,kind,record_id,state,last_error,payload_json FROM pos_jobs WHERE id=$1 AND company_id=$2 AND state='exception' AND last_error IS DISTINCT FROM 'POS_LEGACY_REFRESH_MOVED_TO_NATIVE' FOR UPDATE",
            )
            .bind(id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosExceptionJob {
                    id: row.try_get("id")?,
                    kind: row.try_get("kind")?,
                    record_id: row.try_get("record_id")?,
                    state: row.try_get("state")?,
                    last_error: row.try_get("last_error")?,
                    payload_json: row.try_get("payload_json")?,
                })
            })
            .transpose()
        })
    }
    fn bind_refund_payment_provider<'a>(
        &'a mut self,
        record_id: &'a str,
        provider_id: &'a str,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            // Owner-write kind core_readposrefundpayments2_460, byte-identical.
            let bound: Option<String> = sqlx::query_scalar(
                "UPDATE pos_refund_payments SET provider_id=$1,state='pending' WHERE id=$2 AND provider_id IS NULL RETURNING id",
            )
            .bind(provider_id)
            .bind(record_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(bound.is_some())
        })
    }
    fn bind_payment_provider<'a>(
        &'a mut self,
        record_id: &'a str,
        provider_id: &'a str,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            // Owner-write kind core_readpospayments14_464, byte-identical.
            let bound: Option<String> = sqlx::query_scalar(
                "UPDATE pos_payments SET provider_id=$1,state='pending' WHERE id=$2 AND provider_id IS NULL RETURNING id",
            )
            .bind(provider_id)
            .bind(record_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(bound.is_some())
        })
    }
    fn enqueue_exception_check_payment<'a>(
        &'a mut self,
        actor: &'a PosActor,
        exception_job_id: &'a str,
        payment_id: &'a str,
        provider_id: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            if !self.native_stripe_enabled() {
                return Err(BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Unavailable,
                    "POS_STRIPE_NOT_CONFIGURED",
                    "The native provider is not mounted.",
                )
                .into());
            }
            let binding = self
                .stripe_binding
                .clone()
                .ok_or_else(crate::domain::stripe::provider_mismatch)?;
            let parent = sqlx::query("SELECT payload_json FROM pos_jobs WHERE company_id=$1 AND kind IN('stripe_native_checkout','stripe_native_promptpay','stripe_native_check_payment') AND payload_json::jsonb->'work'->'payment'->>'paymentId'=$2 ORDER BY created_at,id LIMIT 1 FOR UPDATE")
                .bind(actor.company_id.as_str()).bind(payment_id).fetch_optional(&mut *self.connection).await?
                .ok_or_else(||BusinessError::invalid("POS_NATIVE_PROVIDER_RECOVERY_REQUIRED","This older provider attempt needs its original owner recovery flow."))?;
            let original: crate::application::stripe::StripeWorkPayload =
                serde_json::from_str(&parent.try_get::<String, _>("payload_json")?)
                    .map_err(|_| crate::domain::stripe::provider_mismatch())?;
            original.validate()?;
            let mut payment = match original.work {
                crate::application::stripe::StripeWork::Checkout { payment, .. }
                | crate::application::stripe::StripeWork::PromptPay { payment }
                | crate::application::stripe::StripeWork::CheckPayment { payment } => payment,
                _ => return Err(crate::domain::stripe::provider_mismatch().into()),
            };
            payment.provider_id = Some(provider_id.to_owned());
            if payment.company_id != actor.company_id.as_str()
                || payment.holding_id != actor.holding_id.as_str()
            {
                return Err(crate::domain::stripe::provider_mismatch().into());
            }
            payment.validate()?;
            let payload = crate::application::stripe::StripeWorkPayload {
                version: 1,
                actor: crate::application::stripe::StripeJobActor {
                    binding_json: binding,
                    user_id: actor.user_id.as_str().into(),
                    assignment_id: actor.assignment_id.as_str().into(),
                    holding_id: actor.holding_id.as_str().into(),
                    company_id: actor.company_id.as_str().into(),
                    branch_id: actor.branch_id.as_ref().map(|b| b.as_str().to_owned()),
                },
                work: crate::application::stripe::StripeWork::CheckPayment { payment },
            };
            let id = self.new_id().await?;
            let record = format!("{payment_id}:exception-attach:{exception_job_id}");
            crate::adapters::stripe::PgStripeWorkRepository::new(self.connection)
                .enqueue(&id, &record, &payload, now.get())
                .await?;
            Ok(())
        })
    }
    fn refund_payment_facts<'a>(
        &'a mut self,
        record_id: &'a str,
        company: &'a CompanyId,
    ) -> Fut<'a, Option<PosRefundPaymentFacts>> {
        Box::pin(async move {
            self.ready().await?;
            // Owner-write kind core_readposrefundpayments3lock_556, byte-identical.
            let row = sqlx::query(
                "SELECT r.id,r.version,r.state refund_state,rp.state payout_state,rp.provider_id,p.method,p.payer_email FROM pos_refund_payments rp JOIN pos_refunds r ON r.id=rp.refund_id JOIN pos_payments p ON p.id=rp.payment_id WHERE rp.id=$1 AND r.company_id=$2 AND p.company_id=$3 FOR UPDATE OF rp,r",
            )
            .bind(record_id)
            .bind(company.as_str())
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosRefundPaymentFacts {
                    refund_id: row.try_get("id")?,
                    refund_version: row.try_get("version")?,
                    refund_state: row.try_get("refund_state")?,
                    payout_state: row.try_get("payout_state")?,
                    provider_id: row.try_get("provider_id")?,
                    method: row.try_get("method")?,
                    payer_email: row.try_get("payer_email")?,
                })
            })
            .transpose()
        })
    }
    fn touch_refund<'a>(&'a mut self, refund_id: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // Owner-write kind core_writeposrefunds1_476, byte-identical.
            sqlx::query("UPDATE pos_refunds SET version=version+1 WHERE id=$1")
                .bind(refund_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn retry_failed_refund_payment<'a>(&'a mut self, record_id: &'a str) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            // Owner-write kind core_readposrefundpayments4_479, byte-identical.
            let reset: Option<String> = sqlx::query_scalar(
                "UPDATE pos_refund_payments SET provider_id=NULL,provider_attempt=provider_attempt+1,state='requested' WHERE id=$1 AND state='failed' RETURNING id",
            )
            .bind(record_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(reset.is_some())
        })
    }
    fn reset_exception_job<'a>(
        &'a mut self,
        job_id: &'a str,
        payload_json: &'a str,
        clear_last_error: bool,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            if clear_last_error {
                // Owner-write kind core_writeposjobs4_483, byte-identical.
                sqlx::query(
                    "UPDATE pos_jobs SET state='pending',attempts=0,next_attempt_at=0,last_error=NULL,payload_json=$1 WHERE id=$2",
                )
                .bind(payload_json)
                .bind(job_id)
                .execute(&mut *self.connection)
                .await?;
            } else {
                // Owner-write kind core_writeposjobs3_468, byte-identical.
                sqlx::query(
                    "UPDATE pos_jobs SET state='pending',attempts=0,next_attempt_at=0,payload_json=$1 WHERE id=$2",
                )
                .bind(payload_json)
                .bind(job_id)
                .execute(&mut *self.connection)
                .await?;
            }
            Ok(())
        })
    }
    fn stripe_connection_facts<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> Fut<'a, Option<crate::domain::commands::PosStripeConnectionFacts>> {
        Box::pin(async move {
            self.ready().await?;
            // Owner-write kind core_readposconnections2lock_552: ready
            // connection under row lock, narrowed to the read columns.
            let row = sqlx::query(
                "SELECT account_id,livemode,version FROM pos_connections WHERE company_id=$1 AND state='ready' FOR UPDATE",
            )
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            match row {
                Some(row) => match row.try_get::<Option<String>, _>("account_id")? {
                    Some(account_id) => {
                        Ok(Some(crate::domain::commands::PosStripeConnectionFacts {
                            account_id,
                            livemode: row.try_get("livemode")?,
                            version: row.try_get("version")?,
                        }))
                    }
                    None => Ok(None),
                },
                None => Ok(None),
            }
        })
    }
    fn queue_stripe_balance_sync<'a>(
        &'a mut self,
        actor: &'a PosActor,
        input: &'a crate::domain::commands::SettlementRefreshInput,
        account_id: &'a str,
        livemode: bool,
        now: TimestampMillis,
    ) -> Fut<'a, String> {
        Box::pin(async move {
            self.ready().await?;
            if !self.native_stripe_enabled() {
                return Err(BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Unavailable,
                    "POS_STRIPE_NOT_CONFIGURED",
                    "The native provider is not mounted.",
                )
                .into());
            }
            let realm = self.stripe_realm.clone().ok_or_else(|| {
                BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Unavailable,
                    "POS_STRIPE_NOT_CONFIGURED",
                    "The native provider is not mounted.",
                )
            })?;
            realm.validate()?;
            let binding = self
                .stripe_binding
                .clone()
                .ok_or_else(crate::domain::stripe::provider_mismatch)?;
            if actor.branch_id.is_some()
                || realm.company_id != actor.company_id.as_str()
                || realm.holding_id != actor.holding_id.as_str()
            {
                return Err(crate::domain::stripe::provider_mismatch().into());
            }
            // Re-verify the ready connection under lock: the application
            // read and the enqueue must name the same account and mode.
            let row = sqlx::query(
                "SELECT account_id,livemode FROM pos_connections WHERE company_id=$1 AND state='ready' FOR UPDATE",
            )
            .bind(actor.company_id.as_str())
            .fetch_optional(&mut *self.connection)
            .await?
            .ok_or_else(crate::domain::stripe::provider_mismatch)?;
            if row.try_get::<Option<String>, _>("account_id")?.as_deref() != Some(account_id)
                || row.try_get::<bool, _>("livemode")? != livemode
            {
                return Err(crate::domain::stripe::provider_mismatch().into());
            }
            let payload = crate::application::stripe::StripeWorkPayload {
                version: 1,
                actor: crate::application::stripe::StripeJobActor {
                    binding_json: binding,
                    user_id: actor.user_id.as_str().into(),
                    assignment_id: actor.assignment_id.as_str().into(),
                    holding_id: actor.holding_id.as_str().into(),
                    company_id: actor.company_id.as_str().into(),
                    branch_id: None,
                },
                work: crate::application::stripe::StripeWork::BalanceSync {
                    account_id: account_id.to_owned(),
                    mode: if livemode {
                        crate::domain::stripe::StripeMode::Live
                    } else {
                        crate::domain::stripe::StripeMode::Test
                    },
                    accounting_date: input.accounting_date.clone(),
                    reason: input.reason.clone(),
                },
            };
            payload.validate()?;
            let sync_id = self.new_id().await?;
            let job_id = self.new_id().await?;
            crate::adapters::stripe::PgStripeWorkRepository::new(self.connection)
                .enqueue(&job_id, &sync_id, &payload, now.get())
                .await?;
            Ok(sync_id)
        })
    }
    fn unmapped_settlement<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> Fut<'a, Option<PosSettlementFacts>> {
        Box::pin(async move {
            self.ready().await?;
            // Owner-write kind core_readpossettlements1lock_553: same
            // predicate and lock, narrowed to the columns the handler reads.
            let row = sqlx::query(
                "SELECT id,version,kind,currency,amount_minor,details_json,journal_id,bank_transaction_id FROM pos_settlements WHERE id=$1 AND company_id=$2 AND state='unmapped' FOR UPDATE",
            )
            .bind(id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosSettlementFacts {
                    id: row.try_get("id")?,
                    version: row.try_get("version")?,
                    kind: row.try_get("kind")?,
                    currency: row.try_get("currency")?,
                    amount_minor: row.try_get("amount_minor")?,
                    details_json: row.try_get("details_json")?,
                    journal_id: row.try_get("journal_id")?,
                    bank_transaction_id: row.try_get("bank_transaction_id")?,
                })
            })
            .transpose()
        })
    }
    fn settlement_by_journal<'a>(&'a mut self, journal_id: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async move {
            self.ready().await?;
            // Read kind pos_stripe_settlement_by_journal, byte-identical.
            let id: Option<String> =
                sqlx::query_scalar("SELECT id FROM pos_settlements WHERE journal_id=$1")
                    .bind(journal_id)
                    .fetch_optional(&mut *self.connection)
                    .await?;
            Ok(id)
        })
    }
    fn paid_payout_settlement<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> Fut<'a, Option<PosSettlementFacts>> {
        Box::pin(async move {
            self.ready().await?;
            // Owner-write kind core_readpossettlements3lock_554: same
            // predicate and lock, narrowed to the columns the handler reads.
            let row = sqlx::query(
                "SELECT id,version,kind,currency,amount_minor,details_json,journal_id,bank_transaction_id FROM pos_settlements WHERE id=$1 AND company_id=$2 AND kind='payout' AND state='paid' FOR UPDATE",
            )
            .bind(id)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(PosSettlementFacts {
                    id: row.try_get("id")?,
                    version: row.try_get("version")?,
                    kind: row.try_get("kind")?,
                    currency: row.try_get("currency")?,
                    amount_minor: row.try_get("amount_minor")?,
                    details_json: row.try_get("details_json")?,
                    journal_id: row.try_get("journal_id")?,
                    bank_transaction_id: row.try_get("bank_transaction_id")?,
                })
            })
            .transpose()
        })
    }
    fn mark_settlement_journal<'a>(
        &'a mut self,
        state: &'a str,
        journal_id: &'a str,
        id: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // Owner-write kind core_writepossettlements1_441, byte-identical.
            sqlx::query(
                "UPDATE pos_settlements SET state=$1,journal_id=$2,version=version+1 WHERE id=$3",
            )
            .bind(state)
            .bind(journal_id)
            .bind(id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn link_settlement_bank<'a>(
        &'a mut self,
        bank_transaction_id: &'a str,
        settlement_id: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // Owner-write kind core_writepossettlements2_452, byte-identical.
            sqlx::query(
                "UPDATE pos_settlements SET bank_transaction_id=$1,version=version+1 WHERE id=$2",
            )
            .bind(bank_transaction_id)
            .bind(settlement_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn pending_reversal_request<'a>(&'a mut self, sale_id: &'a str) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            // Read kind pos_core_keyed_pending_reversal_request: same
            // predicate, narrowed to EXISTS.
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM pos_room_charge_reversal_requests WHERE sale_id=$1 AND state IN ('requested','pos_approved'))",
            )
            .bind(sale_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn room_charge_reversal_by_sale<'a>(&'a mut self, sale_id: &'a str) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            // Read kind pos_core_keyed_reversal_by_sale: same predicate,
            // narrowed to EXISTS.
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM pos_room_charge_reversals WHERE sale_id=$1)",
            )
            .bind(sale_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn sale_has_any_payment<'a>(&'a mut self, sale_id: &'a str) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            // Read kinds pos_sale_child_payment_id /
            // pos_sale_child_payment_first_id: same predicate, narrowed
            // to EXISTS.
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM pos_payments WHERE sale_id=$1)",
            )
            .bind(sale_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }
    fn insert_reversal_request<'a>(
        &'a mut self,
        request: &'a crate::domain::commands::PosRoomChargeReversalRequestFacts,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // Owner-write kind core_savereversalrequest_41, byte-identical.
            sqlx::query(
                "INSERT INTO pos_room_charge_reversal_requests(id,sale_id,company_id,branch_id,property_id,sale_version,property_version,amount_minor,reason,restock_line_ids_json,state,requested_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,'requested',$11,$12,$12)",
            )
            .bind(&request.id)
            .bind(&request.sale_id)
            .bind(&request.company_id)
            .bind(&request.branch_id)
            .bind(&request.property_id)
            .bind(request.sale_version)
            .bind(request.property_version)
            .bind(request.amount_minor)
            .bind(&request.reason)
            .bind(&request.restock_line_ids_json)
            .bind(&request.requested_by)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn reversal_request_locked<'a>(
        &'a mut self,
        id: &'a str,
    ) -> Fut<'a, Option<crate::domain::commands::PosRoomChargeReversalRequestFacts>> {
        Box::pin(async move {
            self.ready().await?;
            // Owner-write kind core_reversalrequestlock_545: same
            // predicate and lock, narrowed to the columns the handler reads.
            let row = sqlx::query(
                "SELECT id,sale_id,company_id,branch_id,property_id,sale_version,property_version,amount_minor,reason,restock_line_ids_json,state,requested_by,pos_approved_by,version FROM pos_room_charge_reversal_requests WHERE id=$1 FOR UPDATE",
            )
            .bind(id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(crate::domain::commands::PosRoomChargeReversalRequestFacts {
                    id: row.try_get("id")?,
                    sale_id: row.try_get("sale_id")?,
                    company_id: row.try_get("company_id")?,
                    branch_id: row.try_get("branch_id")?,
                    property_id: row.try_get("property_id")?,
                    sale_version: row.try_get("sale_version")?,
                    property_version: row.try_get("property_version")?,
                    amount_minor: row.try_get("amount_minor")?,
                    reason: row.try_get("reason")?,
                    restock_line_ids_json: row.try_get("restock_line_ids_json")?,
                    state: row.try_get("state")?,
                    requested_by: row.try_get("requested_by")?,
                    pos_approved_by: row.try_get("pos_approved_by")?,
                    version: row.try_get("version")?,
                })
            })
            .transpose()
        })
    }
    fn review_reversal_request<'a>(
        &'a mut self,
        id: &'a str,
        state: &'a str,
        actor_id: &'a str,
        reason: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // Owner-write kind core_reviewreversalrequest_42, byte-identical.
            sqlx::query(
                "UPDATE pos_room_charge_reversal_requests SET state=$1,version=version+1,pos_approved_by=CASE WHEN $2='pos_approved' THEN $3 ELSE pos_approved_by END,pms_approved_by=CASE WHEN $4='approved' THEN $5 ELSE pms_approved_by END,rejected_by=CASE WHEN $6='rejected' THEN $7 ELSE rejected_by END,review_reason=$8,updated_at=$9 WHERE id=$10",
            )
            .bind(state)
            .bind(state)
            .bind(actor_id)
            .bind(state)
            .bind(actor_id)
            .bind(state)
            .bind(actor_id)
            .bind(reason)
            .bind(now.get())
            .bind(id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn sale_charge_actor<'a>(&'a mut self, sale_id: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async move {
            self.ready().await?;
            // Read kind pos_audit_actor_charge_to_room, byte-identical.
            sqlx::query_scalar(
                "SELECT actor_id FROM pos_audit WHERE operation='sale.charge_to_room' AND record_id=$1 ORDER BY created_at DESC LIMIT 1",
            )
            .bind(sale_id)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(Into::into)
        })
    }
    fn room_charge_lines<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> Fut<'a, Vec<crate::domain::commands::PosRoomChargeLineFacts>> {
        Box::pin(async move {
            self.ready().await?;
            // Read kind pos_sale_child_lines_fulfillment_detail: same join
            // and order, narrowed from l.* to the columns read.
            let rows = sqlx::query(
                "SELECT l.id,l.fulfillment_id,l.quantity_milli,f.kind,f.state AS fulfillment_state,f.cost_minor AS fulfillment_cost,f.quantity_milli AS fulfillment_quantity,f.warehouse_id,f.product_id FROM pos_lines l JOIN pos_fulfillments f ON f.id=l.fulfillment_id WHERE l.sale_id=$1 ORDER BY l.id",
            )
            .bind(sale_id)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.into_iter()
                .map(|row| {
                    Ok(crate::domain::commands::PosRoomChargeLineFacts {
                        id: row.try_get("id")?,
                        fulfillment_id: row.try_get("fulfillment_id")?,
                        quantity_milli: row.try_get("quantity_milli")?,
                        kind: row.try_get("kind")?,
                        fulfillment_state: row.try_get("fulfillment_state")?,
                        fulfillment_cost: row.try_get("fulfillment_cost")?,
                        fulfillment_quantity: row.try_get("fulfillment_quantity")?,
                        warehouse_id: row.try_get("warehouse_id")?,
                        product_id: row.try_get("product_id")?,
                    })
                })
                .collect()
        })
    }
    fn line_returned_before<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        line_id: &'a str,
    ) -> Fut<'a, i64> {
        Box::pin(async move {
            self.ready().await?;
            // Read kind pos_child_tail_lines_sum, byte-identical predicate.
            sqlx::query_scalar(
                "SELECT COALESCE(SUM(quantity_milli),0)::bigint FROM pos_lines WHERE fulfillment_id=$1 AND id<$2",
            )
            .bind(fulfillment_id)
            .bind(line_id)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(Into::into)
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn insert_room_charge_reversal<'a>(
        &'a mut self,
        sale_id: &'a str,
        company: &'a CompanyId,
        property_id: &'a str,
        original_entry_id: &'a str,
        reversal_entry_id: &'a str,
        reason: &'a str,
        restocked_lines_json: &'a str,
        restored_cost_minor: i64,
        wasted_cost_minor: i64,
        actor_id: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // Owner-write kind core_writeposroomchargereversals1_365,
            // byte-identical.
            sqlx::query(
                "INSERT INTO pos_room_charge_reversals(sale_id,company_id,property_id,original_entry_id,reversal_entry_id,reason,restocked_lines_json,restored_cost_minor,wasted_cost_minor,reversed_by,reversed_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
            )
            .bind(sale_id)
            .bind(company.as_str())
            .bind(property_id)
            .bind(original_entry_id)
            .bind(reversal_entry_id)
            .bind(reason)
            .bind(restocked_lines_json)
            .bind(restored_cost_minor)
            .bind(wasted_cost_minor)
            .bind(actor_id)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn complete_room_charge_sale<'a>(
        &'a mut self,
        sale_id: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            // Owner-write kind core_writepossales7_389, byte-identical.
            Ok(sqlx::query(
                "UPDATE pos_sales SET state='completed',table_id=NULL,version=version+1,updated_at=$1 WHERE id=$2",
            )
            .bind(now.get())
            .bind(sale_id)
            .execute(&mut *self.connection)
            .await?
            .rows_affected()
                == 1)
        })
    }
    fn touch_sale_after_reversal<'a>(
        &'a mut self,
        sale_id: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            // Owner-write kind core_writepossales6_369, byte-identical.
            Ok(
                sqlx::query("UPDATE pos_sales SET version=version+1,updated_at=$1 WHERE id=$2")
                    .bind(now.get())
                    .bind(sale_id)
                    .execute(&mut *self.connection)
                    .await?
                    .rows_affected()
                    == 1,
            )
        })
    }
}

// Keep the imported command type visible for public adapter documentation.
const _: Option<PosCommand> = None;
const _: Option<CashApproveInput> = None;

impl PgPosCommandRepository<'_> {
    /// Persist once, after composition has verified the exact Finance invoice
    /// and customer witness on this unit. Existing documents are never updated.
    pub async fn persist_sale_document(
        &mut self,
        request: &crate::domain::commands::PosSaleDocumentRequest,
        customer: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, Error> {
        use serde_json::Value;
        self.ready().await?;
        let sale:Value=sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT id,company_id,branch_id,party_id,number,currency,business_date,state,invoice_id,issuer_json,subtotal_minor,discount_minor,tax_minor,total_minor FROM pos_sales WHERE id=$1 AND company_id=$2 AND branch_id=$3) r").bind(&request.sale_id).bind(request.company_id.as_str()).bind(request.branch_id.as_str()).fetch_optional(&mut *self.connection).await?.ok_or_else(crate::domain::commands::not_found)?;
        let mut lines:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT l.id,l.sale_id,l.product_id,l.name,l.quantity_milli,l.price_minor,l.tax_bps,l.tax_inclusive,l.discount_minor,l.bill_discount_minor,l.subtotal_minor,l.tax_minor,l.modifiers_json,l.note FROM pos_lines l JOIN pos_sales s ON s.id=l.sale_id WHERE l.sale_id=$1 AND s.company_id=$2 AND s.branch_id=$3 ORDER BY l.id LIMIT 201) r").bind(&request.sale_id).bind(request.company_id.as_str()).bind(request.branch_id.as_str()).fetch_all(&mut *self.connection).await?;
        let charge = self.read_charge(&request.sale_id).await?;
        if let Some(charge) = charge.filter(|charge| charge.amounts.total_minor > 0) {
                lines.push(serde_json::json!({"id":format!("charge:{}",request.sale_id),"sale_id":request.sale_id,"product_id":null,"name":charge.label,"quantity_milli":1000,"price_minor":if charge.policy.tax_inclusive {charge.amounts.total_minor}else{charge.amounts.subtotal_minor},"tax_bps":charge.policy.tax_bps,"tax_inclusive":charge.policy.tax_inclusive,"discount_minor":0,"bill_discount_minor":0,"subtotal_minor":charge.amounts.subtotal_minor,"tax_minor":charge.amounts.tax_minor,"modifiers_json":"[]","note":format!("{} guests; approved bill policy",charge.guest_count)}));
        }
        let payments=sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT p.id,p.sale_id,p.method,p.state,p.amount_minor,p.tendered_minor,p.reference,p.refunded_minor FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id WHERE p.sale_id=$1 AND p.company_id=$2 AND s.company_id=$2 AND s.branch_id=$3 AND p.state='succeeded' ORDER BY p.created_at,p.id LIMIT 101) r").bind(&request.sale_id).bind(request.company_id.as_str()).bind(request.branch_id.as_str()).fetch_all(&mut *self.connection).await?;
        let snapshot = crate::domain::commands::build_pos_sale_document(
            request, sale, lines, payments, customer,
        )?;
        sqlx::query("INSERT INTO pos_sale_documents(sale_id,company_id,branch_id,snapshot_json,created_at) VALUES($1,$2,$3,$4::jsonb,$5)").bind(&request.sale_id).bind(request.company_id.as_str()).bind(request.branch_id.as_str()).bind(&snapshot).bind(request.now.get()).execute(&mut *self.connection).await?;
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn party(company: &str, kind: &str, status: &str, name: &str) -> FinanceParty {
        FinanceParty {
            company_id: company.to_owned(),
            kind: kind.to_owned(),
            status: status.to_owned(),
            name: name.to_owned(),
            phone: Some("+66 81-234".to_owned()),
            notification_email: Some("A@B.co".to_owned()),
        }
    }

    fn facts(parties: Vec<FinanceParty>) -> FinanceFacts {
        FinanceFacts {
            charts: Vec::new(),
            accounts: Vec::new(),
            parties,
        }
    }

    #[test]
    fn plain_repository_source_defaults_to_legacy() {
        assert!(matches!(FinanceSource::default(), FinanceSource::Legacy));
    }

    #[test]
    fn supplied_duplicate_matches_name_phone_and_email() {
        let supplied = facts(vec![party("co", "customer", "active", "  Acme Co ")]);
        assert!(supplied_duplicate_party(&supplied, "co", "acme co", "", "").is_some());
        assert!(supplied_duplicate_party(&supplied, "co", "other", "6681234", "").is_some());
        assert!(supplied_duplicate_party(&supplied, "co", "other", "", "a@b.co").is_some());
        assert!(supplied_duplicate_party(&supplied, "co", "other", "", "").is_none());
    }

    #[test]
    fn supplied_duplicate_respects_company_kind_and_status() {
        let supplied = facts(vec![
            party("other", "customer", "active", "Acme Co"),
            party("co", "supplier", "active", "Acme Co"),
            party("co", "customer", "inactive", "Acme Co"),
        ]);
        assert!(supplied_duplicate_party(&supplied, "co", "acme co", "6681234", "a@b.co").is_none());
    }

    #[test]
    fn supplied_duplicate_ignores_empty_phone_and_email() {
        let mut bare = party("co", "customer", "active", "Bare");
        bare.phone = None;
        bare.notification_email = None;
        let supplied = facts(vec![bare]);
        assert!(supplied_duplicate_party(&supplied, "co", "other", "", "").is_none());
    }
}
