//! Composition `PublicationManagePort` adapter for native media publications.
//!
//! Implements the landed publish probe (`can_manage`) against the real
//! attachment dispatcher on one Holding pool: read-only posture and a
//! foreign holding short-circuit to `false` without probing, a 403
//! publish denial downgrades to `false`, and every other dispatcher or
//! enrichment failure propagates unchanged (OC168 §1/§3 contract).
//!
//! Placement differs from OC168 §3, which put this adapter in the files
//! crate (`DispatcherPublicationManagePort<E, P>` there): this lane may
//! only add this composition file, so the generic shape is kept here and
//! the lead decides whether it stays or moves. The OC168 B1/B2
//! composition facts have since landed: `StaffAttachmentDispatcherPorts`
//! is the real aggregate and `PublicationActorEnrichment` is a real
//! identity read keyed by the bridge `PublicationActor`, so
//! `mount_publications` is enabled — a placeholder allow/deny port
//! must still never be mounted.

#[cfg(feature = "existing-business")]
use erpx_files_server::public::attachment_create_set::ATTACHMENT_POLICY_REGISTRY;
#[cfg(feature = "existing-business")]
use erpx_files_server::public::attachment_dispatcher::{
    AttachmentDispatchActor, AttachmentDispatcherPorts, DispatchedAttachmentScope,
    authorize_attachment_target,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::native_media_publications::{
    PublicationActor, PublicationEnvironment, PublicationFuture, PublicationManagePort,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::quality_hold_policy::QualityHoldOperation;
#[cfg(feature = "existing-business")]
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
#[cfg(feature = "existing-business")]
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
#[cfg(feature = "existing-business")]
use sqlx::PgConnection;

/// First publication purpose for a target type (retained
/// `publicationTargetPolicy` registry lookup), or `None` if the target
/// type registers no `publication: true` policy.
#[cfg(feature = "existing-business")]
pub fn publication_purpose(target_type: &str) -> Option<&'static str> {
    ATTACHMENT_POLICY_REGISTRY
        .iter()
        .find(|policy| policy.target_type == target_type && policy.publication)
        .map(|policy| policy.purpose_key)
}

/// Retained read-only verdict over the injected environment (domain
/// `attachments_v2_read_only`): V2 unset and rollback flag set. The
/// router already short-circuits on the same verdict; this guard keeps
/// direct port calls fail-closed.
#[cfg(feature = "existing-business")]
fn read_only(environment: &PublicationEnvironment) -> bool {
    let environment: &dyn Fn(&str) -> Option<String> = &**environment;
    environment("ERPX_ATTACHMENTS_V2").as_deref() != Some("true")
        && environment("ERPX_ATTACHMENTS_READ_ONLY").as_deref() == Some("true")
}

#[cfg(feature = "existing-business")]
fn unsupported() -> BusinessError {
    BusinessError::invalid(
        "PUBLICATION_TARGET_UNSUPPORTED",
        "This target does not publish media.",
    )
}

#[cfg(feature = "existing-business")]
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MEDIA_PUBLICATIONS_UNAVAILABLE",
        "The native media publication service is unavailable.",
    )
}

#[cfg(feature = "existing-business")]
fn transaction_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Probe pre-checks, in order: read-only posture, holding scope, then
/// the registry purpose. `Done(false)` never reaches enrichment or the
/// dispatcher; an unregistered target refuses before any database call.
#[cfg(feature = "existing-business")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Precheck {
    Probe(&'static str),
    Done(bool),
}

#[cfg(feature = "existing-business")]
fn precheck(
    environment: &PublicationEnvironment,
    holding_id: &str,
    actor: &PublicationActor,
    target_type: &str,
) -> Result<Precheck, BusinessError> {
    if read_only(environment) || actor.holding_id != holding_id {
        return Ok(Precheck::Done(false));
    }
    publication_purpose(target_type)
        .map(Precheck::Probe)
        .ok_or_else(unsupported)
}

