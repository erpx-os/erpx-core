//! Pure route facts for the R3 hospitality tax-document read.
//!
//! Mirrors the retained TS GET handler
//! (`holdings/[holdingSlug]/hospitality-tax-documents/route.ts`): the sole
//! query fact is a uuid `invoiceId` parsed before the view read. Session,
//! Company scope and the owner unit stay with composition behind the HTTP
//! backend trait; validation delegates to `hospitality_tax_documents`.
use crate::domain::hospitality_tax_documents::{invalid_id, valid_uuid};
use erpx_platform_shared_server::public::BusinessError;

/// Exact axum path template (TS `route.ts` file location).
pub const ROUTE_PATH: &str = "/api/v1/holdings/{holding_slug}/hospitality-tax-documents";

/// Sole GET query parameter (TS `searchParams.get('invoiceId')`).
pub const INVOICE_ID_PARAM: &str = "invoiceId";

/// Parse the raw `invoiceId` value exactly as
/// `z.string().uuid().parse(...)` admitted it: missing, empty or non-uuid
/// values fail with the shared `VALIDATION_FAILED` identifier error. No
/// trimming (zod does not trim uuids); first-value selection stays with
/// the HTTP layer, which mirrors `searchParams.get`.
pub fn parse_invoice_id(raw: Option<&str>) -> Result<String, BusinessError> {
    let value = raw
        .filter(|value| !value.is_empty())
        .ok_or_else(invalid_id)?;
    if valid_uuid(value) {
        Ok(value.to_owned())
    } else {
        Err(invalid_id())
    }
}

/// Cashier permission per invoice source (TS `requireCashier` /
/// `canRecord`): `pos.sell` for POS, `pms.cashier` for PMS.
pub fn cashier_permission(source: &str) -> &'static str {
    if source == "pos" {
        "pos.sell"
    } else {
        "pms.cashier"
    }
}

/// Read permission per invoice source (TS view gate): `finance.read` is
/// checked separately by the use case; the source fallback is `pos.read`
/// for POS, `pms.cashier` for PMS.
pub fn read_permission(source: &str) -> &'static str {
    if source == "pos" {
        "pos.read"
    } else {
        "pms.cashier"
    }
}

/// Independent-review permission (TS `requireReviewer` / `canReview`).
pub const REVIEW_PERMISSION: &str = "finance.approve";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_invoice_id_pins_uuid_admission() {
        assert_eq!(
            parse_invoice_id(Some("00000000-0000-4000-8000-000000000001")).unwrap(),
            "00000000-0000-4000-8000-000000000001"
        );
        for raw in [
            None,
            Some(""),
            Some("not-a-uuid"),
            Some(" 00000000-0000-4000-8000-000000000001"),
        ] {
            let error = parse_invoice_id(raw).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED");
            assert_eq!(error.message, "Use a valid document identifier.");
        }
    }

    #[test]
    fn permission_names_match_ts_sources() {
        assert_eq!(cashier_permission("pos"), "pos.sell");
        assert_eq!(cashier_permission("pms"), "pms.cashier");
        assert_eq!(read_permission("pos"), "pos.read");
        assert_eq!(read_permission("pms"), "pms.cashier");
        assert_eq!(REVIEW_PERMISSION, "finance.approve");
        assert_eq!(
            ROUTE_PATH,
            "/api/v1/holdings/{holding_slug}/hospitality-tax-documents"
        );
        assert_eq!(INVOICE_ID_PARAM, "invoiceId");
    }
}
