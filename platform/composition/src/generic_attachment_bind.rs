//! Files-owned standalone bind effects on an already authorized Holding unit.
use erpx_files_server::public::{
    attachment_command::GenericRecordBindKind,
    field_visit_bind::{
        CurrentGenericBindSet, FieldBindManifestItem, FieldBindSet, read_generic_bind_set,
    },
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, IdentifierSource,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandEventScope, CommandField, CommandJson, PgCommandAuthority,
    PgCommandLedger, PgOwnerCommandEffects, SourceOrderedWorkflowRequest, WorkflowOutput,
    WorkflowRecordIdentity, WorkflowRequest, validate_key,
};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

/// The concrete record owner verifies its retained authority and version
/// sources inside this unit. Finance's whole-command binder has its own
/// receipt and does not implement this generic workflow.
pub trait GenericBindOwner: Send {
    fn require_sources<'a>(
        &'a mut self,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    fn prepare<'a>(
        &'a mut self,
        c: &'a mut PgConnection,
        actor: &'a CommandActor,
        set: &'a FieldBindSet,
        expected_version: i64,
    ) -> PgWorkFuture<'a, i64, BusinessError>;

    fn step<'a>(
        &'a mut self,
        c: &'a mut PgConnection,
        actor: &'a CommandActor,
        set: &'a FieldBindSet,
        expected_version: i64,
        next_version: i64,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    fn retain<'a>(
        &'a mut self,
        c: &'a mut PgConnection,
        actor: &'a CommandActor,
        set: &'a FieldBindSet,
        version: i64,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    /// Read authority for the exact retained target under the current actor.
    /// The owner adapter is constructed from the same selected work context
    /// as the Workflow authority.
    fn verify_replay<'a>(
        &'a mut self,
        c: &'a mut PgConnection,
        set: &'a FieldBindSet,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GenericBindResult {
    pub set_id: String,
    pub version: i64,
    pub manifest: Vec<FieldBindManifestItem>,
}

fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_SET_CHANGED",
        "The original file binding changed. Refresh before retrying.",
    )
    .into()
}

struct Effects<'a, O> {
    owner: &'a mut O,
    source: CurrentGenericBindSet,
    kind: GenericRecordBindKind,
    expected: i64,
    version: i64,
    now: i64,
    company: &'a CompanyId,
    actor_id: &'a str,
    policy_and_manifest: Option<(i64, Vec<FieldBindManifestItem>)>,
}

impl<O: GenericBindOwner> PgOwnerCommandEffects for Effects<'_, O> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        self.owner.require_sources(c).await
    }

    async fn prepare(
        &mut self,
        c: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        if actor.user_id.as_str() != self.actor_id || &actor.company_id != self.company {
            return Err(changed());
        }
        let set = self.source.data();
        let policy = self.owner.prepare(c, actor, set, self.expected).await?;
        let manifest = self.source.prepare(c, policy).await?;
        let result = GenericBindResult {
            set_id: set.id.clone(),
            version: self.version,
            manifest,
        };
        let output = WorkflowOutput {
            version: result.version,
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
        self.policy_and_manifest = Some((policy, result.manifest));
        Ok(output)
    }

    async fn apply(
        &mut self,
        c: &mut PgConnection,
        actor: &CommandActor,
        command: &WorkflowRequest,
    ) -> Result<(), Error> {
        let (policy, expected_manifest) = self.policy_and_manifest.as_ref().ok_or_else(changed)?;
        if self.kind == GenericRecordBindKind::RecordDocument {
            self.owner
                .step(c, actor, self.source.data(), self.expected, self.version)
                .await?;
        }
        let actual = self
            .source
            .apply(
                c,
                self.kind.binding_type(),
                *policy,
                self.actor_id,
                &command.key,
                self.now,
            )
            .await?;
        if actual != *expected_manifest {
            return Err(changed());
        }
        Ok(())
    }

    async fn retain(
        &mut self,
        c: &mut PgConnection,
        actor: &CommandActor,
        command: &WorkflowRequest,
    ) -> Result<(), Error> {
        self.owner
            .retain(c, actor, self.source.data(), self.version)
            .await?;
        let (_, manifest) = self.policy_and_manifest.as_ref().ok_or_else(changed)?;
        read_generic_bind_set(c, self.company, &self.source.data().id)
            .await?
            .verify_replay(
                c,
                self.kind.binding_type(),
                &command.key,
                self.actor_id,
                manifest,
            )
            .await
    }
}

