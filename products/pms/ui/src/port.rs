use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use erpx_client::wire::{error_code, error_message, escape, valid_command_key};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    pub id: String,
    pub number: String,
    pub type_id: String,
    pub building: String,
    pub floor: String,
    pub cleanliness: String,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stay {
    pub id: String,
    pub state: String,
    pub guest_id: String,
    pub room_id: String,
    pub arrival: String,
    pub departure: String,
    pub adults: i64,
    pub total_minor: i64,
    pub currency: String,
    pub permissions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folio {
    pub account_id: String,
    pub state: String,
    pub due_minor: Option<i64>,
    pub advance_minor: Option<i64>,
    pub deposit_minor: Option<i64>,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestOption {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomPage {
    pub items: Vec<Room>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StayPage {
    pub items: Vec<Stay>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PmsError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for PmsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PmsError::Unauthorized => write!(f, "unauthorized"),
            PmsError::NotFound => write!(f, "not found"),
            PmsError::Unavailable(message) => write!(f, "unavailable: {message}"),
            PmsError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for PmsError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, PmsError>> + Send + 'a>>;

pub const STAY_STATUSES: &[&str] = &[
    "",
    "arrivals",
    "departures",
    "reserved",
    "in_house",
    "checked_out",
    "cancelled",
    "no_show",
    "completed",
];

pub const ROOM_STATUSES: &[&str] = &["", "dirty", "clean", "inspected"];

pub fn parse_day(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year = value.get(0..4)?.parse::<i64>().ok()?;
    let month = value.get(5..7)?.parse::<i64>().ok()?;
    let day = value.get(8..10)?.parse::<i64>().ok()?;
    if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 0,
    }
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = (if year >= 0 { year } else { year - 399 }) / 400;
    let year_of_era = year - era * 400;
    let month_prime = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146097 + day_of_era - 719468
}

pub fn valid_range(from: &str, to: &str) -> bool {
    match (parse_day(from), parse_day(to)) {
        (Some(from), Some(to)) => from <= to && to - from <= 93,
        _ => false,
    }
}

pub fn nights_between(arrival: &str, departure: &str) -> Option<i64> {
    let from = parse_day(arrival)?;
    let to = parse_day(departure)?;
    Some(to - from)
}

fn check_range(from: &Option<String>, to: &Option<String>) -> Result<(), PmsError> {
    match (from, to) {
        (None, None) => Ok(()),
        (Some(from), Some(to)) if valid_range(from, to) => Ok(()),
        _ => Err(PmsError::Invalid(
            "choose both dates as a range of at most 93 days, first on or before second"
                .to_owned(),
        )),
    }
}

fn check_len(value: &str, max: usize) -> Result<(), PmsError> {
    if value.chars().count() > max {
        return Err(PmsError::Invalid("filter text is too long".to_owned()));
    }
    Ok(())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StayFilter {
    pub status: String,
    pub q: String,
    pub from: Option<String>,
    pub to: Option<String>,
}

impl StayFilter {
    pub fn new(
        status: String,
        q: String,
        from: Option<String>,
        to: Option<String>,
    ) -> Result<Self, PmsError> {
        if !STAY_STATUSES.contains(&status.as_str()) {
            return Err(PmsError::Invalid("unknown stay status".to_owned()));
        }
        let q = q.trim().to_owned();
        check_len(&q, 200)?;
        check_range(&from, &to)?;
        Ok(Self { status, q, from, to })
    }

    pub fn is_default(&self) -> bool {
        self.status.is_empty()
            && self.q.is_empty()
            && self.from.is_none()
            && self.to.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomFilter {
    pub status: String,
    pub q: String,
    pub building: String,
    pub floor: String,
    pub type_id: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

impl RoomFilter {
    pub fn new(
        status: String,
        q: String,
        building: String,
        floor: String,
        type_id: Option<String>,
        from: Option<String>,
        to: Option<String>,
    ) -> Result<Self, PmsError> {
        if !ROOM_STATUSES.contains(&status.as_str()) {
            return Err(PmsError::Invalid("unknown room status".to_owned()));
        }
        let q = q.trim().to_owned();
        let building = building.trim().to_owned();
        let floor = floor.trim().to_owned();
        let type_id = type_id.filter(|value| !value.is_empty());
        check_len(&q, 200)?;
        check_len(&building, 120)?;
        check_len(&floor, 40)?;
        if let Some(value) = &type_id {
            check_len(value, 200)?;
        }
        check_range(&from, &to)?;
        Ok(Self {
            status,
            q,
            building,
            floor,
            type_id,
            from,
            to,
        })
    }

    pub fn is_default(&self) -> bool {
        self.status.is_empty()
            && self.q.is_empty()
            && self.building.is_empty()
            && self.floor.is_empty()
            && self.type_id.is_none()
            && self.from.is_none()
            && self.to.is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StayAction {
    CheckIn,
    PreviewCheckout,
    CheckOut { late_fee_minor: i64, reason: String },
    Cancel { reason: String },
    NoShow { reason: String },
    AssignRoom { room_id: String, reason: String },
    MoveRoom { room_id: String, reason: String },
    ChangeGuest { guest_id: String },
}

impl StayAction {
    pub fn operation(&self) -> &'static str {
        match self {
            StayAction::CheckIn => "stay.check_in",
            StayAction::PreviewCheckout => "stay.preview_checkout",
            StayAction::CheckOut { .. } => "stay.check_out",
            StayAction::Cancel { .. } => "stay.cancel",
            StayAction::NoShow { .. } => "stay.no_show",
            StayAction::AssignRoom { .. } => "stay.assign",
            StayAction::MoveRoom { .. } => "stay.move",
            StayAction::ChangeGuest { .. } => "stay.guest",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StayIntent {
    pub stay_id: String,
    pub action: StayAction,
    pub key: String,
}

pub const MAX_LATE_FEE_MINOR: i64 = 99_999_999_999;

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && !value.chars().any(char::is_control)
}

fn valid_room_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

pub fn can_check_in(state: &str) -> bool {
    state == "reserved"
}

pub fn can_checkout(state: &str) -> bool {
    state == "in_house"
}

pub fn can_cancel(state: &str) -> bool {
    state == "reserved"
}

pub fn can_no_show(state: &str) -> bool {
    state == "reserved"
}

pub fn can_assign_room(state: &str) -> bool {
    state == "reserved"
}

pub fn can_move_room(state: &str) -> bool {
    state == "in_house"
}

pub fn can_change_guest(state: &str) -> bool {
    state == "reserved" || state == "in_house"
}

pub fn can_frontdesk(permissions: &[String]) -> bool {
    permissions.iter().any(|permission| permission == "pms.frontdesk")
}

pub fn parse_minor(value: &str) -> Option<i64> {
    let text = value.trim();
    if text.is_empty() {
        return Some(0);
    }
    let (whole, frac) = match text.split_once('.') {
        Some((whole, frac)) => (whole, frac),
        None => (text, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || frac.len() > 2
        || !frac.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let frac: i64 = if frac.is_empty() {
        0
    } else if frac.len() == 1 {
        frac.parse::<i64>().ok()? * 10
    } else {
        frac.parse().ok()?
    };
    let minor = whole.checked_mul(100)?.checked_add(frac)?;
    if minor > MAX_LATE_FEE_MINOR {
        return None;
    }
    Some(minor)
}

fn room_input(
    stay_id: &str,
    room_id: &str,
    reason: &str,
    stay_version: Option<i64>,
) -> Result<Value, PmsError> {
    if !valid_room_id(room_id) {
        return Err(PmsError::Invalid("choose a room for this stay".into()));
    }
    let reason = reason.trim();
    if reason.chars().count() > 2000 {
        return Err(PmsError::Invalid(
            "reason is too long (up to 2000 characters)".into(),
        ));
    }
    let mut input = serde_json::json!({
        "id": stay_id,
        "roomId": room_id,
        "reason": reason,
    });
    if let Some(version) = stay_version {
        input["expectedStayVersion"] = Value::from(version);
    }
    Ok(input)
}

fn void_input(
    stay_id: &str,
    reason: &str,
    stay_version: Option<i64>,
    message: &str,
) -> Result<Value, PmsError> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 2000 {
        return Err(PmsError::Invalid(message.into()));
    }
    let mut input = serde_json::json!({"id": stay_id, "reason": reason});
    if let Some(version) = stay_version {
        input["expectedVersion"] = Value::from(version);
    }
    Ok(input)
}

pub fn build_stay_command(
    property_id: &str,
    property_version: i64,
    stay_version: Option<i64>,
    intent: &StayIntent,
) -> Result<Value, PmsError> {
    if !valid_id(property_id) || property_version < 1 {
        return Err(bad("missing hotel version in PMS response"));
    }
    if stay_version.is_some_and(|version| version < 1) {
        return Err(bad("missing stay version in PMS response"));
    }
    if !valid_id(&intent.stay_id) {
        return Err(PmsError::Invalid("stay id is required".into()));
    }
    if !valid_command_key(&intent.key) {
        return Err(PmsError::Invalid(
            "this action could not start safely".into(),
        ));
    }
    let input = match &intent.action {
        StayAction::CheckIn | StayAction::PreviewCheckout => {
            serde_json::json!({ "id": intent.stay_id })
        }
        StayAction::CheckOut {
            late_fee_minor,
            reason,
        } => {
            if !(0..=MAX_LATE_FEE_MINOR).contains(late_fee_minor) {
                return Err(PmsError::Invalid(
                    "late fee is outside the allowed range".into(),
                ));
            }
            let reason = reason.trim();
            if reason.chars().count() > 2000 {
                return Err(PmsError::Invalid(
                    "reason is too long (up to 2000 characters)".into(),
                ));
            }
            serde_json::json!({
                "id": intent.stay_id,
                "lateFee": late_fee_minor,
                "reason": reason,
            })
        }
        StayAction::AssignRoom { room_id, reason } => {
            room_input(&intent.stay_id, room_id, reason, stay_version)?
        }
        StayAction::MoveRoom { room_id, reason } => {
            room_input(&intent.stay_id, room_id, reason, stay_version)?
        }
        StayAction::ChangeGuest { guest_id } => {
            if !valid_id(guest_id) {
                return Err(PmsError::Invalid("choose a guest for this stay".into()));
            }
            serde_json::json!({
                "id": intent.stay_id,
                "guestId": guest_id,
            })
        }
        StayAction::Cancel { reason } => void_input(
            &intent.stay_id,
            reason,
            stay_version,
            "give a cancellation reason (up to 2000 characters)",
        )?,
        StayAction::NoShow { reason } => void_input(
            &intent.stay_id,
            reason,
            stay_version,
            "give a no-show reason (up to 2000 characters)",
        )?,
    };
    Ok(serde_json::json!({
        "operation": intent.action.operation(),
        "propertyId": property_id,
        "expectedVersion": property_version,
        "input": input,
    }))
}

pub trait PmsPort: Send + Sync {
    fn list_rooms<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, RoomPage>;
    fn get_room<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Room>>;
    fn list_stays<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, StayPage>;
    fn get_stay<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Stay>>;
    fn get_folio<'a>(&'a self, stay_id: &'a str) -> Fut<'a, Option<Folio>> {
        Box::pin(async move {
            let _ = stay_id;
            Err(PmsError::Invalid(
                "folio is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_guests<'a>(&'a self, stay_id: &'a str) -> Fut<'a, Vec<GuestOption>> {
        Box::pin(async move {
            let _ = stay_id;
            Err(PmsError::Invalid(
                "guest choices are not supported by this port".to_owned(),
            ))
        })
    }
    fn stay_action<'a>(&'a self, intent: &'a StayIntent) -> Fut<'a, Value> {
        Box::pin(async move {
            let _ = intent;
            Err(PmsError::Invalid(
                "stay actions are not supported by this port".to_owned(),
            ))
        })
    }
    fn list_stays_in<'a>(
        &'a self,
        filter: &'a StayFilter,
        cursor: Option<&'a str>,
    ) -> Fut<'a, StayPage> {
        Box::pin(async move {
            if filter.is_default() {
                self.list_stays(cursor).await
            } else {
                Err(PmsError::Invalid(
                    "stay filters are not supported by this port".to_owned(),
                ))
            }
        })
    }
    fn list_rooms_in<'a>(
        &'a self,
        filter: &'a RoomFilter,
        cursor: Option<&'a str>,
    ) -> Fut<'a, RoomPage> {
        Box::pin(async move {
            if filter.is_default() {
                self.list_rooms(cursor).await
            } else {
                Err(PmsError::Invalid(
                    "room filters are not supported by this port".to_owned(),
                ))
            }
        })
    }
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpPmsPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpPmsPort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            slug: holding_slug.into(),
            headers,
            context: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self
            .headers
            .iter()
            .filter(|(name, _)| {
                !CTX_HEADERS
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(name))
            })
            .cloned()
            .collect();
        if let Some(context) = &self.context {
            out.push((CTX_HEADERS[0].to_owned(), context.company().to_owned()));
            out.push((CTX_HEADERS[1].to_owned(), context.assignment().to_owned()));
            out.push((
                CTX_HEADERS[2].to_owned(),
                context.revision().to_string(),
            ));
            out.push((
                CTX_HEADERS[3].to_owned(),
                context.assignment_version().to_string(),
            ));
            if let Some(branch) = context.branch() {
                out.push((CTX_HEADERS[4].to_owned(), branch.to_owned()));
            }
            if let Some(department) = context.department() {
                out.push((CTX_HEADERS[5].to_owned(), department.to_owned()));
            }
        }
        if !out
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
        {
            out.push(("accept".to_owned(), "application/json".to_owned()));
        }
        out
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/pms{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn send(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(FetchError::Transport)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, PmsError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, PmsError> {
        match self.send(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(FetchError::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(error) => Err(error.into_error()),
        }
    }

    fn detail_body(&self, id: &str) -> Result<Value, PmsError> {
        let suffix = format!("?view=detail&id={}", escape(id));
        let reply = self.get(&suffix)?;
        data_of(&reply.body)
    }

    fn detail_opt(&self, id: &str) -> Result<Option<Value>, PmsError> {
        let suffix = format!("?view=detail&id={}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["PMS_RECORD_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        match snapshot_of(&data)? {
            Some(_) => Ok(Some(data)),
            None => Ok(None),
        }
    }

    fn post(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, PmsError> {
        if self.slug.is_empty() {
            return Err(PmsError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
        });
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(PmsError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let message =
            error_message(&reply.body).unwrap_or_else(|| format!("http {}", reply.status));
        Err(match reply.status {
            401 | 403 => PmsError::Unauthorized,
            404 => PmsError::NotFound,
            400 | 409 | 422 => PmsError::Invalid(message),
            _ => PmsError::Unavailable(message),
        })
    }

    fn stay_facts(&self, id: &str) -> Result<(String, i64, i64), PmsError> {
        let data = self.detail_body(id)?;
        let Some(snapshot) = snapshot_of(&data)? else {
            return Err(bad("missing snapshot in PMS response"));
        };
        let property = snapshot
            .get("property")
            .filter(|value| value.is_object())
            .ok_or_else(|| bad("missing property in PMS response"))?;
        let property_id = property
            .get("id")
            .and_then(Value::as_str)
            .filter(|value| valid_id(value))
            .ok_or_else(|| bad("missing property id in PMS response"))?
            .to_owned();
        let property_version = property
            .get("version")
            .and_then(Value::as_i64)
            .filter(|version| *version >= 1)
            .ok_or_else(|| bad("missing property version in PMS response"))?;
        let row = records_of(snapshot)?
            .iter()
            .find(|row| {
                row.get("kind").and_then(Value::as_str) == Some("stay")
                    && row.get("id").and_then(Value::as_str) == Some(id)
            })
            .ok_or_else(|| bad("selected stay missing from PMS response"))?;
        let stay_version = row
            .get("version")
            .and_then(Value::as_i64)
            .filter(|version| *version >= 1)
            .ok_or_else(|| bad("missing stay version in PMS response"))?;
        Ok((property_id, property_version, stay_version))
    }
}

enum FetchError {
    Transport(String),
    Http {
        status: u16,
        code: Option<String>,
        message: String,
    },
    Invalid(String),
}

impl FetchError {
    fn into_error(self) -> PmsError {
        match self {
            FetchError::Transport(message) => PmsError::Unavailable(message),
            FetchError::Invalid(message) => PmsError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 | 403 => PmsError::Unauthorized,
                404 => PmsError::NotFound,
                400 | 422 => PmsError::Invalid(message),
                _ => PmsError::Unavailable(message),
            },
        }
    }
}

fn bad(message: &str) -> PmsError {
    PmsError::Unavailable(message.to_owned())
}

fn data_of(body: &str) -> Result<Value, PmsError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| PmsError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| PmsError::Unavailable("missing data envelope".into()))
}

struct Meta {
    ids: Vec<String>,
    page: u32,
    has_next: bool,
}

fn snapshot_of(data: &Value) -> Result<Option<&Value>, PmsError> {
    let snapshot = data
        .get("snapshot")
        .ok_or_else(|| bad("missing snapshot in PMS response"))?;
    if snapshot.is_null() {
        return Ok(None);
    }
    if !snapshot.is_object() {
        return Err(bad("malformed snapshot in PMS response"));
    }
    Ok(Some(snapshot))
}

fn meta_of(snapshot: &Value) -> Result<Meta, PmsError> {
    let meta = snapshot
        .get("listMeta")
        .filter(|value| !value.is_null())
        .ok_or_else(|| bad("missing listMeta in PMS response"))?;
    if !meta.is_object() {
        return Err(bad("malformed listMeta in PMS response"));
    }
    let ids = meta
        .get("ids")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing ids in PMS response"))?
        .iter()
        .map(|value| {
            value
                .as_str()
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| bad("malformed id in PMS response"))
        })
        .collect::<Result<Vec<String>, PmsError>>()?;
    let page = meta
        .get("page")
        .and_then(Value::as_u64)
        .and_then(|page| u32::try_from(page).ok())
        .ok_or_else(|| bad("missing page in PMS response"))?;
    let has_next = meta
        .get("hasNext")
        .and_then(Value::as_bool)
        .ok_or_else(|| bad("missing hasNext in PMS response"))?;
    Ok(Meta {
        ids,
        page,
        has_next,
    })
}

fn next_cursor_of(meta: &Meta) -> Result<Option<String>, PmsError> {
    if !meta.has_next {
        return Ok(None);
    }
    meta.page
        .checked_add(1)
        .map(|page| Some(page.to_string()))
        .ok_or_else(|| bad("malformed page in PMS response"))
}

fn records_of(snapshot: &Value) -> Result<&Vec<Value>, PmsError> {
    snapshot
        .get("records")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing records in PMS response"))
}

fn row_by_id<'a>(snapshot: &'a Value, id: &str) -> Result<Option<&'a Value>, PmsError> {
    Ok(records_of(snapshot)?
        .iter()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(id)))
}

fn row_kind(row: &Value) -> Result<&str, PmsError> {
    if !row.is_object() {
        return Err(bad("malformed record in PMS response"));
    }
    row.get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("missing kind in PMS response"))
}

fn req_id(row: &Value) -> Result<String, PmsError> {
    row.get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| bad("missing id in PMS response"))
}

fn req_data(row: &Value) -> Result<&Value, PmsError> {
    let data = row
        .get("data")
        .ok_or_else(|| bad("missing data in PMS record"))?;
    if !data.is_object() {
        return Err(bad("malformed data in PMS record"));
    }
    Ok(data)
}

fn req_text<'a>(
    data: &'a Value,
    keys: &[&str],
    non_empty: bool,
    what: &str,
) -> Result<&'a str, PmsError> {
    for key in keys {
        if let Some(value) = data.get(*key) {
            let text = value
                .as_str()
                .ok_or_else(|| bad(&format!("malformed {what} in PMS response")))?;
            if non_empty && text.trim().is_empty() {
                return Err(bad(&format!("missing {what} in PMS response")));
            }
            return Ok(text);
        }
    }
    Err(bad(&format!("missing {what} in PMS response")))
}

fn page_of<T: Clone>(
    items: Vec<T>,
    meta: &Meta,
    key: impl Fn(&T) -> &str,
) -> Result<Vec<T>, PmsError> {
    let mut out = Vec::with_capacity(meta.ids.len());
    for id in &meta.ids {
        match items.iter().find(|item| key(item) == id.as_str()) {
            Some(item) => out.push(item.clone()),
            None => return Err(bad("list id missing from PMS records")),
        }
    }
    Ok(out)
}

fn room_of(row: &Value) -> Result<Room, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    let active = data
        .get("active")
        .and_then(Value::as_bool)
        .ok_or_else(|| bad("missing active in PMS room response"))?;
    Ok(Room {
        id,
        number: req_text(data, &["number"], true, "room number")?.to_owned(),
        type_id: req_text(data, &["typeId"], true, "room type")?.to_owned(),
        building: req_text(data, &["building"], false, "building")?.to_owned(),
        floor: req_text(data, &["floor"], false, "floor")?.to_owned(),
        cleanliness: req_text(data, &["cleanliness", "state"], true, "cleanliness")?.to_owned(),
        active,
    })
}

fn rooms_of(snapshot: &Value) -> Result<Vec<Room>, PmsError> {
    let mut rooms = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "room" {
            rooms.push(room_of(row)?);
        }
    }
    Ok(rooms)
}

fn stay_total(data: &Value) -> Result<i64, PmsError> {
    let nights = data
        .get("prices")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing prices in PMS stay response"))?;
    let mut total: i64 = 0;
    for night in nights {
        if !night.is_object() {
            return Err(bad("malformed price night in PMS stay response"));
        }
        let amount = match night.get("total") {
            Some(value) => value
                .as_i64()
                .ok_or_else(|| bad("malformed total in PMS stay response"))?,
            None => {
                let part = |key: &str| {
                    night
                        .get(key)
                        .and_then(Value::as_i64)
                        .ok_or_else(|| bad("missing price part in PMS stay response"))
                };
                let parts = part("net")?
                    .checked_add(part("service")?)
                    .ok_or_else(|| bad("malformed total in PMS stay response"))?;
                parts
                    .checked_add(part("tax")?)
                    .ok_or_else(|| bad("malformed total in PMS stay response"))?
            }
        };
        total = total
            .checked_add(amount)
            .ok_or_else(|| bad("malformed total in PMS stay response"))?;
    }
    Ok(total)
}

fn permissions_of(data: &Value) -> Result<Vec<String>, PmsError> {
    match data.get("permissions") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => {
            let mut out = Vec::with_capacity(list.len());
            for permission in list {
                out.push(
                    permission
                        .as_str()
                        .ok_or_else(|| bad("malformed permissions in PMS response"))?
                        .to_owned(),
                );
            }
            Ok(out)
        }
        Some(_) => Err(bad("malformed permissions in PMS response")),
    }
}

fn stay_of(row: &Value, currency: &str, permissions: &[String]) -> Result<Stay, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    let adults = data
        .get("adults")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("missing adults in PMS stay response"))?;
    Ok(Stay {
        id,
        state: req_text(data, &["state", "status"], true, "stay state")?.to_owned(),
        guest_id: req_text(data, &["guestId"], true, "guest")?.to_owned(),
        room_id: req_text(data, &["roomId"], false, "room")?.to_owned(),
        arrival: req_text(data, &["arrival"], true, "arrival")?.to_owned(),
        departure: req_text(data, &["departure"], true, "departure")?.to_owned(),
        adults,
        total_minor: stay_total(data)?,
        currency: currency.to_owned(),
        permissions: permissions.to_vec(),
    })
}

fn currency_of(snapshot: &Value) -> Option<String> {
    snapshot
        .get("property")?
        .get("config")?
        .get("currency")?
        .as_str()
        .filter(|currency| !currency.trim().is_empty())
        .map(str::to_owned)
}

fn stays_of(snapshot: &Value, permissions: &[String]) -> Result<Vec<Stay>, PmsError> {
    let mut stays = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "stay" {
            let currency =
                currency_of(snapshot).ok_or_else(|| bad("missing currency in PMS response"))?;
            stays.push(stay_of(row, &currency, permissions)?);
        }
    }
    Ok(stays)
}

