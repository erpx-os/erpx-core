use super::*;

pub(super) fn check_local_web_bundle_dir(path: &Path) -> Result<(), &'static str> {
    let meta = fs::symlink_metadata(path).map_err(|_| "LOCAL_WEB_BUNDLE_UNAVAILABLE")?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err("LOCAL_WEB_BUNDLE_UNAVAILABLE");
    }
    for prefix in LOCAL_WEB_BUNDLE_PREFIXES {
        match fs::symlink_metadata(path.join(prefix)) {
            Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {}
            Ok(_) => return Err("LOCAL_WEB_BUNDLE_UNAVAILABLE"),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err("LOCAL_WEB_BUNDLE_UNAVAILABLE"),
        }
    }
    let index = fs::symlink_metadata(path.join("dom").join("index.html"))
        .map_err(|_| "LOCAL_WEB_BUNDLE_UNAVAILABLE")?;
    if !index.is_file() || index.file_type().is_symlink() {
        return Err("LOCAL_WEB_BUNDLE_UNAVAILABLE");
    }
    Ok(())
}

const LOCAL_WEB_BUNDLE_PREFIXES: [&str; 2] = ["blitz", "dom"];

pub(crate) struct LocalWebBundleFormsState {
    pub(crate) dir: std::path::PathBuf,
    pub(crate) hosts: Vec<(String, String)>,
}


pub(crate) fn local_web_bundle_router(
    root: std::path::PathBuf,
    forms_hosts: &[(String, String)],
) -> Result<Router, &'static str> {
    check_local_web_bundle_dir(&root)?;
    let mut router = Router::new();
    for prefix in LOCAL_WEB_BUNDLE_PREFIXES {
        let bundle = Router::new()
            .route(
                &format!("/{prefix}"),
                axum::routing::get(local_web_bundle_index),
            )
            .route(
                &format!("/{prefix}/"),
                axum::routing::get(local_web_bundle_index),
            )
            .route(
                &format!("/{prefix}/{{*path}}"),
                axum::routing::get(local_web_bundle_file),
            )
            .with_state(Arc::new(LocalWebBundleFormsState {
                dir: root.join(prefix),
                hosts: forms_hosts.to_vec(),
            }));
        router = router.merge(bundle);
    }
    let dom_dir = Arc::new(root.join("dom"));
    let support = Router::new()
        .route(
            "/support/{slug}",
            axum::routing::get(local_web_bundle_support_index),
        )
        .route(
            "/support/{slug}/",
            axum::routing::get(local_web_bundle_support_index),
        )
        .route(
            "/support/{slug}/{*path}",
            axum::routing::get(local_web_bundle_support_file),
        )
        .with_state(Arc::new(LocalWebBundleFormsState {
            dir: (*dom_dir).clone(),
            hosts: forms_hosts.to_vec(),
        }));
    router = router.merge(support);
    let forms = Router::new()
        .route(
            "/forms/{holding}/{form}",
            axum::routing::get(local_web_bundle_forms_file),
        )
        .route(
            "/forms/{form}",
            axum::routing::get(local_web_bundle_forms_short_file),
        )
        .with_state(Arc::new(LocalWebBundleFormsState {
            dir: (*dom_dir).clone(),
            hosts: forms_hosts.to_vec(),
        }));
    router = router.merge(forms);
    let pms = Router::new()
        .route(
            "/front/{holding}/{company}/pms/housekeeping/records/{kind}/{id}/overview",
            axum::routing::get(local_web_bundle_pms_file),
        )
        .route(
            "/front/{holding}/{company}/pms/holding/housekeeping/records/{kind}/{id}/overview",
            axum::routing::get(local_web_bundle_pms_file),
        )
        .route(
            "/front/{holding}/{company}/pms/departments/{department}/housekeeping/records/{kind}/{id}/overview",
            axum::routing::get(local_web_bundle_pms_department_file),
        )
        .with_state(Arc::new(LocalWebBundleFormsState {
            dir: (*dom_dir).clone(),
            hosts: forms_hosts.to_vec(),
        }));
    router = router.merge(pms);
    let marketing_candidate = Router::new()
        .route(
            "/dom/holdings/{slug}/customers-sales/marketing/{id}/overview",
            axum::routing::get(local_web_bundle_marketing_candidate_file)
                .head(local_web_bundle_marketing_candidate_file),
        )
        .route(
            "/dom/holdings/{slug}/@record/customers-sales/marketing/{id}/overview",
            axum::routing::get(local_web_bundle_marketing_candidate_file)
                .head(local_web_bundle_marketing_candidate_file),
        )
        .route(
            "/dom/holdings/{slug}/branches/{branch}/customers-sales/marketing/{id}/overview",
            axum::routing::get(local_web_bundle_marketing_candidate_branch_file)
                .head(local_web_bundle_marketing_candidate_branch_file),
        )
        .route(
            "/dom/holdings/{slug}/branches/{branch}/@record/customers-sales/marketing/{id}/overview",
            axum::routing::get(local_web_bundle_marketing_candidate_branch_file)
                .head(local_web_bundle_marketing_candidate_branch_file),
        )
        .route(
            "/dom/holdings/{slug}/departments/{department}/customers-sales/marketing/{id}/overview",
            axum::routing::get(local_web_bundle_marketing_candidate_department_file)
                .head(local_web_bundle_marketing_candidate_department_file),
        )
        .route(
            "/dom/holdings/{slug}/departments/{department}/@record/customers-sales/marketing/{id}/overview",
            axum::routing::get(local_web_bundle_marketing_candidate_department_file)
                .head(local_web_bundle_marketing_candidate_department_file),
        )
        .route(
            "/dom/holdings/{slug}/branches/{branch}/departments/{department}/customers-sales/marketing/{id}/overview",
            axum::routing::get(local_web_bundle_marketing_candidate_scope_file)
                .head(local_web_bundle_marketing_candidate_scope_file),
        )
        .route(
            "/dom/holdings/{slug}/branches/{branch}/departments/{department}/@record/customers-sales/marketing/{id}/overview",
            axum::routing::get(local_web_bundle_marketing_candidate_scope_file)
                .head(local_web_bundle_marketing_candidate_scope_file),
        )
        .with_state(Arc::new(LocalWebBundleFormsState {
            dir: (*dom_dir).clone(),
            hosts: forms_hosts.to_vec(),
        }));
    router = router.merge(marketing_candidate);
    let marketing_landing = Router::new()
        .route(
            "/holdings/{slug}/marketing",
            axum::routing::get(local_web_bundle_marketing_landing_file)
                .head(local_web_bundle_marketing_landing_file),
        )
        .route(
            "/holdings/{slug}/customers-sales/marketing",
            axum::routing::get(local_web_bundle_marketing_landing_file)
                .head(local_web_bundle_marketing_landing_file),
        )
        .route(
            "/holdings/{slug}/@record/marketing",
            axum::routing::get(local_web_bundle_marketing_landing_file)
                .head(local_web_bundle_marketing_landing_file),
        )
        .route(
            "/holdings/{slug}/@record/customers-sales/marketing",
            axum::routing::get(local_web_bundle_marketing_landing_file)
                .head(local_web_bundle_marketing_landing_file),
        )
        .route(
            "/holdings/{slug}/branches/{branch}/marketing",
            axum::routing::get(local_web_bundle_marketing_landing_branch_file)
                .head(local_web_bundle_marketing_landing_branch_file),
        )
        .route(
            "/holdings/{slug}/branches/{branch}/customers-sales/marketing",
            axum::routing::get(local_web_bundle_marketing_landing_branch_file)
                .head(local_web_bundle_marketing_landing_branch_file),
        )
        .route(
            "/holdings/{slug}/branches/{branch}/@record/marketing",
            axum::routing::get(local_web_bundle_marketing_landing_branch_file)
                .head(local_web_bundle_marketing_landing_branch_file),
        )
        .route(
            "/holdings/{slug}/branches/{branch}/@record/customers-sales/marketing",
            axum::routing::get(local_web_bundle_marketing_landing_branch_file)
                .head(local_web_bundle_marketing_landing_branch_file),
        )
        .route(
            "/holdings/{slug}/departments/{department}/marketing",
            axum::routing::get(local_web_bundle_marketing_landing_department_file)
                .head(local_web_bundle_marketing_landing_department_file),
        )
        .route(
            "/holdings/{slug}/departments/{department}/customers-sales/marketing",
            axum::routing::get(local_web_bundle_marketing_landing_department_file)
                .head(local_web_bundle_marketing_landing_department_file),
        )
        .route(
            "/holdings/{slug}/departments/{department}/@record/marketing",
            axum::routing::get(local_web_bundle_marketing_landing_department_file)
                .head(local_web_bundle_marketing_landing_department_file),
        )
        .route(
            "/holdings/{slug}/departments/{department}/@record/customers-sales/marketing",
            axum::routing::get(local_web_bundle_marketing_landing_department_file)
                .head(local_web_bundle_marketing_landing_department_file),
        )
        .route(
            "/holdings/{slug}/branches/{branch}/departments/{department}/marketing",
            axum::routing::get(local_web_bundle_marketing_landing_scope_file)
                .head(local_web_bundle_marketing_landing_scope_file),
        )
        .route(
            "/holdings/{slug}/branches/{branch}/departments/{department}/customers-sales/marketing",
            axum::routing::get(local_web_bundle_marketing_landing_scope_file)
                .head(local_web_bundle_marketing_landing_scope_file),
        )
        .route(
            "/holdings/{slug}/branches/{branch}/departments/{department}/@record/marketing",
            axum::routing::get(local_web_bundle_marketing_landing_scope_file)
                .head(local_web_bundle_marketing_landing_scope_file),
        )
        .route(
            "/holdings/{slug}/branches/{branch}/departments/{department}/@record/customers-sales/marketing",
            axum::routing::get(local_web_bundle_marketing_landing_scope_file)
                .head(local_web_bundle_marketing_landing_scope_file),
        )
        .with_state(Arc::new(LocalWebBundleFormsState {
            dir: (*dom_dir).clone(),
            hosts: forms_hosts.to_vec(),
        }));
    router = router.merge(marketing_landing);
    router = router.merge(crate::sales_order_page::sales_order_page_router(
        root.join("dom"),
        forms_hosts.to_vec(),
    ));
    let finance_receipt = Router::new()
        .route(
            "/holdings/{slug}/finance/documents/sales/receipts",
            axum::routing::get(local_web_bundle_finance_receipt_list_file)
                .head(local_web_bundle_finance_receipt_list_file),
        )
        .route(
            "/holdings/{slug}/finance/documents/sales/receipts/{id}",
            axum::routing::get(local_web_bundle_finance_receipt_file)
                .head(local_web_bundle_finance_receipt_file),
        )
        .route(
            "/holdings/{slug}/branches/{branch}/finance/documents/sales/receipts",
            axum::routing::get(local_web_bundle_finance_receipt_list_branch_file)
                .head(local_web_bundle_finance_receipt_list_branch_file),
        )
        .route(
            "/holdings/{slug}/branches/{branch}/finance/documents/sales/receipts/{id}",
            axum::routing::get(local_web_bundle_finance_receipt_branch_file)
                .head(local_web_bundle_finance_receipt_branch_file),
        )
        .route(
            "/holdings/{slug}/departments/{department}/finance/documents/sales/receipts",
            axum::routing::get(local_web_bundle_finance_receipt_list_department_file)
                .head(local_web_bundle_finance_receipt_list_department_file),
        )
        .route(
            "/holdings/{slug}/departments/{department}/finance/documents/sales/receipts/{id}",
            axum::routing::get(local_web_bundle_finance_receipt_department_file)
                .head(local_web_bundle_finance_receipt_department_file),
        )
        .route(
            "/holdings/{slug}/branches/{branch}/departments/{department}/finance/documents/sales/receipts",
            axum::routing::get(local_web_bundle_finance_receipt_list_scope_file)
                .head(local_web_bundle_finance_receipt_list_scope_file),
        )
        .route(
            "/holdings/{slug}/branches/{branch}/departments/{department}/finance/documents/sales/receipts/{id}",
            axum::routing::get(local_web_bundle_finance_receipt_scope_file)
                .head(local_web_bundle_finance_receipt_scope_file),
        )
        .with_state(Arc::new(LocalWebBundleFormsState {
            dir: root.join("dom"),
            hosts: forms_hosts.to_vec(),
        }));
    router = router.merge(finance_receipt);
    router = router.merge(crate::assets_page::assets_register_page_router(
        root.join("dom"),
        forms_hosts.to_vec(),
    ));
    Ok(router)
}

