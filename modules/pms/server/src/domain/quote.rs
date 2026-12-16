//! Shared PMS booking-quote kernel: the local-deadline port, the room
//! policy / collection rendering and the due-now derivation the retained
//! `bookingQuote` (`pms-booking-domain.ts:105-110,170-271`) computes.
//! Extracted from `domain::import_simulate` so the staff reservation
//! planner prices and verifies quotes with the same code the import
//! simulation and public booking paths already proved against the TS
//! goldens; `import_simulate` re-exports the moved items so its public
//! surface does not churn. Nightly pricing stays in each planner.
use super::room_board::parse_date;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

/// The retained `PMS_POLICY_TIME` failure (`pms-booking-domain.ts:192-196`):
/// the cancellation wall time does not exist or cannot be resolved on
/// that date.
pub(crate) fn policy_time_error() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PMS_POLICY_TIME",
        "Cancellation time does not exist on this date; contact the hotel",
    )
}

/// The booking-settings facts a quote's room policies price from: the
/// property `config.booking` cancellation defaults plus the `timezone`
/// and `checkIn` the retained derivation reads (`pms-booking-domain.ts:
/// 201-205`; projected from `pms_properties.config_json` by
/// `domain::property_cutover::project_cutover_facts`). Presence is the
/// whole gate — the retained `roomPolicy` ignores `published`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BookingPolicyFacts<'a> {
    pub timezone: &'a str,
    pub check_in: &'a str,
    pub cancellation_days: i64,
    pub cancellation_time: &'a str,
}

/// The local-deadline port: epoch milliseconds of one wall-clock
/// `date`+`time` (`HH:MM`) in an IANA `timezone`, exactly as the retained
/// `localDeadline` (`pms-booking-domain.ts:170-200`) computes it —
/// including rejecting wall times inside a DST gap and resolving an
/// autumn-overlap wall time to its earlier instant. Implementations
/// report every unresolvable input as [`policy_time_error`]'s failure;
/// the planners never guess an offset.
pub trait LocalDeadlinePort: Send + Sync {
    fn local_deadline(&self, date: &str, time: &str, timezone: &str) -> Result<i64, BusinessError>;
}

/// jiff-backed deadline port over the bundled IANA database (the same
/// `TimeZone::get` resolution the operations/support owners use).
///
/// The TS fixed-point iteration is replicated literally so every zone —
/// including DST gaps, overlaps and exotic historical transitions —
/// resolves exactly as `localDeadline` does: start from the desired wall
/// time read as UTC epoch, repeatedly correct by the difference between
/// the desired wall time and the candidate's wall time in the zone
/// (four passes, as retained), reject when the wall time does not exist
/// on that date, and on the autumn overlap step back one hour to the
/// earlier instant when that also reads as the desired wall time.
/// Unknown zones and unparseable dates/times fail closed with
/// `PMS_POLICY_TIME`.
#[derive(Clone, Copy, Debug, Default)]
pub struct JiffLocalDeadline;

impl LocalDeadlinePort for JiffLocalDeadline {
    fn local_deadline(&self, date: &str, time: &str, timezone: &str) -> Result<i64, BusinessError> {
        use jiff::tz::TimeZone;
        let zone = TimeZone::get(timezone).map_err(|_| policy_time_error())?;
        let days = parse_date(date).ok_or_else(policy_time_error)?;
        let (hh, mm) = parse_hh_mm(time).ok_or_else(policy_time_error)?;
        let desired = days
            .checked_mul(86_400_000)
            .and_then(|day_ms| day_ms.checked_add((hh * 60 + mm) * 60_000))
            .ok_or_else(policy_time_error)?;
        // The candidate instant's wall time in the zone, reinterpreted
        // as a UTC epoch — the retained `local(n)` reading.
        let wall = |instant_ms: i64| -> Result<i64, BusinessError> {
            let zoned = jiff::Timestamp::from_millisecond(instant_ms)
                .map_err(|_| policy_time_error())?
                .to_zoned(zone.clone());
            let as_utc = zoned
                .datetime()
                .to_zoned(TimeZone::UTC)
                .map_err(|_| policy_time_error())?;
            Ok(as_utc.timestamp().as_millisecond())
        };
        let mut result = desired;
        for _ in 0..4 {
            let correction = desired
                .checked_sub(wall(result)?)
                .ok_or_else(policy_time_error)?;
            result = result
                .checked_add(correction)
                .ok_or_else(policy_time_error)?;
        }
        if wall(result)? != desired {
            return Err(policy_time_error());
        }
        // On the autumn DST overlap use the earlier deadline.
        let earlier = result
            .checked_sub(3_600_000)
            .ok_or_else(policy_time_error)?;
        if wall(earlier)? == desired {
            result = earlier;
        }
        Ok(result)
    }
}

