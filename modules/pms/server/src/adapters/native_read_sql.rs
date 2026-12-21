//! Owner-owned caller-unit read plans for PMS. Generated from the retired
//! TypeScript SELECT literal with its exact positional payload; the mounted
//! axum `pms/command-plan` route resolves the kind here and returns the
//! statement for the caller to prepare and run on its own already-open unit.
//!
//! Reads carry no receipt/audit/outbox ledger: the caller runs them on the same
//! unit as the surrounding work, so they observe uncommitted effects. No SQL is
//! ever accepted from the wire and no TypeScript SQL remains for these kinds.

use std::sync::OnceLock;

/// A planned owner read. `kind` is the allow-listed discriminator, `sql` the
/// exact statement the retired owner literal bound and `bind_count` the
/// positional argument count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeReadStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

/// Native successor of the TypeScript `readPmsInventoryCommand` read. The owner
/// plans this literal; the caller executes it on its open unit with the same
/// `[propertyId, propertyId]` binds.
pub const PMS_RD_INVENTORY_COMMAND: &str = "pms_rd_inventory_command";
pub const PMS_RD_COMMAND_INVENTORY_LEDGER: &str = "pms_rd_command_inventory_ledger";
pub const PMS_RD_COMMAND_FX_RATE: &str = "pms_rd_command_fx_rate";
pub const PMS_RD_COMMAND_MARKETING_CAMPAIGN: &str = "pms_rd_command_marketing_campaign";
pub const PMS_RD_COMMAND_MONEY_SNAPSHOT: &str = "pms_rd_command_money_snapshot";
/// Native successors of the owner-local booking-change idempotency reads. They
/// carry no receipt/audit/outbox ledger and touch no refund or lock path; the
/// caller runs them on its already-open booking transaction.
pub const PMS_RD_BOOKING_CHANGE: &str = "pms_rd_booking_change";
pub const PMS_RD_BOOKING_CHANGE_PENDING: &str = "pms_rd_booking_change_pending";
pub const PMS_RD_BOOKING_PAYMENT: &str = "pms_rd_booking_payment";
/// Native successors of the owner-local Finance posting journal lookups. Fixed
/// SQL with positional binds, no ledger/receipt/outbox and no lock/refund path;
/// the caller runs them on its already-open unit.
pub const PMS_RD_POSTING_CHARGE: &str = "pms_rd_posting_charge";
pub const PMS_RD_POSTING_BY_RECORD: &str = "pms_rd_posting_by_record";
/// Native successors of the owner-local pending charge-correction lookups. Fixed
/// SQL with positional binds, no ledger/receipt/outbox and no lock/refund path;
/// the caller runs them on its already-open unit.
pub const PMS_RD_CHARGE_CORRECTION_PENDING: &str = "pms_rd_charge_correction_pending";
pub const PMS_RD_CHARGE_CORRECTION_PENDING_COUNT: &str = "pms_rd_charge_correction_pending_count";
/// Native successor of the owner-local `readPmsGuestCommandRecord` fixed SQL.
/// No ledger/receipt/outbox and no lock/refund path; the caller runs it on its
/// already-open guest command unit with the same `[propertyId, guestId]` binds.
pub const PMS_RD_GUEST_COMMAND_RECORD: &str = "pms_rd_guest_command_record";
/// Native successors of the owner-local `pms_documents` point reads by id. Fixed
/// SQL with one positional bind, no ledger/receipt/outbox and no lock/refund
/// path; the caller runs them on its already-open unit.
pub const PMS_RD_DOCUMENT_BY_ID: &str = "pms_rd_document_by_id";
pub const PMS_RD_DOCUMENT_SNAPSHOT: &str = "pms_rd_document_snapshot";
/// Native successor of the owner-local hospitality day-control `pms_properties`
/// config point read. Fixed SQL with two positional binds, no ledger/receipt/outbox
/// and no lock/refund path; the caller runs it on its already-open unit.
pub const PMS_RD_PROPERTY_CONFIG: &str = "pms_rd_property_config";
/// Native successors of the owner-local hospitality day-control count reads for
/// pending hotel transfers and unposted booking receipts. Fixed SQL with no
/// ledger/receipt/outbox and no lock/refund path; the caller runs them on its
/// already-open unit.
pub const PMS_RD_PENDING_HOTEL_TRANSFERS: &str = "pms_rd_pending_hotel_transfers";
pub const PMS_RD_UNPOSTED_BOOKING_RECEIPTS: &str = "pms_rd_unposted_booking_receipts";
/// Native successor of the owner-local hospitality day-control unposted counter
/// receipt count read. Fixed SQL with four positional binds, no
/// ledger/receipt/outbox and no lock/refund path; the caller runs it on its
/// already-open unit.
pub const PMS_RD_UNPOSTED_COUNTER_RECEIPTS: &str = "pms_rd_unposted_counter_receipts";
/// Native successor of the owner-local hospitality-setup property list read.
/// Fixed SQL with two positional binds, no ledger/receipt/outbox and no
/// lock/refund path; the caller runs it on its already-open unit.
pub const PMS_RD_HOSPITALITY_SETUP_PROPERTIES: &str = "pms_rd_hospitality_setup_properties";
/// Native successors of the owner-local attachment read-source image reads.
/// Fixed SQL with two positional binds each, no ledger/receipt/outbox and no
/// lock/refund path; the caller runs them on its already-open read unit. The
/// separate `LOCK TABLE` lease stays on the caller's connection.
pub const PMS_RD_ATTACHMENT_PROPERTY_IMAGE: &str = "pms_rd_attachment_property_image";
pub const PMS_RD_ATTACHMENT_RECORD_IMAGE: &str = "pms_rd_attachment_record_image";
/// Native successor of the owner-local `pmsDocumentQueries.relatedPostings`
/// fixed SQL. Fixed SQL with two positional binds, no ledger/receipt/outbox and
/// no lock/refund path; the caller runs it on its already-open read unit.
pub const PMS_RD_DOCUMENT_RELATED_POSTINGS: &str = "pms_rd_document_related_postings";
/// Native successors of the owner-local `posGuestAccountInterface` hotel and
/// choice reads. Fixed SQL with three and four positional binds respectively,
/// no ledger/receipt/outbox and no lock/refund path; the caller runs them on
/// its already-open read unit. The `assertDay` `FOR SHARE` read stays in the
/// caller's TypeScript unit and is not one of these kinds.
pub const PMS_RD_POS_GUEST_HOTELS: &str = "pms_rd_pos_guest_hotels";
pub const PMS_RD_POS_GUEST_CHOICES: &str = "pms_rd_pos_guest_choices";
/// Native successors of the owner-local `posStripePmsFacts` byte-identical
/// point reads. Fixed SQL with four positional binds, no ledger/receipt/outbox
/// and no lock/refund path; the caller runs them on its already-open read unit.
/// Dedicated refund-state and FOR UPDATE reads stay in the caller's TypeScript unit.
pub const PMS_RD_POS_STRIPE_PAYMENT: &str = "pms_rd_pos_stripe_payment";
pub const PMS_RD_POS_BOOKING_PAYMENT: &str = "pms_rd_pos_booking_payment";
/// Native successor of the owner-local `readPmsBookingPayments3` read in
/// `pos-stripe-facts.ts` (r37 booking-payment id head plus its status tail).
/// Fixed SQL with four positional binds, no ledger/receipt/outbox and no
/// lock/refund path; the caller runs it on its already-open read unit.
pub const PMS_RD_POS_BOOKING_PAYMENT_ID_STATUS: &str = "pms_rd_pos_booking_payment_id_status";
/// Native successors of the remaining `posStripePmsFacts` reads in
/// `pos-stripe-facts.ts`: the r37 stripe-payment id heads plus their
/// `state='succeeded'` tails (`readPmsStripePayments3/4`) and the r34
/// refund-request id head plus its provider tail
/// (`readPmsBookingRefundRequests1`). Fixed SQL with four positional binds
/// each, no ledger/receipt/outbox and no lock path; the caller runs them on
/// its already-open read unit.
pub const PMS_RD_POS_STRIPE_PAYMENT_ID_SUCCEEDED: &str = "pms_rd_pos_stripe_payment_id_succeeded";
pub const PMS_RD_POS_STRIPE_PAYMENT_REFUND_ID_SUCCEEDED: &str =
    "pms_rd_pos_stripe_payment_refund_id_succeeded";
pub const PMS_RD_POS_BOOKING_REFUND_REQUEST: &str = "pms_rd_pos_booking_refund_request";
/// Native successors of the owner-local `readPmsProperties1/2` reads in
/// `pos-stripe-facts.ts` (retired r33 closed booking/stripe source union).
/// Fixed SQL with one positional bind each, no ledger/receipt/outbox and no
/// lock/refund path; the caller runs them on its already-open read unit.
pub const PMS_RD_POS_PROPERTY_CONFIG_BOOKING: &str = "pms_rd_pos_property_config_booking";
pub const PMS_RD_POS_PROPERTY_CONFIG_STRIPE: &str = "pms_rd_pos_property_config_stripe";
/// Native successors of the owner-local `pms-stripe.ts` byte-identical plain
/// payment point reads. Fixed SQL with one/two positional binds, no
/// ledger/receipt/outbox and no lock/refund path; the caller runs them on its
/// already-open read unit. The FOR UPDATE and refund-state reads stay in the
/// caller's TypeScript unit.
pub const PMS_RD_STRIPE_PAYMENT_BY_ID: &str = "pms_rd_stripe_payment_by_id";
pub const PMS_RD_STRIPE_PAYMENT_BY_ID_COMPANY: &str = "pms_rd_stripe_payment_by_id_company";
pub const PMS_RD_STRIPE_PAYMENT_PROPERTY: &str = "pms_rd_stripe_payment_property";
/// Native successors of the owner-local scoped-records command readers. Each
/// expands the retired TypeScript template literal byte-for-byte (the scoped
/// projection and member-predicate fragments are inlined at generation time).
/// No ledger/receipt/outbox and no lock/refund path; the caller runs the exact
/// statement on its already-open read unit. Any FOR UPDATE/FOR SHARE/LOCK TABLE
/// read stays inline in the caller's TypeScript unit.
pub const PMS_RD_STAY_COMMAND: &str = "pms_rd_stay_command";
pub const PMS_RD_CASHIER_COMMAND: &str = "pms_rd_cashier_command";
pub const PMS_RD_POS_COMMAND: &str = "pms_rd_pos_command";
pub const PMS_RD_NIGHT_COMMAND: &str = "pms_rd_night_command";
/// Native successors of the owner-local `hotelSources` recursive-CTE read (eleven
/// positional binds) and the housekeeping command snapshot read (four positional
/// binds). Both are non-lock reads: the caller runs them on its already-open unit
/// with the same payload, so a caller holding the property row `FOR UPDATE`
/// observes its own uncommitted state. The property lock read itself stays in the
/// caller's TypeScript unit.
pub const PMS_RD_HOTEL_SOURCES: &str = "pms_rd_hotel_sources";
pub const PMS_RD_HOUSEKEEPING_COMMAND: &str = "pms_rd_housekeeping_command";
/// Native successor of the owner-local `sectionRelatedRecords` section-list read.
/// The 4281-byte retired TypeScript template is expanded byte-identically here with
/// 29 positional binds in the scout order. No lock, refund or ledger path; the caller
/// runs it on its already-open unit and decodes rows with `decodePmsRecord`.
pub const PMS_RD_SECTION_RELATED_RECORDS: &str = "pms_rd_section_related_records";
/// Native successor of the owner-local `pms/guest-document.ts` document point
/// read. Fixed SQL with three positional binds, no ledger/receipt/outbox and no
/// lock/refund path; the guest booking document transaction runs it on its
/// already-open unit with the same `[id, propertyId, reservationId]` payload.
pub const PMS_RD_GUEST_BOOKING_DOCUMENT: &str = "pms_rd_guest_booking_document";
/// Native successor of the owner-local home `hotelMetrics` property-scope read.
/// The exact retained statement (the same bytes as the owner read port in
/// `home_metrics_postgres.rs`, with `$1..$5` numbered by `?` placeholders) with
/// five positional binds; no ledger/receipt/outbox and no lock/refund path. The
/// caller runs it on its already-open unit with the retained Company/branch scope.
pub const PMS_RD_HOTEL_METRICS: &str = "pms_rd_hotel_metrics";
/// Native successors of the owner-local `pms-booking.ts` receipt point reads.
/// Fixed SQL with one/two positional binds, no ledger/receipt/outbox and no
/// lock/refund path; the caller runs them on its already-open booking unit.
/// The receipt idempotency writes and conflict locks stay in the caller.
pub const PMS_RD_BOOKING_RECEIPT_BY_ATTEMPT: &str = "pms_rd_booking_receipt_by_attempt";
/// Native successors of the owner-local booking companion reads used when a
/// management token opens a reservation: the guest-document list and the
/// pending change-payment point read. Fixed SQL with three/one positional
/// binds, no ledger/receipt/outbox and no lock/refund path; the caller runs
/// them on its already-open booking transaction.
pub const PMS_RD_BOOKING_DOCUMENTS: &str = "pms_rd_booking_documents";
pub const PMS_RD_CHANGE_PAYMENT_PENDING: &str = "pms_rd_change_payment_pending";
/// Native successors of the paired refund-allocation companion reads used
/// together when reviewing a refund request. Fixed SQL with one positional
/// bind each, no ledger/receipt/outbox and no lock/refund decision; the caller
/// runs them on its already-open refund transaction. Refund-state decisions
/// and FOR UPDATE locks stay in the caller.
pub const PMS_RD_BOOKING_ALLOCATIONS: &str = "pms_rd_booking_allocations";
pub const PMS_RD_REFUND_REQUEST_ALLOCATIONS: &str = "pms_rd_refund_request_allocations";
/// Native successors of the owner-local `pms.ts` transfer/document companion
/// reads. Fixed SQL with two positional binds each, no ledger/receipt/outbox
/// and no lock/refund path; the caller runs them on its already-open unit.
pub const PMS_RD_TRANSFER_REQUESTS: &str = "pms_rd_transfer_requests";
pub const PMS_RD_GUEST_DOCUMENTS: &str = "pms_rd_guest_documents";
/// Native successors of the owner-local `pms.ts` fixed allocation-existence
/// and pending-job list reads. Fixed SQL with two/four positional binds, no
/// ledger/receipt/outbox and no lock/refund path; the caller runs them on its
/// already-open unit. The property FOR UPDATE lock stays in the caller.
pub const PMS_RD_BOOKING_ALLOCATION_EXISTS: &str = "pms_rd_booking_allocation_exists";
pub const PMS_RD_PENDING_JOBS: &str = "pms_rd_pending_jobs";
/// Native successors of the owner-local `pms-booking.ts` property-scope and
/// records-list reads. Each has two closed variants (branch filter / date
/// search) with the exact retired SQL bytes and 2/3 and 1/3 positional binds.
/// No ledger/receipt/outbox and no lock/refund path; the caller runs them on
/// its already-open booking unit.
pub const PMS_RD_BOOKING_PROPERTY_SCOPE: &str = "pms_rd_booking_property_scope";
pub const PMS_RD_BOOKING_PROPERTY_SCOPE_BRANCH: &str = "pms_rd_booking_property_scope_branch";
pub const PMS_RD_BOOKING_RECORDS: &str = "pms_rd_booking_records";
pub const PMS_RD_BOOKING_RECORDS_SEARCH: &str = "pms_rd_booking_records_search";
/// Native successor of the owner-local `pms-booking.ts` published-booking
/// publication-id selector. Fixed SQL with zero binds, no
/// ledger/receipt/outbox and no lock path; the caller runs it on its
/// already-open booking unit, then runs the Files approved-publications
/// read with the filtered ids as one JSON-array bind.
pub const PMS_RD_BOOKING_PUBLICATION_IDS: &str = "pms_rd_booking_publication_ids";
/// Native successors of the owner-local `pms.ts` guest-account sum and
/// charge-correction reads. Fixed SQL with one/three and two positional binds;
/// the correction read has two closed variants (front-mode requestedBy filter
/// or pending state). No ledger/receipt/outbox and no lock/refund path; the
/// caller runs them on its already-open unit.
pub const PMS_RD_GUEST_ACCOUNT_SUMS: &str = "pms_rd_guest_account_sums";
pub const PMS_RD_CHARGE_CORRECTIONS: &str = "pms_rd_charge_corrections";
pub const PMS_RD_CHARGE_CORRECTIONS_FRONT: &str = "pms_rd_charge_corrections_front";
/// Native successors of the retired r46 two-column point reads. Three fixed
/// kinds, no ledger/receipt/outbox and no lock/refund path; the caller runs
/// them on its already-open unit. The FOR KEY SHARE sibling of the property
/// scope read stays in the caller.
pub const PMS_RD_BOOKING_TOKEN: &str = "pms_rd_booking_token";
pub const PMS_RD_STRIPE_PAYMENT_KEY: &str = "pms_rd_stripe_payment_key";
pub const PMS_RD_PROPERTY_SCOPE: &str = "pms_rd_property_scope";
/// Native successor of the owner-local hospitality day-control
/// `failedCounterRefunds` count. Fixed SQL with four positional binds, no
/// ledger/receipt/outbox and no lock path; the same read-only diagnostic count
/// the other day-control counter closure kinds already own.
pub const PMS_RD_FAILED_COUNTER_REFUNDS: &str = "pms_rd_failed_counter_refunds";
/// Native successors of the owner-local reservation-property probe and the
/// rollout setup-readiness probe. Fixed SQL with one positional bind each, no
/// ledger/receipt/outbox and no lock path; the caller runs them on its
/// already-open unit. The readiness head inlines the closed r22 room/rate
/// witnesses byte-for-byte.
pub const PMS_RD_RESERVATION_PROPERTY: &str = "pms_rd_reservation_property";
pub const PMS_RD_ROLLOUT_SETUP_READY: &str = "pms_rd_rollout_setup_ready";
/// Native successors of the paired attachment owner-fact reads used by the
/// Finance attachment boundary. Fixed SQL with two positional binds each, no
/// ledger/receipt/outbox and no lock path; the caller runs them on its unit.
pub const PMS_RD_ATTACHMENT_OWNER_FACT: &str = "pms_rd_attachment_owner_fact";
pub const PMS_RD_ATTACHMENT_PROPERTY_OWNER: &str = "pms_rd_attachment_property_owner";
/// Native successor of the owner-local `readPmsDashboard` records read. The
/// retired template is expanded byte-for-byte from the r24 projection head,
/// the r42 ordered-records tail and the closed stay predicate; four positional
/// binds. No ledger/receipt/outbox and no lock/refund path; the caller runs it
/// on its already-open unit.
pub const PMS_RD_DASHBOARD_RECORDS: &str = "pms_rd_dashboard_records";
/// Native successors of the owner-local record detail and choices reads. The
/// retired templates are expanded byte-for-byte from the r24/r26/r31/r35/r45
/// fragments; the choices read has two closed variants (block group filter or
/// default) with seven positional binds each. No ledger/receipt/outbox and no
/// lock path; the caller runs them on its already-open unit.
pub const PMS_RD_RECORD_DETAIL: &str = "pms_rd_record_detail";
pub const PMS_RD_PMS_CHOICES: &str = "pms_rd_pms_choices";
pub const PMS_RD_PMS_CHOICES_BLOCK: &str = "pms_rd_pms_choices_block";
/// Native successor of the owner-local `operationRelatedRecords` read. The
/// retired template is expanded byte-for-byte from the r24/r25/r26/r35/r38/r45
/// fragments with five positional binds. No ledger/receipt/outbox and no lock
/// path; the caller runs it on its already-open unit.
pub const PMS_RD_OPERATION_RELATED_RECORDS: &str = "pms_rd_operation_related_records";
/// Native successors of the owner-local operations/section paged list reads.
/// Fixed SQL with sixteen/fifteen positional binds, no ledger/receipt/outbox
/// and no lock path; the caller runs them on its already-open unit.
pub const PMS_RD_OPERATIONS_PAGE: &str = "pms_rd_operations_page";
pub const PMS_RD_SECTION_PAGE: &str = "pms_rd_section_page";
const SQL_INVENTORY_COMMAND: &str = "SELECT id,kind,data_json,version,updated_at FROM pms_records \
WHERE property_id=? AND kind IN ('room_type','room','rate','block','item','credit') \
UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records \
WHERE property_id=? AND kind='stay' AND data_json::jsonb->>'state' IN ('reserved','in_house') \
ORDER BY id";
const READ_INVENTORY_COMMAND: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_INVENTORY_COMMAND,
    sql: SQL_INVENTORY_COMMAND,
    bind_count: 2,
};

/// `SELECT request_hash,state FROM pms_booking_changes WHERE id=? AND reservation_id=?`
const SQL_BOOKING_CHANGE: &str =
    "SELECT request_hash,state FROM pms_booking_changes WHERE id=? AND reservation_id=?";
const READ_BOOKING_CHANGE: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_CHANGE,
    sql: SQL_BOOKING_CHANGE,
    bind_count: 2,
};
/// `SELECT id FROM pms_booking_changes WHERE reservation_id=? AND state='payment_pending' AND expires_at>? LIMIT 1`
const SQL_BOOKING_CHANGE_PENDING: &str = "SELECT id FROM pms_booking_changes WHERE reservation_id=? AND state='payment_pending' AND expires_at>? LIMIT 1";
const READ_BOOKING_CHANGE_PENDING: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_CHANGE_PENDING,
    sql: SQL_BOOKING_CHANGE_PENDING,
    bind_count: 2,
};
/// `SELECT id FROM pms_booking_payments WHERE proposal_id=?`
const SQL_BOOKING_PAYMENT: &str = "SELECT id FROM pms_booking_payments WHERE proposal_id=?";
const READ_BOOKING_PAYMENT: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_PAYMENT,
    sql: SQL_BOOKING_PAYMENT,
    bind_count: 1,
};

/// `SELECT journal_id FROM pms_postings WHERE property_id=? AND record_id IN (SELECT id FROM pms_records WHERE property_id=? AND kind='entry' AND data_json::jsonb->>'guestAccountId'=?) AND source_key LIKE '%:charge' ORDER BY business_date,source_key LIMIT 1`
const SQL_POSTING_CHARGE: &str = "SELECT journal_id FROM pms_postings WHERE property_id=? AND record_id IN (SELECT id FROM pms_records WHERE property_id=? AND kind='entry' AND data_json::jsonb->>'guestAccountId'=?) AND source_key LIKE '%:charge' ORDER BY business_date,source_key LIMIT 1";
const READ_POSTING_CHARGE: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_POSTING_CHARGE,
    sql: SQL_POSTING_CHARGE,
    bind_count: 3,
};
/// `SELECT journal_id FROM pms_postings WHERE property_id=? AND record_id=? ORDER BY source_key LIMIT 1`
const SQL_POSTING_BY_RECORD: &str = "SELECT journal_id FROM pms_postings WHERE property_id=? AND record_id=? ORDER BY source_key LIMIT 1";
const READ_POSTING_BY_RECORD: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_POSTING_BY_RECORD,
    sql: SQL_POSTING_BY_RECORD,
    bind_count: 2,
};

/// `SELECT 1 FROM pms_charge_corrections WHERE entry_id=? AND status='pending'`
const SQL_CHARGE_CORRECTION_PENDING: &str =
    "SELECT 1 FROM pms_charge_corrections WHERE entry_id=? AND status='pending'";
const READ_CHARGE_CORRECTION_PENDING: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_CHARGE_CORRECTION_PENDING,
    sql: SQL_CHARGE_CORRECTION_PENDING,
    bind_count: 1,
};
/// `SELECT count(*) n FROM pms_charge_corrections WHERE company_id=? AND property_id=? AND status='pending'`
const SQL_CHARGE_CORRECTION_PENDING_COUNT: &str = "SELECT count(*) n FROM pms_charge_corrections WHERE company_id=? AND property_id=? AND status='pending'";
const READ_CHARGE_CORRECTION_PENDING_COUNT: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_CHARGE_CORRECTION_PENDING_COUNT,
    sql: SQL_CHARGE_CORRECTION_PENDING_COUNT,
    bind_count: 2,
};

/// `SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind='guest' AND id=?`
const SQL_GUEST_COMMAND_RECORD: &str = "SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind='guest' AND id=?";
const READ_GUEST_COMMAND_RECORD: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_GUEST_COMMAND_RECORD,
    sql: SQL_GUEST_COMMAND_RECORD,
    bind_count: 2,
};

/// `SELECT * FROM pms_documents WHERE id=?`
const SQL_DOCUMENT_BY_ID: &str = "SELECT * FROM pms_documents WHERE id=?";
const READ_DOCUMENT_BY_ID: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_DOCUMENT_BY_ID,
    sql: SQL_DOCUMENT_BY_ID,
    bind_count: 1,
};
/// `SELECT property_id,snapshot_json FROM pms_documents WHERE id=?`
const SQL_DOCUMENT_SNAPSHOT: &str =
    "SELECT property_id,snapshot_json FROM pms_documents WHERE id=?";
const READ_DOCUMENT_SNAPSHOT: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_DOCUMENT_SNAPSHOT,
    sql: SQL_DOCUMENT_SNAPSHOT,
    bind_count: 1,
};
/// `SELECT config_json FROM pms_properties WHERE id=? AND company_id=?`
const SQL_PROPERTY_CONFIG: &str =
    "SELECT config_json FROM pms_properties WHERE id=? AND company_id=?";
const READ_PROPERTY_CONFIG: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_PROPERTY_CONFIG,
    sql: SQL_PROPERTY_CONFIG,
    bind_count: 2,
};
/// `SELECT count(*) n FROM pms_transfer_requests WHERE company_id=? AND property_id=? AND business_date=? AND state='pending'`
const SQL_PENDING_HOTEL_TRANSFERS: &str = "SELECT count(*) n FROM pms_transfer_requests WHERE company_id=? AND property_id=? AND business_date=? AND state='pending'";
const READ_PENDING_HOTEL_TRANSFERS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_PENDING_HOTEL_TRANSFERS,
    sql: SQL_PENDING_HOTEL_TRANSFERS,
    bind_count: 3,
};
/// Retired TypeScript literal (newline and four-space indentation preserved):
/// `SELECT count(*) n FROM pms_booking_payments\n    WHERE property_id=? AND company_id=? AND paid_at IS NOT NULL AND status IN ('payment_pending','expired')\n    AND to_char(to_timestamp(paid_at/1000.0) AT TIME ZONE ?,'YYYY-MM-DD')<=?`
const SQL_UNPOSTED_BOOKING_RECEIPTS: &str = "SELECT count(*) n FROM pms_booking_payments\n    WHERE property_id=? AND company_id=? AND paid_at IS NOT NULL AND status IN ('payment_pending','expired')\n    AND to_char(to_timestamp(paid_at/1000.0) AT TIME ZONE ?,'YYYY-MM-DD')<=?";
const READ_UNPOSTED_BOOKING_RECEIPTS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_UNPOSTED_BOOKING_RECEIPTS,
    sql: SQL_UNPOSTED_BOOKING_RECEIPTS,
    bind_count: 4,
};
/// Retired TypeScript literal (newline and four-space indentation preserved):
/// `SELECT count(*) n FROM pms_stripe_payments\n    WHERE property_id=? AND company_id=? AND received_at IS NOT NULL AND state IN ('requested','pending','cancelled')\n    AND to_char(to_timestamp(received_at/1000.0) AT TIME ZONE ?,'YYYY-MM-DD')<=?`
const SQL_UNPOSTED_COUNTER_RECEIPTS: &str = "SELECT count(*) n FROM pms_stripe_payments\n    WHERE property_id=? AND company_id=? AND received_at IS NOT NULL AND state IN ('requested','pending','cancelled')\n    AND to_char(to_timestamp(received_at/1000.0) AT TIME ZONE ?,'YYYY-MM-DD')<=?";
const READ_UNPOSTED_COUNTER_RECEIPTS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_UNPOSTED_COUNTER_RECEIPTS,
    sql: SQL_UNPOSTED_COUNTER_RECEIPTS,
    bind_count: 4,
};
/// Retired TypeScript literal:
/// `SELECT id,name,state,business_date FROM pms_properties WHERE company_id=? AND branch_id=? ORDER BY name`
const SQL_HOSPITALITY_SETUP_PROPERTIES: &str = "SELECT id,name,state,business_date FROM pms_properties WHERE company_id=? AND branch_id=? ORDER BY name";
const READ_HOSPITALITY_SETUP_PROPERTIES: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_HOSPITALITY_SETUP_PROPERTIES,
    sql: SQL_HOSPITALITY_SETUP_PROPERTIES,
    bind_count: 2,
};

/// `SELECT to_jsonb(p)::text image FROM pms_properties p WHERE p.id=? AND p.company_id=?`
const SQL_ATTACHMENT_PROPERTY_IMAGE: &str =
    "SELECT to_jsonb(p)::text image FROM pms_properties p WHERE p.id=? AND p.company_id=?";
const READ_ATTACHMENT_PROPERTY_IMAGE: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_ATTACHMENT_PROPERTY_IMAGE,
    sql: SQL_ATTACHMENT_PROPERTY_IMAGE,
    bind_count: 2,
};
/// `SELECT jsonb_build_object('property',to_jsonb(p),'record',to_jsonb(r))::text image FROM pms_records r JOIN pms_properties p ON p.id=r.property_id WHERE r.id=? AND p.company_id=?`
const SQL_ATTACHMENT_RECORD_IMAGE: &str = "SELECT jsonb_build_object('property',to_jsonb(p),'record',to_jsonb(r))::text image FROM pms_records r JOIN pms_properties p ON p.id=r.property_id WHERE r.id=? AND p.company_id=?";
const READ_ATTACHMENT_RECORD_IMAGE: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_ATTACHMENT_RECORD_IMAGE,
    sql: SQL_ATTACHMENT_RECORD_IMAGE,
    bind_count: 2,
};

/// Retired TypeScript literal (newline and four-space indentation preserved):
/// `SELECT DISTINCT pp.journal_id FROM pms_postings pp JOIN pms_records r ON r.id=pp.record_id AND r.property_id=pp.property_id\n    WHERE pp.property_id=? AND r.kind='entry' AND r.data_json::jsonb->>'guestAccountId'=(SELECT guest_account_id FROM pms_documents WHERE id=?)`
const SQL_DOCUMENT_RELATED_POSTINGS: &str = "SELECT DISTINCT pp.journal_id FROM pms_postings pp JOIN pms_records r ON r.id=pp.record_id AND r.property_id=pp.property_id\n    WHERE pp.property_id=? AND r.kind='entry' AND r.data_json::jsonb->>'guestAccountId'=(SELECT guest_account_id FROM pms_documents WHERE id=?)";
const READ_DOCUMENT_RELATED_POSTINGS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_DOCUMENT_RELATED_POSTINGS,
    sql: SQL_DOCUMENT_RELATED_POSTINGS,
    bind_count: 2,
};

/// Retired TypeScript literal:
/// `SELECT id,name,branch_id FROM pms_properties WHERE company_id=? AND (?::text IS NULL OR branch_id=?) ORDER BY name,id LIMIT 100`
const SQL_POS_GUEST_HOTELS: &str = "SELECT id,name,branch_id FROM pms_properties WHERE company_id=? AND (?::text IS NULL OR branch_id=?) ORDER BY name,id LIMIT 100";
const READ_POS_GUEST_HOTELS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_POS_GUEST_HOTELS,
    sql: SQL_POS_GUEST_HOTELS,
    bind_count: 3,
};
/// Retired TypeScript literal (newline and eight-space indentation preserved):
/// `SELECT p.id property_id,p.version property_version,s.id stay_id,\n        r.data_json::jsonb->>'number' room_number,g.data_json::jsonb->>'name' guest_name\n        FROM pms_properties p JOIN pms_records s ON s.property_id=p.id AND s.kind='stay'\n        JOIN pms_records a ON a.id=s.data_json::jsonb->>'guestAccountId' AND a.property_id=p.id AND a.kind='guest_account'\n        JOIN pms_records r ON r.id=s.data_json::jsonb->>'roomId' AND r.property_id=p.id AND r.kind='room'\n        JOIN pms_records g ON g.id=s.data_json::jsonb->>'guestId' AND g.property_id=p.id AND g.kind='guest'\n        WHERE p.company_id=? AND p.branch_id=? AND p.id=? AND p.state='open' AND p.config_json::jsonb->>'currency'=?\n        AND s.data_json::jsonb->>'state'='in_house' AND a.data_json::jsonb->>'state'='open'\n        AND COALESCE(a.data_json::jsonb->>'invoiceId','')='' ORDER BY r.data_json::jsonb->>'number',s.id LIMIT 100`
const SQL_POS_GUEST_CHOICES: &str = "SELECT p.id property_id,p.version property_version,s.id stay_id,\n        r.data_json::jsonb->>'number' room_number,g.data_json::jsonb->>'name' guest_name\n        FROM pms_properties p JOIN pms_records s ON s.property_id=p.id AND s.kind='stay'\n        JOIN pms_records a ON a.id=s.data_json::jsonb->>'guestAccountId' AND a.property_id=p.id AND a.kind='guest_account'\n        JOIN pms_records r ON r.id=s.data_json::jsonb->>'roomId' AND r.property_id=p.id AND r.kind='room'\n        JOIN pms_records g ON g.id=s.data_json::jsonb->>'guestId' AND g.property_id=p.id AND g.kind='guest'\n        WHERE p.company_id=? AND p.branch_id=? AND p.id=? AND p.state='open' AND p.config_json::jsonb->>'currency'=?\n        AND s.data_json::jsonb->>'state'='in_house' AND a.data_json::jsonb->>'state'='open'\n        AND COALESCE(a.data_json::jsonb->>'invoiceId','')='' ORDER BY r.data_json::jsonb->>'number',s.id LIMIT 100";
const READ_POS_GUEST_CHOICES: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_POS_GUEST_CHOICES,
    sql: SQL_POS_GUEST_CHOICES,
    bind_count: 4,
};

