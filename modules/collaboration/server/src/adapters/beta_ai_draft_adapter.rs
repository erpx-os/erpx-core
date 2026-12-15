//! DRAFT (r51w09) owner skeleton for lead integration. Target file:
//! `modules/collaboration/server/src/adapters/beta_ai_draft_adapter.rs`.
//! Absent at HEAD `bd421acd424a` (verified with `git cat-file -e`);
//! derived here from HEAD surfaces only, not from the uncommitted
//! dirty-tree copy:
//! - collaboration `BetaAiDraftPort` / `BetaAiDraftContext` /
//!   `BetaAiDraftRun` (`adapters/beta_pg.rs` HEAD lines 101-135),
//!   re-exported via `crate::public::beta_http`;
//! - agent `PgSocialAiDraftPort::context` / `::run`
//!   (`modules/agent/server/src/adapters/social_ai_draft.rs` HEAD
//!   lines 698, 1014), types re-exported at
//!   `erpx_agent_server::public::social_ai_draft`;
//! - agent `SocialAiDraftActor::new(company, user, assignment,
//!   branch)` — no department field at HEAD (parity limit L-A2 in
//!   the lane REPORT).
//!
//! Lead wiring after pasting (not in this draft):
//! 1. `modules/collaboration/server/src/adapters/mod.rs`:
//!    `pub mod beta_ai_draft_adapter;`
//! 2. `modules/collaboration/server/src/public/beta_http.rs`: add
//!    `AgentBetaAiDraftPort` to the `beta_pg` re-export block
//!    (composition imports it as
//!    `erpx_collaboration_server::public::beta_http::AgentBetaAiDraftPort`).
//! 3. Confirm this crate may depend on `erpx-agent-server` (it must
//!    for `PgSocialAiDraftPort`); LEAD-VERIFY `Cargo.toml` at compile.

use crate::adapters::beta_http::BetaFuture;
use crate::adapters::beta_pg::{
    BetaAiDraftContext, BetaAiDraftPort, BetaAiDraftRun, BetaAiStaffPerson,
};
use crate::domain::beta_reads::AiDraftKind;
use erpx_agent_server::public::guided_intake_ports::ResolvedAiEndpoint;
use erpx_agent_server::public::social_ai_draft::{
    PgSocialAiDraftPort, SocialAiDraftActor, SocialAiDraftKind, SocialAiDraftRun,
    SocialAiStaffPerson,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Adapts the agent-owned `PgSocialAiDraftPort` (reserve + provider +
/// finish/failure) to the collaboration `BetaAiDraftPort` contract
/// `PgBetaBackend::ai_draft` consumes. The collaboration context
/// carries only the provider snapshot JSON, while the agent run
/// needs the resolved endpoint itself; the endpoint resolved by
/// `context()` for one company is cached and reused by the paired
/// `run()` call (the `beta_pg.rs` flow always calls `context` first
/// for the same actor). A cache miss or snapshot mismatch falls back
/// to the agent env endpoint (`provider: None`), which is exactly
/// the TS live path (`callAi` env vars, `useConfiguredProvider`
/// false in `beta-api.ts` at HEAD).
pub struct AgentBetaAiDraftPort {
    inner: Arc<PgSocialAiDraftPort>,
    providers: Mutex<HashMap<String, (Option<String>, Option<ResolvedAiEndpoint>)>>,
}

impl AgentBetaAiDraftPort {
    pub fn new(inner: Arc<PgSocialAiDraftPort>) -> Self {
        Self {
            inner,
            providers: Mutex::new(HashMap::new()),
        }
    }

    fn agent_actor(actor: &crate::adapters::beta_http::BetaActor) -> SocialAiDraftActor {
        // `BetaActor.department_id` has no counterpart on
        // `SocialAiDraftActor` at HEAD; the composition owner port
        // binds the department scope node from the assignment row
        // instead (see lane REPORT waiver W-A2).
        SocialAiDraftActor::new(
            actor.company_id.clone(),
            actor.user_id.clone(),
            actor.assignment_id.clone(),
            actor.branch_id.clone(),
        )
    }
}

impl BetaAiDraftPort for AgentBetaAiDraftPort {
    fn context<'a>(
        &'a self,
        actor: &'a crate::adapters::beta_http::BetaActor,
    ) -> BetaFuture<'a, BetaAiDraftContext> {
        Box::pin(async move {
            let agent_actor = Self::agent_actor(actor);
            let context = self.inner.context(&agent_actor).await?;
            // Bounded cache: clear rather than grow without limit
            // (the composition provider-cache precedent). A cleared
            // entry only loses the configured-endpoint fast path;
            // `run` then takes the env endpoint (TS live behavior).
            {
                let mut providers = self.providers.lock().map_err(|_| {
                    erpx_platform_shared_server::public::BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::Unavailable,
                        "SOCIAL_AI_DRAFT_PORT_UNAVAILABLE",
                        "The native Social AI draft service is unavailable.",
                    )
                })?;
                if providers.len() >= 1024 {
                    providers.clear();
                }
                providers.insert(
                    actor.company_id.clone(),
                    (context.provider_json.clone(), context.provider.clone()),
                );
            }
            Ok(BetaAiDraftContext {
                expected_actor_json: context.expected_actor_json,
                provider_json: context.provider_json,
                staff_people: context
                    .staff_people
                    .into_iter()
                    .map(|person: SocialAiStaffPerson| BetaAiStaffPerson {
                        user_id: person.user_id,
                        legal_name: person.legal_name,
                    })
                    .collect(),
            })
        })
    }

    fn run<'a>(&'a self, request: BetaAiDraftRun<'a>) -> BetaFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let provider = {
                let providers = self.providers.lock().map_err(|_| {
                    erpx_platform_shared_server::public::BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::Unavailable,
                        "SOCIAL_AI_DRAFT_PORT_UNAVAILABLE",
                        "The native Social AI draft service is unavailable.",
                    )
                })?;
                match providers.get(&request.actor.company_id) {
                    Some((cached_json, endpoint))
                        if cached_json.as_deref() == request.provider_json =>
                    {
                        endpoint.clone()
                    }
                    _ => None,
                }
            };
            let kind = match request.kind {
                AiDraftKind::Summary => SocialAiDraftKind::Summary,
                AiDraftKind::Task => SocialAiDraftKind::Task,
            };
            self.inner
                .run(SocialAiDraftRun {
                    actor: Self::agent_actor(request.actor),
                    post_id: request.post_id.to_owned(),
                    key: request.key.to_owned(),
                    kind,
                    draft_id: request.draft_id.to_owned(),
                    expected_actor_json: request.expected_actor_json.to_owned(),
                    provider_json: request.provider_json.map(str::to_owned),
                    provider,
                    month: request.month.clone(),
                    now_ms: request.now_ms,
                    snapshot: request.snapshot.clone(),
                    roster: request.roster.clone(),
                })
                .await
        })
    }
}
