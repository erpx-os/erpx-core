//! Owner Postgres adapter for hospitality tax documents: exact port of the
//! TS `adapters/hospitality-tax-documents.ts` repository on the caller's
//! already-open connection.
//!
//! Reads execute the registered native read plans
//! (`finance_rd_hospitality_tax_invoice_view`, `..._document`,
//! `..._documents`) renumbered `?` -> `$n`; no statement text is retyped.
//! Commits stage the current-invoice (and current-document) guard
//! assertions in `command_assertions` exactly as the TS descriptors were
//! staged, then run the admitted `collab_hospitality_tax_doc_*` owner-write
//! kind with the workflow receipt envelope (operation/record/hash/result)
//! in the same unit, so replay, guards and DML share one transaction.
use crate::adapters::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use crate::adapters::native_finance_read_sql::{
    FINANCE_GUARD_HOSPITALITY_TAX_DOCUMENT_CURRENT, FINANCE_GUARD_HOSPITALITY_TAX_INVOICE_CURRENT,
    FINANCE_RD_HOSPITALITY_TAX_DOCUMENT, FINANCE_RD_HOSPITALITY_TAX_DOCUMENTS,
    FINANCE_RD_HOSPITALITY_TAX_INVOICE_VIEW, guard_statement, read_statement,
};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use crate::application::hospitality_tax_documents::{
    DecisionFacts, RecordFacts, TaxDocumentActor, TaxDocumentFuture, TaxDocumentPorts,
    TaxDocumentRepository,
};
use crate::domain::hospitality_tax_documents::{
    Document, Invoice, TaxDocumentCommand, TaxDocumentResult,
};
use erpx_platform_administration_server::public::engineering_verification::engineering_verification_predicate;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, PgConnection, Row};
use std::future::Future;
use std::pin::Pin;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_HOSPITALITY_TAX_DOCUMENTS_UNAVAILABLE",
        "The hospitality tax document store is unavailable.",
    )
}

fn guard_failed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "STALE_DOCUMENT",
        "Document reference changed. Reload and review again.",
    )
}

/// Renumber positional `?` placeholders to `$1..` starting after `offset`
/// already-bound leading parameters (same rendering as the retained
/// guard assertions).
fn renumber(sql: &str, offset: usize) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = offset;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Receipt request hash over (key, operation, record id, command), the
/// same preflight shape the retained owner-write callers bind, so replay
/// and commit agree within this adapter.
pub fn tax_document_receipt_hash(
    key: &str,
    operation: &str,
    record_id: &str,
    command: &TaxDocumentCommand,
) -> String {
    let input = serde_json::to_string(command).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(key.as_bytes());
    hasher.update(b"\n");
    hasher.update(operation.as_bytes());
    hasher.update(b"\n");
    hasher.update(record_id.as_bytes());
    hasher.update(b"\n");
    hasher.update(input.as_bytes());
    hex_encode(&hasher.finalize())
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Adapter bound to one caller-owned connection for one command/view.
pub struct PgTaxDocumentRepository<'a> {
    connection: &'a mut PgConnection,
}

struct TaxDocumentCommitParams<'a> {
    facts_actor_company: &'a str,
    kind: &'static str,
    values: Vec<Value>,
    key: &'a str,
    operation: &'a str,
    record_id: &'a str,
    command: &'a TaxDocumentCommand,
    now: i64,
    result: &'a TaxDocumentResult,
}