async fn local_web_bundle_index(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
) -> Response {
    local_web_bundle_serve(&state.dir, "").await
}

async fn local_web_bundle_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    axum::extract::Path(path): axum::extract::Path<String>,
) -> Response {
    let response = local_web_bundle_serve(&state.dir, &path).await;
    if response.status() != StatusCode::NOT_FOUND
        || state.dir.file_name().and_then(|name| name.to_str()) != Some("blitz")
        || uri.path().contains('%')
    {
        return response;
    }
    let Some(entry) = local_web_bundle_blitz_business_entry(&path) else {
        return response;
    };
    if let BlitzBusinessEntry::Holding(slug) | BlitzBusinessEntry::PortalTicket(slug) = entry {
        if !local_web_bundle_registered_host_entry(&state.hosts, &headers, &slug) {
            return response;
        }
    }
    let Some(dom_dir) = state.dir.parent().map(|root| root.join("dom")) else {
        return response;
    };
    local_web_bundle_serve(&dom_dir, "").await
}

async fn local_web_bundle_support_index(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    axum::extract::Path(slug): axum::extract::Path<String>,
) -> Response {
    if local_web_bundle_support_slug(&state.hosts, &headers, &slug) {
        local_web_bundle_serve(&state.dir, "").await
    } else {
        (StatusCode::NOT_FOUND, "Not Found").into_response()
    }
}

async fn local_web_bundle_support_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    axum::extract::Path((slug, path)): axum::extract::Path<(String, String)>,
) -> Response {
    if !local_web_bundle_support_slug(&state.hosts, &headers, &slug) {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    if local_web_bundle_support_entry(&path) {
        local_web_bundle_serve(&state.dir, "").await
    } else {
        local_web_bundle_serve(&state.dir, &path).await
    }
}

fn local_web_bundle_support_slug(
    hosts: &[(String, String)],
    headers: &axum::http::HeaderMap,
    slug: &str,
) -> bool {
    slug == "local" || local_web_bundle_registered_host_entry(hosts, headers, slug)
}

async fn local_web_bundle_forms_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    axum::extract::Path((holding, form)): axum::extract::Path<(String, String)>,
) -> Response {
    if local_web_bundle_forms_long_entry(&state.hosts, &headers, &holding, &form) {
        local_web_bundle_serve(&state.dir, "").await
    } else {
        (StatusCode::NOT_FOUND, "Not Found").into_response()
    }
}

async fn local_web_bundle_forms_short_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    axum::extract::Path(form): axum::extract::Path<String>,
) -> Response {
    if local_web_bundle_forms_short_entry(&state.hosts, &headers, &form) {
        local_web_bundle_serve(&state.dir, "").await
    } else {
        (StatusCode::NOT_FOUND, "Not Found").into_response()
    }
}

async fn local_web_bundle_pms_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    axum::extract::Path((holding, company, kind, id)): axum::extract::Path<(
        String,
        String,
        String,
        String,
    )>,
) -> Response {
    if local_web_bundle_pms_entry(&state.hosts, &headers, &holding, &company, None, &kind, &id) {
        local_web_bundle_serve(&state.dir, "").await
    } else {
        (StatusCode::NOT_FOUND, "Not Found").into_response()
    }
}

async fn local_web_bundle_pms_department_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    axum::extract::Path((holding, company, department, kind, id)): axum::extract::Path<(
        String,
        String,
        String,
        String,
        String,
    )>,
) -> Response {
    if local_web_bundle_pms_entry(
        &state.hosts,
        &headers,
        &holding,
        &company,
        Some(&department),
        &kind,
        &id,
    ) {
        local_web_bundle_serve(&state.dir, "").await
    } else {
        (StatusCode::NOT_FOUND, "Not Found").into_response()
    }
}

fn local_web_bundle_pms_entry(
    hosts: &[(String, String)],
    headers: &axum::http::HeaderMap,
    holding: &str,
    company: &str,
    department: Option<&str>,
    kind: &str,
    id: &str,
) -> bool {
    local_web_bundle_registered_host_entry(hosts, headers, holding)
        && local_web_bundle_forms_entry(holding, company)
        && local_web_bundle_pms_segment(company)
        && department.is_none_or(local_web_bundle_pms_segment)
        && matches!(
            kind,
            "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        )
        && local_web_bundle_pms_segment(id)
}

pub(crate) fn local_web_bundle_registered_host_entry(
    hosts: &[(String, String)],
    headers: &axum::http::HeaderMap,
    holding: &str,
) -> bool {
    let mut values = headers.get_all(header::HOST).iter();
    let host = match (values.next(), values.next()) {
        (Some(value), None) => value.to_str().ok(),
        _ => None,
    };
    let Some(host) = host else {
        return false;
    };
    let mut slugs = hosts
        .iter()
        .filter(|(registered, _)| registered.as_str() == host)
        .map(|(_, slug)| slug.as_str());
    let Some(slug) = slugs.next() else {
        return false;
    };
    slug == holding && slugs.all(|other| other == slug)
}

pub(crate) fn local_web_bundle_page_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

pub(crate) async fn local_web_bundle_page_serve(
    state: &LocalWebBundleFormsState,
    headers: &axum::http::HeaderMap,
    slug: &str,
    branch: Option<&str>,
    department: Option<&str>,
    id_valid: bool,
) -> Response {
    if id_valid
        && local_web_bundle_page_slug(slug)
        && branch.is_none_or(local_web_bundle_page_slug)
        && department.is_none_or(local_web_bundle_page_slug)
        && local_web_bundle_registered_host_entry(&state.hosts, headers, slug)
    {
        local_web_bundle_serve(&state.dir, "").await
    } else {
        (StatusCode::NOT_FOUND, "Not Found").into_response()
    }
}

fn local_web_bundle_finance_receipt_id(id: &str) -> bool {
    id.trim() == id
        && !id.is_empty()
        && id.len() <= 128
        && id != "."
        && id != ".."
        && id.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
}

async fn local_web_bundle_finance_receipt_list_page(
    state: &Arc<LocalWebBundleFormsState>,
    headers: &axum::http::HeaderMap,
    uri: &axum::http::Uri,
    slug: &str,
    branch: Option<&str>,
    department: Option<&str>,
) -> Response {
    let valid = !uri.path().contains('%');
    local_web_bundle_page_serve(state, headers, slug, branch, department, valid).await
}

async fn local_web_bundle_finance_receipt_page(
    state: &Arc<LocalWebBundleFormsState>,
    headers: &axum::http::HeaderMap,
    uri: &axum::http::Uri,
    slug: &str,
    branch: Option<&str>,
    department: Option<&str>,
    id: &str,
) -> Response {
    let valid = !uri.path().contains('%') && local_web_bundle_finance_receipt_id(id);
    local_web_bundle_page_serve(state, headers, slug, branch, department, valid).await
}

async fn local_web_bundle_finance_receipt_list_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    axum::extract::Path(slug): axum::extract::Path<String>,
) -> Response {
    local_web_bundle_finance_receipt_list_page(&state, &headers, &uri, &slug, None, None).await
}

