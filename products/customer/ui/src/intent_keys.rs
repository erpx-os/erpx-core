use std::sync::Arc;

use crate::port::{CustomerError, CustomerPort};

pub fn mint_key(tag: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("{tag}-{nonce}");
    (8..=180).contains(&key.len()).then_some(key)
}

pub fn entropy_error() -> CustomerError {
    CustomerError::Unavailable(
        "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
    )
}

pub fn org_changed(before: &Option<String>, now: &Option<String>) -> bool {
    before != now
}

pub(crate) fn scoped_stamp(port: &Arc<dyn CustomerPort>) -> String {
    format!("{:p}|{}", Arc::as_ptr(port) as *const (), port.scope_stamp())
}
