//! Native PMS property cutover facts (pure).
//!
//! The retained TypeScript import flow gates preview, approve and apply on
//! `checkCutover(snapshot, definition)` (`application/import.ts:247-254`):
//! the property version must equal the definition's expected version, the
//! property's open business date must equal the cutover date, and Finance
//! must have approved the hotel's THB accounts. The same snapshot also
//! supplies `branchId` (command scope) and `config.chartId` (opening-journal
//! verification) to those commands. Native import writes read none of these
//! facts today; this module is the pure projection and the exact gate.
//!
//! Source facts are one `pms_properties` row (the row already read by the
//! room-board owner read: `version`, `business_date`, `state`, `branch_id`,
//! `config_json`) plus the `config_json` keys `currency`, `minorUnit`,
//! `chartId`, `approvedBy` and the five opening-verification control
//! accounts under
//! `accounts` (`domain/pms-model.ts` `Property`/`Config`). No SQL, no
//! locking and no cross-owner value lives here.
use crate::domain::import_simulate::PricingConfig;
use crate::domain::room_board::PmsPropertyRow;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

/// The five `config.accounts` control accounts the retained opening
/// verification reads (`receivable`, `advance`, `deposit`, `prepaidTax`,
/// `tax` — `domain/pms-model.ts` `Config.accounts`). Each is `None` when
/// the key is absent, not a string or empty, matching the falsy treatment
/// the retained flow gives an unconfigured account.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CutoverAccounts {
    pub receivable: Option<String>,
    pub advance: Option<String>,
    pub deposit: Option<String>,
    pub prepaid_tax: Option<String>,
    pub tax: Option<String>,
}

/// The cutover facts one property row contributes to an import command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CutoverFacts {
    pub property_version: i64,
    pub business_date: String,
    pub state: String,
    /// `config.currency`; `None` when the key is absent, not a string or empty.
    pub currency: Option<String>,
    /// `config.minorUnit` (the money-capture `currencyScale`): the retained
    /// `defaultConfig` value 2 when the key is absent (every property
    /// `newProperty` creates carries it, so absence is a legacy or
    /// hand-edited row). A present key must be an integer in the Finance
    /// scale bound 0..=12, or the projection fails closed like malformed
    /// pricing; see [`project_cutover_facts`].
    pub currency_scale: i64,
    /// `config.chartId`; `None` when absent, not a string or empty.
    pub chart_id: Option<String>,
    /// `config.accounts` control accounts; see [`CutoverAccounts`].
    pub accounts: CutoverAccounts,
    /// `config.approvedBy`; `None` when absent, null, not a string or empty
    /// (the retained flow treats every falsy value as unapproved).
    pub approved_by: Option<String>,
    pub branch_id: String,
    /// The property row's display name (`pms_properties.name`), stamped into
    /// every opening document snapshot (`snapshot.property.name`).
    pub name: String,
    /// `config.revision` cloned verbatim (`snapshot.property.config.revision`,
    /// the document snapshot's `accountingRevision`); `None` when absent or
    /// null, in which case the snapshot omits the key as `JSON.stringify`
    /// omits an `undefined` value.
    pub revision: Option<Value>,
    /// Nightly tax/service pricing (`config.taxBps`/`serviceBps`/
    /// `taxInclusive`) the import simulation prices reservations with;
    /// absent keys take the retained `defaultConfig` zeroes.
    pub pricing: PricingConfig,
    /// Published booking-settings facts (`config.booking` plus the
    /// `timezone`/`checkIn` it prices against); `None` when the property
    /// carries no `config.booking`, which is exactly the retained
    /// no-policy quote path. The `published` flag is deliberately not
    /// projected: the retained `roomPolicy` keys on the presence of
    /// `config.booking` alone (`pms-booking-domain.ts:201-202`).
    pub booking: Option<BookingSettingsFacts>,
}

/// The `config.booking` cancellation defaults one quote's room policy
/// prices from (`pms-booking-domain.ts:53-60,201-205`), with the property
/// `timezone`/`checkIn` the deadline derivation reads alongside them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookingSettingsFacts {
    pub timezone: String,
    pub check_in: String,
    pub cancellation_days: i64,
    pub cancellation_time: String,
}

impl BookingSettingsFacts {
    /// The borrowed simulate-side view of these facts.
    pub fn simulate_facts(&self) -> crate::domain::import_simulate::BookingPolicyFacts<'_> {
        crate::domain::import_simulate::BookingPolicyFacts {
            timezone: &self.timezone,
            check_in: &self.check_in,
            cancellation_days: self.cancellation_days,
            cancellation_time: &self.cancellation_time,
        }
    }
}