/// Dispatcher outcome to probe result (OC168 §3 mapping): allow is
/// `true`, a Forbidden denial is `false`, persistence failure is the
/// retained 503, and every other business error propagates unchanged.
#[cfg(feature = "existing-business")]
fn map_result(
    result: Result<DispatchedAttachmentScope, PgTransactionError<BusinessError>>,
) -> Result<bool, BusinessError> {
    match result {
        Ok(_) => Ok(true),
        Err(PgTransactionError::Persistence(_)) => Err(unavailable()),
        Err(PgTransactionError::Business(error)) if error.kind == FailureKind::Forbidden => {
            Ok(false)
        }
        Err(PgTransactionError::Business(error)) => Err(error),
    }
}

/// Builds the full dispatcher actor from bridge facts on the caller's
/// connection (composition-backed). Must supply every
/// `AttachmentDispatchActor` field from sealed/session-derived facts —
/// role, branch/department ids, scope kind, person ids and the request
/// permission set — never from browser input. `email` may be empty for
/// staff actors (portal-branch-only consumer; generic-bind precedent).
#[cfg(feature = "existing-business")]
pub trait PublicationDispatchActorPort: Send + Sync {
    fn dispatch_actor<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a PublicationActor,
        now: i64,
    ) -> PgWorkFuture<'a, AttachmentDispatchActor, BusinessError>;
}

/// Holding-scoped publish probe. One instance binds one Holding pool
/// and holding id, mirroring the per-Holding sibling dispatcher ports:
/// an actor from any other holding resolves to `false` without a probe.
#[cfg(feature = "existing-business")]
pub struct DispatcherPublicationManagePort<E, P> {
    pool: DatabasePool,
    holding_id: String,
    enrichment: E,
    ports: P,
    catalogue: Vec<String>,
    environment: PublicationEnvironment,
}

#[cfg(feature = "existing-business")]
impl<E, P> DispatcherPublicationManagePort<E, P> {
    pub fn new(
        pool: DatabasePool,
        holding_id: String,
        enrichment: E,
        ports: P,
        catalogue: Vec<String>,
        environment: PublicationEnvironment,
    ) -> Self {
        Self {
            pool,
            holding_id,
            enrichment,
            ports,
            catalogue,
            environment,
        }
    }
}

/// Owned context for `PgUnitOfWork::run_with_context`: the closure
/// borrows it per attempt, so the probe future never captures the
/// caller's `'a` references directly.
#[cfg(feature = "existing-business")]
struct ProbeContext<'a, E, P> {
    enrichment: &'a E,
    ports: &'a P,
    catalogue: Vec<&'a str>,
    actor: &'a PublicationActor,
    target_type: &'a str,
    purpose: &'static str,
    target_id: &'a str,
    operation: QualityHoldOperation,
    now: i64,
}

#[cfg(feature = "existing-business")]
async fn probe<E, P>(
    connection: &mut PgConnection,
    enrichment: &E,
    ports: &P,
    catalogue: &[&str],
    actor: &PublicationActor,
    target_type: &str,
    purpose: &str,
    target_id: &str,
    operation: QualityHoldOperation,
    now: i64,
) -> Result<bool, PgTransactionError<BusinessError>>
where
    E: PublicationDispatchActorPort,
    P: AttachmentDispatcherPorts,
{
    let dispatch_actor = enrichment.dispatch_actor(connection, actor, now).await?;
    let result = authorize_attachment_target(
        connection,
        ports,
        &dispatch_actor,
        target_type,
        purpose,
        target_id,
        operation,
        now,
        catalogue,
        &actor.modules,
    )
    .await;
    map_result(result).map_err(|error| PgTransactionError::Business(error))
}

#[cfg(feature = "existing-business")]
/// Read pre-check: holding scope and registry purpose only. Unlike the
/// publish pre-check, the attachments-v2 read-only posture still probes —
/// TS runs `publicationTargetPolicy(..., "read")` in every posture.
#[cfg(feature = "existing-business")]
fn precheck_read(
    holding_id: &str,
    actor: &PublicationActor,
    target_type: &str,
) -> Result<Precheck, BusinessError> {
    if actor.holding_id != holding_id {
        return Ok(Precheck::Done(false));
    }
    publication_purpose(target_type)
        .map(Precheck::Probe)
        .ok_or_else(unsupported)
}

