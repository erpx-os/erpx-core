//! Pure Files policy for messaging-room attachment targets.
//!
//! Rust port of the `messaging_room` branch in the TypeScript
//! dispatcher `application/attachments/policy.ts` (the first
//! main-dispatcher branch, after the four internal policies). The
//! branch itself performs **no** permission, module or scope check:
//! it delegates the whole access decision to the thick owner fn
//! `messagingRoom(actor, targetId)` (collaboration
//! `messaging-read`), whose adapter first runs the Messaging
//! purchase gate (`requireMessagingPurchase(..., 'history')`) and
//! then executes the registered plan `messaging_room_read`
//! (active-assignment plus direct/group member, channel team
//! member, or organization-node membership, binds
//! `[room_id, company_id, user_id x5]`); a missing or inaccessible
//! room is the owner's `404 CHAT_NOT_FOUND` ("This conversation is
//! unavailable."), never a null row. Files only projects the proven
//! row: `branchId`/`departmentId` are always `null`, `editable` is
//! every non-read operation, and the registered purpose
//! `message_attachment` (message) is validated upstream — the
//! branch is purpose-blind and permission-free. This layer is
//! transport- and persistence-independent: the caller fetches the
//! owner-proven facts through the application port (see
//! `crate::application::messaging_room_policy`), then applies
//! [`messaging_room_scope`]. No owner SQL lives here. The purchase
//! gate and the post-scope Messaging purchase witness stay
//! composition's responsibility.
//!
//! The version is carried as the exact `i64` bigint, following the
//! landed `quality_hold_policy` precedent; TypeScript's
//! `Number(row.version)` rounding above 2^53-1 is deliberately not
//! reproduced (see `version_is_carried_exactly`).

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

/// The single messaging-room target type the TypeScript branch
/// routes here. Any other target type is not handled here and the
/// caller falls through to the next branch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MessagingRoomTargetKind {
    MessagingRoom,
}

impl MessagingRoomTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        match self {
            Self::MessagingRoom => "messaging_room",
        }
    }
}

/// Pure target routing for the messaging-room branch.
pub fn target_kind(target_type: &str) -> Option<MessagingRoomTargetKind> {
    match target_type {
        "messaging_room" => Some(MessagingRoomTargetKind::MessagingRoom),
        _ => None,
    }
}

/// Current selected-work actor facts the owner access fn binds: the
/// room read binds `(company_id, user_id x5)` only — every other
/// check (current assignment, purchase) is the owner's. The full
/// retained actor stays composition's for the purchase gate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessagingRoomActor {
    pub user_id: String,
    pub company_id: String,
}

