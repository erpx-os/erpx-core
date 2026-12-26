//! Native HTTP ingress for Messaging conversations, teams, channels and
//! attachment binding.
//!
//! Transport facts only: exact registered Holding host/slug, browser origin,
//! one idempotency key, bounded JSON and error mapping. Session resolution,
//! current Company membership, team ownership, Files access and the serializable
//! owner unit belong to the composition backend, which must implement
//! [`MessagingHttpBackend`]. The router never mints an actor, Company or
//! permission, and attachment routes fail closed when no Files port is supplied.
use crate::adapters::http_ingress::{
    bounded, command_key, error_response, json_body, unique_header, valid_origin,
};
use crate::adapters::messaging_http_wire::{
    DecodedMessagingCommand, decode_room_command, decode_team_command,
};
use crate::adapters::messaging_native::RoomView;
use crate::adapters::messaging_teams::ChannelView;
use crate::domain::messaging_native::{Change, HistoryCursor, Receipt as RoomReceipt};
use crate::domain::messaging_people::Person;
use crate::domain::messaging_teams::{Receipt as TeamReceipt, TeamSnapshot};
use erpx_commercial_server::public::capability_decision::PurchasedAccess;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, Path, Query, Request, Response, Router, State,
    body::{Body, to_bytes},
    header,
    routing::{get, post, put},
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const DEFAULT_PAGE: usize = 50;
const PREVIEW_VARIANT: &str = "preview";
/// Retained TypeScript intake bound for one message file.
const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;
const UPLOAD_MEDIA_TYPES: [&str; 7] = [
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/heic",
    "image/heif",
    "application/pdf",
    "text/csv",
];

pub type MessagingHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagingOverviewData {
    pub teams: Vec<TeamSnapshot>,
    pub rooms: Vec<RoomView>,
    /// Commercial paywall observation, mirroring the retained TypeScript
    /// overview `purchase` field. `None` when package enforcement is disabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purchase: Option<PurchasedAccess>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagingHistoryData {
    pub room: RoomView,
    pub messages: Vec<serde_json::Value>,
    #[serde(rename = "hasMore")]
    pub has_more: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagingMembersData {
    pub id: String,
    pub is_team: bool,
    /// Account-name objects `{id,name,email}` resolved from the Control database.
    pub members: Vec<serde_json::Value>,
    /// Retained room/team detail row the members editor consumes.
    pub detail: serde_json::Value,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagingChannelsData {
    pub team: TeamSnapshot,
    pub channels: Vec<ChannelView>,
}

#[derive(Clone)]
pub enum MessagingReadKind {
    Overview,
    History {
        room_id: String,
        before: Option<HistoryCursor>,
        after: Option<HistoryCursor>,
        limit: usize,
    },
    Members {
        id: String,
        is_team: bool,
    },
    TeamChannels {
        team_id: String,
    },
}

pub struct MessagingHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: MessagingReadKind,
}

/// One bounded people-picker read. The caller supplies only a search string
/// and an optional team; the Company and clock come from the bound Holding.
pub struct MessagingPeopleRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub search: Option<&'a str>,
    pub team_id: Option<&'a str>,
}

#[derive(Clone)]
pub enum MessagingHttpCommand {
    Room(Change),
    Team(crate::domain::messaging_teams::Change),
}

pub struct MessagingHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: MessagingHttpCommand,
    pub input: Value,
    pub key: CommandKey,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "resource", rename_all = "camelCase")]
pub enum MessagingHttpReceipt {
    Room {
        #[serde(flatten)]
        receipt: RoomReceipt,
    },
    Team {
        #[serde(flatten)]
        receipt: TeamReceipt,
    },
}

pub enum MessagingHttpReadReply {
    Overview(Box<MessagingOverviewData>),
    History(Box<MessagingHistoryData>),
    Members(Box<MessagingMembersData>),
    Channels(Box<MessagingChannelsData>),
}

#[derive(Clone, Debug, Serialize)]
pub struct MessagingFileBinding {
    pub id: String,
    pub version: i64,
    pub status: &'static str,
}

#[derive(Clone, Debug)]
pub struct MessagingFileContent {
    pub media_type: String,
    pub filename: String,
    pub body: Vec<u8>,
}

pub struct MessagingFilesBindRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub room_id: &'a str,
    pub attachment_set_ids: &'a [String],
    pub message_id: Option<&'a str>,
}

pub struct MessagingFilesContentRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub file_id: &'a str,
    pub variant: &'a str,
}

/// One PUT file upload. The backend owns session, Company, conversation
/// guard, purchase admission, replay/commit and the serializable owner unit;
/// the Files port owns set/reserve/byte storage/scan/source facts. The
/// router transports only bounded metadata and bytes.
pub struct MessagingFileUploadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub room_id: &'a str,
    pub file_id: &'a str,
    pub name: &'a str,
    pub media_type: &'a str,
    pub body: &'a [u8],
}

pub struct MessagingFilesUploadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub room_id: &'a str,
    pub file_id: &'a str,
    pub name: &'a str,
    pub media_type: &'a str,
    pub body: &'a [u8],
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagingFileUploadReceipt {
    pub id: String,
    pub attachment_set_id: String,
    pub attachment_link_id: String,
    pub source_id: String,
    pub state: String,
}

/// Unsent-file discard command. The backend owns the session, Company,
/// conversation guard, purchase admission, Files owner port and one
/// serializable transaction; the router transports only bounded facts.
pub struct MessagingFileDiscardRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub file_id: &'a str,
    pub reason: &'a str,
    pub key: CommandKey,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagingFileDiscardReceipt {
    pub id: String,
    pub state: &'static str,
}

fn upload_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MESSAGING_UPLOAD_PORT_UNAVAILABLE",
        "The native Messaging file upload port is unavailable.",
    )
}

/// Files owner port. Composition implements quarantine/scan/audience checks;
/// the collaboration router only transports the requested binding.
pub trait MessagingFilesPort: Send + Sync {
    fn bind<'a>(
        &'a self,
        request: MessagingFilesBindRequest<'a>,
    ) -> MessagingHttpFuture<'a, MessagingFileBinding>;
    fn content<'a>(
        &'a self,
        request: MessagingFilesContentRequest<'a>,
    ) -> MessagingHttpFuture<'a, MessagingFileContent>;
    /// Store quarantined bytes for one reserved messaging file. The Files
    /// owner has no messaging-room intake yet, so the default fails closed
    /// rather than inventing storage in the collaboration router.
    fn upload<'a>(
        &'a self,
        _request: MessagingFilesUploadRequest<'a>,
    ) -> MessagingHttpFuture<'a, MessagingFileUploadReceipt> {
        Box::pin(async move { Err(upload_unavailable()) })
    }
}

