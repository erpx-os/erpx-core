//! Native staff-scope booking availability/quote search.
//!
//! Mirrors the retained TypeScript `staffBookingSearch(actor, propertyId,
//! operation, input)` (`application/pms-booking.ts:595-624`) over
//! `bookingOffers`/`bookingQuote` (`pms-booking-domain.ts`): the
//! workspace-scope refusal, the `searchSchema`/`roomSelectionSchema`
//! bounds and the throwaway planner-trial pricing. Like the guest
//! `public_quote`/`public_offers` producers in `application::booking`,
//! nothing is persisted: the caller owns the transaction (the locked
//! snapshot read) and composition keeps the `pms.reservations`
//! permission and the `history` purchase guard before calling here, so
//! this module mints no session, permission or purchase authority.
//!
//! Staff differences from the guest producers are deliberate: every rate
//! is offered (not only published public rates), room selections allow
//! 1..=50 lines at quantity up to 200, an optional group `blockId`
//! rides the planner trial, and the quote result is the bare
//! `bookingQuote` value (no signed token). The retained
//! receipt-allocation hydrate step stays caller-side, as in
//! `application::booking`.
use crate::application::booking::{PmsPublicBookingRepository, PmsPublicBookingSnapshot};
use crate::application::room_board::PmsBoardFuture;
use crate::domain::booking::record_invalid;
use crate::domain::import_simulate::{
    JiffLocalDeadline, ReservationContext, ReservationCreateInput, ReservationGuestInput,
    ReservationLineInput, SimulateError, plan_reservation_create,
};
use crate::domain::property_cutover::{CutoverFacts, project_cutover_facts};
use crate::domain::quote::{CollectionFacts, collection_amounts, json_string};
use crate::domain::room_board::{PmsPropertyRow, PmsRecord};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Workspace facts the retained handler reads off the actor before any
/// pricing: the company (and branch, when the actor carries one) the
/// property must belong to, plus the department/beta refusals. The
/// `pms.reservations` permission and purchase guard are checked by
/// composition before this producer runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffBookingScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub beta: bool,
}

/// The locked snapshot read the staff search prices against. Any
/// [`PmsPublicBookingRepository`] (the guest quote adapter included)
/// qualifies through the blanket impl below; tests bind a fake instead.
pub trait StaffBookingSearchRepository: Send {
    type Error: From<BusinessError> + Send;

    fn load_locked_snapshot<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, PmsPublicBookingSnapshot, Self::Error>;
}

impl<R: PmsPublicBookingRepository> StaffBookingSearchRepository for R {
    type Error = R::Error;

    fn load_locked_snapshot<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, PmsPublicBookingSnapshot, Self::Error> {
        <R as PmsPublicBookingRepository>::load_locked_snapshot(self, property_id)
    }
}

fn staff_invalid() -> BusinessError {
    BusinessError::invalid(
        "PMS_STAFF_SEARCH_REQUEST_INVALID",
        "Use one bounded staff booking search request.",
    )
}

fn staff_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PMS_NOT_FOUND",
        "Hotel not found in this workspace",
    )
}

fn staff_not_open() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PMS_NOT_OPEN",
        "This hotel is temporarily unavailable for bookings",
    )
}

/// Map the simulate planner's failures onto the retained static business
/// codes, exactly as the guest booking producers do.
fn simulate_business(error: &SimulateError) -> BusinessError {
    if error.abort {
        return error.abort_business_error();
    }
    let message = match error.code.as_str() {
        "PMS_QUOTE_CHANGED" => "Price or policy changed. Review a fresh quote",
        "PMS_SOLD_OUT" => "Not enough rooms on the requested date",
        "PMS_INVALID_DATES" => "Review the stay dates",
        "PMS_RATE_UNAVAILABLE" => "Rate is unavailable for these dates",
        "PMS_RATE_RESTRICTION" => "Stay length or occupancy exceeds this room's limits",
        "PMS_CHILD_RATE_REQUIRED" => "This rate has no configured price for a child's age",
        "PMS_MONEY_OVERFLOW" => "Booking total exceeds supported amount",
        "PMS_BLOCK_UNAVAILABLE" => "Group quota is unavailable or full",
        "PMS_EXTERNAL_REF_EXISTS" => "A booking reference for this channel already exists",
        "PMS_GUEST_REQUIRED" => "Enter guest details",
        "PMS_POLICY_TIME" => "Cancellation time does not exist on this date; contact the hotel",
        "PMS_RECORD_NOT_FOUND" => "Hotel item not found in this workspace.",
        _ => return record_invalid(),
    };
    let code: &'static str = match error.code.as_str() {
        "PMS_QUOTE_CHANGED" => "PMS_QUOTE_CHANGED",
        "PMS_SOLD_OUT" => "PMS_SOLD_OUT",
        "PMS_INVALID_DATES" => "PMS_INVALID_DATES",
        "PMS_RATE_UNAVAILABLE" => "PMS_RATE_UNAVAILABLE",
        "PMS_RATE_RESTRICTION" => "PMS_RATE_RESTRICTION",
        "PMS_CHILD_RATE_REQUIRED" => "PMS_CHILD_RATE_REQUIRED",
        "PMS_MONEY_OVERFLOW" => "PMS_MONEY_OVERFLOW",
        "PMS_BLOCK_UNAVAILABLE" => "PMS_BLOCK_UNAVAILABLE",
        "PMS_EXTERNAL_REF_EXISTS" => "PMS_EXTERNAL_REF_EXISTS",
        "PMS_GUEST_REQUIRED" => "PMS_GUEST_REQUIRED",
        "PMS_POLICY_TIME" => "PMS_POLICY_TIME",
        _ => "PMS_RECORD_NOT_FOUND",
    };
    BusinessError::new(error.kind, code, message)
}

