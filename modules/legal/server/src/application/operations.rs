//! Native Legal operations actions for the retained catch-all POST slice:
//! `view.save` (one saved-view write under replay/commit) and
//! `import.preview` (pure validation, no write).
//!
//! Permission and input validation run before any port call, exactly as the
//! retained application layer requires them. Persistence, replay, receipt,
//! audit and outbox stay in the PostgreSQL adapter's one transaction.
use crate::domain::{
    auxiliary::{LegalAuxiliaryActor, READ_PERMISSION},
    operations::{IMPORT_PERMISSION, VIEW_SAVE_OPERATION, parse_saved_view, preview_import},
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};
use std::{future::Future, pin::Pin};

pub type OperationsError = PgTransactionError<BusinessError>;
pub type OperationsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, OperationsError>> + Send + 'a>>;

/// The retained POST actions served on the public catch-all. The first two
/// are this slice; the write-composing four execute through
/// `operations_write` (wave 3) behind the same dispatch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LegalOperationsAction {
    ViewSave,
    ImportPreview,
    ImportCommit,
    TemplateApply,
    RequestConvert,
    RevisionCreate,
}

impl LegalOperationsAction {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        match raw.get("action").and_then(Value::as_str) {
            Some("view.save") => Ok(Self::ViewSave),
            Some("import.preview") => Ok(Self::ImportPreview),
            Some("import.commit") => Ok(Self::ImportCommit),
            Some("template.apply") => Ok(Self::TemplateApply),
            Some("request.convert") => Ok(Self::RequestConvert),
            Some("revision.create") => Ok(Self::RevisionCreate),
            _ => Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Unknown Legal action.",
            )),
        }
    }

    pub fn operation(self) -> &'static str {
        match self {
            Self::ViewSave => VIEW_SAVE_OPERATION,
            Self::ImportPreview => "legal.import.preview",
            // No outer receipt exists for these three; the names describe the
            // retained action. `revision.create` receipts as `legal.revision`.
            Self::ImportCommit => "legal.import.commit",
            Self::TemplateApply => "legal.template.apply",
            Self::RequestConvert => "legal.request.convert",
            Self::RevisionCreate => "legal.revision",
        }
    }
}

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

/// One serializable Legal operations unit for `view.save`. Every method
/// borrows the caller's connection; none opens an independent transaction.
pub trait LegalOperationsPorts {
    fn replay<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        raw: &'a Value,
    ) -> OperationsFuture<'a, Option<Value>>;
    fn save_view<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        name: &'a str,
        query_json: &'a str,
    ) -> OperationsFuture<'a, ()>;
    #[allow(clippy::too_many_arguments)]
    fn commit<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        version: i64,
        result: Value,
        now: i64,
    ) -> OperationsFuture<'a, Value>;
}

/// Execute `view.save`: `legal.read`, exact input bounds, replay first, then
/// the saved-view upsert and the receipt/audit/outbox commit. The result is
/// the retained `{id: companyId, version: 1}`.
pub async fn execute_view_save_command<P: LegalOperationsPorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, OperationsError> {
    if !actor.can(READ_PERMISSION) {
        return Err(forbidden(
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        )
        .into());
    }
    let input = parse_saved_view(raw).map_err(OperationsError::from)?;
    let aggregate = actor.company_id.as_str().to_owned();
    if let Some(prior) = ports
        .replay(actor, key, request_hash, VIEW_SAVE_OPERATION, &aggregate, raw)
        .await?
    {
        return Ok(prior);
    }
    let query_json = input.query_json();
    ports.save_view(actor, &input.name, &query_json).await?;
    let result = json!({"id": aggregate.clone(), "version": 1});
    ports
        .commit(
            actor,
            key,
            request_hash,
            VIEW_SAVE_OPERATION,
            &aggregate,
            1,
            result,
            now,
        )
        .await
}

