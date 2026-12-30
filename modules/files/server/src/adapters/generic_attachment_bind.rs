//! Generic standalone record bind executor on the caller's
//! serializable Holding unit.
//!
//! Execution of the retained TypeScript generic branch
//! (`bindRecordAttachmentSet` + `prepareAttachmentBinding`): set
//! load through the Files witness, native project/support
//! refusals, legacy-writer guard, component gate, staleness,
//! policy-registry lookup, dispatcher authorization, binding
//! freeze, set preparation, owner version guard, record version
//! step, Files set/link/event writes — all under the one Workflow
//! command receipt (`attachment.record.bind` /
//! `attachment.publication-source.bind`, or the compatibility
//! dialect `attachment.compatibility.bind` /
//! `attachment.publication-source.compatibility-bind` when
//! `compatibility_adapter` is set, input
//! `{setId, expectedTargetVersion}`, result
//! `{setId, version, manifest}`). Finance version targets skip
//! the guard/step and delegate to the native Finance whole-command
//! binder, mirroring the retained finance direct-bind path.
//! Exact replay returns the receipt result after read
//! authorization and bound-image verification, never re-preparing.
//!
//! The caller owns the transaction, pool and commit; this module
//! never opens a pool or mints a second command identity. Brand
//! publication and PMS record routing stay with the mounted
//! composition handlers; this executor is the remaining Generic
//! owner handler behind [`bind_generic_record_in_unit`].
use crate::adapters::field_visit_bind::{CurrentGenericBindSet, read_generic_bind_set};
use crate::adapters::finance_attachment_command::bind_finance_attachment;
use crate::application::attachment_bind_assembly::is_finance_version_target;
use crate::application::attachment_dispatcher::{
    AttachmentDispatchActor, DispatchedAttachmentScope,
};
use crate::application::finance_attachment_command::{
    FinanceAttachmentActor, FinanceAttachmentCommand, FinanceAttachmentVersionPort,
};
use crate::application::generic_attachment_bind::{
    GenericBindResult, changed, command_input, require_generic_bind_write,
};
use crate::domain::attachment_command::GenericRecordBindKind;
use crate::domain::attachment_features::{
    AttachmentEnvironment, require_attachment_uploads_not_frozen_binding,
};
use crate::domain::attachment_policy::attachment_policy;
use crate::domain::field_visit_bind::{FieldBindManifestItem, FieldBindSet};
use crate::domain::quality_hold_policy::Operation;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, IdentifierSource,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandEventScope, CommandField, CommandJson, PgCommandAuthority,
    PgCommandLedger, PgOwnerCommandEffects, SourceOrderedWorkflowRequest, WorkflowOutput,
    WorkflowRecordIdentity, WorkflowRequest, validate_key,
};
use sqlx::PgConnection;
use crate::adapters::attachment_dispatcher::{
    AttachmentDispatcherPorts, authorize_attachment_target,
};

impl<P: AttachmentDispatcherPorts> GenericBindAuthorizePort for P {
    #[allow(clippy::too_many_arguments)]
    fn authorize<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentDispatchActor,
        target_type: &'a str,
        purpose_key: &'a str,
        target_id: &'a str,
        operation: Operation,
        now: i64,
        catalogue: &'a [&'a str],
        role_modules: &'a [String],
    ) -> PgWorkFuture<'a, DispatchedAttachmentScope, BusinessError> {
        Box::pin(authorize_attachment_target(
            c,
            self,
            actor,
            target_type,
            purpose_key,
            target_id,
            operation,
            now,
            catalogue,
            role_modules,
        ))
    }
}

type Error = PgTransactionError<BusinessError>;

fn changed_error() -> Error {
    PgTransactionError::Business(changed())
}

/// Retained `legacyWriterGuard("set", id)`: locks the set row and
/// refuses native-owned targets through the migrated SQL function;
/// the field-native constraint maps to the retained 503, exactly
/// as the TypeScript adapter's `fieldNativeFailure`.
async fn legacy_writer_guard(c: &mut PgConnection, set_id: &str) -> Result<(), Error> {
    sqlx::query_scalar::<_, bool>("SELECT erpx_files_assert_legacy_writer('set',$1)")
        .bind(set_id)
        .fetch_one(c)
        .await
        .map(|_| ())
        .map_err(|error| {
            if error.as_database_error().and_then(|db| db.constraint())
                == Some("field_file_native_writer")
            {
                PgTransactionError::Business(BusinessError::new(
                    FailureKind::Unavailable,
                    "FIELD_FILES_NATIVE_REQUIRED",
                    "The native Field file service is required.",
                ))
            } else {
                error.into()
            }
        })
}

/// Manifest rebuilt from a bound image for an exact finance
/// replay (the finance binder re-verifies the bound links itself).
fn bound_manifest(set: &FieldBindSet) -> Result<(Vec<String>, Vec<FieldBindManifestItem>), Error> {
    let mut link_ids = Vec::new();
    let mut manifest = Vec::new();
    for link in set.links.iter().filter(|link| link.state == "bound") {
        let item = FieldBindManifestItem {
            link_id: link.id.clone(),
            source_id: link.source_id.clone().ok_or_else(changed_error)?,
            purpose_key: set.purpose_key.clone(),
            checksum_sha256: link.checksum.clone().ok_or_else(changed_error)?,
            media_type: link.media_type.clone().ok_or_else(changed_error)?,
            bytes: link.bytes.ok_or_else(changed_error)?,
        };
        link_ids.push(item.link_id.clone());
        manifest.push(item);
    }
    if manifest.is_empty() {
        return Err(changed_error());
    }
    Ok((link_ids, manifest))
}