fn valid_date(value: &str) -> bool {
    let mut parts = value.split('-');
    let (Some(y), Some(m), Some(d), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if y.chars().count() != 4 || m.chars().count() != 2 || d.chars().count() != 2 {
        return false;
    }
    let (Ok(y), Ok(m), Ok(d)) = (y.parse::<i64>(), m.parse::<u32>(), d.parse::<u32>()) else {
        return false;
    };
    if !(1..=12).contains(&m) {
        return false;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        31,
        30,
        31,
        31,
        30,
        31,
        31,
    ][(m - 1) as usize];
    (1..=days).contains(&d)
}

/// Days-from-civil ordinal for one `valid_date` value, used only for the
/// retained 1..=365-night search bound.
fn date_ordinal(value: &str) -> Option<i64> {
    let mut parts = value.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

fn valid_id_field(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 128
}

fn child_ages(raw: &Value) -> Result<Vec<i64>, BusinessError> {
    let ages: Vec<i64> = match raw.get("childAges") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(values)) if values.len() <= 20 => values
            .iter()
            .map(|value| value.as_i64().ok_or_else(staff_invalid))
            .collect::<Result<Vec<_>, _>>()?,
        _ => return Err(staff_invalid()),
    };
    if ages.iter().any(|age| !(0..=17).contains(age)) {
        return Err(staff_invalid());
    }
    Ok(ages)
}

fn quantity(raw: &Value, max: i64) -> Result<i64, BusinessError> {
    let quantity = match raw.get("quantity") {
        None | Some(Value::Null) => 1,
        Some(value) => value.as_i64().ok_or_else(staff_invalid)?,
    };
    if !(1..=max).contains(&quantity) {
        return Err(staff_invalid());
    }
    Ok(quantity)
}

/// The retained `searchSchema` after Zod defaults (`childAges` `[]`,
/// `quantity` 1), plus the unvalidated staff `blockId` the retained
/// availability branch forwards.
struct StaffSearch {
    arrival: String,
    departure: String,
    adults: i64,
    child_ages: Vec<i64>,
    quantity: i64,
    block_id: String,
}

fn parse_staff_search(raw: &Value) -> Result<StaffSearch, BusinessError> {
    let field = |key: &str| -> Result<String, BusinessError> {
        raw.get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(staff_invalid)
    };
    let arrival = field("arrival")?;
    let departure = field("departure")?;
    if !valid_date(&arrival) || !valid_date(&departure) {
        return Err(staff_invalid());
    }
    let nights = date_ordinal(&departure)
        .zip(date_ordinal(&arrival))
        .map(|(end, start)| end - start)
        .ok_or_else(staff_invalid)?;
    if !(1..=365).contains(&nights) {
        return Err(staff_invalid());
    }
    let adults = raw
        .get("adults")
        .and_then(Value::as_i64)
        .ok_or_else(staff_invalid)?;
    if !(1..=50).contains(&adults) {
        return Err(staff_invalid());
    }
    let block_id = raw
        .get("blockId")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_default();
    Ok(StaffSearch {
        arrival,
        departure,
        adults,
        child_ages: child_ages(raw)?,
        quantity: quantity(raw, 20)?,
        block_id,
    })
}

