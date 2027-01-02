//! Private HTTP ingress for the native generic stock-count save command.
use crate::http_scope::{BusinessScopeSlugs, selected_company_target};
use crate::inventory_count_commands::{CountSeedInput, InventoryCountCommand};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::SeededWorkActor,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, UserId,
};
use erpx_workflow_server::public::commands::CommandJson;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone)]
pub struct InventoryCountHttpTarget<C> {
    pub host: String,
    pub holding_slug: String,
    pub command: Arc<InventoryCountCommand<C>>,
}

#[derive(Clone)]
struct InventoryCountHttpState<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: BTreeMap<(String, String, String), Arc<InventoryCountCommand<C>>>,
}

pub fn inventory_count_http_router<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<InventoryCountHttpTarget<C>>,
) -> Result<Router, BusinessError> {
    router_with_seed(policy, scopes, targets, true)
}

pub fn inventory_count_http_router_without_seed<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<InventoryCountHttpTarget<C>>,
) -> Result<Router, BusinessError> {
    router_with_seed(policy, scopes, targets, false)
}

fn router_with_seed<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<InventoryCountHttpTarget<C>>,
    seed: bool,
) -> Result<Router, BusinessError> {
    policy.validate()?;
    let mut registered = BTreeMap::new();
    for target in targets {
        let key = (
            target.host.clone(),
            target.holding_slug.clone(),
            target.command.company.as_str().to_owned(),
        );
        if registered.insert(key, target.command).is_some() {
            return Err(BusinessError::invalid(
                "INVENTORY_COUNT_HTTP_CONFIGURATION_INVALID",
                "Configure distinct Inventory Holding targets.",
            ));
        }
    }
    if registered.is_empty() {
        return Err(BusinessError::invalid(
            "INVENTORY_COUNT_HTTP_CONFIGURATION_INVALID",
            "Configure at least one Inventory Holding target.",
        ));
    }
    let mut router = Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/stock-counts",
            post(create_count::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/stock-counts/{id}",
            post(update_count::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/stock-counts/{id}/{action}",
            post(transition_count::<C>),
        );
    if seed {
        router = router.route(
            "/api/v1/holdings/{holding_slug}/stock-counts/initial-physical",
            post(seed_count::<C>),
        );
    }
    Ok(router.with_state(Arc::new(InventoryCountHttpState {
        policy,
        scopes,
        targets: registered,
    })))
}

struct RequestFacts {
    key: CommandKey,
    wire: CommandJson,
    value: Value,
}

fn request_facts(headers: &HeaderMap, body: &Bytes) -> Result<RequestFacts, BusinessError> {
    let key = unique_request_header(headers, "idempotency-key")?.ok_or_else(|| {
        BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
    })?;
    if key.is_empty() || key.len() > 256 {
        return Err(BusinessError::invalid(
            "COMMAND_KEY_REQUIRED",
            "Idempotency-Key is required.",
        ));
    }
    let text = std::str::from_utf8(body)
        .map_err(|_| BusinessError::invalid("INVALID_JSON", "Provide a valid Count body."))?;
    let wire = CommandJson::parse(text)?;
    let value = serde_json::from_str(text)
        .map_err(|_| BusinessError::invalid("INVALID_JSON", "Provide a valid Count body."))?;
    Ok(RequestFacts {
        key: CommandKey::new(key)?,
        wire,
        value,
    })
}

async fn create_count<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<InventoryCountHttpState<C>>>,
    Path(holding_slug): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    run(state, holding_slug, None, headers, body, true).await
}

async fn update_count<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<InventoryCountHttpState<C>>>,
    Path((holding_slug, id)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    // N260 P1 defense in depth: the static seed segment owns this path
    // (see `seed_count`); never parse a seed envelope as a revision.
    if id == "initial-physical" {
        return business_error(not_found());
    }
    run(state, holding_slug, Some(id), headers, body, false).await
}

async fn seed_count<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<InventoryCountHttpState<C>>>,
    Path(holding_slug): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    run_seed(state, holding_slug, headers, body).await
}

