//! Pinned owner-local proofs for the IAM console slice: overview /
//! my-access / audit / inspector / matrix-export reads and the
//! grant / mapping / migration / emergency / evidence commands,
//! through the public domain, application ports and HTTP router.
use erpx_identity_access_server::public::iam_console::{
    AuditCursor, EvidenceInput, EvidencePrepare, EvidenceTarget, IamConsoleActor, IamConsoleCommandPorts,
    IamConsoleFuture, IamConsoleReadPorts, IamEvidencePorts, IamInspectorPorts, IamMyAccessPorts,
    audit_needle, bind_iam_evidence, csv_cell, format_audit_cursor, iam_audit_history,
    iam_overview, inspect_iam_access, matrix_export, own_iam_access, parse_audit_cursor,
    parse_evidence_input, parse_migration_input, prepare_migration, propose_assignment_grant,
    propose_directory_mapping, propose_emergency,
};
use erpx_identity_access_server::public::iam_console_http::{
    IamConsoleHttpBackend, IamConsoleHttpCommand, IamConsoleHttpFuture, IamConsoleHttpRequest,
    IamConsoleHttpResponse, IamConsoleHttpTarget, iam_console_http_router,
};
use erpx_identity_access_server::public::permission_catalog::{
    PermissionAvailability, PermissionEdition, PermissionMetadata, PermissionNamespace,
};
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

fn def(
    id: &str,
    namespace: PermissionNamespace,
    conditions: &[&str],
    identity_based: bool,
) -> PermissionMetadata {
    PermissionMetadata {
        id: id.into(),
        label: id.into(),
        module: id.split('.').next().unwrap_or_default().into(),
        roles: vec!["finance_role".into()],
        conditions: conditions.iter().map(|s| s.to_string()).collect(),
        risk: "normal".into(),
        availability: PermissionAvailability::Live,
        namespace,
        permitted_scopes: None,
        identity_based,
        edition: PermissionEdition::Community,
    }
}

fn definitions() -> Vec<PermissionMetadata> {
    vec![
        def("iam.read", PermissionNamespace::Customer, &[], false),
        def("iam.self", PermissionNamespace::Customer, &[], true),
        def("iam.manage", PermissionNamespace::Customer, &[], false),
        def("iam.export", PermissionNamespace::Customer, &[], false),
        def("iam.recovery", PermissionNamespace::Customer, &[], false),
        def(
            "finance.read",
            PermissionNamespace::Customer,
            &["Amount limits apply"],
            false,
        ),
        def(
            "platform.iam.read",
            PermissionNamespace::Platform,
            &[],
            false,
        ),
    ]
}

fn actor() -> IamConsoleActor {
    IamConsoleActor {
        user_id: "actor-1".into(),
        assignment_id: "a-actor".into(),
        company_id: "co-1".into(),
        session_id: "s-1".into(),
        holding_id: Some("h-1".into()),
        scope_kind: "holding".into(),
        scope_node_id: None,
        branch_id: None,
        department_id: None,
        platform: false,
        role: "holding_owner".into(),
        permissions: vec![
            "iam.read".into(),
            "iam.self".into(),
            "iam.manage".into(),
            "iam.export".into(),
            "iam.recovery".into(),
        ],
        grantable_permissions: vec!["finance.read".into()],
        person_id: Some("p-actor".into()),
        fresh_until: Some(i64::MAX / 2),
    }
}

