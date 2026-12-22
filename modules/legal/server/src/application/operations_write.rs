//! Native Legal write-composing operations for the retained catch-all POST
//! slice: `import.commit`, `template.apply`, `request.convert` and
//! `revision.create` (TS source `application/operations.ts`).
//!
//! Each action runs inside the caller's one serializable transaction and
//! composes the retained record sub-commands (`create`, `document`, `link`)
//! through the ports below, in the retained order. Persistence, replay,
//! receipt, audit and outbox stay in the PostgreSQL adapter.
use crate::{
    application::operations::{OperationsError, OperationsFuture},
    domain::{
        auxiliary::{LegalAuxiliaryActor, READ_PERMISSION},
        legal_records::{LegalRecord, sha256_hex},
        operations::{IMPORT_PERMISSION, parse_item_input, preview_import},
        operations_write::{
            EDIT_PERMISSION, REVISION_OPERATION, js_string, parse_import_commit,
            parse_request_convert, parse_revision_create, parse_template_apply, render_template,
            revision_item,
        },
    },
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};

/// The four retained POST actions this slice serves on the public catch-all.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LegalWriteAction {
    ImportCommit,
    TemplateApply,
    RequestConvert,
    RevisionCreate,
}

impl LegalWriteAction {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        match raw.get("action").and_then(Value::as_str) {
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
}

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

fn invalid(message: impl Into<String>) -> BusinessError {
    // `BusinessError` messages are `&'static str`; the message (which may
    // carry `parse_item_input` detail) is leaked once per rejection.
    let message: &'static str = Box::leak(message.into().into_boxed_str());
    BusinessError::new(FailureKind::InvalidInput, "LEGAL_INVALID", message)
}

pub struct CommitRevision<'a> {
    pub actor: &'a LegalAuxiliaryActor,
    pub key: &'a CommandKey,
    pub request_hash: &'a str,
    pub aggregate: &'a str,
    pub version: i64,
    pub result: Value,
    pub now: i64,
}

/// One serializable Legal write-composing unit. Every method borrows the
/// caller's connection; none opens an independent transaction.
pub trait LegalWriteOperationsPorts {
    /// Retained `access(id, permission)`: permission, visibility, enabled
    /// and editor gates, with the subtype `data` merged into the record.
    fn access<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        permission: &'a str,
    ) -> OperationsFuture<'a, LegalRecord>;
    /// Retained `command({action:"create", item}, key)`. The new record id
    /// is the sub-command key itself, as retained.
    fn create_record<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        item: &'a Value,
        now: i64,
    ) -> OperationsFuture<'a, Value>;
    /// Retained `command({action:"document", ...}, key)`.
    #[allow(clippy::too_many_arguments)]
    fn document_record<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        id: &'a str,
        expected_version: i64,
        name: &'a str,
        body: &'a str,
        now: i64,
    ) -> OperationsFuture<'a, Value>;
    /// Retained `command({action:"link", ...}, key)`.
    #[allow(clippy::too_many_arguments)]
    fn link_records<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        id: &'a str,
        expected_version: i64,
        target_id: &'a str,
        relation: &'a str,
        now: i64,
    ) -> OperationsFuture<'a, Value>;
    /// Retained immediate derived-link insert (`source=target`, `derived`).
    fn derived_link<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        template_id: &'a str,
    ) -> OperationsFuture<'a, ()>;
    fn replay<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        raw: &'a Value,
    ) -> OperationsFuture<'a, Option<Value>>;
    /// The retained outer `legal.revision` commit with no staged writes.
    fn commit_revision<'a>(
        &'a mut self,
        req: CommitRevision<'a>,
    ) -> OperationsFuture<'a, Value>;
}

fn derived_key(key: &CommandKey, suffix: &str) -> Result<CommandKey, BusinessError> {
    CommandKey::new(format!("{}:{suffix}", key.as_str()))
}

/// Deterministic sub-command receipt hash over the retained sub-command
/// payload, as the adapter forwards it to the record command.
fn sub_hash(raw: &Value) -> String {
    sha256_hex(serde_json::to_string(raw).unwrap_or_default().as_bytes())
}

fn created_id(result: &Value) -> Result<String, BusinessError> {
    result
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Conflict,
                "LEGAL_RECEIPT_UNAVAILABLE",
                "The Legal command result is unavailable.",
            )
        })
}

