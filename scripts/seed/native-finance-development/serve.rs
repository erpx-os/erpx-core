use crate::{CaseFiles, finance, write_private};
use erpx_identity_access_server::public::{SystemAccountClock, SystemAuthenticationSecrets};
use erpx_platform_composition::private_development_api::{
    DevelopmentApiConfiguration, assemble_development_api, transit_browser_bundle_router,
};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

struct SyntheticLoginDocument {
    dom_dir: PathBuf,
    account_host: String,
}
fn synthetic_single_host(headers: &axum::http::HeaderMap) -> Option<&str> {
    let mut values = headers.get_all(axum::http::header::HOST).iter();
    match (values.next(), values.next()) {
        (Some(value), None) => value.to_str().ok(),
        _ => None,
    }
}
async fn synthetic_login_document(
    axum::extract::State(state): axum::extract::State<Arc<SyntheticLoginDocument>>,
    headers: axum::http::HeaderMap,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let not_found = || (axum::http::StatusCode::NOT_FOUND, "Not Found").into_response();
    if synthetic_single_host(&headers) != Some(state.account_host.as_str()) {
        return not_found();
    }
    let root = match tokio::fs::canonicalize(&state.dom_dir).await {
        Ok(root) => root,
        Err(_) => return not_found(),
    };
    let index = match tokio::fs::canonicalize(root.join("index.html")).await {
        Ok(index) if index.starts_with(&root) => index,
        _ => return not_found(),
    };
    let bytes = match tokio::fs::read(&index).await {
        Ok(bytes) => bytes,
        Err(_) => return not_found(),
    };
    (
        [
            (axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (axum::http::header::CACHE_CONTROL, "no-cache"),
        ],
        bytes,
    )
        .into_response()
}
fn synthetic_login_document_router(root: PathBuf, account_host: String) -> axum::Router {
    axum::Router::new()
        .route("/dom/login", axum::routing::get(synthetic_login_document))
        .with_state(Arc::new(SyntheticLoginDocument {
            dom_dir: root.join("dom"),
            account_host,
        }))
}
pub(crate) async fn serve(
    dir: PathBuf,
    doc: serde_json::Value,
    draft: Option<String>,
    lease: Option<String>,
    template_lease: Option<String>,
    reads: [Option<String>; 3],
    tls: Option<(crate::tls::TlsListener, String, String, CaseFiles)>,
) {
    let configuration = DevelopmentApiConfiguration::parse(&doc.to_string())
        .expect("invalid explicit native case configuration");
    let isolated = reads.iter().all(Option::is_some);
    let [control_read, h001_read, h002_read] = reads;
    let control_read =
        control_read.map_or_else(|| doc["control"]["url"].clone(), serde_json::Value::String);
    let h001_read = h001_read.map_or_else(
        || doc["holdings"][0]["database"]["url"].clone(),
        serde_json::Value::String,
    );
    let h002_read = h002_read.map_or_else(
        || doc["holdings"][1]["database"]["url"].clone(),
        serde_json::Value::String,
    );
    if isolated {
        assert!(
            control_read != doc["control"]["url"]
                && h001_read != doc["holdings"][0]["database"]["url"]
                && h002_read != doc["holdings"][1]["database"]["url"]
                && control_read != h001_read
                && control_read != h002_read
                && h001_read != h002_read,
            "native read databases must be distinct leased databases"
        );
    }
    let manifest = serde_json::json!({"version":1,"databases":{
        "CONTROL_DB":doc["control"]["url"], "CONTROL_READ_DB":control_read,
        "HOLDING_H001_DB":doc["holdings"][0]["database"]["url"],"HOLDING_H001_READ_DB":h001_read,
        "HOLDING_H002_DB":doc["holdings"][1]["database"]["url"],"HOLDING_H002_READ_DB":h002_read
    },"slots":[
        {"id":"h001","write":"HOLDING_H001_DB","read":"HOLDING_H001_READ_DB","files":"HOLDING_H001_FILES"},
        {"id":"h002","write":"HOLDING_H002_DB","read":"HOLDING_H002_READ_DB","files":"HOLDING_H002_FILES"}
    ]});
    let (prebound, mut files) = match tls {
        Some((listener, fingerprint, spki_fingerprint, tls_files)) => {
            (Some((listener, fingerprint, spki_fingerprint)), tls_files)
        }
        None => (None, CaseFiles(Vec::new())),
    };
    files.0.push(write_private(&dir, "native-api.json", &doc));
    files
        .0
        .push(write_private(&dir, "databases.json", &manifest));
    let mut credentials = serde_json::json!({"email":"b@example.test","creatorEmail":"a@example.test","reviewerEmail":"c@example.test","password":finance::account::fixture::PASSWORD,"journalId":"journal-development"});
    if let Some(invoice) = &draft {
        credentials["draftInvoiceId"] = serde_json::Value::String(invoice.clone());
        credentials["draftCustomerId"] = serde_json::json!("development-customer");
    }
    if let Some(lease) = &lease {
        credentials["lease"] = serde_json::json!(lease);
        credentials["actorEmail"] = serde_json::json!("platform-admin@example.test");
        credentials["platformAdminEmail"] = serde_json::json!("platform-admin@example.test");
        credentials["platformAdminAssignmentId"] =
            serde_json::json!("fixture-platform-admin-assignment");
        credentials["planId"] = serde_json::json!("standard");
        credentials["supportSatang"] = serde_json::json!(50000);
        credentials["reason"] = serde_json::json!("Synthetic billing revise lease proof");
    }
    if let Some(lease) = &template_lease {
        credentials["creatorEmail"] = serde_json::json!("people-template@example.test");
        credentials["email"] = serde_json::json!("people-template@example.test");
        credentials["templateEmail"] = serde_json::json!("people-template@example.test");
        credentials["templateAssignmentId"] = serde_json::json!("people-template-fixture");
        credentials["templateId"] = serde_json::json!("1937e001-1937-4000-8000-000000001937");
        credentials["templateName"] = serde_json::json!("Template1937 Standard");
    }
    files
        .0
        .push(write_private(&dir, "credentials.json", &credentials));
    let web_bundle_dir = configuration.web_bundle_dir().map(Path::to_path_buf);
    let runtime = assemble_development_api(
        configuration,
        Arc::new(SystemAccountClock),
        Arc::new(SystemAuthenticationSecrets),
    )
    .await
    .expect("native case assembly failed");
    let inbox_notice =
        std::env::var("ERPX_NATIVE_INBOX_NOTICE_CASE").is_ok_and(|value| value == "1");
    if inbox_notice
        && web_bundle_dir.is_some()
        && std::env::var("ERPX_NATIVE_TLS_LISTENER").is_ok_and(|value| value == "1")
    {
        let bundle_dir = web_bundle_dir.expect("native web bundle directory unavailable");
        let forms_hosts: Vec<(String, String)> = doc["holdings"]
            .as_array()
            .expect("native web bundle holdings unavailable")
            .iter()
            .map(|holding| {
                (
                    holding["host"]
                        .as_str()
                        .expect("native web bundle host unavailable")
                        .to_owned(),
                    holding["slug"]
                        .as_str()
                        .expect("native web bundle slug unavailable")
                        .to_owned(),
                )
            })
            .collect();
        let account_host = doc["accountHost"]
            .as_str()
            .expect("native account host unavailable")
            .to_owned();
        let router = runtime
            .router()
            .merge(
                transit_browser_bundle_router(bundle_dir.clone(), &forms_hosts)
                    .expect("native web bundle router unavailable"),
            )
            .merge(synthetic_login_document_router(bundle_dir, account_host));
        let (listener, fingerprint, spki_fingerprint) =
            prebound.expect("native TLS listener unavailable");
        assert_eq!(
            listener
                .listener
                .local_addr()
                .expect("native TLS listener address unavailable"),
            runtime.listen_address()
        );
        println!("{}", dir.join("databases.json").display());
        println!("TLS_CERT_SHA256 {fingerprint}");
        println!("TLS_SPKI_SHA256 {spki_fingerprint}");
        println!("READY");
        let (stop, stopped) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let _ = std::io::stdin().read(&mut [0u8; 1]);
            let _ = stop.send(());
        });
        let server = axum::serve(listener, router).with_graceful_shutdown(async move {
            tokio::select! { _ = stopped => (), _ = tokio::signal::ctrl_c() => () }
        });
        let result = server.await;
        runtime.close().await;
        drop(files);
        result.expect("private case listener failed");
        return;
    }
    drop(prebound);
    let listener = tokio::net::TcpListener::bind(runtime.listen_address())
        .await
        .expect("private case listener unavailable");
    println!("{}", dir.join("databases.json").display());
    println!("READY");
    let (stop, stopped) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read(&mut [0u8; 1]);
        let _ = stop.send(());
    });
    let server = axum::serve(listener, runtime.router()).with_graceful_shutdown(async move {
        tokio::select! { _ = stopped => (), _ = tokio::signal::ctrl_c() => () }
    });
    let result = server.await;
    runtime.close().await;
    drop(files);
    result.expect("private case listener failed");
}

