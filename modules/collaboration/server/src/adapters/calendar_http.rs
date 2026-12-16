//! Native HTTP read ingress for the workplace calendar.
//!
//! Census of the retained TypeScript handlers in
//! `platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/calendar/route.ts`
//! and `calendar/[...path]/route.ts` (both delegate to the work-projection
//! `calendarData` / `calendarCommand` services):
//!
//! | Method | Subpath | Retained behavior |
//! |---|---|---|
//! | GET | `/calendar` | `calendarData(searchParams)` |
//! | GET | `/calendar/availability` | `calendarAvailability(userId[], from, to)` |
//! | GET | `/calendar/announcements?published=true` | `{items: publishedAnnouncements(today), sources:[announcements ready]}` |
//! | GET | `/calendar/announcements` (otherwise) | `calendarData` with `layers=announcements` |
//! | GET | `/calendar/appointments` | `calendarData` with `layers=appointments` |
//! | GET | `/calendar/hierarchy` | `calendarHierarchy(cursor, search, limit)` |
//! | GET | any other subpath | 404 `NOT_FOUND` "Calendar resource not found." |
//!
//! This router registers exactly those GET subpaths natively, in the same
//! style as [`crate::adapters::inbox_http`]: it validates the exact
//! registered Holding host/slug and the retained transport-visible query
//! rules (defaults, bounds, `Number()` coercion, error codes), then returns
//! the composition backend's authorized `calendarData` value. Owner reads,
//! session resolution, the Bangkok clock defaults and the
//! `canonicalDestinationLinks` rewriting belong to the backend, which must
//! implement [`CalendarHttpBackend`]; the router never mints an actor.
//!
//! Writes stay with the retained TypeScript `calendarCommand` handler
//! except Slice 1 announcements, which `crate::adapters::calendar_post_http`
//! registers natively (see there). Left on TS exactly:
//! `POST /calendar`, `POST /calendar/appointments`,
//! `POST /calendar/tasks`, `POST /calendar/shifts`, and every
//! non-announcement action on the bare route.
use crate::adapters::http_ingress::{bounded, error_response, unique_header, valid_origin};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, Path, Request, Response, Router, State, header, routing::get,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

/// Retained `calendarLayers` in canonical order
/// (`modules/work-projection/ui/src/lib/calendar-domain.ts`).
pub const CALENDAR_LAYERS: [&str; 17] = [
    "support",
    "crm",
    "customer_followups",
    "stock_transit",
    "supplier_promises",
    "procurement_rfqs",
    "supplier_bills",
    "quality_holds",
    "supplier_batches",
    "refunds",
    "maintenance",
    "legal",
    "roster",
    "leave",
    "appointments",
    "announcements",
    "lifecycle",
];

const DAY_MS: i64 = 86_400_000;
const MAX_AVAILABILITY_MS: i64 = 31 * DAY_MS;

pub type CalendarHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Transport-validated `calendarData` query. `date: None` keeps the retained
/// schema default (today at the backend clock); `layers` is the validated
/// selection (canonical filtering stays with the backend service).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarQueryInput {
    pub date: Option<String>,
    pub view: String,
    pub hierarchy: String,
    pub mode: Option<String>,
    pub preset: Option<String>,
    pub person: Option<String>,
    pub node: Option<String>,
    pub search: String,
    pub layers: Vec<String>,
    pub timezone: String,
    pub cursor: i64,
    pub limit: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalendarReadKind {
    Data(Box<CalendarQueryInput>),
    Availability {
        user_ids: Vec<String>,
        from: i64,
        to: i64,
    },
    Hierarchy {
        cursor: i64,
        search: String,
        limit: i64,
    },
    PublishedAnnouncements,
}

pub struct CalendarHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: CalendarReadKind,
}

/// The backend returns the retained service value verbatim (the `data`
/// member of the TS `{data}` envelope): `CalendarData`, the availability
/// `{intervals, from, to}`, `CalendarHierarchy`, or the published
/// `{items, sources}` object.
#[derive(Clone)]
pub enum CalendarHttpReadReply {
    Data(Value),
    Availability(Value),
    Hierarchy(Value),
    PublishedAnnouncements(Value),
}

pub trait CalendarHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: CalendarHttpReadRequest<'a>,
    ) -> CalendarHttpFuture<'a, CalendarHttpReadReply>;
}

#[derive(Clone)]
pub struct CalendarHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn CalendarHttpBackend>,
}

pub struct CalendarHttpState {
    targets: BTreeMap<(String, String), CalendarHttpTarget>,
}

