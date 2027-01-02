//! PostgreSQL adapter for the native assistant ask. Governance, provider
//! resolution, rate/quota predicates and every turn/usage/evidence write run
//! on the caller's connection through the existing guided-intake ports and
//! the owner-write ledger; source derivation and AI transport are injected
//! by composition because they cross owner boundaries.
use crate::guided_intake::adapters_guided_intake_ports::{
    AiProviderEnv, AiProviderKind, AiProviderSnapshot, AiUsageStatement,
    AssistantInvocationOutcome, AssistantInvocationTurn, GuidedIntakeActor, GuidedIntakeError,
    ai_usage_statement,
    assistant_governance_context, assistant_rate_allows, executive_generation_budget_available,
    lock_ai_request_budget, record_assistant_invocation, resolve_ai_provider,
    validate_assistant_governance,
};
use crate::owner_write::owner_write_postgres::PgOwnerWrite;
use crate::assistant_ask::application_assistant_ask::{
    AssistantAskContext, AssistantAskFuture, AssistantAskPorts, GeneratedAnswer, InvocationRecord,
    PreviousTurn, ReserveTurn,
};
use crate::assistant_view::application_assistant_view::AssistantTurnRow;
use crate::owner_write::application_owner_write::{OwnerWriteCommand, execute_owner_write};
use crate::governance::domain_governance::AssistantGovernance;
use crate::owner_write::owner_write_registry::{
    AG_WORKSPACE_TURN_FAILED, AG_WORKSPACE_TURN_INSERT, AG_WORKSPACE_TURN_READY,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "AGENT_ASSISTANT_ASK_UNAVAILABLE",
        "The Agent assistant ask is unavailable.",
    )
}

fn biz(error: GuidedIntakeError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub type AssistantAskSourcesFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;
pub type AssistantAskGenerateFuture<'a> =
    Pin<Box<dyn Future<Output = Result<GeneratedAnswer, BusinessError>> + Send + 'a>>;

/// Cross-owner source derivation, bound by composition (same seam as the
/// assistant-view read, whose owner SQL unit cannot derive other owners'
/// evidence).
pub trait AssistantAskSources: Send + Sync {
    fn sources<'a>(&'a self, path: &'a str) -> AssistantAskSourcesFuture<'a>;
}

/// AI transport, bound by composition to the resolved provider snapshot.
pub trait AssistantAskGenerator: Send + Sync {
    fn generate<'a>(
        &'a self,
        snapshot: &'a AiProviderSnapshot,
        messages: &'a Value,
    ) -> AssistantAskGenerateFuture<'a>;
}

/// Bound SQL facts for one ask unit on the caller's connection.
#[derive(Clone, Debug)]
pub struct PgAssistantAskContext {
    pub ask: AssistantAskContext,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

const AUTHORITY: &str = "SELECT 1 FROM agent_assignments x \
    WHERE x.id=$1 AND x.company_id=$2 AND x.user_id=$3 AND x.status='active' LIMIT 1";

const PREVIOUS_TURN: &str = "SELECT user_id,company_id,assignment_id,scope_key,question, \
    paths_json,state,sources_json,private_session_id FROM ai_workspace_turns WHERE id=$1 LIMIT 1";

const TURNS: &str = "SELECT t.id,t.question,t.paths_json,t.sources_json,t.answer_json, \
    t.english_answer_json,t.created_at,e.governance_snapshot_json \
    FROM ai_workspace_turns t LEFT JOIN ai_invocation_evidence e ON e.turn_id=t.id \
    WHERE t.company_id=$1 AND t.user_id=$2 AND t.assignment_id=$3 AND t.scope_key=$4 \
    AND t.conversation_key=$5 AND t.private_session_id=$6 AND t.state='ready' \
    ORDER BY t.created_at DESC,t.id DESC LIMIT 20";

pub struct PgAssistantAsk<'c> {
    connection: &'c mut PgConnection,
    context: PgAssistantAskContext,
    env: AiProviderEnv,
    holding_slug: String,
    sources: Arc<dyn AssistantAskSources>,
    generator: Arc<dyn AssistantAskGenerator>,
    snapshot: Option<AiProviderSnapshot>,
    governance: Option<AssistantGovernance>,
    clock_ms: i64,
}

