use erpx_inventory_server::public::inventory_plan_execute::PgInventoryPlanExecutor;
use erpx_inventory_server::public::native_command::ActorScope;
use erpx_inventory_server::public::native_command_http::{
    InventoryPlanExecutePort, InventoryPlanExecuteRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use serde_json::json;

pub(super) async fn guard(pool: &DatabasePool, headers: &HeaderMap) {
    let guard_actor = ActorScope {
        user: "user-1".to_owned(),
        company: "company-1".to_owned(),
        branch: Some("branch-1".to_owned()),
        assignment: "assignment-1".to_owned(),
        revision: 1,
        assignment_version: 1,
        permissions: vec!["inventory.read".to_owned(), "inventory.prepare".to_owned()],
        modules: vec!["inventory".to_owned()],
    };
    let run_guard = |kind: &'static str, values: Vec<serde_json::Value>, actor: Option<ActorScope>| {
        let executor = PgInventoryPlanExecutor::new(pool.clone());
        let headers_ref = &headers;
        async move {
            executor
                .execute_plan(InventoryPlanExecuteRequest {
                    host: "acme.example.test",
                    holding_slug: "acme",
                    company_id: "company-1",
                    headers: headers_ref,
                    kind,
                    values: &values,
                    actor,
                })
                .await
        }
    };
    let parent_binds = |transfer: &str, transfer_version: i64, transit: &str, transit_version: i64, branch: serde_json::Value, assignment: &str, user: &str, assignment_version: i64| {
        vec![json!(transfer), json!("company-1"), json!(transfer_version), json!(transit), json!(transit_version), branch.clone(), branch, json!(assignment), json!(user), json!(assignment_version)]
    };
    let transit_binds = |transit: &str, version: i64, assignment: &str, user: &str, role: &str, assignment_version: i64| {
        vec![json!(transit), json!("company-1"), json!(version), json!(assignment), json!(user), json!(role), json!(assignment_version)]
    };
    let with_assignment = |assignment: &str| {
        let mut actor = guard_actor.clone();
        actor.assignment = assignment.to_owned();
        actor
    };
    let with_user = |user: &str| {
        let mut actor = guard_actor.clone();
        actor.user = user.to_owned();
        actor
    };
    let parent_base = parent_binds("transfer-1", 3, "transit-1", 1, json!("branch-1"), "assignment-1", "user-1", 1);
    let transit_base = transit_binds("transit-1", 1, "assignment-1", "user-1", "guard_full", 1);
    let parent_ok = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_base.clone(), Some(guard_actor.clone())).await.expect("parent guard executes");
    assert_eq!(parent_ok["rows"][0]["allowed"], true);
    let parent_pair_binds = |transfer_version: serde_json::Value, transit_id: &str, transit_version: serde_json::Value| {
        vec![json!("transfer-1"), json!("company-1"), transfer_version, json!(transit_id), transit_version, json!("branch-1"), json!("branch-1"), json!("assignment-1"), json!("user-1"), json!(1)]
    };
    let parent_transfer_version_null = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_pair_binds(serde_json::Value::Null, "transit-1", json!(1)), Some(guard_actor.clone())).await.expect_err("parent transfer version missing fails closed");
    assert_eq!(parent_transfer_version_null.code, "INVENTORY_PLAN_EXECUTE_INVALID");
    let parent_transit_version_null = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_pair_binds(json!(3), "transit-1", serde_json::Value::Null), Some(guard_actor.clone())).await.expect_err("parent transit version missing fails closed");
    assert_eq!(parent_transit_version_null.code, "INVENTORY_PLAN_EXECUTE_INVALID");
    let parent_transit_id_empty = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_pair_binds(json!(3), "", json!(1)), Some(guard_actor.clone())).await.expect_err("parent transit id empty fails closed");
    assert_eq!(parent_transit_id_empty.code, "INVENTORY_PLAN_EXECUTE_INVALID");
    let parent_short = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_pair_binds(json!(3), "transit-1", json!(1))[..9].to_vec(), Some(guard_actor.clone())).await.expect_err("parent short binds fail closed");
    assert_eq!(parent_short.code, "INVENTORY_PLAN_EXECUTE_INVALID");
    let parent_triple_only = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", vec![json!("transfer-1"), json!("company-1"), json!(3)], Some(guard_actor.clone())).await.expect_err("parent transfer triple only fails closed");
    assert_eq!(parent_triple_only.code, "INVENTORY_PLAN_EXECUTE_INVALID");
    let mut branchless_actor = guard_actor.clone();
    branchless_actor.branch = None;
    let parent_branchless = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-1", 3, "transit-1", 1, serde_json::Value::Null, "assignment-1", "user-1", 1), Some(branchless_actor)).await.expect("parent guard executes without branch");
    assert_eq!(parent_branchless["rows"][0]["allowed"], true);
    let transit_ok = run_guard("inventory_guard_attachment_owner_transit", transit_base.clone(), Some(guard_actor.clone())).await.expect("transit guard executes");
    assert_eq!(transit_ok["rows"][0]["allowed"], true);
    let plain_linked = super::fixture::run_kind(pool, headers, "inventory_guard_attachment_owner_transfers", vec![json!("transfer-1"), json!("company-1"), json!(3)]).await.expect("plain transfer guard executes");
    assert_eq!(plain_linked["rows"][0]["allowed"], true);
    let plain_unrelated = super::fixture::run_kind(pool, headers, "inventory_guard_attachment_owner_transfers", vec![json!("transfer-plain"), json!("company-1"), json!(1)]).await.expect("unrelated transfer guard executes");
    assert_eq!(plain_unrelated["rows"][0]["allowed"], true);
    let plain_stale = super::fixture::run_kind(pool, headers, "inventory_guard_attachment_owner_transfers", vec![json!("transfer-1"), json!("company-1"), json!(99)]).await.expect("stale plain transfer guard executes");
    assert_eq!(plain_stale["rows"][0]["allowed"], false);
    let plain_as_parent = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-plain", 1, "transit-1", 1, json!("branch-1"), "assignment-1", "user-1", 1), Some(guard_actor.clone())).await.expect("unrelated parent guard executes");
    assert_eq!(plain_as_parent["rows"][0]["allowed"], false);
    let approval_mismatch = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-2", 1, "transit-2", 1, json!("branch-1"), "assignment-1", "user-1", 1), Some(guard_actor.clone())).await.expect("approval guard executes");
    assert_eq!(approval_mismatch["rows"][0]["allowed"], false);
    let transit_open = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-2", 1, "assignment-1", "user-1", "guard_full", 1), Some(guard_actor.clone())).await.expect("transit guard ignores approval executes");
    assert_eq!(transit_open["rows"][0]["allowed"], true);
    let transit_status = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-3", 1, "transit-3", 1, json!("branch-1"), "assignment-1", "user-1", 1), Some(guard_actor.clone())).await.expect("transit status guard executes");
    assert_eq!(transit_status["rows"][0]["allowed"], false);
    let transfer_status = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-4", 1, "transit-4", 1, json!("branch-1"), "assignment-1", "user-1", 1), Some(guard_actor.clone())).await.expect("transfer status guard executes");
    assert_eq!(transfer_status["rows"][0]["allowed"], false);
    let direct_mode = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-5", 1, "transit-5", 1, json!("branch-1"), "assignment-1", "user-1", 1), Some(guard_actor.clone())).await.expect("delivery mode guard executes");
    assert_eq!(direct_mode["rows"][0]["allowed"], false);
    let cross_company_parent = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-6", 1, "transit-6", 1, json!("branch-1"), "assignment-1", "user-1", 1), Some(guard_actor.clone())).await.expect("cross company parent guard executes");
    assert_eq!(cross_company_parent["rows"][0]["allowed"], false);
    let cross_company_transit = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-6", 1, "assignment-1", "user-1", "guard_full", 1), Some(guard_actor.clone())).await.expect("cross company transit guard executes");
    assert_eq!(cross_company_transit["rows"][0]["allowed"], false);
    let warehouse_mismatch = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-7", 1, "transit-7", 1, json!("branch-1"), "assignment-1", "user-1", 1), Some(guard_actor.clone())).await.expect("warehouse guard executes");
    assert_eq!(warehouse_mismatch["rows"][0]["allowed"], false);
    let branch_mismatch = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-8", 1, "transit-8", 1, json!("branch-1"), "assignment-1", "user-1", 1), Some(guard_actor.clone())).await.expect("branch guard executes");
    assert_eq!(branch_mismatch["rows"][0]["allowed"], false);
    let parent_source_warehouse = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-10", 1, "transit-10", 1, json!("branch-1"), "assignment-1", "user-1", 1), Some(guard_actor.clone())).await.expect("source warehouse guard executes");
    assert_eq!(parent_source_warehouse["rows"][0]["allowed"], false);
    let parent_source_branch = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-11", 1, "transit-11", 1, json!("branch-1"), "assignment-1", "user-1", 1), Some(guard_actor.clone())).await.expect("source branch guard executes");
    assert_eq!(parent_source_branch["rows"][0]["allowed"], false);
    let parent_target_branch = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-13", 1, "transit-13", 1, json!("branch-1"), "assignment-1", "user-1", 1), Some(guard_actor.clone())).await.expect("target branch guard executes");
    assert_eq!(parent_target_branch["rows"][0]["allowed"], false);
    let outside_scope = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-9", 1, "transit-9", 1, json!("branch-1"), "assignment-1", "user-1", 1), Some(guard_actor.clone())).await.expect("outside scope guard executes");
    assert_eq!(outside_scope["rows"][0]["allowed"], false);
    let stale_transfer = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-1", 99, "transit-1", 1, json!("branch-1"), "assignment-1", "user-1", 1), Some(guard_actor.clone())).await.expect("stale transfer guard executes");
    assert_eq!(stale_transfer["rows"][0]["allowed"], false);
    let stale_transit_parent = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-1", 3, "transit-1", 99, json!("branch-1"), "assignment-1", "user-1", 1), Some(guard_actor.clone())).await.expect("stale transit parent guard executes");
    assert_eq!(stale_transit_parent["rows"][0]["allowed"], false);
    let stale_transit = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-1", 99, "assignment-1", "user-1", "guard_full", 1), Some(guard_actor.clone())).await.expect("stale transit guard executes");
    assert_eq!(stale_transit["rows"][0]["allowed"], false);
    let readonly_parent = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-1", 3, "transit-1", 1, json!("branch-1"), "assignment-2", "user-1", 1), Some(with_assignment("assignment-2"))).await.expect("readonly parent guard executes");
    assert_eq!(readonly_parent["rows"][0]["allowed"], false);
    let readonly_transit = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-1", 1, "assignment-2", "user-1", "guard_readonly", 1), Some(with_assignment("assignment-2"))).await.expect("readonly transit guard executes");
    assert_eq!(readonly_transit["rows"][0]["allowed"], false);
    let prepare_parent = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-1", 3, "transit-1", 1, json!("branch-1"), "assignment-3", "user-1", 1), Some(with_assignment("assignment-3"))).await.expect("prepare parent guard executes");
    assert_eq!(prepare_parent["rows"][0]["allowed"], false);
    let prepare_transit = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-1", 1, "assignment-3", "user-1", "guard_prepare", 1), Some(with_assignment("assignment-3"))).await.expect("prepare transit guard executes");
    assert_eq!(prepare_transit["rows"][0]["allowed"], false);
    let forged_downgrade = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-1", 1, "assignment-1", "user-1", "guard_readonly", 1), Some(guard_actor.clone())).await.expect("forged readonly role transit guard executes");
    assert_eq!(forged_downgrade["rows"][0]["allowed"], false);
    let forged_unknown = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-1", 1, "assignment-1", "user-1", "guard_forged", 1), Some(guard_actor.clone())).await.expect("forged unknown role transit guard executes");
    assert_eq!(forged_unknown["rows"][0]["allowed"], false);
    let branch_scope_parent = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-1", 3, "transit-1", 1, json!("branch-1"), "assignment-4", "user-1", 1), Some(with_assignment("assignment-4"))).await.expect("branch scope parent guard executes");
    assert_eq!(branch_scope_parent["rows"][0]["allowed"], false);
    let branch_scope_transit = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-1", 1, "assignment-4", "user-1", "guard_full", 1), Some(with_assignment("assignment-4"))).await.expect("branch scope transit guard executes");
    assert_eq!(branch_scope_transit["rows"][0]["allowed"], false);
    let branch_scope_transit_ok = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-9", 1, "assignment-4", "user-1", "guard_full", 1), Some(with_assignment("assignment-4"))).await.expect("branch scope transit positive guard executes");
    assert_eq!(branch_scope_transit_ok["rows"][0]["allowed"], true);
    let mut branch9_actor = with_assignment("assignment-4");
    branch9_actor.branch = Some("branch-9".to_owned());
    let branch_scope_parent_ok = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-9", 1, "transit-9", 1, json!("branch-9"), "assignment-4", "user-1", 1), Some(branch9_actor)).await.expect("branch scope parent positive guard executes");
    assert_eq!(branch_scope_parent_ok["rows"][0]["allowed"], true);
    let revoked_parent = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-1", 3, "transit-1", 1, json!("branch-1"), "assignment-5", "user-1", 1), Some(with_assignment("assignment-5"))).await.expect("revoked parent guard executes");
    assert_eq!(revoked_parent["rows"][0]["allowed"], false);
    let revoked_transit = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-1", 1, "assignment-5", "user-1", "guard_full", 1), Some(with_assignment("assignment-5"))).await.expect("revoked transit guard executes");
    assert_eq!(revoked_transit["rows"][0]["allowed"], false);
    let department_parent = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-1", 3, "transit-1", 1, json!("branch-1"), "assignment-7", "user-1", 1), Some(with_assignment("assignment-7"))).await.expect("department parent guard executes");
    assert_eq!(department_parent["rows"][0]["allowed"], false);
    let department_transit = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-1", 1, "assignment-7", "user-1", "guard_full", 1), Some(with_assignment("assignment-7"))).await.expect("department transit guard executes");
    assert_eq!(department_transit["rows"][0]["allowed"], false);
    let expired_parent = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-1", 3, "transit-1", 1, json!("branch-1"), "assignment-8", "user-1", 1), Some(with_assignment("assignment-8"))).await.expect("expired parent guard executes");
    assert_eq!(expired_parent["rows"][0]["allowed"], false);
    let expired_transit = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-1", 1, "assignment-8", "user-1", "guard_full", 1), Some(with_assignment("assignment-8"))).await.expect("expired transit guard executes");
    assert_eq!(expired_transit["rows"][0]["allowed"], false);
    let mut suspended_actor = with_assignment("assignment-6");
    suspended_actor.user = "user-suspended".to_owned();
    let suspended_parent = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-1", 3, "transit-1", 1, json!("branch-1"), "assignment-6", "user-suspended", 1), Some(suspended_actor.clone())).await.expect("suspended parent guard executes");
    assert_eq!(suspended_parent["rows"][0]["allowed"], false);
    let suspended_transit = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-1", 1, "assignment-6", "user-suspended", "guard_full", 1), Some(suspended_actor)).await.expect("suspended transit guard executes");
    assert_eq!(suspended_transit["rows"][0]["allowed"], false);
    let missing_assignment_parent = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-1", 3, "transit-1", 1, json!("branch-1"), "assignment-missing", "user-1", 1), Some(with_assignment("assignment-missing"))).await.expect("missing assignment parent guard executes");
    assert_eq!(missing_assignment_parent["rows"][0]["allowed"], false);
    let missing_assignment_transit = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-1", 1, "assignment-missing", "user-1", "guard_full", 1), Some(with_assignment("assignment-missing"))).await.expect("missing assignment transit guard executes");
    assert_eq!(missing_assignment_transit["rows"][0]["allowed"], false);
    let missing_user_parent = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-1", 3, "transit-1", 1, json!("branch-1"), "assignment-1", "user-missing", 1), Some(with_user("user-missing"))).await.expect("missing user parent guard executes");
    assert_eq!(missing_user_parent["rows"][0]["allowed"], false);
    let missing_user_transit = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-1", 1, "assignment-1", "user-missing", "guard_full", 1), Some(with_user("user-missing"))).await.expect("missing user transit guard executes");
    assert_eq!(missing_user_transit["rows"][0]["allowed"], false);
    let mut stale_actor = guard_actor.clone();
    stale_actor.assignment_version = 99;
    let stale_version_parent = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-1", 3, "transit-1", 1, json!("branch-1"), "assignment-1", "user-1", 99), Some(stale_actor.clone())).await.expect("stale assignment parent guard executes");
    assert_eq!(stale_version_parent["rows"][0]["allowed"], false);
    let stale_version_transit = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-1", 1, "assignment-1", "user-1", "guard_full", 99), Some(stale_actor)).await.expect("stale assignment transit guard executes");
    assert_eq!(stale_version_transit["rows"][0]["allowed"], false);
    let transit_no_actor = run_guard("inventory_guard_attachment_owner_transit", transit_base.clone(), None).await.expect_err("transit guard requires actor");
    assert_eq!(transit_no_actor.code, "INVENTORY_ACTOR_FORBIDDEN");
    let parent_no_actor = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_base.clone(), None).await.expect_err("parent guard requires actor");
    assert_eq!(parent_no_actor.code, "INVENTORY_ACTOR_FORBIDDEN");
    let mut readonly_actor = guard_actor.clone();
    readonly_actor.permissions = vec!["inventory.read".to_owned()];
    let transit_readonly_actor = run_guard("inventory_guard_attachment_owner_transit", transit_base.clone(), Some(readonly_actor)).await.expect_err("transit actor requires prepare");
    assert_eq!(transit_readonly_actor.code, "INVENTORY_ACTOR_FORBIDDEN");
    let mut prepare_actor = guard_actor.clone();
    prepare_actor.permissions = vec!["inventory.prepare".to_owned()];
    let parent_prepare_actor = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_base.clone(), Some(prepare_actor)).await.expect_err("parent actor requires read");
    assert_eq!(parent_prepare_actor.code, "INVENTORY_ACTOR_FORBIDDEN");
    let mut foreign_actor = guard_actor.clone();
    foreign_actor.company = "company-2".to_owned();
    let foreign_company = run_guard("inventory_guard_attachment_owner_transit", transit_base.clone(), Some(foreign_actor)).await.expect_err("foreign company actor fails closed");
    assert_eq!(foreign_company.code, "INVENTORY_ACTOR_FORBIDDEN");
    let swapped_assignment = run_guard("inventory_guard_attachment_owner_transfers_transit_parent", parent_binds("transfer-1", 3, "transit-1", 1, json!("branch-1"), "user-1", "user-1", 1), Some(guard_actor.clone())).await.expect_err("swapped assignment bind fails closed");
    assert_eq!(swapped_assignment.code, "INVENTORY_ACTOR_FORBIDDEN");
    let swapped_user = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-1", 1, "assignment-1", "assignment-1", "guard_full", 1), Some(guard_actor.clone())).await.expect_err("swapped user bind fails closed");
    assert_eq!(swapped_user.code, "INVENTORY_ACTOR_FORBIDDEN");
    let mismatched_version = run_guard("inventory_guard_attachment_owner_transit", transit_binds("transit-1", 1, "assignment-1", "user-1", "guard_full", 99), Some(guard_actor.clone())).await.expect_err("mismatched assignment version fails closed");
    assert_eq!(mismatched_version.code, "INVENTORY_ACTOR_FORBIDDEN");
    let mut guard_verify = pool.raw().acquire().await.unwrap();
    let seeded_transfer: (i64, String) = sqlx::query_as("SELECT version,status FROM inventory_transfers WHERE id=$1").bind("transfer-1").fetch_one(&mut *guard_verify).await.unwrap();
    assert_eq!(seeded_transfer, (3, "posted".to_owned()));
    let seeded_transit: (i64, String) = sqlx::query_as("SELECT version,status FROM inventory_transit WHERE id=$1").bind("transit-1").fetch_one(&mut *guard_verify).await.unwrap();
    assert_eq!(seeded_transit, (1, "awaiting_dispatch".to_owned()));
    let seeded_count: i64 = sqlx::query_scalar("SELECT count(*) FROM inventory_transit WHERE transfer_id LIKE 'transfer-%'").fetch_one(&mut *guard_verify).await.unwrap();
    assert_eq!(seeded_count, 14, "step=seeded_transit_count");
}