impl CalendarHttpState {
    /// Validate exact distinct registered Holding targets.
    pub fn new(targets: Vec<CalendarHttpTarget>) -> Result<Self, BusinessError> {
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
                    "CALENDAR_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

/// Retained catch-all 404 for every other calendar subpath.
fn calendar_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Calendar resource not found.",
    )
}

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

pub fn calendar_router(targets: Vec<CalendarHttpTarget>) -> Result<Router, BusinessError> {
    let state = CalendarHttpState::new(targets)?;
    Ok(Router::new()
        .route("/api/v1/holdings/{holding_slug}/calendar", get(read_data))
        // The `{*rest}` catch-all never matches the empty rest of the
        // bare trailing slash, so `/calendar/` needs its own route.
        .route("/api/v1/holdings/{holding_slug}/calendar/", get(read_data))
        .route(
            "/api/v1/holdings/{holding_slug}/calendar/availability",
            get(read_availability),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/calendar/announcements",
            get(read_announcements),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/calendar/appointments",
            get(read_appointments),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/calendar/hierarchy",
            get(read_hierarchy),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/calendar/{*rest}",
            get(read_unknown),
        )
        .with_state(Arc::new(state)))
}

/// Raw query pairs preserving duplicates: `get` mirrors
/// `URLSearchParams.get` (first value), `get_last` mirrors
/// `Object.fromEntries(searchParams)`, `get_all` mirrors `getAll`.
struct RawQuery {
    pairs: Vec<(String, String)>,
}

impl RawQuery {
    fn from_uri(uri: &str) -> Self {
        let query = uri.split_once('?').map_or("", |(_, query)| query);
        let pairs = url::form_urlencoded::parse(query.as_bytes())
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
        Self { pairs }
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.pairs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn get_last(&self, name: &str) -> Option<&str> {
        self.pairs
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn get_all(&self, name: &str) -> Vec<String> {
        self.pairs
            .iter()
            .filter(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
            .collect()
    }
}

/// JavaScript `Number(string)` (and `Number(null) === 0` for an absent key).
fn ts_number(raw: Option<&str>) -> f64 {
    let Some(raw) = raw else { return 0.0 };
    let value = raw.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if value.is_empty() {
        return 0.0;
    }
    if let Some(hex) = value.strip_prefix("0x").or(value.strip_prefix("0X")) {
        return u64::from_str_radix(hex, 16)
            .map(|v| v as f64)
            .unwrap_or(f64::NAN);
    }
    if let Some(bin) = value.strip_prefix("0b").or(value.strip_prefix("0B")) {
        return u64::from_str_radix(bin, 2)
            .map(|v| v as f64)
            .unwrap_or(f64::NAN);
    }
    if let Some(oct) = value.strip_prefix("0o").or(value.strip_prefix("0O")) {
        return u64::from_str_radix(oct, 8)
            .map(|v| v as f64)
            .unwrap_or(f64::NAN);
    }
    match value {
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        _ if value.eq_ignore_ascii_case("inf")
            || value.eq_ignore_ascii_case("infinity")
            || value.eq_ignore_ascii_case("nan") =>
        {
            f64::NAN
        }
        _ => value.parse::<f64>().unwrap_or(f64::NAN),
    }
}

fn ts_integer_in(value: f64, min: i64, max: i64) -> Option<i64> {
    const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
    if value.is_finite()
        && value == value.trunc()
        && value.abs() <= MAX_SAFE
        && value >= min as f64
        && value <= max as f64
    {
        Some(value as i64)
    } else {
        None
    }
}

fn is_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return false;
    }
    let year: i64 = value[0..4].parse().unwrap_or(-1);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    if year < 0 || !(1..=12).contains(&month) {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=days).contains(&day)
}

fn is_calendar_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 180
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'))
}

fn js_trim(value: &str) -> &str {
    value.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

fn enum_value<'a>(
    raw: &'a RawQuery,
    name: &str,
    allowed: &[&str],
    default: &'a str,
    message: &'static str,
) -> Result<String, BusinessError> {
    match raw.get_last(name) {
        None => Ok(default.to_owned()),
        Some(value) if allowed.contains(&value) => Ok(value.to_owned()),
        Some(_) => Err(validation(message)),
    }
}

fn optional_enum(
    raw: &RawQuery,
    name: &str,
    allowed: &[&str],
    message: &'static str,
) -> Result<Option<String>, BusinessError> {
    match raw.get_last(name) {
        None => Ok(None),
        Some(value) if allowed.contains(&value) => Ok(Some(value.to_owned())),
        Some(_) => Err(validation(message)),
    }
}