struct Effects<'a, Z, V> {
    authorize: &'a Z,
    versions: &'a V,
    actor: &'a AttachmentDispatchActor,
    source: CurrentGenericBindSet,
    kind: GenericRecordBindKind,
    compatibility_adapter: bool,
    policy_version: i64,
    expected: i64,
    version: i64,
    now: i64,
    company: &'a CompanyId,
    freeze_error: Option<BusinessError>,
    catalogue: &'a [&'a str],
    role_modules: &'a [String],
    manifest: Option<Vec<FieldBindManifestItem>>,
}

impl<Z: GenericBindAuthorizePort, V: GenericBindVersionPort> PgOwnerCommandEffects
    for Effects<'_, Z, V>
{
    async fn lock_sources(
        &mut self,
        _: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        // The legacy-writer guard already locked the set row on
        // this unit before the ledger; the witness image fence in
        // prepare/apply is the remaining source lock.
        Ok(())
    }

    async fn prepare(
        &mut self,
        c: &mut PgConnection,
        actor: &CommandActor,
        command: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        if actor.user_id.as_str() != self.actor.user_id || &actor.company_id != self.company {
            return Err(changed_error());
        }
        let set = self.source.data().clone();
        // Dispatcher authorization (policy registry is resolved by
        // the caller before the ledger; permission/scope and the
        // owner row are proven here). The eager scope version is
        // deliberately not compared: the version guard below is
        // the single authoritative freshness check, exactly as in
        // the retained prepare.
        self.authorize
            .authorize(
                c,
                self.actor,
                &set.target_type,
                &set.purpose_key,
                &set.target_id,
                Operation::Bind,
                self.now,
                self.catalogue,
                self.role_modules,
            )
            .await?;
        if let Some(error) = self.freeze_error.take() {
            return Err(error.into());
        }
        let manifest = self.source.prepare(c, self.policy_version).await?;
        self.versions
            .assert_version(c, self.actor, &set, self.expected, &command.key)
            .await?;
        let result = GenericBindResult {
            set_id: set.id.clone(),
            version: self.version,
            manifest: manifest.clone(),
        };
        let output = WorkflowOutput {
            version: self.version,
            result: CommandJson::from_serializable(&result)?,
            event_scope: Some(CommandEventScope {
                company_id: self.company.clone(),
                branch_id: set
                    .branch_id
                    .clone()
                    .map_or(CommandField::Null, CommandField::Value),
                department_id: set
                    .department_id
                    .clone()
                    .map_or(CommandField::Null, CommandField::Value),
            }),
        };
        self.manifest = Some(manifest);
        Ok(output)
    }

    async fn apply(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        command: &WorkflowRequest,
    ) -> Result<(), Error> {
        let expected_manifest = self.manifest.as_ref().ok_or_else(changed_error)?;
        let set = self.source.data().clone();
        if self.kind == GenericRecordBindKind::RecordDocument {
            self.versions
                .bump_version(
                    c,
                    self.actor,
                    &set,
                    self.expected,
                    self.version,
                    self.now,
                    &command.key,
                )
                .await?;
        }
        let actual = self
            .source
            .apply(
                c,
                self.kind.binding_type_compat(self.compatibility_adapter),
                self.policy_version,
                &self.actor.user_id,
                &command.key,
                self.now,
            )
            .await?;
        if actual != *expected_manifest {
            return Err(changed_error());
        }
        Ok(())
    }

    async fn retain(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        command: &WorkflowRequest,
    ) -> Result<(), Error> {
        let manifest = self.manifest.as_ref().ok_or_else(changed_error)?;
        self.versions
            .retain_version(c, self.actor, self.source.data(), self.version)
            .await?;
        read_generic_bind_set(c, self.company, &self.source.data().id)
            .await?
            .verify_replay(
                c,
                self.kind.binding_type_compat(self.compatibility_adapter),
                &command.key,
                &self.actor.user_id,
                manifest,
            )
            .await
    }
}