/// Execute `import.commit`: re-preview, require the preview digest to be
/// unchanged with no row errors, then create every row under its derived
/// sub-command key inside the caller's transaction.
pub async fn execute_import_commit_command<P: LegalWriteOperationsPorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    _request_hash: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, OperationsError> {
    let input = parse_import_commit(raw).map_err(OperationsError::from)?;
    if !actor.can(IMPORT_PERMISSION) {
        return Err(forbidden(
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        )
        .into());
    }
    let preview = preview_import(&input.rows).map_err(OperationsError::from)?;
    let changed = preview
        .get("errors")
        .and_then(Value::as_array)
        .is_some_and(|errors| !errors.is_empty())
        || preview.get("digest").and_then(Value::as_str) != Some(input.digest.as_str());
    if changed {
        return Err(invalid("Import changed or contains invalid rows. Preview it again.").into());
    }
    let rows = preview
        .get("rows")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut items = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let subkey = derived_key(key, &index.to_string()).map_err(OperationsError::from)?;
        let sub_raw = json!({"action": "create", "item": row});
        let created = ports
            .create_record(actor, &subkey, &sub_hash(&sub_raw), row, now)
            .await?;
        items.push(created);
    }
    Ok(json!({"items": items}))
}

/// Execute `template.apply`: read the approved template and the draft
/// target, render its body, add the document version, then link derived.
pub async fn execute_template_apply_command<P: LegalWriteOperationsPorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    _request_hash: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, OperationsError> {
    let input = parse_template_apply(raw).map_err(OperationsError::from)?;
    let template = ports
        .access(actor, &input.template_id, READ_PERMISSION)
        .await?;
    let target = ports.access(actor, &input.id, EDIT_PERMISSION).await?;
    if template.kind != "template" || !matches!(template.state.as_str(), "approved" | "active") {
        return Err(invalid("Use an approved template.").into());
    }
    if target.state != "draft" {
        return Err(invalid("Templates apply only to drafts.").into());
    }
    let source = js_string(template.data.get("body"));
    let body = render_template(&source, &input.values).map_err(OperationsError::from)?;
    let sub_raw = json!({
        "action": "document",
        "id": input.id,
        "expectedVersion": input.expected_version,
        "name": template.title,
        "body": body,
    });
    let result = ports
        .document_record(
            actor,
            key,
            &sub_hash(&sub_raw),
            &input.id,
            input.expected_version,
            &template.title,
            &body,
            now,
        )
        .await?;
    ports.derived_link(actor, &target.id, &template.id).await?;
    Ok(result)
}

/// Execute `request.convert`: validate the new contract/matter item, create
/// it, and link the original request to it as `derived`.
pub async fn execute_request_convert_command<P: LegalWriteOperationsPorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    _request_hash: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, OperationsError> {
    let input = parse_request_convert(raw).map_err(OperationsError::from)?;
    let new_item =
        parse_item_input(&input.item).map_err(|message| OperationsError::from(invalid(message)))?;
    if !matches!(
        new_item.get("kind").and_then(Value::as_str),
        Some("contract" | "matter")
    ) {
        return Err(invalid("Convert a request into a contract or matter.").into());
    }
    let original = ports.access(actor, &input.id, EDIT_PERMISSION).await?;
    if original.kind != "request" || original.version != input.expected_version {
        return Err(invalid("Request changed or unavailable.").into());
    }
    let create_key = derived_key(key, "create").map_err(OperationsError::from)?;
    let create_raw = json!({"action": "create", "item": new_item});
    let created = ports
        .create_record(actor, &create_key, &sub_hash(&create_raw), &new_item, now)
        .await?;
    let target_id = created_id(&created).map_err(OperationsError::from)?;
    let link_key = derived_key(key, "link").map_err(OperationsError::from)?;
    let link_raw = json!({
        "action": "link",
        "id": original.id,
        "expectedVersion": input.expected_version,
        "targetId": target_id,
        "relation": "derived",
    });
    ports
        .link_records(
            actor,
            &link_key,
            &sub_hash(&link_raw),
            &original.id,
            input.expected_version,
            &target_id,
            "derived",
            now,
        )
        .await?;
    Ok(created)
}

