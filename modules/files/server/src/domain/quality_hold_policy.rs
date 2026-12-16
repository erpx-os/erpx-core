//! Pure Files policy for Quality-hold attachment targets.
//!
//! Rust port of the Quality branch in the TypeScript dispatcher
//! `application/attachments/policy.ts` (`quality_hold` /
//! `inventory_quality_hold`): the owner row is read first, then the
//! purpose-selected permission (`quality.read` for reads, otherwise
//! `quality.inspect` / `quality.release` / `quality.hold`), then the
//! Branch scope check. This layer is transport- and
//! persistence-independent: the caller fetches the owner facts through
//! the application port (see `crate::application::quality_hold_policy`),
//! then applies `quality_hold_scope`. No owner SQL lives in this module.
//! The quality purchase witness stays composition's responsibility.
//!
//! The actor permission list is the caller's *current* effective
//! intersection (TypeScript `hasPermission`), supplied by composition
//! from the retained assignment. It is never a request claim. Failure
//! codes and messages are exact; the `FailureKind` mapping is
//! 403 -> Forbidden, 404 -> NotFound.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Attachment operation, mirroring the TypeScript `AttachmentOperation`
/// union. Every non-`read` operation follows the TypeScript write branch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    Read,
    Write,
    Bind,
    Publish,
    Withdraw,
    Revoke,
    RevokeHistory,
}

impl Operation {
    pub fn is_read(self) -> bool {
        matches!(self, Self::Read)
    }

    /// Wire spelling used by the TypeScript policy surface.
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            "bind" => Some(Self::Bind),
            "publish" => Some(Self::Publish),
            "withdraw" => Some(Self::Withdraw),
            "revoke" => Some(Self::Revoke),
            "revoke-history" => Some(Self::RevokeHistory),
            _ => None,
        }
    }
}

/// One of the two Quality-hold target types the TypeScript branch
/// routes here. Any other target type is not handled here and the
/// caller falls through to the next branch (TypeScript returns `null`
/// from the internal policies and never enters this branch).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QualityHoldTargetKind {
    QualityHold,
    InventoryQualityHold,
}

impl QualityHoldTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        match self {
            Self::QualityHold => "quality_hold",
            Self::InventoryQualityHold => "inventory_quality_hold",
        }
    }
}

/// Pure target routing for the Quality branch.
pub fn target_kind(target_type: &str) -> Option<QualityHoldTargetKind> {
    match target_type {
        "quality_hold" => Some(QualityHoldTargetKind::QualityHold),
        "inventory_quality_hold" => Some(QualityHoldTargetKind::InventoryQualityHold),
        _ => None,
    }
}

/// Current selected-work actor facts the Quality branch needs.
/// `branch_id` is the selected work scope (`None` or empty means no
/// selector, matching TypeScript truthiness); `permissions` is the
/// current effective list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityHoldActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub permissions: Vec<String>,
}

impl QualityHoldActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Whether the actor carries an active Branch selector (TypeScript
    /// truthiness: an empty string is no selector).
    pub fn has_branch_selector(&self) -> bool {
        self.branch_id
            .as_deref()
            .is_some_and(|value| !value.is_empty())
    }
}

/// Owner target row projected to the facts the branch reads (TypeScript
/// `readQualityHold` result). The owner port returns `None` when the
/// hold is not found in the actor's Company. The TypeScript read
/// always projects `department_id: null`, so it is not carried here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityHoldFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`). `department_id` is always `None`: the
/// TypeScript branch returns `departmentId: null` unconditionally.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityHoldScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// The permission the branch requires (TypeScript write-permission
/// selection). `purpose_key` comes from the registered Files policy;
/// never from the hold row.
pub fn quality_hold_required_permission(purpose_key: &str, read: bool) -> &'static str {
    if read {
        "quality.read"
    } else {
        match purpose_key {
            "quality_inspection_evidence" | "inspection_evidence" => "quality.inspect",
            "disposition_evidence" => "quality.release",
            _ => "quality.hold",
        }
    }
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