pub struct BindInUnit<'a, A, C, I, O> {
    pub connection: &'a mut PgConnection,
    pub authority: &'a mut A,
    pub clock: &'a C,
    pub identifiers: &'a mut I,
    pub owner: &'a mut O,
    pub company: &'a CompanyId,
    pub actor_id: &'a str,
    pub set_id: &'a str,
    pub key: &'a str,
    pub expected: i64,
}

/// The caller supplies live Workflow authority for execute and replay, a
/// scoped owner port, the enabled Files mode and a pre-snapshot source fence.
/// Propagate every error to the enclosing serializable transaction.
pub async fn bind_in_unit<A, C, I, O>(
    args: BindInUnit<'_, A, C, I, O>,
) -> Result<GenericBindResult, Error>
where
    A: PgCommandAuthority,
    C: Clock + Sync,
    I: IdentifierSource,
    O: GenericBindOwner,
{
    let BindInUnit {
        connection,
        authority,
        clock,
        identifiers,
        owner,
        company,
        actor_id,
        set_id,
        key,
        expected,
    } = args;
    validate_key(key)?;
    owner.require_sources(connection).await?;
    let source = read_generic_bind_set(connection, company, set_id).await?;
    let set = source.data();
    let kind = GenericRecordBindKind::for_target(&set.target_type, &set.component_kind)?;
    let version = kind.bind_version(set.expected_version, expected)?;
    let input = format!(
        "{{\"setId\":{},\"expectedTargetVersion\":{expected}}}",
        serde_json::to_string(set_id).map_err(|_| changed())?
    );
    let command = SourceOrderedWorkflowRequest {
        key: key.into(),
        operation: kind.operation().into(),
        record_id: WorkflowRecordIdentity::from_utf16(set.target_id.encode_utf16().collect()),
        input: CommandJson::parse(&input)?,
    };
    let mut effects = Effects {
        owner,
        source,
        kind,
        expected,
        version,
        now: clock.now().get(),
        company,
        actor_id,
        policy_and_manifest: None,
    };
    let outcome = PgCommandLedger::new(company.clone(), connection, authority, clock, identifiers)
        .execute_source_ordered(&command, &mut effects)
        .await?;
    let result: GenericBindResult =
        serde_json::from_str(outcome.result.as_str()).map_err(|_| changed())?;
    if result.set_id != set_id || result.version != version {
        return Err(changed());
    }
    if outcome.replayed {
        effects
            .owner
            .verify_replay(connection, effects.source.data())
            .await?;
        effects
            .source
            .verify_replay(
                connection,
                kind.binding_type(),
                key,
                actor_id,
                &result.manifest,
            )
            .await?;
    }
    Ok(result)
}

#[cfg(feature = "existing-business")]
use erpx_files_server::public::attachment_dispatcher::AttachmentDispatchActor;
#[cfg(feature = "existing-business")]
use erpx_files_server::public::generic_attachment_bind::{
    GenericBindAuthorizePort, GenericBindVersionPort,
    bind_generic_record_in_unit as bind_generic_record_executor,
};
#[cfg(feature = "existing-business")]
use erpx_identity_access_server::public::work_context::WorkScopeKind;
#[cfg(feature = "existing-business")]
use erpx_identity_access_server::public::{
    effective_authority::AuthorizedWorkContext,
    selected_command_authority::require_selected_actor_current,
};
#[cfg(feature = "existing-business")]
use erpx_workflow_server::public::commands::{CommandDisposition, command_fingerprint};

#[cfg(feature = "existing-business")]
struct Selected<'a, C> {
    context: &'a AuthorizedWorkContext,
    clock: &'a C,
    receipt_scope: Option<(Option<String>, Option<String>)>,
}

#[cfg(feature = "existing-business")]
impl<C: Clock + Sync> Selected<'_, C> {
    async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        require_selected_actor_current(c, self.context, self.clock.now().get()).await
    }
}