/// Retired TypeScript literal (byte-identical in readPmsStripePayments1/2):
/// `SELECT id FROM pms_stripe_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=?`
const SQL_POS_STRIPE_PAYMENT: &str = "SELECT id FROM pms_stripe_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=?";
const READ_POS_STRIPE_PAYMENT: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_POS_STRIPE_PAYMENT,
    sql: SQL_POS_STRIPE_PAYMENT,
    bind_count: 4,
};
/// Retired TypeScript literal (byte-identical in readPmsBookingPayments1/2):
/// `SELECT id FROM pms_booking_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=?`
const SQL_POS_BOOKING_PAYMENT: &str = "SELECT id FROM pms_booking_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=?";
const READ_POS_BOOKING_PAYMENT: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_POS_BOOKING_PAYMENT,
    sql: SQL_POS_BOOKING_PAYMENT,
    bind_count: 4,
};
/// Retired TypeScript literal (byte-identical in readPmsBookingPayments3):
/// `SELECT id FROM pms_booking_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=? AND status IN ('confirmed','cancelled','refund_review')`
const SQL_POS_BOOKING_PAYMENT_ID_STATUS: &str = "SELECT id FROM pms_booking_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=? AND status IN ('confirmed','cancelled','refund_review')";
const READ_POS_BOOKING_PAYMENT_ID_STATUS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_POS_BOOKING_PAYMENT_ID_STATUS,
    sql: SQL_POS_BOOKING_PAYMENT_ID_STATUS,
    bind_count: 4,
};
/// Retired TypeScript recomposition (r37 `PMS_STRIPE_PAYMENT_ID_HEAD_SQL` plus
/// the `readPmsStripePayments3` tail, byte-identical):
/// `SELECT id FROM pms_stripe_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=? AND state='succeeded'`
const SQL_POS_STRIPE_PAYMENT_ID_SUCCEEDED: &str = "SELECT id FROM pms_stripe_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=? AND state='succeeded'";
const READ_POS_STRIPE_PAYMENT_ID_SUCCEEDED: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_POS_STRIPE_PAYMENT_ID_SUCCEEDED,
    sql: SQL_POS_STRIPE_PAYMENT_ID_SUCCEEDED,
    bind_count: 4,
};
/// Retired TypeScript recomposition (r37 `PMS_STRIPE_PAYMENT_ID_HEAD_SQL` plus
/// the `readPmsStripePayments4` tail, byte-identical):
/// `SELECT id FROM pms_stripe_payments WHERE refund_id=? AND company_id=? AND account_id=? AND livemode=? AND state='succeeded'`
const SQL_POS_STRIPE_PAYMENT_REFUND_ID_SUCCEEDED: &str = "SELECT id FROM pms_stripe_payments WHERE refund_id=? AND company_id=? AND account_id=? AND livemode=? AND state='succeeded'";
const READ_POS_STRIPE_PAYMENT_REFUND_ID_SUCCEEDED: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_POS_STRIPE_PAYMENT_REFUND_ID_SUCCEEDED,
    sql: SQL_POS_STRIPE_PAYMENT_REFUND_ID_SUCCEEDED,
    bind_count: 4,
};
/// Retired TypeScript recomposition (r34 `requestId` join head plus the
/// `readPmsBookingRefundRequests1` tail, byte-identical):
/// `SELECT r.id FROM pms_booking_refund_requests r JOIN pms_booking_payments p ON p.id=r.payment_id WHERE r.provider_id=? AND p.company_id=? AND p.account_id=? AND p.livemode=?`
const SQL_POS_BOOKING_REFUND_REQUEST: &str = "SELECT r.id FROM pms_booking_refund_requests r JOIN pms_booking_payments p ON p.id=r.payment_id WHERE r.provider_id=? AND p.company_id=? AND p.account_id=? AND p.livemode=?";
const READ_POS_BOOKING_REFUND_REQUEST: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_POS_BOOKING_REFUND_REQUEST,
    sql: SQL_POS_BOOKING_REFUND_REQUEST,
    bind_count: 4,
};

/// Retired TypeScript literal (byte-identical in readPmsProperties1):
/// `SELECT p.config_json FROM pms_properties p JOIN pms_booking_payments b ON b.property_id=p.id WHERE b.company_id=? ORDER BY b.created_at LIMIT 1`
const SQL_POS_PROPERTY_CONFIG_BOOKING: &str = "SELECT p.config_json FROM pms_properties p JOIN pms_booking_payments b ON b.property_id=p.id WHERE b.company_id=? ORDER BY b.created_at LIMIT 1";
const READ_POS_PROPERTY_CONFIG_BOOKING: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_POS_PROPERTY_CONFIG_BOOKING,
    sql: SQL_POS_PROPERTY_CONFIG_BOOKING,
    bind_count: 1,
};
/// Retired TypeScript literal (byte-identical in readPmsProperties2):
/// `SELECT p.config_json FROM pms_properties p JOIN pms_stripe_payments m ON m.property_id=p.id WHERE m.company_id=? ORDER BY m.created_at LIMIT 1`
const SQL_POS_PROPERTY_CONFIG_STRIPE: &str = "SELECT p.config_json FROM pms_properties p JOIN pms_stripe_payments m ON m.property_id=p.id WHERE m.company_id=? ORDER BY m.created_at LIMIT 1";
const READ_POS_PROPERTY_CONFIG_STRIPE: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_POS_PROPERTY_CONFIG_STRIPE,
    sql: SQL_POS_PROPERTY_CONFIG_STRIPE,
    bind_count: 1,
};

/// Retired TypeScript literal (byte-identical in readPmsStripePayments2/4/5/13):
/// `SELECT * FROM pms_stripe_payments WHERE id=?`
const SQL_STRIPE_PAYMENT_BY_ID: &str = "SELECT * FROM pms_stripe_payments WHERE id=?";
const READ_STRIPE_PAYMENT_BY_ID: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_STRIPE_PAYMENT_BY_ID,
    sql: SQL_STRIPE_PAYMENT_BY_ID,
    bind_count: 1,
};
/// Retired TypeScript literal (byte-identical in readPmsStripePayments3/16):
/// `SELECT * FROM pms_stripe_payments WHERE id=? AND company_id=?`
const SQL_STRIPE_PAYMENT_BY_ID_COMPANY: &str =
    "SELECT * FROM pms_stripe_payments WHERE id=? AND company_id=?";
const READ_STRIPE_PAYMENT_BY_ID_COMPANY: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_STRIPE_PAYMENT_BY_ID_COMPANY,
    sql: SQL_STRIPE_PAYMENT_BY_ID_COMPANY,
    bind_count: 2,
};
/// Retired TypeScript literal (byte-identical in readPmsStripePayments9/11):
/// `SELECT property_id FROM pms_stripe_payments WHERE id=? AND company_id=?`
const SQL_STRIPE_PAYMENT_PROPERTY: &str =
    "SELECT property_id FROM pms_stripe_payments WHERE id=? AND company_id=?";
const READ_STRIPE_PAYMENT_PROPERTY: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_STRIPE_PAYMENT_PROPERTY,
    sql: SQL_STRIPE_PAYMENT_PROPERTY,
    bind_count: 2,
};

/// Retired TypeScript literal (`readPmsStayCommand`) with every shared fragment
/// expanded byte-identically; six positional binds.
const SQL_STAY_COMMAND: &str = "WITH scope AS (\n          SELECT ?::text property_id, ?::text target_id, ?::text target_kind,\n            ?::text guest_id, ?::text account_id, ?::text room_id\n        ), target AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n          WHERE r.property_id=q.property_id AND r.kind=q.target_kind AND r.id=q.target_id\n        ), booking_ids AS (\n          SELECT CASE WHEN kind='reservation' THEN id ELSE data_json::jsonb->>'reservationId' END id FROM target\n        ), siblings AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n          WHERE r.property_id=q.property_id AND r.kind='stay'\n            AND r.data_json::jsonb->>'reservationId' IN (SELECT id FROM booking_ids)\n        ), account_candidates AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n          WHERE r.property_id=q.property_id AND r.kind='guest_account'\n            AND r.data_json::jsonb->>'reservationId' IN (SELECT id FROM booking_ids)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest_account'\n              AND r.id IN (SELECT data_json::jsonb->>'guestAccountId' FROM siblings)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest_account' AND r.id=q.account_id\n        ), accounts AS MATERIALIZED (\n          SELECT * FROM account_candidates\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest_account' AND r.data_json::jsonb->>'state'='credit'\n              AND r.data_json::jsonb->>'partyId' IN (SELECT data_json::jsonb->>'partyId' FROM account_candidates WHERE data_json::jsonb->>'state'='credit')\n        ), affected_rooms AS (\n          SELECT data_json::jsonb->>'roomId' id FROM target WHERE kind='stay'\n          UNION SELECT room_id FROM scope\n        ), selected AS (\n          SELECT * FROM target\n          UNION SELECT * FROM siblings\n          UNION SELECT * FROM accounts\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind IN ('room_type','room','rate','block','item','credit')\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='stay' AND r.data_json::jsonb->>'state' IN ('reserved','in_house')\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='reservation' AND r.id IN (SELECT id FROM booking_ids)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind IN ('entry','refund') AND r.data_json::jsonb->>'guestAccountId' IN (SELECT id FROM accounts)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest' AND (r.id=q.guest_id\n              OR r.id IN (SELECT data_json::jsonb->>'guestId' FROM siblings)\n              OR r.id IN (SELECT data_json::jsonb->>'guestId' FROM accounts)\n              OR r.id IN (SELECT data_json::jsonb->>'guestId' FROM pms_records WHERE property_id=q.property_id AND kind='reservation' AND id IN (SELECT id FROM booking_ids)))\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='task' AND r.data_json::jsonb->>'roomId' IN (SELECT id FROM affected_rooms)\n        ) SELECT * FROM selected ORDER BY updated_at,id";
const READ_STAY_COMMAND: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_STAY_COMMAND,
    sql: SQL_STAY_COMMAND,
    bind_count: 6,
};

/// Retired TypeScript literal (`readPmsCashierCommand`) with every shared fragment
/// expanded byte-identically; five positional binds.
const SQL_CASHIER_COMMAND: &str = "WITH scope AS (\n          SELECT ?::text property_id, ?::text target_id, ?::text target_kind, ?::text shift_id, ?::text user_id\n        ), target AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n          WHERE r.property_id=q.property_id AND r.kind=CASE WHEN q.target_kind='account_close' THEN 'guest_account' ELSE q.target_kind END AND r.id=q.target_id\n        ), account_ids AS (\n          SELECT CASE WHEN kind='refund' THEN data_json::jsonb->>'guestAccountId' ELSE id END id\n          FROM target WHERE kind IN ('guest_account','refund')\n        ), accounts AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n          WHERE r.property_id=q.property_id AND r.kind='guest_account' AND r.id IN (SELECT id FROM account_ids)\n        ), selected AS (\n          SELECT * FROM target\n          UNION SELECT * FROM accounts\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind IN ('rate','credit','item')\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind IN ('entry','refund')\n              AND r.data_json::jsonb->>'guestAccountId' IN (SELECT id FROM account_ids)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest'\n              AND r.id IN (SELECT data_json::jsonb->>'guestId' FROM accounts)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND q.target_kind='account_close' AND r.kind='stay'\n              AND r.data_json::jsonb->>'guestAccountId' IN (SELECT id FROM account_ids)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='shift' AND (r.id=q.shift_id OR\n              (q.target_kind='new_shift' AND r.data_json::jsonb->>'userId'=q.user_id AND r.data_json::jsonb->>'state'='open'))\n        ) SELECT * FROM selected ORDER BY updated_at,id";
const READ_CASHIER_COMMAND: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_CASHIER_COMMAND,
    sql: SQL_CASHIER_COMMAND,
    bind_count: 5,
};

/// Retired TypeScript literal (`readPmsPosCommand`) with every shared fragment
/// expanded byte-identically; three positional binds.
const SQL_POS_COMMAND: &str = "WITH scope AS (\n          SELECT ?::text property_id,?::text stay_id,?::text source_key\n        ), source AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='entry' AND r.data_json::jsonb->>'sourceKey'=q.source_key\n        ), stays AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='stay' AND r.id=q.stay_id\n        ), account_ids AS (\n          SELECT data_json::jsonb->>'guestAccountId' id FROM source\n          UNION SELECT data_json::jsonb->>'guestAccountId' id FROM stays\n        ), accounts AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest_account' AND r.id IN (SELECT id FROM account_ids)\n        ), selected AS (\n          SELECT * FROM source UNION SELECT * FROM stays UNION SELECT * FROM accounts\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind IN ('entry','refund')\n              AND r.data_json::jsonb->>'guestAccountId' IN (SELECT id FROM account_ids)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='entry'\n              AND r.data_json::jsonb->>'originalId' IN (SELECT id FROM source)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest'\n              AND r.id IN (SELECT data_json::jsonb->>'guestId' FROM accounts UNION SELECT data_json::jsonb->>'guestId' FROM stays)\n        ) SELECT * FROM selected ORDER BY updated_at,id";
const READ_POS_COMMAND: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_POS_COMMAND,
    sql: SQL_POS_COMMAND,
    bind_count: 3,
};

/// Retired TypeScript literal (`readPmsNightCommand`) with every shared fragment
/// expanded byte-identically; three positional binds.
const SQL_NIGHT_COMMAND: &str = "WITH scope AS (\n          SELECT ?::text property_id,?::text business_date,?::text target_id\n        ), stays AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='stay' AND r.data_json::jsonb->>'state' IN ('reserved','in_house')\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='stay'\n              AND r.data_json::jsonb->>'departure'>q.business_date AND r.data_json::jsonb->>'arrival'<=q.business_date\n        ), accounts AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest_account'\n              AND r.id IN (SELECT data_json::jsonb->>'guestAccountId' FROM stays)\n        ), selected AS (\n          SELECT * FROM stays UNION SELECT * FROM accounts\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind IN ('room_type','room','rate','block','item','credit')\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind IN ('entry','refund')\n              AND r.data_json::jsonb->>'guestAccountId' IN (SELECT id FROM accounts)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest' AND r.id IN (\n              SELECT data_json::jsonb->>'guestId' FROM stays UNION SELECT data_json::jsonb->>'guestId' FROM accounts)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='night' AND (r.id=q.target_id OR r.data_json::jsonb->>'date'=q.business_date)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='shift' AND (\n              r.data_json::jsonb->>'state'='open' OR (r.data_json::jsonb->>'state'='closed' AND r.data_json::jsonb->'variance' IS DISTINCT FROM '0'::jsonb))\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='task' AND r.data_json::jsonb->>'type'='stayover'\n              AND r.data_json::jsonb->>'date'=(q.business_date::date+1)::text\n              AND r.data_json::jsonb->>'roomId' IN (SELECT data_json::jsonb->>'roomId' FROM stays)\n        ) SELECT * FROM selected ORDER BY updated_at,id";
const READ_NIGHT_COMMAND: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_NIGHT_COMMAND,
    sql: SQL_NIGHT_COMMAND,
    bind_count: 3,
};

/// Retired TypeScript literal (`pmsHotelSources`) with the recursive CTE kept
/// byte-identically, including its single-space line-leading indentation; eleven
/// positional binds.
const SQL_HOTEL_SOURCES: &str = "WITH RECURSIVE roots AS (\n SELECT r.id FROM pms_records r WHERE r.property_id=? AND r.kind='entry' AND r.data_json::jsonb->>'sourceKey' LIKE 'night:%'\n UNION ALL SELECT r.id FROM pms_records r JOIN roots e ON r.data_json::jsonb->>'originalId'=e.id WHERE r.property_id=? AND r.kind='entry' AND r.id<>e.id\n ), sources AS (\n SELECT r.* FROM pms_records r WHERE r.property_id=? AND (\n (? IN ('occupancy','revpar') AND r.kind='room' AND r.data_json::jsonb->>'active'='true' AND NOT EXISTS(SELECT 1 FROM pms_records b WHERE b.property_id=r.property_id AND b.kind='block' AND b.data_json::jsonb->>'state'='active' AND b.data_json::jsonb->>'kind'='maintenance' AND b.data_json::jsonb->>'from'<=? AND b.data_json::jsonb->>'roomId'=r.id))\n OR (? IN ('occupancy','adr') AND r.kind='stay' AND r.data_json::jsonb->>'state' IN ('in_house','checked_out') AND r.data_json::jsonb->>'arrival'<=? AND r.data_json::jsonb->>'departure'>?)\n OR (?<>'occupancy' AND r.kind='entry' AND r.id IN (SELECT id FROM roots) AND r.data_json::jsonb->>'date'=? AND r.data_json::jsonb->>'kind' IN ('charge','adjustment'))\n )) SELECT id,kind,version,data_json FROM sources ORDER BY kind,id LIMIT 31 OFFSET ?";
const READ_HOTEL_SOURCES: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_HOTEL_SOURCES,
    sql: SQL_HOTEL_SOURCES,
    bind_count: 11,
};

/// Retired TypeScript literal (`readPmsHousekeepingCommand`) with its ten-space
/// and eight-space indentation preserved byte-identically; four positional
/// binds. No lock clause: the property `FOR UPDATE` read remains on the caller.
const SQL_HOUSEKEEPING_COMMAND: &str = "WITH target AS (\n          SELECT CASE WHEN kind='task' THEN data_json::jsonb->>'roomId' ELSE id END room_id FROM pms_records WHERE property_id=? AND kind=? AND id=?\n        ) SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r JOIN target t ON\n          (r.kind='room' AND r.id=t.room_id) OR (r.kind='task' AND r.data_json::jsonb->>'roomId'=t.room_id)\n          OR (r.kind='stay' AND r.data_json::jsonb->>'roomId'=t.room_id AND r.data_json::jsonb->>'state'='in_house')\n          WHERE r.property_id=? ORDER BY r.id";
const READ_HOUSEKEEPING_COMMAND: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_HOUSEKEEPING_COMMAND,
    sql: SQL_HOUSEKEEPING_COMMAND,
    bind_count: 4,
};
/// Retired TypeScript literal (`sectionRelatedRecords`) expanded byte-for-byte from
/// fragments r24/r25/r26/r31/r35/r38/r42/r44/r45; 29 positional binds. No lock clause.
const SQL_SECTION_RELATED_RECORDS: &str = "WITH chosen AS (\n   SELECT id,kind,data_json::jsonb data FROM pms_records WHERE property_id=? AND id IN (SELECT jsonb_array_elements_text(?::jsonb))\n ), guest_history AS (\n   SELECT id,data_json::jsonb data,row_number() OVER(PARTITION BY data_json::jsonb->>'guestId' ORDER BY data_json::jsonb->>'arrival' DESC,id) position\n   FROM pms_records WHERE property_id=? AND kind='stay' AND data_json::jsonb->>'guestId' IN (SELECT id FROM chosen WHERE kind='guest')\n ), stays AS (\n   SELECT id,data FROM chosen WHERE kind='stay'\n   UNION SELECT st.id,st.data FROM chosen account JOIN LATERAL (\n     SELECT id,data_json::jsonb data FROM pms_records WHERE property_id=? AND kind='stay'\n       AND data_json::jsonb->>'guestAccountId'=account.id OFFSET 0\n   ) st ON true WHERE account.kind='guest_account'\n   UNION SELECT id,data_json::jsonb data FROM pms_records WHERE property_id=? AND kind='stay' AND (\n     (data_json::jsonb->>'state'='in_house' AND ((? AND data_json::jsonb->>'roomId' IN (SELECT id FROM chosen WHERE kind='room')) OR ?))\n     OR (? AND ((data_json::jsonb->>'state'='reserved' AND data_json::jsonb->>'arrival'<=?) OR (data_json::jsonb->>'state'='in_house')))\n   ) UNION SELECT id,data FROM guest_history WHERE position<=20\n ), guestAccounts AS (SELECT id FROM chosen WHERE kind='guest_account' UNION SELECT data->>'guestAccountId' FROM stays UNION SELECT data->>'guestAccountId' FROM chosen),\n room_ids AS (SELECT id FROM chosen WHERE kind='room' UNION SELECT data->>'roomId' FROM stays UNION SELECT data->>'roomId' FROM chosen),\n recent_tasks AS (\n   SELECT id FROM pms_records WHERE property_id=? AND ? AND kind='task'\n     AND data_json::jsonb->>'roomId' IN (SELECT id FROM room_ids) AND data_json::jsonb->>'state' IN ('done','superseded')\n     ORDER BY updated_at DESC,id LIMIT 50\n ),\n inventory_recent AS (\n   SELECT id,kind,data_json::jsonb data FROM pms_records WHERE property_id=? AND ? AND (\n     (kind='lost' AND (data_json::jsonb->>'state'='stored' OR data_json::jsonb->>'foundDate' BETWEEN ? AND ?))\n     OR (kind='movement' AND data_json::jsonb->>'date' BETWEEN ? AND ?)\n   ) ORDER BY updated_at DESC,id LIMIT 50\n ), linked_ids AS (\n   SELECT id FROM chosen UNION SELECT id FROM stays UNION SELECT id FROM guestAccounts\n   UNION SELECT data->>'reservationId' FROM stays\n   UNION SELECT data->>'guestId' FROM stays UNION SELECT data->>'guestId' FROM chosen\n ), selected_records AS (\n SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=?\n AND kind IN ('room','guest','room_type','rate','entry','refund','correction','task','block','shift','item','lost','movement') AND (\n   id IN (SELECT id FROM chosen) OR id IN (SELECT id FROM stays)\n   OR (kind='reservation' AND id IN (SELECT data->>'reservationId' FROM stays))\n   OR (kind='guest' AND id IN (SELECT data->>'guestId' FROM stays UNION SELECT data->>'guestId' FROM chosen))\n   OR (kind='room' AND (? OR id IN (SELECT id FROM room_ids)))\n   OR (kind='guest' AND ? AND id IN (SELECT id FROM pms_records WHERE property_id=? AND kind='guest' ORDER BY updated_at DESC,id LIMIT 50))\n   OR (kind IN ('room_type','rate') AND (? OR ? OR id IN (SELECT data->>'typeId' FROM stays UNION SELECT data->>'rateId' FROM stays)))\n   OR (kind='guest_account' AND id IN (SELECT id FROM guestAccounts))\n   OR (kind IN ('entry','refund','correction') AND data_json::jsonb->>'guestAccountId' IN (SELECT id FROM guestAccounts))\n   OR (kind='task' AND ? AND data_json::jsonb->>'roomId' IN (SELECT id FROM room_ids) AND (data_json::jsonb->>'state' NOT IN ('done','superseded') OR id IN (SELECT id FROM recent_tasks)))\n   OR (kind='block' AND ? AND data_json::jsonb->>'roomId' IN (SELECT id FROM room_ids) AND data_json::jsonb->>'state'='active')\n   OR (kind='shift' AND (? OR ?) AND (data_json::jsonb->>'state'='open' OR (? AND data_json::jsonb->>'state'='closed' AND (data_json::jsonb->>'variance')::bigint<>0)))\n   OR (kind='item' AND id IN (SELECT data->>'itemId' FROM inventory_recent WHERE kind='movement'))\n   OR id IN (SELECT id FROM inventory_recent)\n ) UNION SELECT related.* FROM linked_ids linked JOIN LATERAL (\n SELECT id,kind,data_json,version,updated_at FROM pms_records\n WHERE property_id=? AND id=linked.id OFFSET 0\n ) related ON true\n ) SELECT * FROM selected_records ORDER BY updated_at,id";
const READ_SECTION_RELATED_RECORDS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_SECTION_RELATED_RECORDS,
    sql: SQL_SECTION_RELATED_RECORDS,
    bind_count: 29,
};
/// Retired TypeScript literal from `pms/guest-document.ts`, byte-for-byte, with
/// the same three positional binds and no lock clause.
const SQL_GUEST_BOOKING_DOCUMENT: &str = "SELECT d.kind,d.snapshot_json,d.created_at FROM pms_documents d JOIN pms_records f ON f.id=d.guest_account_id AND f.property_id=d.property_id AND f.kind='guest_account'\nWHERE d.id=? AND d.property_id=? AND f.data_json::jsonb->>'reservationId'=? AND d.kind IN ('invoice','receipt','refund','credit_note')";
const READ_GUEST_BOOKING_DOCUMENT: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_GUEST_BOOKING_DOCUMENT,
    sql: SQL_GUEST_BOOKING_DOCUMENT,
    bind_count: 3,
};
/// Retired owner `hotelMetrics` statement, expanded byte-for-byte from the
/// retained property-scope projection with `?` placeholders. Five positional
/// binds in the source order: company, branch twice, property twice.
const SQL_HOTEL_METRICS: &str = r#"SELECT p.id,p.name,p.branch_id,p.business_date,p.state,p.config_json::jsonb->>'currency' currency,
    (SELECT count(*) FROM pms_records r WHERE r.property_id=p.id AND r.kind='room' AND r.data_json::jsonb->>'active'='true') room_count,
    (SELECT count(*) FROM pms_records r WHERE r.property_id=p.id AND r.kind='room' AND r.data_json::jsonb->>'active'='true'
      AND r.data_json::jsonb->>'cleanliness'='inspected') inspected,
    (SELECT count(*) FROM pms_records r WHERE r.property_id=p.id AND r.kind='room' AND r.data_json::jsonb->>'active'='true'
      AND NOT EXISTS(SELECT 1 FROM pms_records b WHERE b.property_id=p.id AND b.kind='block' AND b.data_json::jsonb->>'state'='active'
        AND b.data_json::jsonb->>'kind'='maintenance' AND b.data_json::jsonb->>'from'<=p.business_date AND b.data_json::jsonb->>'roomId'=r.id)) capacity,
    (SELECT count(*) FROM pms_records s WHERE s.property_id=p.id AND s.kind='stay' AND s.data_json::jsonb->>'state' IN ('in_house','checked_out')
      AND s.data_json::jsonb->>'arrival'<=p.business_date AND s.data_json::jsonb->>'departure'>p.business_date) sold,
    (SELECT count(*) FROM pms_records s WHERE s.property_id=p.id AND s.kind='stay' AND s.data_json::jsonb->>'state'='reserved' AND s.data_json::jsonb->>'arrival'<=p.business_date) arrivals,
    (SELECT count(*) FROM pms_records s WHERE s.property_id=p.id AND s.kind='stay' AND s.data_json::jsonb->>'state'='in_house' AND s.data_json::jsonb->>'departure'<=p.business_date) departures
    FROM pms_properties p WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.id=?)
    ORDER BY p.name,p.id"#;
const READ_HOTEL_METRICS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_HOTEL_METRICS,
    sql: SQL_HOTEL_METRICS,
    bind_count: 5,
};
const SQL_BOOKING_RECEIPT_BY_ATTEMPT: &str = "SELECT response_json FROM pms_booking_receipts WHERE reservation_id=? AND response_json::jsonb->>'attemptId'=? LIMIT 1";
const READ_BOOKING_RECEIPT_BY_ATTEMPT: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_RECEIPT_BY_ATTEMPT,
    sql: SQL_BOOKING_RECEIPT_BY_ATTEMPT,
    bind_count: 2,
};
/// Retired TypeScript literals from `pms-booking.ts`, byte-for-byte.
const SQL_BOOKING_DOCUMENTS: &str = "SELECT id,kind,created_at FROM pms_documents WHERE property_id=? AND guest_account_id IN (SELECT id FROM pms_records WHERE property_id=? AND kind='guest_account' AND data_json::jsonb->>'reservationId'=?) ORDER BY created_at DESC LIMIT 100";
const READ_BOOKING_DOCUMENTS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_DOCUMENTS,
    sql: SQL_BOOKING_DOCUMENTS,
    bind_count: 3,
};
const SQL_CHANGE_PAYMENT_PENDING: &str = "SELECT id,expires_at FROM pms_booking_payments WHERE reservation_id=? AND purpose='change' AND status='payment_pending' ORDER BY created_at DESC LIMIT 1";
const READ_CHANGE_PAYMENT_PENDING: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_CHANGE_PAYMENT_PENDING,
    sql: SQL_CHANGE_PAYMENT_PENDING,
    bind_count: 1,
};
/// Retired TypeScript literals from `pms-booking-refunds.ts`, byte-for-byte.
/// The second is the rendered r46 `refundRequestAllocations` head.
const SQL_BOOKING_ALLOCATIONS: &str = "SELECT stay_id,guest_account_id,entry_id,amount_minor FROM pms_booking_allocations WHERE payment_id=? ORDER BY stay_id";
const READ_BOOKING_ALLOCATIONS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_ALLOCATIONS,
    sql: SQL_BOOKING_ALLOCATIONS,
    bind_count: 1,
};
const SQL_REFUND_REQUEST_ALLOCATIONS: &str =
    "SELECT amount_minor,allocations_json FROM pms_booking_refund_requests WHERE payment_id=?";
const READ_REFUND_REQUEST_ALLOCATIONS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_REFUND_REQUEST_ALLOCATIONS,
    sql: SQL_REFUND_REQUEST_ALLOCATIONS,
    bind_count: 1,
};
/// Retired TypeScript literals from `pms.ts`, byte-for-byte.
const SQL_TRANSFER_REQUESTS: &str = "SELECT * FROM pms_transfer_requests WHERE company_id=? AND property_id=? ORDER BY created_at DESC LIMIT 100";
const READ_TRANSFER_REQUESTS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_TRANSFER_REQUESTS,
    sql: SQL_TRANSFER_REQUESTS,
    bind_count: 2,
};
const SQL_GUEST_DOCUMENTS: &str = "SELECT COALESCE(finance_id,id) id,snapshot_json FROM pms_documents WHERE property_id=? AND guest_account_id=? AND (kind='receipt' OR (kind='opening' AND finance_id IS NOT NULL)) ORDER BY created_at,id";
const READ_GUEST_DOCUMENTS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_GUEST_DOCUMENTS,
    sql: SQL_GUEST_DOCUMENTS,
    bind_count: 2,
};
/// Retired TypeScript literals from `pms.ts`, byte-for-byte.
const SQL_BOOKING_ALLOCATION_EXISTS: &str =
    "SELECT id FROM pms_booking_allocations WHERE guest_account_id IN (?,?) LIMIT 1";
const READ_BOOKING_ALLOCATION_EXISTS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_ALLOCATION_EXISTS,
    sql: SQL_BOOKING_ALLOCATION_EXISTS,
    bind_count: 2,
};
const SQL_PENDING_JOBS: &str = "SELECT id,property_id,actor_json FROM pms_jobs WHERE state IN ('pending','running') AND (?::text IS NULL OR property_id=?) AND (?::text IS NULL OR id=?) ORDER BY updated_at LIMIT 4";
const READ_PENDING_JOBS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_PENDING_JOBS,
    sql: SQL_PENDING_JOBS,
    bind_count: 4,
};
/// Retired TypeScript literals from `pms-booking.ts`, byte-for-byte. The two
/// records variants preserve the original bind order (property, departure,
/// arrival).
const SQL_BOOKING_PROPERTY_SCOPE: &str =
    "SELECT id FROM pms_properties WHERE id=? AND company_id=?";
const READ_BOOKING_PROPERTY_SCOPE: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_PROPERTY_SCOPE,
    sql: SQL_BOOKING_PROPERTY_SCOPE,
    bind_count: 2,
};
const SQL_BOOKING_PROPERTY_SCOPE_BRANCH: &str =
    "SELECT id FROM pms_properties WHERE id=? AND company_id=? AND branch_id=?";
const READ_BOOKING_PROPERTY_SCOPE_BRANCH: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_PROPERTY_SCOPE_BRANCH,
    sql: SQL_BOOKING_PROPERTY_SCOPE_BRANCH,
    bind_count: 3,
};
const SQL_BOOKING_RECORDS: &str = "SELECT * FROM pms_records WHERE property_id=? ORDER BY id";
const READ_BOOKING_RECORDS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_RECORDS,
    sql: SQL_BOOKING_RECORDS,
    bind_count: 1,
};
const SQL_BOOKING_RECORDS_SEARCH: &str = "SELECT * FROM pms_records WHERE property_id=? AND (kind IN ('room_type','room','rate') OR (kind='block' AND data_json::jsonb->>'state'='active') OR (kind='stay' AND data_json::jsonb->>'state' IN ('reserved','in_house') AND data_json::jsonb->>'arrival' < ? AND data_json::jsonb->>'departure' > ?)) ORDER BY id";
const READ_BOOKING_RECORDS_SEARCH: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_RECORDS_SEARCH,
    sql: SQL_BOOKING_RECORDS_SEARCH,
    bind_count: 3,
};
const SQL_BOOKING_PUBLICATION_IDS: &str = "SELECT jsonb_array_elements(config_json::jsonb->'booking'->'images')->>'publicationId' FROM pms_properties WHERE config_json::jsonb->'booking'->>'published'='true' UNION SELECT image->>'publicationId' FROM pms_properties CROSS JOIN LATERAL jsonb_array_elements(config_json::jsonb->'booking'->'roomContent') room CROSS JOIN LATERAL jsonb_array_elements(room->'images') image WHERE config_json::jsonb->'booking'->>'published'='true'";
const READ_BOOKING_PUBLICATION_IDS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_PUBLICATION_IDS,
    sql: SQL_BOOKING_PUBLICATION_IDS,
    bind_count: 0,
};
/// Retired TypeScript literals from `pms.ts`, byte-for-byte, with the closed
/// correction variant inlined at generation time.
const SQL_GUEST_ACCOUNT_SUMS: &str = r#"SELECT COALESCE(SUM((data_json::jsonb->>'due')::bigint),0)::double precision due,
      COALESCE(SUM((data_json::jsonb->>'advance')::bigint),0)::double precision advance,
      COALESCE(SUM((data_json::jsonb->>'deposit')::bigint),0)::double precision deposit
      FROM pms_records WHERE property_id=? AND kind='guest_account'"#;
const READ_GUEST_ACCOUNT_SUMS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_GUEST_ACCOUNT_SUMS,
    sql: SQL_GUEST_ACCOUNT_SUMS,
    bind_count: 1,
};
const SQL_CHARGE_CORRECTIONS: &str = r#"SELECT c.id,c.entry_id,c.guest_account_id,c.status,c.version,c.reason,c.requested_by,c.reviewed_by,c.review_reason,c.reversal_entry_id,c.created_at,
        e.data_json::jsonb->>'kind' entry_kind,e.data_json::jsonb->>'description' entry_description,(e.data_json::jsonb->>'total')::bigint entry_total
        FROM pms_charge_corrections c JOIN pms_records e ON e.id=c.entry_id AND e.property_id=c.property_id
        WHERE c.company_id=? AND c.property_id=? AND c.status='pending' ORDER BY c.created_at DESC LIMIT 100"#;
const SQL_CHARGE_CORRECTIONS_FRONT: &str = r#"SELECT c.id,c.entry_id,c.guest_account_id,c.status,c.version,c.reason,c.requested_by,c.reviewed_by,c.review_reason,c.reversal_entry_id,c.created_at,
        e.data_json::jsonb->>'kind' entry_kind,e.data_json::jsonb->>'description' entry_description,(e.data_json::jsonb->>'total')::bigint entry_total
        FROM pms_charge_corrections c JOIN pms_records e ON e.id=c.entry_id AND e.property_id=c.property_id
        WHERE c.company_id=? AND c.property_id=? AND c.requested_by=? ORDER BY c.created_at DESC LIMIT 100"#;
const READ_CHARGE_CORRECTIONS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_CHARGE_CORRECTIONS,
    sql: SQL_CHARGE_CORRECTIONS,
    bind_count: 2,
};
const READ_CHARGE_CORRECTIONS_FRONT: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_CHARGE_CORRECTIONS_FRONT,
    sql: SQL_CHARGE_CORRECTIONS_FRONT,
    bind_count: 3,
};
/// Retired r46 two-column point reads, byte-for-byte.
const SQL_BOOKING_TOKEN: &str =
    "SELECT property_id,reservation_id FROM pms_booking_tokens WHERE token_hash=? AND expires_at>?";
const READ_BOOKING_TOKEN: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_TOKEN,
    sql: SQL_BOOKING_TOKEN,
    bind_count: 2,
};
const SQL_STRIPE_PAYMENT_KEY: &str = "SELECT id,request_hash FROM pms_stripe_payments WHERE id=?";
const READ_STRIPE_PAYMENT_KEY: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_STRIPE_PAYMENT_KEY,
    sql: SQL_STRIPE_PAYMENT_KEY,
    bind_count: 1,
};
const SQL_PROPERTY_SCOPE: &str = "SELECT company_id,branch_id FROM pms_properties WHERE id=?";
const READ_PROPERTY_SCOPE: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_PROPERTY_SCOPE,
    sql: SQL_PROPERTY_SCOPE,
    bind_count: 1,
};
/// Retired TypeScript literal from `hospitality-day-controls.ts`, byte-for-byte.
const SQL_FAILED_COUNTER_REFUNDS: &str = r#"SELECT count(*) n FROM pms_stripe_payments
    WHERE property_id=? AND company_id=? AND (refund_state='failed' OR (refund_state IN ('approved','processing','requires_action') AND last_error IS NOT NULL))
    AND to_char(to_timestamp(COALESCE(received_at,created_at)/1000.0) AT TIME ZONE ?,'YYYY-MM-DD')<=?"#;
