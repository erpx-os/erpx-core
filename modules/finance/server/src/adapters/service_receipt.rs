//! Finance-owned controlled receipt creation. The outer native command retains
//! current IAM, purchase and Field lineage and owns commit/replay/audit/outbox.
use crate::{
    adapters::{
        field_service_invoice_read::{
            CurrentFinanceServiceInvoiceWorkspace, lock_service_invoice_sources,
            read_service_invoice_workspace,
        },
        service_receipt_money::{
            PreparedServiceReceiptMoney, RetainedServiceReceiptMoney,
            lock_service_receipt_money_sources, prepare_service_receipt_money,
        },
    },
    application::journal::FinanceActor,
    domain::service_receipt::*,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
type Error = PgTransactionError<BusinessError>;
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceReceiptCreateInput {
    pub kind: String,
    pub party_id: String,
    pub payment_number: String,
    pub payment_date: String,
    pub currency: String,
    pub amount: String,
    pub bank_account: String,
    pub settlement_invoice_id: String,
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "SERVICE_PAYMENT_SOURCE_CHANGED",
        "The controlled payment's original Service invoice changed. Refresh its source workflow.",
    )
    .into()
}
fn validate_create_input(input: &ServiceReceiptCreateInput) -> Result<i64, Error> {
    // Retained TS createPayment order: refund owner check, then setup, then
    // amount parsing, then the settlement-source decision.
    if input.kind == "refund" {
        return Err(BusinessError::invalid(
            "REFUND_OWNER_WORKFLOW_REQUIRED",
            "Prepare refunds from the approved customer return or refund obligation.",
        )
        .into());
    }
    if input.party_id.is_empty() || input.bank_account.is_empty() {
        return Err(BusinessError::invalid(
            "PAYMENT_SETUP_REQUIRED",
            "Select the customer or supplier and bank ledger account.",
        )
        .into());
    }
    let amount = service_receipt_amount(&input.amount)?;
    if input.kind != "receipt" {
        return Err(BusinessError::invalid(
            "PAYMENT_SETTLEMENT_SOURCE_INVALID",
            "Choose an open invoice for the same party, currency and payment amount.",
        )
        .into());
    }
    Ok(amount)
}
fn expected_payment(
    actor: &FinanceActor,
    id: &str,
    input: &ServiceReceiptCreateInput,
    amount: i64,
    at: i64,
) -> Value {
    json!({"id":id,"company_id":actor.company_id.as_str(),"party_id":input.party_id,"kind":"receipt","payment_number":input.payment_number,"payment_date":input.payment_date,"currency":input.currency,"amount_minor":amount,"outstanding_minor":amount,"bank_account":input.bank_account,"status":"draft","journal_id":null,"version":1,"created_by":actor.user_id.as_str(),"approved_by":null,"released_by":null,"created_at":at,"updated_at":at,"payment_slip_id":null,"fx_rate_micros":null,"base_amount_minor":null,"fx_journal_id":null,"withholding_assessment_id":null,"withheld_minor":0})
}
/// Acquire writer leases before the first source snapshot; a SHARE read then
/// payment/snapshot upgrade must not deadlock across different Companies.
pub async fn lock_service_receipt_sources(c: &mut PgConnection) -> Result<(), Error> {
    lock_service_receipt_money_sources(c).await?;
    sqlx::query("LOCK TABLE finance_payments IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut *c)
        .await?;
    lock_service_invoice_sources(c).await
}
async fn master_images(
    c: &mut PgConnection,
    actor: &FinanceActor,
    input: &ServiceReceiptCreateInput,
) -> Result<(Value, Value), Error> {
    let party:Option<Value>=sqlx::query_scalar("SELECT to_jsonb(p) FROM finance_parties p WHERE id=$1 AND company_id=$2 AND kind='customer' AND currency=$3 AND status='active' AND person_id IS NULL FOR SHARE")
        .bind(&input.party_id).bind(actor.company_id.as_str()).bind(&input.currency).fetch_optional(&mut *c).await?;
    let bank:Option<Value>=sqlx::query_scalar("SELECT to_jsonb(a) FROM finance_accounts a WHERE id=$1 AND company_id=$2 AND category='asset' AND control_kind='bank' AND currency=$3 AND status='active' FOR SHARE")
        .bind(&input.bank_account).bind(actor.company_id.as_str()).bind(&input.currency).fetch_optional(&mut *c).await?;
    Ok((party.ok_or_else(changed)?, bank.ok_or_else(changed)?))
}
async fn payment_image(
    c: &mut PgConnection,
    actor: &FinanceActor,
    id: &str,
) -> Result<Option<Value>, Error> {
    Ok(sqlx::query_scalar(
        "SELECT to_jsonb(p) FROM finance_payments p WHERE id=$1 AND company_id=$2 FOR UPDATE",
    )
    .bind(id)
    .bind(actor.company_id.as_str())
    .fetch_optional(c)
    .await?)
}
pub struct PreparedServiceReceiptCreate {
    actor: FinanceActor,
    id: String,
    input: ServiceReceiptCreateInput,
    amount: i64,
    at: i64,
    invoice: CurrentFinanceServiceInvoiceWorkspace,
    masters: (Value, Value),
    money: PreparedServiceReceiptMoney,
}
impl PreparedServiceReceiptCreate {
    pub fn input(&self) -> &ServiceReceiptCreateInput {
        &self.input
    }
    pub fn amount(&self) -> i64 {
        self.amount
    }
    async fn require_before(&self, c: &mut PgConnection) -> Result<(), Error> {
        self.invoice.require_current(c).await?;
        self.money.require_before(c).await?;
        if master_images(c, &self.actor, &self.input).await? != self.masters
            || payment_image(c, &self.actor, &self.id).await?.is_some()
        {
            return Err(changed());
        }
        Ok(())
    }
    pub async fn persist(
        self,
        c: &mut PgConnection,
    ) -> Result<RetainedServiceReceiptCreate, Error> {
        self.require_before(c).await?;
        let expected = expected_payment(&self.actor, &self.id, &self.input, self.amount, self.at);
        let money = self.money.persist(c).await?;
        sqlx::query("INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,created_by,created_at,updated_at)VALUES($1,$2,$3,'receipt',$4,$5,$6,$7,$7,$8,$9,$10,$10)")
            .bind(&self.id).bind(self.actor.company_id.as_str()).bind(&self.input.party_id).bind(&self.input.payment_number).bind(&self.input.payment_date).bind(&self.input.currency).bind(self.amount).bind(&self.input.bank_account).bind(self.actor.user_id.as_str()).bind(self.at).execute(&mut *c).await?;
        let retained = RetainedServiceReceiptCreate {
            actor: self.actor,
            id: self.id,
            input: self.input,
            invoice: self.invoice,
            masters: self.masters,
            money,
            expected,
        };
        retained.require_current(c).await?;
        super::service_receipt_runtime::mark(
            c,
            retained.actor.company_id.as_str(),
            &retained.id,
            &[],
        )
        .await?;
        Ok(retained)
    }
}
pub struct RetainedServiceReceiptCreate {
    actor: FinanceActor,
    id: String,
    input: ServiceReceiptCreateInput,
    invoice: CurrentFinanceServiceInvoiceWorkspace,
    masters: (Value, Value),
    money: RetainedServiceReceiptMoney,
    expected: Value,
}
impl RetainedServiceReceiptCreate {
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        self.invoice.require_current(c).await?;
        self.money.require_current(c).await?;
        if master_images(c, &self.actor, &self.input).await? != self.masters
            || payment_image(c, &self.actor, &self.id).await?.as_ref() != Some(&self.expected)
        {
            return Err(changed());
        }
        Ok(())
    }
}
pub async fn prepare_service_receipt_create(
    c: &mut PgConnection,
    actor: &FinanceActor,
    id: &str,
    input: &ServiceReceiptCreateInput,
    clock: &impl Clock,
) -> Result<PreparedServiceReceiptCreate, Error> {
    let amount = validate_create_input(input)?;
    let mut input = input.clone();
    input.currency = input.currency.to_uppercase();
    let invoice = read_service_invoice_workspace(c, actor, &input.settlement_invoice_id).await?;
    let row = &invoice.data().invoice;
    let text = |k| row.get(k).and_then(Value::as_str).ok_or_else(changed);
    validate_service_receipt_invoice(
        &ServiceReceiptInvoiceFacts {
            party: text("party_id")?,
            currency: text("currency")?,
            kind: text("kind")?,
            status: text("status")?,
            source_type: text("source_type")?,
            outstanding: row
                .get("outstanding_minor")
                .and_then(Value::as_i64)
                .ok_or_else(changed)?,
        },
        &input.party_id,
        &input.currency,
        amount,
    )?;
    let masters = master_images(c, actor, &input).await?;
    let money = prepare_service_receipt_money(
        c,
        &actor.company_id,
        id,
        &input.payment_date,
        &input.currency,
        amount,
        clock,
    )
    .await?;
    let at = clock.now().get();
    if !(0..=9_007_199_254_740_991).contains(&at) {
        return Err(changed());
    }
    let plan = PreparedServiceReceiptCreate {
        actor: actor.clone(),
        id: id.into(),
        input,
        amount,
        at,
        invoice,
        masters,
        money,
    };
    plan.require_before(c).await?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};

    fn business(error: Error) -> BusinessError {
        match error {
            PgTransactionError::Business(e) => e,
            PgTransactionError::Persistence(_) => panic!("expected business error"),
        }
    }
    fn input(kind: &str) -> ServiceReceiptCreateInput {
        ServiceReceiptCreateInput {
            kind: kind.into(),
            party_id: "customer".into(),
            payment_number: "FS-RECEIPT-1".into(),
            payment_date: "2026-11-01".into(),
            currency: "THB".into(),
            amount: "100.00".into(),
            bank_account: "receipt-bank".into(),
            settlement_invoice_id: "field-invoice-billing-key-1".into(),
        }
    }

    #[test]
    fn service_receipt_changed_pins_conflict_wire() {
        let error = business(changed());
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "SERVICE_PAYMENT_SOURCE_CHANGED");
        assert_eq!(
            error.message,
            "The controlled payment's original Service invoice changed. Refresh its source workflow."
        );
    }

    #[test]
    fn service_receipt_refund_requires_owner_workflow_before_setup_and_amount() {
        // Retained TS createPayment rejects refunds before the setup and
        // amount checks, even when no party or bank account was supplied.
        let mut missing = input("refund");
        missing.party_id = String::new();
        missing.bank_account = String::new();
        missing.amount = "not-money".into();
        let error = business(validate_create_input(&missing).unwrap_err());
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "REFUND_OWNER_WORKFLOW_REQUIRED");
        assert_eq!(
            error.message,
            "Prepare refunds from the approved customer return or refund obligation."
        );
        let complete = input("refund");
        assert_eq!(
            business(validate_create_input(&complete).unwrap_err()).code,
            "REFUND_OWNER_WORKFLOW_REQUIRED"
        );
    }

    #[test]
    fn service_receipt_setup_required_precedes_amount_and_kind() {
        for kind in ["receipt", "payment"] {
            let mut no_party = input(kind);
            no_party.party_id = String::new();
            no_party.amount = "0".into();
            let error = business(validate_create_input(&no_party).unwrap_err());
            assert_eq!(error.kind, FailureKind::InvalidInput, "{kind}");
            assert_eq!(error.code, "PAYMENT_SETUP_REQUIRED", "{kind}");
            assert_eq!(
                error.message, "Select the customer or supplier and bank ledger account.",
                "{kind}"
            );
            let mut no_bank = input(kind);
            no_bank.bank_account = String::new();
            assert_eq!(
                business(validate_create_input(&no_bank).unwrap_err()).code,
                "PAYMENT_SETUP_REQUIRED",
                "{kind}"
            );
        }
    }

    #[test]
    fn service_receipt_non_receipt_kind_is_settlement_invalid_after_amount() {
        // Amount parsing precedes the settlement decision, as in retained TS;
        // a payable kind can never settle this Field receivable source.
        let mut zero = input("payment");
        zero.amount = "0".into();
        assert_eq!(
            business(validate_create_input(&zero).unwrap_err()).code,
            "INVALID_PAYMENT_AMOUNT"
        );
        let mut scaled = input("payment");
        scaled.amount = "1.001".into();
        assert_eq!(
            business(validate_create_input(&scaled).unwrap_err()).code,
            "INVALID_MONEY"
        );
        let error = business(validate_create_input(&input("payment")).unwrap_err());
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "PAYMENT_SETTLEMENT_SOURCE_INVALID");
        assert_eq!(
            error.message,
            "Choose an open invoice for the same party, currency and payment amount."
        );
    }

    #[test]
    fn service_receipt_valid_receipt_amount_parses_minor_units() {
        assert_eq!(validate_create_input(&input("receipt")).unwrap(), 10_000);
        let mut cent = input("receipt");
        cent.amount = "0.01".into();
        assert_eq!(validate_create_input(&cent).unwrap(), 1);
        let mut max = input("receipt");
        max.amount = "90071992547409.91".into();
        assert_eq!(validate_create_input(&max).unwrap(), 9_007_199_254_740_991);
    }

    #[test]
    fn service_receipt_expected_payment_pins_draft_image() {
        let actor = FinanceActor {
            user_id: UserId::new("user-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
        };
        let expected = expected_payment(&actor, "pay-1", &input("receipt"), 10_000, 42);
        assert_eq!(expected.as_object().unwrap().len(), 24);
        assert_eq!(
            expected,
            json!({"id":"pay-1","company_id":"company","party_id":"customer","kind":"receipt","payment_number":"FS-RECEIPT-1","payment_date":"2026-11-01","currency":"THB","amount_minor":10000,"outstanding_minor":10000,"bank_account":"receipt-bank","status":"draft","journal_id":null,"version":1,"created_by":"user-1","approved_by":null,"released_by":null,"created_at":42,"updated_at":42,"payment_slip_id":null,"fx_rate_micros":null,"base_amount_minor":null,"fx_journal_id":null,"withholding_assessment_id":null,"withheld_minor":0})
        );
    }

    #[test]
    fn service_receipt_create_input_pins_camel_case_wire() {
        let value = serde_json::to_value(input("receipt")).unwrap();
        assert_eq!(
            value,
            json!({"kind":"receipt","partyId":"customer","paymentNumber":"FS-RECEIPT-1","paymentDate":"2026-11-01","currency":"THB","amount":"100.00","bankAccount":"receipt-bank","settlementInvoiceId":"field-invoice-billing-key-1"})
        );
    }
}
