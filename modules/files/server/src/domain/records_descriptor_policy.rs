//! Pure Files policy for the records-group attachment descriptor
//! fallback: `maintenance_work`, `field_service_visit`,
//! `production_run`, `planning_scenario`.
//!
//! Rust port of the generic descriptor fallback in the TypeScript
//! dispatcher (`descriptorScope` in
//! `application/attachments/policy.ts`) for the four descriptor
//! kinds whose registry entry is
//! `{readPermission: "records.read", writePermission: "records.write"}`.
//! All four share the Asset fallback shape exactly (permission
//! first, then the owner row, both-present Branch/Department
//! selector checks, `editable = operation !== "read"`, exact bigint
//! version); the kind table below mirrors the TypeScript registry
//! verbatim so a future per-kind permission change is a one-line
//! edit, not a new module.
//!
//! One encoded deviation: in production the adapter
//! (`adapters/attachments/policy.ts`) throws
//! `503 FIELD_FILES_NATIVE_REQUIRED` for `field_service_visit`
//! before the dispatcher runs, and the adapter `readDescriptor`
//! switch has no `field_service_visit` case. The pure fallback
//! below mirrors the inner `policy.ts` layer (which the guard
//! bypasses); the application port applies the guard first — see
//! `records_descriptor_native_required` and
//! `crate::application::records_descriptor_policy`.
//!
//! This normalized owned/i64 shape follows the landed
//! `asset_descriptor_policy` / `quality_hold_policy` precedent.
//! Owner descriptor reads stay composition ports; no owner SQL
//! lives in this module.
use crate::domain::quality_hold_policy::Operation;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// The four records-group descriptor kinds routed here. Any other
/// target type falls through to the next dispatcher branch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecordsTargetKind {
    MaintenanceWork,
    FieldServiceVisit,
    ProductionRun,
    PlanningScenario,
}

impl RecordsTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        match self {
            Self::MaintenanceWork => "maintenance_work",
            Self::FieldServiceVisit => "field_service_visit",
            Self::ProductionRun => "production_run",
            Self::PlanningScenario => "planning_scenario",
        }
    }

    /// `(readPermission, writePermission)` from the TypeScript
    /// descriptors registry, verbatim per kind.
    pub fn permissions(self) -> (&'static str, &'static str) {
        match self {
            Self::MaintenanceWork
            | Self::FieldServiceVisit
            | Self::ProductionRun
            | Self::PlanningScenario => ("records.read", "records.write"),
        }
    }

    /// Whether the production adapter hard-blocks this kind with
    /// `503 FIELD_FILES_NATIVE_REQUIRED` before the fallback
    /// (`field_service_visit` only).
    pub fn native_required(self) -> bool {
        matches!(self, Self::FieldServiceVisit)
    }
}

/// Pure target routing for the records-group fallback.
pub fn target_kind(target_type: &str) -> Option<RecordsTargetKind> {
    match target_type {
        "maintenance_work" => Some(RecordsTargetKind::MaintenanceWork),
        "field_service_visit" => Some(RecordsTargetKind::FieldServiceVisit),
        "production_run" => Some(RecordsTargetKind::ProductionRun),
        "planning_scenario" => Some(RecordsTargetKind::PlanningScenario),
        _ => None,
    }
}

/// The retained adapter refusal for native-required kinds
/// (`ApiError(503, "FIELD_FILES_NATIVE_REQUIRED", ...)`), mapped
/// to `FailureKind::Unavailable` per landed internal policies.
pub fn field_files_native_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FIELD_FILES_NATIVE_REQUIRED",
        "The native Field file service is required.",
    )
}

/// Current selected-work actor facts the fallback needs. Empty
/// branch/department strings are no selector (TypeScript
/// truthiness); `permissions` is the current effective list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordsActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
}

impl RecordsActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    pub fn has_branch_selector(&self) -> bool {
        self.branch_id
            .as_deref()
            .is_some_and(|value| !value.is_empty())
    }

    pub fn has_department_selector(&self) -> bool {
        self.department_id
            .as_deref()
            .is_some_and(|value| !value.is_empty())
    }
}

/// Owner target row projected to the facts the fallback reads for
/// every records-group kind (TypeScript `readDescriptor` result).
/// The owner port returns `None` when the row is not found in the
/// actor's Company.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordsDescriptorFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`) with the exact bigint version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordsDescriptorScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// The fallback permission for one records-group kind.
pub fn records_descriptor_required_permission(kind: RecordsTargetKind, read: bool) -> &'static str {
    let (read_permission, write_permission) = kind.permissions();
    if read {
        read_permission
    } else {
        write_permission
    }
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