impl<'a> PgTaxDocumentRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    async fn stage_guard(
        &mut self,
        kind: &'static str,
        step: &str,
        key: &str,
        binds: Vec<Value>,
    ) -> Result<(), BusinessError> {
        let plan = guard_statement(kind).ok_or_else(unavailable)?;
        if plan.bind_count != binds.len() {
            return Err(unavailable());
        }
        let sql = format!(
            "INSERT INTO command_assertions(command_id,step,ok) VALUES($1,$2,CASE WHEN ({}) THEN 1 ELSE 0 END) RETURNING ok",
            renumber(plan.condition, 2)
        );
        let mut query = sqlx::query(AssertSqlSafe(sql)).bind(key).bind(step);
        for value in &binds {
            query = match value {
                Value::String(text) => query.bind(text.clone()),
                Value::Number(number) => match number.as_i64() {
                    Some(int) => query.bind(int),
                    None => query.bind(number.to_string()),
                },
                Value::Null => query.bind(None::<String>),
                other => query.bind(other.to_string()),
            };
        }
        let row = query
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        let ok: Option<i64> = match row {
            Some(row) => Some(row.try_get::<i64, _>("ok").map_err(|_| unavailable())?),
            None => None,
        };
        if ok != Some(1) {
            return Err(guard_failed());
        }
        Ok(())
    }

    async fn commit(
        &mut self,
        params: TaxDocumentCommitParams<'_>,
    ) -> Result<TaxDocumentResult, BusinessError> {
        let TaxDocumentCommitParams {
            facts_actor_company,
            kind,
            values,
            key,
            operation,
            record_id,
            command,
            now,
            result,
        } = params;
        let company = CompanyId::new(facts_actor_company.to_owned()).map_err(|_| unavailable())?;
        let mut repository = PgFinanceOwnerWriteRepository::new(&mut *self.connection, company);
        let envelope = repository.envelope_mut();
        envelope.operation = Some(operation.to_owned());
        envelope.record_id = Some(record_id.to_owned());
        envelope.request_hash = Some(tax_document_receipt_hash(
            key, operation, record_id, command,
        ));
        envelope.result = serde_json::to_value(result).ok();
        execute_command(kind, values, key, now, &mut repository).await?;
        Ok(result.clone())
    }
}

fn invoice_from(row: &sqlx::postgres::PgRow) -> Result<Invoice, BusinessError> {
    Ok(Invoice {
        id: row.try_get("id").map_err(|_| unavailable())?,
        company_id: row.try_get("company_id").map_err(|_| unavailable())?,
        source_type: row.try_get("source_type").map_err(|_| unavailable())?,
        source_id: row.try_get("source_id").map_err(|_| unavailable())?,
        currency: row.try_get("currency").map_err(|_| unavailable())?,
        total_minor: row.try_get("total_minor").map_err(|_| unavailable())?,
        tax_minor: row.try_get("tax_minor").map_err(|_| unavailable())?,
        status: row.try_get("status").map_err(|_| unavailable())?,
        branch_id: row.try_get("branch_id").map_err(|_| unavailable())?,
    })
}

fn document_from_json(text: &str) -> Result<Document, BusinessError> {
    serde_json::from_str(text).map_err(|_| unavailable())
}

