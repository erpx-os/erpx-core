//! Pure Front catch-all facts for the POS legs (census G1, G17,
//! P18–P21 in `.scratch/dev/lanes/r18-front/REPORT.md` §S3).
//!
//! No IO and no work-projection types: the ingress owns branch routing
//! and actor resolution; composition (lead S0) adapts
//! `FrontActorFacts` to [`PosActor`] and calls the application
//! executors. This module pins the two owner-side contracts the TS
//! native client (`native-pos-cash.ts`) enforced around its HTTP hop:
//! the closed front-native operation set, and the echoed work-context
//! shape compared after every native command.
use crate::domain::commands::PosActor;
use serde_json::Value;

/// Front-native command set, copied verbatim from the ingress owner
/// (`NATIVE_POS_COMMANDS` in work-projection
/// `domain/front_catchall.rs`, itself from TS
/// `modules/pos/ui/src/adapters/server/native-pos-cash.ts`). The POS
/// crate must not depend on work-projection, so the list is pinned
/// here and covered by a test asserting every entry parses as a
/// [`crate::domain::commands::PosOperation`]; lead S0 additionally
/// pins this list against the ingress constant. `cash.create` is not
/// a `PosOperation`: the route's native-required exception routes it
/// to the cash executor instead.
pub const FRONT_NATIVE_COMMANDS: [&str; 52] = [
    "connection.create",
    "connection.refresh",
    "payment.retry",
    "payment.cancel",
    "kitchen.send",
    "kitchen.start",
    "kitchen.ready",
    "kitchen.deliver",
    "kitchen.cancel",
    "shift.open",
    "shift.close",
    "shift.review",
    "cash.approve",
    "sale.create",
    "sale.add",
    "sale.update_line",
    "sale.customer",
    "sale.guests",
    "sale.move_table",
    "sale.remove",
    "sale.discount",
    "sale.merge",
    "sale.split",
    "payment.create",
    "payment.verify_transfer",
    "payment.cancel_transfer",
    "sale.complete",
    "sale.hold",
    "sale.resume",
    "sale.cancel",
    "sale.approve_discount",
    "refund.request",
    "refund.approve",
    "refund.reject",
    "settings.operations",
    "settings.schedules",
    "settings.service_policy",
    "accounting.approve",
    "table.create",
    "settings.save",
    "accounting.prepare",
    "register.save",
    "catalog.save",
    "settlement.refresh",
    "settlement.map_external",
    "settlement.match",
    "exception.attach_provider",
    "exception.retry",
    "sale.charge_to_room",
    "room_charge_reversal.request",
    "room_charge_reversal.approve_pos",
    "room_charge_reversal.reject_pos",
];

/// Route `nativeRequired` for command operations: the closed set
/// above. `cash.create` is the separate route exception and never
/// reaches the command executor.
pub fn front_native_command(operation: &str) -> bool {
    FRONT_NATIVE_COMMANDS.contains(&operation)
}

/// Exact key set of the native response context (`context()` in
/// `native-pos-cash.ts:377-384`). Any other shape is a malformed
/// owner response, judged before field comparison.
pub const FRONT_CONTEXT_KEYS: [&str; 15] = [
    "userId",
    "holdingId",
    "companyId",
    "branchId",
    "departmentId",
    "branchSlug",
    "departmentSlug",
    "assignmentId",
    "assignmentVersion",
    "revision",
    "role",
    "assignmentScopeKind",
    "modules",
    "permissions",
    "expiresAt",
];

/// Work-context snapshot the TS client compared against its actor
/// after every native POS command (`context()` equality, set-wise
/// for `modules`/`permissions`). Composition builds the expected
/// side from the verified Front session and the actual side from
/// the minted [`PosActor`] selection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontPosContext {
    pub user_id: String,
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub assignment_id: String,
    pub assignment_version: i64,
    pub revision: i64,
    pub role: String,
    pub assignment_scope_kind: String,
    pub modules: Vec<String>,
    pub permissions: Vec<String>,
    pub expires_at: i64,
}

/// True when `value` is an object with exactly the echoed context
/// keys (TS `exact(value, [...])`). Shape failure is judged before
/// any field comparison, as in the TS client.
pub fn front_context_keys_exact(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    object.len() == FRONT_CONTEXT_KEYS.len()
        && FRONT_CONTEXT_KEYS
            .iter()
            .all(|key| object.contains_key(*key))
}