pub enum MessagingAttachmentKind<'a> {
    Bind {
        room_id: &'a str,
        attachment_set_ids: &'a [String],
        message_id: Option<&'a str>,
    },
    Content {
        file_id: &'a str,
        variant: &'a str,
    },
}

pub struct MessagingHttpAttachmentRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    /// Present for binding commands, absent for content reads.
    pub key: Option<CommandKey>,
    pub kind: MessagingAttachmentKind<'a>,
}

pub enum MessagingAttachmentReply {
    Bound(MessagingFileBinding),
    Content(MessagingFileContent),
}

/// Composition-owned session, scope, Files and owner-unit adapter.
pub trait MessagingHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: MessagingHttpReadRequest<'a>,
    ) -> MessagingHttpFuture<'a, MessagingHttpReadReply>;
    fn command<'a>(
        &'a self,
        request: MessagingHttpCommandRequest<'a>,
    ) -> MessagingHttpFuture<'a, MessagingHttpReceipt>;
    fn attachment<'a>(
        &'a self,
        request: MessagingHttpAttachmentRequest<'a>,
        files: &'a dyn MessagingFilesPort,
    ) -> MessagingHttpFuture<'a, MessagingAttachmentReply>;
    fn discard<'a>(
        &'a self,
        request: MessagingFileDiscardRequest<'a>,
    ) -> MessagingHttpFuture<'a, MessagingFileDiscardReceipt>;

    /// PUT file upload. The default fails closed until composition binds the
    /// serializable upload unit and the Files intake port.
    fn upload<'a>(
        &'a self,
        _request: MessagingFileUploadRequest<'a>,
        _files: &'a dyn MessagingFilesPort,
    ) -> MessagingHttpFuture<'a, MessagingFileUploadReceipt> {
        Box::pin(async move { Err(upload_unavailable()) })
    }

    /// Native people picker. The owner SQL reader is bound by composition;
    /// the default fails closed rather than returning an invented rowset.
    fn people<'a>(
        &'a self,
        _request: MessagingPeopleRequest<'a>,
    ) -> MessagingHttpFuture<'a, Vec<Person>> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "MESSAGING_PEOPLE_PORT_UNAVAILABLE",
                "The native Messaging people reader is unavailable.",
            ))
        })
    }
}

#[derive(Clone)]
pub struct MessagingHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn MessagingHttpBackend>,
    /// Absence is the fail-closed state for every attachment route.
    pub files: Option<Arc<dyn MessagingFilesPort>>,
}

pub struct MessagingHttpState {
    targets: BTreeMap<(String, String), MessagingHttpTarget>,
}

impl MessagingHttpState {
    /// Validate exact distinct registered Holding targets.
    pub fn new(targets: Vec<MessagingHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || !valid_origin(&target.host, &target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "MESSAGING_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }
}

/// Bounded selector for the people picker. Both fields are optional; an
/// over-long value is rejected before the owner reader is reached.
#[derive(Deserialize)]
pub struct PeopleQueryParams {
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub team: Option<String>,
}

#[derive(Deserialize)]
pub struct HistoryQuery {
    #[serde(default)]
    pub before: Option<String>,
    #[serde(default)]
    pub after: Option<String>,
    #[serde(default)]
    pub limit: Option<String>,
}

#[derive(Deserialize)]
pub struct FileQuery {
    #[serde(default)]
    pub variant: Option<String>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn files_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILES_PORT_UNAVAILABLE",
        "Attachment access is unavailable.",
    )
}

pub fn messaging_router(targets: Vec<MessagingHttpTarget>) -> Result<Router, BusinessError> {
    let state = MessagingHttpState::new(targets)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/messaging",
            get(read_overview),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/messaging/people",
            get(read_people),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/messaging/rooms",
            post(create_room),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/messaging/rooms/{room_id}/messages",
            get(read_history).post(send_message),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/messaging/rooms/{room_id}/read",
            post(mark_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/messaging/rooms/{room_id}",
            post(manage_room),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/messaging/rooms/{room_id}/members",
            get(read_room_members),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/messaging/rooms/{room_id}/attachments",
            post(bind_attachment),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/messaging/rooms/{room_id}/files/{file_id}",
            put(upload_file),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/messaging/files/{file_id}",
            get(read_file),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/messaging/files/{file_id}/discard",
            post(discard_file),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/messaging/teams",
            post(create_team),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/messaging/teams/{team_id}/channels",
            get(read_channels).post(create_channel),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/messaging/teams/{team_id}/members",
            get(read_team_members),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/messaging/teams/{team_id}",
            post(manage_team),
        )
        .with_state(Arc::new(state)))
}

fn target<'a>(
    state: &'a MessagingHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a MessagingHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn check_origin(target: &MessagingHttpTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
    match unique_header(headers, header::ORIGIN)? {
        Some(value) if value == target.origin => Ok(()),
        _ => Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        )),
    }
}

fn read_limit(value: Option<&str>) -> Result<usize, BusinessError> {
    match value {
        None => Ok(DEFAULT_PAGE),
        Some(raw) => raw
            .parse::<usize>()
            .ok()
            .filter(|value| (1..=100).contains(value))
            .ok_or_else(|| {
                BusinessError::invalid("MESSAGING_LIMIT_INVALID", "Choose a smaller page.")
            }),
    }
}

fn cursor(value: Option<&str>) -> Result<Option<HistoryCursor>, BusinessError> {
    value.map(HistoryCursor::decode).transpose()
}

pub async fn read_overview(
    State(state): State<Arc<MessagingHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        target
            .backend
            .read(MessagingHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind: MessagingReadKind::Overview,
            })
            .await
    }
    .await;
    reply(
        result,
        |reply| matches!(reply, MessagingHttpReadReply::Overview(_)),
        |reply| match reply {
            MessagingHttpReadReply::Overview(value) => bounded(*value),
            _ => unreachable!(),
        },
    )
    .await
}