impl TaxDocumentRepository for PgTaxDocumentRepository<'_> {
    fn invoice<'a>(
        &'a mut self,
        actor: &'a TaxDocumentActor,
        invoice_id: &'a str,
    ) -> TaxDocumentFuture<'a, Option<Invoice>> {
        Box::pin(async move {
            let plan =
                read_statement(FINANCE_RD_HOSPITALITY_TAX_INVOICE_VIEW).ok_or_else(unavailable)?;
            let sql = renumber(plan.sql, 0);
            let row = sqlx::query(AssertSqlSafe(sql))
                .bind(invoice_id)
                .bind(&actor.company_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            row.map(|row| invoice_from(&row)).transpose()
        })
    }

    fn document<'a>(
        &'a mut self,
        invoice_id: &'a str,
        document_id: &'a str,
    ) -> TaxDocumentFuture<'a, Option<Document>> {
        Box::pin(async move {
            let plan =
                read_statement(FINANCE_RD_HOSPITALITY_TAX_DOCUMENT).ok_or_else(unavailable)?;
            // `SELECT *` projected through to_jsonb so date/numeric columns
            // cross as JSON text with the row's exact field names.
            let sql = format!(
                "SELECT to_jsonb(_t)::text FROM ({}) _t",
                renumber(plan.sql, 0)
            );
            let text: Option<String> = sqlx::query_scalar(AssertSqlSafe(sql))
                .bind(document_id)
                .bind(invoice_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            text.map(|text| document_from_json(&text)).transpose()
        })
    }

    fn documents<'a>(
        &'a mut self,
        company_id: &'a str,
        invoice_id: &'a str,
    ) -> TaxDocumentFuture<'a, Vec<Document>> {
        Box::pin(async move {
            let plan =
                read_statement(FINANCE_RD_HOSPITALITY_TAX_DOCUMENTS).ok_or_else(unavailable)?;
            let sql = format!(
                "SELECT to_jsonb(_t)::text FROM ({}) _t",
                renumber(plan.sql, 0)
            );
            let rows: Vec<String> = sqlx::query_scalar(AssertSqlSafe(sql))
                .bind(company_id)
                .bind(invoice_id)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            rows.iter().map(|text| document_from_json(text)).collect()
        })
    }

    fn replay<'a>(
        &'a mut self,
        _actor: &'a TaxDocumentActor,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        command: &'a TaxDocumentCommand,
    ) -> TaxDocumentFuture<'a, Option<TaxDocumentResult>> {
        Box::pin(async move {
            let row: Option<(String, Option<String>)> = sqlx::query_as(
                "SELECT request_hash, result_json::text FROM command_receipts \
                 WHERE command_id=$1 AND operation=$2 AND record_id=$3",
            )
            .bind(key)
            .bind(operation)
            .bind(record_id)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
            let Some((stored_hash, Some(result_json))) = row else {
                return Ok(None);
            };
            if stored_hash != tax_document_receipt_hash(key, operation, record_id, command) {
                return Ok(None);
            }
            Ok(serde_json::from_str(&result_json).ok())
        })
    }

    fn commit_record<'a>(
        &'a mut self,
        facts: RecordFacts,
    ) -> TaxDocumentFuture<'a, TaxDocumentResult> {
        Box::pin(async move {
            let RecordFacts {
                actor,
                key,
                operation,
                command,
                record_id,
                invoice,
                document_id,
                now,
                result,
            } = facts;
            self.stage_guard(
                FINANCE_GUARD_HOSPITALITY_TAX_INVOICE_CURRENT,
                "invoice-current",
                &key,
                vec![
                    json!(invoice.id.clone()),
                    json!(actor.company_id.clone()),
                    json!(invoice.source_type.clone()),
                    json!(invoice.currency.clone()),
                    json!(invoice.total_minor),
                    json!(invoice.tax_minor),
                ],
            )
            .await?;
            let (issuer, external_reference, issued_on, document_total, document_tax, reason) =
                match &command {
                    TaxDocumentCommand::Record {
                        issuer,
                        external_reference,
                        issued_on,
                        document_total_minor,
                        document_tax_minor,
                        reason,
                        ..
                    } => (
                        issuer.clone(),
                        external_reference.clone(),
                        issued_on.clone(),
                        *document_total_minor,
                        *document_tax_minor,
                        reason.clone(),
                    ),
                    _ => return Err(unavailable()),
                };
            let values = vec![
                json!(document_id),
                json!(actor.company_id.clone()),
                json!(invoice.id.clone()),
                json!(invoice.source_type.clone()),
                json!(issuer),
                json!(external_reference),
                json!(issued_on),
                json!(invoice.currency.clone()),
                json!(invoice.total_minor),
                json!(invoice.tax_minor),
                json!(document_total),
                json!(document_tax),
                json!(actor.user_id.clone()),
                json!(reason),
                json!(now),
                json!(now),
            ];
            self.commit(TaxDocumentCommitParams {
                facts_actor_company: &actor.company_id.clone(),
                kind: "collab_hospitality_tax_doc_record",
                values,
                key: &key,
                operation: &operation,
                record_id: &record_id,
                command: &command,
                now,
                result: &result,
            })
            .await
        })
    }

    fn commit_decision<'a>(
        &'a mut self,
        facts: DecisionFacts,
    ) -> TaxDocumentFuture<'a, TaxDocumentResult> {
        Box::pin(async move {
            let DecisionFacts {
                actor,
                key,
                operation,
                command,
                record_id,
                invoice,
                doc,
                next,
                now,
                state,
                result,
            } = facts;
            self.stage_guard(
                FINANCE_GUARD_HOSPITALITY_TAX_INVOICE_CURRENT,
                "invoice-current",
                &key,
                vec![
                    json!(invoice.id.clone()),
                    json!(actor.company_id.clone()),
                    json!(invoice.source_type.clone()),
                    json!(invoice.currency.clone()),
                    json!(invoice.total_minor),
                    json!(invoice.tax_minor),
                ],
            )
            .await?;
            self.stage_guard(
                FINANCE_GUARD_HOSPITALITY_TAX_DOCUMENT_CURRENT,
                "document-current",
                &key,
                vec![
                    json!(doc.id.clone()),
                    json!(actor.company_id.clone()),
                    json!(invoice.id.clone()),
                    json!(doc.version),
                    json!(doc.state.clone()),
                    json!(invoice.currency.clone()),
                    json!(invoice.total_minor),
                    json!(invoice.tax_minor),
                ],
            )
            .await?;
            let is_void = matches!(command, TaxDocumentCommand::Void { .. });
            let reason = if is_void {
                match &command {
                    TaxDocumentCommand::Void { reason, .. } => reason.clone(),
                    _ => unreachable!("void checked above"),
                }
            } else {
                doc.reason.clone()
            };
            let kind = if matches!(command, TaxDocumentCommand::Verify { .. }) {
                "collab_hospitality_tax_doc_decide_verified"
            } else {
                "collab_hospitality_tax_doc_decide_voided"
            };
            let values = vec![
                json!(state),
                json!(next),
                json!(actor.user_id.clone()),
                json!(reason),
                json!(now),
                json!(doc.id.clone()),
                json!(actor.company_id.clone()),
                json!(doc.version),
            ];
            self.commit(TaxDocumentCommitParams {
                facts_actor_company: &actor.company_id.clone(),
                kind,
                values,
                key: &key,
                operation: &operation,
                record_id: &record_id,
                command: &command,
                now,
                result: &result,
            })
            .await
        })
    }
}

