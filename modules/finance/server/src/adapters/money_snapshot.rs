//! Finance-owned Money snapshot producer for cross-owner consumers.
//!
//! This is the reusable native equivalent of the retained TypeScript
//! `snapshotMoney` handoff. It resolves the Company currency scale and the
//! effective-date quote, converts the amount to USD, and writes one immutable
//! `money_transaction_snapshots` row inside the caller's serializable
//! transaction. The caller retains its own owner facts, commits all effects
//! together, and may revalidate this receipt with `require_current`.
//!
//! `asset_acquisition_money` keeps its specialized acquisition port; this
//! module is the generic producer for the remaining consumers such as the
//! Ecommerce listing unit price.
use std::cmp::Ordering;
use std::future::Future;
use std::pin::Pin;

use super::postgres_journal_facts::embedded_currency_rules;
use crate::domain::company_money::{FinanceCollation, convert_currency_units};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind};
use futures_util::TryStreamExt;
use num_bigint::BigInt;
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
const SOURCE_TYPE_MAX: usize = 100;
const SOURCE_ID_MAX: usize = 200;
const AMOUNT_KIND_MAX: usize = 100;

/// Snapshot transaction identity captured before and after every Finance read.
type Unit = ((String, i32, String, String, String), String, Vec<i64>);

/// The exact `snapshotMoney` request for one immutable source row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneySnapshotInput {
    pub source_type: String,
    pub source_id: String,
    pub amount_kind: String,
    pub transaction_date: String,
    pub currency: String,
    /// Retained callers may pin the configured scale; `None` uses the Company
    /// scale for ISO currencies without a fixed minor unit.
    pub currency_scale: Option<i64>,
    /// Signed minor units, bounded to the JavaScript safe-integer range.
    pub amount_units: i64,
}

/// One persisted `money_transaction_snapshots` image.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneySnapshotEvidence {
    pub source_type: String,
    pub source_id: String,
    pub amount_kind: String,
    pub transaction_date: String,
    pub currency: String,
    pub currency_scale: i32,
    pub amount_units: String,
    pub usd_units: String,
    pub rate_id: Option<String>,
    pub used_latest_fallback: bool,
    pub captured_at: i64,
}

/// One immutable rate row as read by the effective-date selection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneyRateCandidate {
    pub id: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
}

/// The rate selected by the retained `resolveRate` ordering.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SelectedMoneyRate {
    pub id: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
    pub used_latest_fallback: bool,
}

fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "MONEY_SNAPSHOT_CHANGED",
        "The Money source changed.",
    )
    .into()
}

const fn invalid_error(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    invalid_error(code, message).into()
}

fn scale_required() -> BusinessError {
    invalid_error(
        "CURRENCY_SCALE_REQUIRED",
        "Use a configured ISO currency scale.",
    )
}

/// Zod `.trim()` then `.min(1).max(limit)`, without silently rewriting the
/// caller's identity. Zod 4 trims with ECMAScript whitespace (so U+FEFF is
/// trimmed but U+0085 is content, the opposite of Rust `str::trim`) and
/// counts code points, not UTF-16 units.
fn bounded_label(value: &str, limit: usize) -> bool {
    let trimmed = crate::domain::money::js_trim(value);
    !trimmed.is_empty() && trimmed.chars().count() <= limit
}

/// The retained `code` schema pairs `^[A-Z]{3}$` with a current ISO 4217
/// catalogue membership refine; the shape alone would admit codes such
/// as `ZZZ` that `currencyScale` rejects.
fn valid_currency(value: &str) -> bool {
    value.chars().count() == 3
        && value.bytes().all(|byte| byte.is_ascii_uppercase())
        && embedded_currency_rules().is_ok_and(|rules| rules.contains(value))
}

/// Strict `YYYY-MM-DD` calendar date, mirroring `z.iso.date()`. The
/// `time` parser alone accepts a signed year (`+2026-…`/`-2026-…`), which
/// Zod rejects, so pin the exact ten-byte digit-and-dash shape first.
fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
        && time::Date::parse(
            value,
            &time::macros::format_description!("[year]-[month]-[day]"),
        )
        .is_ok()
}

/// Validate the retained `moneyIdentitySchema` shape plus the native
/// safe-integer amount bound. Scale and quote rules stay in the caller-aware
/// functions below because they depend on Company configuration.
pub fn validate_money_snapshot_input(input: &MoneySnapshotInput) -> Result<(), BusinessError> {
    if !bounded_label(&input.source_type, SOURCE_TYPE_MAX)
        || !bounded_label(&input.source_id, SOURCE_ID_MAX)
        || !bounded_label(&input.amount_kind, AMOUNT_KIND_MAX)
        || !valid_date(&input.transaction_date)
        || !valid_currency(&input.currency)
        || !(-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&input.amount_units)
    {
        return Err(invalid_error(
            "MONEY_SNAPSHOT_INVALID",
            "Provide valid Money snapshot facts.",
        ));
    }
    Ok(())
}

/// Resolve the ISO scale or the Company scale for an ISO currency without a
/// fixed minor unit.
pub fn money_snapshot_scale(
    currency: &str,
    configured_scale: Option<i64>,
) -> Result<u8, BusinessError> {
    embedded_currency_rules()
        .map_err(|_| scale_required())?
        .scale(currency, configured_scale)
        .map_err(|_| scale_required())
}

