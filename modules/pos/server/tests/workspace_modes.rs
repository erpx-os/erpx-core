//! Cursor/finance mode parity for the native POS workspace read (W421).
//! The retained TypeScript `posWorkspace` served history pagination
//! (`cursor`, the Work list-page sales page) and finance-source mode
//! (`finance=1`) only through its fallback; these tests pin the native
//! branches: permission/package/selection order, cursor scope, page
//! slicing and cursors, the wire `salesPage` key, and the HTTP parser.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, StatusCode, body::to_bytes,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use erpx_pos_server::public::read::{
    POS_PERMISSION_NAMES, PosReadActor, PosReadFuture, PosRegisterRow, PosSaleRow, PosSalesCursor,
    PosWorkspace, PosWorkspaceEntitlements, PosWorkspaceQuery, PosWorkspaceRepository,
    PosWorkspaceSource, PosWorkspaceTab, WORKSPACE_KEYS, decode_sales_cursor,
    encode_sales_cursor, pos_workspace, sales_page_scope,
};
use erpx_pos_server::public::read_http::{
    PosWorkspaceHttpBackend, PosWorkspaceHttpFuture, PosWorkspaceHttpRequest,
    PosWorkspaceHttpResponse, PosWorkspaceHttpState, PosWorkspaceHttpTarget,
};
use std::sync::{Arc, Mutex};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);
const BUSINESS_DATE: &str = "2027-01-15";
const BASE_CREATED: i64 = 1_700_000_000_000;

fn pos_actor() -> PosReadActor {
    PosReadActor {
        user_id: "cashier".into(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: Some(RecordId::new("branch").unwrap()),
        department_id: None,
        permissions: vec!["pos.read".into(), "pos.sell".into()],
        modules: vec!["pos".into()],
        expires_at: NOW.get() + 60_000,
    }
}

fn finance_actor() -> PosReadActor {
    PosReadActor {
        permissions: vec!["finance.read".into()],
        ..pos_actor()
    }
}

fn register() -> PosRegisterRow {
    PosRegisterRow {
        id: "register".into(),
        company_id: "company".into(),
        branch_id: "branch".into(),
        warehouse_id: "warehouse".into(),
        name: "Retail".into(),
        mode: "retail".into(),
        active: true,
        version: 1,
        warehouse_name: "Warehouse".into(),
    }
}

fn sale(index: i64) -> PosSaleRow {
    PosSaleRow {
        id: format!("sale{index}"),
        company_id: "company".into(),
        branch_id: "branch".into(),
        register_id: "register".into(),
        shift_id: "shift".into(),
        number: format!("POS-{index:04}"),
        business_date: BUSINESS_DATE.into(),
        state: "completed".into(),
        currency: "THB".into(),
        party_id: None,
        subtotal_minor: 100_000,
        tax_minor: 7_000,
        discount_minor: 0,
        total_minor: 107_000,
        created_by: "cashier".into(),
        created_at: BASE_CREATED + index * 1_000,
        version: 4,
    }
}

fn page_key(index: i64) -> String {
    (BASE_CREATED + index * 1_000).to_string()
}

fn source_with_sales(sales: Vec<PosSaleRow>, sales_page_keys: Vec<String>) -> PosWorkspaceSource {
    PosWorkspaceSource {
        registers: vec![register()],
        settings: None,
        shifts: Vec::new(),
        cash_movements: Vec::new(),
        cash_summary: Default::default(),
        day_close: None,
        sales,
        sale: None,
        lines: Vec::new(),
        payments: Vec::new(),
        sales_page_keys,
    }
}

#[derive(Default)]
struct Probe {
    result: Option<Result<PosWorkspaceSource, BusinessError>>,
    calls: usize,
}

impl PosWorkspaceRepository for Probe {
    type Error = BusinessError;

    fn business_date<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: TimestampMillis,
    ) -> PosReadFuture<'a, String, Self::Error> {
        Box::pin(async { Ok(BUSINESS_DATE.into()) })
    }

    fn workspace<'a>(
        &'a mut self,
        _: &'a PosReadActor,
        _: &'a PosWorkspaceQuery,
        _: &'a str,
    ) -> PosReadFuture<'a, PosWorkspaceSource, Self::Error> {
        Box::pin(async move {
            self.calls += 1;
            self.result.take().expect("probe result")
        })
    }
}

