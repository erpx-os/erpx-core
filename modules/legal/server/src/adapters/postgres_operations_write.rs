//! PostgreSQL adapter for the native Legal write-composing operations
//! (`import.commit`, `template.apply`, `request.convert`, `revision.create`).
//!
//! One caller-supplied serializable Holding transaction carries every
//! sub-command. `document` and `link` sub-commands run through the existing
//! native record command (`PgLegalRecords`); `create` is written here with
//! the retained record/subtype/member/event inserts and a `legal.create`
//! receipt, because the native record command has no create action yet.
use crate::{
    adapters::{
        legal_records_use_cases::{LegalRecordsPorts, legal_command},
        postgres_legal_records::PgLegalRecords,
        postgres_operations::PgLegalOperations,
    },
    application::{
        operations::{LegalOperationsPorts, OperationsError, OperationsFuture},
        operations_write::{
            CommitRevision, LegalWriteAction, LegalWriteOperationsPorts,
            execute_import_commit_command,
            execute_request_convert_command, execute_revision_create_command,
            execute_template_apply_command,
        },
    },
    domain::{
        auxiliary::LegalAuxiliaryActor,
        legal_records::{LegalRecord, LegalRecordsActor, not_found, sha256_hex},
        operations_write::{CREATE_OPERATION, EDIT_PERMISSION, REVISION_OPERATION},
    },
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use std::collections::BTreeSet;

pub struct PgLegalOperationsWrite<'c> {
    connection: &'c mut PgConnection,
    records_actor: LegalRecordsActor,
    now: i64,
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

fn require_create(actor: &LegalAuxiliaryActor) -> Result<(), BusinessError> {
    if actor.can("legal.create") {
        Ok(())
    } else {
        Err(forbidden(
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        ))
    }
}

fn receipt_owner_matches(
    saved_actor: Option<&str>,
    saved_authority: Option<&str>,
    actor: &LegalAuxiliaryActor,
) -> bool {
    let Some(value) = saved_authority
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
    else {
        return false;
    };
    let Some(authority) = value.as_object() else {
        return false;
    };
    let required = |key: &str, expected: &str| {
        authority.get(key).and_then(Value::as_str) == Some(expected)
    };
    let optional = |key: &str, expected: Option<&str>| match (authority.get(key), expected) {
        (Some(Value::Null), None) => true,
        (Some(Value::String(actual)), Some(expected)) => actual.as_str() == expected,
        _ => false,
    };
    saved_actor == Some(actor.user_id.as_str())
        && required("companyId", actor.company_id.as_str())
        && required("userId", actor.user_id.as_str())
        && required("assignmentId", actor.assignment_id.as_str())
        && required("role", &actor.role)
        && optional(
            "branchId",
            actor.branch_id.as_ref().map(|value| value.as_str()),
        )
        && optional(
            "departmentId",
            actor.department_id.as_ref().map(|value| value.as_str()),
        )
}

fn short_hash(value: &str) -> String {
    sha256_hex(value.as_bytes())[..32].to_owned()
}

async fn require_transaction(connection: &mut PgConnection) -> Result<(), OperationsError> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("LEGAL_OWNER_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("LEGAL_SERIALIZABLE_TRANSACTION_REQUIRED").into());
    }
    Ok(())
}

/// The auxiliary actor carries no Holding slug or session actor JSON. The
/// slug is supplied by composition at the pool entry; `actor_json` is
/// rebuilt minimally and is read by `PgLegalRecords` only on the
/// `document.inspect` job path, which these actions never use.
pub(crate) fn records_actor(actor: &LegalAuxiliaryActor, holding_slug: &str) -> LegalRecordsActor {
    LegalRecordsActor {
        holding_id: actor.holding_id.clone(),
        holding_slug: holding_slug.to_owned(),
        company_id: actor.company_id.clone(),
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        role: actor.role.clone(),
        permissions: actor.permissions.iter().cloned().collect::<BTreeSet<_>>(),
        actor_json: json!({
            "userId": actor.user_id.as_str(),
            "name": "",
            "email": "",
            "assignmentId": actor.assignment_id.as_str(),
            "role": actor.role,
            "companyId": actor.company_id.as_str(),
            "branchId": actor.branch_id.as_ref().map(|v| v.as_str()),
            "departmentId": actor.department_id.as_ref().map(|v| v.as_str()),
            "holdingId": actor.holding_id.as_str(),
            "holdingSlug": holding_slug,
        })
        .to_string(),
    }
}

