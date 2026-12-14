//! Owner query port for the native stock-transit reads. No SQL lives here.
//!
//! Bounded slice: this port owns the owner facts only (transit row, lines,
//! lots, events). The retained TS `transitDetail` also joins cross-owner
//! ports — Finance posting periods/loss accounts, IAM permission flags
//! (`userId`, `canDispatch`, `canReceive`, `canReviewLoss`,
//! `events[].can_review`) and the `requireTransferPurchasedRead` gate —
//! which stay pending composition binding, exactly as the count-reads
//! slice leaves its foreign ports fail-closed. No such port is faked here.

use crate::adapters::native_transit_reads::domain::{TransitDetailRequest, TransitListRequest};
use erpx_platform_runtime_server::public::http_support::serde_json::{Value, json};
use erpx_platform_shared_server::public::BusinessError;
use std::{future::Future, pin::Pin};

pub type TransitReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub trait InventoryTransitRead: Send + Sync {
    fn list<'a>(&'a self, request: &'a TransitListRequest) -> TransitReadFuture<'a, Vec<Value>>;
    fn detail<'a>(
        &'a self,
        request: &'a TransitDetailRequest,
    ) -> TransitReadFuture<'a, TransitDetail>;
}

/// Owner-fact detail assembly, in TS field order for the owned subset.
#[derive(Clone, Debug, PartialEq)]
pub struct TransitDetail {
    pub transit: Value,
    pub lines: Vec<Value>,
    pub lots: Vec<Value>,
    pub events: Vec<Value>,
}

impl TransitDetail {
    pub fn into_value(self) -> Value {
        json!({
            "transit": self.transit,
            "lines": self.lines,
            "lots": self.lots,
            "events": self.events,
        })
    }
}

/// `{data: [...]}` list envelope identical in shape to the TS route.
pub fn list_envelope(rows: Vec<Value>) -> Value {
    json!({ "data": rows })
}

/// `{data: {...}}` detail envelope identical in shape to the TS route.
pub fn detail_envelope(detail: TransitDetail) -> Value {
    json!({ "data": detail.into_value() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelopes_use_single_data_key() {
        let list = list_envelope(vec![json!({"id": "t1"})]);
        assert_eq!(list.as_object().unwrap().len(), 1);
        assert_eq!(list["data"][0]["id"], "t1");
        let detail = detail_envelope(TransitDetail {
            transit: json!({"id": "t1"}),
            lines: vec![json!({"id": "l1"})],
            lots: vec![],
            events: vec![json!({"id": "e1"})],
        });
        assert_eq!(detail["data"]["transit"]["id"], "t1");
        assert_eq!(detail["data"]["lines"][0]["id"], "l1");
        // Cross-owner TS fields are absent, never fabricated.
        assert!(detail["data"].get("periods").is_none());
        assert!(detail["data"].get("canDispatch").is_none());
    }
}
