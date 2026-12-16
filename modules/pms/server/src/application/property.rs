//! Native PMS property configuration orchestration.
//!
//! The repository owns only PMS rows under the caller's serializable
//! unit. Cross-owner facts stay behind [`PmsPropertyPorts`]: the
//! organization branch check, the Finance accounting bootstrap
//! preparation and setup validation, Finance/Commerce reference
//! validation, and the booking publish gates (email configuration,
//! attachment publications, Stripe connection). Composition binds the
//! current implementations; this use case mints no authority, Company,
//! permission or staff label.
use crate::application::room_board::PmsBoardFuture;
use crate::domain::property::{
    PmsAccountIds, PmsAccountingBootstrapInput, PmsAccountingSaveInput, PmsBookingImageInput,
    PmsPropertyActor, PmsPropertyCommand, PmsPropertyFacts, PmsPropertyInput, PmsPropertyOperation,
    PmsPropertyPlan, PmsPropertyResult, PmsPropertySetupValidation, created_property_id, invalid,
    plan_property, plan_property_create, setup_validation,
};
use crate::domain::room_board::not_found;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;

pub trait PmsPropertyRepository: Send {
    type Error: From<BusinessError> + Send;
    /// The caller-unit connection cross-owner ports run on. The
    /// PostgreSQL repository returns its borrowed connection;
    /// in-memory fakes return `None` and their ports ignore it.
    fn connection(&mut self) -> Option<&mut PgConnection>;
    /// Replay one committed receipt for this exact command key. A mismatched
    /// request hash is an idempotency conflict, never a second write.
    fn replay<'a>(
        &'a mut self,
        key: &'a CommandKey,
        request_hash: &'a str,
        command: &'a PmsPropertyCommand,
    ) -> PmsBoardFuture<'a, Option<PmsPropertyResult>, Self::Error>;
    /// Lock the property row and load every PMS fact this command needs.
    /// Never called for `property.create` (no property row exists yet).
    fn load<'a>(
        &'a mut self,
        actor: &'a PmsPropertyActor,
        command: &'a PmsPropertyCommand,
    ) -> PmsBoardFuture<'a, PmsPropertyFacts, Self::Error>;
    /// Persist the planned property row (insert for `property.create`),
    /// version, receipt, audit and outbox together in the caller's
    /// serializable transaction.
    fn commit<'a>(
        &'a mut self,
        actor: &'a PmsPropertyActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        plan: PmsPropertyPlan,
        now: i64,
    ) -> PmsBoardFuture<'a, PmsPropertyResult, Self::Error>;
}

/// Facts for the retained snapshot-wide party/item reference validation.
#[derive(Clone, Debug)]
pub struct PmsPropertyReferenceFacts {
    pub property_id: String,
    pub company_id: String,
    pub branch_id: String,
    pub currency: String,
}

/// Facts for the retained `booking.save` publish gates. `config_json` is
/// the planned config document (booking settings plus fee/online
/// approval state); the implementation reads rate collection policies
/// and image publications itself inside the caller's unit.
#[derive(Clone, Debug)]
pub struct PmsBookingPublishFacts {
    pub company_id: String,
    pub property_id: String,
    pub config_json: String,
}