impl<'c> PgLegalOperationsWrite<'c> {
    pub fn new(
        connection: &'c mut PgConnection,
        actor: &LegalAuxiliaryActor,
        holding_slug: &str,
        now: i64,
    ) -> Self {
        Self {
            connection,
            records_actor: records_actor(actor, holding_slug),
            now,
        }
    }

    pub fn connection(&mut self) -> &mut PgConnection {
        self.connection
    }

    async fn ready(&mut self) -> Result<(), OperationsError> {
        require_transaction(self.connection).await
    }

    async fn enabled(&mut self, company: &str) -> Result<bool, OperationsError> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM legal_settings WHERE company_id=$1 AND enabled=true)",
        )
        .bind(company)
        .fetch_one(&mut *self.connection)
        .await?)
    }

    async fn eligible(
        &mut self,
        actor: &LegalRecordsActor,
        user: &str,
    ) -> Result<bool, OperationsError> {
        Ok(
            sqlx::query_scalar::<_, bool>("SELECT legal_person_eligible($1,$2,$3,$4,NULL)")
                .bind(actor.company_id.as_str())
                .bind(user)
                .bind(actor.branch_id.as_ref().map(|v| v.as_str()))
                .bind(actor.department_id.as_ref().map(|v| v.as_str()))
                .fetch_one(&mut *self.connection)
                .await?,
        )
    }

    pub(crate) fn subtype_table(kind: &str) -> Option<&'static str> {
        Some(match kind {
            "request" => "legal_requests",
            "matter" => "legal_matters",
            "contract" => "legal_contracts",
            "obligation" => "legal_obligations",
            "compliance" => "legal_compliance",
            "license" => "legal_licenses",
            "corporate" => "legal_corporate",
            "ip" => "legal_ip_assets",
            "privacy" => "legal_privacy",
            "counsel" => "legal_counsel",
            "template" => "legal_templates",
            "rule" => "legal_rules",
            _ => return None,
        })
    }
}

