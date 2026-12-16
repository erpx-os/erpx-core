//! Pure Files policy for the social-draft attachment target.
//!
//! Rust port of the `social_draft` branch in the TypeScript dispatcher
//! `application/attachments/policy.ts` (position: after `staff_task`,
//! before the brand trio; the four internal delegations ahead of it —
//! portal-collaboration, sensitive, finance-operations,
//! remaining-operational — return `null` for this target, and the
//! portal-collaboration `social_post` target is a different target
//! type that must never route here). The branch delegates the whole
//! access decision to the Collaboration owner
//! (`socialUploadOwner(actor, id, operation !== "read")`) and only
//! projects the returned draft row onto the Files scope. This layer
//! therefore contains no permission, module, author or visibility
//! denial of its own: owner denials arrive unchanged through the
//! application port (see `crate::application::social_draft_policy`)
//! and keep their exact codes/messages. The only pure decisions here
//! are the target routing, the `editable` selection
//! (`operation !== "read"`), the work-read purpose mapping the owner
//! re-check applies, and the scope projection (branch/department echo
//! with TypeScript truthiness, exact version). No owner SQL lives in
//! this module.
//!
//! Registered Files policy entry (domain `attachments/policy.ts`):
//! `add("social_draft", ["post_image"], ["record"], { mediaTypes:
//! images, classification: "internal" })` — policy version 1, default
//! maxFiles 10, default maxBytes `ATTACHMENT_MAX_BYTES`, requiredCount
//! 0, no retention policy, not a publication, no portal upload. The
//! branch itself is purpose-independent: the caller has already
//! validated the registered entry, and legacy purpose spellings
//! (`post_image` / `post-image` -> `post_image`, component `record`,
//! bind immediately) are mapped by
//! `domain/attachments/legacy-policy.ts`, not here.
//!
//! The actor facts are the caller's current selected work context,
//! supplied by composition from the retained assignment after the
//! current-actor freshness recheck. They are never request claims.

/// Attachment operation, mirroring the TypeScript `AttachmentOperation`
/// union. Every non-`read` operation passes `editable = true` to the
/// owner upload guard, exactly as the TypeScript branch does.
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
/// branch (TypeScript never enters this branch for it). In
/// particular `social_post` — the portal-collaboration target — is
/// not handled here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SocialDraftTargetKind {
    SocialDraft,
}

impl SocialDraftTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        "social_draft"
    }
}

/// Pure target routing for the social-draft branch.
pub fn target_kind(target_type: &str) -> Option<SocialDraftTargetKind> {
    match target_type {
        "social_draft" => Some(SocialDraftTargetKind::SocialDraft),
        _ => None,
    }
}

/// Current selected-work actor facts the owner upload guard binds.
/// `assignment_id` / `role` are the selected assignment (the
/// TypeScript `WorkContext` always carries them, so the owner's
/// selected-actor scope applies); `branch_id` / `department_id` are
/// the selected work scope. There is deliberately no permission list:
/// the TypeScript branch performs no `hasPermission` check — every
/// authority decision belongs to the Collaboration owner helpers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SocialDraftActor {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// The `editable` flag handed to the owner upload guard (TypeScript
/// `operation !== "read"`).
pub fn social_draft_editable(operation: Operation) -> bool {
    !operation.is_read()
}

/// Owner work-read purpose for the second-stage re-check (TypeScript
/// `requireWorkSocialDraftRead`): reads settle at `history`; edits of
/// a comment draft settle existing work (`settle-existing`); every
/// other edit is new work (`new-work`). Composition evaluates the
/// comment-parent fact from its own `work_social_draft_target`
/// re-read and must not widen it.
pub fn social_draft_read_purpose(editable: bool, has_comment_parent: bool) -> &'static str {
    if !editable {
        "history"
    } else if has_comment_parent {
        "settle-existing"
    } else {
        "new-work"
    }
}