impl CutoverFacts {
    /// The money-capture facts this property contributes
    /// (`domain::money_capture::MoneyCaptureFacts`: business date plus
    /// `config.currency` / `config.minorUnit`), for the composition bind
    /// sequence that plans a capture over these facts. `None` when the
    /// property carries no currency; after [`check_cutover`] passes the
    /// currency is the gate's THB, so the builder resolves.
    pub fn money_capture_facts(&self) -> Option<crate::domain::money_capture::MoneyCaptureFacts> {
        self.currency
            .as_ref()
            .map(|currency| crate::domain::money_capture::MoneyCaptureFacts {
                business_date: self.business_date.clone(),
                currency: currency.clone(),
                currency_scale: Some(self.currency_scale),
            })
    }
}

pub fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PMS_CUTOVER_FACTS_REQUEST_INVALID",
        "Use one bounded property cutover read.",
    )
}

pub fn read_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_CUTOVER_FACTS_READ_INVALID",
        "The property cutover facts could not be read.",
    )
}

pub fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PMS_NOT_FOUND",
        "Hotel not found in this workspace.",
    )
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

/// The retained route bounds `propertyId` (max 160) and the Company selector
/// is composition-supplied; both are checked as bounded tokens here and are
/// never trusted as authority.
pub fn validate(company_id: &str, property_id: &str) -> Result<(), BusinessError> {
    let bounded = |value: &str, max: usize| {
        !value.is_empty()
            && value.len() <= max
            && value.chars().count() <= max
            && !value.chars().any(char::is_control)
    };
    if !bounded(company_id, 200) || !bounded(property_id, 160) {
        return Err(request_invalid());
    }
    Ok(())
}

/// The retained `bookingSettingsSchema` time shape
/// (`^([01]\d|2[0-3]):[0-5]\d$`, `pms-booking-domain.ts:60`).
fn valid_hh_mm(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 5
        && bytes[2] == b':'
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[3].is_ascii_digit()
        && bytes[4].is_ascii_digit()
        && (bytes[0] - b'0') * 10 + (bytes[1] - b'0') <= 23
        && (bytes[3] - b'0') * 10 + (bytes[4] - b'0') <= 59
}

/// Project `config.booking`. Absent or null is the retained no-policy
/// path; a present booking must carry the schema-valid cancellation
/// defaults and the property timezone/check-in it prices against, or the
/// read fails closed like malformed pricing (the retained snapshot would
/// otherwise abort the simulation on an unparseable deadline).
fn booking_facts(config: &Value) -> Result<Option<BookingSettingsFacts>, BusinessError> {
    match config.get("booking") {
        None | Some(Value::Null) => Ok(None),
        Some(booking) => {
            let booking = booking.as_object().ok_or_else(read_invalid)?;
            let cancellation_days = booking
                .get("cancellationDays")
                .and_then(Value::as_i64)
                .filter(|days| (0..=365).contains(days))
                .ok_or_else(read_invalid)?;
            let cancellation_time = booking
                .get("cancellationTime")
                .and_then(Value::as_str)
                .filter(|time| valid_hh_mm(time))
                .ok_or_else(read_invalid)?;
            let check_in = config
                .get("checkIn")
                .and_then(Value::as_str)
                .filter(|time| valid_hh_mm(time))
                .ok_or_else(read_invalid)?;
            Ok(Some(BookingSettingsFacts {
                timezone: config_text(config, "timezone").ok_or_else(read_invalid)?,
                check_in: check_in.to_owned(),
                cancellation_days,
                cancellation_time: cancellation_time.to_owned(),
            }))
        }
    }
}