/// Native replacement for the retained `GET /messaging/people` authority.
/// The response is the complete `{id,name,email}` array; there is no partial
/// native rowset for a TypeScript caller to reconcile.
pub async fn read_people(
    State(state): State<Arc<MessagingHttpState>>,
    Path(slug): Path<String>,
    Query(query): Query<PeopleQueryParams>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        crate::domain::messaging_people::PeopleQuery::new(
            query.q.as_deref(),
            query.team.as_deref(),
        )?;
        let target = target(&state, &headers, &slug)?;
        target
            .backend
            .people(MessagingPeopleRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                search: query.q.as_deref(),
                team_id: query.team.as_deref(),
            })
            .await
    }
    .await;
    match result {
        Ok(people) => bounded(serde_json::json!(people)),
        Err(error) => error_response(error),
    }
}

fn reply<F, G>(
    result: Result<MessagingHttpReadReply, BusinessError>,
    matches: F,
    render: G,
) -> Pin<Box<dyn Future<Output = Response> + Send>>
where
    F: Fn(&MessagingHttpReadReply) -> bool + Send + 'static,
    G: FnOnce(MessagingHttpReadReply) -> Response + Send + 'static,
{
    Box::pin(async move {
        match result {
            Ok(reply) if matches(&reply) => render(reply),
            Ok(_) => error_response(BusinessError::invalid(
                "MESSAGING_HTTP_RESPONSE_INVALID",
                "The native Messaging reader returned the wrong shape.",
            )),
            Err(error) => error_response(error),
        }
    })
}

pub async fn read_history(
    State(state): State<Arc<MessagingHttpState>>,
    Path((slug, room_id)): Path<(String, String)>,
    Query(query): Query<HistoryQuery>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let before = cursor(query.before.as_deref())?;
        let after = cursor(query.after.as_deref())?;
        if before.is_some() && after.is_some() {
            return Err(BusinessError::invalid(
                "CURSOR_INVALID",
                "Choose one message cursor.",
            ));
        }
        target
            .backend
            .read(MessagingHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind: MessagingReadKind::History {
                    room_id,
                    before,
                    after,
                    limit: read_limit(query.limit.as_deref())?,
                },
            })
            .await
    }
    .await;
    reply(
        result,
        |reply| matches!(reply, MessagingHttpReadReply::History(_)),
        |reply| match reply {
            MessagingHttpReadReply::History(value) => bounded(*value),
            _ => unreachable!(),
        },
    )
    .await
}