const READ_FAILED_COUNTER_REFUNDS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_FAILED_COUNTER_REFUNDS,
    sql: SQL_FAILED_COUNTER_REFUNDS,
    bind_count: 4,
};
/// Retired TypeScript literals, byte-for-byte with the closed witnesses inlined.
const SQL_RESERVATION_PROPERTY: &str =
    "SELECT property_id FROM pms_records WHERE id=? AND kind='reservation'";
const READ_RESERVATION_PROPERTY: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_RESERVATION_PROPERTY,
    sql: SQL_RESERVATION_PROPERTY,
    bind_count: 1,
};
const SQL_ROLLOUT_SETUP_READY: &str = r#"SELECT 1 FROM pms_properties p WHERE p.company_id=? AND p.state='open'
      AND p.config_json::jsonb->>'currency'='THB'
      AND COALESCE(p.config_json::jsonb->>'approvedBy','')<>''
      AND EXISTS(SELECT 1 FROM pms_records r WHERE r.property_id=p.id AND r.kind='room')
      AND EXISTS(SELECT 1 FROM pms_records r WHERE r.property_id=p.id AND r.kind='rate') LIMIT 1"#;
const READ_ROLLOUT_SETUP_READY: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_ROLLOUT_SETUP_READY,
    sql: SQL_ROLLOUT_SETUP_READY,
    bind_count: 1,
};
/// Retired TypeScript literals, byte-for-byte (the first inlines the closed
/// r36 ownerFact head).
const SQL_ATTACHMENT_OWNER_FACT: &str = r#"SELECT p.company_id,p.branch_id,NULL::text department_id,r.version,r.kind
       FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
       WHERE r.id=? AND p.company_id=?"#;
const READ_ATTACHMENT_OWNER_FACT: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_ATTACHMENT_OWNER_FACT,
    sql: SQL_ATTACHMENT_OWNER_FACT,
    bind_count: 2,
};
const SQL_ATTACHMENT_PROPERTY_OWNER: &str = "SELECT company_id,branch_id,NULL::text department_id,version FROM pms_properties WHERE id=? AND company_id=?";
const READ_ATTACHMENT_PROPERTY_OWNER: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_ATTACHMENT_PROPERTY_OWNER,
    sql: SQL_ATTACHMENT_PROPERTY_OWNER,
    bind_count: 2,
};
/// Retired TypeScript template `pmsDashboardRecordsSql`, byte-for-byte rendered.
const SQL_DASHBOARD_RECORDS: &str = r#"WITH selected_stays AS MATERIALIZED (
 SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind='stay' AND (data_json::jsonb->>'state' IN ('reserved','in_house') OR
    data_json::jsonb->>'arrival'=? OR data_json::jsonb->>'departure'=?)
), scope AS (SELECT ?::text property_id), selected_records AS (
 SELECT * FROM selected_stays
 UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records
 WHERE property_id=(SELECT property_id FROM scope) AND kind IN ('room_type','room','rate')
 UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records
 WHERE property_id=(SELECT property_id FROM scope) AND kind='task' AND data_json::jsonb->>'state' NOT IN ('done','superseded')
 UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records
 WHERE property_id=(SELECT property_id FROM scope) AND kind='guest_account' AND data_json::jsonb->>'state'!='closed' AND (data_json::jsonb->>'due')::bigint>0
 UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records
 WHERE property_id=(SELECT property_id FROM scope) AND kind='guest' AND id IN (SELECT data_json::jsonb->>'guestId' FROM selected_stays)
) SELECT * FROM selected_records ORDER BY updated_at,id"#;
const READ_DASHBOARD_RECORDS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_DASHBOARD_RECORDS,
    sql: SQL_DASHBOARD_RECORDS,
    bind_count: 4,
};
/// Retired TypeScript templates, byte-for-byte rendered.
const SQL_RECORD_DETAIL: &str = r#"WITH selected AS (
      SELECT id,kind,data_json::jsonb data FROM pms_records WHERE property_id=? AND id=?
    ), related AS (
      SELECT id FROM selected UNION
      SELECT value FROM selected CROSS JOIN LATERAL jsonb_each_text(data)
        WHERE key IN ('guestId','reservationId','guestAccountId','roomId','typeId','rateId')
    ) SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=?
      AND (id IN (SELECT id FROM related) OR (kind='entry' AND data_json::jsonb->>'guestAccountId' IN
        (SELECT id FROM selected WHERE kind='guest_account' UNION SELECT data->>'guestAccountId' FROM selected)))
    ORDER BY updated_at,id"#;
const READ_RECORD_DETAIL: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_RECORD_DETAIL,
    sql: SQL_RECORD_DETAIL,
    bind_count: 3,
};
const SQL_PMS_CHOICES: &str = r#"WITH matched AS (
  SELECT id FROM pms_records WHERE property_id=? AND kind=? 
  AND (?='' OR position(lower(?) in lower(concat_ws(' ',data_json::jsonb->>'name',data_json::jsonb->>'email',id)))>0)
  ORDER BY data_json::jsonb->>'name',id LIMIT 50
 ) SELECT id,kind,version,updated_at,data_json
 FROM pms_records WHERE property_id=? AND kind=? 
 AND (id IN (SELECT id FROM matched) OR id=?) ORDER BY data_json::jsonb->>'name',id"#;
const READ_PMS_CHOICES: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_PMS_CHOICES,
    sql: SQL_PMS_CHOICES,
    bind_count: 7,
};
const SQL_PMS_CHOICES_BLOCK: &str = r#"WITH matched AS (
  SELECT id FROM pms_records WHERE property_id=? AND kind=? AND data_json::jsonb->>'kind'='group' AND data_json::jsonb->>'state'='active' AND COALESCE(data_json::jsonb->>'bookingChangeId','')=''
  AND (?='' OR position(lower(?) in lower(concat_ws(' ',data_json::jsonb->>'name',data_json::jsonb->>'email',id)))>0)
  ORDER BY data_json::jsonb->>'name',id LIMIT 50
 ) SELECT id,kind,version,updated_at,data_json
 FROM pms_records WHERE property_id=? AND kind=? AND data_json::jsonb->>'kind'='group' AND data_json::jsonb->>'state'='active' AND COALESCE(data_json::jsonb->>'bookingChangeId','')=''
 AND (id IN (SELECT id FROM matched) OR id=?) ORDER BY data_json::jsonb->>'name',id"#;
const READ_PMS_CHOICES_BLOCK: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_PMS_CHOICES_BLOCK,
    sql: SQL_PMS_CHOICES_BLOCK,
    bind_count: 7,
};
/// Retired TypeScript template `operationRelatedRecords`, byte-for-byte rendered.
const SQL_OPERATION_RELATED_RECORDS: &str = r#"WITH chosen AS (SELECT id,kind,data_json::jsonb data FROM pms_records WHERE property_id=? AND id IN (SELECT jsonb_array_elements_text(?::jsonb))),
   reservations AS (SELECT id FROM chosen WHERE kind='reservation' UNION SELECT data->>'reservationId' FROM chosen),
   stays AS (SELECT id,data_json::jsonb data FROM pms_records WHERE property_id=? AND kind='stay' AND (id IN (SELECT id FROM chosen) OR data_json::jsonb->>'reservationId' IN (SELECT id FROM reservations))),
   guestAccounts AS (SELECT data->>'guestAccountId' id FROM stays),
   groups AS (SELECT id FROM pms_records WHERE property_id=? AND kind='block' AND data_json::jsonb->>'kind'='group' AND data_json::jsonb->>'state'='active' AND COALESCE(data_json::jsonb->>'bookingChangeId','')='' ORDER BY updated_at DESC,id LIMIT 50)
   SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND (
    kind IN ('room_type','room','rate') OR id IN (SELECT id FROM groups) OR id IN (SELECT id FROM chosen) OR id IN (SELECT id FROM reservations) OR id IN (SELECT id FROM stays) OR id IN (SELECT id FROM guestAccounts)
    OR (kind='guest' AND id IN (SELECT data->>'guestId' FROM stays UNION SELECT data->>'guestId' FROM chosen))
    OR (kind='entry' AND data_json::jsonb->>'guestAccountId' IN (SELECT id FROM guestAccounts))) ORDER BY updated_at,id"#;
const READ_OPERATION_RELATED_RECORDS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_OPERATION_RELATED_RECORDS,
    sql: SQL_OPERATION_RELATED_RECORDS,
    bind_count: 5,
};
/// Retired TypeScript templates, byte-for-byte rendered from the closed
/// recipient/stay-witness fragments.
const SQL_OPERATIONS_PAGE: &str = r#"SELECT r.id FROM pms_records r
   LEFT JOIN pms_records g ON g.id=r.data_json::jsonb->>'guestId' AND g.property_id=r.property_id AND g.kind='guest'
   WHERE r.property_id=? AND r.kind=?
   AND (r.data_json::jsonb->>'state'=? OR ?='' OR (?='arrivals' AND r.data_json::jsonb->>'state'='reserved' AND r.data_json::jsonb->>'arrival'=?) OR (?='departures' AND r.data_json::jsonb->>'state'='in_house' AND r.data_json::jsonb->>'departure'<=?))
   AND (?<>'' OR r.kind='reservation' OR r.data_json::jsonb->>'state' IN ('reserved','in_house'))
   AND (CASE WHEN r.kind='stay' THEN (r.data_json::jsonb->>'arrival'<=? AND r.data_json::jsonb->>'departure'>=?) OR r.data_json::jsonb->>'state'='in_house'
     ELSE EXISTS(SELECT 1 FROM pms_records st WHERE st.property_id=r.property_id AND st.kind='stay' AND st.data_json::jsonb->>'reservationId'=r.id AND ((st.data_json::jsonb->>'arrival'<=? AND st.data_json::jsonb->>'departure'>=?) OR st.data_json::jsonb->>'state'='in_house')) END)
   AND (?='' OR position(lower(?) in lower(concat_ws(' ',g.data_json::jsonb->>'name',r.id,r.data_json::jsonb->>'number',(SELECT data_json::jsonb->>'number' FROM pms_records parent WHERE parent.property_id=r.property_id AND parent.id=r.data_json::jsonb->>'reservationId'))))>0)
   ORDER BY COALESCE(r.data_json::jsonb->>'arrival',r.updated_at::text),r.id LIMIT 51 OFFSET ?"#;
const READ_OPERATIONS_PAGE: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_OPERATIONS_PAGE,
    sql: SQL_OPERATIONS_PAGE,
    bind_count: 16,
};
const SQL_SECTION_PAGE: &str = r#"SELECT id FROM pms_records WHERE property_id=? AND kind=?
   AND (?='' OR COALESCE(data_json::jsonb->>'cleanliness',data_json::jsonb->>'state')=?)
   AND (?='' OR position(lower(?) in lower(concat_ws(' ',id,data_json::jsonb->>'name',data_json::jsonb->>'number',data_json::jsonb->>'phone',data_json::jsonb->>'email',data_json::jsonb->>'building',data_json::jsonb->>'floor')))>0)
   AND (kind<>'room' OR ((?='' OR data_json::jsonb->>'building'=?) AND (?='' OR data_json::jsonb->>'floor'=?) AND (?='' OR data_json::jsonb->>'typeId'=?)))
   AND (kind NOT IN ('shift','night') OR data_json::jsonb->>'date' BETWEEN ? AND ? OR data_json::jsonb->>'state' IN ('open','running','blocked'))
   ORDER BY CASE WHEN kind='room' THEN data_json::jsonb->>'number' WHEN kind='guest' THEN data_json::jsonb->>'name' ELSE '' END,updated_at DESC,id LIMIT 51 OFFSET ?"#;
const READ_SECTION_PAGE: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_SECTION_PAGE,
    sql: SQL_SECTION_PAGE,
    bind_count: 15,
};

/// Native successors of the owner-local `pms.ts` import-balance and booking
/// payment probe reads. Fixed SQL with two/one positional binds, no
/// ledger/receipt/outbox and no lock/refund path; the caller runs them on its
/// already-open unit.
pub const PMS_RD_IMPORT_BALANCES: &str = "pms_rd_import_balances";
const SQL_IMPORT_BALANCES: &str = "SELECT b.finance_invoice_id id,b.amount_minor total FROM pms_import_balances b\n    JOIN pms_records r ON r.id=b.entry_id AND r.property_id=b.property_id\n    WHERE b.property_id=? AND r.data_json::jsonb->>'guestAccountId'=? AND b.pocket='due' AND b.finance_invoice_id IS NOT NULL ORDER BY b.source_key";
const READ_IMPORT_BALANCES: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_IMPORT_BALANCES,
    sql: SQL_IMPORT_BALANCES,
    bind_count: 2,
};
pub const PMS_RD_BOOKING_PAYMENT_PROBE_PROPERTY_PENDING: &str =
    "pms_rd_booking_payment_probe_property_pending";
const SQL_BOOKING_PAYMENT_PROBE_PROPERTY_PENDING: &str =
    "SELECT id FROM pms_booking_payments WHERE property_id=? AND status='payment_pending' LIMIT 1";
const READ_BOOKING_PAYMENT_PROBE_PROPERTY_PENDING: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_PAYMENT_PROBE_PROPERTY_PENDING,
    sql: SQL_BOOKING_PAYMENT_PROBE_PROPERTY_PENDING,
    bind_count: 1,
};
pub const PMS_RD_BOOKING_PAYMENT_PROBE_RESERVATION_PENDING: &str =
    "pms_rd_booking_payment_probe_reservation_pending";
const SQL_BOOKING_PAYMENT_PROBE_RESERVATION_PENDING: &str = "SELECT id FROM pms_booking_payments WHERE reservation_id=? AND status='payment_pending' LIMIT 1";
const READ_BOOKING_PAYMENT_PROBE_RESERVATION_PENDING: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_PAYMENT_PROBE_RESERVATION_PENDING,
    sql: SQL_BOOKING_PAYMENT_PROBE_RESERVATION_PENDING,
    bind_count: 1,
};
pub const PMS_RD_BOOKING_PAYMENT_PROBE_RESERVATION_CONFIRMED: &str =
    "pms_rd_booking_payment_probe_reservation_confirmed";
const SQL_BOOKING_PAYMENT_PROBE_RESERVATION_CONFIRMED: &str =
    "SELECT id FROM pms_booking_payments WHERE reservation_id=? AND status='confirmed' LIMIT 1";
const READ_BOOKING_PAYMENT_PROBE_RESERVATION_CONFIRMED: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_PAYMENT_PROBE_RESERVATION_CONFIRMED,
    sql: SQL_BOOKING_PAYMENT_PROBE_RESERVATION_CONFIRMED,
    bind_count: 1,
};
/// Native successor of the owner-local `readPmsReservationCommand` records
/// union. The retired TypeScript template is expanded byte-for-byte with eight
/// positional binds; no ledger/receipt/outbox and no lock/refund path.
pub const PMS_RD_RESERVATION_COMMAND_RECORDS: &str = "pms_rd_reservation_command_records";
const SQL_RESERVATION_COMMAND_RECORDS: &str = r#"
          SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind IN ('room_type','room','rate','block','item','credit')
          UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind='stay' AND data_json::jsonb->>'state' IN ('reserved','in_house')
          UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind='guest' AND id=?
          UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind='reservation' AND ?<>'' AND data_json::jsonb->>'source'=? AND data_json::jsonb->>'externalRef'=?
          ORDER BY id"#;
const READ_RESERVATION_COMMAND_RECORDS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_RESERVATION_COMMAND_RECORDS,
    sql: SQL_RESERVATION_COMMAND_RECORDS,
    bind_count: 8,
};
/// Native successors of the owner-local booking-refund point/join reads. Fixed
/// SQL with one/two/three positional binds, no ledger/receipt/outbox and no
/// lock/refund decision; the four `FOR UPDATE` reads stay inline in the caller.
pub const PMS_RD_REFUND_BY_ID: &str = "pms_rd_refund_by_id";
const SQL_REFUND_BY_ID: &str = "SELECT * FROM pms_booking_refund_requests WHERE id=?";
const READ_REFUND_BY_ID: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_REFUND_BY_ID,
    sql: SQL_REFUND_BY_ID,
    bind_count: 1,
};
pub const PMS_RD_REFUND_PROPERTY: &str = "pms_rd_refund_property";
const SQL_REFUND_PROPERTY: &str = "SELECT r.id,p.property_id FROM pms_booking_refund_requests r JOIN pms_booking_payments p ON p.id=r.payment_id WHERE (r.id=? OR p.id=?) AND p.company_id=? AND r.state='requested' ORDER BY r.created_at LIMIT 1";
const READ_REFUND_PROPERTY: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_REFUND_PROPERTY,
    sql: SQL_REFUND_PROPERTY,
    bind_count: 3,
};
pub const PMS_RD_REFUND_PAYMENT: &str = "pms_rd_refund_payment";
const SQL_REFUND_PAYMENT: &str = "SELECT p.* FROM pms_booking_payments p JOIN pms_booking_refund_requests r ON r.payment_id=p.id WHERE r.id=? AND p.company_id=? AND p.status='refund_review' AND r.state='requested'";
const READ_REFUND_PAYMENT: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_REFUND_PAYMENT,
    sql: SQL_REFUND_PAYMENT,
    bind_count: 2,
};
pub const PMS_RD_REFUND_PENDING: &str = "pms_rd_refund_pending";
const SQL_REFUND_PENDING: &str = "SELECT * FROM pms_booking_refund_requests WHERE (id=? OR payment_id=?) AND state IN ('approved','processing','requires_action') ORDER BY created_at";
const READ_REFUND_PENDING: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_REFUND_PENDING,
    sql: SQL_REFUND_PENDING,
    bind_count: 2,
};
pub const PMS_RD_BOOKING_PAYMENT_BY_ID: &str = "pms_rd_booking_payment_by_id";
const SQL_BOOKING_PAYMENT_BY_ID: &str = "SELECT * FROM pms_booking_payments WHERE id=?";
const READ_BOOKING_PAYMENT_BY_ID: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_PAYMENT_BY_ID,
    sql: SQL_BOOKING_PAYMENT_BY_ID,
    bind_count: 1,
};
/// Native successors of the owner-local counter-payment pending/refund reads.
/// Fixed SQL with two/one positional binds, no ledger/receipt/outbox and no
/// lock/refund decision; the caller runs them on its already-open unit.
pub const PMS_RD_STRIPE_PENDING: &str = "pms_rd_stripe_pending";
const SQL_STRIPE_PENDING: &str = "SELECT id FROM pms_stripe_payments WHERE state IN ('requested','pending') OR (state='cancelled' AND provider_id IS NOT NULL AND updated_at<? AND expires_at>?) ORDER BY updated_at LIMIT 20";
const READ_STRIPE_PENDING: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_STRIPE_PENDING,
    sql: SQL_STRIPE_PENDING,
    bind_count: 2,
};
pub const PMS_RD_STRIPE_REFUNDS: &str = "pms_rd_stripe_refunds";
const SQL_STRIPE_REFUNDS: &str = "SELECT id,property_id,guest_account_id,amount_minor,refund_amount_minor,refund_state,last_error,refund_reason,payer_email FROM pms_stripe_payments WHERE company_id=? AND refund_state IS NOT NULL ORDER BY updated_at DESC LIMIT 100";
const READ_STRIPE_REFUNDS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_STRIPE_REFUNDS,
    sql: SQL_STRIPE_REFUNDS,
    bind_count: 1,
};
/// Native successor of the owner-local booking guest-email join read and the
/// booking refund-brief join read. Fixed SQL with two/one positional binds, no
/// ledger/receipt/outbox and no lock/refund decision; caller runs them on its
/// already-open unit.
pub const PMS_RD_BOOKING_GUEST_EMAIL: &str = "pms_rd_booking_guest_email";
const SQL_BOOKING_GUEST_EMAIL: &str = "SELECT g.data_json::jsonb->>'email' email FROM pms_records r JOIN pms_records g ON g.id=r.data_json::jsonb->>'guestId' WHERE r.id=? AND r.property_id=?";
const READ_BOOKING_GUEST_EMAIL: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_GUEST_EMAIL,
    sql: SQL_BOOKING_GUEST_EMAIL,
    bind_count: 2,
};
pub const PMS_RD_REFUND_BRIEF: &str = "pms_rd_refund_brief";
const SQL_REFUND_BRIEF: &str = "SELECT r.id,r.amount_minor,r.state,r.reason FROM pms_booking_refund_requests r JOIN pms_booking_payments p ON p.id=r.payment_id WHERE p.reservation_id=? ORDER BY r.created_at DESC";
const READ_REFUND_BRIEF: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_REFUND_BRIEF,
    sql: SQL_REFUND_BRIEF,
    bind_count: 1,
};
/// Native successor of the owner-local hospitality-rollout list read. Fixed SQL
/// with one positional bind, no ledger/receipt/outbox and no lock path.
pub const PMS_RD_ROLLOUT_LIST: &str = "pms_rd_rollout_list";
const SQL_ROLLOUT_LIST: &str = "SELECT module_id,rollout_state,version,reason,changed_at FROM company_feature_rollouts WHERE company_id=?";
const READ_ROLLOUT_LIST: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_ROLLOUT_LIST,
    sql: SQL_ROLLOUT_LIST,
    bind_count: 1,
};

/// Native successors of the owner-local property-list reads, with the closed
/// branch predicate selected by the caller. Fixed SQL with one/two positional
/// binds, no ledger/receipt/outbox and no lock path; the caller runs them on its
/// already-open unit.
pub const PMS_RD_PROPERTY_LIST: &str = "pms_rd_property_list";
pub const PMS_RD_PROPERTY_LIST_BRANCH: &str = "pms_rd_property_list_branch";
const SQL_PROPERTY_LIST: &str = "SELECT * FROM pms_properties WHERE company_id=? ORDER BY name";
const READ_PROPERTY_LIST: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_PROPERTY_LIST,
    sql: SQL_PROPERTY_LIST,
    bind_count: 1,
};
const SQL_PROPERTY_LIST_BRANCH: &str =
    "SELECT * FROM pms_properties WHERE company_id=? AND branch_id=? ORDER BY name";
const READ_PROPERTY_LIST_BRANCH: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_PROPERTY_LIST_BRANCH,
    sql: SQL_PROPERTY_LIST_BRANCH,
    bind_count: 2,
};
/// Native successor of the owner-local guest-account document list read. Fixed
/// SQL with three positional binds (the null membership test keeps the arity),
/// no ledger/receipt/outbox and no lock path; caller runs it on its open unit.
pub const PMS_RD_DOCUMENTS: &str = "pms_rd_documents";
const SQL_DOCUMENTS: &str = "SELECT id,guest_account_id,kind,created_at FROM pms_documents WHERE property_id=? AND (?::jsonb IS NULL OR guest_account_id IN (SELECT jsonb_array_elements_text(?::jsonb))) ORDER BY created_at DESC,id LIMIT 200";
const READ_DOCUMENTS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_DOCUMENTS,
    sql: SQL_DOCUMENTS,
    bind_count: 3,
};
/// Native successor of the owner-local receipt-allocation credit read. Fixed
/// SQL with two positional binds (the entry set is one JSON value), no
/// ledger/receipt/outbox and no lock path; caller runs it on its open unit.
pub const PMS_RD_RECEIPT_ALLOCATION_CREDITS: &str = "pms_rd_receipt_allocation_credits";
const SQL_RECEIPT_ALLOCATION_CREDITS: &str = r#"
              WITH entries AS MATERIALIZED (SELECT * FROM jsonb_to_recordset(?::jsonb) AS x(id text,date text))
              SELECT e.id "entryId",e.date,p.journal_id "journalId" FROM entries e
              JOIN pms_postings p ON p.property_id=? AND p.source_key=e.id||':credit-balance'
                AND p.record_id=e.id AND p.business_date=e.date"#;
const READ_RECEIPT_ALLOCATION_CREDITS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_RECEIPT_ALLOCATION_CREDITS,
    sql: SQL_RECEIPT_ALLOCATION_CREDITS,
    bind_count: 2,
};
/// Native successor of the owner-local pending booking-email list read. Fixed
/// SQL with one positional bind, no ledger/receipt/outbox and no lock path.
pub const PMS_RD_BOOKING_EMAILS: &str = "pms_rd_booking_emails";
const SQL_BOOKING_EMAILS: &str = "SELECT id,reservation_id,state,attempts,last_error FROM pms_booking_emails WHERE property_id=? AND state!='sent' ORDER BY created_at DESC LIMIT 50";
const READ_BOOKING_EMAILS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_EMAILS,
    sql: SQL_BOOKING_EMAILS,
    bind_count: 1,
};
/// Native successor of the owner-local property-scoped counter refund list.
/// Fixed SQL with one positional bind, no ledger/receipt/outbox and no lock path.
pub const PMS_RD_STRIPE_REFUNDS_PROPERTY: &str = "pms_rd_stripe_refunds_property";
const SQL_STRIPE_REFUNDS_PROPERTY: &str = "SELECT id,property_id,guest_account_id,amount_minor,refund_amount_minor,refund_state,last_error,refund_reason,payer_email FROM pms_stripe_payments WHERE property_id=? AND refund_state IS NOT NULL ORDER BY updated_at DESC LIMIT 100";
const READ_STRIPE_REFUNDS_PROPERTY: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_STRIPE_REFUNDS_PROPERTY,
    sql: SQL_STRIPE_REFUNDS_PROPERTY,
    bind_count: 1,
};
/// Native successor of the owner-local property-scoped counter payment list.
/// Fixed SQL with one positional bind, no ledger/receipt/outbox and no lock path.
pub const PMS_RD_STRIPE_PAYMENTS_PROPERTY: &str = "pms_rd_stripe_payments_property";
const SQL_STRIPE_PAYMENTS_PROPERTY: &str = "SELECT id,guest_account_id,state,kind,amount_minor,refund_state,payer_email FROM pms_stripe_payments WHERE property_id=? ORDER BY created_at DESC LIMIT 100";
const READ_STRIPE_PAYMENTS_PROPERTY: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_STRIPE_PAYMENTS_PROPERTY,
    sql: SQL_STRIPE_PAYMENTS_PROPERTY,
    bind_count: 1,
};
/// Native successor of the owner-local property-scoped refund/receipt detail
/// join. Fixed SQL with two positional binds, no ledger/receipt/outbox and no
/// lock path; the recovery witness is inlined byte-identically.
pub const PMS_RD_REFUND_DETAIL_RECEIPTS: &str = "pms_rd_refund_detail_receipts";
const SQL_REFUND_DETAIL_RECEIPTS: &str = "SELECT r.id,p.property_id,r.amount_minor,p.status,r.state refund_state,r.created_at,r.last_error, (p.status='refund_review' AND r.state='requested' AND r.allocations_json::jsonb='[]'::jsonb AND NOT EXISTS(SELECT 1 FROM pms_records e WHERE e.property_id=p.property_id AND e.kind='entry' AND e.data_json::jsonb->>'sourceKey'='online-payment:'||p.id)) needs_receipt_recovery FROM pms_booking_refund_requests r JOIN pms_booking_payments p ON p.id=r.payment_id WHERE p.company_id=? AND p.property_id=? ORDER BY r.created_at DESC LIMIT 100";
const READ_REFUND_DETAIL_RECEIPTS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_REFUND_DETAIL_RECEIPTS,
    sql: SQL_REFUND_DETAIL_RECEIPTS,
    bind_count: 2,
};
/// Native successors of the owner-local booking payment drain lists. Fixed SQL
/// with two/zero positional binds, no ledger/receipt/outbox and no lock path.
pub const PMS_RD_BOOKING_PAYMENT_PENDING: &str = "pms_rd_booking_payment_pending";
const SQL_BOOKING_PAYMENT_PENDING: &str = "SELECT id FROM pms_booking_payments WHERE status='payment_pending' OR (status='expired' AND checkout_id IS NOT NULL AND updated_at<? AND expires_at>?) ORDER BY updated_at LIMIT 20";
const READ_BOOKING_PAYMENT_PENDING: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_PAYMENT_PENDING,
    sql: SQL_BOOKING_PAYMENT_PENDING,
    bind_count: 2,
};
pub const PMS_RD_BOOKING_PAYMENT_REFUNDS: &str = "pms_rd_booking_payment_refunds";
const SQL_BOOKING_PAYMENT_REFUNDS: &str = "SELECT id FROM pms_booking_payments WHERE id IN (SELECT payment_id FROM pms_booking_refund_requests WHERE state IN ('approved','processing','requires_action')) ORDER BY updated_at LIMIT 20";
const READ_BOOKING_PAYMENT_REFUNDS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_PAYMENT_REFUNDS,
    sql: SQL_BOOKING_PAYMENT_REFUNDS,
    bind_count: 0,
};
/// Native successor of the owner-local booking recovery match. Fixed SQL with
/// two positional binds, no ledger/receipt/outbox and no lock path.
pub const PMS_RD_BOOKING_RECORD_MATCH: &str = "pms_rd_booking_record_match";
const SQL_BOOKING_RECORD_MATCH: &str = "SELECT r.id,r.property_id FROM pms_records r JOIN pms_records g ON g.id=r.data_json::jsonb->>'guestId' AND g.property_id=r.property_id AND g.kind='guest' WHERE r.kind='reservation' AND r.data_json::jsonb->>'number'=? AND lower(g.data_json::jsonb->>'email')=lower(?) LIMIT 1";
const READ_BOOKING_RECORD_MATCH: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_RECORD_MATCH,
    sql: SQL_BOOKING_RECORD_MATCH,
    bind_count: 2,
};
/// Native successors of the owner-local closed allocation-refund projection.
/// Fixed SQL with one positional bind each, no ledger/receipt/outbox and no
/// lock/refund decision; the trailing ORDER BY is the only closed variant.
pub const PMS_RD_BOOKING_ALLOCATION_REFUND: &str = "pms_rd_booking_allocation_refund";
const SQL_BOOKING_ALLOCATION_REFUND: &str = "SELECT a.*,COALESCE((SELECT SUM((part->>'amount')::bigint) FROM pms_booking_refund_requests r CROSS JOIN LATERAL jsonb_array_elements(r.allocations_json::jsonb) part WHERE r.payment_id=a.payment_id AND part->>'entryId'=a.entry_id),0) refunded FROM pms_booking_allocations a WHERE a.stay_id=?";
const READ_BOOKING_ALLOCATION_REFUND: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_ALLOCATION_REFUND,
    sql: SQL_BOOKING_ALLOCATION_REFUND,
    bind_count: 1,
};
pub const PMS_RD_BOOKING_ALLOCATION_REFUND_ORDERED: &str =
    "pms_rd_booking_allocation_refund_ordered";
const SQL_BOOKING_ALLOCATION_REFUND_ORDERED: &str = "SELECT a.*,COALESCE((SELECT SUM((part->>'amount')::bigint) FROM pms_booking_refund_requests r CROSS JOIN LATERAL jsonb_array_elements(r.allocations_json::jsonb) part WHERE r.payment_id=a.payment_id AND part->>'entryId'=a.entry_id),0) refunded FROM pms_booking_allocations a WHERE a.stay_id=? ORDER BY a.created_at,a.id";
const READ_BOOKING_ALLOCATION_REFUND_ORDERED: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_ALLOCATION_REFUND_ORDERED,
    sql: SQL_BOOKING_ALLOCATION_REFUND_ORDERED,
    bind_count: 1,
};
/// Native successor of the owner-local counter refund queue. Fixed SQL with no
/// positional binds, no ledger/receipt/outbox and no lock path.
pub const PMS_RD_STRIPE_REFUND_QUEUE: &str = "pms_rd_stripe_refund_queue";
const SQL_STRIPE_REFUND_QUEUE: &str = "SELECT id FROM pms_stripe_payments WHERE refund_state IN ('approved','processing','requires_action') ORDER BY updated_at LIMIT 20";
const READ_STRIPE_REFUND_QUEUE: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_STRIPE_REFUND_QUEUE,
    sql: SQL_STRIPE_REFUND_QUEUE,
    bind_count: 0,
};

/// Native successors of the owner-local property point reads, including the
/// booking point read. Fixed SQL with one/two positional binds, no
/// ledger/receipt/outbox and no lock path; the caller runs them on its unit.
pub const PMS_RD_PROPERTY_POINT: &str = "pms_rd_property_point";
const SQL_PROPERTY_POINT: &str = "SELECT * FROM pms_properties WHERE id=? AND company_id=?";
const READ_PROPERTY_POINT: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_PROPERTY_POINT,
    sql: SQL_PROPERTY_POINT,
    bind_count: 2,
};
pub const PMS_RD_BOOKING_PROPERTY_POINT: &str = "pms_rd_booking_property_point";
const SQL_BOOKING_PROPERTY_POINT: &str = "SELECT * FROM pms_properties WHERE id=?";
const READ_BOOKING_PROPERTY_POINT: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_BOOKING_PROPERTY_POINT,
    sql: SQL_BOOKING_PROPERTY_POINT,
    bind_count: 1,
};

/// Native successor of the owner-local transaction write-context guard. Fixed
/// zero-bind SELECT, no ledger/receipt/outbox and no lock path; caller runs it
/// on its already-open unit before its mutations.
pub const PMS_RD_WRITE_CONTEXT: &str = "pms_rd_write_context";
const SQL_WRITE_CONTEXT: &str = "SELECT set_config('erpx.pms_write','on',true)";
const READ_WRITE_CONTEXT: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_WRITE_CONTEXT,
    sql: SQL_WRITE_CONTEXT,
    bind_count: 0,
};

