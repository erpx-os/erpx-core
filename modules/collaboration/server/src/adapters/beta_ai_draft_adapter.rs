//! `BetaAiDraftPort` adapter over the agent-owned production draft
//! execution (`PgSocialAiDraftPort`, itself over a composition-bound
//! `SocialAiDraftGenerator` and `SocialAiDraftOwnerPort`).
//!
//! The collaboration orchestration in `PgBetaBackend::ai_draft` owns
//! the snapshot, prior-draft replay and roster readability probe; it
//! calls [`BetaAiDraftPort::context`] for the expected actor JSON,
//! configured-provider snapshot JSON and staff candidates, then
//! [`BetaAiDraftPort::run`] for the reserve/provider/finish phases.
//! The agent context carries the resolved provider endpoint object
//! beside its snapshot JSON, while the beta run carries only the
//! snapshot JSON, so this adapter caches the resolved provider from
//! `context()` keyed by `(company, user, provider_json)` and hands
//! the matching endpoint back in `run()`. The cache entry is removed
//! on use; a `run()` whose configured `provider_json` was never
//! produced by `context()` on this adapter answers the agent
//! provider-failure shape instead of inventing an endpoint. Tenancy
//! is part of every key, so one actor's resolved provider can never
//! be served to another actor's run.
use crate::adapters::beta_http::{BetaActor, BetaFuture};
use crate::adapters::beta_pg::{
    BetaAiDraftContext, BetaAiDraftPort, BetaAiDraftRun, BetaAiStaffPerson,
};
use crate::domain::beta_reads::AiDraftKind;
use erpx_agent_server::public::social_ai_draft::{
    PgSocialAiDraftPort, SocialAiDraftActor, SocialAiDraftContext, SocialAiDraftKind,
    SocialAiDraftRun, provider_failure,
};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Resolved-provider hand-off between `context()` and `run()` (see
/// module docs). Bounded: a full cache is cleared before insertion.
#[derive(Default)]
struct ProviderCache {
    entries: Mutex<HashMap<String, SocialAiDraftContext>>,
}

const PROVIDER_CACHE_LIMIT: usize = 1024;

impl ProviderCache {
    fn put(&self, key: String, context: SocialAiDraftContext) {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if entries.len() >= PROVIDER_CACHE_LIMIT {
            entries.clear();
        }
        entries.insert(key, context);
    }

    fn take(&self, key: &str) -> Option<SocialAiDraftContext> {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(key)
    }
}

fn provider_key(company_id: &str, user_id: &str, provider_json: Option<&str>) -> String {
    format!(
        "{company_id}\n{user_id}\n{}",
        provider_json.unwrap_or_default()
    )
}

fn social_actor(actor: &BetaActor) -> SocialAiDraftActor {
    // The agent actor has no department fact; the beta department
    // header is not part of the retained draft context.
    SocialAiDraftActor::new(
        actor.company_id.clone(),
        actor.user_id.clone(),
        actor.assignment_id.clone(),
        actor.branch_id.clone(),
    )
}

fn social_kind(kind: AiDraftKind) -> SocialAiDraftKind {
    match kind {
        AiDraftKind::Summary => SocialAiDraftKind::Summary,
        AiDraftKind::Task => SocialAiDraftKind::Task,
    }
}

/// Composition binds this as the `Arc<dyn BetaAiDraftPort>` for
/// `PgBetaBackend`; construction of the inner agent port (pool,
/// provider env/credentials, generator and owner port) stays a
/// composition step.
pub struct AgentBetaAiDraftPort {
    inner: Arc<PgSocialAiDraftPort>,
    providers: ProviderCache,
}

impl AgentBetaAiDraftPort {
    pub fn new(inner: Arc<PgSocialAiDraftPort>) -> Self {
        Self {
            inner,
            providers: ProviderCache::default(),
        }
    }
}

impl BetaAiDraftPort for AgentBetaAiDraftPort {
    fn context<'a>(&'a self, actor: &'a BetaActor) -> BetaFuture<'a, BetaAiDraftContext> {
        Box::pin(async move {
            let context = self.inner.context(&social_actor(actor)).await?;
            let beta = BetaAiDraftContext {
                expected_actor_json: context.expected_actor_json.clone(),
                provider_json: context.provider_json.clone(),
                staff_people: context
                    .staff_people
                    .iter()
                    .map(|person| BetaAiStaffPerson {
                        user_id: person.user_id.clone(),
                        legal_name: person.legal_name.clone(),
                    })
                    .collect(),
            };
            let key = provider_key(
                &actor.company_id,
                &actor.user_id,
                context.provider_json.as_deref(),
            );
            self.providers.put(key, context);
            Ok(beta)
        })
    }

    fn run<'a>(&'a self, request: BetaAiDraftRun<'a>) -> BetaFuture<'a, Value> {
        Box::pin(async move {
            let provider = match request.provider_json {
                None => None,
                Some(provider_json) => {
                    let key = provider_key(
                        &request.actor.company_id,
                        &request.actor.user_id,
                        Some(provider_json),
                    );
                    match self.providers.take(&key) {
                        Some(context) => context.provider,
                        None => return Err(provider_failure()),
                    }
                }
            };
            let run = SocialAiDraftRun {
                actor: social_actor(request.actor),
                post_id: request.post_id.to_owned(),
                key: request.key.to_owned(),
                kind: social_kind(request.kind),
                draft_id: request.draft_id.to_owned(),
                expected_actor_json: request.expected_actor_json.to_owned(),
                provider_json: request.provider_json.map(str::to_owned),
                provider,
                month: request.month.clone(),
                now_ms: request.now_ms,
                snapshot: request.snapshot,
                roster: request.roster,
            };
            self.inner.run(run).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beta_actor() -> BetaActor {
        BetaActor {
            company_id: "c1".to_owned(),
            user_id: "u1".to_owned(),
            assignment_id: Some("a1".to_owned()),
            branch_id: Some("b1".to_owned()),
            department_id: Some("d1".to_owned()),
        }
    }

    fn social_context(provider_json: Option<&str>) -> SocialAiDraftContext {
        SocialAiDraftContext {
            expected_actor_json: "{}".to_owned(),
            provider_json: provider_json.map(str::to_owned),
            provider: None,
            staff_people: vec![
                erpx_agent_server::public::social_ai_draft::SocialAiStaffPerson {
                    user_id: "u2".to_owned(),
                    legal_name: "Ada".to_owned(),
                },
            ],
        }
    }

    #[test]
    fn actor_mapping_carries_gateway_facts_and_drops_department() {
        let mapped = social_actor(&beta_actor());
        assert_eq!(mapped.company_id, "c1");
        assert_eq!(mapped.user_id, "u1");
        assert_eq!(mapped.assignment_id.as_deref(), Some("a1"));
        assert_eq!(mapped.branch_id.as_deref(), Some("b1"));
    }

    #[test]
    fn kind_mapping_matches_wire_values() {
        assert_eq!(
            social_kind(AiDraftKind::Summary),
            SocialAiDraftKind::Summary
        );
        assert_eq!(social_kind(AiDraftKind::Task), SocialAiDraftKind::Task);
        assert_eq!(SocialAiDraftKind::Summary.as_str(), "summary");
        assert_eq!(SocialAiDraftKind::Task.as_str(), "task");
    }

    #[test]
    fn provider_keys_are_tenant_scoped_and_single_use() {
        let cache = ProviderCache::default();
        let key = provider_key("c1", "u1", Some("{}"));
        cache.put(key.clone(), social_context(Some("{}")));
        // Another tenant/user or another provider snapshot misses.
        assert!(cache.take(&provider_key("c2", "u1", Some("{}"))).is_none());
        assert!(cache.take(&provider_key("c1", "u2", Some("{}"))).is_none());
        assert!(
            cache
                .take(&provider_key("c1", "u1", Some("{\"x\":1}")))
                .is_none()
        );
        // The owning key resolves exactly once.
        let taken = cache.take(&key).expect("cached context");
        assert_eq!(taken.provider_json.as_deref(), Some("{}"));
        assert_eq!(taken.staff_people[0].legal_name, "Ada");
        assert!(cache.take(&key).is_none());
    }

    #[test]
    fn provider_failure_shape_is_the_agent_catch_all() {
        let error = provider_failure();
        assert_eq!(error.code, "AI_UNAVAILABLE");
    }
}