#[cfg(feature = "existing-business")]
impl<C: Clock + Sync> PgCommandAuthority for Selected<'_, C> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        self.require_current(c).await
    }

    async fn authorize(
        &mut self,
        c: &mut PgConnection,
        command: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        self.require_current(c).await?;
        let mut actor = crate::brand_identity::command_actor(self.context)?;
        if let Some((branch, department)) = &self.receipt_scope {
            let branch = branch.clone().map_or(CommandField::Null, CommandField::Value);
            let department = department
                .clone()
                .map_or(CommandField::Null, CommandField::Value);
            if actor.branch_id != branch || actor.department_id != department {
                // The old Files commit replaced the fingerprint scope with the set scope.
                // Keep the selected scope only for an exact receipt from the earlier native
                // unit. The Workflow ledger holds the command-key lock and still verifies
                // the full receipt using the selected representation.
                let selected_hash = command_fingerprint(
                    &actor,
                    &command.operation,
                    &command.record_id,
                    &command.input,
                )?;
                let retained_selected_receipt: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM command_receipts WHERE command_id=$1 AND request_hash=$2 AND actor_id=$3 AND operation=$4 AND record_id=$5)",
                )
                .bind(&command.key)
                .bind(selected_hash)
                .bind(actor.user_id.as_str())
                .bind(&command.operation)
                .bind(&command.record_id)
                .fetch_one(c)
                .await?;
                if !retained_selected_receipt {
                    actor.branch_id = branch;
                    actor.department_id = department;
                }
            }
        }
        Ok(actor)
    }

    async fn verify_command(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
        _: CommandDisposition,
    ) -> Result<(), Error> {
        self.require_current(c).await
    }
}

#[cfg(feature = "existing-business")]
mod brand_publication {
    use super::*;
    use erpx_brand_server::public::branding::{
        BrandActor, BrandAttachmentAccess, BrandAttachmentTarget, PgBranding,
    };

    // All three Brand source policies share version 1. The owner field is
    // intentionally closed to the existing publication purposes.
    fn publication_policy(set: &FieldBindSet) -> Result<BrandAttachmentTarget, BusinessError> {
        match (
            set.target_type.as_str(),
            set.purpose_key.as_str(),
            set.component_kind.as_str(),
        ) {
            ("holding_brand", "primary" | "inverse", "publication") => {
                Ok(BrandAttachmentTarget::Holding)
            }
            ("branch_brand", "primary" | "inverse", "publication") => {
                Ok(BrandAttachmentTarget::Branch)
            }
            ("company_storefront_brand", "logo", "publication") => {
                Ok(BrandAttachmentTarget::CompanyStorefront)
            }
            _ => Err(BusinessError::invalid(
                "ATTACHMENT_POLICY_UNKNOWN",
                "This file purpose is not registered for the selected record and context.",
            )),
        }
    }

