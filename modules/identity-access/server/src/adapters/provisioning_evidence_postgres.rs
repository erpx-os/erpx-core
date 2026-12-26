//! PostgreSQL executor for provisioning evidence binding.
//!
//! Mirrors the retained TypeScript flow (`bindProvisioningEvidence` in
//! the Platform Administration owner, target
//! `people_provision_operation`): lock the operation row in Company
//! scope, require the reviewed expected version, prepare the
//! attachment binding through the files port, then advance the owner
//! version. The caller supplies the open owner transaction, the
//! already-authorized Company actor facts (Company scope, fresh MFA
//! and the `iam.directory.apply` command envelope are composition's,
//! exactly as the TS `authorizeCompanyWithMfa` + `iamCommand` ports);
//! this adapter never commits and never mints authority.
//!
//! The files prepare step is a port because the retained TS
//! `prepareAttachmentBinding` runs on the files owner's unit: the
//! composition-supplied implementation prepares (and, on commit of
//! the caller's transaction, binds) the sets and returns the manifest
//! rows for the reply. No Rust files prepare exists yet; wiring that
//! port is owned outside this crate (see the lane report).
use crate::adapters::control_read_plan::{
    PC_SYSTEM_EVIDENCE_LOCK_PEOPLE_PROVISION_OPERATION,
    PC_SYSTEM_EVIDENCE_UPDATE_PEOPLE_PROVISION_OPERATION, plan,
};
use crate::domain::technology_evidence::{
    PROVISIONING_BINDING_TYPE, PROVISIONING_COMPONENT_REF, PROVISIONING_PURPOSE,
    PROVISIONING_TARGET_TYPE, SystemEvidenceInput, owner_not_found, stale_version,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::future::Future;
use std::pin::Pin;

pub type Error = PgTransactionError<BusinessError>;
pub type ProvisioningEvidenceFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;
pub type ProvisioningOperationFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

/// One prepared attachment binding request, mirroring the retained
/// TS `prepareAttachmentBinding` input for this target.
#[derive(Clone, Debug)]
pub struct EvidencePrepareRequest {
    pub attachment_set_ids: Vec<String>,
    pub target_type: &'static str,
    pub binding_type: &'static str,
    pub purpose: &'static str,
    pub component_ref: &'static str,
    pub target_id: String,
    pub expected_version: i64,
    pub command_id: String,
    pub binding_id: String,
}

/// Files-owner prepare port. The implementation runs on the caller's
/// open transaction and returns the manifest rows
/// (`AttachmentManifestItem` images) for the reply.
pub trait ProvisioningEvidenceFiles: Send + Sync {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a EvidencePrepareRequest,
    ) -> ProvisioningEvidenceFuture<'a, Value>;
}

pub struct ProvisioningOperationFacts {
    pub version: i64,
    pub status: String,
}

pub trait ProvisioningOperationPort: Send + Sync {
    fn lock<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        operation_id: &'a str,
        company_id: &'a str,
    ) -> ProvisioningOperationFuture<'a, Option<ProvisioningOperationFacts>>;
    fn advance<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        operation_id: &'a str,
        company_id: &'a str,
        now: i64,
    ) -> ProvisioningOperationFuture<'a, ()>;
}

pub struct DirectProvisioningOperationPort;

const LOCK_SQL: &str = "SELECT version,status FROM people_provision_operations WHERE id=$1 AND company_id=$2 FOR UPDATE";
const UPDATE_SQL: &str = "UPDATE people_provision_operations SET version=version+1,updated_at=$3 WHERE id=$1 AND company_id=$2";

impl ProvisioningOperationPort for DirectProvisioningOperationPort {
    fn lock<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        operation_id: &'a str,
        company_id: &'a str,
    ) -> ProvisioningOperationFuture<'a, Option<ProvisioningOperationFacts>> {
        Box::pin(async move {
            plan(
                PC_SYSTEM_EVIDENCE_LOCK_PEOPLE_PROVISION_OPERATION,
                &[json!(operation_id), json!(company_id)],
            )?;
            let row = sqlx::query(LOCK_SQL)
                .bind(operation_id)
                .bind(company_id)
                .fetch_optional(&mut *connection)
                .await?;
            Ok(match row {
                Some(row) => Some(ProvisioningOperationFacts {
                    version: row.try_get("version")?,
                    status: row.try_get("status")?,
                }),
                None => None,
            })
        })
    }

    fn advance<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        operation_id: &'a str,
        company_id: &'a str,
        now: i64,
    ) -> ProvisioningOperationFuture<'a, ()> {
        Box::pin(async move {
            plan(
                PC_SYSTEM_EVIDENCE_UPDATE_PEOPLE_PROVISION_OPERATION,
                &[json!(operation_id), json!(company_id), json!(now)],
            )?;
            sqlx::query(UPDATE_SQL)
                .bind(operation_id)
                .bind(company_id)
                .bind(now)
                .execute(&mut *connection)
                .await?;
            Ok(())
        })
    }
}

/// Bind one sanitized-evidence set to a provisioning operation.
///
/// Returns `{id, version, status, manifest}` with the advanced
/// version (`expectedVersion + 1`), mirroring the retained reply.
pub async fn bind_provisioning_evidence(
    connection: &mut PgConnection,
    company_id: &str,
    operation_id: &str,
    input: &SystemEvidenceInput,
    idempotency_key: &str,
    now: i64,
    files: &dyn ProvisioningEvidenceFiles,
) -> Result<Value, Error> {
    bind_provisioning_evidence_with(
        connection,
        company_id,
        operation_id,
        input,
        idempotency_key,
        now,
        files,
        &DirectProvisioningOperationPort,
    )
    .await
}

pub async fn bind_provisioning_evidence_with(
    connection: &mut PgConnection,
    company_id: &str,
    operation_id: &str,
    input: &SystemEvidenceInput,
    idempotency_key: &str,
    now: i64,
    files: &dyn ProvisioningEvidenceFiles,
    operations: &dyn ProvisioningOperationPort,
) -> Result<Value, Error> {
    let row = operations
        .lock(&mut *connection, operation_id, company_id)
        .await?
        .ok_or_else(|| PgTransactionError::Business(owner_not_found()))?;
    let version = row.version;
    let status = row.status;
    if version != input.expected_version {
        return Err(PgTransactionError::Business(stale_version()));
    }
    let next_version = input.expected_version + 1;
    let request = EvidencePrepareRequest {
        attachment_set_ids: input.attachment_set_ids.clone(),
        target_type: PROVISIONING_TARGET_TYPE,
        binding_type: PROVISIONING_BINDING_TYPE,
        purpose: PROVISIONING_PURPOSE,
        component_ref: PROVISIONING_COMPONENT_REF,
        target_id: operation_id.to_owned(),
        expected_version: input.expected_version,
        command_id: idempotency_key.to_owned(),
        binding_id: format!("{operation_id}:evidence:{next_version}"),
    };
    let manifest = files
        .prepare(connection, &request)
        .await
        .map_err(PgTransactionError::Business)?;
    operations
        .advance(&mut *connection, operation_id, company_id, now)
        .await?;
    Ok(json!({
        "id": operation_id,
        "version": next_version,
        "status": status,
        "manifest": manifest,
    }))
}