fn same_set(left: &[String], right: &[String]) -> bool {
    let mut a: Vec<&str> = left.iter().map(String::as_str).collect();
    let mut b: Vec<&str> = right.iter().map(String::as_str).collect();
    a.sort_unstable();
    b.sort_unstable();
    a.dedup();
    b.dedup();
    a == b
}

/// TS `texts(value)`: at most 256 strings of at most 256 UTF-8 bytes.
fn texts(value: &Value) -> Option<Vec<String>> {
    let items = value.as_array()?;
    if items.len() > 256 {
        return None;
    }
    items
        .iter()
        .map(|item| {
            let text = item.as_str()?;
            if text.chars().count() > 256 {
                return None;
            }
            Some(text.to_owned())
        })
        .collect()
}

fn nullable_string(value: &Value) -> Option<Option<String>> {
    match value {
        Value::Null => Some(None),
        Value::String(text) => Some(Some(text.clone())),
        _ => None,
    }
}

/// Typed parse of an echoed context value. Returns `None` on any
/// field type mismatch (including the TS `texts` bounds); key-set
/// exactness is judged separately by [`front_context_keys_exact`],
/// mirroring the TS client's invalid-vs-changed split.
pub fn parse_front_pos_context(value: &Value) -> Option<FrontPosContext> {
    let object = value.as_object()?;
    let text = |name: &str| object.get(name)?.as_str().map(str::to_owned);
    let integer = |name: &str| object.get(name)?.as_i64();
    Some(FrontPosContext {
        user_id: text("userId")?,
        holding_id: text("holdingId")?,
        company_id: text("companyId")?,
        branch_id: nullable_string(object.get("branchId")?)?,
        department_id: nullable_string(object.get("departmentId")?)?,
        branch_slug: nullable_string(object.get("branchSlug")?)?,
        department_slug: nullable_string(object.get("departmentSlug")?)?,
        assignment_id: text("assignmentId")?,
        assignment_version: integer("assignmentVersion")?,
        revision: integer("revision")?,
        role: text("role")?,
        assignment_scope_kind: text("assignmentScopeKind")?,
        modules: texts(object.get("modules")?)?,
        permissions: texts(object.get("permissions")?)?,
        expires_at: integer("expiresAt")?,
    })
}

impl FrontPosContext {
    /// TS `context()` field equality: every scalar equal, `modules`
    /// and `permissions` equal as sets. `expires_at` equality is not
    /// required by the TS client (shape `>= 1` only); callers judge
    /// that separately, so it is excluded here.
    pub fn matches_echo(&self, other: &Self) -> bool {
        self.user_id == other.user_id
            && self.holding_id == other.holding_id
            && self.company_id == other.company_id
            && self.branch_id == other.branch_id
            && self.department_id == other.department_id
            && self.branch_slug == other.branch_slug
            && self.department_slug == other.department_slug
            && self.assignment_id == other.assignment_id
            && self.assignment_version == other.assignment_version
            && self.revision == other.revision
            && self.role == other.role
            && self.assignment_scope_kind == other.assignment_scope_kind
            && same_set(&self.modules, &other.modules)
            && same_set(&self.permissions, &other.permissions)
    }
}

