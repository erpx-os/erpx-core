//! PostgreSQL adapter for the native Legal upload subpaths.
//!
//! Staging runs first on the pool through the composition-bound Files
//! ports ([`LegalUploadStagingPorts`]), exactly as the retained route
//! stages before the native command. The record write then runs in one
//! caller-supplied serializable Holding transaction through the
//! existing records command (`document.import`, `executed.import`,
//! `document.inspect` over `PgLegalRecords`), so receipt, audit and
//! outbox semantics stay single-sourced. The inspection source lookup
//! is the retained company-scoped document-to-item join.
//!
//! Purchase admission re-applies the retained
//! `withLegalPurchasedCommand` capability scopes in the same unit
//! before the records command: `document.import` and the inspection
//! queue are new-work, `executed.import` settles existing work, a
//! replayed command falls back to history, and inspection also keeps
//! the retained document-access history admission. Disabled
//! enforcement never gates; any other mode without the
//! composition-bound controls port fails closed, mirroring the
//! auxiliary reads.
use crate::{
    adapters::{
        legal_records_use_cases::legal_command, postgres_legal_records::PgLegalRecords,
        postgres_operations_write::records_actor,
    },
    application::{
        auxiliary::LegalPurchaseControlsPort,
        legal_uploads::{
            DocumentUploadCommand, ExecutedCopyCommand, LegalUploadPorts,
            LegalUploadStagingPorts, execute_document_upload_command,
            execute_executed_copy_command, execute_inspect_command,
        },
        operations::{OperationsError, OperationsFuture},
    },
    domain::{
        auxiliary::{AiHistoryPurchaseMode, LegalAuxiliaryActor, resolve_ai_history_purchase_mode},
        legal_records::sha256_hex,
        record_policy::legal_kind_capability,
    },
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row};
use std::sync::Arc;

pub struct PgLegalUploads<'c> {
    connection: &'c mut PgConnection,
    holding_slug: String,
    now: i64,
    purchase_controls: Option<Arc<dyn LegalPurchaseControlsPort>>,
    purchase_mode: Option<AiHistoryPurchaseMode>,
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

impl<'c> PgLegalUploads<'c> {
    pub fn new(connection: &'c mut PgConnection, holding_slug: &str, now: i64) -> Self {
        Self {
            connection,
            holding_slug: holding_slug.to_owned(),
            now,
            purchase_controls: None,
            purchase_mode: None,
        }
    }

    /// Composition binds the commercial purchase-controls derivation for
    /// the upload command scopes. Without it, a non-disabled enforcement
    /// mode fails closed; disabled mode never reads it.
    pub fn with_purchase_controls(mut self, controls: Arc<dyn LegalPurchaseControlsPort>) -> Self {
        self.purchase_controls = Some(controls);
        self
    }

    /// Composition (or a test) may pin the purchase mode instead of
    /// resolving it from the trusted process environment at write time.
    pub fn with_purchase_mode(mut self, mode: AiHistoryPurchaseMode) -> Self {
        self.purchase_mode = Some(mode);
        self
    }

    pub fn connection(&mut self) -> &mut PgConnection {
        self.connection
    }

    async fn ready(&mut self) -> Result<(), OperationsError> {
        require_transaction(self.connection).await
    }

    /// Retained purchase controls for one upload write. Disabled
    /// enforcement omits them (TS `undefined`); any other mode needs the
    /// composition-bound commercial derivation and fails closed without
    /// it. Mode resolution mirrors the auxiliary reads.
    async fn purchase_controls_value(
        &mut self,
        actor: &LegalAuxiliaryActor,
    ) -> Result<Option<Value>, OperationsError> {
        let mode = match self.purchase_mode {
            Some(mode) => Ok(mode),
            None => resolve_ai_history_purchase_mode(
                std::env::var("ERPX_LEGAL_PACKAGE_ENFORCEMENT")
                    .ok()
                    .as_deref(),
                std::env::var("ERPX_ENVIRONMENT").ok().as_deref(),
            ),
        }?;
        if mode == AiHistoryPurchaseMode::Disabled {
            return Ok(None);
        }
        let controls = self.purchase_controls.clone().ok_or_else(|| {
            OperationsError::from(BusinessError::new(
                FailureKind::Unavailable,
                "LEGAL_PURCHASES_UNAVAILABLE",
                "Legal purchase controls are unavailable in this runtime.",
            ))
        })?;
        Ok(Some(controls.controls(&mut *self.connection, actor).await?))
    }

