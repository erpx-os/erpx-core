//! Native Agent assistant GET/POST composition for the exact retained
//! `/api/v1/holdings/{holdingSlug}/assistant` public path.
//!
//! The owner routers own transport bytes and validation, the owner
//! application owns governance and turn flow, and PostgreSQL execution
//! stays in the Agent adapters. This module resolves Account session and
//! current Holding work authority, then binds each registered Holding's
//! pool to the view/ask ports on that one caller-owned unit. Cross-owner
//! sources reuse the mounted stored-reference read; generation reuses the
//! guided-intake deployment transport behind the same snapshot gate.

#[cfg(feature = "private-field-api")]
use crate::private_development_api::DevelopmentApiConfiguration;
#[cfg(feature = "private-field-api")]
use axum::Router;
use erpx_agent_server::public::assistant_ask::{
    AssistantAskContext, AssistantAskGenerator, AssistantAskHttpBackend, AssistantAskHttpFuture,
    AssistantAskHttpRequest, AssistantAskSources, AssistantAskSourcesFuture, GeneratedAnswer,
    PgAssistantAsk, PgAssistantAskContext, ask_assistant,
};
#[cfg(any(feature = "private-field-api", test))]
use erpx_agent_server::public::assistant_ask::{
    AssistantAskHttpTarget, assistant_ask_router_for_holdings,
};
use erpx_agent_server::public::assistant_view::{
    AssistantViewContext, AssistantViewHttpBackend, AssistantViewHttpFuture, PgAssistantView,
    assistant_view,
};
#[cfg(any(feature = "private-field-api", test))]
use erpx_agent_server::public::assistant_view::AssistantViewHttpTarget;
#[cfg(feature = "private-field-api")]
use erpx_agent_server::public::guided_intake_ports::THAI_HOTEL_SIMULATION_SLUG;
use erpx_agent_server::public::guided_intake_ports::{AiProviderEnv, AiProviderSnapshot};
use erpx_agent_server::public::native_assistant_sources::{
    AssistantSourceQuery, PgAssistantSourcesRead, assistant_sources,
};
#[cfg(any(feature = "private-field-api", test))]
use erpx_agent_server::public::native_r3_assistant_get::assistant_get_router_for_holdings;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience, SystemAccountClock,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest},
};
use erpx_operations_server::public::guided_intake::{
    GuidedIntakeAi, GuidedIntakeAiRequest, ai_transport_failed, transport_available,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::Arc;

#[cfg(feature = "private-field-api")]
const ERROR: &str = "PRIVATE_API_AGENT_ASSISTANT_INVALID";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "AGENT_ASSISTANT_UNAVAILABLE",
        "The Agent assistant is unavailable.",
    )
}

fn scope_error() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "AI_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn into_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let name =
        erpx_platform_runtime_server::public::http_support::HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| scope_error())?;
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(scope_error());
    }
    first
        .map(|value| value.to_str().map_err(|_| scope_error()))
        .transpose()
}

#[derive(Clone, Copy)]
struct Sources;

impl HoldingWorkSourcePreparation for Sources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

fn access() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: "iam.self".into(),
        module: None,
        destination: "assistant".into(),
        api: true,
    }
}

/// Force the authorizer's higher-ranked closure signature so the lent unit
/// and the sealed context share one lifetime inside the returned future.
fn hrtb_action<T, F>(action: F) -> F
where
    F: for<'c> Fn(
            &'c mut PgConnection,
            &'c AuthorizedWorkContext,
        ) -> PgWorkFuture<'c, T, BusinessError>
        + Clone
        + Send
        + Sync
        + 'static,
{
    action
}

#[derive(Clone)]
struct Target {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: HoldingId,
    company: CompanyId,
    origin: String,
    pool: DatabasePool,
    production: bool,
    simulation: bool,
}

#[derive(Clone, Default)]
pub struct AssistantAuthority {
    targets: Arc<BTreeMap<(String, String), Target>>,
}