async fn run(
    actor: &PosReadActor,
    query: &PosWorkspaceQuery,
    entitlements: &PosWorkspaceEntitlements,
    source: PosWorkspaceSource,
) -> (Result<PosWorkspace, BusinessError>, usize) {
    let mut probe = Probe {
        result: Some(Ok(source)),
        calls: 0,
    };
    let result = pos_workspace(actor, query, entitlements, &mut probe, NOW).await;
    (result, probe.calls)
}

fn history_query(search: &str) -> PosWorkspaceQuery {
    PosWorkspaceQuery {
        tab: Some(PosWorkspaceTab::History),
        search: search.into(),
        ..PosWorkspaceQuery::default()
    }
}

fn scope_for(search: &str) -> String {
    sales_page_scope("company", Some("branch"), search)
}

#[test]
fn cursor_codec_matches_retained_ts_vectors() {
    // Golden vectors computed with the retained runtime (node:crypto
    // sha256 over JSON.stringify, Buffer base64url encode).
    assert_eq!(
        sales_page_scope("company", Some("branch"), "POS"),
        "75abde3da3b9763c9c4c4c6846df1527754b0694ccf7994564b5358a5b5b48e2"
    );
    assert_eq!(
        encode_sales_cursor(
            "1700000200000",
            "sale1",
            false,
            "75abde3da3b9763c9c4c4c6846df1527754b0694ccf7994564b5358a5b5b48e2",
        ),
        "eyJrZXkiOiIxNzAwMDAwMjAwMDAwIiwiaWQiOiJzYWxlMSIsInJldmVyc2UiOmZhbHNlLCJzY29wZSI6Ijc1YWJkZTNkYTNiOTc2M2M5YzRjNGM2ODQ2ZGYxNTI3NzU0YjA2OTRjY2Y3OTk0NTY0YjUzNThhNWI1YjQ4ZTIifQ"
    );
    assert_eq!(
        sales_page_scope("company", None, ""),
        "30254e463f41e8fb7edd4217b1175aba6f0d45c4ff409636352f95ecd342e9b0"
    );
    assert_eq!(
        decode_sales_cursor(
            "eyJrZXkiOiIxNzAwMDAwMDAxMDAwIiwiaWQiOiJzYWxlMSIsInJldmVyc2UiOnRydWUsInNjb3BlIjoiMzAyNTRlNDYzZjQxZThmYjdlZGQ0MjE3YjExNzVhYmE2ZjBkNDVjNGZmNDA5NjM2MzUyZjk1ZWNkMzQyZTliMCJ9",
            "30254e463f41e8fb7edd4217b1175aba6f0d45c4ff409636352f95ecd342e9b0",
        )
        .unwrap(),
        PosSalesCursor {
            key: "1700000001000".into(),
            id: "sale1".into(),
            reverse: true,
        }
    );
}

#[test]
fn cursor_codec_roundtrip_and_scope_fence() {
    let scope = scope_for("POS");
    assert_ne!(scope, sales_page_scope("company", None, "POS"));
    assert_ne!(scope, sales_page_scope("company", Some("branch"), "POS-1"));
    let encoded = encode_sales_cursor("1700000200000", "sale1", false, &scope);
    assert!(!encoded.contains(['=', '+', '/']), "{encoded}");
    assert_eq!(
        decode_sales_cursor(&encoded, &scope).unwrap(),
        PosSalesCursor {
            key: "1700000200000".into(),
            id: "sale1".into(),
            reverse: false,
        }
    );
    // Padded base64url decodes too, as the retained Buffer decoder accepted it.
    let mut padded = encoded.clone();
    while padded.len() % 4 != 0 {
        padded.push('=');
    }
    if padded != encoded {
        assert_eq!(
            decode_sales_cursor(&padded, &scope).unwrap().id,
            "sale1"
        );
    }
    for bad in [
        encoded.as_str(),
        "!!!not-base64!!!",
        "aGVsbG8",
        "",
    ] {
        let expected_scope = if bad == encoded.as_str() {
            sales_page_scope("company", None, "POS")
        } else {
            scope.clone()
        };
        let error = decode_sales_cursor(bad, &expected_scope).unwrap_err();
        assert_eq!(error.code, "INVALID_CURSOR", "{bad}");
        assert_eq!(error.kind, FailureKind::InvalidInput, "{bad}");
    }
    let error = decode_sales_cursor(&"a".repeat(4097), &scope).unwrap_err();
    assert_eq!(error.code, "INVALID_CURSOR");
}

