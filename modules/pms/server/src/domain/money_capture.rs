//! PMS record-diff money-capture planning (pure).
//!
//! This mirrors the collecting phase of the retained
//! `capturePmsMoneyRecords` (`application/pms.ts:2142-2274`), which the
//! cutover-import persist runs against the initial snapshot and the
//! simulated records: changed stay-night prices first, then the changed
//! non-entry records in record order, then the caller's additional
//! quotes. The entry phase that follows it in TS (one ordered
//! carry/reversal/plain leg per new entry, executed by Finance) is
//! planned here as classification inputs: each new entry's own facts
//! plus the two record-graph resolutions the retained code makes before
//! handing over — a transfer's counter entry `originalId`, and a night
//! entry's top `PMS_RD_COMMAND_MONEY_SNAPSHOT` candidate by descending
//! numeric version suffix. Funding sums and the missing-night-candidate
//! denial stay with the Finance entry classifier
//! (`erpx_finance_server::public::pms_entry_money`), exactly as the
//! landed producer owns them; this module only extracts the legs.
//!
//! The quote/input shapes are PMS-local mirrors of the Finance ports
//! (`MoneySnapshotInput` / `PmsEntryMoneyInput`): this crate does not
//! depend on Finance, so composition converts field for field when it
//! binds `PgFinancePmsMoneyCapture` / `PgFinancePmsEntryMoney`. No PG
//! writes, locks or quotes happen here; the caller takes
//! `lock_money_snapshot_sources` on its unit before the first capture.
use crate::domain::room_board::PmsRecord;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::HashMap;

/// One changed-leg quote (`captureMoneySnapshots` row): the PMS-side
/// mirror of Finance `MoneySnapshotInput`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PmsMoneyQuote {
    pub source_type: String,
    pub source_id: String,
    pub amount_kind: String,
    pub transaction_date: String,
    pub currency: String,
    pub currency_scale: Option<i64>,
    pub amount_units: i64,
}

/// One funding source of a PMS entry (`row.data.funding[]`), in recorded
/// order: the PMS-side mirror of Finance `PmsEntryFunding`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PmsEntryFunding {
    pub entry_id: String,
    pub amount_units: i64,
}

/// One new `pms_entry` row for the Finance entry classifier: the PMS-side
/// mirror of Finance `PmsEntryMoneyInput`, with the transfer/night
/// resolutions already applied (branch-gated exactly as the retained
/// entry phase evaluates them).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PmsEntryMoneyInput {
    pub entry_id: String,
    pub transaction_date: String,
    pub total_units: i64,
    pub source_key: String,
    pub kind: String,
    pub original_id: Option<String>,
    pub funding: Vec<PmsEntryFunding>,
    pub provider_payment_offset_units: Option<i64>,
    pub transfer_original_source_id: Option<String>,
    pub night_candidate_source_id: Option<String>,
    pub currency: String,
    pub currency_scale: Option<i64>,
}

/// The property facts every quote/entry input reads (the retained
/// `s.property`: `businessDate` default transaction date, and
/// `config.currency` / `config.minorUnit`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneyCaptureFacts {
    pub business_date: String,
    pub currency: String,
    pub currency_scale: Option<i64>,
}

/// The `PMS_RD_COMMAND_MONEY_SNAPSHOT` candidates one night entry's
/// carry reads, already filtered by that read (company, stay-price
/// source type, `source_id LIKE '<stayId>:%'`, night amount kind and
/// entry total). Selection among them is [`top_night_candidate`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NightMoneyCandidates {
    pub entry_id: String,
    pub source_ids: Vec<String>,
}

/// The full pure plan for one persist: the quote batch (stay prices,
/// changed records, additional quotes — in that order) plus one
/// classification input per new entry, in simulated record order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneyCapturePlan {
    pub quotes: Vec<PmsMoneyQuote>,
    pub entries: Vec<PmsEntryMoneyInput>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PMS_MONEY_RECORD_INVALID",
        "Review the PMS money record details.",
    )
}

fn record_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PMS_RECORD_NOT_FOUND",
        "PMS_RECORD_NOT_FOUND",
    )
}

