use erpx_client::wire::valid_command_key;

use crate::port::{Field, Hold, Metric, QualityError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptPlan {
    Replay,
    Mint,
    Blocked,
}

pub fn is_uncertain(error: &QualityError) -> bool {
    error.retryable() || matches!(error, QualityError::Unknown(_))
}

pub fn retry_ready(pending: bool, uncertain: bool) -> bool {
    !pending && uncertain
}

pub fn failed_can_reload(error: &QualityError) -> bool {
    matches!(
        error,
        QualityError::Denied(_) | QualityError::Conflict(_) | QualityError::NotFound(_)
    )
}

pub fn mint_key(kind: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("quality-{kind}-{nonce}");
    valid_command_key(&key).then_some(key)
}

pub fn status_label(status: &str) -> &'static str {
    match status {
        "held" => "Held",
        "awaiting_release" => "Awaiting release",
        "released" => "Released",
        "cancel_pending" => "Cancellation pending",
        "cancelled" => "Cancelled",
        "disposition_pending" => "Disposition pending",
        "disposed" => "Disposed",
        _ => "Unknown status",
    }
}

pub fn result_label(result: &str) -> &'static str {
    match result {
        "pass" => "Pass",
        "fail" => "Fail",
        _ => "Unknown result",
    }
}

pub fn quantity_text(milli: i64) -> String {
    let sign = if milli < 0 { "-" } else { "" };
    let magnitude = milli.unsigned_abs();
    let whole = magnitude / 1000;
    let fraction = magnitude % 1000;
    if fraction == 0 {
        return format!("{sign}{whole}");
    }
    let mut digits = format!("{fraction:03}");
    while digits.ends_with('0') {
        digits.pop();
    }
    format!("{sign}{whole}.{digits}")
}

pub(crate) fn hold_name(hold: &Hold) -> String {
    if hold.product_name.trim().is_empty() {
        hold.product_id.clone()
    } else {
        hold.product_name.clone()
    }
}

pub fn passed_label(passed: bool) -> &'static str {
    if passed {
        "Within limits"
    } else {
        "Outside limits"
    }
}

pub const LOCAL_ERROR_ID: &str = "q-local-error";

pub fn field_error(field: Option<Field>, target: Field) -> Option<&'static str> {
    (field == Some(target)).then_some(LOCAL_ERROR_ID)
}

pub fn bound_hint(metric: &Metric) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(minimum) = &metric.minimum {
        parts.push(format!("Minimum {minimum}"));
    }
    if let Some(maximum) = &metric.maximum {
        parts.push(format!("Maximum {maximum}"));
    }
    parts.join(" · ")
}