/// Strict `HH:MM` (`00:00`–`23:59`) parts; anything else is a wall time
/// the retained `Date.parse` form cannot name.
pub(crate) fn parse_hh_mm(value: &str) -> Option<(i64, i64)> {
    let bytes = value.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return None;
    }
    let digit = |byte: u8| -> Option<i64> {
        if byte.is_ascii_digit() {
            Some(i64::from(byte - b'0'))
        } else {
            None
        }
    };
    let (h1, h2, m1, m2) = (
        digit(bytes[0])?,
        digit(bytes[1])?,
        digit(bytes[3])?,
        digit(bytes[4])?,
    );
    let (hh, mm) = (h1 * 10 + h2, m1 * 10 + m2);
    if hh > 23 || mm > 59 {
        return None;
    }
    Some((hh, mm))
}

/// Civil-from-days (`YYYY-MM-DD` rendering of a `parse_date` day count).
fn format_day(days: i64) -> String {
    let days = days + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    format!(
        "{:04}-{:02}-{:02}",
        year_of_era + era * 400 + i64::from(month <= 2),
        month,
        day
    )
}

/// `JSON.stringify` string escaping (quote/backslash/control only,
/// non-ASCII raw) for the hand-rendered quote string.
pub(crate) fn json_string(value: &str) -> String {
    serde_json::to_string(&Value::from(value)).unwrap_or_default()
}

/// The online-payment sentence the retained policy text ends with when
/// money is due now (`pms-booking-domain.ts:204,260`).
pub(crate) const ONLINE_PAYMENT_TEXT: &str = "Pay the amount due now online; the remaining balance is due at the hotel. Room advances are separate from damage deposits.";
pub(crate) const PAY_AT_HOTEL_TEXT: &str = "Pay at the hotel.";

/// One line's retained `roomPolicy` result (`pms-booking-domain.ts:201-205`)
/// before the quote-level earliest-policy mutation
/// (`pms-booking-domain.ts:258-261`). `collection_rendered` is the same
/// rendering [`collection_amounts`] embeds in the quote line, present
/// only when the rate carries a collection object (the retained policy
/// omits an absent `collection` key entirely).
#[derive(Clone, Debug)]
pub(crate) struct RoomPolicy {
    pub(crate) deadline: i64,
    pub(crate) timezone: String,
    pub(crate) payment: &'static str,
    pub(crate) collection_rendered: Option<String>,
    pub(crate) fee_tax_bps: i64,
    pub(crate) text: String,
}

impl RoomPolicy {
    /// `JSON.stringify` rendering in the retained key order: `deadline`,
    /// `timezone`, `payment`, `collection` (when present), `feeTaxBps`,
    /// `text`.
    pub(crate) fn rendered(&self) -> String {
        let mut parts = vec![
            format!("\"deadline\":{}", self.deadline),
            format!("\"timezone\":{}", json_string(&self.timezone)),
            format!("\"payment\":{}", json_string(self.payment)),
        ];
        if let Some(collection) = &self.collection_rendered {
            parts.push(format!("\"collection\":{collection}"));
        }
        parts.push(format!("\"feeTaxBps\":{}", self.fee_tax_bps));
        parts.push(format!("\"text\":{}", json_string(&self.text)));
        format!("{{{}}}", parts.join(","))
    }