/// One minor-unit amount from a record field: an integer JSON number
/// (or an integral float / integer string) inside the retained
/// safe-integer bound. Anything else is `None`, mirroring the TS
/// `String(amount)` facts the Finance producer would reject.
fn amount(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Number(number)) => {
            if let Some(units) = number.as_i64() {
                Some(units)
            } else if let Some(units) = number.as_u64().and_then(|u| i64::try_from(u).ok()) {
                Some(units)
            } else {
                let units = number.as_f64()?;
                (units.fract() == 0.0 && units.abs() <= 9_007_199_254_740_991.0)
                    .then(|| units as i64)
            }
        }
        Some(Value::String(text)) => text.trim().parse().ok(),
        _ => None,
    }
}

fn text<'a>(data: &'a Value, field: &str) -> Option<&'a str> {
    data.get(field).and_then(Value::as_str)
}

fn quote(
    facts: &MoneyCaptureFacts,
    source_type: &str,
    source_id: String,
    amount_kind: String,
    transaction_date: &str,
    amount_units: i64,
) -> PmsMoneyQuote {
    PmsMoneyQuote {
        source_type: source_type.to_owned(),
        source_id,
        amount_kind,
        transaction_date: transaction_date.to_owned(),
        currency: facts.currency.clone(),
        currency_scale: facts.currency_scale,
        amount_units,
    }
}

/// The night date a `night:` source key carries (`sourceKey.slice(-10)`):
/// the last ten characters of the key.
pub fn night_source_date(source_key: &str) -> String {
    let chars: Vec<char> = source_key.chars().collect();
    let start = chars.len().saturating_sub(10);
    chars[start..].iter().collect()
}

/// The `source_id LIKE` pattern the money-snapshot read binds for one
/// stay (`${stay.id}:%`): every versioned stay-price source of that stay.
pub fn night_candidate_source_pattern(stay_id: &str) -> String {
    format!("{stay_id}:%")
}

fn numeric_suffix(source_id: &str) -> f64 {
    // JS `Number(source_id.split(":").at(-1))`: no colon means the whole
    // id, an empty segment is 0, anything unparseable is NaN.
    let segment = source_id.rsplit(':').next().unwrap_or(source_id).trim();
    if segment.is_empty() {
        0.0
    } else {
        segment.parse().unwrap_or(f64::NAN)
    }
}

/// The winning night candidate: the retained sort's first element —
/// descending numeric version suffix (`Number(b) - Number(a)`), stable
/// on ties and on NaN suffixes (the JS comparator yields NaN there,
/// which the sort treats as equal). `None` for an empty candidate set,
/// which the Finance classifier denies as `PMS_PRICE_SNAPSHOT_REQUIRED`.
pub fn top_night_candidate(candidates: &[String]) -> Option<String> {
    let mut sorted: Vec<String> = candidates.to_vec();
    sorted.sort_by(|a, b| {
        numeric_suffix(b)
            .partial_cmp(&numeric_suffix(a))
            .unwrap_or(Ordering::Equal)
    });
    sorted.into_iter().next()
}

/// The transfer carry's original source id: the counter entry's own
/// `originalId` (`record(s, "entry", row.data.originalId).data.originalId`
/// in TS), not the counter entry's id. `None` when the entry is not a
/// transfer with an original; a missing counter record is the retained
/// `PMS_RECORD_NOT_FOUND` throw.
pub fn transfer_original_source_id(
    simulated: &[PmsRecord],
    entry: &PmsRecord,
) -> Result<Option<String>, BusinessError> {
    if text(&entry.data, "kind") != Some("transfer") {
        return Ok(None);
    }
    let Some(original_id) = text(&entry.data, "originalId").filter(|id| !id.is_empty()) else {
        return Ok(None);
    };
    let counter = simulated
        .iter()
        .find(|row| row.kind == "entry" && row.id == original_id)
        .ok_or_else(record_not_found)?;
    Ok(text(&counter.data, "originalId")
        .filter(|id| !id.is_empty())
        .map(str::to_owned))
}

fn baseline<'a>(initial: &'a [PmsRecord]) -> HashMap<&'a str, &'a PmsRecord> {
    initial.iter().map(|row| (row.id.as_str(), row)).collect()
}

