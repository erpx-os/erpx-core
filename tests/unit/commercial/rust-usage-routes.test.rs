use erpx_commercial_server::public::usage_report::{
    ActiveSeatSnapshot, AiUsageFact, HoldingUsageData, MonthlySeatSummary, StorageRowFact,
    USAGE_READ_PERMISSION, UsageAssignment, UsageBinding, UsageGrant, UsageKind, UsageNodeFact,
    UsageRole, UsageScope, UsageSelected, authorize_usage_scope, holding_report_value,
    month_bounds,
};
use erpx_platform_shared_server::public::FailureKind;

const READ_PERMISSIONS: &[&str] = &[USAGE_READ_PERMISSION];
const OWNER_ASSIGNMENTS: &[UsageAssignment<'static>] = &[UsageAssignment {
    id: "selected",
    node_id: None,
}];
const MANAGER_ASSIGNMENTS: &[UsageAssignment<'static>] = &[UsageAssignment {
    id: "selected",
    node_id: Some("bangkok"),
}];
const OTHER_BRANCH_ASSIGNMENTS: &[UsageAssignment<'static>] = &[UsageAssignment {
    id: "selected",
    node_id: Some("chiang-mai"),
}];
const DUPLICATE_ASSIGNMENTS: &[UsageAssignment<'static>] = &[
    UsageAssignment {
        id: "selected",
        node_id: Some("bangkok"),
    },
    UsageAssignment {
        id: "selected",
        node_id: Some("bangkok"),
    },
];

fn owner_grant() -> UsageGrant<'static> {
    UsageGrant {
        holding_id: "h001",
        holding_slug: "acme",
        role: UsageRole::HoldingOwner,
        permissions: READ_PERMISSIONS,
        assignment_kind: UsageKind::Holding,
        assignment_id: "selected",
        assignments: OWNER_ASSIGNMENTS,
    }
}

fn manager_grant() -> UsageGrant<'static> {
    UsageGrant {
        holding_id: "h001",
        holding_slug: "acme",
        role: UsageRole::OperationsManager,
        permissions: READ_PERMISSIONS,
        assignment_kind: UsageKind::Branch,
        assignment_id: "selected",
        assignments: MANAGER_ASSIGNMENTS,
    }
}

fn selected_holding() -> UsageSelected<'static> {
    UsageSelected {
        holding_slug: "acme",
        kind: UsageKind::Holding,
        branch_id: None,
    }
}

fn selected_branch() -> UsageSelected<'static> {
    UsageSelected {
        holding_slug: "acme",
        kind: UsageKind::Branch,
        branch_id: Some("bangkok"),
    }
}

fn denied(grant: &UsageGrant<'_>, selected: &UsageSelected<'_>) {
    let error = authorize_usage_scope(grant, selected).expect_err("denied");
    assert_eq!(error.kind, FailureKind::Forbidden);
    assert_eq!(error.code, "FORBIDDEN");
}

fn data(start: i64) -> HoldingUsageData {
    HoldingUsageData {
        nodes: vec![
            UsageNodeFact {
                id: "c001".to_owned(),
                display_name: "Company".to_owned(),
            },
            UsageNodeFact {
                id: "bangkok".to_owned(),
                display_name: "Bangkok".to_owned(),
            },
        ],
        ai: vec![AiUsageFact {
            id: "meter".to_owned(),
            company_id: "c001".to_owned(),
            branch_id: Some("bangkok".to_owned()),
            model: "model".to_owned(),
            feature: "AI".to_owned(),
            status: Some("failed".to_owned()),
            input_tokens: 5,
            output_tokens: 3,
            funding_source: "erpx".to_owned(),
            created_at: start + 1000,
            gateway_status: Some("failed".to_owned()),
            provider: None,
            gateway_model: None,
            units_json: None,
            provider_statement_id: None,
            verified_cost_satang: None,
            verified_at: None,
            reconciled_at: None,
        }],
        storage: vec![StorageRowFact {
            id: "file-1".to_owned(),
            company_id: "c001".to_owned(),
            branch_id: Some("bangkok".to_owned()),
            bytes: 20_100_000_000,
            created_at: start,
            destroyed_at: None,
        }],
        unreconciled_count: Some(0),
        reconciliation_ready: Some(true),
        monthly_seats: MonthlySeatSummary::unavailable(),
        active_seats: ActiveSeatSnapshot::measured(7, 1000),
    }
}

