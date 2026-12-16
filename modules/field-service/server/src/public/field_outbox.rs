//! Read-only owner classification for the outer Field dependency projector.
//! Quarantine is intentionally broader than eligible; malformed owned events
//! must not fall back to the legacy projector. No mutation authority is granted.
pub const CONTRACT_VERSION: &str = "field-outbox-projection.v1";
pub const QUARANTINE: &str = r##"(e.event_type LIKE 'field.order.%' OR e.event_type LIKE 'field.agreement.%')
"##;
pub const ELIGIBLE: &str = r##"(
 (e.aggregate_type='field_order' AND e.event_type IN ('field.order.request','field.order.create','field.order.schedule','field.order.dispatch','field.order.start','field.order.exception','field.order.resume','field.order.complete','field.order.cancel','field.order.release-billing','field.order.reserve-part','field.order.issue-part')
  AND EXISTS(SELECT 1 FROM field_service_orders s WHERE s.id=e.aggregate_id AND s.company_id=e.payload_json::jsonb->>'companyId' AND s.version>=e.aggregate_version))
 OR (e.aggregate_type='field_agreement' AND e.event_type IN ('field.agreement.create','field.agreement.activate','field.agreement.reject','field.agreement.retire')
  AND EXISTS(SELECT 1 FROM field_service_agreements s WHERE s.id=e.aggregate_id AND s.company_id=e.payload_json::jsonb->>'companyId' AND s.version>=e.aggregate_version))
)
"##;