/// Stay-night quotes first (the retained stay loop): a stay whose
/// current `prices` JSON equals the initial one contributes nothing;
/// otherwise a night that already appears anywhere in the previous
/// prices keeps its earlier evidence (identical-night skip), and every
/// other night quotes at the property business date under the stay's
/// current version (`pms_stay_price`, `<stayId>:<version>`, the night
/// date as amount kind). A stay absent from the initial snapshot has no
/// previous prices, so every night quotes.
fn stay_price_quotes(
    initial: &HashMap<&str, &PmsRecord>,
    simulated: &[PmsRecord],
    facts: &MoneyCaptureFacts,
) -> Result<Vec<PmsMoneyQuote>, BusinessError> {
    let mut quotes = Vec::new();
    for stay in simulated.iter().filter(|row| row.kind == "stay") {
        let previous = initial
            .get(stay.id.as_str())
            .and_then(|row| row.data.get("prices"));
        let current = stay.data.get("prices");
        if previous == current {
            continue;
        }
        let Some(prices) = current.and_then(Value::as_array) else {
            continue;
        };
        let previous_nights = previous.and_then(Value::as_array);
        for price in prices {
            let unchanged =
                previous_nights.is_some_and(|nights| nights.iter().any(|night| night == price));
            if unchanged {
                continue;
            }
            let date = text(price, "date")
                .filter(|date| !date.is_empty())
                .ok_or_else(invalid)?;
            let total = amount(price.get("total")).ok_or_else(invalid)?;
            quotes.push(quote(
                facts,
                "pms_stay_price",
                format!("{}:{}", stay.id, stay.version),
                date.to_owned(),
                &facts.business_date,
                total,
            ));
        }
    }
    Ok(quotes)
}

/// One changed non-entry leg in the retained per-kind order, with its
/// before value resolved exactly as the TS `before` chain does
/// (index-based child bands / movements, date-matched calendar days,
/// `extraAdult`/`amount` field renames, first match wins).
fn legs(row: &PmsRecord, previous: Option<&Value>) -> Vec<(String, Option<Value>, Option<Value>)> {
    let data = &row.data;
    let get = |value: Option<&Value>, field: &str| value.and_then(|v| v.get(field)).cloned();
    let mut values: Vec<(String, Option<Value>, Option<Value>)> = Vec::new();
    match row.kind.as_str() {
        "rate" => {
            values.push((
                "price".into(),
                data.get("price").cloned(),
                get(previous, "price"),
            ));
            values.push((
                "extra_adult".into(),
                data.get("extraAdult").cloned(),
                get(previous, "extraAdult"),
            ));
            if let Some(bands) = data.get("childBands").and_then(Value::as_array) {
                let before_bands = previous
                    .and_then(|v| v.get("childBands"))
                    .and_then(Value::as_array);
                for (index, band) in bands.iter().enumerate() {
                    values.push((
                        format!("child_band:{index}"),
                        band.get("price").cloned(),
                        before_bands
                            .and_then(|bands| bands.get(index))
                            .and_then(|band| band.get("price"))
                            .cloned(),
                    ));
                }
            }
            if let Some(calendar) = data.get("calendar").and_then(Value::as_array) {
                let before_calendar = previous
                    .and_then(|v| v.get("calendar"))
                    .and_then(Value::as_array);
                for day in calendar {
                    let date = text(day, "date").unwrap_or_default();
                    values.push((
                        format!("calendar:{date}"),
                        day.get("price").cloned(),
                        before_calendar
                            .and_then(|days| {
                                days.iter().find(|day| text(day, "date") == Some(date))
                            })
                            .and_then(|day| day.get("price"))
                            .cloned(),
                    ));
                }
            }
        }
        "item" => values.push((
            "price".into(),
            data.get("price").cloned(),
            get(previous, "price"),
        )),
        "credit" => values.push((
            "limit".into(),
            data.get("limit").cloned(),
            get(previous, "limit"),
        )),
        "refund" => values.push((
            "requested".into(),
            data.get("amount").cloned(),
            get(previous, "amount"),
        )),
        "shift" => {
            for field in ["opening", "counted", "variance"] {
                values.push((field.into(), data.get(field).cloned(), get(previous, field)));
            }
            if let Some(movements) = data.get("movements").and_then(Value::as_array) {
                let before_movements = previous
                    .and_then(|v| v.get("movements"))
                    .and_then(Value::as_array);
                for (index, movement) in movements.iter().enumerate() {
                    values.push((
                        format!("movement:{index}"),
                        movement.get("amount").cloned(),
                        before_movements
                            .and_then(|movements| movements.get(index))
                            .and_then(|movement| movement.get("amount"))
                            .cloned(),
                    ));
                }
            }
        }
        _ => {}
    }
    values
}

