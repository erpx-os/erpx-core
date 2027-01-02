use erpx_inventory_server::public::inventory_plan_execute::PgInventoryPlanExecutor;
use erpx_inventory_server::public::native_command::ActorScope;
use erpx_inventory_server::public::native_command_http::{
    InventoryPlanExecutePort, InventoryPlanExecuteRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use serde_json::json;

pub(super) async fn empty_modules(pool: &DatabasePool, headers: &HeaderMap) {
    let executor = PgInventoryPlanExecutor::new(pool.clone());
    let empty_modules = ActorScope {
        user: "user-1".to_owned(),
        company: "company-1".to_owned(),
        branch: None,
        assignment: "assignment-1".to_owned(),
        revision: 1,
        assignment_version: 1,
        permissions: vec![
            "inventory.read".to_owned(),
            "inventory.prepare".to_owned(),
        ],
        modules: vec![],
    };
    let transit_binds = vec![
        json!("transit-1"),
        json!("company-1"),
        json!(1),
        json!("assignment-1"),
        json!("user-1"),
        json!("guard_full"),
        json!(1),
    ];
    let transit_empty = executor
        .execute_plan(InventoryPlanExecuteRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            company_id: "company-1",
            headers: &headers,
            kind: "inventory_guard_attachment_owner_transit",
            values: &transit_binds,
            actor: Some(empty_modules.clone()),
        })
        .await
        .expect_err("empty modules transit fails closed");
    assert_eq!(transit_empty.code, "INVENTORY_ACTOR_FORBIDDEN");
    let parent_binds = vec![
        json!("transfer-1"),
        json!("company-1"),
        json!(3),
        json!("transit-1"),
        json!(1),
        serde_json::Value::Null,
        serde_json::Value::Null,
        json!("assignment-1"),
        json!("user-1"),
        json!(1),
    ];
    let parent_empty = executor
        .execute_plan(InventoryPlanExecuteRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            company_id: "company-1",
            headers: &headers,
            kind: "inventory_guard_attachment_owner_transfers_transit_parent",
            values: &parent_binds,
            actor: Some(empty_modules),
        })
        .await
        .expect_err("empty modules parent fails closed");
    assert_eq!(parent_empty.code, "INVENTORY_ACTOR_FORBIDDEN");
}
