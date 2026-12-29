//! Owner-owned caller-unit read plans for Procurement. Generated from the
//! retired TypeScript owner-local SELECT literals with the exact positional
//! payloads; the axum `command-plan` route resolves the kind here and returns
//! the statement for the caller to prepare and run on its own already-open
//! unit.
//!
//! Reads carry no receipt/audit/outbox ledger: the caller executes them on the
//! same unit as the surrounding command, so they observe uncommitted effects.
//! No SQL is ever accepted from the wire and no TypeScript SQL remains for
//! these kinds.

/// A planned owner read. `kind` is the allow-listed discriminator, `sql` the
/// exact statement the retired owner literal bound, `bind_count` the positional
/// argument count and `scope` the routing scope.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeReadStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub scope: &'static str,
}

/// Native successor of the TypeScript `finance-entrypoint-queries` invoice
/// match read. The owner plans this literal; the caller executes it on its open
/// unit with the same `[invoiceId, companyId]` binds.
pub const RD_INVOICE_MATCH_FOR_FINANCE: &str = "procurement_rd_invoice_match_finance";
const SQL_INVOICE_MATCH_FOR_FINANCE: &str =
    "SELECT id,reference FROM procurement_bill_matches WHERE invoice_id=? AND company_id=?";
const READ_INVOICE_MATCH_FOR_FINANCE: NativeReadStatement = NativeReadStatement {
    kind: RD_INVOICE_MATCH_FOR_FINANCE,
    sql: SQL_INVOICE_MATCH_FOR_FINANCE,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `people-app-entrypoint-facts` quotation
/// read. Same owner literal and `[requestId, companyId]` binds.
pub const RD_REQUEST_QUOTATION: &str = "procurement_rd_request_quotation";
const SQL_REQUEST_QUOTATION: &str =
    "SELECT id FROM procurement_rfqs WHERE request_id=? AND company_id=? AND status<>'cancelled'";
const READ_REQUEST_QUOTATION: NativeReadStatement = NativeReadStatement {
    kind: RD_REQUEST_QUOTATION,
    sql: SQL_REQUEST_QUOTATION,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `attachments-operational-facts` bill
/// match read. Same owner literal and `[targetId, companyId]` binds.
pub const RD_OPERATIONAL_ATTACHMENT_BILL_MATCH: &str =
    "procurement_rd_operational_attachment_bill_match";
const SQL_OPERATIONAL_ATTACHMENT_BILL_MATCH: &str =
    "SELECT company_id,branch_id,department_id,version FROM procurement_bill_matches WHERE id=? AND company_id=?";
const READ_OPERATIONAL_ATTACHMENT_BILL_MATCH: NativeReadStatement = NativeReadStatement {
    kind: RD_OPERATIONAL_ATTACHMENT_BILL_MATCH,
    sql: SQL_OPERATIONAL_ATTACHMENT_BILL_MATCH,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `document-posting-preview-facts`
/// matched-invoice read. Same owner literal and `[invoiceId, companyId]` binds.
pub const RD_DOCUMENT_POSTING_MATCHED_BILL: &str = "procurement_rd_document_posting_matched_bill";
const SQL_DOCUMENT_POSTING_MATCHED_BILL: &str =
    "SELECT * FROM procurement_bill_matches WHERE invoice_id=? AND company_id=? AND status='invoiced'";
const READ_DOCUMENT_POSTING_MATCHED_BILL: NativeReadStatement = NativeReadStatement {
    kind: RD_DOCUMENT_POSTING_MATCHED_BILL,
    sql: SQL_DOCUMENT_POSTING_MATCHED_BILL,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `supplier-bills` `billReceipts` read.
/// The owner plans this literal; the caller executes it on its open unit with
/// the same `[matchId]` bind. It reads back receipts written by the mounted
/// command-plan statements `procurement_stmt_5`/`procurement_stmt_9`.
pub const RD_BILL_MATCH_RECEIPTS: &str = "procurement_rd_bill_match_receipts";
const SQL_BILL_MATCH_RECEIPTS: &str =
    "SELECT * FROM procurement_bill_match_receipts WHERE match_id=? ORDER BY id";
const READ_BILL_MATCH_RECEIPTS: NativeReadStatement = NativeReadStatement {
    kind: RD_BILL_MATCH_RECEIPTS,
    sql: SQL_BILL_MATCH_RECEIPTS,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the two identical TypeScript
/// `records-employee-requests-owned-facts` active-quotation-count literals.
/// The owner plans this literal; the caller executes it on its open unit with
/// the same `[requestId]` bind.
pub const RD_ACTIVE_QUOTATION_COUNT: &str = "procurement_rd_active_quotation_count";
const SQL_ACTIVE_QUOTATION_COUNT: &str =
    "SELECT count(*) n FROM procurement_rfqs WHERE request_id=? AND status<>'cancelled'";
const READ_ACTIVE_QUOTATION_COUNT: NativeReadStatement = NativeReadStatement {
    kind: RD_ACTIVE_QUOTATION_COUNT,
    sql: SQL_ACTIVE_QUOTATION_COUNT,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the three identical TypeScript request-allocation
/// literals (`records-employee-requests-owned-facts` act/handoff paths and
/// `purchase-request-progress`). The owner plans this literal; the caller
/// executes it on its open unit with the same `[requestId]` bind and reads all
/// allocation rows.
pub const RD_REQUEST_ALLOCATIONS: &str = "procurement_rd_request_allocations";
const SQL_REQUEST_ALLOCATIONS: &str =
    "SELECT l.request_item_ordinal ordinal,COALESCE(sum(l.request_quantity_milli),0) allocated_milli FROM procurement_rfq_lines l JOIN procurement_rfqs r ON r.id=l.rfq_id WHERE r.request_id=? AND r.status<>'cancelled' GROUP BY l.request_item_ordinal";
const READ_REQUEST_ALLOCATIONS: NativeReadStatement = NativeReadStatement {
    kind: RD_REQUEST_ALLOCATIONS,
    sql: SQL_REQUEST_ALLOCATIONS,
    bind_count: 1,
    scope: "holding",
};

/// Tenant-scoped request-allocation read for new Rust consumers. Same rows as
/// `RD_REQUEST_ALLOCATIONS` plus the `company_id` filter and the
/// `request_item_ordinal IS NOT NULL` exclusion; `[companyId, requestId]` binds.
pub const RD_REQUEST_ALLOCATIONS_SCOPED: &str = "procurement_rd_request_allocations_scoped";
const SQL_REQUEST_ALLOCATIONS_SCOPED: &str =
    "SELECT l.request_item_ordinal ordinal,COALESCE(sum(l.request_quantity_milli),0) allocated_milli FROM procurement_rfq_lines l JOIN procurement_rfqs r ON r.id=l.rfq_id WHERE r.company_id=? AND r.request_id=? AND l.request_item_ordinal IS NOT NULL AND r.status<>'cancelled' GROUP BY l.request_item_ordinal";
const READ_REQUEST_ALLOCATIONS_SCOPED: NativeReadStatement = NativeReadStatement {
    kind: RD_REQUEST_ALLOCATIONS_SCOPED,
    sql: SQL_REQUEST_ALLOCATIONS_SCOPED,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the two TypeScript request-order link literals in
/// `records-employee-requests-owned-facts` (linked-order check and handoff
/// existing-link check). The owner plans this literal; the caller executes it
/// on its open unit with the same `[requestId, orderId]` binds.
pub const RD_REQUEST_ORDER_LINK: &str = "procurement_rd_request_order_link";
const SQL_REQUEST_ORDER_LINK: &str =
    "SELECT request_id FROM procurement_request_orders WHERE request_id=? AND order_id=?";
const READ_REQUEST_ORDER_LINK: NativeReadStatement = NativeReadStatement {
    kind: RD_REQUEST_ORDER_LINK,
    sql: SQL_REQUEST_ORDER_LINK,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `supplier-bills` `receiptHistory` read.
/// The owner plans this literal; the caller executes it on its open unit with
/// the same `[fulfillmentId]` bind.
pub const RD_BILL_MATCH_RECEIPT_HISTORY: &str = "procurement_rd_bill_match_receipt_history";
const SQL_BILL_MATCH_RECEIPT_HISTORY: &str =
    "SELECT br.match_id id FROM procurement_bill_match_receipts br WHERE br.fulfillment_id=? LIMIT 1";
const READ_BILL_MATCH_RECEIPT_HISTORY: NativeReadStatement = NativeReadStatement {
    kind: RD_BILL_MATCH_RECEIPT_HISTORY,
    sql: SQL_BILL_MATCH_RECEIPT_HISTORY,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `supplier-bills` `matchingRequired`
/// policy-existence read. The owner plans this literal; the caller executes it
/// on its open unit with the same `[companyId]` bind.
pub const RD_INVOICE_POLICY_MATCHING_REQUIRED: &str =
    "procurement_rd_invoice_policy_matching_required";
const SQL_INVOICE_POLICY_MATCHING_REQUIRED: &str =
    "SELECT 1 FROM procurement_invoice_policies WHERE company_id=? AND matching_mode='required'";
const READ_INVOICE_POLICY_MATCHING_REQUIRED: NativeReadStatement = NativeReadStatement {
    kind: RD_INVOICE_POLICY_MATCHING_REQUIRED,
    sql: SQL_INVOICE_POLICY_MATCHING_REQUIRED,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the mounted owner policy route head literal
/// (`supplier_bill_policy_read.rs`). Byte-identical modulo the placeholder
/// dialect (`?` here, `$1` in the Pg literal); one `[companyId]` bind.
pub const RD_SUPPLIER_BILL_POLICY_HEAD: &str = "procurement_rd_supplier_bill_policy_head";
const SQL_SUPPLIER_BILL_POLICY_HEAD: &str = "SELECT p.matching_mode,p.version,p.updated_by,p.updated_at,COALESCE(person.legal_name,p.updated_by) updated_by_name FROM procurement_invoice_policies p LEFT JOIN hr_people person ON person.company_id=p.company_id AND person.user_id=p.updated_by AND person.merged_into_id IS NULL WHERE p.company_id=?";
const READ_SUPPLIER_BILL_POLICY_HEAD: NativeReadStatement = NativeReadStatement {
    kind: RD_SUPPLIER_BILL_POLICY_HEAD,
    sql: SQL_SUPPLIER_BILL_POLICY_HEAD,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the mounted owner policy route events literal
/// (`supplier_bill_policy_read.rs`). Byte-identical modulo the placeholder
/// dialect (`?` here, `$1` in the Pg literal); one `[companyId]` bind.
pub const RD_SUPPLIER_BILL_POLICY_EVENTS: &str = "procurement_rd_supplier_bill_policy_events";
const SQL_SUPPLIER_BILL_POLICY_EVENTS: &str = "SELECT e.id,e.company_id,e.version,e.previous_mode,e.matching_mode,e.actor_id,e.reason,e.created_at,COALESCE(person.legal_name,e.actor_id) actor_name FROM procurement_invoice_policy_events e LEFT JOIN hr_people person ON person.company_id=e.company_id AND person.user_id=e.actor_id AND person.merged_into_id IS NULL WHERE e.company_id=? ORDER BY e.version DESC";
const READ_SUPPLIER_BILL_POLICY_EVENTS: NativeReadStatement = NativeReadStatement {
    kind: RD_SUPPLIER_BILL_POLICY_EVENTS,
    sql: SQL_SUPPLIER_BILL_POLICY_EVENTS,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `record-purchases`
/// `requireProcurementWorkspaceRecordRead` supplier-bill existence literal. The
/// owner plans this exact literal; the caller executes it on its open unit with
/// the same `[id]` bind. The scoped workspace authorization query stays intact
/// in the owner transport.
pub const RD_RECORD_BILL_MATCH_EXISTS: &str = "procurement_rd_record_bill_match_exists";
const SQL_RECORD_BILL_MATCH_EXISTS: &str = "SELECT 1 FROM procurement_bill_matches WHERE id=?";
const READ_RECORD_BILL_MATCH_EXISTS: NativeReadStatement = NativeReadStatement {
    kind: RD_RECORD_BILL_MATCH_EXISTS,
    sql: SQL_RECORD_BILL_MATCH_EXISTS,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `record-purchases`
/// `requireProcurementWorkspaceRecordRead` RFQ existence literal. Same exact
/// literal, `[id]` bind and scoped-authorization boundary as the bill-match
/// kind above.
pub const RD_RECORD_RFQ_EXISTS: &str = "procurement_rd_record_rfq_exists";
const SQL_RECORD_RFQ_EXISTS: &str = "SELECT 1 FROM procurement_rfqs WHERE id=?";
const READ_RECORD_RFQ_EXISTS: NativeReadStatement = NativeReadStatement {
    kind: RD_RECORD_RFQ_EXISTS,
    sql: SQL_RECORD_RFQ_EXISTS,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `supplier-bills` `detail` bill-match
/// events read. The owner plans this literal; the caller executes it on its
/// open unit with the same `[matchId]` bind. It reads back event rows written
/// by the mounted command-plan statement `procurement_stmt_1`.
pub const RD_BILL_MATCH_EVENTS: &str = "procurement_rd_bill_match_events";
const SQL_BILL_MATCH_EVENTS: &str =
    "SELECT * FROM procurement_bill_match_events WHERE match_id=? ORDER BY version DESC";
const READ_BILL_MATCH_EVENTS: NativeReadStatement = NativeReadStatement {
    kind: RD_BILL_MATCH_EVENTS,
    sql: SQL_BILL_MATCH_EVENTS,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `commerce-facts`
/// `readProcurementBillMatchLines1` read. The owner plans this literal; the
/// caller executes it on its open unit with the same `[invoiceId, lineId]`
/// binds.
pub const RD_BILL_MATCH_LINES_FOR_INVOICE: &str = "procurement_rd_bill_match_lines_for_invoice";
const SQL_BILL_MATCH_LINES_FOR_INVOICE: &str =
    "SELECT l.subtotal_minor,l.tax_minor FROM procurement_bill_match_lines l JOIN procurement_bill_matches m ON m.id=l.match_id WHERE m.invoice_id=? AND m.status='posted' AND l.fulfillment_line_id=?";
const READ_BILL_MATCH_LINES_FOR_INVOICE: NativeReadStatement = NativeReadStatement {
    kind: RD_BILL_MATCH_LINES_FOR_INVOICE,
    sql: SQL_BILL_MATCH_LINES_FOR_INVOICE,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `commerce-facts`
/// `readProcurementBillMatches1` read. The owner plans this literal; the caller
/// executes it on its open unit with the same `[invoiceId, companyId]` binds.
pub const RD_POSTED_BILL_MATCH_FOR_INVOICE: &str = "procurement_rd_posted_bill_match_for_invoice";
const SQL_POSTED_BILL_MATCH_FOR_INVOICE: &str =
    "SELECT * FROM procurement_bill_matches WHERE invoice_id=? AND company_id=? AND status='posted'";
const READ_POSTED_BILL_MATCH_FOR_INVOICE: NativeReadStatement = NativeReadStatement {
    kind: RD_POSTED_BILL_MATCH_FOR_INVOICE,
    sql: SQL_POSTED_BILL_MATCH_FOR_INVOICE,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `records-employee-requests-owned-facts`
/// `readActOnEmployeeRequestQuotation` literal. The owner plans this exact
/// statement; the caller executes it on its open unit with the same
/// `[requestId, purchaseOrderId]` binds.
pub const RD_EMPLOYEE_REQUEST_ORDERED_QUOTATION: &str =
    "procurement_rd_employee_request_ordered_quotation";
const SQL_EMPLOYEE_REQUEST_ORDERED_QUOTATION: &str =
    "SELECT id,order_id FROM procurement_rfqs WHERE request_id=? AND order_id=? AND status='ordered'";
const READ_EMPLOYEE_REQUEST_ORDERED_QUOTATION: NativeReadStatement = NativeReadStatement {
    kind: RD_EMPLOYEE_REQUEST_ORDERED_QUOTATION,
    sql: SQL_EMPLOYEE_REQUEST_ORDERED_QUOTATION,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `records-employee-requests-owned-facts`
/// `readPrepareRequestOrderHandoffQuotation` literal. Same owner literal and
/// `[requestId, rfqId]` binds.
pub const RD_HANDOFF_APPROVED_QUOTATION: &str = "procurement_rd_handoff_approved_quotation";
const SQL_HANDOFF_APPROVED_QUOTATION: &str =
    "SELECT id FROM procurement_rfqs WHERE request_id=? AND id=? AND status='approved'";
const READ_HANDOFF_APPROVED_QUOTATION: NativeReadStatement = NativeReadStatement {
    kind: RD_HANDOFF_APPROVED_QUOTATION,
    sql: SQL_HANDOFF_APPROVED_QUOTATION,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `purchase-request-progress` RFQ-list
/// literal. The owner plans this exact statement; the caller executes it on its
/// open unit with the same `[requestId, companyId]` binds.
pub const RD_PROGRESS_REQUEST_RFQS: &str = "procurement_rd_progress_request_rfqs";
const SQL_PROGRESS_REQUEST_RFQS: &str =
    "SELECT id,status,order_id FROM procurement_rfqs WHERE request_id=? AND company_id=? AND status<>'cancelled' ORDER BY updated_at DESC,id DESC";
const READ_PROGRESS_REQUEST_RFQS: NativeReadStatement = NativeReadStatement {
    kind: RD_PROGRESS_REQUEST_RFQS,
    sql: SQL_PROGRESS_REQUEST_RFQS,
    bind_count: 2,
    scope: "holding",
};

pub const RD_PROGRESS_REQUEST: &str = "procurement_rd_progress_request";
const SQL_PROGRESS_REQUEST: &str =
    "SELECT id,kind,state,blocked_reason,approval_json::text approval_json,items_json::text items_json,purchase_order_id FROM employee_requests WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?)";
const READ_PROGRESS_REQUEST: NativeReadStatement = NativeReadStatement {
    kind: RD_PROGRESS_REQUEST,
    sql: SQL_PROGRESS_REQUEST,
    bind_count: 6,
    scope: "holding",
};

/// Native successor of the TypeScript `rfqs` `linkedRfq` literal. Same owner
/// literal and `[orderId, companyId]` binds.
pub const RD_RFQ_BY_ORDER: &str = "procurement_rd_rfq_by_order";
const SQL_RFQ_BY_ORDER: &str =
    "SELECT id FROM procurement_rfqs WHERE order_id=? AND company_id=?";
const READ_RFQ_BY_ORDER: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_BY_ORDER,
    sql: SQL_RFQ_BY_ORDER,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `supplier-bills` `billByInvoice` literal.
/// The owner plans this exact statement; the caller executes it on its open unit
/// with the same `[invoiceId, companyId]` binds.
pub const RD_BILL_BY_INVOICE: &str = "procurement_rd_bill_by_invoice";
const SQL_BILL_BY_INVOICE: &str =
    "SELECT * FROM procurement_bill_matches WHERE invoice_id=? AND company_id=?";
const READ_BILL_BY_INVOICE: NativeReadStatement = NativeReadStatement {
    kind: RD_BILL_BY_INVOICE,
    sql: SQL_BILL_BY_INVOICE,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `supplier-bills` `workFacts`
/// latest-by-fulfillment literal. The owner plans this exact statement; the
/// caller executes it on its open unit with the same `[fulfillmentId]` bind.
pub const RD_LATEST_BILL_BY_FULFILLMENT: &str = "procurement_rd_latest_bill_by_fulfillment";
const SQL_LATEST_BILL_BY_FULFILLMENT: &str =
    "SELECT id,status FROM procurement_bill_matches WHERE fulfillment_id=? ORDER BY (status<>'returned') DESC,created_at DESC,id DESC LIMIT 1";
const READ_LATEST_BILL_BY_FULFILLMENT: NativeReadStatement = NativeReadStatement {
    kind: RD_LATEST_BILL_BY_FULFILLMENT,
    sql: SQL_LATEST_BILL_BY_FULFILLMENT,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `supplier-promises` `detail` promise
/// history literal. The owner plans this exact statement; the caller executes
/// it on its open unit with the same `[orderId]` bind.
pub const RD_PROMISE_HISTORY_BY_ORDER: &str = "procurement_rd_promise_history_by_order";
const SQL_PROMISE_HISTORY_BY_ORDER: &str =
    "SELECT * FROM procurement_delivery_promises WHERE order_id=? ORDER BY order_version DESC";
const READ_PROMISE_HISTORY_BY_ORDER: NativeReadStatement = NativeReadStatement {
    kind: RD_PROMISE_HISTORY_BY_ORDER,
    sql: SQL_PROMISE_HISTORY_BY_ORDER,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `supplier-promises` `detail` promise
/// schedule literal. Same owner literal and `[orderId]` bind.
pub const RD_PROMISE_SCHEDULE_BY_ORDER: &str = "procurement_rd_promise_schedule_by_order";
const SQL_PROMISE_SCHEDULE_BY_ORDER: &str =
    "SELECT l.* FROM procurement_delivery_promise_lines l JOIN procurement_delivery_promises h ON h.id=l.promise_id WHERE h.order_id=? ORDER BY h.order_version DESC,l.promised_date,l.ordinal";
const READ_PROMISE_SCHEDULE_BY_ORDER: NativeReadStatement = NativeReadStatement {
    kind: RD_PROMISE_SCHEDULE_BY_ORDER,
    sql: SQL_PROMISE_SCHEDULE_BY_ORDER,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `supplier-promises` `detail` open promise
/// lines literal. Same owner literal and `[orderId]` bind.
pub const RD_OPEN_PROMISE_LINES_BY_ORDER: &str = "procurement_rd_open_promise_lines_by_order";
const SQL_OPEN_PROMISE_LINES_BY_ORDER: &str =
    "SELECT p.* FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id WHERE h.order_id=? ORDER BY p.promised_date,p.ordinal";
const READ_OPEN_PROMISE_LINES_BY_ORDER: NativeReadStatement = NativeReadStatement {
    kind: RD_OPEN_PROMISE_LINES_BY_ORDER,
    sql: SQL_OPEN_PROMISE_LINES_BY_ORDER,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `rfqs` offer-lines detail read. The owner
/// plans this literal; the caller executes it on its open unit with the same
/// single `[rfqId]` bind. This is a pure read with no receipt ledger.
pub const RD_RFQ_OFFER_LINES: &str = "procurement_rd_rfq_offer_lines";
const SQL_RFQ_OFFER_LINES: &str =
    "SELECT l.* FROM procurement_rfq_offer_lines l JOIN procurement_rfq_offers o ON o.id=l.offer_id WHERE o.rfq_id=?";
const READ_RFQ_OFFER_LINES: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_OFFER_LINES,
    sql: SQL_RFQ_OFFER_LINES,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `read-tail-r34` `rfqScopedRead`
/// detail statement. The owner plans the exact `SELECT r.*` master read; the
/// caller executes it on its open unit with the same
/// `[id, company, branch, branch, department, department]` binds.
pub const RD_RFQ_SCOPED_DETAIL: &str = "procurement_rd_rfq_scoped_detail";
const SQL_RFQ_SCOPED_DETAIL: &str = "SELECT r.* FROM procurement_rfqs r WHERE r.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?)";
const READ_RFQ_SCOPED_DETAIL: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_SCOPED_DETAIL,
    sql: SQL_RFQ_SCOPED_DETAIL,
    bind_count: 6,
    scope: "holding",
};

/// Native successor of the TypeScript `read-tail-r34` `rfqScopedRead` list
/// statement. Same owner literal and `[company, branch, branch, department,
/// department]` binds, including the retained `updated_at DESC` order and
/// 100-row limit.
pub const RD_RFQ_SCOPED_LIST: &str = "procurement_rd_rfq_scoped_list";
const SQL_RFQ_SCOPED_LIST: &str = "SELECT r.* FROM procurement_rfqs r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) ORDER BY r.updated_at DESC LIMIT 100";
const READ_RFQ_SCOPED_LIST: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_SCOPED_LIST,
    sql: SQL_RFQ_SCOPED_LIST,
    bind_count: 5,
    scope: "holding",
};

/// Native successor of the TypeScript RFQ attachment source-image read
/// (`read-tail-r45` outer frame, `read-tail-r55` ARRAY heads and the
/// `command-source` RFQ image). The statement projects only Procurement owner
/// tables, so the retired literal is recorded here byte-identically. The caller
/// executes it on its open unit with the same `[id, companyId]` binds and keeps
/// the Commerce/Finance source-image calls outside this statement.
pub const RD_ATTACHMENT_RFQ_SOURCE_IMAGE: &str = "procurement_rd_attachment_rfq_source_image";
const SQL_ATTACHMENT_RFQ_SOURCE_IMAGE: &str = concat!(
    "SELECT (jsonb_build_object('record',to_jsonb(r),\n",
    " 'lines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_lines line WHERE line.rfq_id=r.id),\n",
    " 'offers',(SELECT jsonb_agg(to_jsonb(offer) ORDER BY offer.id) FROM procurement_rfq_offers offer WHERE offer.rfq_id=r.id),\n",
    " 'offerLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_offer_lines line JOIN procurement_rfq_offers offer ON offer.id=line.offer_id WHERE offer.rfq_id=r.id),\n",
    " 'events',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM procurement_rfq_events event WHERE event.rfq_id=r.id),\n",
    " 'handoffs',(SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.request_id,binding.order_id) FROM procurement_request_orders binding WHERE binding.rfq_id=r.id)))::text image,r.warehouse_id,ARRAY(SELECT product_id FROM procurement_rfq_lines WHERE rfq_id=r.id AND product_id IS NOT NULL) product_ids,ARRAY(SELECT supplier_id FROM procurement_rfq_offers WHERE rfq_id=r.id) supplier_ids,r.order_id,NULL::text invoice_id,ARRAY[]::text[] receipt_ids FROM procurement_rfqs r WHERE r.id=? AND r.company_id=?",
);
const READ_ATTACHMENT_RFQ_SOURCE_IMAGE: NativeReadStatement = NativeReadStatement {
    kind: RD_ATTACHMENT_RFQ_SOURCE_IMAGE,
    sql: SQL_ATTACHMENT_RFQ_SOURCE_IMAGE,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `attachment-read-sources` supplier-bill
/// source image. The owner plans this exact statement; the caller executes it
/// on its open unit with the same `[id, companyId]` binds and keeps the
/// Commerce/Finance source-image calls outside this statement.
pub const RD_ATTACHMENT_BILL_SOURCE_IMAGE: &str = "procurement_rd_attachment_bill_source_image";
const SQL_ATTACHMENT_BILL_SOURCE_IMAGE: &str = concat!(
    "SELECT jsonb_build_object('match',to_jsonb(r),",
    "'lines',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM procurement_bill_match_lines l WHERE l.match_id=r.id),",
    "'receipts',(SELECT jsonb_agg(to_jsonb(receipt) ORDER BY receipt.id) FROM procurement_bill_match_receipts receipt WHERE receipt.match_id=r.id),",
    "'events',(SELECT jsonb_agg(to_jsonb(e) ORDER BY e.id) FROM procurement_bill_match_events e WHERE e.match_id=r.id))::text image,",
    "NULL::text warehouse_id,ARRAY[]::text[] product_ids,ARRAY[r.supplier_id] supplier_ids,r.order_id,r.invoice_id,",
    "ARRAY(SELECT fulfillment_id FROM procurement_bill_match_receipts WHERE match_id=r.id UNION SELECT r.fulfillment_id) receipt_ids",
    " FROM procurement_bill_matches r WHERE r.id=? AND r.company_id=?",
);
const READ_ATTACHMENT_BILL_SOURCE_IMAGE: NativeReadStatement = NativeReadStatement {
    kind: RD_ATTACHMENT_BILL_SOURCE_IMAGE,
    sql: SQL_ATTACHMENT_BILL_SOURCE_IMAGE,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `rfqs` detail demand-lines read. The
/// owner plans this exact statement; the caller executes it on its open unit
/// with the same `[rfqId]` bind.
pub const RD_RFQ_DETAIL_LINES: &str = "procurement_rd_rfq_detail_lines";
const SQL_RFQ_DETAIL_LINES: &str = "SELECT * FROM procurement_rfq_lines WHERE rfq_id=? ORDER BY ordinal";
const READ_RFQ_DETAIL_LINES: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_DETAIL_LINES,
    sql: SQL_RFQ_DETAIL_LINES,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `rfqs` detail event-history read. Same
/// owner literal and `[rfqId]` bind, with the original version ordering.
pub const RD_RFQ_DETAIL_EVENTS: &str = "procurement_rd_rfq_detail_events";
const SQL_RFQ_DETAIL_EVENTS: &str = "SELECT * FROM procurement_rfq_events WHERE rfq_id=? ORDER BY version DESC";
const READ_RFQ_DETAIL_EVENTS: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_DETAIL_EVENTS,
    sql: SQL_RFQ_DETAIL_EVENTS,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `attachments-policy-facts` RFQ
/// descriptor read. The owner plans this exact statement; the caller executes
/// it on its open unit with the same `[id, companyId]` binds.
pub const RD_ATTACHMENT_POLICY_RFQ_DESCRIPTOR: &str =
    "procurement_rd_attachment_policy_rfq_descriptor";
const SQL_ATTACHMENT_POLICY_RFQ_DESCRIPTOR: &str =
    "SELECT company_id,branch_id AS branch_id,department_id AS department_id,version AS version FROM procurement_rfqs WHERE id=? AND company_id=?";
const READ_ATTACHMENT_POLICY_RFQ_DESCRIPTOR: NativeReadStatement = NativeReadStatement {
    kind: RD_ATTACHMENT_POLICY_RFQ_DESCRIPTOR,
    sql: SQL_ATTACHMENT_POLICY_RFQ_DESCRIPTOR,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `rfqs` detail offer read. The owner plans
/// this complete fixed statement (including the Finance party projection) and
/// the caller binds `[rfqId]` on its open unit.
pub const RD_RFQ_OFFERS: &str = "procurement_rd_rfq_offers";
const SQL_RFQ_OFFERS: &str = r#"SELECT o.*,p.name supplier_name FROM procurement_rfq_offers o JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=o.supplier_id WHERE o.rfq_id=? ORDER BY o.rfq_version DESC"#;
const READ_RFQ_OFFERS: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_OFFERS,
    sql: SQL_RFQ_OFFERS,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `rfqs` active-product options read. The
/// caller binds `[companyId]`.
pub const RD_RFQ_ACTIVE_PRODUCTS: &str = "procurement_rd_rfq_active_products";
const SQL_RFQ_ACTIVE_PRODUCTS: &str = r#"SELECT id,sku,name,unit FROM (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) commerce_products WHERE company_id=? AND status='active' ORDER BY sku"#;
const READ_RFQ_ACTIVE_PRODUCTS: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_ACTIVE_PRODUCTS,
    sql: SQL_RFQ_ACTIVE_PRODUCTS,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `rfqs` active-warehouse options read.
/// The caller binds `[companyId, branchId, branchId]`.
pub const RD_RFQ_ACTIVE_WAREHOUSES: &str = "procurement_rd_rfq_active_warehouses";
const SQL_RFQ_ACTIVE_WAREHOUSES: &str = r#"SELECT id,name,branch_id FROM (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) commerce_warehouses WHERE company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?) ORDER BY name"#;
const READ_RFQ_ACTIVE_WAREHOUSES: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_ACTIVE_WAREHOUSES,
    sql: SQL_RFQ_ACTIVE_WAREHOUSES,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `rfqs` active-supplier options read. The
/// caller binds `[companyId]`.
pub const RD_RFQ_ACTIVE_SUPPLIERS: &str = "procurement_rd_rfq_active_suppliers";
const SQL_RFQ_ACTIVE_SUPPLIERS: &str = r#"SELECT id,name FROM (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) finance_parties WHERE company_id=? AND kind='supplier' AND status='active' ORDER BY name"#;
const READ_RFQ_ACTIVE_SUPPLIERS: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_ACTIVE_SUPPLIERS,
    sql: SQL_RFQ_ACTIVE_SUPPLIERS,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `rfqs` Company currency read, shared by
/// the workspace and configuration callers. The caller binds `[companyId]`.
pub const RD_RFQ_CURRENCY: &str = "procurement_rd_rfq_currency";
const SQL_RFQ_CURRENCY: &str = r#"SELECT currency FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) commerce_settings WHERE company_id=?"#;
const READ_RFQ_CURRENCY: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_CURRENCY,
    sql: SQL_RFQ_CURRENCY,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `rfqs` scoped warehouse point read. The
/// caller binds `[warehouseId, companyId, branchId, branchId]`.
pub const RD_RFQ_WAREHOUSE: &str = "procurement_rd_rfq_warehouse";
const SQL_RFQ_WAREHOUSE: &str = r#"SELECT * FROM (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) commerce_warehouses WHERE id=? AND company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?)"#;
const READ_RFQ_WAREHOUSE: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_WAREHOUSE,
    sql: SQL_RFQ_WAREHOUSE,
    bind_count: 4,
    scope: "holding",
};

/// Native successor of the TypeScript `rfqs` active product point read. The
/// caller binds `[productId, companyId]`.
pub const RD_RFQ_PRODUCT: &str = "procurement_rd_rfq_product";
const SQL_RFQ_PRODUCT: &str = r#"SELECT * FROM (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) commerce_products WHERE id=? AND company_id=? AND status='active'"#;
const READ_RFQ_PRODUCT: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_PRODUCT,
    sql: SQL_RFQ_PRODUCT,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `rfqs` active supplier point read. The
/// caller binds `[supplierId, companyId, currency]`.
pub const RD_RFQ_SUPPLIER: &str = "procurement_rd_rfq_supplier";
const SQL_RFQ_SUPPLIER: &str = r#"SELECT * FROM (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) finance_parties WHERE id=? AND company_id=? AND kind='supplier' AND status='active' AND currency=?"#;
const READ_RFQ_SUPPLIER: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_SUPPLIER,
    sql: SQL_RFQ_SUPPLIER,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `supplier-bills` detail receipt read. The
/// caller binds `[matchId]`.
pub const RD_SUPPLIER_BILL_DETAIL_RECEIPTS: &str =
    "procurement_rd_supplier_bill_detail_receipts";
const SQL_SUPPLIER_BILL_DETAIL_RECEIPTS: &str = r#"SELECT br.*,f.number receipt_number,f.fulfillment_date,f.version current_version,f.invoice_id,o.id order_id,o.number order_number
      FROM procurement_bill_match_receipts br JOIN (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f ON f.id=br.fulfillment_id
      JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=f.order_id
      WHERE br.match_id=? ORDER BY f.fulfillment_date,f.id
    "#;
const READ_SUPPLIER_BILL_DETAIL_RECEIPTS: NativeReadStatement = NativeReadStatement {
    kind: RD_SUPPLIER_BILL_DETAIL_RECEIPTS,
    sql: SQL_SUPPLIER_BILL_DETAIL_RECEIPTS,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `purchase-request-progress` order read.
/// The caller binds `[companyId, purchaseOrderId, requestId]`.
pub const RD_PROGRESS_ORDERS: &str = "procurement_rd_progress_orders";
const SQL_PROGRESS_ORDERS: &str = r#"SELECT DISTINCT o.id,o.number,o.state,o.created_at FROM (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o WHERE o.company_id=? AND o.kind='purchase' AND (o.id=? OR EXISTS(SELECT 1 FROM procurement_request_orders l WHERE l.request_id=? AND l.order_id=o.id)) ORDER BY o.created_at DESC,o.id DESC"#;
const READ_PROGRESS_ORDERS: NativeReadStatement = NativeReadStatement {
    kind: RD_PROGRESS_ORDERS,
    sql: SQL_PROGRESS_ORDERS,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `purchase-request-progress` ordered and
/// received quantity read. The caller binds
/// `[companyId, purchaseOrderId, requestId]`.
pub const RD_PROGRESS_QUANTITIES: &str = "procurement_rd_progress_quantities";
const SQL_PROGRESS_QUANTITIES: &str = r#"SELECT COALESCE(SUM(l.quantity_milli),0) ordered_milli,COALESCE(SUM(l.fulfilled_milli),0) received_milli FROM (SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps" FROM commerce_order_lines) l JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=l.order_id WHERE o.company_id=? AND (o.id=? OR EXISTS(SELECT 1 FROM procurement_request_orders link WHERE link.request_id=? AND link.order_id=o.id))"#;
const READ_PROGRESS_QUANTITIES: NativeReadStatement = NativeReadStatement {
    kind: RD_PROGRESS_QUANTITIES,
    sql: SQL_PROGRESS_QUANTITIES,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `purchase-request-progress` receipt count
/// read. The caller binds `[companyId, purchaseOrderId, requestId]`.
pub const RD_PROGRESS_RECEIPTS: &str = "procurement_rd_progress_receipts";
const SQL_PROGRESS_RECEIPTS: &str = r#"SELECT COUNT(*) receipt_count FROM (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=f.order_id WHERE o.company_id=? AND (o.id=? OR EXISTS(SELECT 1 FROM procurement_request_orders link WHERE link.request_id=? AND link.order_id=o.id))"#;
const READ_PROGRESS_RECEIPTS: NativeReadStatement = NativeReadStatement {
    kind: RD_PROGRESS_RECEIPTS,
    sql: SQL_PROGRESS_RECEIPTS,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `supplier-bills` `stageInvoice` handoff
/// guard. The caller binds `[billId, companyId, fulfillmentId, matchVersion]`.
pub const RD_SUPPLIER_BILL_HANDOFF_GUARD: &str = "procurement_rd_supplier_bill_handoff_guard";
const SQL_SUPPLIER_BILL_HANDOFF_GUARD: &str =
    "EXISTS(SELECT 1 FROM procurement_bill_matches WHERE id=? AND company_id=? AND fulfillment_id=? AND status='approved' AND version=? AND invoice_id IS NULL)";
const READ_SUPPLIER_BILL_HANDOFF_GUARD: NativeReadStatement = NativeReadStatement {
    kind: RD_SUPPLIER_BILL_HANDOFF_GUARD,
    sql: SQL_SUPPLIER_BILL_HANDOFF_GUARD,
    bind_count: 4,
    scope: "holding",
};

/// Native successor of the TypeScript `supplier-bills` `stagePosting` guard.
/// The caller binds `[billId, billVersion, invoiceId]`.
pub const RD_SUPPLIER_BILL_POST_GUARD: &str = "procurement_rd_supplier_bill_post_guard";
const SQL_SUPPLIER_BILL_POST_GUARD: &str =
    "EXISTS(SELECT 1 FROM procurement_bill_matches WHERE id=? AND version=? AND status='invoiced' AND invoice_id=?)";
const READ_SUPPLIER_BILL_POST_GUARD: NativeReadStatement = NativeReadStatement {
    kind: RD_SUPPLIER_BILL_POST_GUARD,
    sql: SQL_SUPPLIER_BILL_POST_GUARD,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `supplier-bills` staged-receipt guard.
/// The caller binds `[receiptId, billId]`.
pub const RD_SUPPLIER_BILL_RECEIPT_GUARD: &str = "procurement_rd_supplier_bill_receipt_guard";
const SQL_SUPPLIER_BILL_RECEIPT_GUARD: &str = concat!(
    "EXISTS(SELECT 1 FROM procurement_bill_match_receipts br JOIN (",
    "SELECT \"id\",\"order_id\",\"number\",\"fulfillment_date\",\"created_by\",\"created_at\",\"journal_id\",\"invoice_id\",\"version\",\"evidence_note\" FROM commerce_fulfillments",
    ") f ON f.id=br.fulfillment_id WHERE br.id=? AND br.match_id=? AND br.active=TRUE AND f.version=br.captured_version AND f.invoice_id IS NULL)",
);
const READ_SUPPLIER_BILL_RECEIPT_GUARD: NativeReadStatement = NativeReadStatement {
    kind: RD_SUPPLIER_BILL_RECEIPT_GUARD,
    sql: SQL_SUPPLIER_BILL_RECEIPT_GUARD,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `rfqs` version/status/scope guard. The
/// caller binds `[id, version, status, companyId, branchId, branchId,
/// departmentId, departmentId]`.
pub const RD_RFQ_VERSION_GUARD: &str = "procurement_rd_rfq_version_guard";
const SQL_RFQ_VERSION_GUARD: &str = "EXISTS(SELECT 1 FROM procurement_rfqs r WHERE r.id=? AND r.version=? AND r.status=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?))";
const READ_RFQ_VERSION_GUARD: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_VERSION_GUARD,
    sql: SQL_RFQ_VERSION_GUARD,
    bind_count: 8,
    scope: "holding",
};

/// Native successor of the TypeScript `rfqs` handoff currency guard. The caller
/// binds `[companyId, currency]`.
pub const RD_RFQ_CURRENCY_GUARD: &str = "procurement_rd_rfq_currency_guard";
const SQL_RFQ_CURRENCY_GUARD: &str = concat!(
    "EXISTS(SELECT 1 FROM (",
    "SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings",
    ") commerce_settings WHERE company_id=? AND currency=?)",
);
const READ_RFQ_CURRENCY_GUARD: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_CURRENCY_GUARD,
    sql: SQL_RFQ_CURRENCY_GUARD,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `rfqs` active-warehouse guard. The caller
/// binds `[warehouseId, companyId, warehouseVersion]`.
pub const RD_RFQ_WAREHOUSE_GUARD: &str = "procurement_rd_rfq_warehouse_guard";
const SQL_RFQ_WAREHOUSE_GUARD: &str = concat!(
    "EXISTS(SELECT 1 FROM (",
    "SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses",
    ") commerce_warehouses WHERE id=? AND company_id=? AND status='active' AND version=?)",
);
const READ_RFQ_WAREHOUSE_GUARD: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_WAREHOUSE_GUARD,
    sql: SQL_RFQ_WAREHOUSE_GUARD,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `rfqs` active-product guard. The caller
/// binds `[productId, companyId, productVersion]`.
pub const RD_RFQ_PRODUCT_GUARD: &str = "procurement_rd_rfq_product_guard";
const SQL_RFQ_PRODUCT_GUARD: &str = concat!(
    "EXISTS(SELECT 1 FROM (",
    "SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\" FROM commerce_products",
    ") commerce_products WHERE id=? AND company_id=? AND version=? AND status='active')",
);
const READ_RFQ_PRODUCT_GUARD: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_PRODUCT_GUARD,
    sql: SQL_RFQ_PRODUCT_GUARD,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `rfqs` active supplier guard. The caller
/// binds `[supplierId, companyId, supplierVersion, currency]`.
pub const RD_RFQ_SUPPLIER_GUARD: &str = "procurement_rd_rfq_supplier_guard";
const SQL_RFQ_SUPPLIER_GUARD: &str = concat!(
    "EXISTS(SELECT 1 FROM (",
    "SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties",
    ") finance_parties WHERE id=? AND company_id=? AND version=? AND status='active' AND currency=?)",
);
const READ_RFQ_SUPPLIER_GUARD: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_SUPPLIER_GUARD,
    sql: SQL_RFQ_SUPPLIER_GUARD,
    bind_count: 4,
    scope: "holding",
};

/// Native successor of the TypeScript `purchases` RFQ handoff source guard. The
/// caller binds `[rfqId, orderId, expectedSourceImageJson]`.
pub const RD_RFQ_HANDOFF_SOURCE_GUARD: &str = "procurement_rd_rfq_handoff_source_guard";
const SQL_RFQ_HANDOFF_SOURCE_GUARD: &str = concat!(
    "EXISTS(SELECT 1 FROM procurement_rfqs r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='purchase' WHERE r.id=? AND o.id=? AND jsonb_build_object('record',to_jsonb(r)-'updated_at',",
    "'lines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_lines line WHERE line.rfq_id=r.id),",
    "'offers',(SELECT jsonb_agg(to_jsonb(offer) ORDER BY offer.id) FROM procurement_rfq_offers offer WHERE offer.rfq_id=r.id),",
    "'offerLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_offer_lines line JOIN procurement_rfq_offers offer ON offer.id=line.offer_id WHERE offer.rfq_id=r.id))=?::jsonb)",
);
const READ_RFQ_HANDOFF_SOURCE_GUARD: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_HANDOFF_SOURCE_GUARD,
    sql: SQL_RFQ_HANDOFF_SOURCE_GUARD,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `purchases` unlocked RFQ source image.
/// The caller binds `[rfqId]`.
pub const RD_SOURCE_RFQ: &str = "procurement_rd_source_rfq";
const SQL_SOURCE_RFQ: &str = r#"SELECT r.id,r.company_id,r.branch_id,r.department_id,(jsonb_build_object('record',to_jsonb(r),
 'lines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_lines line WHERE line.rfq_id=r.id),
 'offers',(SELECT jsonb_agg(to_jsonb(offer) ORDER BY offer.id) FROM procurement_rfq_offers offer WHERE offer.rfq_id=r.id),
 'offerLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_offer_lines line JOIN procurement_rfq_offers offer ON offer.id=line.offer_id WHERE offer.rfq_id=r.id),
 'events',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM procurement_rfq_events event WHERE event.rfq_id=r.id),
 'handoffs',(SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.request_id,binding.order_id) FROM procurement_request_orders binding WHERE binding.rfq_id=r.id)))::text image FROM procurement_rfqs r WHERE r.id=?"#;
const READ_SOURCE_RFQ: NativeReadStatement = NativeReadStatement {
    kind: RD_SOURCE_RFQ,
    sql: SQL_SOURCE_RFQ,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `purchases` unlocked Purchase order source
/// image. The caller binds `[orderId]`.
pub const RD_SOURCE_PURCHASE: &str = "procurement_rd_source_purchase";
const SQL_SOURCE_PURCHASE: &str = r#"SELECT r.id,r.company_id,r.branch_id,r.department_id,(jsonb_build_object('record',to_jsonb(r),
 'lines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind='purchase') line WHERE line.order_id=r.id),
 'receipts',(SELECT jsonb_agg(to_jsonb(receipt) ORDER BY receipt.id) FROM (SELECT receipt.* FROM commerce_fulfillments receipt JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase') receipt WHERE receipt.order_id=r.id),
 'promises',(SELECT jsonb_agg(to_jsonb(promise) ORDER BY promise.id) FROM procurement_delivery_promises promise WHERE promise.order_id=r.id),
 'promiseLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_delivery_promise_lines line JOIN procurement_delivery_promises promise ON promise.id=line.promise_id WHERE promise.order_id=r.id),
 'handoffs',(SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.request_id,binding.order_id) FROM procurement_request_orders binding WHERE binding.order_id=r.id)))::text image FROM commerce_orders r WHERE r.id=? AND r.kind='purchase'"#;
const READ_SOURCE_PURCHASE: NativeReadStatement = NativeReadStatement {
    kind: RD_SOURCE_PURCHASE,
    sql: SQL_SOURCE_PURCHASE,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript `attachment-purchases` RFQ witness. The
/// caller binds `[rfqId, companyId]`.
pub const RD_ATTACHMENT_PURCHASE_RFQ_WITNESS: &str =
    "procurement_rd_attachment_purchase_rfq_witness";
const SQL_ATTACHMENT_PURCHASE_RFQ_WITNESS: &str =
    "SELECT (to_jsonb(r)-'version'-'updated_at')::text image FROM procurement_rfqs r WHERE id=? AND company_id=?";
const READ_ATTACHMENT_PURCHASE_RFQ_WITNESS: NativeReadStatement = NativeReadStatement {
    kind: RD_ATTACHMENT_PURCHASE_RFQ_WITNESS,
    sql: SQL_ATTACHMENT_PURCHASE_RFQ_WITNESS,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `attachment-purchases` supplier-bill
/// witness. The caller binds `[billId, companyId]`.
pub const RD_ATTACHMENT_PURCHASE_BILL_WITNESS: &str =
    "procurement_rd_attachment_purchase_bill_witness";
const SQL_ATTACHMENT_PURCHASE_BILL_WITNESS: &str = r#"SELECT jsonb_build_object('bill',to_jsonb(r)-'version'-'updated_at','receipts',(SELECT jsonb_agg(jsonb_build_object('binding',to_jsonb(br),'receipt',to_jsonb(f),'order',to_jsonb(o)) ORDER BY br.id) FROM procurement_bill_match_receipts br JOIN commerce_fulfillments f ON f.id=br.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id))::text image FROM procurement_bill_matches r WHERE r.id=? AND r.company_id=? AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency))"#;
const READ_ATTACHMENT_PURCHASE_BILL_WITNESS: NativeReadStatement = NativeReadStatement {
    kind: RD_ATTACHMENT_PURCHASE_BILL_WITNESS,
    sql: SQL_ATTACHMENT_PURCHASE_BILL_WITNESS,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `bill-purchases` supplier-bill purchase
/// image. The caller binds `[billId, companyId, branchId, branchId,
/// departmentId, departmentId]`.
pub const RD_SUPPLIER_BILL_PURCHASE_IMAGE: &str = "procurement_rd_supplier_bill_purchase_image";
const SQL_SUPPLIER_BILL_PURCHASE_IMAGE: &str = r#"SELECT jsonb_build_object('bill',to_jsonb(m),'receipts',(SELECT jsonb_agg(jsonb_build_object('binding',to_jsonb(br),'receipt',to_jsonb(f),'order',to_jsonb(o)) ORDER BY br.id) FROM procurement_bill_match_receipts br JOIN commerce_fulfillments f ON f.id=br.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=m.id))::text image FROM procurement_bill_matches m JOIN commerce_fulfillments primary_receipt ON primary_receipt.id=m.fulfillment_id AND primary_receipt.order_id=m.order_id JOIN commerce_orders primary_order ON primary_order.id=m.order_id AND primary_order.company_id=m.company_id AND primary_order.kind='purchase' WHERE m.id=? AND m.company_id=? AND (?::text IS NULL OR m.branch_id=?) AND (?::text IS NULL OR m.department_id=?) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=m.id AND br.fulfillment_id=m.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=m.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>m.company_id OR o.party_id<>m.supplier_id OR o.currency<>m.currency))"#;
const READ_SUPPLIER_BILL_PURCHASE_IMAGE: NativeReadStatement = NativeReadStatement {
    kind: RD_SUPPLIER_BILL_PURCHASE_IMAGE,
    sql: SQL_SUPPLIER_BILL_PURCHASE_IMAGE,
    bind_count: 6,
    scope: "holding",
};

/// Native successor of the TypeScript `purchases` RFQ source fence. The caller
/// binds `[rfqId, expectedImageJson]`.
pub const RD_SOURCE_FENCE_RFQ: &str = "procurement_rd_source_fence_rfq";
const SQL_SOURCE_FENCE_RFQ: &str = r#"EXISTS(SELECT 1 FROM procurement_rfqs r WHERE r.id=? AND (jsonb_build_object('record',to_jsonb(r),
 'lines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_lines line WHERE line.rfq_id=r.id),
 'offers',(SELECT jsonb_agg(to_jsonb(offer) ORDER BY offer.id) FROM procurement_rfq_offers offer WHERE offer.rfq_id=r.id),
 'offerLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_offer_lines line JOIN procurement_rfq_offers offer ON offer.id=line.offer_id WHERE offer.rfq_id=r.id),
 'events',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM procurement_rfq_events event WHERE event.rfq_id=r.id),
 'handoffs',(SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.request_id,binding.order_id) FROM procurement_request_orders binding WHERE binding.rfq_id=r.id)))=?::jsonb)"#;
const READ_SOURCE_FENCE_RFQ: NativeReadStatement = NativeReadStatement {
    kind: RD_SOURCE_FENCE_RFQ,
    sql: SQL_SOURCE_FENCE_RFQ,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `purchases` Purchase order source fence.
/// The caller binds `[orderId, expectedImageJson]`.
pub const RD_SOURCE_FENCE_PURCHASE: &str = "procurement_rd_source_fence_purchase";
const SQL_SOURCE_FENCE_PURCHASE: &str = r#"EXISTS(SELECT 1 FROM commerce_orders r WHERE r.id=? AND (jsonb_build_object('record',to_jsonb(r),
 'lines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind='purchase') line WHERE line.order_id=r.id),
 'receipts',(SELECT jsonb_agg(to_jsonb(receipt) ORDER BY receipt.id) FROM (SELECT receipt.* FROM commerce_fulfillments receipt JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase') receipt WHERE receipt.order_id=r.id),
 'promises',(SELECT jsonb_agg(to_jsonb(promise) ORDER BY promise.id) FROM procurement_delivery_promises promise WHERE promise.order_id=r.id),
 'promiseLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_delivery_promise_lines line JOIN procurement_delivery_promises promise ON promise.id=line.promise_id WHERE promise.order_id=r.id),
 'handoffs',(SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.request_id,binding.order_id) FROM procurement_request_orders binding WHERE binding.order_id=r.id)))=?::jsonb AND r.kind='purchase')"#;
const READ_SOURCE_FENCE_PURCHASE: NativeReadStatement = NativeReadStatement {
    kind: RD_SOURCE_FENCE_PURCHASE,
    sql: SQL_SOURCE_FENCE_PURCHASE,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript `attachment-purchases` RFQ owner witness.
/// The caller binds `[rfqId, companyId, expectedWitness]`.
pub const RD_ATTACHMENT_PURCHASE_RFQ_OWNER: &str =
    "procurement_rd_attachment_purchase_rfq_owner";
const SQL_ATTACHMENT_PURCHASE_RFQ_OWNER: &str =
    "(SELECT (to_jsonb(r)-'version'-'updated_at')::text image FROM procurement_rfqs r WHERE id=? AND company_id=?)=?";
const READ_ATTACHMENT_PURCHASE_RFQ_OWNER: NativeReadStatement = NativeReadStatement {
    kind: RD_ATTACHMENT_PURCHASE_RFQ_OWNER,
    sql: SQL_ATTACHMENT_PURCHASE_RFQ_OWNER,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `attachment-purchases` supplier-bill owner
/// witness. The caller binds `[billId, companyId, expectedWitness]`.
pub const RD_ATTACHMENT_PURCHASE_BILL_OWNER: &str =
    "procurement_rd_attachment_purchase_bill_owner";
const SQL_ATTACHMENT_PURCHASE_BILL_OWNER: &str = r#"(SELECT jsonb_build_object('bill',to_jsonb(r)-'version'-'updated_at','receipts',(SELECT jsonb_agg(jsonb_build_object('binding',to_jsonb(br),'receipt',to_jsonb(f),'order',to_jsonb(o)) ORDER BY br.id) FROM procurement_bill_match_receipts br JOIN commerce_fulfillments f ON f.id=br.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id))::text image FROM procurement_bill_matches r WHERE r.id=? AND r.company_id=? AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency)))=?"#;
const READ_ATTACHMENT_PURCHASE_BILL_OWNER: NativeReadStatement = NativeReadStatement {
    kind: RD_ATTACHMENT_PURCHASE_BILL_OWNER,
    sql: SQL_ATTACHMENT_PURCHASE_BILL_OWNER,
    bind_count: 3,
    scope: "holding",
};

/// Attachment purchase RFQ authority guard (closed rfq scope).
pub const RD_ATTACHMENT_PURCHASE_RFQ_AUTHORITY_GUARD: &str = "procurement_rd_attachment_purchase_rfq_authority_guard";
const SQL_ATTACHMENT_PURCHASE_RFQ_AUTHORITY_GUARD: &str =
    r#"EXISTS(SELECT 1 FROM procurement_rfqs rfq_file_scope WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=rfq_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.purchase')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=rfq_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=rfq_file_scope.department_id)))"#;
const READ_ATTACHMENT_PURCHASE_RFQ_AUTHORITY_GUARD: NativeReadStatement = NativeReadStatement {
    kind: RD_ATTACHMENT_PURCHASE_RFQ_AUTHORITY_GUARD,
    sql: SQL_ATTACHMENT_PURCHASE_RFQ_AUTHORITY_GUARD,
    bind_count: 9,
    scope: "holding",
};

/// Attachment purchase supplier-bill authority guard (closed bill scope).
pub const RD_ATTACHMENT_PURCHASE_BILL_AUTHORITY_GUARD: &str = "procurement_rd_attachment_purchase_bill_authority_guard";
const SQL_ATTACHMENT_PURCHASE_BILL_AUTHORITY_GUARD: &str =
    r#"EXISTS(SELECT 1 FROM procurement_bill_matches rfq_file_scope WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=rfq_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=rfq_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=rfq_file_scope.department_id)))"#;
const READ_ATTACHMENT_PURCHASE_BILL_AUTHORITY_GUARD: NativeReadStatement = NativeReadStatement {
    kind: RD_ATTACHMENT_PURCHASE_BILL_AUTHORITY_GUARD,
    sql: SQL_ATTACHMENT_PURCHASE_BILL_AUTHORITY_GUARD,
    bind_count: 9,
    scope: "holding",
};

/// Operational attachment supplier-bill point version guard.
pub const RD_OPERATIONAL_ATTACHMENT_BILL_VERSION_GUARD: &str = "procurement_rd_operational_attachment_bill_version_guard";
const SQL_OPERATIONAL_ATTACHMENT_BILL_VERSION_GUARD: &str =
    r#"EXISTS(SELECT 1 FROM procurement_bill_matches WHERE id=? AND company_id=? AND version=?)"#;
const READ_OPERATIONAL_ATTACHMENT_BILL_VERSION_GUARD: NativeReadStatement = NativeReadStatement {
    kind: RD_OPERATIONAL_ATTACHMENT_BILL_VERSION_GUARD,
    sql: SQL_OPERATIONAL_ATTACHMENT_BILL_VERSION_GUARD,
    bind_count: 3,
    scope: "holding",
};

/// Service attachment RFQ point version guard.
pub const RD_ATTACHMENT_SERVICE_RFQ_VERSION_GUARD: &str = "procurement_rd_attachment_service_rfq_version_guard";
const SQL_ATTACHMENT_SERVICE_RFQ_VERSION_GUARD: &str =
    r#"EXISTS(SELECT 1 FROM procurement_rfqs WHERE id=? AND company_id=? AND version=?)"#;
const READ_ATTACHMENT_SERVICE_RFQ_VERSION_GUARD: NativeReadStatement = NativeReadStatement {
    kind: RD_ATTACHMENT_SERVICE_RFQ_VERSION_GUARD,
    sql: SQL_ATTACHMENT_SERVICE_RFQ_VERSION_GUARD,
    bind_count: 3,
    scope: "holding",
};

/// RFQ purchase handoff approved employee-request evidence guard.
pub const RD_RFQ_HANDOFF_REQUEST_EVIDENCE_GUARD: &str = "procurement_rd_rfq_handoff_request_evidence_guard";
const SQL_RFQ_HANDOFF_REQUEST_EVIDENCE_GUARD: &str =
    r#"EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","department_id","kind","category","title","description","location","impact","needed_date","items_json","currency","requester_user_id","created_by","parent_request_id","state","team_id","assignee_user_id","routing_json","approval_json","blocked_reason","resolution","purchase_order_id","handover_json","version","evidence_version","created_at","updated_at","engagement_id" FROM employee_requests) e JOIN procurement_request_orders l ON l.request_id=e.id AND l.order_id=? AND l.rfq_id=? WHERE e.id=? AND e.company_id=? AND e.evidence_version=? AND e.items_json=? AND e.approval_json::jsonb->>'decision'='approved')"#;
const READ_RFQ_HANDOFF_REQUEST_EVIDENCE_GUARD: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_HANDOFF_REQUEST_EVIDENCE_GUARD,
    sql: SQL_RFQ_HANDOFF_REQUEST_EVIDENCE_GUARD,
    bind_count: 6,
    scope: "holding",
};

/// RFQ transition approved employee-request evidence guard.
pub const RD_RFQ_REQUEST_APPROVAL_GUARD: &str = "procurement_rd_rfq_request_approval_guard";
const SQL_RFQ_REQUEST_APPROVAL_GUARD: &str =
    r#"EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","department_id","kind","category","title","description","location","impact","needed_date","items_json","currency","requester_user_id","created_by","parent_request_id","state","team_id","assignee_user_id","routing_json","approval_json","blocked_reason","resolution","purchase_order_id","handover_json","version","evidence_version","created_at","updated_at","engagement_id" FROM employee_requests) employee_requests WHERE id=? AND company_id=? AND kind='purchase' AND state='in_progress' AND evidence_version=? AND items_json=? AND approval_json::jsonb->>'decision'='approved')"#;
const READ_RFQ_REQUEST_APPROVAL_GUARD: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_REQUEST_APPROVAL_GUARD,
    sql: SQL_RFQ_REQUEST_APPROVAL_GUARD,
    bind_count: 4,
    scope: "holding",
};

/// Fixed command receipt replay probe used by purchasing command boundaries.
pub const RD_COMMAND_RECEIPT_REPLAY: &str = "procurement_rd_command_receipt_replay";
const SQL_COMMAND_RECEIPT_REPLAY: &str =
    r#"SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"#;
const READ_COMMAND_RECEIPT_REPLAY: NativeReadStatement = NativeReadStatement {
    kind: RD_COMMAND_RECEIPT_REPLAY,
    sql: SQL_COMMAND_RECEIPT_REPLAY,
    bind_count: 4,
    scope: "holding",
};

/// RFQ source employee-request state read.
pub const RD_RFQ_SOURCE_STATE: &str = "procurement_rd_rfq_source_state";
const SQL_RFQ_SOURCE_STATE: &str =
    r#"SELECT state,evidence_version,items_json,approval_json FROM (SELECT "id","company_id","branch_id","department_id","kind","category","title","description","location","impact","needed_date","items_json","currency","requester_user_id","created_by","parent_request_id","state","team_id","assignee_user_id","routing_json","approval_json","blocked_reason","resolution","purchase_order_id","handover_json","version","evidence_version","created_at","updated_at","engagement_id" FROM employee_requests) employee_requests WHERE id=? AND company_id=?"#;
const READ_RFQ_SOURCE_STATE: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_SOURCE_STATE,
    sql: SQL_RFQ_SOURCE_STATE,
    bind_count: 2,
    scope: "holding",
};

/// RFQ workspace rows with request readiness and eligible reviewer count.
pub const RD_RFQ_WORK_ROWS: &str = "procurement_rd_rfq_work_rows";
const SQL_RFQ_WORK_ROWS: &str =
    r#"SELECT r.*,o.recorded_by offer_recorder,CASE WHEN r.request_id IS NULL THEN 1 WHEN EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","department_id","kind","category","title","description","location","impact","needed_date","items_json","currency","requester_user_id","created_by","parent_request_id","state","team_id","assignee_user_id","routing_json","approval_json","blocked_reason","resolution","purchase_order_id","handover_json","version","evidence_version","created_at","updated_at","engagement_id" FROM employee_requests) source WHERE source.id=r.request_id AND source.company_id=r.company_id AND source.state='in_progress' AND source.evidence_version=r.request_evidence_version AND source.items_json=r.request_items_json AND source.approval_json::jsonb->>'decision'='approved') THEN 1 ELSE 0 END source_ready,
 (SELECT count(DISTINCT candidate.user_id) FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) candidate WHERE candidate.company_id=r.company_id AND iam_assignment_active(candidate.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(candidate.role,candidate.company_id,'commerce.purchase') AND (candidate.scope_kind='holding' OR (candidate.scope_kind='branch' AND candidate.scope_node_id=r.branch_id) OR (candidate.scope_kind='department' AND candidate.scope_node_id=r.department_id)) AND (r.status<>'review' OR (iam_role_allows(candidate.role,candidate.company_id,'commerce.approve') AND candidate.user_id<>r.created_by AND candidate.user_id<>COALESCE(r.submitted_by,'') AND candidate.user_id<>COALESCE(o.recorded_by,'') AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","user_id","principal_id","person_id","status","login_policy","connection_id","identity_id","version","emergency_until" FROM iam_members) cm JOIN (SELECT "company_id","user_id","principal_id","person_id","status","login_policy","connection_id","identity_id","version","emergency_until" FROM iam_members) owner ON owner.company_id=cm.company_id AND owner.person_id=cm.person_id WHERE cm.company_id=r.company_id AND cm.user_id=candidate.user_id AND owner.user_id IN(r.created_by,r.submitted_by,o.recorded_by))))) eligible_count
 FROM procurement_rfqs r LEFT JOIN procurement_rfq_offers o ON o.id=r.selected_offer_id WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status NOT IN ('ordered','cancelled') ORDER BY r.needed_date"#;
const READ_RFQ_WORK_ROWS: NativeReadStatement = NativeReadStatement {
    kind: RD_RFQ_WORK_ROWS,
    sql: SQL_RFQ_WORK_ROWS,
    bind_count: 5,
    scope: "holding",
};

/// Purchase request progress supplier-bill aggregate.
pub const RD_PROGRESS_BILLS: &str = "procurement_rd_progress_bills";
const SQL_PROGRESS_BILLS: &str =
    r#"SELECT COUNT(*) bill_count,
             COUNT(*) FILTER (WHERE m.status='posted') posted_count,
             COUNT(m.invoice_id) invoice_count,
             COUNT(*) FILTER (WHERE i.status='paid') paid_count,
             (SELECT COUNT(DISTINCT br.fulfillment_id)
                FROM procurement_bill_match_receipts br
                JOIN procurement_bill_matches covered ON covered.id=br.match_id
               JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) covered_order ON covered_order.id=covered.order_id
               WHERE covered.company_id=? AND (covered_order.id=? OR EXISTS(SELECT 1 FROM procurement_request_orders link WHERE link.request_id=? AND link.order_id=covered_order.id)) AND covered.status<>'returned' AND br.active=TRUE) matched_receipt_count
           FROM procurement_bill_matches m
           LEFT JOIN (SELECT "id","company_id","party_id","kind","invoice_number","invoice_date","due_date","currency","subtotal_minor","tax_minor","total_minor","outstanding_minor","tax_code","debit_account_id","credit_account_id","source_type","source_id","status","journal_id","version","created_by","approved_by","posted_at","created_at","updated_at","tax_account_id","fx_rate_micros","base_total_minor","base_outstanding_minor","line_mode","line_revision" FROM finance_invoices) i ON i.id=m.invoice_id AND i.company_id=m.company_id
           JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) matched_order ON matched_order.id=m.order_id
           WHERE m.company_id=? AND (matched_order.id=? OR EXISTS(SELECT 1 FROM procurement_request_orders link WHERE link.request_id=? AND link.order_id=matched_order.id)) AND m.status<>'returned'"#;
const READ_PROGRESS_BILLS: NativeReadStatement = NativeReadStatement {
    kind: RD_PROGRESS_BILLS,
    sql: SQL_PROGRESS_BILLS,
    bind_count: 6,
    scope: "holding",
};

/// Purchase request progress supplier-payment aggregate.
pub const RD_PROGRESS_PAYMENTS: &str = "procurement_rd_progress_payments";
const SQL_PROGRESS_PAYMENTS: &str =
    r#"SELECT COUNT(*) instruction_count,
             COUNT(*) FILTER (WHERE s.status='confirmed') confirmed_count,
             MIN(s.batch_id) batch_id
           FROM (SELECT "id","batch_id","invoice_id","invoice_version","amount_minor","beneficiary_name","beneficiary_account","status","evidence","resolved_by","bank_reference","payment_id","bank_transaction_id","version","created_at","updated_at" FROM finance_supplier_instructions) s
           JOIN procurement_bill_matches m ON m.invoice_id=s.invoice_id
           JOIN (SELECT "id","company_id","party_id","kind","invoice_number","invoice_date","due_date","currency","subtotal_minor","tax_minor","total_minor","outstanding_minor","tax_code","debit_account_id","credit_account_id","source_type","source_id","status","journal_id","version","created_by","approved_by","posted_at","created_at","updated_at","tax_account_id","fx_rate_micros","base_total_minor","base_outstanding_minor","line_mode","line_revision" FROM finance_invoices) i ON i.id=m.invoice_id AND i.company_id=m.company_id
           JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) paid_order ON paid_order.id=m.order_id
           WHERE m.company_id=? AND (paid_order.id=? OR EXISTS(SELECT 1 FROM procurement_request_orders link WHERE link.request_id=? AND link.order_id=paid_order.id)) AND s.status<>'cancelled'"#;
const READ_PROGRESS_PAYMENTS: NativeReadStatement = NativeReadStatement {
    kind: RD_PROGRESS_PAYMENTS,
    sql: SQL_PROGRESS_PAYMENTS,
    bind_count: 3,
    scope: "holding",
};

/// Supplier-bill point read with fulfillment and invoice status.
pub const RD_SUPPLIER_BILL_POINT: &str = "procurement_rd_supplier_bill_point";
const SQL_SUPPLIER_BILL_POINT: &str =
    r#"
    SELECT m.*,p.name supplier_name,o.number order_number,f.version fulfillment_version,
      i.status invoice_status,i.created_by invoice_created_by,i.version invoice_version,
      (SELECT count(*) FROM procurement_bill_match_receipts br WHERE br.match_id=m.id) receipt_count
    FROM procurement_bill_matches m
    JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=m.supplier_id
    JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=m.order_id
    JOIN (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f ON f.id=m.fulfillment_id
    LEFT JOIN (SELECT "id","company_id","party_id","kind","invoice_number","invoice_date","due_date","currency","subtotal_minor","tax_minor","total_minor","outstanding_minor","tax_code","debit_account_id","credit_account_id","source_type","source_id","status","journal_id","version","created_by","approved_by","posted_at","created_at","updated_at","tax_account_id","fx_rate_micros","base_total_minor","base_outstanding_minor","line_mode","line_revision" FROM finance_invoices) i ON i.id=m.invoice_id
    WHERE m.id=? AND m.company_id=? AND (?::text IS NULL OR m.branch_id=?) AND (?::text IS NULL OR m.department_id=?)
  "#;
const READ_SUPPLIER_BILL_POINT: NativeReadStatement = NativeReadStatement {
    kind: RD_SUPPLIER_BILL_POINT,
    sql: SQL_SUPPLIER_BILL_POINT,
    bind_count: 6,
    scope: "holding",
};

/// Supplier-bill workspace list with receipt ids and confirmed owner.
pub const RD_SUPPLIER_BILL_WORKSPACE: &str = "procurement_rd_supplier_bill_workspace";
const SQL_SUPPLIER_BILL_WORKSPACE: &str =
    r#"
    SELECT m.*,p.name supplier_name,o.number order_number,
      COALESCE((SELECT json_agg(br.fulfillment_id ORDER BY f.fulfillment_date,f.id)::text
        FROM procurement_bill_match_receipts br JOIN (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f ON f.id=br.fulfillment_id
        WHERE br.match_id=m.id),'[]') receipt_ids_json,
      (SELECT count(*) FROM procurement_bill_match_receipts br WHERE br.match_id=m.id) receipt_count
    FROM procurement_bill_matches m
    JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=m.supplier_id
    JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=m.order_id
    WHERE m.company_id=? AND (?::text IS NULL OR m.branch_id=?) AND (?::text IS NULL OR m.department_id=?) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=m.fulfillment_id AND primary_receipt.order_id=m.order_id AND primary_order.company_id=m.company_id AND primary_order.kind='purchase' AND primary_order.party_id=m.supplier_id AND primary_order.currency=m.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=m.id AND br.fulfillment_id=m.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=m.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>m.company_id OR o.party_id<>m.supplier_id OR o.currency<>m.currency)) ORDER BY m.updated_at DESC
  "#;
const READ_SUPPLIER_BILL_WORKSPACE: NativeReadStatement = NativeReadStatement {
    kind: RD_SUPPLIER_BILL_WORKSPACE,
    sql: SQL_SUPPLIER_BILL_WORKSPACE,
    bind_count: 5,
    scope: "holding",
};

/// Supplier-bill capture options from unreferenced posted purchase receipts.
pub const RD_SUPPLIER_BILL_CAPTURE_OPTIONS: &str = "procurement_rd_supplier_bill_capture_options";
const SQL_SUPPLIER_BILL_CAPTURE_OPTIONS: &str =
    r#"
    SELECT f.*,o.number order_number,o.party_id supplier_id,o.currency order_currency,
      o.branch_id,o.department_id,p.name supplier_name,j.status stock_journal_status,
      j.currency journal_currency,j.chart_id journal_chart_id
    FROM (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f
    JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=f.order_id AND o.company_id=? AND o.kind='purchase'
    JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=o.party_id
    JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=f.journal_id AND j.status='posted'
    WHERE f.invoice_id IS NULL
      AND (?::text IS NULL OR o.branch_id=?)
      AND (?::text IS NULL OR o.department_id=?)
      AND NOT EXISTS (
        SELECT 1 FROM procurement_bill_match_receipts br
        WHERE br.fulfillment_id=f.id AND br.active=TRUE
      )
    ORDER BY p.name,o.number,f.fulfillment_date,f.id
  "#;
const READ_SUPPLIER_BILL_CAPTURE_OPTIONS: NativeReadStatement = NativeReadStatement {
    kind: RD_SUPPLIER_BILL_CAPTURE_OPTIONS,
    sql: SQL_SUPPLIER_BILL_CAPTURE_OPTIONS,
    bind_count: 5,
    scope: "holding",
};

/// Supplier-bill detail matched lines.
pub const RD_SUPPLIER_BILL_DETAIL_LINES: &str = "procurement_rd_supplier_bill_detail_lines";
const SQL_SUPPLIER_BILL_DETAIL_LINES: &str =
    r#"
      SELECT l.*,ol.description,fl.fulfillment_id,f.number receipt_number,f.fulfillment_date,o.number order_number
      FROM procurement_bill_match_lines l
      JOIN (SELECT "id","fulfillment_id","order_line_id","quantity_milli","value_minor","subtotal_minor","tax_minor","stock_currency" FROM commerce_fulfillment_lines) fl ON fl.id=l.fulfillment_line_id
      JOIN (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f ON f.id=fl.fulfillment_id
      JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=f.order_id
      JOIN (SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps" FROM commerce_order_lines) ol ON ol.id=fl.order_line_id
      WHERE l.match_id=? ORDER BY f.fulfillment_date,f.id,ol.ordinal
    "#;
const READ_SUPPLIER_BILL_DETAIL_LINES: NativeReadStatement = NativeReadStatement {
    kind: RD_SUPPLIER_BILL_DETAIL_LINES,
    sql: SQL_SUPPLIER_BILL_DETAIL_LINES,
    bind_count: 1,
    scope: "holding",
};

/// Supplier-bill variance expense account picker.
pub const RD_SUPPLIER_BILL_EXPENSE_ACCOUNTS: &str = "procurement_rd_supplier_bill_expense_accounts";
const SQL_SUPPLIER_BILL_EXPENSE_ACCOUNTS: &str =
    r#"SELECT a.id,a.code,a.name FROM (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) a JOIN (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c ON c.id=a.chart_id AND c.company_id=a.company_id WHERE a.company_id=? AND a.chart_id=? AND a.currency=c.base_currency AND a.category='expense' AND a.status='active' ORDER BY a.code"#;
const READ_SUPPLIER_BILL_EXPENSE_ACCOUNTS: NativeReadStatement = NativeReadStatement {
    kind: RD_SUPPLIER_BILL_EXPENSE_ACCOUNTS,
    sql: SQL_SUPPLIER_BILL_EXPENSE_ACCOUNTS,
    bind_count: 2,
    scope: "holding",
};

/// Supplier-bill work eligible independent reviewer count.
pub const RD_SUPPLIER_BILL_WORK_ELIGIBLE: &str = "procurement_rd_supplier_bill_work_eligible";
const SQL_SUPPLIER_BILL_WORK_ELIGIBLE: &str =
    r#"SELECT count(DISTINCT c.user_id) n FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) c WHERE c.company_id=? AND iam_assignment_active(c.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(c.role,c.company_id,'finance.write') AND iam_role_allows(c.role,c.company_id,'finance.approve') AND (c.scope_kind='holding' OR (c.scope_kind='branch' AND c.scope_node_id=?) OR (c.scope_kind='department' AND c.scope_node_id=?)) AND c.user_id<>? AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","user_id","principal_id","person_id","status","login_policy","connection_id","identity_id","version","emergency_until" FROM iam_members) cm JOIN (SELECT "company_id","user_id","principal_id","person_id","status","login_policy","connection_id","identity_id","version","emergency_until" FROM iam_members) creator ON creator.company_id=cm.company_id AND creator.person_id=cm.person_id WHERE cm.company_id=c.company_id AND cm.user_id=c.user_id AND creator.user_id=?)"#;
const READ_SUPPLIER_BILL_WORK_ELIGIBLE: NativeReadStatement = NativeReadStatement {
    kind: RD_SUPPLIER_BILL_WORK_ELIGIBLE,
    sql: SQL_SUPPLIER_BILL_WORK_ELIGIBLE,
    bind_count: 5,
    scope: "holding",
};

/// Supplier-promise purchase order source with supplier name.
pub const RD_PROMISE_ORDER: &str = "procurement_rd_promise_order";
const SQL_PROMISE_ORDER: &str =
    r#"SELECT o.*,p.name supplier_name FROM (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=o.party_id WHERE o.id=? AND o.kind='purchase' AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?)"#;
const READ_PROMISE_ORDER: NativeReadStatement = NativeReadStatement {
    kind: RD_PROMISE_ORDER,
    sql: SQL_PROMISE_ORDER,
    bind_count: 6,
    scope: "holding",
};

/// Supplier-promise detail source order lines.
pub const RD_PROMISE_DETAIL_LINES: &str = "procurement_rd_promise_detail_lines";
const SQL_PROMISE_DETAIL_LINES: &str =
    r#"SELECT l.*,p.sku FROM (SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps" FROM commerce_order_lines) l JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=l.product_id WHERE l.order_id=? ORDER BY l.ordinal"#;
const READ_PROMISE_DETAIL_LINES: NativeReadStatement = NativeReadStatement {
    kind: RD_PROMISE_DETAIL_LINES,
    sql: SQL_PROMISE_DETAIL_LINES,
    bind_count: 1,
    scope: "holding",
};

/// Supplier-promise workspace order rows with open-promise witnesses.
pub const RD_PROMISE_WORK_ROWS: &str = "procurement_rd_promise_work_rows";
const SQL_PROMISE_WORK_ROWS: &str =
    r#"SELECT o.*,COALESCE((SELECT min(p.promised_date) FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id WHERE h.order_id=o.id AND p.remaining_milli>0),o.due_date) followup_date,
 (SELECT COALESCE(SUM(l.quantity_milli-l.fulfilled_milli),0) FROM (SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps" FROM commerce_order_lines) l WHERE l.order_id=o.id) outstanding,
 (SELECT COALESCE(SUM(p.remaining_milli),0) FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id WHERE h.order_id=o.id) promised,
 (SELECT count(DISTINCT a.user_id) FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.company_id=o.company_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.purchase') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=o.department_id))) candidates
 FROM (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o WHERE o.kind='purchase' AND o.state IN ('confirmed','partially_fulfilled') AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) ORDER BY o.due_date,o.id"#;
const READ_PROMISE_WORK_ROWS: NativeReadStatement = NativeReadStatement {
    kind: RD_PROMISE_WORK_ROWS,
    sql: SQL_PROMISE_WORK_ROWS,
    bind_count: 5,
    scope: "holding",
};

/// Native successor of the supplier-bill receipt line id-list read.
pub const RD_SUPPLIER_BILL_RECEIPT_LINES: &str = "procurement_rd_supplier_bill_receipt_lines";
const SQL_SUPPLIER_BILL_RECEIPT_LINES: &str = r#"SELECT fl.*,ol.product_id,ol.description,p.sku,p.unit,p.tracking_mode FROM (SELECT "id","fulfillment_id","order_line_id","quantity_milli","value_minor","subtotal_minor","tax_minor","stock_currency" FROM commerce_fulfillment_lines) fl JOIN (SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps" FROM commerce_order_lines) ol ON ol.id=fl.order_line_id JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=ol.product_id WHERE fl.fulfillment_id = ANY(string_to_array(?::text,',')) ORDER BY fl.fulfillment_id,ol.ordinal"#;
const READ_SUPPLIER_BILL_RECEIPT_LINES: NativeReadStatement = NativeReadStatement { kind: RD_SUPPLIER_BILL_RECEIPT_LINES, sql: SQL_SUPPLIER_BILL_RECEIPT_LINES, bind_count: 1, scope: "holding" };

/// Native successor of the record-purchases scoped RFQ workspace authorization read (`sourceScopeExists(false, scope.where)` with the commerce.read scope, purchased=false). Same exact statement and `[id, companyId, branchId, branchId, departmentId, departmentId, assignmentId, userId, role]` binds.
pub const RD_RECORD_RFQ_SCOPED: &str = "procurement_rd_record_rfq_scoped";
const SQL_RECORD_RFQ_SCOPED: &str = r#"SELECT 1 FROM procurement_rfqs r WHERE r.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND TRUE"#;
const READ_RECORD_RFQ_SCOPED: NativeReadStatement = NativeReadStatement {
    kind: RD_RECORD_RFQ_SCOPED,
    sql: SQL_RECORD_RFQ_SCOPED,
    bind_count: 9,
    scope: "holding",
};

/// Native successor of the same record-purchases RFQ authorization read when the actor lacks commerce.read (scope.where='FALSE'). Same `[id]` bind.
pub const RD_RECORD_RFQ_DENIED: &str = "procurement_rd_record_rfq_denied";
const SQL_RECORD_RFQ_DENIED: &str = r#"SELECT 1 FROM procurement_rfqs r WHERE r.id=? AND FALSE"#;
const READ_RECORD_RFQ_DENIED: NativeReadStatement = NativeReadStatement {
    kind: RD_RECORD_RFQ_DENIED,
    sql: SQL_RECORD_RFQ_DENIED,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the record-purchases scoped supplier-bill workspace authorization read (`sourceScopeExists(true, scope.where)` with the finance.read scope plus the supplier-bill owner predicate, purchased=false). Same exact statement and binds as the RFQ scoped kind.
pub const RD_RECORD_BILL_SCOPED: &str = "procurement_rd_record_bill_scoped";
const SQL_RECORD_BILL_SCOPED: &str = r#"SELECT 1 FROM procurement_bill_matches r WHERE r.id=? AND (r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND TRUE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency))"#;
const READ_RECORD_BILL_SCOPED: NativeReadStatement = NativeReadStatement {
    kind: RD_RECORD_BILL_SCOPED,
    sql: SQL_RECORD_BILL_SCOPED,
    bind_count: 9,
    scope: "holding",
};

/// Native successor of the same record-purchases supplier-bill authorization read when the actor lacks finance.read (scope.where='(FALSE) AND <owner predicate>'). Same `[id]` bind.
pub const RD_RECORD_BILL_DENIED: &str = "procurement_rd_record_bill_denied";
const SQL_RECORD_BILL_DENIED: &str = r#"SELECT 1 FROM procurement_bill_matches r WHERE r.id=? AND (FALSE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency))"#;
const READ_RECORD_BILL_DENIED: NativeReadStatement = NativeReadStatement {
    kind: RD_RECORD_BILL_DENIED,
    sql: SQL_RECORD_BILL_DENIED,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the purchases assignment-scope probe for commerce.read (`assignmentScopeProbe("procurement_scope", permission)`). Same `[assignmentId, userId, role, company_id, branch_id, department_id]` binds.
pub const RD_PURCHASE_SCOPE_COMMERCE_READ: &str = "procurement_rd_purchase_scope_commerce_read";
const SQL_PURCHASE_SCOPE_COMMERCE_READ: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) procurement_scope"#;
const READ_PURCHASE_SCOPE_COMMERCE_READ: NativeReadStatement = NativeReadStatement {
    kind: RD_PURCHASE_SCOPE_COMMERCE_READ,
    sql: SQL_PURCHASE_SCOPE_COMMERCE_READ,
    bind_count: 6,
    scope: "holding",
};

/// Native successor of the purchases assignment-scope probe for commerce.purchase. Same binds as the commerce.read probe kind.
pub const RD_PURCHASE_SCOPE_COMMERCE_PURCHASE: &str = "procurement_rd_purchase_scope_commerce_purchase";
const SQL_PURCHASE_SCOPE_COMMERCE_PURCHASE: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.purchase')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) procurement_scope"#;
const READ_PURCHASE_SCOPE_COMMERCE_PURCHASE: NativeReadStatement = NativeReadStatement {
    kind: RD_PURCHASE_SCOPE_COMMERCE_PURCHASE,
    sql: SQL_PURCHASE_SCOPE_COMMERCE_PURCHASE,
    bind_count: 6,
    scope: "holding",
};

/// Native successor of the purchases assignment-scope probe for commerce.approve. Same binds as the commerce.read probe kind.
pub const RD_PURCHASE_SCOPE_COMMERCE_APPROVE: &str = "procurement_rd_purchase_scope_commerce_approve";
const SQL_PURCHASE_SCOPE_COMMERCE_APPROVE: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) procurement_scope"#;
const READ_PURCHASE_SCOPE_COMMERCE_APPROVE: NativeReadStatement = NativeReadStatement {
    kind: RD_PURCHASE_SCOPE_COMMERCE_APPROVE,
    sql: SQL_PURCHASE_SCOPE_COMMERCE_APPROVE,
    bind_count: 6,
    scope: "holding",
};

/// Native successor of the calendar supplier-promises facts (`calendar-supplier-promises-facts.ts`) read in the disabled scope mode. Same positional binds as the retired TypeScript literal.
pub const RD_CALENDAR_SUPPLIER_PROMISES_DISABLED: &str = "procurement_rd_calendar_supplier_promises_disabled";
const SQL_CALENDAR_SUPPLIER_PROMISES_DISABLED: &str = r#"SELECT p.id,h.order_id,o.number,p.promised_date,p.remaining_milli,p.description,o.version,o.branch_id,o.department_id FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=h.order_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND p.remaining_milli>0 AND p.promised_date>=? AND p.promised_date<? AND (?='team' OR h.recorded_by=? OR o.created_by=?) AND (?::text IS NULL OR h.recorded_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=o.company_id)) AND (?='' OR o.number ILIKE '%'||?||'%' OR p.description ILIKE '%'||?||'%') AND TRUE ORDER BY p.id LIMIT ?"#;
const READ_CALENDAR_SUPPLIER_PROMISES_DISABLED: NativeReadStatement = NativeReadStatement {
    kind: RD_CALENDAR_SUPPLIER_PROMISES_DISABLED,
    sql: SQL_CALENDAR_SUPPLIER_PROMISES_DISABLED,
    bind_count: 17,
    scope: "holding",
};

/// Native successor of the calendar supplier-promises facts (`calendar-supplier-promises-facts.ts`) read in the denied scope mode. Same positional binds as the retired TypeScript literal.
pub const RD_CALENDAR_SUPPLIER_PROMISES_DENIED: &str = "procurement_rd_calendar_supplier_promises_denied";
const SQL_CALENDAR_SUPPLIER_PROMISES_DENIED: &str = r#"SELECT p.id,h.order_id,o.number,p.promised_date,p.remaining_milli,p.description,o.version,o.branch_id,o.department_id FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=h.order_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND p.remaining_milli>0 AND p.promised_date>=? AND p.promised_date<? AND (?='team' OR h.recorded_by=? OR o.created_by=?) AND (?::text IS NULL OR h.recorded_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=o.company_id)) AND (?='' OR o.number ILIKE '%'||?||'%' OR p.description ILIKE '%'||?||'%') AND FALSE ORDER BY p.id LIMIT ?"#;
const READ_CALENDAR_SUPPLIER_PROMISES_DENIED: NativeReadStatement = NativeReadStatement {
    kind: RD_CALENDAR_SUPPLIER_PROMISES_DENIED,
    sql: SQL_CALENDAR_SUPPLIER_PROMISES_DENIED,
    bind_count: 17,
    scope: "holding",
};

/// Native successor of the calendar supplier-promises facts (`calendar-supplier-promises-facts.ts`) read in the shadow scope mode. Same positional binds as the retired TypeScript literal.
pub const RD_CALENDAR_SUPPLIER_PROMISES_SHADOW: &str = "procurement_rd_calendar_supplier_promises_shadow";
const SQL_CALENDAR_SUPPLIER_PROMISES_SHADOW: &str = r#"SELECT p.id,h.order_id,o.number,p.promised_date,p.remaining_milli,p.description,o.version,o.branch_id,o.department_id FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=h.order_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND p.remaining_milli>0 AND p.promised_date>=? AND p.promised_date<? AND (?='team' OR h.recorded_by=? OR o.created_by=?) AND (?::text IS NULL OR h.recorded_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=o.company_id)) AND (?='' OR o.number ILIKE '%'||?||'%' OR p.description ILIKE '%'||?||'%') AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=o.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=o.branch_id OR g.scope_kind='department' AND g.scope_node_id=o.department_id)) AND TRUE ORDER BY p.id LIMIT ?"#;
const READ_CALENDAR_SUPPLIER_PROMISES_SHADOW: NativeReadStatement = NativeReadStatement {
    kind: RD_CALENDAR_SUPPLIER_PROMISES_SHADOW,
    sql: SQL_CALENDAR_SUPPLIER_PROMISES_SHADOW,
    bind_count: 25,
    scope: "holding",
};

/// Native successor of the calendar supplier-promises facts (`calendar-supplier-promises-facts.ts`) read in the enforced scope mode. Same positional binds as the retired TypeScript literal.
pub const RD_CALENDAR_SUPPLIER_PROMISES_ENFORCED: &str = "procurement_rd_calendar_supplier_promises_enforced";
const SQL_CALENDAR_SUPPLIER_PROMISES_ENFORCED: &str = r#"SELECT p.id,h.order_id,o.number,p.promised_date,p.remaining_milli,p.description,o.version,o.branch_id,o.department_id FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=h.order_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND p.remaining_milli>0 AND p.promised_date>=? AND p.promised_date<? AND (?='team' OR h.recorded_by=? OR o.created_by=?) AND (?::text IS NULL OR h.recorded_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=o.company_id)) AND (?='' OR o.number ILIKE '%'||?||'%' OR p.description ILIKE '%'||?||'%') AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=o.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=o.branch_id OR g.scope_kind='department' AND g.scope_node_id=o.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=o.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=o.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))) ORDER BY p.id LIMIT ?"#;
const READ_CALENDAR_SUPPLIER_PROMISES_ENFORCED: NativeReadStatement = NativeReadStatement {
    kind: RD_CALENDAR_SUPPLIER_PROMISES_ENFORCED,
    sql: SQL_CALENDAR_SUPPLIER_PROMISES_ENFORCED,
    bind_count: 25,
    scope: "holding",
};

/// Native successor of the calendar supplier-bills facts (`calendar-supplier-bills-facts.ts`) read in the disabled scope mode. Same positional binds as the retired TypeScript literal.
pub const RD_CALENDAR_SUPPLIER_BILLS_DISABLED: &str = "procurement_rd_calendar_supplier_bills_disabled";
const SQL_CALENDAR_SUPPLIER_BILLS_DISABLED: &str = r#"SELECT r.* FROM procurement_bill_matches r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND (r.status IN ('review','approved') OR (r.status='returned' AND r.id=(SELECT latest.id FROM procurement_bill_matches latest WHERE latest.fulfillment_id=r.fulfillment_id ORDER BY (latest.status<>'returned') DESC,latest.created_at DESC,latest.id DESC LIMIT 1))) AND r.due_date>=? AND r.due_date<? AND (?='team' OR r.created_by=? OR r.reviewed_by=?) AND (?::text IS NULL OR r.created_by IN(SELECT user_id FROM hr_people WHERE id=? AND company_id=r.company_id)) AND (?='' OR r.reference ILIKE '%'||?||'%') AND TRUE ORDER BY r.due_date,r.id LIMIT ?"#;
const READ_CALENDAR_SUPPLIER_BILLS_DISABLED: NativeReadStatement = NativeReadStatement {
    kind: RD_CALENDAR_SUPPLIER_BILLS_DISABLED,
    sql: SQL_CALENDAR_SUPPLIER_BILLS_DISABLED,
    bind_count: 16,
    scope: "holding",
};

/// Native successor of the calendar supplier-bills facts (`calendar-supplier-bills-facts.ts`) read in the denied scope mode. Same positional binds as the retired TypeScript literal.
pub const RD_CALENDAR_SUPPLIER_BILLS_DENIED: &str = "procurement_rd_calendar_supplier_bills_denied";
const SQL_CALENDAR_SUPPLIER_BILLS_DENIED: &str = r#"SELECT r.* FROM procurement_bill_matches r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND (r.status IN ('review','approved') OR (r.status='returned' AND r.id=(SELECT latest.id FROM procurement_bill_matches latest WHERE latest.fulfillment_id=r.fulfillment_id ORDER BY (latest.status<>'returned') DESC,latest.created_at DESC,latest.id DESC LIMIT 1))) AND r.due_date>=? AND r.due_date<? AND (?='team' OR r.created_by=? OR r.reviewed_by=?) AND (?::text IS NULL OR r.created_by IN(SELECT user_id FROM hr_people WHERE id=? AND company_id=r.company_id)) AND (?='' OR r.reference ILIKE '%'||?||'%') AND (FALSE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency)) ORDER BY r.due_date,r.id LIMIT ?"#;
const READ_CALENDAR_SUPPLIER_BILLS_DENIED: NativeReadStatement = NativeReadStatement {
    kind: RD_CALENDAR_SUPPLIER_BILLS_DENIED,
    sql: SQL_CALENDAR_SUPPLIER_BILLS_DENIED,
    bind_count: 16,
    scope: "holding",
};

/// Native successor of the calendar supplier-bills facts (`calendar-supplier-bills-facts.ts`) read in the shadow scope mode. Same positional binds as the retired TypeScript literal.
pub const RD_CALENDAR_SUPPLIER_BILLS_SHADOW: &str = "procurement_rd_calendar_supplier_bills_shadow";
const SQL_CALENDAR_SUPPLIER_BILLS_SHADOW: &str = r#"SELECT r.* FROM procurement_bill_matches r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND (r.status IN ('review','approved') OR (r.status='returned' AND r.id=(SELECT latest.id FROM procurement_bill_matches latest WHERE latest.fulfillment_id=r.fulfillment_id ORDER BY (latest.status<>'returned') DESC,latest.created_at DESC,latest.id DESC LIMIT 1))) AND r.due_date>=? AND r.due_date<? AND (?='team' OR r.created_by=? OR r.reviewed_by=?) AND (?::text IS NULL OR r.created_by IN(SELECT user_id FROM hr_people WHERE id=? AND company_id=r.company_id)) AND (?='' OR r.reference ILIKE '%'||?||'%') AND (r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND TRUE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency)) ORDER BY r.due_date,r.id LIMIT ?"#;
const READ_CALENDAR_SUPPLIER_BILLS_SHADOW: NativeReadStatement = NativeReadStatement {
    kind: RD_CALENDAR_SUPPLIER_BILLS_SHADOW,
    sql: SQL_CALENDAR_SUPPLIER_BILLS_SHADOW,
    bind_count: 24,
    scope: "holding",
};

/// Native successor of the calendar supplier-bills facts (`calendar-supplier-bills-facts.ts`) read in the enforced scope mode. Same positional binds as the retired TypeScript literal.
pub const RD_CALENDAR_SUPPLIER_BILLS_ENFORCED: &str = "procurement_rd_calendar_supplier_bills_enforced";
const SQL_CALENDAR_SUPPLIER_BILLS_ENFORCED: &str = r#"SELECT r.* FROM procurement_bill_matches r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND (r.status IN ('review','approved') OR (r.status='returned' AND r.id=(SELECT latest.id FROM procurement_bill_matches latest WHERE latest.fulfillment_id=r.fulfillment_id ORDER BY (latest.status<>'returned') DESC,latest.created_at DESC,latest.id DESC LIMIT 1))) AND r.due_date>=? AND r.due_date<? AND (?='team' OR r.created_by=? OR r.reviewed_by=?) AND (?::text IS NULL OR r.created_by IN(SELECT user_id FROM hr_people WHERE id=? AND company_id=r.company_id)) AND (?='' OR r.reference ILIKE '%'||?||'%') AND (r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=r.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=r.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency)) ORDER BY r.due_date,r.id LIMIT ?"#;
const READ_CALENDAR_SUPPLIER_BILLS_ENFORCED: NativeReadStatement = NativeReadStatement {
    kind: RD_CALENDAR_SUPPLIER_BILLS_ENFORCED,
    sql: SQL_CALENDAR_SUPPLIER_BILLS_ENFORCED,
    bind_count: 24,
    scope: "holding",
};

/// Native successor of the calendar procurement-RFQs facts (`calendar-procurement-rfqs-facts.ts`) read in the disabled scope mode. Same positional binds as the retired TypeScript literal.
pub const RD_CALENDAR_PROCUREMENT_RFQS_DISABLED: &str = "procurement_rd_calendar_procurement_rfqs_disabled";
const SQL_CALENDAR_PROCUREMENT_RFQS_DISABLED: &str = r#"SELECT r.* FROM procurement_rfqs r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND r.status NOT IN ('ordered','cancelled') AND r.needed_date>=? AND r.needed_date<? AND (?='team' OR r.created_by=? OR r.submitted_by=? OR r.approved_by=?) AND (?::text IS NULL OR r.created_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=r.company_id)) AND (?='' OR r.title ILIKE '%'||?||'%') AND TRUE ORDER BY r.needed_date,r.id LIMIT ?"#;
const READ_CALENDAR_PROCUREMENT_RFQS_DISABLED: NativeReadStatement = NativeReadStatement {
    kind: RD_CALENDAR_PROCUREMENT_RFQS_DISABLED,
    sql: SQL_CALENDAR_PROCUREMENT_RFQS_DISABLED,
    bind_count: 17,
    scope: "holding",
};

/// Native successor of the calendar procurement-RFQs facts (`calendar-procurement-rfqs-facts.ts`) read in the denied scope mode. Same positional binds as the retired TypeScript literal.
pub const RD_CALENDAR_PROCUREMENT_RFQS_DENIED: &str = "procurement_rd_calendar_procurement_rfqs_denied";
const SQL_CALENDAR_PROCUREMENT_RFQS_DENIED: &str = r#"SELECT r.* FROM procurement_rfqs r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND r.status NOT IN ('ordered','cancelled') AND r.needed_date>=? AND r.needed_date<? AND (?='team' OR r.created_by=? OR r.submitted_by=? OR r.approved_by=?) AND (?::text IS NULL OR r.created_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=r.company_id)) AND (?='' OR r.title ILIKE '%'||?||'%') AND FALSE ORDER BY r.needed_date,r.id LIMIT ?"#;
const READ_CALENDAR_PROCUREMENT_RFQS_DENIED: NativeReadStatement = NativeReadStatement {
    kind: RD_CALENDAR_PROCUREMENT_RFQS_DENIED,
    sql: SQL_CALENDAR_PROCUREMENT_RFQS_DENIED,
    bind_count: 17,
    scope: "holding",
};

/// Native successor of the calendar procurement-RFQs facts (`calendar-procurement-rfqs-facts.ts`) read in the shadow scope mode. Same positional binds as the retired TypeScript literal.
pub const RD_CALENDAR_PROCUREMENT_RFQS_SHADOW: &str = "procurement_rd_calendar_procurement_rfqs_shadow";
const SQL_CALENDAR_PROCUREMENT_RFQS_SHADOW: &str = r#"SELECT r.* FROM procurement_rfqs r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND r.status NOT IN ('ordered','cancelled') AND r.needed_date>=? AND r.needed_date<? AND (?='team' OR r.created_by=? OR r.submitted_by=? OR r.approved_by=?) AND (?::text IS NULL OR r.created_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=r.company_id)) AND (?='' OR r.title ILIKE '%'||?||'%') AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND TRUE ORDER BY r.needed_date,r.id LIMIT ?"#;
const READ_CALENDAR_PROCUREMENT_RFQS_SHADOW: NativeReadStatement = NativeReadStatement {
    kind: RD_CALENDAR_PROCUREMENT_RFQS_SHADOW,
    sql: SQL_CALENDAR_PROCUREMENT_RFQS_SHADOW,
    bind_count: 25,
    scope: "holding",
};

/// Native successor of the calendar procurement-RFQs facts (`calendar-procurement-rfqs-facts.ts`) read in the enforced scope mode. Same positional binds as the retired TypeScript literal.
pub const RD_CALENDAR_PROCUREMENT_RFQS_ENFORCED: &str = "procurement_rd_calendar_procurement_rfqs_enforced";
const SQL_CALENDAR_PROCUREMENT_RFQS_ENFORCED: &str = r#"SELECT r.* FROM procurement_rfqs r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND r.status NOT IN ('ordered','cancelled') AND r.needed_date>=? AND r.needed_date<? AND (?='team' OR r.created_by=? OR r.submitted_by=? OR r.approved_by=?) AND (?::text IS NULL OR r.created_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=r.company_id)) AND (?='' OR r.title ILIKE '%'||?||'%') AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=r.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=r.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))) ORDER BY r.needed_date,r.id LIMIT ?"#;
const READ_CALENDAR_PROCUREMENT_RFQS_ENFORCED: NativeReadStatement = NativeReadStatement {
    kind: RD_CALENDAR_PROCUREMENT_RFQS_ENFORCED,
    sql: SQL_CALENDAR_PROCUREMENT_RFQS_ENFORCED,
    bind_count: 25,
    scope: "holding",
};

/// Native successor of the supply package-obligations facts read (`package-obligations.ts`). Same `[companyId]` bind.
pub const RD_SUPPLY_PACKAGE_OBLIGATIONS: &str = "procurement_rd_supply_package_obligations";
const SQL_SUPPLY_PACKAGE_OBLIGATIONS: &str = r#"WITH scope AS(SELECT ?::text company_id),orders AS MATERIALIZED(SELECT o.* FROM (SELECT * FROM commerce_orders WHERE kind='purchase') o,scope WHERE o.company_id=scope.company_id)
 SELECT 'rfq' kind,r.id,(jsonb_build_object('record',to_jsonb(r),
 'lines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_lines line WHERE line.rfq_id=r.id),
 'offers',(SELECT jsonb_agg(to_jsonb(offer) ORDER BY offer.id) FROM procurement_rfq_offers offer WHERE offer.rfq_id=r.id),
 'offerLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_offer_lines line JOIN procurement_rfq_offers offer ON offer.id=line.offer_id WHERE offer.rfq_id=r.id),
 'events',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM procurement_rfq_events event WHERE event.rfq_id=r.id),
 'handoffs',(SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.request_id,binding.order_id) FROM procurement_request_orders binding WHERE binding.rfq_id=r.id)))::text fact,r.status NOT IN ('ordered','cancelled') OR NOT EXISTS
 (SELECT 1 FROM procurement_rfq_events event JOIN command_receipts command ON event.id='rfq-event-'||command.command_id
  WHERE event.rfq_id=r.id AND event.version<=r.version AND command.authority_json::jsonb->>'companyId'=r.company_id
  AND EXISTS(WITH RECURSIVE versions(version) AS(SELECT event.version UNION SELECT binding.next_version FROM versions
   JOIN (SELECT source.company_id,source.target_type,source.target_id,
 source.expected_target_version previous_version,source.expected_target_version+1 next_version,
 command.command_id,to_jsonb(event) event_image,to_jsonb(source) set_image
 FROM attachment_sets source JOIN attachment_events event ON event.company_id=source.company_id AND event.set_id=source.id AND event.action='set.bound'
 JOIN command_receipts command ON command.command_id=source.bound_command_id AND command.record_id=source.target_id AND command.actor_id=event.actor_id
 AND command.authority_json::jsonb->>'companyId'=source.company_id
 WHERE source.state='bound' AND event.details_json::jsonb->>'bindingId'=source.target_id AND
 ((command.operation='attachment.record.bind' AND source.component_kind='record' AND event.details_json::jsonb->>'bindingType'='record_document'
 AND command.result_json::jsonb->>'setId'=source.id AND command.result_json::jsonb->>'version'=(source.expected_target_version+1)::text)
 OR(command.operation='attachment.compatibility.bind' AND event.details_json::jsonb->>'bindingType'='legacy_upload_adapter'
 AND command.result_json::jsonb->>'attachmentSetId'=source.id AND command.result_json::jsonb->>'ownerVersion'=(source.expected_target_version+1)::text))) binding ON binding.previous_version=versions.version AND binding.company_id=r.company_id
   AND binding.target_type='procurement_rfq' AND binding.target_id=r.id WHERE binding.next_version<=r.version)
   SELECT 1 FROM versions WHERE version=r.version)
  AND command.actor_id=event.actor_id AND ((r.status='cancelled' AND command.record_id=r.id AND event.action='cancel' AND command.operation='procurement.rfq.cancel') OR
   (r.status='ordered' AND command.record_id=r.order_id AND event.action='order-created' AND command.operation='commerce.order.create' AND command.result_json::jsonb->>'id'=r.order_id)))
 OR (r.status='ordered' AND NOT EXISTS(SELECT 1 FROM orders original JOIN procurement_rfq_offers offer ON offer.id=r.selected_offer_id AND offer.rfq_id=r.id
  WHERE original.id=r.order_id AND original.warehouse_id=r.warehouse_id AND original.party_id=offer.supplier_id AND original.currency=r.currency
  AND r.approved_by IS NOT NULL AND r.approved_by<>r.created_by AND r.approved_by IS DISTINCT FROM r.submitted_by AND r.approved_by<>offer.recorded_by)) pending
 FROM procurement_rfqs r,scope WHERE r.company_id=scope.company_id
 UNION ALL SELECT 'order',o.id,jsonb_build_array(to_jsonb(o),(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind='purchase') line WHERE line.order_id=o.id))::text,o.state NOT IN ('fulfilled','cancelled')
 OR (o.state='fulfilled' AND (NOT EXISTS(SELECT 1 FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind='purchase') line WHERE line.order_id=o.id) OR EXISTS(SELECT 1 FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind='purchase') line WHERE line.order_id=o.id AND line.fulfilled_milli<>line.quantity_milli)))
 OR (o.state='cancelled' AND NOT EXISTS(SELECT 1 FROM command_receipts command WHERE command.record_id=o.id AND command.operation='commerce.order.cancel' AND command.authority_json::jsonb->>'companyId'=o.company_id AND command.result_json::jsonb->>'state'='cancelled')) FROM orders o
 UNION ALL SELECT 'receipt',receipt.id,jsonb_build_array(to_jsonb(receipt),(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM (SELECT line.* FROM commerce_fulfillment_lines line JOIN commerce_fulfillments receipt ON receipt.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase') line WHERE line.fulfillment_id=receipt.id))::text,receipt.invoice_id IS NULL OR NOT EXISTS(SELECT 1 FROM (SELECT line.* FROM commerce_fulfillment_lines line JOIN commerce_fulfillments receipt ON receipt.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase') line WHERE line.fulfillment_id=receipt.id)
 FROM (SELECT receipt.* FROM commerce_fulfillments receipt JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase') receipt JOIN orders original ON original.id=receipt.order_id
 UNION ALL SELECT 'supplier-return',returned.id,jsonb_build_array(to_jsonb(returned),(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id JOIN commerce_orders parent ON parent.id=returned.order_id AND parent.company_id=returned.company_id WHERE parent.kind='purchase' AND returned.kind='supplier_return') line WHERE line.return_id=returned.id))::text,
 original.id IS NULL OR receipt.id IS NULL OR receipt.order_id IS DISTINCT FROM returned.order_id OR receipt.invoice_id IS DISTINCT FROM returned.invoice_id
 OR NOT EXISTS(SELECT 1 FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id JOIN commerce_orders parent ON parent.id=returned.order_id AND parent.company_id=returned.company_id WHERE parent.kind='purchase' AND returned.kind='supplier_return') line WHERE line.return_id=returned.id)
 OR EXISTS(SELECT 1 FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id JOIN commerce_orders parent ON parent.id=returned.order_id AND parent.company_id=returned.company_id WHERE parent.kind='purchase' AND returned.kind='supplier_return') line LEFT JOIN (SELECT line.* FROM commerce_fulfillment_lines line JOIN commerce_fulfillments receipt ON receipt.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase') actual ON actual.id=line.fulfillment_line_id WHERE line.return_id=returned.id AND (actual.id IS NULL OR actual.fulfillment_id IS DISTINCT FROM returned.fulfillment_id))
 OR NOT EXISTS(SELECT 1 FROM command_receipts requested WHERE requested.record_id=returned.id AND requested.operation='commerce.return.request' AND requested.actor_id=returned.requested_by AND requested.authority_json::jsonb->>'companyId'=returned.company_id AND requested.result_json::jsonb->>'orderId'=returned.order_id)
 OR returned.status NOT IN ('rejected','posted') OR NOT EXISTS(SELECT 1 FROM command_receipts command WHERE command.record_id=returned.id
 AND command.authority_json::jsonb->>'companyId'=returned.company_id AND command.result_json::jsonb->>'orderId'=returned.order_id AND command.result_json::jsonb->>'status'=returned.status
 AND ((returned.status='rejected' AND command.operation='commerce.return.reject' AND command.actor_id=returned.approved_by AND returned.approved_by<>returned.requested_by)
 OR(returned.status='posted' AND command.operation='commerce.return.complete' AND returned.approved_by IS NOT NULL AND returned.approved_by<>returned.requested_by))
   AND EXISTS(WITH RECURSIVE versions(version) AS(SELECT CASE WHEN command.result_json::jsonb->>'version' ~ '^[1-9][0-9]*$' THEN (command.result_json::jsonb->>'version')::bigint END UNION SELECT binding.next_version FROM versions
   JOIN (SELECT source.company_id,source.target_type,source.target_id,
 source.expected_target_version previous_version,source.expected_target_version+1 next_version,
 command.command_id,to_jsonb(event) event_image,to_jsonb(source) set_image
 FROM attachment_sets source JOIN attachment_events event ON event.company_id=source.company_id AND event.set_id=source.id AND event.action='set.bound'
 JOIN command_receipts command ON command.command_id=source.bound_command_id AND command.record_id=source.target_id AND command.actor_id=event.actor_id
 AND command.authority_json::jsonb->>'companyId'=source.company_id
 WHERE source.state='bound' AND event.details_json::jsonb->>'bindingId'=source.target_id AND
 ((command.operation='attachment.record.bind' AND source.component_kind='record' AND event.details_json::jsonb->>'bindingType'='record_document'
 AND command.result_json::jsonb->>'setId'=source.id AND command.result_json::jsonb->>'version'=(source.expected_target_version+1)::text)
 OR(command.operation='attachment.compatibility.bind' AND event.details_json::jsonb->>'bindingType'='legacy_upload_adapter'
 AND command.result_json::jsonb->>'attachmentSetId'=source.id AND command.result_json::jsonb->>'ownerVersion'=(source.expected_target_version+1)::text))) binding ON binding.previous_version=versions.version AND binding.company_id=returned.company_id
   AND binding.target_type='commerce_return' AND binding.target_id=returned.id WHERE binding.next_version<=returned.version)
   SELECT 1 FROM versions WHERE version=returned.version))
 FROM (SELECT returned.* FROM commerce_returns returned JOIN commerce_orders parent ON parent.id=returned.order_id AND parent.company_id=returned.company_id WHERE parent.kind='purchase' AND returned.kind='supplier_return') returned CROSS JOIN scope LEFT JOIN orders original ON original.id=returned.order_id LEFT JOIN (SELECT receipt.* FROM commerce_fulfillments receipt JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase') receipt ON receipt.id=returned.fulfillment_id WHERE returned.company_id=scope.company_id
 UNION ALL SELECT 'promise',promise.id,jsonb_build_array(to_jsonb(promise),(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_delivery_promise_lines line WHERE line.promise_id=promise.id))::text,original.id IS NULL OR original.party_id IS DISTINCT FROM promise.supplier_id OR original.currency IS DISTINCT FROM promise.currency
 OR NOT EXISTS(SELECT 1 FROM command_receipts command WHERE command.record_id=promise.order_id AND command.result_json::jsonb->>'promiseId'=promise.id AND command.operation='procurement.promise.record' AND command.actor_id=promise.recorded_by AND command.authority_json::jsonb->>'companyId'=promise.company_id)
 OR EXISTS(SELECT 1 FROM procurement_open_promise_lines pending WHERE pending.promise_id=promise.id AND pending.remaining_milli>0)
 FROM procurement_delivery_promises promise CROSS JOIN scope LEFT JOIN orders original ON original.id=promise.order_id WHERE promise.company_id=scope.company_id
 UNION ALL SELECT 'supplier-bill',bill.id,jsonb_build_array(to_jsonb(bill),(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_bill_match_lines line WHERE line.match_id=bill.id),(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM procurement_bill_match_events event WHERE event.match_id=bill.id),(SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.fulfillment_id) FROM procurement_bill_match_receipts binding WHERE binding.match_id=bill.id))::text,original.id IS NULL OR original.party_id IS DISTINCT FROM bill.supplier_id OR original.currency IS DISTINCT FROM bill.currency OR bill.status NOT IN ('posted','returned')
 OR NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts binding WHERE binding.match_id=bill.id AND binding.fulfillment_id=bill.fulfillment_id)
 OR EXISTS(SELECT 1 FROM procurement_bill_match_receipts binding LEFT JOIN (SELECT receipt.* FROM commerce_fulfillments receipt JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase') receipt ON receipt.id=binding.fulfillment_id LEFT JOIN orders parent ON parent.id=receipt.order_id
  WHERE binding.match_id=bill.id AND (parent.id IS NULL OR parent.party_id IS DISTINCT FROM bill.supplier_id OR parent.currency IS DISTINCT FROM bill.currency))
 OR NOT EXISTS(SELECT 1 FROM procurement_bill_match_events event JOIN command_receipts command ON event.id='bill-event-'||command.command_id
  WHERE event.match_id=bill.id AND event.version<=bill.version AND command.authority_json::jsonb->>'companyId'=bill.company_id AND command.actor_id=event.actor_id
  AND EXISTS(WITH RECURSIVE versions(version) AS(SELECT event.version UNION SELECT binding.next_version FROM versions
   JOIN (SELECT source.company_id,source.target_type,source.target_id,
 source.expected_target_version previous_version,source.expected_target_version+1 next_version,
 command.command_id,to_jsonb(event) event_image,to_jsonb(source) set_image
 FROM attachment_sets source JOIN attachment_events event ON event.company_id=source.company_id AND event.set_id=source.id AND event.action='set.bound'
 JOIN command_receipts command ON command.command_id=source.bound_command_id AND command.record_id=source.target_id AND command.actor_id=event.actor_id
 AND command.authority_json::jsonb->>'companyId'=source.company_id
 WHERE source.state='bound' AND event.details_json::jsonb->>'bindingId'=source.target_id AND
 ((command.operation='attachment.record.bind' AND source.component_kind='record' AND event.details_json::jsonb->>'bindingType'='record_document'
 AND command.result_json::jsonb->>'setId'=source.id AND command.result_json::jsonb->>'version'=(source.expected_target_version+1)::text)
 OR(command.operation='attachment.compatibility.bind' AND event.details_json::jsonb->>'bindingType'='legacy_upload_adapter'
 AND command.result_json::jsonb->>'attachmentSetId'=source.id AND command.result_json::jsonb->>'ownerVersion'=(source.expected_target_version+1)::text))) binding ON binding.previous_version=versions.version AND binding.company_id=bill.company_id
   AND binding.target_type='supplier_bill_match' AND binding.target_id=bill.id WHERE binding.next_version<=bill.version)
   SELECT 1 FROM versions WHERE version=bill.version)
  AND ((bill.status='returned' AND command.record_id=bill.id AND event.action IN ('return','return-ap-draft') AND command.operation='procurement.bill.return') OR (bill.status='posted' AND command.record_id=bill.invoice_id AND event.action='posted' AND command.operation='finance.invoice.post')))
 OR (bill.status='posted' AND bill.invoice_id IS NULL)
 FROM procurement_bill_matches bill CROSS JOIN scope LEFT JOIN orders original ON original.id=bill.order_id WHERE bill.company_id=scope.company_id
 ORDER BY kind,id"#;
const READ_SUPPLY_PACKAGE_OBLIGATIONS: NativeReadStatement = NativeReadStatement {
    kind: RD_SUPPLY_PACKAGE_OBLIGATIONS,
    sql: SQL_SUPPLY_PACKAGE_OBLIGATIONS,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the executive metric invoice-match-exceptions (`executive-metric-projections.ts`) read. Same positional binds as the retired TypeScript literal.
pub const RD_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_DEFAULT: &str = "procurement_rd_exec_metric_invoice_match_exceptions_default";
const SQL_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_DEFAULT: &str = r#"SELECT 'Supplier invoice match exceptions' label,count(*)::text value FROM procurement_bill_matches latest
      WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=?
        AND (
          (latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
          OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))
        )
      GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_DEFAULT: NativeReadStatement = NativeReadStatement {
    kind: RD_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_DEFAULT,
    sql: SQL_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_DEFAULT,
    bind_count: 8,
    scope: "holding",
};

/// Native successor of the executive metric invoice-match-exceptions (`executive-metric-projections.ts`) read. Same positional binds as the retired TypeScript literal.
pub const RD_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_MONTH: &str = "procurement_rd_exec_metric_invoice_match_exceptions_month";
const SQL_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_MONTH: &str = r#"SELECT substring(latest.invoice_date,1,7) label,count(*)::text value FROM procurement_bill_matches latest
      WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=?
        AND (
          (latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
          OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))
        )
      GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_MONTH: NativeReadStatement = NativeReadStatement {
    kind: RD_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_MONTH,
    sql: SQL_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_MONTH,
    bind_count: 8,
    scope: "holding",
};

/// Native successor of the executive metric invoice-match-exceptions (`executive-metric-projections.ts`) read. Same positional binds as the retired TypeScript literal.
pub const RD_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_STATUS: &str = "procurement_rd_exec_metric_invoice_match_exceptions_status";
const SQL_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_STATUS: &str = r#"SELECT CASE WHEN latest.status='returned' THEN 'Returned for correction' WHEN NOT latest.quantity_matches THEN 'Quantity variance' ELSE 'Subtotal variance' END label,count(*)::text value FROM procurement_bill_matches latest
      WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=?
        AND (
          (latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
          OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))
        )
      GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_STATUS: NativeReadStatement = NativeReadStatement {
    kind: RD_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_STATUS,
    sql: SQL_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_STATUS,
    bind_count: 8,
    scope: "holding",
};

/// Native successor of the executive metric invoice-match-exceptions (`executive-metric-projections.ts`) read. Same positional binds as the retired TypeScript literal.
pub const RD_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_BRANCH: &str = "procurement_rd_exec_metric_invoice_match_exceptions_branch";
const SQL_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=latest.branch_id AND n.company_id=latest.company_id),'Company-wide') label,count(*)::text value FROM procurement_bill_matches latest
      WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=?
        AND (
          (latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
          OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))
        )
      GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_BRANCH: NativeReadStatement = NativeReadStatement {
    kind: RD_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_BRANCH,
    sql: SQL_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_BRANCH,
    bind_count: 8,
    scope: "holding",
};

/// Native successor of the executive evidence supplier-bill search/read (`executive-main-evidence-sources.ts`) read. Same positional binds as the retired TypeScript literal.
pub const RD_EXEC_EVIDENCE_SUPPLIER_BILL_BASE: &str = "procurement_rd_exec_evidence_supplier_bill_base";
const SQL_EXEC_EVIDENCE_SUPPLIER_BILL_BASE: &str = r#"SELECT latest.id,latest.reference,latest.invoice_date,latest.due_date,latest.currency,
      (latest.subtotal_minor::numeric+latest.tax_minor::numeric)::text total_minor,latest.status,latest.version,
      p.name supplier_name,o.number order_number,latest.expected_subtotal_minor::text expected_subtotal_minor,
      latest.subtotal_minor::text subtotal_minor,latest.tax_minor::text tax_minor,latest.quantity_matches
    FROM procurement_bill_matches latest
    JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=latest.supplier_id AND p.company_id=latest.company_id
    JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=latest.order_id AND o.company_id=latest.company_id
    WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=? AND ((latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
      OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id)))
    ORDER BY latest.invoice_date DESC,latest.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_SUPPLIER_BILL_BASE: NativeReadStatement = NativeReadStatement {
    kind: RD_EXEC_EVIDENCE_SUPPLIER_BILL_BASE,
    sql: SQL_EXEC_EVIDENCE_SUPPLIER_BILL_BASE,
    bind_count: 9,
    scope: "holding",
};

/// Native successor of the executive evidence supplier-bill search/read (`executive-main-evidence-sources.ts`) read. Same positional binds as the retired TypeScript literal.
pub const RD_EXEC_EVIDENCE_SUPPLIER_BILL_CURSOR: &str = "procurement_rd_exec_evidence_supplier_bill_cursor";
const SQL_EXEC_EVIDENCE_SUPPLIER_BILL_CURSOR: &str = r#"SELECT latest.id,latest.reference,latest.invoice_date,latest.due_date,latest.currency,
      (latest.subtotal_minor::numeric+latest.tax_minor::numeric)::text total_minor,latest.status,latest.version,
      p.name supplier_name,o.number order_number,latest.expected_subtotal_minor::text expected_subtotal_minor,
      latest.subtotal_minor::text subtotal_minor,latest.tax_minor::text tax_minor,latest.quantity_matches
    FROM procurement_bill_matches latest
    JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=latest.supplier_id AND p.company_id=latest.company_id
    JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=latest.order_id AND o.company_id=latest.company_id
    WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=? AND ((latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
      OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))) AND (latest.invoice_date,latest.id)<(?,?)
    ORDER BY latest.invoice_date DESC,latest.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_SUPPLIER_BILL_CURSOR: NativeReadStatement = NativeReadStatement {
    kind: RD_EXEC_EVIDENCE_SUPPLIER_BILL_CURSOR,
    sql: SQL_EXEC_EVIDENCE_SUPPLIER_BILL_CURSOR,
    bind_count: 11,
    scope: "holding",
};

/// Native successor of the executive evidence supplier-bill search/read (`executive-main-evidence-sources.ts`) read. Same positional binds as the retired TypeScript literal.
pub const RD_EXEC_EVIDENCE_SUPPLIER_BILL_QUERY: &str = "procurement_rd_exec_evidence_supplier_bill_query";
const SQL_EXEC_EVIDENCE_SUPPLIER_BILL_QUERY: &str = r#"SELECT latest.id,latest.reference,latest.invoice_date,latest.due_date,latest.currency,
      (latest.subtotal_minor::numeric+latest.tax_minor::numeric)::text total_minor,latest.status,latest.version,
      p.name supplier_name,o.number order_number,latest.expected_subtotal_minor::text expected_subtotal_minor,
      latest.subtotal_minor::text subtotal_minor,latest.tax_minor::text tax_minor,latest.quantity_matches
    FROM procurement_bill_matches latest
    JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=latest.supplier_id AND p.company_id=latest.company_id
    JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=latest.order_id AND o.company_id=latest.company_id
    WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=? AND ((latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
      OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))) AND position(lower(?) in lower(latest.reference))>0
    ORDER BY latest.invoice_date DESC,latest.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_SUPPLIER_BILL_QUERY: NativeReadStatement = NativeReadStatement {
    kind: RD_EXEC_EVIDENCE_SUPPLIER_BILL_QUERY,
    sql: SQL_EXEC_EVIDENCE_SUPPLIER_BILL_QUERY,
    bind_count: 10,
    scope: "holding",
};

/// Native successor of the executive evidence supplier-bill search/read (`executive-main-evidence-sources.ts`) read. Same positional binds as the retired TypeScript literal.
pub const RD_EXEC_EVIDENCE_SUPPLIER_BILL_QUERY_CURSOR: &str = "procurement_rd_exec_evidence_supplier_bill_query_cursor";
const SQL_EXEC_EVIDENCE_SUPPLIER_BILL_QUERY_CURSOR: &str = r#"SELECT latest.id,latest.reference,latest.invoice_date,latest.due_date,latest.currency,
      (latest.subtotal_minor::numeric+latest.tax_minor::numeric)::text total_minor,latest.status,latest.version,
      p.name supplier_name,o.number order_number,latest.expected_subtotal_minor::text expected_subtotal_minor,
      latest.subtotal_minor::text subtotal_minor,latest.tax_minor::text tax_minor,latest.quantity_matches
    FROM procurement_bill_matches latest
    JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=latest.supplier_id AND p.company_id=latest.company_id
    JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=latest.order_id AND o.company_id=latest.company_id
    WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=? AND ((latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
      OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))) AND position(lower(?) in lower(latest.reference))>0 AND (latest.invoice_date,latest.id)<(?,?)
    ORDER BY latest.invoice_date DESC,latest.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_SUPPLIER_BILL_QUERY_CURSOR: NativeReadStatement = NativeReadStatement {
    kind: RD_EXEC_EVIDENCE_SUPPLIER_BILL_QUERY_CURSOR,
    sql: SQL_EXEC_EVIDENCE_SUPPLIER_BILL_QUERY_CURSOR,
    bind_count: 12,
    scope: "holding",
};

/// Native successor of the executive evidence supplier-bill search/read (`executive-main-evidence-sources.ts`) read. Same positional binds as the retired TypeScript literal.
pub const RD_EXEC_EVIDENCE_SUPPLIER_BILL_RECORD: &str = "procurement_rd_exec_evidence_supplier_bill_record";
const SQL_EXEC_EVIDENCE_SUPPLIER_BILL_RECORD: &str = r#"SELECT latest.id,latest.reference,latest.invoice_date,latest.due_date,latest.currency,
      (latest.subtotal_minor::numeric+latest.tax_minor::numeric)::text total_minor,latest.status,latest.version,
      p.name supplier_name,o.number order_number,latest.expected_subtotal_minor::text expected_subtotal_minor,
      latest.subtotal_minor::text subtotal_minor,latest.tax_minor::text tax_minor,latest.quantity_matches
    FROM procurement_bill_matches latest
    JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=latest.supplier_id AND p.company_id=latest.company_id
    JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=latest.order_id AND o.company_id=latest.company_id
    WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=? AND ((latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
      OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))) AND latest.id=?
    ORDER BY latest.invoice_date DESC,latest.id DESC LIMIT ?"#;
const READ_EXEC_EVIDENCE_SUPPLIER_BILL_RECORD: NativeReadStatement = NativeReadStatement {
    kind: RD_EXEC_EVIDENCE_SUPPLIER_BILL_RECORD,
    sql: SQL_EXEC_EVIDENCE_SUPPLIER_BILL_RECORD,
    bind_count: 10,
    scope: "holding",
};

/// Native successor of the supplier-bill assignment-scope probe (`bill-purchases.ts` authority, `assignmentScopeProbe("bill_scope", permission)`) read. Same positional binds as the retired TypeScript literal.
pub const RD_BILL_SCOPE_COMMERCE_READ: &str = "procurement_rd_bill_scope_commerce_read";
const SQL_BILL_SCOPE_COMMERCE_READ: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=bill_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=bill_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=bill_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) bill_scope"#;
const READ_BILL_SCOPE_COMMERCE_READ: NativeReadStatement = NativeReadStatement {
    kind: RD_BILL_SCOPE_COMMERCE_READ,
    sql: SQL_BILL_SCOPE_COMMERCE_READ,
    bind_count: 6,
    scope: "holding",
};

/// Native successor of the supplier-bill assignment-scope probe (`bill-purchases.ts` authority, `assignmentScopeProbe("bill_scope", permission)`) read. Same positional binds as the retired TypeScript literal.
pub const RD_BILL_SCOPE_FINANCE_READ: &str = "procurement_rd_bill_scope_finance_read";
const SQL_BILL_SCOPE_FINANCE_READ: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=bill_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=bill_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=bill_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) bill_scope"#;
const READ_BILL_SCOPE_FINANCE_READ: NativeReadStatement = NativeReadStatement {
    kind: RD_BILL_SCOPE_FINANCE_READ,
    sql: SQL_BILL_SCOPE_FINANCE_READ,
    bind_count: 6,
    scope: "holding",
};

/// Native successor of the supplier-bill assignment-scope probe (`bill-purchases.ts` authority, `assignmentScopeProbe("bill_scope", permission)`) read. Same positional binds as the retired TypeScript literal.
pub const RD_BILL_SCOPE_FINANCE_WRITE: &str = "procurement_rd_bill_scope_finance_write";
const SQL_BILL_SCOPE_FINANCE_WRITE: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=bill_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=bill_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=bill_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) bill_scope"#;
const READ_BILL_SCOPE_FINANCE_WRITE: NativeReadStatement = NativeReadStatement {
    kind: RD_BILL_SCOPE_FINANCE_WRITE,
    sql: SQL_BILL_SCOPE_FINANCE_WRITE,
    bind_count: 6,
    scope: "holding",
};

/// Native successor of the supplier-bill assignment-scope probe (`bill-purchases.ts` authority, `assignmentScopeProbe("bill_scope", permission)`) read. Same positional binds as the retired TypeScript literal.
pub const RD_BILL_SCOPE_FINANCE_APPROVE: &str = "procurement_rd_bill_scope_finance_approve";
const SQL_BILL_SCOPE_FINANCE_APPROVE: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=bill_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=bill_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=bill_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) bill_scope"#;
const READ_BILL_SCOPE_FINANCE_APPROVE: NativeReadStatement = NativeReadStatement {
    kind: RD_BILL_SCOPE_FINANCE_APPROVE,
    sql: SQL_BILL_SCOPE_FINANCE_APPROVE,
    bind_count: 6,
    scope: "holding",
};

/// Native successor of the private attachment current-assignment scope read (`attachment-read.ts`) read. Same positional binds as the retired TypeScript literal.
pub const RD_ATTACHMENT_CURRENT_BASE: &str = "procurement_rd_attachment_current_base";
const SQL_ATTACHMENT_CURRENT_BASE: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;
const READ_ATTACHMENT_CURRENT_BASE: NativeReadStatement = NativeReadStatement {
    kind: RD_ATTACHMENT_CURRENT_BASE,
    sql: SQL_ATTACHMENT_CURRENT_BASE,
    bind_count: 19,
    scope: "holding",
};

/// Native successor of the private attachment current-assignment scope read (`attachment-read.ts`) read. Same positional binds as the retired TypeScript literal.
pub const RD_ATTACHMENT_CURRENT_AUTHORITY: &str = "procurement_rd_attachment_current_authority";
const SQL_ATTACHMENT_CURRENT_AUTHORITY: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;
const READ_ATTACHMENT_CURRENT_AUTHORITY: NativeReadStatement = NativeReadStatement {
    kind: RD_ATTACHMENT_CURRENT_AUTHORITY,
    sql: SQL_ATTACHMENT_CURRENT_AUTHORITY,
    bind_count: 25,
    scope: "holding",
};

/// Native successor of the private attachment current-assignment scope read (`attachment-read.ts`) read. Same positional binds as the retired TypeScript literal.
pub const RD_ATTACHMENT_CURRENT_HR: &str = "procurement_rd_attachment_current_hr";
const SQL_ATTACHMENT_CURRENT_HR: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;
const READ_ATTACHMENT_CURRENT_HR: NativeReadStatement = NativeReadStatement {
    kind: RD_ATTACHMENT_CURRENT_HR,
    sql: SQL_ATTACHMENT_CURRENT_HR,
    bind_count: 23,
    scope: "holding",
};

/// Native successor of the private attachment current-assignment scope read (`attachment-read.ts`) read. Same positional binds as the retired TypeScript literal.
pub const RD_ATTACHMENT_CURRENT_AUTHORITY_HR: &str = "procurement_rd_attachment_current_authority_hr";
const SQL_ATTACHMENT_CURRENT_AUTHORITY_HR: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;
const READ_ATTACHMENT_CURRENT_AUTHORITY_HR: NativeReadStatement = NativeReadStatement {
    kind: RD_ATTACHMENT_CURRENT_AUTHORITY_HR,
    sql: SQL_ATTACHMENT_CURRENT_AUTHORITY_HR,
    bind_count: 29,
    scope: "holding",
};

const READS: &[NativeReadStatement] = &[
    READ_SUPPLIER_BILL_RECEIPT_LINES,
    READ_INVOICE_MATCH_FOR_FINANCE,
    READ_REQUEST_QUOTATION,
    READ_OPERATIONAL_ATTACHMENT_BILL_MATCH,
    READ_DOCUMENT_POSTING_MATCHED_BILL,
    READ_BILL_MATCH_RECEIPTS,
    READ_ACTIVE_QUOTATION_COUNT,
    READ_REQUEST_ALLOCATIONS,
    READ_REQUEST_ALLOCATIONS_SCOPED,
    READ_REQUEST_ORDER_LINK,
    READ_BILL_MATCH_RECEIPT_HISTORY,
    READ_INVOICE_POLICY_MATCHING_REQUIRED,
    READ_SUPPLIER_BILL_POLICY_HEAD,
    READ_SUPPLIER_BILL_POLICY_EVENTS,
    READ_RECORD_BILL_MATCH_EXISTS,
    READ_RECORD_RFQ_EXISTS,
    READ_BILL_MATCH_EVENTS,
    READ_BILL_MATCH_LINES_FOR_INVOICE,
    READ_POSTED_BILL_MATCH_FOR_INVOICE,
    READ_EMPLOYEE_REQUEST_ORDERED_QUOTATION,
    READ_HANDOFF_APPROVED_QUOTATION,
    READ_PROGRESS_REQUEST_RFQS,
    READ_PROGRESS_REQUEST,
    READ_RFQ_BY_ORDER,
    READ_BILL_BY_INVOICE,
    READ_LATEST_BILL_BY_FULFILLMENT,
    READ_PROMISE_HISTORY_BY_ORDER,
    READ_PROMISE_SCHEDULE_BY_ORDER,
    READ_OPEN_PROMISE_LINES_BY_ORDER,
    READ_RFQ_OFFER_LINES,
    READ_RFQ_SCOPED_DETAIL,
    READ_RFQ_SCOPED_LIST,
    READ_ATTACHMENT_RFQ_SOURCE_IMAGE,
    READ_ATTACHMENT_BILL_SOURCE_IMAGE,
    READ_RFQ_DETAIL_LINES,
    READ_RFQ_DETAIL_EVENTS,
    READ_ATTACHMENT_POLICY_RFQ_DESCRIPTOR,
    READ_RFQ_OFFERS,
    READ_RFQ_ACTIVE_PRODUCTS,
    READ_RFQ_ACTIVE_WAREHOUSES,
    READ_RFQ_ACTIVE_SUPPLIERS,
    READ_RFQ_CURRENCY,
    READ_RFQ_WAREHOUSE,
    READ_RFQ_PRODUCT,
    READ_RFQ_SUPPLIER,
    READ_SUPPLIER_BILL_DETAIL_RECEIPTS,
    READ_PROGRESS_ORDERS,
    READ_PROGRESS_QUANTITIES,
    READ_PROGRESS_RECEIPTS,
    READ_SUPPLIER_BILL_HANDOFF_GUARD,
    READ_SUPPLIER_BILL_POST_GUARD,
    READ_SUPPLIER_BILL_RECEIPT_GUARD,
    READ_RFQ_VERSION_GUARD,
    READ_RFQ_CURRENCY_GUARD,
    READ_RFQ_WAREHOUSE_GUARD,
    READ_RFQ_PRODUCT_GUARD,
    READ_RFQ_SUPPLIER_GUARD,
    READ_RFQ_HANDOFF_SOURCE_GUARD,
    READ_SOURCE_RFQ,
    READ_SOURCE_PURCHASE,
    READ_ATTACHMENT_PURCHASE_RFQ_WITNESS,
    READ_ATTACHMENT_PURCHASE_BILL_WITNESS,
    READ_SUPPLIER_BILL_PURCHASE_IMAGE,
    READ_SOURCE_FENCE_RFQ,
    READ_SOURCE_FENCE_PURCHASE,
    READ_ATTACHMENT_PURCHASE_RFQ_OWNER,
    READ_ATTACHMENT_PURCHASE_BILL_OWNER,
    READ_ATTACHMENT_PURCHASE_RFQ_AUTHORITY_GUARD,
    READ_ATTACHMENT_PURCHASE_BILL_AUTHORITY_GUARD,
    READ_OPERATIONAL_ATTACHMENT_BILL_VERSION_GUARD,
    READ_ATTACHMENT_SERVICE_RFQ_VERSION_GUARD,
    READ_RFQ_HANDOFF_REQUEST_EVIDENCE_GUARD,
    READ_RFQ_REQUEST_APPROVAL_GUARD,
    READ_COMMAND_RECEIPT_REPLAY,
    READ_RFQ_SOURCE_STATE,
    READ_RFQ_WORK_ROWS,
    READ_PROGRESS_BILLS,
    READ_PROGRESS_PAYMENTS,
    READ_SUPPLIER_BILL_POINT,
    READ_SUPPLIER_BILL_WORKSPACE,
    READ_SUPPLIER_BILL_CAPTURE_OPTIONS,
    READ_SUPPLIER_BILL_DETAIL_LINES,
    READ_SUPPLIER_BILL_EXPENSE_ACCOUNTS,
    READ_SUPPLIER_BILL_WORK_ELIGIBLE,
    READ_PROMISE_ORDER,
    READ_PROMISE_DETAIL_LINES,
    READ_PROMISE_WORK_ROWS,
    READ_RECORD_RFQ_SCOPED,
    READ_RECORD_RFQ_DENIED,
    READ_RECORD_BILL_SCOPED,
    READ_RECORD_BILL_DENIED,
    READ_PURCHASE_SCOPE_COMMERCE_READ,
    READ_PURCHASE_SCOPE_COMMERCE_PURCHASE,
    READ_PURCHASE_SCOPE_COMMERCE_APPROVE,
    READ_CALENDAR_SUPPLIER_PROMISES_DISABLED,
    READ_CALENDAR_SUPPLIER_PROMISES_DENIED,
    READ_CALENDAR_SUPPLIER_PROMISES_SHADOW,
    READ_CALENDAR_SUPPLIER_PROMISES_ENFORCED,
    READ_CALENDAR_SUPPLIER_BILLS_DISABLED,
    READ_CALENDAR_SUPPLIER_BILLS_DENIED,
    READ_CALENDAR_SUPPLIER_BILLS_SHADOW,
    READ_CALENDAR_SUPPLIER_BILLS_ENFORCED,
    READ_CALENDAR_PROCUREMENT_RFQS_DISABLED,
    READ_CALENDAR_PROCUREMENT_RFQS_DENIED,
    READ_CALENDAR_PROCUREMENT_RFQS_SHADOW,
    READ_CALENDAR_PROCUREMENT_RFQS_ENFORCED,
    READ_SUPPLY_PACKAGE_OBLIGATIONS,
    READ_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_DEFAULT,
    READ_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_MONTH,
    READ_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_STATUS,
    READ_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_BRANCH,
    READ_EXEC_EVIDENCE_SUPPLIER_BILL_BASE,
    READ_EXEC_EVIDENCE_SUPPLIER_BILL_CURSOR,
    READ_EXEC_EVIDENCE_SUPPLIER_BILL_QUERY,
    READ_EXEC_EVIDENCE_SUPPLIER_BILL_QUERY_CURSOR,
    READ_EXEC_EVIDENCE_SUPPLIER_BILL_RECORD,
    READ_BILL_SCOPE_COMMERCE_READ,
    READ_BILL_SCOPE_FINANCE_READ,
    READ_BILL_SCOPE_FINANCE_WRITE,
    READ_BILL_SCOPE_FINANCE_APPROVE,
    READ_ATTACHMENT_CURRENT_BASE,
    READ_ATTACHMENT_CURRENT_AUTHORITY,
    READ_ATTACHMENT_CURRENT_HR,
    READ_ATTACHMENT_CURRENT_AUTHORITY_HR,
];

/// Whether a kind is an allow-listed owner read (never a write command).
pub fn is_read(kind: &str) -> bool {
    READS.iter().any(|read| read.kind == kind)
}

/// Resolve an allow-listed owner read by kind.
pub fn read_statement(kind: &str) -> Option<&'static NativeReadStatement> {
    READS.iter().find(|read| read.kind == kind)
}

/// A planned owner SQL fragment (never executed standalone): caller-unit
/// scope builders splice their own refs, aliases, tails and binds around the
/// owner-owned bytes in the original bind order. Fragment kinds carry no
/// binds and resolve only through the `command-plan` route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeFragmentStatement {
    pub kind: &'static str,
    pub sql: &'static str,
}

/// Native successor of the TypeScript `supplierBillOwnerPredicate('r')`
/// fragment (`bill-source-sql.ts`, via read-tail r23/r25/r50): the primary
/// purchase-receipt owner witness plus the receipt binding and foreign
/// receipt witnesses for alias `r`.
pub const FRAG_SUPPLIER_BILL_OWNER_R: &str = "procurement_frag_supplier_bill_owner_r";
const FRAGMENT_SUPPLIER_BILL_OWNER_R: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SUPPLIER_BILL_OWNER_R,
    sql: r#"EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency))"#,
};

/// Native successor of the TypeScript `supplierBillOwnerPredicate` fragment
/// for alias `procurement_bill_source` (the record-scope bill alias).
pub const FRAG_SUPPLIER_BILL_OWNER_BILL_SOURCE: &str =
    "procurement_frag_supplier_bill_owner_bill_source";
const FRAGMENT_SUPPLIER_BILL_OWNER_BILL_SOURCE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SUPPLIER_BILL_OWNER_BILL_SOURCE,
    sql: r#"EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=procurement_bill_source.fulfillment_id AND primary_receipt.order_id=procurement_bill_source.order_id AND primary_order.company_id=procurement_bill_source.company_id AND primary_order.kind='purchase' AND primary_order.party_id=procurement_bill_source.supplier_id AND primary_order.currency=procurement_bill_source.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=procurement_bill_source.id AND br.fulfillment_id=procurement_bill_source.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=procurement_bill_source.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>procurement_bill_source.company_id OR o.party_id<>procurement_bill_source.supplier_id OR o.currency<>procurement_bill_source.currency))"#,
};

/// Native successor of the r25/r52 source-visibility head for RFQs: the
/// caller splices `<id> AND procurement_source.company_id=<company> AND
/// <scope where>)` after this head.
pub const FRAG_SOURCE_VISIBLE_RFQ: &str = "procurement_frag_source_visible_rfq";
const FRAGMENT_SOURCE_VISIBLE_RFQ: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SOURCE_VISIBLE_RFQ,
    sql: "EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=",
};

/// Native successor of the r25/r52 source-visibility head for supplier
/// bills: the caller splices `<id> AND procurement_bill_source.company_id=
/// <company> AND <scope where>)` after this head.
pub const FRAG_SOURCE_VISIBLE_BILL: &str = "procurement_frag_source_visible_bill";
const FRAGMENT_SOURCE_VISIBLE_BILL: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SOURCE_VISIBLE_BILL,
    sql: "EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=",
};

/// Native successor of the record-purchases supplier-promise source head:
/// the caller splices `<id> AND procurement_promise_source.company_id=
/// <company> AND procurement_promise_source.kind='purchase' AND
/// <scope where>)` after this head.
pub const FRAG_PROMISE_SOURCE_VISIBLE: &str = "procurement_frag_promise_source_visible";
const FRAGMENT_PROMISE_SOURCE_VISIBLE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_PROMISE_SOURCE_VISIBLE,
    sql: "EXISTS(SELECT 1 FROM commerce_orders procurement_promise_source WHERE procurement_promise_source.id=",
};

/// Native successor of the r39 actual-source witness head for RFQs: the
/// caller splices `<id>)` after this head.
pub const FRAG_ACTUAL_SOURCE_RFQ: &str = "procurement_frag_actual_source_rfq";
const FRAGMENT_ACTUAL_SOURCE_RFQ: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_ACTUAL_SOURCE_RFQ,
    sql: "(SELECT 1 FROM procurement_rfqs actual_rfq WHERE actual_rfq.id=",
};

/// Native successor of the r39 actual-source witness head for supplier
/// bills: the caller splices `<id>)` after this head.
pub const FRAG_ACTUAL_SOURCE_BILL: &str = "procurement_frag_actual_source_bill";
const FRAGMENT_ACTUAL_SOURCE_BILL: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_ACTUAL_SOURCE_BILL,
    sql: "(SELECT 1 FROM procurement_bill_matches actual_bill WHERE actual_bill.id=",
};