fn folio_amount(data: &Value, key: &str) -> Result<i64, PmsError> {
    data.get(key)
        .and_then(Value::as_i64)
        .filter(|amount| (0..=MAX_LATE_FEE_MINOR).contains(amount))
        .ok_or_else(|| bad("missing folio amount in PMS response"))
}

fn folio_of(snapshot: &Value, data: &Value, stay_id: &str) -> Result<Option<Folio>, PmsError> {
    let mut account_id: Option<String> = None;
    for row in records_of(snapshot)? {
        if row_kind(row)? == "stay" && row.get("id").and_then(Value::as_str) == Some(stay_id) {
            account_id = Some(
                row.get("data")
                    .and_then(|record| record.get("guestAccountId"))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_default(),
            );
            break;
        }
    }
    let Some(account_id) = account_id.filter(|id| !id.is_empty()) else {
        return Ok(None);
    };
    let mut found: Option<&Value> = None;
    for row in records_of(snapshot)? {
        if row_kind(row)? == "guest_account"
            && row.get("id").and_then(Value::as_str) == Some(account_id.as_str())
        {
            found = Some(row);
            break;
        }
    }
    let Some(row) = found else {
        return Ok(None);
    };
    let row_data = req_data(row)?;
    let state = req_text(row_data, &["state"], true, "folio state")?.to_owned();
    let permissions = permissions_of(data)?;
    let financial = permissions
        .iter()
        .any(|perm| matches!(perm.as_str(), "pms.cashier" | "pms.reports"));
    let (due_minor, advance_minor, deposit_minor) = if financial {
        (
            Some(folio_amount(row_data, "due")?),
            Some(folio_amount(row_data, "advance")?),
            Some(folio_amount(row_data, "deposit")?),
        )
    } else {
        (None, None, None)
    };
    Ok(Some(Folio {
        account_id,
        state,
        due_minor,
        advance_minor,
        deposit_minor,
        currency: currency_of(snapshot)
            .ok_or_else(|| bad("missing currency in PMS response"))?
            .to_owned(),
    }))
}