#[test]
fn finance_mode_permission_package_and_selection_order() {
    sqlx::test_block_on(async {
        let empty = || source_with_sales(Vec::new(), Vec::new());
        let finance_sale = PosWorkspaceQuery {
            tab: Some(PosWorkspaceTab::Sale),
            finance_mode: true,
            ..PosWorkspaceQuery::default()
        };
        // Finance permission passes, then the source selection refuses sale.
        let (result, calls) = run(
            &finance_actor(),
            &finance_sale,
            &PosWorkspaceEntitlements::default(),
            empty(),
        )
        .await;
        let error = result.unwrap_err();
        assert_eq!(error.code, "FINANCE_SOURCE_SELECTION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(calls, 0);
        // Without finance.read the permission error wins over selection.
        let (result, calls) = run(
            &pos_actor(),
            &finance_sale,
            &PosWorkspaceEntitlements::default(),
            empty(),
        )
        .await;
        assert_eq!(result.unwrap_err().code, "PERMISSION_REQUIRED");
        assert_eq!(calls, 0);
        // No tab is not a finance source either.
        let no_tab = PosWorkspaceQuery {
            finance_mode: true,
            ..PosWorkspaceQuery::default()
        };
        let (result, _) = run(
            &finance_actor(),
            &no_tab,
            &PosWorkspaceEntitlements::default(),
            empty(),
        )
        .await;
        assert_eq!(
            result.unwrap_err().code,
            "FINANCE_SOURCE_SELECTION_REQUIRED"
        );
        // Selection still wins over the department guard (retained order).
        let department = PosReadActor {
            department_id: Some(RecordId::new("department").unwrap()),
            ..finance_actor()
        };
        let (result, _) = run(
            &department,
            &finance_sale,
            &PosWorkspaceEntitlements::default(),
            empty(),
        )
        .await;
        assert_eq!(
            result.unwrap_err().code,
            "FINANCE_SOURCE_SELECTION_REQUIRED"
        );
        // Reports is a finance source: unenforced packages admit it.
        let finance_reports = PosWorkspaceQuery {
            tab: Some(PosWorkspaceTab::Reports),
            finance_mode: true,
            ..PosWorkspaceQuery::default()
        };
        let (result, calls) = run(
            &finance_actor(),
            &finance_reports,
            &PosWorkspaceEntitlements::default(),
            empty(),
        )
        .await;
        assert!(result.is_ok());
        assert_eq!(calls, 1);
        // Enforced packages need a Finance history capability.
        let denied = PosWorkspaceEntitlements {
            package_enforced: true,
            purchases: Some(serde_json::json!({
                "finance.accounting": {"history": false},
                "finance.pos-posting": {"history": false},
            })),
            ..PosWorkspaceEntitlements::default()
        };
        let (result, calls) = run(&finance_actor(), &finance_reports, &denied, empty()).await;
        assert_eq!(result.unwrap_err().code, "PACKAGE_REQUIRED");
        assert_eq!(calls, 0);
        let allowed = PosWorkspaceEntitlements {
            purchases: Some(serde_json::json!({
                "finance.accounting": {"history": false},
                "finance.pos-posting": {"history": true},
            })),
            ..denied.clone()
        };
        let (result, _) = run(&finance_actor(), &finance_reports, &allowed, empty()).await;
        assert!(result.is_ok());
        // The ordinary pos.read branch is unchanged.
        let plain_sale = PosWorkspaceQuery {
            tab: Some(PosWorkspaceTab::Sale),
            ..PosWorkspaceQuery::default()
        };
        let (result, _) = run(
            &pos_actor(),
            &plain_sale,
            &PosWorkspaceEntitlements::default(),
            empty(),
        )
        .await;
        assert!(result.is_ok());
    });
}

#[test]
fn sales_page_first_page_overflow_and_wire() {
    sqlx::test_block_on(async {
        let sales: Vec<PosSaleRow> = (1..=31).rev().map(sale).collect();
        let keys: Vec<String> = (1..=31).rev().map(page_key).collect();
        let (result, _) = run(
            &pos_actor(),
            &history_query("POS"),
            &PosWorkspaceEntitlements::default(),
            source_with_sales(sales, keys),
        )
        .await;
        let workspace = result.unwrap();
        assert_eq!(workspace.sales.len(), 30);
        assert_eq!(workspace.sales[0].id, "sale31");
        assert_eq!(workspace.sales[29].id, "sale2");
        let page = workspace.sales_page.clone().unwrap();
        assert_eq!(page.previous_cursor, None);
        assert!(page.has_more);
        let next = decode_sales_cursor(page.next_cursor.as_deref().unwrap(), &scope_for("POS"))
            .unwrap();
        assert_eq!(
            next,
            PosSalesCursor {
                key: page_key(2),
                id: "sale2".into(),
                reverse: false,
            }
        );
        let wire = workspace.to_wire();
        assert_eq!(wire.as_object().unwrap().len(), WORKSPACE_KEYS.len() + 1);
        assert_eq!(wire["salesPage"]["items"], wire["sales"]);
        assert_eq!(wire["salesPage"]["previousCursor"], serde_json::Value::Null);
        assert_eq!(wire["salesPage"]["hasMore"], true);
        assert_eq!(
            wire["salesPage"]["nextCursor"].as_str(),
            page.next_cursor.as_deref()
        );
    });
}

#[test]
fn sales_page_forward_reverse_and_overflow_cursors() {
    sqlx::test_block_on(async {
        let scope = scope_for("");
        let entitlements = PosWorkspaceEntitlements::default();
        // Forward second page: one row remains after sale2.
        let forward = encode_sales_cursor(&page_key(2), "sale2", false, &scope);
        let query = PosWorkspaceQuery {
            cursor: Some(forward),
            ..history_query("")
        };
        let (result, _) = run(
            &pos_actor(),
            &query,
            &entitlements,
            source_with_sales(vec![sale(1)], vec![page_key(1)]),
        )
        .await;
        let page = result.unwrap().sales_page.unwrap();
        assert_eq!(page.next_cursor, None);
        assert!(!page.has_more);
        let previous =
            decode_sales_cursor(page.previous_cursor.as_deref().unwrap(), &scope).unwrap();
        assert_eq!(
            previous,
            PosSalesCursor {
                key: page_key(1),
                id: "sale1".into(),
                reverse: true,
            }
        );
        // Backwards page: the ascending fetch is reversed into display
        // order and its next cursor re-encodes the sale2 edge forwards.
        let backward = PosWorkspaceQuery {
            cursor: Some(encode_sales_cursor(&page_key(1), "sale1", true, &scope)),
            ..history_query("")
        };
        let sales: Vec<PosSaleRow> = (2..=31).map(sale).collect();
        let keys: Vec<String> = (2..=31).map(page_key).collect();
        let (result, _) = run(
            &pos_actor(),
            &backward,
            &entitlements,
            source_with_sales(sales, keys),
        )
        .await;
        let workspace = result.unwrap();
        assert_eq!(workspace.sales[0].id, "sale31");
        assert_eq!(workspace.sales[29].id, "sale2");
        let page = workspace.sales_page.unwrap();
        assert_eq!(page.previous_cursor, None);
        assert!(page.has_more);
        let next = decode_sales_cursor(page.next_cursor.as_deref().unwrap(), &scope).unwrap();
        assert_eq!(
            next,
            PosSalesCursor {
                key: page_key(2),
                id: "sale2".into(),
                reverse: false,
            }
        );
        // Reverse overflow: 31 ascending rows keep 30 and both cursors set.
        let sales: Vec<PosSaleRow> = (0..=30).map(sale).collect();
        let keys: Vec<String> = (0..=30).map(page_key).collect();
        let (result, _) = run(
            &pos_actor(),
            &backward,
            &entitlements,
            source_with_sales(sales, keys),
        )
        .await;
        let workspace = result.unwrap();
        let page = workspace.sales_page.unwrap();
        assert_eq!(workspace.sales[0].id, "sale29");
        assert_eq!(workspace.sales[29].id, "sale0");
        let previous =
            decode_sales_cursor(page.previous_cursor.as_deref().unwrap(), &scope).unwrap();
        assert_eq!(previous.id, "sale29");
        assert!(previous.reverse);
        let next = decode_sales_cursor(page.next_cursor.as_deref().unwrap(), &scope).unwrap();
        assert_eq!(next.id, "sale0");
        assert!(!next.reverse);
    });
}

#[test]
fn sales_page_empty_inactive_cursor_and_key_fences() {
    sqlx::test_block_on(async {
        let entitlements = PosWorkspaceEntitlements::default();
        // Empty first page still carries the salesPage object.
        let (result, _) = run(
            &pos_actor(),
            &history_query(""),
            &entitlements,
            source_with_sales(Vec::new(), Vec::new()),
        )
        .await;
        let workspace = result.unwrap();
        assert_eq!(
            workspace.sales_page,
            Some(erpx_pos_server::public::read::PosSalesPage {
                previous_cursor: None,
                next_cursor: None,
                has_more: false,
            })
        );
        assert_eq!(workspace.to_wire()["salesPage"]["items"], serde_json::json!([]));
        // Outside history the retained read never validated the cursor.
        let sale_query = PosWorkspaceQuery {
            tab: Some(PosWorkspaceTab::Sale),
            cursor: Some("garbage!!!".into()),
            ..PosWorkspaceQuery::default()
        };
        let (result, _) = run(
            &pos_actor(),
            &sale_query,
            &entitlements,
            source_with_sales(Vec::new(), Vec::new()),
        )
        .await;
        let workspace = result.unwrap();
        assert_eq!(workspace.sales_page, None);
        assert_eq!(
            workspace.to_wire().as_object().unwrap().len(),
            WORKSPACE_KEYS.len()
        );
        // Finance selection precedes any cursor decoding.
        let finance_history = PosWorkspaceQuery {
            finance_mode: true,
            cursor: Some("garbage!!!".into()),
            ..history_query("")
        };
        let (result, calls) = run(
            &finance_actor(),
            &finance_history,
            &entitlements,
            source_with_sales(Vec::new(), Vec::new()),
        )
        .await;
        assert_eq!(
            result.unwrap_err().code,
            "FINANCE_SOURCE_SELECTION_REQUIRED"
        );
        assert_eq!(calls, 0);
        // Page keys must parallel the fetched rows in both modes.
        let (result, _) = run(
            &pos_actor(),
            &history_query(""),
            &entitlements,
            source_with_sales(vec![sale(1)], Vec::new()),
        )
        .await;
        assert_eq!(result.unwrap_err().code, "POS_SOURCE_INVALID");
        let (result, _) = run(
            &pos_actor(),
            &sale_query,
            &entitlements,
            source_with_sales(vec![sale(1)], vec![page_key(1)]),
        )
        .await;
        assert_eq!(result.unwrap_err().code, "POS_SOURCE_INVALID");
    });
}

#[test]
fn invalid_history_cursor_fails_before_owner_read() {
    sqlx::test_block_on(async {
        let entitlements = PosWorkspaceEntitlements::default();
        for raw in [
            "%%%".to_owned(),
            encode_sales_cursor(&page_key(1), "sale1", false, &sales_page_scope("company", None, "")),
        ] {
            let query = PosWorkspaceQuery {
                cursor: Some(raw),
                ..history_query("")
            };
            let (result, calls) = run(
                &pos_actor(),
                &query,
                &entitlements,
                source_with_sales(Vec::new(), Vec::new()),
            )
            .await;
            let error = result.unwrap_err();
            assert_eq!(error.code, "INVALID_CURSOR");
            assert_eq!(error.kind, FailureKind::InvalidInput);
            assert_eq!(calls, 0);
        }
    });
}

fn http_data() -> serde_json::Value {
    let permissions = POS_PERMISSION_NAMES
        .iter()
        .map(|name| ((*name).to_owned(), serde_json::json!(name == &"pos.read")))
        .collect::<serde_json::Map<String, serde_json::Value>>();
    serde_json::json!({
        "businessDate": "2027-01-15",
        "registers": [],
        "settings": null,
        "shifts": [],
        "cashMovements": [],
        "cashSummary": {
            "pendingCount": 0,
            "pendingMinor": 0,
            "approvedCount": 0,
            "approvedMinor": 0
        },
        "day": {"businessDate": "2027-01-15", "state": "open", "close": null},
        "sales": [],
        "sale": null,
        "lines": [],
        "payments": [],
        "permissions": permissions,
        "entitlements": {"packageEnforced": false, "roomChargeEnabled": true},
        "purchases": null,
        "userId": "cashier",
        "companyId": "company",
        "branchId": "branch"
    })
}

#[derive(Default)]
struct ModesProbe {
    seen: Arc<Mutex<Vec<String>>>,
    sales_page: bool,
    wrong_items: bool,
    wrong_has_more: bool,
}

impl PosWorkspaceHttpBackend for ModesProbe {
    fn company_id(&self) -> &str {
        "company"
    }

    fn read<'a>(
        &'a self,
        request: PosWorkspaceHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, PosWorkspaceHttpResponse> {
        Box::pin(async move {
            let finance = if request.query.finance_mode { "1" } else { "0" };
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}|{}",
                request.query.tab.map_or("-", |tab| tab.as_str()),
                request.query.cursor.as_deref().unwrap_or("-"),
                finance,
                request.query.search,
            ));
            let mut data = http_data();
            if self.sales_page && request.query.sales_page_active() {
                let items = if self.wrong_items {
                    serde_json::json!([{"id": "other"}])
                } else {
                    data["sales"].clone()
                };
                data["salesPage"] = serde_json::json!({
                    "items": items,
                    "previousCursor": null,
                    "nextCursor": null,
                    "hasMore": self.wrong_has_more,
                });
            }
            Ok(PosWorkspaceHttpResponse {
                data,
                context: serde_json::json!({"companyId": "company"}),
            })
        })
    }
}