struct ReadProbe;
impl IamConsoleReadPorts for ReadProbe {
    fn ready_control<'a>(&'a mut self) -> IamConsoleFuture<'a, ()> {
        Box::pin(async move { Ok(()) })
    }
    fn role_ids<'a>(&'a mut self, _c: &'a str) -> IamConsoleFuture<'a, Vec<String>> {
        Box::pin(async move { Ok(vec!["finance_role".into()]) })
    }
    fn role<'a>(&'a mut self, _c: &'a str, _id: &'a str) -> IamConsoleFuture<'a, Option<Value>> {
        Box::pin(async move {
            Ok(Some(
                json!({"id": "finance_role", "name": "Finance", "revision": 3, "permissions": ["finance.read"] }),
            ))
        })
    }
    fn audit_page<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _n: &'a str,
        _after: Option<&'a AuditCursor>,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            Ok((0..101).map(|i| json!({"id": format!("00000000-0000-0000-0000-{:012}", 1000 + i), "created_at": 5000 - i, "evidence": "{\"k\":1}"})).collect())
        })
    }
    fn assignments<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _s: bool,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            Ok(vec![
                json!({"id": "a1", "user_id": "u1", "role": "finance_role", "scope_kind": "holding", "scope_node_id": null, "valid_until": 9_999_999_999_i64, "source": "manual", "branch_id": null}),
            ])
        })
    }
    fn people<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn nodes<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn migrations<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn users<'a>(&'a mut self, _ids: &'a [String]) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            Ok(vec![
                json!({"id": "u1", "name": "User One", "email": "u@x.test"}),
            ])
        })
    }
    fn mfa_status<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Option<bool>> {
        Box::pin(async move { Ok(Some(true)) })
    }
    fn campaigns<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn campaign_items<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _c: &'a [Value],
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn sessions<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move { Ok(json!([])) })
    }
    fn connections<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _m: bool,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn groups<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn previews<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn mappings<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn identities<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn reviews<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn recent_audit<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn assignment_active<'a>(
        &'a mut self,
        _id: &'a str,
        _now: i64,
    ) -> IamConsoleFuture<'a, Option<bool>> {
        Box::pin(async move { Ok(Some(true)) })
    }
}

struct InspectorProbe {
    reads: ReadProbe,
}
impl IamInspectorPorts for InspectorProbe {
    fn overview<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move {
            iam_overview(
                &definitions(),
                &mut self.reads,
                actor,
                false,
                1_700_000_000_000,
            )
            .await
        })
    }
    fn person<'a>(&'a mut self, _c: &'a str, _u: &'a str) -> IamConsoleFuture<'a, Option<String>> {
        Box::pin(async move { Ok(Some("p1".into())) })
    }
    fn aliases<'a>(&'a mut self, _c: &'a str, _p: &'a str) -> IamConsoleFuture<'a, Vec<String>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn access<'a>(
        &'a mut self,
        _t: &'a Value,
        _k: &'a str,
        _id: &'a str,
    ) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move { Ok(json!({})) })
    }
    fn record<'a>(
        &'a mut self,
        _c: &'a str,
        _k: &'a str,
        _id: &'a str,
    ) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move { Ok(json!({})) })
    }
    fn flow<'a>(
        &'a mut self,
        _t: &'a Value,
        _k: &'a str,
        _id: &'a str,
    ) -> IamConsoleFuture<'a, (bool, Option<String>)> {
        Box::pin(async move { Ok((true, None)) })
    }
    fn is_api_error(_error: &BusinessError) -> bool {
        true
    }
}

struct MyAccessProbe;
impl IamMyAccessPorts for MyAccessProbe {
    fn holdings<'a>(&'a mut self) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![json!({"id": "h1", "displayName": "Acme"})]) })
    }
    fn holding_assignments<'a>(
        &'a mut self,
        _h: &'a str,
        _u: &'a str,
        _now: i64,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            Ok(vec![
                json!({"id": "a1", "company_id": "co-1", "company_name": "Acme HQ", "role": "finance_role", "scope_kind": "holding", "scope_name": "Company", "valid_until": 9_999_999_999_i64, "active": true, "identity_status": "active", "login_policy": "local", "source": "manual"}),
            ])
        })
    }
    fn platform_assignments<'a>(
        &'a mut self,
        _u: &'a str,
        _now: i64,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn role<'a>(
        &'a mut self,
        _h: Option<&'a str>,
        _c: &'a str,
        _id: &'a str,
    ) -> IamConsoleFuture<'a, Option<Value>> {
        Box::pin(async move {
            Ok(Some(
                json!({"id": "finance_role", "name": "Finance", "revision": 3, "permissions": ["finance.read"] }),
            ))
        })
    }
}

