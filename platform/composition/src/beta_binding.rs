//! DRAFT (r22w05, not landed): complete production composition
//! binding for manage-erpx beta HTTP (W2) and uploads (W1).
//! Supersedes `.scratch/dev/lanes/r18w07/beta_http_binding.rs` +
//! `beta_uploads_binding.rs`: all owner prerequisites now exist in
//! `modules/manage-erpx/server` (`public::beta_http_backend` exports
//! `PgBetaHttpBackend` plus the owner-local `PgBetaAudience`,
//! `PgBetaTaskList`, `PgBetaSuggestions`, `PgBetaAgentRetry`;
//! `public::beta_uploads` exports `BetaUploadsCommand`/`Request`;
//! `public::beta_uploads_backend` exports the uploads backend).
//!
//! Paste target: `platform/composition/src/beta_binding.rs` (new
//! file, `pub mod beta_binding;` in `lib.rs`), mounted in
//! `private_development_api.rs` beside the collaboration targets.
//!
//! Duplicate `GET /beta/home` route: both routers register it.
//! Recommended resolution (Option A): collaboration `beta_router`
//! stays sole owner of `beta/home` (already mounted with
//! `PgBetaBackend`); mount the manage-erpx router WITHOUT its home
//! route. That needs one small owner-side split in manage-erpx
//! (`beta_http_router` variant excluding home, or a target flag) —
//! not in this draft. Option B (manage router sole owner via
//! `with_home_port` below, collaboration drops its home route)
//! touches the collaboration router; pick one before mounting.
//! Until then `with_home_port` stays out of the assembly.
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use erpx_collaboration_server::public::native_lane_15::{BetaFactsQuery, PgBetaFactsQuery};
use erpx_manage_erpx_server::public::beta_http::BetaHttpTarget;
use erpx_manage_erpx_server::public::beta_http_backend::{
    BetaHttpActor, BetaHttpPortFuture, BetaPostDraftsPort, BetaStaffPeoplePort, PgBetaAgentRetry,
    PgBetaAudience, PgBetaHttpBackend, PgBetaSuggestions, PgBetaTaskList,
};
use erpx_operations_server::public::native_people_core_ports::PgPeopleCorePorts;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, HeaderValue};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_records_server::public::record_search::{SearchQuery, SearchResponse};
use erpx_records_server::public::record_search_http::RecordSearchBackend;
use serde_json::Value;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MANAGE_ERPX_BETA_HTTP_UNAVAILABLE",
        "The native Manage ERPX beta service is unavailable.",
    )
}

/// Operations `staffPeople(companyId)` via its registry statement.
pub struct OperationsStaffPeoplePort {
    owner: Arc<PgPeopleCorePorts>,
}
impl OperationsStaffPeoplePort {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            owner: Arc::new(PgPeopleCorePorts::new(pool)),
        }
    }
}
impl BetaStaffPeoplePort for OperationsStaffPeoplePort {
    fn staff_people<'a>(&'a self, company: &'a str) -> BetaHttpPortFuture<'a, Vec<Value>> {
        Box::pin(async move { self.owner.staff_people(company, now_ms()).await })
    }
}

/// Collaboration `postDrafts`: lane-15 owner read, argument order
/// flips at this seam (company first).
pub struct CollaborationPostDraftsPort {
    owner: PgBetaFactsQuery,
}
impl CollaborationPostDraftsPort {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            owner: PgBetaFactsQuery::new(pool),
        }
    }
}
impl BetaPostDraftsPort for CollaborationPostDraftsPort {
    fn post_drafts<'a>(&'a self, actor: &'a BetaHttpActor) -> BetaHttpPortFuture<'a, Value> {
        Box::pin(async move {
            let drafts = self
                .owner
                .post_drafts(&actor.company_id, &actor.user_id)
                .await?;
            serde_json::to_value(&drafts).map_err(|_| unavailable())
        })
    }
}

