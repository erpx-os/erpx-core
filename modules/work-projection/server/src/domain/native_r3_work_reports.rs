//! Presentation and query contract for
//! `GET /api/v1/holdings/{holdingSlug}/work/reports` (R3).
//!
//! Mirrors the retired TS handler `work/reports/route.ts` exactly:
//! `GET` only; `format=csv` returns `workReportCsv(allRows)` as
//! `text/csv; charset=utf-8` with
//! `Content-Disposition: attachment; filename="work-report.csv"`;
//! otherwise the page payload (without `allRows`) wrapped in
//! `canonicalDestinationLinks`. Both branches carry
//! `Cache-Control: private, no-store` and set no `ETag`, matching TS.
//! Pure query/CSV/row assembly stays in [`super::work_reports`]; this
//! module owns only the route presentation and the adapter error codes
//! (`NATIVE_WORK_REPORT_CONFIGURATION_REQUIRED` 503,
//! `WORK_CONTEXT_CHANGED` 409, `REPORT_DATES` 422 via `resolve_period`).

use super::work_reports::{
    ReportQuery, parse_report_query, report_options, resolve_period, work_report_csv,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value, json};

pub const CSV_CONTENT_TYPE: &str = "text/csv; charset=utf-8";
pub const CSV_DISPOSITION: &str = "attachment; filename=\"work-report.csv\"";
pub const CACHE_CONTROL: &str = "private, no-store";

/// Adapter fail-closed error when the native reader is unconfigured.
pub fn configuration_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_WORK_REPORT_CONFIGURATION_REQUIRED",
        "The native Work report is not configured.",
    )
}

/// Adapter error when the actor authority snapshot is gone.
pub fn context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "The current work context changed.",
    )
}

/// Validated route request: query, resolved Bangkok period, CSV flag.
#[derive(Clone, Debug)]
pub struct WorkReportsRequest {
    pub query: ReportQuery,
    pub from: String,
    pub to: String,
    pub start: i64,
    pub end: i64,
    pub export_all: bool,
}

/// `query.get("format")==="csv"` plus `reportQuery`/`REPORT_DATES`
/// validation, in the TS handler's order. The `format` read mirrors
/// `URLSearchParams.get`: the FIRST occurrence wins (the retained
/// handler branches on it), while `reportQuery` keeps the
/// `Object.fromEntries` last-wins rule inside `parse_report_query`.
pub fn parse_request(
    pairs: &[(String, String)],
    now: i64,
) -> Result<WorkReportsRequest, BusinessError> {
    let query = parse_report_query(pairs)?;
    let (from, to, start, end) = resolve_period(&query, now)?;
    let export_all = pairs
        .iter()
        .find(|(key, _)| key == "format")
        .is_some_and(|(_, value)| value == "csv");
    Ok(WorkReportsRequest {
        query,
        from,
        to,
        start,
        end,
        export_all,
    })
}

/// CSV branch body: BOM + header + CRLF rows from `workReportCsv`.
pub fn render_csv(rows: &[Value]) -> Vec<u8> {
    work_report_csv(rows).into_bytes()
}

/// JSON branch payload (pre-envelope): query echo with resolved
/// `from`/`to`, totals, currency maps, page rows, page-filtered saved
/// routes and filter options; `allRows` never leaves the server.
#[allow(clippy::too_many_arguments)]
pub fn page_payload(
    request: &WorkReportsRequest,
    counts: Option<(i64, i64, i64, i64, i64, f64)>,
    money: Vec<(String, i64)>,
    estimates: Vec<(String, i64)>,
    stage_counts: Vec<Value>,
    page: Vec<Value>,
    page_route_ids: &[String],
    saved_routes: &[Value],
    all_rows_for_options: &[Value],
) -> Value {
    let (total, open, drafts, unknown, blocked, units) = counts.unwrap_or_default();
    let q = &request.query;
    json!({
        "query": {
            "from": request.from, "to": request.to, "type": q.kind,
            "status": q.status, "branch": q.branch, "department": q.department,
            "requester": q.requester, "owner": q.owner, "page": q.page, "mode": q.mode,
        },
        "total": total, "open": open, "drafts": drafts,
        "unknownSubmissionDates": unknown, "blocked": blocked, "leaveUnits": units,
        "estimates": estimates.into_iter().map(|(k, v)| (k, json!(v))).collect::<Map<String, Value>>(),
        "money": money.into_iter().map(|(k, v)| (k, json!(v))).collect::<Map<String, Value>>(),
        "stageCounts": stage_counts,
        "rows": page,
        "savedRoutes": saved_routes.iter().filter(|route| {
            route.get("record_id").and_then(Value::as_str)
                .is_some_and(|id| page_route_ids.iter().any(|page| page == id))
        }).cloned().collect::<Vec<_>>(),
        "options": report_options(all_rows_for_options),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(values: &[(&str, &str)]) -> Vec<(String, String)> {
        values
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn csv_flag_and_period_resolution_match_ts() {
        let request = parse_request(&pairs(&[("format", "csv")]), 0).unwrap();
        assert!(request.export_all);
        assert_eq!(request.from, "1970-01-01");
        let json = parse_request(&pairs(&[("format", "json")]), 0).unwrap();
        assert!(!json.export_all);
        let reversed = parse_request(&pairs(&[("from", "2026-02-01"), ("to", "2026-01-01")]), 0);
        assert_eq!(reversed.unwrap_err().code, "REPORT_DATES");
    }

    #[test]
    fn format_flag_uses_the_first_occurrence_like_url_search_params_get() {
        let csv_first = parse_request(&pairs(&[("format", "csv"), ("format", "json")]), 0).unwrap();
        assert!(csv_first.export_all);
        let json_first =
            parse_request(&pairs(&[("format", "json"), ("format", "csv")]), 0).unwrap();
        assert!(!json_first.export_all);
    }

    #[test]
    fn error_codes_match_the_ts_adapter() {
        assert_eq!(
            configuration_required().code,
            "NATIVE_WORK_REPORT_CONFIGURATION_REQUIRED"
        );
        assert_eq!(configuration_required().kind, FailureKind::Unavailable);
        assert_eq!(context_changed().code, "WORK_CONTEXT_CHANGED");
        assert_eq!(context_changed().kind, FailureKind::Conflict);
        assert_eq!(CSV_CONTENT_TYPE, "text/csv; charset=utf-8");
        assert_eq!(CSV_DISPOSITION, "attachment; filename=\"work-report.csv\"");
    }

    #[test]
    fn page_payload_hides_all_rows_and_echoes_query() {
        let request = parse_request(&pairs(&[("type", "expense")]), 0).unwrap();
        let rows = vec![
            json!({"id": "e1", "status": "pending", "requester": "u1", "requesterName": "One"}),
        ];
        let payload = page_payload(
            &request,
            Some((1, 1, 0, 1, 0, 0.0)),
            vec![("THB".into(), 500)],
            vec![],
            vec![],
            rows.clone(),
            &["e1".into()],
            &[],
            &rows,
        );
        assert!(payload.get("allRows").is_none());
        assert_eq!(payload["query"]["type"], "expense");
        assert_eq!(payload["money"]["THB"], 500);
        assert_eq!(payload["options"]["statuses"], json!(["pending"]));
    }
}
