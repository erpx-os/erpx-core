//! Runtime-preservation destruction and mutation assertions.
//!
//! Port of TS `assertDestruction` (`application/runtime-preservation-authority.ts:5`):
//! a missing destruction row is `LEGAL_DESTRUCTION_NOT_AUTHORIZED`, any requested
//! key outside `manifest.keys` is `LEGAL_DESTRUCTION_SCOPE`, and only then is the
//! retained manifest revalidated against current Legal/Files facts. Fetching the
//! destruction row (`requireLegalRetentionDeletion` + the
//! `legal_rd_runtime_preservation` native read) stays with the caller/composition
//! owner until dispatch; the caller supplies the row here.
//!
//! Port of TS `createRuntimeMutationAuthority` (`...ts:8`): take the Files
//! advisory lock, then refuse (`FILE_PRESERVED_PENDING_OWNER`) when any key
//! still has an unresolved orphan-preservation owner, and only then refuse
//! (`LEGAL_HOLD_BLOCKS_FILE_MUTATION`) when any key is under an active Legal
//! hold. The lock/read primitives stay with the Pg adapter
//! (`adapters/runtime_mutation_authority.rs`).
use std::future::Future;

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

use crate::application::destruction_sources::LegalDestructionManifest;

/// One retained destruction row as read by the caller: its parsed manifest plus
/// the item/company it was authorized for (TS `row.manifest`/`item_id`/`company_id`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimePreservationDestruction {
    pub manifest: LegalDestructionManifest,
    pub item_id: String,
    pub company_id: String,
}

/// Manifest revalidation port (TS `repository.validate(itemId, companyId, manifest)`).
/// The Pg implementation delegates to `validate_legal_destruction_manifest` in
/// `adapters/postgres_destruction.rs` (the w136 in-crate port).
pub trait RuntimePreservationValidateFacts {
    type Error: From<BusinessError> + Send;
    fn validate(
        &mut self,
        item_id: &str,
        company_id: &str,
        manifest: &LegalDestructionManifest,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

/// Assert that every requested key is covered by the retained destruction
/// manifest, then revalidate that manifest. Mirrors TS `assertDestruction`
/// exactly: authorization (row present) before scope before validation.
pub async fn assert_destruction<P: RuntimePreservationValidateFacts>(
    facts: &mut P,
    keys: &[String],
    row: Option<&RuntimePreservationDestruction>,
) -> Result<(), P::Error> {
    let row = row.ok_or_else(|| {
        BusinessError::new(
            FailureKind::Forbidden,
            "LEGAL_DESTRUCTION_NOT_AUTHORIZED",
            "The retained destruction is not authorized for these keys.",
        )
    })?;
    if keys.iter().any(|key| !row.manifest.keys.contains(key)) {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "LEGAL_DESTRUCTION_SCOPE",
            "The retained destruction source changed or is shared.",
        )
        .into());
    }
    facts
        .validate(&row.item_id, &row.company_id, &row.manifest)
        .await
}

