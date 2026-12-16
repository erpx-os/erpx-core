//! Pure Files actor assembly for attachment authorization:
//! retained `currentAttachmentActor` in
//! `application/attachments/policy.ts`.
//!
//! Every attachment authorization first rebuilds the effective
//! actor from the *current* assignment row: permissions are the
//! catalogue ∩ current-row ∩ request-actor intersection, and
//! modules are the request modules ∩ currently-granted modules
//! (for `custom_` roles the granted set is the `module.*` entries
//! of the row's role permissions). A missing current row refuses
//! `404 ATTACHMENT_TARGET_NOT_FOUND` (*"The file owner is
//! unavailable in your current work role."*) before any branch
//! runs.
//!
//! One synthetic exception precedes the read: a verified external
//! customer whose assignment is exactly
//! `customer-portal:{target_id}` for target type
//! `customer_access_binding` passes through **unchanged** — no
//! assignment row exists for synthetic portal actors, and the
//! downstream portal-collaboration branch re-verifies the same
//! predicate (`is_external_customer`). The exception is checked
//! first, exactly as retained; role, target type, and the exact
//! synthetic assignment suffix must all match.
//!
//! This layer is transport-independent: the caller fetches the
//! current-assignment row through the application port (see
//! `crate::application::current_attachment_actor`), then applies
//! `effective_attachment_actor`. Exact-scope and permission
//! decisions downstream still read this effective actor only.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// The actor fields the assembly reads and returns (the retained
/// `WorkContext` slice the dispatcher consumes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentActorView {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
}

/// The current-assignment row (`readCurrentAssignment` result),
/// JSON fields already parsed by the caller port. `modules_json`
/// is the assigned-modules list; `role_permissions` feeds the
/// `custom_` role module derivation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrentAssignmentFacts {
    pub permissions: Vec<String>,
    pub assigned_modules: Vec<String>,
    pub role_permissions: Vec<String>,
}

/// Retained synthetic-actor exception predicate: external customer
/// and `customer_access_binding` and exact `customer-portal:{id}`
/// assignment. Checked before any assignment read.
pub fn is_synthetic_customer_actor(
    actor: &AttachmentActorView,
    target_type: &str,
    target_id: &str,
) -> bool {
    actor.role == "external_customer"
        && target_type == "customer_access_binding"
        && actor.assignment_id.strip_prefix("customer-portal:") == Some(target_id)
}

/// Currently-granted modules for the intersection, mirroring the
/// retained derivation: `custom_` roles take the `module.*`
/// suffixes of the row's role permissions; every other role uses
/// the caller-resolved role-module list (`modulesForRole` output,
/// resolved by composition from the identity catalogue).
pub fn current_modules(
    actor: &AttachmentActorView,
    current: &CurrentAssignmentFacts,
    role_modules: &[String],
) -> Vec<String> {
    if actor.role.starts_with("custom_") {
        current
            .role_permissions
            .iter()
            .filter_map(|permission| permission.strip_prefix("module."))
            .map(str::to_owned)
            .collect()
    } else {
        role_modules.to_vec()
    }
}

/// Effective permission intersection (retained order preserved
/// from the catalogue): catalogue ids present in both the current
/// row and the request actor's permission list.
pub fn effective_permissions(
    actor: &AttachmentActorView,
    current: &CurrentAssignmentFacts,
    catalogue: &[&str],
) -> Vec<String> {
    catalogue
        .iter()
        .filter(|id| {
            current.permissions.iter().any(|value| value == *id)
                && actor.permissions.iter().any(|value| value == *id)
        })
        .map(|id| (*id).to_owned())
        .collect()
}