    /// Re-apply the retained `withLegalPurchasedCommand` scopes for one
    /// upload action in this unit, before the records command runs. A
    /// receipt already stored under this key and hash is a replay, so
    /// its purpose falls back to history exactly as retained. A missing
    /// item skips the gate so the records source keeps its own
    /// not-found precedence; permission and version checks stay with
    /// the records command.
    async fn require_purchased_upload(
        &mut self,
        actor: &LegalAuxiliaryActor,
        key: &CommandKey,
        request_hash: &str,
        raw: &Value,
    ) -> Result<(), OperationsError> {
        let action = raw
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let item_id = raw.get("id").and_then(Value::as_str).unwrap_or_default();
        let controls = self.purchase_controls_value(actor).await?;
        let Some(controls) = controls.as_ref() else {
            return Ok(());
        };
        let kind: Option<String> = sqlx::query_scalar::<_, String>(
            "SELECT kind FROM legal_items WHERE id=$1 AND company_id=$2",
        )
        .bind(item_id)
        .bind(actor.company_id.as_str())
        .fetch_optional(&mut *self.connection)
        .await?;
        let Some(kind) = kind else {
            return Ok(());
        };
        let saved: Option<String> = sqlx::query_scalar::<_, String>(
            "SELECT request_hash FROM command_receipts WHERE command_id=$1 FOR UPDATE",
        )
        .bind(key.as_str())
        .fetch_optional(&mut *self.connection)
        .await?;
        let replayed = saved.as_deref() == Some(request_hash);
        let kind_capability = legal_kind_capability(&kind)?;
        let requirements = upload_purchase_requirements(action, kind_capability, replayed);
        require_purchase_purpose(Some(controls), &requirements).map_err(OperationsError::from)
    }

    async fn command(
        &mut self,
        actor: &LegalAuxiliaryActor,
        key: &CommandKey,
        request_hash: &str,
        raw: &Value,
    ) -> Result<Value, OperationsError> {
        self.ready().await?;
        self.require_purchased_upload(actor, key, request_hash, raw)
            .await?;
        let records = records_actor(actor, &self.holding_slug);
        let mut ports = PgLegalRecords::with_now(&mut *self.connection, None, None, self.now);
        legal_command(&mut ports, &records, key, request_hash, raw)
            .await
            .map_err(|error| match error {
                crate::adapters::legal_records_use_cases::LegalRecordsError::Business(business) => {
                    OperationsError::from(business)
                }
                crate::adapters::legal_records_use_cases::LegalRecordsError::Persistence(
                    persistence,
                ) => OperationsError::from(persistence),
            })
    }
}