/// The changed-record quote batch: stay prices first, then every
/// changed (or new) non-entry record in simulated record order, then
/// the caller's `additional_quotes` verbatim. A record contributes a
/// leg only when its amount differs from the initial snapshot's
/// (`before !== amount`); unchanged records and unchanged amounts —
/// including amounts on records changed for other fields — quote
/// nothing, exactly as the retained `original` JSON comparison does.
pub fn changed_record_quotes(
    initial: &[PmsRecord],
    simulated: &[PmsRecord],
    facts: &MoneyCaptureFacts,
    additional_quotes: &[PmsMoneyQuote],
) -> Result<Vec<PmsMoneyQuote>, BusinessError> {
    let baseline = baseline(initial);
    let mut quotes = stay_price_quotes(&baseline, simulated, facts)?;
    for row in simulated {
        if row.kind == "entry" {
            continue;
        }
        let previous = baseline.get(row.id.as_str()).copied();
        if previous == Some(row) {
            continue;
        }
        let previous_data = previous.map(|row| &row.data);
        for (kind, current, before) in legs(row, previous_data) {
            if before == current {
                continue;
            }
            let amount_units = amount(current.as_ref()).ok_or_else(invalid)?;
            quotes.push(quote(
                facts,
                &format!("pms_{}", row.kind),
                format!("{}:{}", row.id, row.version),
                kind,
                &facts.business_date,
                amount_units,
            ));
        }
    }
    quotes.extend(additional_quotes.iter().cloned());
    Ok(quotes)
}