/// Ordinary-storage-mutation ports (TS `Pick<RuntimePreservationUnit, 'lock' |
/// 'pendingOwner' | 'held'>`): the Files advisory lock, the unresolved-owner
/// probe, and the active-hold probe. The Pg implementation
/// (`PgRuntimeMutationAuthority`) binds them to the existing lock-plan,
/// Files-preservation and held-read primitives.
pub trait RuntimePreservationMutationFacts {
    type Error: From<BusinessError> + Send;
    fn lock(&mut self) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn pending_owner(
        &mut self,
        key: &str,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
    fn held(&mut self, key: &str) -> impl Future<Output = Result<bool, Self::Error>> + Send;
}

/// Assert that ordinary storage bytes for `keys` may be mutated. Mirrors TS
/// `assertMutation` exactly: lock first, then every key's unresolved-owner
/// probe in order, then every key's hold probe in order. Empty `keys` still
/// takes the lock, as in TS.
pub async fn assert_mutation<P: RuntimePreservationMutationFacts>(
    facts: &mut P,
    keys: &[String],
) -> Result<(), P::Error> {
    facts.lock().await?;
    for key in keys {
        if facts.pending_owner(key).await? {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "FILE_PRESERVED_PENDING_OWNER",
                "The preserved file still has an unresolved owner.",
            )
            .into());
        }
    }
    for key in keys {
        if facts.held(key).await? {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "LEGAL_HOLD_BLOCKS_FILE_MUTATION",
                "A current Legal hold blocks this file mutation.",
            )
            .into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Facts {
        calls: Vec<(String, String, Vec<String>)>,
    }
    impl RuntimePreservationValidateFacts for Facts {
        type Error = BusinessError;
        async fn validate(
            &mut self,
            item_id: &str,
            company_id: &str,
            manifest: &LegalDestructionManifest,
        ) -> Result<(), BusinessError> {
            self.calls
                .push((item_id.into(), company_id.into(), manifest.keys.clone()));
            Ok(())
        }
    }

    fn row() -> RuntimePreservationDestruction {
        RuntimePreservationDestruction {
            manifest: LegalDestructionManifest {
                documents: vec![],
                uploads: vec![],
                keys: vec!["k1".into(), "k2".into()],
                canonical_sources: vec![],
            },
            item_id: "item-1".into(),
            company_id: "company-1".into(),
        }
    }

    #[tokio::test]
    async fn missing_row_is_not_authorized_and_never_validates() {
        let mut facts = Facts { calls: vec![] };
        let err = assert_destruction(&mut facts, &["k1".into()], None)
            .await
            .unwrap_err();
        assert_eq!(err.code, "LEGAL_DESTRUCTION_NOT_AUTHORIZED");
        assert!(facts.calls.is_empty());
    }

    #[tokio::test]
    async fn out_of_scope_key_fails_before_validate() {
        let mut facts = Facts { calls: vec![] };
        let row = row();
        let err = assert_destruction(&mut facts, &["k2".into(), "other".into()], Some(&row))
            .await
            .unwrap_err();
        assert_eq!(err.code, "LEGAL_DESTRUCTION_SCOPE");
        assert!(facts.calls.is_empty());
    }

    #[tokio::test]
    async fn in_scope_keys_validate_row_manifest_once() {
        let mut facts = Facts { calls: vec![] };
        let row = row();
        assert_destruction(&mut facts, &["k1".into()], Some(&row))
            .await
            .unwrap();
        assert_eq!(
            facts.calls,
            vec![(
                "item-1".to_string(),
                "company-1".to_string(),
                vec!["k1".to_string(), "k2".to_string()]
            )]
        );
        // Empty requested keys are trivially in scope, as in TS `keys.some(...)`.
        assert_destruction(&mut facts, &[], Some(&row))
            .await
            .unwrap();
        assert_eq!(facts.calls.len(), 2);
    }

    struct MutationFacts {
        calls: Vec<String>,
        pending: Vec<String>,
        held: Vec<String>,
    }
    impl RuntimePreservationMutationFacts for MutationFacts {
        type Error = BusinessError;
        async fn lock(&mut self) -> Result<(), BusinessError> {
            self.calls.push("lock".into());
            Ok(())
        }
        async fn pending_owner(&mut self, key: &str) -> Result<bool, BusinessError> {
            self.calls.push(format!("pending:{key}"));
            Ok(self.pending.iter().any(|pending| pending == key))
        }
        async fn held(&mut self, key: &str) -> Result<bool, BusinessError> {
            self.calls.push(format!("held:{key}"));
            Ok(self.held.iter().any(|held| held == key))
        }
    }

    #[tokio::test]
    async fn mutation_locks_then_probes_pending_owner_before_holds() {
        let mut facts = MutationFacts {
            calls: vec![],
            pending: vec!["k2".into()],
            held: vec!["k1".into()],
        };
        let err = assert_mutation(&mut facts, &["k1".into(), "k2".into()])
            .await
            .unwrap_err();
        assert_eq!(err.code, "FILE_PRESERVED_PENDING_OWNER");
        // Pending-owner refusal precedes every hold probe, as in TS.
        assert_eq!(
            facts.calls,
            vec![
                "lock".to_string(),
                "pending:k1".to_string(),
                "pending:k2".to_string()
            ]
        );
    }

    #[tokio::test]
    async fn mutation_held_refuses_after_all_pending_probes_pass() {
        let mut facts = MutationFacts {
            calls: vec![],
            pending: vec![],
            held: vec!["k2".into()],
        };
        let err = assert_mutation(&mut facts, &["k1".into(), "k2".into()])
            .await
            .unwrap_err();
        assert_eq!(err.code, "LEGAL_HOLD_BLOCKS_FILE_MUTATION");
        assert_eq!(
            facts.calls,
            vec![
                "lock".to_string(),
                "pending:k1".to_string(),
                "pending:k2".to_string(),
                "held:k1".to_string(),
                "held:k2".to_string()
            ]
        );
    }

    #[tokio::test]
    async fn mutation_allows_clear_keys_and_locks_for_empty_keys() {
        let mut facts = MutationFacts {
            calls: vec![],
            pending: vec![],
            held: vec![],
        };
        assert_mutation(&mut facts, &["k1".into()]).await.unwrap();
        assert_mutation(&mut facts, &[]).await.unwrap();
        assert_eq!(
            facts.calls,
            vec![
                "lock".to_string(),
                "pending:k1".to_string(),
                "held:k1".to_string(),
                "lock".to_string()
            ]
        );
    }
}