/// Records reference search for the suggestions records branch:
/// synthesizes the gateway context headers the records backend
/// expects from `BetaHttpActor` plus the forwarded cookie, then
/// returns the raw hits (owner shapes kind filter/cap/labels).
pub struct RecordsSearchPort {
    backend: Arc<dyn RecordSearchBackend>,
    host: String,
    holding_slug: String,
}
impl RecordsSearchPort {
    pub fn new(backend: Arc<dyn RecordSearchBackend>, host: String, holding_slug: String) -> Self {
        Self {
            backend,
            host,
            holding_slug,
        }
    }
}
impl erpx_manage_erpx_server::public::beta_http_backend::BetaRecordSearchPort
    for RecordsSearchPort
{
    fn search_records<'a>(
        &'a self,
        actor: &'a BetaHttpActor,
        query: &'a str,
        cookie: Option<&'a str>,
    ) -> BetaHttpPortFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let mut headers = HeaderMap::new();
            let mut put = |name: &'static str, value: &str| {
                if let (Ok(name), Ok(value)) =
                    (name.parse::<HeaderName>(), HeaderValue::from_str(value))
                {
                    headers.insert(name, value);
                }
            };
            put("x-erpx-context-company", &actor.company_id);
            put("x-erpx-context-user", &actor.user_id);
            if let Some(v) = &actor.assignment_id {
                put("x-erpx-context-assignment", v);
            }
            if let Some(v) = cookie {
                put("cookie", v);
            }
            let query = SearchQuery::new(query).map_err(|_| unavailable())?;
            let response: SearchResponse =
                self.backend.search(&self.host, &headers, &query).await?;
            Ok(response.hits)
        })
    }
}

/// Full W2 assembly: every sub-port bound. `origin` is the exact
/// public origin for the Holding host (composition-pinned, as in
/// the r18w07 draft wart — caller fills `https://{host}`).
pub fn beta_http_target(
    host: String,
    holding_slug: String,
    pool: DatabasePool,
    control_pool: DatabasePool,
    record_search: Arc<dyn RecordSearchBackend>,
) -> BetaHttpTarget {
    let suggestions = PgBetaSuggestions::new(pool.clone())
        .with_control_pool(control_pool)
        .with_records_port(Arc::new(RecordsSearchPort::new(
            record_search,
            host.clone(),
            holding_slug.clone(),
        )));
    let backend = Arc::new(
        PgBetaHttpBackend::with_meta_ports(
            pool.clone(),
            Arc::new(PgBetaAudience::new(pool.clone())),
            Arc::new(OperationsStaffPeoplePort::new(pool.clone())),
            Arc::new(CollaborationPostDraftsPort::new(pool.clone())),
            Arc::new(PgBetaTaskList::new(pool.clone())),
        )
        .with_suggestions_port(Arc::new(suggestions))
        .with_agent_reply_port(Arc::new(PgBetaAgentRetry::new(pool))),
        // Option B only: .with_home_port(home_adapter) — see header.
    );
    BetaHttpTarget {
        host: host.clone(),
        holding_slug,
        origin: format!("https://{host}"),
        backend,
    }
}

// ---------------------------------------------------------------------
// W1 uploads (carried from r18w07 beta_uploads_binding.rs, now
// unblocked: the manage-erpx public exports it needs have landed).
use erpx_collaboration_server::public::social_http::{
    SocialHttpBackend, SocialHttpCommandRequest, decode_social_command,
};
use erpx_manage_erpx_server::public::beta_uploads::{BetaUploadsRequest, BetaUploadsTarget};
use erpx_manage_erpx_server::public::beta_uploads_backend::{
    BetaCommentUploadCancelPort, BetaCommentUploadCreatePort, BetaEditUploadCancelPort,
    BetaEditUploadCreatePort, PgBetaUploadsBackend,
};
use erpx_platform_shared_server::public::CommandKey;
use serde_json::json;

fn social_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_SOCIAL_UNAVAILABLE",
        "The native Social upload service is unavailable.",
    )
}