/// Native successors of the remaining owner-local record/finance reads. Fixed
/// SQL with one/five/eight positional binds, no ledger/receipt/outbox and no
/// lock path; the caller runs them on its already-open unit.
pub const PMS_RD_ALL_RECORDS: &str = "pms_rd_all_records";
const SQL_ALL_RECORDS: &str = "SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? ORDER BY updated_at,id";
const READ_ALL_RECORDS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_ALL_RECORDS,
    sql: SQL_ALL_RECORDS,
    bind_count: 1,
};
pub const PMS_RD_CONFIGURATION_RECORDS: &str = "pms_rd_configuration_records";
const SQL_CONFIGURATION_RECORDS: &str = "SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND (\n   kind IN ('room_type','room','rate') OR (kind='reservation' AND id IN (\n     SELECT reservation_id FROM pms_booking_emails WHERE property_id=? AND state!='sent' ORDER BY created_at DESC LIMIT 50\n   ))) ORDER BY updated_at,id";
const READ_CONFIGURATION_RECORDS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_CONFIGURATION_RECORDS,
    sql: SQL_CONFIGURATION_RECORDS,
    bind_count: 2,
};
pub const PMS_RD_CALENDAR_RECORDS: &str = "pms_rd_calendar_records";
const SQL_CALENDAR_RECORDS: &str = "SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND (\n    kind IN ('room_type','room')\n    OR (kind='rate' AND data_json::jsonb->>'from'<=? AND data_json::jsonb->>'to'>=?)\n    OR (kind='stay' AND data_json::jsonb->>'state' IN ('reserved','in_house','checked_out')\n      AND data_json::jsonb->>'arrival'<? AND data_json::jsonb->>'departure'>?)\n    OR (kind='block' AND data_json::jsonb->>'state'='active' AND data_json::jsonb->>'from'<?\n      AND (data_json::jsonb->>'kind'='maintenance' OR data_json::jsonb->>'to'>?))\n    ) ORDER BY updated_at,id";
const READ_CALENDAR_RECORDS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_CALENDAR_RECORDS,
    sql: SQL_CALENDAR_RECORDS,
    bind_count: 7,
};
pub const PMS_RD_FINANCE_LIABILITIES: &str = "pms_rd_finance_liabilities";
const SQL_FINANCE_LIABILITIES: &str = r#"SELECT p.id,
    COALESCE(sum(CASE WHEN e.data_json::jsonb->>'description'='payment.refund_liability' THEN (e.data_json::jsonb->>'total')::bigint
      WHEN e.data_json::jsonb->>'description'='payment.refund_settle' AND source.data_json::jsonb->>'description'<>'payment.unallocated' THEN (e.data_json::jsonb->>'total')::bigint ELSE 0 END),0) refund_payable,
    COALESCE(sum(CASE WHEN e.data_json::jsonb->>'description'='payment.unallocated' THEN (e.data_json::jsonb->>'total')::bigint
      WHEN e.data_json::jsonb->>'description'='payment.refund_settle' AND source.data_json::jsonb->>'description'='payment.unallocated' THEN (e.data_json::jsonb->>'total')::bigint ELSE 0 END),0) unallocated
    FROM pms_properties p LEFT JOIN pms_records e ON e.property_id=p.id AND e.kind='entry'
    LEFT JOIN pms_records source ON source.property_id=p.id AND source.id=e.data_json::jsonb->>'originalId' AND source.kind='entry'
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.id=?) GROUP BY p.id"#;
const READ_FINANCE_LIABILITIES: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_FINANCE_LIABILITIES,
    sql: SQL_FINANCE_LIABILITIES,
    bind_count: 5,
};
pub const PMS_RD_FINANCE_TRANSFERS: &str = "pms_rd_finance_transfers";
const SQL_FINANCE_TRANSFERS: &str = r#"SELECT t.id,t.property_id,p.version property_version,p.config_json::jsonb->'accounts'->>'bank' bank_account,t.guest_account_id,t.state,t.amount_minor,t.currency,t.version,t.reference,t.recorded_by,
      t.bank_transaction_id,t.entry_id,t.finance_payment_id,t.updated_at
    FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
    WHERE t.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.id=?)
    ORDER BY CASE WHEN t.state='pending' THEN 0 ELSE 1 END,t.updated_at DESC LIMIT 100"#;
const READ_FINANCE_TRANSFERS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_FINANCE_TRANSFERS,
    sql: SQL_FINANCE_TRANSFERS,
    bind_count: 5,
};
pub const PMS_RD_HOTEL_MONEY: &str = "pms_rd_hotel_money";
const SQL_HOTEL_MONEY: &str = r#"WITH RECURSIVE entry_roots AS (
      SELECT r.id,r.property_id,r.id root_id FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND r.kind='entry' AND r.data_json::jsonb->>'sourceKey' LIKE 'night:%'
      UNION ALL SELECT r.id,r.property_id,e.root_id FROM pms_records r JOIN entry_roots e ON r.property_id=e.property_id AND r.data_json::jsonb->>'originalId'=e.id
        WHERE r.kind='entry' AND r.id<>e.id
    ) SELECT p.id,
      COALESCE((SELECT sum((r.data_json::jsonb->>'net')::bigint) FROM pms_records r JOIN entry_roots e ON e.id=r.id AND e.property_id=r.property_id
        WHERE r.property_id=p.id AND r.data_json::jsonb->>'date'=p.business_date AND r.data_json::jsonb->>'kind' IN ('charge','adjustment')),0) room_revenue,
      COALESCE((SELECT sum((r.data_json::jsonb->>'due')::bigint) FROM pms_records r WHERE r.property_id=p.id AND r.kind='guest_account'),0) receivable,
      COALESCE((SELECT sum((r.data_json::jsonb->>'advance')::bigint) FROM pms_records r WHERE r.property_id=p.id AND r.kind='guest_account'),0) advance,
      COALESCE((SELECT sum((r.data_json::jsonb->>'deposit')::bigint) FROM pms_records r WHERE r.property_id=p.id AND r.kind='guest_account'),0) deposit
    FROM pms_properties p WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.id=?)"#;
const READ_HOTEL_MONEY: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_HOTEL_MONEY,
    sql: SQL_HOTEL_MONEY,
    bind_count: 8,
};
pub const PMS_RD_FAILED_BOOKING_REFUNDS: &str = "pms_rd_failed_booking_refunds";
const SQL_FAILED_BOOKING_REFUNDS: &str = "SELECT count(*) n FROM pms_booking_refund_requests r\n    JOIN pms_booking_payments p ON p.id=r.payment_id WHERE p.property_id=? AND p.company_id=?\n    AND (r.state='failed' OR (r.state IN ('approved','processing','requires_action') AND r.last_error IS NOT NULL))\n    AND to_char(to_timestamp(r.created_at/1000.0) AT TIME ZONE ?,'YYYY-MM-DD')<=?";
const READ_FAILED_BOOKING_REFUNDS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_FAILED_BOOKING_REFUNDS,
    sql: SQL_FAILED_BOOKING_REFUNDS,
    bind_count: 4,
};
pub const PMS_RD_CRM_ATTACHMENT_IMAGE: &str = "pms_rd_crm_attachment_image";
const SQL_CRM_ATTACHMENT_IMAGE: &str = "SELECT jsonb_build_object('record',to_jsonb(record),'property',to_jsonb(property))::text image FROM pms_records record JOIN pms_properties property ON property.id=record.property_id WHERE record.id=? AND property.company_id=? AND record.kind IN ('guest','reservation')";
const READ_CRM_ATTACHMENT_IMAGE: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_CRM_ATTACHMENT_IMAGE,
    sql: SQL_CRM_ATTACHMENT_IMAGE,
    bind_count: 2,
};
pub const PMS_RD_PACKAGE_OBLIGATION_FACTS: &str = "pms_rd_package_obligation_facts";
const SQL_PACKAGE_OBLIGATION_FACTS: &str = r#"WITH properties AS MATERIALIZED (SELECT * FROM pms_properties WHERE company_id=?),
    records AS MATERIALIZED (SELECT r.id,r.property_id,r.kind,r.version,r.data_json::jsonb data FROM pms_records r JOIN properties p ON p.id=r.property_id)
    SELECT r.kind,r.id,r.version,COALESCE(r.data->>'state','outstanding') state FROM records r WHERE
      (r.kind='reservation' AND r.data->>'state' IN ('payment_pending','confirmed'))
      OR (r.kind='stay' AND r.data->>'state' IN ('reserved','in_house'))
      OR (r.kind='guest_account' AND (r.data->>'state'='open' OR COALESCE((r.data->>'due')::bigint,0)<>0 OR COALESCE((r.data->>'advance')::bigint,0)<>0 OR COALESCE((r.data->>'deposit')::bigint,0)<>0 OR COALESCE((r.data->>'refundReserved')::bigint,0)<>0 OR COALESCE((r.data->>'depositRefundReserved')::bigint,0)<>0))
      OR (r.kind='shift' AND r.data->>'state'<>'reviewed')
      OR (r.kind='refund' AND r.data->>'state' NOT IN ('paid','rejected'))
      OR (r.kind='credit' AND r.data->>'state'='requested')
      OR (r.kind='task' AND r.data->>'state' NOT IN ('done','superseded'))
      OR (r.kind='block' AND r.data->>'state'='active')
      OR (r.kind='night' AND r.data->>'state'<>'completed')
      OR (r.kind='lost' AND r.data->>'state'='stored')
      OR (r.kind='item' AND (COALESCE((r.data->>'issued')::bigint,0)<>0 OR COALESCE((r.data->>'laundry')::bigint,0)<>0))
      OR (r.kind='guest' AND EXISTS(SELECT 1 FROM jsonb_array_elements(COALESCE(r.data->'serviceRequests','[]'::jsonb)) request WHERE request->>'state'='open'))
    UNION ALL SELECT 'property',p.id,p.version,p.state FROM properties p WHERE p.state='closing'
    UNION ALL SELECT 'job',j.id,j.updated_at,j.state FROM pms_jobs j JOIN properties p ON p.id=j.property_id WHERE j.state<>'completed'
    UNION ALL SELECT 'transfer',t.id,t.version,t.state FROM pms_transfer_requests t JOIN properties p ON p.id=t.property_id WHERE t.state='pending'
    UNION ALL SELECT 'correction',c.id,c.version,c.status FROM pms_charge_corrections c JOIN properties p ON p.id=c.property_id WHERE c.status='pending'
    UNION ALL SELECT 'booking-payment',b.id,b.updated_at,b.status FROM pms_booking_payments b JOIN properties p ON p.id=b.property_id WHERE b.status='payment_pending' OR b.status='refund_review' AND b.refund_state IS DISTINCT FROM 'succeeded' OR b.status='expired' AND b.checkout_id IS NOT NULL
    UNION ALL SELECT 'booking-refund',r.id,r.updated_at,r.state FROM pms_booking_refund_requests r JOIN pms_booking_payments b ON b.id=r.payment_id JOIN properties p ON p.id=b.property_id WHERE r.state<>'succeeded'
    UNION ALL SELECT 'booking-change',c.id,c.created_at,c.state FROM pms_booking_changes c JOIN properties p ON p.id=c.property_id WHERE c.state='payment_pending'
    UNION ALL SELECT 'counter-payment',c.id,c.updated_at,c.state FROM pms_stripe_payments c JOIN properties p ON p.id=c.property_id WHERE c.state IN ('requested','pending') OR c.state='refund_review' AND c.refund_state IS DISTINCT FROM 'succeeded' OR c.received_at IS NOT NULL AND c.entry_id IS NULL OR c.refund_state IS NOT NULL AND c.refund_state<>'succeeded'
    UNION ALL SELECT 'counter-refund',concat(a.payment_id,':',a.generation),a.updated_at,a.state FROM pms_counter_refund_attempts a JOIN pms_stripe_payments c ON c.id=a.payment_id JOIN properties p ON p.id=c.property_id WHERE a.state IN ('processing','requires_action')
    ORDER BY kind,id"#;
const READ_PACKAGE_OBLIGATION_FACTS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_PACKAGE_OBLIGATION_FACTS,
    sql: SQL_PACKAGE_OBLIGATION_FACTS,
    bind_count: 1,
};
pub const PMS_RD_HANDOVER_SOURCE: &str = "pms_rd_handover_source";
const SQL_HANDOVER_SOURCE: &str = r#"SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr CROSS JOIN (SELECT ?::text user_id) recipient
          WHERE pr.id=? AND pr.company_id=? AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=recipient.user_id AND pa.company_id=pr.company_id
    
    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))
    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')
    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (
      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))
      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))
      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))
      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))
      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))
      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
    ))"#;
const READ_HANDOVER_SOURCE: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_HANDOVER_SOURCE,
    sql: SQL_HANDOVER_SOURCE,
    bind_count: 3,
};

pub const PMS_RD_METRIC_HISTORY_ACCESS: &str = "pms_rd_metric_history_access";
const SQL_METRIC_HISTORY_ACCESS: &str = r#"SELECT
    EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=metric_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'pms.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=metric_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=metric_scope.department_id)) readable,EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=metric_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'pms.reports')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=metric_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=metric_scope.department_id)) reports
    FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) metric_scope"#;
const READ_METRIC_HISTORY_ACCESS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_METRIC_HISTORY_ACCESS,
    sql: SQL_METRIC_HISTORY_ACCESS,
    bind_count: 9,
};

/// A planned caller-unit lock. `kind` is the allow-listed discriminator, `sql`
/// the fixed lock statement and `bind_count` its positional argument count.
/// Locks carry no ledger and execute on the caller's already-open unit so they
/// cover the same transaction and preserve the caller's lock order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeLockStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

/// Native lock-plan SQL contract shared with the synchronous TypeScript bridge
/// used by cross-owner `batch([...])` consumers. Rust binds the same bytes.
pub const PMS_LOCK_PLAN_SOURCES_JSON: &str = include_str!("lock-plan-sources.json");

pub const PMS_LOCK_STRIPE_PAYMENT_BY_ID: &str = "pms_lock_stripe_payment_by_id";
pub const PMS_LOCK_STRIPE_PAYMENT_BY_COMPANY: &str = "pms_lock_stripe_payment_by_company";
pub const PMS_LOCK_BOOKING_PAYMENT_BY_ID: &str = "pms_lock_booking_payment_by_id";
pub const PMS_LOCK_BOOKING_PAYMENT_PROPERTY: &str = "pms_lock_booking_payment_property";
pub const PMS_LOCK_BOOKING_PAYMENT_STATUS: &str = "pms_lock_booking_payment_status";
pub const PMS_LOCK_BOOKING_REFUND_REQUEST: &str = "pms_lock_booking_refund_request";
pub const PMS_LOCK_BOOKING_CHANGE: &str = "pms_lock_booking_change";
pub const PMS_LOCK_CHARGE_CORRECTION: &str = "pms_lock_charge_correction";
pub const PMS_LOCK_TRANSFER_REQUEST: &str = "pms_lock_transfer_request";
pub const PMS_LOCK_PROPERTY_ID: &str = "pms_lock_property_id";
pub const PMS_LOCK_PROPERTY_POINT: &str = "pms_lock_property_point";
pub const PMS_LOCK_PROPERTY_COMMAND: &str = "pms_lock_property_command";
pub const PMS_LOCK_IMPORT_BATCH: &str = "pms_lock_import_batch";
pub const PMS_LOCK_PROPERTY_KEY_SHARE: &str = "pms_lock_property_key_share";
pub const PMS_LOCK_PROPERTY_DAY: &str = "pms_lock_property_day";
pub const PMS_LOCK_PROVIDER_ASSIGNMENT: &str = "pms_lock_provider_assignment";
pub const PMS_LOCK_SCHEDULED_FEATURE_SOURCES: &str = "pms_lock_scheduled_feature_sources";
pub const PMS_LOCK_PACKAGE_OBLIGATION_SOURCES: &str = "pms_lock_package_obligation_sources";
pub const PMS_LOCK_FEATURE_ROLLOUT: &str = "pms_lock_feature_rollout";
#[cfg(test)]
pub const PMS_LOCK_ATTACHMENT_READ_SOURCES: &str = "pms_lock_attachment_read_sources";
#[cfg(test)]
pub const PMS_LOCK_CRM_HOTEL_SOURCES: &str = "pms_lock_crm_hotel_sources";
#[cfg(test)]
pub const PMS_LOCK_SOCIAL_SOURCES: &str = "pms_lock_social_sources";
#[cfg(test)]
pub const PMS_LOCK_SOCIAL_ATTACHMENT_SOURCES: &str = "pms_lock_social_attachment_sources";
#[cfg(test)]
pub const PMS_LOCK_FINANCE_RECORD_SOURCES: &str = "pms_lock_finance_record_sources";
#[cfg(test)]
pub const PMS_LOCK_CRM_ATTACHMENT_SOURCES: &str = "pms_lock_crm_attachment_sources";

const SQL_LOCK_STRIPE_PAYMENT_BY_ID: &str =
    "SELECT * FROM pms_stripe_payments WHERE id=? FOR UPDATE";
const SQL_LOCK_STRIPE_PAYMENT_BY_COMPANY: &str =
    "SELECT * FROM pms_stripe_payments WHERE id=? AND company_id=? FOR UPDATE";
const SQL_LOCK_BOOKING_PAYMENT_BY_ID: &str =
    "SELECT * FROM pms_booking_payments WHERE id=? FOR UPDATE";
const SQL_LOCK_BOOKING_PAYMENT_PROPERTY: &str =
    "SELECT * FROM pms_booking_payments WHERE id=? AND property_id=? FOR UPDATE";
const SQL_LOCK_BOOKING_PAYMENT_STATUS: &str =
    "SELECT status FROM pms_booking_payments WHERE id=? FOR UPDATE";
const SQL_LOCK_BOOKING_REFUND_REQUEST: &str =
    "SELECT * FROM pms_booking_refund_requests WHERE id=? FOR UPDATE";
const SQL_LOCK_BOOKING_CHANGE: &str = "SELECT * FROM pms_booking_changes WHERE id=? FOR UPDATE";
const SQL_LOCK_CHARGE_CORRECTION: &str =
    "SELECT * FROM pms_charge_corrections WHERE id=? AND company_id=? AND property_id=? FOR UPDATE";
const SQL_LOCK_TRANSFER_REQUEST: &str =
    "SELECT * FROM pms_transfer_requests WHERE id=? AND company_id=? AND property_id=? FOR UPDATE";
const SQL_LOCK_PROPERTY_ID: &str = "SELECT id FROM pms_properties WHERE id=? FOR UPDATE";
const SQL_LOCK_PROPERTY_POINT: &str = "SELECT * FROM pms_properties WHERE id=? FOR UPDATE";
const SQL_LOCK_PROPERTY_COMMAND: &str = r#"WITH command_context AS MATERIALIZED (SELECT set_config('erpx.pms_write','on',true),set_config('erpx.pms_property',?::text,true))
               SELECT p.* FROM pms_properties p CROSS JOIN command_context
               WHERE p.id=? AND p.company_id=? FOR UPDATE OF p"#;
const SQL_LOCK_IMPORT_BATCH: &str =
    "SELECT * FROM pms_import_batches WHERE id=? AND company_id=? FOR UPDATE";
const SQL_LOCK_PROPERTY_KEY_SHARE: &str =
    "SELECT company_id,branch_id FROM pms_properties WHERE id=? FOR KEY SHARE";
const SQL_LOCK_PROPERTY_DAY: &str = "SELECT state,business_date FROM pms_properties WHERE id=? AND company_id=? AND branch_id=? FOR SHARE";
const SQL_LOCK_PROVIDER_ASSIGNMENT: &str = r#"SELECT id FROM assignments WHERE id=? AND user_id=? AND role=? AND company_id=?
    AND valid_from<=? AND valid_until>? AND revoked_at IS NULL AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) FOR SHARE"#;
const SQL_LOCK_SCHEDULED_FEATURE_SOURCES: &str =
    "LOCK TABLE company_feature_rollouts IN SHARE MODE";
const SQL_LOCK_PACKAGE_OBLIGATION_SOURCES: &str = "LOCK TABLE pms_properties,pms_records,pms_sources,pms_postings,pms_documents,pms_jobs,pms_stock_moves,pms_transfer_requests,pms_charge_corrections,pms_import_batches,pms_import_balances,pms_booking_payments,pms_booking_allocations,pms_booking_refund_requests,pms_booking_refund_attempts,pms_booking_changes,pms_booking_receipts,pms_booking_tokens,pms_booking_emails,pms_stripe_payments,pms_counter_refund_attempts IN SHARE MODE";

const LOCKS: &[NativeLockStatement] = &[
    NativeLockStatement {
        kind: PMS_LOCK_STRIPE_PAYMENT_BY_ID,
        sql: SQL_LOCK_STRIPE_PAYMENT_BY_ID,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PMS_LOCK_STRIPE_PAYMENT_BY_COMPANY,
        sql: SQL_LOCK_STRIPE_PAYMENT_BY_COMPANY,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PMS_LOCK_BOOKING_PAYMENT_BY_ID,
        sql: SQL_LOCK_BOOKING_PAYMENT_BY_ID,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PMS_LOCK_BOOKING_PAYMENT_PROPERTY,
        sql: SQL_LOCK_BOOKING_PAYMENT_PROPERTY,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PMS_LOCK_BOOKING_PAYMENT_STATUS,
        sql: SQL_LOCK_BOOKING_PAYMENT_STATUS,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PMS_LOCK_BOOKING_REFUND_REQUEST,
        sql: SQL_LOCK_BOOKING_REFUND_REQUEST,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PMS_LOCK_BOOKING_CHANGE,
        sql: SQL_LOCK_BOOKING_CHANGE,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PMS_LOCK_CHARGE_CORRECTION,
        sql: SQL_LOCK_CHARGE_CORRECTION,
        bind_count: 3,
    },
    NativeLockStatement {
        kind: PMS_LOCK_TRANSFER_REQUEST,
        sql: SQL_LOCK_TRANSFER_REQUEST,
        bind_count: 3,
    },
    NativeLockStatement {
        kind: PMS_LOCK_PROPERTY_ID,
        sql: SQL_LOCK_PROPERTY_ID,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PMS_LOCK_PROPERTY_POINT,
        sql: SQL_LOCK_PROPERTY_POINT,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PMS_LOCK_PROPERTY_COMMAND,
        sql: SQL_LOCK_PROPERTY_COMMAND,
        bind_count: 3,
    },
    NativeLockStatement {
        kind: PMS_LOCK_IMPORT_BATCH,
        sql: SQL_LOCK_IMPORT_BATCH,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PMS_LOCK_PROPERTY_KEY_SHARE,
        sql: SQL_LOCK_PROPERTY_KEY_SHARE,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PMS_LOCK_PROPERTY_DAY,
        sql: SQL_LOCK_PROPERTY_DAY,
        bind_count: 3,
    },
    NativeLockStatement {
        kind: PMS_LOCK_PROVIDER_ASSIGNMENT,
        sql: SQL_LOCK_PROVIDER_ASSIGNMENT,
        bind_count: 8,
    },
    NativeLockStatement {
        kind: PMS_LOCK_SCHEDULED_FEATURE_SOURCES,
        sql: SQL_LOCK_SCHEDULED_FEATURE_SOURCES,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PMS_LOCK_PACKAGE_OBLIGATION_SOURCES,
        sql: SQL_LOCK_PACKAGE_OBLIGATION_SOURCES,
        bind_count: 0,
    },
];

static CONTRACT_LOCKS: OnceLock<Vec<NativeLockStatement>> = OnceLock::new();

fn contract_locks() -> &'static [NativeLockStatement] {
    CONTRACT_LOCKS.get_or_init(|| {
        let parsed: std::collections::BTreeMap<String, String> =
            serde_json::from_str(PMS_LOCK_PLAN_SOURCES_JSON)
                .expect("PMS lock-plan SQL contract must be valid JSON");
        parsed
            .into_iter()
            .map(|(kind, sql)| NativeLockStatement {
                kind: Box::leak(kind.into_boxed_str()),
                bind_count: sql.matches('?').count(),
                sql: Box::leak(sql.into_boxed_str()),
            })
            .collect()
    })
}

/// Whether a kind is an allow-listed fixed lock statement.
#[cfg(test)]
pub fn is_lock(kind: &str) -> bool {
    lock_statement(kind).is_some()
}

/// Resolve an owner lock kind to its fixed statement.
pub fn lock_statement(kind: &str) -> Option<&'static NativeLockStatement> {
    LOCKS
        .iter()
        .find(|statement| statement.kind == kind)
        .or_else(|| {
            contract_locks()
                .iter()
                .find(|statement| statement.kind == kind)
        })
}

/// A planned caller-unit guard condition. `condition` is the boolean SQL
/// expression the unchanged Workflow assertion writer wraps for the caller's
/// open unit; guards carry no ledger of their own.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeGuardStatement {
    pub kind: &'static str,
    pub condition: &'static str,
    pub bind_count: usize,
}

/// Native successor of the owner-local hospitality-rollout version guard.
pub const PMS_GUARD_ROLLOUT_VERSION: &str = "pms_guard_rollout_version";
const GUARD_ROLLOUT_VERSION: NativeGuardStatement = NativeGuardStatement {
    kind: PMS_GUARD_ROLLOUT_VERSION,
    condition: "COALESCE((SELECT version FROM company_feature_rollouts WHERE company_id=? AND module_id=?),0)=?",
    bind_count: 3,
};
/// Native successor of the fixed production `productionFeatureGuard`
/// rollout-or-false condition (production, release module, no engineering
/// context, unbuilt release artifact). The attestation- and built-artifact
/// shapes keep the retained TypeScript rendering in `feature-availability.ts`.
pub const PMS_GUARD_FEATURE_ROLLOUT: &str = "pms_guard_feature_rollout";
const GUARD_FEATURE_ROLLOUT: NativeGuardStatement = NativeGuardStatement {
    kind: PMS_GUARD_FEATURE_ROLLOUT,
    condition: "(EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE company_id=? AND module_id=? AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) OR FALSE)",
    bind_count: 2,
};
const GUARDS: &[NativeGuardStatement] = &[
    GUARD_ROLLOUT_VERSION,
    GUARD_ATTACHMENT_RECORD_VERSION,
    GUARD_ATTACHMENT_PROPERTY_VERSION,
    GUARD_COLLABORATION_SOURCE,
    GUARD_FEATURE_ROLLOUT,
];

/// Sync bundled scheduled-feature fragment contract shared with the
/// TypeScript bridge (`PMS_SCHEDULED_FEATURE_CONTRACT` in
/// `native-pms-read.ts`). Synchronous `scheduledFeaturePredicate`
/// consumers embed the rendered fragment into their own SQL text, so the
/// PMS-owned fragment heads are bundled as data with `{placeholder}` slots;
/// the TS caller-expression/module/alias allow-list is enforced in
/// `feature-availability.ts` before filling, and the Platform
/// Administration-owned release/engineering fragments arrive as typed
/// fill values. The render helpers below pin these bytes to the Rust
/// port in `feature_availability.rs`.
#[cfg(test)]
pub const PMS_SCHEDULED_FEATURE_EXISTS: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id={company} AND f.module_id='{module}' AND {active})";
#[cfg(test)]
pub const PMS_SCHEDULED_FEATURE_ENG_WRAP: &str = "(SELECT ({accepted} OR {engineering}) FROM (SELECT {company}::text company_id) engineering_subject)";
#[cfg(test)]
pub const PMS_SCHEDULED_ACTIVE_ROLLOUT: &str = "(CASE WHEN {alias}.module_id='legal' THEN {alias}.rollout_state IN ('pilot','available') AND {legal} ELSE ({alias}.rollout_state='pilot' OR ({alias}.rollout_state='available' AND {prod})) END)";

/// Fill one bundled scheduled-feature fragment slot. Single-pass per slot:
/// callers fill in fragment order (active/accepted/engineering last) so a
/// fill value is never re-scanned for slots.
#[cfg(test)]
fn fill_scheduled_slot(template: &str, slot: &str, value: &str) -> String {
    template.replace(&format!("{{{slot}}}"), value)
}

/// Render the plain rollout EXISTS fragment from the bundled contract.
#[cfg(test)]
pub fn render_scheduled_feature_exists(company: &str, module: &str, active: &str) -> String {
    let filled = fill_scheduled_slot(PMS_SCHEDULED_FEATURE_EXISTS, "company", company);
    let filled = fill_scheduled_slot(&filled, "module", module);
    fill_scheduled_slot(&filled, "active", active)
}

/// Render the engineering-subject wrapper fragment from the bundled contract.
#[cfg(test)]
pub fn render_scheduled_feature_eng_wrap(
    company: &str,
    accepted: &str,
    engineering: &str,
) -> String {
    let filled = fill_scheduled_slot(PMS_SCHEDULED_FEATURE_ENG_WRAP, "accepted", accepted);
    let filled = fill_scheduled_slot(&filled, "engineering", engineering);
    fill_scheduled_slot(&filled, "company", company)
}

/// Render the active-rollout CASE fragment from the bundled contract.
#[cfg(test)]
pub fn render_scheduled_active_rollout(alias: &str, legal: &str, prod: &str) -> String {
    let filled = fill_scheduled_slot(PMS_SCHEDULED_ACTIVE_ROLLOUT, "legal", legal);
    let filled = fill_scheduled_slot(&filled, "prod", prod);
    fill_scheduled_slot(&filled, "alias", alias)
}

/// Native successors of the remaining fixed booking, property, source,
/// purchase, addon and executive reads. Closed branch/package variants keep
/// the retired TypeScript SQL bytes and positional payloads; no ledger,
/// receipt or lock path, and the caller runs them on its already-open unit.
pub const PMS_RD_PUBLIC_BOOKING_HOTELS: &str = "pms_rd_public_booking_hotels";
const SQL_PUBLIC_BOOKING_HOTELS: &str = r#"SELECT p.id,p.name,p.config_json FROM pms_properties p
              WHERE p.state IN ('open','closing') AND p.config_json::jsonb->'booking'->>'published'='true' AND TRUE ORDER BY p.name LIMIT 200"#;
const READ_PUBLIC_BOOKING_HOTELS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_PUBLIC_BOOKING_HOTELS,
    sql: SQL_PUBLIC_BOOKING_HOTELS,
    bind_count: 0,
};
pub const PMS_RD_PUBLIC_BOOKING_HOTELS_ENFORCED: &str = "pms_rd_public_booking_hotels_enforced";
const SQL_PUBLIC_BOOKING_HOTELS_ENFORCED: &str = r#"WITH purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint observed_at) SELECT p.id,p.name,p.config_json FROM pms_properties p CROSS JOIN purchase_clock
              WHERE p.state IN ('open','closing') AND p.config_json::jsonb->'booking'->>'published'='true' AND ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=p.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=purchase_clock.observed_at AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>purchase_clock.observed_at)))) ORDER BY p.name LIMIT 200"#;
const READ_PUBLIC_BOOKING_HOTELS_ENFORCED: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_PUBLIC_BOOKING_HOTELS_ENFORCED,
    sql: SQL_PUBLIC_BOOKING_HOTELS_ENFORCED,
    bind_count: 0,
};
pub const PMS_RD_REFUND_DETAIL_BOOKING: &str = "pms_rd_refund_detail_booking";
const SQL_REFUND_DETAIL_BOOKING: &str = r#"SELECT r.id,p.property_id,r.amount_minor,p.status,r.state refund_state,r.created_at,r.last_error,r.reason FROM pms_booking_refund_requests r JOIN pms_booking_payments p ON p.id=r.payment_id WHERE r.id=? AND p.company_id=?"#;
const READ_REFUND_DETAIL_BOOKING: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_REFUND_DETAIL_BOOKING,
    sql: SQL_REFUND_DETAIL_BOOKING,
    bind_count: 2,
};
pub const PMS_RD_REFUND_DETAIL_COUNTER: &str = "pms_rd_refund_detail_counter";
const SQL_REFUND_DETAIL_COUNTER: &str = r#"SELECT id,property_id,guest_account_id,amount_minor,refund_amount_minor,refund_state,last_error,refund_reason,payer_email FROM pms_stripe_payments WHERE id=? AND company_id=? AND refund_state IS NOT NULL"#;
const READ_REFUND_DETAIL_COUNTER: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_REFUND_DETAIL_COUNTER,
    sql: SQL_REFUND_DETAIL_COUNTER,
    bind_count: 2,
};
pub const PMS_RD_PMS_SOURCE: &str = "pms_rd_pms_source";
const SQL_PMS_SOURCE: &str = r#"SELECT pr.* FROM (SELECT ?::text user_id) recipient CROSS JOIN (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr WHERE pr.id=? AND pr.company_id=?
    AND (?::text IS NULL OR pr.branch_id=?) AND ?::text IS NULL
    AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=recipient.user_id AND pa.company_id=pr.company_id
    
    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))
    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')
    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (
      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))
      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))
      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))
      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))
      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))
      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
    ))"#;
const READ_PMS_SOURCE: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_PMS_SOURCE,
    sql: SQL_PMS_SOURCE,
    bind_count: 6,
};
pub const PMS_RD_PMS_SOURCE_ASSIGNMENT: &str = "pms_rd_pms_source_assignment";
const SQL_PMS_SOURCE_ASSIGNMENT: &str = r#"SELECT pr.* FROM (SELECT ?::text user_id) recipient CROSS JOIN (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr WHERE pr.id=? AND pr.company_id=?
    AND (?::text IS NULL OR pr.branch_id=?) AND ?::text IS NULL
    AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=recipient.user_id AND pa.company_id=pr.company_id
    AND pa.id=?::text
    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))
    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')
    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (
      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))
      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))
      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))
      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))
      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))
      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
    ))"#;
const READ_PMS_SOURCE_ASSIGNMENT: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_PMS_SOURCE_ASSIGNMENT,
    sql: SQL_PMS_SOURCE_ASSIGNMENT,
    bind_count: 7,
};
pub const PMS_RD_PROPERTY_PURCHASE_REPLAY_RESERVATION: &str =
    "pms_rd_property_purchase_replay_reservation";
const SQL_PROPERTY_PURCHASE_REPLAY_RESERVATION: &str =
    r#"SELECT 1 FROM pms_booking_receipts WHERE id=? AND property_id=?"#;
const READ_PROPERTY_PURCHASE_REPLAY_RESERVATION: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_PROPERTY_PURCHASE_REPLAY_RESERVATION,
    sql: SQL_PROPERTY_PURCHASE_REPLAY_RESERVATION,
    bind_count: 2,
};
pub const PMS_RD_PROPERTY_PURCHASE_REPLAY_CHANGE: &str = "pms_rd_property_purchase_replay_change";
const SQL_PROPERTY_PURCHASE_REPLAY_CHANGE: &str =
    r#"SELECT 1 FROM pms_booking_changes WHERE id=? AND property_id=?"#;