impl LegalUploadPorts for PgLegalUploads<'_> {
    #[allow(clippy::too_many_arguments)]
    fn document_import<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        id: &'a str,
        expected_version: i64,
        attachment_link_id: &'a str,
        name: &'a str,
    ) -> OperationsFuture<'a, Value> {
        Box::pin(async move {
            let raw = json!({
                "action": "document.import",
                "id": id,
                "expectedVersion": expected_version,
                "attachmentLinkId": attachment_link_id,
                "name": name,
            });
            self.command(actor, key, request_hash, &raw).await
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn executed_import<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        id: &'a str,
        expected_version: i64,
        attachment_link_id: &'a str,
        metadata: &'a Value,
    ) -> OperationsFuture<'a, Value> {
        Box::pin(async move {
            let raw = json!({
                "action": "executed.import",
                "id": id,
                "expectedVersion": expected_version,
                "attachmentLinkId": attachment_link_id,
                "metadata": metadata,
            });
            self.command(actor, key, request_hash, &raw).await
        })
    }

    fn inspection_source<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        document_id: &'a str,
    ) -> OperationsFuture<'a, Option<(String, i64)>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT i.id AS item_id,i.version::bigint AS item_version \
                 FROM legal_documents d JOIN legal_items i ON i.id=d.item_id \
                 WHERE d.id=$1 AND i.company_id=$2",
            )
            .bind(document_id)
            .bind(actor.company_id.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<(String, i64), OperationsError>((
                    row.try_get::<String, _>("item_id")?,
                    row.try_get::<i64, _>("item_version")?,
                ))
            })
            .transpose()})
    }

    #[allow(clippy::too_many_arguments)]
    fn inspect<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        item_id: &'a str,
        expected_version: i64,
        document_id: &'a str,
        kind: &'a str,
    ) -> OperationsFuture<'a, Value> {
        Box::pin(async move {
            let raw = json!({
                "action": "document.inspect",
                "id": item_id,
                "expectedVersion": expected_version,
                "documentId": document_id,
                "kind": kind,
            });
            self.command(actor, key, request_hash, &raw).await
        })
    }
}

/// Deterministic receipt hash over the records command the adapter will
/// run, so a lost-response retry replays against the same receipt the
/// retained route's native command stored.
fn command_hash(raw: &Value) -> String {
    sha256_hex(serde_json::to_string(raw).unwrap_or_default().as_bytes())
}

/// Composition entry point for `POST /legal/upload/{id}`: stage the raw
/// bytes through the Files ports, then import in one Holding unit.
#[allow(clippy::too_many_arguments)]
pub async fn execute_document_upload(
    pool: &DatabasePool,
    staging: Arc<dyn LegalUploadStagingPorts>,
    actor: &LegalAuxiliaryActor,
    holding_slug: &str,
    key: &CommandKey,
    id: &str,
    expected_version: i64,
    name: &str,
    media_type: &str,
    bytes: &[u8],
    now: i64,
) -> Result<Value, BusinessError> {
    execute_document_upload_with_purchase_controls(
        pool,
        staging,
        actor,
        holding_slug,
        key,
        id,
        expected_version,
        name,
        media_type,
        bytes,
        now,
        None,
    )
    .await
}

/// [`execute_document_upload`] with the composition-bound purchase
/// controls for the retained new-work scopes.
#[allow(clippy::too_many_arguments)]
pub async fn execute_document_upload_with_purchase_controls(
    pool: &DatabasePool,
    staging: Arc<dyn LegalUploadStagingPorts>,
    actor: &LegalAuxiliaryActor,
    holding_slug: &str,
    key: &CommandKey,
    id: &str,
    expected_version: i64,
    name: &str,
    media_type: &str,
    bytes: &[u8],
    now: i64,
    purchase_controls: Option<Arc<dyn LegalPurchaseControlsPort>>,
) -> Result<Value, BusinessError> {
    let component_ref = format!("document:{}", key.as_str());
    let attachment_link_id = staging
        .stage(
            pool,
            actor,
            &component_ref,
            id,
            expected_version,
            name,
            media_type,
            bytes,
            key.as_str(),
        )
        .await?;
    let raw = json!({
        "action": "document.import",
        "id": id,
        "expectedVersion": expected_version,
        "attachmentLinkId": attachment_link_id,
        "name": name,
    });
    let request_hash = command_hash(&raw);
    let pool = pool.clone();
    let actor = actor.clone();
    let holding_slug = holding_slug.to_owned();
    let key = key.clone();
    let id = id.to_owned();
    let name = name.to_owned();
    PgUnitOfWork::new(pool)
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let holding_slug = holding_slug.clone();
            let key = key.clone();
            let id = id.clone();
            let name = name.clone();
            let purchase_controls = purchase_controls.clone();
            let request_hash = request_hash.clone();
            let attachment_link_id = attachment_link_id.clone();
            Box::pin(async move {
                let mut ports = PgLegalUploads::new(connection, &holding_slug, now);
                if let Some(controls) = purchase_controls {
                    ports = ports.with_purchase_controls(controls);
                }
                execute_document_upload_command(
                    &mut ports,
                    DocumentUploadCommand {
                        actor: &actor,
                        key: &key,
                        request_hash: &request_hash,
                        id: &id,
                        expected_version,
                        attachment_link_id: &attachment_link_id,
                        name: &name,
                    },
                )
                .await
            })
        })
        .await
        .map_err(legal_uploads_business_error)
}

