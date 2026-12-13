//! Query port and handler. No SQL lives here; the owner postgres adapter owns
//! the statements and the domain module owns the projection and calculation.

use std::{future::Future, pin::Pin, sync::Arc};

use erpx_platform_shared_server::public::BusinessError;

use crate::adapters::native_lane_37::domain::{
    response, unavailable_meter, valid_month, validate_window, ProjectionFacts,
    SeatHistoryResponse, SeatHistoryRows, SeatSummaryFacts,
};

pub type SeatHistoryFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;
pub type ProjectionFactsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Composition injects the owner reader behind this port. The owner owns the
/// four statements, the ordered bind and the typed row projection.
pub trait SeatHistoryRead: Send + Sync {
    fn rows<'a>(&'a self, end: i64) -> SeatHistoryFuture<'a, SeatHistoryRows>;
}

pub struct ReadRequest {
    pub start: i64,
    pub end: i64,
    pub has_cutoff_dependency: bool,
}

pub fn handler(
    reader: Arc<dyn SeatHistoryRead>,
    request: ReadRequest,
) -> SeatHistoryFuture<'static, SeatHistoryResponse> {
    Box::pin(async move {
        validate_window(request.start, request.end)?;
        let rows = reader.rows(request.end).await?;
        Ok(response(
            &rows,
            request.has_cutoff_dependency,
            request.start,
            request.end,
        ))
    })
}

/// A reader used by unit tests and by fail-closed readiness checks: it returns
/// no rows, so the derived meter is `unavailable` and no SQL is issued.
pub struct EmptySeatHistoryRead;

impl SeatHistoryRead for EmptySeatHistoryRead {
    fn rows<'a>(&'a self, _end: i64) -> SeatHistoryFuture<'a, SeatHistoryRows> {
        Box::pin(async { Ok(SeatHistoryRows::default()) })
    }
}

pub fn unavailable_response() -> SeatHistoryResponse {
    SeatHistoryResponse {
        meter: unavailable_meter(),
        rows: SeatHistoryRows::default().to_json(),
    }
}

/// Wave 2 control-DB port: the owner executes the three byte-identical
/// projection statements and projects typed rows; this layer only validates
/// the month and transports the facts to the retained TypeScript calculation.
pub trait ProjectionFactsRead: Send + Sync {
    fn facts<'a>(&'a self, month: &'a str) -> ProjectionFactsFuture<'a, ProjectionFacts>;
}

pub fn projection_facts_handler(
    reader: Arc<dyn ProjectionFactsRead>,
    month: &str,
) -> ProjectionFactsFuture<'static, ProjectionFacts> {
    if !valid_month(month) {
        return Box::pin(async {
            Err(BusinessError::invalid(
                "LANE37_MONTH_INVALID",
                "Use a bounded billing month.",
            ))
        });
    }
    let month = month.to_owned();
    Box::pin(async move { reader.facts(&month).await })
}

/// A no-op projection reader for the seat-only constructors and tests.
pub struct EmptyProjectionFactsRead;

impl ProjectionFactsRead for EmptyProjectionFactsRead {
    fn facts<'a>(&'a self, _month: &'a str) -> ProjectionFactsFuture<'a, ProjectionFacts> {
        Box::pin(async { Ok(ProjectionFacts::default()) })
    }
}

/// Read-tail r2 control-DB seat-summary port. The owner executes the two
/// retired statements itself (read-execute): the summary reads run on the
/// control pool with no caller transaction, snapshot fence or row lock, and
/// the retained TypeScript derivation revalidates the pair before use.
pub type SeatSummaryFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub trait SeatSummaryRead: Send + Sync {
    fn summary<'a>(
        &'a self,
        holding_id: &'a str,
        month: &'a str,
    ) -> SeatSummaryFuture<'a, SeatSummaryFacts>;
}

pub fn seat_summary_handler(
    reader: Arc<dyn SeatSummaryRead>,
    holding_id: &str,
    month: &str,
) -> SeatSummaryFuture<'static, SeatSummaryFacts> {
    if !valid_month(month) {
        return Box::pin(async {
            Err(BusinessError::invalid(
                "LANE37_MONTH_INVALID",
                "Use a bounded billing month.",
            ))
        });
    }
    let holding_id = holding_id.to_owned();
    let month = month.to_owned();
    Box::pin(async move { reader.summary(&holding_id, &month).await })
}

/// A no-op seat-summary reader for the seat-only constructors and tests.
pub struct EmptySeatSummaryRead;

impl SeatSummaryRead for EmptySeatSummaryRead {
    fn summary<'a>(
        &'a self,
        _holding_id: &'a str,
        _month: &'a str,
    ) -> SeatSummaryFuture<'a, SeatSummaryFacts> {
        Box::pin(async { Ok(SeatSummaryFacts::default()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn empty_reader_yields_unavailable_meter() {
        let value = handler(
            Arc::new(EmptySeatHistoryRead),
            ReadRequest {
                start: 0,
                end: 10,
                has_cutoff_dependency: false,
            },
        )
        .await
        .expect("handler");
        assert_eq!(value.meter, unavailable_meter());
    }

    #[tokio::test]
    async fn projection_facts_validate_the_month() {
        let reader: Arc<dyn ProjectionFactsRead> = Arc::new(EmptyProjectionFactsRead);
        assert_eq!(
            projection_facts_handler(reader.clone(), "2026-11")
                .await
                .expect("facts"),
            ProjectionFacts::default()
        );
        assert_eq!(
            projection_facts_handler(reader, "2026-13")
                .await
                .unwrap_err()
                .code,
            "LANE37_MONTH_INVALID"
        );
    }

    #[tokio::test]
    async fn seat_summary_validates_the_month() {
        let reader: Arc<dyn SeatSummaryRead> = Arc::new(EmptySeatSummaryRead);
        assert_eq!(
            seat_summary_handler(reader.clone(), "holding-1", "2026-11")
                .await
                .expect("summary"),
            SeatSummaryFacts::default()
        );
        assert_eq!(
            seat_summary_handler(reader, "holding-1", "2026-13")
                .await
                .unwrap_err()
                .code,
            "LANE37_MONTH_INVALID"
        );
    }

    #[tokio::test]
    async fn invalid_window_is_a_validation_error() {
        let error = handler(
            Arc::new(EmptySeatHistoryRead),
            ReadRequest {
                start: 10,
                end: 10,
                has_cutoff_dependency: false,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LANE37_WINDOW_INVALID");
    }
}