const READ_PROPERTY_PURCHASE_REPLAY_CHANGE: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_PROPERTY_PURCHASE_REPLAY_CHANGE,
    sql: SQL_PROPERTY_PURCHASE_REPLAY_CHANGE,
    bind_count: 2,
};
pub const PMS_RD_COMMAND_RECEIPT: &str = "pms_rd_command_receipt";
const SQL_COMMAND_RECEIPT: &str = r#"SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"#;
const READ_COMMAND_RECEIPT: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_COMMAND_RECEIPT,
    sql: SQL_COMMAND_RECEIPT,
    bind_count: 4,
};
pub const PMS_RD_SOCIAL_PURCHASE_SOURCES: &str = "pms_rd_social_purchase_sources";
const SQL_SOCIAL_PURCHASE_SOURCES: &str = r#"SELECT id,kind FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) social_pms_source WHERE company_id=? AND id IN(SELECT jsonb_array_elements_text(?::jsonb))"#;
const READ_SOCIAL_PURCHASE_SOURCES: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_SOCIAL_PURCHASE_SOURCES,
    sql: SQL_SOCIAL_PURCHASE_SOURCES,
    bind_count: 2,
};
pub const PMS_RD_SOCIAL_FINANCE_READ: &str = "pms_rd_social_finance_read";
const SQL_SOCIAL_FINANCE_READ: &str = r#"SELECT 1 WHERE iam_role_allows(?,?,'finance.read')"#;
const READ_SOCIAL_FINANCE_READ: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_SOCIAL_FINANCE_READ,
    sql: SQL_SOCIAL_FINANCE_READ,
    bind_count: 2,
};
pub const PMS_RD_ADDON_PACKAGE_FACTS_POS: &str = "pms_rd_addon_package_facts_pos";
const SQL_ADDON_PACKAGE_FACTS_POS: &str = r#"WITH RECURSIVE records AS MATERIALIZED (SELECT p.company_id,r.id,r.property_id,r.kind,r.version,r.data_json::jsonb data FROM pms_records r JOIN pms_properties p ON p.id=r.property_id),
  origins AS MATERIALIZED (SELECT 'pos-hotel-charge'::text package_id,p.company_id,s.property_id,s.source_key,s.record_id entry_id,sale.total_minor expected_total FROM pms_sources s JOIN pms_properties p ON p.id=s.property_id
      JOIN (SELECT package_id,company_id,id,version,state,invoice_id,currency,total_minor,accounts_json FROM (SELECT 'pos-hotel-charge'::text package_id,s.* FROM pos_sales s WHERE EXISTS(
    SELECT 1 FROM (SELECT p.company_id,s.property_id,s.source_key FROM pms_sources s JOIN pms_properties p ON p.id=s.property_id WHERE s.source_key LIKE 'pos:%') source JOIN (SELECT id,company_id,branch_id,config_json FROM pms_properties) p ON p.id=source.property_id AND p.company_id=source.company_id
    WHERE source.company_id=s.company_id AND p.branch_id=s.branch_id AND source.source_key='pos:'||s.id||':'||s.id)
    OR EXISTS(SELECT 1 FROM pos_room_charge_reversal_requests request WHERE request.company_id=s.company_id AND request.sale_id=s.id)) source) sale ON sale.company_id=p.company_id AND s.source_key='pos:'||sale.id||':'||sale.id),
  entries(package_id,company_id,property_id,id) AS (
    SELECT o.package_id,o.company_id,e.property_id,e.id FROM origins o JOIN records e ON e.property_id=o.property_id AND e.id=o.entry_id AND e.kind='entry'
    UNION SELECT e.package_id,e.company_id,r.property_id,r.id FROM entries e JOIN records r ON r.property_id=e.property_id AND r.kind='entry' AND r.data->>'originalId'=e.id),
  account_entries AS MATERIALIZED (SELECT e.package_id,e.company_id,r.property_id,r.data->>'guestAccountId' id,
      r.data->>'kind' IN ('charge','transfer') AND (r.data->>'total')::bigint>0 track_due
    FROM entries e JOIN records r ON r.id=e.id AND r.property_id=e.property_id WHERE
      r.data->>'kind'='adjustment' AND (r.data->>'total')::bigint<0
      OR r.data->>'kind' IN ('charge','transfer') AND (r.data->>'total')::bigint>0 AND NOT EXISTS(
        SELECT 1 FROM entries child JOIN records changed ON changed.id=child.id AND changed.property_id=child.property_id
        WHERE child.package_id=e.package_id AND child.company_id=e.company_id AND changed.data->>'originalId'=e.id AND (changed.data->>'total')::bigint<0)),
  accounts AS MATERIALIZED (SELECT package_id,company_id,property_id,id,bool_or(track_due) track_due FROM account_entries GROUP BY package_id,company_id,property_id,id),
  financial_entries AS MATERIALIZED (SELECT * FROM entries UNION SELECT a.package_id,a.company_id,r.property_id,r.id FROM accounts a JOIN records r ON r.property_id=a.property_id AND r.kind='entry' AND r.data->>'guestAccountId'=a.id),
  movements AS MATERIALIZED (SELECT 'pms-minibar-linen'::text package_id,r.company_id,r.property_id,r.id,r.version,r.data,
      i.data->>'warehouseId' warehouse_id,i.data->>'productId' product_id
    FROM records r LEFT JOIN records i ON i.id=r.data->>'itemId' AND i.property_id=r.property_id AND i.kind='item'
    WHERE r.kind='movement' AND r.data->>'kind' IN ('minibar.charge','linen.receive','linen.issue','linen.return','linen.wash','linen.clean','linen.loss')), scope AS (SELECT ?::text company_id,?::text package_id)
    SELECT 'source' kind,o.source_key id,0::bigint version,'source-mismatch' state FROM origins o,scope WHERE o.company_id=scope.company_id AND o.package_id=scope.package_id AND NOT EXISTS(SELECT 1 FROM records e WHERE e.company_id=o.company_id AND e.property_id=o.property_id AND e.id=o.entry_id AND e.kind='entry' AND e.data->>'kind'='charge' AND e.data->>'sourceKey'=o.source_key AND COALESCE((e.data->>'total')::bigint,0)>0 AND (o.expected_total IS NULL OR (e.data->>'total')::bigint=o.expected_total))
    UNION ALL SELECT 'account',a.id,COALESCE(r.version,0),COALESCE(r.data->>'state','missing') FROM accounts a LEFT JOIN records r ON r.id=a.id AND r.property_id=a.property_id AND r.kind='guest_account',scope WHERE a.company_id=scope.company_id AND a.package_id=scope.package_id AND (
      r.id IS NULL OR a.track_due AND COALESCE((r.data->>'due')::bigint,0)<>0 OR COALESCE((r.data->>'advance')::bigint,0)<>0 OR COALESCE((r.data->>'refundReserved')::bigint,0)<>0 OR COALESCE((r.data->>'depositRefundReserved')::bigint,0)<>0)
    UNION ALL SELECT 'refund',r.id,r.version,r.data->>'state' FROM records r,scope WHERE r.company_id=scope.company_id AND r.kind='refund' AND r.data->>'state' NOT IN ('paid','rejected') AND EXISTS(SELECT 1 FROM accounts a WHERE a.package_id=scope.package_id AND a.company_id=r.company_id AND a.property_id=r.property_id AND a.id=r.data->>'guestAccountId')
    UNION ALL SELECT 'correction',c.id,c.version,c.status FROM pms_charge_corrections c,scope WHERE c.company_id=scope.company_id AND c.status='pending' AND EXISTS(SELECT 1 FROM entries e WHERE e.package_id=scope.package_id AND e.company_id=c.company_id AND e.property_id=c.property_id AND e.id=c.entry_id)
    UNION ALL SELECT 'linen',r.id,r.version,'custody' FROM records r,scope WHERE scope.package_id='pms-minibar-linen' AND r.company_id=scope.company_id AND r.kind='item' AND r.data->>'kind'='linen' AND (COALESCE((r.data->>'issued')::bigint,0)<>0 OR COALESCE((r.data->>'laundry')::bigint,0)<>0)
    ORDER BY kind,id"#;
const READ_ADDON_PACKAGE_FACTS_POS: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_ADDON_PACKAGE_FACTS_POS,
    sql: SQL_ADDON_PACKAGE_FACTS_POS,
    bind_count: 2,
};
pub const PMS_RD_ADDON_PACKAGE_FACTS_LINEN: &str = "pms_rd_addon_package_facts_linen";
const SQL_ADDON_PACKAGE_FACTS_LINEN: &str = r#"WITH RECURSIVE records AS MATERIALIZED (SELECT p.company_id,r.id,r.property_id,r.kind,r.version,r.data_json::jsonb data FROM pms_records r JOIN pms_properties p ON p.id=r.property_id),
  origins AS MATERIALIZED (SELECT 'pms-minibar-linen'::text package_id,m.company_id,m.property_id,'minibar:'||m.id source_key,s.record_id entry_id,NULL::bigint expected_total FROM records m LEFT JOIN pms_sources s ON s.property_id=m.property_id AND s.source_key='minibar:'||m.id
      WHERE m.kind='movement' AND m.data->>'kind'='minibar.charge'),
  entries(package_id,company_id,property_id,id) AS (
    SELECT o.package_id,o.company_id,e.property_id,e.id FROM origins o JOIN records e ON e.property_id=o.property_id AND e.id=o.entry_id AND e.kind='entry'
    UNION SELECT e.package_id,e.company_id,r.property_id,r.id FROM entries e JOIN records r ON r.property_id=e.property_id AND r.kind='entry' AND r.data->>'originalId'=e.id),
  account_entries AS MATERIALIZED (SELECT e.package_id,e.company_id,r.property_id,r.data->>'guestAccountId' id,
      r.data->>'kind' IN ('charge','transfer') AND (r.data->>'total')::bigint>0 track_due
    FROM entries e JOIN records r ON r.id=e.id AND r.property_id=e.property_id WHERE
      r.data->>'kind'='adjustment' AND (r.data->>'total')::bigint<0
      OR r.data->>'kind' IN ('charge','transfer') AND (r.data->>'total')::bigint>0 AND NOT EXISTS(
        SELECT 1 FROM entries child JOIN records changed ON changed.id=child.id AND changed.property_id=child.property_id
        WHERE child.package_id=e.package_id AND child.company_id=e.company_id AND changed.data->>'originalId'=e.id AND (changed.data->>'total')::bigint<0)),
  accounts AS MATERIALIZED (SELECT package_id,company_id,property_id,id,bool_or(track_due) track_due FROM account_entries GROUP BY package_id,company_id,property_id,id),
  financial_entries AS MATERIALIZED (SELECT * FROM entries UNION SELECT a.package_id,a.company_id,r.property_id,r.id FROM accounts a JOIN records r ON r.property_id=a.property_id AND r.kind='entry' AND r.data->>'guestAccountId'=a.id),
  movements AS MATERIALIZED (SELECT 'pms-minibar-linen'::text package_id,r.company_id,r.property_id,r.id,r.version,r.data,
      i.data->>'warehouseId' warehouse_id,i.data->>'productId' product_id
    FROM records r LEFT JOIN records i ON i.id=r.data->>'itemId' AND i.property_id=r.property_id AND i.kind='item'
    WHERE r.kind='movement' AND r.data->>'kind' IN ('minibar.charge','linen.receive','linen.issue','linen.return','linen.wash','linen.clean','linen.loss')), scope AS (SELECT ?::text company_id,?::text package_id)
    SELECT 'source' kind,o.source_key id,0::bigint version,'source-mismatch' state FROM origins o,scope WHERE o.company_id=scope.company_id AND o.package_id=scope.package_id AND NOT EXISTS(SELECT 1 FROM records e WHERE e.company_id=o.company_id AND e.property_id=o.property_id AND e.id=o.entry_id AND e.kind='entry' AND e.data->>'kind'='charge' AND e.data->>'sourceKey'=o.source_key AND COALESCE((e.data->>'total')::bigint,0)>0 AND (o.expected_total IS NULL OR (e.data->>'total')::bigint=o.expected_total))
    UNION ALL SELECT 'account',a.id,COALESCE(r.version,0),COALESCE(r.data->>'state','missing') FROM accounts a LEFT JOIN records r ON r.id=a.id AND r.property_id=a.property_id AND r.kind='guest_account',scope WHERE a.company_id=scope.company_id AND a.package_id=scope.package_id AND (
      r.id IS NULL OR a.track_due AND COALESCE((r.data->>'due')::bigint,0)<>0 OR COALESCE((r.data->>'advance')::bigint,0)<>0 OR COALESCE((r.data->>'refundReserved')::bigint,0)<>0 OR COALESCE((r.data->>'depositRefundReserved')::bigint,0)<>0)
    UNION ALL SELECT 'refund',r.id,r.version,r.data->>'state' FROM records r,scope WHERE r.company_id=scope.company_id AND r.kind='refund' AND r.data->>'state' NOT IN ('paid','rejected') AND EXISTS(SELECT 1 FROM accounts a WHERE a.package_id=scope.package_id AND a.company_id=r.company_id AND a.property_id=r.property_id AND a.id=r.data->>'guestAccountId')
    UNION ALL SELECT 'correction',c.id,c.version,c.status FROM pms_charge_corrections c,scope WHERE c.company_id=scope.company_id AND c.status='pending' AND EXISTS(SELECT 1 FROM entries e WHERE e.package_id=scope.package_id AND e.company_id=c.company_id AND e.property_id=c.property_id AND e.id=c.entry_id)
    UNION ALL SELECT 'linen',r.id,r.version,'custody' FROM records r,scope WHERE scope.package_id='pms-minibar-linen' AND r.company_id=scope.company_id AND r.kind='item' AND r.data->>'kind'='linen' AND (COALESCE((r.data->>'issued')::bigint,0)<>0 OR COALESCE((r.data->>'laundry')::bigint,0)<>0)
    ORDER BY kind,id"#;
const READ_ADDON_PACKAGE_FACTS_LINEN: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_ADDON_PACKAGE_FACTS_LINEN,
    sql: SQL_ADDON_PACKAGE_FACTS_LINEN,
    bind_count: 2,
};
pub const PMS_RD_EXECUTIVE_NIGHT_ROOM_REVENUE: &str = "pms_rd_executive_night_room_revenue";
const SQL_EXECUTIVE_NIGHT_ROOM_REVENUE: &str = r#"WITH RECURSIVE candidate_entries AS (
      SELECT e.id,e.property_id,e.data_json::jsonb->>'net' net_raw,
        e.data_json::jsonb->>'sourceKey' source_key,e.data_json::jsonb->>'originalId' original_id
      FROM pms_records e JOIN pms_properties p ON p.id=e.property_id
      WHERE p.id=? AND p.company_id=? AND (?::text IS NULL OR p.branch_id=?)
        AND e.kind='entry' AND e.data_json::jsonb->>'date'=?
        AND e.data_json::jsonb->>'kind' IN ('charge','adjustment')
    ), lineage(entry_id,property_id,net_raw,current_id,source_key,original_id,visited) AS (
      SELECT id,property_id,net_raw,id,source_key,original_id,ARRAY[id]::text[] FROM candidate_entries
      UNION ALL
      SELECT l.entry_id,l.property_id,l.net_raw,parent.id,parent.data_json::jsonb->>'sourceKey',
        parent.data_json::jsonb->>'originalId',l.visited||parent.id
      FROM lineage l JOIN pms_records parent ON parent.id=l.original_id AND parent.property_id=l.property_id AND parent.kind='entry'
      WHERE COALESCE(l.source_key,'') NOT LIKE 'night:%' AND NOT (parent.id=ANY(l.visited))
    )
    SELECT COALESCE(sum(CASE WHEN e.net_raw ~ '^-?(0|[1-9][0-9]*)$' THEN e.net_raw::numeric ELSE 0::numeric END),0)::text revenue_minor,
      count(*) FILTER (WHERE e.net_raw IS NULL OR e.net_raw !~ '^-?(0|[1-9][0-9]*)$')::text invalid_revenue_count
    FROM candidate_entries e
    WHERE EXISTS(SELECT 1 FROM lineage l WHERE l.entry_id=e.id AND l.source_key LIKE 'night:%')"#;
const READ_EXECUTIVE_NIGHT_ROOM_REVENUE: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_EXECUTIVE_NIGHT_ROOM_REVENUE,
    sql: SQL_EXECUTIVE_NIGHT_ROOM_REVENUE,
    bind_count: 5,
};
/// Native caller-unit guard conditions for the attachment, collaboration
/// and property version checks. The unchanged assertion writer wraps each
/// condition on the caller unit; no SQL crosses the wire.
pub const PMS_GUARD_ATTACHMENT_RECORD_VERSION: &str = "pms_guard_attachment_record_version";
const GUARD_ATTACHMENT_RECORD_VERSION: NativeGuardStatement = NativeGuardStatement {
    kind: PMS_GUARD_ATTACHMENT_RECORD_VERSION,
    condition: r#"EXISTS(SELECT 1 FROM pms_records r JOIN pms_properties p ON p.id=r.property_id WHERE r.id=? AND p.company_id=? AND r.version=? AND r.kind=?)"#,
    bind_count: 4,
};
pub const PMS_GUARD_ATTACHMENT_PROPERTY_VERSION: &str = "pms_guard_attachment_property_version";
const GUARD_ATTACHMENT_PROPERTY_VERSION: NativeGuardStatement = NativeGuardStatement {
    kind: PMS_GUARD_ATTACHMENT_PROPERTY_VERSION,
    condition: r#"EXISTS(SELECT 1 FROM pms_properties WHERE id=? AND company_id=? AND version=?)"#,
    bind_count: 3,
};

/// A planned caller-unit write statement. `sql` is the exact UPDATE the
/// retired TypeScript version step rendered for one closed owner target;
/// the caller executes it on its own already-open unit with the same
/// `[now, target_id, expected_version]` binds. Writes carry no ledger of
/// their own: the caller's guard assertion and command receipt/audit/outbox
/// stay on that unit, and no value is ever interpolated into `sql`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeWriteStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

/// Native successors of the `attachments-finance-facts.ts` version-step
/// UPDATE for each record kind. The target table and kind predicate are
/// closed literals selected by the kind; `now`, the row id and the expected
/// version stay positional binds in the retired order.
pub const PMS_WR_ATTACHMENT_VERSION_STEP_ROOM_TYPE: &str =
    "pms_wr_attachment_version_step_room_type";
const SQL_ATTACHMENT_VERSION_STEP_ROOM_TYPE: &str = "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='room_type'";
const WRITE_ATTACHMENT_VERSION_STEP_ROOM_TYPE: NativeWriteStatement = NativeWriteStatement {
    kind: PMS_WR_ATTACHMENT_VERSION_STEP_ROOM_TYPE,
    sql: SQL_ATTACHMENT_VERSION_STEP_ROOM_TYPE,
    bind_count: 3,
};
pub const PMS_WR_ATTACHMENT_VERSION_STEP_GUEST: &str = "pms_wr_attachment_version_step_guest";
const SQL_ATTACHMENT_VERSION_STEP_GUEST: &str = "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='guest'";
const WRITE_ATTACHMENT_VERSION_STEP_GUEST: NativeWriteStatement = NativeWriteStatement {
    kind: PMS_WR_ATTACHMENT_VERSION_STEP_GUEST,
    sql: SQL_ATTACHMENT_VERSION_STEP_GUEST,
    bind_count: 3,
};
pub const PMS_WR_ATTACHMENT_VERSION_STEP_RESERVATION: &str =
    "pms_wr_attachment_version_step_reservation";
const SQL_ATTACHMENT_VERSION_STEP_RESERVATION: &str = "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='reservation'";
const WRITE_ATTACHMENT_VERSION_STEP_RESERVATION: NativeWriteStatement = NativeWriteStatement {
    kind: PMS_WR_ATTACHMENT_VERSION_STEP_RESERVATION,
    sql: SQL_ATTACHMENT_VERSION_STEP_RESERVATION,
    bind_count: 3,
};
pub const PMS_WR_ATTACHMENT_VERSION_STEP_STAY: &str = "pms_wr_attachment_version_step_stay";
const SQL_ATTACHMENT_VERSION_STEP_STAY: &str = "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='stay'";
const WRITE_ATTACHMENT_VERSION_STEP_STAY: NativeWriteStatement = NativeWriteStatement {
    kind: PMS_WR_ATTACHMENT_VERSION_STEP_STAY,
    sql: SQL_ATTACHMENT_VERSION_STEP_STAY,
    bind_count: 3,
};
pub const PMS_WR_ATTACHMENT_VERSION_STEP_TASK: &str = "pms_wr_attachment_version_step_task";
const SQL_ATTACHMENT_VERSION_STEP_TASK: &str = "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='task'";
const WRITE_ATTACHMENT_VERSION_STEP_TASK: NativeWriteStatement = NativeWriteStatement {
    kind: PMS_WR_ATTACHMENT_VERSION_STEP_TASK,
    sql: SQL_ATTACHMENT_VERSION_STEP_TASK,
    bind_count: 3,
};
pub const PMS_WR_ATTACHMENT_VERSION_STEP_LOST: &str = "pms_wr_attachment_version_step_lost";
const SQL_ATTACHMENT_VERSION_STEP_LOST: &str = "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='lost'";
const WRITE_ATTACHMENT_VERSION_STEP_LOST: NativeWriteStatement = NativeWriteStatement {
    kind: PMS_WR_ATTACHMENT_VERSION_STEP_LOST,
    sql: SQL_ATTACHMENT_VERSION_STEP_LOST,
    bind_count: 3,
};
/// Native successor of the version-step UPDATE for the property target
/// (no kind predicate, exactly as the retired template rendered it).
pub const PMS_WR_ATTACHMENT_VERSION_STEP_PROPERTY: &str = "pms_wr_attachment_version_step_property";
const SQL_ATTACHMENT_VERSION_STEP_PROPERTY: &str =
    "UPDATE pms_properties SET version=version+1,updated_at=? WHERE id=? AND version=?";
const WRITE_ATTACHMENT_VERSION_STEP_PROPERTY: NativeWriteStatement = NativeWriteStatement {
    kind: PMS_WR_ATTACHMENT_VERSION_STEP_PROPERTY,
    sql: SQL_ATTACHMENT_VERSION_STEP_PROPERTY,
    bind_count: 3,
};
const WRITES: &[NativeWriteStatement] = &[
    WRITE_ATTACHMENT_VERSION_STEP_ROOM_TYPE,
    WRITE_ATTACHMENT_VERSION_STEP_GUEST,
    WRITE_ATTACHMENT_VERSION_STEP_RESERVATION,
    WRITE_ATTACHMENT_VERSION_STEP_STAY,
    WRITE_ATTACHMENT_VERSION_STEP_TASK,
    WRITE_ATTACHMENT_VERSION_STEP_LOST,
    WRITE_ATTACHMENT_VERSION_STEP_PROPERTY,
];
pub const PMS_GUARD_COLLABORATION_SOURCE: &str = "pms_guard_collaboration_source";
const GUARD_COLLABORATION_SOURCE: NativeGuardStatement = NativeGuardStatement {
    kind: PMS_GUARD_COLLABORATION_SOURCE,
    condition: r#"EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr CROSS JOIN (SELECT ?::text user_id) recipient
        WHERE pr.id=? AND pr.company_id=? AND (?::bigint IS NULL OR pr.version=?) AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=recipient.user_id AND pa.company_id=pr.company_id
    
    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))
    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')
    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (
      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))
      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))
      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))
      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))
      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))
      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
    )))"#,
    bind_count: 5,
};

/// Native successor of the PMS command projection read.
const SQL_PMS_RD_COMMAND_INVENTORY_LEDGER: &str = "SELECT 1 FROM (SELECT \"id\",\"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"created_at\",\"movement_date\",\"source_type\",\"source_id\",\"source_number\" FROM inventory_ledger) inventory_ledger WHERE warehouse_id=? AND product_id=? AND movement_date>? LIMIT 1";
const READ_PMS_RD_COMMAND_INVENTORY_LEDGER: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_COMMAND_INVENTORY_LEDGER,
    sql: SQL_PMS_RD_COMMAND_INVENTORY_LEDGER,
    bind_count: 3,
};
/// Native successor of the PMS command projection read.
const SQL_PMS_RD_COMMAND_FX_RATE: &str = "SELECT id FROM (SELECT \"id\",\"company_id\",\"currency\",\"effective_date\",\"currency_per_usd\",\"confirmed_by\",\"confirmed_at\",\"note\" FROM company_fx_rates) company_fx_rates WHERE company_id=? AND currency=? ORDER BY effective_date DESC,confirmed_at DESC LIMIT 1";
const READ_PMS_RD_COMMAND_FX_RATE: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_COMMAND_FX_RATE,
    sql: SQL_PMS_RD_COMMAND_FX_RATE,
    bind_count: 2,
};
/// Native successor of the PMS command projection read.
const SQL_PMS_RD_COMMAND_MARKETING_CAMPAIGN: &str = "SELECT 1 FROM (SELECT \"id\",\"company_id\",\"code\",\"name\",\"created_by\",\"created_at\",\"version\" FROM marketing_campaigns) marketing_campaigns WHERE company_id=? AND code=?";
const READ_PMS_RD_COMMAND_MARKETING_CAMPAIGN: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_COMMAND_MARKETING_CAMPAIGN,
    sql: SQL_PMS_RD_COMMAND_MARKETING_CAMPAIGN,
    bind_count: 2,
};
/// Native successor of the PMS command projection read.
const SQL_PMS_RD_COMMAND_MONEY_SNAPSHOT: &str = "SELECT source_id FROM (SELECT \"company_id\",\"source_type\",\"source_id\",\"amount_kind\",\"transaction_date\",\"currency\",\"currency_scale\",\"amount_units\",\"usd_units\",\"fx_rate_id\",\"used_latest_fallback\",\"captured_at\",\"original_source_type\",\"original_source_id\",\"original_amount_kind\",\"carried_source_type\",\"carried_source_id\",\"carried_amount_kind\",\"carried_allocation_offset_units\" FROM money_transaction_snapshots) money_transaction_snapshots WHERE company_id=? AND source_type='pms_stay_price'\n        AND source_id LIKE ? AND amount_kind=? AND amount_units=?";
const READ_PMS_RD_COMMAND_MONEY_SNAPSHOT: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_COMMAND_MONEY_SNAPSHOT,
    sql: SQL_PMS_RD_COMMAND_MONEY_SNAPSHOT,
    bind_count: 4,
};

/// Native successors of the owner-local `hotelOccupancyRows` executive evidence reads. Fixed SQL expanding the retired template byte-identically (occupancy head, currency/query/cursor/record closed variants); binds in retired order; no ledger/receipt/outbox and no lock path; the caller runs them on its already-open unit. Search variants are `.all()` and read variants are `.first()` in the caller, as before.
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH: &str =
    "pms_rd_exec_evidence_hotel_occupancy_search";
const SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH: &str = r#"SELECT r.id,r.property_id,p.name property_name,p.config_json::jsonb->>'currency' property_currency,r.data_json::jsonb->>'date' business_date,
      r.data_json::jsonb->>'state' state,r.data_json::jsonb->'roomMetrics'->>'capacity' capacity,
      r.data_json::jsonb->'roomMetrics'->>'sold' sold,r.version
    FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND r.kind='night' AND r.data_json::jsonb->>'state'='completed' AND r.data_json::jsonb->>'date' BETWEEN ? AND ? AND (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END)
    ORDER BY r.data_json::jsonb->>'date' DESC,r.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH,
    sql: SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH,
    bind_count: 6,
};
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_QUERY: &str =
    "pms_rd_exec_evidence_hotel_occupancy_search_query";
const SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_QUERY: &str = r#"SELECT r.id,r.property_id,p.name property_name,p.config_json::jsonb->>'currency' property_currency,r.data_json::jsonb->>'date' business_date,
      r.data_json::jsonb->>'state' state,r.data_json::jsonb->'roomMetrics'->>'capacity' capacity,
      r.data_json::jsonb->'roomMetrics'->>'sold' sold,r.version
    FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND r.kind='night' AND r.data_json::jsonb->>'state'='completed' AND r.data_json::jsonb->>'date' BETWEEN ? AND ? AND (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) AND position(lower(?) in lower(concat_ws(' ',r.id,p.name,r.data_json::jsonb->>'date'))) > 0
    ORDER BY r.data_json::jsonb->>'date' DESC,r.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_QUERY: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_QUERY,
    sql: SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_QUERY,
    bind_count: 7,
};
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURSOR: &str =
    "pms_rd_exec_evidence_hotel_occupancy_search_cursor";
const SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURSOR: &str = r#"SELECT r.id,r.property_id,p.name property_name,p.config_json::jsonb->>'currency' property_currency,r.data_json::jsonb->>'date' business_date,
      r.data_json::jsonb->>'state' state,r.data_json::jsonb->'roomMetrics'->>'capacity' capacity,
      r.data_json::jsonb->'roomMetrics'->>'sold' sold,r.version
    FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND r.kind='night' AND r.data_json::jsonb->>'state'='completed' AND r.data_json::jsonb->>'date' BETWEEN ? AND ? AND (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) AND (r.data_json::jsonb->>'date',r.id)<(?,?)
    ORDER BY r.data_json::jsonb->>'date' DESC,r.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURSOR: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURSOR,
    sql: SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURSOR,
    bind_count: 8,
};
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_QUERY_CURSOR: &str =
    "pms_rd_exec_evidence_hotel_occupancy_search_query_cursor";
const SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_QUERY_CURSOR: &str = r#"SELECT r.id,r.property_id,p.name property_name,p.config_json::jsonb->>'currency' property_currency,r.data_json::jsonb->>'date' business_date,
      r.data_json::jsonb->>'state' state,r.data_json::jsonb->'roomMetrics'->>'capacity' capacity,
      r.data_json::jsonb->'roomMetrics'->>'sold' sold,r.version
    FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND r.kind='night' AND r.data_json::jsonb->>'state'='completed' AND r.data_json::jsonb->>'date' BETWEEN ? AND ? AND (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) AND position(lower(?) in lower(concat_ws(' ',r.id,p.name,r.data_json::jsonb->>'date'))) > 0 AND (r.data_json::jsonb->>'date',r.id)<(?,?)
    ORDER BY r.data_json::jsonb->>'date' DESC,r.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_QUERY_CURSOR: NativeReadStatement =
    NativeReadStatement {
        kind: PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_QUERY_CURSOR,
        sql: SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_QUERY_CURSOR,
        bind_count: 9,
    };
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY: &str =
    "pms_rd_exec_evidence_hotel_occupancy_search_currency";
const SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY: &str = r#"SELECT r.id,r.property_id,p.name property_name,p.config_json::jsonb->>'currency' property_currency,r.data_json::jsonb->>'date' business_date,
      r.data_json::jsonb->>'state' state,r.data_json::jsonb->'roomMetrics'->>'capacity' capacity,
      r.data_json::jsonb->'roomMetrics'->>'sold' sold,r.version
    FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND r.kind='night' AND r.data_json::jsonb->>'state'='completed' AND r.data_json::jsonb->>'date' BETWEEN ? AND ? AND (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) AND p.config_json::jsonb->>'currency'=?
    ORDER BY r.data_json::jsonb->>'date' DESC,r.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY: NativeReadStatement =
    NativeReadStatement {
        kind: PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY,
        sql: SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY,
        bind_count: 7,
    };
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_QUERY: &str =
    "pms_rd_exec_evidence_hotel_occupancy_search_currency_query";
const SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_QUERY: &str = r#"SELECT r.id,r.property_id,p.name property_name,p.config_json::jsonb->>'currency' property_currency,r.data_json::jsonb->>'date' business_date,
      r.data_json::jsonb->>'state' state,r.data_json::jsonb->'roomMetrics'->>'capacity' capacity,
      r.data_json::jsonb->'roomMetrics'->>'sold' sold,r.version
    FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND r.kind='night' AND r.data_json::jsonb->>'state'='completed' AND r.data_json::jsonb->>'date' BETWEEN ? AND ? AND (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) AND p.config_json::jsonb->>'currency'=? AND position(lower(?) in lower(concat_ws(' ',r.id,p.name,r.data_json::jsonb->>'date'))) > 0
    ORDER BY r.data_json::jsonb->>'date' DESC,r.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_QUERY: NativeReadStatement =
    NativeReadStatement {
        kind: PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_QUERY,
        sql: SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_QUERY,
        bind_count: 8,
    };
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_CURSOR: &str =
    "pms_rd_exec_evidence_hotel_occupancy_search_currency_cursor";
const SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_CURSOR: &str = r#"SELECT r.id,r.property_id,p.name property_name,p.config_json::jsonb->>'currency' property_currency,r.data_json::jsonb->>'date' business_date,
      r.data_json::jsonb->>'state' state,r.data_json::jsonb->'roomMetrics'->>'capacity' capacity,
      r.data_json::jsonb->'roomMetrics'->>'sold' sold,r.version
    FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND r.kind='night' AND r.data_json::jsonb->>'state'='completed' AND r.data_json::jsonb->>'date' BETWEEN ? AND ? AND (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) AND p.config_json::jsonb->>'currency'=? AND (r.data_json::jsonb->>'date',r.id)<(?,?)
    ORDER BY r.data_json::jsonb->>'date' DESC,r.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_CURSOR: NativeReadStatement =
    NativeReadStatement {
        kind: PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_CURSOR,
        sql: SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_CURSOR,
        bind_count: 9,
    };
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_QUERY_CURSOR: &str =
    "pms_rd_exec_evidence_hotel_occupancy_search_currency_query_cursor";
const SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_QUERY_CURSOR: &str = r#"SELECT r.id,r.property_id,p.name property_name,p.config_json::jsonb->>'currency' property_currency,r.data_json::jsonb->>'date' business_date,
      r.data_json::jsonb->>'state' state,r.data_json::jsonb->'roomMetrics'->>'capacity' capacity,
      r.data_json::jsonb->'roomMetrics'->>'sold' sold,r.version
    FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND r.kind='night' AND r.data_json::jsonb->>'state'='completed' AND r.data_json::jsonb->>'date' BETWEEN ? AND ? AND (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) AND p.config_json::jsonb->>'currency'=? AND position(lower(?) in lower(concat_ws(' ',r.id,p.name,r.data_json::jsonb->>'date'))) > 0 AND (r.data_json::jsonb->>'date',r.id)<(?,?)
    ORDER BY r.data_json::jsonb->>'date' DESC,r.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_QUERY_CURSOR: NativeReadStatement =
    NativeReadStatement {
        kind: PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_QUERY_CURSOR,
        sql: SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_QUERY_CURSOR,
        bind_count: 10,
    };
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_READ: &str =
    "pms_rd_exec_evidence_hotel_occupancy_read";
const SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_READ: &str = r#"SELECT r.id,r.property_id,p.name property_name,p.config_json::jsonb->>'currency' property_currency,r.data_json::jsonb->>'date' business_date,
      r.data_json::jsonb->>'state' state,r.data_json::jsonb->'roomMetrics'->>'capacity' capacity,
      r.data_json::jsonb->'roomMetrics'->>'sold' sold,r.version
    FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND r.kind='night' AND r.data_json::jsonb->>'state'='completed' AND r.data_json::jsonb->>'date' BETWEEN ? AND ? AND (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) AND r.id=?
    ORDER BY r.data_json::jsonb->>'date' DESC,r.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_READ: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_READ,
    sql: SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_READ,
    bind_count: 7,
};
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_READ_CURRENCY: &str =
    "pms_rd_exec_evidence_hotel_occupancy_read_currency";
const SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_READ_CURRENCY: &str = r#"SELECT r.id,r.property_id,p.name property_name,p.config_json::jsonb->>'currency' property_currency,r.data_json::jsonb->>'date' business_date,
      r.data_json::jsonb->>'state' state,r.data_json::jsonb->'roomMetrics'->>'capacity' capacity,
      r.data_json::jsonb->'roomMetrics'->>'sold' sold,r.version
    FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND r.kind='night' AND r.data_json::jsonb->>'state'='completed' AND r.data_json::jsonb->>'date' BETWEEN ? AND ? AND (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) AND p.config_json::jsonb->>'currency'=? AND r.id=?
    ORDER BY r.data_json::jsonb->>'date' DESC,r.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_READ_CURRENCY: NativeReadStatement = NativeReadStatement {
    kind: PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_READ_CURRENCY,
    sql: SQL_EXEC_EVIDENCE_HOTEL_OCCUPANCY_READ_CURRENCY,
    bind_count: 8,
};
/// Native successors of the owner-local `hotelGuestAccountBalanceRows` executive evidence reads. Fixed SQL expanding the retired template byte-identically (finance journal/line projections inlined, query/cursor/record closed variants); binds in retired order; no ledger/receipt/outbox and no lock path; the caller runs them on its already-open unit. Search variants are `.all()` and the read variant is `.first()` in the caller, as before.
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH: &str =
    "pms_rd_exec_evidence_hotel_guest_account_balance_search";