fn guests_of(snapshot: &Value) -> Result<Vec<GuestOption>, PmsError> {
    let mut guests: Vec<GuestOption> = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? != "guest" {
            continue;
        }
        let id = req_id(row)?;
        if guests.iter().any(|guest| guest.id == id) {
            continue;
        }
        let data = req_data(row)?;
        let name = match data.get("name") {
            Some(Value::String(name)) if !name.trim().is_empty() => name.trim().to_owned(),
            Some(Value::String(_)) | None => id.clone(),
            Some(_) => return Err(bad("malformed guest name in PMS response")),
        };
        guests.push(GuestOption { id, name });
    }
    guests.sort_by(|left, right| left.name.cmp(&right.name).then_with(|| left.id.cmp(&right.id)));
    Ok(guests)
}

fn page_suffix(path: &str, cursor: Option<&str>) -> Result<String, PmsError> {
    match cursor {
        Some(cursor) if !cursor.is_empty() => {
            let page: u32 = cursor
                .parse()
                .map_err(|_| PmsError::Invalid("invalid page cursor".into()))?;
            Ok(format!("{path}?page={page}"))
        }
        _ => Ok(path.to_owned()),
    }
}

fn page_param(cursor: Option<&str>) -> Result<Option<String>, PmsError> {
    match cursor {
        Some(cursor) if !cursor.is_empty() => {
            let page: u32 = cursor
                .parse()
                .map_err(|_| PmsError::Invalid("invalid page cursor".into()))?;
            Ok(Some(page.to_string()))
        }
        _ => Ok(None),
    }
}