/// Owner target row projected to the facts the branch reads
/// (TypeScript `socialUploadOwner` result draft row): the
/// visibility-proven Company/Branch/Department and version. The port
/// returns this row only after the full owner decision held (draft
/// state, author/edit guards, readable post, published comment, and
/// the work-social authority re-check); every owner denial is an
/// `Err` from the port instead, so there is no missing-row case in
/// this layer. Exact owner denials, for the composition contract:
/// 404 `DRAFT_NOT_FOUND` ("Draft unavailable." / "Upload draft
/// unavailable."), 404 `POST_NOT_FOUND` ("This post is unavailable."),
/// 403 `POST_AUTHOR_REQUIRED`, 409 `POST_CHANGED`, 403 `DRAFT_LOCKED`
/// (comment and plain variants), 404 `COMMENT_UNAVAILABLE`, and 403
/// `WORK_SOCIAL_AUTHORITY_CHANGED` from the re-check's current-actor
/// fence, plus the commercial/PMS purchase denials it raises.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SocialDraftFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`). Branch/Department echo the row exactly,
/// with TypeScript truthiness: an empty string projects to `None`,
/// as `row.branch_id ? String(row.branch_id) : null` does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SocialDraftScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

fn scope_selector(value: &Option<String>) -> Option<String> {
    value.clone().filter(|selector| !selector.is_empty())
}

