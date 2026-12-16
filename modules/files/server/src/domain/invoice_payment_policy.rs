//! Pure Files policy for invoice-payment attachment targets.
//!
//! Rust port of the `invoice_payment` branch in the TypeScript
//! dispatcher `application/attachments/policy.ts`: the branch itself
//! performs no check of its own — it calls the thick Finance owner
//! outcome with `editable = operation !== "read"` and returns the
//! owner row's Company/version with Branch/Department always null.
//! All thick owner authority stays behind the application port (see
//! `crate::application::invoice_payment_policy`), mirroring the
//! TypeScript adapter (`invoicePaymentOwner(actor, id, editable)`):
//!
//! - native marker: `finance_rd_invoice_payment_native_marker`
//!   decides the runtime; a missing/non-boolean marker is
//!   `503 INVOICE_OWNER_UNAVAILABLE`, and a `field_service` source
//!   invoice is rejected through the native service path (never a
//!   success here). Those outcomes are the port's error channel.
//! - visibility: `getInvoice(actor, id)` (`finance.read` plus the
//!   finance document-history gate) throws `404 INVOICE_NOT_FOUND`
//!   for a missing/foreign invoice; propagated unchanged.
//! - kind: a non-`payable` invoice is
//!   `422 PAYABLE_REQUIRED` ("Payment slips belong to supplier
//!   bills."); propagated unchanged.
//! - editable gate (only when `editable`): the invoice must be
//!   `posted`/`partially_paid` and the workflow flow must be
//!   actionable, else `403 TREASURY_REQUIRED` with the flow blocker
//!   or its default message; propagated unchanged.
//!
//! The branch is purpose-independent (registered purpose
//! `payment_slip`, `action` kind; the legacy `bank_payment_slip`
//! alias resolves to `payment_slip` at the registry layer) and
//! performs no permission or Branch/Department selector check of
//! its own. This layer is transport- and persistence-independent
//! and owns no SQL.

/// Attachment operation, mirroring the TypeScript `AttachmentOperation`
/// union. Every non-`read` operation forwards `editable: true` to
/// the owner port and follows the TypeScript write branch.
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

/// The single invoice-payment target type the TypeScript branch
/// routes here. Any other target type is not handled here and the
/// caller falls through to the next branch (TypeScript returns
/// `null` from the internal policies and never enters this branch).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InvoicePaymentTargetKind {
    InvoicePayment,
}

impl InvoicePaymentTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        match self {
            Self::InvoicePayment => "invoice_payment",
        }
    }
}

/// Pure target routing for the invoice-payment branch. `target_type`
/// only: the legacy `bank_payment_slip` spelling is a purpose
/// alias resolved before this branch, never a target type.
pub fn target_kind(target_type: &str) -> Option<InvoicePaymentTargetKind> {
    match target_type {
        "invoice_payment" => Some(InvoicePaymentTargetKind::InvoicePayment),
        _ => None,
    }
}

/// Actor identity handed to the owner port (TypeScript
/// `invoicePaymentOwner(actor, id, editable)`). The branch itself
/// consults no actor facts; composition maps this minimal identity
/// (plus its retained assignment) onto the Finance owner actor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvoicePaymentActor {
    pub user_id: String,
    pub company_id: String,
}

