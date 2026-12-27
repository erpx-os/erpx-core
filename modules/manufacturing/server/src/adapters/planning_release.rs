use erpx_planning_server::public::scenario::{
    ManufacturingOrderPlan, PlanningReleaseFactory, PlanningReleasePort, ReleaseFuture,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

pub struct PgPlanningRelease<'a> {
    connection: &'a mut PgConnection,
}

impl PlanningReleasePort for PgPlanningRelease<'_> {
    fn release<'a>(&'a mut self, plan: &'a ManufacturingOrderPlan) -> ReleaseFuture<'a, ()> {
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO manufacturing_orders(id,company_id,branch_id,warehouse_id,recommendation_id,specification_id,specification_version,planned_quantity_milli,status,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,'planned',$9,$10,$10)",
            )
            .bind(&plan.order_id)
            .bind(&plan.company_id)
            .bind(&plan.branch_id)
            .bind(&plan.warehouse_id)
            .bind(&plan.recommendation_id)
            .bind(&plan.specification_id)
            .bind(plan.specification_version)
            .bind(plan.planned_quantity_milli)
            .bind(&plan.user_id)
            .bind(plan.now)
            .execute(&mut *self.connection)
            .await
            .map_err(|_| BusinessError::new(
                FailureKind::Unavailable,
                "PLANNING_RELEASE_UNAVAILABLE",
                "The manufacturing release could not be recorded.",
            ))?;
            sqlx::query(
                "INSERT INTO manufacturing_order_events VALUES($1,$2,1,'release',$3,$4,'planned','{}',$5)",
            )
            .bind(&plan.event_id)
            .bind(&plan.order_id)
            .bind(&plan.user_id)
            .bind(&plan.reason)
            .bind(plan.now)
            .execute(&mut *self.connection)
            .await
            .map_err(|_| BusinessError::new(
                FailureKind::Unavailable,
                "PLANNING_RELEASE_UNAVAILABLE",
                "The manufacturing release could not be recorded.",
            ))?;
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