/// All four upload ports over the per-Holding social backend
/// composition already builds for the `/feed` targets.
pub struct SocialUploadPorts {
    backend: Arc<dyn SocialHttpBackend>,
}
impl SocialUploadPorts {
    pub fn new(backend: Arc<dyn SocialHttpBackend>) -> Self {
        Self { backend }
    }
    async fn run(
        &self,
        request: &BetaUploadsRequest<'_>,
        operation: &str,
        path_id: &str,
        raw: Value,
    ) -> Result<Value, BusinessError> {
        let decoded = decode_social_command(operation, Some(path_id), None, &raw)?;
        let key = CommandKey::new(request.key).map_err(|_| social_unavailable())?;
        let receipt = self
            .backend
            .command(SocialHttpCommandRequest {
                host: request.host,
                holding_slug: request.holding_slug,
                headers: request.headers,
                change: decoded.change,
                input: decoded.input,
                ordered_input: None,
                key,
            })
            .await?;
        serde_json::to_value(&receipt).map_err(|_| social_unavailable())
    }
}
impl BetaCommentUploadCreatePort for SocialUploadPorts {
    fn comment_upload_create<'a>(
        &'a self,
        request: &'a BetaUploadsRequest<'a>,
        _actor: &'a BetaHttpActor,
        post_id: &'a str,
    ) -> erpx_manage_erpx_server::public::beta_uploads_backend::BetaUploadsPortFuture<'a, Value>
    {
        Box::pin(async move {
            self.run(request, "social.comment.upload.create", post_id, json!({}))
                .await
        })
    }
}
impl BetaCommentUploadCancelPort for SocialUploadPorts {
    fn comment_upload_cancel<'a>(
        &'a self,
        request: &'a BetaUploadsRequest<'a>,
        _actor: &'a BetaHttpActor,
        draft_id: &'a str,
    ) -> erpx_manage_erpx_server::public::beta_uploads_backend::BetaUploadsPortFuture<'a, Value>
    {
        Box::pin(async move {
            self.run(request, "social.comment.upload.cancel", draft_id, json!({}))
                .await
        })
    }
}
impl BetaEditUploadCreatePort for SocialUploadPorts {
    fn edit_upload_create<'a>(
        &'a self,
        request: &'a BetaUploadsRequest<'a>,
        _actor: &'a BetaHttpActor,
        post_id: &'a str,
        expected_version: i64,
    ) -> erpx_manage_erpx_server::public::beta_uploads_backend::BetaUploadsPortFuture<'a, Value>
    {
        Box::pin(async move {
            self.run(
                request,
                "social.post.edit-upload.create",
                post_id,
                json!({"expectedVersion": expected_version}),
            )
            .await
        })
    }
}
impl BetaEditUploadCancelPort for SocialUploadPorts {
    fn edit_upload_cancel<'a>(
        &'a self,
        request: &'a BetaUploadsRequest<'a>,
        _actor: &'a BetaHttpActor,
        draft_id: &'a str,
    ) -> erpx_manage_erpx_server::public::beta_uploads_backend::BetaUploadsPortFuture<'a, Value>
    {
        Box::pin(async move {
            self.run(
                request,
                "social.post.edit-upload.cancel",
                draft_id,
                json!({}),
            )
            .await
        })
    }
}

/// Per-Holding uploads target (r18w07 shape, now compilable against
/// the landed public exports).
pub fn beta_uploads_target(
    host: String,
    holding_slug: String,
    holding_id: String,
    social_backend: Arc<dyn SocialHttpBackend>,
) -> BetaUploadsTarget {
    let ports = Arc::new(SocialUploadPorts::new(social_backend));
    let backend: Arc<dyn erpx_manage_erpx_server::public::beta_uploads::BetaUploadsBackend> =
        Arc::new(
            PgBetaUploadsBackend::new()
                .with_comment_create_port(ports.clone())
                .with_comment_cancel_port(ports.clone())
                .with_edit_create_port(ports.clone())
                .with_edit_cancel_port(ports),
        );
    BetaUploadsTarget {
        host,
        holding_slug,
        holding_id,
        backend: Some(backend),
    }
}