impl LegalWriteOperationsPorts for PgLegalOperationsWrite<'_> {
    fn access<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        permission: &'a str,
    ) -> OperationsFuture<'a, LegalRecord> {
        Box::pin(async move {
            self.ready().await?;
            if !actor.can(permission) {
                return Err(forbidden(
                    "PERMISSION_REQUIRED",
                    "Your selected role does not grant this permission.",
                )
                .into());
            }
            let source = {
                let mut ports =
                    PgLegalRecords::with_now(&mut *self.connection, None, None, self.now);
                ports.source(&self.records_actor, id).await?
            };
            if permission != "legal.read" && !source.enabled {
                return Err(conflict(
                    "LEGAL_DISABLED",
                    "Legal is read-only until enabled for this Company.",
                )
                .into());
            }
            if permission == EDIT_PERMISSION && !source.editor {
                return Err(forbidden(
                    "LEGAL_EDITOR_REQUIRED",
                    "An editor membership is required.",
                )
                .into());
            }
            let mut item = source.item;
            item.data = source.data;
            Ok(item)
        })
    }

    fn create_record<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        item: &'a Value,
        now: i64,
    ) -> OperationsFuture<'a, Value> {
        Box::pin(async move {
            self.ready().await?;
            require_create(actor).map_err(OperationsError::from)?;
            let saved: Option<(Option<String>, Option<String>)> = sqlx::query_as(
                "SELECT actor_id,authority_json FROM command_receipts WHERE command_id=$1 FOR UPDATE",
            )
            .bind(key.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            if let Some((saved_actor, saved_authority)) = saved
                && !receipt_owner_matches(
                    saved_actor.as_deref(),
                    saved_authority.as_deref(),
                    actor,
                )
            {
                return Err(not_found().into());
            }
            {
                let mut ops = PgLegalOperations::new(&mut *self.connection);
                if let Some(prior) = ops
                    .replay(
                        actor,
                        key,
                        request_hash,
                        CREATE_OPERATION,
                        key.as_str(),
                        &Value::Null,
                    )
                    .await?
                {
                    return Ok(prior);
                }
            }
            let company = actor.company_id.as_str();
            if !self.enabled(company).await? {
                return Err(
                    conflict("LEGAL_DISABLED", "Enable Legal for this Company first.").into(),
                );
            }
            let text = |field: &str| -> String {
                item.get(field)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            let kind = text("kind");
            let owner_id = text("ownerId");
            let data = item.get("data").cloned().unwrap_or_else(|| json!({}));
            let records = self.records_actor.clone();
            if !self.eligible(&records, &owner_id).await? {
                return Err(BusinessError::new(
                    FailureKind::InvalidInput,
                    "LEGAL_INVALID",
                    "Choose an active person with access to this Company and record scope.",
                )
                .into());
            }
            if kind == "obligation"
                && let Some(escalation) = data.get("escalationOwner").and_then(Value::as_str)
                && escalation != owner_id
                && !self.eligible(&records, escalation).await?
            {
                return Err(BusinessError::new(
                    FailureKind::InvalidInput,
                    "LEGAL_INVALID",
                    "Choose an active person with access to this Company and record scope.",
                )
                .into());
            }
            let requester = actor.is_requester();
            if requester {
                let advice = match data.get("advice") {
                    Some(Value::String(text)) => !text.is_empty(),
                    Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
                    Some(_) => true,
                    None => false,
                };
                if kind != "request" || owner_id != actor.user_id.as_str() || advice {
                    return Err(forbidden(
                        "LEGAL_REQUESTER_SCOPE",
                        "Create a request owned by you; the Legal team records advice.",
                    )
                    .into());
                }
                let manager: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) assignments \
                     WHERE company_id=$1 AND role='legal_manager' \
                       AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
                       AND legal_person_eligible(company_id,user_id,$2,$3,'legal.review'))",
                )
                .bind(company)
                .bind(actor.branch_id.as_ref().map(|v| v.as_str()))
                .bind(actor.department_id.as_ref().map(|v| v.as_str()))
                .fetch_one(&mut *self.connection)
                .await?;
                if !manager {
                    return Err(conflict(
                        "LEGAL_ROUTING_UNAVAILABLE",
                        "A current Legal Manager must be assigned to this Company before requests can be submitted.",
                    )
                    .into());
                }
            }
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("legal:{company}"))
                .execute(&mut *self.connection)
                .await?;
            let table = Self::subtype_table(&kind).ok_or_else(|| {
                OperationsError::from(BusinessError::new(
                    FailureKind::InvalidInput,
                    "LEGAL_INVALID",
                    "Choose a record kind.",
                ))
            })?;
            let due_date = item
                .get("dueDate")
                .and_then(Value::as_str)
                .map(str::to_owned);
            sqlx::query(
                "INSERT INTO legal_items(id,company_id,branch_id,department_id,kind,title,description,\
                 classification,country,jurisdiction,language,currency,timezone,priority,due_date,owner_id,created_by,created_at,updated_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19)",
            )
            .bind(key.as_str())
            .bind(company)
            .bind(actor.branch_id.as_ref().map(|v| v.as_str()))
            .bind(actor.department_id.as_ref().map(|v| v.as_str()))
            .bind(&kind)
            .bind(text("title"))
            .bind(text("description"))
            .bind(text("classification"))
            .bind(text("country"))
            .bind(text("jurisdiction"))
            .bind(text("language"))
            .bind(text("currency"))
            .bind(text("timezone"))
            .bind(text("priority"))
            .bind(due_date)
            .bind(&owner_id)
            .bind(actor.user_id.as_str())
            .bind(now)
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            sqlx::query(AssertSqlSafe(format!(
                "INSERT INTO {table} VALUES($1,$2::jsonb)"
            )))
            .bind(key.as_str())
            .bind(data.to_string())
            .execute(&mut *self.connection)
            .await?;
            for member in [actor.user_id.as_str(), owner_id.as_str()] {
                sqlx::query("INSERT INTO legal_members VALUES($1,$2,'edit')")
                    .bind(key.as_str())
                    .bind(member)
                    .execute(&mut *self.connection)
                    .await?;
                if member == owner_id.as_str() {
                    break;
                }
            }
            if requester {
                sqlx::query(
                    "INSERT INTO legal_members(item_id,user_id,access) \
                     SELECT DISTINCT $1,user_id,'edit' FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) assignments \
                     WHERE company_id=$2 AND role='legal_manager' \
                       AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
                       AND legal_person_eligible(company_id,user_id,$3,$4,'legal.review') \
                     ON CONFLICT DO NOTHING",
                )
                .bind(key.as_str())
                .bind(company)
                .bind(actor.branch_id.as_ref().map(|v| v.as_str()))
                .bind(actor.department_id.as_ref().map(|v| v.as_str()))
                .execute(&mut *self.connection)
                .await?;
            }
            sqlx::query(
                "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) \
                 VALUES($1,$2,'created',$3,'',1,$4)",
            )
            .bind(format!("legal-event-{}", short_hash(key.as_str())))
            .bind(key.as_str())
            .bind(actor.user_id.as_str())
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            let result = json!({"id": key.as_str(), "version": 1});
            let mut ops = PgLegalOperations::new(&mut *self.connection);
            ops.commit(
                actor,
                key,
                request_hash,
                CREATE_OPERATION,
                key.as_str(),
                1,
                result,
                now,
            )
            .await
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn document_record<'a>(
        &'a mut self,
        _actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        id: &'a str,
        expected_version: i64,
        name: &'a str,
        body: &'a str,
        now: i64,
    ) -> OperationsFuture<'a, Value> {
        Box::pin(async move {
            self.ready().await?;
            let raw = json!({
                "action": "document",
                "id": id,
                "expectedVersion": expected_version,
                "name": name,
                "body": body,
            });
            let mut ports = PgLegalRecords::with_now(&mut *self.connection, None, None, now);
            legal_command(&mut ports, &self.records_actor, key, request_hash, &raw).await
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn link_records<'a>(
        &'a mut self,
        _actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        id: &'a str,
        expected_version: i64,
        target_id: &'a str,
        relation: &'a str,
        now: i64,
    ) -> OperationsFuture<'a, Value> {
        Box::pin(async move {
            self.ready().await?;
            let raw = json!({
                "action": "link",
                "id": id,
                "expectedVersion": expected_version,
                "targetId": target_id,
                "relation": relation,
            });
            let mut ports = PgLegalRecords::with_now(&mut *self.connection, None, None, now);
            legal_command(&mut ports, &self.records_actor, key, request_hash, &raw).await
        })
    }

    fn derived_link<'a>(
        &'a mut self,
        _actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        template_id: &'a str,
    ) -> OperationsFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO legal_links(source_id,target_id,relation) VALUES($1,$2,'derived') \
                 ON CONFLICT DO NOTHING",
            )
            .bind(id)
            .bind(template_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn replay<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        raw: &'a Value,
    ) -> OperationsFuture<'a, Option<Value>> {
        Box::pin(async move {
            self.ready().await?;
            let mut ops = PgLegalOperations::new(&mut *self.connection);
            ops.replay(actor, key, request_hash, operation, aggregate, raw)
                .await
        })
    }

    fn commit_revision<'a>(
        &'a mut self,
        req: CommitRevision<'a>,
    ) -> OperationsFuture<'a, Value> {
        let CommitRevision {
            actor,
            key,
            request_hash,
            aggregate,
            version,
            result,
            now,
        } = req;
        Box::pin(async move {
            self.ready().await?;
            let current: Option<i64> = sqlx::query_scalar(
                "SELECT version::bigint FROM legal_items WHERE id=$1 AND company_id=$2 FOR UPDATE",
            )
            .bind(aggregate)
            .bind(actor.company_id.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            match current {
                None => {
                    return Err(BusinessError::new(
                        FailureKind::NotFound,
                        "LEGAL_NOT_FOUND",
                        "Legal record unavailable.",
                    )
                    .into());
                }
                Some(found) if found != version => {
                    return Err(conflict(
                        "LEGAL_VERSION_CONFLICT",
                        "This record changed. Refresh before saving.",
                    )
                    .into());
                }
                Some(_) => {}
            }
            let mut ops = PgLegalOperations::new(&mut *self.connection);
            ops.commit(
                actor,
                key,
                request_hash,
                REVISION_OPERATION,
                aggregate,
                version,
                result,
                now,
            )
            .await
        })
    }
}