/// Snapshot from the minted owner actor plus the selection facts
/// [`PosActor`] does not carry. Composition supplies `role`,
/// `assignment_version`, `revision`, the scope kind
/// (`holding|branch|department`) and the workspace slugs from the
/// same verified selection that minted the actor.
pub fn front_pos_context_from_actor(
    actor: &PosActor,
    role: &str,
    assignment_version: i64,
    revision: i64,
    scope_kind: &str,
    branch_slug: Option<String>,
    department_slug: Option<String>,
) -> FrontPosContext {
    FrontPosContext {
        user_id: actor.user_id.as_str().to_owned(),
        holding_id: actor.holding_id.as_str().to_owned(),
        company_id: actor.company_id.as_str().to_owned(),
        branch_id: actor
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: actor
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        branch_slug,
        department_slug,
        assignment_id: actor.assignment_id.as_str().to_owned(),
        assignment_version,
        revision,
        role: role.to_owned(),
        assignment_scope_kind: scope_kind.to_owned(),
        modules: actor.modules.clone(),
        permissions: actor.permissions.clone(),
        expires_at: actor.expires_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::commands::{PosActor, PosOperation};
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, HoldingId, RecordId, UserId,
    };
    use serde_json::json;

    fn sample() -> FrontPosContext {
        FrontPosContext {
            user_id: "user-1".into(),
            holding_id: "h001".into(),
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            branch_slug: Some("branch".into()),
            department_slug: None,
            assignment_id: "assign-1".into(),
            assignment_version: 3,
            revision: 7,
            role: "cashier".into(),
            assignment_scope_kind: "branch".into(),
            modules: vec!["pos".into()],
            permissions: vec!["pos.sell".into(), "pos.read".into()],
            expires_at: 1_800_000_060_000,
        }
    }

    fn sample_value() -> Value {
        json!({
            "userId": "user-1",
            "holdingId": "h001",
            "companyId": "company-1",
            "branchId": "branch-1",
            "departmentId": null,
            "branchSlug": "branch",
            "departmentSlug": null,
            "assignmentId": "assign-1",
            "assignmentVersion": 3,
            "revision": 7,
            "role": "cashier",
            "assignmentScopeKind": "branch",
            "modules": ["pos"],
            "permissions": ["pos.sell", "pos.read"],
            "expiresAt": 1_800_000_060_000_i64,
        })
    }

    #[test]
    fn native_set_is_closed_and_parseable() {
        assert_eq!(FRONT_NATIVE_COMMANDS.len(), 52);
        for operation in FRONT_NATIVE_COMMANDS {
            assert!(
                PosOperation::parse(operation).is_some(),
                "front-native op must parse as PosOperation: {operation}"
            );
            assert!(front_native_command(operation));
        }
        // Front-surface exclusions stay out of the native command path:
        // cash.create is routed separately, customer.create takes the
        // POS writer path, and the PMS decisions take the reversal
        // workflow path.
        for operation in [
            "cash.create",
            "customer.create",
            "room_charge_reversal.approve_pms",
            "room_charge_reversal.reject_pms",
            "sale.reverse_room_charge",
            "catalog.image",
            "settings.bootstrap",
        ] {
            assert!(!front_native_command(operation), "{operation}");
        }
    }

    #[test]
    fn context_keys_and_parse_round_trip() {
        let value = sample_value();
        assert!(front_context_keys_exact(&value));
        assert_eq!(parse_front_pos_context(&value), Some(sample()));

        let mut missing = sample_value();
        missing.as_object_mut().unwrap().remove("role");
        assert!(!front_context_keys_exact(&missing));

        let mut extra = sample_value();
        extra
            .as_object_mut()
            .unwrap()
            .insert("extra".into(), json!(1));
        assert!(!front_context_keys_exact(&extra));

        let mut wrong_type = sample_value();
        wrong_type["revision"] = json!("7");
        assert!(front_context_keys_exact(&wrong_type));
        assert_eq!(parse_front_pos_context(&wrong_type), None);
    }

    #[test]
    fn echo_matches_setwise_and_excludes_expiry() {
        let expected = sample();
        let mut reordered = sample();
        reordered.permissions = vec!["pos.read".into(), "pos.sell".into(), "pos.sell".into()];
        reordered.expires_at = 42;
        assert!(expected.matches_echo(&reordered));

        let mut changed = sample();
        changed.role = "manager".into();
        assert!(!expected.matches_echo(&changed));

        let mut changed = sample();
        changed.branch_slug = None;
        assert!(!expected.matches_echo(&changed));
    }

    #[test]
    fn context_from_actor_carries_owner_facts() {
        let actor = PosActor {
            user_id: UserId::new("user-1").unwrap(),
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: Some(RecordId::new("branch-1").unwrap()),
            department_id: None,
            assignment_id: AssignmentId::new("assign-1").unwrap(),
            permissions: vec!["pos.sell".into()],
            modules: vec!["pos".into()],
            expires_at: 1_800_000_060_000,
        };
        let context = front_pos_context_from_actor(
            &actor,
            "cashier",
            3,
            7,
            "branch",
            Some("branch".into()),
            None,
        );
        assert_eq!(context.user_id, "user-1");
        assert_eq!(context.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(context.permissions, ["pos.sell"]);
        assert_eq!(context.expires_at, 1_800_000_060_000);
    }
}
