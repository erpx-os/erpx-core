use crate::adapters::owner_write_wave3_postgres::PgOwnerWrite;
use crate::application::owner_write_wave3::OwnerWriteRepository;
use crate::domain::owner_write_wave3::OwnerWrite;
use erpx_planning_server::public::scenario::{
    ManufacturingOrderPlan, PlanningReleaseFactory, PlanningReleasePort, ReleaseFuture,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::PgConnection;

pub struct PgPlanningRelease<'a> {
    connection: &'a mut PgConnection,
}

impl PlanningReleasePort for PgPlanningRelease<'_> {
    fn release<'a>(&'a mut self, plan: &'a ManufacturingOrderPlan) -> ReleaseFuture<'a, ()> {
        Box::pin(async move {
            let mut owner = PgOwnerWrite::new(&mut *self.connection, &plan.company_id);
            let unavailable = || {
                PgTransactionError::Business(BusinessError::new(
                    FailureKind::Unavailable,
                    "PLANNING_RELEASE_UNAVAILABLE",
                    "The manufacturing release could not be recorded.",
                ))
            };
            let order_create = OwnerWrite {
                kind: "order_create",
                values: vec![
                    Value::String(plan.order_id.clone()),
                    Value::String(plan.company_id.clone()),
                    Value::String(plan.branch_id.clone()),
                    Value::String(plan.warehouse_id.clone()),
                    Value::String(plan.recommendation_id.clone()),
                    Value::String(plan.specification_id.clone()),
                    Value::Number(plan.specification_version.into()),
                    Value::Number(plan.planned_quantity_milli.into()),
                    Value::String(plan.user_id.clone()),
                    Value::Number(plan.now.into()),
                    Value::Number(plan.now.into()),
                ],
                record_type: "manufacturing_orders",
                record_id: plan.order_id.clone(),
            };
            owner
                .apply(&order_create)
                .await
                .map_err(|_| unavailable())?;
            let release_event = OwnerWrite {
                kind: "order_release_event",
                values: vec![
                    Value::String(plan.event_id.clone()),
                    Value::String(plan.order_id.clone()),
                    Value::String(plan.user_id.clone()),
                    Value::String(plan.reason.clone()),
                    Value::Number(plan.now.into()),
                ],
                record_type: "manufacturing_order_events",
                record_id: plan.event_id.clone(),
            };
            owner
                .apply(&release_event)
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }
}

pub struct PgPlanningReleaseFactory;

impl PlanningReleaseFactory for PgPlanningReleaseFactory {
    fn create<'a>(&'a self, connection: &'a mut PgConnection) -> Box<dyn PlanningReleasePort + 'a> {
        Box::new(PgPlanningRelease { connection })
    }
}