    /// The policy as the record value the engine stamps
    /// (`bookingPolicy: quoted.policy` / the line's `policy`).
    pub(crate) fn value(&self) -> Value {
        serde_json::from_str(&self.rendered()).unwrap_or(Value::Null)
    }
}

/// One rate's retained `collectionPolicy` (`pms-booking-domain.ts:43-51`)
/// after schema defaults (`depositPercent` 30, `changesAllowed` true).
/// Present-but-malformed stored data fails closed; absent or null is
/// the retained no-collection path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CollectionFacts {
    pub(crate) method: String,
    pub(crate) deposit_percent: i64,
    pub(crate) changes_allowed: bool,
    pub(crate) cancellations_allowed: Option<bool>,
    pub(crate) cancellation_days: Option<i64>,
    pub(crate) cancellation_time: Option<String>,
    pub(crate) cancellation_fee_percent: Option<i64>,
}

impl CollectionFacts {
    pub(crate) fn parse(value: Option<&Value>) -> Result<Option<Self>, BusinessError> {
        let Some(value) = value else {
            return Ok(None);
        };
        if value.is_null() {
            return Ok(None);
        }
        let bad = super::reservation::record_invalid;
        let object = value.as_object().ok_or_else(bad)?;
        let method = object
            .get("method")
            .and_then(Value::as_str)
            .filter(|method| !method.is_empty())
            .ok_or_else(bad)?
            .to_owned();
        let bounded = |key: &str, min: i64, max: i64| -> Result<i64, BusinessError> {
            object
                .get(key)
                .and_then(Value::as_i64)
                .filter(|amount| (min..=max).contains(amount))
                .ok_or_else(bad)
        };
        let deposit_percent = match object.get("depositPercent") {
            None | Some(Value::Null) => 30,
            Some(_) => bounded("depositPercent", 1, 99)?,
        };
        let changes_allowed = match object.get("changesAllowed") {
            None | Some(Value::Null) => true,
            Some(Value::Bool(value)) => *value,
            Some(_) => return Err(bad()),
        };
        let cancellations_allowed = match object.get("cancellationsAllowed") {
            None | Some(Value::Null) => None,
            Some(Value::Bool(value)) => Some(*value),
            Some(_) => return Err(bad()),
        };
        let cancellation_days = match object.get("cancellationDays") {
            None | Some(Value::Null) => None,
            Some(_) => Some(bounded("cancellationDays", 0, 365)?),
        };
        let cancellation_time = match object.get("cancellationTime") {
            None | Some(Value::Null) => None,
            Some(Value::String(value)) if parse_hh_mm(value).is_some() => Some(value.clone()),
            Some(_) => return Err(bad()),
        };
        let cancellation_fee_percent = match object.get("cancellationFeePercent") {
            None | Some(Value::Null) => None,
            Some(_) => Some(bounded("cancellationFeePercent", 0, 100)?),
        };
        Ok(Some(Self {
            method,
            deposit_percent,
            changes_allowed,
            cancellations_allowed,
            cancellation_days,
            cancellation_time,
            cancellation_fee_percent,
        }))
    }

    /// Quote-line rendering in the retained key order: `method`,
    /// `depositPercent`, `changesAllowed`, then each present optional.
    pub(crate) fn rendered(&self) -> String {
        let mut parts = vec![
            format!("\"method\":{}", json_string(&self.method)),
            format!("\"depositPercent\":{}", self.deposit_percent),
            format!("\"changesAllowed\":{}", self.changes_allowed),
        ];
        if let Some(value) = self.cancellations_allowed {
            parts.push(format!("\"cancellationsAllowed\":{value}"));
        }
        if let Some(value) = self.cancellation_days {
            parts.push(format!("\"cancellationDays\":{value}"));
        }
        if let Some(value) = &self.cancellation_time {
            parts.push(format!("\"cancellationTime\":{}", json_string(value)));
        }
        if let Some(value) = self.cancellation_fee_percent {
            parts.push(format!("\"cancellationFeePercent\":{value}"));
        }
        format!("{{{}}}", parts.join(","))
    }