/// Rollout assertion bound by composition (TS
/// `assertProductionModuleEnabled(db, companyId, source)`): receives the
/// actor Company and the invoice source type.
pub type TaxDocumentEnabledFuture<'a> =
    Pin<Box<dyn Future<Output = Result<(), BusinessError>> + Send + 'a>>;
pub trait TaxDocumentEnabledPort: Send + Sync {
    fn assert_enabled<'a>(
        &'a self,
        company_id: &'a str,
        source: &'a str,
    ) -> TaxDocumentEnabledFuture<'a>;
}

/// Ready-made ports for composition: the Postgres repository on the
/// caller's connection plus the bound rollout assertion. `ready` is a
/// no-op because composition already opened the serializable unit;
/// commits still fail closed outside a transaction via the owner-write
/// repository. An unbound rollout port fails loud.
pub struct PgTaxDocumentPorts<'a> {
    repository: PgTaxDocumentRepository<'a>,
    enabled: Option<std::sync::Arc<dyn TaxDocumentEnabledPort>>,
}

impl<'a> PgTaxDocumentPorts<'a> {
    pub fn new(
        connection: &'a mut PgConnection,
        enabled: Option<std::sync::Arc<dyn TaxDocumentEnabledPort>>,
    ) -> Self {
        Self {
            repository: PgTaxDocumentRepository::new(connection),
            enabled,
        }
    }
}

impl TaxDocumentPorts for PgTaxDocumentPorts<'_> {
    fn repository(&mut self) -> &mut dyn TaxDocumentRepository {
        &mut self.repository
    }

    fn ready<'a>(&'a mut self, _actor: &'a TaxDocumentActor) -> TaxDocumentFuture<'a, ()> {
        Box::pin(async move { Ok(()) })
    }

    fn assert_enabled<'a>(
        &'a mut self,
        actor: &'a TaxDocumentActor,
        source: &'a str,
    ) -> TaxDocumentFuture<'a, ()> {
        Box::pin(async move {
            match &self.enabled {
                Some(port) => {
                    port.assert_enabled(&actor.company_id.clone(), source)
                        .await
                }
                None => Err(unavailable()),
            }
        })
    }

    fn has_permission(&self, actor: &TaxDocumentActor, permission: &str) -> bool {
        actor.has_permission(permission)
    }

    fn now(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as i64)
            .unwrap_or(0)
    }

    fn new_id(&self) -> String {
        use std::io::Read;
        let mut bytes = [0u8; 16];
        match std::fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes)) {
            Ok(()) => {}
            Err(_) => {
                // Fall back to a hash of time + address entropy source; the
                // receipt/idempotency identity still gates replay.
                let nanos = self.now().to_le_bytes();
                let mut hasher = Sha256::new();
                hasher.update(nanos);
                hasher.update(format!("{:p}", self).as_bytes());
                bytes.copy_from_slice(&hasher.finalize()[..16]);
            }
        }
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        format!(
            "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            bytes[0],
            bytes[1],
            bytes[2],
            bytes[3],
            bytes[4],
            bytes[5],
            bytes[6],
            bytes[7],
            bytes[8],
            bytes[9],
            bytes[10],
            bytes[11],
            bytes[12],
            bytes[13],
            bytes[14],
            bytes[15]
        )
    }
}

