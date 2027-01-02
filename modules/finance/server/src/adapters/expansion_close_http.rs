//! Native axum ingress for the Finance expansion-close pending source-task read.
//!
//! This is a company-keyed system read (no browser WorkContext): composition
//! resolves the Company scope and supplies the serializable owner unit through
//! `ExpansionCloseHttpBackend`. The route carries no SQL and no caller-supplied
//! predicate; the authoritative `EXPANSION_CLOSE_SQL` lives in the owner crate.

use crate::public::period_close::{ExpansionClosePendingRow, expansion_close_pending};
use erpx_platform_runtime_server::public::http_support::{
    HeaderValue, IntoResponse, Json, Path, Query, Response, Router, State, StatusCode, get, header,
    json,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use std::{future::Future, pin::Pin, sync::Arc};

/// Bounded read future; composition owns the exchange/connection lifetime.
pub type ExpansionClosePendingFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<ExpansionClosePendingRow>, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExpansionClosePendingQuery {
    pub start: String,
    pub end: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExpansionClosePendingResponse {
    pub data: Vec<ExpansionClosePendingRow>,
}

/// Composition-owned Company scope and owner-unit adapter. The router never
/// mints a Company and never accepts caller SQL.
pub trait ExpansionCloseHttpBackend: Send + Sync {
    fn pending<'a>(
        &'a self,
        company_id: &'a str,
        start: &'a str,
        end: &'a str,
    ) -> ExpansionClosePendingFuture<'a>;
}

/// Convenience backend for composition: run the exported owner read on the
/// supplied connection. The connection is composition's owned unit.
pub async fn read_expansion_close_pending(
    c: &mut sqlx::PgConnection,
    company_id: &str,
    start: &str,
    end: &str,
) -> Result<Vec<ExpansionClosePendingRow>, BusinessError> {
    expansion_close_pending(c, company_id, start, end)
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => BusinessError::new(
                FailureKind::Unavailable,
                "FINANCE_EXPANSION_CLOSE_UNAVAILABLE",
                "The expansion-close read is unavailable.",
            ),
        })
}

struct ExpansionCloseHttpState {
    backend: Arc<dyn ExpansionCloseHttpBackend>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "EXPANSION_CLOSE_PENDING_INVALID",
        "Use a bounded Company and close period boundary.",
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

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '?' | '#' | '\\'))
}