pub async fn read_room_members(
    State(state): State<Arc<MessagingHttpState>>,
    Path((slug, room_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    read_members(state, slug, room_id, false, request).await
}

pub async fn read_team_members(
    State(state): State<Arc<MessagingHttpState>>,
    Path((slug, team_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    read_members(state, slug, team_id, true, request).await
}

async fn read_members(
    state: Arc<MessagingHttpState>,
    slug: String,
    id: String,
    is_team: bool,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        target
            .backend
            .read(MessagingHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind: MessagingReadKind::Members { id, is_team },
            })
            .await
    }
    .await;
    reply(
        result,
        |reply| matches!(reply, MessagingHttpReadReply::Members(_)),
        |reply| match reply {
            MessagingHttpReadReply::Members(value) => bounded(*value),
            _ => unreachable!(),
        },
    )
    .await
}

pub async fn read_channels(
    State(state): State<Arc<MessagingHttpState>>,
    Path((slug, team_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        target
            .backend
            .read(MessagingHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind: MessagingReadKind::TeamChannels { team_id },
            })
            .await
    }
    .await;
    reply(
        result,
        |reply| matches!(reply, MessagingHttpReadReply::Channels(_)),
        |reply| match reply {
            MessagingHttpReadReply::Channels(value) => bounded(*value),
            _ => unreachable!(),
        },
    )
    .await
}

struct PreparedCommand {
    target: MessagingHttpTarget,
    command: MessagingHttpCommand,
    input: Value,
    key: CommandKey,
}

async fn prepare_command(
    state: Arc<MessagingHttpState>,
    slug: String,
    request: Request,
    operation: &str,
    room_id: Option<String>,
    team_id: Option<String>,
) -> Result<PreparedCommand, BusinessError> {
    let target = target(&state, request.headers(), &slug)?.clone();
    check_origin(&target, request.headers())?;
    let headers = request.headers().clone();
    let key = command_key(&headers)?;
    let raw = json_body(request).await?;
    let decoded = if operation.starts_with("messaging.team.")
        || operation.starts_with("messaging.channel.")
    {
        decode_team_command(operation, team_id.as_deref(), &raw)?
    } else {
        decode_room_command(operation, room_id.as_deref(), &raw)?
    };
    let command = match decoded {
        DecodedMessagingCommand::Room(change) => MessagingHttpCommand::Room(change),
        DecodedMessagingCommand::Team(change) => MessagingHttpCommand::Team(change),
    };
    Ok(PreparedCommand {
        target,
        command,
        input: raw,
        key,
    })
}

async fn execute_command(prepared: PreparedCommand, headers: HeaderMap) -> Response {
    let PreparedCommand {
        target,
        command,
        input,
        key,
    } = prepared;
    // The retained team-create reply carries the general channel room id
    // (`general-{key}`) beside the team receipt; the client acknowledgement
    // validator requires it on this operation only.
    let team_create = matches!(
        command,
        MessagingHttpCommand::Team(crate::domain::messaging_teams::Change::CreateTeam { .. })
    );
    let room_id = team_create.then(|| format!("general-{}", key.as_str()));
    match target
        .backend
        .command(MessagingHttpCommandRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: &headers,
            command,
            input,
            key,
        })
        .await
    {
        Ok(MessagingHttpReceipt::Team { receipt }) if room_id.is_some() => {
            bounded(serde_json::json!({
                "resource": "team",
                "id": receipt.id,
                "version": receipt.version,
                "status": receipt.status,
                "roomId": room_id,
            }))
        }
        Ok(receipt) => bounded(receipt),
        Err(error) => error_response(error),
    }
}

async fn command_response(
    prepared: Result<PreparedCommand, BusinessError>,
    headers: HeaderMap,
) -> Response {
    match prepared {
        Ok(command) => execute_command(command, headers).await,
        Err(error) => error_response(error),
    }
}

pub async fn create_room(
    State(state): State<Arc<MessagingHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = prepare_command(state, slug, request, "messaging.room.create", None, None).await;
    command_response(prepared, headers).await
}

pub async fn send_message(
    State(state): State<Arc<MessagingHttpState>>,
    Path((slug, room_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared =
        prepare_command(state, slug, request, "messaging.send", Some(room_id), None).await;
    command_response(prepared, headers).await
}

pub async fn mark_read(
    State(state): State<Arc<MessagingHttpState>>,
    Path((slug, room_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared =
        prepare_command(state, slug, request, "messaging.read", Some(room_id), None).await;
    command_response(prepared, headers).await
}

pub async fn create_team(
    State(state): State<Arc<MessagingHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = prepare_command(state, slug, request, "messaging.team.create", None, None).await;
    command_response(prepared, headers).await
}

pub async fn manage_room(
    State(state): State<Arc<MessagingHttpState>>,
    Path((slug, room_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = prepare_command(
        state,
        slug,
        request,
        "messaging.manage",
        Some(room_id),
        None,
    )
    .await;
    command_response(prepared, headers).await
}

pub async fn manage_team(
    State(state): State<Arc<MessagingHttpState>>,
    Path((slug, team_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = prepare_command(
        state,
        slug,
        request,
        "messaging.team.manage",
        None,
        Some(team_id),
    )
    .await;
    command_response(prepared, headers).await
}

pub async fn create_channel(
    State(state): State<Arc<MessagingHttpState>>,
    Path((slug, team_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = prepare_command(
        state,
        slug,
        request,
        "messaging.channel.create",
        None,
        Some(team_id),
    )
    .await;
    command_response(prepared, headers).await
}

pub async fn bind_attachment(
    State(state): State<Arc<MessagingHttpState>>,
    Path((slug, room_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?.clone();
        check_origin(&target, &headers)?;
        let key = command_key(&headers)?;
        let raw = json_body(request).await?;
        let ids = attachment_ids(&raw)?;
        let message_id = raw
            .get("messageId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty());
        let files = target.files.as_deref().ok_or_else(files_unavailable)?;
        target
            .backend
            .attachment(
                MessagingHttpAttachmentRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    key: Some(key),
                    kind: MessagingAttachmentKind::Bind {
                        room_id: &room_id,
                        attachment_set_ids: &ids,
                        message_id,
                    },
                },
                files,
            )
            .await
    }
    .await;
    match result {
        Ok(MessagingAttachmentReply::Bound(receipt)) => bounded(receipt),
        Ok(_) => error_response(BusinessError::invalid(
            "MESSAGING_HTTP_RESPONSE_INVALID",
            "The native attachment reader returned the wrong shape.",
        )),
        Err(error) => error_response(error),
    }
}

fn attachment_ids(raw: &Value) -> Result<Vec<String>, BusinessError> {
    let ids = raw
        .get("attachmentSetIds")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            BusinessError::invalid(
                "MESSAGING_INPUT_INVALID",
                "Choose current attachment sets to bind.",
            )
        })?;
    if ids.is_empty() || ids.len() > 10 {
        return Err(BusinessError::invalid(
            "MESSAGING_INPUT_INVALID",
            "Choose current attachment sets to bind.",
        ));
    }
    ids.iter()
        .map(|value| {
            value
                .as_str()
                .filter(|value| !value.is_empty() && value.len() <= 180)
                .map(str::to_owned)
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "MESSAGING_INPUT_INVALID",
                        "Choose current attachment sets to bind.",
                    )
                })
        })
        .collect()
}

fn metadata_invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("MESSAGING_INPUT_INVALID", message)
}

fn valid_upload_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && [8usize, 13, 18, 23].iter().all(|&at| bytes[at] == b'-')
        && bytes
            .iter()
            .enumerate()
            .all(|(at, byte)| byte.is_ascii_hexdigit() || [8usize, 13, 18, 23].contains(&at))
}

/// Strict `decodeURIComponent` semantics for the `x-file-name` header:
/// percent escapes must be well formed and decode to UTF-8; `+` is literal.
fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err(metadata_invalid("Name the file before uploading."));
            }
            let hex = |at: usize| {
                (bytes[at] as char)
                    .to_digit(16)
                    .ok_or_else(|| metadata_invalid("Name the file before uploading."))
            };
            decoded.push((hex(index + 1)? * 16 + hex(index + 2)?) as u8);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).map_err(|_| metadata_invalid("Name the file before uploading."))
}

fn upload_metadata(headers: &HeaderMap, file_id: &str) -> Result<(String, &'static str), BusinessError> {
    if !valid_upload_id(file_id) {
        return Err(metadata_invalid("Choose a valid file upload."));
    }
    let encoded = unique_header(headers, HeaderName::from_static("x-file-name"))?.unwrap_or_default();
    let name = percent_decode(encoded)?.trim().to_owned();
    if name.is_empty() || name.chars().count() > 255 {
        return Err(metadata_invalid("Name the file before uploading."));
    }
    let declared_type = unique_header(headers, header::CONTENT_TYPE)?.unwrap_or_default();
    let media_type = UPLOAD_MEDIA_TYPES
        .iter()
        .find(|candidate| **candidate == declared_type)
        .copied()
        .ok_or_else(|| metadata_invalid("Choose a supported file type."))?;
    Ok((name, media_type))
}

fn declared_size(headers: &HeaderMap) -> Result<Option<u64>, BusinessError> {
    match unique_header(headers, header::CONTENT_LENGTH)? {
        Some(raw) => Ok(raw.parse::<u64>().ok()),
        None => Ok(None),
    }
}

fn file_size() -> BusinessError {
    BusinessError::invalid("FILE_SIZE", "Files must be at most 10 MB.")
}

/// Native replacement for the retained TypeScript PUT branch
/// (`PUT rooms/{room_id}/files/{file_id}`): identity and media type come from
/// the path and headers, bytes are bounded at 10 MB, then the backend and
/// Files ports own session, guard, storage, scan and binding. No
/// Idempotency-Key is read: the retained branch derives `chat-upload-{id}`.
pub async fn upload_file(
    State(state): State<Arc<MessagingHttpState>>,
    Path((slug, room_id, file_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?.clone();
        check_origin(&target, &headers)?;
        let (name, media_type) = upload_metadata(&headers, &file_id)?;
        if declared_size(&headers)?.is_some_and(|size| size > MAX_FILE_BYTES as u64) {
            return Err(file_size());
        }
        let files = target.files.as_deref().ok_or_else(files_unavailable)?;
        let body = to_bytes(request.into_body(), MAX_FILE_BYTES)
            .await
            .map_err(|_| file_size())?;
        if body.is_empty() {
            return Err(BusinessError::invalid("FILE_REQUIRED", "Select a file."));
        }
        target
            .backend
            .upload(
                MessagingFileUploadRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    room_id: &room_id,
                    file_id: &file_id,
                    name: &name,
                    media_type,
                    body: &body,
                },
                files,
            )
            .await
    }
    .await;
    match result {
        Ok(receipt) => bounded(receipt),
        Err(error) => error_response(error),
    }
}

pub async fn discard_file(
    State(state): State<Arc<MessagingHttpState>>,
    Path((slug, file_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?.clone();
        check_origin(&target, &headers)?;
        let key = command_key(&headers)?;
        let raw = json_body(request).await?;
        let reason = raw.get("reason").and_then(Value::as_str).ok_or_else(|| {
            BusinessError::invalid(
                "MESSAGE_FILE_DISCARD_REASON_REQUIRED",
                "Explain why this unsent attachment is being discarded.",
            )
        })?;
        let reason = crate::domain::messaging_file_discard::normalize_discard_reason(reason)?;
        target
            .backend
            .discard(MessagingFileDiscardRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                file_id: &file_id,
                reason: &reason,
                key,
            })
            .await
    }
    .await;
    match result {
        Ok(receipt) => bounded(receipt),
        Err(error) => error_response(error),
    }
}

pub async fn read_file(
    State(state): State<Arc<MessagingHttpState>>,
    Path((slug, file_id)): Path<(String, String)>,
    Query(query): Query<FileQuery>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    // Retained route semantics: only the exact `preview` value selects the
    // preview variant; every other value (including a missing or unknown
    // one) serves the original file.
    let variant = match query.variant.as_deref() {
        Some(PREVIEW_VARIANT) => PREVIEW_VARIANT,
        _ => "original",
    };
    let result = async {
        let target = target(&state, &headers, &slug)?.clone();
        let files = target.files.as_deref().ok_or_else(files_unavailable)?;
        target
            .backend
            .attachment(
                MessagingHttpAttachmentRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    key: None,
                    kind: MessagingAttachmentKind::Content {
                        file_id: &file_id,
                        variant,
                    },
                },
                files,
            )
            .await
    }
    .await;
    match result {
        Ok(MessagingAttachmentReply::Content(content)) => file_response(content),
        Ok(_) => error_response(BusinessError::invalid(
            "MESSAGING_HTTP_RESPONSE_INVALID",
            "The native attachment reader returned the wrong shape.",
        )),
        Err(error) => error_response(error),
    }
}

fn safe_filename(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_'))
        .take(160)
        .collect();
    if cleaned.is_empty() {
        "file".into()
    } else {
        cleaned
    }
}

fn file_response(content: MessagingFileContent) -> Response {
    let media_type = HeaderValue::from_str(&content.media_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    let disposition = HeaderValue::from_str(&format!(
        "attachment; filename=\"{}\"",
        safe_filename(&content.filename)
    ))
    .unwrap_or_else(|_| HeaderValue::from_static("attachment"));
    let mut response = Response::new(Body::from(content.body));
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, media_type);
    headers.insert(header::CONTENT_DISPOSITION, disposition);
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; sandbox",
        ),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{StatusCode, body::to_bytes};
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeBackend {
        reads: Mutex<Vec<(String, String, &'static str)>>,
        commands: Mutex<Vec<(String, String, String)>>,
        attachments: Mutex<Vec<String>>,
        discards: Mutex<Vec<(String, String)>>,
        uploads: Mutex<Vec<String>>,
    }

    impl MessagingHttpBackend for FakeBackend {
        fn read<'a>(
            &'a self,
            request: MessagingHttpReadRequest<'a>,
        ) -> MessagingHttpFuture<'a, MessagingHttpReadReply> {
            let kind = match &request.kind {
                MessagingReadKind::Overview => "overview",
                MessagingReadKind::History { .. } => "history",
                MessagingReadKind::Members { .. } => "members",
                MessagingReadKind::TeamChannels { .. } => "channels",
            };
            self.reads.lock().unwrap().push((
                request.host.into(),
                request.holding_slug.into(),
                kind,
            ));
            Box::pin(async move {
                Ok(match request.kind {
                    MessagingReadKind::Overview => {
                        MessagingHttpReadReply::Overview(Box::new(MessagingOverviewData {
                            teams: vec![],
                            rooms: vec![room_view()],
                            purchase: None,
                        }))
                    }
                    MessagingReadKind::History { .. } => {
                        MessagingHttpReadReply::History(Box::new(MessagingHistoryData {
                            room: room_view(),
                            messages: vec![
                                serde_json::to_value(&crate::adapters::messaging_native::MessageRow {
                                    id: "message-1".into(),
                                    room_id: "room-1".into(),
                                    seq: 1,
                                    sender_id: "user".into(),
                                    sender_name: "User".into(),
                                    body: "Hello".into(),
                                    created_at: 1,
                                })
                                .unwrap(),
                            ],
                            has_more: false,
                        }))
                    }
                    MessagingReadKind::Members { id, is_team } => {
                        MessagingHttpReadReply::Members(Box::new(MessagingMembersData {
                            id,
                            is_team,
                            members: vec![
                                serde_json::json!({"id":"user","name":"User","email":"user@example.test"}),
                            ],
                            detail: serde_json::json!({"id":"members"}),
                        }))
                    }
                    MessagingReadKind::TeamChannels { team_id } => {
                        MessagingHttpReadReply::Channels(Box::new(MessagingChannelsData {
                            team: TeamSnapshot {
                                organization_managed: false,
                                id: team_id,
                                company_id: "company".into(),
                                name: "Team".into(),
                                owner_id: "user".into(),
                                version: 1,
                                members: vec!["user".into()],
                                created_at: 1,
                            },
                            channels: vec![],
                        }))
                    }
                })
            })
        }

        fn command<'a>(
            &'a self,
            request: MessagingHttpCommandRequest<'a>,
        ) -> MessagingHttpFuture<'a, MessagingHttpReceipt> {
            let kind = match &request.command {
                MessagingHttpCommand::Room(_) => "room",
                MessagingHttpCommand::Team(_) => "team",
            };
            self.commands.lock().unwrap().push((
                request.host.into(),
                request.holding_slug.into(),
                kind.into(),
            ));
            Box::pin(async move {
                Ok(match request.command {
                    MessagingHttpCommand::Room(_) => MessagingHttpReceipt::Room {
                        receipt: RoomReceipt {
                            id: "message-key".into(),
                            version: 1,
                            status: "sent",
                            seq: 3,
                        },
                    },
                    MessagingHttpCommand::Team(_) => MessagingHttpReceipt::Team {
                        receipt: TeamReceipt {
                            id: "team-key".into(),
                            version: 1,
                            status: "created",
                        },
                    },
                })
            })
        }

        fn attachment<'a>(
            &'a self,
            request: MessagingHttpAttachmentRequest<'a>,
            _files: &'a dyn MessagingFilesPort,
        ) -> MessagingHttpFuture<'a, MessagingAttachmentReply> {
            match &request.kind {
                MessagingAttachmentKind::Bind {
                    room_id,
                    attachment_set_ids,
                    ..
                } => {
                    let room_id = (*room_id).to_owned();
                    let count = attachment_set_ids.len();
                    self.attachments
                        .lock()
                        .unwrap()
                        .push(format!("{room_id}:{count}"));
                    Box::pin(async move {
                        Ok(MessagingAttachmentReply::Bound(MessagingFileBinding {
                            id: "binding-1".into(),
                            version: 1,
                            status: "pending_scan",
                        }))
                    })
                }
                MessagingAttachmentKind::Content { file_id, variant } => {
                    let file_id = (*file_id).to_owned();
                    let variant = (*variant).to_owned();
                    self.attachments
                        .lock()
                        .unwrap()
                        .push(format!("{file_id}:{variant}"));
                    Box::pin(async move {
                        Ok(MessagingAttachmentReply::Content(MessagingFileContent {
                            media_type: "image/png".into(),
                            filename: "shot.png".into(),
                            body: b"png".to_vec(),
                        }))
                    })
                }
            }
        }

        fn discard<'a>(
            &'a self,
            request: MessagingFileDiscardRequest<'a>,
        ) -> MessagingHttpFuture<'a, MessagingFileDiscardReceipt> {
            let file_id = request.file_id.to_owned();
            self.discards
                .lock()
                .unwrap()
                .push((file_id.clone(), request.reason.to_owned()));
            Box::pin(async move {
                Ok(MessagingFileDiscardReceipt {
                    id: file_id,
                    state: "withdrawn",
                })
            })
        }

        fn upload<'a>(
            &'a self,
            request: MessagingFileUploadRequest<'a>,
            files: &'a dyn MessagingFilesPort,
        ) -> MessagingHttpFuture<'a, MessagingFileUploadReceipt> {
            self.uploads.lock().unwrap().push(format!(
                "{}|{}|{}|{}|{}",
                request.room_id,
                request.file_id,
                request.name,
                request.media_type,
                request.body.len()
            ));
            let host = request.host.to_owned();
            let holding_slug = request.holding_slug.to_owned();
            let headers = request.headers.clone();
            let room_id = request.room_id.to_owned();
            let file_id = request.file_id.to_owned();
            let name = request.name.to_owned();
            let media_type = request.media_type.to_owned();
            let body = request.body.to_vec();
            Box::pin(async move {
                files
                    .upload(MessagingFilesUploadRequest {
                        host: &host,
                        holding_slug: &holding_slug,
                        headers: &headers,
                        room_id: &room_id,
                        file_id: &file_id,
                        name: &name,
                        media_type: &media_type,
                        body: &body,
                    })
                    .await
            })
        }
    }

    #[derive(Default)]
    struct FakeFiles {
        uploads: Mutex<Vec<String>>,
    }
    impl MessagingFilesPort for FakeFiles {
        fn bind<'a>(
            &'a self,
            _request: MessagingFilesBindRequest<'a>,
        ) -> MessagingHttpFuture<'a, MessagingFileBinding> {
            Box::pin(async move {
                Ok(MessagingFileBinding {
                    id: "binding-1".into(),
                    version: 1,
                    status: "pending_scan",
                })
            })
        }
        fn content<'a>(
            &'a self,
            _request: MessagingFilesContentRequest<'a>,
        ) -> MessagingHttpFuture<'a, MessagingFileContent> {
            Box::pin(async move {
                Ok(MessagingFileContent {
                    media_type: "image/png".into(),
                    filename: "shot.png".into(),
                    body: b"png".to_vec(),
                })
            })
        }
        fn upload<'a>(
            &'a self,
            request: MessagingFilesUploadRequest<'a>,
        ) -> MessagingHttpFuture<'a, MessagingFileUploadReceipt> {
            self.uploads.lock().unwrap().push(format!(
                "{}|{}|{}",
                request.name,
                request.media_type,
                String::from_utf8_lossy(request.body)
            ));
            let id = request.file_id.to_owned();
            Box::pin(async move {
                Ok(MessagingFileUploadReceipt {
                    id,
                    attachment_set_id: "set-1".into(),
                    attachment_link_id: "link-1".into(),
                    source_id: "source-1".into(),
                    state: "available".into(),
                })
            })
        }
    }

    fn room_view() -> RoomView {
        RoomView {
            organization_node_id: None,
            id: "room-1".into(),
            kind: "group".into(),
            name: "Team".into(),
            owner_id: "user".into(),
            team_id: None,
            private: false,
            version: 1,
            last_seq: 3,
            unread: 1,
            preview: Some("hello".into()),
            members: vec!["user".into()],
            last_message_at: Some(1),
            updated_at: Some(1),
        }
    }

    fn make_target(backend: Arc<FakeBackend>, files: bool) -> MessagingHttpTarget {
        make_target_with_files(
            backend,
            files.then(|| Arc::new(FakeFiles::default()) as Arc<dyn MessagingFilesPort>),
        )
    }

    fn make_target_with_files(
        backend: Arc<FakeBackend>,
        files: Option<Arc<dyn MessagingFilesPort>>,
    ) -> MessagingHttpTarget {
        MessagingHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
            files,
        }
    }

    fn http_state(target: MessagingHttpTarget) -> Arc<MessagingHttpState> {
        Arc::new(MessagingHttpState {
            targets: BTreeMap::from([((target.host.clone(), target.holding_slug.clone()), target)]),
        })
    }

    fn post_request(body: &str, origin: Option<&str>, key: Option<&str>) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("content-type", "application/json");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    fn put_request(
        body: &[u8],
        origin: Option<&str>,
        name: Option<&str>,
        media_type: Option<&str>,
        content_length: Option<&str>,
    ) -> Request {
        let mut builder = Request::builder()
            .method("PUT")
            .header("host", "acme.example.test");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        if let Some(name) = name {
            builder = builder.header("x-file-name", name);
        }
        if let Some(media_type) = media_type {
            builder = builder.header("content-type", media_type);
        }
        if let Some(content_length) = content_length {
            builder = builder.header("content-length", content_length);
        }
        builder.body(Body::from(body.to_vec())).unwrap()
    }

    fn get_request() -> Request {
        Request::builder()
            .method("GET")
            .header("host", "acme.example.test")
            .body(Body::empty())
            .unwrap()
    }

    async fn body(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[test]
    fn router_rejects_ambiguous_or_unregistered_targets() {
        let backend = Arc::new(FakeBackend::default());
        let mut target = make_target(backend.clone(), false);
        target.origin = "http://acme.example.test".into();
        assert!(messaging_router(vec![target]).is_err());
        assert!(
            messaging_router(vec![
                make_target(backend.clone(), false),
                make_target(backend, false)
            ])
            .is_err()
        );
        assert!(
            messaging_router(vec![make_target(Arc::new(FakeBackend::default()), false)]).is_ok()
        );
    }

    #[tokio::test]
    async fn reads_forward_exact_host_holding_and_cursor_validation() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone(), false));
        let response =
            read_overview(State(state.clone()), Path("acme".into()), get_request()).await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["rooms"][0]["id"], "room-1");
        assert_eq!(value["data"]["rooms"][0]["teamId"], Value::Null);
        assert_eq!(value["data"]["rooms"][0]["private"], false);
        assert_eq!(value["data"]["rooms"][0]["preview"], "hello");
        assert_eq!(value["data"]["rooms"][0]["updatedAt"], 1);
        let response = read_history(
            State(state.clone()),
            Path(("acme".into(), "room-1".into())),
            Query(HistoryQuery {
                before: Some("3".into()),
                after: Some("1".into()),
                limit: None,
            }),
            get_request(),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(backend.reads.lock().unwrap().len(), 1);
        let response = read_team_members(
            State(state),
            Path(("acme".into(), "team-1".into())),
            get_request(),
        )
        .await;
        let (_, value) = body(response).await;
        assert_eq!(value["data"]["isTeam"], true);
    }

    #[tokio::test]
    async fn commands_keep_the_owner_denials_and_require_the_key() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone(), false));
        let response = send_message(
            State(state.clone()),
            Path(("acme".into(), "room-1".into())),
            post_request(
                r#"{"body":"Hello"}"#,
                Some("https://evil.test"),
                Some("messaging-key-0001"),
            ),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::FORBIDDEN);
        let response = send_message(
            State(state.clone()),
            Path(("acme".into(), "room-1".into())),
            post_request(
                r#"{"body":"Hello"}"#,
                Some("https://acme.example.test"),
                None,
            ),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(backend.commands.lock().unwrap().is_empty());
        let response = send_message(
            State(state.clone()),
            Path(("acme".into(), "room-1".into())),
            post_request(
                r#"{"body":"Hello"}"#,
                Some("https://acme.example.test"),
                Some("messaging-key-0001"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["seq"], 3);
        let response = create_channel(
            State(state),
            Path(("acme".into(), "team-1".into())),
            post_request(
                r#"{"name":"Ops","private":true}"#,
                Some("https://acme.example.test"),
                Some("messaging-key-0002"),
            ),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::OK);
        assert_eq!(backend.commands.lock().unwrap()[1].2, "team".to_owned());
    }

    #[tokio::test]
    async fn attachments_fail_closed_without_files_and_bind_when_present() {
        let backend = Arc::new(FakeBackend::default());
        let response = bind_attachment(
            State(http_state(make_target(backend.clone(), false))),
            Path(("acme".into(), "room-1".into())),
            post_request(
                r#"{"attachmentSetIds":["set-1"]}"#,
                Some("https://acme.example.test"),
                Some("messaging-key-0003"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "FILES_PORT_UNAVAILABLE");
        assert!(backend.attachments.lock().unwrap().is_empty());

        let response = bind_attachment(
            State(http_state(make_target(backend.clone(), true))),
            Path(("acme".into(), "room-1".into())),
            post_request(
                r#"{"attachmentSetIds":["set-1"]}"#,
                Some("https://acme.example.test"),
                Some("messaging-key-0003"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["status"], "pending_scan");
        assert_eq!(backend.attachments.lock().unwrap().as_slice(), ["room-1:1"]);
    }

    #[tokio::test]
    async fn file_discard_requires_origin_key_and_reason() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone(), false));
        let response = discard_file(
            State(state.clone()),
            Path(("acme".into(), "file-1".into())),
            post_request(
                r#"{"reason":"Unsent duplicate"}"#,
                Some("https://evil.test"),
                Some("messaging-key-0004"),
            ),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::FORBIDDEN);
        let response = discard_file(
            State(state.clone()),
            Path(("acme".into(), "file-1".into())),
            post_request(
                r#"{"reason":"Unsent duplicate"}"#,
                Some("https://acme.example.test"),
                None,
            ),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        let response = discard_file(
            State(state.clone()),
            Path(("acme".into(), "file-1".into())),
            post_request(
                r#"{"reason":""}"#,
                Some("https://acme.example.test"),
                Some("messaging-key-0004"),
            ),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(backend.discards.lock().unwrap().is_empty());

        let response = discard_file(
            State(state),
            Path(("acme".into(), "file-1".into())),
            post_request(
                r#"{"reason":"Unsent duplicate"}"#,
                Some("https://acme.example.test"),
                Some("messaging-key-0004"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["id"], "file-1");
        assert_eq!(value["data"]["state"], "withdrawn");
        assert_eq!(
            backend.discards.lock().unwrap().as_slice(),
            [("file-1".to_owned(), "Unsent duplicate".to_owned())]
        );
    }

    #[tokio::test]
    async fn file_content_is_bounded_and_served_with_safe_headers() {
        let backend = Arc::new(FakeBackend::default());
        let response = read_file(
            State(http_state(make_target(backend.clone(), true))),
            Path(("acme".into(), "file-1".into())),
            Query(FileQuery {
                variant: Some("preview".into()),
            }),
            get_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(
            response.headers()[header::CONTENT_DISPOSITION],
            "attachment; filename=\"shot.png\""
        );
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(&bytes[..], b"png");
        assert_eq!(
            backend.attachments.lock().unwrap().as_slice(),
            ["file-1:preview"]
        );
    }

    #[tokio::test]
    async fn file_variant_coercion_matches_the_retained_route() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone(), true));
        for (variant, expected) in [
            (Some("bogus".to_owned()), "file-1:original"),
            (Some("Preview".to_owned()), "file-1:original"),
            (None, "file-1:original"),
            (Some("preview".to_owned()), "file-1:preview"),
        ] {
            let response = read_file(
                State(state.clone()),
                Path(("acme".into(), "file-1".into())),
                Query(FileQuery { variant }),
                get_request(),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(
                response.headers()[header::CACHE_CONTROL],
                "private, no-store"
            );
            assert_eq!(
                response.headers()[header::X_CONTENT_TYPE_OPTIONS],
                "nosniff"
            );
            assert_eq!(
                response.headers()[header::CONTENT_SECURITY_POLICY],
                "default-src 'none'; sandbox"
            );
            to_bytes(response.into_body(), usize::MAX).await.unwrap();
            assert_eq!(
                backend.attachments.lock().unwrap().last().unwrap(),
                expected
            );
        }
    }

    #[tokio::test]
    async fn team_create_receipt_carries_the_general_room_id() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone(), false));
        let response = create_team(
            State(state.clone()),
            Path("acme".into()),
            post_request(
                r#"{"name":"Team","members":["user-2"]}"#,
                Some("https://acme.example.test"),
                Some("messaging-key-0001"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["resource"], "team");
        assert_eq!(value["data"]["id"], "team-key");
        assert_eq!(value["data"]["roomId"], "general-messaging-key-0001");

        let response = create_channel(
            State(state),
            Path(("acme".into(), "team-1".into())),
            post_request(
                r#"{"name":"Ops","private":true}"#,
                Some("https://acme.example.test"),
                Some("messaging-key-0002"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["id"], "team-key");
        assert!(value["data"].get("roomId").is_none());
    }

    #[tokio::test]
    async fn discard_reason_trim_and_bounds_match_the_retained_adapter() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone(), false));
        let response = discard_file(
            State(state.clone()),
            Path(("acme".into(), "file-1".into())),
            post_request(
                r#"{"reason":"  ab  "}"#,
                Some("https://acme.example.test"),
                Some("messaging-key-0004"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            value["error"]["code"],
            "MESSAGE_FILE_DISCARD_REASON_REQUIRED"
        );

        let long = format!(r#"{{"reason":"{}"}}"#, "x".repeat(1001));
        let response = discard_file(
            State(state.clone()),
            Path(("acme".into(), "file-1".into())),
            post_request(
                &long,
                Some("https://acme.example.test"),
                Some("messaging-key-0004"),
            ),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(backend.discards.lock().unwrap().is_empty());

        let response = discard_file(
            State(state),
            Path(("acme".into(), "file-1".into())),
            post_request(
                r#"{"reason":"  Unsent duplicate  "}"#,
                Some("https://acme.example.test"),
                Some("messaging-key-0004"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["state"], "withdrawn");
        assert_eq!(
            backend.discards.lock().unwrap().as_slice(),
            [("file-1".to_owned(), "Unsent duplicate".to_owned())]
        );
    }

    const UPLOAD_ID: &str = "10000000-0000-4000-8000-000000000001";

    #[tokio::test]
    async fn file_upload_delegates_bytes_and_metadata_to_the_files_port() {
        let backend = Arc::new(FakeBackend::default());
        let files = Arc::new(FakeFiles::default());
        let state = http_state(make_target_with_files(
            backend.clone(),
            Some(files.clone() as Arc<dyn MessagingFilesPort>),
        ));
        let response = upload_file(
            State(state),
            Path(("acme".into(), "room-1".into(), UPLOAD_ID.into())),
            put_request(
                b"a,b\n1,2",
                Some("https://acme.example.test"),
                Some("my%20notes.csv"),
                Some("text/csv"),
                Some("7"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["id"], UPLOAD_ID);
        assert_eq!(value["data"]["attachmentSetId"], "set-1");
        assert_eq!(value["data"]["attachmentLinkId"], "link-1");
        assert_eq!(value["data"]["sourceId"], "source-1");
        assert_eq!(value["data"]["state"], "available");
        assert_eq!(
            backend.uploads.lock().unwrap().as_slice(),
            [format!("room-1|{UPLOAD_ID}|my notes.csv|text/csv|7")]
        );
        assert_eq!(
            files.uploads.lock().unwrap().as_slice(),
            ["my notes.csv|text/csv|a,b\n1,2"]
        );
    }

    #[tokio::test]
    async fn file_upload_rejects_origin_metadata_and_size_before_the_ports() {
        let backend = Arc::new(FakeBackend::default());
        let files = Arc::new(FakeFiles::default());
        let state = http_state(make_target_with_files(
            backend.clone(),
            Some(files.clone() as Arc<dyn MessagingFilesPort>),
        ));
        let path = || ("acme".into(), "room-1".into(), UPLOAD_ID.into());

        let response = upload_file(
            State(state.clone()),
            Path(path()),
            put_request(
                b"a,b",
                Some("https://evil.test"),
                Some("notes.csv"),
                Some("text/csv"),
                None,
            ),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::FORBIDDEN);

        let response = upload_file(
            State(state.clone()),
            Path(path()),
            put_request(
                b"a,b",
                Some("https://acme.example.test"),
                Some("%20%20"),
                Some("text/csv"),
                None,
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "MESSAGING_INPUT_INVALID");

        let response = upload_file(
            State(state.clone()),
            Path(path()),
            put_request(
                b"a,b",
                Some("https://acme.example.test"),
                Some("notes.csv"),
                Some("application/json"),
                None,
            ),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::UNPROCESSABLE_ENTITY);

        let response = upload_file(
            State(state.clone()),
            Path(("acme".into(), "room-1".into(), "file-1".into())),
            put_request(
                b"a,b",
                Some("https://acme.example.test"),
                Some("notes.csv"),
                Some("text/csv"),
                None,
            ),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::UNPROCESSABLE_ENTITY);

        let response = upload_file(
            State(state.clone()),
            Path(path()),
            put_request(
                b"a,b",
                Some("https://acme.example.test"),
                Some("notes.csv"),
                Some("text/csv"),
                Some("10485761"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "FILE_SIZE");

        let response = upload_file(
            State(state),
            Path(path()),
            put_request(
                b"",
                Some("https://acme.example.test"),
                Some("notes.csv"),
                Some("text/csv"),
                None,
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "FILE_REQUIRED");

        assert!(backend.uploads.lock().unwrap().is_empty());
        assert!(files.uploads.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn file_upload_fails_closed_without_a_files_port() {
        let backend = Arc::new(FakeBackend::default());
        let response = upload_file(
            State(http_state(make_target(backend.clone(), false))),
            Path(("acme".into(), "room-1".into(), UPLOAD_ID.into())),
            put_request(
                b"a,b\n1,2",
                Some("https://acme.example.test"),
                Some("notes.csv"),
                Some("text/csv"),
                None,
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "FILES_PORT_UNAVAILABLE");
        assert!(backend.uploads.lock().unwrap().is_empty());
    }
}