/// The retained staff quote input: `{rooms: roomSelection[1..=50],
/// blockId}` after Zod defaults (`roomSelectionSchema` quantity
/// 1..=200, `blockId` `""`).
fn parse_staff_quote(raw: &Value) -> Result<(Vec<ReservationLineInput>, String), BusinessError> {
    let rooms = raw
        .get("rooms")
        .and_then(Value::as_array)
        .ok_or_else(staff_invalid)?;
    if rooms.is_empty() || rooms.len() > 50 {
        return Err(staff_invalid());
    }
    let block_id = match raw.get("blockId") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(value)) => value.clone(),
        Some(_) => return Err(staff_invalid()),
    };
    let mut parsed = Vec::with_capacity(rooms.len());
    for line in rooms {
        let field = |key: &str| -> Result<String, BusinessError> {
            line.get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(staff_invalid)
        };
        let type_id = field("typeId")?;
        let rate_id = field("rateId")?;
        let arrival = field("arrival")?;
        let departure = field("departure")?;
        if !valid_id_field(&type_id)
            || !valid_id_field(&rate_id)
            || !valid_date(&arrival)
            || !valid_date(&departure)
        {
            return Err(staff_invalid());
        }
        let adults = line
            .get("adults")
            .and_then(Value::as_i64)
            .ok_or_else(staff_invalid)?;
        if !(1..=50).contains(&adults) {
            return Err(staff_invalid());
        }
        parsed.push(ReservationLineInput {
            type_id,
            rate_id,
            arrival,
            departure,
            adults,
            child_ages: child_ages(line)?,
            quantity: quantity(line, 200)?,
        });
    }
    Ok((parsed, block_id))
}

/// Render one stored `bookingPolicy` value in the retained key order
/// (`deadline`, `timezone`, `payment`, `collection`?, `feeTaxBps`,
/// `text`), mirroring `domain::quote::RoomPolicy::rendered`. The
/// embedded collection re-parses through [`CollectionFacts`] so its
/// defaults materialize exactly as the create-side quote render
/// (`domain::reservation::render_booking_quote`) emits them. Malformed
/// stored policy fails closed.
fn render_policy_value(policy: &Value) -> Result<String, BusinessError> {
    let deadline = policy
        .get("deadline")
        .and_then(Value::as_i64)
        .ok_or_else(record_invalid)?;
    let timezone = policy
        .get("timezone")
        .and_then(Value::as_str)
        .ok_or_else(record_invalid)?;
    let payment = policy
        .get("payment")
        .and_then(Value::as_str)
        .ok_or_else(record_invalid)?;
    let fee_tax_bps = policy
        .get("feeTaxBps")
        .and_then(Value::as_i64)
        .ok_or_else(record_invalid)?;
    let text = policy
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(record_invalid)?;
    let mut parts = vec![
        format!("\"deadline\":{deadline}"),
        format!("\"timezone\":{}", json_string(timezone)),
        format!("\"payment\":{}", json_string(payment)),
    ];
    if let Some(collection) = CollectionFacts::parse(policy.get("collection"))? {
        parts.push(format!("\"collection\":{}", collection.rendered()));
    }
    parts.push(format!("\"feeTaxBps\":{fee_tax_bps}"));
    parts.push(format!("\"text\":{}", json_string(text)));
    Ok(format!("{{{}}}", parts.join(",")))
}

fn staff_trial_id(key: &str, ordinal: &str) -> String {
    let digest = Sha256::digest(format!("pms-staff-quote:{key}:{ordinal}").as_bytes());
    let hexed = hex::encode(digest);
    format!(
        "{}-{}-{}-{}-{}",
        &hexed[0..8],
        &hexed[8..12],
        &hexed[12..16],
        &hexed[16..20],
        &hexed[20..32]
    )
}

fn staff_trial_uuids(key: &str, total_quantity: i64) -> Vec<String> {
    let mut uuids = vec![
        staff_trial_id(key, "guest"),
        staff_trial_id(key, "number"),
        staff_trial_id(key, "reservation"),
    ];
    for index in 0..total_quantity {
        uuids.push(staff_trial_id(key, &format!("account-{index}")));
        uuids.push(staff_trial_id(key, &format!("stay-{index}")));
    }
    uuids
}

