use erpx_manufacturing_server::public::bom::{
    BomActor, BomLine, BomOperation, BomReadFuture, BomReadRepository, BomSpecification,
    bom_specification,
};
use erpx_manufacturing_server::public::planning::{
    PlanningActor, PlanningContext, PlanningReadFuture, PlanningRecommendation, PlanningScenario,
    PlanningShortage, PlanningWorkspace, PlanningWorkspaceRepository, planning_recommendation,
    planning_scenario,
};
use erpx_manufacturing_server::public::specification::{
    CreateRequest, ReviewAction, ReviewRequest, SpecificationLineInput,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn bom_actor() -> BomActor {
    BomActor {
        user_id: "user".into(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: Some(RecordId::new("branch").unwrap()),
        department_id: None,
        permissions: vec!["records.read".into()],
        modules: vec!["manufacturing".into()],
        expires_at: NOW.get() + 60_000,
    }
}

fn specification() -> BomSpecification {
    BomSpecification {
        id: "spec".into(),
        company_id: "company".into(),
        name: "Bounded assembly".into(),
        mode: "bom".into(),
        output_product_id: "output".into(),
        batch_quantity_milli: 10_000,
        expected_yield_bps: 9_800,
        status: "draft".into(),
        created_by: "maker".into(),
        reviewed_by: None,
        version: 1,
        created_at: 100,
        updated_at: 100,
        lines: vec![BomLine {
            id: "line-a".into(),
            specification_id: "spec".into(),
            product_id: "material-a".into(),
            quantity_milli: 1_500,
            substitution_group: None,
            ordinal: 0,
        }],
        operations: vec![BomOperation {
            id: "operation-a".into(),
            specification_id: "spec".into(),
            resource_id: "resource".into(),
            resource_name: "Assembly line".into(),
            name: "Assemble".into(),
            setup_minutes: 5,
            run_minutes_per_batch: 30,
            ordinal: 0,
        }],
    }
}

struct BomRepo(Vec<BomSpecification>);

impl BomReadRepository for BomRepo {
    type Error = BusinessError;

    fn specifications<'a>(
        &'a mut self,
        _company: &'a CompanyId,
    ) -> BomReadFuture<'a, Vec<BomSpecification>, Self::Error> {
        Box::pin(async move { Ok(self.0.clone()) })
    }
}

#[tokio::test]
async fn bom_by_id_returns_the_full_record() {
    let mut repo = BomRepo(vec![specification()]);
    let found = bom_specification(&bom_actor(), &mut repo, "spec", NOW)
        .await
        .unwrap();
    assert_eq!(found, specification());
    assert_eq!(found.lines[0].product_id, "material-a");
    assert_eq!(found.operations[0].resource_name, "Assembly line");
}

#[tokio::test]
async fn bom_by_id_absent_is_not_found_and_denied_stays_denied() {
    let mut repo = BomRepo(vec![specification()]);
    let error = bom_specification(&bom_actor(), &mut repo, "missing", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.kind, FailureKind::NotFound);
    assert_eq!(error.code, "SPECIFICATION_NOT_FOUND");

    let mut denied = bom_actor();
    denied.permissions = vec!["records.write".into()];
    let error = bom_specification(&denied, &mut repo, "spec", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.kind, FailureKind::Forbidden);
    assert_eq!(error.code, "MANUFACTURING_BOM_PERMISSION_REQUIRED");

    let error = bom_specification(&bom_actor(), &mut repo, "bad\u{0001}id", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.kind, FailureKind::InvalidInput);
    assert_eq!(error.code, "MANUFACTURING_BOM_REQUEST_INVALID");
}

#[tokio::test]
async fn bom_by_id_invalid_source_is_unavailable_not_not_found() {
    let mut broken = specification();
    broken.name = "x".into();
    let mut repo = BomRepo(vec![broken]);
    let error = bom_specification(&bom_actor(), &mut repo, "spec", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.kind, FailureKind::Unavailable);
    assert_eq!(error.code, "MANUFACTURING_BOM_SOURCE_INVALID");
}