/// Native successor of the TypeScript `record-purchases` purchase-clock
/// `EXISTS(WITH procurement_source_clock ...)` fragment for alias `o`
/// (`supply.purchasing` history probe). Zero-bind; caller splices nothing.
pub const FRAG_PURCHASE_CLOCK_O: &str = "procurement_frag_purchase_clock_o";
const FRAGMENT_PURCHASE_CLOCK_O: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_PURCHASE_CLOCK_O,
    sql: r#"EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=o.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=o.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))"#,
};

/// Native successor of the TypeScript `record-purchases` purchase-clock
/// `EXISTS(WITH procurement_source_clock ...)` fragment for alias `r`
/// (`supply.purchasing` history probe). Zero-bind; caller splices nothing.
pub const FRAG_PURCHASE_CLOCK_R: &str = "procurement_frag_purchase_clock_r";
const FRAGMENT_PURCHASE_CLOCK_R: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_PURCHASE_CLOCK_R,
    sql: r#"EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=r.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=r.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))"#,
};

/// Native successor of the TypeScript `record-purchases` purchase-clock
/// `EXISTS(WITH procurement_source_clock ...)` fragment for alias `procurement_source`
/// (`supply.purchasing` history probe). Zero-bind; caller splices nothing.
pub const FRAG_PURCHASE_CLOCK_PROCUREMENT_SOURCE: &str = "procurement_frag_purchase_clock_procurement_source";
const FRAGMENT_PURCHASE_CLOCK_PROCUREMENT_SOURCE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_PURCHASE_CLOCK_PROCUREMENT_SOURCE,
    sql: r#"EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))"#,
};

