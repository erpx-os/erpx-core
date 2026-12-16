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

    fn get(&self, suffix: &str) -> Result<TransportResponse, PmsError> {
        if self.slug.is_empty() {
            return Err(PmsError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(PmsError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, PmsError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(PmsError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn map_status(status: u16, body: &str) -> PmsError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => PmsError::Unauthorized,
        404 => PmsError::NotFound,
        400 | 422 => PmsError::Invalid(message),
        _ => PmsError::Unavailable(message),
    }
}

fn error_message(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    root.get("error")?
        .get("message")?
        .as_str()
        .map(str::to_owned)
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

fn text_of(row: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_default()
}

fn minor_of(row: &Value, keys: &[&str]) -> i64 {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_i64))
        .unwrap_or(0)
}

fn data_of(body: &str) -> Result<Value, PmsError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| PmsError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| PmsError::Unavailable("missing data envelope".into()))
}

fn snapshot_of<'a>(data: &'a Value) -> Option<&'a Value> {
    data.get("snapshot").filter(|value| !value.is_null())
}

fn meta_of<'a>(snapshot: &'a Value) -> Option<&'a Value> {
    snapshot.get("listMeta").filter(|value| !value.is_null())
}

fn records_of<'a>(snapshot: &'a Value) -> Vec<&'a Value> {
    snapshot
        .get("records")
        .and_then(Value::as_array)
        .map(|rows| rows.iter().collect())
        .unwrap_or_default()
}

fn ids_of(meta: Option<&Value>) -> Vec<String> {
    meta.and_then(|value| value.get("ids"))
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn next_cursor_of(meta: Option<&Value>) -> Option<String> {
    let meta = meta?;
    if meta.get("hasNext").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let page = meta.get("page").and_then(Value::as_u64).unwrap_or(0);
    Some((page + 1).to_string())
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

fn currency_of(snapshot: &Value) -> String {
    snapshot
        .get("property")
        .and_then(|value| value.get("config"))
        .map(|config| text_of(config, &["currency"]))
        .unwrap_or_default()
}

fn kind_of(row: &Value) -> &str {
    row.get("kind").and_then(Value::as_str).unwrap_or_default()
}

fn ordered<T: Clone>(items: Vec<T>, ids: &[String], key: impl Fn(&T) -> &str) -> Vec<T> {
    if ids.is_empty() {
        return items;
    }
    ids.iter()
        .filter_map(|id| items.iter().find(|item| key(item) == id.as_str()).cloned())
        .collect()
}

fn room_of(row: &Value) -> Option<Room> {
    if kind_of(row) != "room" {
        return None;
    }
    let id = row.get("id")?.as_str()?.to_owned();
    let data = row.get("data")?;
    let number = {
        let found = text_of(data, &["number"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(Room {
        id,
        number,
        type_id: text_of(data, &["typeId"]),
        building: text_of(data, &["building"]),
        floor: text_of(data, &["floor"]),
        cleanliness: text_of(data, &["cleanliness", "state"]),
        active: data
            .get("active")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

fn stay_total(data: &Value) -> i64 {
    data.get("prices")
        .and_then(Value::as_array)
        .map(|nights| {
            nights
                .iter()
                .map(|night| {
                    night
                        .get("total")
                        .and_then(Value::as_i64)
                        .unwrap_or_else(|| {
                            minor_of(night, &["net"])
                                + minor_of(night, &["service"])
                                + minor_of(night, &["tax"])
                        })
                })
                .sum()
        })
        .unwrap_or(0)
}

fn stay_of(row: &Value, currency: &str) -> Option<Stay> {
    if kind_of(row) != "stay" {
        return None;
    }
    let id = row.get("id")?.as_str()?.to_owned();
    let data = row.get("data")?;
    Some(Stay {
        id,
        state: text_of(data, &["state", "status"]),
        guest_id: text_of(data, &["guestId"]),
        room_id: text_of(data, &["roomId"]),
        arrival: text_of(data, &["arrival"]),
        departure: text_of(data, &["departure"]),
        adults: minor_of(data, &["adults"]),
        total_minor: stay_total(data),
        currency: currency.to_owned(),
    })
}

fn find_room(data: &Value, id: &str) -> Option<Room> {
    let snapshot = snapshot_of(data)?;
    records_of(snapshot)
        .into_iter()
        .filter_map(room_of)
        .find(|room| room.id == id)
}

fn find_stay(data: &Value, id: &str) -> Option<Stay> {
    let snapshot = snapshot_of(data)?;
    let currency = currency_of(snapshot);
    records_of(snapshot)
        .into_iter()
        .filter_map(|row| stay_of(row, &currency))
        .find(|stay| stay.id == id)
}

impl<T: Transport + Send + Sync> PmsPort for HttpPmsPort<T> {
    fn list_rooms<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, RoomPage> {
        Box::pin(async move {
            let suffix = page_suffix("/rooms", cursor)?;
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let Some(snapshot) = snapshot_of(&data) else {
                return Ok(RoomPage {
                    items: Vec::new(),
                    next_cursor: None,
                });
            };
            let meta = meta_of(snapshot);
            let items: Vec<Room> = records_of(snapshot)
                .into_iter()
                .filter_map(room_of)
                .collect();
            Ok(RoomPage {
                items: ordered(items, &ids_of(meta), |room| room.id.as_str()),
                next_cursor: next_cursor_of(meta),
            })
        })
    }

    fn get_room<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Room>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PmsError::Invalid("room id is required".into()));
            }
            let suffix = format!("/rooms?selectedId={}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(find_room(&data, id))
        })
    }

    fn list_stays<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, StayPage> {
        Box::pin(async move {
            let suffix = page_suffix("/front-desk", cursor)?;
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let Some(snapshot) = snapshot_of(&data) else {
                return Ok(StayPage {
                    items: Vec::new(),
                    next_cursor: None,
                });
            };
            let meta = meta_of(snapshot);
            let currency = currency_of(snapshot);
            let items: Vec<Stay> = records_of(snapshot)
                .into_iter()
                .filter_map(|row| stay_of(row, &currency))
                .collect();
            Ok(StayPage {
                items: ordered(items, &ids_of(meta), |stay| stay.id.as_str()),
                next_cursor: next_cursor_of(meta),
            })
        })
    }

    fn get_stay<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Stay>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PmsError::Invalid("stay id is required".into()));
            }
            let suffix = format!("/front-desk?selectedId={}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(find_stay(&data, id))
        })
    }
}
