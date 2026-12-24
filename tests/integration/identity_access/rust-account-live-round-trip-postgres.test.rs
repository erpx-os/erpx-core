#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_identity_access_server::public::account_auth_router;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

const ACME: &str = "https://acme.example.test";
const NORTHSTAR: &str = "https://northstar.example.test";
const EVIL: &str = "https://evil.example.test";
const DEVICE: &str = "/api/v1/account/device-accounts";
const GROUP: &str = "__Host-erpx-device";
const ACTIVE: &str = "__Secure-erpx-account.session_token";
const ACCOUNT_HOST: &str = "account.example.test";
const ACME_HOST: &str = "acme.example.test";

struct Reply {
    status: u16,
    body: serde_json::Value,
    raw: String,
    set_cookie: Vec<String>,
    location: Option<String>,
}

fn text(head: &str, reply: &str) -> String {
    if !head.to_lowercase().contains("transfer-encoding: chunked") {
        return reply.to_owned();
    }
    let mut out = String::new();
    let mut rest = reply;
    loop {
        let Some((size, tail)) = rest.split_once("\r\n") else {
            break;
        };
        let Ok(len) = usize::from_str_radix(size.trim(), 16) else {
            break;
        };
        if len == 0 {
            break;
        }
        out.push_str(&tail[..len]);
        rest = &tail[len..];
        rest = rest.strip_prefix("\r\n").unwrap_or(rest);
    }
    out
}

fn exchange(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    headers: Vec<(String, String)>,
    body: Option<String>,
) -> Reply {
    let mut stream = TcpStream::connect(addr).expect("connect test server");
    stream
        .set_read_timeout(Some(Duration::from_secs(120)))
        .expect("read timeout");
    stream
        .set_write_timeout(Some(Duration::from_secs(120)))
        .expect("write timeout");
    let host = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("host"))
        .map(|(_, value)| value.clone())
        .unwrap_or_else(|| ACCOUNT_HOST.to_owned());
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: {host}\r\n");
    for (name, value) in &headers {
        if !name.eq_ignore_ascii_case("host") {
            req.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    if let Some(body) = &body {
        req.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    req.push_str("connection: close\r\n\r\n");
    if let Some(body) = &body {
        req.push_str(body);
    }
    stream.write_all(req.as_bytes()).expect("write request");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("read response");
    let body_text = String::from_utf8(raw).expect("response utf8");
    let (head, reply) = body_text.split_once("\r\n\r\n").expect("response head");
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|token| token.parse().ok())
        .expect("response status");
    let set_cookie = head
        .lines()
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("set-cookie")
                .then(|| value.trim().to_owned())
        })
        .collect();
    let location = head.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("location")
            .then(|| value.trim().to_owned())
    });
    let raw = text(head, reply);
    let body: serde_json::Value =
        serde_json::from_str(&raw).unwrap_or_else(|_| serde_json::Value::String(raw.clone()));
    Reply {
        status,
        body,
        raw,
        set_cookie,
        location,
    }
}

async fn call(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    headers: Vec<(String, String)>,
    body: Option<String>,
) -> Reply {
    let method = method.to_owned();
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || exchange(addr, &method, &path, headers, body))
        .await
        .expect("http exchange task")
}

async fn serve(app: axum::Router) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test server");
    let addr = listener.local_addr().expect("test server addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    addr
}

fn hdrs(jar: &BTreeMap<String, String>, origin: Option<&str>, json: bool) -> Vec<(String, String)> {
    hdrs_on(jar, origin, json, None)
}

fn hdrs_on(
    jar: &BTreeMap<String, String>,
    origin: Option<&str>,
    json: bool,
    host: Option<&str>,
) -> Vec<(String, String)> {
    let mut headers = Vec::new();
    if let Some(host) = host {
        headers.push(("host".to_owned(), host.to_owned()));
    }
    if let Some(origin) = origin {
        headers.push(("origin".to_owned(), origin.to_owned()));
    }
    if !jar.is_empty() {
        let cookie = jar
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; ");
        headers.push(("cookie".to_owned(), cookie));
    }
    if json {
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
    }
    headers
}

fn apply(jar: &mut BTreeMap<String, String>, reply: &Reply) {
    for cookie in &reply.set_cookie {
        let pair = cookie.split(';').next().unwrap_or_default();
        let Some((name, secret)) = pair.split_once('=') else {
            continue;
        };
        if secret.is_empty() || cookie.contains("Max-Age=0") {
            jar.remove(name);
        } else {
            jar.insert(name.to_owned(), secret.to_owned());
        }
    }
}