#[cfg(test)]
mod synthetic_login_document_tests {
    use super::*;
    use tower::ServiceExt;

    const ACCOUNT: &str = "account-dev-erpx.jesadakorn.com";

    fn test_bundle(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("erpx-seed351-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("dom")).expect("seed351 test dom dir unavailable");
        fs::write(root.join("dom").join("index.html"), "dom index")
            .expect("seed351 test index unavailable");
        root
    }

    async fn request(
        router: &axum::Router,
        method: &str,
        uri: &str,
        hosts: &[&str],
    ) -> (axum::http::StatusCode, String, String, String) {
        let mut builder = axum::http::Request::builder().method(method).uri(uri);
        for host in hosts {
            builder = builder.header(axum::http::header::HOST, *host);
        }
        let response = router
            .clone()
            .oneshot(builder.body(axum::body::Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let content_type = response
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let cache_control = response
            .headers()
            .get(axum::http::header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            content_type,
            cache_control,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    #[tokio::test]
    async fn serves_login_document_only_on_exact_account_host() {
        let root = test_bundle("allowed");
        let router = synthetic_login_document_router(root.clone(), ACCOUNT.to_owned());
        let (status, content_type, cache_control, body) =
            request(&router, "GET", "/dom/login", &[ACCOUNT]).await;
        assert_eq!(status, axum::http::StatusCode::OK);
        assert_eq!(content_type, "text/html; charset=utf-8");
        assert_eq!(cache_control, "no-cache");
        assert_eq!(body, "dom index");
        let (status, _, _, _) = request(&router, "HEAD", "/dom/login", &[ACCOUNT]).await;
        assert_eq!(status, axum::http::StatusCode::OK);
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn rejects_login_document_for_other_hosts() {
        let root = test_bundle("hosts");
        let router = synthetic_login_document_router(root.clone(), ACCOUNT.to_owned());
        for hosts in [
            vec!["acme.jesadakorn.com"],
            vec!["northstar.jesadakorn.com"],
            vec!["account-dev-erpx.jesadakorn.com:443"],
            vec!["account-dev-erpx.jesadakorn.com."],
            vec!["ACCOUNT-DEV-ERPX.JESADAKORN.COM"],
            vec!["sub.account-dev-erpx.jesadakorn.com"],
            vec![],
            vec![ACCOUNT, ACCOUNT],
        ] {
            let (status, _, _, body) = request(&router, "GET", "/dom/login", &hosts).await;
            assert_eq!(status, axum::http::StatusCode::NOT_FOUND, "{hosts:?}");
            assert_eq!(body, "Not Found", "{hosts:?}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn rejects_login_document_for_other_methods_and_routes() {
        let root = test_bundle("methods");
        let router = synthetic_login_document_router(root.clone(), ACCOUNT.to_owned());
        for method in ["POST", "PUT", "PATCH", "DELETE"] {
            let (status, _, _, _) = request(&router, method, "/dom/login", &[ACCOUNT]).await;
            assert_eq!(
                status,
                axum::http::StatusCode::METHOD_NOT_ALLOWED,
                "{method}"
            );
        }
        for uri in [
            "/login",
            "/blitz/login",
            "/dom/login/",
            "/dom/other",
            "/dom",
        ] {
            let (status, _, _, _) = request(&router, "GET", uri, &[ACCOUNT]).await;
            assert_eq!(status, axum::http::StatusCode::NOT_FOUND, "{uri}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn rejects_missing_and_escaping_index() {
        let root = test_bundle("missing");
        fs::remove_file(root.join("dom").join("index.html"))
            .expect("seed351 test index removal unavailable");
        let router = synthetic_login_document_router(root.clone(), ACCOUNT.to_owned());
        let (status, _, _, _) = request(&router, "GET", "/dom/login", &[ACCOUNT]).await;
        assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
        let outside = root.join("outside.html");
        fs::write(&outside, "outside index").expect("seed351 test outside unavailable");
        std::os::unix::fs::symlink(&outside, root.join("dom").join("index.html"))
            .expect("seed351 test index symlink unavailable");
        let (status, _, _, _) = request(&router, "GET", "/dom/login", &[ACCOUNT]).await;
        assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
        let _ = fs::remove_dir_all(&root);
    }
}
