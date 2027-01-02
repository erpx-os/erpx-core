//! Queue policy and opening decisions. Infrastructure and current authority are
//! supplied by the caller's retained owner ports, never inferred from a DTO.
use super::field_exceptions::{text, trimmed};
use erpx_platform_shared_server::public::record_source_contract::SourceKind;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
fn invalid() -> BusinessError {
    BusinessError::invalid(
        "OPERATIONS_INPUT_INVALID",
        "Provide a valid Operations value.",
    )
}
pub fn positive(v: i64) -> Result<(), BusinessError> {
    if !(1..=9_007_199_254_740_991).contains(&v) {
        return Err(invalid());
    }
    Ok(())
}
pub fn identifier(v: &str) -> Result<(), BusinessError> {
    if v.is_empty() || v.chars().count() > 180 {
        return Err(invalid());
    }
    Ok(())
}
pub fn supported_source_kind(kind: SourceKind) -> bool {
    matches!(
        kind,
        SourceKind::CommerceOrder
            | SourceKind::SupportTicket
            | SourceKind::FieldServiceOrder
            | SourceKind::StaffTask
            | SourceKind::PosSale
            | SourceKind::PmsRecord
            | SourceKind::Asset
    )
}

/// Exception source kinds whose visibility is owned by another workspace
/// (the oracle's `visibleSourceRecord` re-proof), excluding `staff_task`
/// (Operations proves its own tasks) and `field_service_order` (the
/// field-native branch). Inbox composition binds an owner proof for
/// exactly these kinds before an exception row may resolve.
pub const EXCEPTION_OWNER_SOURCE_KINDS: &[SourceKind] = &[
    SourceKind::CommerceOrder,
    SourceKind::SupportTicket,
    SourceKind::PosSale,
    SourceKind::PmsRecord,
    SourceKind::Asset,
];
pub fn exception_owner_source_kind(kind: SourceKind) -> bool {
    EXCEPTION_OWNER_SOURCE_KINDS.contains(&kind)
}

/// Native successor of the TypeScript `fieldOnlyPolicy`
/// (`domain/field-ownership.ts`): true only for a non-empty JSON array whose
/// every element is exactly `"field_service_order"`. Any other shape —
/// including a bare string, `null`, an empty array, or a mixed array — is
/// false. The TypeScript dispatch in `field-command-owner.ts` remains until
/// the lead rewires it to this owner predicate.
pub fn field_only_policy(kinds: &serde_json::Value) -> bool {
    let Some(items) = kinds.as_array() else {
        return false;
    };
    !items.is_empty()
        && items
            .iter()
            .all(|kind| kind.as_str() == Some("field_service_order"))
}