#[cfg(feature = "existing-business")]
impl<E, P> DispatcherPublicationManagePort<E, P>
where
    E: PublicationDispatchActorPort,
    P: AttachmentDispatcherPorts,
{
    async fn authorize(
        &self,
        actor: &PublicationActor,
        target_type: &str,
        target_id: &str,
        now: i64,
        precheck: Precheck,
        operation: QualityHoldOperation,
    ) -> Result<bool, BusinessError> {
        let purpose = match precheck {
            Precheck::Done(value) => return Ok(value),
            Precheck::Probe(purpose) => purpose,
        };
        let unit = PgUnitOfWork::new(self.pool.clone());
        let mut context = ProbeContext {
            enrichment: &self.enrichment,
            ports: &self.ports,
            catalogue: self.catalogue.iter().map(String::as_str).collect(),
            actor,
            target_type,
            purpose,
            target_id,
            operation,
            now,
        };
        unit.run_with_context::<_, BusinessError, _, _>(
            TransactionOptions::default(),
            &mut context,
            |connection, context| {
                Box::pin(async move {
                    probe(
                        connection,
                        context.enrichment,
                        context.ports,
                        &context.catalogue,
                        context.actor,
                        context.target_type,
                        context.purpose,
                        context.target_id,
                        context.operation,
                        context.now,
                    )
                    .await
                })
            },
        )
        .await
        .map_err(transaction_error)
    }
}

#[cfg(feature = "existing-business")]
impl<E, P> PublicationManagePort for DispatcherPublicationManagePort<E, P>
where
    E: PublicationDispatchActorPort,
    P: AttachmentDispatcherPorts,
{
    fn can_manage<'a>(
        &'a self,
        actor: &'a PublicationActor,
        target_type: &'a str,
        target_id: &'a str,
        now: i64,
    ) -> PublicationFuture<'a, bool> {
        Box::pin(async move {
            let pre = precheck(&self.environment, &self.holding_id, actor, target_type)?;
            self.authorize(
                actor,
                target_type,
                target_id,
                now,
                pre,
                QualityHoldOperation::Publish,
            )
            .await
        })
    }

    fn can_read<'a>(
        &'a self,
        actor: &'a PublicationActor,
        target_type: &'a str,
        target_id: &'a str,
        now: i64,
    ) -> PublicationFuture<'a, bool> {
        Box::pin(async move {
            let pre = precheck_read(&self.holding_id, actor, target_type)?;
            self.authorize(
                actor,
                target_type,
                target_id,
                now,
                pre,
                QualityHoldOperation::Read,
            )
            .await
        })
    }
}

/// Permission-catalogue ids for dispatcher authorization, extracted once
/// from the checked-in generated catalogue (generic-bind precedent).
#[cfg(feature = "existing-business")]
pub fn permission_ids() -> &'static Vec<String> {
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