fn current_handle(data: &serde_json::Value) -> String {
    data["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["current"] == true)
        .expect("current account")["handle"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn sessions(pool: &sqlx::PgPool) -> (i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*)::bigint FROM session WHERE \"userId\"='fixture-a'),\
         (SELECT count(*)::bigint FROM session WHERE \"userId\"='fixture-b')",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn account_live_device_round_trip_and_denied_sign_ins() {
    review::account::with_system(|system| async move {
        let addr = serve(account_auth_router(system.scenario.auth.clone())).await;
        let pool = system.control.raw();
        let mut jar: BTreeMap<String, String> = BTreeMap::new();
        let password = review::account::fixture::PASSWORD;

        let reply = call(addr, "GET", DEVICE, hdrs(&jar, None, false), None).await;
        assert_eq!(reply.status, 200, "{}", reply.body);
        assert_eq!(
            reply.body["data"],
            serde_json::json!({"initialized":false,"revision":0,"maximum":5,"accounts":[]})
        );

        let reply = call(
            addr,
            "POST",
            &format!("{DEVICE}/initialize"),
            hdrs(&jar, Some(ACME), true),
            Some("{}".to_owned()),
        )
        .await;
        apply(&mut jar, &reply);
        assert_eq!(reply.status, 200, "{}", reply.body);
        assert_eq!(
            reply.body["data"],
            serde_json::json!({"initialized":true,"revision":0,"maximum":5,"accounts":[]})
        );
        assert!(jar.contains_key(GROUP), "{jar:?}");
        assert_eq!(sessions(pool).await, (0, 0));

        let reply = call(
            addr,
            "POST",
            &format!("{DEVICE}/sign-in"),
            hdrs(&jar, Some(ACME), true),
            Some(serde_json::json!({"email":"a@example.test","password":password}).to_string()),
        )
        .await;
        apply(&mut jar, &reply);
        assert_eq!(reply.status, 200, "{}", reply.body);
        assert_eq!(reply.body["data"]["revision"], 1, "{}", reply.body);
        assert_eq!(reply.body["data"]["accounts"].as_array().unwrap().len(), 1);
        assert!(jar.contains_key(ACTIVE), "{jar:?}");
        let handle_a = current_handle(&reply.body["data"]);

        let reply = call(
            addr,
            "POST",
            &format!("{DEVICE}/sign-in"),
            hdrs(&jar, Some(NORTHSTAR), true),
            Some(
                serde_json::json!({"email":"b@example.test","password":password,"revision":1})
                    .to_string(),
            ),
        )
        .await;
        apply(&mut jar, &reply);
        assert_eq!(reply.status, 200, "{}", reply.body);
        assert_eq!(reply.body["data"]["revision"], 2, "{}", reply.body);
        assert_eq!(reply.body["data"]["accounts"].as_array().unwrap().len(), 2);
        let handle_b = current_handle(&reply.body["data"]);
        assert_ne!(handle_a, handle_b);

        let reply = call(addr, "GET", DEVICE, hdrs(&jar, Some(ACME), false), None).await;
        assert_eq!(reply.status, 200, "{}", reply.body);
        assert_eq!(reply.body["data"]["revision"], 2, "{}", reply.body);
        assert_eq!(reply.body["data"]["accounts"].as_array().unwrap().len(), 2);
        let leaked = reply.body.to_string();
        for secret in jar.values() {
            assert!(!leaked.contains(secret.as_str()));
        }
        assert!(!leaked.contains("password"));
        assert!(!leaked.contains("session_token"));

        let reply = call(
            addr,
            "POST",
            &format!("{DEVICE}/active"),
            hdrs(&jar, Some(ACME), true),
            Some(serde_json::json!({"handle":handle_a,"revision":2}).to_string()),
        )
        .await;
        apply(&mut jar, &reply);
        assert_eq!(reply.status, 200, "{}", reply.body);
        assert_eq!(reply.body["data"]["revision"], 3, "{}", reply.body);
        assert_eq!(
            reply.body["data"]["accounts"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["current"] == true)
                .unwrap()["email"],
            "a@example.test",
            "{}",
            reply.body
        );
        let settled = reply.body["data"].clone();

        let reply = call(addr, "GET", DEVICE, hdrs(&jar, Some(ACME), false), None).await;
        assert_eq!(reply.status, 200, "{}", reply.body);
        assert_eq!(reply.body["data"], settled, "{}", reply.body);

        assert_eq!(sessions(pool).await, (1, 1));
        let stored: Vec<String> =
            sqlx::query_scalar("SELECT token FROM session WHERE \"userId\" IN ('fixture-a','fixture-b')")
                .fetch_all(pool)
                .await
                .unwrap();
        assert_eq!(stored.len(), 2);
        for token in &stored {
            assert!(!jar.values().any(|secret| secret == token));
        }

        let before = jar.clone();
        let reply = call(
            addr,
            "POST",
            &format!("{DEVICE}/sign-in"),
            hdrs(&jar, Some(ACME), true),
            Some(
                serde_json::json!({"email":"a@example.test","password":"wrong-synthetic-password","revision":3})
                    .to_string(),
            ),
        )
        .await;
        assert_eq!(reply.status, 401, "{}", reply.body);
        assert_eq!(reply.body["error"]["code"], "SIGN_IN_FAILED", "{}", reply.body);
        assert!(reply.set_cookie.is_empty(), "{:?}", reply.set_cookie);

        let reply = call(
            addr,
            "POST",
            &format!("{DEVICE}/sign-in"),
            hdrs(&jar, Some(EVIL), true),
            Some(
                serde_json::json!({"email":"b@example.test","password":password,"revision":3})
                    .to_string(),
            ),
        )
        .await;
        assert_eq!(reply.status, 403, "{}", reply.body);
        assert_eq!(reply.body["error"]["code"], "INVALID_ORIGIN", "{}", reply.body);
        assert!(reply.set_cookie.is_empty(), "{:?}", reply.set_cookie);
        assert_eq!(jar, before);

        for (method, path, body) in [
            ("GET", DEVICE.to_owned(), None),
            (
                "POST",
                format!("{DEVICE}/initialize"),
                Some("{}".to_owned()),
            ),
            (
                "POST",
                format!("{DEVICE}/sign-in"),
                Some(
                    serde_json::json!({"email":"b@example.test","password":password,"revision":3})
                        .to_string(),
                ),
            ),
        ] {
            let reply = call(
                addr,
                method,
                &path,
                hdrs_on(&jar, Some(ACME), body.is_some(), Some(ACME_HOST)),
                body,
            )
            .await;
            assert_eq!(reply.status, 404, "{}", reply.raw);
            assert!(reply.set_cookie.is_empty(), "{:?}", reply.set_cookie);
            assert_eq!(reply.location, None);
            for secret in [
                "a@example.test",
                "b@example.test",
                handle_a.as_str(),
                handle_b.as_str(),
            ] {
                assert!(!reply.raw.contains(secret), "{}", reply.raw);
            }
            for secret in jar.values() {
                assert!(!reply.raw.contains(secret.as_str()));
            }
            assert_eq!(jar, before);
        }
        assert_eq!(sessions(pool).await, (1, 1));

        let reply = call(
            addr,
            "GET",
            "/account/device-return?app=finance&holding=acme",
            hdrs_on(&jar, Some(ACME), false, Some(ACME_HOST)),
            None,
        )
        .await;
        assert_eq!(reply.status, 404, "{}", reply.raw);
        assert_eq!(reply.location, None);
        assert!(reply.set_cookie.is_empty(), "{:?}", reply.set_cookie);
        assert!(!reply.raw.contains("a@example.test"), "{}", reply.raw);

        let reply = call(
            addr,
            "GET",
            "/account/device-return?app=finance&holding=acme",
            hdrs(&jar, Some(ACME), false),
            None,
        )
        .await;
        assert_eq!(reply.status, 303, "{}", reply.raw);
        let location = reply.location.clone().expect("device return location");
        assert!(
            location.starts_with("https://acme.example.test/sso/start"),
            "{location}"
        );
        assert!(!location.contains("a@example.test"), "{location}");
        assert!(reply.set_cookie.is_empty(), "{:?}", reply.set_cookie);
        assert_eq!(jar, before);
        assert_eq!(sessions(pool).await, (1, 1));

        let reply = call(addr, "GET", DEVICE, hdrs(&jar, Some(ACME), false), None).await;
        assert_eq!(reply.status, 200, "{}", reply.body);
        assert_eq!(reply.body["data"], settled, "{}", reply.body);
        assert_eq!(sessions(pool).await, (1, 1));
    })
    .await;
}