impl<'c> PgAssistantAsk<'c> {
    pub fn new(
        connection: &'c mut PgConnection,
        context: PgAssistantAskContext,
        env: AiProviderEnv,
        holding_slug: impl Into<String>,
        sources: Arc<dyn AssistantAskSources>,
        generator: Arc<dyn AssistantAskGenerator>,
        clock_ms: i64,
    ) -> Self {
        Self {
            connection,
            context,
            env,
            holding_slug: holding_slug.into(),
            sources,
            generator,
            snapshot: None,
            governance: None,
            clock_ms,
        }
    }

    fn actor(&self) -> GuidedIntakeActor {
        GuidedIntakeActor {
            company_id: self.context.ask.company_id.clone(),
            user_id: self.context.ask.user_id.clone(),
            assignment_id: self.context.ask.assignment_id.clone(),
            branch_id: self.context.branch_id.clone(),
            department_id: self.context.department_id.clone(),
        }
    }

    async fn write(
        &mut self,
        kind: &'static str,
        values: &[Value],
        key: &str,
    ) -> Result<(), BusinessError> {
        let command = OwnerWriteCommand {
            kind,
            values,
            company_id: &self.context.ask.company_id,
            actor_id: &self.context.ask.user_id,
            now: self.now(),
        };
        let mut writer = PgOwnerWrite::new(&mut *self.connection);
        execute_owner_write(&mut writer, &command, key)
            .await
            .map_err(biz)?;
        Ok(())
    }
}