impl AssistantAuthority {
    pub fn new(
        targets: impl IntoIterator<
            Item = (
                (String, String),
                Arc<HoldingWorkAuthorizer>,
                Arc<AccountPolicy>,
                HoldingId,
                CompanyId,
                String,
                DatabasePool,
                bool,
                bool,
            ),
        >,
    ) -> Self {
        Self {
            targets: Arc::new(
                targets
                    .into_iter()
                    .map(
                        |(
                            key,
                            authorizer,
                            policy,
                            holding,
                            company,
                            origin,
                            pool,
                            production,
                            simulation,
                        )| {
                            (
                                key,
                                Target {
                                    authorizer,
                                    policy,
                                    holding,
                                    company,
                                    origin,
                                    pool,
                                    production,
                                    simulation,
                                },
                            )
                        },
                    )
                    .collect(),
            ),
        }
    }

    fn target(&self, host: &str, slug: &str) -> Result<Target, BusinessError> {
        self.targets
            .get(&(host.to_owned(), slug.to_owned()))
            .cloned()
            .ok_or_else(not_found)
    }

    #[cfg(feature = "private-field-api")]
    fn view_targets(&self) -> Vec<AssistantViewHttpTarget> {
        let backend: Arc<dyn AssistantViewHttpBackend> = Arc::new(self.clone());
        self.targets
            .iter()
            .map(|((host, slug), target)| AssistantViewHttpTarget {
                host: host.clone(),
                holding_slug: slug.clone(),
                holding_id: target.holding.as_str().to_owned(),
                origin: target.origin.clone(),
                backend: backend.clone(),
            })
            .collect()
    }

    #[cfg(feature = "private-field-api")]
    fn ask_targets(&self) -> Vec<AssistantAskHttpTarget> {
        let backend: Arc<dyn AssistantAskHttpBackend> = Arc::new(self.clone());
        self.targets
            .iter()
            .map(|((host, slug), target)| AssistantAskHttpTarget {
                host: host.clone(),
                holding_slug: slug.clone(),
                holding_id: target.holding.as_str().to_owned(),
                origin: target.origin.clone(),
                backend: backend.clone(),
            })
            .collect()
    }

    #[cfg(feature = "private-field-api")]
    fn routers(&self) -> Result<Router, BusinessError> {
        Ok(assistant_get_router_for_holdings(self.view_targets())?
            .merge(assistant_ask_router_for_holdings(self.ask_targets())?))
    }
}

fn parse_selection(
    target: &Target,
    headers: &HeaderMap,
    mutation: bool,
    require_origin: bool,
) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
    let inbound = parse_inbound_account_request(&target.policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(unavailable());
    }
    if require_origin && header(headers, "origin")? != Some(target.origin.as_str()) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    let company = header(headers, "x-erpx-context-company")?.ok_or_else(scope_error)?;
    if company != target.company.as_str() {
        return Err(scope_error());
    }
    let assignment = header(headers, "x-erpx-context-assignment")?.ok_or_else(scope_error)?;
    let revision: i64 = header(headers, "x-erpx-context-revision")?
        .ok_or_else(scope_error)?
        .parse()
        .map_err(|_| scope_error())?;
    let assignment_version: i64 = header(headers, "x-erpx-context-assignment-version")?
        .ok_or_else(scope_error)?
        .parse()
        .map_err(|_| scope_error())?;
    if !(1..=9_007_199_254_740_991).contains(&revision)
        || !(1..=9_007_199_254_740_991).contains(&assignment_version)
    {
        return Err(scope_error());
    }
    Ok((
        inbound.into_proof(),
        HoldingWorkspaceRequest {
            company_id: target.company.clone(),
            branch_slug: header(headers, "x-erpx-workspace-branch")?.map(str::to_owned),
            department_slug: header(headers, "x-erpx-workspace-department")?.map(str::to_owned),
            expected: Some(ExpectedWorkSelection {
                revision,
                assignment_id: AssignmentId::new(assignment)?,
                assignment_version,
            }),
            mutation,
        },
    ))
}

struct ContextFacts {
    user_id: String,
    assignment_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    scope_key: String,
    cross_context: bool,
}

fn context_facts(
    current: &AuthorizedWorkContext,
    target: &Target,
) -> Result<ContextFacts, BusinessError> {
    if current.holding_id() != &target.holding
        || current.selection().workspace().company_id != target.company
    {
        return Err(scope_error());
    }
    let assignment = current.selection().assignment();
    let workspace = current.selection().workspace();
    let metadata = current.command_iam_metadata();
    let assignment_id = assignment.id.as_str().to_owned();
    let branch_id = workspace
        .branch_id
        .as_ref()
        .map(|id| id.as_str().to_owned());
    let department_id = workspace
        .department_id
        .as_ref()
        .map(|id| id.as_str().to_owned());
    let scope_key = json!([
        target.holding.as_str(),
        target.company.as_str(),
        assignment_id,
        branch_id,
        department_id,
        metadata.role_revision,
        metadata.identity_version,
    ])
    .to_string();
    Ok(ContextFacts {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id,
        branch_id,
        department_id,
        scope_key,
        cross_context: current.has_permission("ai.context.cross"),
    })
}