/// Composition entry point for the four write-composing actions: one
/// serializable Holding transaction for the whole composition.
#[allow(clippy::too_many_arguments)]
pub async fn execute_operations_write(
    pool: &DatabasePool,
    actor: &LegalAuxiliaryActor,
    holding_slug: &str,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, OperationsError> {
    let action = LegalWriteAction::parse(raw).map_err(OperationsError::from)?;
    let pool = pool.clone();
    let actor = actor.clone();
    let holding_slug = holding_slug.to_owned();
    let key = key.clone();
    let request_hash = request_hash.to_owned();
    let raw = raw.clone();
    PgUnitOfWork::new(pool)
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let holding_slug = holding_slug.clone();
            let key = key.clone();
            let request_hash = request_hash.clone();
            let raw = raw.clone();
            Box::pin(async move {
                let mut ports = PgLegalOperationsWrite::new(connection, &actor, &holding_slug, now);
                match action {
                    LegalWriteAction::ImportCommit => {
                        execute_import_commit_command(
                            &mut ports,
                            &actor,
                            &key,
                            &request_hash,
                            &raw,
                            now,
                        )
                        .await
                    }
                    LegalWriteAction::TemplateApply => {
                        execute_template_apply_command(
                            &mut ports,
                            &actor,
                            &key,
                            &request_hash,
                            &raw,
                            now,
                        )
                        .await
                    }
                    LegalWriteAction::RequestConvert => {
                        execute_request_convert_command(
                            &mut ports,
                            &actor,
                            &key,
                            &request_hash,
                            &raw,
                            now,
                        )
                        .await
                    }
                    LegalWriteAction::RevisionCreate => {
                        execute_revision_create_command(
                            &mut ports,
                            &actor,
                            &key,
                            &request_hash,
                            &raw,
                            now,
                        )
                        .await
                    }
                }
            })
        })
        .await
}