impl AssistantAskPorts for PgAssistantAsk<'_> {
    fn context(&self) -> &AssistantAskContext {
        &self.context.ask
    }
    fn now(&self) -> i64 {
        // One caller-stamped instant for every write in this unit.
        self.clock_ms
    }

    fn verify_authority<'a>(&'a mut self, _key: &'a str) -> AssistantAskFuture<'a, ()> {
        Box::pin(async move {
            let found = sqlx::query(AUTHORITY)
                .bind(&self.context.ask.assignment_id)
                .bind(&self.context.ask.company_id)
                .bind(&self.context.ask.user_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            if found.is_none() {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "AI_CONTEXT_FORBIDDEN",
                    "The current work context cannot use the assistant.",
                ));
            }
            Ok(())
        })
    }

    fn governance<'a>(
        &'a mut self,
        conversation: &'a str,
        scope: &'a str,
        path: &'a str,
    ) -> AssistantAskFuture<'a, AssistantGovernance> {
        Box::pin(async move {
            let actor = self.actor();
            let now = self.now();
            let governance = assistant_governance_context(
                self.connection,
                &actor,
                conversation,
                scope,
                path,
                now,
            )
            .await
            .map_err(biz)?;
            self.governance = Some(governance.clone());
            Ok(governance)
        })
    }

    fn validate_governance<'a>(
        &'a mut self,
        path: &'a str,
        governance: &'a AssistantGovernance,
    ) -> AssistantAskFuture<'a, ()> {
        Box::pin(async move {
            let actor = self.actor();
            validate_assistant_governance(self.connection, &actor, path, governance)
                .await
                .map_err(biz)
        })
    }

    fn sources<'a>(&'a mut self, path: &'a str) -> AssistantAskFuture<'a, Value> {
        Box::pin(async move { self.sources.sources(path).await })
    }

    fn previous_turn<'a>(
        &'a mut self,
        id: &'a str,
    ) -> AssistantAskFuture<'a, Option<PreviousTurn>> {
        Box::pin(async move {
            let row = sqlx::query(PREVIOUS_TURN)
                .bind(id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            row.map(|row| -> Result<PreviousTurn, sqlx::Error> {
                Ok(PreviousTurn {
                    user_id: row.try_get("user_id")?,
                    company_id: row.try_get("company_id")?,
                    assignment_id: row.try_get("assignment_id")?,
                    scope_key: row.try_get("scope_key")?,
                    question: row.try_get("question")?,
                    paths_json: row.try_get("paths_json")?,
                    state: row.try_get("state")?,
                    sources_json: row.try_get("sources_json")?,
                    private_session_id: row.try_get("private_session_id")?,
                })
            })
            .transpose()
            .map_err(|_| unavailable())
        })
    }

    fn conversation_turns<'a>(
        &'a mut self,
        scope: &'a str,
        conversation: &'a str,
        session_id: &'a str,
    ) -> AssistantAskFuture<'a, Vec<AssistantTurnRow>> {
        Box::pin(async move {
            let rows = sqlx::query(TURNS)
                .bind(&self.context.ask.company_id)
                .bind(&self.context.ask.user_id)
                .bind(&self.context.ask.assignment_id)
                .bind(scope)
                .bind(conversation)
                .bind(session_id)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            rows.into_iter()
                .map(|row| {
                    let answer: String = row.try_get("answer_json").map_err(|_| unavailable())?;
                    Ok(AssistantTurnRow {
                        id: row.try_get("id").map_err(|_| unavailable())?,
                        question: row.try_get("question").map_err(|_| unavailable())?,
                        paths_json: row.try_get("paths_json").map_err(|_| unavailable())?,
                        sources_json: row
                            .try_get::<Option<String>, _>("sources_json")
                            .map_err(|_| unavailable())?
                            .unwrap_or_else(|| "[]".into()),
                        answer_json: answer,
                        english_answer_json: row
                            .try_get("english_answer_json")
                            .map_err(|_| unavailable())?,
                        governance_snapshot_json: row
                            .try_get("governance_snapshot_json")
                            .map_err(|_| unavailable())?,
                        created_at: row.try_get("created_at").map_err(|_| unavailable())?,
                    })
                })
                .collect()
        })
    }

    fn provider<'a>(&'a mut self) -> AssistantAskFuture<'a, Value> {
        Box::pin(async move {
            let snapshot = resolve_ai_provider(
                self.connection,
                &self.context.ask.company_id,
                &self.env,
                AiProviderKind::Text,
                Some(&self.holding_slug),
            )
            .await
            .map_err(biz)?;
            let value = serde_json::to_value(&snapshot).map_err(|_| unavailable())?;
            self.snapshot = Some(snapshot);
            Ok(value)
        })
    }

    fn generate<'a>(&'a mut self, messages: &'a Value) -> AssistantAskFuture<'a, GeneratedAnswer> {
        Box::pin(async move {
            let snapshot = self.snapshot.as_ref().ok_or_else(unavailable)?;
            self.generator.generate(snapshot, messages).await
        })
    }

    fn rate_allows<'a>(&'a mut self) -> AssistantAskFuture<'a, bool> {
        Box::pin(async move {
            assistant_rate_allows(self.connection, &self.context.ask.company_id, self.now())
                .await
                .map_err(biz)
        })
    }

    fn quota_allows<'a>(&'a mut self) -> AssistantAskFuture<'a, bool> {
        Box::pin(async move {
            let now = self.now();
            let (month_start, month) = month_bounds(now).ok_or_else(unavailable)?;
            executive_generation_budget_available(
                self.connection,
                &self.context.ask.company_id,
                month_start,
                &month,
            )
            .await
            .map_err(biz)
        })
    }

    fn reserve_turn<'a>(&'a mut self, turn: &'a ReserveTurn) -> AssistantAskFuture<'a, ()> {
        Box::pin(async move {
            lock_ai_request_budget(&mut *self.connection, &self.context.ask.company_id)
                .await
                .map_err(biz)?;
            let now = self.now();
            let values = vec![
                serde_json::json!(turn.id),
                serde_json::json!(self.context.ask.company_id),
                serde_json::json!(self.context.ask.user_id),
                serde_json::json!(self.context.ask.assignment_id),
                serde_json::json!(self.context.ask.scope_key),
                serde_json::json!(turn.conversation),
                serde_json::json!(turn.question),
                serde_json::json!(turn.paths_json),
                serde_json::json!(now),
                serde_json::json!(now),
                serde_json::json!(turn.session_id),
            ];
            self.write(
                AG_WORKSPACE_TURN_INSERT,
                &values,
                &format!("ag-turn:{}", turn.id),
            )
            .await
        })
    }

    fn mark_ready<'a>(
        &'a mut self,
        answer_json: &'a str,
        sources_json: &'a str,
        id: &'a str,
    ) -> AssistantAskFuture<'a, ()> {
        Box::pin(async move {
            let values = vec![
                serde_json::json!(answer_json),
                serde_json::json!(sources_json),
                serde_json::json!(self.now()),
                serde_json::json!(id),
            ];
            self.write(
                AG_WORKSPACE_TURN_READY,
                &values,
                &format!("ag-turn-ready:{id}"),
            )
            .await
        })
    }

    fn mark_failed<'a>(&'a mut self, message: &'a str, id: &'a str) -> AssistantAskFuture<'a, ()> {
        Box::pin(async move {
            let values = vec![
                serde_json::json!(message),
                serde_json::json!(self.now()),
                serde_json::json!(id),
            ];
            self.write(
                AG_WORKSPACE_TURN_FAILED,
                &values,
                &format!("ag-turn-failed:{id}"),
            )
            .await
        })
    }

    fn record_usage<'a>(
        &'a mut self,
        id: &'a str,
        outcome: &'a str,
        input_tokens: i64,
        output_tokens: i64,
    ) -> AssistantAskFuture<'a, ()> {
        Box::pin(async move {
            let snapshot = self.snapshot.clone().ok_or_else(unavailable)?;
            let status = if outcome == "succeeded" {
                crate::guided_intake::adapters_guided_intake_ports::AiUsageStatus::Succeeded
            } else {
                crate::guided_intake::adapters_guided_intake_ports::AiUsageStatus::Failed
            };
            ai_usage_statement(
                self.connection,
                AiUsageStatement {
                    id,
                    snapshot: &snapshot,
                    feature: "workspace-assistant",
                    status,
                    input_tokens,
                    output_tokens,
                    branch_id: self.context.branch_id.as_deref(),
                    now: self.now(),
                },
            )
            .await
            .map_err(biz)?;
            Ok(())
        })
    }

    fn record_invocation<'a>(
        &'a mut self,
        record: &'a InvocationRecord,
    ) -> AssistantAskFuture<'a, ()> {
        Box::pin(async move {
            let actor = self.actor();
            let outcome = if record.outcome == "succeeded" {
                AssistantInvocationOutcome::Succeeded {
                    input_tokens: record.input_tokens.unwrap_or(0),
                    output_tokens: record.output_tokens.unwrap_or(0),
                }
            } else {
                AssistantInvocationOutcome::Failed {
                    error: record.error.clone().unwrap_or_default(),
                }
            };
            record_assistant_invocation(
                self.connection,
                &actor,
                &AssistantInvocationTurn {
                    governance: record.governance.clone(),
                    turn_id: record.turn_id.clone(),
                    question: record.question.clone(),
                    sources: record.sources.clone(),
                    provider: record.provider.clone(),
                    outcome,
                },
                self.now(),
            )
            .await
            .map_err(biz)?;
            Ok(())
        })
    }
}

/// UTC month start (ms) and `YYYY-MM` for a millisecond instant.
fn month_bounds(now_ms: i64) -> Option<(i64, String)> {
    let instant = time::OffsetDateTime::from_unix_timestamp(now_ms.div_euclid(1000)).ok()?;
    let first = instant
        .replace_day(1)
        .ok()?
        .replace_time(time::Time::MIDNIGHT);
    Some((
        first.unix_timestamp() * 1000,
        format!("{:04}-{:02}", instant.year(), u8::from(instant.month())),
    ))
}