    /// Retained `collectionAmounts` due-now for one room
    /// (`pms-booking-domain.ts:105-110`): `full` owes the whole total,
    /// `deposit` owes the ceiling percent, anything else owes nothing.
    pub(crate) fn due_now(&self, single_total: i128) -> i128 {
        match self.method.as_str() {
            "full" => single_total,
            "deposit" => (single_total * i128::from(self.deposit_percent) + 99) / 100,
            _ => 0,
        }
    }
}

/// Retained `collectionAmounts` for one room: the due-now amount and
/// the rendered collection object the quote line embeds. No collection
/// materializes the retained defaults.
pub(crate) fn collection_amounts(
    single_total: i128,
    collection: Option<&CollectionFacts>,
) -> (i128, String) {
    match collection {
        Some(collection) => (collection.due_now(single_total), collection.rendered()),
        None => (
            0,
            "{\"method\":\"pay_at_hotel\",\"depositPercent\":30,\"changesAllowed\":true}"
                .to_owned(),
        ),
    }
}

/// Retained structured `roomPolicy` (`pms-booking-domain.ts:201-205`):
/// `None` on the no-`config.booking` path; otherwise the collection's
/// cancellation overrides win over the booking defaults, a same-day
/// deadline never runs past check-in, and the deadline resolves
/// through the caller's [`LocalDeadlinePort`].
pub(crate) fn room_policy(
    facts: Option<BookingPolicyFacts<'_>>,
    collection: Option<&CollectionFacts>,
    arrival: &str,
    fee_tax_bps: i64,
    deadline_port: &dyn LocalDeadlinePort,
) -> Result<Option<RoomPolicy>, BusinessError> {
    let Some(facts) = facts else {
        return Ok(None);
    };
    let days = collection
        .and_then(|policy| policy.cancellation_days)
        .unwrap_or(facts.cancellation_days);
    let time = collection
        .and_then(|policy| policy.cancellation_time.clone())
        .unwrap_or_else(|| facts.cancellation_time.to_owned());
    let deadline_time: &str = if days == 0 && time.as_str() > facts.check_in {
        facts.check_in
    } else {
        &time
    };
    let date_days = parse_date(arrival)
        .ok_or_else(policy_time_error)?
        .checked_sub(days)
        .ok_or_else(policy_time_error)?;
    let date = format_day(date_days);
    let deadline = deadline_port.local_deadline(&date, deadline_time, facts.timezone)?;
    let fee = collection
        .and_then(|policy| policy.cancellation_fee_percent)
        .unwrap_or(0);
    let online = collection
        .is_some_and(|policy| !policy.method.is_empty() && policy.method != "pay_at_hotel");
    let head = if collection.is_some_and(|policy| policy.cancellations_allowed == Some(false)) {
        "Contact the hotel for cancellation.".to_owned()
    } else if fee != 0 {
        format!(
            "Cancellation fee {fee}% of the accepted stay total until {date} {deadline_time} ({}). After this deadline, contact the hotel.",
            facts.timezone
        )
    } else {
        format!(
            "Free cancellation until {date} {deadline_time} ({}). After this deadline, contact the hotel.",
            facts.timezone
        )
    };
    Ok(Some(RoomPolicy {
        deadline,
        timezone: facts.timezone.to_owned(),
        payment: if online { "online" } else { "pay_at_hotel" },
        collection_rendered: collection.map(CollectionFacts::rendered),
        fee_tax_bps,
        text: format!(
            "{head} {}",
            if online {
                ONLINE_PAYMENT_TEXT
            } else {
                PAY_AT_HOTEL_TEXT
            }
        ),
    }))
}
