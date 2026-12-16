//! Owner-local HTTP adapter tests for the native POS workspace/day read.
//! The exact owner dispatch is exercised without opening a socket; mounting the
//! router into the shared composition backend remains an integration step.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, StatusCode, body::to_bytes, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_pos_server::public::read::POS_PERMISSION_NAMES;
use erpx_pos_server::public::read_http::{
    PosWorkspaceHttpBackend, PosWorkspaceHttpFuture, PosWorkspaceHttpRequest,
    PosWorkspaceHttpResponse, PosWorkspaceHttpState, PosWorkspaceHttpTarget, pos_workspace_router,
};
use std::sync::{Arc, Mutex};

struct Noop;

impl PosWorkspaceHttpBackend for Noop {
    fn company_id(&self) -> &str {
        "company"
    }

    fn read<'a>(
        &'a self,
        _: PosWorkspaceHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, PosWorkspaceHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ))
        })
    }
}

#[derive(Default)]
struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
    fail: Option<BusinessError>,
    broken: bool,
    company: Option<&'static str>,
    wrong_company: bool,
}

fn permissions() -> serde_json::Value {
    serde_json::json!(
        POS_PERMISSION_NAMES
            .iter()
            .map(|name| ((*name).to_owned(), serde_json::json!(name == &"pos.read")))
            .collect::<serde_json::Map<String, serde_json::Value>>()
    )
}

fn data() -> serde_json::Value {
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
        "permissions": permissions(),
        "entitlements": {"packageEnforced": false, "roomChargeEnabled": true},
        "purchases": null,
        "userId": "cashier",
        "companyId": "company",
        "branchId": "branch"
    })
}

impl PosWorkspaceHttpBackend for Probe {
    fn company_id(&self) -> &str {
        self.company.unwrap_or("company")
    }

    fn read_backoffice<'a>(
        &'a self,
        request: erpx_pos_server::public::read::PosBackofficeHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, erpx_pos_server::public::read::PosBackofficeWorkspaceHttpResponse>
    {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "backoffice|{}|{}",
                request.host,
                request.query.tab.unwrap().as_str()
            ));
            if let Some(error) = self.fail.clone() {
                return Err(error);
            }
            let mut data = erpx_pos_server::public::read::assemble_backoffice(
                &backoffice_actor(&["pos.configure"]),
                request.query.tab.unwrap(),
                Default::default(),
                erpx_pos_server::public::read::PosBackofficeExternalSources {
                    company_name: "Company".into(),
                    ..Default::default()
                },
                serde_json::Value::Null,
                false,
            )?;
            if self.wrong_company {
                data.company_id = "wrong".into();
            }
            Ok(
                erpx_pos_server::public::read::PosBackofficeWorkspaceHttpResponse {
                    data,
                    context: serde_json::json!({"companyId":"company"}),
                },
            )
        })
    }
    fn read_day_report<'a>(
        &'a self,
        request: erpx_pos_server::public::read::PosDayReportHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, PosWorkspaceHttpResponse> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "day-report|{}|{}",
                request.branch_id, request.business_date
            ));
            if let Some(error) = self.fail.clone() {
                return Err(error);
            }
            Ok(PosWorkspaceHttpResponse {
                data: serde_json::json!({"companyId":if self.wrong_company{"wrong"}else{"company"},"branchId":request.branch_id,"businessDate":request.business_date}),
                context: serde_json::json!({"companyId":"company"}),
            })
        })
    }
    fn read<'a>(
        &'a self,
        request: PosWorkspaceHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, PosWorkspaceHttpResponse> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.query.tab.map_or("-", |tab| tab.as_str()),
                request.query.sale_id.as_deref().unwrap_or("-"),
                request.query.search,
                request.query.limit,
                request
                    .headers
                    .get("host")
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or_default()
            ));
            if let Some(error) = self.fail.clone() {
                return Err(error);
            }
            let mut data = data();
            data["companyId"] = serde_json::json!(self.company_id());
            if self.broken {
                data["purchases"] = serde_json::json!({});
                data.as_object_mut().unwrap().remove("entitlements");
            }
            Ok(PosWorkspaceHttpResponse {
                data,
                context: serde_json::json!({"userId": "cashier", "companyId": if self.wrong_company { "wrong" } else { self.company_id() }}),
            })
        })
    }
}