struct CommandProbe {
    reviews: Arc<Mutex<Vec<String>>>,
    batches: Arc<Mutex<Vec<String>>>,
}
impl IamConsoleCommandPorts for CommandProbe {
    fn user_exists<'a>(&'a mut self, _u: &'a str) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(true) })
    }
    fn validate_grant<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        grant: &'a Value,
        _p: &'a str,
        _now: i64,
    ) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move {
            let mut out = grant.clone();
            if out.get("validUntil").and_then(Value::as_i64) == Some(0) {
                out["validUntil"] = json!(9_999_999_999_i64);
            }
            if out.get("expectedRoleRevision").is_none() {
                out["expectedRoleRevision"] = json!(3);
            }
            Ok(out)
        })
    }
    fn insert_review<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        kind: &'a str,
        _p: &'a Value,
        _r: &'a str,
        _now: i64,
        new_id: &'a str,
    ) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move {
            self.reviews.lock().unwrap().push(kind.to_owned());
            Ok(json!({"id": new_id}))
        })
    }
    fn known_group<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _c: &'a str,
        _g: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(false) })
    }
    fn preview_group_ids<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _c: &'a str,
    ) -> IamConsoleFuture<'a, Vec<String>> {
        Box::pin(async move { Ok(vec!["g1".into()]) })
    }
    fn fresh_connection<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _c: &'a str,
        _n: i64,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(true) })
    }
    fn linked_person<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _p: &'a str,
        _u: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(true) })
    }
    fn unlinked_identity<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _i: &'a str,
        _c: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(true) })
    }
    fn same_person<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _u: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(false) })
    }
    fn protected_identity<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _u: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(false) })
    }
    fn platform_identity<'a>(&'a mut self, _u: &'a str) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(false) })
    }
    fn insert_migration_batch<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        id: &'a str,
        _c: &'a str,
        _u: &'a Value,
        _now: i64,
    ) -> IamConsoleFuture<'a, ()> {
        Box::pin(async move {
            self.batches.lock().unwrap().push(id.to_owned());
            Ok(())
        })
    }
    fn recovery_owner<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _u: &'a str,
        _o: &'a str,
        _now: i64,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(true) })
    }
    fn recovery_identity<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _u: &'a str,
    ) -> IamConsoleFuture<'a, Option<Value>> {
        Box::pin(async move { Ok(Some(json!({"login_policy": "local", "status": "active"}))) })
    }
    fn local_recovery_ready<'a>(&'a mut self, _u: &'a str) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(true) })
    }
}

struct EvidenceProbe;
impl IamEvidencePorts for EvidenceProbe {
    fn authorize_company_with_mfa<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _now: i64,
    ) -> IamConsoleFuture<'a, ()> {
        Box::pin(async move { Ok(()) })
    }
    fn authorize_permission<'a>(
        &'a mut self,
        _d: &'a [PermissionMetadata],
        _a: &'a IamConsoleActor,
    ) -> IamConsoleFuture<'a, ()> {
        Box::pin(async move { Ok(()) })
    }
    fn lock_target<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _t: EvidenceTarget,
        _id: &'a str,
    ) -> IamConsoleFuture<'a, Option<(i64, String)>> {
        Box::pin(async move { Ok(Some((2, "pending".into()))) })
    }
    fn prepare<'a>(
        &'a mut self,
        _request: &'a EvidencePrepare<'a>,
    ) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move { Ok(json!([{"id": "att-1"}])) })
    }
    fn commit_prepared<'a>(&'a mut self) -> IamConsoleFuture<'a, ()> {
        Box::pin(async move { Ok(()) })
    }
    fn advance_target<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _t: EvidenceTarget,
        _id: &'a str,
    ) -> IamConsoleFuture<'a, ()> {
        Box::pin(async move { Ok(()) })
    }
}