/// Capture-free construction helper for composition. The connection must
/// already be inside the caller's serializable Legal/Holding transaction.
pub fn legal_operations_write<'c>(
    connection: &'c mut PgConnection,
    actor: &LegalAuxiliaryActor,
    holding_slug: &str,
    now: i64,
) -> PgLegalOperationsWrite<'c> {
    PgLegalOperationsWrite::new(connection, actor, holding_slug, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, HoldingId, RecordId, UserId,
    };

    fn actor() -> LegalAuxiliaryActor {
        LegalAuxiliaryActor {
            user_id: UserId::new("user").unwrap(),
            assignment_id: AssignmentId::new("assignment").unwrap(),
            holding_id: HoldingId::new("holding").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: None,
            department_id: None,
            role: "legal_manager".to_owned(),
            permissions: Vec::new(),
        }
    }

    #[test]
    fn receipt_owner_matches_only_the_stored_actor() {
        let stored = r#"{"companyId":"company","branchId":null,"departmentId":null,"role":"legal_manager","userId":"user","assignmentId":"assignment"}"#;
        assert!(receipt_owner_matches(Some("user"), Some(stored), &actor()));
        assert!(!receipt_owner_matches(
            Some("other-user"),
            Some(stored),
            &actor()
        ));
        assert!(!receipt_owner_matches(None, Some(stored), &actor()));
        assert!(!receipt_owner_matches(Some("user"), None, &actor()));
        assert!(!receipt_owner_matches(
            Some("user"),
            Some("not-json"),
            &actor()
        ));
        let mut foreign = actor();
        foreign.user_id = UserId::new("other-user").unwrap();
        assert!(!receipt_owner_matches(Some("user"), Some(stored), &foreign));
        let mut foreign = actor();
        foreign.company_id = CompanyId::new("other-company").unwrap();
        assert!(!receipt_owner_matches(Some("user"), Some(stored), &foreign));
        let mut foreign = actor();
        foreign.assignment_id = AssignmentId::new("other-assignment").unwrap();
        assert!(!receipt_owner_matches(Some("user"), Some(stored), &foreign));
        let mut foreign = actor();
        foreign.branch_id = Some(RecordId::new("branch").unwrap());
        assert!(!receipt_owner_matches(Some("user"), Some(stored), &foreign));
    }

    #[test]
    fn require_create_rejects_edit_only_actor() {
        let mut edit = actor();
        edit.permissions = vec!["legal.edit".to_owned()];
        assert_eq!(require_create(&edit).unwrap_err().code, "PERMISSION_REQUIRED");
        let mut granted = actor();
        assert!(require_create(&granted).is_err());
        granted.permissions = vec!["legal.create".to_owned()];
        assert!(require_create(&granted).is_ok());
    }
}
