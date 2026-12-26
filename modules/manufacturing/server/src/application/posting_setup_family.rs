//! Application orchestration for the Manufacturing posting-setup family.
//!
//! Owns the retained command order only: strict request validation, the
//! receipt/replay branch, the pre-creation guards, the contextKey
//! comparison, the writer call and the created-row verification
//! (`manufacturing-posting-prerequisites.ts:96-120`,
//! `manufacturing-existing-posting-setup.ts:68-96`). The serializable
//! Holding transaction, locks, Company Finance authority, purchased
//! admission, reference snapshots, writer INSERTs, receipt reads and the
//! existing-confirmation commit stay behind the ports below; composition
//! supplies them (finance writer cores already exist for the
//! supply/sales families, the manufacturing family arm is composition
//! work — see f12 report §3.4).
use crate::domain::posting_setup_family::{
    ExistingConfirmFacts, ExistingConfirmRequest, FamilyReferences, FamilyState, PostingKind,
    ProfilesFacts, build_profiles_view, context_changed_prerequisite, created_reference_matches,
    existing_source_changed, guard_before_create, guard_existing_confirm, idempotency_conflict,
    profiles_context_preimage, profiles_unavailable, schema_required, source_changed_prerequisite,
    unchanged_before_creation, validate_existing_confirm, validate_family_request,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use std::{future::Future, pin::Pin};

pub type FamilyFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// One before/after snapshot pair the command reads around the writer.
#[derive(Clone, Debug)]
pub struct FamilySnapshot {
    pub references: FamilyReferences,
    pub state: FamilyState,
}

/// Composition port for prerequisite creation. Each method runs inside
/// the caller-owned Holding transaction in retained lock order.
pub trait FamilyCommandRepository: Send {
    type Error: From<BusinessError> + Send;

    /// Existing receipt record id for `(key, operation, actor, company)`.
    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
        operation: &'a str,
    ) -> FamilyFuture<'a, Option<String>, Self::Error>;

    fn snapshot<'a>(&'a mut self) -> FamilyFuture<'a, FamilySnapshot, Self::Error>;

    /// The finance writer core for this kind; returns the created id.
    fn create<'a>(
        &'a mut self,
        kind: PostingKind,
        input: &'a Value,
        key: &'a str,
    ) -> FamilyFuture<'a, String, Self::Error>;

    /// Replay the stored receipt result for `record_id`, if still present.
    fn replay<'a>(
        &'a mut self,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        request: &'a Value,
    ) -> FamilyFuture<'a, Option<Value>, Self::Error>;
}

/// Create one chart/account/period/rate prerequisite in retained order.
/// On replay the stored result is returned unchanged; on create the
/// before/after snapshots must prove the writer touched nothing else.
pub async fn create_prerequisite<R: FamilyCommandRepository>(
    kind: PostingKind,
    raw: &Value,
    key: &str,
    company_id: &str,
    user_id: &str,
    repository: &mut R,
) -> Result<Value, R::Error> {
    let request = validate_family_request(kind, raw)?;
    let operation = kind.operation();
    let receipt = repository.receipt(key, operation).await?;
    let before = repository.snapshot().await?;
    let result = if let Some(record_id) = &receipt {
        repository
            .replay(key, operation, record_id, raw)
            .await?
            .ok_or_else(|| R::Error::from(idempotency_conflict()))?
    } else {
        guard_before_create(kind, &before.references, &before.state, &request.input)?;
        if request.context_key != before.state.context_key {
            return Err(context_changed_prerequisite().into());
        }
        let id = repository.create(kind, &request.input, key).await?;
        json!({"id": id})
    };
    if receipt.is_none() {
        let after = repository.snapshot().await?;
        let id = result
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| R::Error::from(source_changed_prerequisite()))?;
        if !created_reference_matches(
            kind,
            &after.references,
            id,
            company_id,
            user_id,
            &request.input,
        ) || !unchanged_before_creation(&before.references, &after.references, kind, id)
        {
            return Err(source_changed_prerequisite().into());
        }
    }
    Ok(result)
}