#[test]
fn audit_needle_cursor_and_csv_rules_are_retained() {
    assert_eq!(audit_needle("a%b_c\\d"), "%a\\%b\\_c\\\\d%");
    assert_eq!(
        format_audit_cursor(7, "00000000-0000-0000-0000-000000000001"),
        "{\"createdAt\":7,\"id\":\"00000000-0000-0000-0000-000000000001\"}"
    );
    let parsed =
        parse_audit_cursor("{\"createdAt\":7,\"id\":\"00000000-0000-0000-0000-000000000001\"}")
            .unwrap();
    assert_eq!(parsed.created_at, 7);
    assert_eq!(
        parse_audit_cursor("{\"createdAt\":-1,\"id\":\"x\"}")
            .unwrap_err()
            .code,
        "INVALID_CURSOR"
    );
    assert_eq!(
        parse_audit_cursor("{\"createdAt\":7,\"id\":\"nope\"}")
            .unwrap_err()
            .code,
        "INVALID_CURSOR"
    );
    assert_eq!(csv_cell("=1+1"), "\"'=1+1\"");
    assert_eq!(csv_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
    assert_eq!(csv_cell("plain"), "\"plain\"");
}

#[test]
fn evidence_and_migration_parsing_boundaries() {
    let ok = parse_evidence_input(
        &json!({"expectedVersion": 2, "attachmentSetIds": ["a1"], "reason": "  Sanitized proof  "}),
    )
    .unwrap();
    assert_eq!(ok.reason, "Sanitized proof");
    assert!(
        parse_evidence_input(
            &json!({"expectedVersion": 0, "attachmentSetIds": ["a1"], "reason": "abc"})
        )
        .is_err()
    );
    assert!(
        parse_evidence_input(
            &json!({"expectedVersion": 1, "attachmentSetIds": [], "reason": "abc"})
        )
        .is_err()
    );
    assert!(
        parse_evidence_input(
            &json!({"expectedVersion": 1, "attachmentSetIds": ["a"], "reason": "abc", "extra": 1})
        )
        .is_err()
    );
    let migration = parse_migration_input(&json!({
        "connectionId": "c1",
        "reason": "  Migrate staff  ",
        "users": [{"localUserId": "u1", "identityId": "i1", "personId": "p1", "grants": [{"roleId": "r1", "scopeKind": "holding", "validUntil": 99, "reason": "Staff role"}]}]
    })).unwrap();
    assert_eq!(migration.reason, "Migrate staff");
    assert_eq!(migration.users[0].grants[0]["validUntil"], json!(99));
    assert!(
        parse_migration_input(&json!({"connectionId": "c1", "reason": "abc", "users": []}))
            .is_err()
    );
}

#[tokio::test]
async fn overview_audit_inspector_matrix_and_my_access() {
    let defs = definitions();
    let now = 1_700_000_000_000_i64;
    let overview = iam_overview(&defs, &mut ReadProbe, &actor(), false, now)
        .await
        .unwrap();
    assert_eq!(overview["assignments"][0]["active"], json!(true));
    let decisions = overview["decisions"][0]["decisions"].as_array().unwrap();
    let finance = decisions
        .iter()
        .find(|d| d["permission"] == "finance.read")
        .unwrap();
    assert_eq!(finance["result"], json!("conditional"));
    assert_eq!(finance["revision"], json!(3));
    let iam_read = decisions
        .iter()
        .find(|d| d["permission"] == "iam.read")
        .unwrap();
    assert_eq!(iam_read["result"], json!("denied"));

    let audit = iam_audit_history(&defs, &mut ReadProbe, &actor(), "needle", None)
        .await
        .unwrap();
    assert_eq!(audit["items"].as_array().unwrap().len(), 100);
    assert!(audit["nextCursor"].is_string());
    assert_eq!(audit["items"][0]["evidence"], json!({"k": 1}));

    let (csv, payload) = matrix_export(&overview, &["a1".into()]).unwrap();
    assert!(csv.starts_with("\"User\",\"Assignment\",\"Permission\""));
    assert_eq!(
        payload["rows"].as_u64().unwrap() as usize,
        csv.lines().count() - 1
    );
    assert!(matrix_export(&overview, &[]).is_err());

    let mine = own_iam_access(&defs, &mut MyAccessProbe, "u1", now)
        .await
        .unwrap();
    assert_eq!(mine[0]["company"], json!("Acme \u{00b7} Acme HQ"));
    assert_eq!(mine[0]["identity"], json!("local"));

    let inspected = inspect_iam_access(
        &mut InspectorProbe { reads: ReadProbe },
        &actor(),
        &json!({"userId": "u1", "assignmentId": "a1", "permission": "finance.read", "recordType": "invoice", "recordId": "r1"}),
    ).await.unwrap();
    assert_eq!(inspected["result"], json!("allowed"));
    assert_eq!(inspected["executionAuthorized"], json!(false));

    let foreign_user = inspect_iam_access(
        &mut InspectorProbe { reads: ReadProbe },
        &actor(),
        &json!({"userId": "u2", "assignmentId": "a1", "permission": "finance.read", "recordType": "invoice", "recordId": "r1"}),
    ).await.unwrap_err();
    assert_eq!(foreign_user.code, "ASSIGNMENT_NOT_FOUND");
    assert_eq!(format!("{:?}", foreign_user.kind), "NotFound");

    let foreign_assignment = inspect_iam_access(
        &mut InspectorProbe { reads: ReadProbe },
        &actor(),
        &json!({"userId": "u1", "assignmentId": "a9", "permission": "finance.read", "recordType": "invoice", "recordId": "r1"}),
    ).await.unwrap_err();
    assert_eq!(foreign_assignment.code, "ASSIGNMENT_NOT_FOUND");
    assert_eq!(format!("{:?}", foreign_assignment.kind), "NotFound");
}

#[tokio::test]
async fn grant_mapping_migration_emergency_and_evidence_commands() {
    let defs = definitions();
    let now = 1_700_000_000_000_i64;
    let reviews = Arc::new(Mutex::new(Vec::new()));
    let batches = Arc::new(Mutex::new(Vec::new()));
    let mut commands = CommandProbe {
        reviews: reviews.clone(),
        batches: batches.clone(),
    };

    let grant = propose_assignment_grant(&defs, &mut commands, &actor(),
        &json!({"userId": "u2", "roleId": "finance_role", "scopeKind": "holding", "validUntil": 99, "reason": "Finance duties"}),
        now, "rev-grant").await.unwrap();
    assert_eq!(grant["status"], json!("pending"));

    let mapping = propose_directory_mapping(&defs, &mut commands, &actor(),
        &json!({"connectionId": "c1", "groupId": "g1", "roleId": "finance_role", "scopeKind": "holding", "scopeNodeId": null, "validUntil": 99, "reason": "Map finance group"}),
        now, "rev-map").await.unwrap();
    assert_eq!(mapping["id"], json!("rev-map"));
    assert!(propose_directory_mapping(&defs, &mut commands, &actor(),
        &json!({"connectionId": "c1", "groupId": "g-unknown", "roleId": "finance_role", "scopeKind": "holding", "validUntil": 99, "reason": "Map finance group"}),
        now, "rev-map-2").await.is_err());

    let migration_input = json!({
        "connectionId": "c1", "reason": "Migrate staff",
        "users": [{"localUserId": "u1", "identityId": "i1", "personId": "p1", "grants": [{"roleId": "finance_role", "scopeKind": "holding", "validUntil": 99, "reason": "Staff role"}]}]
    });
    let prepared = prepare_migration(
        &defs,
        &mut commands,
        &actor(),
        &migration_input,
        now,
        "rev-mig",
        "batch-1",
    )
    .await
    .unwrap();
    assert_eq!(prepared["batchId"], json!("batch-1"));
    let duplicate = json!({
        "connectionId": "c1", "reason": "Migrate staff",
        "users": [
            {"localUserId": "u1", "identityId": "i1", "personId": "p1", "grants": [{"roleId": "finance_role", "scopeKind": "holding", "validUntil": 99, "reason": "Staff role"}]},
            {"localUserId": "u1", "identityId": "i2", "personId": "p2", "grants": [{"roleId": "finance_role", "scopeKind": "holding", "validUntil": 99, "reason": "Staff role"}]}
        ]
    });
    assert_eq!(
        prepare_migration(
            &defs,
            &mut commands,
            &actor(),
            &duplicate,
            now,
            "rev-dup",
            "batch-2"
        )
        .await
        .unwrap_err()
        .code,
        "DUPLICATE_MIGRATION_MEMBER"
    );

    let emergency = propose_emergency(
        &defs,
        &mut commands,
        &actor(),
        &json!({"userId": "u3"}),
        now,
        "rev-emg",
    )
    .await
    .unwrap();
    assert_eq!(emergency["status"], json!("pending"));
    assert_eq!(
        reviews.lock().unwrap().join(","),
        "assignment.grant,mapping.activate,migration.activate,emergency.designate"
    );
    assert_eq!(batches.lock().unwrap().join(","), "batch-1");

    let bound = bind_iam_evidence(
        &defs,
        &mut EvidenceProbe,
        &actor(),
        EvidenceTarget::IamReview,
        "rev-1",
        &json!({"expectedVersion": 2, "attachmentSetIds": ["att-1"], "reason": "Sanitized proof"}),
        now,
    )
    .await
    .unwrap();
    assert_eq!(bound["version"], json!(3));
    assert_eq!(bound["status"], json!("pending"));
    assert!(bind_iam_evidence(&defs, &mut EvidenceProbe, &actor(), EvidenceTarget::IamMigration, "m1",
        &json!({"expectedVersion": 9, "attachmentSetIds": ["att-1"], "reason": "Sanitized proof"}), now).await.is_err());
}

struct HttpProbe {
    seen: Arc<Mutex<Vec<String>>>,
}
impl IamConsoleHttpBackend for HttpProbe {
    fn execute<'a>(
        &'a self,
        request: IamConsoleHttpRequest<'a>,
    ) -> IamConsoleHttpFuture<'a, IamConsoleHttpResponse> {
        Box::pin(async move {
            let label = match &request.command {
                IamConsoleHttpCommand::Overview => "overview".to_owned(),
                IamConsoleHttpCommand::MyAccess => "my-access".to_owned(),
                IamConsoleHttpCommand::Audit { search, cursor } => {
                    format!("audit|{search}|{}", cursor.as_deref().unwrap_or(""))
                }
                IamConsoleHttpCommand::Inspector { input } => format!(
                    "inspector|{}",
                    input["permission"].as_str().unwrap_or_default()
                ),
                IamConsoleHttpCommand::MatrixExport { assignment_ids } => {
                    format!("matrix|{}", assignment_ids.join(","))
                }
                IamConsoleHttpCommand::Grant {
                    idempotency_key, ..
                } => format!("grant|{idempotency_key}"),
                IamConsoleHttpCommand::Mapping {
                    idempotency_key, ..
                } => format!("mapping|{idempotency_key}"),
                IamConsoleHttpCommand::Migration {
                    idempotency_key, ..
                } => format!("migration|{idempotency_key}"),
                IamConsoleHttpCommand::Emergency {
                    idempotency_key, ..
                } => format!("emergency|{idempotency_key}"),
                IamConsoleHttpCommand::ReviewEvidence {
                    review_id,
                    idempotency_key,
                    ..
                } => format!("review-evidence|{review_id}|{idempotency_key}"),
                IamConsoleHttpCommand::MigrationEvidence {
                    migration_id,
                    idempotency_key,
                    ..
                } => format!("migration-evidence|{migration_id}|{idempotency_key}"),
            };
            self.seen.lock().unwrap().push(label);
            if matches!(request.command, IamConsoleHttpCommand::MatrixExport { .. }) {
                return Ok(IamConsoleHttpResponse::csv("\"User\"\r\n\"u1\"".into()));
            }
            Ok(IamConsoleHttpResponse {
                data: json!({"ok": true}),
                context: json!({"userId": "actor"}),
                csv: None,
            })
        })
    }
}