/// Mirror of the retained `createCalendarQuerySchema` transport rules, in
/// schema field order so the first failure matches. `layers_override`
/// reproduces the catch-all routes overwriting `layers` before parsing.
/// IANA timezone validity and the today default stay with the backend.
fn parse_calendar_query(
    raw: &RawQuery,
    layers_override: Option<&str>,
) -> Result<CalendarQueryInput, BusinessError> {
    let date = match raw.get_last("date") {
        None => None,
        Some(value) if is_iso_date(value) => Some(value.to_owned()),
        Some(_) => return Err(validation("Choose a valid date.")),
    };
    let view = enum_value(
        raw,
        "view",
        &["day", "week", "month", "agenda"],
        "week",
        "Choose a valid calendar view.",
    )?;
    let hierarchy = enum_value(
        raw,
        "hierarchy",
        &["organization", "reporting"],
        "organization",
        "Choose a valid calendar hierarchy.",
    )?;
    let mode = optional_enum(
        raw,
        "mode",
        &["mine", "team"],
        "Choose a valid calendar mode.",
    )?;
    let preset = optional_enum(
        raw,
        "preset",
        &["mine", "team", "coverage"],
        "Choose a valid calendar preset.",
    )?;
    let person = match raw.get_last("person") {
        None => None,
        Some(value) if is_calendar_id(value) => Some(value.to_owned()),
        Some(_) => return Err(validation("Choose a valid calendar person.")),
    };
    let node = match raw.get_last("node") {
        None => None,
        Some(value) if is_calendar_id(value) => Some(value.to_owned()),
        Some(_) => return Err(validation("Choose a valid calendar unit.")),
    };
    let search = js_trim(raw.get_last("search").unwrap_or_default()).to_owned();
    if search.encode_utf16().count() > 100 {
        return Err(validation("Shorten the calendar search."));
    }
    let layers = match layers_override {
        Some(layer) => vec![layer.to_owned()],
        None => match raw.get_last("layers") {
            None => CALENDAR_LAYERS
                .iter()
                .map(|layer| (*layer).to_owned())
                .collect(),
            Some(value) => {
                let selected: Vec<String> = value.split(',').map(str::to_owned).collect();
                if selected
                    .iter()
                    .any(|layer| !CALENDAR_LAYERS.contains(&layer.as_str()))
                {
                    return Err(validation("Choose valid calendar layers."));
                }
                selected
            }
        },
    };
    let timezone = raw.get_last("timezone").unwrap_or("Asia/Bangkok");
    if timezone.is_empty() || timezone.encode_utf16().count() > 80 {
        return Err(validation("Choose an IANA timezone."));
    }
    let cursor = match raw.get_last("cursor") {
        None => 0,
        Some(_) => ts_integer_in(ts_number(raw.get_last("cursor")), 0, 10_000)
            .ok_or_else(|| validation("Choose a valid calendar cursor."))?,
    };
    let limit = match raw.get_last("limit") {
        None => 100,
        Some(_) => ts_integer_in(ts_number(raw.get_last("limit")), 1, 200)
            .ok_or_else(|| validation("Choose a valid calendar limit."))?,
    };
    Ok(CalendarQueryInput {
        date,
        view,
        hierarchy,
        mode,
        preset,
        person,
        node,
        search,
        layers,
        timezone: timezone.to_owned(),
        cursor,
        limit,
    })
}

fn availability_range() -> BusinessError {
    BusinessError::invalid(
        "AVAILABILITY_RANGE",
        "Choose people and a range of up to 31 days.",
    )
}

/// Mirror of the retained availability preconditions that need no database:
/// deduped ids capped at 100, safe-integer bounds within 31 days. The
/// active-account check (`INVITEE_UNAVAILABLE`) stays with the backend.
fn parse_availability(raw: &RawQuery) -> Result<CalendarReadKind, BusinessError> {
    let mut user_ids: Vec<String> = Vec::new();
    for id in raw.get_all("userId") {
        if !user_ids.contains(&id) {
            user_ids.push(id);
        }
    }
    user_ids.truncate(100);
    let from = ts_number(raw.get("from"));
    let to = ts_number(raw.get("to"));
    let in_range = !user_ids.is_empty()
        && ts_integer_in(from, i64::MIN / 4, i64::MAX / 4).is_some()
        && ts_integer_in(to, i64::MIN / 4, i64::MAX / 4).is_some()
        && to > from
        && to - from <= MAX_AVAILABILITY_MS as f64;
    if !in_range {
        return Err(availability_range());
    }
    Ok(CalendarReadKind::Availability {
        user_ids,
        from: from as i64,
        to: to as i64,
    })
}