// ---------------------------------------------------------------------------
// Production-module-enabled owner port (TS `assertProductionModuleEnabled`
// in `adapters/hospitality-tax-documents.ts` over the retained
// `createFeatureAvailability` order): outside production pass; engineering
// bypass when it applies; non-release modules refused; otherwise the
// registered rollout-active row decides. The trait carries no connection,
// so this Pg binding reads the rollout/engineering rows on its own pooled
// connection; committed rollout rows are the decision input either way.
// The rollout-active predicate mirrors the PMS-owned dynamic plan
// (`pms_rd_rollout_active`, built/unbuilt release substitution from the
// same compiled release artifact); finance takes no PMS dependency.
// ---------------------------------------------------------------------------

/// Production pilot modules (`productionScope.modules`).
const PILOT_MODULE_IDS: &[&str] = &[
    "organization",
    "identity_access",
    "people_payroll",
    "operations",
    "procurement",
    "inventory",
    "finance",
    "pos",
    "pms",
    "crm",
    "marketing",
    "collaboration",
];

/// Module registry ids (`module-registry.json`), in registry order.
const MODULE_REGISTRY_IDS: &[&str] = &[
    "brand",
    "commercial",
    "identity_access",
    "organization",
    "platform_administration",
    "customer_360",
    "customer_authority",
    "support",
    "finance",
    "pos",
    "sales",
    "assets",
    "inventory",
    "maintenance",
    "operations",
    "procurement",
    "quality",
    "legal",
    "people_payroll",
    "crm",
    "marketing",
    "manufacturing",
    "planning",
    "projects",
    "ecommerce",
    "benefits",
    "learning",
    "talent",
    "field_service",
    "agent",
    "collaboration",
    "pms",
    "manage_erpx",
    "catalogue",
];

fn is_pilot_module(module_id: &str) -> bool {
    PILOT_MODULE_IDS.contains(&module_id)
}

fn is_release_module(module_id: &str) -> bool {
    is_pilot_module(module_id) || module_id == "legal"
}

fn is_registered_module(module_id: &str) -> bool {
    MODULE_REGISTRY_IDS.contains(&module_id)
}

/// Capability section ids from the same catalogue JSON the TS registry
/// loads, parsed once.
fn capability_section_ids() -> &'static [String] {
    static IDS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    IDS.get_or_init(|| {
        let value: Value = serde_json::from_str(include_str!(
            "../../../../../platform/catalogue/src/module-registry.json"
        ))
        .expect("module registry JSON must be valid");
        let mut ids = Vec::new();
        if let Some(modules) = value.as_array() {
            for module in modules {
                if let Some(sections) = module.get("sections").and_then(Value::as_array) {
                    for section in sections {
                        if section.get("capability").and_then(Value::as_bool) == Some(true)
                            && let Some(id) = section.get("id").and_then(Value::as_str) {
                                ids.push(id.to_owned());
                            }
                    }
                }
            }
        }
        ids
    })
}

fn is_registered_engineering_feature(module_id: &str) -> bool {
    capability_section_ids()
        .iter()
        .any(|section| section == module_id)
}

/// Whether the engineering bypass may apply (registry module id or a
/// registered capability section), as retained.
fn engineering_applies(module_id: &str) -> bool {
    is_registered_module(module_id) || is_registered_engineering_feature(module_id)
}