/// Social-draft branch scope projection. Infallible by construction:
/// the owner port has already proven the draft state, author/edit
/// guards, post readability, published-comment state and the
/// work-social authority re-check before returning a row; its
/// denials propagate unchanged through the port and never reach here.
pub fn social_draft_scope(operation: Operation, row: &SocialDraftFacts) -> SocialDraftScope {
    SocialDraftScope {
        company_id: row.company_id.clone(),
        branch_id: scope_selector(&row.branch_id),
        department_id: scope_selector(&row.department_id),
        version: row.version,
        editable: social_draft_editable(operation),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn facts(branch: Option<&str>, department: Option<&str>, version: i64) -> SocialDraftFacts {
        SocialDraftFacts {
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            department_id: department.map(str::to_owned),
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
    fn only_social_draft_routes_here() {
        assert_eq!(
            target_kind("social_draft"),
            Some(SocialDraftTargetKind::SocialDraft)
        );
        assert_eq!(
            SocialDraftTargetKind::SocialDraft.target_type(),
            "social_draft"
        );
        // The portal-collaboration social targets are different
        // families and must fall through, never widen here.
        assert_eq!(target_kind("social_post"), None);
        assert_eq!(target_kind("post_image"), None);
        assert_eq!(target_kind("staff_task"), None);
    }

    #[test]
    fn editable_selects_every_non_read_operation() {
        // TypeScript passes `operation !== "read"` as the guard's
        // `edit` flag and as the scope's `editable`.
        assert!(!social_draft_editable(Operation::Read));
        for operation in [
            Operation::Write,
            Operation::Bind,
            Operation::Publish,
            Operation::Withdraw,
            Operation::Revoke,
            Operation::RevokeHistory,
        ] {
            assert!(social_draft_editable(operation));
        }
    }

    #[test]
    fn read_purpose_maps_exactly_like_the_owner_recheck() {
        // Reads are history-scoped whether or not the draft hangs off
        // a comment parent.
        assert_eq!(social_draft_read_purpose(false, false), "history");
        assert_eq!(social_draft_read_purpose(false, true), "history");
        // Edits decide by the draft's comment parent only.
        assert_eq!(social_draft_read_purpose(true, true), "settle-existing");
        assert_eq!(social_draft_read_purpose(true, false), "new-work");
    }

    #[test]
    fn read_scope_echoes_row_and_is_not_editable() {
        let scope =
            social_draft_scope(Operation::Read, &facts(Some("branch-1"), Some("dept-1"), 4));
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id, Some("branch-1".into()));
        assert_eq!(scope.department_id, Some("dept-1".into()));
        assert_eq!(scope.version, 4);
        assert!(!scope.editable);
    }

    #[test]
    fn write_scope_is_editable_and_echoes_selectors() {
        let scope = social_draft_scope(Operation::Bind, &facts(None, Some("dept-1"), 6));
        assert!(scope.editable);
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.department_id, Some("dept-1".into()));
        let published = social_draft_scope(Operation::Publish, &facts(Some("b"), None, 6));
        assert!(published.editable);
    }

    #[test]
    fn empty_selectors_project_to_none_like_typescript_truthiness() {
        let scope = social_draft_scope(Operation::Read, &facts(Some(""), Some(""), 1));
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.department_id, None);
    }

    #[test]
    fn version_is_carried_exactly() {
        // Every landed internal scope carries the exact bigint; the
        // JavaScript `Number(row.version)` rounding above 2^53-1 is
        // deliberately not reproduced (see the oracle test).
        let scope = social_draft_scope(Operation::Read, &facts(None, None, i64::MAX));
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn social_draft_branch_matches_typescript_dispatcher() {
        // Oracle over the full TS dispatcher: the stub
        // `socialUploadOwner` records the `editable` flag it was
        // handed and either returns the draft row or throws the exact
        // owner denial, so each case proves both the editable
        // selection and the unchanged propagation of owner
        // codes/messages. Versions stay within the JS safe-integer
        // range: the Rust scope carries the exact bigint, so >2^53-1
        // Number-rounding cases are covered by
        // `version_is_carried_exactly` instead.
        let cases = json!([
            {"purpose":"post_image","kind":"record","operation":"read","row":{"company_id":"c","branch_id":"b1","department_id":"d1","version":4},"error":null},
            {"purpose":"post_image","kind":"record","operation":"bind","row":{"company_id":"c","branch_id":null,"department_id":"d1","version":6},"error":null},
            {"purpose":"post_image","kind":"record","operation":"read","row":{"company_id":"c","branch_id":"","department_id":"","version":1},"error":null},
            {"purpose":"post_image","kind":"record","operation":"read","row":null,"error":{"status":404,"code":"DRAFT_NOT_FOUND","message":"Draft unavailable."}},
            {"purpose":"post_image","kind":"record","operation":"bind","row":null,"error":{"status":404,"code":"DRAFT_NOT_FOUND","message":"Upload draft unavailable."}},
            {"purpose":"post_image","kind":"record","operation":"bind","row":null,"error":{"status":403,"code":"DRAFT_LOCKED","message":"Only the author can edit an unpublished draft."}},
            {"purpose":"post_image","kind":"record","operation":"bind","row":null,"error":{"status":403,"code":"POST_AUTHOR_REQUIRED","message":"Only the author can attach images to this post edit."}},
            {"purpose":"post_image","kind":"record","operation":"bind","row":null,"error":{"status":409,"code":"POST_CHANGED","message":"This post changed. Reload it before attaching images."}},
            {"purpose":"post_image","kind":"record","operation":"write","row":null,"error":{"status":404,"code":"POST_NOT_FOUND","message":"This post is unavailable."}}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});let seen=null;const db={readCurrentAssignment:async()=>({permissions:'[]',modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,socialUploadOwner:async(_a,_id,editable)=>{seen=editable;if(c.error)throw Object.assign(new Error(c.error.message),c.error);return c.row}};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'employee',permissions:[],modules:[],branchId:'branch',departmentId:'dept'};try{const policy=api.attachmentPolicy('social_draft',c.purpose,c.kind);out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'draft-1',c.operation),editable:seen})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message},editable:seen})}}process.stdout.write(JSON.stringify(out));"#;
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
                let editable = social_draft_editable(operation);
                let value = &case["row"];
                let error = &case["error"];
                if !error.is_null() {
                    return json!({"error":{"status":error["status"].as_i64().unwrap(),"code":error["code"].as_str().unwrap(),"message":error["message"].as_str().unwrap()},"editable":editable});
                }
                let row = SocialDraftFacts {
                    company_id: value["company_id"].as_str().unwrap().into(),
                    branch_id: value["branch_id"].as_str().map(str::to_owned),
                    department_id: value["department_id"].as_str().map(str::to_owned),
                    version: value["version"].as_i64().unwrap(),
                };
                let scope = social_draft_scope(operation, &row);
                json!({"scope":{"companyId":scope.company_id,"branchId":scope.branch_id,"departmentId":scope.department_id,"version":scope.version as f64,"editable":scope.editable},"editable":editable})
            })
            .collect();
        assert_eq!(actual, expected);
    }
}
