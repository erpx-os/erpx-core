use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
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

pub trait PmsPort: Send + Sync {
    fn list_rooms<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, RoomPage>;
    fn get_room<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Room>>;
    fn list_stays<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, StayPage>;
    fn get_stay<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Stay>>;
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

fn error_message(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    root.get("error")?
        .get("message")?
        .as_str()
        .map(str::to_owned)
}

fn error_code(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    root.get("error")?.get("code")?.as_str().map(str::to_owned)
}

fn escape(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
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
    selected_id: Option<String>,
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
    let selected_id = match meta.get("selectedId") {
        None | Some(Value::Null) => None,
        Some(Value::String(id)) if !id.is_empty() => Some(id.clone()),
        Some(_) => return Err(bad("malformed selectedId in PMS response")),
    };
    Ok(Meta {
        ids,
        page,
        has_next,
        selected_id,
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

fn stay_of(row: &Value, currency: &str) -> Result<Stay, PmsError> {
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

fn stays_of(snapshot: &Value) -> Result<Vec<Stay>, PmsError> {
    let mut stays = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "stay" {
            let currency =
                currency_of(snapshot).ok_or_else(|| bad("missing currency in PMS response"))?;
            stays.push(stay_of(row, &currency)?);
        }
    }
    Ok(stays)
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

impl<T: Transport + Send + Sync> PmsPort for HttpPmsPort<T> {
    fn list_rooms<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, RoomPage> {
        Box::pin(async move {
            let suffix = page_suffix("/rooms", cursor)?;
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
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
        })
    }

    fn get_room<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Room>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PmsError::Invalid("room id is required".into()));
            }
            let suffix = format!("/rooms?selectedId={}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &[])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(None);
            };
            let meta = meta_of(snapshot)?;
            let rooms = rooms_of(snapshot)?;
            match rooms.iter().find(|room| room.id == id) {
                Some(room) => Ok(Some(room.clone())),
                None => {
                    if meta.selected_id.as_deref() == Some(id) {
                        Err(bad("selected room missing from PMS response"))
                    } else {
                        Ok(None)
                    }
                }
            }
        })
    }

    fn list_stays<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, StayPage> {
        Box::pin(async move {
            let suffix = page_suffix("/front-desk", cursor)?;
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(StayPage {
                    items: Vec::new(),
                    next_cursor: None,
                });
            };
            let meta = meta_of(snapshot)?;
            let items = page_of(stays_of(snapshot)?, &meta, |stay| stay.id.as_str())?;
            Ok(StayPage {
                items,
                next_cursor: next_cursor_of(&meta)?,
            })
        })
    }

    fn get_stay<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Stay>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PmsError::Invalid("stay id is required".into()));
            }
            let suffix = format!("/front-desk?selectedId={}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &[])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(None);
            };
            let meta = meta_of(snapshot)?;
            let stays = stays_of(snapshot)?;
            match stays.iter().find(|stay| stay.id == id) {
                Some(stay) => Ok(Some(stay.clone())),
                None => {
                    if meta.selected_id.as_deref() == Some(id) {
                        Err(bad("selected stay missing from PMS response"))
                    } else {
                        Ok(None)
                    }
                }
            }
        })
    }
}