/// Stored-reference sources on the Holding pool: the same owner read the
/// mounted `assistant/sources` route serves, bound to this request's exact
/// Company/user/assignment/scope facts.
struct StoredAskSources {
    reader: Arc<PgAssistantSourcesRead>,
    company_id: String,
    user_id: String,
    assignment_id: String,
    scope_key: String,
}

impl AssistantAskSources for StoredAskSources {
    fn sources<'a>(&'a self, path: &'a str) -> AssistantAskSourcesFuture<'a> {
        Box::pin(async move {
            let query = AssistantSourceQuery::new(
                &self.company_id,
                &self.user_id,
                &self.assignment_id,
                &self.scope_key,
                path,
            )
            .map_err(|_| unavailable())?;
            let value = assistant_sources(&query, self.reader.as_ref()).await?;
            Ok(value
                .get("sources")
                .cloned()
                .unwrap_or(Value::Array(vec![])))
        })
    }
}

/// Deployment transport behind the guided-intake snapshot gate. The
/// deterministic simulation double answers in the retained ask shape.
struct AssistantAiGenerator {
    transport: Arc<dyn GuidedIntakeAi>,
    simulation: bool,
}

impl AssistantAiGenerator {
    fn messages(messages: &Value) -> Result<GuidedIntakeAiRequest, BusinessError> {
        let items = messages.as_array().ok_or_else(ai_transport_failed)?;
        let text = |item: &Value| {
            item.get("content")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(ai_transport_failed)
        };
        let system = text(items.first().ok_or_else(ai_transport_failed)?)?;
        let specialization = if items.len() > 2 {
            Some(text(&items[1])?)
        } else {
            None
        };
        let user = text(items.last().ok_or_else(ai_transport_failed)?)?;
        Ok(GuidedIntakeAiRequest {
            system,
            specialization,
            user,
            max_tokens: 3000,
        })
    }
}

impl AssistantAskGenerator for AssistantAiGenerator {
    fn generate<'a>(
        &'a self,
        snapshot: &'a AiProviderSnapshot,
        messages: &'a Value,
    ) -> erpx_agent_server::public::assistant_ask::AssistantAskGenerateFuture<'a> {
        Box::pin(async move {
            if self.simulation {
                return Ok(GeneratedAnswer {
                    result: json!({
                        "answer": "This is a deterministic simulation response. Follow the workflow guide for this page and continue manually.",
                        "sourceIds": [],
                        "followUps": [],
                    }),
                    input_tokens: 0,
                    output_tokens: 0,
                });
            }
            transport_available(snapshot)?;
            let request = Self::messages(messages)?;
            let response = self.transport.generate(request).await?;
            let result: Value =
                serde_json::from_str(&response.content).map_err(|_| ai_transport_failed())?;
            Ok(GeneratedAnswer {
                result,
                input_tokens: response.input_tokens,
                output_tokens: response.output_tokens,
            })
        })
    }
}