/// Cross-owner ports composition binds for this family. Implementations
/// return the retained error codes (`PMS_BRANCH_NOT_FOUND`,
/// `PMS_CHART_INVALID`, `PMS_ACCOUNT_INVALID`, `PMS_PARTY_INVALID`,
/// `PMS_ITEM_SCOPE`, `PMS_EMAIL_REQUIRED`, `PMS_FEE_ACCOUNT_REQUIRED`,
/// `PMS_IMAGE_NOT_PUBLIC`, `PMS_ONLINE_ACCOUNTING_REQUIRED`,
/// `PMS_PAYMENT_UNAVAILABLE`) exactly as the retained application layer
/// raises them.
pub trait PmsPropertyPorts: Send {
    type Error: Send;
    /// Retained `readOrganizationNodes2`: the branch belongs to the company.
    fn branch_exists<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        company_id: &'a str,
        branch_id: &'a str,
    ) -> PmsBoardFuture<'a, bool, Self::Error>;
    /// Retained Finance `preparePmsAccounting`: lock the THB chart and
    /// resolve (creating where absent) one account per category.
    fn prepare_bootstrap<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        company_id: &'a str,
        input: &'a PmsAccountingBootstrapInput,
    ) -> PmsBoardFuture<'a, PmsAccountingSaveInput, Self::Error>;
    /// Retained `validateReferences` party/item scope checks.
    fn validate_references<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        facts: &'a PmsPropertyReferenceFacts,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    /// Retained `validSetup` chart/account validation over planned facts.
    fn validate_setup<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        property_id: &'a str,
        company_id: &'a str,
        validation: &'a PmsPropertySetupValidation,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    /// Retained `booking.save` publish gates (email env, fee approval,
    /// public images, online accounting approval, Stripe sandbox).
    fn booking_publish_gates<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        facts: &'a PmsBookingPublishFacts,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "The retained result is unavailable.",
    )
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

/// Operations the retained application layer follows with `validSetup`.
fn validates_setup(operation: PmsPropertyOperation) -> bool {
    matches!(
        operation,
        PmsPropertyOperation::AccountingSave
            | PmsPropertyOperation::AccountingBootstrap
            | PmsPropertyOperation::AccountingApprove
            | PmsPropertyOperation::OnlineAccountingPrepare
            | PmsPropertyOperation::OnlineAccountingApprove
            | PmsPropertyOperation::PropertyEnable
    )
}

