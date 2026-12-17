use erpx_platform_runtime_server::public::http_support::serde_json;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use erpx_sales_server::public::sales_documents::{
    SalesDocumentCursor, SalesDocumentKind, SalesDocumentReadActor, SalesDocumentReadFuture,
    SalesDocumentReadRepository, SalesDocumentRow, sales_documents,
};
use std::sync::{Arc, Mutex};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn actor() -> SalesDocumentReadActor {
    SalesDocumentReadActor {
        user_id: "owner".into(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: None,
        department_id: None,
        permissions: vec!["commerce.read".into()],
        modules: vec!["sales".into()],
        expires_at: NOW.get() + 60_000,
    }
}

fn sales_row() -> SalesDocumentRow {
    SalesDocumentRow {
        id: "order-1042".into(),
        company_id: "company".into(),
        branch_id: Some("branch".into()),
        department_id: None,
        kind: "sales".into(),
        number: "SO-1042".into(),
        party_id: "customer".into(),
        party_name: "Northstar Co".into(),
        state: "confirmed".into(),
        order_date: "2026-11-06".into(),
        due_date: "2026-11-20".into(),
        currency: "THB".into(),
        subtotal_minor: 2_500,
        tax_minor: 175,
        total_minor: 2_675,
        version: 3,
        created_at: 1_700_000_000_000,
    }
}

#[derive(Default)]
struct Probe {
    rows: Vec<SalesDocumentRow>,
    search: Arc<Mutex<String>>,
    calls: usize,
}

impl SalesDocumentReadRepository for Probe {
    type Error = BusinessError;

    #[allow(clippy::too_many_arguments)]
    fn page<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: Option<&'a str>,
        _: Option<&'a str>,
        _: SalesDocumentKind,
        search: &'a str,
        _: Option<&'a str>,
        _: Option<&'a SalesDocumentCursor>,
        _: usize,
    ) -> SalesDocumentReadFuture<'a, Vec<SalesDocumentRow>, Self::Error> {
        self.calls += 1;
        *self.search.lock().unwrap() = search.to_owned();
        Box::pin(async move { Ok(std::mem::take(&mut self.rows)) })
    }
}

#[tokio::test]
async fn sales_kind_rows_serialize_the_full_record_the_port_reads() {
    let mut probe = Probe {
        rows: vec![sales_row()],
        ..Probe::default()
    };
    let page = sales_documents(
        &actor(),
        &mut probe,
        SalesDocumentKind::Sales,
        "",
        None,
        None,
        NOW,
    )
    .await
    .unwrap();
    assert_eq!(page.items.len(), 1);
    assert!(!page.has_more);
    assert!(page.next_cursor.is_none());
    let value = serde_json::to_value(&page).unwrap();
    let row = value["items"][0].as_object().unwrap();
    assert_eq!(row["id"], "order-1042");
    assert_eq!(row["kind"], "sales");
    assert_eq!(row["number"], "SO-1042");
    assert_eq!(row["party_id"], "customer");
    assert_eq!(row["party_name"], "Northstar Co");
    assert_eq!(row["state"], "confirmed");
    assert_eq!(row["currency"], "THB");
    assert_eq!(row["subtotal_minor"], 2_500);
    assert_eq!(row["tax_minor"], 175);
    assert_eq!(row["total_minor"], 2_675);
    assert_eq!(row["version"], 3);
}

#[tokio::test]
async fn unicode_search_bound_counts_scalars_like_the_port_filter() {
    let thai = "ก".repeat(200);
    let mut probe = Probe::default();
    sales_documents(
        &actor(),
        &mut probe,
        SalesDocumentKind::Sales,
        &thai,
        None,
        None,
        NOW,
    )
    .await
    .unwrap();
    assert_eq!(probe.calls, 1);
    assert_eq!(probe.search.lock().unwrap().as_str(), thai);

    let emoji = "😀".repeat(200);
    let mut probe = Probe::default();
    sales_documents(
        &actor(),
        &mut probe,
        SalesDocumentKind::Quote,
        &emoji,
        None,
        None,
        NOW,
    )
    .await
    .unwrap();
    assert_eq!(probe.calls, 1);
    assert_eq!(probe.search.lock().unwrap().as_str(), emoji);

    let wide_name = "é".repeat(300);
    let mut wide_row = sales_row();
    wide_row.party_name = wide_name.clone();
    let mut probe = Probe {
        rows: vec![wide_row],
        ..Probe::default()
    };
    sales_documents(
        &actor(),
        &mut probe,
        SalesDocumentKind::Sales,
        "",
        None,
        None,
        NOW,
    )
    .await
    .unwrap();
    assert_eq!(probe.calls, 1);

    let mut over_row = sales_row();
    over_row.party_name = "é".repeat(301);
    let mut probe = Probe {
        rows: vec![over_row],
        ..Probe::default()
    };
    let error = sales_documents(
        &actor(),
        &mut probe,
        SalesDocumentKind::Sales,
        "",
        None,
        None,
        NOW,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "SALES_DOCUMENTS_SOURCE_INVALID");

    let over = "ก".repeat(201);
    let mut probe = Probe::default();
    let error = sales_documents(
        &actor(),
        &mut probe,
        SalesDocumentKind::Sales,
        &over,
        None,
        None,
        NOW,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "SALES_DOCUMENTS_REQUEST_INVALID");
    assert_eq!(probe.calls, 0);
}