/// Execute `revision.create`: replay first, then kind and version gates,
/// create the copied record, link it `amends`, and commit the outer
/// `legal.revision` receipt over the created result.
pub async fn execute_revision_create_command<P: LegalWriteOperationsPorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, OperationsError> {
    let input = parse_revision_create(raw).map_err(OperationsError::from)?;
    let original = ports.access(actor, &input.id, EDIT_PERMISSION).await?;
    if let Some(prior) = ports
        .replay(actor, key, request_hash, REVISION_OPERATION, &original.id, raw)
        .await?
    {
        return Ok(prior);
    }
    if !matches!(original.kind.as_str(), "contract" | "rule" | "template") {
        return Err(invalid("Revisions are available for contracts, rules and templates.").into());
    }
    if original.version != input.expected_version {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "LEGAL_VERSION_CONFLICT",
            "The source changed. Refresh first.",
        )
        .into());
    }
    let item = revision_item(&original, &input.title, &input.reason);
    let create_key = derived_key(key, "create").map_err(OperationsError::from)?;
    let create_raw = json!({"action": "create", "item": item});
    let created = ports
        .create_record(actor, &create_key, &sub_hash(&create_raw), &item, now)
        .await?;
    let target_id = created_id(&created).map_err(OperationsError::from)?;
    let link_key = derived_key(key, "link").map_err(OperationsError::from)?;
    let link_raw = json!({
        "action": "link",
        "id": original.id,
        "expectedVersion": original.version,
        "targetId": target_id,
        "relation": "amends",
    });
    ports
        .link_records(
            actor,
            &link_key,
            &sub_hash(&link_raw),
            &original.id,
            original.version,
            &target_id,
            "amends",
            now,
        )
        .await?;
    ports
        .commit_revision(CommitRevision {
            actor,
            key,
            request_hash,
            aggregate: &original.id,
            version: original.version + 1,
            result: created,
            now,
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::operations::preview_import;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};
    use serde_json::json;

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

    fn record(kind: &str, state: &str, version: i64, data: Value) -> LegalRecord {
        LegalRecord {
            id: "item-a".into(),
            company_id: "company-a".into(),
            branch_id: None,
            department_id: None,
            kind: kind.into(),
            title: "Template title".into(),
            description: String::new(),
            classification: "internal".into(),
            country: "TH".into(),
            jurisdiction: "Thailand".into(),
            language: "th".into(),
            currency: "THB".into(),
            timezone: "Asia/Bangkok".into(),
            priority: "normal".into(),
            due_date: None,
            owner_id: "user-one".into(),
            created_by: "user-one".into(),
            state: state.into(),
            version,
            created_at: 0,
            updated_at: 0,
            data,
        }
    }

    #[derive(Default)]
    struct Fake {
        calls: Vec<String>,
        access: Vec<(String, String)>,
        replay_result: Option<Value>,
        replay_actor: Option<String>,
        template: Option<LegalRecord>,
        target: Option<LegalRecord>,
    }

    impl LegalWriteOperationsPorts for Fake {
        fn access<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            id: &'a str,
            permission: &'a str,
        ) -> OperationsFuture<'a, LegalRecord> {
            self.calls.push("access".into());
            self.access.push((id.to_owned(), permission.to_owned()));
            let found = if id == "tpl" {
                self.template.take()
            } else {
                self.target.take()
            };
            Box::pin(async move {
                found.ok_or_else(|| {
                    BusinessError::new(FailureKind::NotFound, "LEGAL_NOT_FOUND", "gone").into()
                })
            })
        }
        fn create_record<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            key: &'a CommandKey,
            _: &'a str,
            _: &'a Value,
            _: i64,
        ) -> OperationsFuture<'a, Value> {
            self.calls.push(format!("create:{}", key.as_str()));
            let id = key.as_str().to_owned();
            Box::pin(async move { Ok(json!({"id": id, "version": 1})) })
        }
        fn document_record<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a CommandKey,
            _: &'a str,
            id: &'a str,
            expected: i64,
            name: &'a str,
            body: &'a str,
            _: i64,
        ) -> OperationsFuture<'a, Value> {
            self.calls
                .push(format!("document:{id}:{expected}:{name}:{body}"));
            Box::pin(async move { Ok(json!({"id": id, "version": expected + 1})) })
        }
        fn link_records<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            key: &'a CommandKey,
            _: &'a str,
            id: &'a str,
            _: i64,
            target: &'a str,
            relation: &'a str,
            _: i64,
        ) -> OperationsFuture<'a, Value> {
            self.calls
                .push(format!("link:{}:{id}->{target}:{relation}", key.as_str()));
            Box::pin(async move { Ok(json!({"id": id, "version": 2})) })
        }
        fn derived_link<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            id: &'a str,
            template_id: &'a str,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push(format!("derived:{id}->{template_id}"));
            Box::pin(async move { Ok(()) })
        }
        fn replay<'a>(
            &'a mut self,
            actor: &'a LegalAuxiliaryActor,
            _: &'a CommandKey,
            _: &'a str,
            operation: &'a str,
            _: &'a str,
            _: &'a Value,
        ) -> OperationsFuture<'a, Option<Value>> {
            self.calls.push(format!("replay:{operation}"));
            self.replay_actor = Some(actor.user_id.as_str().to_owned());
            let result = self.replay_result.clone();
            Box::pin(async move { Ok(result) })
        }
        fn commit_revision<'a>(
            &'a mut self,
            req: CommitRevision<'a>,
        ) -> OperationsFuture<'a, Value> {
            self.calls.push(format!("commit_revision:{}", req.version));
            Box::pin(async move { Ok(req.result) })
        }
    }

    fn key() -> CommandKey {
        CommandKey::new("write-op-key-0001").unwrap()
    }

    fn code(error: OperationsError) -> &'static str {
        match error {
            OperationsError::Business(error) => error.code,
            OperationsError::Persistence(_) => "persistence",
        }
    }

    #[tokio::test]
    async fn import_commit_checks_digest_before_creating_rows() {
        let rows = json!([{
            "kind": "contract", "title": "Supply agreement", "ownerId": "user-one",
            "data": {"contractType": "MSA", "parties": "Acme and Beta"}
        }]);
        let digest = preview_import(&rows).unwrap()["digest"]
            .as_str()
            .unwrap()
            .to_owned();
        let body = json!({"action": "import.commit", "rows": rows, "digest": digest});
        let mut ports = Fake::default();
        let out = execute_import_commit_command(
            &mut ports,
            &actor(&["legal.create"]),
            &key(),
            "hash",
            &body,
            1000,
        )
        .await
        .unwrap();
        assert_eq!(out["items"][0]["id"], "write-op-key-0001:0");
        assert_eq!(ports.calls, ["create:write-op-key-0001:0"]);

        let mut ports = Fake::default();
        let stale = json!({"action": "import.commit", "rows": rows, "digest": "stale"});
        let error = execute_import_commit_command(
            &mut ports,
            &actor(&["legal.create"]),
            &key(),
            "hash",
            &stale,
            1000,
        )
        .await
        .unwrap_err();
        assert_eq!(code(error), "LEGAL_INVALID");
        assert!(ports.calls.is_empty());

        let mut ports = Fake::default();
        let denied = execute_import_commit_command(
            &mut ports,
            &actor(&["legal.read"]),
            &key(),
            "hash",
            &body,
            1000,
        )
        .await
        .unwrap_err();
        assert_eq!(code(denied), "PERMISSION_REQUIRED");
        assert!(ports.calls.is_empty());
    }

    #[tokio::test]
    async fn template_apply_renders_documents_then_links_derived() {
        let mut ports = Fake {
            template: Some(record(
                "template",
                "approved",
                1,
                json!({"body": "Dear {{name}}"}),
            )),
            target: Some(record("contract", "draft", 1, json!({}))),
            ..Fake::default()
        };
        ports.target.as_mut().unwrap().id = "target-a".into();
        let body = json!({
            "action": "template.apply", "id": "target-a", "expectedVersion": 1,
            "templateId": "tpl", "values": {"name": "Acme"}
        });
        let out = execute_template_apply_command(
            &mut ports,
            &actor(&["legal.read", "legal.edit"]),
            &key(),
            "hash",
            &body,
            1000,
        )
        .await
        .unwrap();
        assert_eq!(out["version"], 2);
        assert_eq!(
            ports.access,
            [
                ("tpl".to_owned(), "legal.read".to_owned()),
                ("target-a".to_owned(), "legal.edit".to_owned())
            ]
        );
        assert_eq!(
            ports.calls,
            [
                "access",
                "access",
                "document:target-a:1:Template title:Dear Acme",
                "derived:target-a->item-a"
            ]
        );
    }

    #[tokio::test]
    async fn template_apply_rejects_draft_template_and_missing_variable() {
        let body = json!({
            "action": "template.apply", "id": "target-a", "expectedVersion": 1,
            "templateId": "tpl", "values": {}
        });
        let mut ports = Fake {
            template: Some(record("template", "draft", 1, json!({"body": "x"}))),
            target: Some(record("contract", "draft", 1, json!({}))),
            ..Fake::default()
        };
        let error = execute_template_apply_command(
            &mut ports,
            &actor(&["legal.read", "legal.edit"]),
            &key(),
            "hash",
            &body,
            1000,
        )
        .await
        .unwrap_err();
        assert_eq!(code(error), "LEGAL_INVALID");

        let mut ports = Fake {
            template: Some(record(
                "template",
                "active",
                1,
                json!({"body": "Dear {{name}}"}),
            )),
            target: Some(record("contract", "draft", 1, json!({}))),
            ..Fake::default()
        };
        let error = execute_template_apply_command(
            &mut ports,
            &actor(&["legal.read", "legal.edit"]),
            &key(),
            "hash",
            &body,
            1000,
        )
        .await
        .unwrap_err();
        assert_eq!(code(error), "LEGAL_INVALID");
        assert_eq!(ports.calls, ["access", "access"]);
    }

    #[tokio::test]
    async fn request_convert_creates_and_links_derived() {
        let mut ports = Fake {
            target: Some(record("request", "draft", 2, json!({}))),
            ..Fake::default()
        };
        let body = json!({
            "action": "request.convert", "id": "item-a", "expectedVersion": 2,
            "item": {
                "kind": "matter", "title": "Opened matter", "ownerId": "user-one",
                "data": {"parties": "Acme"}
            }
        });
        let out = execute_request_convert_command(
            &mut ports,
            &actor(&["legal.create", "legal.edit"]),
            &key(),
            "hash",
            &body,
            1000,
        )
        .await
        .unwrap();
        assert_eq!(out["id"], "write-op-key-0001:create");
        assert_eq!(
            ports.calls,
            [
                "access",
                "create:write-op-key-0001:create",
                "link:write-op-key-0001:link:item-a->write-op-key-0001:create:derived"
            ]
        );

        let mut ports = Fake::default();
        let wrong_kind = json!({
            "action": "request.convert", "id": "item-a", "expectedVersion": 1,
            "item": {
                "kind": "license", "title": "A license", "ownerId": "user-one",
                "data": {"issuer": "Office"}
            }
        });
        let error = execute_request_convert_command(
            &mut ports,
            &actor(&["legal.create", "legal.edit"]),
            &key(),
            "hash",
            &wrong_kind,
            1000,
        )
        .await
        .unwrap_err();
        assert_eq!(code(error), "LEGAL_INVALID");
        assert!(ports.calls.is_empty());
    }

    #[tokio::test]
    async fn revision_replays_before_kind_and_version_gates() {
        let body = json!({
            "action": "revision.create", "id": "item-a", "expectedVersion": 9,
            "title": "Revised agreement", "reason": "The parties amended terms."
        });
        let mut ports = Fake {
            target: Some(record("matter", "active", 4, json!({}))),
            replay_result: Some(json!({"id": "prior", "version": 1})),
            ..Fake::default()
        };
        let out = execute_revision_create_command(
            &mut ports,
            &actor(&["legal.edit"]),
            &key(),
            "hash",
            &body,
            1000,
        )
        .await
        .unwrap();
        assert_eq!(out["id"], "prior");
        assert_eq!(ports.replay_actor.as_deref(), Some("user-one"));
        assert_eq!(ports.calls, ["access", "replay:legal.revision"]);
    }

    #[tokio::test]
    async fn revision_creates_links_amends_and_commits_outer_receipt() {
        let body = json!({
            "action": "revision.create", "id": "item-a", "expectedVersion": 4,
            "title": "Revised agreement", "reason": "The parties amended terms."
        });
        let mut ports = Fake {
            target: Some(record(
                "contract",
                "active",
                4,
                json!({"contractType": "MSA", "parties": "Acme and Beta"}),
            )),
            ..Fake::default()
        };
        let out = execute_revision_create_command(
            &mut ports,
            &actor(&["legal.edit"]),
            &key(),
            "hash",
            &body,
            1000,
        )
        .await
        .unwrap();
        assert_eq!(out["id"], "write-op-key-0001:create");
        assert_eq!(ports.replay_actor.as_deref(), Some("user-one"));
        assert_eq!(
            ports.calls,
            [
                "access",
                "replay:legal.revision",
                "create:write-op-key-0001:create",
                "link:write-op-key-0001:link:item-a->write-op-key-0001:create:amends",
                "commit_revision:5"
            ]
        );
    }

    #[test]
    fn write_action_parse_accepts_only_the_four_actions() {
        for (action, expected) in [
            ("import.commit", LegalWriteAction::ImportCommit),
            ("template.apply", LegalWriteAction::TemplateApply),
            ("request.convert", LegalWriteAction::RequestConvert),
            ("revision.create", LegalWriteAction::RevisionCreate),
        ] {
            assert_eq!(
                LegalWriteAction::parse(&json!({"action": action})).unwrap(),
                expected
            );
        }
        assert_eq!(
            LegalWriteAction::parse(&json!({"action": "view.save"}))
                .unwrap_err()
                .code,
            "NOT_FOUND"
        );
    }
}