/// Composition entry point for `POST /legal/items/{id}/executed-copies`.
#[allow(clippy::too_many_arguments)]
pub async fn execute_executed_copy_upload(
    pool: &DatabasePool,
    staging: Arc<dyn LegalUploadStagingPorts>,
    actor: &LegalAuxiliaryActor,
    holding_slug: &str,
    key: &CommandKey,
    id: &str,
    expected_version: i64,
    metadata: &Value,
    name: &str,
    media_type: &str,
    bytes: &[u8],
    now: i64,
) -> Result<Value, BusinessError> {
    execute_executed_copy_upload_with_purchase_controls(
        pool,
        staging,
        actor,
        holding_slug,
        key,
        id,
        expected_version,
        metadata,
        name,
        media_type,
        bytes,
        now,
        None,
    )
    .await
}

/// [`execute_executed_copy_upload`] with the composition-bound purchase
/// controls for the retained settle-existing scopes.
#[allow(clippy::too_many_arguments)]
pub async fn execute_executed_copy_upload_with_purchase_controls(
    pool: &DatabasePool,
    staging: Arc<dyn LegalUploadStagingPorts>,
    actor: &LegalAuxiliaryActor,
    holding_slug: &str,
    key: &CommandKey,
    id: &str,
    expected_version: i64,
    metadata: &Value,
    name: &str,
    media_type: &str,
    bytes: &[u8],
    now: i64,
    purchase_controls: Option<Arc<dyn LegalPurchaseControlsPort>>,
) -> Result<Value, BusinessError> {
    let component_ref = format!("executed:{}", key.as_str());
    let attachment_link_id = staging
        .stage(
            pool,
            actor,
            &component_ref,
            id,
            expected_version,
            name,
            media_type,
            bytes,
            key.as_str(),
        )
        .await?;
    let raw = json!({
        "action": "executed.import",
        "id": id,
        "expectedVersion": expected_version,
        "attachmentLinkId": attachment_link_id,
        "metadata": metadata,
    });
    let request_hash = command_hash(&raw);
    let pool = pool.clone();
    let actor = actor.clone();
    let holding_slug = holding_slug.to_owned();
    let key = key.clone();
    let id = id.to_owned();
    let metadata = metadata.clone();
    PgUnitOfWork::new(pool)
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let holding_slug = holding_slug.clone();
            let key = key.clone();
            let id = id.clone();
            let metadata = metadata.clone();
            let purchase_controls = purchase_controls.clone();
            let request_hash = request_hash.clone();
            let attachment_link_id = attachment_link_id.clone();
            Box::pin(async move {
                let mut ports = PgLegalUploads::new(connection, &holding_slug, now);
                if let Some(controls) = purchase_controls {
                    ports = ports.with_purchase_controls(controls);
                }
                execute_executed_copy_command(
                    &mut ports,
                    ExecutedCopyCommand {
                        actor: &actor,
                        key: &key,
                        request_hash: &request_hash,
                        id: &id,
                        expected_version,
                        attachment_link_id: &attachment_link_id,
                        metadata: &metadata,
                    },
                )
                .await
            })
        })
        .await
        .map_err(legal_uploads_business_error)
}