/// Native successor of the TypeScript `record-purchases` purchase-clock
/// `EXISTS(WITH procurement_source_clock ...)` fragment for alias `procurement_bill_source`
/// (`supply.purchasing` history probe). Zero-bind; caller splices nothing.
pub const FRAG_PURCHASE_CLOCK_PROCUREMENT_BILL_SOURCE: &str = "procurement_frag_purchase_clock_procurement_bill_source";
const FRAGMENT_PURCHASE_CLOCK_PROCUREMENT_BILL_SOURCE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_PURCHASE_CLOCK_PROCUREMENT_BILL_SOURCE,
    sql: r#"EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_bill_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_bill_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))"#,
};

/// Native successor of the TypeScript `record-purchases` purchase-clock
/// `EXISTS(WITH procurement_source_clock ...)` fragment for alias `procurement_promise_source`
/// (`supply.purchasing` history probe). Zero-bind; caller splices nothing.
pub const FRAG_PURCHASE_CLOCK_PROCUREMENT_PROMISE_SOURCE: &str = "procurement_frag_purchase_clock_procurement_promise_source";
const FRAGMENT_PURCHASE_CLOCK_PROCUREMENT_PROMISE_SOURCE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_PURCHASE_CLOCK_PROCUREMENT_PROMISE_SOURCE,
    sql: r#"EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_promise_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_promise_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))"#,
};
/// Whole-predicate native fragments (retire.procurement.next-read-family-3):
/// the retired TS template in `record-purchases.ts` composed the company/scope
/// clauses, the identity-owned assignment fragment and the purchase-clock or
/// supplier-bill owner fragment in TypeScript (line 41) and spliced the scope
/// `where` text into cross-owner record scopes. The whole predicate now plans
/// in Rust per alias, permission, purchase variant and surface. Fragment plans
/// still carry zero values on the route; callers supply the scope binds in the
/// unchanged retired order (company, branch, branch, department, department,
/// assignment, user, role) per permitted part, so planned tail binds are
/// unchanged for the calendar and attachment consumers and for the
/// collaboration record scopes.
/// Native successor of the whole-predicate source scope for alias `o` (`commerce.read`, purchase=clock) from the retired TS template in `record-purchases.ts`. Zero values cross the plan route; the caller supplies the eight scope binds in the retired order.
pub const FRAG_SRC_O_CLOCK: &str = "procurement_frag_src_o_clock";
const FRAGMENT_SRC_O_CLOCK: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SRC_O_CLOCK,
    sql: r#"o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=o.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=o.branch_id OR g.scope_kind='department' AND g.scope_node_id=o.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=o.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=o.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))"#,
};

