//! Pure Files policy for Marketing-campaign attachment targets.
//!
//! Rust port of the Marketing branch in the TypeScript dispatcher
//! `application/attachments/policy.ts`
//! (`marketingCampaignAttachmentScope`, dispatched on
//! `policy.targetType === "marketing_campaign"`): the
//! purpose-independent permission (`records.read` for reads,
//! otherwise `records.write`) **and** the `marketing` module grant
//! are checked first — a denied actor never reaches the owner read —
//! then the owner row is read through the application port (see
//! `crate::application::marketing_campaign_policy`), bound only by
//! `(target_id, company_id)`: there is no Branch/Department
//! visibility predicate in this branch and the returned scope always
//! carries `branch_id: null, department_id: null`. No owner SQL
//! lives in this module. The Marketing attachment purchase witness
//! stays composition's responsibility.
//!
//! The actor permission list and module list are the caller's
//! *current* effective intersection (TypeScript `hasPermission` /
//! `hasModuleAccess`), supplied by composition from the retained
//! assignment. They are never request claims. Failure codes and
//! messages are exact; the `FailureKind` mapping is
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

/// The single Marketing target type the TypeScript branch routes
/// here. Any other target type is not handled here and the caller
/// falls through to the next branch (TypeScript dispatches on
/// `targetType === "marketing_campaign"` only; `marketing_asset` is
/// a different, descriptor-less target and must fall through).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MarketingCampaignTargetKind {
    MarketingCampaign,
}

impl MarketingCampaignTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        match self {
            Self::MarketingCampaign => "marketing_campaign",
        }
    }
}

/// Pure target routing for the Marketing branch.
pub fn target_kind(target_type: &str) -> Option<MarketingCampaignTargetKind> {
    match target_type {
        "marketing_campaign" => Some(MarketingCampaignTargetKind::MarketingCampaign),
        _ => None,
    }
}

/// The module grant the branch additionally requires
/// (TypeScript `hasModuleAccess(actor.modules, "marketing")`).
pub const MARKETING_MODULE: &str = "marketing";

/// Current selected-work actor facts the Marketing branch needs.
/// `permissions` is the current effective permission list and
/// `modules` the current effective module list; neither carries a
/// Branch/Department scope because this branch never reads one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketingCampaignActor {
    pub user_id: String,
    pub company_id: String,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
}

impl MarketingCampaignActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Current effective module check (TypeScript `hasModuleAccess`:
    /// plain membership, no wildcards).
    pub fn has_module_access(&self, module: &str) -> bool {
        self.modules.iter().any(|value| value == module)
    }
}