const SQL_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH: &str = r#"SELECT f.id,p.id property_id,p.name property_name,
      p.config_json::jsonb->>'currency' currency,f.data_json::jsonb->>'state' state,
      sum(l.debit_minor::numeric-l.credit_minor::numeric)::text balance_minor,f.version
    FROM pms_records f
    JOIN pms_properties p ON p.id=f.property_id
    JOIN pms_records e ON e.property_id=p.id AND e.kind='entry' AND e.data_json::jsonb->>'guestAccountId'=f.id
    JOIN pms_postings pp ON pp.property_id=p.id AND pp.record_id=e.id
    JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=pp.journal_id
    JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.journal_id=j.id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND p.config_json::jsonb->>'currency'=? AND f.kind='guest_account' AND f.data_json::jsonb->>'state' IN ('open','credit') AND e.kind='entry' AND j.company_id=p.company_id AND j.status='posted' AND l.account_id=p.config_json::jsonb->'accounts'->>'receivable'
    GROUP BY f.id,p.id,p.name,p.config_json,f.data_json,f.version
    HAVING sum(l.debit_minor::numeric-l.credit_minor::numeric)<>0
    ORDER BY p.id ASC,f.id ASC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH: NativeReadStatement =
    NativeReadStatement {
        kind: PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH,
        sql: SQL_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH,
        bind_count: 5,
    };
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY: &str =
    "pms_rd_exec_evidence_hotel_guest_account_balance_search_query";
const SQL_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY: &str = r#"SELECT f.id,p.id property_id,p.name property_name,
      p.config_json::jsonb->>'currency' currency,f.data_json::jsonb->>'state' state,
      sum(l.debit_minor::numeric-l.credit_minor::numeric)::text balance_minor,f.version
    FROM pms_records f
    JOIN pms_properties p ON p.id=f.property_id
    JOIN pms_records e ON e.property_id=p.id AND e.kind='entry' AND e.data_json::jsonb->>'guestAccountId'=f.id
    JOIN pms_postings pp ON pp.property_id=p.id AND pp.record_id=e.id
    JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=pp.journal_id
    JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.journal_id=j.id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND p.config_json::jsonb->>'currency'=? AND f.kind='guest_account' AND f.data_json::jsonb->>'state' IN ('open','credit') AND e.kind='entry' AND j.company_id=p.company_id AND j.status='posted' AND l.account_id=p.config_json::jsonb->'accounts'->>'receivable' AND position(lower(?) in lower(concat_ws(' ',f.id,p.name,p.config_json::jsonb->>'currency',f.data_json::jsonb->>'state'))) > 0
    GROUP BY f.id,p.id,p.name,p.config_json,f.data_json,f.version
    HAVING sum(l.debit_minor::numeric-l.credit_minor::numeric)<>0
    ORDER BY p.id ASC,f.id ASC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY: NativeReadStatement =
    NativeReadStatement {
        kind: PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY,
        sql: SQL_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY,
        bind_count: 6,
    };
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_CURSOR: &str =
    "pms_rd_exec_evidence_hotel_guest_account_balance_search_cursor";
const SQL_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_CURSOR: &str = r#"SELECT f.id,p.id property_id,p.name property_name,
      p.config_json::jsonb->>'currency' currency,f.data_json::jsonb->>'state' state,
      sum(l.debit_minor::numeric-l.credit_minor::numeric)::text balance_minor,f.version
    FROM pms_records f
    JOIN pms_properties p ON p.id=f.property_id
    JOIN pms_records e ON e.property_id=p.id AND e.kind='entry' AND e.data_json::jsonb->>'guestAccountId'=f.id
    JOIN pms_postings pp ON pp.property_id=p.id AND pp.record_id=e.id
    JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=pp.journal_id
    JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.journal_id=j.id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND p.config_json::jsonb->>'currency'=? AND f.kind='guest_account' AND f.data_json::jsonb->>'state' IN ('open','credit') AND e.kind='entry' AND j.company_id=p.company_id AND j.status='posted' AND l.account_id=p.config_json::jsonb->'accounts'->>'receivable' AND (p.id,f.id)>(?,?)
    GROUP BY f.id,p.id,p.name,p.config_json,f.data_json,f.version
    HAVING sum(l.debit_minor::numeric-l.credit_minor::numeric)<>0
    ORDER BY p.id ASC,f.id ASC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_CURSOR: NativeReadStatement =
    NativeReadStatement {
        kind: PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_CURSOR,
        sql: SQL_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_CURSOR,
        bind_count: 7,
    };
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY_CURSOR: &str =
    "pms_rd_exec_evidence_hotel_guest_account_balance_search_query_cursor";
const SQL_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY_CURSOR: &str = r#"SELECT f.id,p.id property_id,p.name property_name,
      p.config_json::jsonb->>'currency' currency,f.data_json::jsonb->>'state' state,
      sum(l.debit_minor::numeric-l.credit_minor::numeric)::text balance_minor,f.version
    FROM pms_records f
    JOIN pms_properties p ON p.id=f.property_id
    JOIN pms_records e ON e.property_id=p.id AND e.kind='entry' AND e.data_json::jsonb->>'guestAccountId'=f.id
    JOIN pms_postings pp ON pp.property_id=p.id AND pp.record_id=e.id
    JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=pp.journal_id
    JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.journal_id=j.id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND p.config_json::jsonb->>'currency'=? AND f.kind='guest_account' AND f.data_json::jsonb->>'state' IN ('open','credit') AND e.kind='entry' AND j.company_id=p.company_id AND j.status='posted' AND l.account_id=p.config_json::jsonb->'accounts'->>'receivable' AND position(lower(?) in lower(concat_ws(' ',f.id,p.name,p.config_json::jsonb->>'currency',f.data_json::jsonb->>'state'))) > 0 AND (p.id,f.id)>(?,?)
    GROUP BY f.id,p.id,p.name,p.config_json,f.data_json,f.version
    HAVING sum(l.debit_minor::numeric-l.credit_minor::numeric)<>0
    ORDER BY p.id ASC,f.id ASC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY_CURSOR: NativeReadStatement =
    NativeReadStatement {
        kind: PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY_CURSOR,
        sql: SQL_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY_CURSOR,
        bind_count: 8,
    };
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_READ: &str =
    "pms_rd_exec_evidence_hotel_guest_account_balance_read";
const SQL_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_READ: &str = r#"SELECT f.id,p.id property_id,p.name property_name,
      p.config_json::jsonb->>'currency' currency,f.data_json::jsonb->>'state' state,
      sum(l.debit_minor::numeric-l.credit_minor::numeric)::text balance_minor,f.version
    FROM pms_records f
    JOIN pms_properties p ON p.id=f.property_id
    JOIN pms_records e ON e.property_id=p.id AND e.kind='entry' AND e.data_json::jsonb->>'guestAccountId'=f.id
    JOIN pms_postings pp ON pp.property_id=p.id AND pp.record_id=e.id
    JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=pp.journal_id
    JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.journal_id=j.id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND p.config_json::jsonb->>'currency'=? AND f.kind='guest_account' AND f.data_json::jsonb->>'state' IN ('open','credit') AND e.kind='entry' AND j.company_id=p.company_id AND j.status='posted' AND l.account_id=p.config_json::jsonb->'accounts'->>'receivable' AND f.id=?
    GROUP BY f.id,p.id,p.name,p.config_json,f.data_json,f.version
    HAVING sum(l.debit_minor::numeric-l.credit_minor::numeric)<>0
    ORDER BY p.id ASC,f.id ASC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_READ: NativeReadStatement =
    NativeReadStatement {
        kind: PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_READ,
        sql: SQL_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_READ,
        bind_count: 6,
    };
/// Native successors of the owner-local `hotelNightAuditBlockerRows` executive evidence reads. Fixed SQL expanding the retired template byte-identically (query/cursor/record closed variants); binds in retired order; no ledger/receipt/outbox and no lock path; the caller runs them on its already-open unit. Search variants are `.all()` and the read variant is `.first()` in the caller, as before.
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH: &str =
    "pms_rd_exec_evidence_hotel_night_audit_blockers_search";
const SQL_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH: &str = r#"SELECT j.id,p.id property_id,p.name property_name,j.business_date,j.state,
      COALESCE(j.error_code,'PMS_JOB_FAILED') error_code,r.version
    FROM pms_jobs j JOIN pms_properties p ON p.id=j.property_id
    JOIN pms_records r ON r.id=j.id AND r.property_id=j.property_id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND j.business_date BETWEEN ? AND ? AND j.state='blocked' AND r.kind='night' AND r.data_json::jsonb->>'date'=j.business_date AND r.data_json::jsonb->>'state'='blocked'
    ORDER BY j.business_date DESC,j.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH: NativeReadStatement =
    NativeReadStatement {
        kind: PMS_RD_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH,
        sql: SQL_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH,
        bind_count: 6,
    };
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_QUERY: &str =
    "pms_rd_exec_evidence_hotel_night_audit_blockers_search_query";
const SQL_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_QUERY: &str = r#"SELECT j.id,p.id property_id,p.name property_name,j.business_date,j.state,
      COALESCE(j.error_code,'PMS_JOB_FAILED') error_code,r.version
    FROM pms_jobs j JOIN pms_properties p ON p.id=j.property_id
    JOIN pms_records r ON r.id=j.id AND r.property_id=j.property_id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND j.business_date BETWEEN ? AND ? AND j.state='blocked' AND r.kind='night' AND r.data_json::jsonb->>'date'=j.business_date AND r.data_json::jsonb->>'state'='blocked' AND position(lower(?) in lower(concat_ws(' ',p.name,j.business_date,j.error_code,j.id))) > 0
    ORDER BY j.business_date DESC,j.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_QUERY: NativeReadStatement =
    NativeReadStatement {
        kind: PMS_RD_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_QUERY,
        sql: SQL_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_QUERY,
        bind_count: 7,
    };
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_CURSOR: &str =
    "pms_rd_exec_evidence_hotel_night_audit_blockers_search_cursor";
const SQL_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_CURSOR: &str = r#"SELECT j.id,p.id property_id,p.name property_name,j.business_date,j.state,
      COALESCE(j.error_code,'PMS_JOB_FAILED') error_code,r.version
    FROM pms_jobs j JOIN pms_properties p ON p.id=j.property_id
    JOIN pms_records r ON r.id=j.id AND r.property_id=j.property_id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND j.business_date BETWEEN ? AND ? AND j.state='blocked' AND r.kind='night' AND r.data_json::jsonb->>'date'=j.business_date AND r.data_json::jsonb->>'state'='blocked' AND (j.business_date,j.id)<(?,?)
    ORDER BY j.business_date DESC,j.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_CURSOR: NativeReadStatement =
    NativeReadStatement {
        kind: PMS_RD_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_CURSOR,
        sql: SQL_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_CURSOR,
        bind_count: 8,
    };
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_QUERY_CURSOR: &str =
    "pms_rd_exec_evidence_hotel_night_audit_blockers_search_query_cursor";
const SQL_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_QUERY_CURSOR: &str = r#"SELECT j.id,p.id property_id,p.name property_name,j.business_date,j.state,
      COALESCE(j.error_code,'PMS_JOB_FAILED') error_code,r.version
    FROM pms_jobs j JOIN pms_properties p ON p.id=j.property_id
    JOIN pms_records r ON r.id=j.id AND r.property_id=j.property_id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND j.business_date BETWEEN ? AND ? AND j.state='blocked' AND r.kind='night' AND r.data_json::jsonb->>'date'=j.business_date AND r.data_json::jsonb->>'state'='blocked' AND position(lower(?) in lower(concat_ws(' ',p.name,j.business_date,j.error_code,j.id))) > 0 AND (j.business_date,j.id)<(?,?)
    ORDER BY j.business_date DESC,j.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_QUERY_CURSOR: NativeReadStatement =
    NativeReadStatement {
        kind: PMS_RD_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_QUERY_CURSOR,
        sql: SQL_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_QUERY_CURSOR,
        bind_count: 9,
    };
pub const PMS_RD_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_READ: &str =
    "pms_rd_exec_evidence_hotel_night_audit_blockers_read";
const SQL_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_READ: &str = r#"SELECT j.id,p.id property_id,p.name property_name,j.business_date,j.state,
      COALESCE(j.error_code,'PMS_JOB_FAILED') error_code,r.version
    FROM pms_jobs j JOIN pms_properties p ON p.id=j.property_id
    JOIN pms_records r ON r.id=j.id AND r.property_id=j.property_id
    WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND j.business_date BETWEEN ? AND ? AND j.state='blocked' AND r.kind='night' AND r.data_json::jsonb->>'date'=j.business_date AND r.data_json::jsonb->>'state'='blocked' AND j.id=?
    ORDER BY j.business_date DESC,j.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_READ: NativeReadStatement =
    NativeReadStatement {
        kind: PMS_RD_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_READ,
        sql: SQL_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_READ,
        bind_count: 7,
    };

const READS: &[NativeReadStatement] = &[
    READ_INVENTORY_COMMAND,
    READ_BOOKING_CHANGE,
    READ_BOOKING_CHANGE_PENDING,
    READ_BOOKING_PAYMENT,
    READ_POSTING_CHARGE,
    READ_POSTING_BY_RECORD,
    READ_CHARGE_CORRECTION_PENDING,
    READ_CHARGE_CORRECTION_PENDING_COUNT,
    READ_GUEST_COMMAND_RECORD,
    READ_DOCUMENT_BY_ID,
    READ_DOCUMENT_SNAPSHOT,
    READ_PROPERTY_CONFIG,
    READ_PENDING_HOTEL_TRANSFERS,
    READ_UNPOSTED_BOOKING_RECEIPTS,
    READ_UNPOSTED_COUNTER_RECEIPTS,
    READ_HOSPITALITY_SETUP_PROPERTIES,
    READ_ATTACHMENT_PROPERTY_IMAGE,
    READ_ATTACHMENT_RECORD_IMAGE,
    READ_DOCUMENT_RELATED_POSTINGS,
    READ_POS_GUEST_HOTELS,
    READ_POS_GUEST_CHOICES,
    READ_POS_STRIPE_PAYMENT,
    READ_POS_BOOKING_PAYMENT,
    READ_POS_BOOKING_PAYMENT_ID_STATUS,
    READ_POS_STRIPE_PAYMENT_ID_SUCCEEDED,
    READ_POS_STRIPE_PAYMENT_REFUND_ID_SUCCEEDED,
    READ_POS_BOOKING_REFUND_REQUEST,
    READ_POS_PROPERTY_CONFIG_BOOKING,
    READ_POS_PROPERTY_CONFIG_STRIPE,
    READ_STRIPE_PAYMENT_BY_ID,
    READ_STRIPE_PAYMENT_BY_ID_COMPANY,
    READ_STRIPE_PAYMENT_PROPERTY,
    READ_STAY_COMMAND,
    READ_CASHIER_COMMAND,
    READ_POS_COMMAND,
    READ_NIGHT_COMMAND,
    READ_HOTEL_SOURCES,
    READ_HOUSEKEEPING_COMMAND,
    READ_SECTION_RELATED_RECORDS,
    READ_GUEST_BOOKING_DOCUMENT,
    READ_HOTEL_METRICS,
    READ_BOOKING_RECEIPT_BY_ATTEMPT,
    READ_BOOKING_DOCUMENTS,
    READ_CHANGE_PAYMENT_PENDING,
    READ_BOOKING_ALLOCATIONS,
    READ_REFUND_REQUEST_ALLOCATIONS,
    READ_TRANSFER_REQUESTS,
    READ_GUEST_DOCUMENTS,
    READ_BOOKING_ALLOCATION_EXISTS,
    READ_PENDING_JOBS,
    READ_BOOKING_PROPERTY_SCOPE,
    READ_BOOKING_PROPERTY_SCOPE_BRANCH,
    READ_BOOKING_RECORDS,
    READ_BOOKING_RECORDS_SEARCH,
    READ_BOOKING_PUBLICATION_IDS,
    READ_GUEST_ACCOUNT_SUMS,
    READ_CHARGE_CORRECTIONS,
    READ_CHARGE_CORRECTIONS_FRONT,
    READ_BOOKING_TOKEN,
    READ_STRIPE_PAYMENT_KEY,
    READ_PROPERTY_SCOPE,
    READ_FAILED_COUNTER_REFUNDS,
    READ_RESERVATION_PROPERTY,
    READ_ROLLOUT_SETUP_READY,
    READ_ATTACHMENT_OWNER_FACT,
    READ_ATTACHMENT_PROPERTY_OWNER,
    READ_DASHBOARD_RECORDS,
    READ_RECORD_DETAIL,
    READ_PMS_CHOICES,
    READ_PMS_CHOICES_BLOCK,
    READ_OPERATION_RELATED_RECORDS,
    READ_OPERATIONS_PAGE,
    READ_SECTION_PAGE,
    READ_IMPORT_BALANCES,
    READ_BOOKING_PAYMENT_PROBE_PROPERTY_PENDING,
    READ_BOOKING_PAYMENT_PROBE_RESERVATION_PENDING,
    READ_BOOKING_PAYMENT_PROBE_RESERVATION_CONFIRMED,
    READ_RESERVATION_COMMAND_RECORDS,
    READ_REFUND_BY_ID,
    READ_REFUND_PROPERTY,
    READ_REFUND_PAYMENT,
    READ_REFUND_PENDING,
    READ_BOOKING_PAYMENT_BY_ID,
    READ_STRIPE_PENDING,
    READ_STRIPE_REFUNDS,
    READ_BOOKING_GUEST_EMAIL,
    READ_REFUND_BRIEF,
    READ_ROLLOUT_LIST,
    READ_PROPERTY_LIST,
    READ_PROPERTY_LIST_BRANCH,
    READ_DOCUMENTS,
    READ_RECEIPT_ALLOCATION_CREDITS,
    READ_BOOKING_EMAILS,
    READ_STRIPE_REFUNDS_PROPERTY,
    READ_STRIPE_PAYMENTS_PROPERTY,
    READ_REFUND_DETAIL_RECEIPTS,
    READ_BOOKING_PAYMENT_PENDING,
    READ_BOOKING_PAYMENT_REFUNDS,
    READ_BOOKING_RECORD_MATCH,
    READ_BOOKING_ALLOCATION_REFUND,
    READ_BOOKING_ALLOCATION_REFUND_ORDERED,
    READ_STRIPE_REFUND_QUEUE,
    READ_PROPERTY_POINT,
    READ_BOOKING_PROPERTY_POINT,
    READ_WRITE_CONTEXT,
    READ_ALL_RECORDS,
    READ_CONFIGURATION_RECORDS,
    READ_CALENDAR_RECORDS,
    READ_FINANCE_LIABILITIES,
    READ_FINANCE_TRANSFERS,
    READ_HOTEL_MONEY,
    READ_FAILED_BOOKING_REFUNDS,
    READ_CRM_ATTACHMENT_IMAGE,
    READ_PACKAGE_OBLIGATION_FACTS,
    READ_HANDOVER_SOURCE,
    READ_METRIC_HISTORY_ACCESS,
    READ_PUBLIC_BOOKING_HOTELS,
    READ_PUBLIC_BOOKING_HOTELS_ENFORCED,
    READ_REFUND_DETAIL_BOOKING,
    READ_REFUND_DETAIL_COUNTER,
    READ_PMS_SOURCE,
    READ_PMS_SOURCE_ASSIGNMENT,
    READ_PROPERTY_PURCHASE_REPLAY_RESERVATION,
    READ_PROPERTY_PURCHASE_REPLAY_CHANGE,
    READ_COMMAND_RECEIPT,
    READ_SOCIAL_PURCHASE_SOURCES,
    READ_SOCIAL_FINANCE_READ,
    READ_ADDON_PACKAGE_FACTS_POS,
    READ_ADDON_PACKAGE_FACTS_LINEN,
    READ_EXECUTIVE_NIGHT_ROOM_REVENUE,
    READ_PMS_RD_COMMAND_INVENTORY_LEDGER,
    READ_PMS_RD_COMMAND_FX_RATE,
    READ_PMS_RD_COMMAND_MARKETING_CAMPAIGN,
    READ_PMS_RD_COMMAND_MONEY_SNAPSHOT,
    READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH,
    READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_QUERY,
    READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURSOR,
    READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_QUERY_CURSOR,
    READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY,
    READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_QUERY,
    READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_CURSOR,
    READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_QUERY_CURSOR,
    READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_READ,
    READ_EXEC_EVIDENCE_HOTEL_OCCUPANCY_READ_CURRENCY,
    READ_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH,
    READ_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY,
    READ_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_CURSOR,
    READ_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY_CURSOR,
    READ_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_READ,
    READ_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH,
    READ_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_QUERY,
    READ_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_CURSOR,
    READ_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_QUERY_CURSOR,
    READ_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_READ,
];

/// Whether a kind is an allow-listed owner read (never a write command).
#[cfg(test)]
pub fn is_read(kind: &str) -> bool {
    read_statement(kind).is_some() || crate::adapters::native_read_dynamic::is_dynamic_read(kind)
}

/// Resolve an owner read kind to its planned statement.
pub fn read_statement(kind: &str) -> Option<&'static NativeReadStatement> {
    READS.iter().find(|statement| statement.kind == kind)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsReadMode {
    LegacyShared,
    Split,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsForeignOwner {
    Finance,
    Inventory,
    Marketing,
}

pub fn foreign_owner(kind: &str) -> Option<PmsForeignOwner> {
    match kind {
        PMS_RD_COMMAND_INVENTORY_LEDGER => Some(PmsForeignOwner::Inventory),
        PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH
        | PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY
        | PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_CURSOR
        | PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY_CURSOR
        | PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_READ => {
            Some(PmsForeignOwner::Finance)
        }
        PMS_RD_COMMAND_FX_RATE | PMS_RD_COMMAND_MONEY_SNAPSHOT => {
            Some(PmsForeignOwner::Finance)
        }
        PMS_RD_COMMAND_MARKETING_CAMPAIGN => Some(PmsForeignOwner::Marketing),
        _ => None,
    }
}

pub fn read_statement_for_mode(
    kind: &str,
    mode: PmsReadMode,
) -> Option<&'static NativeReadStatement> {
    match mode {
        PmsReadMode::LegacyShared => read_statement(kind),
        PmsReadMode::Split => {
            if foreign_owner(kind).is_some() {
                None
            } else {
                read_statement(kind)
            }
        }
    }
}

/// Whether a kind is an allow-listed caller-unit guard condition.
#[cfg(test)]
pub fn is_guard(kind: &str) -> bool {
    guard_statement(kind).is_some()
}

/// Resolve an owner guard kind to its planned boolean condition.
pub fn guard_statement(kind: &str) -> Option<&'static NativeGuardStatement> {
    GUARDS.iter().find(|guard| guard.kind == kind)
}

/// Whether a kind is an allow-listed caller-unit write (never a read).
#[cfg(test)]
pub fn is_write(kind: &str) -> bool {
    write_statement(kind).is_some()
}