/// Mirror of the retained hierarchy route coercion plus the service page
/// validation (`VALIDATION_FAILED` "Invalid people page.").
fn parse_hierarchy(raw: &RawQuery) -> Result<CalendarReadKind, BusinessError> {
    let cursor = match raw.get("cursor") {
        None => Some(0),
        Some(_) => ts_integer_in(ts_number(raw.get("cursor")), 0, 10_000),
    };
    let limit = match raw.get("limit") {
        None => Some(200),
        Some(_) => ts_integer_in(ts_number(raw.get("limit")), 1, 200),
    };
    let (Some(cursor), Some(limit)) = (cursor, limit) else {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Invalid people page.",
        ));
    };
    Ok(CalendarReadKind::Hierarchy {
        cursor,
        search: raw.get("search").unwrap_or_default().to_owned(),
        limit,
    })
}

fn target<'a>(
    state: &'a CalendarHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CalendarHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn dispatch(
    state: Arc<CalendarHttpState>,
    slug: String,
    kind: CalendarReadKind,
    headers: HeaderMap,
) -> Result<CalendarHttpReadReply, BusinessError> {
    let target = target(&state, &headers, &slug)?;
    target
        .backend
        .read(CalendarHttpReadRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: &headers,
            kind,
        })
        .await
}

fn wrong_reply() -> BusinessError {
    BusinessError::invalid(
        "CALENDAR_HTTP_RESPONSE_INVALID",
        "The native calendar reader returned the wrong shape.",
    )
}

fn raw_query(request: &Request) -> RawQuery {
    RawQuery::from_uri(request.uri().to_string().as_str())
}

pub async fn read_data(
    State(state): State<Arc<CalendarHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let kind = match parse_calendar_query(&raw_query(&request), None) {
        Ok(input) => CalendarReadKind::Data(Box::new(input)),
        Err(error) => return error_response(error),
    };
    respond(state, slug, kind, headers).await
}

pub async fn read_appointments(
    State(state): State<Arc<CalendarHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let kind = match parse_calendar_query(&raw_query(&request), Some("appointments")) {
        Ok(input) => CalendarReadKind::Data(Box::new(input)),
        Err(error) => return error_response(error),
    };
    respond(state, slug, kind, headers).await
}

pub async fn read_announcements(
    State(state): State<Arc<CalendarHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let raw = raw_query(&request);
    let kind = if raw.get("published") == Some("true") {
        CalendarReadKind::PublishedAnnouncements
    } else {
        match parse_calendar_query(&raw, Some("announcements")) {
            Ok(input) => CalendarReadKind::Data(Box::new(input)),
            Err(error) => return error_response(error),
        }
    };
    respond(state, slug, kind, headers).await
}

pub async fn read_availability(
    State(state): State<Arc<CalendarHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let kind = match parse_availability(&raw_query(&request)) {
        Ok(kind) => kind,
        Err(error) => return error_response(error),
    };
    respond(state, slug, kind, headers).await
}

pub async fn read_hierarchy(
    State(state): State<Arc<CalendarHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let kind = match parse_hierarchy(&raw_query(&request)) {
        Ok(kind) => kind,
        Err(error) => return error_response(error),
    };
    respond(state, slug, kind, headers).await
}