/// Render one throwaway planner trial as a retained `bookingQuote`
/// value, mirroring the guest `trial_quote` rendering in
/// `application::booking` (the trial records are discarded).
fn staff_trial_quote(
    property: &PmsPropertyRow,
    cutover: &CutoverFacts,
    initial_records: &[PmsRecord],
    lines: &[ReservationLineInput],
    block_id: &str,
    now: i64,
    uuid_key: &str,
) -> Result<Value, BusinessError> {
    let currency_fallback = cutover.currency.clone().unwrap_or_default();
    let booking_policy = cutover.booking.as_ref().map(|facts| facts.simulate_facts());
    let uuids = staff_trial_uuids(uuid_key, lines.iter().map(|line| line.quantity).sum());
    let uuid_refs: Vec<&str> = uuids.iter().map(String::as_str).collect();
    let deadline_port = JiffLocalDeadline;
    let trial_input = ReservationCreateInput {
        guest_id: None,
        guest: Some(ReservationGuestInput {
            name: "Guest".to_owned(),
            email: "guest@example.com".to_owned(),
            phone: "+66".to_owned(),
        }),
        source: "direct".to_owned(),
        campaign_code: String::new(),
        external_ref: String::new(),
        group_name: String::new(),
        notes: String::new(),
        block_id: block_id.to_owned(),
        payment_pending: false,
        quote: None,
        rooms: lines.to_vec(),
    };
    let context = ReservationContext {
        business_date: &property.business_date,
        property_id: &property.id,
        currency: &currency_fallback,
        user_id: "staff:booking-search",
        now,
        pricing: cutover.pricing,
        booking_policy,
        deadline_port: &deadline_port,
    };
    let mut trial = initial_records.to_vec();
    let reservation_id = plan_reservation_create(&mut trial, &trial_input, &uuid_refs, &context)
        .map_err(|error| simulate_business(&error))?;
    let rendered =
        render_trial_quote(property, &trial, lines, &reservation_id, &currency_fallback)?;
    serde_json::from_str(&rendered).map_err(|_| record_invalid())
}

/// Hand-render one throwaway planner trial as the retained
/// `JSON.stringify(bookingQuote(...))` string, in canonical field
/// order. The staff UI re-stringifies the received quote object and
/// the create planner byte-compares it (`PMS_QUOTE_CHANGED`), so the
/// emitted order must match `domain::reservation::render_booking_quote`
/// exactly — a `serde_json::Map` would sort keys alphabetically. The
/// caller parses this string back to a `Value` (the crate enables
/// serde_json `preserve_order`, so the parsed object serializes in
/// this same order). Collection due/render and name defaults reuse
/// the domain quote kernel; the line and quote-level policies are
/// the planner-stamped `bookingPolicy` values, which already carry
/// the earliest-policy mutation.
fn render_trial_quote(
    property: &PmsPropertyRow,
    trial: &[PmsRecord],
    lines: &[ReservationLineInput],
    reservation_id: &str,
    currency_fallback: &str,
) -> Result<String, BusinessError> {
    let stays: Vec<&PmsRecord> = trial
        .iter()
        .filter(|record| {
            record.kind == "stay"
                && record.data.get("reservationId").and_then(Value::as_str) == Some(reservation_id)
        })
        .collect();
    let mut cursor = 0_usize;
    let mut rendered_lines: Vec<String> = Vec::with_capacity(lines.len());
    let mut policies: Vec<Option<(i64, String)>> = Vec::with_capacity(lines.len());
    let mut grand_total: i64 = 0;
    let mut grand_due_now: i64 = 0;
    for line in lines {
        let stay = stays.get(cursor).ok_or_else(record_invalid)?;
        cursor += line.quantity as usize;
        let prices = stay
            .data
            .get("prices")
            .and_then(Value::as_array)
            .ok_or_else(record_invalid)?;
        let mut single_total: i64 = 0;
        let mut nights: Vec<String> = Vec::with_capacity(prices.len());
        for price in prices {
            let total = price
                .get("total")
                .and_then(Value::as_i64)
                .ok_or_else(record_invalid)?;
            single_total = single_total.checked_add(total).ok_or_else(record_invalid)?;
            nights.push(format!(
                "{{\"date\":{},\"net\":{},\"service\":{},\"tax\":{},\"total\":{}}}",
                json_string(
                    price
                        .get("date")
                        .and_then(Value::as_str)
                        .ok_or_else(record_invalid)?
                ),
                price
                    .get("net")
                    .and_then(Value::as_i64)
                    .ok_or_else(record_invalid)?,
                price
                    .get("service")
                    .and_then(Value::as_i64)
                    .ok_or_else(record_invalid)?,
                price
                    .get("tax")
                    .and_then(Value::as_i64)
                    .ok_or_else(record_invalid)?,
                total,
            ));
        }
        let rate = trial
            .iter()
            .find(|record| record.kind == "rate" && record.id == line.rate_id)
            .ok_or_else(record_invalid)?;
        let room_name = trial
            .iter()
            .find(|record| record.kind == "room_type" && record.id == line.type_id)
            .and_then(|record| record.data.get("name"))
            .and_then(Value::as_str)
            .ok_or_else(record_invalid)?;
        let collection = CollectionFacts::parse(rate.data.get("collection"))?;
        let (single_due_now, collection_rendered) =
            collection_amounts(i128::from(single_total), collection.as_ref());
        let single_due_now = i64::try_from(single_due_now).map_err(|_| record_invalid())?;
        let total = single_total
            .checked_mul(line.quantity)
            .ok_or_else(record_invalid)?;
        let due_now = single_due_now
            .checked_mul(line.quantity)
            .ok_or_else(record_invalid)?;
        grand_total = grand_total.checked_add(total).ok_or_else(record_invalid)?;
        grand_due_now = grand_due_now
            .checked_add(due_now)
            .ok_or_else(record_invalid)?;
        let policy = match stay.data.get("bookingPolicy").filter(|v| !v.is_null()) {
            Some(policy) => {
                let deadline = policy
                    .get("deadline")
                    .and_then(Value::as_i64)
                    .ok_or_else(record_invalid)?;
                Some((deadline, render_policy_value(policy)?))
            }
            None => None,
        };
        let policy_part = policy.as_ref().map_or_else(String::new, |(_, rendered)| {
            format!(",\"policy\":{rendered}")
        });
        policies.push(policy);
        let children: Vec<String> = line.child_ages.iter().map(|age| age.to_string()).collect();
        rendered_lines.push(format!(
            "{{\"typeId\":{},\"rateId\":{},\"arrival\":{},\"departure\":{},\"adults\":{},\"childAges\":[{}],\"quantity\":{},\"roomName\":{},\"rateName\":{},\"inclusions\":{}{},\"nights\":[{}],\"total\":{},\"dueNow\":{},\"dueAtHotel\":{},\"collection\":{}}}",
            json_string(&line.type_id),
            json_string(&line.rate_id),
            json_string(&line.arrival),
            json_string(&line.departure),
            line.adults,
            children.join(","),
            line.quantity,
            json_string(room_name),
            json_string(
                rate.data
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
            ),
            json_string(
                rate.data
                    .get("package")
                    .and_then(Value::as_str)
                    .unwrap_or("")
            ),
            policy_part,
            nights.join(","),
            total,
            due_now,
            total - due_now,
            collection_rendered,
        ));
    }
    let earliest_policy = policies
        .iter()
        .flatten()
        .min_by_key(|(deadline, _)| *deadline)
        .map(|(_, rendered)| rendered.clone());
    let quote_policy =
        earliest_policy.map_or_else(String::new, |rendered| format!(",\"policy\":{rendered}"));
    Ok(format!(
        "{{\"propertyId\":{},\"currency\":{},\"lines\":[{}],\"total\":{},\"dueNow\":{},\"dueAtHotel\":{}{}}}",
        json_string(&property.id),
        json_string(currency_fallback),
        rendered_lines.join(","),
        grand_total,
        grand_due_now,
        grand_total - grand_due_now,
        quote_policy,
    ))
}