#[cfg(all(test, feature = "existing-business"))]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::PersistenceError;
    use std::sync::Arc;

    fn env(pairs: &[(&str, &str)]) -> PublicationEnvironment {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        Arc::new(move |name: &str| {
            pairs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        })
    }

    fn live() -> PublicationEnvironment {
        env(&[("ERPX_ATTACHMENTS_V2", "true")])
    }

    fn rollback() -> PublicationEnvironment {
        env(&[("ERPX_ATTACHMENTS_READ_ONLY", "true")])
    }

    fn actor(holding_id: &str) -> PublicationActor {
        PublicationActor {
            company_id: "company-1".into(),
            user_id: "user-1".into(),
            holding_id: holding_id.into(),
            assignment_id: "assignment-1".into(),
            branch_slug: None,
            department_slug: None,
            modules: vec!["marketing".into()],
        }
    }

    fn scope() -> DispatchedAttachmentScope {
        DispatchedAttachmentScope {
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            version: 1,
            editable: true,
        }
    }

    #[test]
    fn purposes_match_the_first_publication_registry_row() {
        for (target_type, purpose) in [
            ("holding_brand", "primary"),
            ("branch_brand", "primary"),
            ("company_storefront_brand", "logo"),
            ("product", "product_image"),
            ("marketing_campaign", "creative"),
            ("marketing_asset", "creative"),
            ("ecommerce_listing", "listing_media"),
            ("pms_property", "booking_media"),
            ("pms_room_type", "booking_media"),
        ] {
            assert_eq!(
                publication_purpose(target_type),
                Some(purpose),
                "{target_type}"
            );
        }
        assert_eq!(publication_purpose("leave_request"), None);
        assert_eq!(publication_purpose("no_such_target"), None);
        assert_eq!(publication_purpose(""), None);
    }

    #[test]
    fn read_only_verdict_keeps_v2_winner_and_rollback_posture() {
        assert!(read_only(&rollback()));
        assert!(!read_only(&env(&[])));
        assert!(!read_only(&live()));
        assert!(!read_only(&env(&[
            ("ERPX_ATTACHMENTS_V2", "true"),
            ("ERPX_ATTACHMENTS_READ_ONLY", "true"),
        ])));
        assert!(!read_only(&env(&[("ERPX_ATTACHMENTS_READ_ONLY", "false")])));
    }

    #[test]
    fn precheck_short_circuits_before_purpose_and_holding_probe() {
        // Read-only wins over every later check, including unknown targets.
        assert_eq!(
            precheck(
                &rollback(),
                "holding-1",
                &actor("holding-1"),
                "holding_brand"
            )
            .unwrap(),
            Precheck::Done(false)
        );
        assert_eq!(
            precheck(
                &rollback(),
                "holding-1",
                &actor("holding-1"),
                "leave_request"
            )
            .unwrap(),
            Precheck::Done(false)
        );
        // A foreign holding never probes, even for a known target.
        assert_eq!(
            precheck(&live(), "holding-1", &actor("holding-2"), "holding_brand").unwrap(),
            Precheck::Done(false)
        );
        // Known target in scope reaches the dispatcher with its purpose.
        assert_eq!(
            precheck(&live(), "holding-1", &actor("holding-1"), "holding_brand").unwrap(),
            Precheck::Probe("primary")
        );
        // Unknown target refuses before any database call.
        let error =
            precheck(&live(), "holding-1", &actor("holding-1"), "leave_request").unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "PUBLICATION_TARGET_UNSUPPORTED");
        assert_eq!(error.message, "This target does not publish media.");
    }

    #[test]
    fn dispatcher_outcomes_map_to_the_retained_probe_contract() {
        assert_eq!(map_result(Ok(scope())), Ok(true));

        let denied = BusinessError::new(
            FailureKind::Forbidden,
            "BRAND_MANAGEMENT_FORBIDDEN",
            "A Holding owner or authorized organization administrator is required.",
        );
        assert_eq!(
            map_result(Err(PgTransactionError::Business(denied))),
            Ok(false)
        );

        let missing = BusinessError::new(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The file owner is unavailable in your current work role.",
        );
        let propagated = map_result(Err(PgTransactionError::Business(missing))).unwrap_err();
        assert_eq!(propagated.kind, FailureKind::NotFound);
        assert_eq!(propagated.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(
            propagated.message,
            "The file owner is unavailable in your current work role."
        );

        let unavailable = map_result(Err(PgTransactionError::Persistence(PersistenceError::new(
            "TEST_PERSISTENCE",
        ))))
        .unwrap_err();
        assert_eq!(unavailable.kind, FailureKind::Unavailable);
        assert_eq!(unavailable.code, "MEDIA_PUBLICATIONS_UNAVAILABLE");
        assert_eq!(
            unavailable.message,
            "The native media publication service is unavailable."
        );
    }

    #[test]
    fn permission_ids_cover_the_generated_catalogue() {
        let ids = permission_ids();
        assert!(!ids.is_empty());
        assert!(ids.iter().any(|id| id == "records.write"));
        assert!(ids.iter().any(|id| id == "pms.read"));
    }
}