pub fn page_no(cursor: Option<&str>) -> u32 {
    match cursor {
        Some(cursor) => cursor
            .parse::<u32>()
            .ok()
            .map_or(1, |page| page.saturating_add(1)),
        None => 1,
    }
}

pub fn prev_cursor(cursor: Option<&str>) -> Option<String> {
    match cursor.and_then(|value| value.parse::<u32>().ok()) {
        Some(page) if page > 1 => Some((page - 1).to_string()),
        _ => None,
    }
}

fn suffix(path: &str, params: Vec<String>) -> String {
    if params.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{}", params.join("&"))
    }
}

fn stay_suffix(filter: &StayFilter, cursor: Option<&str>) -> Result<String, PmsError> {
    let mut params = Vec::new();
    if !filter.status.is_empty() {
        params.push(format!("status={}", escape(&filter.status)));
    }
    if !filter.q.is_empty() {
        params.push(format!("q={}", escape(&filter.q)));
    }
    if let Some(from) = &filter.from {
        params.push(format!("from={}", escape(from)));
    }
    if let Some(to) = &filter.to {
        params.push(format!("to={}", escape(to)));
    }
    if let Some(page) = page_param(cursor)? {
        params.push(format!("page={page}"));
    }
    Ok(suffix("/front-desk", params))
}