    struct Owner<'a, C> {
        actor: BrandActor,
        clock: &'a C,
    }

    impl<C: Clock + Sync> Owner<'_, C> {
        async fn require_target(
            &self,
            c: &mut PgConnection,
            set: &FieldBindSet,
            expected: i64,
            access: BrandAttachmentAccess,
        ) -> Result<(), Error> {
            let target = publication_policy(set)?;
            let scope = PgBranding::new(c, &self.actor, self.clock.now().get())
                .authorize_attachment_target(target, &set.target_id, access)
                .await?;
            if scope.version != expected {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "ATTACHMENT_TARGET_CHANGED",
                    "The record changed before evidence was bound.",
                )
                .into());
            }
            Ok(())
        }
    }

    impl<C: Clock + Sync> GenericBindOwner for Owner<'_, C> {
        fn require_sources<'a>(
            &'a mut self,
            _: &'a mut PgConnection,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            // Brand's current target checks lock the active assignment.
            // The caller supplies the selected serializable Files unit.
            Box::pin(async { Ok(()) })
        }

        fn prepare<'a>(
            &'a mut self,
            c: &'a mut PgConnection,
            actor: &'a CommandActor,
            set: &'a FieldBindSet,
            expected: i64,
        ) -> PgWorkFuture<'a, i64, BusinessError> {
            Box::pin(async move {
                let mut receipt_actor = actor.clone();
                receipt_actor.branch_id = self.actor.command.branch_id.clone();
                receipt_actor.department_id = self.actor.command.department_id.clone();
                if receipt_actor != self.actor.command {
                    return Err(changed());
                }
                self.require_target(c, set, expected, BrandAttachmentAccess::Bind)
                    .await?;
                erpx_files_server::public::attachment_features::require_attachment_uploads_not_frozen_binding()?;
                Ok(1)
            })
        }

        fn step<'a>(
            &'a mut self,
            _: &'a mut PgConnection,
            _: &'a CommandActor,
            _: &'a FieldBindSet,
            _: i64,
            _: i64,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            // Publication-source binding never changes the owner version.
            Box::pin(async { Err(changed()) })
        }

        fn retain<'a>(
            &'a mut self,
            c: &'a mut PgConnection,
            _: &'a CommandActor,
            set: &'a FieldBindSet,
            version: i64,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.require_target(c, set, version, BrandAttachmentAccess::Bind)
                    .await
            })
        }

        fn verify_replay<'a>(
            &'a mut self,
            c: &'a mut PgConnection,
            set: &'a FieldBindSet,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.require_target(c, set, set.expected_version, BrandAttachmentAccess::Read)
                    .await
            })
        }
    }

    /// Bind a Brand publication source through the same selected unit as its
    /// Files manifest, audit event and Workflow receipt. The shared dispatcher
    /// supplies enabled Files mode and an already-selected write context.
    pub async fn bind_brand_publication_in_unit<C, I>(
        c: &mut PgConnection,
        current: &AuthorizedWorkContext,
        clock: &C,
        identifiers: &mut I,
        set_id: &str,
        key: &str,
        expected: i64,
    ) -> Result<GenericBindResult, Error>
    where
        C: Clock + Sync,
        I: IdentifierSource,
    {
        let mut authority = Selected {
            context: current,
            clock,
            receipt_scope: None,
        };
        authority.require_current(c).await?;
        let company = &current.selection().workspace().company_id;
        let source = read_generic_bind_set(c, company, set_id).await?;
        authority.receipt_scope = Some((
            source.data().branch_id.clone(),
            source.data().department_id.clone(),
        ));
        let mut owner = Owner {
            actor: crate::brand_identity::brand_actor(current)?,
            clock,
        };
        bind_in_unit(BindInUnit {
            connection: c,
            authority: &mut authority,
            clock,
            identifiers,
            owner: &mut owner,
            company: &current.selection().workspace().company_id,
            actor_id: current.user_id().as_str(),
            set_id,
            key,
            expected,
        })
        .await
    }
}

#[cfg(feature = "existing-business")]
pub use brand_publication::bind_brand_publication_in_unit;

#[cfg(feature = "existing-business")]
mod pms_record {
    use super::*;
    use erpx_commercial_server::public::purchases::{
        CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
        PurchaseRequest, require_commercial_authority_sources_held,
    };
    use erpx_pms_server::public::{PmsAttachmentRecord, PmsAttachmentRecordKind};

    fn target_changed() -> Error {
        BusinessError::new(
            FailureKind::Conflict,
            "ATTACHMENT_TARGET_CHANGED",
            "The record changed before evidence was bound.",
        )
        .into()
    }