fn target(backend: Arc<dyn PosWorkspaceHttpBackend>) -> PosWorkspaceHttpTarget {
    PosWorkspaceHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }
}

fn headers(overrides: &[(&'static str, &'static str)]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in [
        ("host", "acme.example.test"),
        ("origin", "https://acme.example.test"),
        ("x-erpx-context-company", "company"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    for (name, value) in overrides {
        headers.insert(*name, HeaderValue::from_static(value));
    }
    headers
}

async fn reply(
    state: &PosWorkspaceHttpState,
    headers: &HeaderMap,
    query: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let response = state.read(headers, "acme", query).await;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let value = serde_json::from_slice(&bytes).unwrap();
    (status, value)
}

#[test]
fn target_configuration_requires_distinct_exact_https_holdings() {
    let backend = Arc::new(Noop);
    assert!(pos_workspace_router(vec![target(backend.clone())]).is_ok());
    assert!(
        pos_workspace_router(vec![PosWorkspaceHttpTarget {
            origin: "https://acme.example.test:3443".into(),
            ..target(backend.clone())
        }])
        .is_ok()
    );
    assert!(pos_workspace_router(vec![target(backend.clone()), target(backend.clone())]).is_err());
    for origin in [
        "http://acme.example.test",
        "https://acme.example.test:0",
        "https://acme.example.test:65536",
        "https://acme.example.test:abc",
        "https://acme.example.test:3443:1",
    ] {
        assert!(
            pos_workspace_router(vec![PosWorkspaceHttpTarget {
                origin: origin.into(),
                ..target(backend.clone())
            }])
            .is_err()
        );
    }
    for slug in ["", "Bad Slug", "ACME"] {
        assert!(
            pos_workspace_router(vec![PosWorkspaceHttpTarget {
                holding_slug: slug.into(),
                ..target(backend.clone())
            }])
            .is_err()
        );
    }
}

#[test]
fn forwards_the_exact_bounded_query_and_returns_private_json() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = PosWorkspaceHttpState::new(vec![target(probe.clone())]).unwrap();
        let response = state
            .read(
                &headers(&[]),
                "acme",
                Some("tab=shifts&limit=2&q=Coffee+Shop&sale=sale-1"),
            )
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert_eq!(
            response.headers().get(header::REFERRER_POLICY).unwrap(),
            "no-referrer"
        );
        assert_eq!(
            response
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .unwrap(),
            "nosniff"
        );
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["data"], data());
        assert_eq!(value["context"]["userId"], "cashier");
        assert_eq!(
            probe.seen.lock().unwrap().as_slice(),
            ["acme.example.test|acme|shifts|sale-1|Coffee Shop|2|acme.example.test"]
        );

        let (status, value) = reply(&state, &headers(&[]), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["businessDate"], "2027-01-15");
        assert_eq!(
            probe.seen.lock().unwrap().last().unwrap(),
            "acme.example.test|acme|-|-||150|acme.example.test"
        );
    });
}

