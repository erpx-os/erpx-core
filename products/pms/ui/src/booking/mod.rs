use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::{error_code, error_message, escape, valid_command_key};
use erpx_client::{new_intent_nonce, Context, Transport, TransportResponse};
use serde_json::Value;

use crate::port::{
    Fut, PmsError, RateOption, Reservation, ReservationDetail, RoomTypeOption, Stay, can_reservations,
    parse_day,
};
use crate::screens::rates_for_type;

pub const CHANGE_OPERATION: &str = "reservation.change";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeLine {
    pub type_id: String,
    pub rate_id: String,
    pub arrival: String,
    pub departure: String,
    pub adults: i64,
    pub child_ages: Vec<i64>,
    pub quantity: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeRequest {
    pub reservation_id: String,
    pub reason: String,
    pub notes: Option<String>,
    pub group_name: Option<String>,
    pub campaign_code: Option<String>,
    pub rooms: Vec<ChangeLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeCommand {
    pub property_id: String,
    pub expected_version: i64,
    pub expected_reservation_version: Option<i64>,
    pub request: ChangeRequest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeReceipt {
    pub reservation_id: String,
    pub property_id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChangeIntent {
    pub command: ChangeCommand,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineDraft {
    pub stay_id: String,
    pub type_id: String,
    pub rate_id: String,
    pub arrival: String,
    pub departure: String,
    pub adults: String,
    pub child_ages: String,
    pub quantity: String,
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 128 && !value.chars().any(char::is_control)
}

fn bad(message: &str) -> PmsError {
    PmsError::Invalid(message.to_owned())
}

pub fn sorted_stays(stays: &[Stay]) -> Vec<Stay> {
    let mut out = stays.to_vec();
    out.sort_by(|left, right| left.id.cmp(&right.id));
    out
}

pub fn can_reservation_change(permissions: &[String], state: &str, stays: &[Stay]) -> bool {
    can_reservations(permissions)
        && state == "confirmed"
        && !stays.is_empty()
        && stays.iter().all(|stay| stay.state == "reserved")
}

pub fn denial_line(permissions: &[String], reservation: &Reservation, stays: &[Stay]) -> Option<String> {
    if can_reservation_change(permissions, &reservation.state, stays) {
        return None;
    }
    if !can_reservations(permissions) {
        return Some("Changing a reservation needs the reservations permission in this workspace.".to_owned());
    }
    if reservation.state != "confirmed" {
        return Some(format!(
            "This reservation is {} and can no longer be changed.",
            reservation.state
        ));
    }
    if stays.is_empty() {
        return Some("The linked stay details are not available, so this reservation cannot be changed here.".to_owned());
    }
    Some("A linked stay has moved beyond reserved, so handle that stay first.".to_owned())
}

pub fn line_drafts(stays: &[Stay]) -> Vec<LineDraft> {
    sorted_stays(stays)
        .iter()
        .map(|stay| LineDraft {
            stay_id: stay.id.clone(),
            type_id: String::new(),
            rate_id: String::new(),
            arrival: stay.arrival.clone(),
            departure: stay.departure.clone(),
            adults: stay.adults.to_string(),
            child_ages: String::new(),
            quantity: "1".to_owned(),
        })
        .collect()
}

pub fn parse_child_ages(text: &str) -> Result<Vec<i64>, PmsError> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let mut ages = Vec::new();
    for part in text.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err(bad("enter child ages as a comma-separated list, such as 4, 7"));
        }
        let age: i64 = part
            .parse()
            .map_err(|_| bad("enter child ages as whole years from 0 to 17"))?;
        if !(0..=17).contains(&age) {
            return Err(bad("enter child ages as whole years from 0 to 17"));
        }
        ages.push(age);
    }
    if ages.len() > 20 {
        return Err(bad("enter at most 20 child ages for one room"));
    }
    Ok(ages)
}

pub fn draft_line(draft: &LineDraft) -> Result<ChangeLine, PmsError> {
    let adults: i64 = draft
        .adults
        .trim()
        .parse()
        .map_err(|_| bad("enter adults as a whole number"))?;
    let quantity: i64 = draft
        .quantity
        .trim()
        .parse()
        .map_err(|_| bad("enter rooms as a whole number"))?;
    Ok(ChangeLine {
        type_id: draft.type_id.trim().to_owned(),
        rate_id: draft.rate_id.trim().to_owned(),
        arrival: draft.arrival.trim().to_owned(),
        departure: draft.departure.trim().to_owned(),
        adults,
        child_ages: parse_child_ages(&draft.child_ages)?,
        quantity,
    })
}

fn check_text(value: &Option<String>, max: usize, message: &str) -> Result<Option<String>, PmsError> {
    match value {
        None => Ok(None),
        Some(text) => {
            let text = text.trim().to_owned();
            if text.chars().count() > max {
                return Err(bad(message));
            }
            Ok(Some(text))
        }
    }
}

pub fn validate_change(req: &ChangeRequest, business_date: &str) -> Result<ChangeRequest, PmsError> {
    if !valid_id(&req.reservation_id) {
        return Err(bad("open a confirmed reservation before changing it"));
    }
    let reason = req.reason.trim().to_owned();
    if reason.chars().count() < 3 || reason.chars().count() > 2000 {
        return Err(bad("give a change reason of at least 3 characters (up to 2000)"));
    }
    let notes = check_text(&req.notes, 2000, "notes are too long (up to 2000 characters)")?;
    let group_name = check_text(
        &req.group_name,
        2000,
        "group name is too long (up to 2000 characters)",
    )?;
    let campaign_code = check_text(
        &req.campaign_code,
        60,
        "campaign code is too long (up to 60 characters)",
    )?;
    if req.rooms.is_empty() || req.rooms.len() > 50 {
        return Err(bad("keep one room line for each linked stay"));
    }
    let Some(business) = parse_day(business_date) else {
        return Err(bad("choose a valid business date"));
    };
    let mut rooms = Vec::with_capacity(req.rooms.len());
    for line in &req.rooms {
        if !valid_id(&line.type_id) || !valid_id(&line.rate_id) {
            return Err(bad("choose a room type and rate for every room"));
        }
        let (Some(arrival), Some(departure)) = (parse_day(&line.arrival), parse_day(&line.departure))
        else {
            return Err(bad("choose valid arrival and departure dates for every room"));
        };
        if departure <= arrival || departure - arrival > 730 {
            return Err(bad("departure must be after arrival, within 730 nights, for every room"));
        }
        if arrival < business {
            return Err(bad("arrival cannot be before the current business date"));
        }
        if !(1..=50).contains(&line.adults) || !(1..=200).contains(&line.quantity) {
            return Err(bad("adults must be 1 to 50 and quantity 1 to 200 for every room"));
        }
        if line.child_ages.len() > 20 || line.child_ages.iter().any(|age| !(0..=17).contains(age)) {
            return Err(bad("enter at most 20 child ages per room, each from 0 to 17"));
        }
        rooms.push(ChangeLine {
            type_id: line.type_id.clone(),
            rate_id: line.rate_id.clone(),
            arrival: line.arrival.clone(),
            departure: line.departure.clone(),
            adults: line.adults,
            child_ages: line.child_ages.clone(),
            quantity: line.quantity,
        });
    }
    Ok(ChangeRequest {
        reservation_id: req.reservation_id.clone(),
        reason,
        notes,
        group_name,
        campaign_code,
        rooms,
    })
}

pub fn request_from_drafts(
    reservation: &Reservation,
    reason: &str,
    notes: Option<String>,
    group_name: Option<String>,
    campaign_code: Option<String>,
    drafts: &[LineDraft],
    business_date: &str,
) -> Result<ChangeRequest, PmsError> {
    let mut rooms = Vec::with_capacity(drafts.len());
    for draft in drafts {
        rooms.push(draft_line(draft)?);
    }
    validate_change(
        &ChangeRequest {
            reservation_id: reservation.id.clone(),
            reason: reason.to_owned(),
            notes,
            group_name,
            campaign_code,
            rooms,
        },
        business_date,
    )
}

fn room_value(line: &ChangeLine) -> Value {
    serde_json::json!({
        "typeId": line.type_id,
        "rateId": line.rate_id,
        "arrival": line.arrival,
        "departure": line.departure,
        "adults": line.adults,
        "childAges": line.child_ages,
        "quantity": line.quantity,
    })
}

pub fn change_body(command: &ChangeCommand) -> Value {
    let req = &command.request;
    let mut body = serde_json::json!({
        "operation": CHANGE_OPERATION,
        "propertyId": command.property_id,
        "expectedVersion": command.expected_version,
        "reservationId": req.reservation_id,
        "reason": req.reason,
        "rooms": req.rooms.iter().map(room_value).collect::<Vec<_>>(),
    });
    if let Some(version) = command.expected_reservation_version {
        body["expectedReservationVersion"] = Value::from(version);
    }
    if let Some(notes) = &req.notes {
        body["notes"] = Value::from(notes.as_str());
    }
    if let Some(group) = &req.group_name {
        body["groupName"] = Value::from(group.as_str());
    }
    if let Some(campaign) = &req.campaign_code {
        body["campaignCode"] = Value::from(campaign.as_str());
    }
    body
}

pub fn change_envelope(command: &ChangeCommand) -> Value {
    let req = &command.request;
    let mut input = serde_json::json!({
        "id": req.reservation_id,
        "reason": req.reason,
        "rooms": req.rooms.iter().map(room_value).collect::<Vec<_>>(),
    });
    if let Some(version) = command.expected_reservation_version {
        input["expectedReservationVersion"] = Value::from(version);
    }
    if let Some(notes) = &req.notes {
        input["notes"] = Value::from(notes.as_str());
    }
    if let Some(group) = &req.group_name {
        input["groupName"] = Value::from(group.as_str());
    }
    if let Some(campaign) = &req.campaign_code {
        input["campaignCode"] = Value::from(campaign.as_str());
    }
    serde_json::json!({
        "operation": CHANGE_OPERATION,
        "propertyId": command.property_id,
        "expectedVersion": command.expected_version,
        "input": input,
    })
}

pub fn receipt_of(
    data: &Value,
    reservation_id: &str,
    property_id: &str,
    expected_version: i64,
) -> Result<ChangeReceipt, PmsError> {
    let text = |key: &str| {
        data.get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| bad("missing reservation change receipt"))
    };
    if text("id")? != reservation_id || text("propertyId")? != property_id {
        return Err(bad("the hotel answered for a different reservation"));
    }
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .filter(|version| *version == expected_version + 1)
        .ok_or_else(|| bad("missing reservation change receipt"))?;
    Ok(ChangeReceipt {
        reservation_id: reservation_id.to_owned(),
        property_id: property_id.to_owned(),
        version,
    })
}

pub fn mint_key() -> Option<String> {
    let nonce = new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(nonce)
    } else {
        None
    }
}

