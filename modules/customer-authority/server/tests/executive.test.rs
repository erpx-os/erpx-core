//! Pinned public-contract tests for the native executive metric/evidence port.
use erpx_customer_authority_server::public::executive::{
    DuplicateReviewEvidenceRow, DuplicateSearchQuery, ExecutiveFuture, ExecutiveMetricQuery,
    ExecutiveSource, ExecutiveWindow, IdentityChangeEvidenceRow, IdentitySearchQuery,
    METRIC_IDENTITY_CHANGE_EVENTS, RawMetricRow, executive_duplicate_read,
    executive_duplicate_search, executive_identity_search, executive_metric_rows, metric_kind,
    normalized_query,
};
use serde_json::json;

#[derive(Default)]
struct Fake {
    metric: Vec<RawMetricRow>,
    duplicates: Vec<DuplicateReviewEvidenceRow>,
    identities: Vec<IdentityChangeEvidenceRow>,
}

impl ExecutiveSource for Fake {
    fn metric_rows<'a>(
        &'a mut self,
        _: &'a ExecutiveMetricQuery,
    ) -> ExecutiveFuture<'a, Vec<RawMetricRow>> {
        let rows = self.metric.clone();
        Box::pin(async move { Ok(rows) })
    }
    fn duplicate_search<'a>(
        &'a mut self,
        _: &'a DuplicateSearchQuery,
    ) -> ExecutiveFuture<'a, Vec<DuplicateReviewEvidenceRow>> {
        let rows = self.duplicates.clone();
        Box::pin(async move { Ok(rows) })
    }
    fn duplicate_read<'a>(
        &'a mut self,
        company_id: &'a str,
        id: &'a str,
    ) -> ExecutiveFuture<'a, Option<DuplicateReviewEvidenceRow>> {
        let row = self
            .duplicates
            .iter()
            .find(|row| row.id == id)
            .cloned()
            .filter(|_| !company_id.is_empty());
        Box::pin(async move { Ok(row) })
    }
    fn identity_search<'a>(
        &'a mut self,
        _: &'a IdentitySearchQuery,
    ) -> ExecutiveFuture<'a, Vec<IdentityChangeEvidenceRow>> {
        let rows = self.identities.clone();
        Box::pin(async move { Ok(rows) })
    }
    fn identity_read<'a>(
        &'a mut self,
        _: &'a str,
        _: i64,
        _: i64,
        _: &'a str,
    ) -> ExecutiveFuture<'a, Option<IdentityChangeEvidenceRow>> {
        let row = self.identities.first().cloned();
        Box::pin(async move { Ok(row) })
    }
}

fn dup(id: &str) -> DuplicateReviewEvidenceRow {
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

#[test]
fn breakdown_selection_matches_retired_owner() {
    assert_eq!(
        metric_kind(METRIC_IDENTITY_CHANGE_EVENTS, "month").unwrap(),
        "customer_authority_rd_identity_change_events_month"
    );
    assert_eq!(
        metric_kind(METRIC_IDENTITY_CHANGE_EVENTS, "default").unwrap(),
        "customer_authority_rd_identity_change_events_month"
    );
    assert_eq!(
        metric_kind(METRIC_IDENTITY_CHANGE_EVENTS, "action").unwrap(),
        "customer_authority_rd_identity_change_events_action"
    );
    assert_eq!(normalized_query(""), None);
}

#[tokio::test]
async fn metric_and_evidence_searches_return_pinned_shapes() {
    let mut fake = Fake {
        metric: vec![RawMetricRow {
            label: "Pending reviews".into(),
            value: "1".into(),
        }],
        duplicates: vec![dup("row-1")],
        identities: vec![IdentityChangeEvidenceRow {
            id: "event-1".into(),
            change_id: "change-1".into(),
            action: "apply".into(),
            customer_version: 3,
            created_at: 10,
            version: 2,
            change_status: "applied".into(),
            change_version: 2,
            customer_name: "Acme".into(),
            customer_code: "C1".into(),
        }],
        ..Fake::default()
    };
    let window = ExecutiveWindow::new(0, 86_400_000).unwrap();
    let rows = executive_metric_rows(
        &mut fake,
        ExecutiveMetricQuery {
            company_id: "company-1".into(),
            metric: "duplicate-reviews-pending".into(),
            breakdown: "default".into(),
            window,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        rows[0].to_json(),
        json!({"label": "Pending reviews", "value": "1"})
    );

    let found = executive_duplicate_search(
        &mut fake,
        DuplicateSearchQuery {
            company_id: "company-1".into(),
            query: normalized_query(""),
            cursor_updated_at: None,
            cursor_id: None,
            limit: 10,
        },
    )
    .await
    .unwrap();
    assert_eq!(found[0].to_json()["left_name"], "Left");
    assert_eq!(
        executive_duplicate_read(&mut fake, "company-1", "row-1")
            .await
            .unwrap()
            .unwrap()
            .id,
        "row-1"
    );

    let events = executive_identity_search(
        &mut fake,
        IdentitySearchQuery {
            company_id: "company-1".into(),
            window,
            query: None,
            cursor_at: None,
            cursor_id: None,
            limit: 10,
        },
    )
    .await
    .unwrap();
    assert_eq!(events[0].to_json()["customer_name"], "Acme");
    assert_eq!(events[0].to_json()["change_status"], "applied");
}