    pub struct PmsAttachmentPurchases<'a> {
        pub catalogue: &'a CommercialCatalogue,
        pub mode: PackageEnforcementMode,
    }

    struct Owner<'a, C> {
        context: &'a AuthorizedWorkContext,
        clock: &'a C,
        purchases: PmsAttachmentPurchases<'a>,
    }

    impl<C: Clock + Sync> Owner<'_, C> {
        async fn record(
            &self,
            c: &mut PgConnection,
            set: &FieldBindSet,
            read: bool,
        ) -> Result<PmsAttachmentRecord, Error> {
            if set.component_kind != "record" {
                return Err(changed());
            }
            let kind = PmsAttachmentRecordKind::from_policy(&set.target_type, &set.purpose_key)
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "ATTACHMENT_POLICY_UNKNOWN",
                        "This file purpose is not registered for the selected record and context.",
                    )
                })?;
            let permission = if read {
                "pms.read"
            } else {
                kind.bind_permission()
            };
            if !self.context.has_permission(permission) {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "ATTACHMENT_FORBIDDEN",
                    "Your current assignment cannot access files for this record.",
                )
                .into());
            }
            let workspace = self.context.selection().workspace();
            PgCompanyPurchaseReader::new(
                self.context.holding_id().clone(),
                workspace.company_id.clone(),
                c,
                self.purchases.catalogue,
            )
            .inspect(
                &PurchaseRequest {
                    capabilities: vec![kind.capability().into()],
                    purpose: if read {
                        CapabilityPurpose::History
                    } else {
                        CapabilityPurpose::SettleExisting
                    },
                    mode: self.purchases.mode,
                },
                self.clock.now(),
            )
            .await?
            .require_allowed()?;
            PmsAttachmentRecord::lock(
                c,
                workspace.company_id.as_str(),
                workspace.branch_id.as_ref().map(|id| id.as_str()),
                &set.target_id,
                kind,
            )
            .await
        }
    }

    impl<C: Clock + Sync> GenericBindOwner for Owner<'_, C> {
        fn require_sources<'a>(
            &'a mut self,
            c: &'a mut PgConnection,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move { require_commercial_authority_sources_held(c).await })
        }
        fn prepare<'a>(
            &'a mut self,
            c: &'a mut PgConnection,
            _: &'a CommandActor,
            set: &'a FieldBindSet,
            expected: i64,
        ) -> PgWorkFuture<'a, i64, BusinessError> {
            Box::pin(async move {
                let record = self.record(c, set, false).await?;
                erpx_files_server::public::attachment_features::require_attachment_uploads_not_frozen_binding()?;
                if record.version() != expected {
                    return Err(target_changed());
                }
                Ok(1)
            })
        }
        fn step<'a>(
            &'a mut self,
            c: &'a mut PgConnection,
            _: &'a CommandActor,
            set: &'a FieldBindSet,
            expected: i64,
            next: i64,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                let record = self.record(c, set, false).await?;
                if record.step(c, expected, self.clock.now().get()).await? != next {
                    return Err(changed());
                }
                Ok(())
            })
        }
        fn retain<'a>(
            &'a mut self,
            c: &'a mut PgConnection,
            _: &'a CommandActor,
            set: &'a FieldBindSet,
            version: i64,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                if self.record(c, set, false).await?.version() != version {
                    return Err(changed());
                }
                Ok(())
            })
        }
        fn verify_replay<'a>(
            &'a mut self,
            c: &'a mut PgConnection,
            set: &'a FieldBindSet,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.record(c, set, true).await?;
                Ok(())
            })
        }
    }

    pub struct BindPmsRecord<'a, C, I> {
        pub connection: &'a mut PgConnection,
        pub current: &'a AuthorizedWorkContext,
        pub clock: &'a C,
        pub identifiers: &'a mut I,
        pub purchases: PmsAttachmentPurchases<'a>,
        pub set_id: &'a str,
        pub key: &'a str,
        pub expected: i64,
    }

    /// Call on the selected serializable write unit with Commercial's
    /// authority sources locked before selecting the actor.
    pub async fn bind_pms_record_in_unit<C: Clock + Sync, I: IdentifierSource>(
        args: BindPmsRecord<'_, C, I>,
    ) -> Result<GenericBindResult, Error> {
        let BindPmsRecord {
            connection: c,
            current,
            clock,
            identifiers,
            purchases,
            set_id,
            key,
            expected,
        } = args;
        let company = &current.selection().workspace().company_id;
        let mut authority = Selected {
            context: current,
            clock,
            receipt_scope: None,
        };
        authority.require_current(c).await?;
        let source = read_generic_bind_set(c, company, set_id).await?;
        let set = source.data();
        authority.receipt_scope = Some((set.branch_id.clone(), set.department_id.clone()));
        let mut owner = Owner {
            context: current,
            clock,
            purchases,
        };
        bind_in_unit(BindInUnit {
            connection: c,
            authority: &mut authority,
            clock,
            identifiers,
            owner: &mut owner,
            company,
            actor_id: current.user_id().as_str(),
            set_id,
            key,
            expected,
        })
        .await
    }
}

