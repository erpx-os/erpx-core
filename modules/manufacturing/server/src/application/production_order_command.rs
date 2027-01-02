//! Native Manufacturing production order command application.
//!
//! Ports `changeManufacturingOrder` from the retained TypeScript application
//! for the actions the TS route still owns (`reserve`, `report`, `fail-qc`,
//! `rework`, `complete-operation`). Validation order, transition codes and
//! messages, attachment-purpose gating and the `{id,status,version,journalId}`
//! result shape match the retained application. Replay, the serializable
//! commit, posting preparation and attachment binding stay composition ports:
//! the returned [`OrderCommandPlan`] carries every computed fact those ports
//! need (reservations, output report, posting phase, operation event,
//! attachment binding) and `journalId` stays null until composition prepares
//! the posting. Native-owned actions (`issue`, `pass-qc`, `cancel`, `scrap`)
//! fail closed with `NATIVE_MANUFACTURING_REQUIRED`, exactly as the retained
//! application does when one reaches it.
use crate::domain::production_order_command::{
    OrderAction, OrderCommand, ProductionOrderActor, attachment_action_invalid,
    attachment_purpose_invalid, independent_conflict, invalid_transition, native_required,
    operation_not_found, order_not_found, output_required, serial_invalid, utc_date,
    version_conflict,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;

pub type ProductionOrderFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// The scoped order row the retained application reads before any command.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScopedOrder {
    pub status: String,
    pub version: i64,
    pub specification_id: Option<String>,
    pub planned_quantity_milli: i64,
    pub batch_quantity_milli: i64,
    pub warehouse_id: Option<String>,
    pub labor_cost_minor: i64,
    pub overhead_cost_minor: i64,
    pub output_tracking_mode: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SpecificationLine {
    pub product_id: String,
    pub quantity_milli: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReservationRow {
    pub expires_at: i64,
    pub consumed_milli: i64,
    pub released_milli: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoutingOperation {
    pub id: String,
    pub ordinal: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttachmentSetRow {
    pub purpose_key: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
}

/// Owner port injected by composition. Reads run on the caller-owned Holding
/// connection inside the command unit; no method opens a transaction.
pub trait ProductionOrderRepository: Send {
    type Error: From<BusinessError> + Send;

    fn scoped_order<'a>(
        &'a mut self,
        order_id: &'a str,
        company: &'a CompanyId,
        branch_id: Option<&'a str>,
    ) -> ProductionOrderFuture<'a, Option<ScopedOrder>, Self::Error>;
    fn order_specification_lines<'a>(
        &'a mut self,
        specification_id: Option<&'a str>,
    ) -> ProductionOrderFuture<'a, Vec<SpecificationLine>, Self::Error>;
    fn order_reservations<'a>(
        &'a mut self,
        order_id: &'a str,
    ) -> ProductionOrderFuture<'a, Vec<ReservationRow>, Self::Error>;
    fn current_report_actor<'a>(
        &'a mut self,
        order_id: &'a str,
        expected_version: i64,
    ) -> ProductionOrderFuture<'a, Option<String>, Self::Error>;
    fn operation<'a>(
        &'a mut self,
        operation_id: &'a str,
        specification_id: Option<&'a str>,
    ) -> ProductionOrderFuture<'a, Option<RoutingOperation>, Self::Error>;
    fn attachment_sets<'a>(
        &'a mut self,
        company: &'a CompanyId,
        attachment_set_ids: &'a [String],
    ) -> ProductionOrderFuture<'a, Vec<AttachmentSetRow>, Self::Error>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MaterialRequirement {
    pub product_id: String,
    pub required_milli: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OutputReportPlan {
    pub output_milli: i64,
    pub scrap_milli: i64,
    pub labor_cost_minor_total: i64,
    pub overhead_cost_minor_total: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PostingPlan {
    pub phase: &'static str,
    pub entry_date: String,
    pub labor_minor: i64,
    pub overhead_minor: i64,
    pub order_version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperationEventPlan {
    pub operation_id: String,
    pub ordinal: i64,
    pub labor_minutes: i64,
    pub machine_minutes: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttachmentBindingPlan {
    pub binding_id: String,
    pub binding_type: String,
    pub target_type: &'static str,
    pub target_id: String,
    pub expected_target_version: i64,
    pub purpose_key: &'static str,
    pub component_kind: &'static str,
    pub component_ref: &'static str,
    pub attachment_set_ids: Vec<String>,
}

/// The validated command plan composition executes inside its serializable
/// purchased-command unit. Purchased admission uses `operation`, `permission`,
/// `purpose` and `capabilities` exactly as the retained adapter computes them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OrderCommandPlan {
    pub order_id: String,
    pub action: OrderAction,
    pub status: &'static str,
    pub version: i64,
    pub journal_id: Option<String>,
    pub operation: String,
    pub permission: &'static str,
    pub purpose: &'static str,
    pub capabilities: Vec<&'static str>,
    pub reservations: Vec<MaterialRequirement>,
    pub refresh_reservations: bool,
    pub output_report: Option<OutputReportPlan>,
    pub posting: Option<PostingPlan>,
    pub operation_event: Option<OperationEventPlan>,
    pub attachment: Option<AttachmentBindingPlan>,
}

impl OrderCommandPlan {
    /// The retained commit result shape. `journalId` is null until the
    /// composition posting port prepares the report journal.
    pub fn result_value(&self) -> Value {
        json!({
            "id": self.order_id,
            "status": self.status,
            "version": self.version,
            "journalId": self.journal_id,
        })
    }
}

fn required_milli(line_quantity_milli: i64, planned_milli: i64, batch_milli: i64) -> i64 {
    if batch_milli <= 0 {
        return 0;
    }
    let numerator = line_quantity_milli as i128 * planned_milli as i128;
    let required = numerator.div_euclid(batch_milli as i128)
        + if numerator.rem_euclid(batch_milli as i128) > 0 {
            1
        } else {
            0
        };
    required.clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

fn money_overflow() -> BusinessError {
    BusinessError::invalid(
        "MONEY_OVERFLOW",
        "Production costs exceed ledger precision.",
    )
}

/// Validate and plan one production order command. Replay and commit are
/// composition ports invoked around this function with `key`; this function
/// never writes.
pub async fn change_manufacturing_order<R: ProductionOrderRepository>(
    actor: &ProductionOrderActor,
    repository: &mut R,
    order_id: &str,
    command: &OrderCommand,
    key: &str,
    now: TimestampMillis,
) -> Result<OrderCommandPlan, R::Error> {
    actor.require_write(now)?;
    let row = repository
        .scoped_order(order_id, &actor.company_id, actor.branch_id.as_deref())
        .await?
        .ok_or_else(order_not_found)?;
    if row.version != command.expected_version {
        return Err(version_conflict().into());
    }
    let next = command.expected_version + 1;
    let mut reservations = Vec::new();
    let mut refresh_reservations = false;
    let mut output_report = None;
    let mut posting = None;
    let mut operation_event = None;
    let status = match command.action {
        OrderAction::Reserve => {
            if command.expires_at.unwrap_or(0) <= now.get() {
                return Err(
                    invalid_transition("Reserve a planned order with a future expiry.").into(),
                );
            }
            if row.status == "reserved" {
                let existing = repository.order_reservations(order_id).await?;
                if existing.is_empty()
                    || existing.iter().any(|r| {
                        r.expires_at > now.get() || r.consumed_milli != 0 || r.released_milli != 0
                    })
                {
                    return Err(invalid_transition(
                        "Reserve a planned order with a future expiry.",
                    )
                    .into());
                }
                refresh_reservations = true;
            } else if row.status != "planned" {
                return Err(
                    invalid_transition("Reserve a planned order with a future expiry.").into(),
                );
            }
            let lines = repository
                .order_specification_lines(row.specification_id.as_deref())
                .await?;
            reservations = lines
                .iter()
                .map(|line| MaterialRequirement {
                    product_id: line.product_id.clone(),
                    required_milli: required_milli(
                        line.quantity_milli,
                        row.planned_quantity_milli,
                        row.batch_quantity_milli,
                    ),
                })
                .collect();
            "reserved"
        }
        OrderAction::Issue | OrderAction::PassQc | OrderAction::Cancel | OrderAction::Scrap => {
            return Err(native_required().into());
        }
        OrderAction::Report => {
            if row.status != "in_progress" {
                return Err(invalid_transition("Report an in-progress order.").into());
            }
            let report = command.report.clone().ok_or_else(output_required)?;
            if report.output_milli <= 0 {
                return Err(output_required().into());
            }
            if row.output_tracking_mode == "serial" && report.output_milli % 1000 != 0 {
                return Err(serial_invalid().into());
            }
            let entry_date = command
                .entry_date
                .clone()
                .unwrap_or_else(|| utc_date(now.get()));
            output_report = Some(OutputReportPlan {
                output_milli: report.output_milli,
                scrap_milli: report.scrap_milli,
                labor_cost_minor_total: row
                    .labor_cost_minor
                    .checked_add(report.labor_minor)
                    .ok_or_else(money_overflow)?,
                overhead_cost_minor_total: row
                    .overhead_cost_minor
                    .checked_add(report.overhead_minor)
                    .ok_or_else(money_overflow)?,
            });
            posting = Some(PostingPlan {
                phase: "report",
                entry_date,
                labor_minor: report.labor_minor,
                overhead_minor: report.overhead_minor,
                order_version: next,
            });
            "awaiting_qc"
        }
        OrderAction::FailQc => {
            actor.require_review(now)?;
            if row.status != "awaiting_qc" {
                return Err(invalid_transition("QC reviews reported output.").into());
            }
            let reporter = repository
                .current_report_actor(order_id, command.expected_version)
                .await?;
            if reporter.is_none() || reporter.as_deref() == Some(actor.user_id.as_str()) {
                return Err(independent_conflict().into());
            }
            "qc_failed"
        }
        OrderAction::CompleteOperation => {
            if row.status != "in_progress" {
                return Err(
                    invalid_transition("Routing operations belong to an in-progress run.").into(),
                );
            }
            let input = command.operation.clone().ok_or_else(output_required)?;
            let operation = repository
                .operation(&input.operation_id, row.specification_id.as_deref())
                .await?
                .ok_or_else(operation_not_found)?;
            operation_event = Some(OperationEventPlan {
                operation_id: input.operation_id,
                ordinal: operation.ordinal,
                labor_minutes: input.labor_minutes,
                machine_minutes: input.machine_minutes,
            });
            "in_progress"
        }
        OrderAction::Rework => {
            if row.status != "qc_failed" {
                return Err(invalid_transition("Only failed output can re-enter work.").into());
            }
            "in_progress"
        }
    };
    let attachment_purpose = command.attachment_purpose();
    if !command.attachment_set_ids.is_empty() && attachment_purpose.is_none() {
        return Err(attachment_action_invalid().into());
    }
    let attachment = match attachment_purpose {
        Some(purpose) if !command.attachment_set_ids.is_empty() => {
            let component_ref = command.attachment_component_ref().unwrap_or_default();
            let sets = repository
                .attachment_sets(&actor.company_id, &command.attachment_set_ids)
                .await?;
            let unique_ids: HashSet<&str> = command
                .attachment_set_ids
                .iter()
                .map(String::as_str)
                .collect();
            if sets.len() != unique_ids.len()
                || sets.iter().any(|set| {
                    set.purpose_key != purpose
                        || set.component_kind != "action"
                        || set.component_ref.as_deref() != Some(component_ref)
                })
            {
                return Err(attachment_purpose_invalid().into());
            }
            Some(AttachmentBindingPlan {
                binding_id: format!("mfg-event-{key}"),
                binding_type: format!("manufacturing_{}", command.action.as_str()),
                target_type: "production_run",
                target_id: order_id.to_owned(),
                expected_target_version: command.expected_version,
                purpose_key: purpose,
                component_kind: "action",
                component_ref,
                attachment_set_ids: command.attachment_set_ids.clone(),
            })
        }
        _ => None,
    };
    Ok(OrderCommandPlan {
        order_id: order_id.to_owned(),
        action: command.action,
        status,
        version: next,
        journal_id: None,
        operation: command.operation(),
        permission: command.permission(),
        purpose: command.purpose(),
        capabilities: command.capabilities(),
        reservations,
        refresh_reservations,
        output_report,
        posting,
        operation_event,
        attachment,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::production_order_command::parse_order_command;
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::json;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    fn actor_now() -> ProductionOrderActor {
        ProductionOrderActor {
            user_id: "actor-1".into(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: None,
            modules: vec!["manufacturing".into()],
            permissions: vec!["records.write".into(), "records.review".into()],
            expires_at: NOW.get() + 60_000,
        }
    }

    fn order(status: &str) -> ScopedOrder {
        ScopedOrder {
            status: status.into(),
            version: 2,
            specification_id: Some("spec-1".into()),
            planned_quantity_milli: 10_000,
            batch_quantity_milli: 4_000,
            warehouse_id: Some("wh-1".into()),
            labor_cost_minor: 500,
            overhead_cost_minor: 100,
            output_tracking_mode: "batch".into(),
        }
    }

    #[derive(Default)]
    struct Repo {
        order: Option<ScopedOrder>,
        lines: Vec<SpecificationLine>,
        reservations: Vec<ReservationRow>,
        reporter: Option<String>,
        operation_row: Option<RoutingOperation>,
        sets: Vec<AttachmentSetRow>,
        calls: usize,
    }

    impl ProductionOrderRepository for Repo {
        type Error = BusinessError;

        fn scoped_order<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a CompanyId,
            _: Option<&'a str>,
        ) -> ProductionOrderFuture<'a, Option<ScopedOrder>, BusinessError> {
            self.calls += 1;
            let order = self.order.clone();
            Box::pin(async move { Ok(order) })
        }
        fn order_specification_lines<'a>(
            &'a mut self,
            _: Option<&'a str>,
        ) -> ProductionOrderFuture<'a, Vec<SpecificationLine>, BusinessError> {
            let lines = self.lines.clone();
            Box::pin(async move { Ok(lines) })
        }
        fn order_reservations<'a>(
            &'a mut self,
            _: &'a str,
        ) -> ProductionOrderFuture<'a, Vec<ReservationRow>, BusinessError> {
            let reservations = self.reservations.clone();
            Box::pin(async move { Ok(reservations) })
        }
        fn current_report_actor<'a>(
            &'a mut self,
            _: &'a str,
            _: i64,
        ) -> ProductionOrderFuture<'a, Option<String>, BusinessError> {
            let reporter = self.reporter.clone();
            Box::pin(async move { Ok(reporter) })
        }
        fn operation<'a>(
            &'a mut self,
            _: &'a str,
            _: Option<&'a str>,
        ) -> ProductionOrderFuture<'a, Option<RoutingOperation>, BusinessError> {
            let operation = self.operation_row.clone();
            Box::pin(async move { Ok(operation) })
        }
        fn attachment_sets<'a>(
            &'a mut self,
            _: &'a CompanyId,
            _: &'a [String],
        ) -> ProductionOrderFuture<'a, Vec<AttachmentSetRow>, BusinessError> {
            let sets = self.sets.clone();
            Box::pin(async move { Ok(sets) })
        }
    }

    fn parsed(value: Value) -> OrderCommand {
        parse_order_command(&value).unwrap()
    }

    #[tokio::test]
    async fn reserve_plans_scaled_material_requirements() {
        let mut repo = Repo {
            order: Some(order("planned")),
            lines: vec![
                SpecificationLine {
                    product_id: "p-1".into(),
                    quantity_milli: 1_001,
                },
                SpecificationLine {
                    product_id: "p-2".into(),
                    quantity_milli: 400,
                },
            ],
            ..Repo::default()
        };
        let command = parsed(json!({
            "action": "reserve", "expectedVersion": 2, "expiresAt": 1_800_000_060_000_i64,
            "reason": "reserve materials for the run"
        }));
        let plan =
            change_manufacturing_order(&actor_now(), &mut repo, "order-1", &command, "key-1", NOW)
                .await
                .unwrap();
        assert_eq!(plan.status, "reserved");
        assert_eq!(plan.version, 3);
        // ceil(1001 * 10000 / 4000) = ceil(2502.5) = 2503; 400*10000/4000 = 1000.
        assert_eq!(plan.reservations[0].required_milli, 2_503);
        assert_eq!(plan.reservations[1].required_milli, 1_000);
        assert_eq!(
            plan.result_value(),
            json!({"id": "order-1", "status": "reserved", "version": 3, "journalId": null})
        );
        assert_eq!(plan.purpose, "new-work");
        assert!(!plan.refresh_reservations);
    }

    #[tokio::test]
    async fn reserve_requires_planned_status_and_future_expiry() {
        let mut repo = Repo {
            order: Some(order("reserved")),
            ..Repo::default()
        };
        let command = parsed(json!({
            "action": "reserve", "expectedVersion": 2, "expiresAt": 1_800_000_060_000_i64,
            "reason": "reserve materials for the run"
        }));
        let error =
            change_manufacturing_order(&actor_now(), &mut repo, "order-1", &command, "key-1", NOW)
                .await
                .unwrap_err();
        assert_eq!(error.code, "INVALID_MANUFACTURING_TRANSITION");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[tokio::test]
    async fn reserve_refreshes_reserved_order_with_lapsed_reservation() {
        let mut repo = Repo {
            order: Some(order("reserved")),
            lines: vec![SpecificationLine {
                product_id: "p-1".into(),
                quantity_milli: 1_001,
            }],
            reservations: vec![ReservationRow {
                expires_at: NOW.get() - 1,
                consumed_milli: 0,
                released_milli: 0,
            }],
            ..Repo::default()
        };
        let command = parsed(json!({
            "action": "reserve", "expectedVersion": 2, "expiresAt": 1_800_000_060_000_i64,
            "reason": "refresh the lapsed material reservation"
        }));
        let plan =
            change_manufacturing_order(&actor_now(), &mut repo, "order-1", &command, "key-1", NOW)
                .await
                .unwrap();
        assert_eq!(plan.status, "reserved");
        assert_eq!(plan.version, 3);
        assert!(plan.refresh_reservations);
        assert_eq!(plan.reservations[0].required_milli, 2_503);
    }

    #[tokio::test]
    async fn reserve_rejects_reserved_order_with_current_or_consumed_reservation() {
        for reservation in [
            ReservationRow {
                expires_at: NOW.get() + 60_000,
                consumed_milli: 0,
                released_milli: 0,
            },
            ReservationRow {
                expires_at: NOW.get() - 1,
                consumed_milli: 1,
                released_milli: 0,
            },
            ReservationRow {
                expires_at: NOW.get() - 1,
                consumed_milli: 0,
                released_milli: 1,
            },
        ] {
            let mut repo = Repo {
                order: Some(order("reserved")),
                lines: vec![SpecificationLine {
                    product_id: "p-1".into(),
                    quantity_milli: 1_001,
                }],
                reservations: vec![reservation],
                ..Repo::default()
            };
            let command = parsed(json!({
                "action": "reserve", "expectedVersion": 2, "expiresAt": 1_800_000_060_000_i64,
                "reason": "refresh the lapsed material reservation"
            }));
            let error = change_manufacturing_order(
                &actor_now(),
                &mut repo,
                "order-1",
                &command,
                "key-1",
                NOW,
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "INVALID_MANUFACTURING_TRANSITION");
            assert_eq!(
                error.message,
                "Reserve a planned order with a future expiry."
            );
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    #[tokio::test]
    async fn reserve_planned_with_past_expiry_still_rejected() {
        let mut repo = Repo {
            order: Some(order("planned")),
            ..Repo::default()
        };
        let command = parsed(json!({
            "action": "reserve", "expectedVersion": 2, "expiresAt": 1_799_999_999_999_i64,
            "reason": "reserve materials for the run"
        }));
        let error =
            change_manufacturing_order(&actor_now(), &mut repo, "order-1", &command, "key-1", NOW)
                .await
                .unwrap_err();
        assert_eq!(error.code, "INVALID_MANUFACTURING_TRANSITION");
        assert_eq!(
            error.message,
            "Reserve a planned order with a future expiry."
        );
    }

    #[tokio::test]
    async fn missing_order_and_version_conflict_keep_retained_codes() {
        let command = parsed(json!({
            "action": "rework", "expectedVersion": 2, "reason": "send failed output back to work"
        }));
        let mut repo = Repo::default();
        let error =
            change_manufacturing_order(&actor_now(), &mut repo, "order-1", &command, "key-1", NOW)
                .await
                .unwrap_err();
        assert_eq!(error.code, "MANUFACTURING_ORDER_NOT_FOUND");

        let mut repo = Repo {
            order: Some(order("qc_failed")),
            ..Repo::default()
        };
        repo.order.as_mut().unwrap().version = 7;
        let error =
            change_manufacturing_order(&actor_now(), &mut repo, "order-1", &command, "key-1", NOW)
                .await
                .unwrap_err();
        assert_eq!(error.code, "CONFLICT");
        assert_eq!(error.message, "Order changed. Reload and retry.");
    }

    #[tokio::test]
    async fn report_totals_costs_and_requires_positive_whole_serial_output() {
        let command = parsed(json!({
            "action": "report", "expectedVersion": 2, "outputQuantity": "4",
            "scrapQuantity": "0.5", "laborCost": "10.25", "overheadCost": "1",
            "reason": "report the finished output", "entryDate": "2026-12-11"
        }));
        let mut repo = Repo {
            order: Some(order("in_progress")),
            ..Repo::default()
        };
        let plan =
            change_manufacturing_order(&actor_now(), &mut repo, "order-1", &command, "key-1", NOW)
                .await
                .unwrap();
        assert_eq!(plan.status, "awaiting_qc");
        assert_eq!(
            plan.output_report.unwrap().labor_cost_minor_total,
            500 + 1_025
        );
        let posting = plan.posting.unwrap();
        assert_eq!(posting.phase, "report");
        assert_eq!(posting.entry_date, "2026-12-11");
        assert_eq!(posting.order_version, 3);

        let mut serial = order("in_progress");
        serial.output_tracking_mode = "serial".into();
        let mut repo = Repo {
            order: Some(serial),
            ..Repo::default()
        };
        let fractional = parsed(json!({
            "action": "report", "expectedVersion": 2, "outputQuantity": "1.5",
            "scrapQuantity": "0", "laborCost": "0", "overheadCost": "0",
            "reason": "report the finished output"
        }));
        let error = change_manufacturing_order(
            &actor_now(),
            &mut repo,
            "order-1",
            &fractional,
            "key-1",
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "SERIAL_QUANTITY_INVALID");
    }

    #[tokio::test]
    async fn report_cumulative_cost_overflow_fails_with_money_overflow() {
        let command = parsed(json!({
            "action": "report", "expectedVersion": 2, "outputQuantity": "4",
            "scrapQuantity": "0", "laborCost": "0.20", "overheadCost": "0",
            "reason": "report the finished output"
        }));
        let mut labor = order("in_progress");
        labor.labor_cost_minor = i64::MAX - 10;
        let mut repo = Repo {
            order: Some(labor),
            ..Repo::default()
        };
        let error =
            change_manufacturing_order(&actor_now(), &mut repo, "order-1", &command, "key-1", NOW)
                .await
                .unwrap_err();
        assert_eq!(error.code, "MONEY_OVERFLOW");

        let mut overhead = order("in_progress");
        overhead.labor_cost_minor = 0;
        overhead.overhead_cost_minor = i64::MAX - 10;
        let overhead_command = parsed(json!({
            "action": "report", "expectedVersion": 2, "outputQuantity": "4",
            "scrapQuantity": "0", "laborCost": "0", "overheadCost": "0.20",
            "reason": "report the finished output"
        }));
        let mut repo = Repo {
            order: Some(overhead),
            ..Repo::default()
        };
        let error = change_manufacturing_order(
            &actor_now(),
            &mut repo,
            "order-1",
            &overhead_command,
            "key-1",
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MONEY_OVERFLOW");

        let exact_command = parsed(json!({
            "action": "report", "expectedVersion": 2, "outputQuantity": "4",
            "scrapQuantity": "0", "laborCost": "0.10", "overheadCost": "0",
            "reason": "report the finished output"
        }));
        let mut exact = order("in_progress");
        exact.labor_cost_minor = i64::MAX - 10;
        let mut repo = Repo {
            order: Some(exact),
            ..Repo::default()
        };
        let plan = change_manufacturing_order(
            &actor_now(),
            &mut repo,
            "order-1",
            &exact_command,
            "key-1",
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(plan.output_report.unwrap().labor_cost_minor_total, i64::MAX);
    }

    #[tokio::test]
    async fn fail_qc_requires_independent_reporter_and_review_permission() {
        let command = parsed(json!({
            "action": "fail-qc", "expectedVersion": 2, "reason": "reject the reported output"
        }));
        let mut repo = Repo {
            order: Some(order("awaiting_qc")),
            reporter: Some("actor-1".into()),
            ..Repo::default()
        };
        let error =
            change_manufacturing_order(&actor_now(), &mut repo, "order-1", &command, "key-1", NOW)
                .await
                .unwrap_err();
        assert_eq!(error.code, "CONFLICT");
        assert_eq!(
            error.message,
            "QC must be independent from output reporting."
        );

        repo.reporter = Some("reporter-2".into());
        let mut writer_only = actor_now();
        writer_only.permissions = vec!["records.write".into()];
        let error =
            change_manufacturing_order(&writer_only, &mut repo, "order-1", &command, "key-1", NOW)
                .await
                .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");

        let plan =
            change_manufacturing_order(&actor_now(), &mut repo, "order-1", &command, "key-1", NOW)
                .await
                .unwrap();
        assert_eq!(plan.status, "qc_failed");
        assert_eq!(plan.permission, "records.review");
    }

    #[tokio::test]
    async fn complete_operation_and_rework_follow_retained_transitions() {
        let complete = parsed(json!({
            "action": "complete-operation", "expectedVersion": 2, "operationId": "op-9",
            "laborMinutes": 15, "machineMinutes": 45, "reason": "finish the routing step"
        }));
        let mut repo = Repo {
            order: Some(order("in_progress")),
            ..Repo::default()
        };
        let error =
            change_manufacturing_order(&actor_now(), &mut repo, "order-1", &complete, "key-1", NOW)
                .await
                .unwrap_err();
        assert_eq!(error.code, "MANUFACTURING_OPERATION_NOT_FOUND");

        repo.operation_row = Some(RoutingOperation {
            id: "op-9".into(),
            ordinal: 3,
        });
        let plan =
            change_manufacturing_order(&actor_now(), &mut repo, "order-1", &complete, "key-1", NOW)
                .await
                .unwrap();
        assert_eq!(plan.status, "in_progress");
        assert_eq!(plan.operation_event.unwrap().ordinal, 3);

        let rework = parsed(json!({
            "action": "rework", "expectedVersion": 2, "reason": "send failed output back to work"
        }));
        let mut repo = Repo {
            order: Some(order("qc_failed")),
            ..Repo::default()
        };
        let plan =
            change_manufacturing_order(&actor_now(), &mut repo, "order-1", &rework, "key-1", NOW)
                .await
                .unwrap();
        assert_eq!(plan.status, "in_progress");
    }

    #[tokio::test]
    async fn native_owned_actions_fail_closed_after_the_version_check() {
        let issue = parsed(json!({
            "action": "issue", "expectedVersion": 2, "reason": "issue reserved materials now"
        }));
        let mut repo = Repo {
            order: Some(order("reserved")),
            ..Repo::default()
        };
        let error =
            change_manufacturing_order(&actor_now(), &mut repo, "order-1", &issue, "key-1", NOW)
                .await
                .unwrap_err();
        assert_eq!(error.code, "NATIVE_MANUFACTURING_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[tokio::test]
    async fn attachment_purpose_gating_matches_the_retained_application() {
        let reserve = parsed(json!({
            "action": "reserve", "expectedVersion": 2, "expiresAt": 1_800_000_060_000_i64,
            "reason": "reserve materials for the run", "attachmentSetIds": ["set-1"]
        }));
        let mut repo = Repo {
            order: Some(order("planned")),
            ..Repo::default()
        };
        let error =
            change_manufacturing_order(&actor_now(), &mut repo, "order-1", &reserve, "key-1", NOW)
                .await
                .unwrap_err();
        assert_eq!(error.code, "MANUFACTURING_ATTACHMENT_ACTION");

        let rework = parsed(json!({
            "action": "rework", "expectedVersion": 2,
            "reason": "send failed output back to work", "attachmentSetIds": ["set-1"]
        }));
        let mut repo = Repo {
            order: Some(order("qc_failed")),
            sets: vec![AttachmentSetRow {
                purpose_key: "qc_evidence".into(),
                component_kind: "action".into(),
                component_ref: Some("qc-review".into()),
            }],
            ..Repo::default()
        };
        let error =
            change_manufacturing_order(&actor_now(), &mut repo, "order-1", &rework, "key-1", NOW)
                .await
                .unwrap_err();
        assert_eq!(error.code, "MANUFACTURING_ATTACHMENT_PURPOSE");

        repo.sets = vec![AttachmentSetRow {
            purpose_key: "rework_action_evidence".into(),
            component_kind: "action".into(),
            component_ref: Some("rework".into()),
        }];
        let plan =
            change_manufacturing_order(&actor_now(), &mut repo, "order-1", &rework, "key-9", NOW)
                .await
                .unwrap();
        let binding = plan.attachment.unwrap();
        assert_eq!(binding.binding_id, "mfg-event-key-9");
        assert_eq!(binding.binding_type, "manufacturing_rework");
        assert_eq!(binding.component_ref, "rework");
    }

    #[tokio::test]
    async fn forbidden_actor_never_reads_the_order() {
        let mut actor = actor_now();
        actor.modules = vec!["sales".into()];
        let command = parsed(json!({
            "action": "rework", "expectedVersion": 2, "reason": "send failed output back to work"
        }));
        let mut repo = Repo {
            order: Some(order("qc_failed")),
            ..Repo::default()
        };
        let error =
            change_manufacturing_order(&actor, &mut repo, "order-1", &command, "key-1", NOW)
                .await
                .unwrap_err();
        assert_eq!(error.code, "MODULE_FORBIDDEN");
        assert_eq!(repo.calls, 0);
    }
}