#[test]
fn rejects_unknown_duplicate_and_unbounded_queries() {
    sqlx::test_block_on(async {
        let state = PosWorkspaceHttpState::new(vec![target(Arc::new(Probe::default()))]).unwrap();
        for query in [
            "tab=unknown",
            "tab=sale&tab=shifts",
            "limit=0",
            "limit=151",
            "limit=abc",
            "limit=",
            "sale=sale-1&sale=sale-2",
            "q=a&q=b",
            "q=%zz",
            "q=%e0%a4",
            "flag",
            "=sale",
        ] {
            let (status, value) = reply(&state, &headers(&[]), Some(query)).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{query}");
            assert_eq!(value["error"]["code"], "POS_REQUEST_INVALID", "{query}");
        }
        let long = format!("q={}", "x".repeat(101));
        let (status, value) = reply(&state, &headers(&[]), Some(&long)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "POS_REQUEST_INVALID");

        let huge = format!("q={}", "x".repeat(4_096));
        let (status, _) = reply(&state, &headers(&[]), Some(&huge)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

        for accepted in [
            "q=",
            "tab=",
            "sale=",
            "limit=1",
            "limit=150",
            "tab=sale&q=POS%2D0001",
            "cursor=page2",
            "finance=1",
            "tab=catalog&cursor=x",
        ] {
            let (status, _) = reply(&state, &headers(&[]), Some(accepted)).await;
            assert_eq!(status, StatusCode::OK, "{accepted}");
        }
    });
}

#[test]
fn missing_target_origin_and_backend_failures_map_to_http() {
    sqlx::test_block_on(async {
        let state = PosWorkspaceHttpState::new(vec![target(Arc::new(Noop))]).unwrap();
        for (view, expected, code) in [
            (
                headers(&[("host", "evil.example.test")]),
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
            ),
            (
                headers(&[("origin", "https://evil.example.test")]),
                StatusCode::FORBIDDEN,
                "ORIGIN_FORBIDDEN",
            ),
        ] {
            let (status, value) = reply(&state, &view, None).await;
            assert_eq!(status, expected);
            assert_eq!(value["error"]["code"], code);
        }
        let (status, _) = reply(&state, &headers(&[]), None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let mut duplicate = headers(&[]);
        duplicate.append("host", HeaderValue::from_static("second.example.test"));
        let (status, _) = reply(&state, &duplicate, None).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

        let failing = Arc::new(Probe {
            fail: Some(BusinessError::new(
                FailureKind::Conflict,
                "POS_DAY_CHANGED",
                "Synthetic changed POS source.",
            )),
            ..Probe::default()
        });
        let state = PosWorkspaceHttpState::new(vec![target(failing)]).unwrap();
        let (status, value) = reply(&state, &headers(&[]), None).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(value["error"]["code"], "POS_DAY_CHANGED");
    });
}

#[test]
fn partial_or_extended_backend_payload_is_rejected() {
    sqlx::test_block_on(async {
        let broken = Arc::new(Probe {
            broken: true,
            ..Probe::default()
        });
        let state = PosWorkspaceHttpState::new(vec![target(broken)]).unwrap();
        let (status, value) = reply(&state, &headers(&[]), None).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "POS_SOURCE_INVALID");
    });
}

#[test]
fn selects_only_the_explicit_company_on_each_registered_holding() {
    sqlx::test_block_on(async {
        let acme = Arc::new(Probe {
            company: Some("acme-co"),
            ..Probe::default()
        });
        let restaurant = Arc::new(Probe {
            company: Some("acme-pos-thb"),
            ..Probe::default()
        });
        let ezze = Arc::new(Probe {
            company: Some("ezze-co"),
            ..Probe::default()
        });
        let state = PosWorkspaceHttpState::new(vec![
            target(acme.clone()),
            target(restaurant.clone()),
            PosWorkspaceHttpTarget {
                host: "ezze.example.test".into(),
                holding_slug: "ezze".into(),
                origin: "https://ezze.example.test".into(),
                backend: ezze.clone(),
            },
        ])
        .unwrap();
        for company in ["acme-co", "acme-pos-thb"] {
            let (status, value) = reply(
                &state,
                &headers(&[("x-erpx-context-company", company)]),
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(value["data"]["companyId"], company);
            assert_eq!(value["context"]["companyId"], company);
        }
        let ezze_headers = headers(&[
            ("host", "ezze.example.test"),
            ("origin", "https://ezze.example.test"),
            ("x-erpx-context-company", "ezze-co"),
        ]);
        let response = state.read(&ezze_headers, "ezze", None).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(acme.seen.lock().unwrap().len(), 1);
        assert_eq!(restaurant.seen.lock().unwrap().len(), 1);
        assert_eq!(ezze.seen.lock().unwrap().len(), 1);

        for company in ["ezze-co", "unknown"] {
            let (status, _) = reply(
                &state,
                &headers(&[("x-erpx-context-company", company)]),
                None,
            )
            .await;
            assert_eq!(status, StatusCode::NOT_FOUND);
        }
        let response = state.read(&ezze_headers, "acme", None).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(ezze.seen.lock().unwrap().len(), 1);
    });
}

#[test]
fn rejects_missing_duplicate_invalid_or_mismatched_company_authority() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = PosWorkspaceHttpState::new(vec![target(probe.clone())]).unwrap();
        let mut missing = headers(&[]);
        missing.remove("x-erpx-context-company");
        let mut duplicate = headers(&[]);
        duplicate.append(
            "x-erpx-context-company",
            HeaderValue::from_static("company"),
        );
        let mut oversized = headers(&[]);
        oversized.insert(
            "x-erpx-context-company",
            HeaderValue::from_str(&"a".repeat(201)).unwrap(),
        );
        for view in [
            missing,
            duplicate,
            headers(&[("x-erpx-context-company", "")]),
            oversized,
        ] {
            let (status, _) = reply(&state, &view, None).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        }
        assert!(probe.seen.lock().unwrap().is_empty());

        let state = PosWorkspaceHttpState::new(vec![target(Arc::new(Probe {
            wrong_company: true,
            ..Probe::default()
        }))])
        .unwrap();
        let (status, value) = reply(&state, &headers(&[]), None).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "POS_SOURCE_INVALID");
        assert!(
            PosWorkspaceHttpState::new(vec![target(Arc::new(Probe {
                company: Some(""),
                ..Probe::default()
            }))])
            .is_err()
        );
    });
}