fn planning_actor() -> PlanningActor {
    PlanningActor {
        user_id: "planner".into(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: Some(RecordId::new("branch").unwrap()),
        department_id: None,
        permissions: vec!["records.read".into()],
        modules: vec!["planning".into()],
        expires_at: NOW.get() + 60_000,
    }
}

fn scenario() -> PlanningScenario {
    PlanningScenario {
        id: "scenario".into(),
        company_id: "company".into(),
        branch_id: "branch".into(),
        warehouse_id: "warehouse".into(),
        specification_id: "spec".into(),
        specification_version: 1,
        demand_quantity_milli: 10_000,
        due_date: "2026-12-20".into(),
        capacity_minutes: 480,
        status: "calculated".into(),
        created_by: "planner".into(),
        version: 1,
        created_at: 100,
        updated_at: 100,
        shortages: vec![PlanningShortage {
            product_id: "material-a".into(),
            required_milli: 5_000,
            available_milli: 1_000,
            incoming_milli: 0,
            shortage_milli: 4_000,
        }],
        context: PlanningContext::default(),
    }
}

fn recommendation() -> PlanningRecommendation {
    PlanningRecommendation {
        id: "rec".into(),
        company_id: "company".into(),
        branch_id: "branch".into(),
        scenario_id: "scenario".into(),
        scenario_version: 1,
        recommended_quantity_milli: 10_000,
        required_minutes: 120,
        feasible_date: "2026-12-20".into(),
        status: "proposed".into(),
        created_by: "planner".into(),
        reviewed_by: None,
        version: 1,
        created_at: 100,
        updated_at: 100,
    }
}

fn workspace() -> PlanningWorkspace {
    PlanningWorkspace {
        scenarios: vec![scenario()],
        recommendations: vec![recommendation()],
        resources: Vec::new(),
        calendar: Vec::new(),
        allocations: Vec::new(),
    }
}

struct PlanningRepo(PlanningWorkspace);

impl PlanningWorkspaceRepository for PlanningRepo {
    type Error = BusinessError;

    fn workspace<'a>(
        &'a mut self,
        _actor: &'a PlanningActor,
    ) -> PlanningReadFuture<'a, PlanningWorkspace, Self::Error> {
        Box::pin(async move { Ok(self.0.clone()) })
    }
}

#[tokio::test]
async fn planning_by_id_returns_full_scenario_and_recommendation() {
    let mut repo = PlanningRepo(workspace());
    let found_scenario = planning_scenario(&planning_actor(), &mut repo, "scenario", NOW)
        .await
        .unwrap();
    assert_eq!(found_scenario, scenario());
    assert_eq!(found_scenario.shortages[0].shortage_milli, 4_000);
    let found_rec = planning_recommendation(&planning_actor(), &mut repo, "rec", NOW)
        .await
        .unwrap();
    assert_eq!(found_rec, recommendation());
}

#[tokio::test]
async fn planning_by_id_absent_and_denied_semantics() {
    let mut repo = PlanningRepo(workspace());
    let error = planning_scenario(&planning_actor(), &mut repo, "missing", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.kind, FailureKind::NotFound);
    assert_eq!(error.code, "PLANNING_SCENARIO_NOT_FOUND");
    let error = planning_recommendation(&planning_actor(), &mut repo, "missing", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.kind, FailureKind::NotFound);
    assert_eq!(error.code, "PLANNING_RECOMMENDATION_NOT_FOUND");

    let mut denied = planning_actor();
    denied.permissions = Vec::new();
    let error = planning_scenario(&denied, &mut repo, "scenario", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.kind, FailureKind::Forbidden);
    assert_eq!(error.code, "PLANNING_PERMISSION_REQUIRED");

    let error = planning_scenario(&planning_actor(), &mut repo, "bad\u{0001}id", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.kind, FailureKind::InvalidInput);
    assert_eq!(error.code, "PLANNING_REQUEST_INVALID");
}

#[tokio::test]
async fn planning_by_id_rejects_invalid_source_rows() {
    let mut broken = recommendation();
    broken.reviewed_by = Some("reviewer".into());
    let mut ws = workspace();
    ws.recommendations = vec![broken];
    let mut repo = PlanningRepo(ws);
    let error = planning_recommendation(&planning_actor(), &mut repo, "rec", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.kind, FailureKind::Unavailable);
    assert_eq!(error.code, "PLANNING_SOURCE_INVALID");
}

#[test]
fn specification_reason_bound_counts_unicode_scalars() {
    let review = |reason: String| {
        ReviewRequest {
            action: ReviewAction::Approve,
            expected_version: 1,
            reason,
        }
        .validate()
    };
    assert!(review("ก".repeat(3_000)).is_ok());
    assert!(review("ก".repeat(3_001)).is_err());
    assert!(review("😀".repeat(3_000)).is_ok());
    assert!(review("ok".into()).is_err());
    assert!(review("  padded reason  ".into()).is_ok());
}

#[test]
fn specification_text_bounds_count_unicode_scalars() {
    let create = |name: String, group: Option<String>| {
        CreateRequest {
            name,
            mode: "bom".into(),
            output_product_id: "output".into(),
            batch_quantity: "10".into(),
            expected_yield_bps: 9_800,
            lines: vec![SpecificationLineInput {
                product_id: "material-a".into(),
                quantity: "1.5".into(),
                substitution_group: group,
            }],
            operations: Vec::new(),
        }
        .validate()
    };
    assert!(create("ก".repeat(160), None).is_ok());
    assert!(create("ก".repeat(161), None).is_err());
    assert!(create("😀".repeat(160), None).is_ok());
    assert!(create("Assembly".into(), Some("ก".repeat(80))).is_ok());
    assert!(create("Assembly".into(), Some("ก".repeat(81))).is_err());
    assert!(create("Assembly".into(), Some("😀".repeat(80))).is_ok());
}