/// Reject a caller-pinned scale that differs from the configured scale.
pub fn require_money_snapshot_scale(
    requested_scale: Option<i64>,
    configured_scale: u8,
) -> Result<(), BusinessError> {
    match requested_scale {
        Some(requested) if requested != i64::from(configured_scale) => Err(invalid_error(
            "CURRENCY_SCALE_MISMATCH",
            "A transaction must use the configured currency decimal places.",
        )),
        _ => Ok(()),
    }
}

/// Convert signed minor units to USD cents with the retained half-away
/// rounding and numeric bounds.
pub fn money_snapshot_usd(
    amount_units: i64,
    source_scale: u8,
    currency_per_usd: &str,
) -> Result<String, BusinessError> {
    let usd = convert_currency_units(
        &BigInt::from(amount_units),
        source_scale,
        2,
        currency_per_usd,
        "1",
    )
    .map_err(|_| {
        invalid_error(
            "MONEY_OVERFLOW",
            "Money conversion exceeds its exact bounds.",
        )
    })?
    .to_string();
    // The NUMERIC(38,0) evidence bound counts digits; a minus sign is not
    // a digit, so 38-digit negative evidence fits its positive twin.
    if usd.strip_prefix('-').unwrap_or(&usd).chars().count() > 38 {
        return Err(invalid_error(
            "MONEY_OVERFLOW",
            "Money evidence exceeds its numeric bounds.",
        ));
    }
    Ok(usd)
}

/// JavaScript `Number` ordering for `confirmed_at` without losing large values
/// to an integer-only comparison.
fn number_order(left: i64, right: i64) -> Ordering {
    (left as f64)
        .partial_cmp(&(right as f64))
        .unwrap_or(Ordering::Equal)
}

fn dated_order(
    collation: &FinanceCollation,
    left: &MoneyRateCandidate,
    right: &MoneyRateCandidate,
) -> Ordering {
    collation
        .compare(&left.effective_date, &right.effective_date)
        .then_with(|| number_order(left.confirmed_at, right.confirmed_at))
        .then_with(|| collation.compare(&left.id, &right.id))
}

fn fallback_order(
    collation: &FinanceCollation,
    left: &MoneyRateCandidate,
    right: &MoneyRateCandidate,
) -> Ordering {
    number_order(left.confirmed_at, right.confirmed_at)
        .then_with(|| collation.compare(&left.id, &right.id))
        .then_with(|| collation.compare(&left.effective_date, &right.effective_date))
}

/// Streaming accumulator for the retained legacy ordering. It keeps only the
/// two candidates the SQL ordered stream can select, so no new row cap is
/// imposed. Strict `Greater` comparison preserves the first row on a canonical
/// collation tie exactly as the stable JavaScript sort does.
pub struct MoneyRateSelector {
    collation: FinanceCollation,
    dated: Option<MoneyRateCandidate>,
    fallback: Option<MoneyRateCandidate>,
}

impl MoneyRateSelector {
    pub fn new() -> Result<Self, BusinessError> {
        Ok(Self {
            collation: FinanceCollation::english().map_err(|_| {
                invalid_error("MONEY_SNAPSHOT_CHANGED", "The Money source changed.")
            })?,
            dated: None,
            fallback: None,
        })
    }

    pub fn observe(&mut self, candidate: MoneyRateCandidate, on: &str) {
        let better_dated = candidate.effective_date.as_str() <= on
            && self.dated.as_ref().is_none_or(|old| {
                dated_order(&self.collation, &candidate, old) == Ordering::Greater
            });
        if better_dated {
            self.dated = Some(candidate.clone());
        }
        let better_fallback = self.fallback.as_ref().is_none_or(|old| {
            fallback_order(&self.collation, &candidate, old) == Ordering::Greater
        });
        if better_fallback {
            self.fallback = Some(candidate);
        }
    }