/// Composition entry point for `POST /legal/documents/{id}/ocr|verify`.
pub async fn execute_document_inspect(
    pool: &DatabasePool,
    actor: &LegalAuxiliaryActor,
    holding_slug: &str,
    key: &CommandKey,
    document_id: &str,
    kind: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    execute_document_inspect_with_purchase_controls(DocumentInspect {
        pool,
        actor,
        holding_slug,
        key,
        document_id,
        kind,
        now,
        purchase_controls: None,
    })
    .await
}

pub struct DocumentInspect<'a> {
    pub pool: &'a DatabasePool,
    pub actor: &'a LegalAuxiliaryActor,
    pub holding_slug: &'a str,
    pub key: &'a CommandKey,
    pub document_id: &'a str,
    pub kind: &'a str,
    pub now: i64,
    pub purchase_controls: Option<Arc<dyn LegalPurchaseControlsPort>>,
}

/// [`execute_document_inspect`] with the composition-bound purchase
/// controls for the retained history and new-work scopes.
pub async fn execute_document_inspect_with_purchase_controls(
    req: DocumentInspect<'_>,
) -> Result<Value, BusinessError> {
    let DocumentInspect {
        pool,
        actor,
        holding_slug,
        key,
        document_id,
        kind,
        now,
        purchase_controls,
    } = req;
    let raw = json!({
        "action": "document.inspect",
        "documentId": document_id,
        "kind": kind,
    });
    let request_hash = command_hash(&raw);
    let pool = pool.clone();
    let actor = actor.clone();
    let holding_slug = holding_slug.to_owned();
    let key = key.clone();
    let document_id = document_id.to_owned();
    let kind = kind.to_owned();
    PgUnitOfWork::new(pool)
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let holding_slug = holding_slug.clone();
            let key = key.clone();
            let document_id = document_id.clone();
            let kind = kind.clone();
            let purchase_controls = purchase_controls.clone();
            let request_hash = request_hash.clone();
            Box::pin(async move {
                let mut ports = PgLegalUploads::new(connection, &holding_slug, now);
                if let Some(controls) = purchase_controls {
                    ports = ports.with_purchase_controls(controls);
                }
                execute_inspect_command(
                    &mut ports,
                    &actor,
                    &key,
                    &request_hash,
                    &document_id,
                    &kind,
                )
                .await
            })
        })
        .await
        .map_err(legal_uploads_business_error)
}

/// Capture-free construction helper for composition.
pub fn legal_uploads<'a>(
    connection: &'a mut PgConnection,
    holding_slug: &str,
    now: i64,
) -> PgLegalUploads<'a> {
    PgLegalUploads::new(connection, holding_slug, now)
}

/// Retained purchase scopes `(capability, controls flag)` for one upload
/// action: the item-kind capability plus `legal.documents`, at new-work
/// purpose for `document.import` and inspection, settle-existing for
/// `executed.import`, and history for every scope on a replay.
/// Inspection also carries the retained document-access history
/// admission ahead of its queue scopes.
fn upload_purchase_requirements(
    action: &str,
    kind_capability: &'static str,
    replayed: bool,
) -> Vec<(&'static str, &'static str)> {
    let scopes = [kind_capability, "legal.documents"];
    if replayed {
        return scopes.into_iter().map(|scope| (scope, "history")).collect();
    }
    let purpose = if action == "executed.import" {
        "settleExisting"
    } else {
        "newWork"
    };
    let mut requirements: Vec<(&'static str, &'static str)> = Vec::new();
    if action == "document.inspect" {
        requirements.extend(scopes.into_iter().map(|scope| (scope, "history")));
    }
    requirements.extend(scopes.into_iter().map(|scope| (scope, purpose)));
    requirements
}