async fn local_web_bundle_finance_receipt_list_branch_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    axum::extract::Path((slug, branch)): axum::extract::Path<(String, String)>,
) -> Response {
    local_web_bundle_finance_receipt_list_page(
        &state,
        &headers,
        &uri,
        &slug,
        Some(&branch),
        None,
    )
    .await
}

async fn local_web_bundle_finance_receipt_list_department_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    axum::extract::Path((slug, department)): axum::extract::Path<(String, String)>,
) -> Response {
    local_web_bundle_finance_receipt_list_page(
        &state,
        &headers,
        &uri,
        &slug,
        None,
        Some(&department),
    )
    .await
}

async fn local_web_bundle_finance_receipt_list_scope_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    axum::extract::Path((slug, branch, department)): axum::extract::Path<(
        String,
        String,
        String,
    )>,
) -> Response {
    local_web_bundle_finance_receipt_list_page(
        &state,
        &headers,
        &uri,
        &slug,
        Some(&branch),
        Some(&department),
    )
    .await
}

async fn local_web_bundle_finance_receipt_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    axum::extract::Path((slug, id)): axum::extract::Path<(String, String)>,
) -> Response {
    local_web_bundle_finance_receipt_page(&state, &headers, &uri, &slug, None, None, &id).await
}

async fn local_web_bundle_finance_receipt_branch_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    axum::extract::Path((slug, branch, id)): axum::extract::Path<(String, String, String)>,
) -> Response {
    local_web_bundle_finance_receipt_page(
        &state,
        &headers,
        &uri,
        &slug,
        Some(&branch),
        None,
        &id,
    )
    .await
}

async fn local_web_bundle_finance_receipt_department_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    axum::extract::Path((slug, department, id)): axum::extract::Path<(
        String,
        String,
        String,
    )>,
) -> Response {
    local_web_bundle_finance_receipt_page(
        &state,
        &headers,
        &uri,
        &slug,
        None,
        Some(&department),
        &id,
    )
    .await
}

async fn local_web_bundle_finance_receipt_scope_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    axum::extract::Path((slug, branch, department, id)): axum::extract::Path<(
        String,
        String,
        String,
        String,
    )>,
) -> Response {
    local_web_bundle_finance_receipt_page(
        &state,
        &headers,
        &uri,
        &slug,
        Some(&branch),
        Some(&department),
        &id,
    )
    .await
}

fn local_web_bundle_marketing_candidate_id(id: &str) -> bool {
    id.trim() == id
        && !id.is_empty()
        && id != "."
        && id != ".."
        && id.chars().count() <= 200
        && !id.contains('/')
        && !id.contains('\\')
        && !id.contains('%')
        && !id.chars().any(|ch| ch.is_control() || ch.is_whitespace())
}

async fn local_web_bundle_marketing_candidate_page(
    state: &Arc<LocalWebBundleFormsState>,
    headers: &axum::http::HeaderMap,
    uri: &axum::http::Uri,
    raw_query: Option<&str>,
    slug: &str,
    branch: Option<&str>,
    department: Option<&str>,
    id: &str,
) -> Response {
    let valid = raw_query == Some("product=sales")
        && !uri.path().contains('%')
        && id != "records"
        && local_web_bundle_marketing_candidate_id(id);
    local_web_bundle_page_serve(state, headers, slug, branch, department, valid).await
}

async fn local_web_bundle_marketing_candidate_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    axum::extract::RawQuery(raw_query): axum::extract::RawQuery,
    axum::extract::Path((slug, id)): axum::extract::Path<(String, String)>,
) -> Response {
    local_web_bundle_marketing_candidate_page(
        &state,
        &headers,
        &uri,
        raw_query.as_deref(),
        &slug,
        None,
        None,
        &id,
    )
    .await
}

async fn local_web_bundle_marketing_candidate_branch_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    axum::extract::RawQuery(raw_query): axum::extract::RawQuery,
    axum::extract::Path((slug, branch, id)): axum::extract::Path<(String, String, String)>,
) -> Response {
    local_web_bundle_marketing_candidate_page(
        &state,
        &headers,
        &uri,
        raw_query.as_deref(),
        &slug,
        Some(&branch),
        None,
        &id,
    )
    .await
}

async fn local_web_bundle_marketing_candidate_department_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    axum::extract::RawQuery(raw_query): axum::extract::RawQuery,
    axum::extract::Path((slug, department, id)): axum::extract::Path<(String, String, String)>,
) -> Response {
    local_web_bundle_marketing_candidate_page(
        &state,
        &headers,
        &uri,
        raw_query.as_deref(),
        &slug,
        None,
        Some(&department),
        &id,
    )
    .await
}

async fn local_web_bundle_marketing_candidate_scope_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    axum::extract::RawQuery(raw_query): axum::extract::RawQuery,
    axum::extract::Path((slug, branch, department, id)): axum::extract::Path<(
        String,
        String,
        String,
        String,
    )>,
) -> Response {
    local_web_bundle_marketing_candidate_page(
        &state,
        &headers,
        &uri,
        raw_query.as_deref(),
        &slug,
        Some(&branch),
        Some(&department),
        &id,
    )
    .await
}

async fn local_web_bundle_marketing_landing_page(
    state: &Arc<LocalWebBundleFormsState>,
    headers: &axum::http::HeaderMap,
    uri: &axum::http::Uri,
    slug: &str,
    branch: Option<&str>,
    department: Option<&str>,
) -> Response {
    let valid = !uri.path().contains('%');
    local_web_bundle_page_serve(state, headers, slug, branch, department, valid).await
}

async fn local_web_bundle_marketing_landing_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    axum::extract::Path(slug): axum::extract::Path<String>,
) -> Response {
    local_web_bundle_marketing_landing_page(&state, &headers, &uri, &slug, None, None).await
}

async fn local_web_bundle_marketing_landing_branch_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    axum::extract::Path((slug, branch)): axum::extract::Path<(String, String)>,
) -> Response {
    local_web_bundle_marketing_landing_page(
        &state,
        &headers,
        &uri,
        &slug,
        Some(&branch),
        None,
    )
    .await
}

async fn local_web_bundle_marketing_landing_department_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    axum::extract::Path((slug, department)): axum::extract::Path<(String, String)>,
) -> Response {
    local_web_bundle_marketing_landing_page(
        &state,
        &headers,
        &uri,
        &slug,
        None,
        Some(&department),
    )
    .await
}

async fn local_web_bundle_marketing_landing_scope_file(
    axum::extract::State(state): axum::extract::State<Arc<LocalWebBundleFormsState>>,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    axum::extract::Path((slug, branch, department)): axum::extract::Path<(
        String,
        String,
        String,
    )>,
) -> Response {
    local_web_bundle_marketing_landing_page(
        &state,
        &headers,
        &uri,
        &slug,
        Some(&branch),
        Some(&department),
    )
    .await
}

fn local_web_bundle_pms_segment(segment: &str) -> bool {
    segment.trim() == segment
        && !segment.is_empty()
        && segment != "."
        && segment != ".."
        && segment.chars().count() <= 100
        && !segment.contains('/')
        && !segment.contains('\\')
        && !segment.chars().any(|ch| ch.is_control() || ch.is_whitespace())
}

fn local_web_bundle_forms_short_entry(
    hosts: &[(String, String)],
    headers: &axum::http::HeaderMap,
    form: &str,
) -> bool {
    let mut values = headers.get_all(header::HOST).iter();
    let host = match (values.next(), values.next()) {
        (Some(value), None) => value.to_str().ok(),
        _ => None,
    };
    let Some(host) = host else {
        return false;
    };
    let mut slugs = hosts
        .iter()
        .filter(|(registered, _)| registered.as_str() == host)
        .map(|(_, slug)| slug.as_str());
    let Some(slug) = slugs.next() else {
        return false;
    };
    slugs.all(|other| other == slug)
        && local_web_bundle_forms_entry(slug, form)
        && !hosts.iter().any(|(_, registered)| registered == form)
}

fn local_web_bundle_forms_long_entry(
    hosts: &[(String, String)],
    headers: &axum::http::HeaderMap,
    holding: &str,
    form: &str,
) -> bool {
    local_web_bundle_forms_entry(holding, form)
        && (hosts.is_empty()
            || local_web_bundle_registered_host_entry(hosts, headers, holding)
            || (headers.get_all(header::HOST).iter().next().is_none()
                && hosts.iter().any(|(_, slug)| slug == holding)))
}

fn local_web_bundle_forms_entry(holding: &str, form: &str) -> bool {
    !holding.is_empty()
        && holding.len() <= 128
        && holding.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
        && !form.is_empty()
        && form.len() <= 200
        && form != "."
        && form != ".."
        && form.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-')
        })
}