/// Native successor of the whole-predicate source scope for alias `o` (`commerce.read`, purchase=true) from the retired TS template in `record-purchases.ts`. Zero values cross the plan route; the caller supplies the eight scope binds in the retired order.
pub const FRAG_SRC_O_TRUE: &str = "procurement_frag_src_o_true";
const FRAGMENT_SRC_O_TRUE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SRC_O_TRUE,
    sql: r#"o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=o.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=o.branch_id OR g.scope_kind='department' AND g.scope_node_id=o.department_id)) AND TRUE"#,
};

/// Native successor of the whole-predicate source scope for alias `r` (`commerce.read`, purchase=clock) from the retired TS template in `record-purchases.ts`. Zero values cross the plan route; the caller supplies the eight scope binds in the retired order.
pub const FRAG_SRC_R_CLOCK: &str = "procurement_frag_src_r_clock";
const FRAGMENT_SRC_R_CLOCK: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SRC_R_CLOCK,
    sql: r#"r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=r.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=r.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))"#,
};

/// Native successor of the whole-predicate source scope for alias `r` (`commerce.read`, purchase=true) from the retired TS template in `record-purchases.ts`. Zero values cross the plan route; the caller supplies the eight scope binds in the retired order.
pub const FRAG_SRC_R_TRUE: &str = "procurement_frag_src_r_true";
const FRAGMENT_SRC_R_TRUE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SRC_R_TRUE,
    sql: r#"r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND TRUE"#,
};

