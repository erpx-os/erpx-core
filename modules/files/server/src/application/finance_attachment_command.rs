//! Files-owned orchestration for one atomic Finance attachment binding command.
//!
//! Finance owns the version guard and the single version step; Files owns the
//! attachment set/link bind. Both act on the caller's already-open SERIALIZABLE
//! unit. The Finance seam is this typed port: composition implements it with
//! `assert_attachment_version` / `bump_attachment_version`, so Files never
//! depends on Finance business code, opens a pool or returns SQL.
use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgConnection;

/// Stable Files-owned record binding type for Finance attachment sets.
pub const FINANCE_BINDING_TYPE: &str = "record_document";

/// The caller's already-authorized Finance actor facts. Composition maps the
/// Finance owner actor into these fields; the port rechecks Company scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinanceAttachmentActor {
    pub user_id: String,
    pub assignment_id: String,
    pub company_id: String,
    pub role: String,
    pub scope_kind: String,
    pub permissions: Vec<String>,
}

/// All facts needed for one whole-command binding. `command` is the single
/// idempotency identity shared by the Files set bind and the Finance step.
#[derive(Clone, Debug)]
pub struct FinanceAttachmentCommand<'a> {
    pub actor: &'a FinanceAttachmentActor,
    pub command: &'a CommandKey,
    pub company_id: &'a str,
    pub target_type: &'a str,
    pub target_id: &'a str,
    pub expected_version: i64,
    pub link_ids: &'a [String],
    pub now: i64,
}

/// Typed version-step result returned by the Finance port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinanceVersionStep {
    pub target_type: String,
    pub target_id: String,
    pub changed: bool,
    pub version: i64,
}

/// Typed whole-command result. It is the single envelope composition returns
/// after the guard, the Files bind and the version step all commit together.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FinanceAttachmentResult {
    pub set_id: String,
    pub link_ids: Vec<String>,
    pub target_type: String,
    pub target_id: String,
    pub version: i64,
    pub changed: bool,
    pub replay: bool,
    pub command_id: String,
}

impl FinanceAttachmentResult {
    /// Stable wire envelope. No SQL, plan or sequencing statement is exposed.
    pub fn envelope(&self) -> Value {
        serde_json::json!({"ok": true, "data": self})
    }
}

/// Composition-owned Finance version port. Every method borrows the caller's
/// connection, so assert, bind and bump share one transaction. No method may
/// commit, retry, open a pool or mint a second command identity.
pub struct BumpVersion<'a> {
    pub target_type: &'a str,
    pub target_id: &'a str,
    pub expected_version: i64,
    pub now: i64,
}

pub trait FinanceAttachmentVersionPort: Send {
    fn assert_version<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a FinanceAttachmentActor,
        target_type: &'a str,
        target_id: &'a str,
        expected_version: i64,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    fn bump_version<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a FinanceAttachmentActor,
        command: &'a CommandKey,
        call: BumpVersion<'a>,
    ) -> PgWorkFuture<'a, FinanceVersionStep, BusinessError>;
}

/// An unavailable port fails closed at the composition boundary.
pub struct NoFinanceAttachmentVersionPort;

impl FinanceAttachmentVersionPort for NoFinanceAttachmentVersionPort {
    fn assert_version<'a>(
        &'a self,
        _: &'a mut PgConnection,
        _: &'a FinanceAttachmentActor,
        _: &'a str,
        _: &'a str,
        _: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }

    fn bump_version<'a>(
        &'a self,
        _: &'a mut PgConnection,
        _: &'a FinanceAttachmentActor,
        _: &'a CommandKey,
        _call: BumpVersion<'a>,
    ) -> PgWorkFuture<'a, FinanceVersionStep, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "FINANCE_ATTACHMENT_COMMAND_INVALID",
        "Review the selected files and current Finance record version.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_ATTACHMENT_VERSION_UNAVAILABLE",
        "The Finance attachment version guard is unavailable.",
    )
}

fn identifier(value: &str, maximum: usize) -> bool {
    !value.is_empty()
        && value.len() <= maximum
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte))
}