fn report(scope: &UsageScope) -> serde_json::Value {
    let (start, end) = month_bounds("2026-09").expect("bounds");
    let binding = UsageBinding {
        id: "h001".to_owned(),
        slug: "acme".to_owned(),
        display_name: "Acme Group".to_owned(),
    };
    holding_report_value(
        &binding,
        "2026-09",
        start,
        end,
        scope.branch_id(),
        scope.owner(),
        &data(start),
    )
    .expect("report")
}

#[test]
fn holding_owner_reads_all_measured_usage() {
    assert_eq!(USAGE_READ_PERMISSION, "billing.usage.read");
    let scope = authorize_usage_scope(&owner_grant(), &selected_holding()).expect("authorized");
    assert_eq!(
        scope,
        UsageScope::Holding {
            holding_id: "h001".to_owned()
        }
    );
    assert!(scope.owner());
    assert_eq!(scope.holding_id(), "h001");
    assert_eq!(scope.branch_id(), None);
    let value = report(&scope);
    let report = &value["data"];
    assert_eq!(report["scope"], "holding");
    let holding = &report["holdings"][0];
    assert_eq!(
        holding["sandboxStoragePreview"],
        serde_json::json!({"status": "estimated", "amountSatang": 50})
    );
    assert_eq!(
        holding["seatUsage"],
        serde_json::json!({
            "monthly": {"status": "unavailable", "distinctUsers": null, "activeSeatMilliseconds": null},
            "activeNow": {"status": "measured", "count": 7, "asOf": 1000},
        })
    );
    assert_eq!(holding["meterCoverage"]["seat"], "unavailable");
    assert_eq!(holding["meterCoverage"]["storage"], "measured");
    assert_eq!(
        holding["totals"]["ai"],
        serde_json::json!({"requests": 1, "inputTokens": 5, "outputTokens": 3})
    );
    assert_eq!(
        holding["totals"]["storage"]["averageDailyBytes"],
        20_100_000_000_i64
    );
    let items = report["items"].as_array().expect("items");
    let ai = items.iter().find(|item| item["id"] == "meter").expect("ai");
    assert_eq!(ai["quantity"], 8);
    assert_eq!(ai["source"], "AI \u{00B7} model \u{00B7} Failed");
    assert_eq!(ai["requestStatus"], "failed");
    assert_eq!(ai["pricingStatus"], "unpriced");
    assert_eq!(ai["fundingSource"], "erpx");
    let stored = items
        .iter()
        .find(|item| item["id"] == "file-1")
        .expect("stored");
    assert_eq!(stored["averageDailyBytes"], 20_100_000_000_i64);
}