/// Native successor of the whole-predicate source scope for alias `procurement_source` (`commerce.read`, purchase=clock) from the retired TS template in `record-purchases.ts`. Zero values cross the plan route; the caller supplies the eight scope binds in the retired order.
pub const FRAG_SRC_PROCUREMENT_SOURCE_CLOCK: &str = "procurement_frag_src_procurement_source_clock";
const FRAGMENT_SRC_PROCUREMENT_SOURCE_CLOCK: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SRC_PROCUREMENT_SOURCE_CLOCK,
    sql: r#"procurement_source.company_id=? AND (?::text IS NULL OR procurement_source.branch_id=?) AND (?::text IS NULL OR procurement_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))"#,
};

/// Native successor of the whole-predicate source scope for alias `procurement_source` (`commerce.read`, purchase=true) from the retired TS template in `record-purchases.ts`. Zero values cross the plan route; the caller supplies the eight scope binds in the retired order.
pub const FRAG_SRC_PROCUREMENT_SOURCE_TRUE: &str = "procurement_frag_src_procurement_source_true";
const FRAGMENT_SRC_PROCUREMENT_SOURCE_TRUE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SRC_PROCUREMENT_SOURCE_TRUE,
    sql: r#"procurement_source.company_id=? AND (?::text IS NULL OR procurement_source.branch_id=?) AND (?::text IS NULL OR procurement_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_source.department_id)) AND TRUE"#,
};

/// Native successor of the whole-predicate source scope for alias `procurement_bill_source` (`commerce.read`, purchase=clock) from the retired TS template in `record-purchases.ts`. Zero values cross the plan route; the caller supplies the eight scope binds in the retired order.
pub const FRAG_SRC_PROCUREMENT_BILL_SOURCE_CLOCK: &str = "procurement_frag_src_procurement_bill_source_clock";
const FRAGMENT_SRC_PROCUREMENT_BILL_SOURCE_CLOCK: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SRC_PROCUREMENT_BILL_SOURCE_CLOCK,
    sql: r#"procurement_bill_source.company_id=? AND (?::text IS NULL OR procurement_bill_source.branch_id=?) AND (?::text IS NULL OR procurement_bill_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_bill_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_bill_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_bill_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_bill_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_bill_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))"#,
};

/// Native successor of the whole-predicate source scope for alias `procurement_bill_source` (`commerce.read`, purchase=true) from the retired TS template in `record-purchases.ts`. Zero values cross the plan route; the caller supplies the eight scope binds in the retired order.
pub const FRAG_SRC_PROCUREMENT_BILL_SOURCE_TRUE: &str = "procurement_frag_src_procurement_bill_source_true";
const FRAGMENT_SRC_PROCUREMENT_BILL_SOURCE_TRUE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SRC_PROCUREMENT_BILL_SOURCE_TRUE,
    sql: r#"procurement_bill_source.company_id=? AND (?::text IS NULL OR procurement_bill_source.branch_id=?) AND (?::text IS NULL OR procurement_bill_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_bill_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_bill_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_bill_source.department_id)) AND TRUE"#,
};

/// Native successor of the whole-predicate source scope for alias `procurement_promise_source` (`commerce.read`, purchase=clock) from the retired TS template in `record-purchases.ts`. Zero values cross the plan route; the caller supplies the eight scope binds in the retired order.
pub const FRAG_SRC_PROCUREMENT_PROMISE_SOURCE_CLOCK: &str = "procurement_frag_src_procurement_promise_source_clock";
const FRAGMENT_SRC_PROCUREMENT_PROMISE_SOURCE_CLOCK: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SRC_PROCUREMENT_PROMISE_SOURCE_CLOCK,
    sql: r#"procurement_promise_source.company_id=? AND (?::text IS NULL OR procurement_promise_source.branch_id=?) AND (?::text IS NULL OR procurement_promise_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_promise_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_promise_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_promise_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_promise_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_promise_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))"#,
};

/// Native successor of the whole-predicate source scope for alias `procurement_promise_source` (`commerce.read`, purchase=true) from the retired TS template in `record-purchases.ts`. Zero values cross the plan route; the caller supplies the eight scope binds in the retired order.
pub const FRAG_SRC_PROCUREMENT_PROMISE_SOURCE_TRUE: &str = "procurement_frag_src_procurement_promise_source_true";
const FRAGMENT_SRC_PROCUREMENT_PROMISE_SOURCE_TRUE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SRC_PROCUREMENT_PROMISE_SOURCE_TRUE,
    sql: r#"procurement_promise_source.company_id=? AND (?::text IS NULL OR procurement_promise_source.branch_id=?) AND (?::text IS NULL OR procurement_promise_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_promise_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_promise_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_promise_source.department_id)) AND TRUE"#,
};

/// Native successor of the whole-predicate supplier-bill scope for alias `r` (`finance.read` predicate plus the owner fragment, purchase=clock) from the retired TS template in `record-purchases.ts` via `bill-source-sql.ts`.
pub const FRAG_BILL_R_CLOCK: &str = "procurement_frag_bill_r_clock";
const FRAGMENT_BILL_R_CLOCK: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_BILL_R_CLOCK,
    sql: r#"(r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=r.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=r.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency))"#,
};

/// Native successor of the whole-predicate supplier-bill scope for alias `r` (`finance.read` predicate plus the owner fragment, purchase=true) from the retired TS template in `record-purchases.ts` via `bill-source-sql.ts`.
pub const FRAG_BILL_R_TRUE: &str = "procurement_frag_bill_r_true";
const FRAGMENT_BILL_R_TRUE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_BILL_R_TRUE,
    sql: r#"(r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND TRUE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency))"#,
};

/// Native successor of the denied supplier-bill scope `(FALSE) AND <owner>` for alias `r`.
pub const FRAG_BILL_DENIED_R: &str = "procurement_frag_bill_denied_r";
const FRAGMENT_BILL_DENIED_R: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_BILL_DENIED_R,
    sql: r#"(FALSE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency))"#,
};

/// Native successor of the whole-predicate supplier-bill scope for alias `procurement_bill_source` (`finance.read` predicate plus the owner fragment, purchase=clock) from the retired TS template in `record-purchases.ts` via `bill-source-sql.ts`.
pub const FRAG_BILL_PROCUREMENT_BILL_SOURCE_CLOCK: &str = "procurement_frag_bill_procurement_bill_source_clock";
const FRAGMENT_BILL_PROCUREMENT_BILL_SOURCE_CLOCK: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_BILL_PROCUREMENT_BILL_SOURCE_CLOCK,
    sql: r#"(procurement_bill_source.company_id=? AND (?::text IS NULL OR procurement_bill_source.branch_id=?) AND (?::text IS NULL OR procurement_bill_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_bill_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_bill_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_bill_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_bill_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_bill_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=procurement_bill_source.fulfillment_id AND primary_receipt.order_id=procurement_bill_source.order_id AND primary_order.company_id=procurement_bill_source.company_id AND primary_order.kind='purchase' AND primary_order.party_id=procurement_bill_source.supplier_id AND primary_order.currency=procurement_bill_source.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=procurement_bill_source.id AND br.fulfillment_id=procurement_bill_source.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=procurement_bill_source.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>procurement_bill_source.company_id OR o.party_id<>procurement_bill_source.supplier_id OR o.currency<>procurement_bill_source.currency))"#,
};

/// Native successor of the whole-predicate supplier-bill scope for alias `procurement_bill_source` (`finance.read` predicate plus the owner fragment, purchase=true) from the retired TS template in `record-purchases.ts` via `bill-source-sql.ts`.
pub const FRAG_BILL_PROCUREMENT_BILL_SOURCE_TRUE: &str = "procurement_frag_bill_procurement_bill_source_true";
const FRAGMENT_BILL_PROCUREMENT_BILL_SOURCE_TRUE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_BILL_PROCUREMENT_BILL_SOURCE_TRUE,
    sql: r#"(procurement_bill_source.company_id=? AND (?::text IS NULL OR procurement_bill_source.branch_id=?) AND (?::text IS NULL OR procurement_bill_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_bill_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_bill_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_bill_source.department_id)) AND TRUE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=procurement_bill_source.fulfillment_id AND primary_receipt.order_id=procurement_bill_source.order_id AND primary_order.company_id=procurement_bill_source.company_id AND primary_order.kind='purchase' AND primary_order.party_id=procurement_bill_source.supplier_id AND primary_order.currency=procurement_bill_source.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=procurement_bill_source.id AND br.fulfillment_id=procurement_bill_source.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=procurement_bill_source.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>procurement_bill_source.company_id OR o.party_id<>procurement_bill_source.supplier_id OR o.currency<>procurement_bill_source.currency))"#,
};

/// Native successor of the denied supplier-bill scope `(FALSE) AND <owner>` for alias `procurement_bill_source`.
pub const FRAG_BILL_DENIED_PROCUREMENT_BILL_SOURCE: &str = "procurement_frag_bill_denied_procurement_bill_source";
const FRAGMENT_BILL_DENIED_PROCUREMENT_BILL_SOURCE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_BILL_DENIED_PROCUREMENT_BILL_SOURCE,
    sql: r#"(FALSE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=procurement_bill_source.fulfillment_id AND primary_receipt.order_id=procurement_bill_source.order_id AND primary_order.company_id=procurement_bill_source.company_id AND primary_order.kind='purchase' AND primary_order.party_id=procurement_bill_source.supplier_id AND primary_order.currency=procurement_bill_source.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=procurement_bill_source.id AND br.fulfillment_id=procurement_bill_source.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=procurement_bill_source.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>procurement_bill_source.company_id OR o.party_id<>procurement_bill_source.supplier_id OR o.currency<>procurement_bill_source.currency))"#,
};

/// Native successor of the enforced `procurementSourceReadScope` `records` surface (commerce=yes, finance=yes) from the retired TS composition in `record-purchases.ts`. Supports only the enforced surface composition.
pub const FRAG_SCOPE_RECORDS_BOTH: &str = "procurement_frag_scope_records_both";
const FRAGMENT_SCOPE_RECORDS_BOTH: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SCOPE_RECORDS_BOTH,
    sql: r#"(NOT(module_id='procurement' AND (EXISTS(SELECT 1 FROM procurement_rfqs actual_rfq WHERE actual_rfq.id=workspace_records.id) OR EXISTS(SELECT 1 FROM procurement_bill_matches actual_bill WHERE actual_bill.id=workspace_records.id)) OR EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=workspace_records.id AND procurement_source.company_id=workspace_records.company_id AND procurement_source.company_id=? AND (?::text IS NULL OR procurement_source.branch_id=?) AND (?::text IS NULL OR procurement_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))) OR EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=workspace_records.id AND procurement_bill_source.company_id=workspace_records.company_id AND (procurement_bill_source.company_id=? AND (?::text IS NULL OR procurement_bill_source.branch_id=?) AND (?::text IS NULL OR procurement_bill_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_bill_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_bill_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_bill_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_bill_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_bill_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=procurement_bill_source.fulfillment_id AND primary_receipt.order_id=procurement_bill_source.order_id AND primary_order.company_id=procurement_bill_source.company_id AND primary_order.kind='purchase' AND primary_order.party_id=procurement_bill_source.supplier_id AND primary_order.currency=procurement_bill_source.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=procurement_bill_source.id AND br.fulfillment_id=procurement_bill_source.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=procurement_bill_source.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>procurement_bill_source.company_id OR o.party_id<>procurement_bill_source.supplier_id OR o.currency<>procurement_bill_source.currency))))"#,
};

/// Native successor of the enforced `procurementSourceReadScope` `records` surface (commerce=yes, finance=no) from the retired TS composition in `record-purchases.ts`. Supports only the enforced surface composition.
pub const FRAG_SCOPE_RECORDS_COMMERCE: &str = "procurement_frag_scope_records_commerce";
const FRAGMENT_SCOPE_RECORDS_COMMERCE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SCOPE_RECORDS_COMMERCE,
    sql: r#"(NOT(module_id='procurement' AND (EXISTS(SELECT 1 FROM procurement_rfqs actual_rfq WHERE actual_rfq.id=workspace_records.id) OR EXISTS(SELECT 1 FROM procurement_bill_matches actual_bill WHERE actual_bill.id=workspace_records.id)) OR EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=workspace_records.id AND procurement_source.company_id=workspace_records.company_id AND procurement_source.company_id=? AND (?::text IS NULL OR procurement_source.branch_id=?) AND (?::text IS NULL OR procurement_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))) OR EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=workspace_records.id AND procurement_bill_source.company_id=workspace_records.company_id AND (FALSE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=procurement_bill_source.fulfillment_id AND primary_receipt.order_id=procurement_bill_source.order_id AND primary_order.company_id=procurement_bill_source.company_id AND primary_order.kind='purchase' AND primary_order.party_id=procurement_bill_source.supplier_id AND primary_order.currency=procurement_bill_source.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=procurement_bill_source.id AND br.fulfillment_id=procurement_bill_source.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=procurement_bill_source.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>procurement_bill_source.company_id OR o.party_id<>procurement_bill_source.supplier_id OR o.currency<>procurement_bill_source.currency))))"#,
};

/// Native successor of the enforced `procurementSourceReadScope` `records` surface (commerce=no, finance=yes) from the retired TS composition in `record-purchases.ts`. Supports only the enforced surface composition.
pub const FRAG_SCOPE_RECORDS_FINANCE: &str = "procurement_frag_scope_records_finance";
const FRAGMENT_SCOPE_RECORDS_FINANCE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SCOPE_RECORDS_FINANCE,
    sql: r#"(NOT(module_id='procurement' AND (EXISTS(SELECT 1 FROM procurement_rfqs actual_rfq WHERE actual_rfq.id=workspace_records.id) OR EXISTS(SELECT 1 FROM procurement_bill_matches actual_bill WHERE actual_bill.id=workspace_records.id)) OR EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=workspace_records.id AND procurement_source.company_id=workspace_records.company_id AND FALSE) OR EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=workspace_records.id AND procurement_bill_source.company_id=workspace_records.company_id AND (procurement_bill_source.company_id=? AND (?::text IS NULL OR procurement_bill_source.branch_id=?) AND (?::text IS NULL OR procurement_bill_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_bill_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_bill_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_bill_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_bill_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_bill_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=procurement_bill_source.fulfillment_id AND primary_receipt.order_id=procurement_bill_source.order_id AND primary_order.company_id=procurement_bill_source.company_id AND primary_order.kind='purchase' AND primary_order.party_id=procurement_bill_source.supplier_id AND primary_order.currency=procurement_bill_source.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=procurement_bill_source.id AND br.fulfillment_id=procurement_bill_source.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=procurement_bill_source.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>procurement_bill_source.company_id OR o.party_id<>procurement_bill_source.supplier_id OR o.currency<>procurement_bill_source.currency))))"#,
};

/// Native successor of the enforced `procurementSourceReadScope` `records` surface (commerce=no, finance=no) from the retired TS composition in `record-purchases.ts`. Supports only the enforced surface composition.
pub const FRAG_SCOPE_RECORDS_NONE: &str = "procurement_frag_scope_records_none";
const FRAGMENT_SCOPE_RECORDS_NONE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SCOPE_RECORDS_NONE,
    sql: r#"(NOT(module_id='procurement' AND (EXISTS(SELECT 1 FROM procurement_rfqs actual_rfq WHERE actual_rfq.id=workspace_records.id) OR EXISTS(SELECT 1 FROM procurement_bill_matches actual_bill WHERE actual_bill.id=workspace_records.id)) OR EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=workspace_records.id AND procurement_source.company_id=workspace_records.company_id AND FALSE) OR EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=workspace_records.id AND procurement_bill_source.company_id=workspace_records.company_id AND (FALSE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=procurement_bill_source.fulfillment_id AND primary_receipt.order_id=procurement_bill_source.order_id AND primary_order.company_id=procurement_bill_source.company_id AND primary_order.kind='purchase' AND primary_order.party_id=procurement_bill_source.supplier_id AND primary_order.currency=procurement_bill_source.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=procurement_bill_source.id AND br.fulfillment_id=procurement_bill_source.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=procurement_bill_source.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>procurement_bill_source.company_id OR o.party_id<>procurement_bill_source.supplier_id OR o.currency<>procurement_bill_source.currency))))"#,
};

/// Native successor of the enforced `procurementSourceReadScope` `staff` surface (commerce=yes, finance=yes) from the retired TS composition in `record-purchases.ts`. Supports only the enforced surface composition.
pub const FRAG_SCOPE_STAFF_BOTH: &str = "procurement_frag_scope_staff_both";
const FRAGMENT_SCOPE_STAFF_BOTH: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SCOPE_STAFF_BOTH,
    sql: r#"(staff_notifications.record_type NOT IN ('procurement_rfq','supplier_promise','supplier_bill') OR (staff_notifications.record_type='procurement_rfq' AND EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=staff_notifications.record_id AND procurement_source.company_id=staff_notifications.company_id AND procurement_source.company_id=? AND (?::text IS NULL OR procurement_source.branch_id=?) AND (?::text IS NULL OR procurement_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))))) OR (staff_notifications.record_type='supplier_promise' AND EXISTS(SELECT 1 FROM commerce_orders procurement_promise_source WHERE procurement_promise_source.id=staff_notifications.record_id AND procurement_promise_source.company_id=staff_notifications.company_id AND procurement_promise_source.kind='purchase' AND procurement_promise_source.company_id=? AND (?::text IS NULL OR procurement_promise_source.branch_id=?) AND (?::text IS NULL OR procurement_promise_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_promise_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_promise_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_promise_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_promise_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_promise_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))))) OR (staff_notifications.record_type='supplier_bill' AND EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=staff_notifications.record_id AND procurement_bill_source.company_id=staff_notifications.company_id AND (procurement_bill_source.company_id=? AND (?::text IS NULL OR procurement_bill_source.branch_id=?) AND (?::text IS NULL OR procurement_bill_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_bill_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_bill_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_bill_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_bill_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_bill_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=procurement_bill_source.fulfillment_id AND primary_receipt.order_id=procurement_bill_source.order_id AND primary_order.company_id=procurement_bill_source.company_id AND primary_order.kind='purchase' AND primary_order.party_id=procurement_bill_source.supplier_id AND primary_order.currency=procurement_bill_source.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=procurement_bill_source.id AND br.fulfillment_id=procurement_bill_source.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=procurement_bill_source.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>procurement_bill_source.company_id OR o.party_id<>procurement_bill_source.supplier_id OR o.currency<>procurement_bill_source.currency)))))"#,
};

/// Native successor of the enforced `procurementSourceReadScope` `staff` surface (commerce=yes, finance=no) from the retired TS composition in `record-purchases.ts`. Supports only the enforced surface composition.
pub const FRAG_SCOPE_STAFF_COMMERCE: &str = "procurement_frag_scope_staff_commerce";
const FRAGMENT_SCOPE_STAFF_COMMERCE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SCOPE_STAFF_COMMERCE,
    sql: r#"(staff_notifications.record_type NOT IN ('procurement_rfq','supplier_promise','supplier_bill') OR (staff_notifications.record_type='procurement_rfq' AND EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=staff_notifications.record_id AND procurement_source.company_id=staff_notifications.company_id AND procurement_source.company_id=? AND (?::text IS NULL OR procurement_source.branch_id=?) AND (?::text IS NULL OR procurement_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))))) OR (staff_notifications.record_type='supplier_promise' AND EXISTS(SELECT 1 FROM commerce_orders procurement_promise_source WHERE procurement_promise_source.id=staff_notifications.record_id AND procurement_promise_source.company_id=staff_notifications.company_id AND procurement_promise_source.kind='purchase' AND procurement_promise_source.company_id=? AND (?::text IS NULL OR procurement_promise_source.branch_id=?) AND (?::text IS NULL OR procurement_promise_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_promise_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_promise_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_promise_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_promise_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_promise_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))))) OR (staff_notifications.record_type='supplier_bill' AND EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=staff_notifications.record_id AND procurement_bill_source.company_id=staff_notifications.company_id AND (FALSE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=procurement_bill_source.fulfillment_id AND primary_receipt.order_id=procurement_bill_source.order_id AND primary_order.company_id=procurement_bill_source.company_id AND primary_order.kind='purchase' AND primary_order.party_id=procurement_bill_source.supplier_id AND primary_order.currency=procurement_bill_source.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=procurement_bill_source.id AND br.fulfillment_id=procurement_bill_source.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=procurement_bill_source.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>procurement_bill_source.company_id OR o.party_id<>procurement_bill_source.supplier_id OR o.currency<>procurement_bill_source.currency)))))"#,
};

/// Native successor of the enforced `procurementSourceReadScope` `staff` surface (commerce=no, finance=yes) from the retired TS composition in `record-purchases.ts`. Supports only the enforced surface composition.
pub const FRAG_SCOPE_STAFF_FINANCE: &str = "procurement_frag_scope_staff_finance";
const FRAGMENT_SCOPE_STAFF_FINANCE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SCOPE_STAFF_FINANCE,
    sql: r#"(staff_notifications.record_type NOT IN ('procurement_rfq','supplier_promise','supplier_bill') OR (staff_notifications.record_type='procurement_rfq' AND EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=staff_notifications.record_id AND procurement_source.company_id=staff_notifications.company_id AND FALSE)) OR (staff_notifications.record_type='supplier_promise' AND EXISTS(SELECT 1 FROM commerce_orders procurement_promise_source WHERE procurement_promise_source.id=staff_notifications.record_id AND procurement_promise_source.company_id=staff_notifications.company_id AND procurement_promise_source.kind='purchase' AND FALSE)) OR (staff_notifications.record_type='supplier_bill' AND EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=staff_notifications.record_id AND procurement_bill_source.company_id=staff_notifications.company_id AND (procurement_bill_source.company_id=? AND (?::text IS NULL OR procurement_bill_source.branch_id=?) AND (?::text IS NULL OR procurement_bill_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_bill_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_bill_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_bill_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_bill_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_bill_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=procurement_bill_source.fulfillment_id AND primary_receipt.order_id=procurement_bill_source.order_id AND primary_order.company_id=procurement_bill_source.company_id AND primary_order.kind='purchase' AND primary_order.party_id=procurement_bill_source.supplier_id AND primary_order.currency=procurement_bill_source.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=procurement_bill_source.id AND br.fulfillment_id=procurement_bill_source.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=procurement_bill_source.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>procurement_bill_source.company_id OR o.party_id<>procurement_bill_source.supplier_id OR o.currency<>procurement_bill_source.currency)))))"#,
};

/// Native successor of the enforced `procurementSourceReadScope` `staff` surface (commerce=no, finance=no) from the retired TS composition in `record-purchases.ts`. Supports only the enforced surface composition.
pub const FRAG_SCOPE_STAFF_NONE: &str = "procurement_frag_scope_staff_none";
const FRAGMENT_SCOPE_STAFF_NONE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SCOPE_STAFF_NONE,
    sql: r#"(staff_notifications.record_type NOT IN ('procurement_rfq','supplier_promise','supplier_bill') OR (staff_notifications.record_type='procurement_rfq' AND EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=staff_notifications.record_id AND procurement_source.company_id=staff_notifications.company_id AND FALSE)) OR (staff_notifications.record_type='supplier_promise' AND EXISTS(SELECT 1 FROM commerce_orders procurement_promise_source WHERE procurement_promise_source.id=staff_notifications.record_id AND procurement_promise_source.company_id=staff_notifications.company_id AND procurement_promise_source.kind='purchase' AND FALSE)) OR (staff_notifications.record_type='supplier_bill' AND EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=staff_notifications.record_id AND procurement_bill_source.company_id=staff_notifications.company_id AND (FALSE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=procurement_bill_source.fulfillment_id AND primary_receipt.order_id=procurement_bill_source.order_id AND primary_order.company_id=procurement_bill_source.company_id AND primary_order.kind='purchase' AND primary_order.party_id=procurement_bill_source.supplier_id AND primary_order.currency=procurement_bill_source.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=procurement_bill_source.id AND br.fulfillment_id=procurement_bill_source.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=procurement_bill_source.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>procurement_bill_source.company_id OR o.party_id<>procurement_bill_source.supplier_id OR o.currency<>procurement_bill_source.currency)))))"#,
};

/// Native successor of the enforced `procurementSourceReadScope` `inbox` surface (commerce=yes, finance=yes) from the retired TS composition in `record-purchases.ts`. Supports only the enforced surface composition.
pub const FRAG_SCOPE_INBOX_BOTH: &str = "procurement_frag_scope_inbox_both";
const FRAGMENT_SCOPE_INBOX_BOTH: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SCOPE_INBOX_BOTH,
    sql: r#"(e.source_type NOT IN ('procurement_rfq','supplier_promise','supplier_bill') OR (e.source_type='procurement_rfq' AND EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=e.source_id AND procurement_source.company_id=e.company_id AND procurement_source.company_id=? AND (?::text IS NULL OR procurement_source.branch_id=?) AND (?::text IS NULL OR procurement_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))))) OR (e.source_type='supplier_promise' AND EXISTS(SELECT 1 FROM commerce_orders procurement_promise_source WHERE procurement_promise_source.id=e.source_id AND procurement_promise_source.company_id=e.company_id AND procurement_promise_source.kind='purchase' AND procurement_promise_source.company_id=? AND (?::text IS NULL OR procurement_promise_source.branch_id=?) AND (?::text IS NULL OR procurement_promise_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_promise_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_promise_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_promise_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_promise_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_promise_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))))) OR (e.source_type='supplier_bill' AND EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=e.source_id AND procurement_bill_source.company_id=e.company_id AND (procurement_bill_source.company_id=? AND (?::text IS NULL OR procurement_bill_source.branch_id=?) AND (?::text IS NULL OR procurement_bill_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_bill_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_bill_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_bill_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_bill_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_bill_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=procurement_bill_source.fulfillment_id AND primary_receipt.order_id=procurement_bill_source.order_id AND primary_order.company_id=procurement_bill_source.company_id AND primary_order.kind='purchase' AND primary_order.party_id=procurement_bill_source.supplier_id AND primary_order.currency=procurement_bill_source.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=procurement_bill_source.id AND br.fulfillment_id=procurement_bill_source.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=procurement_bill_source.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>procurement_bill_source.company_id OR o.party_id<>procurement_bill_source.supplier_id OR o.currency<>procurement_bill_source.currency)))))"#,
};

/// Native successor of the enforced `procurementSourceReadScope` `inbox` surface (commerce=yes, finance=no) from the retired TS composition in `record-purchases.ts`. Supports only the enforced surface composition.
pub const FRAG_SCOPE_INBOX_COMMERCE: &str = "procurement_frag_scope_inbox_commerce";
const FRAGMENT_SCOPE_INBOX_COMMERCE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SCOPE_INBOX_COMMERCE,
    sql: r#"(e.source_type NOT IN ('procurement_rfq','supplier_promise','supplier_bill') OR (e.source_type='procurement_rfq' AND EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=e.source_id AND procurement_source.company_id=e.company_id AND procurement_source.company_id=? AND (?::text IS NULL OR procurement_source.branch_id=?) AND (?::text IS NULL OR procurement_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))))) OR (e.source_type='supplier_promise' AND EXISTS(SELECT 1 FROM commerce_orders procurement_promise_source WHERE procurement_promise_source.id=e.source_id AND procurement_promise_source.company_id=e.company_id AND procurement_promise_source.kind='purchase' AND procurement_promise_source.company_id=? AND (?::text IS NULL OR procurement_promise_source.branch_id=?) AND (?::text IS NULL OR procurement_promise_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_promise_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_promise_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_promise_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_promise_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_promise_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))))) OR (e.source_type='supplier_bill' AND EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=e.source_id AND procurement_bill_source.company_id=e.company_id AND (FALSE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=procurement_bill_source.fulfillment_id AND primary_receipt.order_id=procurement_bill_source.order_id AND primary_order.company_id=procurement_bill_source.company_id AND primary_order.kind='purchase' AND primary_order.party_id=procurement_bill_source.supplier_id AND primary_order.currency=procurement_bill_source.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=procurement_bill_source.id AND br.fulfillment_id=procurement_bill_source.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=procurement_bill_source.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>procurement_bill_source.company_id OR o.party_id<>procurement_bill_source.supplier_id OR o.currency<>procurement_bill_source.currency)))))"#,
};

/// Native successor of the enforced `procurementSourceReadScope` `inbox` surface (commerce=no, finance=yes) from the retired TS composition in `record-purchases.ts`. Supports only the enforced surface composition.
pub const FRAG_SCOPE_INBOX_FINANCE: &str = "procurement_frag_scope_inbox_finance";
const FRAGMENT_SCOPE_INBOX_FINANCE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SCOPE_INBOX_FINANCE,
    sql: r#"(e.source_type NOT IN ('procurement_rfq','supplier_promise','supplier_bill') OR (e.source_type='procurement_rfq' AND EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=e.source_id AND procurement_source.company_id=e.company_id AND FALSE)) OR (e.source_type='supplier_promise' AND EXISTS(SELECT 1 FROM commerce_orders procurement_promise_source WHERE procurement_promise_source.id=e.source_id AND procurement_promise_source.company_id=e.company_id AND procurement_promise_source.kind='purchase' AND FALSE)) OR (e.source_type='supplier_bill' AND EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=e.source_id AND procurement_bill_source.company_id=e.company_id AND (procurement_bill_source.company_id=? AND (?::text IS NULL OR procurement_bill_source.branch_id=?) AND (?::text IS NULL OR procurement_bill_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_bill_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_bill_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_bill_source.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=procurement_bill_source.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=procurement_bill_source.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=procurement_bill_source.fulfillment_id AND primary_receipt.order_id=procurement_bill_source.order_id AND primary_order.company_id=procurement_bill_source.company_id AND primary_order.kind='purchase' AND primary_order.party_id=procurement_bill_source.supplier_id AND primary_order.currency=procurement_bill_source.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=procurement_bill_source.id AND br.fulfillment_id=procurement_bill_source.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=procurement_bill_source.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>procurement_bill_source.company_id OR o.party_id<>procurement_bill_source.supplier_id OR o.currency<>procurement_bill_source.currency)))))"#,
};

/// Native successor of the enforced `procurementSourceReadScope` `inbox` surface (commerce=no, finance=no) from the retired TS composition in `record-purchases.ts`. Supports only the enforced surface composition.
pub const FRAG_SCOPE_INBOX_NONE: &str = "procurement_frag_scope_inbox_none";
const FRAGMENT_SCOPE_INBOX_NONE: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_SCOPE_INBOX_NONE,
    sql: r#"(e.source_type NOT IN ('procurement_rfq','supplier_promise','supplier_bill') OR (e.source_type='procurement_rfq' AND EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=e.source_id AND procurement_source.company_id=e.company_id AND FALSE)) OR (e.source_type='supplier_promise' AND EXISTS(SELECT 1 FROM commerce_orders procurement_promise_source WHERE procurement_promise_source.id=e.source_id AND procurement_promise_source.company_id=e.company_id AND procurement_promise_source.kind='purchase' AND FALSE)) OR (e.source_type='supplier_bill' AND EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=e.source_id AND procurement_bill_source.company_id=e.company_id AND (FALSE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=procurement_bill_source.fulfillment_id AND primary_receipt.order_id=procurement_bill_source.order_id AND primary_order.company_id=procurement_bill_source.company_id AND primary_order.kind='purchase' AND primary_order.party_id=procurement_bill_source.supplier_id AND primary_order.currency=procurement_bill_source.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=procurement_bill_source.id AND br.fulfillment_id=procurement_bill_source.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=procurement_bill_source.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>procurement_bill_source.company_id OR o.party_id<>procurement_bill_source.supplier_id OR o.currency<>procurement_bill_source.currency)))))"#,
};

/// Native successor of the retired `commerceFinalOwnerProjectionSources`
/// bill-match-receipts head: the frozen projection from
/// `owner_projection_head.rs`, planned as a zero-bind fragment. The caller
/// splices its own scope/authority filters after this head.
pub const FRAG_HEAD_BILL_MATCH_RECEIPTS: &str = "procurement_frag_head_bill_match_receipts";
const FRAGMENT_HEAD_BILL_MATCH_RECEIPTS: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_HEAD_BILL_MATCH_RECEIPTS,
    sql: crate::adapters::owner_projection_head::HEAD_BILL_MATCH_RECEIPTS,
};

/// Native successor of the retired `commerceFinalOwnerProjectionSources`
/// bill-matches head: the frozen projection from `owner_projection_head.rs`,
/// planned as a zero-bind fragment.
pub const FRAG_HEAD_BILL_MATCHES: &str = "procurement_frag_head_bill_matches";
const FRAGMENT_HEAD_BILL_MATCHES: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_HEAD_BILL_MATCHES,
    sql: crate::adapters::owner_projection_head::HEAD_BILL_MATCHES,
};

/// Native successor of the retired `commerceFinalOwnerProjectionSources`
/// request-orders head: the frozen projection from `owner_projection_head.rs`,
/// planned as a zero-bind fragment.
pub const FRAG_HEAD_REQUEST_ORDERS: &str = "procurement_frag_head_request_orders";
const FRAGMENT_HEAD_REQUEST_ORDERS: NativeFragmentStatement = NativeFragmentStatement {
    kind: FRAG_HEAD_REQUEST_ORDERS,
    sql: crate::adapters::owner_projection_head::HEAD_REQUEST_ORDERS,
};

