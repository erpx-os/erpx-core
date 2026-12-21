use erpx_identity_access_server::public::PresentedSecrets;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use sqlx::{ConnectOptions, Row, postgres::PgConnectOptions};
use std::str::FromStr;
pub async fn database(pool: &DatabasePool) -> serde_json::Value {
    leased(pool, None).await
}
pub async fn scoped(pool: &DatabasePool, slot: &str) -> serde_json::Value {
    leased(pool, Some(slot)).await
}
fn valid_slot(slot: &str) -> bool {
    !slot.is_empty()
        && slot.len() <= 32
        && slot.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && slot
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && !slot.ends_with('_')
}
async fn leased(pool: &DatabasePool, slot: Option<&str>) -> serde_json::Value {
    if let Some(slot) = slot {
        assert!(valid_slot(slot), "invalid scoped lease slot");
    }
    let row=sqlx::query("SELECT current_database() AS name,pg_get_userbyid(d.datdba)::text AS owner,shobj_description(d.oid,'pg_database') AS lease FROM pg_database d WHERE d.datname=current_database()").fetch_one(pool.raw()).await.unwrap();
    let name: String = row.get("name");
    let token = name.strip_prefix("erpx_dev_rust_").unwrap();
    assert!(
        token.len() == 32
            && token
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "leased database name must carry an exact token"
    );
    assert_eq!(row.get::<String, _>("owner"), "erpx_test_admin");
    let lease: Option<String> = row.get("lease");
    let plain = format!("erpx-rust-test:{token}");
    let valid = match slot {
        Some(slot) => {
            let expected = format!("{plain}:{slot}");
            lease.as_deref() == Some(expected.as_str())
        }
        None => {
            let prefix = format!("{plain}:");
            lease.as_deref() == Some(plain.as_str())
                || lease
                    .as_deref()
                    .is_some_and(|value| value.strip_prefix(prefix.as_str()).is_some_and(valid_slot))
        }
    };
    assert!(valid, "leased database comment mismatch");
    let mut url = PgConnectOptions::from_str(&std::env::var("ERPX_TEST_ADMIN_URL").unwrap())
        .unwrap()
        .database(&name)
        .to_url_lossy();
    url.set_query(None);
    serde_json::json!({"url":url.as_str(),"leaseToken":token})
}
pub fn cookie(proof: &PresentedSecrets) -> String {
    let mut values = Vec::new();
    if let Some(browser) = &proof.browser {
        values.push(format!("__Host-erpx-device={}", browser.expose()))
    }
    if let Some(active) = &proof.active {
        values.push(format!(
            "__Secure-erpx-account.session_token={}",
            active.expose()
        ))
    }
    for (handle, secret) in &proof.saved {
        values.push(format!(
            "__Secure-erpx-account.session_token_multi-{handle}={}",
            secret.expose()
        ))
    }
    values.join("; ")
}

pub async fn document(control: &DatabasePool, holdings: &[DatabasePool; 2]) -> serde_json::Value {
    serde_json::json!({"version":1,"mode":"development","transport":"direct-loopback","listen":"127.0.0.1:43117","accountHost":"account.example.test","requireEmailVerification":true,"passwordWorkers":1,"maximumRequests":8,"requestTimeoutMs":5000,"control":scoped(control,"control_db").await,"holdings":[{"holdingId":"h001","slug":"acme","host":"acme.example.test","writeBinding":"HOLDING_H001_DB","readBinding":"HOLDING_H001_READ_DB","filesBinding":"HOLDING_H001_FILES","database":scoped(&holdings[0],"h001_db").await},{"holdingId":"h002","slug":"northstar","host":"northstar.example.test","writeBinding":"HOLDING_H002_DB","readBinding":"HOLDING_H002_READ_DB","filesBinding":"HOLDING_H002_FILES","database":scoped(&holdings[1],"h002_db").await}]})
}