/// Fail-closed seed ingress (N260 P1). Capture plus chaining into the
/// generic create remain composition work behind
/// `native_initial_physical_reads` (its seed handler returns proof
/// only), so until that backend is bound here this route keeps the
/// retained target/Origin/auth/key/JSON gates and the seed-envelope
/// shape, then reports unavailable instead of reaching `update_count`.
async fn run_seed<C: Clock + Send + Sync + 'static>(
    state: Arc<InventoryCountHttpState<C>>,
    holding_slug: String,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let result = async {
        let host = headers
            .get("host")
            .and_then(|value| value.to_str().ok())
            .ok_or_else(not_found)?;
        let _target = selected_company_target(&state.targets, host, &holding_slug, &headers)?;
        if let Some(origin) = unique_request_header(&headers, "origin")?
            && origin != format!("https://{host}")
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let _inbound = parse_inbound_account_request(&state.policy, &headers)?;
        state.scopes.slugs(&headers)?;
        let facts = request_facts(&headers, &body)?;
        let envelope_ok = facts.value.get("expectedVersion").and_then(Value::as_i64) == Some(0)
            && facts
                .value
                .get("contextKey")
                .and_then(Value::as_str)
                .is_some_and(|text| {
                    text.len() == 64
                        && text
                            .bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                })
            && facts.value.get("input").is_some_and(Value::is_object);
        if !envelope_ok {
            return Err(BusinessError::invalid(
                "VALIDATION_FAILED",
                "Invalid input.",
            ));
        }
        Err::<Response, BusinessError>(BusinessError::new(
            FailureKind::Unavailable,
            "INVENTORY_INITIAL_PHYSICAL_UNAVAILABLE",
            "The native initial physical stock count is unavailable.",
        ))
    }
    .await;
    match result {
        Ok(response) => response.into_response(),
        Err(error) => business_error(error),
    }
}

async fn transition_count<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<InventoryCountHttpState<C>>>,
    Path((holding_slug, id, action)): Path<(String, String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if id == "initial-physical" {
        return business_error(not_found());
    }
    run_transition(state, holding_slug, id, action, headers, body).await
}

fn seeded_actor<C: Clock + Send + Sync + 'static>(
    state: &InventoryCountHttpState<C>,
    headers: &HeaderMap,
) -> Result<SeededWorkActor, BusinessError> {
    let user = unique_request_header(headers, "x-erpx-context-user")?.ok_or_else(|| {
        BusinessError::new(
            FailureKind::Forbidden,
            "WORK_ROLE_UNAVAILABLE",
            "Your selected role is no longer valid. Select another role or contact your administrator.",
        )
    })?;
    let assignment =
        unique_request_header(headers, "x-erpx-context-assignment")?.ok_or_else(|| {
            BusinessError::new(
                FailureKind::Forbidden,
                "WORK_ROLE_UNAVAILABLE",
                "Your selected role is no longer valid. Select another role or contact your administrator.",
            )
        })?;
    let company = unique_request_header(headers, "x-erpx-context-company")?.ok_or_else(|| {
        BusinessError::new(
            FailureKind::Conflict,
            "WORK_COMPANY_REQUIRED",
            "Select the Company before reading this Holding workspace.",
        )
    })?;
    let (branch_slug, department_slug) = state.scopes.slugs(headers)?.clone();
    Ok(SeededWorkActor {
        user_id: UserId::new(user)?,
        assignment_id: AssignmentId::new(assignment)?,
        company_id: CompanyId::new(company)?,
        branch_slug,
        department_slug,
    })
}

fn actor_inputs<C: Clock + Send + Sync + 'static>(
    state: &InventoryCountHttpState<C>,
    target: &InventoryCountCommand<C>,
    headers: &HeaderMap,
) -> Result<
    (
        Option<DeviceProof>,
        Option<SeededWorkActor>,
        Option<CapturedHoldingMutation>,
    ),
    BusinessError,
> {
    if target.seeded_actor {
        return Ok((None, Some(seeded_actor(state, headers)?), None));
    }
    let inbound = parse_inbound_account_request(&state.policy, headers)?;
    let (branch, department) = state.scopes.slugs(headers)?.clone();
    let captured = CapturedHoldingMutation::capture(headers, branch, department);
    Ok((Some(inbound.into_proof()), None, Some(captured)))
}