const FRAGMENTS: &[NativeFragmentStatement] = &[
    FRAGMENT_SUPPLIER_BILL_OWNER_R,
    FRAGMENT_SUPPLIER_BILL_OWNER_BILL_SOURCE,
    FRAGMENT_SOURCE_VISIBLE_RFQ,
    FRAGMENT_SOURCE_VISIBLE_BILL,
    FRAGMENT_PROMISE_SOURCE_VISIBLE,
    FRAGMENT_ACTUAL_SOURCE_RFQ,
    FRAGMENT_ACTUAL_SOURCE_BILL,
    FRAGMENT_PURCHASE_CLOCK_O,
    FRAGMENT_PURCHASE_CLOCK_R,
    FRAGMENT_PURCHASE_CLOCK_PROCUREMENT_SOURCE,
    FRAGMENT_PURCHASE_CLOCK_PROCUREMENT_BILL_SOURCE,
    FRAGMENT_PURCHASE_CLOCK_PROCUREMENT_PROMISE_SOURCE,
    FRAGMENT_SRC_O_CLOCK,
    FRAGMENT_SRC_O_TRUE,
    FRAGMENT_SRC_R_CLOCK,
    FRAGMENT_SRC_R_TRUE,
    FRAGMENT_SRC_PROCUREMENT_SOURCE_CLOCK,
    FRAGMENT_SRC_PROCUREMENT_SOURCE_TRUE,
    FRAGMENT_SRC_PROCUREMENT_BILL_SOURCE_CLOCK,
    FRAGMENT_SRC_PROCUREMENT_BILL_SOURCE_TRUE,
    FRAGMENT_SRC_PROCUREMENT_PROMISE_SOURCE_CLOCK,
    FRAGMENT_SRC_PROCUREMENT_PROMISE_SOURCE_TRUE,
    FRAGMENT_BILL_R_CLOCK,
    FRAGMENT_BILL_R_TRUE,
    FRAGMENT_BILL_DENIED_R,
    FRAGMENT_BILL_PROCUREMENT_BILL_SOURCE_CLOCK,
    FRAGMENT_BILL_PROCUREMENT_BILL_SOURCE_TRUE,
    FRAGMENT_BILL_DENIED_PROCUREMENT_BILL_SOURCE,
    FRAGMENT_SCOPE_RECORDS_BOTH,
    FRAGMENT_SCOPE_RECORDS_COMMERCE,
    FRAGMENT_SCOPE_RECORDS_FINANCE,
    FRAGMENT_SCOPE_RECORDS_NONE,
    FRAGMENT_SCOPE_STAFF_BOTH,
    FRAGMENT_SCOPE_STAFF_COMMERCE,
    FRAGMENT_SCOPE_STAFF_FINANCE,
    FRAGMENT_SCOPE_STAFF_NONE,
    FRAGMENT_SCOPE_INBOX_BOTH,
    FRAGMENT_SCOPE_INBOX_COMMERCE,
    FRAGMENT_SCOPE_INBOX_FINANCE,
    FRAGMENT_SCOPE_INBOX_NONE,
    FRAGMENT_HEAD_BILL_MATCH_RECEIPTS,
    FRAGMENT_HEAD_BILL_MATCHES,
    FRAGMENT_HEAD_REQUEST_ORDERS,
];

