//! Composition port for legal-item attachment authorization.
//!
//! Files owns only the permission selection and scope projection in
//! `crate::domain::legal_item_policy`; the Legal owner owns the whole
//! access decision. The TypeScript seam is the thick owner fn
//! `legalAccess(actor, id, permission)`: permission requirement,
//! selected-work visibility (`LEGAL_RD_VISIBLE_ITEM` /
//! `LEGAL_RD_VISIBLE_ITEM_REQUEST` registered plans), enabled gate
//! for writes, and editor-membership gate for `legal.edit`. The port
//! below mirrors that fn's exact inputs (actor facts + target +
//! purpose + selected permission) and its relevant output (the
//! proven Company/Branch/Department/version row); the item `data`
//! adaption and the purchased-read witness stay composition duties,
//! exactly as the landed Legal facade documents. The port is called
//! on the caller's already-open serializable connection — for reads
//! composition delegates to the registered Legal facade
//! (`authorize_legal_item_attachment_read` in
//! `erpx_legal_server::public::legal_item_attachment_read`, plans via
//! `plan_legal_read`), executing no SQL of its own here; this module
//! never depends on composition or Legal types.
use crate::domain::legal_item_policy::{
    LegalItemActor, LegalItemFacts, LegalItemScope, Operation, legal_item_precheck,
    legal_item_required_permission, legal_item_scope, target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Owner query for the Legal access read, mirroring the TypeScript
/// `legalAccess(actor, id, permission)` inputs the Files branch
/// supplies: the selected-work actor facts, the target id, the
/// registered purpose being authorized, and the operation-selected
/// permission (`legal.read` / `legal.edit`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegalItemQuery {
    pub target_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub user_id: String,
    pub role: String,
    pub purpose_key: String,
    pub permission: &'static str,
}

/// Build the access query for one call. Pure: the permission is the
/// operation's legal permission, exactly as in TypeScript.
pub fn legal_item_query(
    actor: &LegalItemActor,
    target_id: &str,
    purpose_key: &str,
    operation: Operation,
) -> LegalItemQuery {
    LegalItemQuery {
        target_id: target_id.to_owned(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        user_id: actor.user_id.clone(),
        role: actor.role.clone(),
        purpose_key: purpose_key.to_owned(),
        permission: legal_item_required_permission(operation.is_read()),
    }
}

/// Legal access read (TypeScript `legalAccess`). The implementation
/// runs the retained owner access order on the caller's connection
/// — permission, visibility, enabled (writes), editor (writes) —
/// and returns the proven row, or the owner's exact denial
/// (`PERMISSION_REQUIRED` 403, `LEGAL_NOT_FOUND` 404,
/// `LEGAL_DISABLED` 409, `LEGAL_EDITOR_REQUIRED` 403) unchanged.
/// There is no missing-row/`None` outcome: the owner fn throws
/// instead of returning null, and the port mirrors that.
pub type LegalItemFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait LegalItemFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_legal_item<'a>(
        &'a mut self,
        query: &'a LegalItemQuery,
    ) -> LegalItemFactsReadFuture<'a, LegalItemFacts, E>;
}

/// Authorize one legal-item attachment target, mirroring the
/// `legal_item` branch of the TypeScript `authorizeAttachmentTarget`.
/// Returns `Ok(None)` for any target type outside `legal_item` so
/// the caller can fall through to the next branch. Otherwise the
/// files-side permission precheck runs first (retained owner
/// order), then the owner access read; its visibility/enabled/
/// editor denials propagate unchanged; on allow the proven row
/// projects onto the Files scope.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_legal_item_attachment_target<E, F>(
    facts: &mut F,
    actor: &LegalItemActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<LegalItemScope>, E>
where
    E: From<BusinessError>,
    F: LegalItemFactsReadPort<E>,