async fn run_transition<C: Clock + Send + Sync + 'static>(
    state: Arc<InventoryCountHttpState<C>>,
    holding_slug: String,
    id: String,
    action: String,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let result = async {
        let action = match action.as_str() {
            "submit" => {
                erpx_inventory_server::public::service_initial_physical_count::CountAction::Submit
            }
            "approve" => {
                erpx_inventory_server::public::service_initial_physical_count::CountAction::Approve
            }
            "post" => {
                erpx_inventory_server::public::service_initial_physical_count::CountAction::Post
            }
            "reject" => {
                erpx_inventory_server::public::service_initial_physical_count::CountAction::Reject
            }
            "cancel" => {
                erpx_inventory_server::public::service_initial_physical_count::CountAction::Cancel
            }
            _ => return Err(not_found()),
        };
        let host = headers
            .get("host")
            .and_then(|value| value.to_str().ok())
            .ok_or_else(not_found)?;
        let target = selected_company_target(&state.targets, host, &holding_slug, &headers)?;
        if let Some(origin) = unique_request_header(&headers, "origin")?
            && origin != format!("https://{host}")
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let (proof, seeded, captured) = actor_inputs(&state, target, &headers)?;
        let facts = request_facts(&headers, &body)?;
        let outcome = target
            .transition(
                host,
                proof,
                seeded,
                move || match captured {
                    Some(captured) => captured.resolve(),
                    None => Err(BusinessError::new(
                        FailureKind::Conflict,
                        "WORK_CONTEXT_CHANGED",
                        "Your work role changed. Reload and review before submitting.",
                    )),
                },
                id,
                action,
                facts.value,
                facts.wire,
                facts.key,
            )
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => BusinessError::new(
                    FailureKind::Unavailable,
                    "INVENTORY_COUNT_UNAVAILABLE",
                    "The stock Count command is unavailable.",
                ),
            })?;
        let data: Value = serde_json::from_str(outcome.as_str()).map_err(|_| {
            BusinessError::new(
                FailureKind::Unavailable,
                "INVENTORY_COUNT_UNAVAILABLE",
                "The stock Count command is unavailable.",
            )
        })?;
        Ok::<_, BusinessError>(Json(json!({"data": data})).into_response())
    }
    .await;
    match result {
        Ok(response) => response.into_response(),
        Err(error) => business_error(error),
    }
}

async fn run<C: Clock + Send + Sync + 'static>(
    state: Arc<InventoryCountHttpState<C>>,
    holding_slug: String,
    id: Option<String>,
    headers: HeaderMap,
    body: Bytes,
    created: bool,
) -> Response {
    let result = async {
        let host = headers
            .get("host")
            .and_then(|value| value.to_str().ok())
            .ok_or_else(not_found)?;
        let target = selected_company_target(&state.targets, host, &holding_slug, &headers)?;
        if let Some(origin) = unique_request_header(&headers, "origin")?
            && origin != format!("https://{host}")
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let (proof, seeded, captured) = actor_inputs(&state, target, &headers)?;
        let facts = request_facts(&headers, &body)?;
        let seed = match facts.value.get("seed") {
            None => None,
            Some(value) => Some(
                serde_json::from_value::<CountSeedInput>(value.clone()).map_err(|_| {
                    BusinessError::invalid(
                        "COUNT_SEED_PROOF_INVALID",
                        "Use a current first-Count source.",
                    )
                })?,
            ),
        };
        let outcome = target
            .save(
                host,
                proof,
                seeded,
                move || match captured {
                    Some(captured) => captured.resolve(),
                    None => Err(BusinessError::new(
                        FailureKind::Conflict,
                        "WORK_CONTEXT_CHANGED",
                        "Your work role changed. Reload and review before submitting.",
                    )),
                },
                id,
                facts.value,
                seed,
                facts.wire,
                facts.key,
            )
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => BusinessError::new(
                    FailureKind::Unavailable,
                    "INVENTORY_COUNT_UNAVAILABLE",
                    "The stock Count command is unavailable.",
                ),
            })?;
        let data: Value = serde_json::from_str(outcome.as_str()).map_err(|_| {
            BusinessError::new(
                FailureKind::Unavailable,
                "INVENTORY_COUNT_UNAVAILABLE",
                "The stock Count command is unavailable.",
            )
        })?;
        let mut response = Json(json!({"data": data})).into_response();
        if created {
            *response.status_mut() = StatusCode::CREATED;
        }
        Ok::<_, BusinessError>(response)
    }
    .await;
    match result {
        Ok(response) => response.into_response(),
        Err(error) => business_error(error),
    }
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn business_error(error: BusinessError) -> Response {
    let status = match error.kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    (
        status,
        Json(json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response()
}