/// Records-group descriptor fallback decision, in TypeScript
/// `descriptorScope` order: permission first, then the missing row
/// (`404`), then the both-present Branch and Department selector
/// checks. `editable` is every non-read operation. This pure layer
/// mirrors the inner dispatcher; the production
/// `field_service_visit` guard lives in the application port.
pub fn records_descriptor_scope(
    actor: &RecordsActor,
    kind: RecordsTargetKind,
    operation: Operation,
    row: Option<&RecordsDescriptorFacts>,
) -> Result<RecordsDescriptorScope, BusinessError> {
    if !actor.has_permission(&records_descriptor_required_permission(
        kind,
        operation.is_read(),
    )) {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Your current assignment cannot access files for this record.",
        ));
    }
    let Some(row) = row else {
        return Err(err(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The file owner was not found in this Company.",
        ));
    };
    if actor.has_branch_selector()
        && row
            .branch_id
            .as_deref()
            .is_some_and(|value| !value.is_empty())
        && actor.branch_id.as_deref() != row.branch_id.as_deref()
    {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The file owner is outside your Branch scope.",
        ));
    }
    if actor.has_department_selector()
        && row
            .department_id
            .as_deref()
            .is_some_and(|value| !value.is_empty())
        && actor.department_id.as_deref() != row.department_id.as_deref()
    {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The file owner is outside your Department scope.",
        ));
    }
    Ok(RecordsDescriptorScope {
        company_id: row.company_id.clone(),
        branch_id: row.branch_id.clone(),
        department_id: row.department_id.clone(),
        version: row.version,
        editable: !operation.is_read(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn actor(branch: Option<&str>, department: Option<&str>, permissions: &[&str]) -> RecordsActor {
        RecordsActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            department_id: department.map(str::to_owned),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn facts(
        branch: Option<&str>,
        department: Option<&str>,
        version: i64,
    ) -> RecordsDescriptorFacts {
        RecordsDescriptorFacts {
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            department_id: department.map(str::to_owned),
            version,
        }
    }

    #[test]
    fn only_the_four_records_kinds_route_here() {
        assert_eq!(
            target_kind("maintenance_work"),
            Some(RecordsTargetKind::MaintenanceWork)
        );
        assert_eq!(
            target_kind("field_service_visit"),
            Some(RecordsTargetKind::FieldServiceVisit)
        );
        assert_eq!(
            target_kind("production_run"),
            Some(RecordsTargetKind::ProductionRun)
        );
        assert_eq!(
            target_kind("planning_scenario"),
            Some(RecordsTargetKind::PlanningScenario)
        );
        for kind in [
            RecordsTargetKind::MaintenanceWork,
            RecordsTargetKind::FieldServiceVisit,
            RecordsTargetKind::ProductionRun,
            RecordsTargetKind::PlanningScenario,
        ] {
            assert_eq!(target_kind(kind.target_type()), Some(kind));
            assert_eq!(kind.permissions(), ("records.read", "records.write"));
        }
        // Asset has its own landed family; project has a dedicated
        // owner/lifecycle branch. Neither widens here.
        assert_eq!(target_kind("asset"), None);
        assert_eq!(target_kind("project"), None);
        assert_eq!(target_kind("commerce_return"), None);
    }

    #[test]
    fn field_service_visit_is_the_only_native_required_kind() {
        assert!(RecordsTargetKind::FieldServiceVisit.native_required());
        assert!(!RecordsTargetKind::MaintenanceWork.native_required());
        assert!(!RecordsTargetKind::ProductionRun.native_required());
        assert!(!RecordsTargetKind::PlanningScenario.native_required());
        let error = field_files_native_required();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "FIELD_FILES_NATIVE_REQUIRED");
        assert_eq!(error.message, "The native Field file service is required.");
    }

    #[test]
    fn permission_first_then_row_then_both_present_scope_checks() {
        let kind = RecordsTargetKind::ProductionRun;
        // No permission + no row: the permission refusal wins.
        let error = records_descriptor_scope(&actor(None, None, &[]), kind, Operation::Read, None)
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
        // Permission + no row: the 404.
        let error = records_descriptor_scope(
            &actor(None, None, &["records.read"]),
            kind,
            Operation::Read,
            None,
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        // Branchless row allows any selector (both-present rule);
        // mismatched present selector denies with the scope code.
        let row = facts(Some("branch"), Some("dept"), 1);
        let read = &["records.read"];
        assert!(
            records_descriptor_scope(
                &actor(Some("branch"), Some("dept"), read),
                kind,
                Operation::Read,
                Some(&row),
            )
            .is_ok()
        );
        assert!(
            records_descriptor_scope(
                &actor(Some("branch"), Some("dept"), read),
                kind,
                Operation::Read,
                Some(&facts(None, None, 1)),
            )
            .is_ok()
        );
        let error = records_descriptor_scope(
            &actor(Some("other"), None, read),
            kind,
            Operation::Read,
            Some(&row),
        )
        .unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_SCOPE_FORBIDDEN");
        assert_eq!(
            error.message,
            "The file owner is outside your Branch scope."
        );
        let error = records_descriptor_scope(
            &actor(None, Some("other"), read),
            kind,
            Operation::Read,
            Some(&row),
        )
        .unwrap_err();
        assert_eq!(
            error.message,
            "The file owner is outside your Department scope."
        );
    }

    #[test]
    fn read_allow_and_write_editable_carry_exact_version() {
        let kind = RecordsTargetKind::PlanningScenario;
        let scope = records_descriptor_scope(
            &actor(None, None, &["records.read"]),
            kind,
            Operation::Read,
            Some(&facts(Some("branch"), None, i64::MAX)),
        )
        .unwrap();
        assert_eq!(scope.version, i64::MAX);
        assert!(!scope.editable);
        let scope = records_descriptor_scope(
            &actor(None, None, &["records.write"]),
            kind,
            Operation::Bind,
            Some(&facts(None, None, 2)),
        )
        .unwrap();
        assert!(scope.editable);
    }

    #[test]
    fn records_branch_matches_typescript_descriptor_scope() {
        // Oracle over the inner dispatcher (`policy.ts`): the
        // production `field_service_visit` 503 guard lives in the
        // adapter wrapper, not this layer, so the pure fallback
        // decides for all four kinds here. Versions stay within the
        // JS safe-integer range; >2^53-1 rounding is covered by the
        // exact-version test above.
        let cases = json!([
            {"target":"maintenance_work","purpose":"fault_photo","operation":"read","permissions":["records.read"],"branch":null,"department":null,"row":{"company_id":"c","branch_id":"b","department_id":"d","version":3}},
            {"target":"maintenance_work","purpose":"vendor_quote","operation":"write","permissions":["records.write"],"branch":"b","department":"d","row":{"company_id":"c","branch_id":"b","department_id":"d","version":7}},
            {"target":"production_run","purpose":"run_sheet","operation":"bind","permissions":["records.write"],"branch":"","department":"","row":{"company_id":"c","branch_id":null,"department_id":null,"version":9}},
            {"target":"production_run","purpose":"output_photo","operation":"read","permissions":["records.read"],"branch":"b","department":"d","row":{"company_id":"c","branch_id":null,"department_id":null,"version":1}},
            {"target":"planning_scenario","purpose":"source_document","operation":"read","permissions":[],"branch":null,"department":null,"row":{"company_id":"c","branch_id":"b","department_id":"d","version":1}},
            {"target":"planning_scenario","purpose":"source_document","operation":"read","permissions":["records.read"],"branch":null,"department":null,"row":null},
            {"target":"field_service_visit","purpose":"site_photo","operation":"read","permissions":["records.read"],"branch":"x","department":null,"row":{"company_id":"c","branch_id":"b","department_id":"d","version":9007199254740991_i64}},
            {"target":"field_service_visit","purpose":"signed_job_sheet","operation":"write","permissions":["records.write"],"branch":"b","department":null,"row":{"company_id":"c","branch_id":"b","department_id":null,"version":4}}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});const db={readCurrentAssignment:async()=>({permissions:JSON.stringify(c.permissions),modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,readDescriptor:async()=>c.row};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'custom_test',permissions:c.permissions,modules:[],branchId:c.branch,departmentId:c.department};try{const policy=api.attachmentPolicy(c.target,c.purpose,'record');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'rec-1',c.operation)})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message}})}}process.stdout.write(JSON.stringify(out));"#;
        let output =
            std::process::Command::new(std::env::var("ERPX_BUN_BIN").expect("pinned Bun required"))
                .current_dir(root)
                .args(["--conditions=react-server", "-e", script])
                .arg(application)
                .arg(cases.to_string())
                .output()
                .unwrap();
        assert!(
            output.status.success(),
            "TS oracle: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut expected: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
        for item in &mut expected {
            if let Some(scope) = item.get_mut("scope") {
                let number = scope["version"].as_f64().unwrap();
                scope["version"] = json!(number);
            }
        }
        let actual: Vec<Value> = cases.as_array().unwrap().iter().map(|case| {
            let value = &case["row"];
            let row = (!value.is_null()).then(|| RecordsDescriptorFacts {
                company_id: value["company_id"].as_str().unwrap().into(),
                branch_id: value["branch_id"].as_str().map(str::to_owned),
                department_id: value["department_id"].as_str().map(str::to_owned),
                version: value["version"].as_i64().unwrap(),
            });
            let kind = target_kind(case["target"].as_str().unwrap()).unwrap();
            let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
            let actor = RecordsActor {
                user_id: "u".into(),
                company_id: "c".into(),
                branch_id: case["branch"].as_str().map(str::to_owned),
                department_id: case["department"].as_str().map(str::to_owned),
                permissions: case["permissions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|permission| permission.as_str().unwrap().to_owned())
                    .collect(),
            };
            match records_descriptor_scope(&actor, kind, operation, row.as_ref()) {
                Ok(scope) => json!({"scope":{"companyId":scope.company_id,"branchId":scope.branch_id,"departmentId":scope.department_id,"version":scope.version as f64,"editable":scope.editable}}),
                Err(error) => {
                    let status = match error.kind {
                        FailureKind::Forbidden => 403,
                        FailureKind::NotFound => 404,
                        _ => 500,
                    };
                    json!({"error":{"status":status,"code":error.code,"message":error.message}})
                }
            }
        }).collect();
        assert_eq!(actual, expected);
    }
}