/// Resolve an allow-listed owner fragment by kind (plan-only; never a read).
pub fn fragment_statement(kind: &str) -> Option<&'static NativeFragmentStatement> {
    FRAGMENTS.iter().find(|fragment| fragment.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragment_kinds_compose_byte_identical_to_retired_ts_helpers() {
        // Retired TS renderers (bill-source-sql via r23/r25/r50, r25/r52
        // sourceVisible, r39 actualSourceExists) reproduced here as literal
        // oracles; the caller-spliced compositions must match byte for byte.
        let owner = |alias: &str| {
            format!(
                "EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id={alias}.fulfillment_id AND primary_receipt.order_id={alias}.order_id AND primary_order.company_id={alias}.company_id AND primary_order.kind='purchase' AND primary_order.party_id={alias}.supplier_id AND primary_order.currency={alias}.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id={alias}.id AND br.fulfillment_id={alias}.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id={alias}.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>{alias}.company_id OR o.party_id<>{alias}.supplier_id OR o.currency<>{alias}.currency))"
            )
        };
        assert_eq!(
            fragment_statement(FRAG_SUPPLIER_BILL_OWNER_R)
                .expect("fragment")
                .sql,
            owner("r")
        );
        assert_eq!(
            fragment_statement(FRAG_SUPPLIER_BILL_OWNER_BILL_SOURCE)
                .expect("fragment")
                .sql,
            owner("procurement_bill_source")
        );
        let purchase_clock = |alias: &str| format!("EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id={alias}.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id={alias}.company_id AND retained_at<=procurement_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))");
        for (kind, alias) in [
            (FRAG_PURCHASE_CLOCK_O, "o"),
            (FRAG_PURCHASE_CLOCK_R, "r"),
            (FRAG_PURCHASE_CLOCK_PROCUREMENT_SOURCE, "procurement_source"),
            (FRAG_PURCHASE_CLOCK_PROCUREMENT_BILL_SOURCE, "procurement_bill_source"),
            (FRAG_PURCHASE_CLOCK_PROCUREMENT_PROMISE_SOURCE, "procurement_promise_source"),
        ] {
            assert_eq!(fragment_statement(kind).expect("fragment").sql, purchase_clock(alias));
        }
        assert_eq!(
            format!(
                "{}workspace_records.id AND procurement_source.company_id=workspace_records.company_id AND SCOPE)",
                fragment_statement(FRAG_SOURCE_VISIBLE_RFQ).expect("fragment").sql
            ),
            "EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=workspace_records.id AND procurement_source.company_id=workspace_records.company_id AND SCOPE)"
        );
        assert_eq!(
            format!(
                "{}e.source_id AND procurement_bill_source.company_id=e.company_id AND SCOPE)",
                fragment_statement(FRAG_SOURCE_VISIBLE_BILL).expect("fragment").sql
            ),
            "EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=e.source_id AND procurement_bill_source.company_id=e.company_id AND SCOPE)"
        );
        assert_eq!(
            format!(
                "{}e.source_id AND procurement_promise_source.company_id=e.company_id AND procurement_promise_source.kind='purchase' AND SCOPE)",
                fragment_statement(FRAG_PROMISE_SOURCE_VISIBLE)
                    .expect("fragment")
                    .sql
            ),
            "EXISTS(SELECT 1 FROM commerce_orders procurement_promise_source WHERE procurement_promise_source.id=e.source_id AND procurement_promise_source.company_id=e.company_id AND procurement_promise_source.kind='purchase' AND SCOPE)"
        );
        assert_eq!(
            format!(
                "{}{})",
                fragment_statement(FRAG_ACTUAL_SOURCE_RFQ)
                    .expect("fragment")
                    .sql,
                "workspace_records.id"
            ),
            "(SELECT 1 FROM procurement_rfqs actual_rfq WHERE actual_rfq.id=workspace_records.id)"
        );
        assert_eq!(
            format!(
                "{}{})",
                fragment_statement(FRAG_ACTUAL_SOURCE_BILL).expect("fragment").sql,
                "workspace_records.id"
            ),
            "(SELECT 1 FROM procurement_bill_matches actual_bill WHERE actual_bill.id=workspace_records.id)"
        );
        // Whole-predicate fragments (fam3): the src/bill texts equal the
        // retired record-purchases.ts:41 composition rebuilt here from the
        // assignment oracle, the purchase-clock closures above and the
        // owner closures above. Scope texts equal the retired read-scope
        // composition rebuilt from those predicate fragments and the heads.
        let assignment = |alias: &str, permission: &str| {
            format!("EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id={alias}.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'{permission}')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id={alias}.branch_id OR g.scope_kind='department' AND g.scope_node_id={alias}.department_id))")
        };
        let src_pred = |alias: &str, permission: &str, purchase: &str| {
            format!("{alias}.company_id=? AND (?::text IS NULL OR {alias}.branch_id=?) AND (?::text IS NULL OR {alias}.department_id=?) AND {} AND {}", assignment(alias, permission), purchase)
        };
        let clock_of = |kind: &str| fragment_statement(kind).expect("fragment").sql;
        for (kind, alias) in [
            (FRAG_SRC_O_CLOCK, "o"),
            (FRAG_SRC_R_CLOCK, "r"),
            (FRAG_SRC_PROCUREMENT_SOURCE_CLOCK, "procurement_source"),
            (FRAG_SRC_PROCUREMENT_BILL_SOURCE_CLOCK, "procurement_bill_source"),
            (FRAG_SRC_PROCUREMENT_PROMISE_SOURCE_CLOCK, "procurement_promise_source"),
        ] {
            let clock_kind = match alias {
                "o" => FRAG_PURCHASE_CLOCK_O,
                "r" => FRAG_PURCHASE_CLOCK_R,
                "procurement_source" => FRAG_PURCHASE_CLOCK_PROCUREMENT_SOURCE,
                "procurement_bill_source" => FRAG_PURCHASE_CLOCK_PROCUREMENT_BILL_SOURCE,
                _ => FRAG_PURCHASE_CLOCK_PROCUREMENT_PROMISE_SOURCE,
            };
            assert_eq!(clock_of(kind), src_pred(alias, "commerce.read", &purchase_clock(alias)));
            assert_eq!(clock_of(kind), src_pred(alias, "commerce.read", clock_of(clock_kind)));
        }
        for (kind, alias) in [
            (FRAG_SRC_O_TRUE, "o"),
            (FRAG_SRC_R_TRUE, "r"),
            (FRAG_SRC_PROCUREMENT_SOURCE_TRUE, "procurement_source"),
            (FRAG_SRC_PROCUREMENT_BILL_SOURCE_TRUE, "procurement_bill_source"),
            (FRAG_SRC_PROCUREMENT_PROMISE_SOURCE_TRUE, "procurement_promise_source"),
        ] {
            assert_eq!(clock_of(kind), src_pred(alias, "commerce.read", "TRUE"));
        }
        for (kind_clock, kind_true, kind_denied, alias) in [
            (FRAG_BILL_R_CLOCK, FRAG_BILL_R_TRUE, FRAG_BILL_DENIED_R, "r"),
            (
                FRAG_BILL_PROCUREMENT_BILL_SOURCE_CLOCK,
                FRAG_BILL_PROCUREMENT_BILL_SOURCE_TRUE,
                FRAG_BILL_DENIED_PROCUREMENT_BILL_SOURCE,
                "procurement_bill_source",
            ),
        ] {
            assert_eq!(
                clock_of(kind_clock),
                format!("({}) AND {}", src_pred(alias, "finance.read", &purchase_clock(alias)), owner(alias))
            );
            assert_eq!(
                clock_of(kind_true),
                format!("({}) AND {}", src_pred(alias, "finance.read", "TRUE"), owner(alias))
            );
            assert_eq!(clock_of(kind_denied), format!("(FALSE) AND {}", owner(alias)));
        }
        let visible = |head: &str, idref: &str, alias: &str, company: &str, where_: &str| {
            format!("{head}{idref} AND {alias}.company_id={company} AND {where_})")
        };
        let records_scope = |rfq_where: &str, bill_where: &str| {
            format!(
                "(NOT(module_id='procurement' AND (EXISTS{}workspace_records.id) OR EXISTS{}workspace_records.id)) OR {} OR {})",
                clock_of(FRAG_ACTUAL_SOURCE_RFQ),
                clock_of(FRAG_ACTUAL_SOURCE_BILL),
                visible(clock_of(FRAG_SOURCE_VISIBLE_RFQ), "workspace_records.id", "procurement_source", "workspace_records.company_id", rfq_where),
                visible(clock_of(FRAG_SOURCE_VISIBLE_BILL), "workspace_records.id", "procurement_bill_source", "workspace_records.company_id", bill_where),
            )
        };
        let typed_scope = |type_ref: &str, idref: &str, company: &str, rfq_where: &str, promise_where: &str, bill_where: &str| {
            format!(
                "({type_ref} NOT IN ('procurement_rfq','supplier_promise','supplier_bill') OR ({type_ref}='procurement_rfq' AND {}) OR ({type_ref}='supplier_promise' AND {}) OR ({type_ref}='supplier_bill' AND {}))",
                visible(clock_of(FRAG_SOURCE_VISIBLE_RFQ), idref, "procurement_source", company, rfq_where),
                format!("{}{} AND procurement_promise_source.company_id={company} AND procurement_promise_source.kind='purchase' AND {promise_where})", clock_of(FRAG_PROMISE_SOURCE_VISIBLE), idref),
                visible(clock_of(FRAG_SOURCE_VISIBLE_BILL), idref, "procurement_bill_source", company, bill_where),
            )
        };
        let rfq_clock = clock_of(FRAG_SRC_PROCUREMENT_SOURCE_CLOCK);
        let promise_clock = clock_of(FRAG_SRC_PROCUREMENT_PROMISE_SOURCE_CLOCK);
        let bill_clock = clock_of(FRAG_BILL_PROCUREMENT_BILL_SOURCE_CLOCK);
        let bill_denied = clock_of(FRAG_BILL_DENIED_PROCUREMENT_BILL_SOURCE);
        for (kind, expected) in [
            (FRAG_SCOPE_RECORDS_BOTH, records_scope(rfq_clock, bill_clock)),
            (FRAG_SCOPE_RECORDS_COMMERCE, records_scope(rfq_clock, bill_denied)),
            (FRAG_SCOPE_RECORDS_FINANCE, records_scope("FALSE", bill_clock)),
            (FRAG_SCOPE_RECORDS_NONE, records_scope("FALSE", bill_denied)),
        ] {
            assert_eq!(clock_of(kind), expected, "scope {kind}");
        }
        for (kind, type_ref, idref, company) in [
            (FRAG_SCOPE_STAFF_BOTH, "staff_notifications.record_type", "staff_notifications.record_id", "staff_notifications.company_id"),
            (FRAG_SCOPE_INBOX_BOTH, "e.source_type", "e.source_id", "e.company_id"),
        ] {
            assert_eq!(clock_of(kind), typed_scope(type_ref, idref, company, rfq_clock, promise_clock, bill_clock), "scope {kind}");
        }
        for (kind, type_ref, idref, company) in [
            (FRAG_SCOPE_STAFF_COMMERCE, "staff_notifications.record_type", "staff_notifications.record_id", "staff_notifications.company_id"),
            (FRAG_SCOPE_INBOX_COMMERCE, "e.source_type", "e.source_id", "e.company_id"),
        ] {
            assert_eq!(clock_of(kind), typed_scope(type_ref, idref, company, rfq_clock, promise_clock, bill_denied), "scope {kind}");
        }
        for (kind, type_ref, idref, company) in [
            (FRAG_SCOPE_STAFF_FINANCE, "staff_notifications.record_type", "staff_notifications.record_id", "staff_notifications.company_id"),
            (FRAG_SCOPE_INBOX_FINANCE, "e.source_type", "e.source_id", "e.company_id"),
        ] {
            assert_eq!(clock_of(kind), typed_scope(type_ref, idref, company, "FALSE", "FALSE", bill_clock), "scope {kind}");
        }
        for (kind, type_ref, idref, company) in [
            (FRAG_SCOPE_STAFF_NONE, "staff_notifications.record_type", "staff_notifications.record_id", "staff_notifications.company_id"),
            (FRAG_SCOPE_INBOX_NONE, "e.source_type", "e.source_id", "e.company_id"),
        ] {
            assert_eq!(clock_of(kind), typed_scope(type_ref, idref, company, "FALSE", "FALSE", bill_denied), "scope {kind}");
        }
        // Owner projection heads (fam4): the fragment sql is the frozen
        // head const itself, byte-identical at 104/452/141 bytes.
        for (kind, head, len) in [
            (
                FRAG_HEAD_BILL_MATCH_RECEIPTS,
                crate::adapters::owner_projection_head::HEAD_BILL_MATCH_RECEIPTS,
                104usize,
            ),
            (
                FRAG_HEAD_BILL_MATCHES,
                crate::adapters::owner_projection_head::HEAD_BILL_MATCHES,
                452,
            ),
            (
                FRAG_HEAD_REQUEST_ORDERS,
                crate::adapters::owner_projection_head::HEAD_REQUEST_ORDERS,
                141,
            ),
        ] {
            let fragment = fragment_statement(kind).expect("head fragment");
            assert_eq!(fragment.sql, head, "head fragment {kind}");
            assert_eq!(fragment.sql.len(), len, "head fragment {kind}");
            assert_eq!(fragment.sql.matches('?').count(), 0, "head fragment {kind}");
        }
        assert_eq!(FRAGMENTS.len(), 43);
        // Fragments are plan-only: never executable reads, never writes.
        // Whole-predicate fragments carry caller-supplied `?` placeholders
        // (the plan route still sends zero values); every other fragment
        // stays zero-bind.
        for fragment in FRAGMENTS {
            assert!(
                !is_read(fragment.kind),
                "fragment {} must not be a read",
                fragment.kind
            );
            let expected = if fragment.kind.starts_with("procurement_frag_src_")
                || (fragment.kind.starts_with("procurement_frag_bill_")
                    && !fragment.kind.starts_with("procurement_frag_bill_denied_"))
            {
                8
            } else if fragment.kind.starts_with("procurement_frag_scope_records_") {
                if fragment.kind.ends_with("_both") {
                    16
                } else if fragment.kind.ends_with("_none") {
                    0
                } else {
                    8
                }
            } else if fragment.kind.starts_with("procurement_frag_scope_") {
                if fragment.kind.ends_with("_both") {
                    24
                } else if fragment.kind.ends_with("_commerce") {
                    16
                } else if fragment.kind.ends_with("_finance") {
                    8
                } else {
                    0
                }
            } else {
                0
            };
            assert_eq!(
                fragment.sql.matches('?').count(),
                expected,
                "fragment {} binds",
                fragment.kind
            );
        }
        assert!(fragment_statement("procurement_frag_unknown").is_none());
        assert!(fragment_statement(RD_RFQ_SCOPED_LIST).is_none());
    }

    #[test]
    fn every_statement_keeps_its_parentheses_balanced() {
        // The handoff aggregate carried one surplus close after 4510b373c swapped
        // the inline subquery for `jsonbAggBy`, which renders its own close. Every
        // read now balances, so a future flattening slip fails here rather than at
        // PostgreSQL with 42601.
        for read in READS {
            let mut depth = 0isize;
            let mut index = 0;
            let bytes = read.sql.as_bytes();
            while index < bytes.len() {
                match bytes[index] {
                    b'\'' => {
                        index += 1;
                        let mut closed = false;
                        while index < bytes.len() {
                            if bytes[index] != b'\'' {
                                index += 1;
                                continue;
                            }
                            if bytes.get(index + 1) == Some(&b'\'') {
                                index += 2;
                                continue;
                            }
                            index += 1;
                            closed = true;
                            break;
                        }
                        assert!(closed, "{}: unterminated string literal", read.kind);
                    }
                    b'(' => {
                        depth += 1;
                        index += 1;
                    }
                    b')' => {
                        depth -= 1;
                        assert!(depth >= 0, "{}: close before open", read.kind);
                        index += 1;
                    }
                    _ => index += 1,
                }
            }
            assert_eq!(depth, 0, "{}", read.kind);
        }
    }

    #[test]
    fn read_kinds_are_distinct_from_write_kinds() {
        assert!(is_read(RD_INVOICE_MATCH_FOR_FINANCE));
        assert!(is_read(RD_REQUEST_QUOTATION));
        assert!(is_read(RD_OPERATIONAL_ATTACHMENT_BILL_MATCH));
        assert!(is_read(RD_DOCUMENT_POSTING_MATCHED_BILL));
        assert!(is_read(RD_BILL_MATCH_RECEIPTS));
        assert!(is_read(RD_ACTIVE_QUOTATION_COUNT));
        assert!(is_read(RD_REQUEST_ALLOCATIONS));
        assert!(is_read(RD_REQUEST_ALLOCATIONS_SCOPED));
        assert!(is_read(RD_REQUEST_ORDER_LINK));
        assert!(is_read(RD_BILL_MATCH_RECEIPT_HISTORY));
        assert!(is_read(RD_INVOICE_POLICY_MATCHING_REQUIRED));
        assert!(is_read(RD_RECORD_BILL_MATCH_EXISTS));
        assert!(is_read(RD_RECORD_RFQ_EXISTS));
        assert!(is_read(RD_BILL_MATCH_EVENTS));
        assert!(is_read(RD_BILL_MATCH_LINES_FOR_INVOICE));
        assert!(is_read(RD_POSTED_BILL_MATCH_FOR_INVOICE));
        assert!(is_read(RD_EMPLOYEE_REQUEST_ORDERED_QUOTATION));
        assert!(is_read(RD_HANDOFF_APPROVED_QUOTATION));
        assert!(is_read(RD_PROGRESS_REQUEST_RFQS));
        assert!(is_read(RD_RFQ_BY_ORDER));
        assert!(is_read(RD_BILL_BY_INVOICE));
        assert!(is_read(RD_LATEST_BILL_BY_FULFILLMENT));
        assert!(is_read(RD_PROMISE_HISTORY_BY_ORDER));
        assert!(is_read(RD_PROMISE_SCHEDULE_BY_ORDER));
        assert!(is_read(RD_OPEN_PROMISE_LINES_BY_ORDER));
        assert!(is_read(RD_RFQ_OFFER_LINES));
        assert!(is_read(RD_RFQ_SCOPED_DETAIL));
        assert!(is_read(RD_RFQ_SCOPED_LIST));
        assert!(is_read(RD_ATTACHMENT_RFQ_SOURCE_IMAGE));
        assert!(is_read(RD_ATTACHMENT_BILL_SOURCE_IMAGE));
        assert!(is_read(RD_RFQ_DETAIL_LINES));
        assert!(is_read(RD_RFQ_DETAIL_EVENTS));
        assert!(is_read(RD_ATTACHMENT_POLICY_RFQ_DESCRIPTOR));
        assert!(is_read(RD_RFQ_OFFERS));
        assert!(is_read(RD_RFQ_ACTIVE_PRODUCTS));
        assert!(is_read(RD_RFQ_ACTIVE_WAREHOUSES));
        assert!(is_read(RD_RFQ_ACTIVE_SUPPLIERS));
        assert!(is_read(RD_RFQ_CURRENCY));
        assert!(is_read(RD_RFQ_WAREHOUSE));
        assert!(is_read(RD_RFQ_PRODUCT));
        assert!(is_read(RD_RFQ_SUPPLIER));
        assert!(is_read(RD_SUPPLIER_BILL_DETAIL_RECEIPTS));
        assert!(is_read(RD_PROGRESS_ORDERS));
        assert!(is_read(RD_PROGRESS_QUANTITIES));
        assert!(is_read(RD_PROGRESS_RECEIPTS));
        assert!(is_read(RD_SUPPLIER_BILL_HANDOFF_GUARD));
        assert!(is_read(RD_SUPPLIER_BILL_POST_GUARD));
        assert!(is_read(RD_SUPPLIER_BILL_RECEIPT_GUARD));
        assert!(is_read(RD_RFQ_VERSION_GUARD));
        assert!(is_read(RD_RFQ_CURRENCY_GUARD));
        assert!(is_read(RD_RFQ_WAREHOUSE_GUARD));
        assert!(is_read(RD_RFQ_PRODUCT_GUARD));
        assert!(is_read(RD_RFQ_SUPPLIER_GUARD));
        assert!(is_read(RD_RFQ_HANDOFF_SOURCE_GUARD));
        assert!(is_read(RD_SOURCE_RFQ));
        assert!(is_read(RD_SOURCE_PURCHASE));
        assert!(is_read(RD_ATTACHMENT_PURCHASE_RFQ_WITNESS));
        assert!(is_read(RD_ATTACHMENT_PURCHASE_BILL_WITNESS));
        assert!(is_read(RD_SUPPLIER_BILL_PURCHASE_IMAGE));
        assert!(is_read(RD_SOURCE_FENCE_RFQ));
        assert!(is_read(RD_SOURCE_FENCE_PURCHASE));
        assert!(is_read(RD_ATTACHMENT_PURCHASE_RFQ_OWNER));
        assert!(is_read(RD_ATTACHMENT_PURCHASE_BILL_OWNER));
        assert!(is_read(RD_ATTACHMENT_PURCHASE_RFQ_AUTHORITY_GUARD));
        assert!(is_read(RD_ATTACHMENT_PURCHASE_BILL_AUTHORITY_GUARD));
        assert!(is_read(RD_OPERATIONAL_ATTACHMENT_BILL_VERSION_GUARD));
        assert!(is_read(RD_ATTACHMENT_SERVICE_RFQ_VERSION_GUARD));
        assert!(is_read(RD_RFQ_HANDOFF_REQUEST_EVIDENCE_GUARD));
        assert!(is_read(RD_RFQ_REQUEST_APPROVAL_GUARD));
        assert!(is_read(RD_COMMAND_RECEIPT_REPLAY));
        assert!(is_read(RD_RFQ_SOURCE_STATE));
        assert!(is_read(RD_RFQ_WORK_ROWS));
        assert!(is_read(RD_PROGRESS_BILLS));
        assert!(is_read(RD_PROGRESS_PAYMENTS));
        assert!(is_read(RD_SUPPLIER_BILL_POINT));
        assert!(is_read(RD_SUPPLIER_BILL_WORKSPACE));
        assert!(is_read(RD_SUPPLIER_BILL_CAPTURE_OPTIONS));
        assert!(is_read(RD_SUPPLIER_BILL_DETAIL_LINES));
        assert!(is_read(RD_SUPPLIER_BILL_EXPENSE_ACCOUNTS));
        assert!(is_read(RD_SUPPLIER_BILL_WORK_ELIGIBLE));
        assert!(is_read(RD_PROMISE_ORDER));
        assert!(is_read(RD_PROMISE_DETAIL_LINES));
        assert!(is_read(RD_PROMISE_WORK_ROWS));
        assert!(!is_read("procurement_stmt_1"));
        assert!(read_statement("not_a_native_read").is_none());
    }

    #[test]
    fn entrypoint_read_plans_are_ledger_free_and_bounded() {
        for (kind, binds, table) in [
            (
                RD_INVOICE_MATCH_FOR_FINANCE,
                2usize,
                "procurement_bill_matches",
            ),
            (RD_REQUEST_QUOTATION, 2usize, "procurement_rfqs"),
            (
                RD_OPERATIONAL_ATTACHMENT_BILL_MATCH,
                2usize,
                "procurement_bill_matches",
            ),
            (
                RD_DOCUMENT_POSTING_MATCHED_BILL,
                2usize,
                "procurement_bill_matches",
            ),
            (
                RD_BILL_MATCH_RECEIPTS,
                1usize,
                "procurement_bill_match_receipts",
            ),
            (
                RD_ACTIVE_QUOTATION_COUNT,
                1usize,
                "procurement_rfqs",
            ),
            (
                RD_REQUEST_ALLOCATIONS,
                1usize,
                "procurement_rfq_lines",
            ),
            (
                RD_REQUEST_ALLOCATIONS_SCOPED,
                2usize,
                "procurement_rfq_lines",
            ),
            (
                RD_REQUEST_ORDER_LINK,
                2usize,
                "procurement_request_orders",
            ),
            (
                RD_BILL_MATCH_RECEIPT_HISTORY,
                1usize,
                "procurement_bill_match_receipts",
            ),
            (
                RD_INVOICE_POLICY_MATCHING_REQUIRED,
                1usize,
                "procurement_invoice_policies",
            ),
            (
                RD_RECORD_BILL_MATCH_EXISTS,
                1usize,
                "procurement_bill_matches",
            ),
            (RD_RECORD_RFQ_EXISTS, 1usize, "procurement_rfqs"),
            (
                RD_BILL_MATCH_EVENTS,
                1usize,
                "procurement_bill_match_events",
            ),
            (
                RD_BILL_MATCH_LINES_FOR_INVOICE,
                2usize,
                "procurement_bill_match_lines",
            ),
            (
                RD_POSTED_BILL_MATCH_FOR_INVOICE,
                2usize,
                "procurement_bill_matches",
            ),
            (
                RD_EMPLOYEE_REQUEST_ORDERED_QUOTATION,
                2usize,
                "procurement_rfqs",
            ),
            (RD_HANDOFF_APPROVED_QUOTATION, 2usize, "procurement_rfqs"),
            (
                RD_PROGRESS_REQUEST_RFQS,
                2usize,
                "procurement_rfqs",
            ),
            (RD_RFQ_BY_ORDER, 2usize, "procurement_rfqs"),
            (
                RD_BILL_BY_INVOICE,
                2usize,
                "procurement_bill_matches",
            ),
            (
                RD_LATEST_BILL_BY_FULFILLMENT,
                1usize,
                "procurement_bill_matches",
            ),
            (
                RD_PROMISE_HISTORY_BY_ORDER,
                1usize,
                "procurement_delivery_promises",
            ),
            (
                RD_PROMISE_SCHEDULE_BY_ORDER,
                1usize,
                "procurement_delivery_promise_lines",
            ),
            (
                RD_OPEN_PROMISE_LINES_BY_ORDER,
                1usize,
                "procurement_open_promise_lines",
            ),
            (RD_RFQ_SCOPED_DETAIL, 6usize, "procurement_rfqs"),
            (RD_RFQ_SCOPED_LIST, 5usize, "procurement_rfqs"),
            (
                RD_ATTACHMENT_RFQ_SOURCE_IMAGE,
                2usize,
                "procurement_rfqs",
            ),
            (
                RD_ATTACHMENT_BILL_SOURCE_IMAGE,
                2usize,
                "procurement_bill_matches",
            ),
            (RD_RFQ_DETAIL_LINES, 1usize, "procurement_rfq_lines"),
            (RD_RFQ_DETAIL_EVENTS, 1usize, "procurement_rfq_events"),
            (
                RD_ATTACHMENT_POLICY_RFQ_DESCRIPTOR,
                2usize,
                "procurement_rfqs",
            ),
            (RD_RFQ_OFFERS, 1usize, "procurement_rfq_offers"),
            (RD_RFQ_ACTIVE_PRODUCTS, 1usize, "commerce_products"),
            (RD_RFQ_ACTIVE_WAREHOUSES, 3usize, "commerce_warehouses"),
            (RD_RFQ_ACTIVE_SUPPLIERS, 1usize, "finance_parties"),
            (RD_RFQ_CURRENCY, 1usize, "commerce_settings"),
            (RD_RFQ_WAREHOUSE, 4usize, "commerce_warehouses"),
            (RD_RFQ_PRODUCT, 2usize, "commerce_products"),
            (RD_RFQ_SUPPLIER, 3usize, "finance_parties"),
            (
                RD_SUPPLIER_BILL_DETAIL_RECEIPTS,
                1usize,
                "procurement_bill_match_receipts",
            ),
            (RD_PROGRESS_ORDERS, 3usize, "commerce_orders"),
            (RD_PROGRESS_QUANTITIES, 3usize, "commerce_order_lines"),
            (RD_PROGRESS_RECEIPTS, 3usize, "commerce_fulfillments"),
        ] {
            let read = read_statement(kind).expect("read kind");
            let upper = read.sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            // Keyword tokens, not bare substrings: an `updated_at` column is a
            // read projection, not an UPDATE statement.
            let tokens: Vec<&str> = upper
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|token| !token.is_empty())
                .collect();
            for write in ["INSERT", "UPDATE", "DELETE"] {
                assert!(!tokens.contains(&write), "read kind {kind} carries write keyword {write}");
            }
            assert_eq!(read.bind_count, binds);
            assert_eq!(read.sql.matches('?').count(), binds);
            assert!(read.sql.contains(table));
            assert!(is_read(kind));
        }
    }

    #[test]
    fn progress_bills_paid_count_requires_linked_paid_invoice() {
        let sql = read_statement(RD_PROGRESS_BILLS).expect("read kind").sql;
        assert!(sql.contains("COUNT(*) FILTER (WHERE i.status='paid') paid_count"));
        assert!(!sql.contains("OR COALESCE(i.outstanding_minor,0)=0"));
        assert!(sql.contains("ON i.id=m.invoice_id AND i.company_id=m.company_id"));
        assert!(sql.contains("COUNT(m.invoice_id) invoice_count"));
    }

    #[test]
    fn progress_payments_requires_same_company_invoice() {
        let sql = read_statement(RD_PROGRESS_PAYMENTS).expect("read kind").sql;
        assert!(sql.contains("ON i.id=m.invoice_id AND i.company_id=m.company_id"));
        assert!(sql.contains("COUNT(*) instruction_count"));
        assert!(sql.contains("COUNT(*) FILTER (WHERE s.status='confirmed') confirmed_count"));
        assert!(sql.contains("WHERE m.company_id=?"));
    }

    #[test]
    fn operational_attachment_bill_match_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_OPERATIONAL_ATTACHMENT_BILL_MATCH).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT company_id,branch_id,department_id,version FROM procurement_bill_matches WHERE id=? AND company_id=?"
        );
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), 2);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_OPERATIONAL_ATTACHMENT_BILL_MATCH));
    }

    #[test]
    fn document_posting_matched_bill_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_DOCUMENT_POSTING_MATCHED_BILL).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT * FROM procurement_bill_matches WHERE invoice_id=? AND company_id=? AND status='invoiced'"
        );
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), 2);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_DOCUMENT_POSTING_MATCHED_BILL));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn active_quotation_count_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_ACTIVE_QUOTATION_COUNT).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT count(*) n FROM procurement_rfqs WHERE request_id=? AND status<>'cancelled'"
        );
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('?').count(), 1);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_ACTIVE_QUOTATION_COUNT));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn request_allocations_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_REQUEST_ALLOCATIONS).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT l.request_item_ordinal ordinal,COALESCE(sum(l.request_quantity_milli),0) allocated_milli FROM procurement_rfq_lines l JOIN procurement_rfqs r ON r.id=l.rfq_id WHERE r.request_id=? AND r.status<>'cancelled' GROUP BY l.request_item_ordinal"
        );
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('?').count(), 1);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_REQUEST_ALLOCATIONS));
        assert!(!is_read("procurement_stmt_1"));
        let scoped = read_statement(RD_REQUEST_ALLOCATIONS_SCOPED).expect("read kind");
        assert_eq!(
            scoped.sql,
            "SELECT l.request_item_ordinal ordinal,COALESCE(sum(l.request_quantity_milli),0) allocated_milli FROM procurement_rfq_lines l JOIN procurement_rfqs r ON r.id=l.rfq_id WHERE r.company_id=? AND r.request_id=? AND l.request_item_ordinal IS NOT NULL AND r.status<>'cancelled' GROUP BY l.request_item_ordinal"
        );
        assert_eq!(scoped.bind_count, 2);
        assert_eq!(scoped.sql.matches('?').count(), 2);
        assert_eq!(scoped.scope, "holding");
        assert!(is_read(RD_REQUEST_ALLOCATIONS_SCOPED));
    }

    #[test]
    fn request_order_link_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_REQUEST_ORDER_LINK).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT request_id FROM procurement_request_orders WHERE request_id=? AND order_id=?"
        );
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), 2);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_REQUEST_ORDER_LINK));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn bill_match_receipts_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_BILL_MATCH_RECEIPTS).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT * FROM procurement_bill_match_receipts WHERE match_id=? ORDER BY id"
        );
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('?').count(), 1);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_BILL_MATCH_RECEIPTS));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn bill_match_receipt_history_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_BILL_MATCH_RECEIPT_HISTORY).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT br.match_id id FROM procurement_bill_match_receipts br WHERE br.fulfillment_id=? LIMIT 1"
        );
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('?').count(), 1);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_BILL_MATCH_RECEIPT_HISTORY));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn invoice_policy_matching_required_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_INVOICE_POLICY_MATCHING_REQUIRED).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT 1 FROM procurement_invoice_policies WHERE company_id=? AND matching_mode='required'"
        );
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('?').count(), 1);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_INVOICE_POLICY_MATCHING_REQUIRED));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn record_bill_match_exists_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_RECORD_BILL_MATCH_EXISTS).expect("read kind");
        assert_eq!(read.sql, "SELECT 1 FROM procurement_bill_matches WHERE id=?");
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('?').count(), 1);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_RECORD_BILL_MATCH_EXISTS));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn record_rfq_exists_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_RECORD_RFQ_EXISTS).expect("read kind");
        assert_eq!(read.sql, "SELECT 1 FROM procurement_rfqs WHERE id=?");
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('?').count(), 1);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_RECORD_RFQ_EXISTS));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn bill_match_events_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_BILL_MATCH_EVENTS).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT * FROM procurement_bill_match_events WHERE match_id=? ORDER BY version DESC"
        );
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('?').count(), 1);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_BILL_MATCH_EVENTS));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn supplier_bill_policy_plans_match_pg_literals_modulo_placeholder() {
        use crate::domain::supplier_bill_policy_read::{
            PolicyEventRow, PolicyHeadRow, project_policy,
        };
        use erpx_platform_shared_server::public::CompanyId;

        let pg_head = "SELECT p.matching_mode,p.version,p.updated_by,p.updated_at,COALESCE(person.legal_name,p.updated_by) updated_by_name FROM procurement_invoice_policies p LEFT JOIN hr_people person ON person.company_id=p.company_id AND person.user_id=p.updated_by AND person.merged_into_id IS NULL WHERE p.company_id=$1";
        let pg_events = "SELECT e.id,e.company_id,e.version,e.previous_mode,e.matching_mode,e.actor_id,e.reason,e.created_at,COALESCE(person.legal_name,e.actor_id) actor_name FROM procurement_invoice_policy_events e LEFT JOIN hr_people person ON person.company_id=e.company_id AND person.user_id=e.actor_id AND person.merged_into_id IS NULL WHERE e.company_id=$1 ORDER BY e.version DESC";
        for (kind, pg) in [
            (RD_SUPPLIER_BILL_POLICY_HEAD, pg_head),
            (RD_SUPPLIER_BILL_POLICY_EVENTS, pg_events),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.sql, pg.replace("$1", "?"), "kind {kind}");
            assert_eq!(read.bind_count, 1, "kind {kind}");
            assert_eq!(read.sql.matches('?').count(), 1, "kind {kind}");
            assert_eq!(read.scope, "holding", "kind {kind}");
            assert!(is_read(kind), "kind {kind}");
        }
        assert!(!is_read("procurement_stmt_1"));

        let company = CompanyId::new("company").unwrap();
        let absent = project_policy(None, Vec::new(), false, &company, None).unwrap();
        assert_eq!(absent.matching_mode, "optional");
        assert_eq!(absent.version, 0);
        assert!(absent.updated_by_name.is_none());
        assert!(absent.updated_at.is_none());
        assert!(absent.events.is_empty());

        let head = PolicyHeadRow {
            matching_mode: "required".into(),
            version: 2,
            updated_by: "approver".into(),
            updated_at: 50,
            updated_by_name: None,
        };
        let event = PolicyEventRow {
            id: "policy-event-2".into(),
            company_id: "company".into(),
            version: 2,
            previous_mode: "optional".into(),
            matching_mode: "required".into(),
            actor_id: "approver".into(),
            reason: "Require supplier matches".into(),
            created_at: 50,
            actor_name: Some("Approver Name".into()),
        };
        let gated = project_policy(
            Some(head.clone()),
            vec![event.clone()],
            false,
            &company,
            None,
        )
        .unwrap();
        assert!(!gated.can_manage);
        assert!(gated.events.is_empty());
        assert_eq!(gated.updated_by_name.as_deref(), Some("approver"));

        let revealed =
            project_policy(Some(head), vec![event.clone()], true, &company, None).unwrap();
        assert!(revealed.can_manage);
        assert_eq!(revealed.events.len(), 1);
        assert_eq!(revealed.events[0].company_id, "company");
        assert_eq!(revealed.events[0].actor_name.as_deref(), Some("Approver Name"));

        let foreign = PolicyEventRow {
            company_id: "foreign".into(),
            ..event
        };
        let refused = project_policy(
            None,
            vec![foreign],
            true,
            &company,
            None,
        )
        .unwrap_err();
        assert_eq!(refused.code, "SUPPLIER_BILL_POLICY_INVALID");
    }

    #[test]
    fn bill_match_lines_for_invoice_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_BILL_MATCH_LINES_FOR_INVOICE).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT l.subtotal_minor,l.tax_minor FROM procurement_bill_match_lines l JOIN procurement_bill_matches m ON m.id=l.match_id WHERE m.invoice_id=? AND m.status='posted' AND l.fulfillment_line_id=?"
        );
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), 2);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_BILL_MATCH_LINES_FOR_INVOICE));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn posted_bill_match_for_invoice_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_POSTED_BILL_MATCH_FOR_INVOICE).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT * FROM procurement_bill_matches WHERE invoice_id=? AND company_id=? AND status='posted'"
        );
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), 2);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_POSTED_BILL_MATCH_FOR_INVOICE));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn employee_request_ordered_quotation_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_EMPLOYEE_REQUEST_ORDERED_QUOTATION).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT id,order_id FROM procurement_rfqs WHERE request_id=? AND order_id=? AND status='ordered'"
        );
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), 2);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_EMPLOYEE_REQUEST_ORDERED_QUOTATION));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn handoff_approved_quotation_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_HANDOFF_APPROVED_QUOTATION).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT id FROM procurement_rfqs WHERE request_id=? AND id=? AND status='approved'"
        );
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), 2);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_HANDOFF_APPROVED_QUOTATION));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn progress_request_rfqs_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_PROGRESS_REQUEST_RFQS).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT id,status,order_id FROM procurement_rfqs WHERE request_id=? AND company_id=? AND status<>'cancelled' ORDER BY updated_at DESC,id DESC"
        );
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), 2);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_PROGRESS_REQUEST_RFQS));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn progress_request_plan_is_branch_and_department_scoped() {
        let read = read_statement(RD_PROGRESS_REQUEST).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT id,kind,state,blocked_reason,approval_json::text approval_json,items_json::text items_json,purchase_order_id FROM employee_requests WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?)"
        );
        assert_eq!(read.bind_count, 6);
        assert_eq!(read.sql.matches('?').count(), 6);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_PROGRESS_REQUEST));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn rfq_by_order_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_RFQ_BY_ORDER).expect("read kind");
        assert_eq!(read.sql, "SELECT id FROM procurement_rfqs WHERE order_id=? AND company_id=?");
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), 2);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_RFQ_BY_ORDER));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn bill_by_invoice_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_BILL_BY_INVOICE).expect("read kind");
        assert_eq!(read.sql, "SELECT * FROM procurement_bill_matches WHERE invoice_id=? AND company_id=?");
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), 2);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_BILL_BY_INVOICE));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn latest_bill_by_fulfillment_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_LATEST_BILL_BY_FULFILLMENT).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT id,status FROM procurement_bill_matches WHERE fulfillment_id=? ORDER BY (status<>'returned') DESC,created_at DESC,id DESC LIMIT 1"
        );
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('?').count(), 1);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_LATEST_BILL_BY_FULFILLMENT));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn promise_history_by_order_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_PROMISE_HISTORY_BY_ORDER).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT * FROM procurement_delivery_promises WHERE order_id=? ORDER BY order_version DESC"
        );
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('?').count(), 1);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_PROMISE_HISTORY_BY_ORDER));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn promise_schedule_by_order_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_PROMISE_SCHEDULE_BY_ORDER).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT l.* FROM procurement_delivery_promise_lines l JOIN procurement_delivery_promises h ON h.id=l.promise_id WHERE h.order_id=? ORDER BY h.order_version DESC,l.promised_date,l.ordinal"
        );
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('?').count(), 1);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_PROMISE_SCHEDULE_BY_ORDER));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn open_promise_lines_by_order_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_OPEN_PROMISE_LINES_BY_ORDER).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT p.* FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id WHERE h.order_id=? ORDER BY p.promised_date,p.ordinal"
        );
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('?').count(), 1);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_OPEN_PROMISE_LINES_BY_ORDER));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn rfq_offer_lines_plan_matches_retired_typescript_literal() {
        let read = read_statement(RD_RFQ_OFFER_LINES).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT l.* FROM procurement_rfq_offer_lines l JOIN procurement_rfq_offers o ON o.id=l.offer_id WHERE o.rfq_id=?"
        );
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('?').count(), 1);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_RFQ_OFFER_LINES));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn rfq_scoped_reads_match_retired_typescript_literals() {
        let detail = read_statement(RD_RFQ_SCOPED_DETAIL).expect("read kind");
        assert_eq!(
            detail.sql,
            "SELECT r.* FROM procurement_rfqs r WHERE r.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?)"
        );
        assert_eq!(detail.bind_count, 6);
        assert_eq!(detail.sql.matches('?').count(), 6);
        assert_eq!(detail.scope, "holding");
        assert!(is_read(RD_RFQ_SCOPED_DETAIL));

        let list = read_statement(RD_RFQ_SCOPED_LIST).expect("read kind");
        assert_eq!(
            list.sql,
            "SELECT r.* FROM procurement_rfqs r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) ORDER BY r.updated_at DESC LIMIT 100"
        );
        assert_eq!(list.bind_count, 5);
        assert_eq!(list.sql.matches('?').count(), 5);
        assert_eq!(list.scope, "holding");
        assert!(is_read(RD_RFQ_SCOPED_LIST));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn attachment_rfq_source_image_matches_retired_typescript_literal() {
        let read = read_statement(RD_ATTACHMENT_RFQ_SOURCE_IMAGE).expect("read kind");
        assert_eq!(
            read.sql,
            concat!(
                "SELECT (jsonb_build_object('record',to_jsonb(r),\n",
                " 'lines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_lines line WHERE line.rfq_id=r.id),\n",
                " 'offers',(SELECT jsonb_agg(to_jsonb(offer) ORDER BY offer.id) FROM procurement_rfq_offers offer WHERE offer.rfq_id=r.id),\n",
                " 'offerLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_offer_lines line JOIN procurement_rfq_offers offer ON offer.id=line.offer_id WHERE offer.rfq_id=r.id),\n",
                " 'events',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM procurement_rfq_events event WHERE event.rfq_id=r.id),\n",
                " 'handoffs',(SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.request_id,binding.order_id) FROM procurement_request_orders binding WHERE binding.rfq_id=r.id)))::text image,r.warehouse_id,ARRAY(SELECT product_id FROM procurement_rfq_lines WHERE rfq_id=r.id AND product_id IS NOT NULL) product_ids,ARRAY(SELECT supplier_id FROM procurement_rfq_offers WHERE rfq_id=r.id) supplier_ids,r.order_id,NULL::text invoice_id,ARRAY[]::text[] receipt_ids FROM procurement_rfqs r WHERE r.id=? AND r.company_id=?",
            )
        );
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), 2);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_ATTACHMENT_RFQ_SOURCE_IMAGE));
        assert!(!is_read("procurement_stmt_1"));
    }

    #[test]
    fn r46_owner_read_plans_match_retired_typescript_literals() {
        for (kind, sql) in [
            (
                RD_ATTACHMENT_BILL_SOURCE_IMAGE,
                concat!(
                    "SELECT jsonb_build_object('match',to_jsonb(r),",
                    "'lines',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM procurement_bill_match_lines l WHERE l.match_id=r.id),",
                    "'receipts',(SELECT jsonb_agg(to_jsonb(receipt) ORDER BY receipt.id) FROM procurement_bill_match_receipts receipt WHERE receipt.match_id=r.id),",
                    "'events',(SELECT jsonb_agg(to_jsonb(e) ORDER BY e.id) FROM procurement_bill_match_events e WHERE e.match_id=r.id))::text image,",
                    "NULL::text warehouse_id,ARRAY[]::text[] product_ids,ARRAY[r.supplier_id] supplier_ids,r.order_id,r.invoice_id,",
                    "ARRAY(SELECT fulfillment_id FROM procurement_bill_match_receipts WHERE match_id=r.id UNION SELECT r.fulfillment_id) receipt_ids",
                    " FROM procurement_bill_matches r WHERE r.id=? AND r.company_id=?",
                ),
            ),
            (
                RD_RFQ_DETAIL_LINES,
                "SELECT * FROM procurement_rfq_lines WHERE rfq_id=? ORDER BY ordinal",
            ),
            (
                RD_RFQ_DETAIL_EVENTS,
                "SELECT * FROM procurement_rfq_events WHERE rfq_id=? ORDER BY version DESC",
            ),
            (
                RD_ATTACHMENT_POLICY_RFQ_DESCRIPTOR,
                "SELECT company_id,branch_id AS branch_id,department_id AS department_id,version AS version FROM procurement_rfqs WHERE id=? AND company_id=?",
            ),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.sql, sql, "kind {kind}");
            assert_eq!(read.bind_count, sql.matches('?').count());
            assert_eq!(read.scope, "holding");
            assert!(is_read(kind));
        }
    }

    #[test]
    fn fixed_read_family_matches_retired_typescript_literals() {
        for (kind, binds, sql) in [
            (RD_RFQ_OFFERS, 1usize, r#"SELECT o.*,p.name supplier_name FROM procurement_rfq_offers o JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=o.supplier_id WHERE o.rfq_id=? ORDER BY o.rfq_version DESC"#),
            (RD_RFQ_ACTIVE_PRODUCTS, 1usize, r#"SELECT id,sku,name,unit FROM (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) commerce_products WHERE company_id=? AND status='active' ORDER BY sku"#),
            (RD_RFQ_ACTIVE_WAREHOUSES, 3usize, r#"SELECT id,name,branch_id FROM (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) commerce_warehouses WHERE company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?) ORDER BY name"#),
            (RD_RFQ_ACTIVE_SUPPLIERS, 1usize, r#"SELECT id,name FROM (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) finance_parties WHERE company_id=? AND kind='supplier' AND status='active' ORDER BY name"#),
            (RD_RFQ_CURRENCY, 1usize, r#"SELECT currency FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) commerce_settings WHERE company_id=?"#),
            (RD_RFQ_WAREHOUSE, 4usize, r#"SELECT * FROM (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) commerce_warehouses WHERE id=? AND company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?)"#),
            (RD_RFQ_PRODUCT, 2usize, r#"SELECT * FROM (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) commerce_products WHERE id=? AND company_id=? AND status='active'"#),
            (RD_RFQ_SUPPLIER, 3usize, r#"SELECT * FROM (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) finance_parties WHERE id=? AND company_id=? AND kind='supplier' AND status='active' AND currency=?"#),
            (RD_SUPPLIER_BILL_DETAIL_RECEIPTS, 1usize, r#"SELECT br.*,f.number receipt_number,f.fulfillment_date,f.version current_version,f.invoice_id,o.id order_id,o.number order_number
      FROM procurement_bill_match_receipts br JOIN (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f ON f.id=br.fulfillment_id
      JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=f.order_id
      WHERE br.match_id=? ORDER BY f.fulfillment_date,f.id
    "#),
            (RD_PROGRESS_ORDERS, 3usize, r#"SELECT DISTINCT o.id,o.number,o.state,o.created_at FROM (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o WHERE o.company_id=? AND o.kind='purchase' AND (o.id=? OR EXISTS(SELECT 1 FROM procurement_request_orders l WHERE l.request_id=? AND l.order_id=o.id)) ORDER BY o.created_at DESC,o.id DESC"#),
            (RD_PROGRESS_QUANTITIES, 3usize, r#"SELECT COALESCE(SUM(l.quantity_milli),0) ordered_milli,COALESCE(SUM(l.fulfilled_milli),0) received_milli FROM (SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps" FROM commerce_order_lines) l JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=l.order_id WHERE o.company_id=? AND (o.id=? OR EXISTS(SELECT 1 FROM procurement_request_orders link WHERE link.request_id=? AND link.order_id=o.id))"#),
            (RD_PROGRESS_RECEIPTS, 3usize, r#"SELECT COUNT(*) receipt_count FROM (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=f.order_id WHERE o.company_id=? AND (o.id=? OR EXISTS(SELECT 1 FROM procurement_request_orders link WHERE link.request_id=? AND link.order_id=o.id))"#),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.sql, sql, "kind {kind}");
            assert_eq!(read.bind_count, binds);
            assert_eq!(read.sql.matches('?').count(), binds);
            assert_eq!(read.scope, "holding");
            assert!(is_read(kind));
        }
    }

    #[test]
    fn guard_read_family_matches_retired_typescript_literals() {
        for (kind, binds, sql) in [
            (
                RD_SUPPLIER_BILL_HANDOFF_GUARD,
                4usize,
                "EXISTS(SELECT 1 FROM procurement_bill_matches WHERE id=? AND company_id=? AND fulfillment_id=? AND status='approved' AND version=? AND invoice_id IS NULL)",
            ),
            (
                RD_SUPPLIER_BILL_POST_GUARD,
                3usize,
                "EXISTS(SELECT 1 FROM procurement_bill_matches WHERE id=? AND version=? AND status='invoiced' AND invoice_id=?)",
            ),
            (
                RD_SUPPLIER_BILL_RECEIPT_GUARD,
                2usize,
                r#"EXISTS(SELECT 1 FROM procurement_bill_match_receipts br JOIN (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f ON f.id=br.fulfillment_id WHERE br.id=? AND br.match_id=? AND br.active=TRUE AND f.version=br.captured_version AND f.invoice_id IS NULL)"#,
            ),
            (
                RD_RFQ_VERSION_GUARD,
                8usize,
                "EXISTS(SELECT 1 FROM procurement_rfqs r WHERE r.id=? AND r.version=? AND r.status=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?))",
            ),
            (
                RD_RFQ_CURRENCY_GUARD,
                2usize,
                r#"EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) commerce_settings WHERE company_id=? AND currency=?)"#,
            ),
            (
                RD_RFQ_WAREHOUSE_GUARD,
                3usize,
                r#"EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) commerce_warehouses WHERE id=? AND company_id=? AND status='active' AND version=?)"#,
            ),
            (
                RD_RFQ_PRODUCT_GUARD,
                3usize,
                r#"EXISTS(SELECT 1 FROM (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) commerce_products WHERE id=? AND company_id=? AND version=? AND status='active')"#,
            ),
            (
                RD_RFQ_SUPPLIER_GUARD,
                4usize,
                r#"EXISTS(SELECT 1 FROM (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) finance_parties WHERE id=? AND company_id=? AND version=? AND status='active' AND currency=?)"#,
            ),
            (
                RD_RFQ_HANDOFF_SOURCE_GUARD,
                3usize,
                "EXISTS(SELECT 1 FROM procurement_rfqs r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='purchase' WHERE r.id=? AND o.id=? AND jsonb_build_object('record',to_jsonb(r)-'updated_at','lines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_lines line WHERE line.rfq_id=r.id),'offers',(SELECT jsonb_agg(to_jsonb(offer) ORDER BY offer.id) FROM procurement_rfq_offers offer WHERE offer.rfq_id=r.id),'offerLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_offer_lines line JOIN procurement_rfq_offers offer ON offer.id=line.offer_id WHERE offer.rfq_id=r.id))=?::jsonb)",
            ),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.sql, sql, "kind {kind}");
            assert_eq!(read.bind_count, binds, "kind {kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "kind {kind}");
            assert_eq!(read.scope, "holding");
            assert!(read.sql.starts_with("EXISTS(SELECT "));
            assert!(is_read(kind));
        }
    }

    #[test]
    fn closed_source_and_witness_reads_match_retired_typescript_literals() {
        for (kind, binds, sql) in [
            (
                RD_SOURCE_RFQ,
                1usize,
                r#"SELECT r.id,r.company_id,r.branch_id,r.department_id,(jsonb_build_object('record',to_jsonb(r),
 'lines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_lines line WHERE line.rfq_id=r.id),
 'offers',(SELECT jsonb_agg(to_jsonb(offer) ORDER BY offer.id) FROM procurement_rfq_offers offer WHERE offer.rfq_id=r.id),
 'offerLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_offer_lines line JOIN procurement_rfq_offers offer ON offer.id=line.offer_id WHERE offer.rfq_id=r.id),
 'events',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM procurement_rfq_events event WHERE event.rfq_id=r.id),
 'handoffs',(SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.request_id,binding.order_id) FROM procurement_request_orders binding WHERE binding.rfq_id=r.id)))::text image FROM procurement_rfqs r WHERE r.id=?"#,
            ),
            (
                RD_SOURCE_PURCHASE,
                1usize,
                r#"SELECT r.id,r.company_id,r.branch_id,r.department_id,(jsonb_build_object('record',to_jsonb(r),
 'lines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind='purchase') line WHERE line.order_id=r.id),
 'receipts',(SELECT jsonb_agg(to_jsonb(receipt) ORDER BY receipt.id) FROM (SELECT receipt.* FROM commerce_fulfillments receipt JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase') receipt WHERE receipt.order_id=r.id),
 'promises',(SELECT jsonb_agg(to_jsonb(promise) ORDER BY promise.id) FROM procurement_delivery_promises promise WHERE promise.order_id=r.id),
 'promiseLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_delivery_promise_lines line JOIN procurement_delivery_promises promise ON promise.id=line.promise_id WHERE promise.order_id=r.id),
 'handoffs',(SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.request_id,binding.order_id) FROM procurement_request_orders binding WHERE binding.order_id=r.id)))::text image FROM commerce_orders r WHERE r.id=? AND r.kind='purchase'"#,
            ),
            (
                RD_ATTACHMENT_PURCHASE_RFQ_WITNESS,
                2usize,
                "SELECT (to_jsonb(r)-'version'-'updated_at')::text image FROM procurement_rfqs r WHERE id=? AND company_id=?",
            ),
            (
                RD_ATTACHMENT_PURCHASE_BILL_WITNESS,
                2usize,
                r#"SELECT jsonb_build_object('bill',to_jsonb(r)-'version'-'updated_at','receipts',(SELECT jsonb_agg(jsonb_build_object('binding',to_jsonb(br),'receipt',to_jsonb(f),'order',to_jsonb(o)) ORDER BY br.id) FROM procurement_bill_match_receipts br JOIN commerce_fulfillments f ON f.id=br.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id))::text image FROM procurement_bill_matches r WHERE r.id=? AND r.company_id=? AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency))"#,
            ),
            (
                RD_SUPPLIER_BILL_PURCHASE_IMAGE,
                6usize,
                r#"SELECT jsonb_build_object('bill',to_jsonb(m),'receipts',(SELECT jsonb_agg(jsonb_build_object('binding',to_jsonb(br),'receipt',to_jsonb(f),'order',to_jsonb(o)) ORDER BY br.id) FROM procurement_bill_match_receipts br JOIN commerce_fulfillments f ON f.id=br.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=m.id))::text image FROM procurement_bill_matches m JOIN commerce_fulfillments primary_receipt ON primary_receipt.id=m.fulfillment_id AND primary_receipt.order_id=m.order_id JOIN commerce_orders primary_order ON primary_order.id=m.order_id AND primary_order.company_id=m.company_id AND primary_order.kind='purchase' WHERE m.id=? AND m.company_id=? AND (?::text IS NULL OR m.branch_id=?) AND (?::text IS NULL OR m.department_id=?) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=m.id AND br.fulfillment_id=m.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=m.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>m.company_id OR o.party_id<>m.supplier_id OR o.currency<>m.currency))"#,
            ),
            (
                RD_SOURCE_FENCE_RFQ,
                2usize,
                r#"EXISTS(SELECT 1 FROM procurement_rfqs r WHERE r.id=? AND (jsonb_build_object('record',to_jsonb(r),
 'lines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_lines line WHERE line.rfq_id=r.id),
 'offers',(SELECT jsonb_agg(to_jsonb(offer) ORDER BY offer.id) FROM procurement_rfq_offers offer WHERE offer.rfq_id=r.id),
 'offerLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_offer_lines line JOIN procurement_rfq_offers offer ON offer.id=line.offer_id WHERE offer.rfq_id=r.id),
 'events',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM procurement_rfq_events event WHERE event.rfq_id=r.id),
 'handoffs',(SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.request_id,binding.order_id) FROM procurement_request_orders binding WHERE binding.rfq_id=r.id)))=?::jsonb)"#,
            ),
            (
                RD_SOURCE_FENCE_PURCHASE,
                2usize,
                r#"EXISTS(SELECT 1 FROM commerce_orders r WHERE r.id=? AND (jsonb_build_object('record',to_jsonb(r),
 'lines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind='purchase') line WHERE line.order_id=r.id),
 'receipts',(SELECT jsonb_agg(to_jsonb(receipt) ORDER BY receipt.id) FROM (SELECT receipt.* FROM commerce_fulfillments receipt JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase') receipt WHERE receipt.order_id=r.id),
 'promises',(SELECT jsonb_agg(to_jsonb(promise) ORDER BY promise.id) FROM procurement_delivery_promises promise WHERE promise.order_id=r.id),
 'promiseLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_delivery_promise_lines line JOIN procurement_delivery_promises promise ON promise.id=line.promise_id WHERE promise.order_id=r.id),
 'handoffs',(SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.request_id,binding.order_id) FROM procurement_request_orders binding WHERE binding.order_id=r.id)))=?::jsonb AND r.kind='purchase')"#,
            ),
            (
                RD_ATTACHMENT_PURCHASE_RFQ_OWNER,
                3usize,
                "(SELECT (to_jsonb(r)-'version'-'updated_at')::text image FROM procurement_rfqs r WHERE id=? AND company_id=?)=?",
            ),
            (
                RD_ATTACHMENT_PURCHASE_BILL_OWNER,
                3usize,
                r#"(SELECT jsonb_build_object('bill',to_jsonb(r)-'version'-'updated_at','receipts',(SELECT jsonb_agg(jsonb_build_object('binding',to_jsonb(br),'receipt',to_jsonb(f),'order',to_jsonb(o)) ORDER BY br.id) FROM procurement_bill_match_receipts br JOIN commerce_fulfillments f ON f.id=br.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id))::text image FROM procurement_bill_matches r WHERE r.id=? AND r.company_id=? AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency)))=?"#,
            ),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.sql, sql, "kind {kind}");
            assert_eq!(read.bind_count, binds, "kind {kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "kind {kind}");
            assert_eq!(read.scope, "holding");
            assert!(is_read(kind));
        }
    }
    #[test]
    fn fixed_read_tail_and_guard_kinds_match_retired_typescript_literals() {
        for (kind, binds, sql) in [
            (
                RD_ATTACHMENT_PURCHASE_RFQ_AUTHORITY_GUARD,
                9usize,
                r#"EXISTS(SELECT 1 FROM procurement_rfqs rfq_file_scope WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=rfq_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.purchase')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=rfq_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=rfq_file_scope.department_id)))"#,
            ),
            (
                RD_ATTACHMENT_PURCHASE_BILL_AUTHORITY_GUARD,
                9usize,
                r#"EXISTS(SELECT 1 FROM procurement_bill_matches rfq_file_scope WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=rfq_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=rfq_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=rfq_file_scope.department_id)))"#,
            ),
            (
                RD_OPERATIONAL_ATTACHMENT_BILL_VERSION_GUARD,
                3usize,
                r#"EXISTS(SELECT 1 FROM procurement_bill_matches WHERE id=? AND company_id=? AND version=?)"#,
            ),
            (
                RD_ATTACHMENT_SERVICE_RFQ_VERSION_GUARD,
                3usize,
                r#"EXISTS(SELECT 1 FROM procurement_rfqs WHERE id=? AND company_id=? AND version=?)"#,
            ),
            (
                RD_RFQ_HANDOFF_REQUEST_EVIDENCE_GUARD,
                6usize,
                r#"EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","department_id","kind","category","title","description","location","impact","needed_date","items_json","currency","requester_user_id","created_by","parent_request_id","state","team_id","assignee_user_id","routing_json","approval_json","blocked_reason","resolution","purchase_order_id","handover_json","version","evidence_version","created_at","updated_at","engagement_id" FROM employee_requests) e JOIN procurement_request_orders l ON l.request_id=e.id AND l.order_id=? AND l.rfq_id=? WHERE e.id=? AND e.company_id=? AND e.evidence_version=? AND e.items_json=? AND e.approval_json::jsonb->>'decision'='approved')"#,
            ),
            (
                RD_RFQ_REQUEST_APPROVAL_GUARD,
                4usize,
                r#"EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","department_id","kind","category","title","description","location","impact","needed_date","items_json","currency","requester_user_id","created_by","parent_request_id","state","team_id","assignee_user_id","routing_json","approval_json","blocked_reason","resolution","purchase_order_id","handover_json","version","evidence_version","created_at","updated_at","engagement_id" FROM employee_requests) employee_requests WHERE id=? AND company_id=? AND kind='purchase' AND state='in_progress' AND evidence_version=? AND items_json=? AND approval_json::jsonb->>'decision'='approved')"#,
            ),
            (
                RD_COMMAND_RECEIPT_REPLAY,
                4usize,
                r#"SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"#,
            ),
            (
                RD_RFQ_SOURCE_STATE,
                2usize,
                r#"SELECT state,evidence_version,items_json,approval_json FROM (SELECT "id","company_id","branch_id","department_id","kind","category","title","description","location","impact","needed_date","items_json","currency","requester_user_id","created_by","parent_request_id","state","team_id","assignee_user_id","routing_json","approval_json","blocked_reason","resolution","purchase_order_id","handover_json","version","evidence_version","created_at","updated_at","engagement_id" FROM employee_requests) employee_requests WHERE id=? AND company_id=?"#,
            ),
            (
                RD_RFQ_WORK_ROWS,
                5usize,
                r#"SELECT r.*,o.recorded_by offer_recorder,CASE WHEN r.request_id IS NULL THEN 1 WHEN EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","department_id","kind","category","title","description","location","impact","needed_date","items_json","currency","requester_user_id","created_by","parent_request_id","state","team_id","assignee_user_id","routing_json","approval_json","blocked_reason","resolution","purchase_order_id","handover_json","version","evidence_version","created_at","updated_at","engagement_id" FROM employee_requests) source WHERE source.id=r.request_id AND source.company_id=r.company_id AND source.state='in_progress' AND source.evidence_version=r.request_evidence_version AND source.items_json=r.request_items_json AND source.approval_json::jsonb->>'decision'='approved') THEN 1 ELSE 0 END source_ready,
 (SELECT count(DISTINCT candidate.user_id) FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) candidate WHERE candidate.company_id=r.company_id AND iam_assignment_active(candidate.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(candidate.role,candidate.company_id,'commerce.purchase') AND (candidate.scope_kind='holding' OR (candidate.scope_kind='branch' AND candidate.scope_node_id=r.branch_id) OR (candidate.scope_kind='department' AND candidate.scope_node_id=r.department_id)) AND (r.status<>'review' OR (iam_role_allows(candidate.role,candidate.company_id,'commerce.approve') AND candidate.user_id<>r.created_by AND candidate.user_id<>COALESCE(r.submitted_by,'') AND candidate.user_id<>COALESCE(o.recorded_by,'') AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","user_id","principal_id","person_id","status","login_policy","connection_id","identity_id","version","emergency_until" FROM iam_members) cm JOIN (SELECT "company_id","user_id","principal_id","person_id","status","login_policy","connection_id","identity_id","version","emergency_until" FROM iam_members) owner ON owner.company_id=cm.company_id AND owner.person_id=cm.person_id WHERE cm.company_id=r.company_id AND cm.user_id=candidate.user_id AND owner.user_id IN(r.created_by,r.submitted_by,o.recorded_by))))) eligible_count
 FROM procurement_rfqs r LEFT JOIN procurement_rfq_offers o ON o.id=r.selected_offer_id WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND r.status NOT IN ('ordered','cancelled') ORDER BY r.needed_date"#,
            ),
            (
                RD_PROGRESS_BILLS,
                6usize,
                r#"SELECT COUNT(*) bill_count,
             COUNT(*) FILTER (WHERE m.status='posted') posted_count,
             COUNT(m.invoice_id) invoice_count,
             COUNT(*) FILTER (WHERE i.status='paid') paid_count,
             (SELECT COUNT(DISTINCT br.fulfillment_id)
                FROM procurement_bill_match_receipts br
                JOIN procurement_bill_matches covered ON covered.id=br.match_id
               JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) covered_order ON covered_order.id=covered.order_id
               WHERE covered.company_id=? AND (covered_order.id=? OR EXISTS(SELECT 1 FROM procurement_request_orders link WHERE link.request_id=? AND link.order_id=covered_order.id)) AND covered.status<>'returned' AND br.active=TRUE) matched_receipt_count
           FROM procurement_bill_matches m
           LEFT JOIN (SELECT "id","company_id","party_id","kind","invoice_number","invoice_date","due_date","currency","subtotal_minor","tax_minor","total_minor","outstanding_minor","tax_code","debit_account_id","credit_account_id","source_type","source_id","status","journal_id","version","created_by","approved_by","posted_at","created_at","updated_at","tax_account_id","fx_rate_micros","base_total_minor","base_outstanding_minor","line_mode","line_revision" FROM finance_invoices) i ON i.id=m.invoice_id AND i.company_id=m.company_id
           JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) matched_order ON matched_order.id=m.order_id
           WHERE m.company_id=? AND (matched_order.id=? OR EXISTS(SELECT 1 FROM procurement_request_orders link WHERE link.request_id=? AND link.order_id=matched_order.id)) AND m.status<>'returned'"#,
            ),
            (
                RD_PROGRESS_PAYMENTS,
                3usize,
                r#"SELECT COUNT(*) instruction_count,
             COUNT(*) FILTER (WHERE s.status='confirmed') confirmed_count,
             MIN(s.batch_id) batch_id
           FROM (SELECT "id","batch_id","invoice_id","invoice_version","amount_minor","beneficiary_name","beneficiary_account","status","evidence","resolved_by","bank_reference","payment_id","bank_transaction_id","version","created_at","updated_at" FROM finance_supplier_instructions) s
           JOIN procurement_bill_matches m ON m.invoice_id=s.invoice_id
           JOIN (SELECT "id","company_id","party_id","kind","invoice_number","invoice_date","due_date","currency","subtotal_minor","tax_minor","total_minor","outstanding_minor","tax_code","debit_account_id","credit_account_id","source_type","source_id","status","journal_id","version","created_by","approved_by","posted_at","created_at","updated_at","tax_account_id","fx_rate_micros","base_total_minor","base_outstanding_minor","line_mode","line_revision" FROM finance_invoices) i ON i.id=m.invoice_id AND i.company_id=m.company_id
           JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) paid_order ON paid_order.id=m.order_id
           WHERE m.company_id=? AND (paid_order.id=? OR EXISTS(SELECT 1 FROM procurement_request_orders link WHERE link.request_id=? AND link.order_id=paid_order.id)) AND s.status<>'cancelled'"#,
            ),
            (
                RD_SUPPLIER_BILL_POINT,
                6usize,
                r#"
    SELECT m.*,p.name supplier_name,o.number order_number,f.version fulfillment_version,
      i.status invoice_status,i.created_by invoice_created_by,i.version invoice_version,
      (SELECT count(*) FROM procurement_bill_match_receipts br WHERE br.match_id=m.id) receipt_count
    FROM procurement_bill_matches m
    JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=m.supplier_id
    JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=m.order_id
    JOIN (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f ON f.id=m.fulfillment_id
    LEFT JOIN (SELECT "id","company_id","party_id","kind","invoice_number","invoice_date","due_date","currency","subtotal_minor","tax_minor","total_minor","outstanding_minor","tax_code","debit_account_id","credit_account_id","source_type","source_id","status","journal_id","version","created_by","approved_by","posted_at","created_at","updated_at","tax_account_id","fx_rate_micros","base_total_minor","base_outstanding_minor","line_mode","line_revision" FROM finance_invoices) i ON i.id=m.invoice_id
    WHERE m.id=? AND m.company_id=? AND (?::text IS NULL OR m.branch_id=?) AND (?::text IS NULL OR m.department_id=?)
  "#,
            ),
            (
                RD_SUPPLIER_BILL_WORKSPACE,
                5usize,
                r#"
    SELECT m.*,p.name supplier_name,o.number order_number,
      COALESCE((SELECT json_agg(br.fulfillment_id ORDER BY f.fulfillment_date,f.id)::text
        FROM procurement_bill_match_receipts br JOIN (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f ON f.id=br.fulfillment_id
        WHERE br.match_id=m.id),'[]') receipt_ids_json,
      (SELECT count(*) FROM procurement_bill_match_receipts br WHERE br.match_id=m.id) receipt_count
    FROM procurement_bill_matches m
    JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=m.supplier_id
    JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=m.order_id
    WHERE m.company_id=? AND (?::text IS NULL OR m.branch_id=?) AND (?::text IS NULL OR m.department_id=?) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=m.fulfillment_id AND primary_receipt.order_id=m.order_id AND primary_order.company_id=m.company_id AND primary_order.kind='purchase' AND primary_order.party_id=m.supplier_id AND primary_order.currency=m.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=m.id AND br.fulfillment_id=m.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=m.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>m.company_id OR o.party_id<>m.supplier_id OR o.currency<>m.currency)) ORDER BY m.updated_at DESC
  "#,
            ),
            (
                RD_SUPPLIER_BILL_CAPTURE_OPTIONS,
                5usize,
                r#"
    SELECT f.*,o.number order_number,o.party_id supplier_id,o.currency order_currency,
      o.branch_id,o.department_id,p.name supplier_name,j.status stock_journal_status,
      j.currency journal_currency,j.chart_id journal_chart_id
    FROM (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f
    JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=f.order_id AND o.company_id=? AND o.kind='purchase'
    JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=o.party_id
    JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=f.journal_id AND j.status='posted'
    WHERE f.invoice_id IS NULL
      AND (?::text IS NULL OR o.branch_id=?)
      AND (?::text IS NULL OR o.department_id=?)
      AND NOT EXISTS (
        SELECT 1 FROM procurement_bill_match_receipts br
        WHERE br.fulfillment_id=f.id AND br.active=TRUE
      )
    ORDER BY p.name,o.number,f.fulfillment_date,f.id
  "#,
            ),
            (
                RD_SUPPLIER_BILL_DETAIL_LINES,
                1usize,
                r#"
      SELECT l.*,ol.description,fl.fulfillment_id,f.number receipt_number,f.fulfillment_date,o.number order_number
      FROM procurement_bill_match_lines l
      JOIN (SELECT "id","fulfillment_id","order_line_id","quantity_milli","value_minor","subtotal_minor","tax_minor","stock_currency" FROM commerce_fulfillment_lines) fl ON fl.id=l.fulfillment_line_id
      JOIN (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f ON f.id=fl.fulfillment_id
      JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=f.order_id
      JOIN (SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps" FROM commerce_order_lines) ol ON ol.id=fl.order_line_id
      WHERE l.match_id=? ORDER BY f.fulfillment_date,f.id,ol.ordinal
    "#,
            ),
            (
                RD_SUPPLIER_BILL_EXPENSE_ACCOUNTS,
                2usize,
                r#"SELECT a.id,a.code,a.name FROM (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) a JOIN (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c ON c.id=a.chart_id AND c.company_id=a.company_id WHERE a.company_id=? AND a.chart_id=? AND a.currency=c.base_currency AND a.category='expense' AND a.status='active' ORDER BY a.code"#,
            ),
            (
                RD_SUPPLIER_BILL_WORK_ELIGIBLE,
                5usize,
                r#"SELECT count(DISTINCT c.user_id) n FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) c WHERE c.company_id=? AND iam_assignment_active(c.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(c.role,c.company_id,'finance.write') AND iam_role_allows(c.role,c.company_id,'finance.approve') AND (c.scope_kind='holding' OR (c.scope_kind='branch' AND c.scope_node_id=?) OR (c.scope_kind='department' AND c.scope_node_id=?)) AND c.user_id<>? AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","user_id","principal_id","person_id","status","login_policy","connection_id","identity_id","version","emergency_until" FROM iam_members) cm JOIN (SELECT "company_id","user_id","principal_id","person_id","status","login_policy","connection_id","identity_id","version","emergency_until" FROM iam_members) creator ON creator.company_id=cm.company_id AND creator.person_id=cm.person_id WHERE cm.company_id=c.company_id AND cm.user_id=c.user_id AND creator.user_id=?)"#,
            ),
            (
                RD_PROMISE_ORDER,
                6usize,
                r#"SELECT o.*,p.name supplier_name FROM (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=o.party_id WHERE o.id=? AND o.kind='purchase' AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?)"#,
            ),
            (
                RD_PROMISE_DETAIL_LINES,
                1usize,
                r#"SELECT l.*,p.sku FROM (SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps" FROM commerce_order_lines) l JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=l.product_id WHERE l.order_id=? ORDER BY l.ordinal"#,
            ),
            (
                RD_PROMISE_WORK_ROWS,
                5usize,
                r#"SELECT o.*,COALESCE((SELECT min(p.promised_date) FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id WHERE h.order_id=o.id AND p.remaining_milli>0),o.due_date) followup_date,
 (SELECT COALESCE(SUM(l.quantity_milli-l.fulfilled_milli),0) FROM (SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps" FROM commerce_order_lines) l WHERE l.order_id=o.id) outstanding,
 (SELECT COALESCE(SUM(p.remaining_milli),0) FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id WHERE h.order_id=o.id) promised,
 (SELECT count(DISTINCT a.user_id) FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.company_id=o.company_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.purchase') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=o.department_id))) candidates
 FROM (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o WHERE o.kind='purchase' AND o.state IN ('confirmed','partially_fulfilled') AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) ORDER BY o.due_date,o.id"#,
            ),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.sql, sql, "kind {kind}");
            assert_eq!(read.bind_count, binds, "kind {kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "kind {kind}");
            assert_eq!(read.scope, "holding");
            assert!(is_read(kind));
        }
    }


    #[test]
    fn record_and_purchase_scope_reads_match_retired_typescript_literals() {
        for (kind, binds, sql) in [
            (
                RD_RECORD_RFQ_SCOPED,
                9usize,
                r#"SELECT 1 FROM procurement_rfqs r WHERE r.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND TRUE"#,
            ),
            (
                RD_RECORD_RFQ_DENIED,
                1usize,
                r#"SELECT 1 FROM procurement_rfqs r WHERE r.id=? AND FALSE"#,
            ),
            (
                RD_RECORD_BILL_SCOPED,
                9usize,
                r#"SELECT 1 FROM procurement_bill_matches r WHERE r.id=? AND (r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND TRUE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency))"#,
            ),
            (
                RD_RECORD_BILL_DENIED,
                1usize,
                r#"SELECT 1 FROM procurement_bill_matches r WHERE r.id=? AND (FALSE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency))"#,
            ),
            (
                RD_PURCHASE_SCOPE_COMMERCE_READ,
                6usize,
                r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) procurement_scope"#,
            ),
            (
                RD_PURCHASE_SCOPE_COMMERCE_PURCHASE,
                6usize,
                r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.purchase')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) procurement_scope"#,
            ),
            (
                RD_PURCHASE_SCOPE_COMMERCE_APPROVE,
                6usize,
                r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=procurement_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=procurement_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=procurement_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) procurement_scope"#,
            ),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.sql, sql, "kind {kind}");
            assert_eq!(read.bind_count, binds, "kind {kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "kind {kind}");
            assert_eq!(read.scope, "holding");
            assert!(is_read(kind));
            assert!(!is_read("procurement_stmt_1"));
        }
    }
    #[test]
    fn calendar_and_package_obligation_reads_match_retired_typescript_literals() {
        for (kind, binds, sql) in [
            (
                RD_CALENDAR_SUPPLIER_PROMISES_DISABLED,
                17usize,
                r#"SELECT p.id,h.order_id,o.number,p.promised_date,p.remaining_milli,p.description,o.version,o.branch_id,o.department_id FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=h.order_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND p.remaining_milli>0 AND p.promised_date>=? AND p.promised_date<? AND (?='team' OR h.recorded_by=? OR o.created_by=?) AND (?::text IS NULL OR h.recorded_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=o.company_id)) AND (?='' OR o.number ILIKE '%'||?||'%' OR p.description ILIKE '%'||?||'%') AND TRUE ORDER BY p.id LIMIT ?"#,
            ),
            (
                RD_CALENDAR_SUPPLIER_PROMISES_DENIED,
                17usize,
                r#"SELECT p.id,h.order_id,o.number,p.promised_date,p.remaining_milli,p.description,o.version,o.branch_id,o.department_id FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=h.order_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND p.remaining_milli>0 AND p.promised_date>=? AND p.promised_date<? AND (?='team' OR h.recorded_by=? OR o.created_by=?) AND (?::text IS NULL OR h.recorded_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=o.company_id)) AND (?='' OR o.number ILIKE '%'||?||'%' OR p.description ILIKE '%'||?||'%') AND FALSE ORDER BY p.id LIMIT ?"#,
            ),
            (
                RD_CALENDAR_SUPPLIER_PROMISES_SHADOW,
                25usize,
                r#"SELECT p.id,h.order_id,o.number,p.promised_date,p.remaining_milli,p.description,o.version,o.branch_id,o.department_id FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=h.order_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND p.remaining_milli>0 AND p.promised_date>=? AND p.promised_date<? AND (?='team' OR h.recorded_by=? OR o.created_by=?) AND (?::text IS NULL OR h.recorded_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=o.company_id)) AND (?='' OR o.number ILIKE '%'||?||'%' OR p.description ILIKE '%'||?||'%') AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=o.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=o.branch_id OR g.scope_kind='department' AND g.scope_node_id=o.department_id)) AND TRUE ORDER BY p.id LIMIT ?"#,
            ),
            (
                RD_CALENDAR_SUPPLIER_PROMISES_ENFORCED,
                25usize,
                r#"SELECT p.id,h.order_id,o.number,p.promised_date,p.remaining_milli,p.description,o.version,o.branch_id,o.department_id FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h ON h.id=p.promise_id JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=h.order_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND p.remaining_milli>0 AND p.promised_date>=? AND p.promised_date<? AND (?='team' OR h.recorded_by=? OR o.created_by=?) AND (?::text IS NULL OR h.recorded_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=o.company_id)) AND (?='' OR o.number ILIKE '%'||?||'%' OR p.description ILIKE '%'||?||'%') AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=o.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=o.branch_id OR g.scope_kind='department' AND g.scope_node_id=o.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=o.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=o.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))) ORDER BY p.id LIMIT ?"#,
            ),
            (
                RD_CALENDAR_SUPPLIER_BILLS_DISABLED,
                16usize,
                r#"SELECT r.* FROM procurement_bill_matches r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND (r.status IN ('review','approved') OR (r.status='returned' AND r.id=(SELECT latest.id FROM procurement_bill_matches latest WHERE latest.fulfillment_id=r.fulfillment_id ORDER BY (latest.status<>'returned') DESC,latest.created_at DESC,latest.id DESC LIMIT 1))) AND r.due_date>=? AND r.due_date<? AND (?='team' OR r.created_by=? OR r.reviewed_by=?) AND (?::text IS NULL OR r.created_by IN(SELECT user_id FROM hr_people WHERE id=? AND company_id=r.company_id)) AND (?='' OR r.reference ILIKE '%'||?||'%') AND TRUE ORDER BY r.due_date,r.id LIMIT ?"#,
            ),
            (
                RD_CALENDAR_SUPPLIER_BILLS_DENIED,
                16usize,
                r#"SELECT r.* FROM procurement_bill_matches r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND (r.status IN ('review','approved') OR (r.status='returned' AND r.id=(SELECT latest.id FROM procurement_bill_matches latest WHERE latest.fulfillment_id=r.fulfillment_id ORDER BY (latest.status<>'returned') DESC,latest.created_at DESC,latest.id DESC LIMIT 1))) AND r.due_date>=? AND r.due_date<? AND (?='team' OR r.created_by=? OR r.reviewed_by=?) AND (?::text IS NULL OR r.created_by IN(SELECT user_id FROM hr_people WHERE id=? AND company_id=r.company_id)) AND (?='' OR r.reference ILIKE '%'||?||'%') AND (FALSE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency)) ORDER BY r.due_date,r.id LIMIT ?"#,
            ),
            (
                RD_CALENDAR_SUPPLIER_BILLS_SHADOW,
                24usize,
                r#"SELECT r.* FROM procurement_bill_matches r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND (r.status IN ('review','approved') OR (r.status='returned' AND r.id=(SELECT latest.id FROM procurement_bill_matches latest WHERE latest.fulfillment_id=r.fulfillment_id ORDER BY (latest.status<>'returned') DESC,latest.created_at DESC,latest.id DESC LIMIT 1))) AND r.due_date>=? AND r.due_date<? AND (?='team' OR r.created_by=? OR r.reviewed_by=?) AND (?::text IS NULL OR r.created_by IN(SELECT user_id FROM hr_people WHERE id=? AND company_id=r.company_id)) AND (?='' OR r.reference ILIKE '%'||?||'%') AND (r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND TRUE) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency)) ORDER BY r.due_date,r.id LIMIT ?"#,
            ),
            (
                RD_CALENDAR_SUPPLIER_BILLS_ENFORCED,
                24usize,
                r#"SELECT r.* FROM procurement_bill_matches r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND (r.status IN ('review','approved') OR (r.status='returned' AND r.id=(SELECT latest.id FROM procurement_bill_matches latest WHERE latest.fulfillment_id=r.fulfillment_id ORDER BY (latest.status<>'returned') DESC,latest.created_at DESC,latest.id DESC LIMIT 1))) AND r.due_date>=? AND r.due_date<? AND (?='team' OR r.created_by=? OR r.reviewed_by=?) AND (?::text IS NULL OR r.created_by IN(SELECT user_id FROM hr_people WHERE id=? AND company_id=r.company_id)) AND (?='' OR r.reference ILIKE '%'||?||'%') AND (r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=r.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=r.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))))) AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=r.fulfillment_id AND primary_receipt.order_id=r.order_id AND primary_order.company_id=r.company_id AND primary_order.kind='purchase' AND primary_order.party_id=r.supplier_id AND primary_order.currency=r.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=r.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>r.company_id OR o.party_id<>r.supplier_id OR o.currency<>r.currency)) ORDER BY r.due_date,r.id LIMIT ?"#,
            ),
            (
                RD_CALENDAR_PROCUREMENT_RFQS_DISABLED,
                17usize,
                r#"SELECT r.* FROM procurement_rfqs r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND r.status NOT IN ('ordered','cancelled') AND r.needed_date>=? AND r.needed_date<? AND (?='team' OR r.created_by=? OR r.submitted_by=? OR r.approved_by=?) AND (?::text IS NULL OR r.created_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=r.company_id)) AND (?='' OR r.title ILIKE '%'||?||'%') AND TRUE ORDER BY r.needed_date,r.id LIMIT ?"#,
            ),
            (
                RD_CALENDAR_PROCUREMENT_RFQS_DENIED,
                17usize,
                r#"SELECT r.* FROM procurement_rfqs r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND r.status NOT IN ('ordered','cancelled') AND r.needed_date>=? AND r.needed_date<? AND (?='team' OR r.created_by=? OR r.submitted_by=? OR r.approved_by=?) AND (?::text IS NULL OR r.created_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=r.company_id)) AND (?='' OR r.title ILIKE '%'||?||'%') AND FALSE ORDER BY r.needed_date,r.id LIMIT ?"#,
            ),
            (
                RD_CALENDAR_PROCUREMENT_RFQS_SHADOW,
                25usize,
                r#"SELECT r.* FROM procurement_rfqs r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND r.status NOT IN ('ordered','cancelled') AND r.needed_date>=? AND r.needed_date<? AND (?='team' OR r.created_by=? OR r.submitted_by=? OR r.approved_by=?) AND (?::text IS NULL OR r.created_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=r.company_id)) AND (?='' OR r.title ILIKE '%'||?||'%') AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND TRUE ORDER BY r.needed_date,r.id LIMIT ?"#,
            ),
            (
                RD_CALENDAR_PROCUREMENT_RFQS_ENFORCED,
                25usize,
                r#"SELECT r.* FROM procurement_rfqs r WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND coalesce(r.department_id,r.branch_id,r.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND r.status NOT IN ('ordered','cancelled') AND r.needed_date>=? AND r.needed_date<? AND (?='team' OR r.created_by=? OR r.submitted_by=? OR r.approved_by=?) AND (?::text IS NULL OR r.created_by IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=r.company_id)) AND (?='' OR r.title ILIKE '%'||?||'%') AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=r.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=r.branch_id OR g.scope_kind='department' AND g.scope_node_id=r.department_id)) AND EXISTS(WITH procurement_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM procurement_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=r.company_id AND starts_at<=procurement_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=r.company_id AND retained_at<=procurement_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))) ORDER BY r.needed_date,r.id LIMIT ?"#,
            ),
            (
                RD_SUPPLY_PACKAGE_OBLIGATIONS,
                1usize,
                r#"WITH scope AS(SELECT ?::text company_id),orders AS MATERIALIZED(SELECT o.* FROM (SELECT * FROM commerce_orders WHERE kind='purchase') o,scope WHERE o.company_id=scope.company_id)
 SELECT 'rfq' kind,r.id,(jsonb_build_object('record',to_jsonb(r),
 'lines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_lines line WHERE line.rfq_id=r.id),
 'offers',(SELECT jsonb_agg(to_jsonb(offer) ORDER BY offer.id) FROM procurement_rfq_offers offer WHERE offer.rfq_id=r.id),
 'offerLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_offer_lines line JOIN procurement_rfq_offers offer ON offer.id=line.offer_id WHERE offer.rfq_id=r.id),
 'events',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM procurement_rfq_events event WHERE event.rfq_id=r.id),
 'handoffs',(SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.request_id,binding.order_id) FROM procurement_request_orders binding WHERE binding.rfq_id=r.id)))::text fact,r.status NOT IN ('ordered','cancelled') OR NOT EXISTS
 (SELECT 1 FROM procurement_rfq_events event JOIN command_receipts command ON event.id='rfq-event-'||command.command_id
  WHERE event.rfq_id=r.id AND event.version<=r.version AND command.authority_json::jsonb->>'companyId'=r.company_id
  AND EXISTS(WITH RECURSIVE versions(version) AS(SELECT event.version UNION SELECT binding.next_version FROM versions
   JOIN (SELECT source.company_id,source.target_type,source.target_id,
 source.expected_target_version previous_version,source.expected_target_version+1 next_version,
 command.command_id,to_jsonb(event) event_image,to_jsonb(source) set_image
 FROM attachment_sets source JOIN attachment_events event ON event.company_id=source.company_id AND event.set_id=source.id AND event.action='set.bound'
 JOIN command_receipts command ON command.command_id=source.bound_command_id AND command.record_id=source.target_id AND command.actor_id=event.actor_id
 AND command.authority_json::jsonb->>'companyId'=source.company_id
 WHERE source.state='bound' AND event.details_json::jsonb->>'bindingId'=source.target_id AND
 ((command.operation='attachment.record.bind' AND source.component_kind='record' AND event.details_json::jsonb->>'bindingType'='record_document'
 AND command.result_json::jsonb->>'setId'=source.id AND command.result_json::jsonb->>'version'=(source.expected_target_version+1)::text)
 OR(command.operation='attachment.compatibility.bind' AND event.details_json::jsonb->>'bindingType'='legacy_upload_adapter'
 AND command.result_json::jsonb->>'attachmentSetId'=source.id AND command.result_json::jsonb->>'ownerVersion'=(source.expected_target_version+1)::text))) binding ON binding.previous_version=versions.version AND binding.company_id=r.company_id
   AND binding.target_type='procurement_rfq' AND binding.target_id=r.id WHERE binding.next_version<=r.version)
   SELECT 1 FROM versions WHERE version=r.version)
  AND command.actor_id=event.actor_id AND ((r.status='cancelled' AND command.record_id=r.id AND event.action='cancel' AND command.operation='procurement.rfq.cancel') OR
   (r.status='ordered' AND command.record_id=r.order_id AND event.action='order-created' AND command.operation='commerce.order.create' AND command.result_json::jsonb->>'id'=r.order_id)))
 OR (r.status='ordered' AND NOT EXISTS(SELECT 1 FROM orders original JOIN procurement_rfq_offers offer ON offer.id=r.selected_offer_id AND offer.rfq_id=r.id
  WHERE original.id=r.order_id AND original.warehouse_id=r.warehouse_id AND original.party_id=offer.supplier_id AND original.currency=r.currency
  AND r.approved_by IS NOT NULL AND r.approved_by<>r.created_by AND r.approved_by IS DISTINCT FROM r.submitted_by AND r.approved_by<>offer.recorded_by)) pending
 FROM procurement_rfqs r,scope WHERE r.company_id=scope.company_id
 UNION ALL SELECT 'order',o.id,jsonb_build_array(to_jsonb(o),(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind='purchase') line WHERE line.order_id=o.id))::text,o.state NOT IN ('fulfilled','cancelled')
 OR (o.state='fulfilled' AND (NOT EXISTS(SELECT 1 FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind='purchase') line WHERE line.order_id=o.id) OR EXISTS(SELECT 1 FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind='purchase') line WHERE line.order_id=o.id AND line.fulfilled_milli<>line.quantity_milli)))
 OR (o.state='cancelled' AND NOT EXISTS(SELECT 1 FROM command_receipts command WHERE command.record_id=o.id AND command.operation='commerce.order.cancel' AND command.authority_json::jsonb->>'companyId'=o.company_id AND command.result_json::jsonb->>'state'='cancelled')) FROM orders o
 UNION ALL SELECT 'receipt',receipt.id,jsonb_build_array(to_jsonb(receipt),(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM (SELECT line.* FROM commerce_fulfillment_lines line JOIN commerce_fulfillments receipt ON receipt.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase') line WHERE line.fulfillment_id=receipt.id))::text,receipt.invoice_id IS NULL OR NOT EXISTS(SELECT 1 FROM (SELECT line.* FROM commerce_fulfillment_lines line JOIN commerce_fulfillments receipt ON receipt.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase') line WHERE line.fulfillment_id=receipt.id)
 FROM (SELECT receipt.* FROM commerce_fulfillments receipt JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase') receipt JOIN orders original ON original.id=receipt.order_id
 UNION ALL SELECT 'supplier-return',returned.id,jsonb_build_array(to_jsonb(returned),(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id JOIN commerce_orders parent ON parent.id=returned.order_id AND parent.company_id=returned.company_id WHERE parent.kind='purchase' AND returned.kind='supplier_return') line WHERE line.return_id=returned.id))::text,
 original.id IS NULL OR receipt.id IS NULL OR receipt.order_id IS DISTINCT FROM returned.order_id OR receipt.invoice_id IS DISTINCT FROM returned.invoice_id
 OR NOT EXISTS(SELECT 1 FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id JOIN commerce_orders parent ON parent.id=returned.order_id AND parent.company_id=returned.company_id WHERE parent.kind='purchase' AND returned.kind='supplier_return') line WHERE line.return_id=returned.id)
 OR EXISTS(SELECT 1 FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id JOIN commerce_orders parent ON parent.id=returned.order_id AND parent.company_id=returned.company_id WHERE parent.kind='purchase' AND returned.kind='supplier_return') line LEFT JOIN (SELECT line.* FROM commerce_fulfillment_lines line JOIN commerce_fulfillments receipt ON receipt.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase') actual ON actual.id=line.fulfillment_line_id WHERE line.return_id=returned.id AND (actual.id IS NULL OR actual.fulfillment_id IS DISTINCT FROM returned.fulfillment_id))
 OR NOT EXISTS(SELECT 1 FROM command_receipts requested WHERE requested.record_id=returned.id AND requested.operation='commerce.return.request' AND requested.actor_id=returned.requested_by AND requested.authority_json::jsonb->>'companyId'=returned.company_id AND requested.result_json::jsonb->>'orderId'=returned.order_id)
 OR returned.status NOT IN ('rejected','posted') OR NOT EXISTS(SELECT 1 FROM command_receipts command WHERE command.record_id=returned.id
 AND command.authority_json::jsonb->>'companyId'=returned.company_id AND command.result_json::jsonb->>'orderId'=returned.order_id AND command.result_json::jsonb->>'status'=returned.status
 AND ((returned.status='rejected' AND command.operation='commerce.return.reject' AND command.actor_id=returned.approved_by AND returned.approved_by<>returned.requested_by)
 OR(returned.status='posted' AND command.operation='commerce.return.complete' AND returned.approved_by IS NOT NULL AND returned.approved_by<>returned.requested_by))
   AND EXISTS(WITH RECURSIVE versions(version) AS(SELECT CASE WHEN command.result_json::jsonb->>'version' ~ '^[1-9][0-9]*$' THEN (command.result_json::jsonb->>'version')::bigint END UNION SELECT binding.next_version FROM versions
   JOIN (SELECT source.company_id,source.target_type,source.target_id,
 source.expected_target_version previous_version,source.expected_target_version+1 next_version,
 command.command_id,to_jsonb(event) event_image,to_jsonb(source) set_image
 FROM attachment_sets source JOIN attachment_events event ON event.company_id=source.company_id AND event.set_id=source.id AND event.action='set.bound'
 JOIN command_receipts command ON command.command_id=source.bound_command_id AND command.record_id=source.target_id AND command.actor_id=event.actor_id
 AND command.authority_json::jsonb->>'companyId'=source.company_id
 WHERE source.state='bound' AND event.details_json::jsonb->>'bindingId'=source.target_id AND
 ((command.operation='attachment.record.bind' AND source.component_kind='record' AND event.details_json::jsonb->>'bindingType'='record_document'
 AND command.result_json::jsonb->>'setId'=source.id AND command.result_json::jsonb->>'version'=(source.expected_target_version+1)::text)
 OR(command.operation='attachment.compatibility.bind' AND event.details_json::jsonb->>'bindingType'='legacy_upload_adapter'
 AND command.result_json::jsonb->>'attachmentSetId'=source.id AND command.result_json::jsonb->>'ownerVersion'=(source.expected_target_version+1)::text))) binding ON binding.previous_version=versions.version AND binding.company_id=returned.company_id
   AND binding.target_type='commerce_return' AND binding.target_id=returned.id WHERE binding.next_version<=returned.version)
   SELECT 1 FROM versions WHERE version=returned.version))
 FROM (SELECT returned.* FROM commerce_returns returned JOIN commerce_orders parent ON parent.id=returned.order_id AND parent.company_id=returned.company_id WHERE parent.kind='purchase' AND returned.kind='supplier_return') returned CROSS JOIN scope LEFT JOIN orders original ON original.id=returned.order_id LEFT JOIN (SELECT receipt.* FROM commerce_fulfillments receipt JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase') receipt ON receipt.id=returned.fulfillment_id WHERE returned.company_id=scope.company_id
 UNION ALL SELECT 'promise',promise.id,jsonb_build_array(to_jsonb(promise),(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_delivery_promise_lines line WHERE line.promise_id=promise.id))::text,original.id IS NULL OR original.party_id IS DISTINCT FROM promise.supplier_id OR original.currency IS DISTINCT FROM promise.currency
 OR NOT EXISTS(SELECT 1 FROM command_receipts command WHERE command.record_id=promise.order_id AND command.result_json::jsonb->>'promiseId'=promise.id AND command.operation='procurement.promise.record' AND command.actor_id=promise.recorded_by AND command.authority_json::jsonb->>'companyId'=promise.company_id)
 OR EXISTS(SELECT 1 FROM procurement_open_promise_lines pending WHERE pending.promise_id=promise.id AND pending.remaining_milli>0)
 FROM procurement_delivery_promises promise CROSS JOIN scope LEFT JOIN orders original ON original.id=promise.order_id WHERE promise.company_id=scope.company_id
 UNION ALL SELECT 'supplier-bill',bill.id,jsonb_build_array(to_jsonb(bill),(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_bill_match_lines line WHERE line.match_id=bill.id),(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM procurement_bill_match_events event WHERE event.match_id=bill.id),(SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.fulfillment_id) FROM procurement_bill_match_receipts binding WHERE binding.match_id=bill.id))::text,original.id IS NULL OR original.party_id IS DISTINCT FROM bill.supplier_id OR original.currency IS DISTINCT FROM bill.currency OR bill.status NOT IN ('posted','returned')
 OR NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts binding WHERE binding.match_id=bill.id AND binding.fulfillment_id=bill.fulfillment_id)
 OR EXISTS(SELECT 1 FROM procurement_bill_match_receipts binding LEFT JOIN (SELECT receipt.* FROM commerce_fulfillments receipt JOIN commerce_orders parent ON parent.id=receipt.order_id WHERE parent.kind='purchase') receipt ON receipt.id=binding.fulfillment_id LEFT JOIN orders parent ON parent.id=receipt.order_id
  WHERE binding.match_id=bill.id AND (parent.id IS NULL OR parent.party_id IS DISTINCT FROM bill.supplier_id OR parent.currency IS DISTINCT FROM bill.currency))
 OR NOT EXISTS(SELECT 1 FROM procurement_bill_match_events event JOIN command_receipts command ON event.id='bill-event-'||command.command_id
  WHERE event.match_id=bill.id AND event.version<=bill.version AND command.authority_json::jsonb->>'companyId'=bill.company_id AND command.actor_id=event.actor_id
  AND EXISTS(WITH RECURSIVE versions(version) AS(SELECT event.version UNION SELECT binding.next_version FROM versions
   JOIN (SELECT source.company_id,source.target_type,source.target_id,
 source.expected_target_version previous_version,source.expected_target_version+1 next_version,
 command.command_id,to_jsonb(event) event_image,to_jsonb(source) set_image
 FROM attachment_sets source JOIN attachment_events event ON event.company_id=source.company_id AND event.set_id=source.id AND event.action='set.bound'
 JOIN command_receipts command ON command.command_id=source.bound_command_id AND command.record_id=source.target_id AND command.actor_id=event.actor_id
 AND command.authority_json::jsonb->>'companyId'=source.company_id
 WHERE source.state='bound' AND event.details_json::jsonb->>'bindingId'=source.target_id AND
 ((command.operation='attachment.record.bind' AND source.component_kind='record' AND event.details_json::jsonb->>'bindingType'='record_document'
 AND command.result_json::jsonb->>'setId'=source.id AND command.result_json::jsonb->>'version'=(source.expected_target_version+1)::text)
 OR(command.operation='attachment.compatibility.bind' AND event.details_json::jsonb->>'bindingType'='legacy_upload_adapter'
 AND command.result_json::jsonb->>'attachmentSetId'=source.id AND command.result_json::jsonb->>'ownerVersion'=(source.expected_target_version+1)::text))) binding ON binding.previous_version=versions.version AND binding.company_id=bill.company_id
   AND binding.target_type='supplier_bill_match' AND binding.target_id=bill.id WHERE binding.next_version<=bill.version)
   SELECT 1 FROM versions WHERE version=bill.version)
  AND ((bill.status='returned' AND command.record_id=bill.id AND event.action IN ('return','return-ap-draft') AND command.operation='procurement.bill.return') OR (bill.status='posted' AND command.record_id=bill.invoice_id AND event.action='posted' AND command.operation='finance.invoice.post')))
 OR (bill.status='posted' AND bill.invoice_id IS NULL)
 FROM procurement_bill_matches bill CROSS JOIN scope LEFT JOIN orders original ON original.id=bill.order_id WHERE bill.company_id=scope.company_id
 ORDER BY kind,id"#,
            ),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.sql, sql, "kind {kind}");
            assert_eq!(read.bind_count, binds, "kind {kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "kind {kind}");
            assert_eq!(read.scope, "holding");
            assert!(is_read(kind));
        }
    }
    #[test]
    fn executive_and_attachment_current_reads_match_retired_typescript_literals() {
        for (kind, binds, sql) in [
            (
                RD_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_DEFAULT,
                8usize,
                r#"SELECT 'Supplier invoice match exceptions' label,count(*)::text value FROM procurement_bill_matches latest
      WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=?
        AND (
          (latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
          OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))
        )
      GROUP BY 1 ORDER BY 1"#,
            ),
            (
                RD_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_MONTH,
                8usize,
                r#"SELECT substring(latest.invoice_date,1,7) label,count(*)::text value FROM procurement_bill_matches latest
      WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=?
        AND (
          (latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
          OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))
        )
      GROUP BY 1 ORDER BY 1"#,
            ),
            (
                RD_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_STATUS,
                8usize,
                r#"SELECT CASE WHEN latest.status='returned' THEN 'Returned for correction' WHEN NOT latest.quantity_matches THEN 'Quantity variance' ELSE 'Subtotal variance' END label,count(*)::text value FROM procurement_bill_matches latest
      WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=?
        AND (
          (latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
          OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))
        )
      GROUP BY 1 ORDER BY 1"#,
            ),
            (
                RD_EXEC_METRIC_INVOICE_MATCH_EXCEPTIONS_BRANCH,
                8usize,
                r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=latest.branch_id AND n.company_id=latest.company_id),'Company-wide') label,count(*)::text value FROM procurement_bill_matches latest
      WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=?
        AND (
          (latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
          OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))
        )
      GROUP BY 1 ORDER BY 1"#,
            ),
            (
                RD_EXEC_EVIDENCE_SUPPLIER_BILL_BASE,
                9usize,
                r#"SELECT latest.id,latest.reference,latest.invoice_date,latest.due_date,latest.currency,
      (latest.subtotal_minor::numeric+latest.tax_minor::numeric)::text total_minor,latest.status,latest.version,
      p.name supplier_name,o.number order_number,latest.expected_subtotal_minor::text expected_subtotal_minor,
      latest.subtotal_minor::text subtotal_minor,latest.tax_minor::text tax_minor,latest.quantity_matches
    FROM procurement_bill_matches latest
    JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=latest.supplier_id AND p.company_id=latest.company_id
    JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=latest.order_id AND o.company_id=latest.company_id
    WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=? AND ((latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
      OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id)))
    ORDER BY latest.invoice_date DESC,latest.id DESC LIMIT ?"#,
            ),
            (
                RD_EXEC_EVIDENCE_SUPPLIER_BILL_CURSOR,
                11usize,
                r#"SELECT latest.id,latest.reference,latest.invoice_date,latest.due_date,latest.currency,
      (latest.subtotal_minor::numeric+latest.tax_minor::numeric)::text total_minor,latest.status,latest.version,
      p.name supplier_name,o.number order_number,latest.expected_subtotal_minor::text expected_subtotal_minor,
      latest.subtotal_minor::text subtotal_minor,latest.tax_minor::text tax_minor,latest.quantity_matches
    FROM procurement_bill_matches latest
    JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=latest.supplier_id AND p.company_id=latest.company_id
    JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=latest.order_id AND o.company_id=latest.company_id
    WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=? AND ((latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
      OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))) AND (latest.invoice_date,latest.id)<(?,?)
    ORDER BY latest.invoice_date DESC,latest.id DESC LIMIT ?"#,
            ),
            (
                RD_EXEC_EVIDENCE_SUPPLIER_BILL_QUERY,
                10usize,
                r#"SELECT latest.id,latest.reference,latest.invoice_date,latest.due_date,latest.currency,
      (latest.subtotal_minor::numeric+latest.tax_minor::numeric)::text total_minor,latest.status,latest.version,
      p.name supplier_name,o.number order_number,latest.expected_subtotal_minor::text expected_subtotal_minor,
      latest.subtotal_minor::text subtotal_minor,latest.tax_minor::text tax_minor,latest.quantity_matches
    FROM procurement_bill_matches latest
    JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=latest.supplier_id AND p.company_id=latest.company_id
    JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=latest.order_id AND o.company_id=latest.company_id
    WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=? AND ((latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
      OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))) AND position(lower(?) in lower(latest.reference))>0
    ORDER BY latest.invoice_date DESC,latest.id DESC LIMIT ?"#,
            ),
            (
                RD_EXEC_EVIDENCE_SUPPLIER_BILL_QUERY_CURSOR,
                12usize,
                r#"SELECT latest.id,latest.reference,latest.invoice_date,latest.due_date,latest.currency,
      (latest.subtotal_minor::numeric+latest.tax_minor::numeric)::text total_minor,latest.status,latest.version,
      p.name supplier_name,o.number order_number,latest.expected_subtotal_minor::text expected_subtotal_minor,
      latest.subtotal_minor::text subtotal_minor,latest.tax_minor::text tax_minor,latest.quantity_matches
    FROM procurement_bill_matches latest
    JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=latest.supplier_id AND p.company_id=latest.company_id
    JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=latest.order_id AND o.company_id=latest.company_id
    WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=? AND ((latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
      OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))) AND position(lower(?) in lower(latest.reference))>0 AND (latest.invoice_date,latest.id)<(?,?)
    ORDER BY latest.invoice_date DESC,latest.id DESC LIMIT ?"#,
            ),
            (
                RD_EXEC_EVIDENCE_SUPPLIER_BILL_RECORD,
                10usize,
                r#"SELECT latest.id,latest.reference,latest.invoice_date,latest.due_date,latest.currency,
      (latest.subtotal_minor::numeric+latest.tax_minor::numeric)::text total_minor,latest.status,latest.version,
      p.name supplier_name,o.number order_number,latest.expected_subtotal_minor::text expected_subtotal_minor,
      latest.subtotal_minor::text subtotal_minor,latest.tax_minor::text tax_minor,latest.quantity_matches
    FROM procurement_bill_matches latest
    JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=latest.supplier_id AND p.company_id=latest.company_id
    JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=latest.order_id AND o.company_id=latest.company_id
    WHERE latest.company_id=? AND (?::text IS NULL OR latest.branch_id=?) AND (?::text IS NULL OR latest.department_id=?) AND latest.invoice_date BETWEEN ? AND ? AND latest.currency=? AND ((latest.status='review' AND (NOT latest.quantity_matches OR latest.subtotal_minor<>latest.expected_subtotal_minor))
      OR (latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))) AND latest.id=?
    ORDER BY latest.invoice_date DESC,latest.id DESC LIMIT ?"#,
            ),
            (
                RD_BILL_SCOPE_COMMERCE_READ,
                6usize,
                r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=bill_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=bill_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=bill_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) bill_scope"#,
            ),
            (
                RD_BILL_SCOPE_FINANCE_READ,
                6usize,
                r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=bill_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=bill_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=bill_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) bill_scope"#,
            ),
            (
                RD_BILL_SCOPE_FINANCE_WRITE,
                6usize,
                r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=bill_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=bill_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=bill_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) bill_scope"#,
            ),
            (
                RD_BILL_SCOPE_FINANCE_APPROVE,
                6usize,
                r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=bill_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=bill_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=bill_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) bill_scope"#,
            ),
            (
                RD_ATTACHMENT_CURRENT_BASE,
                19usize,
                r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#,
            ),
            (
                RD_ATTACHMENT_CURRENT_AUTHORITY,
                25usize,
                r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#,
            ),
            (
                RD_ATTACHMENT_CURRENT_HR,
                23usize,
                r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#,
            ),
            (
                RD_ATTACHMENT_CURRENT_AUTHORITY_HR,
                29usize,
                r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#,
            ),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.sql, sql, "kind {kind}");
            assert_eq!(read.bind_count, binds, "kind {kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "kind {kind}");
            assert_eq!(read.scope, "holding");
            assert!(is_read(kind));
        }
    }
}
