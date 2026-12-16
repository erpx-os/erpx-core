/// Owner-local HTTP tests for the native `technology/organization` alias
/// (r66g06 draft, basis c6587bb025). The alias shares
/// `organization_access_router` with `people/access`; the probe records
/// the `technology_organization` request flag so both literals and the
/// `{data}` envelope are locked without a database. Permission fence
/// parity (AnyOf admission, 503 for narrower readers) lives in
/// composition and is pinned by the TS route-retirement test.
use erpx_organization_server::public::organization_access::{
    OrganizationAccessHttpBackend, OrganizationAccessHttpFuture, OrganizationAccessHttpRequest,
    OrganizationAccessHttpTarget, organization_access_router,
};
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use std::sync::{Arc, Mutex};

struct Probe {
    seen: Arc<Mutex<Vec<bool>>>,
}

impl OrganizationAccessHttpBackend for Probe {
    fn read<'a>(
        &'a self,
        request: OrganizationAccessHttpRequest<'a>,
    ) -> OrganizationAccessHttpFuture<'a> {
        self.seen
            .lock()
            .unwrap()
            .push(request.technology_organization);
        Box::pin(async move {
            Ok(serde_json::json!({
                "actorId": "user-1",
                "people": [],
                "positions": [],
                "nodes": [],
                "levels": [],
                "canManage": true,
                "canMovePeople": false,
            }))
        })
    }
}

async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let text = String::from_utf8_lossy(&bytes).to_string();
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .unwrap();
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
    (
        status,
        serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
    )
}

fn get(path: &str, host: &str) -> String {
    format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nCookie: erpx=session\r\nConnection: close\r\n\r\n"
    )
}

#[tokio::test]
async fn organization_access_alias_wire_contract() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let backend: Arc<dyn OrganizationAccessHttpBackend> = Arc::new(Probe {
        seen: seen.clone(),
    });
    let router = organization_access_router(vec![OrganizationAccessHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let (status, body) = http(
        addr,
        get(
            "/api/v1/holdings/acme/people/access",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["actorId"], "user-1");

    let (status, body) = http(
        addr,
        get(
            "/api/v1/holdings/acme/technology/organization",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["actorId"], "user-1");
    assert_eq!(*seen.lock().unwrap(), vec![false, true]);

    let (status, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/technology/organization",
            "other.example.test",
        ),
    )
    .await;
    assert_eq!(status, 404);
}