pub fn next_change_intent(
    prev: Option<ChangeIntent>,
    command: ChangeCommand,
    uncertain: bool,
) -> Option<ChangeIntent> {
    if let Some(prev) = prev {
        if prev.command.request.reservation_id == command.request.reservation_id {
            if prev.command == command {
                return Some(prev);
            }
            if uncertain {
                return None;
            }
        }
    }
    let key = mint_key()?;
    Some(ChangeIntent { command, key })
}

pub trait ReservationChangePort: Send + Sync {
    fn reservation_change<'a>(
        &'a self,
        command: &'a ChangeCommand,
        key: &'a str,
    ) -> Fut<'a, ChangeReceipt>;
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-revision",
    "x-erpx-context-assignment",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpReservationChangePort<T: Transport> {
    base: String,
    slug: String,
    origin: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpReservationChangePort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        origin: impl Into<String>,
        headers: Vec<(String, String)>,
        context: Option<Context>,
        transport: T,
    ) -> Result<Self, PmsError> {
        let base = base_url.into().trim_end_matches('/').to_owned();
        let slug = holding_slug.into();
        let origin = origin.into();
        if base.is_empty() || slug.is_empty() || !origin.starts_with("https://") {
            return Err(bad("reservation change destination is incomplete"));
        }
        Ok(Self {
            base,
            slug,
            origin,
            headers,
            context,
            transport,
        })
    }

    fn url(&self) -> String {
        let mut query = String::new();
        if let Some(context) = &self.context {
            let mut parts: Vec<String> = Vec::new();
            if let Some(branch) = context.branch() {
                parts.push(format!("branch={}", escape(branch)));
            }
            if let Some(department) = context.department() {
                parts.push(format!("department={}", escape(department)));
            }
            if !parts.is_empty() {
                query = format!("?{}", parts.join("&"));
            }
        }
        format!(
            "{}/api/v1/holdings/{}/pms/reservation{query}",
            self.base,
            escape(&self.slug)
        )
    }

    fn send_headers(&self, key: &str) -> Vec<(String, String)> {
        let blocked = ["cookie", "authorization", "origin", "content-type", "idempotency-key"];
        let mut out: Vec<(String, String)> = self
            .headers
            .iter()
            .filter(|(name, _)| {
                let lower = name.to_ascii_lowercase();
                if blocked.contains(&lower.as_str()) {
                    return false;
                }
                !CTX_HEADERS.contains(&lower.as_str())
            })
            .cloned()
            .collect();
        if let Some(context) = &self.context {
            out.push((CTX_HEADERS[0].to_owned(), context.company().to_owned()));
            out.push((CTX_HEADERS[1].to_owned(), context.revision().to_string()));
            out.push((CTX_HEADERS[2].to_owned(), context.assignment().to_owned()));
            out.push((
                CTX_HEADERS[3].to_owned(),
                context.assignment_version().to_string(),
            ));
        }
        if !out.iter().any(|(name, _)| name.eq_ignore_ascii_case("accept")) {
            out.push(("accept".to_owned(), "application/json".to_owned()));
        }
        out.push(("content-type".to_owned(), "application/json".to_owned()));
        out.push(("origin".to_owned(), self.origin.clone()));
        out.push(("idempotency-key".to_owned(), key.to_owned()));
        out
    }

    fn post(&self, body: &str, key: &str) -> Result<TransportResponse, PmsError> {
        if !valid_command_key(key) {
            return Err(bad("this change cannot start safely on this device"));
        }
        let reply = self
            .transport
            .post(&self.url(), &self.send_headers(key), body)
            .map_err(PmsError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let message =
            error_message(&reply.body).unwrap_or_else(|| format!("http {}", reply.status));
        Err(match reply.status {
            401 => PmsError::Unauthorized,
            403 => PmsError::Forbidden,
            404 => PmsError::NotFound,
            409 => PmsError::Conflict(match error_code(&reply.body) {
                Some(code) if !code.is_empty() && code != message => {
                    format!("{code}: {message}")
                }
                _ => message,
            }),
            400 | 422 => PmsError::Invalid(message),
            _ => PmsError::Unavailable(message),
        })
    }
}