/// Execute one generic standalone record bind on the caller's
/// serializable unit. `authority` supplies the live Workflow
/// actor; `authorize` proves target bind/read authority;
/// `versions` owns the per-family atomic guard and version step;
/// `finance` is only consulted for finance version targets.
/// Propagate every error: the caller must roll the unit back.
#[allow(clippy::too_many_arguments)]
pub fn bind_generic_record_in_unit<'a, A, C, I, Z, V, F>(
    connection: &'a mut PgConnection,
    authority: &'a mut A,
    clock: &'a C,
    identifiers: &'a mut I,
    authorize: &'a Z,
    versions: &'a V,
    finance: &'a F,
    actor: &'a AttachmentDispatchActor,
    company: &'a CompanyId,
    set_id: &'a str,
    key: &'a str,
    expected: i64,
    environment: AttachmentEnvironment<'a>,
    catalogue: &'a [&'a str],
    role_modules: &'a [String],
    compatibility_adapter: bool,
) -> PgWorkFuture<'a, GenericBindResult, BusinessError>
where
    A: PgCommandAuthority,
    C: Clock + Sync,
    I: IdentifierSource + Send,
    Z: GenericBindAuthorizePort,
    V: GenericBindVersionPort,
    F: FinanceAttachmentVersionPort + Sync,
{
    // Environment gates are evaluated synchronously, before the
    // boxed future is formed, so the non-Send environment closure
    // is never captured by the future; the retained precedence
    // (write gate first, freeze at prepare) is unchanged.
    let write_gate_error = require_generic_bind_write(compatibility_adapter, environment).err();
    let freeze_error = require_attachment_uploads_not_frozen_binding(environment).err();
    Box::pin(async move {
        if let Some(error) = write_gate_error {
            return Err(error.into());
        }
        validate_key(key)?;
        if actor.company_id != company.as_str() {
            return Err(changed_error());
        }
        let source = read_generic_bind_set(connection, company, set_id).await?;
        let set = source.data().clone();
        // Native-owner refusals precede the legacy writer guard, and
        // the component gate follows it — the retained order.
        if matches!(set.target_type.as_str(), "project" | "support_ticket") {
            GenericRecordBindKind::for_target_compat(
                &set.target_type,
                &set.component_kind,
                compatibility_adapter,
            )?;
        }
        legacy_writer_guard(connection, set_id).await?;
        let kind = GenericRecordBindKind::for_target_compat(
            &set.target_type,
            &set.component_kind,
            compatibility_adapter,
        )?;
        let next_version = kind.bind_version(set.expected_version, expected)?;
        // Policy-registry resolution (422 `ATTACHMENT_POLICY_UNKNOWN`
        // for an unregistered purpose/context), before authorization.
        let policy = attachment_policy(&set.target_type, &set.purpose_key, &set.component_kind)?;
        let now = clock.now().get();

        if kind == GenericRecordBindKind::RecordDocument
            && is_finance_version_target(&set.target_type)
        {
            authorize
                .authorize(
                    connection,
                    actor,
                    &set.target_type,
                    &set.purpose_key,
                    &set.target_id,
                    Operation::Bind,
                    now,
                    catalogue,
                    role_modules,
                )
                .await?;
            if let Some(error) = freeze_error.clone() {
                return Err(error.into());
            }
            let bound_by_key = set.state == "bound" && set.bound_command_id.as_deref() == Some(key);
            let (link_ids, manifest) = if bound_by_key {
                bound_manifest(&set)?
            } else {
                let prepared = source.prepare(connection, policy.version).await?;
                let ids = prepared.iter().map(|item| item.link_id.clone()).collect();
                (ids, prepared)
            };
            let command_key = CommandKey::new(key)?;
            let finance_actor = FinanceAttachmentActor {
                user_id: actor.user_id.clone(),
                assignment_id: actor.assignment_id.clone(),
                company_id: actor.company_id.clone(),
                role: actor.role.clone(),
                scope_kind: actor.scope_kind.clone(),
                permissions: catalogue
                    .iter()
                    .filter(|id| actor.permissions.iter().any(|value| value == *id))
                    .map(|id| (*id).to_owned())
                    .collect(),
            };
            let command = FinanceAttachmentCommand {
                actor: &finance_actor,
                command: &command_key,
                company_id: company.as_str(),
                target_type: &set.target_type,
                target_id: &set.target_id,
                expected_version: expected,
                link_ids: &link_ids,
                now,
            };
            let bound = bind_finance_attachment(connection, finance, &command).await?;
            if bound.set_id != set.id || bound.version != next_version {
                return Err(changed_error());
            }
            return Ok(GenericBindResult {
                set_id: set.id.clone(),
                version: bound.version,
                manifest,
            });
        }

        let input = command_input(set_id, expected)?;
        let command = SourceOrderedWorkflowRequest {
            key: key.to_owned(),
            operation: kind.operation_compat(compatibility_adapter).to_owned(),
            record_id: WorkflowRecordIdentity::from_utf16(set.target_id.encode_utf16().collect()),
            input: CommandJson::parse(&input)?,
        };
        let mut effects = Effects {
            authorize,
            versions,
            actor,
            source,
            kind,
            compatibility_adapter,
            policy_version: policy.version,
            expected,
            version: next_version,
            now,
            company,
            freeze_error,
            catalogue,
            role_modules,
            manifest: None,
        };
        let outcome =
            PgCommandLedger::new(company.clone(), connection, authority, clock, identifiers)
                .execute_source_ordered(&command, &mut effects)
                .await?;
        let result: GenericBindResult =
            serde_json::from_str(outcome.result.as_str()).map_err(|_| changed_error())?;
        if result.set_id != set_id || result.version != next_version {
            return Err(changed_error());
        }
        if outcome.replayed {
            authorize
                .authorize(
                    connection,
                    actor,
                    &set.target_type,
                    &set.purpose_key,
                    &set.target_id,
                    Operation::Read,
                    now,
                    catalogue,
                    role_modules,
                )
                .await?;
            effects
                .source
                .verify_replay(
                    connection,
                    kind.binding_type_compat(compatibility_adapter),
                    key,
                    &actor.user_id,
                    &result.manifest,
                )
                .await?;
        }
        Ok(result)
    })
}

/// Target authorization for one generic bind (retained
/// `authorizeTarget`): policy-registry purpose/permission checks,
/// current assignment scope, and owning-record existence/version.
/// Composition supplies the dispatcher facts ports; the blanket
/// impl makes every `AttachmentDispatcherPorts` composition an
/// authorize port without a second trait to implement.
pub trait GenericBindAuthorizePort: Send + Sync {
    #[allow(clippy::too_many_arguments)]
    fn authorize<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentDispatchActor,
        target_type: &'a str,
        purpose_key: &'a str,
        target_id: &'a str,
        operation: Operation,
        now: i64,
        catalogue: &'a [&'a str],
        role_modules: &'a [String],
    ) -> PgWorkFuture<'a, DispatchedAttachmentScope, BusinessError>;
}