fn modes_target(backend: Arc<dyn PosWorkspaceHttpBackend>) -> PosWorkspaceHttpTarget {
    PosWorkspaceHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }
}

fn modes_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in [
        ("host", "acme.example.test"),
        ("origin", "https://acme.example.test"),
        ("x-erpx-context-company", "company"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    headers
}

async fn modes_reply(
    state: &PosWorkspaceHttpState,
    query: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let response = state.read(&modes_headers(), "acme", query).await;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[test]
fn http_accepts_cursor_and_finance_and_fences_sales_page() {
    sqlx::test_block_on(async {
        let probe = Arc::new(ModesProbe {
            sales_page: true,
            ..Default::default()
        });
        let state = PosWorkspaceHttpState::new(vec![modes_target(probe.clone())]).unwrap();
        for (query, seen) in [
            ("tab=sale&finance=1", "sale|-|1|"),
            ("tab=catalog&cursor=abc", "catalog|abc|0|"),
            ("tab=history&cursor=abc&q=POS", "history|abc|0|POS"),
            ("tab=history", "history|-|0|"),
            ("tab=history&cursor=", "history|-|0|"),
            ("tab=reports&finance=1", "reports|-|1|"),
        ] {
            let (status, _) = modes_reply(&state, Some(query)).await;
            assert_eq!(status, StatusCode::OK, "{query}");
            assert_eq!(probe.seen.lock().unwrap().last().unwrap(), seen, "{query}");
        }
        // The backoffice parser keeps its own strict finance/cursor shape.
        let backoffice = state
            .read_backoffice(&modes_headers(), "acme", Some("tab=settings&finance=1&cursor=x"))
            .await;
        assert_eq!(backoffice.status(), StatusCode::SERVICE_UNAVAILABLE);
        let plain = PosWorkspaceHttpState::new(vec![modes_target(Arc::new(ModesProbe::default()))])
            .unwrap();
        for query in [
            "finance=2",
            "finance=",
            "finance=1&finance=0",
            "cursor=a&cursor=b",
        ] {
            let (status, value) = modes_reply(&plain, Some(query)).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{query}");
            assert_eq!(value["error"]["code"], "POS_REQUEST_INVALID", "{query}");
        }
        // History mode without the salesPage key is a broken backend payload.
        let (status, value) = modes_reply(&plain, Some("tab=history")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "POS_SOURCE_INVALID");
        let wrong_items = PosWorkspaceHttpState::new(vec![modes_target(Arc::new(ModesProbe {
            sales_page: true,
            wrong_items: true,
            ..Default::default()
        }))])
        .unwrap();
        let (status, _) = modes_reply(&wrong_items, Some("tab=history")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        let wrong_has_more = PosWorkspaceHttpState::new(vec![modes_target(Arc::new(ModesProbe {
            sales_page: true,
            wrong_has_more: true,
            ..Default::default()
        }))])
        .unwrap();
        let (status, _) = modes_reply(&wrong_has_more, Some("tab=history")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    });
}