/// Quality branch decision, in TypeScript order: a missing row is
/// `404` even when the permission is also absent; a present row
/// without the required permission is `403` under the same
/// `ATTACHMENT_TARGET_NOT_FOUND` code; the Branch selector check runs
/// last. `editable` is every non-read operation.
pub fn quality_hold_scope(
    actor: &QualityHoldActor,
    purpose_key: &str,
    operation: Operation,
    row: Option<&QualityHoldFacts>,
) -> Result<QualityHoldScope, BusinessError> {
    let Some(row) = row else {
        return Err(err(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "Quality hold not found or unavailable.",
        ));
    };
    if !actor.has_permission(&quality_hold_required_permission(
        purpose_key,
        operation.is_read(),
    )) {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "Quality hold not found or unavailable.",
        ));
    }
    if actor.has_branch_selector() && actor.branch_id.as_deref() != row.branch_id.as_deref() {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The quality hold is outside your Branch scope.",
        ));
    }
    Ok(QualityHoldScope {
        company_id: row.company_id.clone(),
        branch_id: row.branch_id.clone(),
        department_id: None,
        version: row.version,
        editable: !operation.is_read(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn actor(branch: Option<&str>, permissions: &[&str]) -> QualityHoldActor {
        QualityHoldActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn facts(branch: Option<&str>, version: i64) -> QualityHoldFacts {
        QualityHoldFacts {
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            version,
        }
    }

    #[test]
    fn operation_wire_spellings_match_typescript() {
        assert_eq!(Operation::from_wire("read"), Some(Operation::Read));
        assert_eq!(Operation::from_wire("bind"), Some(Operation::Bind));
        assert_eq!(
            Operation::from_wire("revoke-history"),
            Some(Operation::RevokeHistory)
        );
        assert_eq!(Operation::from_wire("delete"), None);
        assert!(Operation::Read.is_read());
        assert!(!Operation::Bind.is_read());
    }

    #[test]
    fn only_the_two_quality_hold_target_types_route_here() {
        assert_eq!(
            target_kind("quality_hold"),
            Some(QualityHoldTargetKind::QualityHold)
        );
        assert_eq!(
            target_kind("inventory_quality_hold"),
            Some(QualityHoldTargetKind::InventoryQualityHold)
        );
        assert_eq!(
            QualityHoldTargetKind::QualityHold.target_type(),
            "quality_hold"
        );
        assert_eq!(
            QualityHoldTargetKind::InventoryQualityHold.target_type(),
            "inventory_quality_hold"
        );
        // The remaining-operational quality *spec* family is a
        // different target and must fall through, never widen here.
        assert_eq!(target_kind("inventory_quality_spec"), None);
        assert_eq!(target_kind("finance_journal"), None);
    }

    #[test]
    fn required_permission_selects_by_operation_and_purpose() {
        assert_eq!(
            quality_hold_required_permission("defect_photo", true),
            "quality.read"
        );
        assert_eq!(
            quality_hold_required_permission("quality_inspection_evidence", false),
            "quality.inspect"
        );
        assert_eq!(
            quality_hold_required_permission("inspection_evidence", false),
            "quality.inspect"
        );
        assert_eq!(
            quality_hold_required_permission("disposition_evidence", false),
            "quality.release"
        );
        assert_eq!(
            quality_hold_required_permission("hold_evidence", false),
            "quality.hold"
        );
    }

    #[test]
    fn read_allow_carries_exact_row_scope() {
        let scope = quality_hold_scope(
            &actor(None, &["quality.read"]),
            "defect_photo",
            Operation::Read,
            Some(&facts(Some("branch"), 3)),
        )
        .unwrap();
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id, Some("branch".into()));
        assert_eq!(scope.department_id, None);
        assert_eq!(scope.version, 3);
        assert!(!scope.editable);
    }

    #[test]
    fn missing_row_is_not_found_even_without_permission() {
        let error = quality_hold_scope(&actor(None, &[]), "defect_photo", Operation::Read, None)
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(error.message, "Quality hold not found or unavailable.");
    }

    #[test]
    fn present_row_without_required_permission_is_forbidden_same_code() {
        let error = quality_hold_scope(
            &actor(None, &["quality.hold"]),
            "defect_photo",
            Operation::Read,
            Some(&facts(None, 1)),
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(error.message, "Quality hold not found or unavailable.");
    }

    #[test]
    fn write_purposes_require_their_exact_permission() {
        let row = facts(Some("branch"), 7);
        // Inspection evidence does not accept the generic hold grant.
        assert!(
            quality_hold_scope(
                &actor(Some("branch"), &["quality.hold"]),
                "quality_inspection_evidence",
                Operation::Write,
                Some(&row),
            )
            .is_err()
        );
        let scope = quality_hold_scope(
            &actor(Some("branch"), &["quality.inspect"]),
            "quality_inspection_evidence",
            Operation::Write,
            Some(&row),
        )
        .unwrap();
        assert!(scope.editable);
        // Disposition evidence requires the release grant specifically.
        assert!(
            quality_hold_scope(
                &actor(None, &["quality.inspect"]),
                "disposition_evidence",
                Operation::Publish,
                Some(&row),
            )
            .is_err()
        );
        assert!(
            quality_hold_scope(
                &actor(None, &["quality.release"]),
                "disposition_evidence",
                Operation::Publish,
                Some(&row),
            )
            .is_ok()
        );
        // Every other purpose follows the hold grant.
        assert!(
            quality_hold_scope(
                &actor(None, &["quality.hold"]),
                "hold_evidence",
                Operation::Withdraw,
                Some(&row),
            )
            .is_ok()
        );
    }

    #[test]
    fn branch_selector_scope_matches_typescript_truthiness() {
        let row = facts(Some("branch"), 1);
        // Matching selector allows.
        assert!(
            quality_hold_scope(
                &actor(Some("branch"), &["quality.read"]),
                "defect_photo",
                Operation::Read,
                Some(&row),
            )
            .is_ok()
        );
        // No selector allows any row branch; empty string is no selector.
        assert!(
            quality_hold_scope(
                &actor(None, &["quality.read"]),
                "defect_photo",
                Operation::Read,
                Some(&row),
            )
            .is_ok()
        );
        assert!(
            quality_hold_scope(
                &actor(Some(""), &["quality.read"]),
                "defect_photo",
                Operation::Read,
                Some(&row),
            )
            .is_ok()
        );
        // A different selector denies with the scope code.
        let error = quality_hold_scope(
            &actor(Some("other"), &["quality.read"]),
            "defect_photo",
            Operation::Read,
            Some(&row),
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_SCOPE_FORBIDDEN");
        assert_eq!(
            error.message,
            "The quality hold is outside your Branch scope."
        );
        // A selector against a branchless row also denies, as in TypeScript.
        assert!(
            quality_hold_scope(
                &actor(Some("branch"), &["quality.read"]),
                "defect_photo",
                Operation::Read,
                Some(&facts(None, 1)),
            )
            .is_err()
        );
    }

    #[test]
    fn version_is_carried_exactly() {
        // Every landed internal scope carries the exact bigint; the
        // JavaScript `Number(row.version)` rounding above 2^53-1 is
        // deliberately not reproduced (see the oracle test).
        let scope = quality_hold_scope(
            &actor(None, &["quality.read"]),
            "defect_photo",
            Operation::Read,
            Some(&facts(None, i64::MAX)),
        )
        .unwrap();
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn quality_branch_matches_typescript_target_scope() {
        // This oracle stubs assignment, target and purchase hooks. It proves
        // the inner target-scope branch only, not installed-policy
        // authorization. Versions stay within the JS safe-integer range:
        // the Rust scope carries the exact bigint, so the >2^53-1
        // Number-rounding cases of the retired f64 shape are covered by
        // `version_is_carried_exactly` instead.
        let cases = json!([
            {"target":"quality_hold","purpose":"defect_photo","operation":"read","permissions":["quality.read"],"branch":null,"row":{"company_id":"c","branch_id":"b","department_id":null,"version":3}},
            {"target":"quality_hold","purpose":"quality_inspection_evidence","operation":"write","permissions":["quality.inspect"],"branch":"b","row":{"company_id":"c","branch_id":"b","department_id":null,"version":7}},
            {"target":"inventory_quality_hold","purpose":"inspection_evidence","operation":"bind","permissions":["quality.inspect"],"branch":"","row":{"company_id":"c","branch_id":null,"department_id":null,"version":9}},
            {"target":"quality_hold","purpose":"disposition_evidence","operation":"publish","permissions":["quality.release"],"branch":"b","row":{"company_id":"c","branch_id":null,"department_id":null,"version":1}},
            {"target":"inventory_quality_hold","purpose":"hold_evidence","operation":"withdraw","permissions":["quality.hold"],"branch":null,"row":{"company_id":"c","branch_id":"b","department_id":null,"version":1}},
            {"target":"quality_hold","purpose":"defect_photo","operation":"write","permissions":[],"branch":"x","row":{"company_id":"c","branch_id":"b","department_id":null,"version":1}},
            {"target":"quality_hold","purpose":"defect_photo","operation":"write","permissions":[],"branch":null,"row":null},
            {"target":"quality_hold","purpose":"defect_photo","operation":"read","permissions":["quality.read"],"branch":null,"row":{"company_id":"c","branch_id":null,"department_id":null,"version":9007199254740991_i64}}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});const db={readCurrentAssignment:async()=>({permissions:JSON.stringify(c.permissions),modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,readQualityHold:async()=>c.row};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'custom_test',permissions:c.permissions,modules:[],branchId:c.branch,departmentId:null};try{const policy=api.attachmentPolicy(c.target,c.purpose,'action');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'hold',c.operation)})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message}})}}process.stdout.write(JSON.stringify(out));"#;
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
        // Normalize both JSON numbers as IEEE-754 values; comparing JSON's
        // integer representation would obscure JavaScript Number rounding.
        for item in &mut expected {
            if let Some(scope) = item.get_mut("scope") {
                let number = scope["version"].as_f64().unwrap();
                scope["version"] = json!(number);
            }
        }
        let actual: Vec<Value> = cases.as_array().unwrap().iter().map(|case| {
            let value = &case["row"];
            let row = (!value.is_null()).then(|| QualityHoldFacts {
                company_id: value["company_id"].as_str().unwrap().into(),
                branch_id: value["branch_id"].as_str().map(str::to_owned),
                version: value["version"].as_i64().unwrap(),
            });
            let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
            let actor = QualityHoldActor {
                user_id: "u".into(),
                company_id: "c".into(),
                branch_id: case["branch"].as_str().map(str::to_owned),
                permissions: case["permissions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|permission| permission.as_str().unwrap().to_owned())
                    .collect(),
            };
            match quality_hold_scope(
                &actor,
                case["purpose"].as_str().unwrap(),
                operation,
                row.as_ref(),
            ) {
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