fn room_suffix(filter: &RoomFilter, cursor: Option<&str>) -> Result<String, PmsError> {
    let mut params = Vec::new();
    if !filter.status.is_empty() {
        params.push(format!("status={}", escape(&filter.status)));
    }
    if !filter.q.is_empty() {
        params.push(format!("q={}", escape(&filter.q)));
    }
    if !filter.building.is_empty() {
        params.push(format!("building={}", escape(&filter.building)));
    }
    if !filter.floor.is_empty() {
        params.push(format!("floor={}", escape(&filter.floor)));
    }
    if let Some(type_id) = &filter.type_id {
        params.push(format!("typeId={}", escape(type_id)));
    }
    if let Some(from) = &filter.from {
        params.push(format!("from={}", escape(from)));
    }
    if let Some(to) = &filter.to {
        params.push(format!("to={}", escape(to)));
    }
    if let Some(page) = page_param(cursor)? {
        params.push(format!("page={page}"));
    }
    Ok(suffix("/rooms", params))
}

fn rooms_page_of(body: &str) -> Result<RoomPage, PmsError> {
    let data = data_of(body)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        return Ok(RoomPage {
            items: Vec::new(),
            next_cursor: None,
        });
    };
    let meta = meta_of(snapshot)?;
    let items = page_of(rooms_of(snapshot)?, &meta, |room| room.id.as_str())?;
    Ok(RoomPage {
        items,
        next_cursor: next_cursor_of(&meta)?,
    })
}