/// Owner outcome projected to exactly the facts the branch consumes
/// (the TypeScript invoice row's `company_id`/`version`). A
/// missing/invisible invoice, a non-payable kind, or a failed
/// editable gate never reaches this type — the port surfaces the
/// owner's error instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvoicePaymentOwnerFacts {
    pub company_id: String,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`): the owner row's Company/version
/// verbatim, Branch/Department always null on this branch,
/// editable on every non-read operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvoicePaymentScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// The `editable` flag the owner port receives (TypeScript
/// `operation !== "read"`), forwarded verbatim into
/// `invoicePaymentOwner`.
pub fn invoice_payment_editable(operation: Operation) -> bool {
    !operation.is_read()
}

/// Invoice-payment branch decision: shape the owner outcome into
/// the Files scope. There is deliberately no branch-local denial —
/// every denial (marker, visibility, kind, editable gate) is the
/// owner port's error, propagated unchanged by the caller.
pub fn invoice_payment_scope(
    operation: Operation,
    owner: &InvoicePaymentOwnerFacts,
) -> InvoicePaymentScope {
    InvoicePaymentScope {
        company_id: owner.company_id.clone(),
        branch_id: None,
        department_id: None,
        version: owner.version,
        editable: invoice_payment_editable(operation),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn owner(version: i64) -> InvoicePaymentOwnerFacts {
        InvoicePaymentOwnerFacts {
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
    fn only_invoice_payment_routes_here() {
        assert_eq!(
            target_kind("invoice_payment"),
            Some(InvoicePaymentTargetKind::InvoicePayment)
        );
        assert_eq!(
            InvoicePaymentTargetKind::InvoicePayment.target_type(),
            "invoice_payment"
        );
        // The neighbouring payment family, the legacy purpose alias
        // (never a target type), and other owner-helper branches
        // fall through, never widen here.
        assert_eq!(target_kind("expense_payment"), None);
        assert_eq!(target_kind("bank_payment_slip"), None);
        assert_eq!(target_kind("expense_claim"), None);
        assert_eq!(target_kind("supplier_bill"), None);
    }

    #[test]
    fn editable_flag_is_every_non_read_operation() {
        assert!(!invoice_payment_editable(Operation::Read));
        for operation in [
            Operation::Write,
            Operation::Bind,
            Operation::Publish,
            Operation::Withdraw,
            Operation::Revoke,
            Operation::RevokeHistory,
        ] {
            assert!(invoice_payment_editable(operation), "{operation:?}");
        }
    }

    #[test]
    fn scope_nulls_selectors_and_carries_exact_owner_version() {
        let read = invoice_payment_scope(Operation::Read, &owner(3));
        assert_eq!(read.company_id, "company");
        assert_eq!(read.branch_id, None);
        assert_eq!(read.department_id, None);
        assert_eq!(read.version, 3);
        assert!(!read.editable);
        for operation in [Operation::Write, Operation::Bind, Operation::Publish] {
            let scope = invoice_payment_scope(operation, &owner(7));
            assert!(scope.editable, "{operation:?}");
            assert_eq!(scope.version, 7);
            assert_eq!(scope.branch_id, None);
            assert_eq!(scope.department_id, None);
        }
    }

    #[test]
    fn version_is_carried_exactly() {
        // Every landed internal scope carries the exact bigint; the
        // JavaScript `Number(row.version)` rounding above 2^53-1 is
        // deliberately not reproduced (see the oracle test).
        let scope = invoice_payment_scope(Operation::Read, &owner(i64::MAX));
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn invoice_payment_branch_matches_typescript_target_scope() {
        // This oracle stubs assignment, the internal policies and
        // `invoicePaymentOwner` (the thick owner outcome: invoice
        // row fields, or an owner error it throws). The stub also
        // asserts the forwarded `editable` flag equals
        // `operation!=="read"`, proving the branch's one input. It
        // proves the inner target-scope branch only — marker,
        // visibility, kind and flow gates inside the owner are
        // stubbed away, exactly as the port contract separates
        // them. Versions stay within the JS safe-integer range: the
        // Rust scope carries the exact bigint, so >2^53-1 rounding
        // cases are covered by `version_is_carried_exactly` instead.
        let cases = json!([
            {"purpose":"payment_slip","operation":"read","owner":{"company_id":"c","version":3},"ownerError":null},
            {"purpose":"payment_slip","operation":"read","owner":{"company_id":"c","version":3},"ownerError":{"status":404,"code":"INVOICE_NOT_FOUND","message":"Invoice not found in this company."}},
            {"purpose":"payment_slip","operation":"write","owner":{"company_id":"c","version":7},"ownerError":{"status":422,"code":"PAYABLE_REQUIRED","message":"Payment slips belong to supplier bills."}},
            {"purpose":"payment_slip","operation":"bind","owner":{"company_id":"c","version":9},"ownerError":null},
            {"purpose":"payment_slip","operation":"publish","owner":null,"ownerError":{"status":403,"code":"TREASURY_REQUIRED","message":"The independent assigned Finance payer must attach payment evidence."}},
            {"purpose":"payment_slip","operation":"write","owner":null,"ownerError":{"status":503,"code":"INVOICE_OWNER_UNAVAILABLE","message":"The invoice owner could not be verified."}},
            {"purpose":"payment_slip","operation":"revoke-history","owner":{"company_id":"c","version":9007199254740991_i64},"ownerError":null}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});const db={readCurrentAssignment:async()=>({permissions:'[]',modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,invoicePaymentOwner:async(actor,id,editable)=>{if(editable===(c.operation==='read'))throw Object.assign(new Error('EDITABLE_FLAG_MISMATCH'),{status:599,code:'EDITABLE_FLAG_MISMATCH',message:'editable flag mismatch'});if(c.ownerError)throw Object.assign(new Error(c.ownerError.message),{status:c.ownerError.status,code:c.ownerError.code,message:c.ownerError.message});return c.owner;}};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'custom_test',permissions:[],modules:[],branchId:null,departmentId:null};try{const policy=api.attachmentPolicy('invoice_payment',c.purpose,'action');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'invoice-1',c.operation)})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message}})}}process.stdout.write(JSON.stringify(out));"#;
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
                // Simulate the application sequencing: the owner
                // port is called with editable=!read and either
                // returns the row or propagates its error unchanged.
                let owner_error = &case["ownerError"];
                if !owner_error.is_null() {
                    return json!({"error": {"status": owner_error["status"].as_i64().unwrap(), "code": owner_error["code"].as_str().unwrap(), "message": owner_error["message"].as_str().unwrap()}});
                }
                let row = &case["owner"];
                let owner = InvoicePaymentOwnerFacts {
                    company_id: row["company_id"].as_str().unwrap().into(),
                    version: row["version"].as_i64().unwrap(),
                };
                let scope = invoice_payment_scope(operation, &owner);
                json!({"scope":{"companyId":scope.company_id,"branchId":scope.branch_id,"departmentId":scope.department_id,"version":scope.version as f64,"editable":scope.editable}})
            })
            .collect();
        assert_eq!(actual, expected);
    }
}