/// Owner-proven room row projected to the facts the branch reads
/// (TypeScript `messagingRoom` result: only `company_id` and
/// `version` are consumed). There is no missing-row outcome: the
/// owner fn throws its exact denial instead of returning null, so
/// every owner denial arrives as an `Err` from the port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessagingRoomFacts {
    pub company_id: String,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`) with the exact bigint version.
/// `branch_id` and `department_id` are always `None`: the
/// TypeScript branch returns them `null` unconditionally.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessagingRoomScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// Messaging-room branch projection: the owner-proven row carries
/// the scope verbatim; `editable` is every non-read operation. This
/// fn cannot deny — authorization is entirely the owner fn's, and
/// its denials propagate unchanged through the port.
pub fn messaging_room_scope(operation: Operation, row: &MessagingRoomFacts) -> MessagingRoomScope {
    MessagingRoomScope {
        company_id: row.company_id.clone(),
        branch_id: None,
        department_id: None,
        version: row.version,
        editable: !operation.is_read(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn facts(version: i64) -> MessagingRoomFacts {
        MessagingRoomFacts {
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
    fn only_messaging_room_routes_here() {
        assert_eq!(
            target_kind("messaging_room"),
            Some(MessagingRoomTargetKind::MessagingRoom)
        );
        assert_eq!(
            MessagingRoomTargetKind::MessagingRoom.target_type(),
            "messaging_room"
        );
        // The following branch and the portal-collaboration room
        // kinds must fall through, never widen here.
        assert_eq!(target_kind("legal_item"), None);
        assert_eq!(target_kind("support_incident"), None);
        assert_eq!(target_kind("social_post"), None);
        assert_eq!(target_kind("customer_access_binding"), None);
    }

    #[test]
    fn read_scope_has_no_branch_or_department_and_is_not_editable() {
        let scope = messaging_room_scope(Operation::Read, &facts(3));
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.department_id, None);
        assert_eq!(scope.version, 3);
        assert!(!scope.editable);
    }

    #[test]
    fn every_non_read_operation_is_editable() {
        for operation in [
            Operation::Write,
            Operation::Bind,
            Operation::Publish,
            Operation::Withdraw,
            Operation::Revoke,
            Operation::RevokeHistory,
        ] {
            assert!(
                messaging_room_scope(operation, &facts(1)).editable,
                "{operation:?}"
            );
        }
    }

    #[test]
    fn version_is_carried_exactly() {
        // Every landed internal scope carries the exact bigint; the
        // JavaScript `Number(row.version)` rounding above 2^53-1 is
        // deliberately not reproduced (see the oracle test).
        let scope = messaging_room_scope(Operation::Read, &facts(i64::MAX));
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn messaging_branch_matches_typescript_dispatcher() {
        // Oracle over the full TS dispatcher: the stub `messagingRoom`
        // is the thick owner fn — it records the actor/id it was
        // handed and either returns the proven row or throws the
        // exact owner denial, so each case proves the unchanged
        // inputs, the null branch/department projection, and the
        // unchanged propagation of owner codes/messages (the Rust
        // side models a denial as the port's passthrough `Err`).
        // Versions stay within the JS safe-integer range: the Rust
        // scope carries the exact bigint, so >2^53-1 Number-rounding
        // cases are covered by `version_is_carried_exactly` instead.
        let cases = json!([
            {"purpose":"message_attachment","operation":"read","branch":"b","department":"d","row":{"company_id":"c","version":3},"error":null},
            {"purpose":"message_attachment","operation":"bind","branch":null,"department":null,"row":{"company_id":"c","version":7},"error":null},
            {"purpose":"message_attachment","operation":"write","branch":null,"department":null,"row":{"company_id":"c","version":1},"error":null},
            {"purpose":"message_attachment","operation":"revoke-history","branch":null,"department":null,"row":{"company_id":"c","version":9007199254740991_i64},"error":null},
            {"purpose":"message_attachment","operation":"read","branch":null,"department":null,"row":null,"error":{"status":404,"code":"CHAT_NOT_FOUND","message":"This conversation is unavailable."}},
            {"purpose":"message_attachment","operation":"read","branch":null,"department":null,"row":null,"error":{"status":403,"code":"FEATURE_COMING_SOON","message":"Messages is not released for this Company."}}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});let seen=null;const db={readCurrentAssignment:async()=>({permissions:'[]',modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,messagingRoom:async(actor,id)=>{seen={userId:actor.userId,companyId:actor.companyId,id};if(c.error)throw Object.assign(new Error(c.error.message),c.error);return c.row}};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'custom_test',permissions:[],modules:[],branchId:c.branch,departmentId:c.department};try{const policy=api.attachmentPolicy('messaging_room',c.purpose,'message');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'room-1',c.operation),seen})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message},seen})}}process.stdout.write(JSON.stringify(out));"#;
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
            let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
            let seen = json!({"userId":"u","companyId":"c","id":"room-1"});
            let error = &case["error"];
            if !error.is_null() {
                return json!({"error":{"status":error["status"].as_i64().unwrap(),"code":error["code"].as_str().unwrap(),"message":error["message"].as_str().unwrap()},"seen":seen});
            }
            let value = &case["row"];
            let row = MessagingRoomFacts {
                company_id: value["company_id"].as_str().unwrap().into(),
                version: value["version"].as_i64().unwrap(),
            };
            let scope = messaging_room_scope(operation, &row);
            json!({"scope":{"companyId":scope.company_id,"branchId":scope.branch_id,"departmentId":scope.department_id,"version":scope.version as f64,"editable":scope.editable},"seen":seen})
        }).collect();
        assert_eq!(actual, expected);
    }
}