{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    // Files-side permission precheck first (retained owner order):
    // a missing grant refuses before any owner read.
    legal_item_precheck(actor, operation)?;
    let query = legal_item_query(actor, target_id, purpose_key, operation);
    let row = facts.read_legal_item(&query).await?;
    Ok(Some(legal_item_scope(operation, &row)))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::legal_item_policy::{LegalItemFactsPort};
    use sqlx::PgConnection;
    use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
    use crate::domain::legal_item_policy::LegalItemFacts;
    use erpx_platform_shared_server::public::FailureKind;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Stub port records every read so tests can prove routing,
    /// permission selection, and unchanged owner-error propagation
    /// without a database.
    struct Stub {
        row: Result<LegalItemFacts, BusinessError>,
        reads: AtomicUsize,
    }

    impl Stub {
        fn new() -> Self {
            Self {
                row: Ok(LegalItemFacts {
                    company_id: "company".into(),
                    branch_id: Some("branch-1".into()),
                    department_id: None,
                    version: 4,
                }),
                reads: AtomicUsize::new(0),
            }
        }
    }

    impl LegalItemFactsPort for Stub {
        fn read_legal_item<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            query: &'a LegalItemQuery,
        ) -> PgWorkFuture<'a, LegalItemFacts, BusinessError> {
            Box::pin(async move {
                self.reads.fetch_add(1, Ordering::SeqCst);
                assert_eq!(query.target_id, "item-1");
                assert_eq!(query.company_id, "company");
                assert_eq!(query.branch_id, Some("branch-1".into()));
                assert_eq!(query.department_id, Some("dept-1".into()));
                assert_eq!(query.user_id, "user-1");
                assert_eq!(query.role, "legal_counsel");
                match &self.row {
                    Ok(row) => Ok(row.clone()),
                    Err(error) => Err(PgTransactionError::Business(error.clone())),
                }
            })
        }
    }

    fn actor() -> LegalItemActor {
        LegalItemActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            role: "legal_counsel".into(),
            permissions: vec!["legal.read".into()],
        }
    }

    #[test]
    fn query_carries_actor_identity_and_selected_permission() {
        let read = legal_item_query(&actor(), "item-1", "legal_document", Operation::Read);
        assert_eq!(read.target_id, "item-1");
        assert_eq!(read.company_id, "company");
        assert_eq!(read.branch_id, Some("branch-1".into()));
        assert_eq!(read.department_id, Some("dept-1".into()));
        assert_eq!(read.user_id, "user-1");
        assert_eq!(read.role, "legal_counsel");
        assert_eq!(read.purpose_key, "legal_document");
        assert_eq!(read.permission, "legal.read");
        let bind = legal_item_query(
            &actor(),
            "item-1",
            "legal_portal_submission",
            Operation::Bind,
        );
        assert_eq!(bind.permission, "legal.edit");
        assert_eq!(bind.purpose_key, "legal_portal_submission");
    }

    fn denied(code: &'static str) -> BusinessError {
        BusinessError::new(FailureKind::Forbidden, code, "owner denial")
    }

    // The stub port never touches the connection, so the authorize
    // routing/propagation proofs run on a leased fixture database
    // handle (skipped when no test admin URL is configured, like
    // every other DB-gated proof in this crate).
    use super::fixture;

    #[tokio::test]
    async fn authorize_routing_permission_and_owner_error_propagation_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let stub = Stub::new();

            // Outside the family: falls through without any read.
            let scope = authorize_legal_item_attachment_target(&mut stub.bind_legal_item_facts(&mut connection),
                &actor(),
                "product",
                "product_image",
                "item-1",
                Operation::Read,
                )
            .await
            .unwrap();
            assert_eq!(scope, None);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 0);

            // Happy read: query carries legal.read, scope echoes row.
            let scope = authorize_legal_item_attachment_target(&mut stub.bind_legal_item_facts(&mut connection),
                &actor(),
                "legal_item",
                "legal_document",
                "item-1",
                Operation::Read,
                )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
            assert_eq!(scope.department_id, None);
            assert_eq!(scope.version, 4);
            assert!(!scope.editable);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 1);

            // Permission precheck refuses before any owner read:
            // the stub is never consulted for a missing grant.
            let ungranted = LegalItemActor {
                permissions: Vec::new(),
                ..actor()
            };
            let precheck_error = authorize_legal_item_attachment_target(&mut stub.bind_legal_item_facts(&mut connection),
                &ungranted,
                "legal_item",
                "legal_document",
                "item-1",
                Operation::Read,
                )
            .await
            .unwrap_err();
            match precheck_error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "PERMISSION_REQUIRED");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            assert_eq!(stub.reads.load(Ordering::SeqCst), 1);

            // Owner denials propagate unchanged (exact code).
            let stub = Stub {
                row: Err(denied("LEGAL_EDITOR_REQUIRED")),
                reads: AtomicUsize::new(0),
            };
            let editor_actor = LegalItemActor {
                permissions: vec!["legal.read".into(), "legal.edit".into()],
                ..actor()
            };
            let error = authorize_legal_item_attachment_target(&mut stub.bind_legal_item_facts(&mut connection),
                &editor_actor,
                "legal_item",
                "legal_portal_submission",
                "item-1",
                Operation::Bind,
                )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "LEGAL_EDITOR_REQUIRED");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            assert_eq!(stub.reads.load(Ordering::SeqCst), 1);
        })
        .await;
    }
}