/// Catch-all GET delegate: known single-segment subpaths dispatch to the
/// same sibling handlers as the explicit routes registered above (which
/// keeps trailing-slash and matcher-fallthrough requests on the real
/// calendar read dispatch instead of a placeholder 404), while every
/// other subpath at any depth fails closed with the retained 404
/// envelope, exactly like the TypeScript `[...path]` GET handler.
/// Unregistered Holdings fail closed first, as on every sibling router.
pub async fn read_unknown(
    State(state): State<Arc<CalendarHttpState>>,
    Path((slug, rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    if let Err(error) = target(&state, request.headers(), &slug) {
        return error_response(error);
    }
    let segments: Vec<&str> = rest
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    match segments.as_slice() {
        [] => read_data(State(state), Path(slug), request).await,
        ["availability"] => read_availability(State(state), Path(slug), request).await,
        ["announcements"] => read_announcements(State(state), Path(slug), request).await,
        ["appointments"] => read_appointments(State(state), Path(slug), request).await,
        ["hierarchy"] => read_hierarchy(State(state), Path(slug), request).await,
        _ => error_response(calendar_not_found()),
    }
}

async fn respond(
    state: Arc<CalendarHttpState>,
    slug: String,
    kind: CalendarReadKind,
    headers: HeaderMap,
) -> Response {
    let expected_data = matches!(kind, CalendarReadKind::Data(_));
    let expected_availability = matches!(kind, CalendarReadKind::Availability { .. });
    let expected_hierarchy = matches!(kind, CalendarReadKind::Hierarchy { .. });
    let expected_published = matches!(kind, CalendarReadKind::PublishedAnnouncements);
    match dispatch(state, slug, kind, headers).await {
        Ok(CalendarHttpReadReply::Data(value)) if expected_data => bounded(value),
        Ok(CalendarHttpReadReply::Availability(value)) if expected_availability => bounded(value),
        Ok(CalendarHttpReadReply::Hierarchy(value)) if expected_hierarchy => bounded(value),
        Ok(CalendarHttpReadReply::PublishedAnnouncements(value)) if expected_published => {
            bounded(value)
        }
        Ok(_) => error_response(wrong_reply()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{
        StatusCode,
        body::{Body, to_bytes},
    };
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeBackend {
        kinds: Mutex<Vec<CalendarReadKind>>,
        failure: Option<BusinessError>,
        reply: Option<CalendarHttpReadReply>,
    }

    impl CalendarHttpBackend for FakeBackend {
        fn read<'a>(
            &'a self,
            request: CalendarHttpReadRequest<'a>,
        ) -> CalendarHttpFuture<'a, CalendarHttpReadReply> {
            let kind = request.kind.clone();
            self.kinds.lock().unwrap().push(kind.clone());
            let failure = self.failure.clone();
            let reply = self.reply.clone();
            Box::pin(async move {
                if let Some(error) = failure {
                    return Err(error);
                }
                Ok(match reply {
                    Some(reply) => reply,
                    None => match kind {
                        CalendarReadKind::Availability { .. } => {
                            CalendarHttpReadReply::Availability(
                                json!({"intervals": [], "from": 0, "to": 86400000}),
                            )
                        }
                        CalendarReadKind::Hierarchy { .. } => {
                            CalendarHttpReadReply::Hierarchy(json!({"nodes": []}))
                        }
                        CalendarReadKind::PublishedAnnouncements => {
                            CalendarHttpReadReply::PublishedAnnouncements(
                                json!({"items": [], "sources": []}),
                            )
                        }
                        CalendarReadKind::Data(_) => {
                            CalendarHttpReadReply::Data(json!({"items": []}))
                        }
                    },
                })
            })
        }
    }

    fn make_target(backend: Arc<FakeBackend>) -> CalendarHttpTarget {
        CalendarHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    fn state(target: CalendarHttpTarget) -> Arc<CalendarHttpState> {
        Arc::new(CalendarHttpState::new(vec![target]).unwrap())
    }

    fn get(uri: &str) -> Request {
        Request::builder()
            .method("GET")
            .uri(uri)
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
        let mut target = make_target(backend.clone());
        target.origin = "http://acme.example.test".into();
        assert!(calendar_router(vec![target]).is_err());
        let dup = || make_target(Arc::new(FakeBackend::default()));
        assert!(calendar_router(vec![make_target(backend.clone()), dup()]).is_err());
        assert!(calendar_router(vec![make_target(backend)]).is_ok());
    }

    #[test]
    fn ts_number_matches_javascript_number_coercion() {
        assert_eq!(ts_number(None), 0.0);
        assert_eq!(ts_number(Some("")), 0.0);
        assert_eq!(ts_number(Some(" 5 ")), 5.0);
        assert_eq!(ts_number(Some("0x10")), 16.0);
        assert_eq!(ts_number(Some("1e3")), 1000.0);
        assert!(ts_number(Some("abc")).is_nan());
        assert!(ts_number(Some("-0x10")).is_nan());
        assert!(ts_number(Some("inf")).is_nan());
        assert_eq!(ts_number(Some("Infinity")), f64::INFINITY);
        assert_eq!(ts_integer_in(5.0, 0, 10), Some(5));
        assert_eq!(ts_integer_in(5.5, 0, 10), None);
        assert_eq!(ts_integer_in(f64::NAN, 0, 10), None);
    }

    #[test]
    fn iso_dates_require_real_calendar_days() {
        assert!(is_iso_date("2026-02-28"));
        assert!(is_iso_date("2028-02-29"));
        assert!(!is_iso_date("2026-02-29"));
        assert!(!is_iso_date("2026-13-01"));
        assert!(!is_iso_date("2026-2-28"));
        assert!(!is_iso_date("20260228"));
    }

    #[tokio::test]
    async fn base_data_uses_retained_defaults_and_envelope() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        let response = read_data(
            State(state.clone()),
            Path("acme".into()),
            get("https://acme.example.test/api/v1/holdings/acme/calendar"),
        )
        .await;
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["items"], json!([]));
        let kinds = backend.kinds.lock().unwrap();
        let CalendarReadKind::Data(input) = &kinds[0] else {
            panic!("expected Data kind");
        };
        assert_eq!(input.date, None);
        assert_eq!(input.view, "week");
        assert_eq!(input.hierarchy, "organization");
        assert_eq!(input.mode, None);
        assert_eq!(input.person, None);
        assert_eq!(input.search, "");
        assert_eq!(input.layers.len(), 17);
        assert_eq!(input.layers[0], "support");
        assert_eq!(input.layers[16], "lifecycle");
        assert_eq!(input.timezone, "Asia/Bangkok");
        assert_eq!(input.cursor, 0);
        assert_eq!(input.limit, 100);
        // Unregistered holding fails closed before the backend.
        let response = read_data(
            State(state),
            Path("other".into()),
            get("https://acme.example.test/api/v1/holdings/other/calendar"),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn appointments_and_announcements_override_layers() {
        let backend = Arc::new(FakeBackend {
            reply: Some(CalendarHttpReadReply::Data(json!({"items": []}))),
            ..FakeBackend::default()
        });
        let state = state(make_target(backend.clone()));
        let response = read_appointments(
            State(state.clone()),
            Path("acme".into()),
            get("https://acme.example.test/api/v1/holdings/acme/calendar/appointments?layers=bogus&view=day"),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::OK);
        let response = read_announcements(
            State(state.clone()),
            Path("acme".into()),
            get("https://acme.example.test/api/v1/holdings/acme/calendar/announcements?published=false&layers=leave"),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::OK);
        let kinds = backend.kinds.lock().unwrap();
        let CalendarReadKind::Data(first) = &kinds[0] else {
            panic!("expected Data kind");
        };
        assert_eq!(first.layers, vec!["appointments".to_owned()]);
        assert_eq!(first.view, "day");
        let CalendarReadKind::Data(second) = &kinds[1] else {
            panic!("expected Data kind");
        };
        assert_eq!(second.layers, vec!["announcements".to_owned()]);
    }

    #[tokio::test]
    async fn published_announcements_branch_precedes_data() {
        let backend = Arc::new(FakeBackend {
            reply: Some(CalendarHttpReadReply::PublishedAnnouncements(
                json!({"items": [], "sources": [{"source": "announcements", "status": "ready"}]}),
            )),
            ..FakeBackend::default()
        });
        let state = state(make_target(backend.clone()));
        let response = read_announcements(
            State(state),
            Path("acme".into()),
            get("https://acme.example.test/api/v1/holdings/acme/calendar/announcements?published=true"),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["sources"][0]["status"], "ready");
        assert_eq!(
            backend.kinds.lock().unwrap().as_slice(),
            &[CalendarReadKind::PublishedAnnouncements]
        );
    }

    #[tokio::test]
    async fn availability_dedupes_and_bounds_the_range() {
        let backend = Arc::new(FakeBackend {
            reply: Some(CalendarHttpReadReply::Availability(
                json!({"intervals": [], "from": 0, "to": 86400000}),
            )),
            ..FakeBackend::default()
        });
        let state = state(make_target(backend.clone()));
        let response = read_availability(
            State(state.clone()),
            Path("acme".into()),
            get("https://acme.example.test/api/v1/holdings/acme/calendar/availability?userId=u1&userId=u1&userId=u2&from=0&to=86400000"),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::OK);
        assert_eq!(
            backend.kinds.lock().unwrap().as_slice(),
            &[CalendarReadKind::Availability {
                user_ids: vec!["u1".into(), "u2".into()],
                from: 0,
                to: 86_400_000,
            }]
        );
        for uri in [
            "https://acme.example.test/api/v1/holdings/acme/calendar/availability",
            "https://acme.example.test/api/v1/holdings/acme/calendar/availability?userId=u1&from=abc&to=10",
            "https://acme.example.test/api/v1/holdings/acme/calendar/availability?userId=u1&from=0&to=2678400001",
            "https://acme.example.test/api/v1/holdings/acme/calendar/availability?userId=u1&from=10&to=10",
        ] {
            let response =
                read_availability(State(state.clone()), Path("acme".into()), get(uri)).await;
            let (status, value) = body(response).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{uri}");
            assert_eq!(value["error"]["code"], "AVAILABILITY_RANGE", "{uri}");
        }
        assert_eq!(backend.kinds.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn hierarchy_defaults_and_page_validation() {
        let backend = Arc::new(FakeBackend {
            reply: Some(CalendarHttpReadReply::Hierarchy(
                json!({"nodes": [], "people": [], "nextCursor": null, "selfPersonId": null}),
            )),
            ..FakeBackend::default()
        });
        let state = state(make_target(backend.clone()));
        let response = read_hierarchy(
            State(state.clone()),
            Path("acme".into()),
            get("https://acme.example.test/api/v1/holdings/acme/calendar/hierarchy"),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::OK);
        let response = read_hierarchy(
            State(state.clone()),
            Path("acme".into()),
            get("https://acme.example.test/api/v1/holdings/acme/calendar/hierarchy?cursor=5&limit=10&search=Ann"),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::OK);
        assert_eq!(
            backend.kinds.lock().unwrap().as_slice(),
            &[
                CalendarReadKind::Hierarchy {
                    cursor: 0,
                    search: String::new(),
                    limit: 200,
                },
                CalendarReadKind::Hierarchy {
                    cursor: 5,
                    search: "Ann".into(),
                    limit: 10,
                },
            ]
        );
        for uri in [
            "https://acme.example.test/api/v1/holdings/acme/calendar/hierarchy?cursor=abc",
            "https://acme.example.test/api/v1/holdings/acme/calendar/hierarchy?limit=0",
            "https://acme.example.test/api/v1/holdings/acme/calendar/hierarchy?limit=201",
            "https://acme.example.test/api/v1/holdings/acme/calendar/hierarchy?cursor=10001",
        ] {
            let response =
                read_hierarchy(State(state.clone()), Path("acme".into()), get(uri)).await;
            let (status, value) = body(response).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{uri}");
            assert_eq!(value["error"]["code"], "VALIDATION_FAILED", "{uri}");
            assert_eq!(value["error"]["message"], "Invalid people page.", "{uri}");
        }
        assert_eq!(backend.kinds.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn invalid_data_queries_fail_before_the_backend() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        for uri in [
            "https://acme.example.test/api/v1/holdings/acme/calendar?view=bogus",
            "https://acme.example.test/api/v1/holdings/acme/calendar?layers=leave,bogus",
            "https://acme.example.test/api/v1/holdings/acme/calendar?layers=",
            "https://acme.example.test/api/v1/holdings/acme/calendar?cursor=-1",
            "https://acme.example.test/api/v1/holdings/acme/calendar?limit=0",
            "https://acme.example.test/api/v1/holdings/acme/calendar?date=2026-02-30",
            "https://acme.example.test/api/v1/holdings/acme/calendar?person=bad%20id",
            "https://acme.example.test/api/v1/holdings/acme/calendar?mode=other",
        ] {
            let response = read_data(State(state.clone()), Path("acme".into()), get(uri)).await;
            let (status, value) = body(response).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{uri}");
            assert_eq!(value["error"]["code"], "VALIDATION_FAILED", "{uri}");
        }
        assert!(backend.kinds.lock().unwrap().is_empty());
        let response = read_data(
            State(state),
            Path("acme".into()),
            get("https://acme.example.test/api/v1/holdings/acme/calendar?date=2026-02-28&layers=leave,roster&cursor=0x10&limit=1e2"),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn unknown_subpath_keeps_retained_404_and_backend_errors_pass_through() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        let response = read_unknown(
            State(state.clone()),
            Path(("acme".into(), "bogus/deep".into())),
            get("https://acme.example.test/api/v1/holdings/acme/calendar/bogus/deep"),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
        assert_eq!(value["error"]["message"], "Calendar resource not found.");
        assert!(backend.kinds.lock().unwrap().is_empty());

        let denied = Arc::new(FakeBackend {
            failure: Some(BusinessError::new(
                FailureKind::Unavailable,
                "CALENDAR_DATA_UNAVAILABLE",
                "unavailable",
            )),
            ..FakeBackend::default()
        });
        let denied_state = Arc::new(CalendarHttpState::new(vec![make_target(denied)]).unwrap());
        let response = read_data(
            State(denied_state),
            Path("acme".into()),
            get("https://acme.example.test/api/v1/holdings/acme/calendar"),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "CALENDAR_DATA_UNAVAILABLE");

        let wrong = Arc::new(FakeBackend {
            reply: Some(CalendarHttpReadReply::Hierarchy(json!({}))),
            ..FakeBackend::default()
        });
        let wrong_state = Arc::new(CalendarHttpState::new(vec![make_target(wrong)]).unwrap());
        let response = read_data(
            State(wrong_state),
            Path("acme".into()),
            get("https://acme.example.test/api/v1/holdings/acme/calendar"),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "CALENDAR_HTTP_RESPONSE_INVALID");
    }

    #[tokio::test]
    async fn catchall_delegates_known_subpaths_and_fails_closed_on_unknown() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        // Known single-segment subpaths (and the bare trailing-slash
        // form) reach the backend through the sibling handlers.
        for (rest, uri) in [
            (
                "",
                "https://acme.example.test/api/v1/holdings/acme/calendar/",
            ),
            (
                "availability",
                "https://acme.example.test/api/v1/holdings/acme/calendar/availability?userId=u1&from=0&to=86400000",
            ),
            (
                "announcements",
                "https://acme.example.test/api/v1/holdings/acme/calendar/announcements?published=true",
            ),
            (
                "appointments",
                "https://acme.example.test/api/v1/holdings/acme/calendar/appointments",
            ),
            (
                "hierarchy",
                "https://acme.example.test/api/v1/holdings/acme/calendar/hierarchy?cursor=5&limit=10",
            ),
        ] {
            let response = read_unknown(
                State(state.clone()),
                Path(("acme".into(), rest.into())),
                get(uri),
            )
            .await;
            assert_eq!(body(response).await.0, StatusCode::OK, "{uri}");
        }
        {
            let kinds = backend.kinds.lock().unwrap();
            assert!(matches!(kinds[0], CalendarReadKind::Data(_)), "{kinds:?}");
            assert_eq!(
                kinds[1],
                CalendarReadKind::Availability {
                    user_ids: vec!["u1".into()],
                    from: 0,
                    to: 86_400_000,
                }
            );
            assert_eq!(kinds[2], CalendarReadKind::PublishedAnnouncements);
            let CalendarReadKind::Data(input) = &kinds[3] else {
                panic!("expected appointments Data kind");
            };
            assert_eq!(input.layers, vec!["appointments".to_owned()]);
            assert_eq!(
                kinds[4],
                CalendarReadKind::Hierarchy {
                    cursor: 5,
                    search: String::new(),
                    limit: 10,
                }
            );
        }
        // Unknown, deeper, and POST-only subpaths fail closed with the
        // retained 404 and never reach the backend.
        for rest in [
            "bogus",
            "bogus/deep",
            "availability/extra",
            "tasks",
            "shifts",
        ] {
            let called = backend.kinds.lock().unwrap().len();
            let uri = format!("https://acme.example.test/api/v1/holdings/acme/calendar/{rest}");
            let response = read_unknown(
                State(state.clone()),
                Path(("acme".into(), rest.into())),
                get(&uri),
            )
            .await;
            let (status, value) = body(response).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{rest}");
            assert_eq!(value["error"]["code"], "NOT_FOUND", "{rest}");
            assert_eq!(
                value["error"]["message"], "Calendar resource not found.",
                "{rest}"
            );
            assert_eq!(backend.kinds.lock().unwrap().len(), called, "{rest}");
        }
        // Unregistered holdings fail closed before any delegation.
        let called = backend.kinds.lock().unwrap().len();
        let response = read_unknown(
            State(state),
            Path(("other".into(), "availability".into())),
            get("https://acme.example.test/api/v1/holdings/other/calendar/availability?userId=u1&from=0&to=86400000"),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
        assert_eq!(value["error"]["message"], "Not found.");
        assert_eq!(backend.kinds.lock().unwrap().len(), called);
    }

    #[tokio::test]
    async fn router_serves_bare_trailing_slash_on_the_data_read() {
        use erpx_platform_runtime_server::public::http_support::serve;
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        async fn raw_get(addr: std::net::SocketAddr, path: &str) -> (u16, Value) {
            let request = format!(
                "GET {path} HTTP/1.1\r\nhost: acme.example.test\r\nconnection: close\r\n\r\n"
            );
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(request.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let status = text.split_whitespace().nth(1).unwrap().parse().unwrap();
            let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
            (status, serde_json::from_str(body).unwrap_or(Value::Null))
        }

        let backend = Arc::new(FakeBackend::default());
        let router = calendar_router(vec![make_target(backend.clone())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        // `/calendar/` must reach `read_data` through the router, not
        // fall to the axum plain-text 404 (the `{*rest}` catch-all
        // never matches its empty rest).
        let (status, value) = raw_get(addr, "/api/v1/holdings/acme/calendar/").await;
        assert_eq!(status, 200);
        assert_eq!(value["data"]["items"], json!([]));
        let (status, value) = raw_get(addr, "/api/v1/holdings/acme/calendar/bogus/deep").await;
        assert_eq!(status, 404);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
        assert_eq!(value["error"]["message"], "Calendar resource not found.");
        assert_eq!(backend.kinds.lock().unwrap().len(), 1);
    }
}
