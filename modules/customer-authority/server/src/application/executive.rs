//! Application port and use cases for the native executive reads.
//!
//! The caller supplies a source port; this layer owns validation and the
//! page-size invariant. It opens no connection and executes no SQL.
use crate::domain::executive::{
    DuplicateReviewEvidenceRow, DuplicateSearchQuery, ExecutiveMetricQuery,
    IdentityChangeEvidenceRow, IdentitySearchQuery, RawMetricRow, unavailable,
    validate_metric_rows,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{future::Future, pin::Pin};

pub type ExecutiveFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner port for the five executive reads. The concrete PostgreSQL source
/// lives in `adapters`; every call observes the caller-owned unit.
pub trait ExecutiveSource {
    fn metric_rows<'a>(
        &'a mut self,
        query: &'a ExecutiveMetricQuery,
    ) -> ExecutiveFuture<'a, Vec<RawMetricRow>>;
    fn duplicate_search<'a>(
        &'a mut self,
        query: &'a DuplicateSearchQuery,
    ) -> ExecutiveFuture<'a, Vec<DuplicateReviewEvidenceRow>>;
    fn duplicate_read<'a>(
        &'a mut self,
        company_id: &'a str,
        id: &'a str,
    ) -> ExecutiveFuture<'a, Option<DuplicateReviewEvidenceRow>>;
    fn identity_search<'a>(
        &'a mut self,
        query: &'a IdentitySearchQuery,
    ) -> ExecutiveFuture<'a, Vec<IdentityChangeEvidenceRow>>;
    fn identity_read<'a>(
        &'a mut self,
        company_id: &'a str,
        window_from_ms: i64,
        window_to_exclusive_ms: i64,
        id: &'a str,
    ) -> ExecutiveFuture<'a, Option<IdentityChangeEvidenceRow>>;
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "CUSTOMER_AUTHORITY_EXECUTIVE_INVALID",
        "Review the executive evidence request.",
    )
}

fn bounded(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.contains('\0')
}

pub async fn executive_metric_rows<S: ExecutiveSource>(
    source: &mut S,
    query: ExecutiveMetricQuery,
) -> Result<Vec<RawMetricRow>, BusinessError> {
    query.validate()?;
    validate_metric_rows(source.metric_rows(&query).await?)
}

pub async fn executive_duplicate_search<S: ExecutiveSource>(
    source: &mut S,
    query: DuplicateSearchQuery,
) -> Result<Vec<DuplicateReviewEvidenceRow>, BusinessError> {
    query.validate()?;
    let rows = source.duplicate_search(&query).await?;
    if rows.len() as i64 > query.bind_limit() {
        return Err(unavailable());
    }
    Ok(rows)
}

pub async fn executive_duplicate_read<S: ExecutiveSource>(
    source: &mut S,
    company_id: &str,
    id: &str,
) -> Result<Option<DuplicateReviewEvidenceRow>, BusinessError> {
    if !bounded(company_id) || !bounded(id) {
        return Err(invalid());
    }
    source.duplicate_read(company_id, id).await
}

pub async fn executive_identity_search<S: ExecutiveSource>(
    source: &mut S,
    query: IdentitySearchQuery,
) -> Result<Vec<IdentityChangeEvidenceRow>, BusinessError> {
    query.validate()?;
    let rows = source.identity_search(&query).await?;
    if rows.len() as i64 > query.bind_limit() {
        return Err(unavailable());
    }
    Ok(rows)
}