/// Validate the whole command shape before a connection is touched. The
/// Finance allow-list, Company scope and stale-version checks remain inside
/// the injected port; this only fences structurally invalid input.
pub fn validate(command: &FinanceAttachmentCommand<'_>) -> Result<(), BusinessError> {
    if !identifier(command.company_id, 200)
        || !identifier(command.target_type, 120)
        || !identifier(command.target_id, 400)
        || command.expected_version <= 0
        || command.now <= 0
        || command.link_ids.is_empty()
        || command.link_ids.len() > 100
        || !command.link_ids.iter().all(|id| identifier(id, 400))
    {
        return Err(invalid());
    }
    let actor = command.actor;
    if !identifier(&actor.user_id, 200)
        || !identifier(&actor.assignment_id, 200)
        || !identifier(&actor.company_id, 200)
        || actor.company_id != command.company_id
        || actor.role.is_empty()
        || actor.role.chars().count() > 128
        || !matches!(
            actor.scope_kind.as_str(),
            "company" | "holding" | "branch" | "department"
        )
    {
        return Err(invalid());
    }
    Ok(())
}

/// A version step is only accepted when it advanced exactly the expected
/// version. A stale no-op or a foreign target result never reaches the caller.
pub fn accept_step(
    step: &FinanceVersionStep,
    command: &FinanceAttachmentCommand<'_>,
) -> Result<(), BusinessError> {
    if step.target_type != command.target_type
        || step.target_id != command.target_id
        || !step.changed
        || step.version != command.expected_version + 1
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "ATTACHMENT_TARGET_CHANGED",
            "The Finance attachment target changed.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> FinanceAttachmentActor {
        FinanceAttachmentActor {
            user_id: "user-1".into(),
            assignment_id: "grant-1".into(),
            company_id: "company".into(),
            role: "finance_writer".into(),
            scope_kind: "company".into(),
            permissions: vec!["finance.write".to_owned()],
        }
    }

    fn command<'a>(
        key: &'a CommandKey,
        actor: &'a FinanceAttachmentActor,
        links: &'a [String],
    ) -> FinanceAttachmentCommand<'a> {
        FinanceAttachmentCommand {
            actor,
            command: key,
            company_id: "company",
            target_type: "finance_journal",
            target_id: "journal-1",
            expected_version: 3,
            link_ids: links,
            now: 100,
        }
    }

    fn step(version: i64) -> FinanceVersionStep {
        FinanceVersionStep {
            target_type: "finance_journal".into(),
            target_id: "journal-1".into(),
            changed: true,
            version,
        }
    }

    #[test]
    fn validate_accepts_a_bounded_command() {
        let a = actor();
        let key = CommandKey::new("finance-attachment-0001").unwrap();
        let links = vec!["link-1".to_owned()];
        assert!(validate(&command(&key, &a, &links)).is_ok());
    }

    #[test]
    fn validate_rejects_foreign_scope_empty_links_and_bad_identifiers() {
        let a = actor();
        let key = CommandKey::new("finance-attachment-0001").unwrap();
        let links = vec!["link-1".to_owned()];
        let mut foreign = command(&key, &a, &links);
        foreign.company_id = "other";
        assert_eq!(
            validate(&foreign).unwrap_err().code,
            "FINANCE_ATTACHMENT_COMMAND_INVALID"
        );

        let mut empty = command(&key, &a, &[]);
        assert!(validate(&empty).is_err());

        let mut bad_actor = actor();
        bad_actor.scope_kind = "system".into();
        assert!(validate(&command(&key, &bad_actor, &links)).is_err());
    }

    #[test]
    fn accept_step_fences_stale_and_foreign_results() {
        let a = actor();
        let key = CommandKey::new("finance-attachment-0001").unwrap();
        let links = vec!["link-1".to_owned()];
        let cmd = command(&key, &a, &links);
        assert!(accept_step(&step(4), &cmd).is_ok());
        assert!(accept_step(&step(3), &cmd).is_err());
        assert!(accept_step(&step(5), &cmd).is_err());
        let mut stale = step(4);
        stale.changed = false;
        assert!(accept_step(&stale, &cmd).is_err());
        let mut foreign = step(4);
        foreign.target_id = "journal-2".into();
        assert!(accept_step(&foreign, &cmd).is_err());
    }

    #[test]
    fn result_envelope_carries_only_typed_facts() {
        let result = FinanceAttachmentResult {
            set_id: "set-1".into(),
            link_ids: vec!["link-1".into()],
            target_type: "finance_journal".into(),
            target_id: "journal-1".into(),
            version: 4,
            changed: true,
            replay: false,
            command_id: "finance-attachment-0001".into(),
        };
        let envelope = result.envelope();
        assert_eq!(envelope["ok"], true);
        assert_eq!(envelope["data"]["version"], 4);
        assert_eq!(envelope["data"]["commandId"], "finance-attachment-0001");
        assert!(envelope.to_string().contains("set-1"));
    }
}
