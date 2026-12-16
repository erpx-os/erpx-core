//! Pure Files policy for expense-claim attachment targets.
//!
//! Rust port of the `expense_claim` branch in the TypeScript
//! dispatcher `application/attachments/policy.ts`: the branch itself
//! performs exactly one check — a non-read operation requires the
//! owner-computed `canEdit` outcome — and otherwise returns the
//! owner row's scope verbatim. All thick owner authority stays
//! behind the application port (see
//! `crate::application::expense_claim_policy`), mirroring the
//! TypeScript adapter (`expenseOwner`):
//!
//! - visibility/current-reader: `getExpense(actor, id)` throws
//!   `404 EXPENSE_NOT_FOUND` ("Expense claim not found in your
//!   workspace.") for a missing, foreign-company, invisible or
//!   no-longer-readable claim. That outcome is the port's error
//!   channel and propagates unchanged; it is never re-decided here.
//! - editability: `canEditExpense(actor, row)` =
//!   `row.expense_purchase_new_work !== 0 && mayEditExpense(actor, row)`
//!   (claimant or creator — via same-person resolution — on a
//!   non-cancelled `draft`/`rejected` claim, gated on purchased
//!   new-work for `people.expenses`). The port returns this full
//!   outcome as `can_edit`; this module never recomputes it.
//!
//! The branch is purpose-independent (registered purposes
//! `receipt` / `merchant_receipt` / `supporting_document`, all
//! `record` kind) and performs no permission or Branch/Department
//! selector check of its own. Failure codes and messages are exact;
//! the `FailureKind` mapping is 403 -> Forbidden (the owner `404`
//! stays the owner's). This layer is transport- and
//! persistence-independent and owns no SQL.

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

/// The single expense-claim target type the TypeScript branch routes
/// here. Any other target type is not handled here and the caller
/// falls through to the next branch (TypeScript returns `null` from
/// the internal policies and never enters this branch).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExpenseClaimTargetKind {
    ExpenseClaim,
}

impl ExpenseClaimTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        match self {
            Self::ExpenseClaim => "expense_claim",
        }
    }
}

/// Pure target routing for the expense-claim branch.
pub fn target_kind(target_type: &str) -> Option<ExpenseClaimTargetKind> {
    match target_type {
        "expense_claim" => Some(ExpenseClaimTargetKind::ExpenseClaim),
        _ => None,
    }
}

/// Actor identity handed to the owner port (TypeScript
/// `expenseOwner(actor, id)`). The branch itself consults no actor
/// facts beyond what the owner outcome already encodes; composition
/// maps this minimal identity (plus its retained assignment) onto
/// the People owner actor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpenseClaimActor {
    pub user_id: String,
    pub company_id: String,
}

/// Owner outcome projected to exactly the facts the branch consumes
/// (TypeScript `{ row, canEdit }`): the row's scope fields plus the
/// full `canEditExpense` outcome (`mayEditExpense` and purchased
/// new-work). A missing/invisible claim never reaches this type —
/// the port surfaces the owner's `404 EXPENSE_NOT_FOUND` instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpenseClaimOwnerFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub can_edit: bool,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`): the owner row's Company/Branch/
/// Department/version verbatim (`row.branch_id ? String : null`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpenseClaimScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