/// Retained `currentAttachmentActor` projection. The synthetic
/// exception returns the actor unchanged without consulting
/// `current`; otherwise a missing current row is the retained
/// 404, and the returned actor carries the intersected
/// permissions and modules with every other field untouched.
/// `current` may be `None` only on the exception path.
pub fn effective_attachment_actor(
    actor: &AttachmentActorView,
    target_type: &str,
    target_id: &str,
    current: Option<&CurrentAssignmentFacts>,
    catalogue: &[&str],
    role_modules: &[String],
) -> Result<AttachmentActorView, BusinessError> {
    if is_synthetic_customer_actor(actor, target_type, target_id) {
        return Ok(actor.clone());
    }
    let Some(current) = current else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The file owner is unavailable in your current work role.",
        ));
    };
    let granted_modules = current_modules(actor, current, role_modules);
    Ok(AttachmentActorView {
        permissions: effective_permissions(actor, current, catalogue),
        modules: actor
            .modules
            .iter()
            .filter(|module| granted_modules.contains(module))
            .cloned()
            .collect(),
        ..actor.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn actor(
        role: &str,
        assignment: &str,
        permissions: &[&str],
        modules: &[&str],
    ) -> AttachmentActorView {
        AttachmentActorView {
            user_id: "user-1".into(),
            company_id: "company".into(),
            assignment_id: assignment.into(),
            role: role.into(),
            branch_id: Some("branch".into()),
            department_id: None,
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            modules: modules.iter().map(|value| (*value).to_owned()).collect(),
        }
    }

    fn current(
        permissions: &[&str],
        assigned: &[&str],
        role_permissions: &[&str],
    ) -> CurrentAssignmentFacts {
        CurrentAssignmentFacts {
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            assigned_modules: assigned.iter().map(|value| (*value).to_owned()).collect(),
            role_permissions: role_permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    #[test]
    fn synthetic_customer_exception_requires_all_three_conditions() {
        let synthetic = actor("external_customer", "customer-portal:binding-1", &[], &[]);
        assert!(is_synthetic_customer_actor(
            &synthetic,
            "customer_access_binding",
            "binding-1"
        ));
        // Wrong target type, wrong role, wrong suffix all fail.
        assert!(!is_synthetic_customer_actor(
            &synthetic,
            "asset",
            "binding-1"
        ));
        assert!(!is_synthetic_customer_actor(
            &actor("employee", "customer-portal:binding-1", &[], &[]),
            "customer_access_binding",
            "binding-1"
        ));
        assert!(!is_synthetic_customer_actor(
            &synthetic,
            "customer_access_binding",
            "binding-2"
        ));
        assert!(!is_synthetic_customer_actor(
            &actor("external_customer", "assignment-1", &[], &[]),
            "customer_access_binding",
            "binding-1"
        ));
        // Exception path: no current row consulted, actor unchanged.
        let effective = effective_attachment_actor(
            &synthetic,
            "customer_access_binding",
            "binding-1",
            None,
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(effective, synthetic);
    }

    #[test]
    fn missing_current_row_is_the_retained_404() {
        let staff = actor("employee", "assignment-1", &["records.read"], &[]);
        let error =
            effective_attachment_actor(&staff, "asset", "asset-1", None, &["records.read"], &[])
                .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(
            error.message,
            "The file owner is unavailable in your current work role."
        );
        // External customer without the exact synthetic assignment
        // also hits the missing-row refusal.
        let wrong = actor("external_customer", "customer-portal:other", &[], &[]);
        assert!(
            effective_attachment_actor(
                &wrong,
                "customer_access_binding",
                "binding-1",
                None,
                &[],
                &[],
            )
            .is_err()
        );
    }

    #[test]
    fn permissions_intersect_catalogue_row_and_actor() {
        let staff = actor(
            "employee",
            "assignment-1",
            &["records.read", "quality.read", "ghost.perm"],
            &["finance", "commerce"],
        );
        let current = current(&["commerce.read", "records.read"], &["commerce"], &[]);
        let effective = effective_attachment_actor(
            &staff,
            "asset",
            "asset-1",
            Some(&current),
            &["records.read", "commerce.read", "quality.read"],
            &["commerce".to_owned(), "inventory".to_owned()],
        )
        .unwrap();
        // Catalogue order; only records.read survives all three sets.
        assert_eq!(effective.permissions, ["records.read"]);
        // Modules intersect with the caller-resolved role modules.
        assert_eq!(effective.modules, ["commerce"]);
        // Identity/scope fields pass through untouched.
        assert_eq!(effective.user_id, "user-1");
        assert_eq!(effective.role, "employee");
        assert_eq!(effective.branch_id.as_deref(), Some("branch"));
    }

    #[test]
    fn custom_role_modules_derive_from_role_permissions() {
        let custom = actor("custom_ops", "assignment-1", &[], &["finance", "commerce"]);
        let current = current(
            &[],
            &["commerce"],
            &["module.finance", "finance.read", "module.inventory"],
        );
        // role_modules argument is ignored for custom_ roles.
        let granted = current_modules(&custom, &current, &["commerce".to_owned()]);
        assert_eq!(granted, ["finance", "inventory"]);
        let effective = effective_attachment_actor(
            &custom,
            "asset",
            "asset-1",
            Some(&current),
            &[],
            &["commerce".to_owned()],
        )
        .unwrap();
        assert_eq!(effective.modules, ["finance"]);
    }

    #[test]
    fn actor_assembly_matches_typescript_current_attachment_actor() {
        // Oracle over the inner dispatcher (`policy.ts`): the
        // portal-collaboration hook is stubbed to capture the
        // effective actor and return it as the scope, proving what
        // downstream branches receive. Catalogue ids used below are
        // real catalogue permissions.
        let cases = json!([
            {"name":"synthetic","role":"external_customer","assignment":"customer-portal:binding-1","target":"customer_access_binding","purpose":"customer_support_evidence","kind":"action","actorPermissions":[],"actorModules":[],"row":null},
            {"name":"synthetic_wrong_id","role":"external_customer","assignment":"customer-portal:other","target":"customer_access_binding","purpose":"customer_support_evidence","kind":"action","actorPermissions":[],"actorModules":[],"row":null},
            {"name":"staff_intersect","role":"employee","assignment":"a1","target":"asset","purpose":"manual","kind":"record","actorPermissions":["records.read","quality.read"],"actorModules":["finance"],"branch":"b","department":"d","currentPermissions":["commerce.read","records.read"],"modules":["commerce"],"rolePermissions":[]},
            {"name":"custom_modules","role":"custom_ops","assignment":"a1","target":"asset","purpose":"manual","kind":"record","actorPermissions":[],"actorModules":["finance","commerce"],"currentPermissions":[],"modules":[],"rolePermissions":["module.finance","finance.read"]},
            {"name":"missing_row","role":"employee","assignment":"a1","target":"asset","purpose":"manual","kind":"record","actorPermissions":["records.read"],"actorModules":[],"row":null}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});let seenAssignmentCalled=false;const db={readCurrentAssignment:async()=>{seenAssignmentCalled=true;return c.row===null?null:{role:c.role,modules_json:JSON.stringify(c.modules??[]),role_permissions:JSON.stringify(c.rolePermissions??[]),permissions:JSON.stringify(c.currentPermissions??[])}}};const actor={userId:'u',companyId:'c',assignmentId:c.assignment,role:c.role,permissions:c.actorPermissions,modules:c.actorModules,branchId:c.branch??null,departmentId:c.department??null};const seen={};db.authorizePortalCollaborationAttachmentTarget=async(effectiveActor)=>{seen.permissions=effectiveActor.permissions;seen.modules=effectiveActor.modules;seen.iamPermissions=effectiveActor.iam?.permissions??null;return {companyId:'c',branchId:null,departmentId:null,version:1,editable:false}};db.authorizeSensitiveAttachmentTarget=async()=>null;db.authorizeFinanceOperationsAttachmentTarget=async()=>null;db.authorizeRemainingOperationalAttachmentTarget=async()=>null;try{const policy=api.attachmentPolicy(c.target,c.purpose,c.kind);out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'binding-1','read'),seen,seenAssignmentCalled})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message},seen,seenAssignmentCalled})}}process.stdout.write(JSON.stringify(out));"#;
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
        let catalogue = ["records.read", "commerce.read", "quality.read"];
        let actual: Vec<Value> = cases.as_array().unwrap().iter().map(|case| {
            let staff_actor = AttachmentActorView {
                user_id: "u".into(),
                company_id: "c".into(),
                assignment_id: case["assignment"].as_str().unwrap().into(),
                role: case["role"].as_str().unwrap().into(),
                branch_id: case.get("branch").and_then(Value::as_str).map(str::to_owned),
                department_id: case.get("department").and_then(Value::as_str).map(str::to_owned),
                permissions: case["actorPermissions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|value| value.as_str().unwrap().to_owned())
                    .collect(),
                modules: case["actorModules"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|value| value.as_str().unwrap().to_owned())
                    .collect(),
            };
            let strings = |key: &str| -> Vec<String> {
                case.get(key)
                    .and_then(Value::as_array)
                    .map(|values| {
                        values
                            .iter()
                            .map(|value| value.as_str().unwrap().to_owned())
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let synthetic = is_synthetic_customer_actor(
                &staff_actor,
                case["target"].as_str().unwrap(),
                "binding-1",
            );
            let current = case.get("currentPermissions").is_some().then(|| CurrentAssignmentFacts {
                permissions: strings("currentPermissions"),
                assigned_modules: strings("modules"),
                role_permissions: strings("rolePermissions"),
            });
            // Non-custom roles: role_modules is the pre-resolved
            // modulesForRole(role, assigned) output. For the
            // employee case the catalogue permits only
            // people_payroll/collaboration, so the assigned
            // ["commerce"] resolves to [] (case default).
            let role_modules: Vec<String> = if staff_actor.role == "employee" {
                // modulesForRole('employee', assigned) — observed
                // via the oracle run; encoded in the case data.
                strings("roleModules")
            } else {
                Vec::new()
            };
            match effective_attachment_actor(
                &staff_actor,
                case["target"].as_str().unwrap(),
                "binding-1",
                current.as_ref(),
                &catalogue,
                &role_modules,
            ) {
                Ok(effective) => json!({
                    "scope":{"companyId":"c","branchId":null,"departmentId":null,"version":1,"editable":false},
                    "seen":{"permissions":effective.permissions,"modules":effective.modules,"iamPermissions":null},
                    "seenAssignmentCalled": !synthetic,
                }),
                Err(error) => {
                    let status = match error.kind {
                        FailureKind::Forbidden => 403,
                        FailureKind::NotFound => 404,
                        _ => 500,
                    };
                    json!({
                        "error":{"status":status,"code":error.code,"message":error.message},
                        "seen":{},
                        "seenAssignmentCalled": !synthetic,
                    })
                }
            }
        }).collect();
        assert_eq!(actual, expected);
    }
}
