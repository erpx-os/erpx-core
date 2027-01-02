use crate::application::payroll_run::{
    PayrollCommandRepository, SaveCalculationCommand, prepared, request_invalid,
};
use crate::domain::payroll_run::{
    CALCULATE_OPERATION, CalculatePayrollRunInput, PayrollCommandActor, PayrollRun, PayrollRunMode,
    PayrollTotals, calculate_payroll_item, calculated_item_id, calculation_digest_payload,
    not_found, require_calculation_ready,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, TimestampMillis};
use serde_json::Value;

fn validate_run_mode(run: &PayrollRun) -> Result<PayrollRunMode, BusinessError> {
    let mode = run.mode()?;
    if !matches!(
        run.status.as_str(),
        "draft" | "calculating" | "preview" | "failed"
    ) || matches!(mode, PayrollRunMode::FinalPay) && run.adjustment_of_run_id.is_some()
    {
        return Err(BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::Conflict,
            "PAYROLL_LOCKED",
            "Only an unapproved payroll preview can be recalculated.",
        ));
    }
    Ok(mode)
}

pub async fn calculate_payroll_run<R: PayrollCommandRepository>(
    actor: &PayrollCommandActor,
    run_id: &str,
    raw: &Value,
    key: &CommandKey,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<Value, R::Error> {
    actor.require_prepare(now)?;
    let input = CalculatePayrollRunInput::parse(raw)?;
    let (request_hash, prior) =
        prepared(actor, repository, key, CALCULATE_OPERATION, run_id, &input).await?;
    if let Some(result) = prior {
        return Ok(result);
    }
    let run = repository
        .run(&actor.company_id, run_id)
        .await?
        .ok_or_else(not_found)?;
    run.validate(&actor.company_id)?;
    let mode = validate_run_mode(&run)?;
    if run.adjustment_of_run_id.is_some() {
        return Err(BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::Unavailable,
            "PAYROLL_ADJUSTMENT_COMMAND_REQUIRED",
            "Additional-pay adjustments are not part of the native run calculation command.",
        )
        .into());
    }
    if !matches!(
        mode,
        PayrollRunMode::Preview | PayrollRunMode::FinalPay | PayrollRunMode::Production
    ) {
        return Err(request_invalid().into());
    }
    let context = repository.calculation_context(&run).await?;
    require_calculation_ready(&run, &context)?;
    let mut items = Vec::with_capacity(context.inputs.len());
    for input in &context.inputs {
        items.push(calculate_payroll_item(input, &run)?);
    }
    let mut totals = PayrollTotals {
        gross_minor: 0,
        deductions_minor: 0,
        employer_cost_minor: 0,
        net_minor: 0,
        headcount: items.len() as i64,
    };
    for item in &items {
        totals.gross_minor = totals
            .gross_minor
            .checked_add(item.gross_minor)
            .ok_or_else(|| {
                BusinessError::invalid("MONEY_OVERFLOW", "Payroll exceeds supported precision.")
            })?;
        totals.deductions_minor = totals
            .deductions_minor
            .checked_add(item.deductions_minor)
            .ok_or_else(|| {
                BusinessError::invalid("MONEY_OVERFLOW", "Payroll exceeds supported precision.")
            })?;
        totals.employer_cost_minor = totals
            .employer_cost_minor
            .checked_add(item.employer_cost_minor)
            .ok_or_else(|| {
                BusinessError::invalid("MONEY_OVERFLOW", "Payroll exceeds supported precision.")
            })?;
        totals.net_minor = totals
            .net_minor
            .checked_add(item.net_minor)
            .ok_or_else(|| {
                BusinessError::invalid("MONEY_OVERFLOW", "Payroll exceeds supported precision.")
            })?;
    }
    totals.validate()?;
    for (index, item) in items.iter_mut().enumerate() {
        item.id = calculated_item_id(key.as_str(), index);
    }
    let digest = repository
        .request_hash(&calculation_digest_payload(&items))
        .await?;
    repository
        .save_calculation(
            &actor.company_id,
            &SaveCalculationCommand {
                run_id,
                key: key.as_str(),
                request_hash: &request_hash,
                items: &items,
                totals: &totals,
                digest: &digest,
                now: now.get(),
            },
        )
        .await
}
