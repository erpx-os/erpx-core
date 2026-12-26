//! Native Operations staff-settings commands.
//!
//! Pure validation and orchestration. Every owner statement stays behind
//! [`StaffSettingsStore`]; current Account/IAM authority behind
//! [`StaffSettingsAuthority`]. A missing authority or a cross-owner fact that
//! cannot be witnessed fails closed: this layer never falls back to a
//! TypeScript writer or to an unverified browser header.

use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::BusinessError;
use serde::Deserialize;
use std::{future::Future, pin::Pin};

pub type StaffSettingsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub const LEVEL_CREATE: &str = "staff.level.create";
pub const LEVEL_UPDATE: &str = "staff.level.update";
pub const LEVEL_ASSIGN: &str = "staff.level.assign";
pub const DEPARTMENT_HEAD: &str = "staff.department.head";

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}
fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(erpx_platform_shared_server::public::FailureKind::Conflict, code, message)
}

/// Authority facts attested by the caller's current Account/IAM unit, never by
/// a body field. `permissions` is the effective permission set of the selected
/// assignment; `expires_at` is the authorization expiry in milliseconds.
#[derive(Clone, Debug)]
pub struct StaffSettingsActor {
    pub user_id: String,
    pub assignment_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub expires_at: i64,
}

/// The request envelope handed to the authority port. Host and Holding slug
/// must agree with the registered target before any authority is minted.
#[derive(Clone, Debug)]
pub struct StaffSettingsRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub trait StaffSettingsAuthority: Send + Sync {
    fn authorize<'a>(
        &'a self,
        request: StaffSettingsRequest<'a>,
    ) -> StaffSettingsFuture<'a, StaffSettingsActor>;
}

/// All owner SQL and the shared command ledger. A single implementation owns
/// one serializable Holding unit: receipt, guard assertions, owner row and
/// audit/outbox commit or roll back together.
pub trait StaffSettingsStore: Send + Sync {
    fn replay<'a>(&'a self, key: &'a str) -> StaffSettingsFuture<'a, Option<StaffSettingsReceipt>>;

    fn save_level<'a>(
        &'a self,
        actor: &'a StaffSettingsActor,
        plan: SaveLevelPlan,
    ) -> StaffSettingsFuture<'a, StaffSettingsReceipt>;

    fn assign_level<'a>(
        &'a self,
        actor: &'a StaffSettingsActor,
        plan: AssignLevelPlan,
    ) -> StaffSettingsFuture<'a, StaffSettingsReceipt>;

    fn set_department_head<'a>(
        &'a self,
        actor: &'a StaffSettingsActor,
        plan: SetHeadPlan,
    ) -> StaffSettingsFuture<'a, StaffSettingsReceipt>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaffSettingsReceipt {
    pub operation: &'static str,
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveLevelInput {
    pub code: String,
    pub name: String,
    pub rank: i64,
    #[serde(default)]
    pub level_number: Option<i64>,
    #[serde(default = "yes")]
    pub active: bool,
    #[serde(default)]
    pub expected_version: i64,
}

fn yes() -> bool {
    true
}