/// Shape the profiles view, hashing the exact TS preimage through the
/// caller's hash port (the crate precedent hashes via Postgres
/// `encode(sha256(...),'hex')`). Unavailable gates return before any
/// hashing, in retained order.
pub fn posting_profiles_view(facts: &ProfilesFacts, hash: &dyn Fn(&str) -> String) -> Value {
    if !facts.authority_ok {
        return profiles_unavailable(&facts.company_id, "authority-required");
    }
    if !facts.purchase_history_ok {
        return profiles_unavailable(&facts.company_id, "purchase-required");
    }
    let context_key = hash(&profiles_context_preimage(facts));
    build_profiles_view(facts, &context_key)
}

/// Composition port for existing-mapping confirmation.
pub trait ExistingConfirmRepository: Send {
    type Error: From<BusinessError> + Send;

    fn facts<'a>(&'a mut self) -> FamilyFuture<'a, ExistingConfirmFacts, Self::Error>;

    /// Replay the stored confirmation result for this key, if present.
    fn replay<'a>(
        &'a mut self,
        key: &'a str,
        request: &'a ExistingConfirmRequest,
    ) -> FamilyFuture<'a, Option<Value>, Self::Error>;

    /// The `mfg_existing_posting_confirmation` owner-write commit. The
    /// returned result is verified field for field before it is trusted.
    fn commit<'a>(
        &'a mut self,
        request: &'a ExistingConfirmRequest,
        key: &'a str,
    ) -> FamilyFuture<'a, Value, Self::Error>;
}