    pub fn select(self, currency: &str, on: &str) -> Option<SelectedMoneyRate> {
        if currency == "USD" {
            return Some(SelectedMoneyRate {
                id: "USD".into(),
                effective_date: on.into(),
                currency_per_usd: "1".into(),
                confirmed_at: 0,
                used_latest_fallback: false,
            });
        }
        if self.dated.is_some() {
            return self.dated.map(|rate| SelectedMoneyRate {
                id: rate.id,
                effective_date: rate.effective_date,
                currency_per_usd: rate.currency_per_usd,
                confirmed_at: rate.confirmed_at,
                used_latest_fallback: false,
            });
        }
        self.fallback.map(|rate| SelectedMoneyRate {
            id: rate.id,
            effective_date: rate.effective_date,
            currency_per_usd: rate.currency_per_usd,
            confirmed_at: rate.confirmed_at,
            used_latest_fallback: true,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Quote {
    scale: Option<i64>,
    selected: Option<SelectedMoneyRate>,
}

/// Read the Company scale and the effective-date quote under the retained
/// share locks. The SQL order is the legacy `companyRates` order; the
/// accumulator applies the stable JavaScript comparator.
async fn quote(
    c: &mut PgConnection,
    company: &CompanyId,
    currency: &str,
    date: &str,
) -> Result<Quote, Error> {
    let scale: Option<i64> = sqlx::query_scalar(
        "SELECT scale::bigint FROM public.company_currency_scales \
         WHERE company_id=$1 AND currency=$2 FOR SHARE",
    )
    .bind(company.as_str())
    .bind(currency)
    .fetch_optional(&mut *c)
    .await?;
    let mut selector = MoneyRateSelector::new()?;
    let mut stream = sqlx::query(
        "SELECT id,effective_date::text effective_date,currency_per_usd::text quote,\
         confirmed_at::bigint confirmed_at FROM public.company_fx_rates \
         WHERE company_id=$1 AND currency=$2 \
         ORDER BY effective_date DESC,confirmed_at DESC,id DESC FOR SHARE",
    )
    .bind(company.as_str())
    .bind(currency)
    .fetch(c);
    while let Some(row) = stream.try_next().await? {
        selector.observe(
            MoneyRateCandidate {
                id: row.try_get("id")?,
                effective_date: row.try_get("effective_date")?,
                currency_per_usd: row.try_get("quote")?,
                confirmed_at: row.try_get("confirmed_at")?,
            },
            date,
        );
    }
    Ok(Quote {
        scale,
        selected: selector.select(currency, date),
    })
}

async fn unit(c: &mut PgConnection) -> Result<Unit, Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into());
    }
    let (held, visible, path): (bool, bool, String) = sqlx::query_as(
        "SELECT (SELECT count(*)=3 AND bool_and(c.relnamespace='public'::regnamespace AND c.relkind IN ('r','p') AND c.relpersistence='p' AND EXISTS(SELECT 1 FROM pg_locks l WHERE l.pid=pg_backend_pid() AND l.locktype='relation' AND l.relation=c.oid AND l.granted AND CASE WHEN c.oid='public.money_transaction_snapshots'::regclass THEN l.mode IN ('ShareRowExclusiveLock','ExclusiveLock','AccessExclusiveLock') ELSE l.mode IN ('ShareLock','ShareRowExclusiveLock','ExclusiveLock','AccessExclusiveLock') END)) FROM pg_class c WHERE c.oid IN ('public.company_currency_scales'::regclass,'public.company_fx_rates'::regclass,'public.money_transaction_snapshots'::regclass)), NOT (row_security_active('public.company_currency_scales'::regclass) OR row_security_active('public.company_fx_rates'::regclass) OR row_security_active('public.money_transaction_snapshots'::regclass)),current_setting('search_path')",
    )
    .fetch_one(&mut *c)
    .await?;
    if !held {
        return Err(PersistenceError::new("MONEY_SNAPSHOT_LOCKS_REQUIRED").into());
    }
    if !visible {
        return Err(PersistenceError::new("MONEY_SNAPSHOT_RLS_UNSUPPORTED").into());
    }
    let oids: Vec<i64> = sqlx::query_scalar(
        "SELECT unnest(ARRAY['public.company_currency_scales'::regclass::oid::bigint,\
         'public.company_fx_rates'::regclass::oid::bigint,\
         'public.money_transaction_snapshots'::regclass::oid::bigint])",
    )
    .fetch_all(&mut *c)
    .await?;
    let transaction = sqlx::query_as(
        "SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,\
         pg_postmaster_start_time()::text,current_user::text",
    )
    .fetch_one(c)
    .await?;
    Ok((transaction, path, oids))
}

/// Acquire the Finance utility locks in the retained order and modes. The
/// coordinator acquires every other owner fence before its first snapshot and
/// retries the whole unit on contention.
pub async fn lock_money_snapshot_sources(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_OWNER_TRANSACTION_REQUIRED").into());
    }
    for sql in [
        "LOCK TABLE public.company_currency_scales IN SHARE MODE NOWAIT",
        "LOCK TABLE public.company_fx_rates IN SHARE MODE NOWAIT",
        "LOCK TABLE public.money_transaction_snapshots IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    ] {
        sqlx::query(sql)
            .execute(&mut *c)
            .await
            .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Image {
    evidence: MoneySnapshotEvidence,
    digest: String,
}

/// Read this exact source row and its immutable whole-row digest. Any
/// malformed row is a source failure rather than evidence.
async fn image(
    c: &mut PgConnection,
    company: &CompanyId,
    source_type: &str,
    source_id: &str,
    amount_kind: &str,
) -> Result<Option<Image>, Error> {
    let rows = sqlx::query(
        "SELECT CASE WHEN b.bounded THEN m.transaction_date::text END transaction_date,\
         CASE WHEN b.bounded THEN m.currency END currency,m.currency_scale::int currency_scale,\
         CASE WHEN b.bounded THEN m.amount_units::text END amount_units,\
         CASE WHEN b.bounded THEN m.usd_units::text END usd_units,\
         CASE WHEN b.bounded THEN m.fx_rate_id END fx_rate_id,\
         CASE WHEN b.bounded THEN m.used_latest_fallback END used_latest_fallback,\
         m.captured_at,b.bounded,(m.currency_scale BETWEEN 0 AND 12 AND \
         m.captured_at BETWEEN 0 AND 9007199254740991 AND \
         m.original_source_type IS NULL AND m.original_source_id IS NULL AND \
         m.original_amount_kind IS NULL AND m.carried_source_type IS NULL AND \
         m.carried_source_id IS NULL AND m.carried_amount_kind IS NULL AND \
         m.carried_allocation_offset_units IS NULL) ordinary,\
         encode(sha256(convert_to(to_jsonb(m)::text,'UTF8')),'hex') digest \
         FROM public.money_transaction_snapshots m CROSS JOIN LATERAL \
         (SELECT coalesce(octet_length(m.fx_rate_id),0)+octet_length(m.currency)+\
         octet_length(m.amount_units::text)+octet_length(m.usd_units::text)<=65536 bounded) b \
         WHERE m.company_id=$1 AND m.source_type=$2 AND m.source_id=$3 AND m.amount_kind=$4 \
         LIMIT 2 FOR SHARE OF m",
    )
    .bind(company.as_str())
    .bind(source_type)
    .bind(source_id)
    .bind(amount_kind)
    .fetch_all(&mut *c)
    .await?;
    if rows.len() > 1 {
        return Err(changed());
    }
    let Some(row) = rows.into_iter().next() else {
        return Ok(None);
    };
    if !row.try_get::<bool, _>("bounded")? || !row.try_get::<bool, _>("ordinary")? {
        return Err(changed());
    }
    let text = |key: &str| -> Result<String, Error> {
        row.try_get::<Option<String>, _>(key)?.ok_or_else(changed)
    };
    Ok(Some(Image {
        evidence: MoneySnapshotEvidence {
            source_type: source_type.into(),
            source_id: source_id.into(),
            amount_kind: amount_kind.into(),
            transaction_date: text("transaction_date")?,
            currency: text("currency")?,
            currency_scale: row.try_get("currency_scale")?,
            amount_units: text("amount_units")?,
            usd_units: text("usd_units")?,
            rate_id: row.try_get("fx_rate_id")?,
            used_latest_fallback: row
                .try_get::<Option<bool>, _>("used_latest_fallback")?
                .ok_or_else(changed)?,
            captured_at: row.try_get("captured_at")?,
        },
        digest: row.try_get("digest")?,
    }))
}

/// A prepared snapshot is bound to the current serializable unit, quote and an
/// absent source row. The caller owns rollback and all later owner effects.
pub struct PreparedMoneySnapshot {
    unit: Unit,
    company: CompanyId,
    input: MoneySnapshotInput,
    quote: Quote,
    evidence: MoneySnapshotEvidence,
}

impl PreparedMoneySnapshot {
    pub fn input(&self) -> &MoneySnapshotInput {
        &self.input
    }
    pub fn evidence(&self) -> &MoneySnapshotEvidence {
        &self.evidence
    }
    pub async fn require_before(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(&mut *c).await? != self.unit
            || quote(
                &mut *c,
                &self.company,
                &self.input.currency,
                &self.input.transaction_date,
            )
            .await?
                != self.quote
            || image(
                &mut *c,
                &self.company,
                &self.input.source_type,
                &self.input.source_id,
                &self.input.amount_kind,
            )
            .await?
            .is_some()
            || unit(c).await? != self.unit
        {
            return Err(changed());
        }
        Ok(())
    }
    /// Insert the exact retained row and return its whole-row image.
    pub async fn persist(self, c: &mut PgConnection) -> Result<RetainedMoneySnapshot, Error> {
        self.require_before(&mut *c).await?;
        let expected: String = sqlx::query_scalar(
            "SELECT encode(sha256(convert_to(jsonb_build_object(\
             'company_id',$1::text,'source_type',$2::text,'source_id',$3::text,\
             'amount_kind',$4::text,'transaction_date',$5::date,'currency',$6::text,\
             'currency_scale',$7::integer,'amount_units',$8::numeric,'usd_units',$9::numeric,\
             'fx_rate_id',$10::text,'used_latest_fallback',$11::boolean,'captured_at',$12::bigint,\
             'original_source_type',NULL,'original_source_id',NULL,'original_amount_kind',NULL,\
             'carried_source_type',NULL,'carried_source_id',NULL,'carried_amount_kind',NULL,\
             'carried_allocation_offset_units',NULL)::text,'UTF8')),'hex')",
        )
        .bind(self.company.as_str())
        .bind(&self.input.source_type)
        .bind(&self.input.source_id)
        .bind(&self.input.amount_kind)
        .bind(&self.evidence.transaction_date)
        .bind(&self.evidence.currency)
        .bind(self.evidence.currency_scale)
        .bind(&self.evidence.amount_units)
        .bind(&self.evidence.usd_units)
        .bind(&self.evidence.rate_id)
        .bind(self.evidence.used_latest_fallback)
        .bind(self.evidence.captured_at)
        .fetch_one(&mut *c)
        .await?;
        sqlx::query(
            "INSERT INTO public.money_transaction_snapshots\
             (company_id,source_type,source_id,amount_kind,transaction_date,currency,\
             currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) \
             VALUES($1,$2,$3,$4,$5::date,$6,$7,$8::numeric,$9::numeric,$10,$11,$12)",
        )
        .bind(self.company.as_str())
        .bind(&self.input.source_type)
        .bind(&self.input.source_id)
        .bind(&self.input.amount_kind)
        .bind(&self.evidence.transaction_date)
        .bind(&self.evidence.currency)
        .bind(self.evidence.currency_scale)
        .bind(&self.evidence.amount_units)
        .bind(&self.evidence.usd_units)
        .bind(&self.evidence.rate_id)
        .bind(self.evidence.used_latest_fallback)
        .bind(self.evidence.captured_at)
        .execute(&mut *c)
        .await?;
        let captured = image(
            &mut *c,
            &self.company,
            &self.input.source_type,
            &self.input.source_id,
            &self.input.amount_kind,
        )
        .await?
        .ok_or_else(changed)?;
        if captured.evidence != self.evidence || captured.digest != expected {
            return Err(changed());
        }
        let retained = RetainedMoneySnapshot {
            plan: self,
            image: captured,
        };
        retained.require_current(c).await?;
        Ok(retained)
    }
}

/// Owner-retained Money effect. Keep it until every later write and deferred
/// effect has run, then call `require_current` in the same unit.
pub struct RetainedMoneySnapshot {
    plan: PreparedMoneySnapshot,
    image: Image,
}

impl RetainedMoneySnapshot {
    pub fn input(&self) -> &MoneySnapshotInput {
        &self.plan.input
    }
    pub fn evidence(&self) -> &MoneySnapshotEvidence {
        &self.plan.evidence
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(&mut *c).await? != self.plan.unit
            || quote(
                &mut *c,
                &self.plan.company,
                &self.plan.input.currency,
                &self.plan.input.transaction_date,
            )
            .await?
                != self.plan.quote
            || image(
                &mut *c,
                &self.plan.company,
                &self.plan.input.source_type,
                &self.plan.input.source_id,
                &self.plan.input.amount_kind,
            )
            .await?
            .as_ref()
                != Some(&self.image)
            || unit(c).await? != self.plan.unit
        {
            return Err(changed());
        }
        Ok(())
    }
}

/// Prepare `snapshotMoney`'s exact scale, effective-date quote and USD
/// conversion for one source row. This does not write the snapshot; `persist`
/// records it after all caller preconditions.
pub async fn prepare_money_snapshot(
    c: &mut PgConnection,
    company: &CompanyId,
    input: MoneySnapshotInput,
    clock: &impl Clock,
) -> Result<PreparedMoneySnapshot, Error> {
    let transaction = unit(&mut *c).await?;
    validate_money_snapshot_input(&input)?;
    // `snapshotMoney` validates the configured scale before reading rates.
    let configured_scale: Option<i64> = sqlx::query_scalar(
        "SELECT scale::bigint FROM public.company_currency_scales \
         WHERE company_id=$1 AND currency=$2 FOR SHARE",
    )
    .bind(company.as_str())
    .bind(&input.currency)
    .fetch_optional(&mut *c)
    .await?;
    let scale = money_snapshot_scale(&input.currency, configured_scale)?;
    require_money_snapshot_scale(input.currency_scale, scale)?;
    let quote = quote(&mut *c, company, &input.currency, &input.transaction_date).await?;
    if quote.scale != configured_scale {
        return Err(changed());
    }
    let rate = quote.selected.as_ref().ok_or_else(|| {
        invalid(
            "MANUAL_RATE_REQUIRED",
            "A confirmed manual currency/USD rate is required.",
        )
    })?;
    let usd_units = money_snapshot_usd(input.amount_units, scale, &rate.currency_per_usd)?;
    let captured_at = clock.now().get();
    if !(0..=MAX_SAFE_INTEGER).contains(&captured_at) {
        return Err(changed());
    }
    let evidence = MoneySnapshotEvidence {
        source_type: input.source_type.clone(),
        source_id: input.source_id.clone(),
        amount_kind: input.amount_kind.clone(),
        transaction_date: input.transaction_date.clone(),
        currency: input.currency.clone(),
        currency_scale: i32::from(scale),
        amount_units: input.amount_units.to_string(),
        usd_units,
        rate_id: (rate.id != "USD").then(|| rate.id.clone()),
        used_latest_fallback: rate.used_latest_fallback,
        captured_at,
    };
    let prepared = PreparedMoneySnapshot {
        unit: transaction,
        company: company.clone(),
        input,
        quote,
        evidence,
    };
    prepared.require_before(c).await?;
    Ok(prepared)
}

/// Cross-owner port for a composition that owns the caller's serializable
/// connection. The returned preparation is still persisted by the caller so
/// its own prerequisites and locks can run first.
pub trait PgMoneySnapshotProducer: Send + Sync {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a CompanyId,
        input: &'a MoneySnapshotInput,
    ) -> Pin<Box<dyn Future<Output = Result<PreparedMoneySnapshot, Error>> + Send + 'a>>;
}

/// Default producer bound to a caller-owned clock.
pub struct PgMoneySnapshot<C> {
    clock: C,
}

impl<C> PgMoneySnapshot<C> {
    pub const fn new(clock: C) -> Self {
        Self { clock }
    }
}

impl<C: Clock + Send + Sync + 'static> PgMoneySnapshotProducer for PgMoneySnapshot<C> {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a CompanyId,
        input: &'a MoneySnapshotInput,
    ) -> Pin<Box<dyn Future<Output = Result<PreparedMoneySnapshot, Error>> + Send + 'a>> {
        let input = input.clone();
        Box::pin(
            async move { prepare_money_snapshot(connection, company, input, &self.clock).await },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MoneyRateCandidate, MoneyRateSelector, MoneySnapshotInput, money_snapshot_scale,
        money_snapshot_usd, require_money_snapshot_scale, valid_date,
        validate_money_snapshot_input,
    };

    /// `valid_date` must accept exactly the strings `z.iso.date()` accepts:
    /// ten bytes, unsigned four-digit year, real calendar day.
    #[test]
    fn valid_date_matches_z_iso_date() {
        for accepted in ["2026-07-15", "2024-02-29", "0000-01-01", "9999-12-31"] {
            assert!(valid_date(accepted), "should accept {accepted:?}");
        }
        for rejected in [
            "+2026-07-15",
            "-2026-07-15",
            "-0001-01-01",
            "+002026-07-15",
            "026-07-15",
            "10000-07-15",
            "2026-7-15",
            "2026-07-5",
            "2026-02-29",
            "2026-02-30",
            "2026-04-31",
            "2026-13-01",
            "2026-00-10",
            "2026-01-00",
            " 2026-07-15",
            "2026-07-15 ",
            "2026/07/15",
            "2026-07-15T00:00:00Z",
        ] {
            assert!(!valid_date(rejected), "should reject {rejected:?}");
        }
    }

    fn input_with_source_type(source_type: &str) -> MoneySnapshotInput {
        MoneySnapshotInput {
            source_type: source_type.into(),
            source_id: "listing-1".into(),
            amount_kind: "unit_price".into(),
            transaction_date: "2026-07-15".into(),
            currency: "THB".into(),
            currency_scale: Some(2),
            amount_units: 12_345,
        }
    }

    /// Labels follow Zod `.trim().min(1).max(n)`: ECMAScript trim (U+FEFF
    /// trimmed, U+0085 kept as content) and code-point length.
    #[test]
    fn labels_use_js_trim_and_code_point_length_like_zod() {
        assert_eq!(
            validate_money_snapshot_input(&input_with_source_type("\u{feff}"))
                .unwrap_err()
                .code,
            "MONEY_SNAPSHOT_INVALID"
        );
        assert!(
            validate_money_snapshot_input(&input_with_source_type("\u{feff}vendor\u{feff}"))
                .is_ok()
        );
        assert!(validate_money_snapshot_input(&input_with_source_type("\u{85}")).is_ok());
        assert!(
            validate_money_snapshot_input(&input_with_source_type(&"\u{1f600}".repeat(60))).is_ok(),
            "60 code points fit max(100) even though they are 120 UTF-16 units"
        );
        assert!(
            validate_money_snapshot_input(&input_with_source_type(&"\u{1f600}".repeat(101)))
                .is_err()
        );
    }

    #[test]
    fn signed_year_fails_input_validation_with_snapshot_invalid_code() {
        let mut input = MoneySnapshotInput {
            source_type: "ecommerce_listing".into(),
            source_id: "listing-1".into(),
            amount_kind: "unit_price".into(),
            transaction_date: "+2026-07-15".into(),
            currency: "THB".into(),
            currency_scale: Some(2),
            amount_units: 12_345,
        };
        assert_eq!(
            validate_money_snapshot_input(&input).unwrap_err().code,
            "MONEY_SNAPSHOT_INVALID"
        );
        input.transaction_date = "2026-07-15".into();
        assert!(validate_money_snapshot_input(&input).is_ok());
    }

    fn input_with_currency(currency: &str) -> MoneySnapshotInput {
        let mut input = input_with_source_type("vendor");
        input.currency = currency.into();
        input
    }

    /// The retained `code` schema is `^[A-Z]{3}$` plus a current ISO 4217
    /// catalogue refine, so an uppercase-but-unknown code such as `ZZZ`
    /// fails identity validation. `XXX` and `XAG` are known codes whose
    /// null ISO scale is resolved separately by `money_snapshot_scale`.
    #[test]
    fn currency_must_be_a_known_iso_code() {
        for accepted in ["THB", "USD", "EUR", "KWD", "XXX", "XAG"] {
            assert!(
                validate_money_snapshot_input(&input_with_currency(accepted)).is_ok(),
                "should accept {accepted:?}"
            );
        }
        for rejected in ["ZZZ", "AAA", "thb", "TH", "THBX", "T1B", ""] {
            assert_eq!(
                validate_money_snapshot_input(&input_with_currency(rejected))
                    .unwrap_err()
                    .code,
                "MONEY_SNAPSHOT_INVALID",
                "should reject {rejected:?}"
            );
        }
    }

    #[test]
    fn amount_units_use_the_native_safe_integer_bound() {
        for accepted in [9_007_199_254_740_991, -9_007_199_254_740_991, 0] {
            let mut input = input_with_source_type("vendor");
            input.amount_units = accepted;
            assert!(
                validate_money_snapshot_input(&input).is_ok(),
                "should accept {accepted}"
            );
        }
        for rejected in [9_007_199_254_740_992, -9_007_199_254_740_992] {
            let mut input = input_with_source_type("vendor");
            input.amount_units = rejected;
            assert_eq!(
                validate_money_snapshot_input(&input).unwrap_err().code,
                "MONEY_SNAPSHOT_INVALID",
                "should reject {rejected}"
            );
        }
    }

    /// `currencyScale`: a fixed ISO scale wins over the Company scale, a
    /// null ISO scale requires a Company scale in `0..=12`, and the
    /// currency definition lookup uppercases its input.
    #[test]
    fn scale_resolution_matches_currency_scale() {
        assert_eq!(money_snapshot_scale("THB", None).unwrap(), 2);
        assert_eq!(
            money_snapshot_scale("THB", Some(5)).unwrap(),
            2,
            "fixed ISO scale ignores the Company scale"
        );
        assert_eq!(money_snapshot_scale("JPY", Some(2)).unwrap(), 0);
        assert_eq!(money_snapshot_scale("KWD", None).unwrap(), 3);
        assert_eq!(money_snapshot_scale("XAG", Some(4)).unwrap(), 4);
        assert_eq!(money_snapshot_scale("thb", None).unwrap(), 2);
        for (currency, company_scale) in [
            ("XAG", None),
            ("XAG", Some(13)),
            ("XAG", Some(-1)),
            ("ZZZ", Some(2)),
        ] {
            assert_eq!(
                money_snapshot_scale(currency, company_scale)
                    .unwrap_err()
                    .code,
                "CURRENCY_SCALE_REQUIRED",
                "should reject {currency:?} with {company_scale:?}"
            );
        }
        assert!(require_money_snapshot_scale(None, 2).is_ok());
        assert!(require_money_snapshot_scale(Some(2), 2).is_ok());
        assert!(require_money_snapshot_scale(Some(0), 0).is_ok());
        assert_eq!(
            require_money_snapshot_scale(Some(3), 2).unwrap_err().code,
            "CURRENCY_SCALE_MISMATCH"
        );
        assert_eq!(
            require_money_snapshot_scale(Some(0), 2).unwrap_err().code,
            "CURRENCY_SCALE_MISMATCH"
        );
    }

    /// `convertWithRates` to USD at target scale 2: both quotes are parsed
    /// at 18 decimal places (with a JS trim) and rounding happens once,
    /// half away from zero, in target minor units.
    #[test]
    fn usd_conversion_matches_convert_with_rates() {
        assert_eq!(money_snapshot_usd(12_345, 2, "35.5").unwrap(), "348");
        assert_eq!(money_snapshot_usd(-12_345, 2, "35.5").unwrap(), "-348");
        assert_eq!(
            money_snapshot_usd(1, 2, "2").unwrap(),
            "1",
            "half a cent rounds away from zero"
        );
        assert_eq!(money_snapshot_usd(-1, 2, "2").unwrap(), "-1");
        assert_eq!(money_snapshot_usd(0, 2, "35.5").unwrap(), "0");
        assert_eq!(money_snapshot_usd(15_000, 0, "150").unwrap(), "10000");
        assert_eq!(money_snapshot_usd(1, 0, "3").unwrap(), "33");
        assert_eq!(money_snapshot_usd(1, 0, "6").unwrap(), "17");
        assert_eq!(money_snapshot_usd(100, 2, "0.01").unwrap(), "10000");
        assert_eq!(
            money_snapshot_usd(12_345, 2, " 35.5 ").unwrap(),
            "348",
            "decimalUnits trims the rate before parsing"
        );
        assert_eq!(
            money_snapshot_usd(12_345, 2, "35.5000000000000000000").unwrap(),
            "348",
            "zeros beyond 18 decimal places are exact"
        );
    }

    #[test]
    fn usd_conversion_rejects_non_positive_or_imprecise_rates() {
        for rate in [
            "0",
            "-35.5",
            "abc",
            "",
            "1.2.3",
            ".5",
            "5.",
            "0.0000000000000000001",
            "35.5000000000000000001",
        ] {
            assert_eq!(
                money_snapshot_usd(1, 2, rate).unwrap_err().code,
                "MONEY_OVERFLOW",
                "should reject rate {rate:?}"
            );
        }
    }

    /// `usd_units` is `NUMERIC(38,0)`, which counts digits only: a leading
    /// minus sign is not a digit, so 38-digit negative evidence fits
    /// exactly like its positive twin and 39 digits exceeds the bound.
    #[test]
    fn usd_evidence_bound_counts_digits_not_the_minus_sign() {
        let tiny_rate = "0.000000000000000001";
        assert_eq!(
            money_snapshot_usd(100_000_000_000_000_000, 0, tiny_rate).unwrap(),
            format!("1{}", "0".repeat(37))
        );
        assert_eq!(
            money_snapshot_usd(-100_000_000_000_000_000, 0, tiny_rate).unwrap(),
            format!("-1{}", "0".repeat(37))
        );
        for amount in [1_000_000_000_000_000_000, -1_000_000_000_000_000_000] {
            assert_eq!(
                money_snapshot_usd(amount, 0, tiny_rate).unwrap_err().code,
                "MONEY_OVERFLOW",
                "39 digits should exceed NUMERIC(38,0) for {amount}"
            );
        }
    }

    fn candidate(id: &str, date: &str, quote: &str, confirmed_at: i64) -> MoneyRateCandidate {
        MoneyRateCandidate {
            id: id.into(),
            effective_date: date.into(),
            currency_per_usd: quote.into(),
            confirmed_at,
        }
    }

    /// `resolveRate`: a rate effective exactly on the transaction date is
    /// dated (not a fallback), and no rows resolve to no rate.
    #[test]
    fn rate_selection_on_the_effective_date_is_dated_and_empty_selects_none() {
        assert!(
            MoneyRateSelector::new()
                .unwrap()
                .select("THB", "2026-07-15")
                .is_none()
        );
        let mut selector = MoneyRateSelector::new().unwrap();
        selector.observe(candidate("boundary", "2026-07-15", "35", 10), "2026-07-15");
        let selected = selector.select("THB", "2026-07-15").unwrap();
        assert_eq!(selected.id, "boundary");
        assert!(!selected.used_latest_fallback);
    }

    #[test]
    fn rate_selection_prefers_later_effective_date_over_later_confirmation() {
        let mut selector = MoneyRateSelector::new().unwrap();
        selector.observe(candidate("early", "2026-01-01", "30", 999), "2026-07-15");
        selector.observe(candidate("late", "2026-07-01", "36", 1), "2026-07-15");
        let selected = selector.select("THB", "2026-07-15").unwrap();
        assert_eq!(selected.id, "late");
        assert!(!selected.used_latest_fallback);
    }

    /// The fallback sort is confirmation, then collated id; the retained
    /// stable sort leaves the later effective date first when both tie,
    /// in either stream order.
    #[test]
    fn fallback_selection_uses_confirmation_then_id_then_effective_date() {
        let mut selector = MoneyRateSelector::new().unwrap();
        selector.observe(candidate("a", "2026-05-01", "7", 10), "2025-01-01");
        selector.observe(candidate("z", "2026-04-01", "9", 20), "2025-01-01");
        selector.observe(candidate("y", "2026-06-01", "11", 20), "2025-01-01");
        let selected = selector.select("THB", "2025-01-01").unwrap();
        assert_eq!(
            selected.id, "z",
            "same confirmation: larger collated id wins"
        );
        assert!(selected.used_latest_fallback);
        for quotes in [
            [("2026-05-01", "7"), ("2026-06-01", "11")],
            [("2026-06-01", "11"), ("2026-05-01", "7")],
        ] {
            let mut selector = MoneyRateSelector::new().unwrap();
            for (date, quote) in quotes {
                selector.observe(candidate("same", date, quote, 10), "2025-01-01");
            }
            assert_eq!(
                selector
                    .select("THB", "2025-01-01")
                    .unwrap()
                    .currency_per_usd,
                "11"
            );
        }
    }

    /// `confirmedAt` ordering subtracts JS Numbers, so values past the
    /// safe-integer edge that round to the same Number tie and the
    /// collated id decides.
    #[test]
    fn confirmed_at_ordering_uses_js_number_precision() {
        let mut selector = MoneyRateSelector::new().unwrap();
        selector.observe(
            candidate("a", "2026-05-01", "7", 9_007_199_254_740_993),
            "2026-05-15",
        );
        selector.observe(
            candidate("b", "2026-05-01", "11", 9_007_199_254_740_992),
            "2026-05-15",
        );
        let selected = selector.select("THB", "2026-05-15").unwrap();
        assert_eq!(selected.id, "b");
        assert_eq!(selected.currency_per_usd, "11");
    }

    #[test]
    fn usd_selection_ignores_observed_rate_rows() {
        let mut selector = MoneyRateSelector::new().unwrap();
        selector.observe(candidate("thb-row", "2026-01-01", "35", 10), "2026-07-15");
        let selected = selector.select("USD", "2026-07-15").unwrap();
        assert_eq!(selected.id, "USD");
        assert_eq!(selected.currency_per_usd, "1");
        assert_eq!(selected.effective_date, "2026-07-15");
        assert_eq!(selected.confirmed_at, 0);
        assert!(!selected.used_latest_fallback);
    }

    /// Strict-greater streaming keeps the first row when the collation
    /// compares ids equally, exactly like the stable JS sort, in either
    /// stream order.
    #[test]
    fn canonically_equal_ids_keep_the_first_observed_candidate() {
        let mut selector = MoneyRateSelector::new().unwrap();
        selector.observe(candidate("\u{e9}", "2026-05-01", "7", 10), "2026-05-15");
        selector.observe(candidate("e\u{301}", "2026-05-01", "11", 10), "2026-05-15");
        assert_eq!(
            selector
                .select("THB", "2026-05-15")
                .unwrap()
                .currency_per_usd,
            "7"
        );
        let mut selector = MoneyRateSelector::new().unwrap();
        selector.observe(candidate("e\u{301}", "2026-05-01", "7", 10), "2026-05-15");
        selector.observe(candidate("\u{e9}", "2026-05-01", "11", 10), "2026-05-15");
        assert_eq!(
            selector
                .select("THB", "2026-05-15")
                .unwrap()
                .currency_per_usd,
            "7"
        );
    }
}