fn local_web_bundle_support_entry(path: &str) -> bool {
    let trimmed = path.trim_matches('/');
    if trimmed == "desk-new" {
        return true;
    }
    let mut parts = trimmed.split('/');
    let (kind, id) = match (parts.next(), parts.next(), parts.next()) {
        (Some(kind), Some(id), None) => (kind, id),
        _ => return false,
    };
    matches!(
        kind,
        "ticket" | "desk" | "case" | "incident" | "session" | "portal"
    ) && !id.is_empty()
        && id.chars().count() <= 200
        && id.trim() == id
        && !id.chars().any(|ch| ch.is_control() || ch.is_whitespace())
}

fn local_web_bundle_dom_ticket_entry(dir: &Path, trimmed: &str) -> bool {
    if dir.file_name().and_then(|name| name.to_str()) != Some("dom") {
        return false;
    }
    let mut parts = trimmed.split('/');
    let slug = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some("customer-portal"), Some(slug), Some("tickets"), None) => slug,
        _ => return false,
    };
    !slug.is_empty()
        && slug.len() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

enum BlitzBusinessEntry<'a> {
    Holding(&'a str),
    PortalTicket(&'a str),
}

fn local_web_bundle_blitz_business_entry(path: &str) -> Option<BlitzBusinessEntry<'_>> {
    let trimmed = path.trim_matches('/');
    if trimmed.is_empty()
        || trimmed.contains('\\')
        || trimmed.contains('%')
        || trimmed
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return None;
    }
    let segments: Vec<&str> = trimmed.split('/').collect();
    if segments.len() > 32
        || segments.iter().any(|segment| {
            segment.is_empty()
                || *segment == "."
                || *segment == ".."
                || segment.trim() != *segment
                || segment.chars().count() > 200
        })
    {
        return None;
    }
    let last = segments.last().copied().unwrap_or_default();
    if last
        .rsplit_once('.')
        .is_some_and(|(name, extension)| !name.is_empty() && !extension.is_empty())
    {
        return None;
    }
    match segments.as_slice() {
        ["customer-portal", slug, "tickets"] if local_web_bundle_page_slug(slug) => {
            Some(BlitzBusinessEntry::PortalTicket(slug))
        }
        ["holdings", slug, ..] if segments.len() >= 3 && local_web_bundle_page_slug(slug) => {
            Some(BlitzBusinessEntry::Holding(slug))
        }
        _ => None,
    }
}

pub(crate) async fn local_web_bundle_serve(dir: &Path, raw_path: &str) -> Response {
    let not_found = || (StatusCode::NOT_FOUND, "Not Found").into_response();
    if raw_path.contains('\\') || raw_path.chars().any(char::is_control) {
        return not_found();
    }
    let trimmed = raw_path.trim_matches('/');
    let mut target = dir.to_path_buf();
    if !trimmed.is_empty() {
        for segment in trimmed.split('/') {
            if segment.is_empty() || segment == "." || segment == ".." {
                return not_found();
            }
            target.push(segment);
        }
    }
    let root = match tokio::fs::canonicalize(dir).await {
        Ok(root) => root,
        Err(_) => return not_found(),
    };
    let resolved = match tokio::fs::canonicalize(&target).await {
        Ok(resolved) if resolved.starts_with(&root) => resolved,
        _ if local_web_bundle_dom_ticket_entry(dir, trimmed) => {
            match tokio::fs::canonicalize(root.join("index.html")).await {
                Ok(index) if index.starts_with(&root) => index,
                _ => return not_found(),
            }
        }
        _ => return not_found(),
    };
    let file = if resolved.is_dir() {
        match tokio::fs::canonicalize(resolved.join("index.html")).await {
            Ok(index) if index.starts_with(&root) => index,
            _ => return not_found(),
        }
    } else {
        resolved
    };
    let bytes = match tokio::fs::read(&file).await {
        Ok(bytes) => bytes,
        Err(_) => return not_found(),
    };
    let mut response = bytes.into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(local_web_bundle_content_type(&file)),
    );
    if local_web_bundle_no_cache(&file) {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    }
    response
}

fn local_web_bundle_no_cache(path: &Path) -> bool {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(extension.as_str(), "html" | "htm" | "js" | "mjs" | "wasm")
}

