//! Pure Files policy for the three Brand attachment target types
//! (`holding_brand`, `branch_brand`, `company_storefront_brand`).
//!
//! Rust port of the Brand branch in the TypeScript dispatcher
//! `application/attachments/policy.ts` (position: after
//! `social_draft`, before the descriptor fallback): writes first run
//! the Brand management guard — Holding requires the target to be the
//! actor's Holding plus `companyAuthority(["holding_owner"])` (which
//! resolves through `permissionForRoles` to `manage_erpx.access`),
//! Branch requires `companyAuthority("organization.manage")` plus an
//! active Branch read, Storefront requires the target to be the
//! actor's Company plus `organization.manage` plus an active Company
//! read, and every failure is the single
//! `BRAND_MANAGEMENT_FORBIDDEN` 403 — while reads check only the
//! per-target identity/existence rule (`404`s below). The branch is
//! purpose-independent (`primary`/`inverse`/`logo` are registry
//! purposes validated by the caller). No owner SQL lives in this
//! module: the caller fetches the Branch/Company facts through the
//! application port (see `crate::application::brand_policy`).
//!
//! The actor permission list is the caller's *current* effective
//! intersection (TypeScript `hasPermission`), supplied by composition
//! from the retained assignment, exactly as the landed Files families
//! consume it; the TypeScript `companyAuthority` effect reads that
//! same current assignment authority. Failure codes and messages are
//! exact; the `FailureKind` mapping is 403 -> Forbidden,
//! 404 -> NotFound.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Attachment operation, mirroring the TypeScript `AttachmentOperation`
/// union. Every non-`read` operation follows the TypeScript
/// brand-management write branch.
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

/// The three Brand target types the TypeScript branch routes. Any
/// other target type is not handled here and the caller falls
/// through to the next branch (TypeScript never enters this branch).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BrandTargetKind {
    Holding,
    Branch,
    CompanyStorefront,
}

impl BrandTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        match self {
            Self::Holding => "holding_brand",
            Self::Branch => "branch_brand",
            Self::CompanyStorefront => "company_storefront_brand",
        }
    }
}

/// Pure target routing for the Brand branch: one parametrized family
/// keyed by target type, exactly as the TypeScript
/// `["holding_brand","branch_brand","company_storefront_brand"]`
/// includes-check.
pub fn target_kind(target_type: &str) -> Option<BrandTargetKind> {
    match target_type {
        "holding_brand" => Some(BrandTargetKind::Holding),
        "branch_brand" => Some(BrandTargetKind::Branch),
        "company_storefront_brand" => Some(BrandTargetKind::CompanyStorefront),
        _ => None,
    }
}

/// Current selected-work actor facts the Brand branch needs.
/// `permissions` is the current effective list; `holding_id` and
/// `company_id` are the selected workspace identities the read rules
/// and the Holding/Storefront identity guards compare against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrandActor {
    pub user_id: String,
    pub company_id: String,
    pub holding_id: String,
    pub permissions: Vec<String>,
}