async fn raw_http(addr: std::net::SocketAddr, raw: String) -> (u16, String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let text = String::from_utf8_lossy(&bytes).to_string();
    let status = text
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|v| v.parse().ok())
        .unwrap();
    (status, text)
}

fn get(path: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n")
}
fn post(path: &str, key: Option<&str>, body: &str) -> String {
    let key = key
        .map(|value| format!("Idempotency-Key: {value}\r\n"))
        .unwrap_or_default();
    format!(
        "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\n{key}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[tokio::test]
async fn http_router_serves_every_console_family() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = iam_console_http_router(vec![IamConsoleHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(HttpProbe { seen: seen.clone() }),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    for path in [
        "/api/v1/holdings/acme/iam/overview",
        "/api/v1/holdings/acme/iam/my-access",
        "/api/v1/holdings/acme/iam/audit?search=needle",
        "/api/v1/holdings/acme/iam/inspector?userId=u1&assignmentId=a1&permission=finance.read",
    ] {
        let (status, _) = raw_http(addr, get(path)).await;
        assert_eq!(status, 200, "{path}");
    }
    let (status, text) = raw_http(
        addr,
        get("/api/v1/holdings/acme/iam/matrix/export?assignment=a1&assignment=a2"),
    )
    .await;
    assert_eq!(status, 200);
    assert!(text.contains("text/csv"));
    let (status, _) = raw_http(addr, get("/api/v1/holdings/acme/iam/matrix/export")).await;
    assert_eq!(status, 422);

    for (path, body) in [
        ("/api/v1/holdings/acme/iam/assignments", "{}"),
        ("/api/v1/holdings/acme/iam/mappings", "{}"),
        ("/api/v1/holdings/acme/iam/migrations", "{}"),
        ("/api/v1/holdings/acme/iam/emergency", "{}"),
        ("/api/v1/holdings/acme/iam/reviews/rev-1/evidence", "{}"),
        ("/api/v1/holdings/acme/iam/migrations/mig-1/evidence", "{}"),
    ] {
        let (status, _) = raw_http(addr, post(path, Some("console-key-1"), body)).await;
        assert_eq!(status, 200, "{path}");
    }
    let (status, _) = raw_http(
        addr,
        post("/api/v1/holdings/acme/iam/assignments", None, "{}"),
    )
    .await;
    assert_eq!(status, 422);
    let (status, _) = raw_http(addr, get("/api/v1/holdings/acme/iam/unknown")).await;
    assert_eq!(status, 404);

    let joined = seen.lock().unwrap().join(";");
    assert!(
        joined.contains("overview;my-access;audit|needle|;inspector|finance.read"),
        "{joined}"
    );
    assert!(joined.contains("matrix|a1,a2"), "{joined}");
    assert!(joined.contains("grant|console-key-1"), "{joined}");
    assert!(
        joined.contains("review-evidence|rev-1|console-key-1"),
        "{joined}"
    );
    assert!(
        joined.contains("migration-evidence|mig-1|console-key-1"),
        "{joined}"
    );
}