impl SaveLevelInput {
    fn validate(&mut self) -> Result<(), BusinessError> {
        self.code = self.code.trim().to_uppercase();
        self.name = self.name.trim().to_owned();
        if self.code.is_empty()
            || self.code.chars().count() > 30
            || !self
                .code
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err(invalid("LEVEL_INPUT_INVALID", "Review the staff level code."));
        }
        if self.name.is_empty() || self.name.chars().count() > 100 {
            return Err(invalid("LEVEL_INPUT_INVALID", "Review the staff level name."));
        }
        if !(-10000..=10000).contains(&self.rank) {
            return Err(invalid("LEVEL_INPUT_INVALID", "Review the staff level rank."));
        }
        if self.level_number.is_some_and(|value| !(1..=6).contains(&value)) {
            return Err(invalid("LEVEL_INPUT_INVALID", "Review the staff level number."));
        }
        if self.expected_version < 0 {
            return Err(invalid("LEVEL_INPUT_INVALID", "Review the staff level version."));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssignLevelInput {
    pub level_id: String,
    pub expected_version: i64,
    pub reason: String,
}

impl AssignLevelInput {
    fn validate(&mut self) -> Result<(), BusinessError> {
        self.reason = self.reason.trim().to_owned();
        if self.level_id.is_empty()
            || self.level_id.chars().count() > 180
            || self.expected_version < 1
            || self.reason.chars().count() < 3
            || self.reason.chars().count() > 1000
        {
            return Err(invalid("LEVEL_ASSIGNMENT_INVALID", "Review the level assignment."));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HeadInput {
    pub person_id: String,
    pub expected_version: i64,
    pub reason: String,
}

impl HeadInput {
    fn validate(&mut self) -> Result<(), BusinessError> {
        self.reason = self.reason.trim().to_owned();
        if self.person_id.is_empty()
            || self.person_id.chars().count() > 180
            || self.expected_version < 0
            || self.reason.chars().count() < 3
            || self.reason.chars().count() > 1000
        {
            return Err(invalid("HEAD_INPUT_INVALID", "Review the department head change."));
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub enum StaffSettingsCommand {
    SaveLevel {
        id: Option<String>,
        input: SaveLevelInput,
    },
    AssignLevel {
        id: String,
        input: AssignLevelInput,
    },
    SetDepartmentHead {
        id: String,
        input: HeadInput,
    },
}

impl StaffSettingsCommand {
    pub fn operation(&self) -> &'static str {
        match self {
            Self::SaveLevel { id, .. } => {
                if id.is_some() {
                    "staff.level.update"
                } else {
                    "staff.level.create"
                }
            }
            Self::AssignLevel { .. } => "staff.level.assign",
            Self::SetDepartmentHead { .. } => "staff.department.head",
        }
    }

    fn record_id(&self, key: &str) -> String {
        match self {
            Self::SaveLevel { id: Some(id), .. } => id.clone(),
            Self::SaveLevel { id: None, .. } => format!("level-{key}"),
            Self::AssignLevel { id, .. } | Self::SetDepartmentHead { id, .. } => id.clone(),
        }
    }

    fn validate(&mut self) -> Result<(), BusinessError> {
        match self {
            Self::SaveLevel { input, .. } => input.validate(),
            Self::AssignLevel { input, .. } => input.validate(),
            Self::SetDepartmentHead { input, .. } => input.validate(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SaveLevelPlan {
    pub key: String,
    pub operation: &'static str,
    pub record_id: String,
    pub code: String,
    pub name: String,
    pub rank: i64,
    pub level_number: Option<i64>,
    pub active: bool,
    pub expected_version: i64,
}

#[derive(Clone, Debug)]
pub struct AssignLevelPlan {
    pub key: String,
    pub engagement_id: String,
    pub level_id: String,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct SetHeadPlan {
    pub key: String,
    pub department_id: String,
    pub person_id: String,
    pub expected_version: i64,
    pub reason: String,
}

pub struct StaffSettingsHandler {
    authority: std::sync::Arc<dyn StaffSettingsAuthority>,
    store: std::sync::Arc<dyn StaffSettingsStore>,
}

impl StaffSettingsHandler {
    pub fn new(
        authority: std::sync::Arc<dyn StaffSettingsAuthority>,
        store: std::sync::Arc<dyn StaffSettingsStore>,
    ) -> Self {
        Self { authority, store }
    }

    pub fn execute<'a>(
        &'a self,
        request: StaffSettingsRequest<'a>,
        key: &'a str,
        mut command: StaffSettingsCommand,
        now: i64,
    ) -> StaffSettingsFuture<'a, StaffSettingsReceipt> {
        Box::pin(async move {
            let key = erpx_platform_shared_server::public::CommandKey::new(key)
                .map_err(|_| invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key."))?;
            command.validate()?;
            let actor = self.authority.authorize(request).await?;
            if now >= actor.expires_at {
                return Err(conflict(
                    "WORK_CONTEXT_CHANGED",
                    "Your selected work context changed. Choose a current role again.",
                ));
            }
            // Retained `requireCompanyAuthority` default: organization.manage.
            if !actor.permissions.iter().any(|value| value == "organization.manage") {
                return Err(BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Forbidden,
                    "COMPANY_AUTHORITY_REQUIRED",
                    "A company-authorized HR administrator or owner is required.",
                ));
            }
            if let Some(receipt) = self.store.replay(key.as_str()).await? {
                if receipt.operation == command.operation()
                    && receipt.id == command.record_id(key.as_str())
                {
                    return Ok(receipt);
                }
                return Err(conflict(
                    "IDEMPOTENCY_CONFLICT",
                    "This command key belongs to a different request.",
                ));
            }
            match command {
                StaffSettingsCommand::SaveLevel { id, input } => {
                    let operation = if id.is_some() { LEVEL_UPDATE } else { LEVEL_CREATE };
                    let receipt = self
                        .store
                        .save_level(
                            &actor,
                            SaveLevelPlan {
                                key: key.as_str().to_owned(),
                                operation,
                                record_id: command_record_id(id, key.as_str()),
                                code: input.code,
                                name: input.name,
                                rank: input.rank,
                                level_number: input.level_number,
                                active: input.active,
                                expected_version: input.expected_version,
                            },
                        )
                        .await?;
                    debug_assert_eq!(receipt.operation, operation);
                    Ok(receipt)
                }
                StaffSettingsCommand::AssignLevel { id, input } => {
                    self.store
                        .assign_level(
                            &actor,
                            AssignLevelPlan {
                                key: key.as_str().to_owned(),
                                engagement_id: id,
                                level_id: input.level_id,
                                expected_version: input.expected_version,
                                reason: input.reason,
                            },
                        )
                        .await
                }
                StaffSettingsCommand::SetDepartmentHead { id, input } => {
                    self.store
                        .set_department_head(
                            &actor,
                            SetHeadPlan {
                                key: key.as_str().to_owned(),
                                department_id: id,
                                person_id: input.person_id,
                                expected_version: input.expected_version,
                                reason: input.reason,
                            },
                        )
                        .await
                }
            }
        })
    }
}

fn command_record_id(id: Option<String>, key: &str) -> String {
    id.unwrap_or_else(|| format!("level-{key}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn save_level_input_normalizes_like_the_retained_zod_schema() {
        let mut input: SaveLevelInput =
            serde_json::from_value(json!({"code":" l3 ","name":" Level 3 ","rank":3})).unwrap();
        input.validate().unwrap();
        assert_eq!(input.code, "L3");
        assert_eq!(input.name, "Level 3");
        assert_eq!(input.expected_version, 0);
        assert!(input.active);
        assert!(serde_json::from_value::<SaveLevelInput>(json!({"code":"bad code","name":"n","rank":1})).unwrap().validate().is_err());
    }

    #[derive(Clone)]
    struct ProbeAuthority {
        permissions: Vec<String>,
    }

    impl StaffSettingsAuthority for ProbeAuthority {
        fn authorize<'a>(
            &'a self,
            _: StaffSettingsRequest<'a>,
        ) -> StaffSettingsFuture<'a, StaffSettingsActor> {
            let permissions = self.permissions.clone();
            Box::pin(async move {
                Ok(StaffSettingsActor {
                    user_id: "u".into(),
                    assignment_id: "a".into(),
                    company_id: "c".into(),
                    branch_id: None,
                    department_id: None,
                    permissions,
                    expires_at: 9_000_000_000_000,
                })
            })
        }
    }

    struct ProbeStore {
        receipt: Option<StaffSettingsReceipt>,
        writes: std::sync::Arc<std::sync::Mutex<usize>>,
    }

    impl StaffSettingsStore for ProbeStore {
        fn replay<'a>(&'a self, _: &'a str) -> StaffSettingsFuture<'a, Option<StaffSettingsReceipt>> {
            let receipt = self.receipt.clone();
            Box::pin(async move { Ok(receipt) })
        }
        fn save_level<'a>(
            &'a self,
            _: &'a StaffSettingsActor,
            _: SaveLevelPlan,
        ) -> StaffSettingsFuture<'a, StaffSettingsReceipt> {
            let writes = self.writes.clone();
            Box::pin(async move {
                *writes.lock().unwrap() += 1;
                Ok(StaffSettingsReceipt {
                    operation: LEVEL_CREATE,
                    id: "level-01234567-key".into(),
                    version: 1,
                })
            })
        }
        fn assign_level<'a>(
            &'a self,
            _: &'a StaffSettingsActor,
            _: AssignLevelPlan,
        ) -> StaffSettingsFuture<'a, StaffSettingsReceipt> {
            Box::pin(async { Err(invalid("NOT_IMPLEMENTED", "not used")) })
        }
        fn set_department_head<'a>(
            &'a self,
            _: &'a StaffSettingsActor,
            _: SetHeadPlan,
        ) -> StaffSettingsFuture<'a, StaffSettingsReceipt> {
            Box::pin(async { Err(invalid("NOT_IMPLEMENTED", "not used")) })
        }
    }

    fn command() -> StaffSettingsCommand {
        StaffSettingsCommand::SaveLevel {
            id: None,
            input: serde_json::from_value(json!({"code":"L1","name":"One","rank":1})).unwrap(),
        }
    }

    fn headers() -> HeaderMap {
        HeaderMap::new()
    }

    fn handler(permissions: Vec<String>, receipt: Option<StaffSettingsReceipt>) -> StaffSettingsHandler {
        StaffSettingsHandler::new(
            std::sync::Arc::new(ProbeAuthority { permissions }),
            std::sync::Arc::new(ProbeStore {
                receipt,
                writes: std::sync::Arc::new(std::sync::Mutex::new(0)),
            }),
        )
    }

    #[tokio::test]
    async fn authority_and_replay_gate_before_any_owner_write() {
        let request = StaffSettingsRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers: &headers(),
        };
        let denied = handler(vec![], None);
        let error = denied
            .execute(request.clone(), "01234567-key", command(), 1)
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMPANY_AUTHORITY_REQUIRED");
        let granted = handler(vec!["organization.manage".into()], None);
        let receipt = granted
            .execute(request.clone(), "01234567-key", command(), 1)
            .await
            .unwrap();
        assert_eq!(receipt.version, 1);
        let replayed = handler(
            vec!["organization.manage".into()],
            Some(receipt.clone()),
        );
        assert_eq!(
            replayed
                .execute(request, "01234567-key", command(), 1)
                .await
                .unwrap(),
            receipt
        );
    }

    #[test]
    fn command_operation_and_record_id_match_the_retained_wire() {
        let key = "12345678-abcd";
        let create = StaffSettingsCommand::SaveLevel {
            id: None,
            input: serde_json::from_value(json!({"code":"L1","name":"One","rank":1})).unwrap(),
        };
        assert_eq!(create.operation(), "staff.level.create");
        assert_eq!(create.record_id(key), format!("level-{key}"));
        let update = StaffSettingsCommand::SaveLevel {
            id: Some("l1".into()),
            input: serde_json::from_value(json!({"code":"L1","name":"One","rank":1})).unwrap(),
        };
        assert_eq!(update.operation(), "staff.level.update");
        assert_eq!(update.record_id(key), "l1");
    }

    #[test]
    fn text_bounds_count_unicode_scalars_not_bytes() {
        let named = |name: String| {
            serde_json::from_value::<SaveLevelInput>(
                json!({"code":"L1","name":name,"rank":1}),
            )
            .unwrap()
            .validate()
            .is_ok()
        };
        assert!(named("é".repeat(100)));
        assert!(!named("é".repeat(101)));
        let assigned = |reason: String| {
            serde_json::from_value::<AssignLevelInput>(
                json!({"levelId":"l1","expectedVersion":1,"reason":reason}),
            )
            .unwrap()
            .validate()
            .is_ok()
        };
        assert!(!assigned("éé".to_owned()));
        assert!(assigned("ééé".to_owned()));
        assert!(assigned("漢".repeat(1000)));
        assert!(!assigned("漢".repeat(1001)));
    }
}
