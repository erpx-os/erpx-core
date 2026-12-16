//! Brand executive-metric application: the query port and the SQL-free
//! handler. Composition injects the pool-backed reader behind
//! `BrandMetricRead`; the handler owns validation, projection and the exact
//! retired response shape. No SQL and no HTTP live here.

use crate::adapters::native_brand_metric::domain::{
    project, validate, BrandMetricRequest, MetricRow,
};
use erpx_platform_runtime_server::public::http_support::serde_json::{json, Value};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{future::Future, pin::Pin};

pub type BrandMetricFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner query port. The Brand crate owns the statement, the Company scope
/// and the projection; the router only transports bounded request facts.
pub trait BrandMetricRead: Send + Sync {
    fn metric_rows<'a>(
        &'a self,
        request: &'a BrandMetricRequest,
    ) -> BrandMetricFuture<'a, Vec<MetricRow>>;
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BRAND_METRIC_UNAVAILABLE",
        "The native Brand metric service is unavailable.",
    )
}

/// Validate, read and render one metric response as
/// `{"rows":[{"label":…,"value":…}]}` — the rows the retired TypeScript
/// consumer received as `RawMetricRow[]` from `executeNativeAll`.
pub async fn read_brand_metric(
    reader: &dyn BrandMetricRead,
    request: BrandMetricRequest,
) -> Result<Value, BusinessError> {
    validate(&request)?;
    let rows = reader.metric_rows(&request).await.map_err(|error| {
        if error.kind == FailureKind::InvalidInput {
            error
        } else {
            unavailable()
        }
    })?;
    let rows = project(rows)?;
    let rows = rows
        .into_iter()
        .map(|row| json!({"label": row.label, "value": row.value}))
        .collect::<Vec<Value>>();
    Ok(json!({"rows": rows}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_brand_metric::domain::MetricKind;
    use std::sync::{Arc, Mutex};

    struct Fake {
        seen: Arc<Mutex<Vec<BrandMetricRequest>>>,
        rows: Vec<MetricRow>,
    }

    impl BrandMetricRead for Fake {
        fn metric_rows<'a>(
            &'a self,
            request: &'a BrandMetricRequest,
        ) -> BrandMetricFuture<'a, Vec<MetricRow>> {
            self.seen.lock().unwrap().push(request.clone());
            let rows = self.rows.clone();
            Box::pin(async move { Ok(rows) })
        }
    }

    fn request() -> BrandMetricRequest {
        BrandMetricRequest {
            kind: MetricKind::UpdatesMonth,
            company_id: "co-1".into(),
            branch_id: None,
            from: Some(1),
            to_exclusive: Some(2),
        }
    }

    #[tokio::test]
    async fn handler_renders_the_exact_metric_row_shape() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let reader = Fake {
            seen: seen.clone(),
            rows: vec![
                MetricRow { label: "2026-01".into(), value: "3".into() },
                MetricRow { label: "2026-02".into(), value: "0".into() },
            ],
        };
        let value = read_brand_metric(&reader, request()).await.unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![request()]);
        assert_eq!(
            value,
            json!({"rows":[{"label":"2026-01","value":"3"},{"label":"2026-02","value":"0"}]})
        );
    }

    #[tokio::test]
    async fn handler_fails_closed_before_reading_an_invalid_request() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let reader = Fake { seen: seen.clone(), rows: vec![] };
        let mut bad = request();
        bad.from = None;
        assert_eq!(
            read_brand_metric(&reader, bad).await.unwrap_err().code,
            "BRAND_METRIC_REQUEST_INVALID"
        );
        assert!(seen.lock().unwrap().is_empty());
    }
}
