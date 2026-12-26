use crate::adapters::room_board::record_row;
use crate::application::night_audit::{PmsNightPostingPort, PmsNightPostingScope};
use crate::application::room_board::PmsBoardFuture;
use crate::domain::guest_account::{
    MAX_MONEY, MAX_REFUNDS, MAX_TEXT, payment_port_required, read_limit, record_invalid,
};
use crate::domain::night_audit::{
    MAX_NIGHT_PRICES, PmsNightCharge, night_posting_key, night_source_key, posting_invalid,
};
use crate::domain::room_board::{
    PmsRecord, cp_len, ecma_trim, not_found, parse_date, record_not_found,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

type Error = PgTransactionError<BusinessError>;

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn version_conflict() -> BusinessError {
    conflict(
        "PMS_VERSION_CONFLICT",
        "Hotel data changed. Load the latest version and review again.",
    )
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("PMS_NIGHT_POSTING_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("PMS_NIGHT_POSTING_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && cp_len(value) <= 128 && !value.chars().any(char::is_control)
}

fn valid_money(value: i64) -> bool {
    (0..=MAX_MONEY).contains(&value)
}

fn entry_id_for(key: &CommandKey, property_id: &str, account_id: &str, source_key: &str) -> String {
    let posting = night_posting_key(key, source_key);
    let digest =
        Sha256::digest(format!("pms-entry-create:{posting}:{property_id}:{account_id}").as_bytes());
    format!("pms-entry-{}", hex::encode(&digest[..16]))
}

fn valid_date(value: &str) -> bool {
    value.chars().count() == 10 && parse_date(value).is_some()
}

fn price_date_of(charge: &PmsNightCharge) -> Option<&str> {
    let prefix = format!("night:{}:", charge.stay_id);
    let date = charge.source_key.strip_prefix(&prefix)?;
    if valid_date(date) && night_source_key(&charge.stay_id, date) == charge.source_key {
        Some(date)
    } else {
        None
    }
}

fn entry_matches(charge: &PmsNightCharge, business_date: &str, record: &PmsRecord) -> bool {
    if record.kind != "entry" || record.id.is_empty() {
        return false;
    }
    let date = match record.data.get("date").and_then(Value::as_str) {
        Some(value) => value,
        None => return false,
    };
    let Some(price_date) = price_date_of(charge) else {
        return false;
    };
    valid_date(&charge.date)
        && valid_date(business_date)
        && valid_date(date)
        && charge.date.as_str() <= business_date
        && price_date <= date
        && date <= business_date
        && record.data.get("guestAccountId").and_then(Value::as_str)
            == Some(charge.guest_account_id.as_str())
        && record.data.get("stayId").and_then(Value::as_str) == Some(charge.stay_id.as_str())
        && record.data.get("kind").and_then(Value::as_str) == Some("charge")
        && record.data.get("description").and_then(Value::as_str)
            == Some(charge.description.as_str())
        && record.data.get("sourceKey").and_then(Value::as_str) == Some(charge.source_key.as_str())
        && record.data.get("net").and_then(Value::as_i64) == Some(charge.net)
        && record.data.get("service").and_then(Value::as_i64) == Some(charge.service)
        && record.data.get("tax").and_then(Value::as_i64) == Some(charge.tax)
        && record.data.get("total").and_then(Value::as_i64) == Some(charge.total)
}

fn entries_cover(charges: &[PmsNightCharge], entries: &[PmsRecord], business_date: &str) -> bool {
    if charges.len() != entries.len() {
        return false;
    }
    let wanted: BTreeMap<&str, &PmsNightCharge> = charges
        .iter()
        .map(|charge| (charge.source_key.as_str(), charge))
        .collect();
    if wanted.len() != charges.len() {
        return false;
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for entry in entries {
        let source_key = match entry.data.get("sourceKey").and_then(Value::as_str) {
            Some(value) => value,
            None => return false,
        };
        let Some(charge) = wanted.get(source_key) else {
            return false;
        };
        if !seen.insert(source_key) || !entry_matches(charge, business_date, entry) {
            return false;
        }
    }
    seen.len() == wanted.len()
}

fn text(data: &Map<String, Value>, key: &'static str) -> Result<String, Error> {
    data.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| Error::from(record_invalid()))
}

fn optional_text(data: &Map<String, Value>, key: &'static str) -> String {
    data.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn money(data: &Map<String, Value>, key: &'static str) -> Result<i64, Error> {
    let value = data
        .get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| Error::from(record_invalid()))?;
    if !valid_money(value) {
        return Err(Error::from(record_invalid()));
    }
    Ok(value)
}

fn optional_money(data: &Map<String, Value>, key: &'static str) -> Result<i64, Error> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(0),
        Some(Value::Number(value)) => {
            let value = value
                .as_i64()
                .ok_or_else(|| Error::from(record_invalid()))?;
            if !valid_money(value) {
                return Err(Error::from(record_invalid()));
            }
            Ok(value)
        }
        Some(_) => Err(Error::from(record_invalid())),
    }
}

struct AccountState {
    record: PmsRecord,
    due: i64,
    advance_available: i64,
    refund_reserved: i64,
    deposit_refund_reserved: i64,
    invoice_id: String,
}

fn account_state(record: PmsRecord) -> Result<AccountState, Error> {
    if record.kind != "guest_account" {
        return Err(Error::from(record_invalid()));
    }
    let data = record
        .data
        .as_object()
        .ok_or_else(|| Error::from(record_invalid()))?;
    let name = text(data, "name")?;
    if !(1..=MAX_TEXT).contains(&cp_len(ecma_trim(&name))) {
        return Err(Error::from(record_invalid()));
    }
    let _guest_id = text(data, "guestId")?;
    let _reservation_id = text(data, "reservationId")?;
    let state = text(data, "state")?;
    if !matches!(state.as_str(), "open" | "credit" | "closed") {
        return Err(Error::from(record_invalid()));
    }
    let due = money(data, "due")?;
    let advance = money(data, "advance")?;
    let _advance_tax = optional_money(data, "advanceTax")?;
    let _deposit = money(data, "deposit")?;
    let refund_reserved = optional_money(data, "refundReserved")?;
    let deposit_refund_reserved = optional_money(data, "depositRefundReserved")?;
    let invoice_id = optional_text(data, "invoiceId");
    if !matches!(state.as_str(), "open" | "credit") {
        return Err(Error::from(conflict(
            "PMS_GUEST_ACCOUNT_CLOSED",
            "The bill is closed",
        )));
    }
    Ok(AccountState {
        record,
        due,
        advance_available: advance.saturating_sub(refund_reserved),
        refund_reserved,
        deposit_refund_reserved,
        invoice_id,
    })
}

fn no_refund(account: &AccountState, refunds: &[PmsRecord]) -> Result<(), Error> {
    if account.refund_reserved > 0 || account.deposit_refund_reserved > 0 {
        return Err(Error::from(conflict(
            "PMS_REFUND_PENDING",
            "Complete pending refunds first",
        )));
    }
    for refund in refunds {
        let data = refund
            .data
            .as_object()
            .ok_or_else(|| Error::from(record_invalid()))?;
        if refund.kind != "refund" {
            return Err(Error::from(record_invalid()));
        }
        let state = text(data, "state")?;
        if !matches!(
            state.as_str(),
            "requested" | "approved" | "rejected" | "paid"
        ) {
            return Err(Error::from(record_invalid()));
        }
        if matches!(state.as_str(), "requested" | "approved") {
            return Err(Error::from(conflict(
                "PMS_REFUND_PENDING",
                "Complete pending refunds first",
            )));
        }
    }
    Ok(())
}

fn require_approved_chart(config_json: &str) -> Result<(), Error> {
    let value: Value =
        serde_json::from_str(config_json).map_err(|_| Error::from(record_invalid()))?;
    let approved = value
        .get("approvedBy")
        .and_then(Value::as_str)
        .is_some_and(|value| !ecma_trim(value).is_empty());
    if !approved {
        return Err(Error::from(conflict(
            "PMS_SETUP_REQUIRED",
            "Have Finance approve the chart of accounts first",
        )));
    }
    Ok(())
}

async fn verify_property(
    c: &mut PgConnection,
    scope: &PmsNightPostingScope,
) -> Result<String, Error> {
    let row = sqlx::query(
        "SELECT business_date,state,config_json FROM pms_properties \
         WHERE id=$1 AND company_id=$2 \
         AND ($3::text IS NULL OR branch_id=$3) FOR UPDATE",
    )
    .bind(&scope.property_id)
    .bind(&scope.company_id)
    .bind(scope.branch_id.as_deref())
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(|| Error::from(not_found()))?;
    let state: String = row.try_get("state")?;
    let business_date: String = row.try_get("business_date")?;
    if state != "closing" || business_date != scope.business_date {
        return Err(Error::from(posting_invalid()));
    }
    let config_json: String = row.try_get("config_json")?;
    Ok(config_json)
}

async fn load_account(
    c: &mut PgConnection,
    property_id: &str,
    account_id: &str,
) -> Result<AccountState, Error> {
    let row = sqlx::query(
        "SELECT id,kind,version,updated_at,data_json FROM pms_records \
         WHERE property_id=$1 AND id=$2 AND kind='guest_account' FOR UPDATE",
    )
    .bind(property_id)
    .bind(account_id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(|| Error::from(record_not_found()))?;
    account_state(record_row(&row)?)
}

async fn load_refunds(
    c: &mut PgConnection,
    property_id: &str,
    account_id: &str,
) -> Result<Vec<PmsRecord>, Error> {
    let rows = sqlx::query(
        "SELECT id,kind,version,updated_at,data_json FROM pms_records \
         WHERE property_id=$1 AND kind='refund' \
         AND data_json::jsonb->>'guestAccountId'=$2 \
         AND data_json::jsonb->>'state' IN ('requested','approved') \
         ORDER BY id LIMIT $3",
    )
    .bind(property_id)
    .bind(account_id)
    .bind(MAX_REFUNDS as i64 + 1)
    .fetch_all(&mut *c)
    .await?;
    if rows.len() > MAX_REFUNDS {
        return Err(Error::from(read_limit(
            "The guest account has more refund facts than this command can read.",
        )));
    }
    rows.iter().map(record_row).collect()
}

async fn load_stay(
    c: &mut PgConnection,
    property_id: &str,
    stay_id: &str,
) -> Result<PmsRecord, Error> {
    let row = sqlx::query(
        "SELECT id,kind,version,updated_at,data_json FROM pms_records \
         WHERE property_id=$1 AND id=$2 AND kind='stay' FOR UPDATE",
    )
    .bind(property_id)
    .bind(stay_id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(|| Error::from(record_not_found()))?;
    record_row(&row)
}

fn validate_stay_charge(
    stay: &PmsRecord,
    charge: &PmsNightCharge,
    business_date: &str,
) -> Result<(), Error> {
    let invalid = || Error::from(posting_invalid());
    if stay.kind != "stay" {
        return Err(invalid());
    }
    let data = stay.data.as_object().ok_or_else(invalid)?;
    let field = |key: &str| data.get(key).and_then(Value::as_str).ok_or_else(invalid);
    let state = field("state")?;
    let arrival = field("arrival")?;
    let departure = field("departure")?;
    let guest_account_id = field("guestAccountId")?;
    let price_date = price_date_of(charge).ok_or_else(invalid)?;
    if state != "in_house"
        || !valid_date(&arrival)
        || !valid_date(&departure)
        || !valid_date(business_date)
        || !valid_date(&charge.date)
        || charge.date.as_str() != business_date
        || price_date > business_date
        || arrival > business_date
        || business_date >= departure
        || arrival > price_date
        || price_date >= departure
        || guest_account_id != charge.guest_account_id
    {
        return Err(invalid());
    }
    let prices = match data.get("prices") {
        Some(Value::Array(values)) => values,
        _ => return Err(invalid()),
    };
    if prices.len() > MAX_NIGHT_PRICES {
        return Err(invalid());
    }
    let mut matched = 0usize;
    for price in prices {
        let object = price.as_object().ok_or_else(invalid)?;
        let text = |key: &str| object.get(key).and_then(Value::as_str).ok_or_else(invalid);
        let amount = |key: &str| {
            object
                .get(key)
                .and_then(Value::as_i64)
                .filter(|value| valid_money(*value))
                .ok_or_else(invalid)
        };
        let date = text("date")?;
        let net = amount("net")?;
        let service = amount("service")?;
        let tax = amount("tax")?;
        let total = amount("total")?;
        if !valid_date(&date) {
            return Err(invalid());
        }
        if date == price_date {
            matched += 1;
            if net != charge.net
                || service != charge.service
                || tax != charge.tax
                || total != charge.total
            {
                return Err(invalid());
            }
        }
    }
    if matched != 1 {
        return Err(invalid());
    }
    Ok(())
}

async fn source_entry(
    c: &mut PgConnection,
    property_id: &str,
    charge: &PmsNightCharge,
    business_date: &str,
) -> Result<Option<PmsRecord>, Error> {
    let rows = sqlx::query(
        "SELECT id,kind,version,updated_at,data_json FROM pms_records \
         WHERE property_id=$1 AND kind='entry' \
         AND data_json::jsonb->>'sourceKey'=$2 ORDER BY id LIMIT 2",
    )
    .bind(property_id)
    .bind(&charge.source_key)
    .fetch_all(&mut *c)
    .await?;
    if rows.len() > 1 {
        return Err(Error::from(posting_invalid()));
    }
    match rows.first() {
        None => Ok(None),
        Some(row) => {
            let record = record_row(row)?;
            if !entry_matches(charge, business_date, &record) {
                return Err(Error::from(posting_invalid()));
            }
            Ok(Some(record))
        }
    }
}

async fn insert_entry(
    c: &mut PgConnection,
    property_id: &str,
    record: &PmsRecord,
) -> Result<bool, Error> {
    if record.version != 1 {
        return Err(Error::from(record_invalid()));
    }
    let data = serde_json::to_string(&record.data).map_err(|_| Error::from(record_invalid()))?;
    let changed = sqlx::query(
        "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) \
         VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(id) DO NOTHING",
    )
    .bind(&record.id)
    .bind(property_id)
    .bind(&record.kind)
    .bind(data)
    .bind(record.version)
    .bind(record.updated_at)
    .execute(&mut *c)
    .await?
    .rows_affected();
    Ok(changed == 1)
}

async fn insert_source(
    c: &mut PgConnection,
    property_id: &str,
    source_key: &str,
    record_id: &str,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO pms_sources(property_id,source_key,record_id) VALUES($1,$2,$3) \
         ON CONFLICT(property_id,source_key) DO NOTHING",
    )
    .bind(property_id)
    .bind(source_key)
    .bind(record_id)
    .execute(&mut *c)
    .await?;
    let retained: String = sqlx::query_scalar(
        "SELECT record_id FROM pms_sources WHERE property_id=$1 AND source_key=$2",
    )
    .bind(property_id)
    .bind(source_key)
    .fetch_one(&mut *c)
    .await?;
    if retained != record_id {
        return Err(Error::from(posting_invalid()));
    }
    Ok(())
}

async fn read_entry(
    c: &mut PgConnection,
    property_id: &str,
    entry_id: &str,
) -> Result<PmsRecord, Error> {
    let row = sqlx::query(
        "SELECT id,kind,version,updated_at,data_json FROM pms_records \
         WHERE property_id=$1 AND id=$2 AND kind='entry'",
    )
    .bind(property_id)
    .bind(entry_id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(|| Error::from(posting_invalid()))?;
    record_row(&row)
}

async fn update_account_record(
    c: &mut PgConnection,
    property_id: &str,
    record: &PmsRecord,
) -> Result<(), Error> {
    if record.version < 2 {
        return Err(Error::from(record_invalid()));
    }
    let data = serde_json::to_string(&record.data).map_err(|_| Error::from(record_invalid()))?;
    let changed = sqlx::query(
        "UPDATE pms_records SET data_json=$1,version=$2,updated_at=$3 \
         WHERE property_id=$4 AND id=$5 AND kind=$6 AND version=$7",
    )
    .bind(data)
    .bind(record.version)
    .bind(record.updated_at)
    .bind(property_id)
    .bind(&record.id)
    .bind(&record.kind)
    .bind(record.version - 1)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if changed != 1 {
        return Err(Error::from(version_conflict()));
    }
    Ok(())
}

fn validate_charges(charges: &[PmsNightCharge], business_date: &str) -> Result<(), Error> {
    if !valid_date(business_date) {
        return Err(Error::from(posting_invalid()));
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for charge in charges {
        let amounts = [charge.net, charge.service, charge.tax, charge.total];
        let valid_price = price_date_of(charge).is_some_and(|date| {
            date <= business_date && charge.description == format!("Room charge {date}")
        });
        if !valid_id(&charge.stay_id)
            || !valid_id(&charge.guest_account_id)
            || !valid_date(&charge.date)
            || charge.date.as_str() > business_date
            || !valid_price
            || amounts.iter().any(|amount| !valid_money(*amount))
            || charge.total == 0
            || charge
                .net
                .checked_add(charge.service)
                .and_then(|sum| sum.checked_add(charge.tax))
                != Some(charge.total)
            || !seen.insert(charge.source_key.as_str())
        {
            return Err(Error::from(posting_invalid()));
        }
    }
    Ok(())
}

fn night_entry(
    key: &CommandKey,
    scope: &PmsNightPostingScope,
    charge: &PmsNightCharge,
    now: i64,
) -> PmsRecord {
    PmsRecord {
        id: entry_id_for(
            key,
            &scope.property_id,
            &charge.guest_account_id,
            &charge.source_key,
        ),
        kind: "entry".to_owned(),
        version: 1,
        updated_at: now,
        data: serde_json::json!({
            "guestAccountId": charge.guest_account_id,
            "stayId": charge.stay_id,
            "date": scope.business_date.clone(),
            "kind": "charge",
            "description": charge.description,
            "net": charge.net,
            "service": charge.service,
            "tax": charge.tax,
            "total": charge.total,
            "method": "",
            "reference": "",
            "sourceKey": charge.source_key,
            "originalId": "",
            "shiftId": "",
            "actorId": scope.actor_id,
            "at": now,
        }),
    }
}

async fn post_on_connection(
    c: &mut PgConnection,
    scope: &PmsNightPostingScope,
    key: &CommandKey,
    charges: &[PmsNightCharge],
    now: i64,
) -> Result<Vec<PmsRecord>, Error> {
    serializable(c).await?;
    if scope.actor_id.is_empty()
        || cp_len(&scope.actor_id) > 200
        || scope.actor_id.chars().any(char::is_control)
        || scope.company_id.is_empty()
        || scope.property_id.is_empty()
    {
        return Err(Error::from(posting_invalid()));
    }
    validate_charges(charges, &scope.business_date)?;
    let config_json = verify_property(c, scope).await?;
    require_approved_chart(&config_json)?;
    if charges.is_empty() {
        return Ok(Vec::new());
    }
    let mut accounts: BTreeMap<String, AccountState> = BTreeMap::new();
    let mut stays: BTreeMap<String, PmsRecord> = BTreeMap::new();
    let mut refunds: BTreeMap<String, Vec<PmsRecord>> = BTreeMap::new();
    let mut touched: BTreeSet<String> = BTreeSet::new();
    let mut entries: Vec<PmsRecord> = Vec::with_capacity(charges.len());
    for charge in charges {
        let account_id = charge.guest_account_id.clone();
        if !accounts.contains_key(&account_id) {
            let state = load_account(c, &scope.property_id, &account_id).await?;
            let rows = load_refunds(c, &scope.property_id, &account_id).await?;
            accounts.insert(account_id.clone(), state);
            refunds.insert(account_id.clone(), rows);
        }
        let (due_now, advance_now, invoiced) = {
            let (state, rows) = match (accounts.get(&account_id), refunds.get(&account_id)) {
                (Some(state), Some(rows)) => (state, rows),
                _ => return Err(Error::from(posting_invalid())),
            };
            no_refund(state, rows)?;
            (
                state.due,
                state.advance_available,
                !state.invoice_id.is_empty(),
            )
        };
        if let Some(existing) =
            source_entry(c, &scope.property_id, charge, &scope.business_date).await?
        {
            insert_source(c, &scope.property_id, &charge.source_key, &existing.id).await?;
            entries.push(existing);
            continue;
        }
        if !stays.contains_key(&charge.stay_id) {
            let stay = load_stay(c, &scope.property_id, &charge.stay_id).await?;
            stays.insert(charge.stay_id.clone(), stay);
        }
        let stay = match stays.get(&charge.stay_id) {
            Some(stay) => stay,
            None => return Err(Error::from(posting_invalid())),
        };
        validate_stay_charge(stay, charge, &scope.business_date)?;
        if invoiced {
            return Err(Error::from(conflict(
                "PMS_INVOICE_ISSUED",
                "An invoice has been issued. Add new items to a new bill",
            )));
        }
        let due_after = due_now
            .checked_add(charge.total)
            .filter(|value| valid_money(*value))
            .ok_or_else(|| Error::from(record_invalid()))?;
        if advance_now > 0 && due_after > 0 {
            return Err(Error::from(payment_port_required()));
        }
        let entry = night_entry(key, scope, charge, now);
        if !insert_entry(c, &scope.property_id, &entry).await? {
            return Err(Error::from(posting_invalid()));
        }
        let confirmed = read_entry(c, &scope.property_id, &entry.id).await?;
        if !entry_matches(charge, &scope.business_date, &confirmed)
            || confirmed.data.get("date").and_then(Value::as_str)
                != Some(scope.business_date.as_str())
        {
            return Err(Error::from(posting_invalid()));
        }
        insert_source(c, &scope.property_id, &charge.source_key, &entry.id).await?;
        entries.push(confirmed);
        let Some(state) = accounts.get_mut(&account_id) else {
            return Err(Error::from(posting_invalid()));
        };
        state.due = due_after;
        touched.insert(account_id);
    }
    for account_id in &touched {
        let Some(state) = accounts.get_mut(account_id) else {
            return Err(Error::from(posting_invalid()));
        };
        let due = state.due;
        state.record.data["due"] = Value::from(due);
        state.record.version += 1;
        state.record.updated_at = now;
        let record = state.record.clone();
        update_account_record(c, &scope.property_id, &record).await?;
    }
    if !entries_cover(charges, &entries, &scope.business_date) {
        return Err(Error::from(posting_invalid()));
    }
    Ok(entries)
}

pub struct PgPmsNightPostingAdapter<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgPmsNightPostingAdapter<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    pub async fn post_room_nights_on(
        c: &mut PgConnection,
        scope: &PmsNightPostingScope,
        key: &CommandKey,
        charges: &[PmsNightCharge],
        now: i64,
    ) -> Result<Vec<PmsRecord>, Error> {
        post_on_connection(c, scope, key, charges, now).await
    }
}

impl PmsNightPostingPort for PgPmsNightPostingAdapter<'_> {
    type Error = Error;

    fn post_room_nights<'a>(
        &'a mut self,
        scope: &'a PmsNightPostingScope,
        key: &'a CommandKey,
        charges: &'a [PmsNightCharge],
        now: i64,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
        Box::pin(async move {
            Self::post_room_nights_on(&mut *self.connection, scope, key, charges, now).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn charge() -> PmsNightCharge {
        PmsNightCharge {
            stay_id: "stay-1".into(),
            guest_account_id: "account-1".into(),
            date: "2026-11-04".into(),
            description: "Room charge 2026-11-04".into(),
            source_key: "night:stay-1:2026-11-04".into(),
            net: 200,
            service: 20,
            tax: 14,
            total: 234,
        }
    }

    fn catchup_charge() -> PmsNightCharge {
        PmsNightCharge {
            stay_id: "stay-1".into(),
            guest_account_id: "account-1".into(),
            date: "2026-11-04".into(),
            description: "Room charge 2026-11-03".into(),
            source_key: "night:stay-1:2026-11-03".into(),
            net: 100,
            service: 10,
            tax: 7,
            total: 117,
        }
    }

    fn entry_for(charge: &PmsNightCharge, date: &str) -> PmsRecord {
        PmsRecord {
            id: "entry-1".into(),
            kind: "entry".into(),
            version: 1,
            updated_at: 1,
            data: serde_json::json!({
                "guestAccountId": charge.guest_account_id,
                "stayId": charge.stay_id,
                "date": date,
                "kind": "charge",
                "description": charge.description,
                "net": charge.net,
                "service": charge.service,
                "tax": charge.tax,
                "total": charge.total,
                "sourceKey": charge.source_key,
            }),
        }
    }

    fn price(date: &str, net: i64, service: i64, tax: i64, total: i64) -> Value {
        serde_json::json!({
            "date": date, "net": net, "service": service, "tax": tax, "total": total,
        })
    }

    fn stay_record(
        state: &str,
        arrival: &str,
        departure: &str,
        account_id: &str,
        prices: Value,
    ) -> PmsRecord {
        PmsRecord {
            id: "stay-1".into(),
            kind: "stay".into(),
            version: 1,
            updated_at: 1,
            data: serde_json::json!({
                "state": state,
                "arrival": arrival,
                "departure": departure,
                "guestAccountId": account_id,
                "prices": prices,
            }),
        }
    }

    fn priced_stay() -> PmsRecord {
        stay_record(
            "in_house",
            "2026-11-01",
            "2026-11-06",
            "account-1",
            serde_json::json!([
                price("2026-11-03", 100, 10, 7, 117),
                price("2026-11-04", 200, 20, 14, 234),
            ]),
        )
    }

    fn assert_posting_invalid<T>(result: Result<T, Error>) {
        match result {
            Err(PgTransactionError::Business(error)) => {
                assert_eq!(error.code, "PMS_NIGHT_POSTING_INVALID")
            }
            Err(_) => panic!("expected posting invalid business error"),
            Ok(_) => panic!("expected posting invalid, got ok"),
        }
    }

    #[test]
    fn entry_id_is_deterministic_per_source_key() {
        let key = CommandKey::new("night-step-key-1").unwrap();
        let first = entry_id_for(&key, "property", "account-1", "night:stay-1:2026-11-04");
        assert_eq!(
            first,
            entry_id_for(&key, "property", "account-1", "night:stay-1:2026-11-04")
        );
        assert_ne!(
            first,
            entry_id_for(&key, "property", "account-1", "night:stay-2:2026-11-04")
        );
        assert!(first.starts_with("pms-entry-"));
    }

    #[test]
    fn night_entry_uses_business_date_and_price_date_identity() {
        let scope = PmsNightPostingScope {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            property_id: "property".into(),
            business_date: "2026-11-04".into(),
            actor_id: "night-auditor".into(),
        };
        let key = CommandKey::new("night-step-key-1").unwrap();
        let entry = night_entry(&key, &scope, &catchup_charge(), 5_000);
        assert_eq!(entry.data["date"], "2026-11-04");
        assert_eq!(entry.data["description"], "Room charge 2026-11-03");
        assert_eq!(entry.data["sourceKey"], "night:stay-1:2026-11-03");
    }

    #[test]
    fn entry_match_accepts_catchup_and_replay_dates_only() {
        let charge = catchup_charge();
        assert!(entry_matches(
            &charge,
            "2026-11-04",
            &entry_for(&charge, "2026-11-04")
        ));
        assert!(entry_matches(
            &charge,
            "2026-11-04",
            &entry_for(&charge, "2026-11-03")
        ));
        assert!(!entry_matches(
            &charge,
            "2026-11-04",
            &entry_for(&charge, "2026-11-05")
        ));
        assert!(!entry_matches(
            &charge,
            "2026-11-04",
            &entry_for(&charge, "2026-11-02")
        ));
        let same_night = self::charge();
        assert!(!entry_matches(
            &same_night,
            "2026-11-04",
            &entry_for(&same_night, "2026-11-03")
        ));
        let mut wrong_total = entry_for(&charge, "2026-11-04");
        wrong_total.data["total"] = Value::from(118);
        assert!(!entry_matches(&charge, "2026-11-04", &wrong_total));
        let mut wrong_account = entry_for(&charge, "2026-11-04");
        wrong_account.data["guestAccountId"] = Value::from("account-9");
        assert!(!entry_matches(&charge, "2026-11-04", &wrong_account));
        let catchup = catchup_charge();
        assert!(entries_cover(
            &[catchup.clone()],
            &[entry_for(&catchup, "2026-11-04")],
            "2026-11-04"
        ));
        assert!(entries_cover(
            &[catchup.clone()],
            &[entry_for(&catchup, "2026-11-03")],
            "2026-11-04"
        ));
        assert!(!entries_cover(
            &[catchup.clone()],
            &[
                entry_for(&catchup, "2026-11-04"),
                entry_for(&catchup, "2026-11-04")
            ],
            "2026-11-04"
        ));
        assert!(!entries_cover(&[catchup], &[], "2026-11-04"));
    }

    #[test]
    fn stay_validation_revalidates_locked_stay_price_and_account() {
        let business = "2026-11-04";
        assert!(validate_stay_charge(&priced_stay(), &catchup_charge(), business).is_ok());
        assert!(validate_stay_charge(&priced_stay(), &charge(), business).is_ok());
        assert_posting_invalid(validate_stay_charge(
            &stay_record(
                "in_house",
                "2026-11-01",
                "2026-11-06",
                "account-9",
                serde_json::json!([price("2026-11-03", 100, 10, 7, 117)]),
            ),
            &catchup_charge(),
            business,
        ));
        assert_posting_invalid(validate_stay_charge(
            &stay_record(
                "checked_out",
                "2026-11-01",
                "2026-11-06",
                "account-1",
                serde_json::json!([price("2026-11-03", 100, 10, 7, 117)]),
            ),
            &catchup_charge(),
            business,
        ));
        assert_posting_invalid(validate_stay_charge(
            &stay_record(
                "in_house",
                "2026-11-01",
                "2026-11-04",
                "account-1",
                serde_json::json!([price("2026-11-03", 100, 10, 7, 117)]),
            ),
            &catchup_charge(),
            business,
        ));
        assert_posting_invalid(validate_stay_charge(
            &stay_record(
                "in_house",
                "2026-11-04",
                "2026-11-06",
                "account-1",
                serde_json::json!([price("2026-11-03", 100, 10, 7, 117)]),
            ),
            &catchup_charge(),
            business,
        ));
        assert_posting_invalid(validate_stay_charge(
            &stay_record(
                "in_house",
                "2026-11-01",
                "2026-11-06",
                "account-1",
                serde_json::json!([price("2026-11-03", 100, 10, 7, 118)]),
            ),
            &catchup_charge(),
            business,
        ));
        assert_posting_invalid(validate_stay_charge(
            &stay_record(
                "in_house",
                "2026-11-01",
                "2026-11-06",
                "account-1",
                serde_json::json!([price("2026-11-04", 200, 20, 14, 234)]),
            ),
            &catchup_charge(),
            business,
        ));
        assert_posting_invalid(validate_stay_charge(
            &stay_record(
                "in_house",
                "2026-11-01",
                "2026-11-06",
                "account-1",
                serde_json::json!([
                    price("2026-11-03", 100, 10, 7, 117),
                    price("2026-11-03", 100, 10, 7, 117),
                ]),
            ),
            &catchup_charge(),
            business,
        ));
        let mut stale = catchup_charge();
        stale.date = "2026-11-03".into();
        assert_posting_invalid(validate_stay_charge(
            &priced_stay(),
            &stale,
            business,
        ));
        let mut forged = catchup_charge();
        forged.source_key = "night:stay-1:2026-11-03:extra".into();
        assert_posting_invalid(validate_stay_charge(
            &priced_stay(),
            &forged,
            business,
        ));
    }

    #[test]
    fn charge_validation_rejects_unbalanced_future_and_invalid_dates() {
        let mut bad = charge();
        bad.total = 233;
        assert_posting_invalid(validate_charges(&[bad], "2026-11-04"));
        assert!(validate_charges(&[charge()], "2026-11-04").is_ok());
        assert!(validate_charges(&[catchup_charge()], "2026-11-04").is_ok());
        let mut future_price = charge();
        future_price.description = "Room charge 2026-11-05".into();
        future_price.source_key = night_source_key(&future_price.stay_id, "2026-11-05");
        assert_posting_invalid(validate_charges(&[future_price], "2026-11-04"));
        let mut future_date = charge();
        future_date.date = "2026-11-05".into();
        assert_posting_invalid(validate_charges(&[future_date], "2026-11-04"));
        let mut invalid = charge();
        invalid.date = "2026-13-04".into();
        assert_posting_invalid(validate_charges(&[invalid], "2026-11-04"));
        let mut invalid_price = charge();
        invalid_price.description = "Room charge 2026-13-04".into();
        invalid_price.source_key = night_source_key(&invalid_price.stay_id, "2026-13-04");
        assert_posting_invalid(validate_charges(&[invalid_price], "2026-11-04"));
        let mut forged = catchup_charge();
        forged.source_key = "night:stay-1:2026-11-03:extra".into();
        assert_posting_invalid(validate_charges(&[forged], "2026-11-04"));
        let mut forged_stay = charge();
        forged_stay.source_key = night_source_key("stay-9", "2026-11-04");
        assert_posting_invalid(validate_charges(&[forged_stay], "2026-11-04"));
        let mut wrong_description = catchup_charge();
        wrong_description.description = "Room charge 2026-11-04".into();
        assert_posting_invalid(validate_charges(&[wrong_description], "2026-11-04"));
        assert_posting_invalid(validate_charges(
            &[catchup_charge(), catchup_charge()],
            "2026-11-04",
        ));
        assert_posting_invalid(validate_charges(&[charge()], "2026-13-04"));
    }
}
