//! Native axum ingress for the Company Money rate-list and currency-scale reads.
//!
//! Company-keyed system reads (no browser WorkContext). Composition resolves
//! the Company scope and supplies the serializable owner unit through
//! `CompanyMoneyHttpBackend`. The routes carry no SQL and no caller-supplied
//! predicate; the authoritative SQL lives in the owner crate.

use crate::domain::company_money::ManualRate;
use crate::public::company_money::{company_currency_scale, company_fx_rates};
use erpx_platform_runtime_server::public::http_support::{
    HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode, get,
    header, json,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use std::{future::Future, pin::Pin, sync::Arc};

pub type CompanyMoneyRatesFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<ManualRate>, BusinessError>> + Send + 'a>>;
pub type CompanyMoneyScaleFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<i64>, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompanyMoneyScaleQuery {
    pub currency: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct CompanyMoneyRatesResponse {
    pub data: Vec<ManualRate>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CompanyMoneyScaleResponse {
    pub data: Option<i64>,
}

/// Composition-owned Company scope and owner-unit adapter. The router never
/// mints a Company and never accepts caller SQL.
pub trait CompanyMoneyHttpBackend: Send + Sync {
    fn rates<'a>(&'a self, company_id: &'a str) -> CompanyMoneyRatesFuture<'a>;
    fn scale<'a>(&'a self, company_id: &'a str, currency: &'a str) -> CompanyMoneyScaleFuture<'a>;
}

fn to_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "COMPANY_MONEY_READ_UNAVAILABLE",
            "The Company Money read is unavailable.",
        ),
    }
}

/// Convenience backends for composition: run the exported owner reads on the
/// supplied connection, which is composition's owned unit.
pub async fn read_company_fx_rates(
    c: &mut sqlx::PgConnection,
    company_id: &str,
) -> Result<Vec<ManualRate>, BusinessError> {
    company_fx_rates(c, company_id).await.map_err(to_business)
}

pub async fn read_company_currency_scale(
    c: &mut sqlx::PgConnection,
    company_id: &str,
    currency: &str,
) -> Result<Option<i64>, BusinessError> {
    company_currency_scale(c, company_id, currency)
        .await
        .map_err(to_business)
}

struct CompanyMoneyHttpState {
    backend: Arc<dyn CompanyMoneyHttpBackend>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "COMPANY_MONEY_READ_INVALID",
        "Use a bounded Company and ISO 4217 currency.",
    )
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    let code = error.code;
    let message = error.message;
    (
        status(error.kind),
        Json(json!({"error":{"code":code,"message":message}})),
    )
        .into_response()
}

fn bounded(body: impl Serialize) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

// Mirrors the retained TS `validIdentifier`: JS string length (UTF-16 code
// units) between 1 and 200, and no C0 control or `/ ? # \` characters.
fn valid_identifier(value: &str) -> bool {
    let length = value.encode_utf16().count();
    (1..=200).contains(&length)
        && !value
            .chars()
            .any(|c| c as u32 <= 0x1f || matches!(c, '/' | '?' | '#' | '\\'))
}

fn valid_currency(value: &str) -> bool {
    value.chars().count() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn percent_decode(value: &str) -> Result<String, BusinessError> {
    fn hex(byte: u8) -> Result<u8, BusinessError> {
        match byte {
            b'0'..=b'9' => Ok(byte - b'0'),
            b'a'..=b'f' => Ok(byte - b'a' + 10),
            b'A'..=b'F' => Ok(byte - b'A' + 10),
            _ => Err(invalid()),
        }
    }
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let high = bytes.get(index + 1).ok_or_else(invalid)?;
                let low = bytes.get(index + 2).ok_or_else(invalid)?;
                decoded.push(hex(*high)? * 16 + hex(*low)?);
                index += 3;
            }
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).map_err(|_| invalid())
}

/// Exactly one `currency` selector, as the retained TS scale client sends.
/// Axum's `Query` rejection would answer missing, duplicate or unknown
/// selectors with a framework 400 instead of this router's pinned 422.
fn parse_scale_query(raw: Option<&str>) -> Result<String, BusinessError> {
    let raw = raw.filter(|value| !value.is_empty()).ok_or_else(invalid)?;
    let mut currency = None;
    for pair in raw.split('&') {
        let (key, value) = pair.split_once('=').ok_or_else(invalid)?;
        if percent_decode(key)? != "currency" || currency.is_some() {
            return Err(invalid());
        }
        currency = Some(percent_decode(value)?);
    }
    currency.ok_or_else(invalid)
}

