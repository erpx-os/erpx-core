//! Pure domain for the Finance POS-startup prerequisites read.
//!
//! Mirrors the retained TS owner `adapters/pos-startup-prerequisites.ts`
//! (`posStartupPrerequisites`) and its view type
//! `domain/pos-startup-prerequisites.ts`
//! (`PosStartupPrerequisitesView = SupplyPostingPrerequisitesView &
//! {unsupportedExistingMapping}`): the `available`/`can*` verdicts, the
//! active-row projections and the `unavailable` shape live here. Session,
//! Company scope, queued authority, purchased-access reads, locks, the
//! cross-owner posting state and the `contextKey` SHA-256 image stay with
//! composition behind the facts in [`PosStartupPrerequisitesFacts`]; this
//! module never opens a pool.
//!
//! Field list is the exact contract of the POS domain view
//! `modules/pos/server/src/domain/startup.rs::PrerequisitesView`:
//! composition maps every field of [`PosStartupPrerequisitesView`] (and
//! every chart/account/period/rate row field) onto that view.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Purpose capabilities for the POS family (TS `capabilities`).
pub const POS_STARTUP_CAPABILITIES: [&str; 3] =
    ["pos.sales", "inventory.stock-core", "finance.pos-posting"];

pub const POS_STARTUP_PREREQ_UNAVAILABLE_CODE: &str =
    "FINANCE_POS_STARTUP_PREREQUISITES_UNAVAILABLE";

pub fn data_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        POS_STARTUP_PREREQ_UNAVAILABLE_CODE,
        "The Finance POS startup prerequisites are unavailable.",
    )
}

/// Retained `unavailableReason` values (TS view type).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PosStartupUnavailable {
    AuthorityRequired,
    PurchaseRequired,
    HistoryRequiresReview,
}

impl PosStartupUnavailable {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AuthorityRequired => "authority-required",
            Self::PurchaseRequired => "purchase-required",
            Self::HistoryRequiresReview => "history-requires-review",
        }
    }
}

/// One Finance chart reference row (`finance_rd_commerce_posting_charts`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChartRef {
    pub id: String,
    pub name: String,
    pub base_currency: String,
    pub status: String,
}

/// One Finance account reference row (`finance_rd_commerce_posting_accounts`).
/// `currency` stays optional: the retained projection keeps only rows
/// whose currency is a string (TS `typeof row.currency === 'string'`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccountRef {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: Option<String>,
    pub control_kind: String,
    pub status: String,
}

/// One Finance posting period (`finance_rd_posting_prereq_periods`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeriodRef {
    pub id: String,
    pub name: String,
    /// SQL date text; the retained projection keeps the first 10 chars.
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: i64,
}

/// One confirmed Company FX rate (`finance_rd_posting_prereq_fx_rates`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RateRef {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    /// Decimal text as cast by SQL (`currency_per_usd::text`).
    pub currency_per_usd: String,
    pub confirmed_at: i64,
}