/// The entry-phase classification inputs: one per simulated entry whose
/// id is absent from the initial snapshot (existing entries are
/// immutable economic source records and are never re-captured), in
/// simulated record order. Transfer/night resolutions are branch-gated
/// as in TS: a provider-keyed or negative entry reaches neither lookup,
/// a transfer reaches no night lookup, and a night entry's stay must
/// exist in the simulated records (`PMS_RECORD_NOT_FOUND` otherwise).
/// Funding legs are extracted in recorded order; their sum checks and
/// the missing-night denial stay with the Finance classifier.
pub fn new_entry_money_inputs(
    initial: &[PmsRecord],
    simulated: &[PmsRecord],
    facts: &MoneyCaptureFacts,
    night_candidates: &[NightMoneyCandidates],
) -> Result<Vec<PmsEntryMoneyInput>, BusinessError> {
    let baseline = baseline(initial);
    let candidates: HashMap<&str, &[String]> = night_candidates
        .iter()
        .map(|set| (set.entry_id.as_str(), set.source_ids.as_slice()))
        .collect();
    let mut entries = Vec::new();
    for row in simulated.iter().filter(|row| row.kind == "entry") {
        if baseline.contains_key(row.id.as_str()) {
            continue;
        }
        let total_units = amount(row.data.get("total")).ok_or_else(invalid)?;
        let transaction_date = text(&row.data, "date")
            .filter(|date| !date.is_empty())
            .ok_or_else(invalid)?
            .to_owned();
        let source_key = text(&row.data, "sourceKey").unwrap_or_default().to_owned();
        let kind = text(&row.data, "kind").unwrap_or_default().to_owned();
        let original_id = text(&row.data, "originalId")
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
        let funding = row
            .data
            .get("funding")
            .and_then(Value::as_array)
            .map(|sources| {
                sources
                    .iter()
                    .map(|source| PmsEntryFunding {
                        entry_id: text(source, "entryId").unwrap_or_default().to_owned(),
                        amount_units: amount(source.get("amount")).unwrap_or(0),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let provider =
            source_key.starts_with("online-payment:") || source_key.starts_with("counter-payment:");
        let reaches_transfer =
            total_units >= 0 && !provider && kind == "transfer" && original_id.is_some();
        let transfer_original = if reaches_transfer {
            transfer_original_source_id(simulated, row)?
        } else {
            None
        };
        let reaches_night =
            total_units >= 0 && !provider && !reaches_transfer && source_key.starts_with("night:");
        let night_candidate = if reaches_night {
            let stay_id = text(&row.data, "stayId").unwrap_or_default();
            if !simulated
                .iter()
                .any(|stay| stay.kind == "stay" && stay.id == stay_id)
            {
                return Err(record_not_found());
            }
            candidates
                .get(row.id.as_str())
                .and_then(|ids| top_night_candidate(ids))
        } else {
            None
        };
        entries.push(PmsEntryMoneyInput {
            entry_id: row.id.clone(),
            transaction_date,
            total_units,
            source_key,
            kind,
            original_id,
            funding,
            provider_payment_offset_units: amount(row.data.get("providerPaymentOffset")),
            transfer_original_source_id: transfer_original,
            night_candidate_source_id: night_candidate,
            currency: facts.currency.clone(),
            currency_scale: facts.currency_scale,
        });
    }
    Ok(entries)
}

/// The full pure capture plan for one persist: the changed-record quote
/// batch (see [`changed_record_quotes`]) plus the entry-phase
/// classification inputs (see [`new_entry_money_inputs`]). Composition
/// executes quotes first, then the entry legs, on its locked unit —
/// the retained `capturePmsMoneyRecords` order.
pub fn plan_money_capture(
    initial: &[PmsRecord],
    simulated: &[PmsRecord],
    facts: &MoneyCaptureFacts,
    additional_quotes: &[PmsMoneyQuote],
    night_candidates: &[NightMoneyCandidates],
) -> Result<MoneyCapturePlan, BusinessError> {
    Ok(MoneyCapturePlan {
        quotes: changed_record_quotes(initial, simulated, facts, additional_quotes)?,
        entries: new_entry_money_inputs(initial, simulated, facts, night_candidates)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Golden provenance (2026-12-10): expected orders/amounts below are
    // derived by executing the retained TS `capturePmsMoneyRecords`
    // collection logic (`application/pms.ts:2142-2274`) by hand on the
    // fixtures: stay prices first with per-night identical skip, then
    // changed non-entry records in record order with per-amount diff,
    // additional quotes last; entries classified in the retained branch
    // order with transfer = counter entry's originalId and night = top
    // candidate by descending numeric suffix.

    fn rec(id: &str, kind: &str, version: i64, data: Value) -> PmsRecord {
        PmsRecord {
            id: id.into(),
            kind: kind.into(),
            version,
            updated_at: 1,
            data,
        }
    }

    fn facts() -> MoneyCaptureFacts {
        MoneyCaptureFacts {
            business_date: "2026-01-10".into(),
            currency: "THB".into(),
            currency_scale: Some(2),
        }
    }

    fn quote(source_type: &str, source_id: &str, kind: &str, amount_units: i64) -> PmsMoneyQuote {
        PmsMoneyQuote {
            source_type: source_type.into(),
            source_id: source_id.into(),
            amount_kind: kind.into(),
            transaction_date: "2026-01-10".into(),
            currency: "THB".into(),
            currency_scale: Some(2),
            amount_units,
        }
    }

    fn entry_input(entry_id: &str, total_units: i64) -> PmsEntryMoneyInput {
        PmsEntryMoneyInput {
            entry_id: entry_id.into(),
            transaction_date: "2026-01-10".into(),
            total_units,
            source_key: "manual".into(),
            kind: "room".into(),
            original_id: None,
            funding: vec![],
            provider_payment_offset_units: None,
            transfer_original_source_id: None,
            night_candidate_source_id: None,
            currency: "THB".into(),
            currency_scale: Some(2),
        }
    }

    fn funding(entry_id: &str, amount_units: i64) -> PmsEntryFunding {
        PmsEntryFunding {
            entry_id: entry_id.into(),
            amount_units,
        }
    }

    #[test]
    fn quotes_keep_stay_first_then_record_order_with_identical_skips() {
        let initial = vec![
            rec(
                "stay-1",
                "stay",
                1,
                json!({"prices": [
                    {"date": "2026-01-01", "total": 100},
                    {"date": "2026-01-02", "total": 200},
                ]}),
            ),
            rec(
                "stay-3",
                "stay",
                1,
                json!({"prices": [
                    {"date": "2026-01-01", "total": 700},
                ]}),
            ),
            rec(
                "rate-1",
                "rate",
                1,
                json!({
                    "name": "Rack", "price": 1000, "extraAdult": 100,
                    "childBands": [{"price": 50}, {"price": 60}],
                    "calendar": [{"date": "2026-01-02", "price": 900}],
                }),
            ),
            rec(
                "item-1",
                "item",
                1,
                json!({"price": 500, "description": "Old"}),
            ),
            rec("credit-1", "credit", 1, json!({"limit": 10000})),
            rec("refund-1", "refund", 1, json!({"amount": 700})),
            rec(
                "shift-1",
                "shift",
                1,
                json!({
                    "opening": 100, "counted": 90, "variance": -10,
                    "movements": [{"amount": 30}, {"amount": -5}],
                }),
            ),
        ];
        let simulated = vec![
            // Entries never contribute collecting-phase quotes.
            rec(
                "entry-new",
                "entry",
                1,
                json!({"total": 100, "date": "2026-01-10"}),
            ),
            rec(
                "rate-1",
                "rate",
                2,
                json!({
                    "name": "Rack", "price": 1100, "extraAdult": 100,
                    "childBands": [{"price": 50}, {"price": 70}],
                    "calendar": [
                        {"date": "2026-01-02", "price": 900},
                        {"date": "2026-01-03", "price": 950},
                    ],
                }),
            ),
            // Night 2026-01-01 is JSON-identical (kept evidence);
            // 2026-01-02 repriced; 2026-01-03 is new.
            rec(
                "stay-1",
                "stay",
                2,
                json!({"prices": [
                {"date": "2026-01-01", "total": 100},
                {"date": "2026-01-02", "total": 250},
                {"date": "2026-01-03", "total": 300},
            ], "roomId": "room-9"}),
            ),
            // Same prices as the initial stay-3: whole-stay skip.
            rec(
                "stay-3",
                "stay",
                2,
                json!({"prices": [
                {"date": "2026-01-01", "total": 700},
            ], "roomId": "room-8"}),
            ),
            // Record changed (description) but amount identical: no quote.
            rec(
                "item-1",
                "item",
                2,
                json!({"price": 500, "description": "New"}),
            ),
            // Untouched record: no quote.
            rec("credit-1", "credit", 1, json!({"limit": 10000})),
            rec("refund-1", "refund", 2, json!({"amount": 800})),
            rec(
                "shift-1",
                "shift",
                2,
                json!({
                    "opening": 100, "counted": 95, "variance": -10,
                    "movements": [{"amount": 30}, {"amount": -20}],
                }),
            ),
            // New stay: every night quotes. New item: its price quotes.
            rec(
                "stay-2",
                "stay",
                1,
                json!({"prices": [
                    {"date": "2026-01-01", "total": 400},
                ]}),
            ),
            rec("item-2", "item", 1, json!({"price": 250})),
            rec("guest-1", "guest", 2, json!({"name": "New name"})),
        ];
        let additional = vec![quote("pms_entry", "entry-additional", "total", 123)];
        let quotes = changed_record_quotes(&initial, &simulated, &facts(), &additional).unwrap();
        assert_eq!(
            quotes,
            [
                quote("pms_stay_price", "stay-1:2", "2026-01-02", 250),
                quote("pms_stay_price", "stay-1:2", "2026-01-03", 300),
                quote("pms_stay_price", "stay-2:1", "2026-01-01", 400),
                quote("pms_rate", "rate-1:2", "price", 1100),
                quote("pms_rate", "rate-1:2", "child_band:1", 70),
                quote("pms_rate", "rate-1:2", "calendar:2026-01-03", 950),
                quote("pms_refund", "refund-1:2", "requested", 800),
                quote("pms_shift", "shift-1:2", "counted", 95),
                quote("pms_shift", "shift-1:2", "movement:1", -20),
                quote("pms_item", "item-2:1", "price", 250),
                quote("pms_entry", "entry-additional", "total", 123),
            ]
        );
    }

    #[test]
    fn amount_diff_detection_skips_unchanged_amounts_on_changed_records() {
        let initial = vec![
            rec(
                "rate-1",
                "rate",
                1,
                json!({
                    "name": "Old", "price": 1000, "extraAdult": 100,
                    "childBands": [{"price": 50}],
                    "calendar": [{"date": "2026-01-02", "price": 900}],
                }),
            ),
            rec(
                "shift-1",
                "shift",
                1,
                json!({
                    "opening": 100, "counted": 90, "variance": 10,
                    "movements": [{"amount": 30}],
                }),
            ),
        ];
        // Only non-money fields change: no leg quotes, even though the
        // records (and versions) changed.
        let simulated = vec![
            rec(
                "rate-1",
                "rate",
                2,
                json!({
                    "name": "New", "price": 1000, "extraAdult": 100,
                    "childBands": [{"price": 50}],
                    "calendar": [{"date": "2026-01-02", "price": 900}],
                }),
            ),
            rec(
                "shift-1",
                "shift",
                2,
                json!({
                    "opening": 100, "counted": 90, "variance": 10,
                    "movements": [{"amount": 30}], "note": "recounted",
                }),
            ),
        ];
        assert!(
            changed_record_quotes(&initial, &simulated, &facts(), &[])
                .unwrap()
                .is_empty()
        );
        // A removed calendar day quotes nothing (legs follow the current
        // record); a repriced extra adult quotes under its renamed kind.
        let repriced = vec![
            rec(
                "rate-1",
                "rate",
                2,
                json!({
                    "name": "Old", "price": 1000, "extraAdult": 150,
                    "childBands": [{"price": 50}], "calendar": [],
                }),
            ),
            initial[1].clone(),
        ];
        assert_eq!(
            changed_record_quotes(&initial, &repriced, &facts(), &[]).unwrap(),
            [quote("pms_rate", "rate-1:2", "extra_adult", 150)]
        );
    }

    #[test]
    fn entry_inputs_resolve_transfer_night_and_funding_in_record_order() {
        let initial = vec![
            rec(
                "entry-old",
                "entry",
                1,
                json!({"total": 1, "date": "2026-01-01"}),
            ),
            rec(
                "entry-counter",
                "entry",
                1,
                json!({
                    "total": 50000, "date": "2026-01-01", "kind": "payment",
                    "originalId": "entry-orig-1",
                }),
            ),
            rec("stay-1", "stay", 2, json!({"prices": []})),
        ];
        let simulated = vec![
            initial[0].clone(),
            initial[1].clone(),
            initial[2].clone(),
            rec(
                "entry-online",
                "entry",
                1,
                json!({
                    "total": 40000, "date": "2026-01-10", "kind": "payment",
                    "sourceKey": "online-payment:booking-1",
                    "providerPaymentOffset": 20000,
                }),
            ),
            rec(
                "entry-counter-payment",
                "entry",
                1,
                json!({
                    "total": 40000, "date": "2026-01-10", "kind": "payment",
                    "sourceKey": "counter-payment:pi-1",
                }),
            ),
            rec(
                "entry-transfer",
                "entry",
                1,
                json!({
                    "total": 50000, "date": "2026-01-10", "kind": "transfer",
                    "originalId": "entry-counter",
                }),
            ),
            rec(
                "entry-night",
                "entry",
                1,
                json!({
                    "total": 250, "date": "2026-01-10", "kind": "charge",
                    "sourceKey": "night:stay-1:2026-01-02", "stayId": "stay-1",
                }),
            ),
            rec(
                "entry-night-missing",
                "entry",
                1,
                json!({
                    "total": 300, "date": "2026-01-10", "kind": "charge",
                    "sourceKey": "night:stay-1:2026-01-03", "stayId": "stay-1",
                }),
            ),
            rec(
                "entry-allocated",
                "entry",
                1,
                json!({
                    "total": 50000, "date": "2026-01-10", "kind": "payment",
                    "funding": [
                        {"entryId": "entry-fund-1", "amount": 30000},
                        {"entryId": "entry-fund-2", "amount": 20000},
                    ],
                }),
            ),
            rec(
                "entry-refund",
                "entry",
                1,
                json!({
                    "total": -50000, "date": "2026-01-10", "kind": "refund",
                    "funding": [
                        {"entryId": "entry-fund-1", "amount": 30000},
                        {"entryId": "entry-fund-2", "amount": 20000},
                    ],
                }),
            ),
            rec(
                "entry-single-reversal",
                "entry",
                1,
                json!({
                    "total": -25000, "date": "2026-01-10", "kind": "refund",
                    "originalId": "entry-orig-1",
                }),
            ),
            rec(
                "entry-plain",
                "entry",
                1,
                json!({
                    "total": 12345, "date": "2026-01-10", "kind": "room",
                    "sourceKey": "manual",
                }),
            ),
        ];
        let candidates = vec![NightMoneyCandidates {
            entry_id: "entry-night".into(),
            // Numeric suffix wins over lexicographic order: 10 > 2 > 1.
            source_ids: vec!["stay-1:1".into(), "stay-1:10".into(), "stay-1:2".into()],
        }];
        let entries = new_entry_money_inputs(&initial, &simulated, &facts(), &candidates).unwrap();

        let mut online = entry_input("entry-online", 40000);
        online.kind = "payment".into();
        online.source_key = "online-payment:booking-1".into();
        online.provider_payment_offset_units = Some(20000);
        let mut counter_payment = entry_input("entry-counter-payment", 40000);
        counter_payment.kind = "payment".into();
        counter_payment.source_key = "counter-payment:pi-1".into();
        let mut transfer = entry_input("entry-transfer", 50000);
        transfer.kind = "transfer".into();
        transfer.source_key = String::new();
        transfer.original_id = Some("entry-counter".into());
        // The counter entry's originalId, not the counter entry's id.
        transfer.transfer_original_source_id = Some("entry-orig-1".into());
        let mut night = entry_input("entry-night", 250);
        night.kind = "charge".into();
        night.source_key = "night:stay-1:2026-01-02".into();
        night.night_candidate_source_id = Some("stay-1:10".into());
        let mut night_missing = entry_input("entry-night-missing", 300);
        night_missing.kind = "charge".into();
        night_missing.source_key = "night:stay-1:2026-01-03".into();
        let mut allocated = entry_input("entry-allocated", 50000);
        allocated.kind = "payment".into();
        allocated.source_key = String::new();
        allocated.funding = vec![
            funding("entry-fund-1", 30000),
            funding("entry-fund-2", 20000),
        ];
        let mut refund = entry_input("entry-refund", -50000);
        refund.kind = "refund".into();
        refund.source_key = String::new();
        refund.funding = vec![
            funding("entry-fund-1", 30000),
            funding("entry-fund-2", 20000),
        ];
        let mut single = entry_input("entry-single-reversal", -25000);
        single.kind = "refund".into();
        single.source_key = String::new();
        single.original_id = Some("entry-orig-1".into());
        assert_eq!(
            entries,
            [
                online,
                counter_payment,
                transfer,
                night,
                night_missing,
                allocated,
                refund,
                single,
                entry_input("entry-plain", 12345)
            ]
        );
    }

    #[test]
    fn night_candidate_sorts_by_descending_numeric_suffix() {
        assert_eq!(top_night_candidate(&[]), None);
        assert_eq!(
            top_night_candidate(&["stay-1:2".into(), "stay-1:10".into(), "stay-1:1".into()]),
            Some("stay-1:10".into())
        );
        // The suffix is after the last colon.
        assert_eq!(
            top_night_candidate(&["stay:9:3".into(), "stay:9:12".into()]),
            Some("stay:9:12".into())
        );
        // Equal suffixes keep the read's order (stable sort).
        assert_eq!(
            top_night_candidate(&["stay-1:2".into(), "stay-2:2".into(), "stay-1:1".into()]),
            Some("stay-1:2".into())
        );
        // A single candidate wins even with a non-numeric suffix.
        assert_eq!(
            top_night_candidate(&["stay-1:x".into()]),
            Some("stay-1:x".into())
        );
        assert_eq!(night_source_date("night:stay-1:2026-01-02"), "2026-01-02");
        assert_eq!(night_candidate_source_pattern("stay-1"), "stay-1:%");
    }

    #[test]
    fn transfer_and_night_lookups_are_branch_gated() {
        let simulated = vec![rec("stay-1", "stay", 1, json!({"prices": []}))];
        // A transfer whose counter entry is absent: the retained
        // record() throw, as PMS_RECORD_NOT_FOUND.
        let dangling = vec![rec(
            "entry-transfer",
            "entry",
            1,
            json!({
                "total": 50000, "date": "2026-01-10", "kind": "transfer",
                "originalId": "entry-missing",
            }),
        )];
        let mut records = simulated.clone();
        records.extend(dangling.iter().cloned());
        let error = new_entry_money_inputs(&[], &records, &facts(), &[]).unwrap_err();
        assert_eq!(error.code, "PMS_RECORD_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        // The same dangling original behind a provider key never reaches
        // the transfer read (provider branch wins), so it plans fine.
        let provider_transfer = vec![rec(
            "entry-transfer",
            "entry",
            1,
            json!({
                "total": 50000, "date": "2026-01-10", "kind": "transfer",
                "originalId": "entry-missing",
                "sourceKey": "online-payment:booking-1",
            }),
        )];
        let mut records = simulated.clone();
        records.extend(provider_transfer);
        let entries = new_entry_money_inputs(&[], &records, &facts(), &[]).unwrap();
        assert_eq!(entries[0].transfer_original_source_id, None);
        // A night entry naming an absent stay fails the retained record()
        // lookup before any candidate read.
        let night = vec![rec(
            "entry-night",
            "entry",
            1,
            json!({
                "total": 250, "date": "2026-01-10", "kind": "charge",
                "sourceKey": "night:stay-9:2026-01-02", "stayId": "stay-9",
            }),
        )];
        let mut records = simulated;
        records.extend(night);
        let error = new_entry_money_inputs(&[], &records, &facts(), &[]).unwrap_err();
        assert_eq!(error.code, "PMS_RECORD_NOT_FOUND");
    }
}