fn local_web_bundle_content_type(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "wasm" => "application/wasm",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "txt" => "text/plain; charset=utf-8",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod local_web_bundle_tests {
    use super::*;
    use tower::ServiceExt;

    fn bundle_root() -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "erpx-web-bundle-test-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(root.join("blitz/assets")).unwrap();
        fs::create_dir_all(root.join("dom/assets")).unwrap();
        fs::write(root.join("blitz/index.html"), "<html>blitz index</html>").unwrap();
        fs::write(root.join("blitz/assets/app.js"), "console.log(1)").unwrap();
        fs::write(root.join("dom/index.html"), "<html>dom index</html>").unwrap();
        fs::write(root.join("dom/assets/app.js"), "console.log(2)").unwrap();
        fs::write(root.join("dom/assets/app.wasm"), b"\0asm").unwrap();
        fs::write(root.join("secret.txt"), "secret").unwrap();
        root
    }

    fn local_document() -> serde_json::Value {
        serde_json::json!({
            "version": 1,
            "mode": "local",
            "transport": "direct-loopback",
            "listen": "127.0.0.1:3320",
            "dataHome": "/Users/tester/Library/Application Support/ERPX Local",
            "database": {"url": "postgres://erpx_local_main_app:synthetic@127.0.0.1:5432/erpx_local_main"},
            "holdingDatabase": {"url": "postgres://erpx_local_holding_app:synthetic@127.0.0.1:5432/erpx_local_holding"}
        })
    }

    #[test]
    fn local_document_accepts_an_absolute_web_bundle_dir_only() {
        let root = bundle_root();
        let mut document = local_document();
        document["webBundleDir"] = root.to_str().unwrap().into();
        let parsed = LocalApiConfiguration::parse(&document.to_string()).unwrap();
        assert_eq!(parsed.web_bundle_dir(), Some(root.as_path()));
        for raw in ["relative/bundle", "", "~/bundle"] {
            let mut document = local_document();
            document["webBundleDir"] = raw.into();
            assert_eq!(
                LocalApiConfiguration::parse(&document.to_string()).err(),
                Some("LOCAL_WEB_BUNDLE_CONFIGURATION_INVALID"),
                "{raw}"
            );
        }
        let parsed = LocalApiConfiguration::parse(&local_document().to_string()).unwrap();
        assert_eq!(parsed.web_bundle_dir(), None);
        let _ = fs::remove_dir_all(&root);
    }

    fn development_document() -> serde_json::Value {
        let database = |name: &str| {
            serde_json::json!({"url":format!("postgres://{name}_app:synthetic@127.0.0.1:5432/{name}"),"direct":true})
        };
        serde_json::json!({"version":1,"mode":"development","transport":"direct-loopback","listen":"127.0.0.1:43117","accountHost":"account.example.test","requireEmailVerification":true,"passwordWorkers":1,"maximumRequests":8,"requestTimeoutMs":5000,"control":database("erpx_dev_control"),"holdings":[{"holdingId":"h001","slug":"acme","host":"acme.example.test","writeBinding":"HOLDING_H001_DB","readBinding":"HOLDING_H001_READ_DB","filesBinding":"HOLDING_H001_FILES","database":database("erpx_dev_h001_write")},{"holdingId":"h002","slug":"northstar","host":"northstar.example.test","writeBinding":"HOLDING_H002_DB","readBinding":"HOLDING_H002_READ_DB","filesBinding":"HOLDING_H002_FILES","database":database("erpx_dev_h002_write")}]})
    }

    #[test]
    fn development_document_accepts_an_absolute_web_bundle_dir_only() {
        let root = bundle_root();
        let mut document = development_document();
        document["webBundleDir"] = root.to_str().unwrap().into();
        let parsed = DevelopmentApiConfiguration::parse(&document.to_string()).unwrap();
        assert_eq!(parsed.web_bundle_dir(), Some(root.as_path()));
        for raw in ["relative/bundle", "", "~/bundle"] {
            let mut document = development_document();
            document["webBundleDir"] = raw.into();
            assert_eq!(
                DevelopmentApiConfiguration::parse(&document.to_string()).err(),
                Some("LOCAL_WEB_BUNDLE_CONFIGURATION_INVALID"),
                "{raw}"
            );
        }
        let parsed = DevelopmentApiConfiguration::parse(&development_document().to_string()).unwrap();
        assert_eq!(parsed.web_bundle_dir(), None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn non_development_profiles_reject_web_bundle_dir() {
        let root = bundle_root();
        let mut document = development_document();
        document["webBundleDir"] = root.to_str().unwrap().into();
        assert_eq!(
            DevelopmentApiConfiguration::parse_production(&document.to_string()).err(),
            Some("LOCAL_WEB_BUNDLE_CONFIGURATION_INVALID")
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_or_non_directory_web_bundle_dir_is_refused() {
        let root = bundle_root();
        assert_eq!(
            check_local_web_bundle_dir(&root.join("absent")),
            Err("LOCAL_WEB_BUNDLE_UNAVAILABLE")
        );
        assert_eq!(
            check_local_web_bundle_dir(&root.join("secret.txt")),
            Err("LOCAL_WEB_BUNDLE_UNAVAILABLE")
        );
        assert_eq!(check_local_web_bundle_dir(&root), Ok(()));
        assert_eq!(
            local_web_bundle_router(root.join("absent"), &[]).err(),
            Some("LOCAL_WEB_BUNDLE_UNAVAILABLE")
        );
        let _ = fs::remove_dir_all(&root);
        let incomplete = bundle_root();
        fs::remove_file(incomplete.join("dom/index.html")).unwrap();
        assert_eq!(
            check_local_web_bundle_dir(&incomplete),
            Err("LOCAL_WEB_BUNDLE_UNAVAILABLE")
        );
        assert_eq!(
            local_web_bundle_router(incomplete.clone(), &[]).err(),
            Some("LOCAL_WEB_BUNDLE_UNAVAILABLE")
        );
        let _ = fs::remove_dir_all(&incomplete);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn local_web_bundle_rejects_symlinked_subdirectories_and_files() {
        let root = bundle_root();
        let outside = bundle_root();
        fs::remove_dir_all(root.join("dom")).unwrap();
        std::os::unix::fs::symlink(outside.join("dom"), root.join("dom")).unwrap();
        assert_eq!(
            check_local_web_bundle_dir(&root),
            Err("LOCAL_WEB_BUNDLE_UNAVAILABLE")
        );
        assert_eq!(
            local_web_bundle_router(root.clone(), &[]).err(),
            Some("LOCAL_WEB_BUNDLE_UNAVAILABLE")
        );
        let _ = fs::remove_dir_all(&root);
        let linked = bundle_root();
        fs::remove_file(linked.join("dom/index.html")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret.txt"), linked.join("dom/index.html"))
            .unwrap();
        assert_eq!(
            check_local_web_bundle_dir(&linked),
            Err("LOCAL_WEB_BUNDLE_UNAVAILABLE")
        );
        assert_eq!(
            local_web_bundle_router(linked.clone(), &[]).err(),
            Some("LOCAL_WEB_BUNDLE_UNAVAILABLE")
        );
        let _ = fs::remove_dir_all(&linked);
        let _ = fs::remove_dir_all(&outside);
    }

    async fn get(router: &Router, uri: &str) -> (StatusCode, String, String) {
        let response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .uri(uri)
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, content_type, String::from_utf8_lossy(&bytes).into_owned())
    }

    async fn cache_control(router: &Router, uri: &str) -> (StatusCode, String) {
        let response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .uri(uri)
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let value = response
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        (response.status(), value)
    }

    #[tokio::test]
    async fn local_web_bundle_serves_blitz_and_dom_indexes_and_assets() {
        let root = bundle_root();
        let router = local_web_bundle_router(root.clone(), &[]).unwrap();
        let (status, content_type, body) = get(&router, "/blitz").await;
        assert_eq!(status, StatusCode::OK);
        assert!(content_type.starts_with("text/html"), "{content_type}");
        assert!(body.contains("blitz index"), "{body}");
        let (status, _, body) = get(&router, "/blitz/").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("blitz index"), "{body}");
        let (status, content_type, body) = get(&router, "/blitz/assets/app.js").await;
        assert_eq!(status, StatusCode::OK);
        assert!(content_type.starts_with("text/javascript"), "{content_type}");
        assert!(body.contains("console.log"), "{body}");
        let (status, _, body) = get(&router, "/dom").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        let (status, content_type, body) = get(&router, "/dom/").await;
        assert_eq!(status, StatusCode::OK);
        assert!(content_type.starts_with("text/html"), "{content_type}");
        assert!(body.contains("dom index"), "{body}");
        let (status, value) = cache_control(&router, "/dom/").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value, "no-cache");
        let (status, content_type, _) = get(&router, "/dom/assets/app.wasm").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(content_type, "application/wasm");
        let (status, value) = cache_control(&router, "/dom/assets/app.js").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value, "no-cache");
        let (status, content_type, body) =
            get(&router, "/dom/customer-portal/local/tickets").await;
        assert_eq!(status, StatusCode::OK);
        assert!(content_type.starts_with("text/html"), "{content_type}");
        assert!(body.contains("dom index"), "{body}");
        let (status, _, body) =
            get(&router, "/dom/customer-portal/local/tickets?ticket=bind-1").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        let (status, _, _) = get(&router, "/blitz/customer-portal/local/tickets").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        for uri in [
            "/support/local",
            "/support/local/",
            "/support/local/ticket/supbrowser-desk-1",
            "/support/local/desk-new?kind=service",
            "/support/local/desk/req-1",
            "/support/local/case/case-1",
            "/support/local/incident/inc-1",
            "/support/local/session/ses-1",
            "/support/local/portal/por-1",
        ] {
            let (status, content_type, body) = get(&router, uri).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(content_type.starts_with("text/html"), "{uri} {content_type}");
            assert!(body.contains("dom index"), "{uri} {body}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn local_web_bundle_serves_forms_document_for_valid_entry_only() {
        let root = bundle_root();
        let router = local_web_bundle_router(root.clone(), &[]).unwrap();
        for uri in [
            "/forms/acme/form-1",
            "/forms/acme/form-1?renderer=self",
            "/forms/h001/form.2:3",
            "/forms/contact/extra",
        ] {
            let (status, content_type, body) = get(&router, uri).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(content_type.starts_with("text/html"), "{uri} {content_type}");
            assert!(body.contains("dom index"), "{uri} {body}");
        }
        for uri in [
            "/forms",
            "/forms/acme",
            "/forms/acme/form-1/",
            "/forms/acme/form-1/extra",
            "/forms/Acme/form-1",
            "/forms/acme/form%201",
            "/forms/%2e%2e/form-1",
            "/forms/acme/%2e%2e",
            "/forms//form-1",
            "/formsx/acme/form-1",
        ] {
            let (status, _, _) = get(&router, uri).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        }
        let response = router
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/forms/acme/form-1")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let _ = fs::remove_dir_all(&root);
    }

    async fn get_with_hosts(
        router: &Router,
        uri: &str,
        hosts: &[&str],
    ) -> (StatusCode, String, String) {
        let mut builder = axum::http::Request::builder().uri(uri);
        for host in hosts {
            builder = builder.header("host", *host);
        }
        let response = router
            .clone()
            .oneshot(builder.body(axum::body::Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, content_type, String::from_utf8_lossy(&bytes).into_owned())
    }

    #[tokio::test]
    async fn local_web_bundle_serves_short_forms_document_only_on_exact_registered_host() {
        let root = bundle_root();
        let hosts: Vec<(String, String)> = [
            ("acme.jesadakorn.com", "acme"),
            ("northstar.jesadakorn.com", "northstar"),
            ("amb.example.test", "acme"),
            ("amb.example.test", "northstar"),
        ]
        .iter()
        .map(|(host, slug)| (host.to_string(), slug.to_string()))
        .collect();
        let router = local_web_bundle_router(root.clone(), &hosts).unwrap();
        for (uri, host) in [
            ("/forms/contact", "acme.jesadakorn.com"),
            ("/forms/contact?renderer=self", "acme.jesadakorn.com"),
            ("/forms/form.2:3", "northstar.jesadakorn.com"),
        ] {
            let (status, content_type, body) = get_with_hosts(&router, uri, &[host]).await;
            assert_eq!(status, StatusCode::OK, "{uri} {host}");
            assert!(content_type.starts_with("text/html"), "{uri} {host} {content_type}");
            assert!(body.contains("dom index"), "{uri} {host} {body}");
        }
        let (status, _, body) = get(&router, "/forms/acme/form-1").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        let (status, _, body) =
            get_with_hosts(&router, "/forms/acme/contact", &["acme.jesadakorn.com"]).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        let (status, _, body) = get_with_hosts(
            &router,
            "/forms/northstar/form-1",
            &["northstar.jesadakorn.com"],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        let (status, _, body) = get(&router, "/forms/northstar/form-1").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        for (uri, present) in [
            ("/forms/contact", vec![]),
            ("/forms/contact", vec!["unknown.example.test"]),
            ("/forms/contact", vec!["ACME.jesadakorn.com"]),
            ("/forms/contact", vec!["acme.jesadakorn.com:443"]),
            (
                "/forms/contact",
                vec!["acme.jesadakorn.com", "northstar.jesadakorn.com"],
            ),
            ("/forms/contact", vec!["amb.example.test"]),
            ("/forms/acme", vec!["acme.jesadakorn.com"]),
            ("/forms/northstar", vec!["acme.jesadakorn.com"]),
            ("/forms/%2e%2e", vec!["acme.jesadakorn.com"]),
            ("/forms/form%201", vec!["acme.jesadakorn.com"]),
            ("/forms/contact/", vec!["acme.jesadakorn.com"]),
            ("/forms/contact/extra", vec!["acme.jesadakorn.com"]),
            ("/forms/contact/extra", vec![]),
            ("/forms/unknown/form-1", vec!["acme.jesadakorn.com"]),
            (
                "/forms/contact/contact",
                vec!["northstar.jesadakorn.com"],
            ),
            ("/forms/northstar/form-1", vec!["acme.jesadakorn.com"]),
            ("/forms/acme/form-1", vec!["northstar.jesadakorn.com"]),
            ("/forms/acme/form-1", vec!["unknown.example.test"]),
            ("/forms/acme/form-1", vec!["ACME.jesadakorn.com"]),
            ("/forms/acme/form-1", vec!["acme.jesadakorn.com:443"]),
            (
                "/forms/acme/form-1",
                vec!["acme.jesadakorn.com", "acme.jesadakorn.com"],
            ),
            ("/forms/acme/form-1", vec!["amb.example.test"]),
            ("/forms/unknown/form-1", vec![]),
        ] {
            let (status, _, _) = get_with_hosts(&router, uri, &present).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {present:?}");
        }
        let response = router
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/forms/contact")
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn local_web_bundle_serves_front_pms_record_only_on_exact_registered_host() {
        let root = bundle_root();
        let hosts: Vec<(String, String)> = [
            ("acme.jesadakorn.com", "acme"),
            ("northstar.jesadakorn.com", "northstar"),
            ("amb.example.test", "acme"),
            ("amb.example.test", "northstar"),
        ]
        .iter()
        .map(|(host, slug)| (host.to_string(), slug.to_string()))
        .collect();
        let router = local_web_bundle_router(root.clone(), &hosts).unwrap();
        for uri in [
            "/front/acme/co1/pms/housekeeping/records/pms_record/t1/overview",
            "/front/acme/co1/pms/housekeeping/records/pms_entry/e1/overview",
            "/front/acme/co1/pms/housekeeping/records/pms_hotel_sources/h1/overview?x=1",
            "/front/acme/co1/pms/holding/housekeeping/records/pms_record/t1/overview",
            "/front/acme/co1/pms/departments/dp1/housekeeping/records/pms_hotel_record/h1/overview",
        ] {
            let (status, content_type, body) =
                get_with_hosts(&router, uri, &["acme.jesadakorn.com"]).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(content_type.starts_with("text/html"), "{uri} {content_type}");
            assert!(body.contains("dom index"), "{uri} {body}");
        }
        let (status, _, body) = get_with_hosts(
            &router,
            "/front/northstar/co1/pms/housekeeping/records/pms_record/t1/overview",
            &["northstar.jesadakorn.com"],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        let record = "/front/acme/co1/pms/housekeeping/records/pms_record/t1/overview";
        for (uri, present) in [
            (record, vec![]),
            (record, vec!["northstar.jesadakorn.com"]),
            (
                "/front/northstar/co1/pms/housekeeping/records/pms_record/t1/overview",
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/front/other/co1/pms/housekeeping/records/pms_record/t1/overview",
                vec!["acme.jesadakorn.com"],
            ),
            (record, vec!["unknown.example.test"]),
            (record, vec!["ACME.jesadakorn.com"]),
            (record, vec!["acme.jesadakorn.com:443"]),
            (
                record,
                vec!["acme.jesadakorn.com", "northstar.jesadakorn.com"],
            ),
            (record, vec!["amb.example.test"]),
            (
                "/front/acme/co1/pms/housekeeping/records/pms_record/t1/details",
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/front/acme/co1/pms/housekeeping/records/pms_unknown/t1/overview",
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/front/acme/co1/pos/housekeeping/records/pms_record/t1/overview",
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/front/acme/co1/pms/housekeeping/records/pms_record/%2e%2e/overview",
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/front/acme/co1/pms/housekeeping/records/pms_record/a%2f1/overview",
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/front/acme//pms/housekeeping/records/pms_record/t1/overview",
                vec!["acme.jesadakorn.com"],
            ),
            ("/front/acme/co1/pms/housekeeping", vec!["acme.jesadakorn.com"]),
            (
                "/front/acme/co1/pms/housekeeping/records/pms_record/t1/overview/extra",
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/front/Acme/co1/pms/housekeeping/records/pms_record/t1/overview",
                vec!["acme.jesadakorn.com"],
            ),
        ] {
            let (status, _, _) = get_with_hosts(&router, uri, &present).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {present:?}");
        }
        let unscoped = local_web_bundle_router(root.clone(), &[]).unwrap();
        let (status, _, _) =
            get_with_hosts(&unscoped, record, &["acme.jesadakorn.com"]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let response = router
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri(record)
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn local_web_bundle_serves_support_document_only_on_exact_registered_host() {
        let root = bundle_root();
        let hosts: Vec<(String, String)> = [
            ("acme.jesadakorn.com", "acme"),
            ("northstar.jesadakorn.com", "northstar"),
            ("amb.example.test", "acme"),
            ("amb.example.test", "northstar"),
        ]
        .iter()
        .map(|(host, slug)| (host.to_string(), slug.to_string()))
        .collect();
        let router = local_web_bundle_router(root.clone(), &hosts).unwrap();
        for uri in [
            "/support/acme",
            "/support/acme/",
            "/support/acme/desk-new?kind=service",
            "/support/acme/ticket/t1",
            "/support/acme/desk/req-1",
            "/support/acme/case/case-1",
            "/support/acme/incident/inc-1",
            "/support/acme/session/ses-1",
            "/support/acme/portal/por-1",
        ] {
            let (status, content_type, body) =
                get_with_hosts(&router, uri, &["acme.jesadakorn.com"]).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(content_type.starts_with("text/html"), "{uri} {content_type}");
            assert!(body.contains("dom index"), "{uri} {body}");
        }
        let (status, _, body) =
            get_with_hosts(&router, "/support/northstar", &["northstar.jesadakorn.com"]).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        for (uri, present) in [
            ("/support/acme", vec![]),
            ("/support/acme", vec!["northstar.jesadakorn.com"]),
            ("/support/northstar", vec!["acme.jesadakorn.com"]),
            ("/support/acme/ticket/t1", vec!["northstar.jesadakorn.com"]),
            ("/support/other/ticket/req-1", vec!["acme.jesadakorn.com"]),
            ("/support/acme", vec!["unknown.example.test"]),
            ("/support/acme", vec!["ACME.jesadakorn.com"]),
            ("/support/acme", vec!["acme.jesadakorn.com:443"]),
            (
                "/support/acme",
                vec!["acme.jesadakorn.com", "northstar.jesadakorn.com"],
            ),
            ("/support/acme", vec!["amb.example.test"]),
            ("/support/ACME", vec!["acme.jesadakorn.com"]),
            (
                "/support/acme/ticket/t1/overview",
                vec!["acme.jesadakorn.com"],
            ),
            ("/support/acme/unknown-thing", vec!["acme.jesadakorn.com"]),
            ("/support/acme/ticket/", vec!["acme.jesadakorn.com"]),
        ] {
            let (status, _, _) = get_with_hosts(&router, uri, &present).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {present:?}");
        }
        let unscoped = local_web_bundle_router(root.clone(), &[]).unwrap();
        let (status, _, _) =
            get_with_hosts(&unscoped, "/support/acme", &["acme.jesadakorn.com"]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _, body) = get_with_hosts(&unscoped, "/support/local", &[]).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        let response = router
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/support/acme")
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn local_web_bundle_serves_dom_marketing_candidate_overview_only_on_exact_registered_host() {
        let root = bundle_root();
        let hosts: Vec<(String, String)> = [
            ("acme.jesadakorn.com", "acme"),
            ("northstar.jesadakorn.com", "northstar"),
            ("amb.example.test", "acme"),
            ("amb.example.test", "northstar"),
        ]
        .iter()
        .map(|(host, slug)| (host.to_string(), slug.to_string()))
        .collect();
        let router = local_web_bundle_router(root.clone(), &hosts).unwrap();
        assert!(local_web_bundle_marketing_candidate_id("cand-1"));
        assert!(local_web_bundle_marketing_candidate_id(&"x".repeat(200)));
        assert!(!local_web_bundle_marketing_candidate_id(""));
        assert!(!local_web_bundle_marketing_candidate_id("."));
        assert!(!local_web_bundle_marketing_candidate_id(".."));
        assert!(!local_web_bundle_marketing_candidate_id(" cand-1"));
        assert!(!local_web_bundle_marketing_candidate_id("cand 1"));
        assert!(!local_web_bundle_marketing_candidate_id("cand\\1"));
        assert!(!local_web_bundle_marketing_candidate_id("cand%2D1"));
        assert!(!local_web_bundle_marketing_candidate_id(&"x".repeat(201)));
        for uri in [
            "/dom/holdings/acme/customers-sales/marketing/cand-1/overview?product=sales",
            "/dom/holdings/acme/@record/customers-sales/marketing/cand-1/overview?product=sales",
            "/dom/holdings/acme/branches/main/customers-sales/marketing/cand-1/overview?product=sales",
            "/dom/holdings/acme/branches/main/@record/customers-sales/marketing/cand-1/overview?product=sales",
            "/dom/holdings/acme/departments/sales/customers-sales/marketing/cand-1/overview?product=sales",
            "/dom/holdings/acme/departments/sales/@record/customers-sales/marketing/cand-1/overview?product=sales",
            "/dom/holdings/acme/branches/main/departments/sales/customers-sales/marketing/cand-1/overview?product=sales",
            "/dom/holdings/acme/branches/main/departments/sales/@record/customers-sales/marketing/cand-1/overview?product=sales",
        ] {
            let (status, content_type, body) =
                get_with_hosts(&router, uri, &["acme.jesadakorn.com"]).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(content_type.starts_with("text/html"), "{uri} {content_type}");
            assert!(body.contains("dom index"), "{uri} {body}");
        }
        let (status, _, body) = get_with_hosts(
            &router,
            "/dom/holdings/northstar/customers-sales/marketing/cand-1/overview?product=sales",
            &["northstar.jesadakorn.com"],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        let record =
            "/dom/holdings/acme/customers-sales/marketing/cand-1/overview?product=sales";
        let branched = "/dom/holdings/acme/branches/main/customers-sales/marketing/cand-1/overview?product=sales";
        let overlong = format!(
            "/dom/holdings/acme/customers-sales/marketing/{}/overview?product=sales",
            "x".repeat(201)
        );
        for (uri, present) in [
            (record.to_owned(), vec![]),
            (record.to_owned(), vec!["northstar.jesadakorn.com"]),
            (record.to_owned(), vec!["unknown.example.test"]),
            (record.to_owned(), vec!["ACME.jesadakorn.com"]),
            (record.to_owned(), vec!["acme.jesadakorn.com:443"]),
            (
                record.to_owned(),
                vec!["acme.jesadakorn.com", "northstar.jesadakorn.com"],
            ),
            (record.to_owned(), vec!["amb.example.test"]),
            (
                "/dom/holdings/northstar/customers-sales/marketing/cand-1/overview?product=sales"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/dom/holdings/other/customers-sales/marketing/cand-1/overview?product=sales"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/dom/holdings/Acme/customers-sales/marketing/cand-1/overview?product=sales"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/dom/holdings/acme/customers-sales/marketing/cand-1/overview".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/dom/holdings/acme/customers-sales/marketing/cand-1/overview?product=marketing"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/dom/holdings/acme/customers-sales/marketing/cand-1/overview?product=sales&recordSection=overview"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/dom/holdings/acme/customers-sales/marketing/cand-1/overview?recordSection=overview"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/dom/holdings/acme/customers-sales/marketing/cand-1/overview?product=sales&product=sales"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/dom/holdings/acme/customers-sales/marketing/cand%2D1/overview?product=sales"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/dom/holdings/acme/customers-sales/marketing/has%20space/overview?product=sales"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/dom/holdings/acme/customers-sales/marketing/%2e%2e/overview?product=sales"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/dom/holdings/acme/customers-sales/marketing//overview?product=sales"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/dom/holdings/acme/customers-sales/marketing/records/overview?product=sales"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (overlong, vec!["acme.jesadakorn.com"]),
            (
                "/dom/holdings/acme/customers-sales/marketing/cand-1/history?product=sales"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/dom/holdings/acme/customers-sales/marketing/cand-1/Overview?product=sales"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/dom/holdings/acme/customers-sales/marketing/cand-1/overview/extra?product=sales"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/dom/holdings/acme/customers-sales/marketing/cand-1/overview/?product=sales"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/dom/holdings/acme/customers-sales/marketing/cand-1?product=sales".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/dom/holdings/acme/bogus/customers-sales/marketing/cand-1/overview?product=sales"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (branched.to_owned(), vec!["northstar.jesadakorn.com"]),
            (
                "/dom/holdings/acme/branches/BKK/customers-sales/marketing/cand-1/overview?product=sales"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/customers-sales/marketing/cand-1/overview?product=sales"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
        ] {
            let (status, _, _) = get_with_hosts(&router, &uri, &present).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {present:?}");
        }
        let unscoped = local_web_bundle_router(root.clone(), &[]).unwrap();
        let (status, _, _) = get_with_hosts(&unscoped, record, &["acme.jesadakorn.com"]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _, body) = get_with_hosts(
            &router,
            "/blitz/holdings/acme/customers-sales/marketing/cand-1/overview?product=sales",
            &["acme.jesadakorn.com"],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        let (status, _, _) = get_with_hosts(
            &router,
            "/blitz/holdings/acme/customers-sales/marketing/cand-1/overview?product=sales",
            &["northstar.jesadakorn.com"],
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("HEAD")
                    .uri(record)
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let response = router
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri(record)
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn local_web_bundle_serves_dom_marketing_landing_only_on_exact_registered_host() {
        let root = bundle_root();
        let hosts: Vec<(String, String)> = [
            ("acme.jesadakorn.com", "acme"),
            ("northstar.jesadakorn.com", "northstar"),
            ("amb.example.test", "acme"),
            ("amb.example.test", "northstar"),
        ]
        .iter()
        .map(|(host, slug)| (host.to_string(), slug.to_string()))
        .collect();
        let router = local_web_bundle_router(root.clone(), &hosts).unwrap();
        for uri in [
            "/holdings/acme/marketing",
            "/holdings/acme/customers-sales/marketing",
            "/holdings/acme/customers-sales/marketing?view=landing&code=x",
            "/holdings/acme/marketing?next=/holdings/northstar/marketing&branch=evil",
            "/holdings/acme/branches/bkk/marketing",
            "/holdings/acme/branches/bkk/customers-sales/marketing",
            "/holdings/acme/branches/bkk/customers-sales/marketing?branch=evil",
            "/holdings/acme/departments/ops/marketing",
            "/holdings/acme/departments/ops/customers-sales/marketing",
            "/holdings/acme/branches/bkk/departments/ops/marketing",
            "/holdings/acme/branches/bkk/departments/ops/customers-sales/marketing",
            "/holdings/acme/@record/marketing",
            "/holdings/acme/@record/customers-sales/marketing",
            "/holdings/acme/branches/bkk/@record/marketing",
            "/holdings/acme/branches/bkk/@record/customers-sales/marketing",
            "/holdings/acme/departments/ops/@record/marketing",
            "/holdings/acme/departments/ops/@record/customers-sales/marketing",
            "/holdings/acme/branches/bkk/departments/ops/@record/marketing",
            "/holdings/acme/branches/bkk/departments/ops/@record/customers-sales/marketing",
        ] {
            let (status, content_type, body) =
                get_with_hosts(&router, uri, &["acme.jesadakorn.com"]).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(content_type.starts_with("text/html"), "{uri} {content_type}");
            assert!(body.contains("dom index"), "{uri} {body}");
        }
        let (status, _, body) = get_with_hosts(
            &router,
            "/holdings/northstar/marketing",
            &["northstar.jesadakorn.com"],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        let record = "/holdings/acme/marketing";
        for (uri, present) in [
            (record.to_owned(), vec![]),
            (record.to_owned(), vec!["northstar.jesadakorn.com"]),
            (record.to_owned(), vec!["unknown.example.test"]),
            (record.to_owned(), vec!["ACME.jesadakorn.com"]),
            (record.to_owned(), vec!["acme.jesadakorn.com:443"]),
            (
                record.to_owned(),
                vec!["acme.jesadakorn.com", "northstar.jesadakorn.com"],
            ),
            (record.to_owned(), vec!["amb.example.test"]),
            (
                "/holdings/northstar/marketing".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/other/marketing".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/ACME/marketing".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/marketing/".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/marketing/extra".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/customers-sales/marketing/".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/customers-sales/marketing/extra".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/marketing".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/BKK/marketing".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/bkk/branches/main/marketing".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/departments/marketing".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/bkk".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/%61cme/marketing".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/%6darketing".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/%62kk/marketing".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/bkk/marketing?next=/holdings/northstar/marketing"
                    .to_owned(),
                vec!["northstar.jesadakorn.com"],
            ),
        ] {
            let (status, _, _) = get_with_hosts(&router, &uri, &present).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {present:?}");
        }
        let unscoped = local_web_bundle_router(root.clone(), &[]).unwrap();
        let (status, _, _) =
            get_with_hosts(&unscoped, record, &["acme.jesadakorn.com"]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("HEAD")
                    .uri(record)
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let response = router
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri(record)
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn local_web_bundle_serves_finance_receipt_only_on_exact_canonical_route() {
        let root = bundle_root();
        let hosts: Vec<(String, String)> = [
            ("acme.jesadakorn.com", "acme"),
            ("northstar.jesadakorn.com", "northstar"),
            ("amb.example.test", "acme"),
            ("amb.example.test", "northstar"),
        ]
        .iter()
        .map(|(host, slug)| (host.to_string(), slug.to_string()))
        .collect();
        let router = local_web_bundle_router(root.clone(), &hosts).unwrap();
        assert!(local_web_bundle_finance_receipt_id("r1"));
        assert!(local_web_bundle_finance_receipt_id("receipt:2026.01_1-9"));
        assert!(local_web_bundle_finance_receipt_id(&"x".repeat(128)));
        assert!(!local_web_bundle_finance_receipt_id(""));
        assert!(!local_web_bundle_finance_receipt_id("."));
        assert!(!local_web_bundle_finance_receipt_id(".."));
        assert!(!local_web_bundle_finance_receipt_id(" r1"));
        assert!(!local_web_bundle_finance_receipt_id("r 1"));
        assert!(!local_web_bundle_finance_receipt_id("r/1"));
        assert!(!local_web_bundle_finance_receipt_id("r\\1"));
        assert!(!local_web_bundle_finance_receipt_id("r%31"));
        assert!(!local_web_bundle_finance_receipt_id("café"));
        assert!(!local_web_bundle_finance_receipt_id(&"x".repeat(129)));
        let record = "/holdings/acme/finance/documents/sales/receipts/receipt:2026.01_1-9";
        let list = "/holdings/acme/finance/documents/sales/receipts";
        let scoped =
            "/holdings/acme/branches/main/departments/ops/finance/documents/sales/receipts/r1";
        for uri in [
            record,
            list,
            "/holdings/acme/finance/documents/sales/receipts?x=1",
            "/holdings/northstar/finance/documents/sales/receipts",
            "/holdings/acme/finance/documents/sales/receipts/r1?x=1",
            "/holdings/northstar/finance/documents/sales/receipts/r1",
            "/holdings/acme/branches/main/finance/documents/sales/receipts",
            "/holdings/acme/departments/main/finance/documents/sales/receipts",
            "/holdings/acme/branches/main/finance/documents/sales/receipts/r1",
            "/holdings/acme/branches/main/finance/documents/sales/receipts?x=1",
            "/holdings/acme/departments/ops/finance/documents/sales/receipts",
            "/holdings/acme/departments/ops/finance/documents/sales/receipts/r1",
            "/holdings/acme/branches/main/departments/ops/finance/documents/sales/receipts",
            scoped,
            "/holdings/northstar/branches/main/departments/ops/finance/documents/sales/receipts/r1",
            "/holdings/northstar/departments/ops/finance/documents/sales/receipts",
        ] {
            let host = if uri.contains("northstar") {
                "northstar.jesadakorn.com"
            } else {
                "acme.jesadakorn.com"
            };
            let (status, content_type, body) = get_with_hosts(&router, uri, &[host]).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(content_type.starts_with("text/html"), "{uri} {content_type}");
            assert!(body.contains("dom index"), "{uri} {body}");
        }
        let overlong = format!(
            "/holdings/acme/finance/documents/sales/receipts/{}",
            "x".repeat(129)
        );
        let branched_overlong = format!(
            "/holdings/acme/branches/{}/finance/documents/sales/receipts",
            "b".repeat(129)
        );
        for (uri, present) in [
            (record.to_owned(), vec![]),
            (record.to_owned(), vec!["northstar.jesadakorn.com"]),
            (record.to_owned(), vec!["unknown.example.test"]),
            (record.to_owned(), vec!["ACME.jesadakorn.com"]),
            (list.to_owned(), vec![]),
            (list.to_owned(), vec!["northstar.jesadakorn.com"]),
            (list.to_owned(), vec!["unknown.example.test"]),
            (
                "/holdings/other/finance/documents/sales/receipts".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/Acme/finance/documents/sales/receipts".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/finance/documents/sales/receipts/".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/@record/finance/documents/sales/receipts".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/main/finance/documents/sales/receipts".to_owned(),
                vec!["northstar.jesadakorn.com"],
            ),
            (
                "/holdings/acme/departments/ops/finance/documents/sales/receipts".to_owned(),
                vec!["northstar.jesadakorn.com"],
            ),
            (
                "/holdings/northstar/branches/main/finance/documents/sales/receipts".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/main/finance/documents/sales/receipts".to_owned(),
                vec!["amb.example.test"],
            ),
            (
                "/holdings/acme/branches/main/finance/documents/sales/receipts".to_owned(),
                vec!["acme.jesadakorn.com", "northstar.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/MAIN/finance/documents/sales/receipts".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/departments/OPS/finance/documents/sales/receipts".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/main/departments/OPS/finance/documents/sales/receipts"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/%6dain/finance/documents/sales/receipts".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/departments/%6fps/finance/documents/sales/receipts".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/finance/documents/sales/receipts".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/main/branches/main/finance/documents/sales/receipts"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/main/departments/finance/documents/sales/receipts"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/main/finance/documents/sales/receipts/".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/companies/co-1/finance/documents/sales/receipts".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/main/companies/co-1/finance/documents/sales/receipts"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/main/@record/finance/documents/sales/receipts"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/departments/ops/@record/finance/documents/sales/receipts"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (branched_overlong, vec!["acme.jesadakorn.com"]),
            (
                "/holdings/%61cme/finance/documents/sales/receipts".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/other/finance/documents/sales/receipts/r1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/Acme/finance/documents/sales/receipts/r1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/finance/documents/sales/receipts/r1/extra".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/finance/documents/sales/receipts/r1/".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/finance/documents/sales/receipts/r1/overview".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/@record/finance/documents/sales/receipts/r1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/main/finance/documents/sales/receipts/r1".to_owned(),
                vec!["northstar.jesadakorn.com"],
            ),
            (
                scoped.to_owned(),
                vec!["northstar.jesadakorn.com"],
            ),
            (
                scoped.to_owned(),
                vec!["amb.example.test"],
            ),
            (
                "/holdings/acme/departments/ops/finance/documents/sales/receipts/r1".to_owned(),
                vec!["northstar.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/main/departments/OPS/finance/documents/sales/receipts/r1"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/%6dain/finance/documents/sales/receipts/r1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/main/finance/documents/sales/receipts/r1/extra"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/companies/co-1/finance/documents/sales/receipts/r1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/main/@record/finance/documents/sales/receipts/r1"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/main/departments/ops/@record/finance/documents/sales/receipts/r1"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/finance/documents/sales/receipts/%2e%2e".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/finance/documents/sales/receipts/a%2f1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/finance/documents/sales/receipts/has%20space".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (overlong, vec!["acme.jesadakorn.com"]),
        ] {
            let (status, _, _) = get_with_hosts(&router, &uri, &present).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {present:?}");
        }
        let unscoped = local_web_bundle_router(root.clone(), &[]).unwrap();
        let (status, _, _) =
            get_with_hosts(&unscoped, record, &["acme.jesadakorn.com"]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _, _) = get_with_hosts(&unscoped, list, &["acme.jesadakorn.com"]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _, _) = get_with_hosts(&unscoped, scoped, &["acme.jesadakorn.com"]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("HEAD")
                    .uri(scoped)
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri(scoped)
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("HEAD")
                    .uri(record)
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri(record)
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("HEAD")
                    .uri(list)
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let response = router
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri(list)
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn local_web_bundle_rejects_traversal_missing_files_and_writes() {
        let root = bundle_root();
        let router = local_web_bundle_router(root.clone(), &[]).unwrap();
        for uri in [
            "/blitz/%2e%2e/secret.txt",
            "/blitz/../secret.txt",
            "/blitz/assets/%2e%2e/%2e%2e/secret.txt",
            "/blitz/missing.js",
            "/dom/%2e%2e%2fsecret.txt",
            "/dom/admin/local",
            "/dom/customer-portal/local",
            "/dom/customer-portal/local/unknown",
            "/dom/customer-portal/local/tickets/extra",
            "/dom/customer-portal/LOCAL/tickets",
            "/dom/customer-portal//tickets",
            "/support/local/unknown-thing",
            "/support/local/ticket/",
            "/support/local/ticket/a/b",
            "/support/local/%2e%2e/secret.txt",
            "/support/local/ticket/%2e%2e/%2e%2e/secret.txt",
            "/support/other/ticket/req-1",
            "/support/localx/ticket/req-1",
        ] {
            let (status, _, _) = get(&router, uri).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        }
        let response = router
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/blitz/index.html")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn local_web_bundle_resolves_blitz_business_urls_with_dom_only_in_scope() {
        let root = bundle_root();
        let hosts: Vec<(String, String)> = [
            ("acme.jesadakorn.com", "acme"),
            ("northstar.jesadakorn.com", "northstar"),
        ]
        .iter()
        .map(|(host, slug)| (host.to_string(), slug.to_string()))
        .collect();
        let router = local_web_bundle_router(root.clone(), &hosts).unwrap();
        for uri in [
            "/blitz/holdings/acme/customers-sales/sales/documents/sales/o1/overview",
            "/blitz/holdings/acme/finance/documents/sales/receipts/r-1?tab=1",
            "/blitz/holdings/acme/services/assets/register/a-1",
        ] {
            let (status, content_type, body) =
                get_with_hosts(&router, uri, &["acme.jesadakorn.com"]).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(content_type.starts_with("text/html"), "{uri} {content_type}");
            assert!(body.contains("dom index"), "{uri} {body}");
        }
        let (status, _, body) = get_with_hosts(
            &router,
            "/blitz/customer-portal/acme/tickets?ticket=bind-1",
            &["acme.jesadakorn.com"],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        for (uri, present) in [
            ("/blitz/customer-portal/local/tickets?ticket=bind-1", vec![]),
            (
                "/blitz/customer-portal/local/tickets?ticket=bind-1",
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/blitz/customer-portal/acme/tickets?ticket=bind-1",
                vec![],
            ),
            (
                "/blitz/customer-portal/acme/tickets?ticket=bind-1",
                vec!["northstar.jesadakorn.com"],
            ),
            (
                "/blitz/customer-portal/acme/tickets?ticket=bind-1",
                vec!["unknown.example.test"],
            ),
        ] {
            let (status, _, _) = get_with_hosts(&router, uri, &present).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {present:?}");
        }
        let (status, content_type, body) = get(&router, "/blitz/assets/app.js").await;
        assert_eq!(status, StatusCode::OK);
        assert!(content_type.starts_with("text/javascript"), "{content_type}");
        assert!(body.contains("console.log(1)"), "{body}");
        let (status, _, body) = get(&router, "/blitz").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("blitz index"), "{body}");
        for (uri, present) in [
            (
                "/blitz/holdings/acme/customers-sales/sales/documents/sales/o1/overview",
                vec!["northstar.jesadakorn.com"],
            ),
            (
                "/blitz/holdings/ACME/customers-sales/sales/documents/sales/o1/overview",
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/blitz/holdings/acme/customers-sales/sales/documents/sales/o1/overview.js",
                vec!["acme.jesadakorn.com"],
            ),
        ] {
            let (status, _, _) = get_with_hosts(&router, uri, &present).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {present:?}");
        }
        for uri in [
            "/blitz/holdings/acme/customers-sales/sales/documents/sales/o1/overview",
            "/blitz/holdings/acme/%2e%2e/overview",
            "/blitz/holdings/acme/customers-sales/missing.js",
            "/blitz/reset-password?token=synthetic",
            "/blitz/forgot-password",
            "/blitz/login",
            "/blitz/wasm/missing.wasm",
            "/blitz/assets/accounting/fin-1",
        ] {
            let (status, _, _) = get(&router, uri).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        }
        let _ = fs::remove_dir_all(&root);
    }
}