impl AssistantViewHttpBackend for AssistantAuthority {
    fn view<'a>(
        &'a self,
        request: erpx_agent_server::public::assistant_view::AssistantViewHttpRequest<'a>,
    ) -> AssistantViewHttpFuture<'a> {
        Box::pin(async move {
            let target = self.target(request.host, request.holding_slug)?;
            let (proof, selection) = parse_selection(&target, request.headers, false, false)?;
            let host = request.host.to_owned();
            let now = SystemAccountClock.now().get();
            let path = request.path.to_owned();
            let mode = match request.mode {
                "workspace" => {
                    erpx_agent_server::public::assistant_view::AssistantViewMode::Workspace
                }
                _ => erpx_agent_server::public::assistant_view::AssistantViewMode::Page,
            };
            let key = format!("assistant-view:{now}");
            let authorizer = target.authorizer.clone();
            let action = hrtb_action::<Value, _>(move |connection, current| {
                let facts = context_facts(current, &target);
                let company_id = target.company.as_str().to_owned();
                let request = erpx_agent_server::public::assistant_view::AssistantViewRequest {
                    path: path.clone(),
                    mode,
                };
                let key = key.clone();
                Box::pin(async move {
                    let facts = facts.map_err(PgTransactionError::Business)?;
                    let context = AssistantViewContext {
                        company_id,
                        user_id: facts.user_id,
                        assignment_id: facts.assignment_id,
                        scope_key: facts.scope_key,
                        cross_context: facts.cross_context,
                    };
                    let mut ports = PgAssistantView::new(connection, context, now);
                    assistant_view(&request, &key, &mut ports)
                        .await
                        .map_err(PgTransactionError::Business)
                })
            });
            authorizer
                .execute_with_sources_deferred(
                    &host,
                    proof,
                    move || Ok(selection),
                    access(),
                    Sources,
                    action,
                )
                .await
                .map_err(into_business)
        })
    }
}

impl AssistantAskHttpBackend for AssistantAuthority {
    fn ask<'a>(&'a self, request: AssistantAskHttpRequest<'a>) -> AssistantAskHttpFuture<'a> {
        Box::pin(async move {
            let target = self.target(request.host, request.holding_slug)?;
            let (proof, selection) = parse_selection(&target, request.headers, true, true)?;
            let host = request.host.to_owned();
            let slug = request.holding_slug.to_owned();
            let now = SystemAccountClock.now().get();
            let ask = request.ask.clone();
            let key = request.key.to_owned();
            let authorizer = target.authorizer.clone();
            let action = hrtb_action::<Value, _>(move |connection, current| {
                let facts = context_facts(current, &target);
                let company_id = target.company.as_str().to_owned();
                let pool = target.pool.clone();
                let production = target.production;
                let simulation = target.simulation;
                let ask = ask.clone();
                let key = key.clone();
                let slug = slug.clone();
                Box::pin(async move {
                    let facts = facts.map_err(PgTransactionError::Business)?;
                    let sources: Arc<dyn AssistantAskSources> = Arc::new(StoredAskSources {
                        reader: Arc::new(PgAssistantSourcesRead::new(pool)),
                        company_id: company_id.clone(),
                        user_id: facts.user_id.clone(),
                        assignment_id: facts.assignment_id.clone(),
                        scope_key: facts.scope_key.clone(),
                    });
                    let generator: Arc<dyn AssistantAskGenerator> =
                        Arc::new(AssistantAiGenerator {
                            transport: crate::guided_intake::transport(),
                            simulation,
                        });
                    let env = AiProviderEnv {
                        production,
                        deployment_base_url: std::env::var("AI_BASE_URL").ok(),
                        deployment_model: std::env::var("AI_MODEL").ok(),
                        deployment_api_key: std::env::var("AI_API_KEY").ok(),
                        simulation_enabled: simulation,
                    };
                    let context = PgAssistantAskContext {
                        ask: AssistantAskContext {
                            company_id,
                            user_id: facts.user_id,
                            assignment_id: facts.assignment_id,
                            scope_key: facts.scope_key.clone(),
                            cross_context: facts.cross_context,
                        },
                        branch_id: facts.branch_id.clone(),
                        department_id: facts.department_id.clone(),
                    };
                    let mut ports = PgAssistantAsk::new(
                        connection, context, env, slug, sources, generator, now,
                    );
                    ask_assistant(&ask, &key, &mut ports)
                        .await
                        .map_err(PgTransactionError::Business)
                })
            });
            authorizer
                .execute_with_sources_deferred(
                    &host,
                    proof,
                    move || Ok(selection),
                    access(),
                    Sources,
                    action,
                )
                .await
                .map_err(into_business)
        })
    }
}