/// Execute one retained property configuration command as one idempotent
/// owner command.
pub async fn pms_property<R, P>(
    actor: &PmsPropertyActor,
    key: &CommandKey,
    command: &PmsPropertyCommand,
    repository: &mut R,
    ports: &mut P,
    now: i64,
) -> Result<PmsPropertyResult, R::Error>
where
    R: PmsPropertyRepository,
    P: PmsPropertyPorts,
    R::Error: From<P::Error>,
{
    actor.require_command(command.operation(), now)?;
    // Retained application-only gate: bootstrap also needs Finance write.
    if command.operation() == PmsPropertyOperation::AccountingBootstrap
        && !actor.board.has("finance.write")
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        )
        .into());
    }
    let mut normalized = command.clone();
    normalized.normalize();
    normalized.validate()?;
    let request_hash = property_request_hash(actor, &normalized)?;
    let operation = command.operation();

    if operation.is_create() {
        let id = created_property_id(key);
        if let Some(result) = repository.replay(key, &request_hash, &normalized).await? {
            if result.id != id || result.property_id != id || result.version != 1 {
                return Err(idempotency_conflict().into());
            }
            return Ok(result);
        }
        let PmsPropertyInput::Create(input) = &normalized.input else {
            return Err(invalid().into());
        };
        if actor
            .board
            .branch_id
            .as_ref()
            .is_some_and(|branch| branch != &input.branch_id)
        {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "PMS_BRANCH_NOT_FOUND",
                "Branch not found",
            )
            .into());
        }
        if !ports
            .branch_exists(
                repository.connection(),
                &actor.board.company_id,
                &input.branch_id,
            )
            .await?
        {
            return Err(BusinessError::invalid(
                "PMS_BRANCH_NOT_FOUND",
                "Select a branch of this company",
            )
            .into());
        }
        let plan = plan_property_create(actor, key, &normalized)?;
        return repository
            .commit(actor, key, &request_hash, plan, now)
            .await;
    }

    if let Some(result) = repository.replay(key, &request_hash, &normalized).await? {
        if result.property_id != normalized.property_id
            || result.id != normalized.property_id
            || result.version != normalized.expected_version + 1
        {
            return Err(idempotency_conflict().into());
        }
        return Ok(result);
    }
    let facts = repository.load(actor, &normalized).await?;
    if facts.property.id != normalized.property_id
        || facts.property.company_id != actor.board.company_id
    {
        return Err(not_found().into());
    }
    // Retained bootstrap order: entry freeze, Finance preparation, then
    // the pending-payment freeze shared with `accounting.save`.
    let mut effective = normalized.clone();
    if operation == PmsPropertyOperation::AccountingBootstrap {
        if facts.has_entries {
            return Err(conflict(
                "PMS_ACCOUNTING_IN_USE",
                "Accounting is frozen after financial activity.",
            )
            .into());
        }
        let PmsPropertyInput::AccountingBootstrap(input) = &normalized.input else {
            return Err(invalid().into());
        };
        let prepared = ports
            .prepare_bootstrap(repository.connection(), &actor.board.company_id, input)
            .await?;
        effective.input = PmsPropertyInput::AccountingSave(prepared);
    }
    if matches!(
        operation,
        PmsPropertyOperation::AccountingSave | PmsPropertyOperation::AccountingBootstrap
    ) && facts.booking_payment_pending
    {
        return Err(conflict(
            "PMS_PAYMENT_PENDING",
            "Accounting is frozen while online payment is pending",
        )
        .into());
    }
    let plan = plan_property(actor, &facts, &effective)?;
    if let PmsPropertyInput::BookingSave(settings) = &effective.input {
        if settings.published {
            ports
                .booking_publish_gates(
                    repository.connection(),
                    &PmsBookingPublishFacts {
                        company_id: actor.board.company_id.clone(),
                        property_id: plan.result.property_id.clone(),
                        config_json: plan.config_json.clone(),
                    },
                )
                .await?;
        }
    }
    let planned: serde_json::Value =
        serde_json::from_str(&plan.config_json).unwrap_or(serde_json::Value::Null);
    ports
        .validate_references(
            repository.connection(),
            &PmsPropertyReferenceFacts {
                property_id: plan.result.property_id.clone(),
                company_id: actor.board.company_id.clone(),
                branch_id: facts.property.branch_id.clone(),
                currency: planned
                    .get("currency")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            },
        )
        .await?;
    if validates_setup(operation) {
        let validation = setup_validation(&plan.config_json)?;
        ports
            .validate_setup(
                repository.connection(),
                &plan.result.property_id,
                &actor.board.company_id,
                &validation,
            )
            .await?;
    }
    repository
        .commit(actor, key, &request_hash, plan, now)
        .await
}