/// Owner version guard/step execution for generic record binds
/// (retained `ownerVersionGuard` / `ownerVersionStep` chain).
/// Every method borrows the caller's connection inside its
/// serializable unit. `assert_version` is the atomic freshness
/// guard evaluated after preparation; `bump_version` is the single
/// record version step (skipped for publication sources, whose
/// owner version never changes); `retain_version` re-verifies the
/// stepped version after the Files writes commit in-unit. An
/// implementation must fail closed on a target type it does not
/// own instead of no-oping.
pub trait GenericBindVersionPort: Send + Sync {
    fn assert_version<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentDispatchActor,
        set: &'a FieldBindSet,
        expected_version: i64,
        command_id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    #[allow(clippy::too_many_arguments)]
    fn bump_version<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentDispatchActor,
        set: &'a FieldBindSet,
        expected_version: i64,
        next_version: i64,
        now: i64,
        command_id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    fn retain_version<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentDispatchActor,
        set: &'a FieldBindSet,
        version: i64,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

fn guard_unavailable() -> BusinessError {
    BusinessError::invalid(
        "ATTACHMENT_TARGET_UNSUPPORTED",
        "This file target has no atomic version guard.",
    )
}

fn step_unavailable() -> BusinessError {
    BusinessError::invalid(
        "RECORD_ATTACHMENT_BIND_UNSUPPORTED",
        "This record does not support standalone document binding.",
    )
}

/// Fail-closed version port for unbound compositions. The codes
/// mirror the retained terminal refusals when a target has no
/// atomic version guard / standalone record bind step.
pub struct NoGenericBindVersionPort;

impl GenericBindVersionPort for NoGenericBindVersionPort {
    fn assert_version<'a>(
        &'a self,
        _: &'a mut PgConnection,
        _: &'a AttachmentDispatchActor,
        _: &'a FieldBindSet,
        _: i64,
        _: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(guard_unavailable().into()) })
    }

    #[allow(clippy::too_many_arguments)]
    fn bump_version<'a>(
        &'a self,
        _: &'a mut PgConnection,
        _: &'a AttachmentDispatchActor,
        _: &'a FieldBindSet,
        _: i64,
        _: i64,
        _: i64,
        _: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(step_unavailable().into()) })
    }

    fn retain_version<'a>(
        &'a self,
        _: &'a mut PgConnection,
        _: &'a AttachmentDispatchActor,
        _: &'a FieldBindSet,
        _: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(guard_unavailable().into()) })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unbound_version_port_fails_closed_with_retained_terminals() {
        // The fail-closed port carries the exact retained codes and
        // messages; a bound composition replaces it per family.
        assert_eq!(guard_unavailable().code, "ATTACHMENT_TARGET_UNSUPPORTED");
        assert_eq!(
            guard_unavailable().message,
            "This file target has no atomic version guard."
        );
        assert_eq!(guard_unavailable().kind, FailureKind::InvalidInput);
        assert_eq!(
            step_unavailable().code,
            "RECORD_ATTACHMENT_BIND_UNSUPPORTED"
        );
        assert_eq!(
            step_unavailable().message,
            "This record does not support standalone document binding."
        );
        assert_eq!(step_unavailable().kind, FailureKind::InvalidInput);
    }
    use crate::application::finance_attachment_command::{BumpVersion, FinanceVersionStep};
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, PersistenceError, PgUnitOfWork, PgWorkFuture,
        TransactionOptions, load_migrations, migrate_database,
    };
    use erpx_platform_shared_server::public::{AssignmentId, RecordId, TimestampMillis, UserId};
    use erpx_workflow_server::public::commands::CommandDisposition;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};

    fn operation_name(operation: Operation) -> &'static str {
        match operation {
            Operation::Bind => "bind",
            Operation::Read => "read",
            _ => "other",
        }
    }

    #[derive(Clone, Default)]
    struct StubAuthorize {
        calls: Arc<Mutex<Vec<&'static str>>>,
    }

    impl GenericBindAuthorizePort for StubAuthorize {
        fn authorize<'a>(
            &'a self,
            _: &'a mut PgConnection,
            _: &'a AttachmentDispatchActor,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            operation: Operation,
            _: i64,
            _: &'a [&'a str],
            _: &'a [String],
        ) -> PgWorkFuture<
            'a,
            crate::application::attachment_dispatcher::DispatchedAttachmentScope,
            BusinessError,
        > {
            Box::pin(async move {
                self.calls.lock().unwrap().push(operation_name(operation));
                Ok(
                    crate::application::attachment_dispatcher::DispatchedAttachmentScope {
                        company_id: "company".into(),
                        branch_id: Some("branch".into()),
                        department_id: None,
                        version: 3,
                        editable: operation != Operation::Read,
                    },
                )
            })
        }
    }

    #[derive(Clone, Default)]
    struct StubVersions {
        calls: Arc<Mutex<Vec<&'static str>>>,
    }

    impl GenericBindVersionPort for StubVersions {
        fn assert_version<'a>(
            &'a self,
            _: &'a mut PgConnection,
            _: &'a AttachmentDispatchActor,
            _: &'a FieldBindSet,
            _: i64,
            _: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("assert");
                Ok(())
            })
        }

        #[allow(clippy::too_many_arguments)]
        fn bump_version<'a>(
            &'a self,
            _: &'a mut PgConnection,
            _: &'a AttachmentDispatchActor,
            _: &'a FieldBindSet,
            _: i64,
            _: i64,
            _: i64,
            _: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("bump");
                Ok(())
            })
        }

        fn retain_version<'a>(
            &'a self,
            _: &'a mut PgConnection,
            _: &'a AttachmentDispatchActor,
            _: &'a FieldBindSet,
            _: i64,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("retain");
                Ok(())
            })
        }
    }

    #[derive(Clone, Default)]
    struct StubFinance {
        calls: Arc<Mutex<Vec<&'static str>>>,
        permissions: Arc<Mutex<Vec<String>>>,
        bump_error: Arc<Mutex<Option<Error>>>,
    }

    impl FinanceAttachmentVersionPort for StubFinance {
        fn assert_version<'a>(
            &'a self,
            _: &'a mut PgConnection,
            _: &'a FinanceAttachmentActor,
            _: &'a str,
            _: &'a str,
            _: i64,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("assert");
                Ok(())
            })
        }

        fn bump_version<'a>(
            &'a self,
            _: &'a mut PgConnection,
            actor: &'a FinanceAttachmentActor,
            command: &'a CommandKey,
            call: BumpVersion<'a>,
        ) -> PgWorkFuture<'a, FinanceVersionStep, BusinessError> {
            let _ = command;
            Box::pin(async move {
                *self.permissions.lock().unwrap() = actor.permissions.clone();
                self.calls.lock().unwrap().push("bump");
                if let Some(error) = self.bump_error.lock().unwrap().take() {
                    return Err(error);
                }
                Ok(FinanceVersionStep {
                    target_type: call.target_type.to_owned(),
                    target_id: call.target_id.to_owned(),
                    changed: true,
                    version: call.expected_version + 1,
                })
            })
        }
    }

    fn command_actor() -> CommandActor {
        CommandActor {
            user_id: UserId::new("actor").unwrap(),
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            role: "admin".into(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: CommandField::Value("branch".into()),
            department_id: CommandField::Null,
            authority: CommandField::Omitted,
            iam: CommandField::Omitted,
            assignment_scope_kind: "holding".into(),
            assignment_scope_node_id: None,
        }
    }

    struct StubAuthority;

    impl PgCommandAuthority for StubAuthority {
        async fn lock_sources(
            &mut self,
            _: &mut PgConnection,
            _: &WorkflowRequest,
        ) -> Result<(), Error> {
            Ok(())
        }

        async fn authorize(
            &mut self,
            _: &mut PgConnection,
            _: &WorkflowRequest,
        ) -> Result<CommandActor, Error> {
            Ok(command_actor())
        }

        async fn verify_command(
            &mut self,
            _: &mut PgConnection,
            _: &CommandActor,
            _: &WorkflowRequest,
            _: CommandDisposition,
        ) -> Result<(), Error> {
            Ok(())
        }
    }

    struct FixedClock(i64);

    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    struct StubIds(AtomicU64);

    impl IdentifierSource for StubIds {
        fn next(&mut self) -> RecordId {
            self.0.fetch_add(1, Ordering::SeqCst);
            RecordId::new(uuid::Uuid::new_v4().to_string()).unwrap()
        }
    }

    fn dispatch_actor() -> AttachmentDispatchActor {
        AttachmentDispatchActor {
            user_id: "actor".into(),
            company_id: "company".into(),
            assignment_id: "assignment-1".into(),
            role: "admin".into(),
            email: "actor@example.com".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            permissions: vec!["records.write".into()],
            modules: vec!["files".into()],
            holding_id: "holding".into(),
            assignment_scope: "holding".into(),
            scope_kind: "holding".into(),
            person_user_ids: vec!["actor".into()],
            session_id: "session-1".into(),
            branch_slug: None,
            department_slug: None,
            expires_at: 9_999_999_999_999,
        }
    }

    async fn migrate(pool: &DatabasePool) {
        let migrations = load_migrations(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres"),
            MigrationTrack::HoldingWrite,
        )
        .await
        .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
            .await
            .unwrap();
    }

    #[allow(clippy::too_many_arguments)]
    async fn seed(
        c: &mut PgConnection,
        prefix: &str,
        target_type: &str,
        target_id: &str,
        purpose: &str,
        component: &str,
        required: i64,
    ) -> String {
        let set = format!("set-{prefix}");
        let link = format!("link-{prefix}");
        let upload = format!("upload-{prefix}");
        let source = format!("source-{prefix}");
        sqlx::query("INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,bound_at,bound_command_id,created_by,created_at,updated_at) VALUES($1,'company','branch',NULL,$2,$3,$4,$5,3,1,'internal','{}',$6,10,'draft',NULL,NULL,'actor',1000,1000)")
            .bind(&set).bind(target_type).bind(target_id).bind(component).bind(purpose).bind(required)
            .execute(&mut *c).await.unwrap();
        sqlx::query("INSERT INTO attachment_links(id,set_id,state,withdrawn_by,withdrawal_reason,withdrawn_at,bound_at,binding_type,binding_id,created_by,created_at,expires_at) VALUES($1,$2,'draft',NULL,NULL,NULL,NULL,NULL,NULL,'actor',1000,20000)")
            .bind(&link).bind(&set)
            .execute(&mut *c).await.unwrap();
        sqlx::query(
            "INSERT INTO upload_intents(id, owner_type, owner_id, purpose, original_name, media_type, declared_bytes, staging_key, status, created_by, expires_at, created_at, updated_at) VALUES ($1,$2,$3,$4,'evidence.pdf','application/pdf',10,$5,'ready','actor',10000,1000,1000)",
        )
        .bind(&upload).bind(target_type).bind(target_id).bind(purpose).bind(format!("staging-{prefix}"))
        .execute(&mut *c).await.unwrap();
        sqlx::query(
            "INSERT INTO attachments(id, upload_id, owner_type, owner_id, purpose, object_key, revision, original_name, media_type, bytes, checksum_sha256, created_by, created_at, company_id, detected_media_type, source_state, scanned_at, scanner_definition_at) VALUES ($1,$2,$3,$4,$5,$6,1,'evidence.pdf','application/pdf',10,repeat('a',64),'actor',1000,'company','application/pdf','available',1100,1100)",
        )
        .bind(&source).bind(&upload).bind(target_type).bind(target_id).bind(purpose).bind(format!("object-{prefix}"))
        .execute(&mut *c).await.unwrap();
        sqlx::query(
            "UPDATE attachment_links SET attachment_id=$1, upload_intent_id=$2 WHERE id=$3",
        )
        .bind(&source)
        .bind(&upload)
        .bind(&link)
        .execute(&mut *c)
        .await
        .unwrap();
        set
    }

    #[allow(clippy::too_many_arguments)]
    async fn call(
        c: &mut PgConnection,
        authorize: &StubAuthorize,
        versions: &StubVersions,
        finance: &StubFinance,
        set_id: &str,
        key: &str,
        expected: i64,
    ) -> Result<GenericBindResult, Error> {
        call_compat(
            c, authorize, versions, finance, set_id, key, expected, false,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn call_compat(
        c: &mut PgConnection,
        authorize: &StubAuthorize,
        versions: &StubVersions,
        finance: &StubFinance,
        set_id: &str,
        key: &str,
        expected: i64,
        compatibility_adapter: bool,
    ) -> Result<GenericBindResult, Error> {
        let env = |name: &str| match name {
            "ERPX_ATTACHMENTS_V2" => Some("true".to_owned()),
            _ => None,
        };
        let company = CompanyId::new("company").unwrap();
        let actor = dispatch_actor();
        let clock = FixedClock(1_700_000_000_000);
        let mut ids = StubIds(AtomicU64::new(0));
        let mut authority = StubAuthority;
        let role_modules = vec!["files".to_owned()];
        bind_generic_record_in_unit(
            c,
            &mut authority,
            &clock,
            &mut ids,
            authorize,
            versions,
            finance,
            &actor,
            &company,
            set_id,
            key,
            expected,
            &env,
            &["records.write"],
            &role_modules,
            compatibility_adapter,
        )
        .await
    }

    async fn run<T, F>(pool: &DatabasePool, work: F) -> Result<T, Error>
    where
        T: Send + 'static,
        F: for<'a> FnOnce(&'a mut PgConnection) -> PgWorkFuture<'a, T, BusinessError> + Send,
    {
        PgUnitOfWork::new(pool.clone())
            .run_once::<T, BusinessError, _>(TransactionOptions::default(), work)
            .await
    }

    fn error_code(result: &Result<GenericBindResult, Error>) -> String {
        match result {
            Err(PgTransactionError::Business(error)) => error.code.to_owned(),
            Err(PgTransactionError::Persistence(error)) => format!("persistence:{error:?}"),
            Ok(_) => "ok".to_owned(),
        }
    }

    #[tokio::test]
    async fn generic_bind_executes_replays_and_refuses_with_retained_contracts() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            migrate(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();

            // Happy path: authorize -> freeze -> prepare -> guard ->
            // version step -> files bind under one receipt.
            let set = seed(
                &mut connection, "happy", "asset", "asset-1", "manual", "record", 1,
            )
            .await;
            let authorize = StubAuthorize::default();
            let versions = StubVersions::default();
            let finance = StubFinance::default();
            let result = {
                let authorize = authorize.clone();
                let versions = versions.clone();
                let finance = finance.clone();
                let set_id = set.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(
                            c,
                            &authorize,
                            &versions,
                            &finance,
                            &set_id,
                            "generic-bind-key-0001",
                            3,
                        )
                        .await
                    })
                })
                .await
            }
            .unwrap();
            assert_eq!(result.set_id, set);
            assert_eq!(result.version, 4);
            assert_eq!(result.manifest.len(), 1);
            assert_eq!(result.manifest[0].link_id, "link-happy");
            assert_eq!(result.manifest[0].source_id, "source-happy");
            assert_eq!(result.manifest[0].checksum_sha256, "a".repeat(64));
            assert_eq!(authorize.calls.lock().unwrap().as_slice(), ["bind"]);
            assert_eq!(
                versions.calls.lock().unwrap().as_slice(),
                ["assert", "bump", "retain"]
            );
            assert!(finance.calls.lock().unwrap().is_empty());
            let (state, bound_command): (String, Option<String>) = sqlx::query_as(
                "SELECT state,bound_command_id FROM attachment_sets WHERE id=$1",
            )
            .bind(&set)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(state, "bound");
            assert_eq!(bound_command.as_deref(), Some("generic-bind-key-0001"));
            let link_row: (String, Option<String>, Option<String>) = sqlx::query_as(
                "SELECT state,binding_type,binding_id FROM attachment_links WHERE id='link-happy'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(link_row.0, "bound");
            assert_eq!(link_row.1.as_deref(), Some("record_document"));
            assert_eq!(link_row.2.as_deref(), Some("asset-1"));
            let bound_events: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM attachment_events WHERE set_id=$1 AND action='set.bound' AND actor_id='actor'",
            )
            .bind(&set)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(bound_events, 1);
            let receipt: (String, String) = sqlx::query_as(
                "SELECT operation,record_id FROM command_receipts WHERE command_id='generic-bind-key-0001'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(receipt, ("attachment.record.bind".into(), "asset-1".into()));

            // Exact replay: read authorization only, no guard/step
            // or prepare writes, identical result.
            let authorize = StubAuthorize::default();
            let versions = StubVersions::default();
            let finance = StubFinance::default();
            let replay = {
                let authorize = authorize.clone();
                let versions = versions.clone();
                let finance = finance.clone();
                let set_id = set.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(
                            c,
                            &authorize,
                            &versions,
                            &finance,
                            &set_id,
                            "generic-bind-key-0001",
                            3,
                        )
                        .await
                    })
                })
                .await
            }
            .unwrap();
            assert_eq!(replay, result);
            assert_eq!(authorize.calls.lock().unwrap().as_slice(), ["read"]);
            assert!(versions.calls.lock().unwrap().is_empty());

            // Stale expected version refuses before authorization.
            let stale_set = seed(
                &mut connection, "stale", "asset", "asset-2", "manual", "record", 1,
            )
            .await;
            let authorize = StubAuthorize::default();
            let stale = {
                let authorize = authorize.clone();
                let set_id = stale_set.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(
                            c,
                            &authorize,
                            &StubVersions::default(),
                            &StubFinance::default(),
                            &set_id,
                            "generic-bind-key-0002",
                            2,
                        )
                        .await
                    })
                })
                .await
            };
            assert_eq!(error_code(&stale), "ATTACHMENT_SET_STALE");
            assert!(authorize.calls.lock().unwrap().is_empty());

            // Action evidence must bind in its domain command.
            let action_set = seed(
                &mut connection, "action", "asset", "asset-3", "manual", "action", 1,
            )
            .await;
            let action = {
                let set_id = action_set.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(
                            c,
                            &StubAuthorize::default(),
                            &StubVersions::default(),
                            &StubFinance::default(),
                            &set_id,
                            "generic-bind-key-0003",
                            3,
                        )
                        .await
                    })
                })
                .await
            };
            assert_eq!(error_code(&action), "ACTION_EVIDENCE_DOMAIN_BIND_REQUIRED");

            // Required count: preparation refuses before the
            // version guard is asserted (retained precedence).
            let short_set = seed(
                &mut connection, "short", "asset", "asset-4", "manual", "record", 2,
            )
            .await;
            let authorize = StubAuthorize::default();
            let versions = StubVersions::default();
            let short = {
                let authorize = authorize.clone();
                let versions = versions.clone();
                let set_id = short_set.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(
                            c,
                            &authorize,
                            &versions,
                            &StubFinance::default(),
                            &set_id,
                            "generic-bind-key-0004",
                            3,
                        )
                        .await
                    })
                })
                .await
            };
            assert_eq!(error_code(&short), "ATTACHMENT_REQUIRED");
            assert_eq!(authorize.calls.lock().unwrap().as_slice(), ["bind"]);
            assert!(versions.calls.lock().unwrap().is_empty());

            // Finance version target: generic guard/step skipped,
            // the native Finance binder owns assert + step.
            let finance_set = seed(
                &mut connection,
                "fin",
                "supplier_bill",
                "bill-1",
                "invoice_document",
                "record",
                1,
            )
            .await;
            let authorize = StubAuthorize::default();
            let versions = StubVersions::default();
            let finance = StubFinance {
                calls: authorize.calls.clone(),
                permissions: Arc::new(Mutex::new(Vec::new())),
                bump_error: Arc::new(Mutex::new(None)),
            };
            let financed = {
                let authorize = authorize.clone();
                let versions = versions.clone();
                let finance = finance.clone();
                let set_id = finance_set.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(
                            c,
                            &authorize,
                            &versions,
                            &finance,
                            &set_id,
                            "generic-bind-key-0005",
                            3,
                        )
                        .await
                    })
                })
                .await
            }
            .unwrap();
            assert_eq!(financed.version, 4);
            assert_eq!(
                authorize.calls.lock().unwrap().as_slice(),
                ["bind", "assert", "bump"]
            );
            assert!(versions.calls.lock().unwrap().is_empty());
            assert_eq!(
                finance.permissions.lock().unwrap().as_slice(),
                ["records.write"]
            );
            let finance_state: String =
                sqlx::query_scalar("SELECT state FROM attachment_sets WHERE id=$1")
                    .bind(&finance_set)
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(finance_state, "bound");

            // Finance exact replay delegates to the finance
            // binder's bound-image replay (bump only, no assert).
            let authorize = StubAuthorize::default();
            let versions = StubVersions::default();
            let finance = StubFinance::default();
            let financed_replay = {
                let authorize = authorize.clone();
                let versions = versions.clone();
                let finance = finance.clone();
                let set_id = finance_set.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(
                            c,
                            &authorize,
                            &versions,
                            &finance,
                            &set_id,
                            "generic-bind-key-0005",
                            3,
                        )
                        .await
                    })
                })
                .await
            }
            .unwrap();
            assert_eq!(financed_replay.version, 4);
            assert_eq!(financed_replay.set_id, finance_set);
            assert_eq!(finance.calls.lock().unwrap().as_slice(), ["bump"]);

            // Compatibility dialect (Stage 3 §3.1): the record bind
            // lands under `attachment.compatibility.bind` /
            // `legacy_upload_adapter` on the deterministic upload key,
            // and exact replay reads the same receipt once.
            let compat_set = seed(
                &mut connection, "compat", "asset", "asset-9", "manual", "record", 1,
            )
            .await;
            let authorize = StubAuthorize::default();
            let versions = StubVersions::default();
            let finance = StubFinance::default();
            let compat = {
                let authorize = authorize.clone();
                let versions = versions.clone();
                let finance = finance.clone();
                let set_id = compat_set.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call_compat(
                            c,
                            &authorize,
                            &versions,
                            &finance,
                            &set_id,
                            "legacy-upload-bind-upload-compat1",
                            3,
                            true,
                        )
                        .await
                    })
                })
                .await
            }
            .unwrap();
            assert_eq!(compat.version, 4);
            assert_eq!(authorize.calls.lock().unwrap().as_slice(), ["bind"]);
            assert_eq!(
                versions.calls.lock().unwrap().as_slice(),
                ["assert", "bump", "retain"]
            );
            assert!(finance.calls.lock().unwrap().is_empty());
            let compat_link_type: String =
                sqlx::query_scalar("SELECT binding_type FROM attachment_links WHERE id='link-compat'")
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(compat_link_type, "legacy_upload_adapter");
            let compat_receipt: (String, String) = sqlx::query_as(
                "SELECT operation,record_id FROM command_receipts WHERE command_id='legacy-upload-bind-upload-compat1'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(
                compat_receipt,
                ("attachment.compatibility.bind".into(), "asset-9".into())
            );

            let authorize = StubAuthorize::default();
            let versions = StubVersions::default();
            let compat_replay = {
                let authorize = authorize.clone();
                let versions = versions.clone();
                let set_id = compat_set.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call_compat(
                            c,
                            &authorize,
                            &versions,
                            &StubFinance::default(),
                            &set_id,
                            "legacy-upload-bind-upload-compat1",
                            3,
                            true,
                        )
                        .await
                    })
                })
                .await
            }
            .unwrap();
            assert_eq!(compat_replay, compat);
            assert_eq!(authorize.calls.lock().unwrap().as_slice(), ["read"]);
            assert!(versions.calls.lock().unwrap().is_empty());
            let compat_receipts: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM command_receipts WHERE command_id='legacy-upload-bind-upload-compat1'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(compat_receipts, 1);
            let compat_events: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM attachment_events WHERE set_id=$1 AND action='set.bound' AND actor_id='actor'",
            )
            .bind(&compat_set)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(compat_events, 1);

            // Compatibility action evidence (employee_request BIND rows)
            // binds as record-document kind under the same dialect.
            let action_compat_set = seed(
                &mut connection,
                "compat-action",
                "employee_request",
                "emp-1",
                "request_evidence",
                "action",
                1,
            )
            .await;
            let action_compat = {
                let set_id = action_compat_set.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call_compat(
                            c,
                            &StubAuthorize::default(),
                            &StubVersions::default(),
                            &StubFinance::default(),
                            &set_id,
                            "legacy-upload-bind-upload-compat2",
                            3,
                            true,
                        )
                        .await
                    })
                })
                .await
            }
            .unwrap();
            assert_eq!(action_compat.version, 4);
            let action_link_type: String = sqlx::query_scalar(
                "SELECT binding_type FROM attachment_links WHERE id='link-compat-action'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(action_link_type, "legacy_upload_adapter");
            let action_receipt: String = sqlx::query_scalar(
                "SELECT operation FROM command_receipts WHERE command_id='legacy-upload-bind-upload-compat2'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(action_receipt, "attachment.compatibility.bind");

            // Compatibility brand publication keeps publication_source,
            // lands under the publication compat operation and does
            // not step the version.
            let brand_compat_set = seed(
                &mut connection,
                "compat-brand",
                "holding_brand",
                "brand-1",
                "primary",
                "publication",
                1,
            )
            .await;
            let versions = StubVersions::default();
            let brand_compat = {
                let versions = versions.clone();
                let set_id = brand_compat_set.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call_compat(
                            c,
                            &StubAuthorize::default(),
                            &versions,
                            &StubFinance::default(),
                            &set_id,
                            "legacy-upload-bind-upload-compat3",
                            3,
                            true,
                        )
                        .await
                    })
                })
                .await
            }
            .unwrap();
            assert_eq!(brand_compat.version, 3);
            assert_eq!(
                versions.calls.lock().unwrap().as_slice(),
                ["assert", "retain"]
            );
            let brand_receipt: String = sqlx::query_scalar(
                "SELECT operation FROM command_receipts WHERE command_id='legacy-upload-bind-upload-compat3'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(
                brand_receipt,
                "attachment.publication-source.compatibility-bind"
            );
            let brand_link_type: String = sqlx::query_scalar(
                "SELECT binding_type FROM attachment_links WHERE id='link-compat-brand'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(brand_link_type, "publication_source");

            // Non-brand publication in compat mode is the distinct 422.
            let pub_set = seed(
                &mut connection, "compat-pub", "asset", "asset-10", "manual", "publication", 1,
            )
            .await;
            let pub_refused = {
                let set_id = pub_set.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call_compat(
                            c,
                            &StubAuthorize::default(),
                            &StubVersions::default(),
                            &StubFinance::default(),
                            &set_id,
                            "legacy-upload-bind-upload-compat4",
                            3,
                            true,
                        )
                        .await
                    })
                })
                .await
            };
            assert_eq!(error_code(&pub_refused), "PUBLICATION_SOURCE_UNSUPPORTED");

            // Compatibility finance targets still delegate to the
            // native Finance binder (no generic guard/step).
            let compat_finance_set = seed(
                &mut connection,
                "compat-fin",
                "supplier_bill",
                "bill-2",
                "invoice_document",
                "record",
                1,
            )
            .await;
            let versions = StubVersions::default();
            let finance = StubFinance::default();
            let compat_financed = {
                let versions = versions.clone();
                let finance = finance.clone();
                let set_id = compat_finance_set.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call_compat(
                            c,
                            &StubAuthorize::default(),
                            &versions,
                            &finance,
                            &set_id,
                            "legacy-upload-bind-upload-compat5",
                            3,
                            true,
                        )
                        .await
                    })
                })
                .await
            }
            .unwrap();
            assert_eq!(compat_financed.version, 4);
            assert!(versions.calls.lock().unwrap().is_empty());
            assert_eq!(
                finance.calls.lock().unwrap().as_slice(),
                ["assert", "bump"]
            );

            let retry_set = seed(
                &mut connection,
                "fin-retry",
                "supplier_bill",
                "bill-3",
                "invoice_document",
                "record",
                1,
            )
            .await;
            let retry_finance = StubFinance {
                bump_error: Arc::new(Mutex::new(Some(PgTransactionError::Persistence(
                    PersistenceError::serialization_failure("FINANCE_BUMP_SERIALIZATION"),
                )))),
                ..StubFinance::default()
            };
            let retry_result = {
                let finance = retry_finance.clone();
                let set_id = retry_set.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(
                            c,
                            &StubAuthorize::default(),
                            &StubVersions::default(),
                            &finance,
                            &set_id,
                            "generic-bind-key-0006",
                            3,
                        )
                        .await
                    })
                })
                .await
            };
            assert!(matches!(
                &retry_result,
                Err(PgTransactionError::Persistence(error))
                    if error.retryable() && error.code == "FINANCE_BUMP_SERIALIZATION"
            ));
            assert_eq!(
                retry_finance.calls.lock().unwrap().as_slice(),
                ["assert", "bump"]
            );
            let retry_state: String =
                sqlx::query_scalar("SELECT state FROM attachment_sets WHERE id=$1")
                    .bind(&retry_set)
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(retry_state, "draft");

            let denied_set = seed(
                &mut connection,
                "fin-denied",
                "supplier_bill",
                "bill-4",
                "invoice_document",
                "record",
                1,
            )
            .await;
            let denied_finance = StubFinance {
                bump_error: Arc::new(Mutex::new(Some(PgTransactionError::Business(
                    BusinessError::new(
                        FailureKind::Forbidden,
                        "PERMISSION_REQUIRED",
                        "Your selected role does not grant this permission.",
                    ),
                )))),
                ..StubFinance::default()
            };
            let denied_result = {
                let finance = denied_finance.clone();
                let set_id = denied_set.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(
                            c,
                            &StubAuthorize::default(),
                            &StubVersions::default(),
                            &finance,
                            &set_id,
                            "generic-bind-key-0007",
                            3,
                        )
                        .await
                    })
                })
                .await
            };
            assert_eq!(error_code(&denied_result), "PERMISSION_REQUIRED");
        })
        .await;
    }
}