async fn rates(
    State(state): State<Arc<CompanyMoneyHttpState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        if !valid_identifier(&company_id) || !matches!(request.uri().query(), None | Some("")) {
            return Err(invalid());
        }
        let rows = state.backend.rates(&company_id).await?;
        Ok(CompanyMoneyRatesResponse { data: rows })
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn scale(
    State(state): State<Arc<CompanyMoneyHttpState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        if !valid_identifier(&company_id) {
            return Err(invalid());
        }
        let currency = parse_scale_query(request.uri().query())?;
        if !valid_currency(&currency) {
            return Err(invalid());
        }
        let scale = state.backend.scale(&company_id, &currency).await?;
        Ok(CompanyMoneyScaleResponse { data: scale })
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

/// Owner-local router; composition mounts it on the private native API.
pub fn company_money_read_router(backend: Arc<dyn CompanyMoneyHttpBackend>) -> Router {
    Router::new()
        .route(
            "/api/v1/companies/{company_id}/finance/company-money/rates",
            get(rates),
        )
        .route(
            "/api/v1/companies/{company_id}/finance/company-money/scale",
            get(scale),
        )
        .with_state(Arc::new(CompanyMoneyHttpState { backend }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{HeaderMap, body::Body, to_bytes};

    struct FakeBackend {
        rates: Vec<ManualRate>,
        scale: Option<i64>,
        error: Option<(FailureKind, &'static str, &'static str)>,
    }

    impl CompanyMoneyHttpBackend for FakeBackend {
        fn rates<'a>(&'a self, _company_id: &'a str) -> CompanyMoneyRatesFuture<'a> {
            Box::pin(async move {
                match self.error {
                    Some((kind, code, message)) => Err(BusinessError::new(kind, code, message)),
                    None => Ok(self.rates.clone()),
                }
            })
        }

        fn scale<'a>(
            &'a self,
            _company_id: &'a str,
            _currency: &'a str,
        ) -> CompanyMoneyScaleFuture<'a> {
            Box::pin(async move {
                match self.error {
                    Some((kind, code, message)) => Err(BusinessError::new(kind, code, message)),
                    None => Ok(self.scale),
                }
            })
        }
    }

    fn state(backend: FakeBackend) -> State<Arc<CompanyMoneyHttpState>> {
        State(Arc::new(CompanyMoneyHttpState {
            backend: Arc::new(backend),
        }))
    }

    fn request(uri: &str) -> Request {
        Request::builder().uri(uri).body(Body::empty()).unwrap()
    }

    async fn body_text(response: Response) -> (StatusCode, HeaderMap, String) {
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    const INVALID_BODY: &str = r#"{"error":{"code":"COMPANY_MONEY_READ_INVALID","message":"Use a bounded Company and ISO 4217 currency."}}"#;

    fn sample_rate() -> ManualRate {
        ManualRate {
            id: "rate-1".to_owned(),
            currency: "THB".to_owned(),
            effective_date: "2026-01-05".to_owned(),
            currency_per_usd: "32.5".to_owned(),
            confirmed_at: 1736,
        }
    }

    #[tokio::test]
    async fn company_money_rates_pins_exact_body_status_and_headers() {
        let (status, headers, body) = body_text(
            rates(
                state(FakeBackend {
                    rates: vec![sample_rate()],
                    scale: None,
                    error: None,
                }),
                Path("co-1".to_owned()),
                request("/api/v1/companies/co-1/finance/company-money/rates"),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":[{"id":"rate-1","currency":"THB","effectiveDate":"2026-01-05","currencyPerUsd":"32.5","confirmedAt":1736}]}"#
        );
        assert_eq!(headers[header::CONTENT_TYPE], "application/json");
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    }

    #[tokio::test]
    async fn company_money_rates_empty_body_and_invalid_inputs_pin_422() {
        let empty = FakeBackend {
            rates: Vec::new(),
            scale: None,
            error: None,
        };
        let (status, _headers, body) = body_text(
            rates(
                state(empty),
                Path("co-1".to_owned()),
                request("/api/v1/companies/co-1/finance/company-money/rates"),
            )
            .await,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, r#"{"data":[]}"#));

        for (company_id, uri) in [
            (
                "co-1",
                "/api/v1/companies/co-1/finance/company-money/rates?bogus=1",
            ),
            (
                "co/1",
                "/api/v1/companies/co%2F1/finance/company-money/rates",
            ),
            (
                "co\u{1}",
                "/api/v1/companies/co-1/finance/company-money/rates",
            ),
        ] {
            let (status, _headers, body) = body_text(
                rates(
                    state(FakeBackend {
                        rates: vec![sample_rate()],
                        scale: None,
                        error: None,
                    }),
                    Path(company_id.to_owned()),
                    request(uri),
                )
                .await,
            )
            .await;
            assert_eq!(
                status,
                StatusCode::UNPROCESSABLE_ENTITY,
                "{company_id} {uri}"
            );
            assert_eq!(body, INVALID_BODY);
        }
    }

    #[tokio::test]
    async fn company_money_scale_pins_exact_bodies_for_value_and_none() {
        for (scale_value, want_body) in [(Some(2), r#"{"data":2}"#), (None, r#"{"data":null}"#)] {
            let (status, headers, body) = body_text(
                scale(
                    state(FakeBackend {
                        rates: Vec::new(),
                        scale: scale_value,
                        error: None,
                    }),
                    Path("co-1".to_owned()),
                    request("/api/v1/companies/co-1/finance/company-money/scale?currency=USD"),
                )
                .await,
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body, want_body);
            assert_eq!(headers[header::CONTENT_TYPE], "application/json");
            assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
            assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
            assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        }
    }

    #[tokio::test]
    async fn company_money_scale_rejects_bad_selectors_with_pinned_422() {
        let base = "/api/v1/companies/co-1/finance/company-money/scale";
        for uri in [
            base.to_owned(),
            format!("{base}?"),
            format!("{base}?currency=USD&currency=THB"),
            format!("{base}?bogus=1"),
            format!("{base}?company=co-1&currency=USD"),
            format!("{base}?Currency=USD"),
            format!("{base}?currency"),
            format!("{base}?currency="),
            format!("{base}?currency=%ZZ"),
            format!("{base}?currency=%FF"),
            format!("{base}?currency=usd"),
            format!("{base}?currency=USDD"),
            format!("{base}?currency=US1"),
        ] {
            let (status, _headers, body) = body_text(
                scale(
                    state(FakeBackend {
                        rates: Vec::new(),
                        scale: Some(2),
                        error: None,
                    }),
                    Path("co-1".to_owned()),
                    request(&uri),
                )
                .await,
            )
            .await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{uri}");
            assert_eq!(body, INVALID_BODY, "{uri}");
        }
        // Percent-encoded selector values decode as the former Query did.
        let (status, _headers, body) = body_text(
            scale(
                state(FakeBackend {
                    rates: Vec::new(),
                    scale: Some(2),
                    error: None,
                }),
                Path("co-1".to_owned()),
                request(&format!("{base}?currency=%55SD")),
            )
            .await,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, r#"{"data":2}"#));
    }

    #[tokio::test]
    async fn company_money_backend_errors_pin_status_and_exact_body() {
        let unavailable = (
            FailureKind::Unavailable,
            "COMPANY_MONEY_READ_UNAVAILABLE",
            "The Company Money read is unavailable.",
        );
        let (status, _headers, body) = body_text(
            rates(
                state(FakeBackend {
                    rates: Vec::new(),
                    scale: None,
                    error: Some(unavailable),
                }),
                Path("co-1".to_owned()),
                request("/api/v1/companies/co-1/finance/company-money/rates"),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body,
            r#"{"error":{"code":"COMPANY_MONEY_READ_UNAVAILABLE","message":"The Company Money read is unavailable."}}"#
        );

        let (status, _headers, body) = body_text(
            scale(
                state(FakeBackend {
                    rates: Vec::new(),
                    scale: None,
                    error: Some((
                        FailureKind::InvalidInput,
                        "BACKEND_INVALID",
                        "Backend invalid.",
                    )),
                }),
                Path("co-1".to_owned()),
                request("/api/v1/companies/co-1/finance/company-money/scale?currency=USD"),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body,
            r#"{"error":{"code":"BACKEND_INVALID","message":"Backend invalid."}}"#
        );
    }

    #[test]
    fn company_money_identifier_and_currency_match_ts_bounds() {
        assert!(!valid_identifier(""));
        assert!(valid_identifier(&"a".repeat(200)));
        assert!(!valid_identifier(&"a".repeat(201)));
        // JS length counts UTF-16 units: 150 two-byte chars and 100 astral
        // chars (2 units each) both sit exactly at the bound.
        assert!(valid_identifier(&"\u{e9}".repeat(150)));
        assert!(valid_identifier(&"\u{10000}".repeat(100)));
        assert!(!valid_identifier(&"\u{10000}".repeat(101)));
        for rejected in ["a/b", "a?b", "a#b", "a\\b", "a\u{1f}b", "a\u{0}b"] {
            assert!(!valid_identifier(rejected), "{rejected:?}");
        }
        // DEL is outside the TS C0 range, so the retained check admits it.
        assert!(valid_identifier("a\u{7f}b"));

        assert!(valid_currency("USD"));
        for rejected in ["", "US", "USDD", "usd", "US1", "U D"] {
            assert!(!valid_currency(rejected), "{rejected}");
        }
    }

    #[test]
    fn company_money_scale_query_struct_keeps_deny_unknown_fields() {
        let query: CompanyMoneyScaleQuery = serde_json::from_str(r#"{"currency":"USD"}"#).unwrap();
        assert_eq!(query.currency, "USD");
        assert!(
            serde_json::from_str::<CompanyMoneyScaleQuery>(r#"{"currency":"USD","bogus":1}"#)
                .is_err()
        );
    }
}