/// Owner target row projected to the facts the branch reads
/// (TypeScript `readMarketingCampaign` result). The owner port
/// returns `None` when the campaign is not found in the actor's
/// Company. The TypeScript scope always projects
/// `branchId: null, departmentId: null`, so no scope ids are
/// carried here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketingCampaignFacts {
    pub company_id: String,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`). `branch_id` / `department_id` are
/// always `None`: the TypeScript branch returns them null
/// unconditionally.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketingCampaignScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// The permission the branch requires (TypeScript
/// `operation === "read" ? "records.read" : "records.write"`).
/// Purpose-independent: the registered purposes `creative`,
/// `source` and `consent` follow the same selection.
pub fn marketing_campaign_required_permission(read: bool) -> &'static str {
    if read {
        "records.read"
    } else {
        "records.write"
    }
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn forbidden() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "ATTACHMENT_FORBIDDEN",
        "Your current Marketing assignment cannot access files for this campaign.",
    )
}

/// Permission/module pre-check, in TypeScript order: the branch
/// denies before the owner read is touched when either the required
/// permission or the `marketing` module grant is absent. The
/// authorize fn runs this first so a denied actor never reaches the
/// owner facts port.
pub fn marketing_campaign_precheck(
    actor: &MarketingCampaignActor,
    operation: Operation,
) -> Result<(), BusinessError> {
    if actor.has_permission(&marketing_campaign_required_permission(operation.is_read()))
        && actor.has_module_access(MARKETING_MODULE)
    {
        return Ok(());
    }
    Err(forbidden())
}

/// Marketing branch decision, in TypeScript order: permission/module
/// pre-check first (403), then a missing row is 404. There is no
/// Branch/Department scope check in this branch. `editable` is
/// every non-read operation.
pub fn marketing_campaign_scope(
    actor: &MarketingCampaignActor,
    operation: Operation,
    row: Option<&MarketingCampaignFacts>,
) -> Result<MarketingCampaignScope, BusinessError> {
    marketing_campaign_precheck(actor, operation)?;
    let Some(row) = row else {
        return Err(err(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "Marketing campaign not found in this Company.",
        ));
    };
    Ok(MarketingCampaignScope {
        company_id: row.company_id.clone(),
        branch_id: None,
        department_id: None,
        version: row.version,
        editable: !operation.is_read(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn actor(permissions: &[&str], modules: &[&str]) -> MarketingCampaignActor {
        MarketingCampaignActor {
            user_id: "marketer-1".into(),
            company_id: "company".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            modules: modules.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn facts(version: i64) -> MarketingCampaignFacts {
        MarketingCampaignFacts {
            company_id: "company".into(),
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
    fn only_marketing_campaign_routes_here() {
        assert_eq!(
            target_kind("marketing_campaign"),
            Some(MarketingCampaignTargetKind::MarketingCampaign)
        );
        assert_eq!(
            MarketingCampaignTargetKind::MarketingCampaign.target_type(),
            "marketing_campaign"
        );
        // Sibling Marketing targets and the CRM family are different
        // branches and must fall through, never widen here.
        assert_eq!(target_kind("marketing_asset"), None);
        assert_eq!(target_kind("crm_account"), None);
        assert_eq!(target_kind("crm_opportunity"), None);
    }

    #[test]
    fn required_permission_selects_by_operation_only() {
        assert_eq!(marketing_campaign_required_permission(true), "records.read");
        assert_eq!(
            marketing_campaign_required_permission(false),
            "records.write"
        );
        assert_eq!(MARKETING_MODULE, "marketing");
    }

    #[test]
    fn permission_and_module_are_both_checked_before_the_row() {
        // No permission and no row: the TypeScript 403 wins over 404.
        let error = marketing_campaign_scope(&actor(&[], &["marketing"]), Operation::Read, None)
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
        assert_eq!(
            error.message,
            "Your current Marketing assignment cannot access files for this campaign."
        );
        // Permission without the module grant denies identically,
        // for reads and writes alike.
        for (operation, permission) in [
            (Operation::Read, "records.read"),
            (Operation::Write, "records.write"),
        ] {
            let error =
                marketing_campaign_scope(&actor(&[permission], &[]), operation, Some(&facts(1)))
                    .unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
            assert_eq!(
                error.message,
                "Your current Marketing assignment cannot access files for this campaign."
            );
        }
        // Module without the permission denies identically.
        let error = marketing_campaign_scope(
            &actor(&[], &["marketing"]),
            Operation::Bind,
            Some(&facts(1)),
        )
        .unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
    }

    #[test]
    fn write_operations_require_records_write_not_read() {
        let error = marketing_campaign_scope(
            &actor(&["records.read"], &["marketing"]),
            Operation::Write,
            Some(&facts(1)),
        )
        .unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
        let scope = marketing_campaign_scope(
            &actor(&["records.write"], &["marketing"]),
            Operation::Publish,
            Some(&facts(2)),
        )
        .unwrap();
        assert!(scope.editable);
    }

    #[test]
    fn missing_row_is_not_found_and_allow_carries_exact_scope() {
        let error = marketing_campaign_scope(
            &actor(&["records.read"], &["marketing"]),
            Operation::Read,
            None,
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(
            error.message,
            "Marketing campaign not found in this Company."
        );

        let scope = marketing_campaign_scope(
            &actor(&["records.read"], &["marketing"]),
            Operation::Read,
            Some(&facts(7)),
        )
        .unwrap();
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.department_id, None);
        assert_eq!(scope.version, 7);
        assert!(!scope.editable);

        let scope = marketing_campaign_scope(
            &actor(&["records.write"], &["marketing", "sales"]),
            Operation::RevokeHistory,
            Some(&facts(8)),
        )
        .unwrap();
        assert!(scope.editable);
        assert_eq!(scope.version, 8);
    }

    #[test]
    fn version_is_carried_exactly() {
        // The Rust scope carries the exact bigint; the JavaScript
        // `Number(row.version)` rounding above 2^53-1 is deliberately
        // not reproduced, exactly as in the CRM/Quality branches.
        let scope = marketing_campaign_scope(
            &actor(&["records.read"], &["marketing"]),
            Operation::Read,
            Some(&facts(i64::MAX)),
        )
        .unwrap();
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn precheck_matches_scope_decisions() {
        assert!(
            marketing_campaign_precheck(&actor(&["records.read"], &["marketing"]), Operation::Read)
                .is_ok()
        );
        assert!(
            marketing_campaign_precheck(&actor(&["records.read"], &["marketing"]), Operation::Bind)
                .is_err()
        );
        assert!(
            marketing_campaign_precheck(&actor(&["records.read"], &[]), Operation::Read).is_err()
        );
    }

    #[test]
    fn marketing_branch_matches_typescript_target_scope() {
        // This oracle stubs assignment, target and purchase hooks. It
        // proves the inner target-scope branch only, not installed-
        // policy authorization. Versions stay within the JS
        // safe-integer range: the Rust scope carries the exact
        // bigint, so the >2^53-1 Number-rounding cases are covered
        // by `version_is_carried_exactly` instead. The stubbed
        // current-authority read grants the `marketing` module via
        // the custom-role `module.*` channel so the branch's module
        // conjunction is exercised, as in TypeScript.
        let cases = json!([
            {"target":"marketing_campaign","purpose":"creative","operation":"read","permissions":["records.read"],"modules":["marketing"],"row":{"company_id":"c","version":3}},
            {"target":"marketing_campaign","purpose":"source","operation":"bind","permissions":["records.write"],"modules":["marketing"],"row":{"company_id":"c","version":7}},
            {"target":"marketing_campaign","purpose":"consent","operation":"revoke-history","permissions":["records.write"],"modules":["marketing","sales"],"row":{"company_id":"c","version":1}},
            {"target":"marketing_campaign","purpose":"creative","operation":"read","permissions":["records.write"],"modules":["marketing"],"row":{"company_id":"c","version":1}},
            {"target":"marketing_campaign","purpose":"creative","operation":"read","permissions":["records.read"],"modules":[],"row":{"company_id":"c","version":1}},
            {"target":"marketing_campaign","purpose":"creative","operation":"publish","permissions":["records.read"],"modules":["marketing"],"row":null},
            {"target":"marketing_campaign","purpose":"source","operation":"read","permissions":["records.read"],"modules":["marketing"],"row":null},
            {"target":"marketing_campaign","purpose":"creative","operation":"read","permissions":["records.read"],"modules":["marketing"],"row":{"company_id":"c","version":9007199254740991_i64}}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});const db={readCurrentAssignment:async()=>({permissions:JSON.stringify(c.permissions),modules_json:'[]',role_permissions:JSON.stringify(['module.marketing'])}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,readMarketingCampaign:async()=>c.row};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'custom_test',permissions:c.permissions,modules:c.modules,branchId:null,departmentId:null};try{const policy=api.attachmentPolicy(c.target,c.purpose,'record');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'campaign',c.operation)})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message}})}}process.stdout.write(JSON.stringify(out));"#;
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
        // Normalize both JSON numbers as IEEE-754 values; comparing
        // JSON's integer representation would obscure JavaScript
        // Number rounding.
        for item in &mut expected {
            if let Some(scope) = item.get_mut("scope") {
                let number = scope["version"].as_f64().unwrap();
                scope["version"] = json!(number);
            }
        }
        let actual: Vec<Value> = cases
            .as_array()
            .unwrap()
            .iter()
            .map(|case| {
                let value = &case["row"];
                let row = (!value.is_null()).then(|| MarketingCampaignFacts {
                    company_id: value["company_id"].as_str().unwrap().into(),
                    version: value["version"].as_i64().unwrap(),
                });
                let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
                let actor = MarketingCampaignActor {
                    user_id: "u".into(),
                    company_id: "c".into(),
                    permissions: case["permissions"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|permission| permission.as_str().unwrap().to_owned())
                        .collect(),
                    modules: case["modules"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|module| module.as_str().unwrap().to_owned())
                        .collect(),
                };
                match marketing_campaign_scope(&actor, operation, row.as_ref()) {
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
            })
            .collect();
        assert_eq!(actual, expected);
    }
}
