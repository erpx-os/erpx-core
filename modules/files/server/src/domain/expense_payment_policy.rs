//! Pure Files policy for the expense-payment attachment target.
//!
//! Rust port of the `expense_payment` branch in the TypeScript
//! dispatcher `application/attachments/policy.ts` (position: after
//! `expense_claim`, before `invoice_payment`): the branch delegates
//! the whole access decision to the People owner
//! (`expensePayment(actor, id, operation !== "read")` ->
//! `paymentDraft`), merges the two returned rows with TypeScript
//! spread (`{...expense, ...draft}`), and projects that merged row
//! onto the Files scope — with the version taken explicitly from the
//! *draft*, not from the merged row. This layer therefore contains
//! no permission, visibility or Treasury-payer denial of its own:
//! owner denials arrive unchanged through the application port (see
//! `crate::application::expense_payment_policy`) and keep their
//! exact codes/messages. The only pure decisions here are the target
//! routing, the `editable` selection (`operation !== "read"`), and
//! the merged-row scope projection. No owner SQL lives in this
//! module.
//!
//! Merged-row resolution, encoded exactly by keeping the two owner
//! rows separate in [`ExpensePaymentOwnerFacts`]:
//! - `company_id` is the *draft's*: the draft spreads last, and the
//!   draft plan (`SELECT * FROM expense_payment_drafts`) carries
//!   `company_id`, so it overwrites the expense's.
//! - `branch_id` / `department_id` are the *expense's*: the draft
//!   row has no such columns, so the expense values survive the
//!   spread (the Rust facade documents the same: "Branch/department
//!   come from the parent expense (the draft carries none)").
//! - `version` is the *draft's* (`Number(result.draft.version)` in
//!   TypeScript), never the expense's.
//! - Branch/Department use TypeScript truthiness (empty string ->
//!   `None`); Company is `String(row.company_id)` with no truthiness
//!   filter.
//!
//! Registered Files policy entry (domain `attachments/policy.ts`):
//! `add("expense_payment", ["payment_slip"], actionKinds,
//! { classification: "confidential" })` — policy version 1, default
//! media (documents), default maxFiles 10, default maxBytes
//! `ATTACHMENT_MAX_BYTES`, requiredCount 0, no retention policy, not
//! a publication, no portal upload. The branch itself is
//! purpose-independent: the caller has already validated the
//! registered entry, and the legacy purpose spelling (`payment_slip`
//! -> `payment_slip`, component `action`, stage for domain) is
//! mapped by `domain/attachments/legacy-policy.ts`, not here.
//!
//! The actor facts are the caller's current selected work context,
//! supplied by composition from the retained assignment after the
//! current-actor freshness recheck. They are never request claims.

/// Attachment operation, mirroring the TypeScript `AttachmentOperation`
/// union. Every non-`read` operation passes `editable = true` to the
/// owner payment guard, exactly as the TypeScript branch does.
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

/// The single target type this branch routes. Any other target type
/// is not handled here and the caller falls through to the next
/// branch. In particular `expense_claim` — the sibling branch
/// immediately above this one — is not handled here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExpensePaymentTargetKind {
    ExpensePayment,
}

impl ExpensePaymentTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        "expense_payment"
    }
}

/// Pure target routing for the expense-payment branch.
pub fn target_kind(target_type: &str) -> Option<ExpensePaymentTargetKind> {
    match target_type {
        "expense_payment" => Some(ExpensePaymentTargetKind::ExpensePayment),
        _ => None,
    }
}

/// Current selected-work actor facts the owner payment guard binds.
/// `permissions` is the current effective list; the owner visibility
/// read derives its `expense.read` bind from it (`canAccountExpenses`
/// in TypeScript). `assignment_id` / `role` are the selected
/// assignment the visibility/current-reader rechecks bind;
/// `branch_id` / `department_id` are the selected work scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpensePaymentActor {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
}

