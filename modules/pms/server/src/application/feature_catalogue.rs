//! Native PMS feature-catalogue orchestration.
//!
//! Ports retained TS `createPmsRollout` catalogue/change semantics. The
//! read port owns only `company_feature_rollouts` rows; readiness,
//! release acceptance, isolated engineering and inventory acceptance
//! are cross-owner facts bound by composition (retained ports:
//! POS/Finance/Commerce/Organization/Legal rollout facts,
//! `companyReleaseStatus`, `isolatedEngineeringVerification` and
//! `productionAccepted`). The writer port owns the workflow command
//! replay/commit unit (`feature.rollout.change`): replay fingerprint
//! and authority validation stay with the workflow owner, and
//! composition supplies `request_hash` (the retained fingerprint over
//! actor authority + input) exactly as the Stripe counter port takes
//! its digests. This module mints no permission, acceptance or receipt.
use crate::application::room_board::PmsBoardFuture;
use crate::domain::feature_catalogue::{
    FeatureCatalogueExternalFacts, FeatureCatalogueView, FeatureRegistryEntry,
    FeatureRolloutChangeInput, FeatureRolloutChangeResult, FeatureRolloutRow, acceptance_required,
    catalogue_view, company_required, feature_not_found, future_gate, idempotency_conflict,
    is_release_module, needs_acceptance, normalize_change, permission_required,
};
use crate::domain::room_board::PmsBoardActor;
use erpx_platform_shared_server::public::BusinessError;

/// PMS-owned rollout rows for the catalogue read.
pub trait FeatureCatalogueReadRepository: Send {
    type Error: From<BusinessError> + Send;

    fn rollouts<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<FeatureRolloutRow>, Self::Error>;
}

/// Cross-owner catalogue facts (readiness / acceptance / engineering /
/// inventory). Composition binds the retained owner reads.
pub trait FeatureCatalogueFactsPort: Send + Sync {
    type Error: From<BusinessError> + Send;

    fn external_facts<'a>(
        &'a self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, FeatureCatalogueExternalFacts, Self::Error>;
}

/// Release-acceptance read for one scope (`companyReleaseStatus`
/// `state === 'passed'`). Read lazily, only when the retained
/// `needsAcceptance` gate applies.
pub trait FeatureReleaseAcceptancePort: Send + Sync {
    type Error: From<BusinessError> + Send;

    fn accepted<'a>(
        &'a self,
        company_id: &'a str,
        legal_scope: bool,
    ) -> PmsBoardFuture<'a, bool, Self::Error>;
}

/// Workflow command unit for `feature.rollout.change`: replay of a
/// committed receipt for the exact key+hash, and the guarded commit
/// (version guard, authority/release guards, `pms_w001` upsert and
/// receipt) in the caller's serializable transaction.
pub trait FeatureRolloutWriter: Send {
    type Error: From<BusinessError> + Send;

    fn replay<'a>(
        &'a mut self,
        actor: &'a PmsBoardActor,
        key: &'a str,
        request_hash: &'a str,
        input: &'a FeatureRolloutChangeInput,
    ) -> PmsBoardFuture<'a, Option<FeatureRolloutChangeResult>, Self::Error>;

    fn commit<'a>(
        &'a mut self,
        actor: &'a PmsBoardActor,
        key: &'a str,
        request_hash: &'a str,
        input: &'a FeatureRolloutChangeInput,
        next_version: i64,
        now: i64,
    ) -> PmsBoardFuture<'a, FeatureRolloutChangeResult, Self::Error>;
}

/// `NODE_ENV === 'production'` read at call time, as in TS.
pub fn production_environment() -> bool {
    std::env::var("NODE_ENV").ok().as_deref() == Some("production")
}

/// Retained `companyFeatureCatalogue`: registry order, rollout rows,
/// cross-owner facts and the engineering/production environment decide
/// every field. No permission gate matches the retained read.
pub async fn company_feature_catalogue<R, F>(
    repository: &mut R,
    facts: &F,
    actor: &PmsBoardActor,
    registry: &[FeatureRegistryEntry],
    production: bool,
) -> Result<Vec<FeatureCatalogueView>, R::Error>
where
    R: FeatureCatalogueReadRepository,
    F: FeatureCatalogueFactsPort<Error = R::Error>,
{
    let rollouts = repository.rollouts(&actor.company_id).await?;
    let external = facts.external_facts(&actor.company_id).await?;
    Ok(catalogue_view(
        &actor.modules,
        registry,
        &rollouts,
        &external,
        production,
    ))
}