/// Execute `import.preview`: `legal.create` plus the pure retained preview.
/// No port, no write, no replay.
pub fn preview_import_command(
    actor: &LegalAuxiliaryActor,
    raw: &Value,
) -> Result<Value, BusinessError> {
    if !actor.can(IMPORT_PERMISSION) {
        return Err(forbidden(
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        ));
    }
    let rows = raw.get("rows").cloned().unwrap_or(Value::Null);
    preview_import(&rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};

    fn actor(permissions: &[&str]) -> LegalAuxiliaryActor {
        LegalAuxiliaryActor {
            user_id: UserId::new("user-one").unwrap(),
            assignment_id: AssignmentId::new("assignment-one").unwrap(),
            holding_id: HoldingId::new("holding-a").unwrap(),
            company_id: CompanyId::new("company-a").unwrap(),
            branch_id: None,
            department_id: None,
            role: "legal_manager".into(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    #[derive(Default)]
    struct Fake {
        calls: Vec<&'static str>,
        saved: Vec<(String, String)>,
        replay_result: Option<Value>,
        replay_actor: Option<String>,
    }

    impl LegalOperationsPorts for Fake {
        fn replay<'a>(
            &'a mut self,
            actor: &'a LegalAuxiliaryActor,
            _: &'a CommandKey,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: &'a Value,
        ) -> OperationsFuture<'a, Option<Value>> {
            self.calls.push("replay");
            self.replay_actor = Some(actor.company_id.as_str().to_owned());
            let result = self.replay_result.clone();
            Box::pin(async move { Ok(result) })
        }
        fn save_view<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            name: &'a str,
            query_json: &'a str,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("save_view");
            self.saved.push((name.to_owned(), query_json.to_owned()));
            Box::pin(async move { Ok(()) })
        }
        fn commit<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a CommandKey,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: i64,
            result: Value,
            _: i64,
        ) -> OperationsFuture<'a, Value> {
            self.calls.push("commit");
            Box::pin(async move { Ok(result) })
        }
    }

    fn view_body() -> Value {
        json!({
            "action": "view.save",
            "name": "Open contracts",
            "query": {"kind": "contract", "search": "acme", "state": "open"}
        })
    }

    fn key() -> CommandKey {
        CommandKey::new("view-save-key-1").unwrap()
    }

    #[tokio::test]
    async fn view_save_checks_permission_before_any_port() {
        let mut ports = Fake::default();
        let denied = execute_view_save_command(
            &mut ports,
            &actor(&["legal.create"]),
            &key(),
            "hash",
            &view_body(),
            1000,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            denied,
            OperationsError::Business(ref error) if error.code == "PERMISSION_REQUIRED"
        ));
        assert!(ports.calls.is_empty());
        assert!(ports.replay_actor.is_none());
    }

    #[tokio::test]
    async fn view_save_validates_before_replay_and_commits_once() {
        let mut ports = Fake::default();
        let bad = json!({"action": "view.save", "name": "", "query": {}});
        assert!(
            execute_view_save_command(
                &mut ports,
                &actor(&["legal.read"]),
                &key(),
                "hash",
                &bad,
                1000,
            )
            .await
            .is_err()
        );
        assert!(ports.calls.is_empty());

        let result = execute_view_save_command(
            &mut ports,
            &actor(&["legal.read"]),
            &key(),
            "hash",
            &view_body(),
            1000,
        )
        .await
        .unwrap();
        assert_eq!(result, json!({"id": "company-a", "version": 1}));
        assert_eq!(ports.replay_actor.as_deref(), Some("company-a"));
        assert_eq!(ports.calls, ["replay", "save_view", "commit"]);
        assert_eq!(
            ports.saved,
            [(
                "Open contracts".to_owned(),
                "{\"kind\":\"contract\",\"search\":\"acme\",\"state\":\"open\"}".to_owned()
            )]
        );
    }

    #[tokio::test]
    async fn view_save_replays_without_writing() {
        let mut ports = Fake {
            replay_result: Some(json!({"id": "company-a", "version": 1})),
            ..Fake::default()
        };
        let result = execute_view_save_command(
            &mut ports,
            &actor(&["legal.read"]),
            &key(),
            "hash",
            &view_body(),
            1000,
        )
        .await
        .unwrap();
        assert_eq!(result["version"], 1);
        assert_eq!(ports.replay_actor.as_deref(), Some("company-a"));
        assert_eq!(ports.calls, ["replay"]);
        assert!(ports.saved.is_empty());
    }

    #[test]
    fn preview_requires_create_and_never_touches_ports() {
        let body = json!({
            "action": "import.preview",
            "rows": [{
                "kind": "matter", "title": "Open matter", "ownerId": "user-one",
                "data": {"parties": "Acme"}
            }]
        });
        let denied = preview_import_command(&actor(&["legal.read"]), &body).unwrap_err();
        assert_eq!(denied.code, "PERMISSION_REQUIRED");
        let out = preview_import_command(&actor(&["legal.create"]), &body).unwrap();
        assert_eq!(out["errors"], json!([]));
        assert_eq!(out["count"], 1);
    }

    #[test]
    fn action_parse_accepts_only_the_ported_actions() {
        assert_eq!(
            LegalOperationsAction::parse(&json!({"action": "view.save"})).unwrap(),
            LegalOperationsAction::ViewSave
        );
        assert_eq!(
            LegalOperationsAction::parse(&json!({"action": "import.commit"})).unwrap(),
            LegalOperationsAction::ImportCommit
        );
        assert_eq!(
            LegalOperationsAction::parse(&json!({"action": "ai.apply"}))
                .unwrap_err()
                .code,
            "NOT_FOUND"
        );
    }
}