fn release_version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION
        .get_or_init(|| {
            serde_json::from_str::<Value>(include_str!(
                "../../../../../platform/catalogue/src/release-artifact.json"
            ))
            .ok()
            .and_then(|value| value.get("softwareVersion")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unbuilt".to_owned())
        })
        .as_str()
}

/// Built-artifact rollout-active predicate (PMS `ROLLOUT_ACTIVE` verbatim
/// apart from the release token).
const ROLLOUT_ACTIVE_BUILT: &str = r#"(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)"#;

const ROLLOUT_ACTIVE_UNBUILT: &str = r#"(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)"#;

fn rollout_active_predicate() -> String {
    let version = release_version();
    if version == "unbuilt" || version.contains('\'') {
        ROLLOUT_ACTIVE_UNBUILT.to_owned()
    } else {
        ROLLOUT_ACTIVE_BUILT.replace("__RELEASE__", version)
    }
}

fn feature_coming_soon(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, "FEATURE_COMING_SOON", message)
}

/// Fail-closed enabled port: commands fail loud unavailable, exactly as
/// an unbound `PgTaxDocumentPorts` rollout port does.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableTaxDocumentEnabledPort;

impl TaxDocumentEnabledPort for UnavailableTaxDocumentEnabledPort {
    fn assert_enabled<'a>(
        &'a self,
        _company_id: &'a str,
        _source: &'a str,
    ) -> TaxDocumentEnabledFuture<'a> {
        Box::pin(async move { Err(unavailable()) })
    }
}

/// Production Pg `TaxDocumentEnabledPort`: the retained
/// `assertProductionModuleEnabled` order on pooled reads. `production`
/// mirrors `NODE_ENV=production` from composition; outside production
/// every source passes with no read. The Oasis `sales` demo branch is
/// unreachable here (the use case gates sources to `pos`/`pms`), so the
/// standard env → engineering → release → active order runs for every
/// source.
pub struct PgTaxDocumentEnabledPort {
    pool: DatabasePool,
    production: bool,
}

impl PgTaxDocumentEnabledPort {
    pub fn new(pool: DatabasePool, production: bool) -> Self {
        Self { pool, production }
    }