fn stays_page_of(body: &str) -> Result<StayPage, PmsError> {
    let data = data_of(body)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        return Ok(StayPage {
            items: Vec::new(),
            next_cursor: None,
        });
    };
    let meta = meta_of(snapshot)?;
    let permissions = permissions_of(&data)?;
    let items = page_of(stays_of(snapshot, &permissions)?, &meta, |stay| stay.id.as_str())?;
    Ok(StayPage {
        items,
        next_cursor: next_cursor_of(&meta)?,
    })
}

impl<T: Transport + Send + Sync> PmsPort for HttpPmsPort<T> {
    fn list_rooms<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, RoomPage> {
        Box::pin(async move {
            let suffix = page_suffix("/rooms", cursor)?;
            let reply = self.get(&suffix)?;
            rooms_page_of(&reply.body)
        })
    }

    fn list_rooms_in<'a>(
        &'a self,
        filter: &'a RoomFilter,
        cursor: Option<&'a str>,
    ) -> Fut<'a, RoomPage> {
        Box::pin(async move {
            let suffix = room_suffix(filter, cursor)?;
            let reply = self.get(&suffix)?;
            rooms_page_of(&reply.body)
        })
    }

    fn get_room<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Room>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PmsError::Invalid("room id is required".into()));
            }
            let Some(data) = self.detail_opt(id)? else {
                return Ok(None);
            };
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(None);
            };
            let Some(row) = row_by_id(snapshot, id)? else {
                return Err(bad("selected room missing from PMS response"));
            };
            if row_kind(row)? != "room" {
                return Ok(None);
            }
            Ok(Some(room_of(row)?))
        })
    }

    fn list_stays<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, StayPage> {
        Box::pin(async move {
            let suffix = page_suffix("/front-desk", cursor)?;
            let reply = self.get(&suffix)?;
            stays_page_of(&reply.body)
        })
    }

    fn list_stays_in<'a>(
        &'a self,
        filter: &'a StayFilter,
        cursor: Option<&'a str>,
    ) -> Fut<'a, StayPage> {
        Box::pin(async move {
            let suffix = stay_suffix(filter, cursor)?;
            let reply = self.get(&suffix)?;
            stays_page_of(&reply.body)
        })
    }

    fn get_stay<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Stay>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PmsError::Invalid("stay id is required".into()));
            }
            let Some(data) = self.detail_opt(id)? else {
                return Ok(None);
            };
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(None);
            };
            let Some(row) = row_by_id(snapshot, id)? else {
                return Err(bad("selected stay missing from PMS response"));
            };
            if row_kind(row)? != "stay" {
                return Ok(None);
            }
            let currency =
                currency_of(snapshot).ok_or_else(|| bad("missing currency in PMS response"))?;
            let permissions = permissions_of(&data)?;
            Ok(Some(stay_of(row, &currency, &permissions)?))
        })
    }

    fn get_folio<'a>(&'a self, stay_id: &'a str) -> Fut<'a, Option<Folio>> {
        Box::pin(async move {
            if stay_id.is_empty() {
                return Err(PmsError::Invalid("stay id is required".into()));
            }
            let Some(data) = self.detail_opt(stay_id)? else {
                return Ok(None);
            };
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(None);
            };
            let Some(row) = row_by_id(snapshot, stay_id)? else {
                return Err(bad("selected stay missing from PMS response"));
            };
            if row_kind(row)? != "stay" {
                return Ok(None);
            }
            folio_of(snapshot, &data, stay_id)
        })
    }

    fn list_guests<'a>(&'a self, stay_id: &'a str) -> Fut<'a, Vec<GuestOption>> {
        Box::pin(async move {
            if stay_id.is_empty() {
                return Err(PmsError::Invalid("stay id is required".into()));
            }
            let Some(data) = self.detail_opt(stay_id)? else {
                return Ok(Vec::new());
            };
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(Vec::new());
            };
            let Some(row) = row_by_id(snapshot, stay_id)? else {
                return Err(bad("selected stay missing from PMS response"));
            };
            if row_kind(row)? != "stay" {
                return Ok(Vec::new());
            }
            let guest_id = req_text(req_data(row)?, &["guestId"], true, "guest")?.to_owned();
            let mut suffix = "?view=choices&kind=guest".to_owned();
            if guest_id.chars().count() <= 128 {
                suffix.push_str("&selectedId=");
                suffix.push_str(&escape(&guest_id));
            }
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(Vec::new());
            };
            guests_of(snapshot)
        })
    }

    fn stay_action<'a>(&'a self, intent: &'a StayIntent) -> Fut<'a, Value> {
        Box::pin(async move {
            let (property_id, property_version, stay_version) =
                self.stay_facts(&intent.stay_id)?;
            let command =
                build_stay_command(&property_id, property_version, Some(stay_version), intent)?;
            let reply = self.post("", &command.to_string(), &intent.key)?;
            data_of(&reply.body)
        })
    }
}