fn config_text(config: &Value, key: &str) -> Option<String> {
    config
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Project one already-read `pms_properties` row into cutover facts. A row
/// owned by another Company reads as absent (`Ok(None)`), exactly as the
/// retained snapshot read conceals foreign properties; malformed
/// `config_json` fails closed instead of guessing an approval state.
pub fn project_cutover_facts(
    row: &PmsPropertyRow,
    company_id: &str,
) -> Result<Option<CutoverFacts>, BusinessError> {
    if row.company_id != company_id {
        return Ok(None);
    }
    let config: Value = serde_json::from_str(&row.config_json).map_err(|_| read_invalid())?;
    let account = |key: &str| {
        config
            .get("accounts")
            .and_then(|accounts| accounts.get(key))
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    // Same fail-closed bounds the reservation tax read applies: absent keys
    // are the `defaultConfig` zeroes, present-but-invalid pricing fails.
    let bps = |key: &str| -> Result<i64, BusinessError> {
        match config.get(key) {
            None => Ok(0),
            Some(Value::Number(value)) => value
                .as_i64()
                .filter(|amount| (0..=10_000).contains(amount))
                .ok_or_else(read_invalid),
            Some(_) => Err(read_invalid()),
        }
    };
    let tax_inclusive = match config.get("taxInclusive") {
        None => false,
        Some(Value::Bool(value)) => *value,
        Some(_) => return Err(read_invalid()),
    };
    // Same fail-closed bound as pricing: an absent `minorUnit` is the
    // retained `defaultConfig` 2, a present value must be an integer in
    // the Finance scale bound (`currencyScaleSchema` 0..=12) or the read
    // fails. The retained capture passes the value through verbatim and
    // Finance rejects a mismatch against the currency's configured scale;
    // projecting it here changes only where a structurally invalid scale
    // fails, not what a valid one quotes.
    let currency_scale = match config.get("minorUnit") {
        None => 2,
        Some(Value::Number(value)) => value
            .as_i64()
            .filter(|scale| (0..=12).contains(scale))
            .ok_or_else(read_invalid)?,
        Some(_) => return Err(read_invalid()),
    };
    Ok(Some(CutoverFacts {
        property_version: row.version,
        business_date: row.business_date.clone(),
        state: row.state.clone(),
        currency: config_text(&config, "currency"),
        currency_scale,
        chart_id: config_text(&config, "chartId"),
        accounts: CutoverAccounts {
            receivable: account("receivable"),
            advance: account("advance"),
            deposit: account("deposit"),
            prepaid_tax: account("prepaidTax"),
            tax: account("tax"),
        },
        approved_by: config_text(&config, "approvedBy"),
        branch_id: row.branch_id.clone(),
        name: row.name.clone(),
        revision: config
            .get("revision")
            .filter(|value| !value.is_null())
            .cloned(),
        pricing: PricingConfig {
            tax_bps: bps("taxBps")?,
            service_bps: bps("serviceBps")?,
            tax_inclusive,
        },
        booking: booking_facts(&config)?,
    }))
}

/// The retained `checkCutover` gate, in its original order and with its
/// original codes and messages: stale version first, then the open business
/// date, then the approved THB accounting configuration.
pub fn check_cutover(
    facts: &CutoverFacts,
    expected_version: i64,
    cutover_date: &str,
) -> Result<(), BusinessError> {
    if facts.property_version != expected_version {
        return Err(conflict(
            "PMS_IMPORT_STALE",
            "Hotel records changed. Preview a fresh batch.",
        ));
    }
    if facts.business_date != cutover_date || facts.state != "open" {
        return Err(conflict(
            "PMS_IMPORT_CUTOVER",
            "Use the hotel's open business date as the cutover date.",
        ));
    }
    if facts.currency.as_deref() != Some("THB") || facts.approved_by.is_none() {
        return Err(conflict(
            "PMS_IMPORT_ACCOUNTING",
            "Finance must approve the hotel's THB accounts before importing.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(company_id: &str, config: Value) -> PmsPropertyRow {
        PmsPropertyRow {
            id: "property-1".into(),
            company_id: company_id.into(),
            branch_id: "north".into(),
            name: "Riverside".into(),
            business_date: "2026-11-01".into(),
            state: "open".into(),
            config_json: config.to_string(),
            version: 3,
        }
    }

    fn config() -> Value {
        json!({
            "country": "TH",
            "currency": "THB", "minorUnit": 2, "chartId": "chart-1", "approvedBy": "reviewer", "revision": 7,
            "accounts": {
                "receivable": "acct-receivable", "advance": "acct-advance",
                "deposit": "acct-deposit", "prepaidTax": "acct-prepaid-tax",
                "tax": "acct-tax", "cash": "acct-cash"
            }
        })
    }

    fn facts() -> CutoverFacts {
        project_cutover_facts(&row("company", config()), "company")
            .unwrap()
            .unwrap()
    }

    #[test]
    fn projection_extracts_every_cutover_fact() {
        let facts = facts();
        assert_eq!(
            facts,
            CutoverFacts {
                property_version: 3,
                business_date: "2026-11-01".into(),
                state: "open".into(),
                currency: Some("THB".into()),
                currency_scale: 2,
                chart_id: Some("chart-1".into()),
                accounts: CutoverAccounts {
                    receivable: Some("acct-receivable".into()),
                    advance: Some("acct-advance".into()),
                    deposit: Some("acct-deposit".into()),
                    prepaid_tax: Some("acct-prepaid-tax".into()),
                    tax: Some("acct-tax".into()),
                },
                approved_by: Some("reviewer".into()),
                branch_id: "north".into(),
                name: "Riverside".into(),
                revision: Some(json!(7)),
                // The test config carries no pricing keys: defaults.
                pricing: PricingConfig::default(),
                // ...and no `config.booking`: the no-policy quote path.
                booking: None,
            }
        );
    }

    #[test]
    fn foreign_company_and_missing_config_keys_fail_closed() {
        assert!(
            project_cutover_facts(&row("other", config()), "company")
                .unwrap()
                .is_none()
        );
        let bare = project_cutover_facts(
            &row(
                "company",
                json!({"currency": "", "chartId": null, "approvedBy": null}),
            ),
            "company",
        )
        .unwrap()
        .unwrap();
        assert_eq!(bare.currency, None);
        // No `minorUnit` key: the retained `defaultConfig` scale.
        assert_eq!(bare.currency_scale, 2);
        assert_eq!(bare.chart_id, None);
        assert_eq!(bare.approved_by, None);
        assert_eq!(bare.revision, None, "absent revision stays absent");
        // No `accounts` object projects as five absent control accounts.
        assert_eq!(bare.accounts, CutoverAccounts::default());
        // Empty-string account ids are absent, like every other config text.
        let empty_accounts = project_cutover_facts(
            &row(
                "company",
                json!({"accounts": {"receivable": "", "advance": 7, "tax": null}}),
            ),
            "company",
        )
        .unwrap()
        .unwrap();
        assert_eq!(empty_accounts.accounts, CutoverAccounts::default());
        let mut bad = row("company", config());
        bad.config_json = "{not json".into();
        assert_eq!(
            project_cutover_facts(&bad, "company").unwrap_err().code,
            "PMS_CUTOVER_FACTS_READ_INVALID"
        );
        // Present-but-invalid pricing fails closed like malformed config.
        for pricing in [
            json!({"taxBps": "700"}),
            json!({"serviceBps": 10_001}),
            json!({"taxInclusive": "yes"}),
        ] {
            let mut value = config();
            value
                .as_object_mut()
                .unwrap()
                .extend(pricing.as_object().unwrap().clone());
            assert_eq!(
                project_cutover_facts(&row("company", value), "company")
                    .unwrap_err()
                    .code,
                "PMS_CUTOVER_FACTS_READ_INVALID"
            );
        }
        // Valid pricing keys project onto the simulation pricing config.
        let mut value = config();
        let object = value.as_object_mut().unwrap();
        object.insert("taxBps".into(), json!(700));
        object.insert("serviceBps".into(), json!(1_000));
        object.insert("taxInclusive".into(), json!(true));
        assert_eq!(
            project_cutover_facts(&row("company", value), "company")
                .unwrap()
                .unwrap()
                .pricing,
            PricingConfig {
                tax_bps: 700,
                service_bps: 1_000,
                tax_inclusive: true,
            }
        );
    }

    #[test]
    fn currency_scale_defaults_projects_and_rejects_invalid() {
        // A present integer in the Finance scale bound projects verbatim,
        // including a non-pilot scale: Finance, not this projection,
        // rejects a scale that mismatches the currency's configured scale
        // (the retained pass-through), so only structurally invalid
        // values fail closed here.
        let mut value = config();
        value["minorUnit"] = json!(0);
        assert_eq!(
            project_cutover_facts(&row("company", value), "company")
                .unwrap()
                .unwrap()
                .currency_scale,
            0
        );
        // Absent is the retained `defaultConfig` 2 (covered on the bare
        // config above); present-but-invalid fails closed like pricing:
        // string, float, null, bool and out-of-bound integers.
        for scale in [
            json!("2"),
            json!(2.0),
            json!(2.5),
            json!(null),
            json!(true),
            json!(-1),
            json!(13),
        ] {
            let mut bad = config();
            bad["minorUnit"] = scale.clone();
            assert_eq!(
                project_cutover_facts(&row("company", bad), "company")
                    .unwrap_err()
                    .code,
                "PMS_CUTOVER_FACTS_READ_INVALID",
                "minorUnit {scale} must fail closed"
            );
        }
        // The money-capture builder threads business date, currency and
        // scale; without a currency it does not resolve.
        let projected = facts();
        assert_eq!(
            projected.money_capture_facts(),
            Some(crate::domain::money_capture::MoneyCaptureFacts {
                business_date: "2026-11-01".into(),
                currency: "THB".into(),
                currency_scale: Some(2),
            })
        );
        let mut no_currency = projected;
        no_currency.currency = None;
        assert_eq!(no_currency.money_capture_facts(), None);
    }

    #[test]
    fn booking_settings_project_and_invalid_booking_fails_closed() {
        let mut value = config();
        let object = value.as_object_mut().unwrap();
        object.insert("timezone".into(), json!("Asia/Bangkok"));
        object.insert("checkIn".into(), json!("14:00"));
        object.insert(
            "booking".into(),
            json!({"published": true, "cancellationDays": 2, "cancellationTime": "12:00"}),
        );
        let facts = project_cutover_facts(&row("company", value.clone()), "company")
            .unwrap()
            .unwrap();
        assert_eq!(
            facts.booking,
            Some(BookingSettingsFacts {
                timezone: "Asia/Bangkok".into(),
                check_in: "14:00".into(),
                cancellation_days: 2,
                cancellation_time: "12:00".into(),
            })
        );
        // `published` is not part of the quote path: an unpublished
        // booking projects identically (retained `roomPolicy` parity).
        let mut unpublished = value.clone();
        unpublished["booking"]["published"] = json!(false);
        assert_eq!(
            project_cutover_facts(&row("company", unpublished), "company")
                .unwrap()
                .unwrap()
                .booking,
            facts.booking
        );
        // Absent and null booking both read as the no-policy path.
        let mut no_booking = value.clone();
        no_booking.as_object_mut().unwrap().remove("booking");
        assert_eq!(
            project_cutover_facts(&row("company", no_booking), "company")
                .unwrap()
                .unwrap()
                .booking,
            None
        );
        let mut null_booking = value.clone();
        null_booking["booking"] = Value::Null;
        assert_eq!(
            project_cutover_facts(&row("company", null_booking), "company")
                .unwrap()
                .unwrap()
                .booking,
            None
        );
        // Present-but-invalid booking config fails closed, like pricing.
        let invalid: Vec<Value> = vec![
            json!("published"),
            json!({"cancellationTime": "12:00"}),
            json!({"cancellationDays": 366, "cancellationTime": "12:00"}),
            json!({"cancellationDays": -1, "cancellationTime": "12:00"}),
            json!({"cancellationDays": "2", "cancellationTime": "12:00"}),
            json!({"cancellationDays": 2}),
            json!({"cancellationDays": 2, "cancellationTime": "25:00"}),
            json!({"cancellationDays": 2, "cancellationTime": "9:00"}),
        ];
        for booking in invalid {
            let mut bad = value.clone();
            bad["booking"] = booking.clone();
            assert_eq!(
                project_cutover_facts(&row("company", bad), "company")
                    .unwrap_err()
                    .code,
                "PMS_CUTOVER_FACTS_READ_INVALID",
                "booking {booking} must fail closed"
            );
        }
        // The timezone/check-in the deadline prices against must exist too.
        for key in ["timezone", "checkIn"] {
            let mut bad = value.clone();
            bad.as_object_mut().unwrap().remove(key);
            assert_eq!(
                project_cutover_facts(&row("company", bad), "company")
                    .unwrap_err()
                    .code,
                "PMS_CUTOVER_FACTS_READ_INVALID"
            );
        }
    }

    #[test]
    fn check_cutover_mirrors_retained_order_codes_and_pass() {
        assert!(check_cutover(&facts(), 3, "2026-11-01").is_ok());
        // Stale version wins over every later failure, as in the oracle.
        let mut stale = facts();
        stale.state = "closing".into();
        stale.currency = None;
        assert_eq!(
            check_cutover(&stale, 2, "2026-11-01").unwrap_err().code,
            "PMS_IMPORT_STALE"
        );
        // Business date and open state share the cutover failure.
        assert_eq!(
            check_cutover(&facts(), 3, "2026-11-02").unwrap_err().code,
            "PMS_IMPORT_CUTOVER"
        );
        let mut closed = facts();
        closed.state = "closing".into();
        assert_eq!(
            check_cutover(&closed, 3, "2026-11-01").unwrap_err().code,
            "PMS_IMPORT_CUTOVER"
        );
        // THB + an approver are both required; chartId is not part of the gate.
        let mut unapproved = facts();
        unapproved.approved_by = None;
        assert_eq!(
            check_cutover(&unapproved, 3, "2026-11-01")
                .unwrap_err()
                .code,
            "PMS_IMPORT_ACCOUNTING"
        );
        let mut wrong_currency = facts();
        wrong_currency.currency = Some("USD".into());
        assert_eq!(
            check_cutover(&wrong_currency, 3, "2026-11-01")
                .unwrap_err()
                .code,
            "PMS_IMPORT_ACCOUNTING"
        );
        let mut no_chart = facts();
        no_chart.chart_id = None;
        assert!(check_cutover(&no_chart, 3, "2026-11-01").is_ok());
    }
}