impl ExpensePaymentActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// The visibility read's reader bind (TypeScript
    /// `canAccountExpenses(actor)` = `hasPermission(actor,
    /// "expense.read")`).
    pub fn can_account_expenses(&self) -> bool {
        self.has_permission("expense.read")
    }
}

/// The `editable` flag handed to the owner payment guard (TypeScript
/// `operation !== "read"`). Only non-read operations take the
/// Treasury-payer gate inside the owner fn.
pub fn expense_payment_editable(operation: Operation) -> bool {
    !operation.is_read()
}

/// Parent expense row projected to the facts the merged scope reads
/// from it (TypeScript `expense` half of `paymentDraft`'s result,
/// the `getExpense` visibility row): its Company/Branch/Department
/// and version. Branch/Department survive the TypeScript spread
/// because the draft row carries neither column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpensePaymentExpenseFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

/// Payment draft row projected to the facts the merged scope reads
/// from it (TypeScript `draft` half of `paymentDraft`'s result, the
/// `expense_payment_drafts` row read by id + Company): its Company
/// (spreads last, so it wins the merged `company_id`) and its
/// version (the scope version, taken explicitly from the draft).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpensePaymentDraftFacts {
    pub company_id: String,
    pub version: i64,
}

/// Owner outcome projected to exactly the two rows the branch
/// consumes (TypeScript `{ expense, draft }` from `paymentDraft`),
/// kept separate so the merged-row resolution stays exact and
/// testable here instead of being pre-decided by the port. The port
/// returns this pair only after the full owner decision held
/// (draft found in Company, parent expense visible and currently
/// readable, and — for non-read operations — the Treasury-payer
/// gate); every owner denial is an `Err` from the port instead, so
/// there is no missing-row case in this layer. Exact owner denials,
/// for the composition contract: 404 `PAYMENT_DRAFT_NOT_FOUND`
/// ("Payment evidence not found in this company."), 404
/// `EXPENSE_NOT_FOUND` ("Expense claim not found in your
/// workspace."), 403 `TREASURY_REQUIRED` ("An independent Treasury
/// operator must prepare this payment."), plus the purchased-read
/// gate's denials around the whole owner read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpensePaymentOwnerFacts {
    pub expense: ExpensePaymentExpenseFacts,
    pub draft: ExpensePaymentDraftFacts,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`), projected from the merged row:
/// Company from the draft (spread-last wins), Branch/Department
/// from the expense (the draft carries none), version from the
/// draft explicitly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpensePaymentScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

fn scope_selector(value: &Option<String>) -> Option<String> {
    value.clone().filter(|selector| !selector.is_empty())
}

/// Expense-payment branch scope projection. Infallible by
/// construction: the owner port has already proven the draft, the
/// visible parent expense and (for non-read operations) the
/// Treasury-payer gate before returning the pair; its denials
/// propagate unchanged through the port and never reach here.
pub fn expense_payment_scope(
    operation: Operation,
    owner: &ExpensePaymentOwnerFacts,
) -> ExpensePaymentScope {
    ExpensePaymentScope {
        // `{...expense, ...draft}`: the draft spreads last and its
        // `company_id` overwrites the expense's. No truthiness
        // filter applies to Company in TypeScript.
        company_id: owner.draft.company_id.clone(),
        // The draft row has no branch/department columns, so the
        // expense's survive the spread.
        branch_id: scope_selector(&owner.expense.branch_id),
        department_id: scope_selector(&owner.expense.department_id),
        // TypeScript reads `result.draft.version`, not the merged
        // row's version.
        version: owner.draft.version,
        editable: expense_payment_editable(operation),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn owner(
        expense_company: &str,
        expense_branch: Option<&str>,
        expense_department: Option<&str>,
        expense_version: i64,
        draft_company: &str,
        draft_version: i64,
    ) -> ExpensePaymentOwnerFacts {
        ExpensePaymentOwnerFacts {
            expense: ExpensePaymentExpenseFacts {
                company_id: expense_company.into(),
                branch_id: expense_branch.map(str::to_owned),
                department_id: expense_department.map(str::to_owned),
                version: expense_version,
            },
            draft: ExpensePaymentDraftFacts {
                company_id: draft_company.into(),
                version: draft_version,
            },
        }
    }

    fn actor(permissions: &[&str]) -> ExpensePaymentActor {
        ExpensePaymentActor {
            user_id: "payer-1".into(),
            company_id: "company".into(),
            assignment_id: "assignment-1".into(),
            role: "treasury".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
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
    fn only_expense_payment_routes_here() {
        assert_eq!(
            target_kind("expense_payment"),
            Some(ExpensePaymentTargetKind::ExpensePayment)
        );
        assert_eq!(
            ExpensePaymentTargetKind::ExpensePayment.target_type(),
            "expense_payment"
        );
        // The sibling claim branch directly above must fall through.
        assert_eq!(target_kind("expense_claim"), None);
        assert_eq!(target_kind("payment_slip"), None);
        assert_eq!(target_kind("invoice_payment"), None);
    }

    #[test]
    fn editable_selects_every_non_read_operation() {
        // TypeScript passes `operation !== "read"` as the guard's
        // `editable` flag and as the scope's `editable`; only
        // non-read operations take the owner Treasury gate.
        assert!(!expense_payment_editable(Operation::Read));
        for operation in [
            Operation::Write,
            Operation::Bind,
            Operation::Publish,
            Operation::Withdraw,
            Operation::Revoke,
            Operation::RevokeHistory,
        ] {
            assert!(expense_payment_editable(operation));
        }
    }

    #[test]
    fn actor_expense_read_bind_matches_typescript() {
        assert!(actor(&["expense.read"]).can_account_expenses());
        assert!(!actor(&["expense.pay"]).can_account_expenses());
        assert!(!actor(&[]).can_account_expenses());
    }

    #[test]
    fn merged_scope_takes_company_and_version_from_draft_branch_from_expense() {
        // `{...expense, ...draft}`: draft company/version win;
        // branch/department only exist on the expense row.
        let scope = expense_payment_scope(
            Operation::Read,
            &owner(
                "expense-company",
                Some("branch-1"),
                Some("dept-1"),
                9,
                "draft-company",
                2,
            ),
        );
        assert_eq!(scope.company_id, "draft-company");
        assert_eq!(scope.branch_id, Some("branch-1".into()));
        assert_eq!(scope.department_id, Some("dept-1".into()));
        assert_eq!(scope.version, 2);
        assert!(!scope.editable);
    }

    #[test]
    fn bind_scope_is_editable_and_still_uses_draft_version() {
        let scope = expense_payment_scope(
            Operation::Bind,
            &owner("c", None, Some("dept-1"), 9, "c", 3),
        );
        assert!(scope.editable);
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.department_id, Some("dept-1".into()));
        assert_eq!(scope.version, 3);
        let published =
            expense_payment_scope(Operation::Publish, &owner("c", Some("b"), None, 9, "c", 3));
        assert!(published.editable);
    }

    #[test]
    fn empty_selectors_project_to_none_but_company_is_kept_verbatim() {
        // Branch/Department use TypeScript truthiness in the branch;
        // Company is `String(row.company_id)` with no filter.
        let scope =
            expense_payment_scope(Operation::Read, &owner("c", Some(""), Some(""), 1, "", 1));
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.department_id, None);
        assert_eq!(scope.company_id, "");
    }

    #[test]
    fn draft_version_is_carried_exactly() {
        // Every landed internal scope carries the exact bigint; the
        // JavaScript `Number(result.draft.version)` rounding above
        // 2^53-1 is deliberately not reproduced (see oracle test).
        let scope =
            expense_payment_scope(Operation::Read, &owner("c", None, None, 1, "c", i64::MAX));
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn expense_payment_branch_matches_typescript_dispatcher() {
        // Oracle over the full TS dispatcher: the stub
        // `expensePayment` records the `editable` flag it was handed
        // and either returns the `{expense, draft}` pair or throws
        // the exact owner denial, so each case proves the editable
        // selection, the merged-row resolution (draft company and
        // draft version win; branch/department from expense), and
        // the unchanged propagation of owner codes/messages.
        // Versions stay within the JS safe-integer range: the Rust
        // scope carries the exact bigint, so >2^53-1 rounding cases
        // are covered by `draft_version_is_carried_exactly` instead.
        let cases = json!([
            {"purpose":"payment_slip","kind":"action","operation":"read","expense":{"company_id":"expense-co","branch_id":"b1","department_id":"d1","version":9},"draft":{"company_id":"draft-co","version":2},"error":null},
            {"purpose":"payment_slip","kind":"action","operation":"bind","expense":{"company_id":"c","branch_id":null,"department_id":"d1","version":9},"draft":{"company_id":"c","version":6},"error":null},
            {"purpose":"payment_slip","kind":"action","operation":"read","expense":{"company_id":"c","branch_id":"","department_id":"","version":1},"draft":{"company_id":"c","version":1},"error":null},
            {"purpose":"payment_slip","kind":"action","operation":"read","expense":null,"draft":null,"error":{"status":404,"code":"PAYMENT_DRAFT_NOT_FOUND","message":"Payment evidence not found in this company."}},
            {"purpose":"payment_slip","kind":"action","operation":"read","expense":null,"draft":null,"error":{"status":404,"code":"EXPENSE_NOT_FOUND","message":"Expense claim not found in your workspace."}},
            {"purpose":"payment_slip","kind":"action","operation":"bind","expense":null,"draft":null,"error":{"status":403,"code":"TREASURY_REQUIRED","message":"An independent Treasury operator must prepare this payment."}}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});let seen=null;const db={readCurrentAssignment:async()=>({permissions:'[]',modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,expensePayment:async(_a,_id,editable)=>{seen=editable;if(c.error)throw Object.assign(new Error(c.error.message),c.error);return {expense:c.expense,draft:c.draft}}};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'treasury',permissions:[],modules:[],branchId:'branch',departmentId:'dept'};try{const policy=api.attachmentPolicy('expense_payment',c.purpose,c.kind);out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'draft-1',c.operation),editable:seen})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message},editable:seen})}}process.stdout.write(JSON.stringify(out));"#;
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
        let actual: Vec<Value> = cases
            .as_array()
            .unwrap()
            .iter()
            .map(|case| {
                let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
                let editable = expense_payment_editable(operation);
                let expense = &case["expense"];
                let draft = &case["draft"];
                let error = &case["error"];
                if !error.is_null() {
                    return json!({"error":{"status":error["status"].as_i64().unwrap(),"code":error["code"].as_str().unwrap(),"message":error["message"].as_str().unwrap()},"editable":editable});
                }
                let facts = ExpensePaymentOwnerFacts {
                    expense: ExpensePaymentExpenseFacts {
                        company_id: expense["company_id"].as_str().unwrap().into(),
                        branch_id: expense["branch_id"].as_str().map(str::to_owned),
                        department_id: expense["department_id"].as_str().map(str::to_owned),
                        version: expense["version"].as_i64().unwrap(),
                    },
                    draft: ExpensePaymentDraftFacts {
                        company_id: draft["company_id"].as_str().unwrap().into(),
                        version: draft["version"].as_i64().unwrap(),
                    },
                };
                let scope = expense_payment_scope(operation, &facts);
                json!({"scope":{"companyId":scope.company_id,"branchId":scope.branch_id,"departmentId":scope.department_id,"version":scope.version as f64,"editable":scope.editable},"editable":editable})
            })
            .collect();
        assert_eq!(actual, expected);
    }
}