#[cfg(feature = "existing-business")]
pub use pms_record::{BindPmsRecord, PmsAttachmentPurchases, bind_pms_record_in_unit};

/// The result of routing a generic bind on the selected Holding transaction.
/// A retained owner is a routing outcome, never a failed native command.
#[cfg(feature = "existing-business")]
#[derive(Debug)]
pub enum SharedGenericBindOutcome {
    Applied(GenericBindResult),
    Retained {
        route: crate::field_attachment_link_routing::BindSetRoute,
        compatibility_adapter: bool,
    },
}

#[cfg(feature = "existing-business")]
pub struct BindReadyShared<'a, C, I> {
    pub connection: &'a mut PgConnection,
    pub current: &'a AuthorizedWorkContext,
    pub clock: &'a C,
    pub identifiers: &'a mut I,
    pub purchases: PmsAttachmentPurchases<'a>,
    pub set_id: &'a str,
    pub key: &'a str,
    pub expected: i64,
}

/// Execute the proven generic owner handlers on the same connection that
/// decides the owner. The caller must prepare Commercial and bind routing
/// fences before selecting Identity, and enforce Files feature admission.
#[cfg(feature = "existing-business")]
pub async fn bind_ready_shared_generic_in_unit<C: Clock + Sync, I: IdentifierSource + Send>(
    args: BindReadyShared<'_, C, I>,
) -> Result<SharedGenericBindOutcome, Error> {
    let BindReadyShared {
        connection: c,
        current,
        clock,
        identifiers,
        purchases,
        set_id,
        key,
        expected,
    } = args;
    use crate::field_attachment_link_routing::{
        NativeGenericBindOwner, inspect_bind_set_routing,
    };

    let company = &current.selection().workspace().company_id;
    let route = inspect_bind_set_routing(c, company, set_id).await?;
    let result = match route.native_generic_owner() {
        Some(NativeGenericBindOwner::BrandPublication) => {
            bind_brand_publication_in_unit(c, current, clock, identifiers, set_id, key, expected)
                .await?
        }
        Some(NativeGenericBindOwner::PmsRecord) => {
            current.require_permission("pms.read")?;
            bind_pms_record_in_unit(BindPmsRecord {
                connection: c,
                current,
                clock,
                identifiers,
                purchases,
                set_id,
                key,
                expected,
            })
            .await?
        }
        Some(NativeGenericBindOwner::GenericRecord) => {
            let ports = crate::attachment_dispatcher_ports::StaffAttachmentDispatcherPorts::new();
            let portal = crate::generic_bind_family_versions::StaffPortalCollaborationVersions;
            let sensitive = crate::generic_bind_family_versions::StaffSensitiveVersions;
            let remaining = crate::generic_bind_family_versions::StaffRemainingVersions;
            let catalogue: Vec<&str> = permission_ids().iter().map(String::as_str).collect();
            let role_modules = current.modules().to_vec();
            let versions = erpx_files_server::public::generic_attachment_bind::AuthorizeGenericBindVersions::new(
                &ports,
                &portal,
                &sensitive,
                &remaining,
                &catalogue,
                &role_modules,
                clock.now().get(),
            );
            bind_generic_record_shared_in_unit(
                c,
                current,
                clock,
                identifiers,
                &ports,
                &versions,
                set_id,
                key,
                expected,
                route.uses_compatibility_adapter(),
            )
            .await?
        }
        None => {
            return Ok(SharedGenericBindOutcome::Retained {
                route: route.route(),
                compatibility_adapter: route.uses_compatibility_adapter(),
            });
        }
    };
    route.require_current(c).await?;
    Ok(SharedGenericBindOutcome::Applied(result))
}

/// Permission-catalogue ids for dispatcher authorization, extracted once
/// from the checked-in generated catalogue (OC99 §3.1 precedent).
#[cfg(feature = "existing-business")]
pub(crate) fn permission_ids() -> &'static Vec<String> {
    static IDS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    IDS.get_or_init(|| {
        let document: serde_json::Value = serde_json::from_str(include_str!(
            "../../../platform/contracts/src/permission-catalog.generated.json"
        ))
        .expect("permission catalogue contract must be valid JSON");
        document
            .as_array()
            .expect("permission catalogue array")
            .iter()
            .filter_map(|entry| {
                entry
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .map(ToOwned::to_owned)
            })
            .collect()
    })
}

