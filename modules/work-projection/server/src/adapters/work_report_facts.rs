//! Owner projection fact providers for the native Work reports read.
//!
//! Completes the projection half of the retained TS `WorkReportUnit`
//! ports (`counts`, `money`, `estimates`, `stageCounts`, `page`,
//! `allRows`) on the Rust side: the HTTP projection shape converts to
//! the owner PostgreSQL read shape, and one projection read renders the
//! exact backend-trait return shapes. Candidate, access, flow, people,
//! node, decision, event and saved-route facts stay with their owning
//! crates and remain composition-supplied; this module opens no
//! transaction and grants no authority.
use crate::adapters::work_report_read::{
    WorkReportCounts as ReadCounts, WorkReportCurrencyTotal, WorkReportMode, WorkReportProjection,
    WorkReportStageCount, read_work_report_projection,
};
use crate::adapters::work_reports_http::{WorkReportsCounts, WorkReportsProjection};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::PgConnection;

/// The projection ports' aggregate return shape, mirroring the retained
/// unit methods `counts`/`money`/`estimates`/`stageCounts`/`page`/`allRows`.
#[derive(Clone, Debug, PartialEq)]
pub struct ReportFacts {
    pub counts: Option<WorkReportsCounts>,
    pub money: Vec<(String, i64)>,
    pub estimates: Vec<(String, i64)>,
    pub stage_counts: Vec<Value>,
    pub rows: Vec<Value>,
    pub all_rows: Vec<Value>,
}

fn input() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Use the current Work report route.")
}

/// Parses the retained report mode (`period`/`open`/`drafts`).
pub fn report_mode(mode: &str) -> Result<WorkReportMode, BusinessError> {
    match mode {
        "period" => Ok(WorkReportMode::Period),
        "open" => Ok(WorkReportMode::Open),
        "drafts" => Ok(WorkReportMode::Drafts),
        _ => Err(input()),
    }
}

/// Converts the HTTP projection into the owner read projection.
pub fn projection_of<'a>(
    projection: &'a WorkReportsProjection,
) -> Result<WorkReportProjection<'a>, BusinessError> {
    Ok(WorkReportProjection {
        mode: report_mode(&projection.mode)?,
        scoped: &projection.scoped,
        start: projection.start,
        end: projection.end,
        page: projection.page,
    })
}

/// The `counts` port shape; the read always yields counts, so the
/// retained `None`-renders-zeroes case stays composition-side.
pub fn counts_fact(counts: &ReadCounts) -> WorkReportsCounts {
    WorkReportsCounts {
        total: counts.total,
        open: counts.open,
        drafts: counts.drafts,
        unknown: counts.unknown,
        blocked: counts.blocked,
        units: counts.units,
    }
}

/// The `money`/`estimates` port shape: `(currency, amount)` pairs.
pub fn currency_fact(rows: &[WorkReportCurrencyTotal]) -> Vec<(String, i64)> {
    rows.iter()
        .map(|row| (row.currency.clone(), row.amount))
        .collect()
}

/// The `stageCounts` port shape: retained field names, read order kept
/// (the SQL already orders by count descending).
pub fn stage_counts_fact(rows: &[WorkReportStageCount]) -> Vec<Value> {
    rows.iter()
        .map(|row| {
            json!({
                "stage": row.stage,
                "count": row.count,
                "oldest": row.oldest,
            })
        })
        .collect()
}

/// Reads every projection port once on the caller's connection and
/// renders the backend-trait shapes. `export_all` adds the unbounded
/// CSV ordering, mirroring the retained `allRows` call.
pub async fn read_report_facts(
    connection: &mut PgConnection,
    projection: &WorkReportProjection<'_>,
    export_all: bool,
) -> Result<ReportFacts, sqlx::Error> {
    let report = read_work_report_projection(connection, projection, export_all).await?;
    Ok(ReportFacts {
        counts: Some(counts_fact(&report.counts)),
        money: currency_fact(&report.money),
        estimates: currency_fact(&report.estimates),
        stage_counts: stage_counts_fact(&report.stage_counts),
        rows: report.rows,
        all_rows: report.all_rows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_parsing_matches_the_retained_modes() {
        assert_eq!(report_mode("period"), Ok(WorkReportMode::Period));
        assert_eq!(report_mode("open"), Ok(WorkReportMode::Open));
        assert_eq!(report_mode("drafts"), Ok(WorkReportMode::Drafts));
        assert!(report_mode("bogus").is_err());
    }

    #[test]
    fn projection_conversion_keeps_the_scoped_rows() {
        let projection = WorkReportsProjection {
            mode: "open".into(),
            scoped: "[{\"id\":\"r1\"}]".into(),
            start: 10,
            end: 20,
            page: 2,
        };
        let read = projection_of(&projection).unwrap();
        assert_eq!(read.mode, WorkReportMode::Open);
        assert_eq!(read.scoped, "[{\"id\":\"r1\"}]");
        assert_eq!(read.page, 2);
        let bad = WorkReportsProjection {
            mode: "bogus".into(),
            ..projection
        };
        assert!(projection_of(&bad).is_err());
    }

    #[test]
    fn fact_shapes_keep_retained_field_names() {
        let counts = counts_fact(&ReadCounts {
            total: 4,
            open: 2,
            drafts: 1,
            unknown: 1,
            blocked: 1,
            units: 2.5,
        });
        assert_eq!(counts.total, 4);
        assert_eq!(counts.units, 2.5);
        let totals = currency_fact(&[WorkReportCurrencyTotal {
            currency: "THB".into(),
            amount: 150,
        }]);
        assert_eq!(totals, [("THB".to_owned(), 150)]);
        let stages = stage_counts_fact(&[WorkReportStageCount {
            stage: "Review".into(),
            count: 3,
            oldest: Some(9),
        }]);
        assert_eq!(stages[0]["stage"], "Review");
        assert_eq!(stages[0]["oldest"], 9);
    }
}