impl BrandActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`). The Brand branch always returns the
/// actor's Company, `version: 1`, a null Department, and the target
/// as Branch only for `branch_brand`; editable on every non-read
/// operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrandScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn not_found(message: &'static str) -> BusinessError {
    err(
        FailureKind::NotFound,
        "ATTACHMENT_TARGET_NOT_FOUND",
        message,
    )
}

/// The permission `requireBrandManagement` resolves through
/// `companyAuthority` per target type: Holding passes
/// `["holding_owner"]`, which the TypeScript caller-side mapping
/// resolves (no `it_admin` override applies to that singleton) via
/// `permissionForRoles` to the first customer catalog entry with
/// exactly `{holding_owner}` — `manage_erpx.access`; Branch and
/// Storefront pass the string `"organization.manage"` through
/// unchanged.
pub fn brand_management_required_permission(kind: BrandTargetKind) -> &'static str {
    match kind {
        BrandTargetKind::Holding => "manage_erpx.access",
        BrandTargetKind::Branch | BrandTargetKind::CompanyStorefront => "organization.manage",
    }
}

fn management_forbidden() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "BRAND_MANAGEMENT_FORBIDDEN",
        "A Holding owner or authorized organization administrator is required.",
    )
}

/// Pure brand-management precheck (the TypeScript
/// `requireBrandManagement` guard minus its owner-fact reads): the
/// Holding/Storefront target-identity equality where TypeScript
/// checks it, plus the required current permission. Every failure
/// is the same 403 — TypeScript makes no distinction between an
/// identity mismatch and a missing authority.
pub fn brand_management_precheck(
    actor: &BrandActor,
    kind: BrandTargetKind,
    target_id: &str,
) -> Result<(), BusinessError> {
    let identity_ok = match kind {
        BrandTargetKind::Holding => target_id == actor.holding_id,
        BrandTargetKind::Branch => true,
        BrandTargetKind::CompanyStorefront => target_id == actor.company_id,
    };
    if identity_ok && actor.has_permission(brand_management_required_permission(kind)) {
        Ok(())
    } else {
        Err(management_forbidden())
    }
}

fn scope(actor: &BrandActor, kind: BrandTargetKind, target_id: &str, editable: bool) -> BrandScope {
    BrandScope {
        company_id: actor.company_id.clone(),
        branch_id: (kind == BrandTargetKind::Branch).then(|| target_id.to_owned()),
        department_id: None,
        version: 1,
        editable,
    }
}

/// Brand read decision, in TypeScript order: Holding/Storefront
/// compare the target against the actor identity (no read, no
/// permission check on reads at all), Branch requires the active
/// Branch fact the caller read (`branch_active`, only consulted for
/// `branch_brand`).
pub fn brand_read_scope(
    actor: &BrandActor,
    kind: BrandTargetKind,
    target_id: &str,
    branch_active: bool,
) -> Result<BrandScope, BusinessError> {
    match kind {
        BrandTargetKind::Holding if target_id != actor.holding_id => {
            Err(not_found("Workspace brand not found."))
        }
        BrandTargetKind::CompanyStorefront if target_id != actor.company_id => {
            Err(not_found("Storefront brand not found."))
        }
        BrandTargetKind::Branch if !branch_active => Err(not_found("Branch brand not found.")),
        _ => Ok(scope(actor, kind, target_id, false)),
    }
}

/// Brand write decision: the management precheck plus the
/// target-active fact the caller read where TypeScript reads it
/// (`target_active` is the Branch/Company existence guard; Holding
/// has no such read and ignores it). Any failure is the single
/// brand-management 403.
pub fn brand_write_scope(
    actor: &BrandActor,
    kind: BrandTargetKind,
    target_id: &str,
    target_active: bool,
) -> Result<BrandScope, BusinessError> {
    brand_management_precheck(actor, kind, target_id)?;
    if !target_active {
        return Err(management_forbidden());
    }
    Ok(scope(actor, kind, target_id, true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn actor(permissions: &[&str]) -> BrandActor {
        BrandActor {
            user_id: "user-1".into(),
            company_id: "company-1".into(),
            holding_id: "holding-1".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn forbidden(error: &BusinessError) {
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "BRAND_MANAGEMENT_FORBIDDEN");
        assert_eq!(
            error.message,
            "A Holding owner or authorized organization administrator is required."
        );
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
    fn only_the_three_brand_target_types_route_here() {
        for (kind, spelling) in [
            (BrandTargetKind::Holding, "holding_brand"),
            (BrandTargetKind::Branch, "branch_brand"),
            (
                BrandTargetKind::CompanyStorefront,
                "company_storefront_brand",
            ),
        ] {
            assert_eq!(target_kind(spelling), Some(kind));
            assert_eq!(kind.target_type(), spelling);
        }
        assert_eq!(target_kind("product"), None);
        assert_eq!(target_kind("social_draft"), None);
        assert_eq!(
            brand_management_required_permission(BrandTargetKind::Holding),
            "manage_erpx.access"
        );
        assert_eq!(
            brand_management_required_permission(BrandTargetKind::Branch),
            "organization.manage"
        );
        assert_eq!(
            brand_management_required_permission(BrandTargetKind::CompanyStorefront),
            "organization.manage"
        );
    }

    #[test]
    fn reads_need_no_permission_and_carry_version_one_scope() {
        let actor = actor(&[]);
        // Holding/Storefront reads are pure actor-identity compares.
        let scope = brand_read_scope(&actor, BrandTargetKind::Holding, "holding-1", false).unwrap();
        assert_eq!(scope.company_id, "company-1");
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.department_id, None);
        assert_eq!(scope.version, 1);
        assert!(!scope.editable);
        let scope = brand_read_scope(
            &actor,
            BrandTargetKind::CompanyStorefront,
            "company-1",
            false,
        )
        .unwrap();
        assert_eq!(scope.branch_id, None);
        // Branch reads carry the target as Branch.
        let scope = brand_read_scope(&actor, BrandTargetKind::Branch, "branch-1", true).unwrap();
        assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
        assert!(!scope.editable);
    }

    #[test]
    fn read_identity_and_existence_failures_are_exact_404s() {
        let actor = actor(&["organization.manage"]);
        for (kind, target_id, active, message) in [
            (
                BrandTargetKind::Holding,
                "other",
                false,
                "Workspace brand not found.",
            ),
            (
                BrandTargetKind::CompanyStorefront,
                "other",
                false,
                "Storefront brand not found.",
            ),
            (
                BrandTargetKind::Branch,
                "branch-1",
                false,
                "Branch brand not found.",
            ),
        ] {
            let error = brand_read_scope(&actor, kind, target_id, active).unwrap_err();
            assert_eq!(error.kind, FailureKind::NotFound, "{message}");
            assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
            assert_eq!(error.message, message);
        }
    }

    #[test]
    fn writes_require_management_permission_per_target_type() {
        // Holding needs manage_erpx.access (permissionForRoles of
        // ["holding_owner"]), not organization.manage.
        forbidden(
            &brand_write_scope(
                &actor(&["organization.manage"]),
                BrandTargetKind::Holding,
                "holding-1",
                true,
            )
            .unwrap_err(),
        );
        let scope = brand_write_scope(
            &actor(&["manage_erpx.access"]),
            BrandTargetKind::Holding,
            "holding-1",
            true,
        )
        .unwrap();
        assert!(scope.editable);
        assert_eq!(scope.branch_id, None);
        // Holding identity mismatch forbids even with the permission.
        forbidden(
            &brand_write_scope(
                &actor(&["manage_erpx.access"]),
                BrandTargetKind::Holding,
                "other",
                true,
            )
            .unwrap_err(),
        );
        // Branch/Storefront need organization.manage.
        for kind in [BrandTargetKind::Branch, BrandTargetKind::CompanyStorefront] {
            forbidden(&brand_write_scope(&actor(&[]), kind, "company-1", true).unwrap_err());
            forbidden(
                &brand_write_scope(&actor(&["manage_erpx.access"]), kind, "company-1", true)
                    .unwrap_err(),
            );
        }
        let scope = brand_write_scope(
            &actor(&["organization.manage"]),
            BrandTargetKind::Branch,
            "branch-1",
            true,
        )
        .unwrap();
        assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(scope.version, 1);
        assert!(scope.editable);
        let scope = brand_write_scope(
            &actor(&["organization.manage"]),
            BrandTargetKind::CompanyStorefront,
            "company-1",
            true,
        )
        .unwrap();
        assert_eq!(scope.branch_id, None);
    }

    #[test]
    fn write_identity_and_inactive_targets_forbid() {
        // Storefront identity mismatch forbids before any active check.
        forbidden(
            &brand_write_scope(
                &actor(&["organization.manage"]),
                BrandTargetKind::CompanyStorefront,
                "other",
                true,
            )
            .unwrap_err(),
        );
        // Permitted but inactive Branch/Company targets forbid.
        forbidden(
            &brand_write_scope(
                &actor(&["organization.manage"]),
                BrandTargetKind::Branch,
                "branch-1",
                false,
            )
            .unwrap_err(),
        );
        forbidden(
            &brand_write_scope(
                &actor(&["organization.manage"]),
                BrandTargetKind::CompanyStorefront,
                "company-1",
                false,
            )
            .unwrap_err(),
        );
    }

    #[test]
    fn brand_branch_matches_typescript_dispatcher() {
        // Oracle over the full TS dispatcher: the stubbed
        // requireBrandManagement mirrors the Brand owner's guard
        // (actor refreshed permissions + active-fact flags from the
        // case), readBranchBrand mirrors the Organization read, and
        // the Rust side mirrors the authorize sequencing (precheck,
        // then conditional Branch/Company fact) with the domain fns.
        let cases = json!([
            {"targetType":"holding_brand","purpose":"primary","operation":"read","permissions":[],"targetId":"holding-1","branchActive":false,"companyActive":false},
            {"targetType":"holding_brand","purpose":"inverse","operation":"read","permissions":[],"targetId":"other","branchActive":false,"companyActive":false},
            {"targetType":"company_storefront_brand","purpose":"logo","operation":"read","permissions":[],"targetId":"company-1","branchActive":false,"companyActive":false},
            {"targetType":"company_storefront_brand","purpose":"logo","operation":"read","permissions":[],"targetId":"other","branchActive":false,"companyActive":false},
            {"targetType":"branch_brand","purpose":"primary","operation":"read","permissions":[],"targetId":"branch-1","branchActive":true,"companyActive":false},
            {"targetType":"branch_brand","purpose":"inverse","operation":"read","permissions":[],"targetId":"branch-1","branchActive":false,"companyActive":false},
            {"targetType":"holding_brand","purpose":"primary","operation":"bind","permissions":["manage_erpx.access"],"targetId":"holding-1","branchActive":false,"companyActive":false},
            {"targetType":"holding_brand","purpose":"primary","operation":"write","permissions":["organization.manage"],"targetId":"holding-1","branchActive":false,"companyActive":false},
            {"targetType":"holding_brand","purpose":"primary","operation":"write","permissions":["manage_erpx.access"],"targetId":"other","branchActive":false,"companyActive":false},
            {"targetType":"branch_brand","purpose":"primary","operation":"bind","permissions":["organization.manage"],"targetId":"branch-1","branchActive":true,"companyActive":false},
            {"targetType":"branch_brand","purpose":"primary","operation":"bind","permissions":["organization.manage"],"targetId":"branch-1","branchActive":false,"companyActive":false},
            {"targetType":"branch_brand","purpose":"primary","operation":"publish","permissions":[],"targetId":"branch-1","branchActive":true,"companyActive":false},
            {"targetType":"company_storefront_brand","purpose":"logo","operation":"write","permissions":["organization.manage"],"targetId":"company-1","branchActive":false,"companyActive":true},
            {"targetType":"company_storefront_brand","purpose":"logo","operation":"revoke-history","permissions":["organization.manage"],"targetId":"company-1","branchActive":false,"companyActive":false},
            {"targetType":"company_storefront_brand","purpose":"logo","operation":"write","permissions":["organization.manage"],"targetId":"other","branchActive":false,"companyActive":true}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});const fail=(status,code,message)=>Object.assign(new Error(message),{status,code,message});const db={readCurrentAssignment:async()=>({permissions:JSON.stringify(c.permissions),modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,readBranchBrand:async()=>c.branchActive?{id:c.targetId}:null,requireBrandManagement:async(actor,type,id)=>{const allowed=type==='holding_brand'?id===actor.holdingId&&actor.permissions.includes('manage_erpx.access'):type==='branch_brand'?actor.permissions.includes('organization.manage')&&c.branchActive:id===actor.companyId&&actor.permissions.includes('organization.manage')&&c.companyActive;if(!allowed)throw fail(403,'BRAND_MANAGEMENT_FORBIDDEN','A Holding owner or authorized organization administrator is required.');}};const actor={userId:'u',companyId:'company-1',holdingId:'holding-1',assignmentId:'a',role:'admin',permissions:c.permissions,modules:[],branchId:null,departmentId:null};try{const policy=api.attachmentPolicy(c.targetType,c.purpose,'publication');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,c.targetId,c.operation)})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message}})}}process.stdout.write(JSON.stringify(out));"#;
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
        let expected: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
        let actual: Vec<Value> = cases
            .as_array()
            .unwrap()
            .iter()
            .map(|case| {
                let kind = target_kind(case["targetType"].as_str().unwrap()).unwrap();
                let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
                let permissions: Vec<String> = case["permissions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|permission| permission.as_str().unwrap().to_owned())
                    .collect();
                let actor = BrandActor {
                    user_id: "u".into(),
                    company_id: "company-1".into(),
                    holding_id: "holding-1".into(),
                    permissions,
                };
                let target_id = case["targetId"].as_str().unwrap();
                // Mirror the authorize sequencing: reads consult the
                // Branch fact only for branch_brand; writes run the
                // pure precheck before the conditional fact read.
                let result = if operation.is_read() {
                    let branch_active = kind == BrandTargetKind::Branch
                        && case["branchActive"].as_bool().unwrap();
                    brand_read_scope(&actor, kind, target_id, branch_active)
                } else {
                    (|| {
                        brand_management_precheck(&actor, kind, target_id)?;
                        let target_active = match kind {
                            BrandTargetKind::Holding => true,
                            BrandTargetKind::Branch => case["branchActive"].as_bool().unwrap(),
                            BrandTargetKind::CompanyStorefront => {
                                case["companyActive"].as_bool().unwrap()
                            }
                        };
                        brand_write_scope(&actor, kind, target_id, target_active)
                    })()
                };
                match result {
                    Ok(scope) => json!({"scope": {"companyId":scope.company_id,"branchId":scope.branch_id,"departmentId":scope.department_id,"version":scope.version,"editable":scope.editable}}),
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