/// Create-path routing decision of the retained TS operations route:
/// a policy draft whose `sourceKinds` include `field_service_order`,
/// or an exception opening whose source kind is `field_service_order`,
/// belongs to the native Field branch. Updates route by stored record
/// instead (see the `field_*_is_native` owner reads). Unknown entities
/// and absent/misshaped inputs are generic.
pub fn field_create_is_native(
    entity: &str,
    source_kinds: Option<&serde_json::Value>,
    source_kind: Option<&str>,
) -> bool {
    match entity {
        "policy" => source_kinds.is_some_and(|kinds| {
            kinds
                .as_array()
                .is_some_and(|items| items.iter().any(|kind| kind.as_str() == Some("field_service_order")))
        }),
        "exception" => source_kind == Some("field_service_order"),
        _ => false,
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QueuePolicy {
    pub id: String,
    pub company_id: String,
    pub area: String,
    pub name: String,
    pub revision: i64,
    pub source_kinds_json: String,
    pub target_minutes: i64,
    pub status: String,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}
#[derive(Clone, Debug)]
pub struct DraftPolicy {
    pub area: String,
    pub name: String,
    pub target_minutes: i64,
    pub source_kinds: Vec<String>,
}
impl DraftPolicy {
    pub fn validate(&self) -> Result<(), BusinessError> {
        self.validate_native()?;
        if self.source_kinds.iter().any(|v| v != "field_service_order") {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "OPERATIONS_NATIVE_SOURCE_UNSUPPORTED",
                "This policy requires its other native owner capabilities.",
            ));
        }
        Ok(())
    }
    pub fn validate_native(&self) -> Result<(), BusinessError> {
        let area = trimmed(&self.area);
        let bytes = area.as_bytes();
        if area.chars().count() < 2
            || area.chars().count() > 40
            || !bytes[0].is_ascii_lowercase()
            || !bytes
                .iter()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
        {
            return Err(invalid());
        }
        text(&self.name, 3, 160)?;
        if !(1..=10080).contains(&self.target_minutes)
            || self.source_kinds.is_empty()
            || self.source_kinds.len() > 7
        {
            return Err(invalid());
        }
        if self
            .source_kinds
            .iter()
            .any(|v| !SourceKind::parse(v).is_ok_and(supported_source_kind))
        {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "OPERATIONS_NATIVE_SOURCE_UNSUPPORTED",
                "This policy requires its other native owner capabilities.",
            ));
        }
        Ok(())
    }
    pub fn draft(
        &self,
        id: &str,
        company: &str,
        user: &str,
        revision: i64,
        now: i64,
    ) -> Result<QueuePolicy, BusinessError> {
        self.validate()?;
        self.draft_native(id, company, user, revision, now)
    }
    pub fn draft_native(
        &self,
        id: &str,
        company: &str,
        user: &str,
        revision: i64,
        now: i64,
    ) -> Result<QueuePolicy, BusinessError> {
        self.validate_native()?;
        identifier(id)?;
        positive(revision)?;
        let mut kinds = self.source_kinds.clone();
        kinds.sort();
        kinds.dedup();
        Ok(QueuePolicy {
            id: id.into(),
            company_id: company.into(),
            area: trimmed(&self.area).into(),
            name: trimmed(&self.name).into(),
            revision,
            source_kinds_json: serde_json::to_string(&kinds).map_err(|_| invalid())?,
            target_minutes: self.target_minutes,
            status: "draft".into(),
            created_by: user.into(),
            reviewed_by: None,
            version: 1,
            created_at: now,
            updated_at: now,
        })
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PolicyAction {
    Publish,
    Reject,
    Retire,
}
impl PolicyAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Publish => "publish",
            Self::Reject => "reject",
            Self::Retire => "retire",
        }
    }
    pub fn status(self) -> &'static str {
        match self {
            Self::Publish => "published",
            Self::Reject => "rejected",
            Self::Retire => "retired",
        }
    }
}
pub fn review_policy(
    row: &QueuePolicy,
    action: PolicyAction,
    expected: i64,
    same_creator: bool,
    reason: &str,
) -> Result<i64, BusinessError> {
    positive(expected)?;
    text(reason, 3, 4000)?;
    if row.version != expected
        || row.status
            != if action == PolicyAction::Retire {
                "published"
            } else {
                "draft"
            }
        || action != PolicyAction::Retire && same_creator
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "CONFLICT",
            "Review the current policy and independent review authority.",
        ));
    }
    let v = expected.checked_add(1).ok_or_else(invalid)?;
    positive(v)?;
    Ok(v)
}
#[derive(Clone, Debug)]
pub struct OpenException {
    pub source_id: String,
    pub source_version: i64,
    pub policy_id: String,
    pub policy_version: i64,
    pub title: String,
    pub issue: String,
    pub priority: String,
    pub owner_id: String,
}
impl OpenException {
    pub fn validate(&self) -> Result<(), BusinessError> {
        identifier(&self.source_id)?;
        identifier(&self.policy_id)?;
        identifier(&self.owner_id)?;
        positive(self.source_version)?;
        positive(self.policy_version)?;
        text(&self.title, 3, 160)?;
        text(&self.issue, 3, 4000)?;
        if !matches!(self.priority.as_str(), "normal" | "high" | "critical") {
            return Err(invalid());
        }
        Ok(())
    }
    pub fn due_at(&self, policy: &QueuePolicy, now: i64) -> Result<i64, BusinessError> {
        self.due_at_for(policy, now, SourceKind::FieldServiceOrder)
    }
    pub fn due_at_for(
        &self,
        policy: &QueuePolicy,
        now: i64,
        source_kind: SourceKind,
    ) -> Result<i64, BusinessError> {
        self.validate()?;
        let kinds: Vec<String> =
            serde_json::from_str(&policy.source_kinds_json).map_err(|_| invalid())?;
        if policy.id != self.policy_id
            || policy.version != self.policy_version
            || policy.status != "published"
            || !kinds.iter().any(|v| v == source_kind.as_str())
        {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "OPERATIONS_POLICY_UNAVAILABLE",
                "Choose a published policy that permits this source kind.",
            ));
        }
        if !(1..=10080).contains(&policy.target_minutes) {
            return Err(invalid());
        }
        let due = now
            .checked_add(policy.target_minutes * 60000)
            .ok_or_else(invalid)?;
        if due.abs() > 9_007_199_254_740_991 {
            return Err(invalid());
        }
        Ok(due)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exception_owner_kinds_are_exactly_the_five_non_task_kinds() {
        let kinds: Vec<&str> = EXCEPTION_OWNER_SOURCE_KINDS
            .iter()
            .map(|kind| kind.as_str())
            .collect();
        assert_eq!(
            kinds,
            ["commerce_order", "support_ticket", "pos_sale", "pms_record", "asset"]
        );
        for kind in EXCEPTION_OWNER_SOURCE_KINDS.iter().copied() {
            assert!(exception_owner_source_kind(kind), "{}", kind.as_str());
            assert!(supported_source_kind(kind), "{}", kind.as_str());
        }
        for other in [
            SourceKind::StaffTask,
            SourceKind::FieldServiceOrder,
            SourceKind::MaintenancePlan,
            SourceKind::MaintenanceWork,
        ] {
            assert!(!exception_owner_source_kind(other), "{}", other.as_str());
        }
    }

    #[test]
    fn field_only_policy_matches_the_retained_typescript_oracle() {
        // Vectors mirror operations-services.test.ts fieldOnlyPolicy cases.
        for kinds in [
            serde_json::json!(["field_service_order"]),
            serde_json::json!(["field_service_order", "field_service_order"]),
        ] {
            assert!(field_only_policy(&kinds), "{}", kinds);
        }
        for kinds in [
            serde_json::json!([]),
            serde_json::json!(["support_ticket"]),
            serde_json::json!(["field_service_order", "support_ticket"]),
            serde_json::json!(["asset", "field_service_order"]),
            serde_json::Value::Null,
            serde_json::json!("field_service_order"),
            serde_json::json!([1]),
            serde_json::json!([null]),
        ] {
            assert!(!field_only_policy(&kinds), "{}", kinds);
        }
    }
}