/// Expense-claim branch decision, in TypeScript order: reads always
/// pass the branch gate (visibility was already proven by the owner
/// port); every non-read operation requires the owner's `can_edit`
/// outcome, else `403 ATTACHMENT_FORBIDDEN`. `editable` is every
/// non-read operation.
pub fn expense_claim_scope(
    operation: Operation,
    owner: &ExpenseClaimOwnerFacts,
) -> Result<ExpenseClaimScope, BusinessError> {
    if !operation.is_read() && !owner.can_edit {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Only the claimant or preparer can change files on this claim.",
        ));
    }
    Ok(ExpenseClaimScope {
        company_id: owner.company_id.clone(),
        branch_id: owner.branch_id.clone(),
        department_id: owner.department_id.clone(),
        version: owner.version,
        editable: !operation.is_read(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn owner(
        branch: Option<&str>,
        department: Option<&str>,
        version: i64,
        can_edit: bool,
    ) -> ExpenseClaimOwnerFacts {
        ExpenseClaimOwnerFacts {
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            department_id: department.map(str::to_owned),
            version,
            can_edit,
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
    fn only_expense_claim_routes_here() {
        assert_eq!(
            target_kind("expense_claim"),
            Some(ExpenseClaimTargetKind::ExpenseClaim)
        );
        assert_eq!(
            ExpenseClaimTargetKind::ExpenseClaim.target_type(),
            "expense_claim"
        );
        // The neighbouring payment family and other owner-helper
        // branches are different targets (some still in flight by
        // other writers) and must fall through, never widen here.
        assert_eq!(target_kind("expense_payment"), None);
        assert_eq!(target_kind("employee_request"), None);
        assert_eq!(target_kind("staff_task"), None);
        assert_eq!(target_kind("invoice_payment"), None);
    }

    #[test]
    fn read_allow_carries_exact_owner_scope_without_can_edit() {
        // Reads pass the branch gate regardless of canEdit: the
        // editor of a submitted claim can still view its evidence.
        let scope = expense_claim_scope(
            Operation::Read,
            &owner(Some("branch"), Some("dept"), 3, false),
        )
        .unwrap();
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id, Some("branch".into()));
        assert_eq!(scope.department_id, Some("dept".into()));
        assert_eq!(scope.version, 3);
        assert!(!scope.editable);
        // Branchless/departmentless rows carry None verbatim.
        let scope = expense_claim_scope(Operation::Read, &owner(None, None, 1, false)).unwrap();
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.department_id, None);
    }

    #[test]
    fn write_without_can_edit_is_forbidden_exact() {
        let row = owner(Some("branch"), None, 1, false);
        for operation in [
            Operation::Write,
            Operation::Bind,
            Operation::Publish,
            Operation::Withdraw,
            Operation::Revoke,
            Operation::RevokeHistory,
        ] {
            let error = expense_claim_scope(operation, &row).unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden, "{operation:?}");
            assert_eq!(error.code, "ATTACHMENT_FORBIDDEN", "{operation:?}");
            assert_eq!(
                error.message,
                "Only the claimant or preparer can change files on this claim.",
                "{operation:?}"
            );
        }
    }

    #[test]
    fn write_with_can_edit_allows_and_is_editable() {
        let row = owner(Some("branch"), Some("dept"), 7, true);
        for operation in [Operation::Write, Operation::Bind, Operation::Publish] {
            let scope = expense_claim_scope(operation, &row).unwrap();
            assert!(scope.editable, "{operation:?}");
            assert_eq!(scope.version, 7);
        }
        let read = expense_claim_scope(Operation::Read, &row).unwrap();
        assert!(!read.editable);
    }

    #[test]
    fn version_is_carried_exactly() {
        // Every landed internal scope carries the exact bigint; the
        // JavaScript `Number(row.version)` rounding above 2^53-1 is
        // deliberately not reproduced (see the oracle test).
        let scope =
            expense_claim_scope(Operation::Read, &owner(None, None, i64::MAX, false)).unwrap();
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn expense_claim_branch_matches_typescript_target_scope() {
        // This oracle stubs assignment, the internal policies and
        // `expenseOwner` (the thick owner outcome: row + canEdit).
        // It proves the inner target-scope branch only — owner
        // visibility (`EXPENSE_NOT_FOUND`) and the purchased gate
        // inside canEdit are stubbed away, exactly as the port
        // contract separates them. Versions stay within the JS
        // safe-integer range: the Rust scope carries the exact
        // bigint, so >2^53-1 rounding cases of the retired f64 shape
        // are covered by `version_is_carried_exactly` instead.
        let cases = json!([
            {"target":"expense_claim","purpose":"receipt","operation":"read","owner":{"row":{"company_id":"c","branch_id":"b","department_id":"d","version":3},"canEdit":false}},
            {"target":"expense_claim","purpose":"merchant_receipt","operation":"read","owner":{"row":{"company_id":"c","branch_id":"b","department_id":"d","version":3},"canEdit":true}},
            {"target":"expense_claim","purpose":"supporting_document","operation":"write","owner":{"row":{"company_id":"c","branch_id":"b","department_id":"d","version":7},"canEdit":true}},
            {"target":"expense_claim","purpose":"receipt","operation":"bind","owner":{"row":{"company_id":"c","branch_id":null,"department_id":null,"version":9},"canEdit":true}},
            {"target":"expense_claim","purpose":"receipt","operation":"write","owner":{"row":{"company_id":"c","branch_id":"b","department_id":"d","version":1},"canEdit":false}},
            {"target":"expense_claim","purpose":"merchant_receipt","operation":"publish","owner":{"row":{"company_id":"c","branch_id":"b","department_id":"d","version":1},"canEdit":false}},
            {"target":"expense_claim","purpose":"supporting_document","operation":"revoke-history","owner":{"row":{"company_id":"c","branch_id":"b","department_id":"d","version":1},"canEdit":false}},
            {"target":"expense_claim","purpose":"receipt","operation":"read","owner":{"row":{"company_id":"c","branch_id":null,"department_id":null,"version":9007199254740991_i64},"canEdit":false}}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});const db={readCurrentAssignment:async()=>({permissions:'[]',modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,expenseOwner:async()=>({row:c.owner.row,canEdit:c.owner.canEdit})};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'custom_test',permissions:[],modules:[],branchId:null,departmentId:null};try{const policy=api.attachmentPolicy(c.target,c.purpose,'record');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'claim',c.operation)})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message}})}}process.stdout.write(JSON.stringify(out));"#;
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
            let value = &case["owner"];
            let row = &value["row"];
            let owner = ExpenseClaimOwnerFacts {
                company_id: row["company_id"].as_str().unwrap().into(),
                branch_id: row["branch_id"].as_str().map(str::to_owned),
                department_id: row["department_id"].as_str().map(str::to_owned),
                version: row["version"].as_i64().unwrap(),
                can_edit: value["canEdit"].as_bool().unwrap(),
            };
            let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
            match expense_claim_scope(operation, &owner) {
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