/// Build the dispatcher actor from the sealed selected context (OC99 §3.1).
/// `email` has no getter on `AuthorizedWorkContext`; it is consumed only by
/// the portal-collaboration dispatcher branch, so generic staff binds pass
/// empty until a sourced email exists (named NO-GO in the OC112 report).
#[cfg(feature = "existing-business")]
pub(crate) fn dispatch_actor(current: &AuthorizedWorkContext) -> AttachmentDispatchActor {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    let scope = match assignment.scope_kind {
        WorkScopeKind::Holding => "holding",
        WorkScopeKind::Branch => "branch",
        WorkScopeKind::Department => "department",
    };
    AttachmentDispatchActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        email: String::new(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        holding_id: current.holding_id().as_str().to_owned(),
        assignment_scope: scope.to_owned(),
        scope_kind: scope.to_owned(),
        person_user_ids: current
            .command_iam_metadata()
            .person_user_ids
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
        session_id: current.session_id().as_str().to_owned(),
        branch_slug: workspace.branch_slug.clone(),
        department_slug: workspace.department_slug.clone(),
        expires_at: current.expires_at(),
    }
}

/// Bind a generic standalone record through the Files-owned OC60 executor
/// on this selected serializable unit (OC99 §5 step 3): constructs the
/// `Selected` Workflow authority with the set receipt scope, the existing
/// composition `FinanceVersionPort`, the dispatcher actor, catalogue and
/// role modules, then delegates to `bind_generic_record_in_unit`. The
/// caller supplies the authorize and version ports plus the route's
/// compatibility-adapter flag. Reachable from `FilesBackend` only
/// through the `GenericRecord` routing gate in
/// `bind_ready_shared_generic_in_unit`, which today admits just the
/// record targets whose dispatcher facts are bound in
/// `StaffAttachmentDispatcherPorts`; all other Generic targets stay
/// `Retained` for the TS fallback.
#[cfg(feature = "existing-business")]
#[allow(clippy::too_many_arguments)]
pub async fn bind_generic_record_shared_in_unit<C, I, Z, V>(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    clock: &C,
    identifiers: &mut I,
    authorize: &Z,
    versions: &V,
    set_id: &str,
    key: &str,
    expected: i64,
    compatibility_adapter: bool,
) -> Result<GenericBindResult, Error>
where
    C: Clock + Sync,
    I: IdentifierSource + Send,
    Z: GenericBindAuthorizePort,
    V: GenericBindVersionPort,
{
    let mut authority = Selected {
        context: current,
        clock,
        receipt_scope: None,
    };
    authority.require_current(c).await?;
    let company = current.selection().workspace().company_id.clone();
    let receipt_scope = {
        let source = read_generic_bind_set(c, &company, set_id).await?;
        let set = source.data();
        (set.branch_id.clone(), set.department_id.clone())
    };
    authority.receipt_scope = Some(receipt_scope);
    let actor = dispatch_actor(current);
    let finance = crate::finance_attachment_binding::FinanceVersionPort;
    let catalogue: Vec<&str> = permission_ids().iter().map(String::as_str).collect();
    let role_modules = current.modules().to_vec();
    let environment = |name: &str| std::env::var(name).ok();
    let result = bind_generic_record_executor(
        c,
        &mut authority,
        clock,
        identifiers,
        authorize,
        versions,
        &finance,
        &actor,
        &company,
        set_id,
        key,
        expected,
        &environment,
        &catalogue,
        &role_modules,
        compatibility_adapter,
    )
    .await?;
    Ok(GenericBindResult {
        set_id: result.set_id,
        version: result.version,
        manifest: result.manifest,
    })
}

#[cfg(all(test, feature = "existing-business"))]
mod tests {
    use super::permission_ids;

    #[test]
    fn permission_ids_cover_the_generated_catalogue() {
        let ids = permission_ids();
        assert!(!ids.is_empty());
        assert!(ids.iter().any(|id| id == "records.write"));
        assert!(ids.iter().any(|id| id == "pms.read"));
    }
}