fn data_of(body: &str) -> Result<Value, PmsError> {
    let root: Value = serde_json::from_str(body)
        .map_err(|error| PmsError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| PmsError::Unavailable("missing data envelope".to_owned()))
}

impl<T: Transport + Send + Sync> ReservationChangePort for HttpReservationChangePort<T> {
    fn reservation_change<'a>(
        &'a self,
        command: &'a ChangeCommand,
        key: &'a str,
    ) -> Fut<'a, ChangeReceipt> {
        Box::pin(async move {
            let reply = self.post(&change_body(command).to_string(), key)?;
            let data = data_of(&reply.body)?;
            receipt_of(
                &data,
                &command.request.reservation_id,
                &command.property_id,
                command.expected_version,
            )
        })
    }
}

#[allow(non_snake_case)]
pub fn ReservationChangeForm(
    port: Arc<dyn ReservationChangePort>,
    detail: ReservationDetail,
    room_types: Vec<RoomTypeOption>,
    rates: Vec<RateOption>,
    business_date: String,
    property_id: String,
    property_version: i64,
    reservation_version: Option<i64>,
    done: Callback<()>,
) -> Element {
    let reservation = detail.reservation.clone();
    let denial = denial_line(&detail.permissions, &reservation, &detail.stays);
    let allowed = denial.is_none();
    let has_choices = !room_types.is_empty() && !rates.is_empty();
    let mut d_reason = use_signal(String::new);
    let init_notes = reservation.notes.clone();
    let mut d_notes = use_signal(move || init_notes.clone());
    let init_group = reservation.group_name.clone();
    let mut d_group = use_signal(move || init_group.clone());
    let init_campaign = reservation.campaign_code.clone();
    let mut d_campaign = use_signal(move || init_campaign.clone());
    let init_stays = detail.stays.clone();
    let mut d_lines = use_signal(move || line_drafts(&init_stays));
    let mut held = use_signal(|| None::<ChangeIntent>);
    let mut validation = use_signal(|| None::<String>);
    let mut refreshed = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match held.read().clone() {
                Some(want) => Some(p.reservation_change(&want.command, &want.key).await),
                None => None,
            }
        }
    });
    use_effect(move || {
        let got = submit.read();
        let key = match ((*got).as_ref(), held.read().clone()) {
            (Some(Some(Ok(_))), Some(want)) => Some(want.key.clone()),
            _ => None,
        };
        if let Some(key) = key {
            if refreshed.read().as_deref() != Some(key.as_str()) {
                refreshed.set(Some(key));
                done.call(());
            }
        }
    });
    let held_now = held.read().clone();
    let got_submit = submit.read();
    let (done_ok, submit_error) = match ((*got_submit).as_ref(), &held_now) {
        (Some(Some(Ok(_))), Some(_)) => (true, None),
        (Some(Some(Err(error))), Some(_)) => (false, Some(error.clone())),
        _ => (false, None),
    };
    let submitting = held_now.is_some() && (*got_submit).is_none();
    let uncertain = matches!(&submit_error, Some(PmsError::Unavailable(_)));
    let locked = submitting || uncertain;
    let retry = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let lines_now = d_lines.read().clone();
    let rates_by_line: Vec<Vec<RateOption>> = lines_now
        .iter()
        .map(|line| rates_for_type(&rates, &line.type_id))
        .collect();
    let reason_now = d_reason.read().clone();
    let notes_now = d_notes.read().clone();
    let group_now = d_group.read().clone();
    let campaign_now = d_campaign.read().clone();
    let validation_now = validation.read().clone();
    let form_reservation = reservation.clone();
    let form_business = business_date.clone();
    let form_property = property_id.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Change reservation" }
            if let Some(line) = &denial {
                p { class: "pms-muted", "{line}" }
            }
            if allowed && !has_choices {
                p {
                    class: "pms-muted",
                    "Room types and rates are not available in this view yet, so this reservation cannot be changed here."
                }
            }
            if allowed && has_choices {
                p {
                    class: "pms-muted",
                    "One line per linked stay, in stay order. The hotel reprices every night from the selected rate when it saves, and clears any assigned room."
                }
                div { class: "pms-form",
                    label { class: "pms-form-field", for: "pms-chg-reason",
                        "Change reason"
                        textarea {
                            id: "pms-chg-reason",
                            class: "pms-input",
                            value: "{reason_now}",
                            disabled: locked,
                            oninput: move |event| d_reason.set(event.value()),
                        }
                    }
                    for (index, line) in lines_now.iter().enumerate() {
                        div { key: "{line.stay_id}", class: "pms-action-form",
                            p { class: "pms-muted", "Stay {index + 1}" }
                            label { class: "pms-form-field", for: format!("pms-chg-type-{index}"),
                                "Room type"
                                select {
                                    id: format!("pms-chg-type-{index}"),
                                    class: "pms-input",
                                    value: "{line.type_id}",
                                    disabled: locked,
                                    onchange: {
                                        let i = index;
                                        move |event: FormEvent| {
                                            let mut lines = d_lines.write();
                                            lines[i].type_id = event.value();
                                            lines[i].rate_id = String::new();
                                        }
                                    },
                                    option { value: "", "Choose a room type" }
                                    for room_type in room_types.clone() {
                                        option { key: "{room_type.id}", value: "{room_type.id}", "{room_type.name}" }
                                    }
                                }
                            }
                            label { class: "pms-form-field", for: format!("pms-chg-rate-{index}"),
                                "Rate"
                                select {
                                    id: format!("pms-chg-rate-{index}"),
                                    class: "pms-input",
                                    value: "{line.rate_id}",
                                    disabled: locked || rates_by_line[index].is_empty(),
                                    onchange: {
                                        let i = index;
                                        move |event: FormEvent| d_lines.write()[i].rate_id = event.value()
                                    },
                                    option { value: "", "Choose a rate" }
                                    for rate in rates_by_line[index].clone() {
                                        option { key: "{rate.id}", value: "{rate.id}", "{rate.name}" }
                                    }
                                }
                            }
                            label { class: "pms-form-field", for: format!("pms-chg-arrival-{index}"),
                                "Arrival"
                                input {
                                    id: format!("pms-chg-arrival-{index}"),
                                    class: "pms-input",
                                    r#type: "date",
                                    value: "{line.arrival}",
                                    disabled: locked,
                                    oninput: {
                                        let i = index;
                                        move |event: FormEvent| d_lines.write()[i].arrival = event.value()
                                    },
                                }
                            }
                            label { class: "pms-form-field", for: format!("pms-chg-departure-{index}"),
                                "Departure"
                                input {
                                    id: format!("pms-chg-departure-{index}"),
                                    class: "pms-input",
                                    r#type: "date",
                                    value: "{line.departure}",
                                    disabled: locked,
                                    oninput: {
                                        let i = index;
                                        move |event: FormEvent| d_lines.write()[i].departure = event.value()
                                    },
                                }
                            }
                            label { class: "pms-form-field", for: format!("pms-chg-adults-{index}"),
                                "Adults"
                                input {
                                    id: format!("pms-chg-adults-{index}"),
                                    class: "pms-input",
                                    r#type: "text",
                                    inputmode: "numeric",
                                    value: "{line.adults}",
                                    disabled: locked,
                                    oninput: {
                                        let i = index;
                                        move |event: FormEvent| d_lines.write()[i].adults = event.value()
                                    },
                                }
                            }
                            label { class: "pms-form-field", for: format!("pms-chg-children-{index}"),
                                "Child ages (comma-separated, 0-17)"
                                input {
                                    id: format!("pms-chg-children-{index}"),
                                    class: "pms-input",
                                    r#type: "text",
                                    inputmode: "numeric",
                                    placeholder: "No children",
                                    value: "{line.child_ages}",
                                    disabled: locked,
                                    oninput: {
                                        let i = index;
                                        move |event: FormEvent| d_lines.write()[i].child_ages = event.value()
                                    },
                                }
                            }
                            label { class: "pms-form-field", for: format!("pms-chg-quantity-{index}"),
                                "Rooms"
                                input {
                                    id: format!("pms-chg-quantity-{index}"),
                                    class: "pms-input",
                                    r#type: "text",
                                    inputmode: "numeric",
                                    value: "{line.quantity}",
                                    disabled: locked,
                                    oninput: {
                                        let i = index;
                                        move |event: FormEvent| d_lines.write()[i].quantity = event.value()
                                    },
                                }
                            }
                        }
                    }
                    label { class: "pms-form-field", for: "pms-chg-notes",
                        "Notes"
                        textarea {
                            id: "pms-chg-notes",
                            class: "pms-input",
                            value: "{notes_now}",
                            disabled: locked,
                            oninput: move |event| d_notes.set(event.value()),
                        }
                    }
                    label { class: "pms-form-field", for: "pms-chg-group",
                        "Group name"
                        input {
                            id: "pms-chg-group",
                            class: "pms-input",
                            r#type: "text",
                            value: "{group_now}",
                            disabled: locked,
                            oninput: move |event| d_group.set(event.value()),
                        }
                    }
                    label { class: "pms-form-field", for: "pms-chg-campaign",
                        "Campaign code"
                        input {
                            id: "pms-chg-campaign",
                            class: "pms-input",
                            r#type: "text",
                            value: "{campaign_now}",
                            disabled: locked,
                            oninput: move |event| d_campaign.set(event.value()),
                        }
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: submitting || uncertain,
                    onclick: move |_| {
                        let drafts = d_lines.read().clone();
                        let built = request_from_drafts(
                            &form_reservation,
                            &d_reason.read(),
                            Some(d_notes.read().clone()),
                            Some(d_group.read().clone()),
                            Some(d_campaign.read().clone()),
                            &drafts,
                            &form_business,
                        );
                        match built {
                            Err(error) => validation.set(Some(crate::screens::error_line(&error))),
                            Ok(request) => {
                                let command = ChangeCommand {
                                    property_id: form_property.clone(),
                                    expected_version: property_version,
                                    expected_reservation_version: reservation_version,
                                    request,
                                };
                                let got_now = submit.read();
                                let uncertain_now = held.read().is_some()
                                    && matches!(
                                        (*got_now).as_ref(),
                                        Some(Some(Err(PmsError::Unavailable(_))))
                                    );
                                let prev_held = held.read().clone();
                                match next_change_intent(prev_held, command, uncertain_now) {
                                    Some(want) => {
                                        validation.set(None);
                                        held.set(Some(want));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    None => validation.set(Some(
                                        "Those changes were not sent. The earlier result is still unknown, so retry can only resend the original change under the same key. Reload the record to check whether it landed before changing them."
                                            .to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Working…" } else { "Change reservation" }
                }
            }
            if let Some(message) = &validation_now {
                p { class: "pms-error", role: "alert", "{message}" }
            }
            if let Some(error) = &submit_error {
                p { class: "pms-error", role: "alert", "{crate::screens::error_line(error)}" }
                if !matches!(error, PmsError::Forbidden) {
                    button { class: "pms-btn pms-btn-ghost", onclick: move |_| retry.call(()), "Try again" }
                }
            }
            if uncertain {
                p {
                    class: "pms-muted",
                    "Result unknown: retry resends only the original change under the same key, so the hotel will not apply it twice. Terms are locked until this resolves."
                }
            }
            if submitting {
                p { class: "pms-muted", "Working…" }
            }
            if done_ok {
                p { class: "pms-ok", "Done — the record has been refreshed." }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn stay(id: &str, state: &str) -> Stay {
        Stay {
            id: id.to_owned(),
            state: state.to_owned(),
            guest_id: "g1".to_owned(),
            reservation_id: "res1".to_owned(),
            room_id: String::new(),
            arrival: "2026-02-01".to_owned(),
            departure: "2026-02-03".to_owned(),
            adults: 2,
            total_minor: 100_000,
            currency: "THB".to_owned(),
            permissions: Vec::new(),
        }
    }

    fn reservation(state: &str) -> Reservation {
        Reservation {
            id: "res1".to_owned(),
            number: "R-1".to_owned(),
            guest_id: "g1".to_owned(),
            guest_name: "Ada".to_owned(),
            source: "direct".to_owned(),
            state: state.to_owned(),
            external_ref: String::new(),
            group_name: "Team".to_owned(),
            campaign_code: String::new(),
            notes: "Quiet".to_owned(),
            has_booking_policy: false,
        }
    }

    fn line() -> ChangeLine {
        ChangeLine {
            type_id: "deluxe".to_owned(),
            rate_id: "rack".to_owned(),
            arrival: "2026-02-01".to_owned(),
            departure: "2026-02-03".to_owned(),
            adults: 2,
            child_ages: vec![5],
            quantity: 1,
        }
    }

    fn request() -> ChangeRequest {
        ChangeRequest {
            reservation_id: "res1".to_owned(),
            reason: "Guest moved later".to_owned(),
            notes: Some("  Quiet  ".to_owned()),
            group_name: None,
            campaign_code: Some("SPRING".to_owned()),
            rooms: vec![line()],
        }
    }

    fn command() -> ChangeCommand {
        ChangeCommand {
            property_id: "prop1".to_owned(),
            expected_version: 3,
            expected_reservation_version: Some(2),
            request: request(),
        }
    }

    fn perms() -> Vec<String> {
        vec!["pms.reservations".to_owned()]
    }

    #[test]
    fn auth_allows_reservations_confirmed_reserved() {
        let stays = vec![stay("s1", "reserved"), stay("s2", "reserved")];
        assert!(can_reservation_change(&perms(), "confirmed", &stays));
        assert!(denial_line(&perms(), &reservation("confirmed"), &stays).is_none());
    }

    #[test]
    fn auth_denies_without_permission() {
        let stays = vec![stay("s1", "reserved")];
        let desk = vec!["pms.frontdesk".to_owned()];
        assert!(!can_reservation_change(&desk, "confirmed", &stays));
        assert!(!can_reservation_change(&[], "confirmed", &stays));
        let line = denial_line(&desk, &reservation("confirmed"), &stays).expect("denied");
        assert!(line.contains("reservations permission"));
    }

    #[test]
    fn auth_denies_non_confirmed_and_unreserved() {
        assert!(!can_reservation_change(
            &perms(),
            "payment_pending",
            &[stay("s1", "reserved")]
        ));
        assert!(!can_reservation_change(
            &perms(),
            "confirmed",
            &[stay("s1", "in_house")]
        ));
        assert!(!can_reservation_change(&perms(), "confirmed", &[]));
        let line = denial_line(&perms(), &reservation("cancelled"), &[]).expect("denied");
        assert!(line.contains("cancelled"));
        let line = denial_line(&perms(), &reservation("confirmed"), &[]).expect("denied");
        assert!(line.contains("not available"));
        let line =
            denial_line(&perms(), &reservation("confirmed"), &[stay("s1", "in_house")])
                .expect("denied");
        assert!(line.contains("beyond reserved"));
    }

    #[test]
    fn drafts_sorted_by_stay_id_prefill_from_stays() {
        let drafts = line_drafts(&[stay("s2", "reserved"), stay("s1", "reserved")]);
        assert_eq!(drafts.len(), 2);
        assert_eq!(drafts[0].stay_id, "s1");
        assert_eq!(drafts[0].arrival, "2026-02-01");
        assert_eq!(drafts[0].departure, "2026-02-03");
        assert_eq!(drafts[0].adults, "2");
        assert_eq!(drafts[0].quantity, "1");
        assert!(drafts[0].type_id.is_empty() && drafts[0].rate_id.is_empty());
    }

    #[test]
    fn child_ages_parse() {
        assert_eq!(parse_child_ages("").expect("empty"), Vec::<i64>::new());
        assert_eq!(parse_child_ages(" 4, 7 ").expect("list"), vec![4, 7]);
        assert!(parse_child_ages("18").is_err());
        assert!(parse_child_ages("-1").is_err());
        assert!(parse_child_ages("a").is_err());
        assert!(parse_child_ages("4,,7").is_err());
        let many = vec!["3"; 21].join(",");
        assert!(parse_child_ages(&many).is_err());
    }

    #[test]
    fn validate_ok_trims_and_keeps_optional() {
        let out = validate_change(&request(), "2026-01-15").expect("valid");
        assert_eq!(out.notes.as_deref(), Some("Quiet"));
        assert_eq!(out.campaign_code.as_deref(), Some("SPRING"));
        assert_eq!(out.rooms[0].child_ages, vec![5]);
    }

    #[test]
    fn validate_rejects_short_reason_and_long_campaign() {
        let mut req = request();
        req.reason = "no".to_owned();
        assert!(matches!(validate_change(&req, ""), Err(PmsError::Invalid(_))));
        let mut req = request();
        req.campaign_code = Some("x".repeat(61));
        assert!(matches!(validate_change(&req, ""), Err(PmsError::Invalid(_))));
        let mut req = request();
        req.notes = Some("x".repeat(2001));
        assert!(matches!(validate_change(&req, ""), Err(PmsError::Invalid(_))));
    }

    #[test]
    fn validate_rejects_bad_dates_and_past_arrival() {
        let err = validate_change(&request(), "").expect_err("business date required");
        assert!(matches!(err, PmsError::Invalid(ref m) if m.contains("business date")));
        let mut req = request();
        req.rooms[0].departure = "2026-02-01".to_owned();
        assert!(matches!(validate_change(&req, ""), Err(PmsError::Invalid(_))));
        let mut req = request();
        req.rooms[0].arrival = "2026-01-01".to_owned();
        req.rooms[0].departure = "2026-01-02".to_owned();
        let err = validate_change(&req, "2026-01-15").expect_err("past arrival");
        assert!(matches!(err, PmsError::Invalid(ref m) if m.contains("business date")));
        let mut req = request();
        req.rooms[0].departure = "2029-02-01".to_owned();
        assert!(matches!(validate_change(&req, ""), Err(PmsError::Invalid(_))));
    }

    #[test]
    fn validate_rejects_bad_counts_ages_and_rooms() {
        let mut req = request();
        req.rooms[0].adults = 0;
        assert!(matches!(validate_change(&req, ""), Err(PmsError::Invalid(_))));
        let mut req = request();
        req.rooms[0].quantity = 201;
        assert!(matches!(validate_change(&req, ""), Err(PmsError::Invalid(_))));
        let mut req = request();
        req.rooms[0].child_ages = vec![18];
        assert!(matches!(validate_change(&req, ""), Err(PmsError::Invalid(_))));
        let mut req = request();
        req.rooms.clear();
        assert!(matches!(validate_change(&req, ""), Err(PmsError::Invalid(_))));
        let mut req = request();
        req.rooms[0].type_id = String::new();
        assert!(matches!(validate_change(&req, ""), Err(PmsError::Invalid(_))));
    }

    #[test]
    fn body_flat_shape_no_create_fields() {
        let cmd = command();
        let body = change_body(&cmd);
        assert_eq!(body["operation"], "reservation.change");
        assert_eq!(body["propertyId"], "prop1");
        assert_eq!(body["expectedVersion"], 3);
        assert_eq!(body["reservationId"], "res1");
        assert_eq!(body["expectedReservationVersion"], 2);
        assert_eq!(body["reason"], "Guest moved later");
        assert_eq!(body["campaignCode"], "SPRING");
        assert!(body.get("groupName").is_none());
        let room = &body["rooms"][0];
        assert_eq!(room["typeId"], "deluxe");
        assert_eq!(room["childAges"], serde_json::json!([5]));
        for key in ["source", "guest", "guestId", "blockId", "quote", "currency", "fee", "input"] {
            assert!(body.get(key).is_none(), "unexpected {key}");
        }
        let mut bare = command();
        bare.expected_reservation_version = None;
        bare.request.notes = None;
        bare.request.campaign_code = None;
        let body = change_body(&bare);
        assert!(body.get("expectedReservationVersion").is_none());
        assert!(body.get("notes").is_none());
        assert!(body.get("campaignCode").is_none());
    }

    #[test]
    fn envelope_shape_for_workspace_wiring() {
        let env = change_envelope(&command());
        assert_eq!(env["operation"], "reservation.change");
        assert_eq!(env["propertyId"], "prop1");
        assert_eq!(env["expectedVersion"], 3);
        let input = &env["input"];
        assert_eq!(input["id"], "res1");
        assert_eq!(input["expectedReservationVersion"], 2);
        assert_eq!(input["rooms"][0]["rateId"], "rack");
        assert!(input.get("fee").is_none());
        assert!(input.get("source").is_none());
    }

    #[test]
    fn receipt_ok_and_mismatch() {
        let data = serde_json::json!({"id": "res1", "propertyId": "prop1", "version": 4});
        let receipt = receipt_of(&data, "res1", "prop1", 3).expect("receipt");
        assert_eq!(receipt.version, 4);
        let wrong = serde_json::json!({"id": "res2", "propertyId": "prop1", "version": 4});
        assert!(receipt_of(&wrong, "res1", "prop1", 3).is_err());
        let wrong = serde_json::json!({"id": "res1", "propertyId": "prop2", "version": 4});
        assert!(receipt_of(&wrong, "res1", "prop1", 3).is_err());
        let wrong = serde_json::json!({"id": "res1", "propertyId": "prop1", "version": 0});
        assert!(receipt_of(&wrong, "res1", "prop1", 3).is_err());
        let wrong = serde_json::json!({"id": "res1", "propertyId": "prop1", "version": 3});
        assert!(receipt_of(&wrong, "res1", "prop1", 3).is_err());
        let wrong = serde_json::json!({"id": "res1", "propertyId": "prop1", "version": 5});
        assert!(receipt_of(&wrong, "res1", "prop1", 3).is_err());
        let wrong = serde_json::json!({"id": "res1", "propertyId": "prop1"});
        assert!(receipt_of(&wrong, "res1", "prop1", 3).is_err());
    }

    #[test]
    fn intent_reuse_and_uncertain_block() {
        let first = next_change_intent(None, command(), false).expect("intent");
        assert!(valid_command_key(&first.key));
        let again = next_change_intent(Some(first.clone()), command(), true).expect("reuse");
        assert_eq!(again.key, first.key);
        let mut changed = command();
        changed.request.reason = "Guest moved earlier".to_owned();
        assert!(next_change_intent(Some(first.clone()), changed.clone(), true).is_none());
        let fresh = next_change_intent(Some(first.clone()), changed, false).expect("fresh terms");
        assert_ne!(fresh.key, first.key);
    }

    #[test]
    fn request_from_drafts_builds_lines() {
        let mut drafts = line_drafts(&[stay("s1", "reserved")]);
        drafts[0].type_id = "deluxe".to_owned();
        drafts[0].rate_id = "rack".to_owned();
        drafts[0].child_ages = "4, 7".to_owned();
        let req = request_from_drafts(
            &reservation("confirmed"),
            "Guest moved later",
            Some("Quiet".to_owned()),
            None,
            None,
            &drafts,
            "2026-01-15",
        )
        .expect("request");
        assert_eq!(req.rooms.len(), 1);
        assert_eq!(req.rooms[0].child_ages, vec![4, 7]);
        assert_eq!(req.reservation_id, "res1");
    }

    #[derive(Clone)]
    struct Fake {
        log: Arc<Mutex<Vec<(String, Vec<(String, String)>, String)>>>,
        reply: (u16, String),
    }

    impl Fake {
        fn calls(&self) -> Vec<(String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log").clone()
        }
    }

    impl Transport for Fake {
        fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            Err("get is not used by change".to_owned())
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log").push((
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by change".to_owned())
        }
    }

    fn http_port(reply: (u16, &str)) -> (HttpReservationChangePort<Fake>, Fake) {
        let fake = Fake {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: (reply.0, reply.1.to_owned()),
        };
        let context = Context::new(
            "company1",
            "assign1",
            7,
            2,
            Some("main".to_owned()),
            None,
        )
        .expect("context");
        let port = HttpReservationChangePort::new(
            "https://api.example.test/",
            "acme",
            "https://acme.example.test",
            vec![("authorization".to_owned(), "Bearer stale".to_owned())],
            Some(context),
            fake.clone(),
        )
        .expect("port");
        (port, fake)
    }

    #[test]
    fn http_posts_flat_command_with_headers() {
        let (port, fake) = http_port((
            200,
            r#"{"data":{"id":"res1","propertyId":"prop1","version":4},"context":{}}"#,
        ));
        let cmd = command();
        let receipt = run(port.reservation_change(&cmd, "change-key-0001")).expect("receipt");
        assert_eq!(receipt.version, 4);
        let calls = fake.calls();
        assert_eq!(calls.len(), 1);
        let (url, headers, body) = &calls[0];
        assert!(url.contains("/api/v1/holdings/acme/pms/reservation"), "{url}");
        assert!(url.contains("branch=main"), "{url}");
        let header = |name: &str| {
            headers
                .iter()
                .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
        };
        assert_eq!(header("idempotency-key").as_deref(), Some("change-key-0001"));
        assert_eq!(header("origin").as_deref(), Some("https://acme.example.test"));
        assert_eq!(header("content-type").as_deref(), Some("application/json"));
        assert_eq!(header("x-erpx-context-company").as_deref(), Some("company1"));
        assert_eq!(header("x-erpx-context-revision").as_deref(), Some("7"));
        assert_eq!(header("x-erpx-context-assignment").as_deref(), Some("assign1"));
        assert_eq!(
            header("x-erpx-context-assignment-version").as_deref(),
            Some("2")
        );
        assert!(header("authorization").is_none());
        let sent: Value = serde_json::from_str(body).expect("sent body");
        assert_eq!(sent["operation"], "reservation.change");
        assert_eq!(sent["reservationId"], "res1");
    }

    #[test]
    fn http_without_context_strips_caller_stamp_headers() {
        let fake = Fake {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: (
                200,
                r#"{"data":{"id":"res1","propertyId":"prop1","version":4},"context":{}}"#.to_owned(),
            ),
        };
        let port = HttpReservationChangePort::new(
            "https://api.example.test/",
            "acme",
            "https://acme.example.test",
            vec![
                ("x-erpx-context-company".to_owned(), "forged".to_owned()),
                ("x-erpx-context-revision".to_owned(), "99".to_owned()),
                ("x-erpx-context-assignment".to_owned(), "forged".to_owned()),
                (
                    "x-erpx-context-assignment-version".to_owned(),
                    "99".to_owned(),
                ),
                ("x-erpx-workspace-branch".to_owned(), "forged".to_owned()),
                (
                    "x-erpx-workspace-department".to_owned(),
                    "forged".to_owned(),
                ),
                ("x-custom".to_owned(), "keep".to_owned()),
            ],
            None,
            fake.clone(),
        )
        .expect("port");
        let cmd = command();
        run(port.reservation_change(&cmd, "change-key-0001")).expect("receipt");
        let calls = fake.calls();
        assert_eq!(calls.len(), 1);
        let headers = &calls[0].1;
        for seen in CTX_HEADERS {
            assert!(
                headers.iter().all(|(name, _)| !name.eq_ignore_ascii_case(seen)),
                "caller stamp header leaked: {seen}"
            );
        }
        assert!(
            headers
                .iter()
                .any(|(name, value)| name == "x-custom" && value == "keep")
        );
    }

    #[test]
    fn http_maps_errors() {
        let (port, _) = http_port((
            409,
            r#"{"error":{"code":"PMS_ALREADY_CHECKED_IN","message":"Handle the checked-in stay first"}}"#,
        ));
        let cmd = command();
        let err = run(port.reservation_change(&cmd, "change-key-0001")).expect_err("conflict");
        assert!(matches!(err, PmsError::Conflict(ref m) if m.contains("checked-in")));
        assert!(matches!(&err, PmsError::Conflict(m) if m.contains("PMS_ALREADY_CHECKED_IN")));
        let (port, _) = http_port((
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
        ));
        let err = run(port.reservation_change(&cmd, "change-key-0001")).expect_err("auth");
        assert!(matches!(err, PmsError::Unauthorized));
        let (port, _) = http_port((
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"Role cannot change"}}"#,
        ));
        let err = run(port.reservation_change(&cmd, "change-key-0001")).expect_err("forbidden");
        assert!(matches!(err, PmsError::Forbidden));
    }

    #[test]
    fn http_rejects_bad_key_without_posting() {
        let (port, fake) = http_port((200, "{}"));
        let cmd = command();
        let err = run(port.reservation_change(&cmd, "not a key")).expect_err("bad key");
        assert!(matches!(err, PmsError::Invalid(_)));
        assert!(fake.calls().is_empty());
    }
}