/// Resolve an owner write kind to its planned statement.
pub fn write_statement(kind: &str) -> Option<&'static NativeWriteStatement> {
    WRITES.iter().find(|statement| statement.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_plan_is_ledger_free_and_bounded() {
        let read = read_statement(PMS_RD_INVENTORY_COMMAND).expect("read kind");
        let upper = read.sql.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT"));
        assert!(!upper.contains("INSERT INTO"));
        assert!(!upper.contains("UPDATE "));
        assert!(!upper.contains("DELETE FROM"));
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), 2);
        assert!(is_read(PMS_RD_INVENTORY_COMMAND));
        assert!(!is_read("pms_stmt_1"));
        assert!(read_statement("not_a_native_read").is_none());
    }

    #[test]
    fn split_mode_blocks_foreign_reads_and_legacy_keeps_exact_sql() {
        let inventory = [
            PMS_RD_COMMAND_INVENTORY_LEDGER,
        ];
        let finance = [
            PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH,
            PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY,
            PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_CURSOR,
            PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY_CURSOR,
            PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_READ,
        ];
        for kind in inventory {
            assert_eq!(foreign_owner(kind), Some(PmsForeignOwner::Inventory));
            let legacy = read_statement_for_mode(kind, PmsReadMode::LegacyShared)
                .expect("legacy inventory ledger read");
            assert!(legacy.sql.contains("inventory_ledger"), "{kind}");
            assert!(read_statement_for_mode(kind, PmsReadMode::Split).is_none(), "{kind}");
        }
        for kind in finance {
            assert_eq!(foreign_owner(kind), Some(PmsForeignOwner::Finance));
            let legacy = read_statement_for_mode(kind, PmsReadMode::LegacyShared)
                .expect("legacy guest account balance read");
            assert!(legacy.sql.contains("finance_journals"), "{kind}");
            assert!(legacy.sql.contains("finance_journal_lines"), "{kind}");
            assert!(read_statement_for_mode(kind, PmsReadMode::Split).is_none(), "{kind}");
        }
        for (kind, table, owner) in [
            (
                PMS_RD_COMMAND_FX_RATE,
                "company_fx_rates",
                PmsForeignOwner::Finance,
            ),
            (
                PMS_RD_COMMAND_MARKETING_CAMPAIGN,
                "marketing_campaigns",
                PmsForeignOwner::Marketing,
            ),
            (
                PMS_RD_COMMAND_MONEY_SNAPSHOT,
                "money_transaction_snapshots",
                PmsForeignOwner::Finance,
            ),
        ] {
            assert_eq!(foreign_owner(kind), Some(owner), "{kind}");
            let legacy = read_statement_for_mode(kind, PmsReadMode::LegacyShared)
                .expect("legacy foreign read");
            assert!(legacy.sql.contains(table), "{kind}");
            assert!(read_statement_for_mode(kind, PmsReadMode::Split).is_none(), "{kind}");
        }
        for kind in [
            PMS_RD_INVENTORY_COMMAND,
            PMS_RD_SECTION_RELATED_RECORDS,
            PMS_RD_BOOKING_CHANGE,
        ] {
            assert_eq!(foreign_owner(kind), None, "{kind}");
            assert!(read_statement_for_mode(kind, PmsReadMode::Split).is_some(), "{kind}");
            assert!(read_statement_for_mode(kind, PmsReadMode::LegacyShared).is_some(), "{kind}");
        }
        assert!(read_statement_for_mode("pms_rd_unknown", PmsReadMode::Split).is_none());
        assert!(read_statement_for_mode("pms_rd_unknown", PmsReadMode::LegacyShared).is_none());
    }

    #[test]
    fn read_sql_matches_retired_typescript_literal() {
        let read = read_statement(PMS_RD_INVENTORY_COMMAND).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT id,kind,data_json,version,updated_at FROM pms_records \
WHERE property_id=? AND kind IN ('room_type','room','rate','block','item','credit') \
UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records \
WHERE property_id=? AND kind='stay' AND data_json::jsonb->>'state' IN ('reserved','in_house') \
ORDER BY id"
        );
    }

    #[test]
    fn booking_change_reads_are_fixed_ledger_free_selects() {
        let change = read_statement(PMS_RD_BOOKING_CHANGE).expect("booking change read");
        let pending = read_statement(PMS_RD_BOOKING_CHANGE_PENDING).expect("pending change read");
        let payment = read_statement(PMS_RD_BOOKING_PAYMENT).expect("booking payment read");
        assert_eq!(
            change.sql,
            "SELECT request_hash,state FROM pms_booking_changes WHERE id=? AND reservation_id=?"
        );
        assert_eq!(
            pending.sql,
            "SELECT id FROM pms_booking_changes WHERE reservation_id=? AND state='payment_pending' AND expires_at>? LIMIT 1"
        );
        assert_eq!(
            payment.sql,
            "SELECT id FROM pms_booking_payments WHERE proposal_id=?"
        );
        for read in [change, pending, payment] {
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            assert!(is_read(read.kind));
        }
        assert_eq!(change.bind_count, 2);
        assert_eq!(pending.bind_count, 2);
        assert_eq!(payment.bind_count, 1);
    }

    #[test]
    fn posting_journal_reads_are_fixed_ledger_free_selects() {
        let charge = read_statement(PMS_RD_POSTING_CHARGE).expect("posting charge read");
        let by_record = read_statement(PMS_RD_POSTING_BY_RECORD).expect("posting by record read");
        assert_eq!(
            charge.sql,
            "SELECT journal_id FROM pms_postings WHERE property_id=? AND record_id IN (SELECT id FROM pms_records WHERE property_id=? AND kind='entry' AND data_json::jsonb->>'guestAccountId'=?) AND source_key LIKE '%:charge' ORDER BY business_date,source_key LIMIT 1"
        );
        assert_eq!(
            by_record.sql,
            "SELECT journal_id FROM pms_postings WHERE property_id=? AND record_id=? ORDER BY source_key LIMIT 1"
        );
        for read in [charge, by_record] {
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            assert!(is_read(read.kind));
        }
        assert_eq!(charge.bind_count, 3);
        assert_eq!(by_record.bind_count, 2);
    }

    #[test]
    fn charge_correction_pending_reads_are_fixed_ledger_free_selects() {
        let pending = read_statement(PMS_RD_CHARGE_CORRECTION_PENDING)
            .expect("pending charge-correction read");
        let count = read_statement(PMS_RD_CHARGE_CORRECTION_PENDING_COUNT)
            .expect("pending charge-correction count read");
        assert_eq!(
            pending.sql,
            "SELECT 1 FROM pms_charge_corrections WHERE entry_id=? AND status='pending'"
        );
        assert_eq!(
            count.sql,
            "SELECT count(*) n FROM pms_charge_corrections WHERE company_id=? AND property_id=? AND status='pending'"
        );
        for read in [pending, count] {
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            assert!(is_read(read.kind));
        }
        assert_eq!(pending.bind_count, 1);
        assert_eq!(count.bind_count, 2);
    }

    #[test]
    fn guest_command_record_read_is_fixed_ledger_free_select() {
        let read = read_statement(PMS_RD_GUEST_COMMAND_RECORD).expect("guest command record read");
        assert_eq!(
            read.sql,
            "SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind='guest' AND id=?"
        );
        let upper = read.sql.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT"));
        assert!(!upper.contains("INSERT INTO"));
        assert!(!upper.contains("UPDATE "));
        assert!(!upper.contains("DELETE FROM"));
        assert!(!upper.contains("FOR UPDATE"));
        assert!(!upper.contains("FOR SHARE"));
        assert_eq!(read.sql.matches('?').count(), read.bind_count);
        assert_eq!(read.bind_count, 2);
        assert!(is_read(read.kind));
    }

    #[test]
    fn document_point_reads_are_fixed_ledger_free_selects() {
        let full = read_statement(PMS_RD_DOCUMENT_BY_ID).expect("document by id read");
        assert_eq!(full.sql, "SELECT * FROM pms_documents WHERE id=?");
        let snapshot = read_statement(PMS_RD_DOCUMENT_SNAPSHOT).expect("document snapshot read");
        assert_eq!(
            snapshot.sql,
            "SELECT property_id,snapshot_json FROM pms_documents WHERE id=?"
        );
        for read in [full, snapshot] {
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            assert_eq!(read.bind_count, 1);
            assert!(is_read(read.kind));
        }
    }

    #[test]
    fn property_config_read_is_fixed_ledger_free_select() {
        let read = read_statement(PMS_RD_PROPERTY_CONFIG).expect("property config read");
        assert_eq!(
            read.sql,
            "SELECT config_json FROM pms_properties WHERE id=? AND company_id=?"
        );
        let upper = read.sql.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT"));
        assert!(!upper.contains("INSERT INTO"));
        assert!(!upper.contains("UPDATE "));
        assert!(!upper.contains("DELETE FROM"));
        assert!(!upper.contains("FOR UPDATE"));
        assert!(!upper.contains("FOR SHARE"));
        assert!(!upper.contains("LOCK TABLE"));
        assert_eq!(read.sql.matches('?').count(), read.bind_count);
        assert_eq!(read.bind_count, 2);
        assert!(is_read(read.kind));
    }

    #[test]
    fn day_control_count_reads_match_retired_typescript_literals() {
        let transfers =
            read_statement(PMS_RD_PENDING_HOTEL_TRANSFERS).expect("pending transfers read");
        assert_eq!(
            transfers.sql,
            "SELECT count(*) n FROM pms_transfer_requests WHERE company_id=? AND property_id=? AND business_date=? AND state='pending'"
        );
        let receipts =
            read_statement(PMS_RD_UNPOSTED_BOOKING_RECEIPTS).expect("unposted receipts read");
        assert_eq!(
            receipts.sql,
            "SELECT count(*) n FROM pms_booking_payments\n    WHERE property_id=? AND company_id=? AND paid_at IS NOT NULL AND status IN ('payment_pending','expired')\n    AND to_char(to_timestamp(paid_at/1000.0) AT TIME ZONE ?,'YYYY-MM-DD')<=?"
        );
        for read in [transfers, receipts] {
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            assert!(is_read(read.kind));
        }
        assert_eq!(transfers.bind_count, 3);
        assert_eq!(receipts.bind_count, 4);
        assert!(!is_read("pms_rd_refund"));
    }

    #[test]
    fn unposted_counter_receipts_read_matches_retired_typescript_literal() {
        let read = read_statement(PMS_RD_UNPOSTED_COUNTER_RECEIPTS)
            .expect("unposted counter receipts read");
        assert_eq!(
            read.sql,
            "SELECT count(*) n FROM pms_stripe_payments\n    WHERE property_id=? AND company_id=? AND received_at IS NOT NULL AND state IN ('requested','pending','cancelled')\n    AND to_char(to_timestamp(received_at/1000.0) AT TIME ZONE ?,'YYYY-MM-DD')<=?"
        );
        let upper = read.sql.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT"));
        assert!(!upper.contains("INSERT INTO"));
        assert!(!upper.contains("UPDATE "));
        assert!(!upper.contains("DELETE FROM"));
        assert!(!upper.contains("FOR UPDATE"));
        assert!(!upper.contains("FOR SHARE"));
        assert!(!upper.contains("LOCK TABLE"));
        assert!(!upper.contains("REFUND"));
        assert_eq!(read.sql.matches('?').count(), read.bind_count);
        assert_eq!(read.bind_count, 4);
        assert!(is_read(read.kind));
    }

    #[test]
    fn hospitality_setup_properties_read_matches_retired_typescript_literal() {
        let read = read_statement(PMS_RD_HOSPITALITY_SETUP_PROPERTIES)
            .expect("hospitality setup properties read");
        assert_eq!(
            read.sql,
            "SELECT id,name,state,business_date FROM pms_properties WHERE company_id=? AND branch_id=? ORDER BY name"
        );
        let upper = read.sql.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT"));
        assert!(!upper.contains("INSERT INTO"));
        assert!(!upper.contains("UPDATE "));
        assert!(!upper.contains("DELETE FROM"));
        assert!(!upper.contains("FOR UPDATE"));
        assert!(!upper.contains("FOR SHARE"));
        assert!(!upper.contains("LOCK TABLE"));
        assert!(!upper.contains("REFUND"));
        assert_eq!(read.sql.matches('?').count(), read.bind_count);
        assert_eq!(read.bind_count, 2);
        assert!(is_read(read.kind));
    }

    #[test]
    fn attachment_read_source_images_are_fixed_ledger_free_selects() {
        let property =
            read_statement(PMS_RD_ATTACHMENT_PROPERTY_IMAGE).expect("property image read");
        let record = read_statement(PMS_RD_ATTACHMENT_RECORD_IMAGE).expect("record image read");
        assert_eq!(
            property.sql,
            "SELECT to_jsonb(p)::text image FROM pms_properties p WHERE p.id=? AND p.company_id=?"
        );
        assert_eq!(
            record.sql,
            "SELECT jsonb_build_object('property',to_jsonb(p),'record',to_jsonb(r))::text image FROM pms_records r JOIN pms_properties p ON p.id=r.property_id WHERE r.id=? AND p.company_id=?"
        );
        for read in [property, record] {
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(!upper.contains("REFUND"));
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            assert_eq!(read.bind_count, 2);
            assert!(is_read(read.kind));
        }
    }

    #[test]
    fn document_related_postings_read_matches_retired_typescript_literal() {
        let read = read_statement(PMS_RD_DOCUMENT_RELATED_POSTINGS).expect("related postings read");
        assert_eq!(
            read.sql,
            "SELECT DISTINCT pp.journal_id FROM pms_postings pp JOIN pms_records r ON r.id=pp.record_id AND r.property_id=pp.property_id\n    WHERE pp.property_id=? AND r.kind='entry' AND r.data_json::jsonb->>'guestAccountId'=(SELECT guest_account_id FROM pms_documents WHERE id=?)"
        );
        let upper = read.sql.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT"));
        assert!(!upper.contains("INSERT INTO"));
        assert!(!upper.contains("UPDATE "));
        assert!(!upper.contains("DELETE FROM"));
        assert!(!upper.contains("FOR UPDATE"));
        assert!(!upper.contains("FOR SHARE"));
        assert!(!upper.contains("LOCK TABLE"));
        assert!(!upper.contains("REFUND"));
        assert_eq!(read.sql.matches('?').count(), read.bind_count);
        assert_eq!(read.bind_count, 2);
        assert!(is_read(read.kind));
    }

    #[test]
    fn pos_guest_account_reads_match_retired_typescript_literals() {
        let hotels = read_statement(PMS_RD_POS_GUEST_HOTELS).expect("pos guest hotels read");
        assert_eq!(
            hotels.sql,
            "SELECT id,name,branch_id FROM pms_properties WHERE company_id=? AND (?::text IS NULL OR branch_id=?) ORDER BY name,id LIMIT 100"
        );
        assert_eq!(hotels.bind_count, 3);

        let choices = read_statement(PMS_RD_POS_GUEST_CHOICES).expect("pos guest choices read");
        assert_eq!(
            choices.sql,
            "SELECT p.id property_id,p.version property_version,s.id stay_id,\n        r.data_json::jsonb->>'number' room_number,g.data_json::jsonb->>'name' guest_name\n        FROM pms_properties p JOIN pms_records s ON s.property_id=p.id AND s.kind='stay'\n        JOIN pms_records a ON a.id=s.data_json::jsonb->>'guestAccountId' AND a.property_id=p.id AND a.kind='guest_account'\n        JOIN pms_records r ON r.id=s.data_json::jsonb->>'roomId' AND r.property_id=p.id AND r.kind='room'\n        JOIN pms_records g ON g.id=s.data_json::jsonb->>'guestId' AND g.property_id=p.id AND g.kind='guest'\n        WHERE p.company_id=? AND p.branch_id=? AND p.id=? AND p.state='open' AND p.config_json::jsonb->>'currency'=?\n        AND s.data_json::jsonb->>'state'='in_house' AND a.data_json::jsonb->>'state'='open'\n        AND COALESCE(a.data_json::jsonb->>'invoiceId','')='' ORDER BY r.data_json::jsonb->>'number',s.id LIMIT 100"
        );
        assert_eq!(choices.bind_count, 4);

        for read in [hotels, choices] {
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(!upper.contains("REFUND"));
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            assert!(is_read(read.kind));
        }
        // The hotel day assert stays in the caller's TypeScript unit.
        assert!(!READS.iter().any(|read| read.sql.contains("FOR SHARE")));
    }

    #[test]
    fn pos_stripe_fact_reads_match_retired_typescript_literals() {
        let stripe = read_statement(PMS_RD_POS_STRIPE_PAYMENT).expect("pos stripe payment read");
        assert_eq!(
            stripe.sql,
            "SELECT id FROM pms_stripe_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=?"
        );
        assert_eq!(stripe.bind_count, 4);

        let booking = read_statement(PMS_RD_POS_BOOKING_PAYMENT).expect("pos booking payment read");
        assert_eq!(
            booking.sql,
            "SELECT id FROM pms_booking_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=?"
        );
        assert_eq!(booking.bind_count, 4);

        let booking_status = read_statement(PMS_RD_POS_BOOKING_PAYMENT_ID_STATUS)
            .expect("pos booking payment id status read");
        assert_eq!(
            booking_status.sql,
            "SELECT id FROM pms_booking_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=? AND status IN ('confirmed','cancelled','refund_review')"
        );
        assert_eq!(booking_status.bind_count, 4);
        assert_eq!(booking_status.sql.matches('?').count(), 4);
        // The status tail names 'refund_review' literally; it is not a refund path.
        let booking_status_upper = booking_status.sql.to_ascii_uppercase();
        assert!(booking_status_upper.starts_with("SELECT"));
        assert!(!booking_status_upper.contains("INSERT INTO"));
        assert!(!booking_status_upper.contains("DELETE FROM"));
        assert!(!booking_status_upper.contains("FOR UPDATE"));
        assert!(!booking_status_upper.contains("FOR SHARE"));
        assert!(!booking_status_upper.contains("LOCK TABLE"));
        assert!(is_read(booking_status.kind));

        for read in [stripe, booking] {
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(!upper.contains("REFUND"));
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            assert!(is_read(read.kind));
        }
    }

    #[test]
    fn pos_stripe_succeeded_and_refund_request_reads_match_retired_literals() {
        let succeeded = read_statement(PMS_RD_POS_STRIPE_PAYMENT_ID_SUCCEEDED)
            .expect("pos stripe payment id succeeded read");
        assert_eq!(
            succeeded.sql,
            "SELECT id FROM pms_stripe_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=? AND state='succeeded'"
        );
        assert_eq!(succeeded.bind_count, 4);

        let refund_succeeded = read_statement(PMS_RD_POS_STRIPE_PAYMENT_REFUND_ID_SUCCEEDED)
            .expect("pos stripe payment refund id succeeded read");
        assert_eq!(
            refund_succeeded.sql,
            "SELECT id FROM pms_stripe_payments WHERE refund_id=? AND company_id=? AND account_id=? AND livemode=? AND state='succeeded'"
        );
        assert_eq!(refund_succeeded.bind_count, 4);

        let refund_request = read_statement(PMS_RD_POS_BOOKING_REFUND_REQUEST)
            .expect("pos booking refund request read");
        assert_eq!(
            refund_request.sql,
            "SELECT r.id FROM pms_booking_refund_requests r JOIN pms_booking_payments p ON p.id=r.payment_id WHERE r.provider_id=? AND p.company_id=? AND p.account_id=? AND p.livemode=?"
        );
        assert_eq!(refund_request.bind_count, 4);

        for read in [succeeded, refund_succeeded, refund_request] {
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            assert!(is_read(read.kind));
        }
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn pos_property_config_reads_match_retired_r33_literals() {
        let booking = read_statement(PMS_RD_POS_PROPERTY_CONFIG_BOOKING)
            .expect("pos property config booking read");
        assert_eq!(
            booking.sql,
            "SELECT p.config_json FROM pms_properties p JOIN pms_booking_payments b ON b.property_id=p.id WHERE b.company_id=? ORDER BY b.created_at LIMIT 1"
        );
        assert_eq!(booking.bind_count, 1);

        let stripe = read_statement(PMS_RD_POS_PROPERTY_CONFIG_STRIPE)
            .expect("pos property config stripe read");
        assert_eq!(
            stripe.sql,
            "SELECT p.config_json FROM pms_properties p JOIN pms_stripe_payments m ON m.property_id=p.id WHERE m.company_id=? ORDER BY m.created_at LIMIT 1"
        );
        assert_eq!(stripe.bind_count, 1);

        for read in [booking, stripe] {
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            assert!(is_read(read.kind));
        }
        assert!(!is_read("pms_rd_pos_property_config_booking_v2"));
        assert!(!is_read("pms_rd_pos_property_config_stripe_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn stripe_plain_point_reads_match_retired_typescript_literals() {
        let by_id = read_statement(PMS_RD_STRIPE_PAYMENT_BY_ID).expect("stripe payment by id read");
        assert_eq!(by_id.sql, "SELECT * FROM pms_stripe_payments WHERE id=?");
        assert_eq!(by_id.bind_count, 1);

        let by_company = read_statement(PMS_RD_STRIPE_PAYMENT_BY_ID_COMPANY)
            .expect("stripe payment by id/company read");
        assert_eq!(
            by_company.sql,
            "SELECT * FROM pms_stripe_payments WHERE id=? AND company_id=?"
        );
        assert_eq!(by_company.bind_count, 2);

        let property =
            read_statement(PMS_RD_STRIPE_PAYMENT_PROPERTY).expect("stripe payment property read");
        assert_eq!(
            property.sql,
            "SELECT property_id FROM pms_stripe_payments WHERE id=? AND company_id=?"
        );
        assert_eq!(property.bind_count, 2);

        for read in [by_id, by_company, property] {
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(!upper.contains("REFUND"));
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            assert!(is_read(read.kind));
        }
    }

    #[test]
    fn scoped_records_reads_match_retired_typescript_literals() {
        let cases = [
            (PMS_RD_STAY_COMMAND, 6usize),
            (PMS_RD_CASHIER_COMMAND, 5),
            (PMS_RD_POS_COMMAND, 3),
            (PMS_RD_NIGHT_COMMAND, 3),
        ];
        for (kind, binds) in cases {
            let read = read_statement(kind).expect("scoped records read kind");
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("WITH SCOPE AS ("));
            assert!(upper.ends_with(") SELECT * FROM SELECTED ORDER BY UPDATED_AT,ID"));
            assert!(upper.contains("FROM PMS_RECORDS R,SCOPE Q"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(!upper.contains("PG_ADVISORY"));
            assert_eq!(read.sql.matches('?').count(), binds);
            assert_eq!(read.bind_count, binds);
            assert!(is_read(kind));
        }
        assert!(!is_read("pms_rd_stay_command_v2"));
    }

    #[test]
    fn hotel_sources_and_housekeeping_reads_are_fixed_ledger_free_selects() {
        let hotel = read_statement(PMS_RD_HOTEL_SOURCES).expect("hotel sources read");
        assert_eq!(hotel.bind_count, 11);
        assert_eq!(hotel.sql.matches('?').count(), 11);
        assert_eq!(hotel.sql.split("SELECT ").count() - 1, 6);
        assert!(
            hotel
                .sql
                .starts_with("WITH RECURSIVE roots AS (\n SELECT r.id FROM pms_records r")
        );
        assert!(
            hotel
                .sql
                .contains("UNION ALL SELECT r.id FROM pms_records r JOIN roots e")
        );
        assert!(hotel.sql.contains("NOT EXISTS(SELECT 1 FROM pms_records b"));
        assert!(hotel.sql.contains("r.id IN (SELECT id FROM roots)"));
        assert!(hotel.sql.ends_with("ORDER BY kind,id LIMIT 31 OFFSET ?"));

        let housekeeping = read_statement(PMS_RD_HOUSEKEEPING_COMMAND).expect("housekeeping read");
        assert_eq!(housekeeping.bind_count, 4);
        assert_eq!(housekeeping.sql.matches('?').count(), 4);
        assert_eq!(housekeeping.sql.split("SELECT ").count() - 1, 2);
        assert!(
            housekeeping
                .sql
                .starts_with("WITH target AS (\n          SELECT CASE WHEN kind='task'")
        );
        assert!(housekeeping.sql.contains("JOIN target t ON"));
        assert!(
            housekeeping
                .sql
                .ends_with("WHERE r.property_id=? ORDER BY r.id")
        );

        for read in [hotel, housekeeping] {
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("WITH "));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(!upper.contains("PG_ADVISORY"));
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            assert!(is_read(read.kind));
        }
        assert!(!is_read("pms_rd_hotel_sources_v2"));
        assert!(!is_read("pms_rd_housekeeping_command_v2"));
    }

    #[test]
    fn section_related_records_read_matches_retired_typescript_literal() {
        let read =
            read_statement(PMS_RD_SECTION_RELATED_RECORDS).expect("section related records read");
        assert_eq!(read.kind, "pms_rd_section_related_records");
        assert_eq!(read.sql.len(), 4281);
        assert_eq!(read.sql.matches('?').count(), 29);
        assert_eq!(read.bind_count, 29);
        assert_eq!(read.sql.split("SELECT ").count() - 1, 45);
        assert!(read.sql.starts_with("WITH chosen AS (\n   SELECT id,kind,data_json::jsonb data FROM pms_records WHERE property_id=? AND id IN (SELECT jsonb_array_elements_text(?::jsonb))"));
        assert!(
            read.sql
                .ends_with(") SELECT * FROM selected_records ORDER BY updated_at,id")
        );
        assert!(read.sql.contains("JOIN LATERAL"));
        let upper = read.sql.to_ascii_uppercase();
        assert!(!upper.contains("INSERT INTO"));
        assert!(!upper.contains("DELETE FROM"));
        assert!(!upper.contains("FOR UPDATE"));
        assert!(!upper.contains("FOR SHARE"));
        assert!(!upper.contains("LOCK TABLE"));
        assert!(!upper.contains("PG_ADVISORY"));
        assert!(is_read(read.kind));
        assert!(!is_read("pms_rd_section_related_records_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn guest_booking_document_read_matches_retired_typescript_literal() {
        let read =
            read_statement(PMS_RD_GUEST_BOOKING_DOCUMENT).expect("guest booking document read");
        assert_eq!(read.kind, "pms_rd_guest_booking_document");
        assert_eq!(
            read.sql,
            "SELECT d.kind,d.snapshot_json,d.created_at FROM pms_documents d JOIN pms_records f ON f.id=d.guest_account_id AND f.property_id=d.property_id AND f.kind='guest_account'\nWHERE d.id=? AND d.property_id=? AND f.data_json::jsonb->>'reservationId'=? AND d.kind IN ('invoice','receipt','refund','credit_note')"
        );
        assert_eq!(read.sql.matches('?').count(), 3);
        assert_eq!(read.bind_count, 3);
        let upper = read.sql.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT"));
        assert!(!upper.contains("INSERT INTO"));
        assert!(!upper.contains("UPDATE "));
        assert!(!upper.contains("DELETE FROM"));
        assert!(!upper.contains("FOR UPDATE"));
        assert!(!upper.contains("FOR SHARE"));
        assert!(!upper.contains("LOCK TABLE"));
        assert!(!upper.contains("PG_ADVISORY"));
        assert!(is_read(read.kind));
        assert!(!is_read("pms_rd_guest_booking_document_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn hotel_metrics_read_matches_the_retained_owner_statement() {
        let read = read_statement(PMS_RD_HOTEL_METRICS).expect("hotel metrics read");
        assert_eq!(read.kind, "pms_rd_hotel_metrics");
        assert_eq!(read.bind_count, 5);
        assert_eq!(read.sql.matches('?').count(), 5);
        assert!(read.sql.starts_with("SELECT p.id,p.name,p.branch_id,p.business_date,p.state,p.config_json::jsonb->>'currency' currency,"));
        assert!(read.sql.ends_with("ORDER BY p.name,p.id"));
        assert!(read.sql.contains("'maintenance' AND b.data_json::jsonb->>'from'<=p.business_date AND b.data_json::jsonb->>'roomId'=r.id"));
        assert!(read.sql.contains("WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.id=?)"));
        let upper = read.sql.to_ascii_uppercase();
        assert!(!upper.contains("INSERT INTO"));
        assert!(!upper.contains("UPDATE "));
        assert!(!upper.contains("DELETE FROM"));
        assert!(!upper.contains("FOR UPDATE"));
        assert!(!upper.contains("FOR SHARE"));
        assert!(!upper.contains("LOCK TABLE"));
        assert!(!upper.contains("PG_ADVISORY"));
        assert!(is_read(read.kind));
        assert!(!is_read("pms_rd_hotel_metrics_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn booking_receipt_point_reads_match_retired_typescript_literals() {
        let by_attempt =
            read_statement(PMS_RD_BOOKING_RECEIPT_BY_ATTEMPT).expect("receipt by attempt read");
        assert_eq!(by_attempt.kind, "pms_rd_booking_receipt_by_attempt");
        assert_eq!(
            by_attempt.sql,
            "SELECT response_json FROM pms_booking_receipts WHERE reservation_id=? AND response_json::jsonb->>'attemptId'=? LIMIT 1"
        );
        assert_eq!(by_attempt.bind_count, 2);
        for read in [by_attempt] {
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(is_read(read.kind));
        }
        assert!(!is_read("pms_rd_booking_receipt_by_key"));
        assert!(!is_read("pms_rd_booking_receipt_by_key_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn booking_companion_reads_match_retired_typescript_literals() {
        let documents = read_statement(PMS_RD_BOOKING_DOCUMENTS).expect("booking documents read");
        let pending =
            read_statement(PMS_RD_CHANGE_PAYMENT_PENDING).expect("change payment pending read");
        assert_eq!(documents.kind, "pms_rd_booking_documents");
        assert_eq!(
            documents.sql,
            "SELECT id,kind,created_at FROM pms_documents WHERE property_id=? AND guest_account_id IN (SELECT id FROM pms_records WHERE property_id=? AND kind='guest_account' AND data_json::jsonb->>'reservationId'=?) ORDER BY created_at DESC LIMIT 100"
        );
        assert_eq!(documents.bind_count, 3);
        assert_eq!(pending.kind, "pms_rd_change_payment_pending");
        assert_eq!(
            pending.sql,
            "SELECT id,expires_at FROM pms_booking_payments WHERE reservation_id=? AND purpose='change' AND status='payment_pending' ORDER BY created_at DESC LIMIT 1"
        );
        assert_eq!(pending.bind_count, 1);
        for read in [documents, pending] {
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(is_read(read.kind));
        }
        assert!(!is_read("pms_rd_booking_documents_v2"));
        assert!(!is_read("pms_rd_change_payment_pending_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn refund_allocation_reads_match_retired_typescript_literals() {
        let allocations =
            read_statement(PMS_RD_BOOKING_ALLOCATIONS).expect("booking allocations read");
        let refund = read_statement(PMS_RD_REFUND_REQUEST_ALLOCATIONS)
            .expect("refund request allocations read");
        assert_eq!(allocations.kind, "pms_rd_booking_allocations");
        assert_eq!(
            allocations.sql,
            "SELECT stay_id,guest_account_id,entry_id,amount_minor FROM pms_booking_allocations WHERE payment_id=? ORDER BY stay_id"
        );
        assert_eq!(allocations.bind_count, 1);
        assert_eq!(refund.kind, "pms_rd_refund_request_allocations");
        assert_eq!(
            refund.sql,
            "SELECT amount_minor,allocations_json FROM pms_booking_refund_requests WHERE payment_id=?"
        );
        assert_eq!(refund.bind_count, 1);
        for read in [allocations, refund] {
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(is_read(read.kind));
        }
        assert!(!is_read("pms_rd_booking_allocations_v2"));
        assert!(!is_read("pms_rd_refund_request_allocations_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn transfer_and_guest_document_reads_match_retired_typescript_literals() {
        let transfers = read_statement(PMS_RD_TRANSFER_REQUESTS).expect("transfer requests read");
        let documents = read_statement(PMS_RD_GUEST_DOCUMENTS).expect("guest documents read");
        assert_eq!(transfers.kind, "pms_rd_transfer_requests");
        assert_eq!(
            transfers.sql,
            "SELECT * FROM pms_transfer_requests WHERE company_id=? AND property_id=? ORDER BY created_at DESC LIMIT 100"
        );
        assert_eq!(transfers.bind_count, 2);
        assert_eq!(documents.kind, "pms_rd_guest_documents");
        assert_eq!(
            documents.sql,
            "SELECT COALESCE(finance_id,id) id,snapshot_json FROM pms_documents WHERE property_id=? AND guest_account_id=? AND (kind='receipt' OR (kind='opening' AND finance_id IS NOT NULL)) ORDER BY created_at,id"
        );
        assert_eq!(documents.bind_count, 2);
        for read in [transfers, documents] {
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(is_read(read.kind));
        }
        assert!(!is_read("pms_rd_transfer_requests_v2"));
        assert!(!is_read("pms_rd_guest_documents_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn allocation_and_pending_job_reads_match_retired_typescript_literals() {
        let allocation =
            read_statement(PMS_RD_BOOKING_ALLOCATION_EXISTS).expect("allocation existence read");
        let jobs = read_statement(PMS_RD_PENDING_JOBS).expect("pending jobs read");
        assert_eq!(allocation.kind, "pms_rd_booking_allocation_exists");
        assert_eq!(
            allocation.sql,
            "SELECT id FROM pms_booking_allocations WHERE guest_account_id IN (?,?) LIMIT 1"
        );
        assert_eq!(allocation.bind_count, 2);
        assert_eq!(jobs.kind, "pms_rd_pending_jobs");
        assert_eq!(
            jobs.sql,
            "SELECT id,property_id,actor_json FROM pms_jobs WHERE state IN ('pending','running') AND (?::text IS NULL OR property_id=?) AND (?::text IS NULL OR id=?) ORDER BY updated_at LIMIT 4"
        );
        assert_eq!(jobs.bind_count, 4);
        for read in [allocation, jobs] {
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(is_read(read.kind));
        }
        assert!(!is_read("pms_rd_booking_allocation_exists_v2"));
        assert!(!is_read("pms_rd_pending_jobs_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn booking_property_and_records_variants_match_retired_typescript_literals() {
        let scope = read_statement(PMS_RD_BOOKING_PROPERTY_SCOPE).expect("property scope read");
        let branch = read_statement(PMS_RD_BOOKING_PROPERTY_SCOPE_BRANCH)
            .expect("branch property scope read");
        let records = read_statement(PMS_RD_BOOKING_RECORDS).expect("booking records read");
        let search =
            read_statement(PMS_RD_BOOKING_RECORDS_SEARCH).expect("booking records search read");
        let publication_ids =
            read_statement(PMS_RD_BOOKING_PUBLICATION_IDS).expect("booking publication ids read");
        assert_eq!(
            scope.sql,
            "SELECT id FROM pms_properties WHERE id=? AND company_id=?"
        );
        assert_eq!(scope.bind_count, 2);
        assert_eq!(
            branch.sql,
            "SELECT id FROM pms_properties WHERE id=? AND company_id=? AND branch_id=?"
        );
        assert_eq!(branch.bind_count, 3);
        assert_eq!(
            records.sql,
            "SELECT * FROM pms_records WHERE property_id=? ORDER BY id"
        );
        assert_eq!(records.bind_count, 1);
        assert_eq!(
            search.sql,
            "SELECT * FROM pms_records WHERE property_id=? AND (kind IN ('room_type','room','rate') OR (kind='block' AND data_json::jsonb->>'state'='active') OR (kind='stay' AND data_json::jsonb->>'state' IN ('reserved','in_house') AND data_json::jsonb->>'arrival' < ? AND data_json::jsonb->>'departure' > ?)) ORDER BY id"
        );
        assert_eq!(search.bind_count, 3);
        assert_eq!(
            publication_ids.sql,
            "SELECT jsonb_array_elements(config_json::jsonb->'booking'->'images')->>'publicationId' FROM pms_properties WHERE config_json::jsonb->'booking'->>'published'='true' UNION SELECT image->>'publicationId' FROM pms_properties CROSS JOIN LATERAL jsonb_array_elements(config_json::jsonb->'booking'->'roomContent') room CROSS JOIN LATERAL jsonb_array_elements(room->'images') image WHERE config_json::jsonb->'booking'->>'published'='true'"
        );
        assert_eq!(publication_ids.bind_count, 0);
        for read in [scope, branch, records, search, publication_ids] {
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(is_read(read.kind));
        }
        assert!(!is_read("pms_rd_booking_records_search_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn guest_account_and_correction_reads_match_retired_typescript_literals() {
        let sums = read_statement(PMS_RD_GUEST_ACCOUNT_SUMS).expect("guest account sums read");
        let pending = read_statement(PMS_RD_CHARGE_CORRECTIONS).expect("pending corrections read");
        let front =
            read_statement(PMS_RD_CHARGE_CORRECTIONS_FRONT).expect("front corrections read");
        assert_eq!(sums.kind, "pms_rd_guest_account_sums");
        assert_eq!(
            sums.sql,
            "SELECT COALESCE(SUM((data_json::jsonb->>'due')::bigint),0)::double precision due,\n      COALESCE(SUM((data_json::jsonb->>'advance')::bigint),0)::double precision advance,\n      COALESCE(SUM((data_json::jsonb->>'deposit')::bigint),0)::double precision deposit\n      FROM pms_records WHERE property_id=? AND kind='guest_account'"
        );
        assert_eq!(sums.bind_count, 1);
        assert_eq!(pending.kind, "pms_rd_charge_corrections");
        assert_eq!(
            pending.sql,
            "SELECT c.id,c.entry_id,c.guest_account_id,c.status,c.version,c.reason,c.requested_by,c.reviewed_by,c.review_reason,c.reversal_entry_id,c.created_at,\n        e.data_json::jsonb->>'kind' entry_kind,e.data_json::jsonb->>'description' entry_description,(e.data_json::jsonb->>'total')::bigint entry_total\n        FROM pms_charge_corrections c JOIN pms_records e ON e.id=c.entry_id AND e.property_id=c.property_id\n        WHERE c.company_id=? AND c.property_id=? AND c.status='pending' ORDER BY c.created_at DESC LIMIT 100"
        );
        assert_eq!(pending.bind_count, 2);
        assert_eq!(front.kind, "pms_rd_charge_corrections_front");
        assert_eq!(
            front.sql,
            "SELECT c.id,c.entry_id,c.guest_account_id,c.status,c.version,c.reason,c.requested_by,c.reviewed_by,c.review_reason,c.reversal_entry_id,c.created_at,\n        e.data_json::jsonb->>'kind' entry_kind,e.data_json::jsonb->>'description' entry_description,(e.data_json::jsonb->>'total')::bigint entry_total\n        FROM pms_charge_corrections c JOIN pms_records e ON e.id=c.entry_id AND e.property_id=c.property_id\n        WHERE c.company_id=? AND c.property_id=? AND c.requested_by=? ORDER BY c.created_at DESC LIMIT 100"
        );
        assert_eq!(front.bind_count, 3);
        for read in [sums, pending, front] {
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(is_read(read.kind));
        }
        assert!(!is_read("pms_rd_charge_corrections_front_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn two_column_point_reads_match_retired_r46_literals() {
        let token = read_statement(PMS_RD_BOOKING_TOKEN).expect("booking token read");
        let stripe = read_statement(PMS_RD_STRIPE_PAYMENT_KEY).expect("stripe payment key read");
        let property = read_statement(PMS_RD_PROPERTY_SCOPE).expect("property scope read");
        assert_eq!(token.kind, "pms_rd_booking_token");
        assert_eq!(
            token.sql,
            "SELECT property_id,reservation_id FROM pms_booking_tokens WHERE token_hash=? AND expires_at>?"
        );
        assert_eq!(token.bind_count, 2);
        assert_eq!(stripe.kind, "pms_rd_stripe_payment_key");
        assert_eq!(
            stripe.sql,
            "SELECT id,request_hash FROM pms_stripe_payments WHERE id=?"
        );
        assert_eq!(stripe.bind_count, 1);
        assert_eq!(property.kind, "pms_rd_property_scope");
        assert_eq!(
            property.sql,
            "SELECT company_id,branch_id FROM pms_properties WHERE id=?"
        );
        assert_eq!(property.bind_count, 1);
        for read in [token, stripe, property] {
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(is_read(read.kind));
        }
        assert!(!is_read("pms_rd_booking_token_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn failed_counter_refunds_read_matches_retired_typescript_literal() {
        let read =
            read_statement(PMS_RD_FAILED_COUNTER_REFUNDS).expect("failed counter refunds read");
        assert_eq!(read.kind, "pms_rd_failed_counter_refunds");
        assert_eq!(
            read.sql,
            "SELECT count(*) n FROM pms_stripe_payments\n    WHERE property_id=? AND company_id=? AND (refund_state='failed' OR (refund_state IN ('approved','processing','requires_action') AND last_error IS NOT NULL))\n    AND to_char(to_timestamp(COALESCE(received_at,created_at)/1000.0) AT TIME ZONE ?,'YYYY-MM-DD')<=?"
        );
        assert_eq!(read.bind_count, 4);
        assert_eq!(read.sql.matches('?').count(), 4);
        let upper = read.sql.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT"));
        assert!(!upper.contains("INSERT INTO"));
        assert!(!upper.contains("UPDATE "));
        assert!(!upper.contains("DELETE FROM"));
        assert!(!upper.contains("FOR UPDATE"));
        assert!(!upper.contains("FOR SHARE"));
        assert!(!upper.contains("LOCK TABLE"));
        assert!(is_read(read.kind));
        assert!(!is_read("pms_rd_failed_counter_refunds_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn reservation_property_and_rollout_probe_reads_match_retired_literals() {
        let reservation =
            read_statement(PMS_RD_RESERVATION_PROPERTY).expect("reservation property read");
        let rollout = read_statement(PMS_RD_ROLLOUT_SETUP_READY).expect("rollout readiness read");
        assert_eq!(reservation.kind, "pms_rd_reservation_property");
        assert_eq!(
            reservation.sql,
            "SELECT property_id FROM pms_records WHERE id=? AND kind='reservation'"
        );
        assert_eq!(reservation.bind_count, 1);
        assert_eq!(rollout.kind, "pms_rd_rollout_setup_ready");
        assert_eq!(
            rollout.sql,
            "SELECT 1 FROM pms_properties p WHERE p.company_id=? AND p.state='open'\n      AND p.config_json::jsonb->>'currency'='THB'\n      AND COALESCE(p.config_json::jsonb->>'approvedBy','')<>''\n      AND EXISTS(SELECT 1 FROM pms_records r WHERE r.property_id=p.id AND r.kind='room')\n      AND EXISTS(SELECT 1 FROM pms_records r WHERE r.property_id=p.id AND r.kind='rate') LIMIT 1"
        );
        assert_eq!(rollout.bind_count, 1);
        for read in [reservation, rollout] {
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(is_read(read.kind));
        }
        assert!(!is_read("pms_rd_rollout_setup_ready_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn attachment_owner_reads_match_retired_typescript_literals() {
        let fact =
            read_statement(PMS_RD_ATTACHMENT_OWNER_FACT).expect("attachment owner fact read");
        let property = read_statement(PMS_RD_ATTACHMENT_PROPERTY_OWNER)
            .expect("attachment property owner read");
        assert_eq!(fact.kind, "pms_rd_attachment_owner_fact");
        assert_eq!(
            fact.sql,
            "SELECT p.company_id,p.branch_id,NULL::text department_id,r.version,r.kind\n       FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n       WHERE r.id=? AND p.company_id=?"
        );
        assert_eq!(fact.bind_count, 2);
        assert_eq!(property.kind, "pms_rd_attachment_property_owner");
        assert_eq!(
            property.sql,
            "SELECT company_id,branch_id,NULL::text department_id,version FROM pms_properties WHERE id=? AND company_id=?"
        );
        assert_eq!(property.bind_count, 2);
        for read in [fact, property] {
            assert_eq!(read.sql.matches('?').count(), read.bind_count);
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(is_read(read.kind));
        }
        assert!(!is_read("pms_rd_attachment_owner_fact_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn attachment_version_step_writes_match_retired_typescript_renderings() {
        // Byte-for-byte renderings of the retired interpolated template
        // `UPDATE ${table} SET ${column}=${column}+1,updated_at=? WHERE id=?
        // AND ${column}=?${extra}` with column `version` for every closed
        // descriptor; binds stay [now, target_id, expected_version].
        let cases: [(&str, &str, &str); 7] = [
            (
                PMS_WR_ATTACHMENT_VERSION_STEP_ROOM_TYPE,
                "pms_wr_attachment_version_step_room_type",
                "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='room_type'",
            ),
            (
                PMS_WR_ATTACHMENT_VERSION_STEP_GUEST,
                "pms_wr_attachment_version_step_guest",
                "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='guest'",
            ),
            (
                PMS_WR_ATTACHMENT_VERSION_STEP_RESERVATION,
                "pms_wr_attachment_version_step_reservation",
                "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='reservation'",
            ),
            (
                PMS_WR_ATTACHMENT_VERSION_STEP_STAY,
                "pms_wr_attachment_version_step_stay",
                "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='stay'",
            ),
            (
                PMS_WR_ATTACHMENT_VERSION_STEP_TASK,
                "pms_wr_attachment_version_step_task",
                "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='task'",
            ),
            (
                PMS_WR_ATTACHMENT_VERSION_STEP_LOST,
                "pms_wr_attachment_version_step_lost",
                "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='lost'",
            ),
            (
                PMS_WR_ATTACHMENT_VERSION_STEP_PROPERTY,
                "pms_wr_attachment_version_step_property",
                "UPDATE pms_properties SET version=version+1,updated_at=? WHERE id=? AND version=?",
            ),
        ];
        assert_eq!(WRITES.len(), 7);
        for (kind, expected_kind, expected_sql) in cases {
            let statement = write_statement(kind).expect("attachment version-step write");
            assert_eq!(statement.kind, expected_kind);
            assert_eq!(statement.sql, expected_sql);
            assert_eq!(statement.bind_count, 3);
            assert_eq!(statement.sql.matches('?').count(), 3);
            assert!(statement.sql.starts_with("UPDATE "));
            assert!(is_write(statement.kind));
            assert!(!is_read(statement.kind));
            assert!(!is_guard(statement.kind));
            assert!(read_statement(statement.kind).is_none());
        }
        assert!(!is_write("pms_wr_attachment_version_step_room"));
        assert!(!is_write("pms_rd_attachment_owner_fact"));
        assert!(write_statement("pms_stmt_1").is_none());
    }

    #[test]
    fn dashboard_records_read_matches_retired_typescript_template() {
        let read = read_statement(PMS_RD_DASHBOARD_RECORDS).expect("dashboard records read");
        assert_eq!(read.kind, "pms_rd_dashboard_records");
        assert_eq!(read.bind_count, 4);
        assert_eq!(read.sql.matches('?').count(), 4);
        assert!(read.sql.starts_with("WITH selected_stays AS MATERIALIZED (\n SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind='stay' AND (data_json::jsonb->>'state' IN ('reserved','in_house') OR"));
        assert!(
            read.sql
                .contains("), scope AS (SELECT ?::text property_id), selected_records AS (")
        );
        assert!(
            read.sql
                .contains(" id IN (SELECT data_json::jsonb->>'guestId' FROM selected_stays)")
        );
        assert!(
            read.sql
                .ends_with(") SELECT * FROM selected_records ORDER BY updated_at,id")
        );
        let upper = read.sql.to_ascii_uppercase();
        assert!(!upper.contains("INSERT INTO"));
        assert!(!upper.contains("UPDATE "));
        assert!(!upper.contains("DELETE FROM"));
        assert!(!upper.contains("FOR UPDATE"));
        assert!(!upper.contains("FOR SHARE"));
        assert!(!upper.contains("LOCK TABLE"));
        assert!(is_read(read.kind));
        assert!(!is_read("pms_rd_dashboard_records_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn record_detail_and_choices_reads_return_full_records() {
        let detail = read_statement(PMS_RD_RECORD_DETAIL).expect("record detail read");
        let choices = read_statement(PMS_RD_PMS_CHOICES).expect("choices read");
        let block = read_statement(PMS_RD_PMS_CHOICES_BLOCK).expect("block choices read");
        assert_eq!(detail.kind, "pms_rd_record_detail");
        assert_eq!(detail.bind_count, 3);
        assert_eq!(detail.sql.matches('?').count(), 3);
        assert!(detail.sql.starts_with("WITH selected AS (\n      SELECT id,kind,data_json::jsonb data FROM pms_records WHERE property_id=? AND id=?"));
        assert!(detail.sql.contains("SELECT id FROM selected WHERE kind='guest_account' UNION SELECT data->>'guestAccountId' FROM selected"));
        assert_eq!(choices.kind, "pms_rd_pms_choices");
        assert_eq!(choices.bind_count, 7);
        assert_eq!(choices.sql.matches('?').count(), 7);
        assert!(choices.sql.starts_with(
            "WITH matched AS (\n  SELECT id FROM pms_records WHERE property_id=? AND kind=? \n"
        ));
        assert_eq!(block.kind, "pms_rd_pms_choices_block");
        assert_eq!(block.bind_count, 7);
        assert_eq!(block.sql.matches('?').count(), 7);
        assert!(block.sql.contains("AND data_json::jsonb->>'kind'='group' AND data_json::jsonb->>'state'='active' AND COALESCE(data_json::jsonb->>'bookingChangeId','')=''"));
        for read in [&choices, &block] {
            assert!(
                read.sql.contains("SELECT id,kind,version,updated_at,data_json"),
                "{}",
                read.kind
            );
            assert!(!read.sql.contains("jsonb_build_object"), "{}", read.kind);
        }
        for read in [detail, choices, block] {
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("WITH "));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(is_read(read.kind));
        }
        assert!(!is_read("pms_rd_pms_choices_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn operation_related_records_read_matches_retired_typescript_template() {
        let read = read_statement(PMS_RD_OPERATION_RELATED_RECORDS)
            .expect("operation related records read");
        assert_eq!(read.kind, "pms_rd_operation_related_records");
        assert_eq!(read.bind_count, 5);
        assert_eq!(read.sql.matches('?').count(), 5);
        assert!(read.sql.starts_with("WITH chosen AS (SELECT id,kind,data_json::jsonb data FROM pms_records WHERE property_id=? AND id IN (SELECT jsonb_array_elements_text(?::jsonb))),\n   reservations AS (SELECT id FROM chosen WHERE kind='reservation' UNION SELECT data->>'reservationId' FROM chosen),"));
        assert!(read.sql.contains("OR (kind='guest' AND id IN (SELECT data->>'guestId' FROM stays UNION SELECT data->>'guestId' FROM chosen))"));
        assert!(
            read.sql
                .ends_with("IN (SELECT id FROM guestAccounts))) ORDER BY updated_at,id")
        );
        let upper = read.sql.to_ascii_uppercase();
        assert!(!upper.contains("INSERT INTO"));
        assert!(!upper.contains("UPDATE "));
        assert!(!upper.contains("DELETE FROM"));
        assert!(!upper.contains("FOR UPDATE"));
        assert!(!upper.contains("FOR SHARE"));
        assert!(!upper.contains("LOCK TABLE"));
        assert!(is_read(read.kind));
        assert!(!is_read("pms_rd_operation_related_records_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn paged_list_reads_match_retired_typescript_templates() {
        let operations = read_statement(PMS_RD_OPERATIONS_PAGE).expect("operations page read");
        let section = read_statement(PMS_RD_SECTION_PAGE).expect("section page read");
        assert_eq!(operations.kind, "pms_rd_operations_page");
        assert_eq!(operations.bind_count, 16);
        assert_eq!(operations.sql.matches('?').count(), 16);
        assert!(operations.sql.starts_with("SELECT r.id FROM pms_records r\n   LEFT JOIN pms_records g ON g.id=r.data_json::jsonb->>'guestId'"));
        assert!(operations.sql.contains("(SELECT data_json::jsonb->>'number' FROM pms_records parent WHERE parent.property_id=r.property_id AND parent.id=r.data_json::jsonb->>'reservationId')"));
        assert!(operations.sql.ends_with("ORDER BY COALESCE(r.data_json::jsonb->>'arrival',r.updated_at::text),r.id LIMIT 51 OFFSET ?"));
        assert_eq!(section.kind, "pms_rd_section_page");
        assert_eq!(section.bind_count, 15);
        assert_eq!(section.sql.matches('?').count(), 15);
        assert!(
            section
                .sql
                .starts_with("SELECT id FROM pms_records WHERE property_id=? AND kind=?")
        );
        assert!(
            section
                .sql
                .ends_with("ELSE '' END,updated_at DESC,id LIMIT 51 OFFSET ?")
        );
        for read in [operations, section] {
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT INTO"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE FROM"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert!(!upper.contains("LOCK TABLE"));
            assert!(is_read(read.kind));
        }
        assert!(!is_read("pms_rd_operations_page_v2"));
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn next_read_family_statements_match_retired_literals() {
        let cases = [
            (PMS_RD_IMPORT_BALANCES, SQL_IMPORT_BALANCES, 2usize),
            (
                PMS_RD_BOOKING_PAYMENT_PROBE_PROPERTY_PENDING,
                SQL_BOOKING_PAYMENT_PROBE_PROPERTY_PENDING,
                1,
            ),
            (
                PMS_RD_BOOKING_PAYMENT_PROBE_RESERVATION_PENDING,
                SQL_BOOKING_PAYMENT_PROBE_RESERVATION_PENDING,
                1,
            ),
            (
                PMS_RD_BOOKING_PAYMENT_PROBE_RESERVATION_CONFIRMED,
                SQL_BOOKING_PAYMENT_PROBE_RESERVATION_CONFIRMED,
                1,
            ),
            (
                PMS_RD_RESERVATION_COMMAND_RECORDS,
                SQL_RESERVATION_COMMAND_RECORDS,
                8,
            ),
            (PMS_RD_REFUND_BY_ID, SQL_REFUND_BY_ID, 1),
            (PMS_RD_REFUND_PROPERTY, SQL_REFUND_PROPERTY, 3),
            (PMS_RD_REFUND_PAYMENT, SQL_REFUND_PAYMENT, 2),
            (PMS_RD_REFUND_PENDING, SQL_REFUND_PENDING, 2),
            (PMS_RD_BOOKING_PAYMENT_BY_ID, SQL_BOOKING_PAYMENT_BY_ID, 1),
            (PMS_RD_STRIPE_PENDING, SQL_STRIPE_PENDING, 2),
            (PMS_RD_STRIPE_REFUNDS, SQL_STRIPE_REFUNDS, 1),
            (PMS_RD_BOOKING_GUEST_EMAIL, SQL_BOOKING_GUEST_EMAIL, 2),
            (PMS_RD_REFUND_BRIEF, SQL_REFUND_BRIEF, 1),
            (PMS_RD_ROLLOUT_LIST, SQL_ROLLOUT_LIST, 1),
        ];
        for (kind, sql, binds) in cases {
            let read = read_statement(kind).expect("next-family read kind");
            assert_eq!(read.sql, sql, "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
            let upper = read.sql.to_ascii_uppercase();
            assert!(
                upper.starts_with("SELECT") || upper.starts_with('\n'),
                "{kind}"
            );
            assert!(!upper.contains("INSERT INTO"), "{kind}");
            assert!(
                !upper.contains("UPDATE ") || upper.contains("FOR UPDATE "),
                "{kind}"
            );
            assert!(!upper.contains("DELETE FROM"), "{kind}");
            assert!(!upper.contains("FOR UPDATE"), "{kind}");
            assert!(!upper.contains("FOR SHARE"), "{kind}");
            assert!(!upper.contains("LOCK TABLE"), "{kind}");
            assert!(is_read(kind), "{kind}");
        }
        assert_eq!(
            SQL_RESERVATION_COMMAND_RECORDS,
            "\n          SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind IN ('room_type','room','rate','block','item','credit')\n          UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind='stay' AND data_json::jsonb->>'state' IN ('reserved','in_house')\n          UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind='guest' AND id=?\n          UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind='reservation' AND ?<>'' AND data_json::jsonb->>'source'=? AND data_json::jsonb->>'externalRef'=?\n          ORDER BY id"
        );
        assert!(!is_read("pms_rd_import_balances_v2"));
    }

    #[test]
    fn rollout_version_guard_is_a_bounded_condition() {
        let guard = guard_statement(PMS_GUARD_ROLLOUT_VERSION).expect("rollout version guard");
        assert_eq!(
            guard.condition,
            "COALESCE((SELECT version FROM company_feature_rollouts WHERE company_id=? AND module_id=?),0)=?"
        );
        assert_eq!(guard.bind_count, 3);
        assert_eq!(guard.condition.matches('?').count(), 3);
        assert!(is_guard(PMS_GUARD_ROLLOUT_VERSION));
        assert!(!is_read(PMS_GUARD_ROLLOUT_VERSION));
        assert!(!is_guard("pms_guard_rollout_version_v2"));
        assert!(guard_statement("not_a_guard").is_none());
        let upper = guard.condition.to_ascii_uppercase();
        assert!(!upper.contains("INSERT INTO"));
        assert!(!upper.contains("UPDATE "));
        assert!(!upper.contains("DELETE FROM"));
        assert!(!upper.contains("FOR UPDATE"));
        assert!(!upper.contains("LOCK TABLE"));
    }
    #[test]
    fn next_read_family_is_fixed_and_ledger_free() {
        let cases: &[(&str, &str, usize)] = &[
            (PMS_RD_PROPERTY_LIST, SQL_PROPERTY_LIST, 1),
            (PMS_RD_PROPERTY_LIST_BRANCH, SQL_PROPERTY_LIST_BRANCH, 2),
            (PMS_RD_DOCUMENTS, SQL_DOCUMENTS, 3),
            (
                PMS_RD_RECEIPT_ALLOCATION_CREDITS,
                SQL_RECEIPT_ALLOCATION_CREDITS,
                2,
            ),
            (PMS_RD_BOOKING_EMAILS, SQL_BOOKING_EMAILS, 1),
            (
                PMS_RD_STRIPE_REFUNDS_PROPERTY,
                SQL_STRIPE_REFUNDS_PROPERTY,
                1,
            ),
            (
                PMS_RD_STRIPE_PAYMENTS_PROPERTY,
                SQL_STRIPE_PAYMENTS_PROPERTY,
                1,
            ),
            (PMS_RD_REFUND_DETAIL_RECEIPTS, SQL_REFUND_DETAIL_RECEIPTS, 2),
            (
                PMS_RD_BOOKING_PAYMENT_PENDING,
                SQL_BOOKING_PAYMENT_PENDING,
                2,
            ),
            (
                PMS_RD_BOOKING_PAYMENT_REFUNDS,
                SQL_BOOKING_PAYMENT_REFUNDS,
                0,
            ),
            (PMS_RD_BOOKING_RECORD_MATCH, SQL_BOOKING_RECORD_MATCH, 2),
            (
                PMS_RD_BOOKING_ALLOCATION_REFUND,
                SQL_BOOKING_ALLOCATION_REFUND,
                1,
            ),
            (
                PMS_RD_BOOKING_ALLOCATION_REFUND_ORDERED,
                SQL_BOOKING_ALLOCATION_REFUND_ORDERED,
                1,
            ),
            (PMS_RD_STRIPE_REFUND_QUEUE, SQL_STRIPE_REFUND_QUEUE, 0),
        ];
        for &(kind, sql, binds) in cases {
            let read = read_statement(kind).expect("next-family read kind");
            assert_eq!(read.sql, sql, "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
            let upper = read.sql.to_ascii_uppercase();
            assert!(
                upper.starts_with("SELECT") || upper.starts_with('\n'),
                "{kind}"
            );
            assert!(!upper.contains("INSERT INTO"), "{kind}");
            assert!(
                !upper.contains("UPDATE ") || upper.contains("FOR UPDATE "),
                "{kind}"
            );
            assert!(!upper.contains("DELETE FROM"), "{kind}");
            assert!(!upper.contains("FOR UPDATE"), "{kind}");
            assert!(!upper.contains("FOR SHARE"), "{kind}");
            assert!(!upper.contains("LOCK TABLE"), "{kind}");
            assert!(is_read(kind), "{kind}");
        }
        assert_eq!(
            SQL_BOOKING_ALLOCATION_REFUND_ORDERED,
            format!("{SQL_BOOKING_ALLOCATION_REFUND} ORDER BY a.created_at,a.id").as_str()
        );
        assert!(!is_read("pms_rd_documents_v2"));
    }

    #[test]
    fn lock_plan_is_fixed_and_ledger_free() {
        let cases: &[(&str, &str, usize)] = &[
            (
                PMS_LOCK_STRIPE_PAYMENT_BY_ID,
                SQL_LOCK_STRIPE_PAYMENT_BY_ID,
                1,
            ),
            (
                PMS_LOCK_STRIPE_PAYMENT_BY_COMPANY,
                SQL_LOCK_STRIPE_PAYMENT_BY_COMPANY,
                2,
            ),
            (
                PMS_LOCK_BOOKING_PAYMENT_BY_ID,
                SQL_LOCK_BOOKING_PAYMENT_BY_ID,
                1,
            ),
            (
                PMS_LOCK_BOOKING_PAYMENT_PROPERTY,
                SQL_LOCK_BOOKING_PAYMENT_PROPERTY,
                2,
            ),
            (
                PMS_LOCK_BOOKING_PAYMENT_STATUS,
                SQL_LOCK_BOOKING_PAYMENT_STATUS,
                1,
            ),
            (
                PMS_LOCK_BOOKING_REFUND_REQUEST,
                SQL_LOCK_BOOKING_REFUND_REQUEST,
                1,
            ),
            (PMS_LOCK_BOOKING_CHANGE, SQL_LOCK_BOOKING_CHANGE, 1),
            (PMS_LOCK_CHARGE_CORRECTION, SQL_LOCK_CHARGE_CORRECTION, 3),
            (PMS_LOCK_TRANSFER_REQUEST, SQL_LOCK_TRANSFER_REQUEST, 3),
            (PMS_LOCK_PROPERTY_ID, SQL_LOCK_PROPERTY_ID, 1),
            (PMS_LOCK_PROPERTY_POINT, SQL_LOCK_PROPERTY_POINT, 1),
            (PMS_LOCK_PROPERTY_COMMAND, SQL_LOCK_PROPERTY_COMMAND, 3),
            (PMS_LOCK_IMPORT_BATCH, SQL_LOCK_IMPORT_BATCH, 2),
            (PMS_LOCK_PROPERTY_KEY_SHARE, SQL_LOCK_PROPERTY_KEY_SHARE, 1),
            (PMS_LOCK_PROPERTY_DAY, SQL_LOCK_PROPERTY_DAY, 3),
            (
                PMS_LOCK_PROVIDER_ASSIGNMENT,
                SQL_LOCK_PROVIDER_ASSIGNMENT,
                8,
            ),
            (
                PMS_LOCK_SCHEDULED_FEATURE_SOURCES,
                SQL_LOCK_SCHEDULED_FEATURE_SOURCES,
                0,
            ),
            (
                PMS_LOCK_PACKAGE_OBLIGATION_SOURCES,
                SQL_LOCK_PACKAGE_OBLIGATION_SOURCES,
                0,
            ),
        ];
        for &(kind, sql, binds) in cases {
            let lock = lock_statement(kind).expect("owner lock kind");
            assert_eq!(lock.sql, sql, "{kind}");
            assert_eq!(lock.bind_count, binds, "{kind}");
            assert_eq!(lock.sql.matches('?').count(), binds, "{kind}");
            let upper = lock.sql.to_ascii_uppercase();
            assert!(!upper.contains("INSERT INTO"), "{kind}");
            assert!(!upper.contains("DELETE FROM"), "{kind}");
            assert!(
                !upper.contains("UPDATE ") || upper.contains("FOR UPDATE "),
                "{kind}"
            );
            assert!(is_lock(kind), "{kind}");
            assert!(!is_read(kind), "{kind}");
        }
        for (kind, sql) in [
            (
                PMS_LOCK_FEATURE_ROLLOUT,
                "SELECT module_id FROM company_feature_rollouts WHERE company_id=? AND module_id=? FOR SHARE",
            ),
            (
                PMS_LOCK_ATTACHMENT_READ_SOURCES,
                "LOCK TABLE pms_properties,pms_records IN SHARE ROW EXCLUSIVE MODE",
            ),
            (
                PMS_LOCK_CRM_HOTEL_SOURCES,
                "LOCK TABLE pms_properties,pms_records IN SHARE MODE",
            ),
            (
                PMS_LOCK_SOCIAL_SOURCES,
                "LOCK TABLE pms_records,pms_properties,pms_transfer_requests,pms_charge_corrections IN SHARE MODE",
            ),
            (
                PMS_LOCK_SOCIAL_ATTACHMENT_SOURCES,
                "LOCK TABLE pms_records,pms_properties,pms_transfer_requests,pms_charge_corrections IN SHARE ROW EXCLUSIVE MODE",
            ),
            (
                PMS_LOCK_FINANCE_RECORD_SOURCES,
                "LOCK TABLE pms_properties,pms_documents,pms_postings,pms_import_batches,pms_transfer_requests,pms_import_balances IN SHARE ROW EXCLUSIVE MODE",
            ),
            (
                PMS_LOCK_CRM_ATTACHMENT_SOURCES,
                "LOCK TABLE pms_records,pms_properties IN SHARE ROW EXCLUSIVE MODE",
            ),
        ] {
            let lock = lock_statement(kind).expect("contract lock kind");
            assert_eq!(lock.sql, sql, "{kind}");
            assert!(is_lock(kind), "{kind}");
            assert!(!lock.sql.contains("INSERT INTO"), "{kind}");
        }
        assert!(!is_lock("pms_lock_unknown"));
        assert!(!is_lock("pms_rd_documents"));
    }

    #[test]
    fn remaining_fixed_reads_match_retired_literals() {
        for (kind, sql, binds) in [
            (
                PMS_RD_PROPERTY_POINT,
                "SELECT * FROM pms_properties WHERE id=? AND company_id=?",
                2,
            ),
            (
                PMS_RD_BOOKING_PROPERTY_POINT,
                "SELECT * FROM pms_properties WHERE id=?",
                1,
            ),
            (
                PMS_RD_WRITE_CONTEXT,
                "SELECT set_config('erpx.pms_write','on',true)",
                0,
            ),
            (
                PMS_RD_ALL_RECORDS,
                "SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? ORDER BY updated_at,id",
                1,
            ),
            (
                PMS_RD_CONFIGURATION_RECORDS,
                "SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND (\n   kind IN ('room_type','room','rate') OR (kind='reservation' AND id IN (\n     SELECT reservation_id FROM pms_booking_emails WHERE property_id=? AND state!='sent' ORDER BY created_at DESC LIMIT 50\n   ))) ORDER BY updated_at,id",
                2,
            ),
            (
                PMS_RD_CALENDAR_RECORDS,
                "SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND (\n    kind IN ('room_type','room')\n    OR (kind='rate' AND data_json::jsonb->>'from'<=? AND data_json::jsonb->>'to'>=?)\n    OR (kind='stay' AND data_json::jsonb->>'state' IN ('reserved','in_house','checked_out')\n      AND data_json::jsonb->>'arrival'<? AND data_json::jsonb->>'departure'>?)\n    OR (kind='block' AND data_json::jsonb->>'state'='active' AND data_json::jsonb->>'from'<?\n      AND (data_json::jsonb->>'kind'='maintenance' OR data_json::jsonb->>'to'>?))\n    ) ORDER BY updated_at,id",
                7,
            ),
            (PMS_RD_FINANCE_LIABILITIES, SQL_FINANCE_LIABILITIES, 5),
            (PMS_RD_FINANCE_TRANSFERS, SQL_FINANCE_TRANSFERS, 5),
            (PMS_RD_HOTEL_MONEY, SQL_HOTEL_MONEY, 8),
            (PMS_RD_FAILED_BOOKING_REFUNDS, SQL_FAILED_BOOKING_REFUNDS, 4),
            (PMS_RD_CRM_ATTACHMENT_IMAGE, SQL_CRM_ATTACHMENT_IMAGE, 2),
            (
                PMS_RD_PACKAGE_OBLIGATION_FACTS,
                SQL_PACKAGE_OBLIGATION_FACTS,
                1,
            ),
            (PMS_RD_HANDOVER_SOURCE, SQL_HANDOVER_SOURCE, 3),
            (PMS_RD_METRIC_HISTORY_ACCESS, SQL_METRIC_HISTORY_ACCESS, 9),
        ] {
            let read = read_statement(kind).expect("owner fixed read");
            assert_eq!(read.sql, sql, "{kind}");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
            let upper = read.sql.to_ascii_uppercase();
            assert!(!upper.contains("INSERT INTO"), "{kind}");
            assert!(!upper.contains("DELETE FROM"), "{kind}");
            assert!(
                !upper.contains("UPDATE ") || upper.contains("FOR UPDATE "),
                "{kind}"
            );
            assert!(!upper.contains("FOR UPDATE"), "{kind}");
            assert!(!upper.contains("FOR SHARE"), "{kind}");
            assert!(!upper.contains("LOCK TABLE"), "{kind}");
            assert!(is_read(kind), "{kind}");
        }
    }

    #[test]
    fn next_fixed_read_family_matches_retired_typescript_hashes() {
        use sha2::{Digest, Sha256};
        for (kind, hash, binds) in [
            (
                PMS_RD_PUBLIC_BOOKING_HOTELS,
                "27a18bdc26552bb3e12e0530e230537c16f8460259fcc0a4246a224d27c9e73e",
                0,
            ),
            (
                PMS_RD_PUBLIC_BOOKING_HOTELS_ENFORCED,
                "96d4966b632588abd253683d5d588fe8f1f8905c8c916b478d5de3a6574adffc",
                0,
            ),
            (
                PMS_RD_REFUND_DETAIL_BOOKING,
                "121af8c4366a93f860a5c66ba371719159e831d4696db9860f6b1678f1c08df2",
                2,
            ),
            (
                PMS_RD_REFUND_DETAIL_COUNTER,
                "88ec3ca763853f3d8bbb21f49abf9a42d0df376787558aaecf72ce6f5637f63d",
                2,
            ),
            (
                PMS_RD_PMS_SOURCE,
                "0624ce703e85c057ec1487d7f084f69cb62e1f777219353ea12f40700e2c2bfb",
                6,
            ),
            (
                PMS_RD_PMS_SOURCE_ASSIGNMENT,
                "f973e10a7dd57506bcb8d133de539fdde3a67f78a638871c877aecccea0ceb37",
                7,
            ),
            (
                PMS_RD_PROPERTY_PURCHASE_REPLAY_RESERVATION,
                "0a48895768e21aa73477658732597fbb9af486243b290b02ac8d2ab15cfc4449",
                2,
            ),
            (
                PMS_RD_PROPERTY_PURCHASE_REPLAY_CHANGE,
                "8ee8e77dc13b1289dbd8f688e6445a442b842ad1cdd43a7e9ed35a2e9fa1eb6a",
                2,
            ),
            (
                PMS_RD_COMMAND_RECEIPT,
                "7fd7a3cfb5c80b2423873745a84487b3021f64f4651a879334a49b1135561c7d",
                4,
            ),
            (
                PMS_RD_SOCIAL_PURCHASE_SOURCES,
                "7ffac880c2797e08798aa0f7bd6fb656c3ae4ef6bcd2c01d7e161228bd60d505",
                2,
            ),
            (
                PMS_RD_SOCIAL_FINANCE_READ,
                "c11052d61273c1701a576a13828a62b885ea699778374e63ac6f48f764d869ec",
                2,
            ),
            (
                PMS_RD_ADDON_PACKAGE_FACTS_POS,
                "aa64a00b91a52958861c0ec7409b95325eea6b15b0c38cbf78f6f9d98168b6af",
                2,
            ),
            (
                PMS_RD_ADDON_PACKAGE_FACTS_LINEN,
                "3348079e93ac9f68a0398cd1cfe13038a3569a2ca4b12c866bc26e2d8ea035b4",
                2,
            ),
            (
                PMS_RD_EXECUTIVE_NIGHT_ROOM_REVENUE,
                "464b885d6bdaac124c86cd8323b2ae4f327e5273dc077321fb2bbeacb2a9e902",
                5,
            ),
        ] {
            let read = read_statement(kind).expect("next fixed owner read");
            assert_eq!(
                hex::encode(Sha256::digest(read.sql.as_bytes())),
                hash,
                "{kind}"
            );
            assert_eq!(read.bind_count, binds, "{kind}");
            let upper = read.sql.to_ascii_uppercase();
            assert!(!upper.contains("INSERT INTO"), "{kind}");
            assert!(!upper.contains("DELETE FROM"), "{kind}");
            assert!(!upper.contains("UPDATE "), "{kind}");
            assert!(!upper.contains("FOR UPDATE"), "{kind}");
            assert!(!upper.contains("FOR SHARE"), "{kind}");
            assert!(!upper.contains("LOCK TABLE"), "{kind}");
            assert!(is_read(kind), "{kind}");
        }
    }

    #[test]
    fn next_guard_family_matches_retired_typescript_hashes() {
        use sha2::{Digest, Sha256};
        for (kind, hash, binds) in [
            (
                PMS_GUARD_ATTACHMENT_RECORD_VERSION,
                "399682228057e221da2487b3fb7fc382cfd6ca705ee1c8a2654c184814dc223e",
                4,
            ),
            (
                PMS_GUARD_ATTACHMENT_PROPERTY_VERSION,
                "943393f295daa5d5277df52df80d1ab6c9e53c12df3adc94992869448cd92b2e",
                3,
            ),
            (
                PMS_GUARD_COLLABORATION_SOURCE,
                "577fab08b194dd89b1e11c5c03ba2f3993ecd976e0319195beec573d29febb5f",
                5,
            ),
        ] {
            let guard = guard_statement(kind).expect("next fixed owner guard");
            assert_eq!(
                hex::encode(Sha256::digest(guard.condition.as_bytes())),
                hash,
                "{kind}"
            );
            assert_eq!(guard.bind_count, binds, "{kind}");
            let upper = guard.condition.to_ascii_uppercase();
            assert!(!upper.contains("INSERT INTO"), "{kind}");
            assert!(!upper.contains("DELETE FROM"), "{kind}");
            assert!(!upper.contains("UPDATE "), "{kind}");
            assert!(!upper.contains("FOR UPDATE"), "{kind}");
            assert!(!upper.contains("FOR SHARE"), "{kind}");
            assert!(!upper.contains("LOCK TABLE"), "{kind}");
            assert!(is_guard(kind), "{kind}");
            assert!(!is_read(kind), "{kind}");
        }
    }

    #[test]
    fn exec_evidence_hotel_family_matches_retired_typescript_hashes() {
        use sha2::{Digest, Sha256};
        for (kind, hash, binds) in [
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH,
                "466e5a691506792360adbba5d13f91d640e4880b0123c60f316fdc3f368121c5",
                6,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_QUERY,
                "4bd0303fc824696b3031f81a1f7b544422342b50e577e4d2997681cd69ef974e",
                7,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURSOR,
                "7f1feee63158bd6554f6d0bbc2423127e6553d12294a33de61769c89cb939287",
                8,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_QUERY_CURSOR,
                "531e9347a614abd45003041e93f1487a878641986f070b567ff917327bfcaba7",
                9,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY,
                "21653a2730b54e3a896b5d4abefac7f94da317ca169a241fe23d004ec2bb87f2",
                7,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_QUERY,
                "3bbf1f16c005dc6d866714f491b6139c2923c978d771e98f76b5822853549c6e",
                8,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_CURSOR,
                "cf03ebc34f8c4362a52627cc02a4686436813076a150106341fe64c3f9a4c5c0",
                9,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_SEARCH_CURRENCY_QUERY_CURSOR,
                "e16475af263ce9997d606d6276e008ce117b8b75dd195240dd21b43d0fdb6524",
                10,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_READ,
                "28b38fa05df058421db14c5a032b6c122db3ee666db7ab6c409fb2753a134726",
                7,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_OCCUPANCY_READ_CURRENCY,
                "96601fa518dbe7fa3bdce28e92115f0d82f70a29c60d297dd1fd82c9fefd8e9a",
                8,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH,
                "781e8301ed2a01cee159881b87865eb25112a66a540c4703665f72a34987774d",
                5,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY,
                "69e84e230ef47ff039bfe7c7c5a0c32a2bedf46dbe54292b1a92bbee7c64dabe",
                6,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_CURSOR,
                "1e9fd6dc943a145df51f8e7d279995d6b049b213fa1871c7242f6544f8ec180d",
                7,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_SEARCH_QUERY_CURSOR,
                "102d4c4e04f504cf097644f362624f4470bb6cd6d340a58f8a6e4a856d316bc7",
                8,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_GUEST_ACCOUNT_BALANCE_READ,
                "d1d6fe03ae9f0ea3cc169cbd20be5121b942c5f9c00cf2cb055573a7a01d33fe",
                6,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH,
                "a324c028a4b47b10923e3a8ee3541db806df16489b726c7d0a792c4f64ac9248",
                6,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_QUERY,
                "769b24f5d0670cbdf52c5015891e0680be1ebbfff57f217f99551c0aabfa2980",
                7,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_CURSOR,
                "74eba7343abbb85bab1e0d36d102cc34af970e774582002d623e2a7ce6dfd4a1",
                8,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_SEARCH_QUERY_CURSOR,
                "de150d799f720439b2d863edea5a7d91859381708e3dd8ddb6aa2151d9d66617",
                9,
            ),
            (
                PMS_RD_EXEC_EVIDENCE_HOTEL_NIGHT_AUDIT_BLOCKERS_READ,
                "6a59405b74b3b11e621b7de9a05028e03898236c32089258554d1b4fb12d2a15",
                7,
            ),
        ] {
            let read = read_statement(kind).expect("exec evidence hotel read");
            assert_eq!(
                hex::encode(Sha256::digest(read.sql.as_bytes())),
                hash,
                "{kind}"
            );
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
            let upper = read.sql.to_ascii_uppercase();
            assert!(!upper.contains("INSERT INTO"), "{kind}");
            assert!(!upper.contains("DELETE FROM"), "{kind}");
            assert!(!upper.contains("UPDATE "), "{kind}");
            assert!(!upper.contains("FOR UPDATE"), "{kind}");
            assert!(!upper.contains("FOR SHARE"), "{kind}");
            assert!(!upper.contains("LOCK TABLE"), "{kind}");
            assert!(is_read(kind), "{kind}");
        }
        assert_eq!(READS.len(), 154);
    }

    #[test]
    fn feature_rollout_guard_is_the_fixed_unbuilt_condition() {
        use sha2::{Digest, Sha256};
        let guard = guard_statement(PMS_GUARD_FEATURE_ROLLOUT).expect("feature rollout guard");
        assert_eq!(
            guard.condition,
            "(EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE company_id=? AND module_id=? AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) OR FALSE)"
        );
        assert_eq!(
            hex::encode(Sha256::digest(guard.condition.as_bytes())),
            "a3a2af4724631a9bd9263a2d7142ce01e9490606714488feffd901078f1eb43b"
        );
        assert_eq!(guard.bind_count, 2);
        assert_eq!(guard.condition.matches('?').count(), 2);
        assert!(is_guard(PMS_GUARD_FEATURE_ROLLOUT));
        assert!(!is_read(PMS_GUARD_FEATURE_ROLLOUT));
        assert!(!is_guard("pms_guard_feature_rollout_v2"));
        let upper = guard.condition.to_ascii_uppercase();
        assert!(!upper.contains("INSERT INTO"));
        assert!(!upper.contains("UPDATE "));
        assert!(!upper.contains("DELETE FROM"));
        assert!(!upper.contains("FOR UPDATE"));
        assert!(!upper.contains("FOR SHARE"));
        assert!(!upper.contains("LOCK TABLE"));
    }

    #[test]
    fn scheduled_feature_contract_reconstructs_the_rust_port() {
        use crate::adapters::feature_availability::{
            active_rollout_predicate_with_artifact, scheduled_feature_with,
        };
        const ARTIFACT: &str =
            "release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        const ENG: &str = "(engineering-fixture)";
        for (artifact, production, engineering) in [
            (ARTIFACT, true, "FALSE"),
            (ARTIFACT, true, ENG),
            ("unbuilt", true, "FALSE"),
            ("unbuilt", true, ENG),
            (ARTIFACT, false, ENG),
        ] {
            let active = || active_rollout_predicate_with_artifact("f", artifact);
            for (company, module) in [
                ("c.id", "legal"),
                ("worker_company.id", "collaboration"),
                ("?", "operations"),
                ("company_id", "pms"),
                ("i.company_id", "agent"),
            ] {
                let port =
                    scheduled_feature_with(company, module, production, engineering, &active);
                let rendered = if !production {
                    "TRUE".to_owned()
                } else if engineering == "FALSE" {
                    if crate::adapters::feature_availability::is_release_module(module) {
                        render_scheduled_feature_exists(company, module, &active())
                    } else {
                        "FALSE".to_owned()
                    }
                } else {
                    let accepted =
                        if crate::adapters::feature_availability::is_release_module(module) {
                            render_scheduled_feature_exists(
                                "engineering_subject.company_id",
                                module,
                                &active(),
                            )
                        } else {
                            "FALSE".to_owned()
                        };
                    render_scheduled_feature_eng_wrap(company, &accepted, engineering)
                };
                assert_eq!(rendered, port, "{company} {module} {artifact} {production}");
            }
        }
        // The active CASE head is the same bytes the port renders for `f`.
        let legal = "LEGAL-FIXTURE";
        let prod = "PROD-FIXTURE";
        assert_eq!(
            render_scheduled_active_rollout("f", legal, prod),
            format!(
                "(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND {legal} ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND {prod})) END)"
            )
        );
        // Each bundled template carries its slots exactly as the TS
        // contract (`PMS_SCHEDULED_FEATURE_CONTRACT`) declares.
        assert_eq!(PMS_SCHEDULED_FEATURE_EXISTS.matches("{company}").count(), 1);
        assert_eq!(PMS_SCHEDULED_FEATURE_EXISTS.matches("{module}").count(), 1);
        assert_eq!(PMS_SCHEDULED_FEATURE_EXISTS.matches("{active}").count(), 1);
        assert_eq!(
            PMS_SCHEDULED_FEATURE_ENG_WRAP.matches("{accepted}").count(),
            1
        );
        assert_eq!(
            PMS_SCHEDULED_FEATURE_ENG_WRAP
                .matches("{engineering}")
                .count(),
            1
        );
        assert_eq!(
            PMS_SCHEDULED_FEATURE_ENG_WRAP.matches("{company}").count(),
            1
        );
        assert_eq!(PMS_SCHEDULED_ACTIVE_ROLLOUT.matches("{alias}").count(), 4);
        assert_eq!(PMS_SCHEDULED_ACTIVE_ROLLOUT.matches("{legal}").count(), 1);
        assert_eq!(PMS_SCHEDULED_ACTIVE_ROLLOUT.matches("{prod}").count(), 1);
    }
}