fn valid_boundary(value: &str) -> bool {
    // Mirrors the retained TS client regex /^\d{4}-\d{2}-\d{2}$/ exactly:
    // dashes only at positions 4 and 7, ASCII digits everywhere else.
    value.chars().count() == 10
        && value.bytes().enumerate().all(|(index, byte)| {
            if index == 4 || index == 7 {
                byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        })
}

async fn pending(
    State(state): State<Arc<ExpansionCloseHttpState>>,
    Path(company_id): Path<String>,
    Query(query): Query<ExpansionClosePendingQuery>,
) -> Response {
    let result = async {
        if !valid_identifier(&company_id)
            || !valid_boundary(&query.start)
            || !valid_boundary(&query.end)
            || query.start > query.end
        {
            return Err(invalid());
        }
        let rows = state
            .backend
            .pending(&company_id, &query.start, &query.end)
            .await?;
        Ok(ExpansionClosePendingResponse { data: rows })
    }
    .await;
    match result {
        Ok(body) => {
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
        Err(error) => error_response(error),
    }
}

/// Owner-local router; composition mounts it on the private native API.
pub fn expansion_close_router(backend: Arc<dyn ExpansionCloseHttpBackend>) -> Router {
    Router::new()
        .route(
            "/api/v1/companies/{company_id}/finance/expansion-close/pending",
            get(pending),
        )
        .with_state(Arc::new(ExpansionCloseHttpState { backend }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::to_bytes;
    use std::sync::Mutex;

    struct Fake {
        seen: Mutex<Vec<(String, String, String)>>,
        rows: Vec<ExpansionClosePendingRow>,
        error: Option<BusinessError>,
    }

    impl Fake {
        fn ok(rows: Vec<ExpansionClosePendingRow>) -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                rows,
                error: None,
            }
        }

        fn failing(error: BusinessError) -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                rows: Vec::new(),
                error: Some(error),
            }
        }
    }

    impl ExpansionCloseHttpBackend for Fake {
        fn pending<'a>(
            &'a self,
            company_id: &'a str,
            start: &'a str,
            end: &'a str,
        ) -> ExpansionClosePendingFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push((
                    company_id.to_owned(),
                    start.to_owned(),
                    end.to_owned(),
                ));
                if let Some(error) = self.error.clone() {
                    return Err(error);
                }
                Ok(self.rows.clone())
            })
        }
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn state(fake: Arc<Fake>) -> Arc<ExpansionCloseHttpState> {
        Arc::new(ExpansionCloseHttpState {
            backend: fake as Arc<dyn ExpansionCloseHttpBackend>,
        })
    }

    fn query(start: &str, end: &str) -> Query<ExpansionClosePendingQuery> {
        Query(ExpansionClosePendingQuery {
            start: start.to_owned(),
            end: end.to_owned(),
        })
    }

    fn call(
        state: Arc<ExpansionCloseHttpState>,
        company_id: &str,
        start: &str,
        end: &str,
    ) -> Response {
        block_on(pending(
            State(state),
            Path(company_id.to_owned()),
            query(start, end),
        ))
    }

    fn body_of(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = block_on(to_bytes(response.into_body(), 64 * 1024)).unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn assert_success_headers(response: &Response) {
        assert_eq!(response.headers()["content-type"], "application/json");
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert_eq!(response.headers()["referrer-policy"], "no-referrer");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    }

    const INVALID_BODY: &str = r#"{"error":{"code":"EXPANSION_CLOSE_PENDING_INVALID","message":"Use a bounded Company and close period boundary."}}"#;

    fn assert_invalid(response: Response) {
        assert_eq!(response.headers()["content-type"], "application/json");
        let (status, body) = body_of(response);
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body, INVALID_BODY);
    }

    #[test]
    fn expansion_close_success_exact_bytes_headers_and_forwarding() {
        let fake = Arc::new(Fake::ok(vec![
            ExpansionClosePendingRow {
                kind: "journal_pending".into(),
                id: "task-001".into(),
            },
            ExpansionClosePendingRow {
                kind: "vat_review".into(),
                id: "task-002".into(),
            },
        ]));
        let response = call(state(fake.clone()), "acme-co", "2026-01-01", "2026-01-31");
        assert_success_headers(&response);
        let (status, body) = body_of(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":[{"kind":"journal_pending","id":"task-001"},{"kind":"vat_review","id":"task-002"}]}"#
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [(
                "acme-co".to_owned(),
                "2026-01-01".to_owned(),
                "2026-01-31".to_owned()
            )]
        );

        let empty = Arc::new(Fake::ok(Vec::new()));
        let response = call(state(empty), "acme-co", "2026-01-01", "2026-01-01");
        assert_success_headers(&response);
        let (status, body) = body_of(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, r#"{"data":[]}"#);
    }

    #[test]
    fn expansion_close_rejects_invalid_company_and_boundaries() {
        let fake = Arc::new(Fake::ok(Vec::new()));
        let mounted = state(fake.clone());
        for company_id in [
            "".to_owned(),
            "acme/co".to_owned(),
            "acme?co".to_owned(),
            "acme#co".to_owned(),
            "acme\\co".to_owned(),
            "acme\u{1}co".to_owned(),
            "x".repeat(201),
        ] {
            assert_invalid(call(
                mounted.clone(),
                &company_id,
                "2026-01-01",
                "2026-01-31",
            ));
        }
        for (start, end) in [
            ("2026-01-31", "2026-01-01"),
            ("2026/01/01", "2026-01-31"),
            ("2026-1-01", "2026-01-31"),
            ("2026-01-1", "2026-01-31"),
            ("abcd-01-01", "2026-01-31"),
            ("2026-01-01x", "2026-01-31"),
            ("", "2026-01-31"),
            ("2026-01-01", ""),
            ("----------", "----------"),
            ("202--1-01", "2026-01-31"),
            ("2026-01--1", "2026-02-01"),
        ] {
            assert_invalid(call(mounted.clone(), "acme-co", start, end));
        }
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn expansion_close_boundary_matches_ts_regex() {
        // Retained native-expansion-close.ts: /^\d{4}-\d{2}-\d{2}$/ only;
        // no calendar-day validation on either side.
        for valid in ["2026-01-15", "0000-00-00", "2026-99-99"] {
            assert!(valid_boundary(valid), "{valid}");
        }
        for invalid in [
            "----------",
            "202--1-15",
            "2026-1-15",
            "2026-01-5",
            "20261-0115",
            "2026/01/15",
            " 2026-01-15",
            "2026-01-15 ",
            "202a-01-15",
            "2026-01-1a",
            "",
            "2026-01-150",
        ] {
            assert!(!valid_boundary(invalid), "{invalid}");
        }
    }

    #[test]
    fn expansion_close_identifier_matches_ts_limits() {
        for valid in ["acme-co", "a:b.c_d-e"] {
            assert!(valid_identifier(valid), "{valid}");
        }
        assert!(valid_identifier(&"x".repeat(200)));
        for invalid in [
            "".to_owned(),
            "x".repeat(201),
            "a/b".to_owned(),
            "a?b".to_owned(),
            "a#b".to_owned(),
            "a\\b".to_owned(),
            "a\u{0}b".to_owned(),
            "a\u{1f}b".to_owned(),
            "a\tb".to_owned(),
        ] {
            assert!(!valid_identifier(&invalid), "{invalid:?}");
        }
    }

    #[test]
    fn expansion_close_backend_errors_map_exact_status_and_body() {
        let missing = Arc::new(Fake::failing(BusinessError::new(
            FailureKind::NotFound,
            "FINANCE_EXPANSION_COMPANY_NOT_FOUND",
            "Company is unavailable.",
        )));
        let response = call(state(missing), "acme-co", "2026-01-01", "2026-01-31");
        assert_eq!(response.headers()["content-type"], "application/json");
        let (status, body) = body_of(response);
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            body,
            r#"{"error":{"code":"FINANCE_EXPANSION_COMPANY_NOT_FOUND","message":"Company is unavailable."}}"#
        );

        let unavailable = Arc::new(Fake::failing(BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_EXPANSION_CLOSE_UNAVAILABLE",
            "The expansion-close read is unavailable.",
        )));
        let response = call(state(unavailable), "acme-co", "2026-01-01", "2026-01-31");
        let (status, body) = body_of(response);
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body,
            r#"{"error":{"code":"FINANCE_EXPANSION_CLOSE_UNAVAILABLE","message":"The expansion-close read is unavailable."}}"#
        );
    }

    #[test]
    fn expansion_close_status_maps_failure_kinds() {
        assert_eq!(
            status(FailureKind::InvalidInput),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            status(FailureKind::Unauthenticated),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(status(FailureKind::Forbidden), StatusCode::FORBIDDEN);
        assert_eq!(status(FailureKind::NotFound), StatusCode::NOT_FOUND);
        assert_eq!(status(FailureKind::Conflict), StatusCode::CONFLICT);
        assert_eq!(
            status(FailureKind::Unavailable),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[test]
    fn expansion_close_query_and_row_serialization_exact() {
        let parsed: ExpansionClosePendingQuery =
            serde_json::from_str(r#"{"start":"2026-01-01","end":"2026-01-31"}"#).unwrap();
        assert_eq!(parsed.start, "2026-01-01");
        assert_eq!(parsed.end, "2026-01-31");
        assert!(
            serde_json::from_str::<ExpansionClosePendingQuery>(
                r#"{"start":"2026-01-01","end":"2026-01-31","extra":1}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<ExpansionClosePendingQuery>(r#"{"start":"2026-01-01"}"#)
                .is_err()
        );
        let body = ExpansionClosePendingResponse {
            data: vec![ExpansionClosePendingRow {
                kind: "k".into(),
                id: "i".into(),
            }],
        };
        assert_eq!(
            serde_json::to_string(&body).unwrap(),
            r#"{"data":[{"kind":"k","id":"i"}]}"#
        );
        assert_eq!(
            invalid(),
            BusinessError::invalid(
                "EXPANSION_CLOSE_PENDING_INVALID",
                "Use a bounded Company and close period boundary."
            )
        );
    }
}