/// Confirm the existing mapping in retained order: schema gate, replay
/// branch, guards, commit, then the exact result shape check
/// (`{id: companyId, status: 'confirmed-existing', version: 1}`).
pub async fn confirm_existing<R: ExistingConfirmRepository>(
    raw: &Value,
    key: &str,
    company_id: &str,
    repository: &mut R,
) -> Result<Value, R::Error> {
    let request = validate_existing_confirm(raw)?;
    let facts = repository.facts().await?;
    if !facts.schema_available {
        return Err(schema_required().into());
    }
    let result = if facts.prior_receipt {
        repository
            .replay(key, &request)
            .await?
            .ok_or_else(|| R::Error::from(existing_source_changed()))?
    } else {
        guard_existing_confirm(&facts, &request.context_key)?;
        repository.commit(&request, key).await?
    };
    let confirmed = result.get("id").and_then(Value::as_str) == Some(company_id)
        && result.get("status").and_then(Value::as_str) == Some("confirmed-existing")
        && result.get("version").and_then(Value::as_i64) == Some(1);
    if !confirmed {
        return Err(existing_source_changed().into());
    }
    Ok(json!({
        "id": company_id,
        "status": "confirmed-existing",
        "version": 1,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::posting_setup_family::FamilyReferences;
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::json;

    fn key() -> String {
        "a".repeat(64)
    }

    fn chart_body() -> Value {
        json!({
            "expectedVersion": 0,
            "contextKey": key(),
            "input": {"name": "Main", "baseCurrency": "THB", "accountingBasis": "IFRS"},
        })
    }

    fn chart_source() -> Value {
        json!({"company_id": "co1", "created_by": "u1", "name": "Main", "base_currency": "THB", "accounting_basis": "IFRS", "status": "active", "version": 1})
    }

    #[derive(Default)]
    struct Repo {
        receipt: Option<String>,
        stored: Option<Value>,
        created: bool,
        drift: bool,
        creates: usize,
        snapshots: usize,
    }

    impl FamilyCommandRepository for Repo {
        type Error = BusinessError;

        fn receipt<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a str,
        ) -> FamilyFuture<'a, Option<String>, Self::Error> {
            let value = self.receipt.clone();
            Box::pin(async move { Ok(value) })
        }

        fn snapshot<'a>(&'a mut self) -> FamilyFuture<'a, FamilySnapshot, Self::Error> {
            self.snapshots += 1;
            let mut references = FamilyReferences::default();
            if self.created {
                let mut row = json!({"id": "c9"});
                row["source"] = json!(chart_source().to_string());
                references.chart.push(row);
            }
            if self.drift && self.created {
                references.account.push(json!({"id": "other"}));
            }
            let state = FamilyState {
                configured: false,
                history: false,
                chart_id: None,
                context_key: key(),
            };
            Box::pin(async move { Ok(FamilySnapshot { references, state }) })
        }

        fn create<'a>(
            &'a mut self,
            _: PostingKind,
            _: &'a Value,
            _: &'a str,
        ) -> FamilyFuture<'a, String, Self::Error> {
            self.creates += 1;
            self.created = true;
            Box::pin(async move { Ok("c9".to_owned()) })
        }

        fn replay<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: &'a Value,
        ) -> FamilyFuture<'a, Option<Value>, Self::Error> {
            let value = self.stored.clone();
            Box::pin(async move { Ok(value) })
        }
    }

    #[tokio::test]
    async fn create_runs_writer_once_and_verifies() {
        let mut repo = Repo::default();
        let result = create_prerequisite(
            PostingKind::Chart,
            &chart_body(),
            "cmd-1",
            "co1",
            "u1",
            &mut repo,
        )
        .await
        .unwrap();
        assert_eq!(result, json!({"id": "c9"}));
        assert_eq!(repo.creates, 1);
        assert_eq!(repo.snapshots, 2);
    }

    #[tokio::test]
    async fn drift_after_create_is_source_changed() {
        let mut repo = Repo {
            drift: true,
            ..Default::default()
        };
        let error = create_prerequisite(
            PostingKind::Chart,
            &chart_body(),
            "cmd-1",
            "co1",
            "u1",
            &mut repo,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MANUFACTURING_POSTING_SOURCE_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[tokio::test]
    async fn replay_returns_stored_without_writing() {
        let mut repo = Repo {
            receipt: Some("rec-1".into()),
            stored: Some(json!({"id": "c9"})),
            ..Default::default()
        };
        let result = create_prerequisite(
            PostingKind::Chart,
            &chart_body(),
            "cmd-1",
            "co1",
            "u1",
            &mut repo,
        )
        .await
        .unwrap();
        assert_eq!(result, json!({"id": "c9"}));
        assert_eq!(repo.creates, 0);
        assert_eq!(repo.snapshots, 1);
    }

    #[tokio::test]
    async fn missing_replay_is_idempotency_conflict() {
        let mut repo = Repo {
            receipt: Some("rec-1".into()),
            stored: None,
            ..Default::default()
        };
        let error = create_prerequisite(
            PostingKind::Chart,
            &chart_body(),
            "cmd-1",
            "co1",
            "u1",
            &mut repo,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
    }

    #[tokio::test]
    async fn invalid_body_never_reaches_repository() {
        let mut repo = Repo::default();
        let mut bad = chart_body();
        bad["input"]["baseCurrency"] = json!("USD");
        let error = create_prerequisite(PostingKind::Chart, &bad, "cmd-1", "co1", "u1", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
        assert_eq!(repo.creates, 0);
        assert_eq!(repo.snapshots, 0);
    }

    #[tokio::test]
    async fn stale_context_key_blocks_writer() {
        let mut repo = Repo::default();
        let mut body = chart_body();
        body["contextKey"] = json!("b".repeat(64));
        let error = create_prerequisite(PostingKind::Chart, &body, "cmd-1", "co1", "u1", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MANUFACTURING_POSTING_CONTEXT_CHANGED");
        assert_eq!(repo.creates, 0);
    }

    #[test]
    fn profiles_view_hashes_preimage_through_port() {
        let facts = ProfilesFacts {
            company_id: "co1".into(),
            user_id: "u1".into(),
            authority_ok: true,
            purchase_history_ok: true,
            can_review: false,
            can_write: false,
            active: false,
            settle: false,
            authority_image: "\"a\"".into(),
            refs_image: "\"r\"".into(),
            configured: false,
            unsupported_existing_mapping: false,
            chart_id: None,
            inventory_account_id: None,
            charts: vec![],
            accounts: vec![],
            profiles: vec![json!({"id": "p1", "source": "s1"})],
        };
        let seen: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
        let view = posting_profiles_view(&facts, &|preimage| {
            *seen.lock().unwrap() = Some(preimage.to_owned());
            "k".repeat(64)
        });
        assert_eq!(
            seen.lock().unwrap().as_deref(),
            Some("[\"\\\"a\\\"\",\"\\\"r\\\"\",[\"s1\"]]")
        );
        assert_eq!(view["contextKey"], "k".repeat(64));
        assert_eq!(view["unavailableReason"], "posting-mapping-required");

        let mut gated = facts.clone();
        gated.authority_ok = false;
        let view = posting_profiles_view(&gated, &|_| "unused".into());
        assert_eq!(view["unavailableReason"], "authority-required");
        assert_eq!(view["contextKey"], Value::Null);
    }

    #[derive(Default)]
    struct ExistingRepo {
        facts: ExistingConfirmFacts,
        committed: Option<Value>,
        stored: Option<Value>,
        commits: usize,
    }

    impl ExistingConfirmRepository for ExistingRepo {
        type Error = BusinessError;

        fn facts<'a>(&'a mut self) -> FamilyFuture<'a, ExistingConfirmFacts, Self::Error> {
            let value = self.facts.clone();
            Box::pin(async move { Ok(value) })
        }

        fn replay<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a ExistingConfirmRequest,
        ) -> FamilyFuture<'a, Option<Value>, Self::Error> {
            let value = self.stored.clone();
            Box::pin(async move { Ok(value) })
        }

        fn commit<'a>(
            &'a mut self,
            _: &'a ExistingConfirmRequest,
            _: &'a str,
        ) -> FamilyFuture<'a, Value, Self::Error> {
            self.commits += 1;
            let value = self.committed.clone().unwrap_or_else(
                || json!({"id": "co1", "status": "confirmed-existing", "version": 1}),
            );
            Box::pin(async move { Ok(value) })
        }
    }

    fn existing_facts() -> ExistingConfirmFacts {
        ExistingConfirmFacts {
            schema_available: true,
            configuration_present: true,
            mapping_present: true,
            confirmation_present: false,
            initialized: false,
            prior_receipt: false,
            context_key: "b".repeat(64),
        }
    }

    fn existing_body() -> Value {
        json!({"expectedVersion": 0, "contextKey": "b".repeat(64), "reason": "Reviewed mapping"})
    }

    #[tokio::test]
    async fn confirm_commits_and_verifies_shape() {
        let mut repo = ExistingRepo {
            facts: existing_facts(),
            ..Default::default()
        };
        let result = confirm_existing(&existing_body(), "cmd-1", "co1", &mut repo)
            .await
            .unwrap();
        assert_eq!(
            result,
            json!({"id": "co1", "status": "confirmed-existing", "version": 1})
        );
        assert_eq!(repo.commits, 1);
    }

    #[tokio::test]
    async fn confirm_schema_gate_precedes_replay() {
        let mut repo = ExistingRepo {
            facts: ExistingConfirmFacts {
                schema_available: false,
                prior_receipt: true,
                ..existing_facts()
            },
            stored: Some(json!({"id": "co1", "status": "confirmed-existing", "version": 1})),
            ..Default::default()
        };
        let error = confirm_existing(&existing_body(), "cmd-1", "co1", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MANUFACTURING_EXISTING_POSTING_SCHEMA_REQUIRED");
    }

    #[tokio::test]
    async fn confirm_replay_skips_guards() {
        let mut repo = ExistingRepo {
            facts: ExistingConfirmFacts {
                confirmation_present: true,
                prior_receipt: true,
                ..existing_facts()
            },
            stored: Some(json!({"id": "co1", "status": "confirmed-existing", "version": 1})),
            ..Default::default()
        };
        let result = confirm_existing(&existing_body(), "cmd-1", "co1", &mut repo)
            .await
            .unwrap();
        assert_eq!(result["status"], "confirmed-existing");
        assert_eq!(repo.commits, 0);
    }

    #[tokio::test]
    async fn confirm_bad_commit_shape_is_source_changed() {
        let mut repo = ExistingRepo {
            facts: existing_facts(),
            committed: Some(json!({"id": "other", "status": "confirmed-existing", "version": 1})),
            ..Default::default()
        };
        let error = confirm_existing(&existing_body(), "cmd-1", "co1", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MANUFACTURING_POSTING_SOURCE_CHANGED");
    }

    #[tokio::test]
    async fn confirm_stale_context_key_blocks_commit() {
        let mut repo = ExistingRepo {
            facts: existing_facts(),
            ..Default::default()
        };
        let mut body = existing_body();
        body["contextKey"] = json!("c".repeat(64));
        let error = confirm_existing(&body, "cmd-1", "co1", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MANUFACTURING_POSTING_CONTEXT_CHANGED");
        assert_eq!(repo.commits, 0);
    }
}