#[test]
fn branch_manager_is_limited_to_selected_branch_and_redacted() {
    let scope = authorize_usage_scope(&manager_grant(), &selected_branch()).expect("authorized");
    assert_eq!(
        scope,
        UsageScope::Branch {
            holding_id: "h001".to_owned(),
            branch_id: "bangkok".to_owned(),
        }
    );
    assert!(!scope.owner());
    assert_eq!(scope.branch_id(), Some("bangkok"));
    let value = report(&scope);
    let report = &value["data"];
    assert_eq!(report["scope"], "branch");
    let holding = &report["holdings"][0];
    assert!(holding.get("sandboxStoragePreview").is_none());
    assert!(holding.get("seatUsage").is_none());
    assert!(holding["meterCoverage"].get("seat").is_none());
    assert_eq!(holding["meterCoverage"]["ai"], "measured");
    assert!(
        holding["totals"]["storage"]
            .get("averageDailyBytes")
            .is_none()
    );
    assert_eq!(holding["totals"]["storage"]["bytes"], 20_100_000_000_i64);
    assert_eq!(
        holding["companies"][0]["branches"][0]["totals"]["storage"],
        serde_json::json!({"bytes": 20_100_000_000_i64, "fileCount": 1})
    );
    let items = report["items"].as_array().expect("items");
    assert_eq!(items.len(), 2);
    for item in items {
        assert_eq!(item["branchId"], "bangkok", "{item}");
        assert!(item.get("pricingStatus").is_none(), "{item}");
        assert!(item.get("fundingSource").is_none(), "{item}");
        assert!(item.get("estimatedSatang").is_none(), "{item}");
        assert!(item.get("averageDailyBytes").is_none(), "{item}");
        assert!(item.get("costStatus").is_none(), "{item}");
        assert!(item.get("costEvidenceKey").is_none(), "{item}");
    }
    let ai = items.iter().find(|item| item["id"] == "meter").expect("ai");
    assert_eq!(ai["requestStatus"], "failed");
    assert_eq!(ai["inputTokens"], 5);
    assert_eq!(ai["outputTokens"], 3);
}

#[test]
fn manager_holding_scope_and_wrong_assignment_are_denied() {
    denied(&manager_grant(), &selected_holding());
    let mut grant = manager_grant();
    grant.assignments = OTHER_BRANCH_ASSIGNMENTS;
    denied(&grant, &selected_branch());
    let grant = UsageGrant {
        assignment_id: "missing",
        ..manager_grant()
    };
    denied(&grant, &selected_branch());
    let mut grant = manager_grant();
    grant.assignments = DUPLICATE_ASSIGNMENTS;
    denied(&grant, &selected_branch());
    let mut grant = manager_grant();
    grant.assignment_kind = UsageKind::Holding;
    denied(&grant, &selected_branch());
    let selected = UsageSelected {
        branch_id: Some(""),
        ..selected_branch()
    };
    denied(&manager_grant(), &selected);
    let selected = UsageSelected {
        branch_id: None,
        ..selected_branch()
    };
    denied(&manager_grant(), &selected);
}

#[test]
fn permission_holding_and_role_mismatches_are_denied() {
    let mut grant = owner_grant();
    grant.permissions = &[];
    denied(&grant, &selected_holding());
    let mut grant = owner_grant();
    grant.permissions = &["billing.usage.write"];
    denied(&grant, &selected_holding());
    let selected = UsageSelected {
        holding_slug: "northstar",
        ..selected_holding()
    };
    denied(&owner_grant(), &selected);
    denied(&owner_grant(), &selected_branch());
    let mut grant = owner_grant();
    grant.role = UsageRole::OperationsManager;
    denied(&grant, &selected_holding());
    let mut grant = owner_grant();
    grant.holding_id = "";
    denied(&grant, &selected_holding());
    let mut grant = owner_grant();
    grant.assignments = MANAGER_ASSIGNMENTS;
    denied(&grant, &selected_holding());
}

#[test]
fn unknown_role_and_kind_fail_closed_at_parse() {
    assert_eq!(
        UsageRole::parse("holding_owner"),
        Some(UsageRole::HoldingOwner)
    );
    assert_eq!(
        UsageRole::parse("operations_manager"),
        Some(UsageRole::OperationsManager)
    );
    assert_eq!(UsageRole::parse("platform_admin"), None);
    assert_eq!(UsageRole::parse(""), None);
    assert_eq!(UsageKind::parse("holding"), Some(UsageKind::Holding));
    assert_eq!(UsageKind::parse("branch"), Some(UsageKind::Branch));
    assert_eq!(UsageKind::parse("department"), None);
    assert_eq!(UsageKind::parse(""), None);
}