    async fn engineering(&self, company_id: &str) -> Result<bool, BusinessError> {
        let predicate = engineering_verification_predicate("?");
        if predicate == "FALSE" {
            return Ok(false);
        }
        let sql = renumber(&format!("SELECT 1 WHERE {predicate}"), 0);
        let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
        Ok(sqlx::query(AssertSqlSafe(sql))
            .bind(company_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?
            .is_some())
    }

    async fn active(&self, company_id: &str, source: &str) -> Result<bool, BusinessError> {
        let sql = renumber(
            &format!(
                "SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=? \
                 AND f.module_id=? AND {}",
                rollout_active_predicate()
            ),
            0,
        );
        let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
        Ok(sqlx::query(AssertSqlSafe(sql))
            .bind(company_id)
            .bind(source)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?
            .is_some())
    }
}

impl TaxDocumentEnabledPort for PgTaxDocumentEnabledPort {
    fn assert_enabled<'a>(
        &'a self,
        company_id: &'a str,
        source: &'a str,
    ) -> TaxDocumentEnabledFuture<'a> {
        Box::pin(async move {
            if !self.production {
                return Ok(());
            }
            if engineering_applies(source) && self.engineering(company_id).await? {
                return Ok(());
            }
            if !is_release_module(source) {
                return Err(feature_coming_soon(
                    "This feature is outside the approved release scopes",
                ));
            }
            if !self.active(company_id, source).await? {
                return Err(feature_coming_soon(
                    "This company has not activated this workflow for the pilot",
                ));
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renumber_starts_at_one_and_offsets_leading_binds() {
        assert_eq!(renumber("a=? AND b=?", 0), "a=$1 AND b=$2");
        assert_eq!(renumber("a=?", 2), "a=$3");
    }

    #[test]
    fn receipt_hash_is_stable_and_command_sensitive() {
        let command: TaxDocumentCommand = serde_json::from_value(serde_json::json!({
            "action":"verify",
            "invoiceId":"00000000-0000-4000-8000-000000000001",
            "documentId":"00000000-0000-4000-8000-000000000002",
            "expectedVersion":1
        }))
        .unwrap();
        let first = tax_document_receipt_hash(
            "key-1",
            "hospitality.tax_document.verify",
            "00000000-0000-4000-8000-000000000002",
            &command,
        );
        let again = tax_document_receipt_hash(
            "key-1",
            "hospitality.tax_document.verify",
            "00000000-0000-4000-8000-000000000002",
            &command,
        );
        assert_eq!(first, again);
        assert_eq!(first.len(), 64);
        let other_key = tax_document_receipt_hash(
            "key-2",
            "hospitality.tax_document.verify",
            "00000000-0000-4000-8000-000000000002",
            &command,
        );
        assert_ne!(first, other_key);
    }

    #[test]
    fn registered_plans_match_adapter_binds() {
        let invoice = read_statement(FINANCE_RD_HOSPITALITY_TAX_INVOICE_VIEW).unwrap();
        assert_eq!(invoice.bind_count, 2);
        let document = read_statement(FINANCE_RD_HOSPITALITY_TAX_DOCUMENT).unwrap();
        assert_eq!(document.bind_count, 2);
        let documents = read_statement(FINANCE_RD_HOSPITALITY_TAX_DOCUMENTS).unwrap();
        assert_eq!(documents.bind_count, 2);
        let invoice_guard = guard_statement(FINANCE_GUARD_HOSPITALITY_TAX_INVOICE_CURRENT).unwrap();
        assert_eq!(invoice_guard.bind_count, 6);
        let document_guard =
            guard_statement(FINANCE_GUARD_HOSPITALITY_TAX_DOCUMENT_CURRENT).unwrap();
        assert_eq!(document_guard.bind_count, 8);
    }

    #[test]
    fn release_and_registered_classification_matches_catalogue() {
        for module in ["pos", "pms", "finance", "legal"] {
            assert!(is_release_module(module), "{module} must be release");
            assert!(engineering_applies(module), "{module} must be registered");
        }
        assert!(is_registered_module("sales"));
        assert!(!is_release_module("sales"));
        assert!(engineering_applies("feature-register-session"));
        assert!(!engineering_applies("not-a-module"));
        assert!(!is_release_module("not-a-module"));
    }

    #[test]
    fn registry_ids_match_the_catalogue_json() {
        let value: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../platform/catalogue/src/module-registry.json"
        ))
        .unwrap();
        let ids: Vec<&str> = value
            .as_array()
            .unwrap()
            .iter()
            .map(|module| module["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids.as_slice(), MODULE_REGISTRY_IDS);
    }

    #[test]
    fn rollout_predicate_substitutes_release_token() {
        let predicate = rollout_active_predicate();
        assert!(!predicate.contains("__RELEASE__"));
        if release_version() == "unbuilt" {
            assert!(predicate.contains("AND FALSE"));
        } else {
            assert!(predicate.contains(release_version()));
        }
    }

    #[tokio::test]
    async fn unavailable_enabled_port_fails_loud() {
        let error = UnavailableTaxDocumentEnabledPort
            .assert_enabled("company", "pos")
            .await
            .unwrap_err();
        assert_eq!(error.code, "FINANCE_HOSPITALITY_TAX_DOCUMENTS_UNAVAILABLE");
    }

    #[test]
    fn get_read_plans_pin_ts_bind_order() {
        // TS `nativeTaxDocuments` binds invoice [invoiceId, companyId]
        // and documents [companyId, invoiceId]; the GET repository
        // executes these registered plans in exactly that order.
        let invoice = read_statement(FINANCE_RD_HOSPITALITY_TAX_INVOICE_VIEW).unwrap();
        assert!(invoice.sql.contains("WHERE i.id=? AND i.company_id=?"));
        let documents = read_statement(FINANCE_RD_HOSPITALITY_TAX_DOCUMENTS).unwrap();
        assert_eq!(
            documents.sql,
            "SELECT * FROM hospitality_tax_documents WHERE company_id=? AND invoice_id=? ORDER BY created_at DESC,id DESC"
        );
    }
}
