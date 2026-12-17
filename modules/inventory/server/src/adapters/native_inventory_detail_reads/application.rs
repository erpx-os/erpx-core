use crate::adapters::availability_read::read_availability_by_id;
use crate::adapters::flow_purchase_guard::InventoryFlowActor;
use crate::adapters::movement_read::read_movement_by_id;
use crate::adapters::native_inventory_detail_reads::domain::{
    invalid_request, scope_required, valid_id,
};
use crate::domain::availability::AvailabilityRow;
use crate::domain::movement::MovementRow;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

fn readable(actor: &InventoryFlowActor) -> Result<(), BusinessError> {
    if actor.department_id.is_some() || !actor.has_inventory_read {
        return Err(scope_required());
    }
    Ok(())
}

fn actor_ids_valid(actor: &InventoryFlowActor) -> bool {
    valid_id(&actor.company_id) && actor.branch_id.as_deref().map(valid_id).unwrap_or(true)
}

pub async fn read_availability_detail_pg(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    warehouse_id: &str,
    product_id: &str,
) -> TxResult<AvailabilityRow> {
    if !actor_ids_valid(actor) || !valid_id(warehouse_id) || !valid_id(product_id) {
        return Err(invalid_request("INVENTORY_DETAIL_READ_REQUEST_INVALID").into());
    }
    readable(actor)?;
    read_availability_by_id(
        connection,
        &actor.company_id,
        actor.branch_id.as_deref(),
        warehouse_id,
        product_id,
    )
    .await
}

pub async fn read_movement_detail_pg(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    id: &str,
) -> TxResult<MovementRow> {
    if !actor_ids_valid(actor) || !valid_id(id) {
        return Err(invalid_request("INVENTORY_DETAIL_READ_REQUEST_INVALID").into());
    }
    readable(actor)?;
    read_movement_by_id(
        connection,
        &actor.company_id,
        actor.branch_id.as_deref(),
        id,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> InventoryFlowActor {
        InventoryFlowActor {
            user_id: "inventory-a".into(),
            assignment_id: "assignment-a".into(),
            role: "inventory".into(),
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            has_inventory_read: true,
        }
    }

    #[test]
    fn readable_requires_inventory_read_without_department() {
        assert!(readable(&actor()).is_ok());
        let mut denied = actor();
        denied.has_inventory_read = false;
        assert_eq!(
            readable(&denied).unwrap_err().code,
            "INVENTORY_SCOPE_REQUIRED"
        );
        let mut department = actor();
        department.department_id = Some("department-1".into());
        assert_eq!(
            readable(&department).unwrap_err().code,
            "INVENTORY_SCOPE_REQUIRED"
        );
        let mut both = actor();
        both.has_inventory_read = false;
        both.department_id = Some("department-1".into());
        assert_eq!(
            readable(&both).unwrap_err().code,
            "INVENTORY_SCOPE_REQUIRED"
        );
    }

    #[test]
    fn actor_ids_must_be_bounded() {
        assert!(actor_ids_valid(&actor()));
        let mut scoped = actor();
        scoped.branch_id = Some("branch-1".into());
        assert!(actor_ids_valid(&scoped));
        let mut bad_company = actor();
        bad_company.company_id = "bad company".into();
        assert!(!actor_ids_valid(&bad_company));
        let mut bad_branch = actor();
        bad_branch.branch_id = Some("a'b".into());
        assert!(!actor_ids_valid(&bad_branch));
    }
}