#[test]
fn front_endpoint_never_substitutes_the_bounded_workspace() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = PosWorkspaceHttpState::new(vec![target(probe.clone())]).unwrap();
        let response = state
            .read_front(&headers(&[]), "acme", Some("tab=sale"))
            .await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 1 << 20).await.unwrap())
                .unwrap();
        assert_eq!(body["error"]["code"], "POS_FRONT_WORKSPACE_UNAVAILABLE");
        assert!(probe.seen.lock().unwrap().is_empty());
    });
}

fn backoffice_actor(permissions: &[&str]) -> erpx_pos_server::public::read::PosReadActor {
    erpx_pos_server::public::read::PosReadActor {
        user_id: "configurator".into(),
        company_id: erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        branch_id: None,
        department_id: None,
        permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
        modules: vec!["pos".into()],
        expires_at: i64::MAX,
    }
}
#[test]
fn backoffice_configurator_has_no_accounting_authority_and_does_not_need_pos_read() {
    use erpx_pos_server::public::read::*;
    let owned = PosBackofficeOwnedSource {
        settings: Some(
            serde_json::json!({"enabled":true,"currency":"USD","timezone":"America/Los_Angeles","accounts_json":"private mappings"}),
        ),
        ..Default::default()
    };
    let sources = PosBackofficeExternalSources {
        company_name: "Ezze".into(),
        accounts: vec![serde_json::json!({"id":"private-account"})],
        charts: vec![serde_json::json!({"id":"private-chart"})],
        commerce: Some(serde_json::json!({"chart_id":"private-chart"})),
        ..Default::default()
    };
    let data = assemble_backoffice(
        &backoffice_actor(&["pos.configure"]),
        PosWorkspaceTab::Settings,
        owned,
        sources,
        serde_json::Value::Null,
        false,
    )
    .unwrap();
    assert!(!data.permissions["pos.read"]);
    assert!(data.permissions["pos.configure"]);
    assert!(data.accounts.is_empty());
    assert!(data.charts.is_empty());
    assert!(data.commerce.is_none());
    assert!(data.settings.unwrap().get("accounts_json").is_none());
    for permissions in [vec![], vec!["pos.read"], vec!["pos.sell"]] {
        assert_eq!(
            assemble_backoffice(
                &backoffice_actor(&permissions),
                PosWorkspaceTab::Settings,
                Default::default(),
                PosBackofficeExternalSources {
                    company_name: "Company".into(),
                    ..Default::default()
                },
                serde_json::Value::Null,
                false
            )
            .unwrap_err()
            .code,
            "PERMISSION_REQUIRED"
        );
    }
}
#[test]
fn backoffice_redacts_recipes_by_duty_and_preserves_counted_options() {
    use erpx_pos_server::public::read::*;
    for (permissions, recipe_visible) in [
        (vec!["pos.configure"], true),
        (vec!["pos.accounting.prepare"], false),
    ] {
        let owned = PosBackofficeOwnedSource {
            catalogue: vec![
                serde_json::json!({"product_id":"product","recipe_json":"[{\"productId\":\"fish\",\"quantityMilli\":50}]","modifiers_json":"[{\"id\":\"extra\",\"quantity\":2,\"ingredients\":[{\"productId\":\"fish\",\"quantityMilli\":10}]}]","version":3}),
            ],
            ..Default::default()
        };
        let source = PosBackofficeExternalSources {
            company_name: "Company".into(),
            products: vec![
                serde_json::json!({"id":"product","company_id":"company","name":"Sushi","price_minor":1095}),
            ],
            ..Default::default()
        };
        let data = assemble_backoffice(
            &backoffice_actor(&permissions),
            PosWorkspaceTab::Settings,
            owned,
            source,
            serde_json::Value::Null,
            false,
        )
        .unwrap();
        let product = &data.products[0];
        assert_eq!(product.get("recipe_json").is_some(), recipe_visible);
        let options: serde_json::Value =
            serde_json::from_str(product["modifiers_json"].as_str().unwrap()).unwrap();
        assert_eq!(options[0]["quantity"], 2);
        assert_eq!(options[0].get("ingredients").is_some(), recipe_visible);
    }
}
#[test]
fn backoffice_rejects_secret_source_payloads_and_unsafe_report_money() {
    use erpx_pos_server::public::read::*;
    for row in [
        serde_json::json!({"payload_json":"secret"}),
        serde_json::json!({"total_minor":9007199254740992_i64}),
    ] {
        let owned = PosBackofficeOwnedSource {
            reports: vec![row],
            ..Default::default()
        };
        assert!(
            assemble_backoffice(
                &backoffice_actor(&["pos.reports"]),
                PosWorkspaceTab::Reports,
                owned,
                PosBackofficeExternalSources {
                    company_name: "Company".into(),
                    ..Default::default()
                },
                serde_json::Value::Null,
                false
            )
            .is_err()
        );
    }
}
#[test]
fn backoffice_and_day_report_http_reject_bad_scope_query_and_preserve_denials() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = PosWorkspaceHttpState::new(vec![target(probe.clone())]).unwrap();
        let headers = headers(&[]);
        assert_eq!(
            state
                .read_backoffice(&headers, "acme", Some("tab=settings"))
                .await
                .status(),
            StatusCode::OK
        );
        for query in [
            "tab=sale",
            "tab=settings&sale=%00",
            "tab=settings&finance=invalid",
            "tab=reports&tab=settings",
        ] {
            assert_eq!(
                state
                    .read_backoffice(&headers, "acme", Some(query))
                    .await
                    .status(),
                StatusCode::UNPROCESSABLE_ENTITY
            );
        }
        assert_eq!(
            state
                .read_day_report(&headers, "acme", Some("branch=branch&date=2026-11-28"))
                .await
                .status(),
            StatusCode::OK
        );
        for query in [
            "branch=branch&date=2026-02-30",
            "branch=branch&date=2026-11-28&date=2026-11-29",
            "branch=branch",
            "branch=branch&date=2026-11-28&company=other",
        ] {
            assert_eq!(
                state
                    .read_day_report(&headers, "acme", Some(query))
                    .await
                    .status(),
                StatusCode::UNPROCESSABLE_ENTITY
            );
        }
        assert_eq!(probe.seen.lock().unwrap().len(), 2);
        let denied = PosWorkspaceHttpState::new(vec![target(Arc::new(Probe {
            fail: Some(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "No current grant.",
            )),
            ..Default::default()
        }))])
        .unwrap();
        assert_eq!(
            denied
                .read_backoffice(&headers, "acme", Some("tab=settings"))
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            denied
                .read_day_report(&headers, "acme", Some("branch=branch&date=2026-11-28"))
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
        let wrong = PosWorkspaceHttpState::new(vec![target(Arc::new(Probe {
            wrong_company: true,
            ..Default::default()
        }))])
        .unwrap();
        assert_eq!(
            wrong
                .read_backoffice(&headers, "acme", Some("tab=settings"))
                .await
                .status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            wrong
                .read_day_report(&headers, "acme", Some("branch=branch&date=2026-11-28"))
                .await
                .status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
    });
}