/// Staff booking search (`availability` offers sorted by total, or one
/// `quote`), mirroring the retained `staffBookingSearch`. Composition
/// has already required the `pms.reservations` permission and the
/// `history` purchase guard on its authorizer-bound unit; the scope
/// refusal, schema bounds and trial pricing run here on the caller's
/// locked snapshot. Nothing is persisted.
pub async fn staff_booking_search<R>(
    repository: &mut R,
    scope: &StaffBookingScope,
    property_id: &str,
    action: &str,
    input: &Value,
    now: i64,
) -> Result<Value, R::Error>
where
    R: StaffBookingSearchRepository,
{
    if scope
        .department_id
        .as_deref()
        .is_some_and(|value| !value.is_empty())
        || scope.beta
    {
        return Err(staff_not_found().into());
    }
    let snapshot = repository.load_locked_snapshot(property_id).await?;
    if snapshot.property.id != property_id {
        return Err(staff_not_found().into());
    }
    let branch_blocked = scope
        .branch_id
        .as_deref()
        .is_some_and(|branch| !branch.is_empty() && branch != snapshot.property.branch_id);
    if snapshot.property.company_id != scope.company_id || branch_blocked {
        return Err(staff_not_found().into());
    }
    let property = snapshot.property.clone();
    match action {
        "availability" => {
            let search = parse_staff_search(input).map_err(R::Error::from)?;
            if property.state != "open" {
                return Ok(Value::Array(Vec::new()));
            }
            let cutover = project_cutover_facts(&property, &property.company_id)
                .map_err(R::Error::from)?
                .ok_or_else(|| R::Error::from(staff_not_found()))?;
            let mut offers = Vec::new();
            for rate in snapshot
                .records
                .iter()
                .filter(|record| record.kind == "rate")
            {
                let Some(type_id) = rate.data.get("typeId").and_then(Value::as_str) else {
                    continue;
                };
                let line = ReservationLineInput {
                    type_id: type_id.to_owned(),
                    rate_id: rate.id.clone(),
                    arrival: search.arrival.clone(),
                    departure: search.departure.clone(),
                    adults: search.adults,
                    child_ages: search.child_ages.clone(),
                    quantity: search.quantity,
                };
                let key = format!("staff-availability:{}:{}", property.id, rate.id);
                if let Ok(quote) = staff_trial_quote(
                    &property,
                    &cutover,
                    &snapshot.records,
                    &[line],
                    &search.block_id,
                    now,
                    &key,
                ) {
                    offers.push(quote);
                }
            }
            offers.sort_by_key(|quote| {
                quote
                    .get("total")
                    .and_then(Value::as_i64)
                    .unwrap_or(i64::MAX)
            });
            Ok(Value::Array(offers))
        }
        "quote" => {
            let (rooms, block_id) = parse_staff_quote(input).map_err(R::Error::from)?;
            if property.state != "open" {
                return Err(staff_not_open().into());
            }
            let cutover = project_cutover_facts(&property, &property.company_id)
                .map_err(R::Error::from)?
                .ok_or_else(|| R::Error::from(staff_not_found()))?;
            let key = format!("staff-quote:{}", property.id);
            let quote = staff_trial_quote(
                &property,
                &cutover,
                &snapshot.records,
                &rooms,
                &block_id,
                now,
                &key,
            )
            .map_err(R::Error::from)?;
            Ok(quote)
        }
        _ => Err(BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::room_board::not_found;
    use serde_json::json;

    struct FakeSnapshotRepository {
        snapshot: Option<PmsPublicBookingSnapshot>,
        loads: usize,
    }

    impl StaffBookingSearchRepository for FakeSnapshotRepository {
        type Error = BusinessError;

        fn load_locked_snapshot<'a>(
            &'a mut self,
            _property_id: &'a str,
        ) -> PmsBoardFuture<'a, PmsPublicBookingSnapshot, Self::Error> {
            Box::pin(async move {
                self.loads += 1;
                self.snapshot.clone().ok_or_else(not_found)
            })
        }
    }

    fn now() -> i64 {
        "2026-11-04T00:00:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_millisecond()
    }

    fn scope() -> StaffBookingScope {
        StaffBookingScope {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            beta: false,
        }
    }

    fn record(id: &str, kind: &str, data: Value) -> PmsRecord {
        PmsRecord {
            id: id.into(),
            kind: kind.into(),
            version: 1,
            updated_at: 1,
            data,
        }
    }

    fn rate(id: &str, market: &str, price: i64, stop_sell: bool) -> PmsRecord {
        record(
            id,
            "rate",
            json!({
                "name": id.to_uppercase(),
                "typeId": "type-1",
                "market": market,
                "active": true,
                "stopSell": stop_sell,
                "closedArrival": false,
                "closedDeparture": false,
                "from": "2020-01-01",
                "to": "2099-12-31",
                "minNights": 1,
                "maxNights": 365,
                "includedGuests": 2,
                "extraAdult": 0,
                "price": price,
                "package": "Breakfast",
                "calendar": [],
                "childBands": [],
                "collection": {"method": "pay_at_hotel", "depositPercent": 30, "changesAllowed": true}
            }),
        )
    }

    fn snapshot(state: &str) -> PmsPublicBookingSnapshot {
        let property = PmsPropertyRow {
            id: "property".into(),
            company_id: "company".into(),
            branch_id: "branch".into(),
            name: "Riverside".into(),
            business_date: "2026-11-04".into(),
            state: state.into(),
            config_json: json!({
                "currency": "THB",
                "minorUnit": 2,
                "taxBps": 0,
                "serviceBps": 0,
                "taxInclusive": false,
                "timezone": "Asia/Bangkok",
                "checkIn": "14:00",
                "accounts": {"cash": "cash", "edc": "edc-clearing"},
                "onlineAccounting": {"approvedBy": "finance"},
                "booking": {
                    "published": true,
                    "cancellationDays": 7,
                    "cancellationTime": "12:00",
                    "rateIds": ["rate-1"]
                }
            })
            .to_string(),
            version: 1,
        };
        let records = vec![
            record(
                "type-1",
                "room_type",
                json!({"name": "Deluxe", "capacity": 2}),
            ),
            record(
                "room-1",
                "room",
                json!({"typeId": "type-1", "active": true, "name": "101"}),
            ),
            rate("rate-1", "public", 1_000, false),
            rate("rate-2", "direct", 500, false),
            rate("rate-3", "direct", 100, true),
        ];
        PmsPublicBookingSnapshot { property, records }
    }

    fn repository(state: &str) -> FakeSnapshotRepository {
        FakeSnapshotRepository {
            snapshot: Some(snapshot(state)),
            loads: 0,
        }
    }

    fn quote_input(rate_id: &str) -> Value {
        json!({"rooms": [{
            "typeId": "type-1", "rateId": rate_id,
            "arrival": "2026-11-10", "departure": "2026-11-11",
            "adults": 2, "childAges": [], "quantity": 1
        }]})
    }

    fn search_input() -> Value {
        json!({
            "arrival": "2026-11-10", "departure": "2026-11-11",
            "adults": 2, "childAges": [], "quantity": 1
        })
    }

    #[tokio::test]
    async fn staff_quote_prices_a_non_public_rate_without_a_token() {
        let mut repository = repository("open");
        let quote = staff_booking_search(
            &mut repository,
            &scope(),
            "property",
            "quote",
            &quote_input("rate-2"),
            now(),
        )
        .await
        .unwrap();
        assert_eq!(quote["propertyId"], "property");
        assert_eq!(quote["total"], 500);
        assert_eq!(quote["lines"][0]["rateId"], "rate-2");
        assert_eq!(quote["lines"][0]["roomName"], "Deluxe");
        assert!(quote.get("token").is_none());
    }

    #[tokio::test]
    async fn staff_availability_offers_every_available_rate_sorted_by_total() {
        let mut repository = repository("open");
        let offers = staff_booking_search(
            &mut repository,
            &scope(),
            "property",
            "availability",
            &search_input(),
            now(),
        )
        .await
        .unwrap();
        let offers = offers.as_array().unwrap();
        assert_eq!(offers.len(), 2);
        assert_eq!(offers[0]["total"], 500);
        assert_eq!(offers[0]["lines"][0]["rateId"], "rate-2");
        assert_eq!(offers[1]["total"], 1_000);
        assert_eq!(offers[1]["lines"][0]["rateId"], "rate-1");
    }

    #[tokio::test]
    async fn staff_scope_refusals_are_the_workspace_404() {
        for refused in [
            StaffBookingScope {
                company_id: "other".into(),
                ..scope()
            },
            StaffBookingScope {
                branch_id: Some("other-branch".into()),
                ..scope()
            },
        ] {
            let mut repository = repository("open");
            let error = staff_booking_search(
                &mut repository,
                &refused,
                "property",
                "quote",
                &quote_input("rate-1"),
                now(),
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "PMS_NOT_FOUND");
        }
        for refused in [
            StaffBookingScope {
                department_id: Some("dept-1".into()),
                ..scope()
            },
            StaffBookingScope {
                beta: true,
                ..scope()
            },
        ] {
            let mut repository = repository("open");
            let error = staff_booking_search(
                &mut repository,
                &refused,
                "property",
                "quote",
                &quote_input("rate-1"),
                now(),
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "PMS_NOT_FOUND");
            assert_eq!(repository.loads, 0);
        }
    }

    #[tokio::test]
    async fn staff_closed_hotel_quotes_nothing_and_offers_empty() {
        let mut repository = repository("closing");
        let error = staff_booking_search(
            &mut repository,
            &scope(),
            "property",
            "quote",
            &quote_input("rate-1"),
            now(),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_NOT_OPEN");
        let offers = staff_booking_search(
            &mut repository,
            &scope(),
            "property",
            "availability",
            &search_input(),
            now(),
        )
        .await
        .unwrap();
        assert_eq!(offers, json!([]));
    }

    #[tokio::test]
    async fn staff_search_refuses_malformed_input_and_unknown_action() {
        let mut repository = repository("open");
        let reversed = json!({
            "arrival": "2026-11-11", "departure": "2026-11-10", "adults": 2
        });
        let error = staff_booking_search(
            &mut repository,
            &scope(),
            "property",
            "availability",
            &reversed,
            now(),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_STAFF_SEARCH_REQUEST_INVALID");
        let error = staff_booking_search(
            &mut repository,
            &scope(),
            "property",
            "quote",
            &json!({"rooms": []}),
            now(),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_STAFF_SEARCH_REQUEST_INVALID");
        let error = staff_booking_search(
            &mut repository,
            &scope(),
            "property",
            "offers",
            &search_input(),
            now(),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
    }
    #[tokio::test]
    async fn staff_quote_stringifies_canonically_and_verifies_at_create() {
        use crate::domain::reservation::{
            PmsReservationActor, PmsReservationCommand, PmsReservationCommandInput,
            PmsReservationCreateInput, PmsReservationFacts, PmsReservationGuestInput,
            PmsReservationLine, PmsReservationOperation, plan_reservation_command,
        };
        use crate::domain::room_board::PmsBoardActor;
        use erpx_platform_shared_server::public::CommandKey;

        let mut repository = repository("open");
        let quote = staff_booking_search(
            &mut repository,
            &scope(),
            "property",
            "quote",
            &quote_input("rate-2"),
            now(),
        )
        .await
        .unwrap();
        // Canonical field order byte-exact: the UI stringifies the
        // received object in wire order and create re-renders it.
        let deadline: i64 = "2026-11-03T05:00:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_millisecond();
        let policy = format!(
            "{{\"deadline\":{deadline},\"timezone\":\"Asia/Bangkok\",\"payment\":\"pay_at_hotel\",\
             \"collection\":{{\"method\":\"pay_at_hotel\",\"depositPercent\":30,\"changesAllowed\":true}},\
             \"feeTaxBps\":0,\"text\":\"Free cancellation until 2026-11-03 12:00 (Asia/Bangkok). \
             After this deadline, contact the hotel. Pay at the hotel.\"}}"
        );
        let line = format!(
            "{{\"typeId\":\"type-1\",\"rateId\":\"rate-2\",\"arrival\":\"2026-11-10\",\
             \"departure\":\"2026-11-11\",\"adults\":2,\"childAges\":[],\"quantity\":1,\
             \"roomName\":\"Deluxe\",\"rateName\":\"RATE-2\",\"inclusions\":\"Breakfast\",\
             \"policy\":{policy},\
             \"nights\":[{{\"date\":\"2026-11-10\",\"net\":500,\"service\":0,\"tax\":0,\"total\":500}}],\
             \"total\":500,\"dueNow\":0,\"dueAtHotel\":500,\
             \"collection\":{{\"method\":\"pay_at_hotel\",\"depositPercent\":30,\"changesAllowed\":true}}}}"
        );
        let expected = format!(
            "{{\"propertyId\":\"property\",\"currency\":\"THB\",\"lines\":[{line}],\
             \"total\":500,\"dueNow\":0,\"dueAtHotel\":500,\"policy\":{policy}}}"
        );
        let rendered = serde_json::to_string(&quote).unwrap();
        assert_eq!(rendered, expected);

        // The same string must verify byte-exact in the create planner.
        let snapshot = snapshot("open");
        let mut facts = PmsReservationFacts::empty(snapshot.property.clone());
        facts.room_types = snapshot
            .records
            .iter()
            .filter(|record| record.kind == "room_type")
            .cloned()
            .collect();
        facts.rooms = snapshot
            .records
            .iter()
            .filter(|record| record.kind == "room")
            .cloned()
            .collect();
        facts.rates = snapshot
            .records
            .iter()
            .filter(|record| record.kind == "rate")
            .cloned()
            .collect();
        let actor = PmsReservationActor {
            board: PmsBoardActor {
                user_id: "user".into(),
                company_id: "company".into(),
                branch_id: Some("branch".into()),
                department_id: None,
                permissions: vec!["pms.reservations".into()],
                modules: vec!["pms".into()],
                expires_at: 10_000,
            },
            assignment_id: "assignment".into(),
            role: "pms_reservation".into(),
            revision: 1,
            assignment_version: 1,
        };
        let command = PmsReservationCommand {
            operation: PmsReservationOperation::Create,
            property_id: "property".into(),
            expected_version: 1,
            input: PmsReservationCommandInput::Create(PmsReservationCreateInput {
                guest_id: None,
                guest: Some(PmsReservationGuestInput {
                    name: "Guest".into(),
                    email: "guest@example.test".into(),
                    phone: "0800000000".into(),
                }),
                source: "front desk".into(),
                campaign_code: String::new(),
                external_ref: String::new(),
                group_name: String::new(),
                notes: String::new(),
                block_id: String::new(),
                quote: Some(rendered),
                payment_pending: false,
                currency: Some("THB".into()),
                rooms: vec![PmsReservationLine {
                    type_id: "type-1".into(),
                    rate_id: "rate-2".into(),
                    arrival: "2026-11-10".into(),
                    departure: "2026-11-11".into(),
                    adults: 2,
                    child_ages: vec![],
                    quantity: 1,
                }],
            }),
        };
        let key = CommandKey::new("staff-quote-roundtrip-01").unwrap();
        let plan = plan_reservation_command(&actor, &key, &facts, &command, now()).unwrap();
        assert_eq!(plan.reservation.data["state"], "confirmed");
        assert!(plan.reservation.data.get("bookingPolicy").is_some());
    }
}