/// Composition facts for the POS startup view after authority, purchased
/// reads, locks and the `contextKey` image. `purchase_history` /
/// `purchase_new_work` are the conjunction over
/// [`POS_STARTUP_CAPABILITIES`]; `can_write` / `can_approve` are the
/// current (re-resolved) actor permissions; `configured` / `history` /
/// `unsupported_existing_mapping` are the reduced cross-owner posting
/// state (TS `postingState`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosStartupPrerequisitesFacts {
    pub company_id: String,
    pub authority_ready: bool,
    pub purchase_history: bool,
    pub purchase_new_work: bool,
    pub can_write: bool,
    pub can_approve: bool,
    pub configured: bool,
    pub history: bool,
    pub unsupported_existing_mapping: bool,
    pub context_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosStartupChartView {
    pub id: String,
    pub name: String,
    pub base_currency: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosStartupAccountView {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub control_kind: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosStartupPeriodView {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosStartupRateView {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
}

/// `PosStartupPrerequisitesView` (Finance owner read). The field list is
/// exactly POS `PrerequisitesView`'s, so composition maps field by field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosStartupPrerequisitesView {
    pub company_id: String,
    pub available: bool,
    pub configured: Option<bool>,
    pub context_key: Option<String>,
    pub can_create_chart: bool,
    pub can_create_account: bool,
    pub can_create_period: bool,
    pub can_confirm_rate: bool,
    pub unsupported_existing_mapping: bool,
    pub charts: Vec<PosStartupChartView>,
    pub accounts: Vec<PosStartupAccountView>,
    pub periods: Vec<PosStartupPeriodView>,
    pub rates: Vec<PosStartupRateView>,
    pub unavailable_reason: Option<PosStartupUnavailable>,
}

impl PosStartupPrerequisitesView {
    /// The retained `unavailable(companyId, reason)` shape.
    pub fn unavailable(company_id: String, reason: PosStartupUnavailable) -> Self {
        Self {
            company_id,
            available: false,
            configured: None,
            context_key: None,
            can_create_chart: false,
            can_create_account: false,
            can_create_period: false,
            can_confirm_rate: false,
            unsupported_existing_mapping: false,
            charts: Vec::new(),
            accounts: Vec::new(),
            periods: Vec::new(),
            rates: Vec::new(),
            unavailable_reason: Some(reason),
        }
    }

    /// Retained JSON shape (camelCase), byte-for-byte the TS view.
    pub fn value(&self) -> serde_json::Value {
        serde_json::json!({
            "companyId": self.company_id,
            "available": self.available,
            "configured": self.configured,
            "contextKey": self.context_key,
            "canCreateChart": self.can_create_chart,
            "canCreateAccount": self.can_create_account,
            "canCreatePeriod": self.can_create_period,
            "canConfirmRate": self.can_confirm_rate,
            "unsupportedExistingMapping": self.unsupported_existing_mapping,
            "charts": self.charts.iter().map(|row| serde_json::json!({
                "id": row.id, "name": row.name, "baseCurrency": row.base_currency,
            })).collect::<Vec<_>>(),
            "accounts": self.accounts.iter().map(|row| serde_json::json!({
                "id": row.id, "chartId": row.chart_id, "code": row.code, "name": row.name,
                "category": row.category, "currency": row.currency, "controlKind": row.control_kind,
            })).collect::<Vec<_>>(),
            "periods": self.periods.iter().map(|row| serde_json::json!({
                "id": row.id, "name": row.name, "startDate": row.start_date,
                "endDate": row.end_date, "state": row.state, "version": row.version,
            })).collect::<Vec<_>>(),
            "rates": self.rates.iter().map(|row| serde_json::json!({
                "id": row.id, "currency": row.currency, "effectiveDate": row.effective_date,
                "currencyPerUsd": row.currency_per_usd, "confirmedAt": row.confirmed_at,
            })).collect::<Vec<_>>(),
            "unavailableReason": self.unavailable_reason.map(|reason| reason.as_str()),
        })
    }
}

fn date10(value: &str) -> Result<String, BusinessError> {
    if value.chars().count() < 10 {
        return Err(data_unavailable());
    }
    Ok(value[..10].to_owned())
}

/// TS trim: only a decimal containing `.` loses trailing zeros and a bare dot.
fn currency_per_usd(raw: &str) -> String {
    if raw.contains('.') {
        let trimmed = raw.trim_end_matches('0');
        trimmed.strip_suffix('.').unwrap_or(trimmed).to_owned()
    } else {
        raw.to_owned()
    }
}

fn chart_views(rows: &[ChartRef]) -> Vec<PosStartupChartView> {
    rows.iter()
        .filter(|row| row.status == "active")
        .map(|row| PosStartupChartView {
            id: row.id.clone(),
            name: row.name.clone(),
            base_currency: row.base_currency.clone(),
        })
        .collect()
}

fn account_views(rows: &[AccountRef]) -> Vec<PosStartupAccountView> {
    rows.iter()
        .filter(|row| row.status == "active" && row.currency.is_some())
        .map(|row| PosStartupAccountView {
            id: row.id.clone(),
            chart_id: row.chart_id.clone(),
            code: row.code.clone(),
            name: row.name.clone(),
            category: row.category.clone(),
            currency: row.currency.clone().unwrap_or_default(),
            control_kind: row.control_kind.clone(),
        })
        .collect()
}

fn period_views(rows: &[PeriodRef]) -> Result<Vec<PosStartupPeriodView>, BusinessError> {
    rows.iter()
        .map(|row| {
            Ok(PosStartupPeriodView {
                id: row.id.clone(),
                name: row.name.clone(),
                start_date: date10(&row.start_date)?,
                end_date: date10(&row.end_date)?,
                state: row.state.clone(),
                version: row.version,
            })
        })
        .collect()
}

fn rate_views(rows: &[RateRef]) -> Result<Vec<PosStartupRateView>, BusinessError> {
    rows.iter()
        .map(|row| {
            Ok(PosStartupRateView {
                id: row.id.clone(),
                currency: row.currency.clone(),
                effective_date: date10(&row.effective_date)?,
                currency_per_usd: currency_per_usd(&row.currency_per_usd),
                confirmed_at: row.confirmed_at,
            })
        })
        .collect()
}

/// Exact retained POS startup prerequisites view (TS
/// `posStartupPrerequisites` return). Unavailable authority/purchase
/// keeps `configured`/`contextKey` null and every list empty (TS
/// `unavailable`). Note `canCreateAccount` differs from the supply
/// family: it needs no initial state, only no unsupported mapping.
pub fn pos_startup_prerequisites_view(
    facts: &PosStartupPrerequisitesFacts,
    charts: &[ChartRef],
    accounts: &[AccountRef],
    periods: &[PeriodRef],
    rates: &[RateRef],
) -> Result<PosStartupPrerequisitesView, BusinessError> {
    if !facts.authority_ready {
        return Ok(PosStartupPrerequisitesView::unavailable(
            facts.company_id.clone(),
            PosStartupUnavailable::AuthorityRequired,
        ));
    }
    if !facts.purchase_history {
        return Ok(PosStartupPrerequisitesView::unavailable(
            facts.company_id.clone(),
            PosStartupUnavailable::PurchaseRequired,
        ));
    }
    let initial = !facts.configured && !facts.history;
    let active = facts.purchase_new_work;
    Ok(PosStartupPrerequisitesView {
        company_id: facts.company_id.clone(),
        available: true,
        configured: Some(facts.configured),
        context_key: Some(facts.context_key.clone()),
        can_create_chart: active && facts.can_write && initial,
        can_create_account: active && facts.can_write && !facts.unsupported_existing_mapping,
        can_create_period: active && facts.can_write,
        can_confirm_rate: active && facts.can_approve,
        unsupported_existing_mapping: facts.unsupported_existing_mapping,
        charts: chart_views(charts),
        accounts: account_views(accounts),
        periods: period_views(periods)?,
        rates: rate_views(rates)?,
        unavailable_reason: if !facts.configured && facts.history {
            Some(PosStartupUnavailable::HistoryRequiresReview)
        } else {
            None
        },
    })
}

pub fn valid_context_key(value: &str) -> bool {
    value.chars().count() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> PosStartupPrerequisitesFacts {
        PosStartupPrerequisitesFacts {
            company_id: "company-1".to_owned(),
            authority_ready: true,
            purchase_history: true,
            purchase_new_work: true,
            can_write: true,
            can_approve: true,
            configured: false,
            history: false,
            unsupported_existing_mapping: false,
            context_key: "a".repeat(64),
        }
    }

    fn charts() -> Vec<ChartRef> {
        vec![
            ChartRef {
                id: "chart-1".to_owned(),
                name: "Main".to_owned(),
                base_currency: "THB".to_owned(),
                status: "active".to_owned(),
            },
            ChartRef {
                id: "chart-2".to_owned(),
                name: "Old".to_owned(),
                base_currency: "USD".to_owned(),
                status: "closed".to_owned(),
            },
        ]
    }

    fn accounts() -> Vec<AccountRef> {
        vec![
            AccountRef {
                id: "acc-1".to_owned(),
                chart_id: "chart-1".to_owned(),
                code: "1000".to_owned(),
                name: "Cash".to_owned(),
                category: "asset".to_owned(),
                currency: Some("THB".to_owned()),
                control_kind: "bank".to_owned(),
                status: "active".to_owned(),
            },
            AccountRef {
                id: "acc-2".to_owned(),
                chart_id: "chart-1".to_owned(),
                code: "2000".to_owned(),
                name: "NoCurrency".to_owned(),
                category: "liability".to_owned(),
                currency: None,
                control_kind: "none".to_owned(),
                status: "active".to_owned(),
            },
            AccountRef {
                id: "acc-3".to_owned(),
                chart_id: "chart-1".to_owned(),
                code: "3000".to_owned(),
                name: "Closed".to_owned(),
                category: "equity".to_owned(),
                currency: Some("THB".to_owned()),
                control_kind: "none".to_owned(),
                status: "closed".to_owned(),
            },
        ]
    }

    fn periods() -> Vec<PeriodRef> {
        vec![PeriodRef {
            id: "per-1".to_owned(),
            name: "2026-01".to_owned(),
            start_date: "2026-01-01T00:00:00.000Z".to_owned(),
            end_date: "2026-01-31".to_owned(),
            state: "open".to_owned(),
            version: 2,
        }]
    }

    fn rates() -> Vec<RateRef> {
        vec![
            RateRef {
                id: "rate-1".to_owned(),
                currency: "EUR".to_owned(),
                effective_date: "2026-01-02".to_owned(),
                currency_per_usd: "1.0800".to_owned(),
                confirmed_at: 7,
            },
            RateRef {
                id: "rate-2".to_owned(),
                currency: "JPY".to_owned(),
                effective_date: "2026-01-03".to_owned(),
                currency_per_usd: "150".to_owned(),
                confirmed_at: 8,
            },
        ]
    }

    #[test]
    fn capabilities_match_ts() {
        assert_eq!(
            POS_STARTUP_CAPABILITIES,
            ["pos.sales", "inventory.stock-core", "finance.pos-posting"]
        );
    }

    #[test]
    fn unavailable_authority_shape() {
        let mut f = facts();
        f.authority_ready = false;
        let view = pos_startup_prerequisites_view(&f, &charts(), &accounts(), &periods(), &rates())
            .unwrap();
        assert_eq!(
            view,
            PosStartupPrerequisitesView::unavailable(
                "company-1".to_owned(),
                PosStartupUnavailable::AuthorityRequired
            )
        );
        let value = view.value();
        assert_eq!(value["companyId"], "company-1");
        assert_eq!(value["available"], false);
        assert_eq!(value["configured"], serde_json::Value::Null);
        assert_eq!(value["contextKey"], serde_json::Value::Null);
        assert_eq!(value["canCreateChart"], false);
        assert_eq!(value["canCreateAccount"], false);
        assert_eq!(value["canCreatePeriod"], false);
        assert_eq!(value["canConfirmRate"], false);
        assert_eq!(value["unsupportedExistingMapping"], false);
        assert_eq!(value["charts"], serde_json::json!([]));
        assert_eq!(value["accounts"], serde_json::json!([]));
        assert_eq!(value["periods"], serde_json::json!([]));
        assert_eq!(value["rates"], serde_json::json!([]));
        assert_eq!(value["unavailableReason"], "authority-required");
    }

    #[test]
    fn unavailable_purchase_shape() {
        let mut f = facts();
        f.purchase_history = false;
        let view = pos_startup_prerequisites_view(&f, &charts(), &accounts(), &periods(), &rates())
            .unwrap();
        assert_eq!(view.available, false);
        assert_eq!(
            view.unavailable_reason,
            Some(PosStartupUnavailable::PurchaseRequired)
        );
        assert_eq!(view.value()["unavailableReason"], "purchase-required");
        assert!(view.charts.is_empty() && view.accounts.is_empty());
    }

    #[test]
    fn unavailable_constructor_each_reason() {
        for (reason, text) in [
            (
                PosStartupUnavailable::AuthorityRequired,
                "authority-required",
            ),
            (PosStartupUnavailable::PurchaseRequired, "purchase-required"),
            (
                PosStartupUnavailable::HistoryRequiresReview,
                "history-requires-review",
            ),
        ] {
            let view = PosStartupPrerequisitesView::unavailable("company-9".into(), reason);
            assert_eq!(view.value()["unavailableReason"], text);
            assert_eq!(view.value()["companyId"], "company-9");
            assert_eq!(view.value()["available"], false);
        }
    }

    #[test]
    fn available_view_projects_and_filters() {
        let view =
            pos_startup_prerequisites_view(&facts(), &charts(), &accounts(), &periods(), &rates())
                .unwrap();
        assert_eq!(view.available, true);
        assert_eq!(view.configured, Some(false));
        assert_eq!(view.context_key, Some("a".repeat(64)));
        assert!(view.can_create_chart && view.can_create_period && view.can_confirm_rate);
        // POS: canCreateAccount needs no initial state.
        assert!(view.can_create_account);
        assert_eq!(view.unavailable_reason, None);
        let value = view.value();
        assert_eq!(value["charts"].as_array().unwrap().len(), 1);
        assert_eq!(value["charts"][0]["baseCurrency"], "THB");
        assert_eq!(value["accounts"].as_array().unwrap().len(), 1);
        assert_eq!(value["accounts"][0]["chartId"], "chart-1");
        assert_eq!(value["accounts"][0]["controlKind"], "bank");
        assert_eq!(value["periods"][0]["startDate"], "2026-01-01");
        assert_eq!(value["periods"][0]["endDate"], "2026-01-31");
        assert_eq!(value["periods"][0]["version"], 2);
        assert_eq!(value["rates"][0]["currencyPerUsd"], "1.08");
        assert_eq!(value["rates"][0]["effectiveDate"], "2026-01-02");
        assert_eq!(value["rates"][0]["confirmedAt"], 7);
        assert_eq!(value["rates"][1]["currencyPerUsd"], "150");
    }

    #[test]
    fn history_blocks_chart_but_not_account_unless_unsupported() {
        let mut f = facts();
        f.history = true;
        let view = pos_startup_prerequisites_view(&f, &charts(), &[], &[], &[]).unwrap();
        assert!(!view.can_create_chart);
        assert!(view.can_create_account);
        assert_eq!(
            view.unavailable_reason,
            Some(PosStartupUnavailable::HistoryRequiresReview)
        );
        assert_eq!(view.value()["unavailableReason"], "history-requires-review");
        assert_eq!(view.configured, Some(false));

        f.unsupported_existing_mapping = true;
        let view = pos_startup_prerequisites_view(&f, &charts(), &[], &[], &[]).unwrap();
        assert!(!view.can_create_account);
        assert_eq!(view.value()["unsupportedExistingMapping"], true);
    }

    #[test]
    fn inactive_purchase_new_work_blocks_all_can() {
        let mut f = facts();
        f.purchase_new_work = false;
        let view = pos_startup_prerequisites_view(&f, &charts(), &[], &[], &[]).unwrap();
        assert!(!view.can_create_chart && !view.can_create_account);
        assert!(!view.can_create_period && !view.can_confirm_rate);
        assert!(view.available);
    }

    #[test]
    fn short_date_is_unavailable() {
        let mut p = periods();
        p[0].start_date = "2026-01".to_owned();
        assert!(pos_startup_prerequisites_view(&facts(), &[], &[], &p, &[]).is_err());
    }

    #[test]
    fn rate_trim_matches_ts() {
        assert_eq!(currency_per_usd("1.0800"), "1.08");
        assert_eq!(currency_per_usd("2.000"), "2");
        assert_eq!(currency_per_usd("150"), "150");
        assert_eq!(currency_per_usd("0.500"), "0.5");
    }
}