pub async fn executive_identity_read<S: ExecutiveSource>(
    source: &mut S,
    company_id: &str,
    window_from_ms: i64,
    window_to_exclusive_ms: i64,
    id: &str,
) -> Result<Option<IdentityChangeEvidenceRow>, BusinessError> {
    if !bounded(company_id) || !bounded(id) || window_from_ms >= window_to_exclusive_ms {
        return Err(invalid());
    }
    source
        .identity_read(company_id, window_from_ms, window_to_exclusive_ms, id)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::executive::{ExecutiveWindow, METRIC_DUPLICATE_REVIEWS_PENDING};

    #[derive(Default)]
    struct Fake {
        metric: Vec<RawMetricRow>,
        duplicates: Vec<DuplicateReviewEvidenceRow>,
        calls: usize,
    }

    fn dup_row(id: &str) -> DuplicateReviewEvidenceRow {
        DuplicateReviewEvidenceRow {
            id: id.into(),
            left_name: "Left".into(),
            left_code: "L1".into(),
            right_name: "Right".into(),
            right_code: "R1".into(),
            status: "pending".into(),
            created_at: 1,
            updated_at: 2,
            version: 1,
        }
    }

    impl ExecutiveSource for Fake {
        fn metric_rows<'a>(
            &'a mut self,
            _: &'a ExecutiveMetricQuery,
        ) -> ExecutiveFuture<'a, Vec<RawMetricRow>> {
            self.calls += 1;
            let rows = self.metric.clone();
            Box::pin(async move { Ok(rows) })
        }
        fn duplicate_search<'a>(
            &'a mut self,
            _: &'a DuplicateSearchQuery,
        ) -> ExecutiveFuture<'a, Vec<DuplicateReviewEvidenceRow>> {
            self.calls += 1;
            let rows = self.duplicates.clone();
            Box::pin(async move { Ok(rows) })
        }
        fn duplicate_read<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a str,
        ) -> ExecutiveFuture<'a, Option<DuplicateReviewEvidenceRow>> {
            self.calls += 1;
            Box::pin(async move { Ok(self.duplicates.first().cloned()) })
        }
        fn identity_search<'a>(
            &'a mut self,
            _: &'a IdentitySearchQuery,
        ) -> ExecutiveFuture<'a, Vec<IdentityChangeEvidenceRow>> {
            self.calls += 1;
            Box::pin(async move { Ok(vec![]) })
        }
        fn identity_read<'a>(
            &'a mut self,
            _: &'a str,
            _: i64,
            _: i64,
            _: &'a str,
        ) -> ExecutiveFuture<'a, Option<IdentityChangeEvidenceRow>> {
            self.calls += 1;
            Box::pin(async move { Ok(None) })
        }
    }

    fn metric_query() -> ExecutiveMetricQuery {
        ExecutiveMetricQuery {
            company_id: "company-1".into(),
            metric: METRIC_DUPLICATE_REVIEWS_PENDING.into(),
            breakdown: "default".into(),
            window: ExecutiveWindow::new(0, 1).unwrap(),
        }
    }

    #[tokio::test]
    async fn metric_read_validates_before_and_after_the_source() {
        let mut fake = Fake {
            metric: vec![RawMetricRow {
                label: "Pending reviews".into(),
                value: "2".into(),
            }],
            ..Fake::default()
        };
        let rows = executive_metric_rows(&mut fake, metric_query())
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(fake.calls, 1);
        let mut bad = metric_query();
        bad.company_id.clear();
        assert!(executive_metric_rows(&mut fake, bad).await.is_err());
        assert_eq!(fake.calls, 1, "invalid scope must not reach the source");
    }

    #[tokio::test]
    async fn duplicate_search_rejects_rows_beyond_limit_plus_one() {
        let query = DuplicateSearchQuery {
            company_id: "company-1".into(),
            query: None,
            cursor_updated_at: None,
            cursor_id: None,
            limit: 1,
        };
        let mut fake = Fake {
            duplicates: vec![dup_row("a"), dup_row("b")],
            ..Fake::default()
        };
        assert_eq!(
            executive_duplicate_search(&mut fake, query.clone())
                .await
                .unwrap()
                .len(),
            2
        );
        fake.duplicates.push(dup_row("c"));
        assert_eq!(
            executive_duplicate_search(&mut fake, query)
                .await
                .unwrap_err()
                .code,
            unavailable().code
        );
    }

    #[tokio::test]
    async fn point_reads_reject_unbounded_scope_before_the_source() {
        let mut fake = Fake::default();
        assert!(
            executive_duplicate_read(&mut fake, "", "row-1")
                .await
                .is_err()
        );
        assert!(
            executive_identity_read(&mut fake, "company-1", 5, 5, "row-1")
                .await
                .is_err()
        );
        assert_eq!(fake.calls, 0);
    }
}