/// Retained `changeCompanyFeatureRollout`, in retained order:
/// `organization.manage`, company workspace, schema, replay, registry
/// existence, future gate, acceptance, then the guarded commit.
#[allow(clippy::too_many_arguments)]
pub async fn change_company_feature_rollout<W, A>(
    writer: &mut W,
    acceptance: &A,
    actor: &PmsBoardActor,
    raw: &FeatureRolloutChangeInput,
    key: &str,
    request_hash: &str,
    registry: &[FeatureRegistryEntry],
    production: bool,
    now: i64,
) -> Result<FeatureRolloutChangeResult, W::Error>
where
    W: FeatureRolloutWriter,
    A: FeatureReleaseAcceptancePort<Error = W::Error>,
{
    if !actor.has("organization.manage") {
        return Err(permission_required().into());
    }
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(company_required().into());
    }
    let input = normalize_change(raw)?;
    if let Some(prior) = writer.replay(actor, key, request_hash, &input).await? {
        if prior.id != input.module_id
            || prior.state != input.state
            || prior.version != input.expected_version + 1
        {
            return Err(idempotency_conflict().into());
        }
        return Ok(prior);
    }
    if !registry.iter().any(|m| m.id == input.module_id) {
        return Err(feature_not_found().into());
    }
    if input.state != "off" && !is_release_module(&input.module_id) {
        return Err(future_gate().into());
    }
    if needs_acceptance(&input, production) {
        let legal = input.module_id == "legal";
        if !acceptance.accepted(&actor.company_id, legal).await? {
            return Err(acceptance_required().into());
        }
    }
    let next_version = input.expected_version + 1;
    writer
        .commit(actor, key, request_hash, &input, next_version, now)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::feature_catalogue::FeatureCatalogueExternalFacts;
    use std::{
        collections::BTreeMap,
        sync::atomic::{AtomicUsize, Ordering},
    };

    fn actor(permissions: &[&str]) -> PmsBoardActor {
        PmsBoardActor {
            user_id: "manager".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            permissions: permissions.iter().map(|p| (*p).into()).collect(),
            modules: vec!["pms".into()],
            expires_at: i64::MAX,
        }
    }
    fn registry() -> Vec<FeatureRegistryEntry> {
        vec![
            FeatureRegistryEntry {
                id: "pms".into(),
                name: "PMS".into(),
                section_ids: vec!["rooms".into()],
            },
            FeatureRegistryEntry {
                id: "legal".into(),
                name: "Legal".into(),
                section_ids: vec!["matters".into()],
            },
            FeatureRegistryEntry {
                id: "agent".into(),
                name: "Agent".into(),
                section_ids: vec!["agent-catalog".into()],
            },
        ]
    }
    fn input(module: &str, state: &str, expected: i64) -> FeatureRolloutChangeInput {
        FeatureRolloutChangeInput {
            module_id: module.into(),
            state: state.into(),
            expected_version: expected,
            reason: "Hotel pilot starts".into(),
        }
    }

    #[derive(Default)]
    struct FakeRead {
        rollouts: Vec<FeatureRolloutRow>,
    }
    impl FeatureCatalogueReadRepository for FakeRead {
        type Error = BusinessError;
        fn rollouts<'a>(
            &'a mut self,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, Vec<FeatureRolloutRow>, Self::Error> {
            let rows = self.rollouts.clone();
            Box::pin(async move { Ok(rows) })
        }
    }

    struct FakeFacts(FeatureCatalogueExternalFacts);
    impl FeatureCatalogueFactsPort for FakeFacts {
        type Error = BusinessError;
        fn external_facts<'a>(
            &'a self,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, FeatureCatalogueExternalFacts, Self::Error> {
            let facts = self.0.clone();
            Box::pin(async move { Ok(facts) })
        }
    }

    struct FakeAcceptance {
        accepted: bool,
        calls: AtomicUsize,
    }
    impl FeatureReleaseAcceptancePort for FakeAcceptance {
        type Error = BusinessError;
        fn accepted<'a>(
            &'a self,
            _c: &'a str,
            _legal: bool,
        ) -> PmsBoardFuture<'a, bool, Self::Error> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let accepted = self.accepted;
            Box::pin(async move { Ok(accepted) })
        }
    }

    #[derive(Default)]
    struct FakeWriter {
        prior: Option<FeatureRolloutChangeResult>,
        commits: usize,
        last_next: i64,
    }
    impl FeatureRolloutWriter for FakeWriter {
        type Error = BusinessError;
        fn replay<'a>(
            &'a mut self,
            _a: &'a PmsBoardActor,
            _k: &'a str,
            _h: &'a str,
            _i: &'a FeatureRolloutChangeInput,
        ) -> PmsBoardFuture<'a, Option<FeatureRolloutChangeResult>, Self::Error> {
            let prior = self.prior.clone();
            Box::pin(async move { Ok(prior) })
        }
        fn commit<'a>(
            &'a mut self,
            _a: &'a PmsBoardActor,
            _k: &'a str,
            _h: &'a str,
            i: &'a FeatureRolloutChangeInput,
            next: i64,
            _n: i64,
        ) -> PmsBoardFuture<'a, FeatureRolloutChangeResult, Self::Error> {
            self.commits += 1;
            self.last_next = next;
            let result = FeatureRolloutChangeResult {
                id: i.module_id.clone(),
                state: i.state.clone(),
                version: next,
            };
            Box::pin(async move { Ok(result) })
        }
    }

    #[tokio::test]
    async fn catalogue_combines_rows_and_external_facts() {
        let mut read = FakeRead {
            rollouts: vec![FeatureRolloutRow {
                module_id: "pms".into(),
                rollout_state: "pilot".into(),
                version: 2,
                reason: "Pilot started".into(),
                changed_at: 9,
            }],
        };
        let facts = FakeFacts(FeatureCatalogueExternalFacts {
            readiness: BTreeMap::from([("pms".into(), true)]),
            ..Default::default()
        });
        let views = company_feature_catalogue(&mut read, &facts, &actor(&[]), &registry(), false)
            .await
            .unwrap();
        assert_eq!(views.len(), 3);
        assert_eq!(views[0].state, "Pilot");
        assert_eq!(views[0].version, 2);
        assert!(views[0].permitted);
        assert_eq!(views[1].permitted, false);
    }

    #[tokio::test]
    async fn change_gates_in_retained_order() {
        let accept = FakeAcceptance {
            accepted: false,
            calls: AtomicUsize::new(0),
        };
        let mut writer = FakeWriter::default();
        // Permission first.
        let err = change_company_feature_rollout(
            &mut writer,
            &accept,
            &actor(&["pms.read"]),
            &input("pms", "pilot", 0),
            "k",
            "h",
            &registry(),
            false,
            1,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "PERMISSION_REQUIRED");
        // Company workspace second.
        let mut scoped = actor(&["organization.manage"]);
        scoped.branch_id = Some("branch".into());
        let err = change_company_feature_rollout(
            &mut writer,
            &accept,
            &scoped,
            &input("pms", "pilot", 0),
            "k",
            "h",
            &registry(),
            false,
            1,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "FEATURE_COMPANY_REQUIRED");
        // Registered module, then future gate (agent is not release).
        let err = change_company_feature_rollout(
            &mut writer,
            &accept,
            &actor(&["organization.manage"]),
            &input("nope", "pilot", 0),
            "k",
            "h",
            &registry(),
            false,
            1,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "FEATURE_NOT_FOUND");
        let err = change_company_feature_rollout(
            &mut writer,
            &accept,
            &actor(&["organization.manage"]),
            &input("agent", "pilot", 0),
            "k",
            "h",
            &registry(),
            false,
            1,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "FEATURE_FUTURE_GATE");
        assert_eq!(
            accept.calls.load(Ordering::SeqCst),
            0,
            "acceptance read stays lazy"
        );
        // Off for a future module passes the gate and commits.
        let ok = change_company_feature_rollout(
            &mut writer,
            &accept,
            &actor(&["organization.manage"]),
            &input("agent", "off", 0),
            "k",
            "h",
            &registry(),
            false,
            1,
        )
        .await
        .unwrap();
        assert_eq!(
            (ok.id.as_str(), ok.state.as_str(), ok.version),
            ("agent", "off", 1)
        );
        assert_eq!(writer.last_next, 1);
    }

    #[tokio::test]
    async fn change_acceptance_and_replay() {
        let manager = actor(&["organization.manage"]);
        // Available requires acceptance.
        let mut writer = FakeWriter::default();
        let denied = FakeAcceptance {
            accepted: false,
            calls: AtomicUsize::new(0),
        };
        let err = change_company_feature_rollout(
            &mut writer,
            &denied,
            &manager,
            &input("pms", "available", 2),
            "k",
            "h",
            &registry(),
            false,
            1,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "FEATURE_ACCEPTANCE_REQUIRED");
        assert_eq!(denied.calls.load(Ordering::SeqCst), 1);
        assert_eq!(writer.commits, 0);
        // Pilot outside production/legal needs no acceptance read.
        let ok = change_company_feature_rollout(
            &mut writer,
            &denied,
            &manager,
            &input("pms", "pilot", 2),
            "k",
            "h",
            &registry(),
            false,
            1,
        )
        .await
        .unwrap();
        assert_eq!(ok.version, 3);
        // Legal pilot in production does need acceptance.
        let err = change_company_feature_rollout(
            &mut writer,
            &denied,
            &manager,
            &input("legal", "pilot", 0),
            "k",
            "h",
            &registry(),
            true,
            1,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "FEATURE_ACCEPTANCE_REQUIRED");
        // Replay short-circuits before registry/gate/acceptance/commit.
        let mut replaying = FakeWriter {
            prior: Some(FeatureRolloutChangeResult {
                id: "pms".into(),
                state: "pilot".into(),
                version: 3,
            }),
            ..Default::default()
        };
        let prior = change_company_feature_rollout(
            &mut replaying,
            &denied,
            &manager,
            &input("pms", "pilot", 2),
            "k",
            "h",
            &registry(),
            true,
            1,
        )
        .await
        .unwrap();
        assert_eq!(prior.version, 3);
        assert_eq!(replaying.commits, 0);
        // A mismatched retained result is an idempotency conflict.
        replaying.prior = Some(FeatureRolloutChangeResult {
            id: "legal".into(),
            state: "pilot".into(),
            version: 3,
        });
        let err = change_company_feature_rollout(
            &mut replaying,
            &denied,
            &manager,
            &input("pms", "pilot", 2),
            "k",
            "h",
            &registry(),
            true,
            1,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "IDEMPOTENCY_CONFLICT");
    }
}