/// Build the authority for registered Holdings with a Company scope and
/// merge the exact GET/POST routers. No registered Holding leaves the
/// router unchanged so the retained route keeps serving.
#[cfg(feature = "private-field-api")]
pub fn mount(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    if pools.len() != config.holdings.len() + 1 {
        return Err(ERROR);
    }
    let simulation = std::env::var("NODE_ENV").as_deref() == Ok("development")
        && std::env::var("ERPX_ENVIRONMENT").as_deref() == Ok("local")
        && std::env::var("ERPX_AI_ADAPTER").as_deref() == Ok("deterministic-v1")
        && std::env::var("ERPX_BROWSER_SIMULATION").is_ok();
    let production = std::env::var("NODE_ENV").as_deref() == Ok("production");
    let policy = config.account_policy();
    let mut targets = Vec::new();
    for (index, holding) in config.holdings.iter().enumerate() {
        let Some(company) = config.holding_company(&holding.registration.holding_id) else {
            continue;
        };
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                pools[0].clone(),
                pools[index + 1].clone(),
                holding.registration.holding_id.clone(),
                (*policy).clone(),
                Arc::new(SystemAccountClock),
                config.configured_holdings(),
            )
            .map_err(|_| ERROR)?,
        );
        targets.push((
            (holding.host.clone(), holding.registration.slug.clone()),
            authorizer,
            policy.clone(),
            holding.registration.holding_id.clone(),
            CompanyId::new(company).map_err(|_| ERROR)?,
            format!("https://{}", holding.host),
            pools[index + 1].clone(),
            production,
            simulation && holding.registration.slug == THAI_HOTEL_SIMULATION_SLUG,
        ));
    }
    if targets.is_empty() {
        return Ok(router);
    }
    let full_coverage = targets.len() == config.holdings.len();
    let authority = AssistantAuthority::new(targets);
    if full_coverage {
        // Exact full coverage: hand the already-assembled view targets to
        // `media_r3` (mounted later in `native_lane_mounts`, after this
        // mount) and mount only the ask POST here, so the assistant GET is
        // registered exactly once. Partial coverage (a Holding without a
        // Company scope) keeps the GET+POST routers below, because
        // `media_r3::mount` requires exact coverage of every Holding.
        crate::media_r3::register_assistant_targets(authority.view_targets())?;
        let routers =
            assistant_ask_router_for_holdings(authority.ask_targets()).map_err(|_| ERROR)?;
        Ok(router.merge(routers))
    } else {
        let routers = authority.routers().map_err(|_| ERROR)?;
        Ok(router.merge(routers))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_agent_server::public::assistant_view::AssistantViewHttpRequest;
    use std::collections::BTreeSet;

    struct NoopView;
    impl AssistantViewHttpBackend for NoopView {
        fn view<'a>(&'a self, _: AssistantViewHttpRequest<'a>) -> AssistantViewHttpFuture<'a> {
            Box::pin(async { Ok(json!({})) })
        }
    }

    struct NoopAsk;
    impl AssistantAskHttpBackend for NoopAsk {
        fn ask<'a>(&'a self, _: AssistantAskHttpRequest<'a>) -> AssistantAskHttpFuture<'a> {
            Box::pin(async { Ok(json!({"id": "x"})) })
        }
    }

    #[test]
    fn get_and_post_routers_merge_on_the_exact_path() {
        let view = assistant_get_router_for_holdings(vec![AssistantViewHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            holding_id: "holding-1".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(NoopView),
        }])
        .unwrap();
        let ask = assistant_ask_router_for_holdings(vec![AssistantAskHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            holding_id: "holding-1".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(NoopAsk),
        }])
        .unwrap();
        let _merged = view.merge(ask);
    }

    #[test]
    fn simulation_answer_validates() {
        let generator = AssistantAiGenerator {
            transport: crate::guided_intake::transport(),
            simulation: true,
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let snapshot = AiProviderSnapshot {
            company_id: "company".into(),
            connection_id: None,
            revision: 1,
            settings_version: 1,
            model: "simulation".into(),
            kind: erpx_agent_server::public::guided_intake_ports::AiProviderKind::Text,
            deployment_digest: Some("digest".into()),
            funding_source: erpx_agent_server::public::guided_intake_ports::AiProviderFunding::Unknown,
        };
        let generated = runtime
            .block_on(generator.generate(&snapshot, &json!([{"role": "user", "content": "{}"}])))
            .unwrap();
        let known: BTreeSet<String> = BTreeSet::new();
        assert!(
            erpx_agent_server::public::assistant_ask::validate_answer(&generated.result, &known,)
                .is_ok()
        );
        assert_eq!(
            AssistantAiGenerator::messages(&json!([
                {"role": "system", "content": "sys"},
                {"role": "user", "content": "usr"},
            ]))
            .unwrap()
            .user,
            "usr"
        );
    }
}