/// Stable request fingerprint used by the command receipt. It covers the
/// same actor (including linked-person aliases), Company/branch scope,
/// operation, target property and bounded input as the retained receipt.
pub fn property_request_hash(
    actor: &PmsPropertyActor,
    command: &PmsPropertyCommand,
) -> Result<String, BusinessError> {
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Fingerprint<'a> {
        actor: &'a str,
        assignment: &'a str,
        role: &'a str,
        revision: i64,
        assignment_version: i64,
        person_ids: &'a [String],
        company: &'a str,
        branch: Option<&'a str>,
        department: Option<&'a str>,
        operation: &'a str,
        record_id: &'a str,
        input: Input<'a>,
    }
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Accounts<'a> {
        cash: &'a str,
        bank: &'a str,
        edc: &'a str,
        receivable: &'a str,
        advance: &'a str,
        deposit: &'a str,
        revenue: &'a str,
        service: &'a str,
        tax: &'a str,
        prepaid_tax: &'a str,
        inventory: &'a str,
        consumption: &'a str,
        commission: &'a str,
        cash_difference: &'a str,
    }
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Image<'a> {
        publication_id: &'a str,
        alt: &'a str,
    }
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct RoomContent<'a> {
        type_id: &'a str,
        description: &'a str,
        images: Option<Vec<Image<'a>>>,
        beds: Option<&'a str>,
        size_sqm: Option<f64>,
        amenities: Option<&'a str>,
    }
    fn accounts<'a>(value: &'a PmsAccountIds) -> Accounts<'a> {
        Accounts {
            cash: &value.cash,
            bank: &value.bank,
            edc: &value.edc,
            receivable: &value.receivable,
            advance: &value.advance,
            deposit: &value.deposit,
            revenue: &value.revenue,
            service: &value.service,
            tax: &value.tax,
            prepaid_tax: &value.prepaid_tax,
            inventory: &value.inventory,
            consumption: &value.consumption,
            commission: &value.commission,
            cash_difference: &value.cash_difference,
        }
    }
    fn images<'a>(value: &'a [PmsBookingImageInput]) -> Vec<Image<'a>> {
        value
            .iter()
            .map(|image| Image {
                publication_id: &image.publication_id,
                alt: &image.alt,
            })
            .collect()
    }
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase", tag = "kind")]
    enum Input<'a> {
        #[serde(rename = "property.create")]
        Create {
            name: &'a str,
            branch_id: &'a str,
            business_date: &'a str,
        },
        #[serde(rename = "property.save")]
        PropertySave {
            name: &'a str,
            country: &'a str,
            timezone: &'a str,
            check_in: &'a str,
            check_out: &'a str,
            cancellation_policy: &'a str,
        },
        #[serde(rename = "accounting.save")]
        AccountingSave {
            chart_id: &'a str,
            accounts: Accounts<'a>,
            tax_bps: i64,
            service_bps: i64,
            tax_inclusive: bool,
            advance_tax: bool,
        },
        #[serde(rename = "accounting.bootstrap")]
        AccountingBootstrap {
            chart_id: &'a str,
            accounts: Vec<(String, String)>,
            tax_bps: i64,
            service_bps: i64,
            tax_inclusive: bool,
            advance_tax: bool,
            finance_reviewed: bool,
        },
        #[serde(rename = "booking.save")]
        BookingSave {
            published: bool,
            description: &'a str,
            address: &'a str,
            contact_email: &'a str,
            contact_phone: &'a str,
            cancellation_days: i64,
            cancellation_time: &'a str,
            images: Option<Vec<Image<'a>>>,
            room_content: Vec<RoomContent<'a>>,
            rate_ids: &'a [String],
        },
        #[serde(rename = "booking.retry_email")]
        BookingRetryEmail { id: &'a str },
        #[serde(rename = "booking_fees.prepare")]
        BookingFeesPrepare { account: &'a str },
        #[serde(rename = "booking_fees.approve")]
        BookingFeesApprove,
        #[serde(rename = "online_accounting.prepare")]
        OnlineAccountingPrepare {
            refund_payable: &'a str,
            unallocated: &'a str,
        },
        #[serde(rename = "online_accounting.approve")]
        OnlineAccountingApprove,
        #[serde(rename = "accounting.approve")]
        AccountingApprove,
        #[serde(rename = "property.enable")]
        PropertyEnable,
    }
    let input = match &command.input {
        PmsPropertyInput::Create(input) => Input::Create {
            name: &input.name,
            branch_id: &input.branch_id,
            business_date: &input.business_date,
        },
        PmsPropertyInput::PropertySave(input) => Input::PropertySave {
            name: &input.name,
            country: &input.country,
            timezone: &input.timezone,
            check_in: &input.check_in,
            check_out: &input.check_out,
            cancellation_policy: &input.cancellation_policy,
        },
        PmsPropertyInput::AccountingSave(input) => Input::AccountingSave {
            chart_id: &input.chart_id,
            accounts: accounts(&input.accounts),
            tax_bps: input.tax_bps,
            service_bps: input.service_bps,
            tax_inclusive: input.tax_inclusive,
            advance_tax: input.advance_tax,
        },
        PmsPropertyInput::AccountingBootstrap(input) => {
            let mut pairs = input.accounts.clone();
            pairs.sort();
            Input::AccountingBootstrap {
                chart_id: &input.chart_id,
                accounts: pairs,
                tax_bps: input.tax_bps,
                service_bps: input.service_bps,
                tax_inclusive: input.tax_inclusive,
                advance_tax: input.advance_tax,
                finance_reviewed: input.finance_reviewed,
            }
        }
        PmsPropertyInput::BookingSave(input) => Input::BookingSave {
            published: input.published,
            description: &input.description,
            address: &input.address,
            contact_email: &input.contact_email,
            contact_phone: &input.contact_phone,
            cancellation_days: input.cancellation_days,
            cancellation_time: &input.cancellation_time,
            images: input.images.as_ref().map(|value| images(value)),
            room_content: input
                .room_content
                .iter()
                .map(|room| RoomContent {
                    type_id: &room.type_id,
                    description: &room.description,
                    images: room.images.as_ref().map(|value| images(value)),
                    beds: room.beds.as_deref(),
                    size_sqm: room.size_sqm,
                    amenities: room.amenities.as_deref(),
                })
                .collect(),
            rate_ids: &input.rate_ids,
        },
        PmsPropertyInput::BookingRetryEmail(input) => Input::BookingRetryEmail { id: &input.id },
        PmsPropertyInput::BookingFeesPrepare(input) => Input::BookingFeesPrepare {
            account: &input.account,
        },
        PmsPropertyInput::BookingFeesApprove => Input::BookingFeesApprove,
        PmsPropertyInput::OnlineAccountingPrepare(input) => Input::OnlineAccountingPrepare {
            refund_payable: &input.refund_payable,
            unallocated: &input.unallocated,
        },
        PmsPropertyInput::OnlineAccountingApprove => Input::OnlineAccountingApprove,
        PmsPropertyInput::AccountingApprove => Input::AccountingApprove,
        PmsPropertyInput::PropertyEnable => Input::PropertyEnable,
    };
    let value = Fingerprint {
        actor: &actor.board.user_id,
        assignment: &actor.assignment_id,
        role: &actor.role,
        revision: actor.revision,
        assignment_version: actor.assignment_version,
        person_ids: &actor.person_ids,
        company: &actor.board.company_id,
        branch: actor.board.branch_id.as_deref(),
        department: actor.board.department_id.as_deref(),
        operation: command.operation().as_str(),
        record_id: &command.property_id,
        input,
    };
    let payload = serde_json::to_vec(&value).map_err(|_| invalid())?;
    Ok(format!("{:x}", Sha256::digest(payload)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::property::{
        PmsPropertyCreateInput, PmsPropertyReadiness, PmsPropertySaveInput, default_config_json,
    };
    use crate::domain::room_board::{PmsBoardActor, PmsPropertyRow};
    use serde_json::json;

    const NOW: i64 = 5_000;

    fn actor() -> PmsPropertyActor {
        PmsPropertyActor {
            board: PmsBoardActor {
                user_id: "manager".into(),
                company_id: "company".into(),
                branch_id: Some("north".into()),
                department_id: None,
                permissions: vec![
                    "pms.read".into(),
                    "pms.configure".into(),
                    "pms.accounting.prepare".into(),
                    "finance.write".into(),
                ],
                modules: vec!["pms".into()],
                expires_at: 10_000,
            },
            assignment_id: "assignment".into(),
            role: "manager".into(),
            revision: 1,
            assignment_version: 1,
            person_ids: Vec::new(),
        }
    }

    fn command() -> PmsPropertyCommand {
        PmsPropertyCommand {
            operation: PmsPropertyOperation::PropertySave,
            property_id: "property".into(),
            expected_version: 3,
            input: PmsPropertyInput::PropertySave(PmsPropertySaveInput {
                name: "Hotel".into(),
                country: "TH".into(),
                timezone: "Asia/Bangkok".into(),
                check_in: "14:00".into(),
                check_out: "12:00".into(),
                cancellation_policy: String::new(),
            }),
        }
    }

    struct FakePorts;

    impl PmsPropertyPorts for FakePorts {
        type Error = BusinessError;

        fn branch_exists<'a>(
            &'a mut self,
            _connection: Option<&'a mut PgConnection>,
            _company_id: &'a str,
            _branch_id: &'a str,
        ) -> PmsBoardFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }

        fn prepare_bootstrap<'a>(
            &'a mut self,
            _connection: Option<&'a mut PgConnection>,
            _company_id: &'a str,
            input: &'a PmsAccountingBootstrapInput,
        ) -> PmsBoardFuture<'a, PmsAccountingSaveInput, Self::Error> {
            Box::pin(async move {
                let resolve = |key: &str| {
                    input
                        .accounts
                        .iter()
                        .find(|(name, _)| name == key)
                        .map(|(_, value)| value.clone())
                        .filter(|value| !value.is_empty())
                        .unwrap_or_else(|| format!("prepared-{key}"))
                };
                Ok(PmsAccountingSaveInput {
                    chart_id: input.chart_id.clone(),
                    accounts: PmsAccountIds {
                        cash: resolve("cash"),
                        bank: resolve("bank"),
                        edc: resolve("edc"),
                        receivable: resolve("receivable"),
                        advance: resolve("advance"),
                        deposit: resolve("deposit"),
                        revenue: resolve("revenue"),
                        service: resolve("service"),
                        tax: resolve("tax"),
                        prepaid_tax: resolve("prepaidTax"),
                        inventory: resolve("inventory"),
                        consumption: resolve("consumption"),
                        commission: resolve("commission"),
                        cash_difference: resolve("cashDifference"),
                    },
                    tax_bps: input.tax_bps,
                    service_bps: input.service_bps,
                    tax_inclusive: input.tax_inclusive,
                    advance_tax: input.advance_tax,
                })
            })
        }

        fn validate_references<'a>(
            &'a mut self,
            _connection: Option<&'a mut PgConnection>,
            _facts: &'a PmsPropertyReferenceFacts,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async move { Ok(()) })
        }

        fn validate_setup<'a>(
            &'a mut self,
            _connection: Option<&'a mut PgConnection>,
            _property_id: &'a str,
            _company_id: &'a str,
            _validation: &'a PmsPropertySetupValidation,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async move { Ok(()) })
        }

        fn booking_publish_gates<'a>(
            &'a mut self,
            _connection: Option<&'a mut PgConnection>,
            _facts: &'a PmsBookingPublishFacts,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async move { Ok(()) })
        }
    }

    struct FakeRepository {
        replayed: Option<PmsPropertyResult>,
        facts: Option<PmsPropertyFacts>,
        loads: usize,
        commits: usize,
        committed_create: bool,
    }

    impl PmsPropertyRepository for FakeRepository {
        type Error = BusinessError;

        fn connection(&mut self) -> Option<&mut PgConnection> {
            None
        }

        fn replay<'a>(
            &'a mut self,
            _key: &'a CommandKey,
            _request_hash: &'a str,
            _command: &'a PmsPropertyCommand,
        ) -> PmsBoardFuture<'a, Option<PmsPropertyResult>, Self::Error> {
            Box::pin(async move { Ok(self.replayed.clone()) })
        }

        fn load<'a>(
            &'a mut self,
            _actor: &'a PmsPropertyActor,
            _command: &'a PmsPropertyCommand,
        ) -> PmsBoardFuture<'a, PmsPropertyFacts, Self::Error> {
            Box::pin(async move {
                self.loads += 1;
                Ok(self.facts.clone().unwrap())
            })
        }

        fn commit<'a>(
            &'a mut self,
            _actor: &'a PmsPropertyActor,
            _key: &'a CommandKey,
            _request_hash: &'a str,
            plan: PmsPropertyPlan,
            _now: i64,
        ) -> PmsBoardFuture<'a, PmsPropertyResult, Self::Error> {
            Box::pin(async move {
                self.commits += 1;
                self.committed_create = plan.create.is_some();
                Ok(plan.result)
            })
        }
    }

    fn facts() -> PmsPropertyFacts {
        PmsPropertyFacts {
            property: PmsPropertyRow {
                id: "property".into(),
                company_id: "company".into(),
                branch_id: "north".into(),
                name: "Hotel".into(),
                business_date: "2026-11-04".into(),
                state: "setup".into(),
                config_json: default_config_json(),
                version: 3,
            },
            has_entries: false,
            booking_payment_pending: false,
            readiness: PmsPropertyReadiness::default(),
            rates: Vec::new(),
            room_types: Vec::new(),
        }
    }

    fn key() -> CommandKey {
        CommandKey::new("property-command-0001").unwrap()
    }

    #[tokio::test]
    async fn executes_load_then_commit() {
        let mut repository = FakeRepository {
            replayed: None,
            facts: Some(facts()),
            loads: 0,
            commits: 0,
            committed_create: false,
        };
        let mut ports = FakePorts;
        let result = pms_property(
            &actor(),
            &key(),
            &command(),
            &mut repository,
            &mut ports,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(result.version, 4);
        assert_eq!(result.id, "property");
        assert_eq!(repository.loads, 1);
        assert_eq!(repository.commits, 1);
        assert!(!repository.committed_create);
    }

    #[tokio::test]
    async fn replays_without_load_or_commit() {
        let mut repository = FakeRepository {
            replayed: Some(PmsPropertyResult {
                id: "property".into(),
                property_id: "property".into(),
                version: 4,
            }),
            facts: None,
            loads: 0,
            commits: 0,
            committed_create: false,
        };
        let mut ports = FakePorts;
        let result = pms_property(
            &actor(),
            &key(),
            &command(),
            &mut repository,
            &mut ports,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(result.version, 4);
        assert_eq!(repository.loads, 0);
        assert_eq!(repository.commits, 0);
    }

    #[tokio::test]
    async fn create_skips_load_and_commits_insert() {
        let mut repository = FakeRepository {
            replayed: None,
            facts: None,
            loads: 0,
            commits: 0,
            committed_create: false,
        };
        let mut ports = FakePorts;
        let command = PmsPropertyCommand {
            operation: PmsPropertyOperation::PropertyCreate,
            property_id: String::new(),
            expected_version: 0,
            input: PmsPropertyInput::Create(PmsPropertyCreateInput {
                name: "Seaside".into(),
                branch_id: "north".into(),
                business_date: "2026-11-04".into(),
            }),
        };
        let result = pms_property(&actor(), &key(), &command, &mut repository, &mut ports, NOW)
            .await
            .unwrap();
        assert_eq!(result.version, 1);
        assert_eq!(result.id, created_property_id(&key()));
        assert_eq!(repository.loads, 0);
        assert_eq!(repository.commits, 1);
        assert!(repository.committed_create);
        let _ = json!(true);
    }

    #[test]
    fn hash_covers_input() {
        let actor = actor();
        let first = property_request_hash(&actor, &command()).unwrap();
        let mut other = command();
        other.input = PmsPropertyInput::AccountingBootstrap(PmsAccountingBootstrapInput {
            chart_id: "chart-1".into(),
            accounts: vec![("cash".into(), "acct-cash".into())],
            tax_bps: 0,
            service_bps: 0,
            tax_inclusive: false,
            advance_tax: true,
            finance_reviewed: true,
        });
        other.operation = PmsPropertyOperation::AccountingBootstrap;
        assert_ne!(first, property_request_hash(&actor, &other).unwrap());
        assert_eq!(first, property_request_hash(&actor, &command()).unwrap());
    }
}