/// Pure form of the retained upload purchase check: absent controls admit
/// (disabled enforcement), present controls must allow every required
/// `(capability, flag)` scope, and a missing capability entry never
/// allows it. History failures keep the retained read message; work
/// failures keep the retained package message, using the port-supplied
/// decision code when it is one of the retained denial codes.
fn require_purchase_purpose(
    controls: Option<&Value>,
    requirements: &[(&str, &str)],
) -> Result<(), BusinessError> {
    let Some(controls) = controls else {
        return Ok(());
    };
    for (capability, flag) in requirements {
        let entry = controls.get(*capability);
        let allowed = entry
            .and_then(|entry| entry.get(*flag))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if allowed {
            continue;
        }
        let code = entry
            .and_then(|entry| entry.get("codes"))
            .and_then(|codes| codes.get(*flag))
            .and_then(Value::as_str)
            .map(purchase_denial_code)
            .unwrap_or("PACKAGE_REQUIRED");
        let message = if *flag == "history" {
            "This Legal source requires its purchased capability or retained history."
        } else {
            "This package does not permit the requested work."
        };
        return Err(BusinessError::new(FailureKind::Forbidden, code, message));
    }
    Ok(())
}

fn purchase_denial_code(code: &str) -> &'static str {
    match code {
        "PACKAGE_DRAINING" => "PACKAGE_DRAINING",
        "PACKAGE_INACTIVE" => "PACKAGE_INACTIVE",
        "DEPENDENCY_REQUIRED" => "DEPENDENCY_REQUIRED",
        _ => "PACKAGE_REQUIRED",
    }
}

/// Map an owner error for the transport.
pub fn legal_uploads_business_error(error: OperationsError) -> BusinessError {
    match error {
        OperationsError::Business(error) => error,
        OperationsError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "LEGAL_UNAVAILABLE",
            "The Legal service is unavailable.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Disabled enforcement admits without controls; present controls must
    /// allow the retained purpose for the kind capability and documents.
    #[test]
    fn upload_purchase_gate_mirrors_the_retained_command_scopes() {
        let document = upload_purchase_requirements("document.import", "legal.contracts", false);
        assert_eq!(
            document,
            vec![
                ("legal.contracts", "newWork"),
                ("legal.documents", "newWork")
            ]
        );
        let executed = upload_purchase_requirements("executed.import", "legal.contracts", false);
        assert_eq!(
            executed,
            vec![
                ("legal.contracts", "settleExisting"),
                ("legal.documents", "settleExisting")
            ]
        );
        let replayed = upload_purchase_requirements("document.import", "legal.contracts", true);
        assert_eq!(
            replayed,
            vec![
                ("legal.contracts", "history"),
                ("legal.documents", "history")
            ]
        );
        let inspect = upload_purchase_requirements("document.inspect", "legal.matters", false);
        assert_eq!(
            inspect,
            vec![
                ("legal.matters", "history"),
                ("legal.documents", "history"),
                ("legal.matters", "newWork"),
                ("legal.documents", "newWork")
            ]
        );

        assert!(require_purchase_purpose(None, &document).is_ok());
        let controls = json!({
            "legal.contracts": {"newWork": true, "settleExisting": false, "history": true},
            "legal.documents": {"newWork": false, "settleExisting": true, "history": true},
        });
        assert!(require_purchase_purpose(Some(&controls), &replayed).is_ok());
        let denied = require_purchase_purpose(Some(&controls), &document).unwrap_err();
        assert_eq!(denied.code, "PACKAGE_REQUIRED");
        assert_eq!(
            denied.message,
            "This package does not permit the requested work."
        );
        assert_eq!(denied.kind, FailureKind::Forbidden);
        let settled = require_purchase_purpose(Some(&controls), &executed).unwrap_err();
        assert_eq!(settled.code, "PACKAGE_REQUIRED");

        let draining = json!({
            "legal.contracts": {
                "newWork": false,
                "codes": {"newWork": "PACKAGE_DRAINING"},
            },
            "legal.documents": {"newWork": true},
        });
        let denied = require_purchase_purpose(Some(&draining), &document).unwrap_err();
        assert_eq!(denied.code, "PACKAGE_DRAINING");

        let missing = require_purchase_purpose(Some(&controls), &inspect).unwrap_err();
        assert_eq!(missing.code, "PACKAGE_REQUIRED");
        assert_eq!(
            missing.message,
            "This Legal source requires its purchased capability or retained history."
        );
    }
}
