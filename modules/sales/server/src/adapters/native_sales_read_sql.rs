//! Owner-owned caller-unit read plans for Sales. Generated from the retired
//! TypeScript SELECT literals with their exact positional payloads; the mounted
//! axum `sales/command-plan` route resolves the kind here and returns the
//! statement for the caller to prepare and execute on its own already-open unit.
//!
//! This family covers the small owner-local active price-list reads on the
//! Sales-owned `sales_price_lists` and `sales_price_list_items` relations.
//! Reads carry no receipt/audit/outbox ledger: the caller runs them on the same
//! unit as the surrounding work, so they observe uncommitted effects. No SQL is
//! ever accepted from the wire and no TypeScript SQL remains for these kinds.
//!
//! Family-10 retirement: the fourteen fragment/superseded kinds whose SQL
//! text is fully inlined in live reads (pricing-by-id, calendar members,
//! followup-orders source, purchase projections, CRM assignment predicates,
//! owner-name projection, clock, evidence/metric prefixes) and which have
//! zero production callers are removed from `READS`, so `command-plan` and
//! `read-execute` fail closed for them. Their `RD_*`/`SQL_*` constants remain
//! `#[cfg(test)]` byte oracles proving the inlined text; the six followup
//! source-scope clause kinds stay registered because collaboration/records
//! callers outside this owner still interpolate their planned clause.
//!
//! Family-12: those six fragments plus `sales_rd_followup_guard` stay
//! classified plan-only (fragments cannot execute standalone; the guard's
//! sole caller is the composition `followup_point_gate`), and the
//! caller-less `sales_rd_pricing_items_by_list` leaves `READS` under the
//! same `#[cfg(test)]` oracle pattern.

/// A planned owner read. `kind` is the allow-listed discriminator, `sql` the
/// exact statement the retired owner literal bound, `bind_count` the positional
/// argument count and `scope` the routing scope.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeSalesReadStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub scope: &'static str,
}

/// Native successor of the TypeScript `CommerceSalesFacts.readSalesPriceLists1`
/// active price-list read. The caller binds
/// `[company_id, customer_id, customer_id, name, id, customer_id, limit]`:
/// the nullable `customer_id` sorts NULLS LAST, so the cursor predicate is
/// the NULLS-LAST-safe arm form (a plain row-value compare yields NULL
/// against null customers). The TS caller pages at 500 until a short page.
pub const RD_PRICE_LIST_ACTIVE: &str = "sales_rd_price_list_active";
const SQL_PRICE_LIST_ACTIVE: &str = "SELECT id,name,customer_id,valid_from,valid_until,max_auto_discount_bps,version FROM sales_price_lists WHERE company_id=? AND status='active' AND (customer_id>? OR (customer_id IS NOT DISTINCT FROM ? AND (name,id)>(?,?)) OR (customer_id IS NULL AND ?::text IS NOT NULL)) ORDER BY customer_id NULLS LAST,name,id LIMIT ?";
const READ_PRICE_LIST_ACTIVE: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_PRICE_LIST_ACTIVE,
    sql: SQL_PRICE_LIST_ACTIVE,
    bind_count: 7,
    scope: "holding",
};

/// Native successor of the TypeScript `CommerceSalesFacts.readSalesPriceListItems1`
/// active price-list item read. The caller binds
/// `[company_id, guard, price_list_id, ordinal, limit]`; both cursor columns
/// are NOT NULL and `UNIQUE(price_list_id,ordinal)` makes the order total,
/// so the null guard (first page) keeps the remaining binds never-null and
/// avoids a numeric ordinal sentinel. The TS caller pages at 500.
pub const RD_PRICE_LIST_ITEMS_ACTIVE: &str = "sales_rd_price_list_items_active";
const SQL_PRICE_LIST_ITEMS_ACTIVE: &str = "SELECT i.* FROM sales_price_list_items i JOIN sales_price_lists l ON l.id=i.price_list_id WHERE l.company_id=? AND l.status='active' AND (?::text IS NULL OR (i.price_list_id,i.ordinal)>(?,?)) ORDER BY i.price_list_id,i.ordinal LIMIT ?";
const READ_PRICE_LIST_ITEMS_ACTIVE: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_PRICE_LIST_ITEMS_ACTIVE,
    sql: SQL_PRICE_LIST_ITEMS_ACTIVE,
    bind_count: 5,
    scope: "holding",
};

/// Native successor of the TypeScript notification-purchases
/// `customerNotificationReconciliationControls` unknown-attempt read. The caller
/// binds `[notification_id, company_id, attempt]`; the SQL is byte-identical to
/// the retired owner literal.
pub const RD_NOTIFICATION_ATTEMPT: &str = "sales_rd_notification_attempt";
const SQL_NOTIFICATION_ATTEMPT: &str = "SELECT attempt.id,attempt.source_hash,attempt.provider_message_id,authority.actor_id FROM sales_notification_execution_attempts attempt JOIN sales_notification_execution_authorizations authority ON authority.command_id=attempt.authorization_command_id AND authority.company_id=attempt.company_id AND authority.notification_id=attempt.notification_id WHERE attempt.notification_id=? AND attempt.company_id=? AND attempt.attempt=? AND attempt.state='unknown'";
const READ_NOTIFICATION_ATTEMPT: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_NOTIFICATION_ATTEMPT,
    sql: SQL_NOTIFICATION_ATTEMPT,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript notification-purchases
/// `customerNotificationReconciliationControls` reconciliation-installed check.
/// The caller binds no values; the SQL is byte-identical to the retired owner
/// literal.
pub const RD_NOTIFICATION_RECONCILIATION_INSTALLED: &str =
    "sales_rd_notification_reconciliation_installed";
const SQL_NOTIFICATION_RECONCILIATION_INSTALLED: &str =
    "SELECT to_regclass('sales_notification_reconciliations') IS NOT NULL installed";
const READ_NOTIFICATION_RECONCILIATION_INSTALLED: NativeSalesReadStatement =
    NativeSalesReadStatement {
        kind: RD_NOTIFICATION_RECONCILIATION_INSTALLED,
        sql: SQL_NOTIFICATION_RECONCILIATION_INSTALLED,
        bind_count: 0,
        scope: "holding",
    };

/// Native successor of the TypeScript followups `recipients` read. The
/// caller binds [company, company, order, company, branch, branch, department,
/// department, cursorName, cursorOwnerId, limit] with `ORDER BY
/// p.legal_name,c.owner_id` (legal_name TEXT NOT NULL, owner_id the unique
/// tiebreak) behind the `(legal_name,owner_id)` cursor predicate for
/// adapter paging at 500 (first page binds '' sentinels); every projection
/// and the recipient eligibility predicate is fixed owner SQL.
pub const RD_FOLLOWUP_RECIPIENTS: &str = "sales_rd_followup_recipients";
const SQL_FOLLOWUP_RECIPIENTS: &str = "SELECT DISTINCT c.owner_id id,p.legal_name name FROM (SELECT DISTINCT user_id owner_id FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) assignments WHERE company_id=?) c JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=c.owner_id AND p.company_id=? JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=? WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=o.company_id AND a.user_id=c.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=o.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) AND (p.legal_name,c.owner_id)>(?,?) ORDER BY p.legal_name,c.owner_id LIMIT ?";
const READ_FOLLOWUP_RECIPIENTS: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_FOLLOWUP_RECIPIENTS,
    sql: SQL_FOLLOWUP_RECIPIENTS,
    bind_count: 11,
    scope: "holding",
};

/// Native successor of the TypeScript pricing price-list point read: [id, company]. The
/// statement is byte-identical to the retired owner literal.
#[cfg(test)]
pub const RD_PRICING_LIST_BY_ID: &str = "sales_rd_pricing_list_by_id";
#[cfg(test)]
const SQL_PRICING_LIST_BY_ID: &str = "SELECT * FROM sales_price_lists WHERE id=? AND company_id=?";

/// Native successor of the TypeScript pricing active price-list read by id: [id, company, company, date, date, party]. The
/// statement is byte-identical to the retired owner literal plus a textual
/// `LIMIT 1` bound (`id` is the primary key, so at most one row can match).
pub const RD_PRICING_LIST_ACTIVE_BY_ID: &str = "sales_rd_pricing_list_active_by_id";
const SQL_PRICING_LIST_ACTIVE_BY_ID: &str = "SELECT * FROM sales_price_lists WHERE id=? AND company_id=? AND status='active' AND currency=(SELECT currency FROM (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) commerce_settings WHERE company_id=?) AND valid_from<=? AND valid_until>=? AND (customer_id IS NULL OR customer_id=?) LIMIT 1";
const READ_PRICING_LIST_ACTIVE_BY_ID: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_PRICING_LIST_ACTIVE_BY_ID,
    sql: SQL_PRICING_LIST_ACTIVE_BY_ID,
    bind_count: 6,
    scope: "holding",
};

/// Native successor of the TypeScript pricing active price-list read by Company: [company, company, date, date, party, party]. The
/// statement is byte-identical to the retired owner literal.
pub const RD_PRICING_LIST_ACTIVE: &str = "sales_rd_pricing_list_active";
const SQL_PRICING_LIST_ACTIVE: &str = "SELECT * FROM sales_price_lists WHERE company_id=? AND status='active' AND currency=(SELECT currency FROM (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) commerce_settings WHERE company_id=?) AND valid_from<=? AND valid_until>=? AND (customer_id=? OR customer_id IS NULL) ORDER BY CASE WHEN customer_id=? THEN 0 ELSE 1 END,valid_from DESC,activated_at DESC LIMIT 1";
const READ_PRICING_LIST_ACTIVE: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_PRICING_LIST_ACTIVE,
    sql: SQL_PRICING_LIST_ACTIVE,
    bind_count: 6,
    scope: "holding",
};

/// Native successor of the TypeScript pricing price-list items read: [price_list_id]. The
/// statement is byte-identical to the retired owner literal. Family-12
/// retirement: zero production callers in TS and Rust (the live successor is
/// `sales_rd_pricing_items_by_list_products`), so the kind leaves `READS`
/// and these constants remain `#[cfg(test)]` byte oracles.
#[cfg(test)]
pub const RD_PRICING_ITEMS_BY_LIST: &str = "sales_rd_pricing_items_by_list";
#[cfg(test)]
const SQL_PRICING_ITEMS_BY_LIST: &str =
    "SELECT * FROM sales_price_list_items WHERE price_list_id=?";

/// Pricing price-list items read filtered to the ordered products:
/// [price_list_id, product_ids_csv]. The CSV bind matches no rows beyond
/// the requested products, and `UNIQUE(price_list_id,product_id)` caps the
/// result at one row per distinct requested product id.
pub const RD_PRICING_ITEMS_BY_LIST_PRODUCTS: &str = "sales_rd_pricing_items_by_list_products";
const SQL_PRICING_ITEMS_BY_LIST_PRODUCTS: &str = "SELECT * FROM sales_price_list_items WHERE price_list_id=? AND product_id=ANY(string_to_array(?::text,',')) ORDER BY ordinal,id";
const READ_PRICING_ITEMS_BY_LIST_PRODUCTS: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_PRICING_ITEMS_BY_LIST_PRODUCTS,
    sql: SQL_PRICING_ITEMS_BY_LIST_PRODUCTS,
    bind_count: 2,
    scope: "holding",
};

/// Native successor of the TypeScript followup purchase source read (followup kind: [id, company, branch, branch, department, department]).
/// Fixed owner projections only; the statement is byte-identical to the retired literal.
pub const RD_FOLLOWUP_SOURCE_FOLLOWUP: &str = "sales_rd_followup_source_followup";
const SQL_FOLLOWUP_SOURCE_FOLLOWUP: &str = "SELECT id,company_id,branch_id,department_id,order_kind,witness::text witness,owner_id,due_date,status,version FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_source WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?)";
const READ_FOLLOWUP_SOURCE_FOLLOWUP: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_FOLLOWUP_SOURCE_FOLLOWUP,
    sql: SQL_FOLLOWUP_SOURCE_FOLLOWUP,
    bind_count: 6,
    scope: "holding",
};

/// Native successor of the TypeScript followup purchase source read (order kind: [id, company, branch, branch, department, department]).
/// Fixed owner projections only; the statement is byte-identical to the retired literal.
pub const RD_FOLLOWUP_SOURCE_ORDER: &str = "sales_rd_followup_source_order";
const SQL_FOLLOWUP_SOURCE_ORDER: &str = "SELECT id,company_id,branch_id,department_id,order_kind,witness::text witness,NULL::text owner_id,NULL::text due_date,NULL::text status,NULL::bigint version FROM (SELECT actual.*,actual.kind order_kind FROM (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual) followup_source WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?)";
const READ_FOLLOWUP_SOURCE_ORDER: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_FOLLOWUP_SOURCE_ORDER,
    sql: SQL_FOLLOWUP_SOURCE_ORDER,
    bind_count: 6,
    scope: "holding",
};

/// Native successor of the TypeScript salesNotificationSource read (non-production notice source: [id]).
/// Fixed owner projections; byte-identical to the retired rendered literal.
pub const RD_NOTIFICATION_SOURCE_DEV: &str = "sales_rd_notification_source_dev";
const SQL_NOTIFICATION_SOURCE_DEV: &str = "SELECT n.*,delivery.department_id,delivery.order_state,delivery.company_id source_company,customer.company_id customer_company,customer.status customer_status,customer.notification_email,customer.notification_consent,settings.adapter current_adapter,TRUE release_ready,\n jsonb_build_array(n.id,n.company_id,n.branch_id,n.order_id,n.fulfillment_id,n.party_id,n.party_version,n.recipient_email,n.subject,n.body_text,n.adapter,n.created_by,n.created_at,delivery.fulfillment_id,delivery.order_id,delivery.company_id,delivery.branch_id,delivery.department_id,delivery.party_id,delivery.order_kind,customer.id,customer.company_id,customer.kind)::text image\n FROM commerce_customer_notifications n LEFT JOIN (SELECT f.id fulfillment_id,f.version fulfillment_version,o.id order_id,o.company_id,o.branch_id,o.department_id,o.kind order_kind,o.state order_state,o.currency,o.party_id FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id AND o.kind='sales') delivery ON delivery.fulfillment_id=n.fulfillment_id AND delivery.order_id=n.order_id AND delivery.company_id=n.company_id AND delivery.party_id=n.party_id\n LEFT JOIN (SELECT id,company_id,kind,version,status,notification_email,notification_consent FROM finance_parties WHERE kind='customer') customer ON customer.id=n.party_id AND customer.company_id=n.company_id\n LEFT JOIN commerce_customer_notification_settings settings ON settings.company_id=n.company_id WHERE n.id=?";
const READ_NOTIFICATION_SOURCE_DEV: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_NOTIFICATION_SOURCE_DEV,
    sql: SQL_NOTIFICATION_SOURCE_DEV,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript salesNotificationSource read (production notice source: [id]).
/// Fixed owner projections; byte-identical to the retired rendered literal.
pub const RD_NOTIFICATION_SOURCE_PROD: &str = "sales_rd_notification_source_prod";
const SQL_NOTIFICATION_SOURCE_PROD: &str = "SELECT n.*,delivery.department_id,delivery.order_state,delivery.company_id source_company,customer.company_id customer_company,customer.status customer_status,customer.notification_email,customer.notification_consent,settings.adapter current_adapter,FALSE release_ready,\n jsonb_build_array(n.id,n.company_id,n.branch_id,n.order_id,n.fulfillment_id,n.party_id,n.party_version,n.recipient_email,n.subject,n.body_text,n.adapter,n.created_by,n.created_at,delivery.fulfillment_id,delivery.order_id,delivery.company_id,delivery.branch_id,delivery.department_id,delivery.party_id,delivery.order_kind,customer.id,customer.company_id,customer.kind)::text image\n FROM commerce_customer_notifications n LEFT JOIN (SELECT f.id fulfillment_id,f.version fulfillment_version,o.id order_id,o.company_id,o.branch_id,o.department_id,o.kind order_kind,o.state order_state,o.currency,o.party_id FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id AND o.kind='sales') delivery ON delivery.fulfillment_id=n.fulfillment_id AND delivery.order_id=n.order_id AND delivery.company_id=n.company_id AND delivery.party_id=n.party_id\n LEFT JOIN (SELECT id,company_id,kind,version,status,notification_email,notification_consent FROM finance_parties WHERE kind='customer') customer ON customer.id=n.party_id AND customer.company_id=n.company_id\n LEFT JOIN commerce_customer_notification_settings settings ON settings.company_id=n.company_id WHERE n.id=?";
const READ_NOTIFICATION_SOURCE_PROD: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_NOTIFICATION_SOURCE_PROD,
    sql: SQL_NOTIFICATION_SOURCE_PROD,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript calendar follow-up JSON id-list membership
/// fragment. The single ? placeholder is bound by the caller's larger statement;
/// the planner carries no values of its own.
#[cfg(test)]
pub const RD_CALENDAR_JSONB_MEMBER: &str = "sales_rd_calendar_jsonb_member";
#[cfg(test)]
const SQL_CALENDAR_JSONB_MEMBER: &str = "IN (SELECT jsonb_array_elements_text(?::jsonb))";

/// Native successor of the TypeScript calendar follow-up HR people owner membership
/// fragment. The single ? placeholder is bound by the caller's larger statement;
/// the planner carries no values of its own.
#[cfg(test)]
pub const RD_CALENDAR_OWNER_MEMBER: &str = "sales_rd_calendar_owner_member";
#[cfg(test)]
const SQL_CALENDAR_OWNER_MEMBER: &str = "IN(SELECT user_id FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE id=? AND company_id=c.company_id)";

/// Native successor of the TypeScript followup purchase orders source.
/// Fixed CRM owner projections; no binds, byte-identical to the retired literal.
#[cfg(test)]
pub const RD_FOLLOWUP_ORDERS: &str = "sales_rd_followup_orders";
#[cfg(test)]
const SQL_FOLLOWUP_ORDERS: &str = "SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')";

/// Native successor of the TypeScript followup purchase projection c_TRUE.
/// Seven ? placeholders are bound by the caller; the planner carries no values.
#[cfg(test)]
pub const RD_PURCHASE_PROJECTION_C_READ: &str = "sales_rd_purchase_projection_c_read";
#[cfg(test)]
const SQL_PURCHASE_PROJECTION_C_READ: &str = "EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND TRUE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END)";

/// Native successor of the TypeScript followup purchase projection c_FALSE.
/// Seven ? placeholders are bound by the caller; the planner carries no values.
#[cfg(test)]
pub const RD_PURCHASE_PROJECTION_C_DENY: &str = "sales_rd_purchase_projection_c_deny";
#[cfg(test)]
const SQL_PURCHASE_PROJECTION_C_DENY: &str = "EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND FALSE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END)";

/// Native successor of the TypeScript followup purchase projection followup_projection_TRUE.
/// Seven ? placeholders are bound by the caller; the planner carries no values.
#[cfg(test)]
pub const RD_PURCHASE_PROJECTION_FP_READ: &str = "sales_rd_purchase_projection_fp_read";
#[cfg(test)]
const SQL_PURCHASE_PROJECTION_FP_READ: &str = "EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=followup_projection.id AND followup_native.company_id=followup_projection.company_id AND TRUE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END)";

/// Native successor of the TypeScript followup purchase projection followup_projection_FALSE.
/// Seven ? placeholders are bound by the caller; the planner carries no values.
#[cfg(test)]
pub const RD_PURCHASE_PROJECTION_FP_DENY: &str = "sales_rd_purchase_projection_fp_deny";
#[cfg(test)]
const SQL_PURCHASE_PROJECTION_FP_DENY: &str = "EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=followup_projection.id AND followup_native.company_id=followup_projection.company_id AND FALSE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END)";

/// Native successor of the TypeScript followup source-read scope clause
/// (`records` surface, commerce.read). The planner carries no values; the caller binds
/// the seven projection placeholders in the composed clause.
pub const RD_FOLLOWUP_SOURCE_SCOPE_RECORDS_READ: &str =
    "sales_rd_followup_source_scope_records_read";
const SQL_FOLLOWUP_SOURCE_SCOPE_RECORDS_READ: &str = "(NOT EXISTS(SELECT 1 FROM customer_followups native WHERE native.id=workspace_records.id) OR EXISTS(SELECT 1 FROM customer_followups followup_projection WHERE followup_projection.id=workspace_records.id AND followup_projection.company_id=workspace_records.company_id AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=followup_projection.id AND followup_native.company_id=followup_projection.company_id AND TRUE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END)))";
const READ_FOLLOWUP_SOURCE_SCOPE_RECORDS_READ: NativeSalesReadStatement =
    NativeSalesReadStatement {
        kind: RD_FOLLOWUP_SOURCE_SCOPE_RECORDS_READ,
        sql: SQL_FOLLOWUP_SOURCE_SCOPE_RECORDS_READ,
        bind_count: 0,
        scope: "holding",
    };

/// Native successor of the TypeScript followup source-read scope clause
/// (`records` surface, without commerce.read). The planner carries no values; the caller binds
/// the seven projection placeholders in the composed clause.
pub const RD_FOLLOWUP_SOURCE_SCOPE_RECORDS_DENY: &str =
    "sales_rd_followup_source_scope_records_deny";
const SQL_FOLLOWUP_SOURCE_SCOPE_RECORDS_DENY: &str = "(NOT EXISTS(SELECT 1 FROM customer_followups native WHERE native.id=workspace_records.id) OR EXISTS(SELECT 1 FROM customer_followups followup_projection WHERE followup_projection.id=workspace_records.id AND followup_projection.company_id=workspace_records.company_id AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=followup_projection.id AND followup_native.company_id=followup_projection.company_id AND FALSE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END)))";
const READ_FOLLOWUP_SOURCE_SCOPE_RECORDS_DENY: NativeSalesReadStatement =
    NativeSalesReadStatement {
        kind: RD_FOLLOWUP_SOURCE_SCOPE_RECORDS_DENY,
        sql: SQL_FOLLOWUP_SOURCE_SCOPE_RECORDS_DENY,
        bind_count: 0,
        scope: "holding",
    };

/// Native successor of the TypeScript followup source-read scope clause
/// (`staff` surface, commerce.read). The planner carries no values; the caller binds
/// the seven projection placeholders in the composed clause.
pub const RD_FOLLOWUP_SOURCE_SCOPE_STAFF_READ: &str = "sales_rd_followup_source_scope_staff_read";
const SQL_FOLLOWUP_SOURCE_SCOPE_STAFF_READ: &str = "(NOT (staff_notifications.record_type='customer_followup' OR EXISTS(SELECT 1 FROM customer_followups native WHERE native.id=staff_notifications.record_id)) OR EXISTS(SELECT 1 FROM customer_followups followup_projection WHERE followup_projection.id=staff_notifications.record_id AND followup_projection.company_id=staff_notifications.company_id AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=followup_projection.id AND followup_native.company_id=followup_projection.company_id AND TRUE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END)))";
const READ_FOLLOWUP_SOURCE_SCOPE_STAFF_READ: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_FOLLOWUP_SOURCE_SCOPE_STAFF_READ,
    sql: SQL_FOLLOWUP_SOURCE_SCOPE_STAFF_READ,
    bind_count: 0,
    scope: "holding",
};

/// Native successor of the TypeScript followup source-read scope clause
/// (`staff` surface, without commerce.read). The planner carries no values; the caller binds
/// the seven projection placeholders in the composed clause.
pub const RD_FOLLOWUP_SOURCE_SCOPE_STAFF_DENY: &str = "sales_rd_followup_source_scope_staff_deny";
const SQL_FOLLOWUP_SOURCE_SCOPE_STAFF_DENY: &str = "(NOT (staff_notifications.record_type='customer_followup' OR EXISTS(SELECT 1 FROM customer_followups native WHERE native.id=staff_notifications.record_id)) OR EXISTS(SELECT 1 FROM customer_followups followup_projection WHERE followup_projection.id=staff_notifications.record_id AND followup_projection.company_id=staff_notifications.company_id AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=followup_projection.id AND followup_native.company_id=followup_projection.company_id AND FALSE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END)))";
const READ_FOLLOWUP_SOURCE_SCOPE_STAFF_DENY: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_FOLLOWUP_SOURCE_SCOPE_STAFF_DENY,
    sql: SQL_FOLLOWUP_SOURCE_SCOPE_STAFF_DENY,
    bind_count: 0,
    scope: "holding",
};

/// Native successor of the TypeScript followup source-read scope clause
/// (`inbox` surface, commerce.read). The planner carries no values; the caller binds
/// the seven projection placeholders in the composed clause.
pub const RD_FOLLOWUP_SOURCE_SCOPE_INBOX_READ: &str = "sales_rd_followup_source_scope_inbox_read";
const SQL_FOLLOWUP_SOURCE_SCOPE_INBOX_READ: &str = "(NOT (e.source_type='customer_followup' OR EXISTS(SELECT 1 FROM customer_followups native WHERE native.id=e.source_id)) OR EXISTS(SELECT 1 FROM customer_followups followup_projection WHERE followup_projection.id=e.source_id AND followup_projection.company_id=e.company_id AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=followup_projection.id AND followup_native.company_id=followup_projection.company_id AND TRUE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END)))";
const READ_FOLLOWUP_SOURCE_SCOPE_INBOX_READ: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_FOLLOWUP_SOURCE_SCOPE_INBOX_READ,
    sql: SQL_FOLLOWUP_SOURCE_SCOPE_INBOX_READ,
    bind_count: 0,
    scope: "holding",
};

/// Native successor of the TypeScript followup source-read scope clause
/// (`inbox` surface, without commerce.read). The planner carries no values; the caller binds
/// the seven projection placeholders in the composed clause.
pub const RD_FOLLOWUP_SOURCE_SCOPE_INBOX_DENY: &str = "sales_rd_followup_source_scope_inbox_deny";
const SQL_FOLLOWUP_SOURCE_SCOPE_INBOX_DENY: &str = "(NOT (e.source_type='customer_followup' OR EXISTS(SELECT 1 FROM customer_followups native WHERE native.id=e.source_id)) OR EXISTS(SELECT 1 FROM customer_followups followup_projection WHERE followup_projection.id=e.source_id AND followup_projection.company_id=e.company_id AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=followup_projection.id AND followup_native.company_id=followup_projection.company_id AND FALSE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END)))";
const READ_FOLLOWUP_SOURCE_SCOPE_INBOX_DENY: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_FOLLOWUP_SOURCE_SCOPE_INBOX_DENY,
    sql: SQL_FOLLOWUP_SOURCE_SCOPE_INBOX_DENY,
    bind_count: 0,
    scope: "holding",
};

/// Native successor of the TypeScript CRM membership predicate (plain).
/// The single ? bind is supplied by the caller; the planner carries no values.
#[cfg(test)]
pub const RD_CRM_ASSIGNMENT_PLAIN: &str = "sales_rd_crm_assignment_plain";
#[cfg(test)]
const SQL_CRM_ASSIGNMENT_PLAIN: &str = "EXISTS(SELECT 1 FROM assignments WHERE id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('crm'::text)))";

/// Native successor of the TypeScript CRM membership predicate (selected).
/// The single ? bind is supplied by the caller; the planner carries no values.
#[cfg(test)]
pub const RD_CRM_ASSIGNMENT_ALIASED: &str = "sales_rd_crm_assignment_aliased";
#[cfg(test)]
const SQL_CRM_ASSIGNMENT_ALIASED: &str = "EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('crm'::text)))";

/// Native successor of the TypeScript sales package-settlement facts read.
/// Fixed owner sources; the single ? is bound by the caller's company id.
/// S4 plan-only exemption (retire.sales.plan-package-settlement):
/// caller-unit locked settlement transaction, unbounded UNION ALL
/// facts; never add to READ_EXECUTE_KINDS (see package-obligations.ts
/// readSalesPackageSettlementFacts).
pub const RD_PACKAGE_SETTLEMENT_SALES: &str = "sales_rd_package_settlement_sales";
const SQL_PACKAGE_SETTLEMENT_SALES: &str = "WITH scope AS(SELECT ?::text company_id),orders AS MATERIALIZED(SELECT native.* FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native,scope WHERE native.company_id=scope.company_id),deliveries AS MATERIALIZED(SELECT native.* FROM (SELECT delivery.*,parent.company_id,parent.branch_id,parent.department_id,parent.party_id,parent.kind order_kind,parent.currency order_currency,parent.warehouse_id FROM commerce_fulfillments delivery JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native,scope WHERE native.company_id=scope.company_id)\n SELECT 'order' kind,o.id,to_jsonb(o) fact,\n NOT COALESCE((o.state='cancelled' AND NOT EXISTS(SELECT 1 FROM deliveries f WHERE f.order_id=o.id) AND EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=o.id AND audit.record_version=o.version AND audit.action=receipt.operation WHERE receipt.operation='commerce.order.cancel' AND receipt.record_id=o.id AND receipt.authority_json::jsonb->>'companyId'=o.company_id AND receipt.result_json::jsonb->>'state'='cancelled' AND receipt.result_json::jsonb->>'version'=o.version::text))\n OR(o.kind='quote' AND o.state='converted' AND EXISTS(SELECT 1 FROM command_receipts receipt JOIN orders child ON child.id=receipt.result_json::jsonb->>'salesId' AND child.kind='sales' AND child.source_id=o.id AND child.party_id=o.party_id AND child.branch_id=o.branch_id AND child.department_id IS NOT DISTINCT FROM o.department_id WHERE receipt.record_id=o.id AND receipt.operation='commerce.order.convert' AND receipt.authority_json::jsonb->>'companyId'=o.company_id AND receipt.result_json::jsonb->>'state'='converted' AND receipt.result_json::jsonb->>'version'=o.version::text))\n OR(o.kind='sales' AND o.state='fulfilled' AND EXISTS(SELECT 1 FROM deliveries f WHERE f.order_id=o.id) AND NOT EXISTS(SELECT 1 FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')) line WHERE line.order_id=o.id AND (line.quantity_milli<>line.fulfilled_milli OR line.quantity_milli<>COALESCE((SELECT sum(delivered.quantity_milli) FROM (SELECT line.*,delivery.order_id,original.product_id FROM commerce_fulfillment_lines line JOIN commerce_fulfillments delivery ON delivery.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id LEFT JOIN commerce_order_lines original ON original.id=line.order_line_id WHERE parent.kind='sales') delivered WHERE delivered.order_line_id=line.id AND delivered.order_id=o.id),0))) AND EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=o.id AND audit.record_version::text=receipt.result_json::jsonb->>'version' AND audit.action=receipt.operation WHERE receipt.record_id=o.id AND receipt.operation='commerce.order.fulfill' AND receipt.authority_json::jsonb->>'companyId'=o.company_id AND (receipt.result_json::jsonb->>'version')::bigint<=o.version AND EXISTS(SELECT 1 FROM deliveries delivered WHERE delivered.id=receipt.result_json::jsonb->>'fulfillmentId' AND delivered.order_id=o.id))),false) pending FROM orders o\n UNION ALL SELECT 'line',line.id,to_jsonb(line),product.id IS NULL OR product.company_id<>o.company_id FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')) line JOIN orders o ON o.id=line.order_id LEFT JOIN (SELECT id,company_id,item_type,tracking_mode,status FROM commerce_products) product ON product.id=line.product_id\n UNION ALL SELECT 'delivery-line',line.id,to_jsonb(line),original.id IS NULL OR original.order_id<>delivery.order_id OR original.product_id IS DISTINCT FROM line.product_id FROM (SELECT line.*,delivery.order_id,original.product_id FROM commerce_fulfillment_lines line JOIN commerce_fulfillments delivery ON delivery.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id LEFT JOIN commerce_order_lines original ON original.id=line.order_line_id WHERE parent.kind='sales') line JOIN deliveries delivery ON delivery.id=line.fulfillment_id LEFT JOIN (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')) original ON original.id=line.order_line_id\n UNION ALL SELECT 'delivery-evidence',concat(evidence.fulfillment_id,':',evidence.attachment_id),to_jsonb(evidence),false FROM commerce_fulfillment_evidence evidence JOIN deliveries delivery ON delivery.id=evidence.fulfillment_id\n UNION ALL SELECT 'return-line',line.id,to_jsonb(line),false FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') line JOIN (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') source ON source.id=line.return_id CROSS JOIN scope WHERE source.company_id=scope.company_id OR source.source_company=scope.company_id\n UNION ALL SELECT 'return-lot',lot.id,to_jsonb(lot),false FROM (SELECT allocation.* FROM commerce_return_lot_allocations allocation JOIN commerce_return_lines line ON line.id=allocation.return_line_id JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') lot JOIN (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') line ON line.id=lot.return_line_id JOIN (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') source ON source.id=line.return_id CROSS JOIN scope WHERE source.company_id=scope.company_id OR source.source_company=scope.company_id\n UNION ALL SELECT 'goods-valuation',valuation.fulfillment_id,to_jsonb(valuation),valuation.company_id<>delivery.company_id FROM (SELECT valuation.*,parent.company_id source_company FROM commerce_goods_valuations valuation JOIN commerce_fulfillments delivery ON delivery.id=valuation.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') valuation JOIN deliveries delivery ON delivery.id=valuation.fulfillment_id\n UNION ALL SELECT 'invoice-carrying',carrying.invoice_id,to_jsonb(carrying),carrying.company_id<>carrying.source_company FROM (SELECT carrying.*,parent.company_id source_company FROM commerce_invoice_goods_carrying carrying JOIN commerce_fulfillments delivery ON delivery.invoice_id=carrying.invoice_id JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') carrying,scope WHERE carrying.company_id=scope.company_id OR carrying.source_company=scope.company_id\n UNION ALL SELECT 'price-item',item.id,to_jsonb(item),false FROM sales_price_list_items item JOIN sales_price_lists list ON list.id=item.price_list_id CROSS JOIN scope WHERE list.company_id=scope.company_id AND TRUE\n UNION ALL SELECT 'contact-note',note.id,to_jsonb(note),NOT EXISTS(SELECT 1 FROM orders original WHERE original.id=note.order_id AND original.company_id=note.company_id AND original.party_id=note.customer_id) FROM customer_contact_notes note,scope WHERE note.company_id=scope.company_id AND TRUE\n UNION ALL SELECT 'contact-note-history',event.id,to_jsonb(event),false FROM customer_contact_note_history event JOIN customer_contact_notes note ON note.id=event.note_id CROSS JOIN scope WHERE note.company_id=scope.company_id AND TRUE\n UNION ALL SELECT 'followup-history',event.id,to_jsonb(event),false FROM customer_followup_events event JOIN customer_followups followup ON followup.id=event.followup_id CROSS JOIN scope WHERE followup.company_id=scope.company_id AND TRUE\n UNION ALL SELECT 'warehouse',o.id,to_jsonb(warehouse),warehouse.id IS NULL OR warehouse.company_id<>o.company_id OR warehouse.branch_id<>o.branch_id FROM orders o LEFT JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id\n UNION ALL SELECT 'delivery',f.id,to_jsonb(f),f.invoice_id IS NULL OR NOT EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.operation='commerce.order.fulfill' AND receipt.record_id=f.order_id AND receipt.authority_json::jsonb->>'companyId'=f.company_id AND receipt.result_json::jsonb->>'fulfillmentId'=f.id) FROM deliveries f\n UNION ALL SELECT 'return',r.id,to_jsonb(r),NOT COALESCE(r.company_id=scope.company_id AND r.source_company=scope.company_id AND r.order_kind='sales' AND r.kind='customer_return' AND EXISTS(SELECT 1 FROM deliveries f WHERE f.id=r.fulfillment_id AND f.order_id=r.order_id AND f.invoice_id=r.invoice_id) AND r.status IN ('posted','rejected') AND EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=r.id AND audit.record_version=r.version AND audit.action=receipt.operation WHERE receipt.record_id=r.id AND receipt.operation=CASE r.status WHEN 'posted' THEN 'commerce.return.complete' ELSE 'commerce.return.reject' END AND receipt.authority_json::jsonb->>'companyId'=r.company_id AND receipt.result_json::jsonb->>'status'=r.status AND receipt.result_json::jsonb->>'version'=r.version::text),false) FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') r,scope WHERE r.company_id=scope.company_id OR r.source_company=scope.company_id\n UNION ALL SELECT 'pricing',list.id,to_jsonb(list),list.status='draft' OR NOT EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=list.id AND audit.record_version=list.version WHERE receipt.record_id=list.id AND receipt.operation=CASE list.status WHEN 'active' THEN 'sales.price-list.activate' WHEN 'cancelled' THEN 'sales.price-list.cancel' END AND receipt.authority_json::jsonb->>'companyId'=list.company_id AND receipt.result_json::jsonb->>'version'=list.version::text AND receipt.result_json::jsonb->>'status'=list.status AND (list.status<>'active' OR receipt.actor_id=list.approved_by AND list.approved_by<>list.prepared_by)) FROM sales_price_lists list,scope WHERE list.company_id=scope.company_id AND TRUE\n UNION ALL SELECT 'followup',followup.id,to_jsonb(followup),followup.status='open' OR NOT EXISTS(SELECT 1 FROM orders o JOIN customer_followup_events event ON event.followup_id=followup.id AND event.version=followup.version AND event.action=CASE followup.status WHEN 'completed' THEN 'complete' WHEN 'cancelled' THEN 'cancel' END JOIN command_receipts receipt ON event.id='followup-event-'||receipt.command_id AND receipt.operation='customer.followup.'||event.action AND receipt.record_id=followup.id AND receipt.actor_id=event.actor_id AND receipt.authority_json::jsonb->>'companyId'=followup.company_id WHERE o.id=followup.order_id AND receipt.result_json::jsonb->>'status'=followup.status AND receipt.result_json::jsonb->>'version'=followup.version::text) FROM customer_followups followup,scope WHERE followup.company_id=scope.company_id AND TRUE\n UNION ALL SELECT 'customer-notice',notice.id,to_jsonb(notice),notice.status NOT IN ('sent','cancelled') OR NOT EXISTS(SELECT 1 FROM deliveries f WHERE f.id=notice.fulfillment_id AND f.order_id=notice.order_id AND f.company_id=notice.company_id AND f.party_id=notice.party_id) OR NOT EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.operation='commerce.customer-notification.queue' AND receipt.record_id=notice.fulfillment_id AND receipt.actor_id=notice.created_by AND receipt.authority_json::jsonb->>'companyId'=notice.company_id AND receipt.result_json::jsonb->>'id'=notice.id) OR (notice.status='sent' AND COALESCE(notice.provider_message_id,'')='') OR EXISTS(SELECT 1 FROM sales_notification_execution_attempts attempt WHERE attempt.notification_id=notice.id AND (attempt.company_id<>notice.company_id OR (attempt.state='sending' OR attempt.state='unknown' AND NOT EXISTS(SELECT 1 FROM sales_notification_reconciliations resolution JOIN command_receipts receipt ON receipt.command_id=resolution.command_id AND receipt.record_id=notice.id AND receipt.operation='commerce.customer-notification.reconcile' AND receipt.actor_id=resolution.actor_id AND receipt.authority_json::jsonb->>'companyId'=notice.company_id JOIN audit_events audit ON audit.command_id=resolution.command_id AND audit.record_id=notice.id AND audit.record_version=resolution.notification_version AND audit.action=receipt.operation JOIN sales_notification_execution_authorizations authority ON authority.command_id=attempt.authorization_command_id WHERE resolution.attempt_id=attempt.id AND resolution.notification_id=notice.id AND resolution.company_id=notice.company_id AND resolution.source_hash=attempt.source_hash AND resolution.provider_message_id=attempt.provider_message_id AND resolution.provider_message_id=notice.provider_message_id AND resolution.actor_id<>authority.actor_id AND resolution.actor_id<>notice.created_by AND resolution.notification_version=notice.version AND resolution.outcome=notice.status AND receipt.result_json::jsonb->>'reconciliationId'=resolution.id AND receipt.result_json::jsonb->>'status'=resolution.outcome AND receipt.result_json::jsonb->>'version'=resolution.notification_version::text AND resolution.provider_observation_json::jsonb->>'id'=resolution.provider_message_id AND resolution.provider_observation_json::jsonb->'to'=jsonb_build_array(notice.recipient_email) AND resolution.provider_observation_json::jsonb->>'subject'=notice.subject AND resolution.provider_observation_json::jsonb->>'text'=notice.body_text AND resolution.provider_observation_json::jsonb->>'last_event'=resolution.provider_event AND resolution.outcome=CASE WHEN resolution.provider_event IN ('sent','delivered','opened','clicked') THEN 'sent' ELSE 'cancelled' END)))) FROM commerce_customer_notifications notice,scope WHERE notice.company_id=scope.company_id AND TRUE\n UNION ALL SELECT 'notice-authorization',authority.command_id,to_jsonb(authority),authority.company_id<>notice.company_id FROM sales_notification_execution_authorizations authority JOIN commerce_customer_notifications notice ON notice.id=authority.notification_id CROSS JOIN scope WHERE (authority.company_id=scope.company_id OR notice.company_id=scope.company_id) AND TRUE\n UNION ALL SELECT 'notice-attempt',attempt.id,to_jsonb(attempt),attempt.company_id<>notice.company_id FROM sales_notification_execution_attempts attempt JOIN commerce_customer_notifications notice ON notice.id=attempt.notification_id CROSS JOIN scope WHERE (attempt.company_id=scope.company_id OR notice.company_id=scope.company_id) AND TRUE\n UNION ALL SELECT 'notice-reconciliation',resolution.id,to_jsonb(resolution),resolution.company_id<>notice.company_id OR NOT EXISTS(SELECT 1 FROM sales_notification_execution_attempts attempt WHERE attempt.id=resolution.attempt_id AND attempt.notification_id=notice.id AND attempt.company_id=notice.company_id AND attempt.state='unknown' AND EXISTS(SELECT 1 FROM sales_notification_reconciliations resolution JOIN command_receipts receipt ON receipt.command_id=resolution.command_id AND receipt.record_id=notice.id AND receipt.operation='commerce.customer-notification.reconcile' AND receipt.actor_id=resolution.actor_id AND receipt.authority_json::jsonb->>'companyId'=notice.company_id JOIN audit_events audit ON audit.command_id=resolution.command_id AND audit.record_id=notice.id AND audit.record_version=resolution.notification_version AND audit.action=receipt.operation JOIN sales_notification_execution_authorizations authority ON authority.command_id=attempt.authorization_command_id WHERE resolution.attempt_id=attempt.id AND resolution.notification_id=notice.id AND resolution.company_id=notice.company_id AND resolution.source_hash=attempt.source_hash AND resolution.provider_message_id=attempt.provider_message_id AND resolution.provider_message_id=notice.provider_message_id AND resolution.actor_id<>authority.actor_id AND resolution.actor_id<>notice.created_by AND resolution.notification_version=notice.version AND resolution.outcome=notice.status AND receipt.result_json::jsonb->>'reconciliationId'=resolution.id AND receipt.result_json::jsonb->>'status'=resolution.outcome AND receipt.result_json::jsonb->>'version'=resolution.notification_version::text AND resolution.provider_observation_json::jsonb->>'id'=resolution.provider_message_id AND resolution.provider_observation_json::jsonb->'to'=jsonb_build_array(notice.recipient_email) AND resolution.provider_observation_json::jsonb->>'subject'=notice.subject AND resolution.provider_observation_json::jsonb->>'text'=notice.body_text AND resolution.provider_observation_json::jsonb->>'last_event'=resolution.provider_event AND resolution.outcome=CASE WHEN resolution.provider_event IN ('sent','delivered','opened','clicked') THEN 'sent' ELSE 'cancelled' END)) FROM sales_notification_reconciliations resolution JOIN commerce_customer_notifications notice ON notice.id=resolution.notification_id CROSS JOIN scope WHERE (resolution.company_id=scope.company_id OR notice.company_id=scope.company_id) AND TRUE\n UNION ALL SELECT 'notice-provider',settings.company_id,to_jsonb(settings),settings.adapter<>'disabled' FROM commerce_customer_notification_settings settings,scope WHERE settings.company_id=scope.company_id AND TRUE ORDER BY kind,id";
const READ_PACKAGE_SETTLEMENT_SALES: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_PACKAGE_SETTLEMENT_SALES,
    sql: SQL_PACKAGE_SETTLEMENT_SALES,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript ecommerce package-settlement facts read.
/// Fixed owner sources; the single ? is bound by the caller's company id.
/// S4 plan-only exemption (retire.sales.plan-package-settlement):
/// caller-unit locked settlement transaction, unbounded UNION ALL
/// facts; never add to READ_EXECUTE_KINDS (see package-obligations.ts
/// readSalesPackageSettlementFacts).
pub const RD_PACKAGE_SETTLEMENT_ECOMMERCE: &str = "sales_rd_package_settlement_ecommerce";
const SQL_PACKAGE_SETTLEMENT_ECOMMERCE: &str = "WITH scope AS(SELECT ?::text company_id),orders AS MATERIALIZED(SELECT native.* FROM (SELECT native.* FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native WHERE native.id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) native,scope WHERE native.company_id=scope.company_id),deliveries AS MATERIALIZED(SELECT native.* FROM (SELECT native.* FROM (SELECT delivery.*,parent.company_id,parent.branch_id,parent.department_id,parent.party_id,parent.kind order_kind,parent.currency order_currency,parent.warehouse_id FROM commerce_fulfillments delivery JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) native,scope WHERE native.company_id=scope.company_id)\n SELECT 'order' kind,o.id,to_jsonb(o) fact,\n NOT COALESCE((o.state='cancelled' AND NOT EXISTS(SELECT 1 FROM deliveries f WHERE f.order_id=o.id) AND EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=o.id AND audit.record_version=o.version AND audit.action=receipt.operation WHERE receipt.operation='commerce.order.cancel' AND receipt.record_id=o.id AND receipt.authority_json::jsonb->>'companyId'=o.company_id AND receipt.result_json::jsonb->>'state'='cancelled' AND receipt.result_json::jsonb->>'version'=o.version::text))\n OR(o.kind='quote' AND o.state='converted' AND EXISTS(SELECT 1 FROM command_receipts receipt JOIN orders child ON child.id=receipt.result_json::jsonb->>'salesId' AND child.kind='sales' AND child.source_id=o.id AND child.party_id=o.party_id AND child.branch_id=o.branch_id AND child.department_id IS NOT DISTINCT FROM o.department_id WHERE receipt.record_id=o.id AND receipt.operation='commerce.order.convert' AND receipt.authority_json::jsonb->>'companyId'=o.company_id AND receipt.result_json::jsonb->>'state'='converted' AND receipt.result_json::jsonb->>'version'=o.version::text))\n OR(o.kind='sales' AND o.state='fulfilled' AND EXISTS(SELECT 1 FROM deliveries f WHERE f.order_id=o.id) AND NOT EXISTS(SELECT 1 FROM (SELECT native.* FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')) native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) line WHERE line.order_id=o.id AND (line.quantity_milli<>line.fulfilled_milli OR line.quantity_milli<>COALESCE((SELECT sum(delivered.quantity_milli) FROM (SELECT native.* FROM (SELECT line.*,delivery.order_id,original.product_id FROM commerce_fulfillment_lines line JOIN commerce_fulfillments delivery ON delivery.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id LEFT JOIN commerce_order_lines original ON original.id=line.order_line_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) delivered WHERE delivered.order_line_id=line.id AND delivered.order_id=o.id),0))) AND EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=o.id AND audit.record_version::text=receipt.result_json::jsonb->>'version' AND audit.action=receipt.operation WHERE receipt.record_id=o.id AND receipt.operation='commerce.order.fulfill' AND receipt.authority_json::jsonb->>'companyId'=o.company_id AND (receipt.result_json::jsonb->>'version')::bigint<=o.version AND EXISTS(SELECT 1 FROM deliveries delivered WHERE delivered.id=receipt.result_json::jsonb->>'fulfillmentId' AND delivered.order_id=o.id))),false) pending FROM orders o\n UNION ALL SELECT 'line',line.id,to_jsonb(line),product.id IS NULL OR product.company_id<>o.company_id FROM (SELECT native.* FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')) native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) line JOIN orders o ON o.id=line.order_id LEFT JOIN (SELECT id,company_id,item_type,tracking_mode,status FROM commerce_products) product ON product.id=line.product_id\n UNION ALL SELECT 'delivery-line',line.id,to_jsonb(line),original.id IS NULL OR original.order_id<>delivery.order_id OR original.product_id IS DISTINCT FROM line.product_id FROM (SELECT native.* FROM (SELECT line.*,delivery.order_id,original.product_id FROM commerce_fulfillment_lines line JOIN commerce_fulfillments delivery ON delivery.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id LEFT JOIN commerce_order_lines original ON original.id=line.order_line_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) line JOIN deliveries delivery ON delivery.id=line.fulfillment_id LEFT JOIN (SELECT native.* FROM (SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')) native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) original ON original.id=line.order_line_id\n UNION ALL SELECT 'delivery-evidence',concat(evidence.fulfillment_id,':',evidence.attachment_id),to_jsonb(evidence),false FROM commerce_fulfillment_evidence evidence JOIN deliveries delivery ON delivery.id=evidence.fulfillment_id\n UNION ALL SELECT 'return-line',line.id,to_jsonb(line),false FROM (SELECT native.* FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.return_id IN (SELECT id FROM (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source)) line JOIN (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source ON source.id=line.return_id CROSS JOIN scope WHERE source.company_id=scope.company_id OR source.source_company=scope.company_id\n UNION ALL SELECT 'return-lot',lot.id,to_jsonb(lot),false FROM (SELECT native.* FROM (SELECT allocation.* FROM commerce_return_lot_allocations allocation JOIN commerce_return_lines line ON line.id=allocation.return_line_id JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.return_line_id IN (SELECT id FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') line WHERE line.return_id IN (SELECT id FROM (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source))) lot JOIN (SELECT native.* FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.return_id IN (SELECT id FROM (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source)) line ON line.id=lot.return_line_id JOIN (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source ON source.id=line.return_id CROSS JOIN scope WHERE source.company_id=scope.company_id OR source.source_company=scope.company_id\n UNION ALL SELECT 'goods-valuation',valuation.fulfillment_id,to_jsonb(valuation),valuation.company_id<>delivery.company_id FROM (SELECT native.* FROM (SELECT valuation.*,parent.company_id source_company FROM commerce_goods_valuations valuation JOIN commerce_fulfillments delivery ON delivery.id=valuation.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.fulfillment_id IN (SELECT id FROM (SELECT native.* FROM (SELECT delivery.*,parent.company_id,parent.branch_id,parent.department_id,parent.party_id,parent.kind order_kind,parent.currency order_currency,parent.warehouse_id FROM commerce_fulfillments delivery JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source)) valuation JOIN deliveries delivery ON delivery.id=valuation.fulfillment_id\n UNION ALL SELECT 'invoice-carrying',carrying.invoice_id,to_jsonb(carrying),carrying.company_id<>carrying.source_company FROM (SELECT native.* FROM (SELECT carrying.*,parent.company_id source_company FROM commerce_invoice_goods_carrying carrying JOIN commerce_fulfillments delivery ON delivery.invoice_id=carrying.invoice_id JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.invoice_id IN (SELECT invoice_id FROM (SELECT native.* FROM (SELECT delivery.*,parent.company_id,parent.branch_id,parent.department_id,parent.party_id,parent.kind order_kind,parent.currency order_currency,parent.warehouse_id FROM commerce_fulfillments delivery JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source)) carrying,scope WHERE carrying.company_id=scope.company_id OR carrying.source_company=scope.company_id\n UNION ALL SELECT 'price-item',item.id,to_jsonb(item),false FROM sales_price_list_items item JOIN sales_price_lists list ON list.id=item.price_list_id CROSS JOIN scope WHERE list.company_id=scope.company_id AND FALSE\n UNION ALL SELECT 'contact-note',note.id,to_jsonb(note),NOT EXISTS(SELECT 1 FROM orders original WHERE original.id=note.order_id AND original.company_id=note.company_id AND original.party_id=note.customer_id) FROM customer_contact_notes note,scope WHERE note.company_id=scope.company_id AND EXISTS(SELECT 1 FROM orders o WHERE o.id=note.order_id)\n UNION ALL SELECT 'contact-note-history',event.id,to_jsonb(event),false FROM customer_contact_note_history event JOIN customer_contact_notes note ON note.id=event.note_id CROSS JOIN scope WHERE note.company_id=scope.company_id AND EXISTS(SELECT 1 FROM orders o WHERE o.id=note.order_id)\n UNION ALL SELECT 'followup-history',event.id,to_jsonb(event),false FROM customer_followup_events event JOIN customer_followups followup ON followup.id=event.followup_id CROSS JOIN scope WHERE followup.company_id=scope.company_id AND EXISTS(SELECT 1 FROM orders o WHERE o.id=followup.order_id)\n UNION ALL SELECT 'warehouse',o.id,to_jsonb(warehouse),warehouse.id IS NULL OR warehouse.company_id<>o.company_id OR warehouse.branch_id<>o.branch_id FROM orders o LEFT JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id\n UNION ALL SELECT 'delivery',f.id,to_jsonb(f),f.invoice_id IS NULL OR NOT EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.operation='commerce.order.fulfill' AND receipt.record_id=f.order_id AND receipt.authority_json::jsonb->>'companyId'=f.company_id AND receipt.result_json::jsonb->>'fulfillmentId'=f.id) FROM deliveries f\n UNION ALL SELECT 'return',r.id,to_jsonb(r),NOT COALESCE(r.company_id=scope.company_id AND r.source_company=scope.company_id AND r.order_kind='sales' AND r.kind='customer_return' AND EXISTS(SELECT 1 FROM deliveries f WHERE f.id=r.fulfillment_id AND f.order_id=r.order_id AND f.invoice_id=r.invoice_id) AND r.status IN ('posted','rejected') AND EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=r.id AND audit.record_version=r.version AND audit.action=receipt.operation WHERE receipt.record_id=r.id AND receipt.operation=CASE r.status WHEN 'posted' THEN 'commerce.return.complete' ELSE 'commerce.return.reject' END AND receipt.authority_json::jsonb->>'companyId'=r.company_id AND receipt.result_json::jsonb->>'status'=r.status AND receipt.result_json::jsonb->>'version'=r.version::text),false) FROM (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) r,scope WHERE r.company_id=scope.company_id OR r.source_company=scope.company_id\n UNION ALL SELECT 'pricing',list.id,to_jsonb(list),list.status='draft' OR NOT EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=list.id AND audit.record_version=list.version WHERE receipt.record_id=list.id AND receipt.operation=CASE list.status WHEN 'active' THEN 'sales.price-list.activate' WHEN 'cancelled' THEN 'sales.price-list.cancel' END AND receipt.authority_json::jsonb->>'companyId'=list.company_id AND receipt.result_json::jsonb->>'version'=list.version::text AND receipt.result_json::jsonb->>'status'=list.status AND (list.status<>'active' OR receipt.actor_id=list.approved_by AND list.approved_by<>list.prepared_by)) FROM sales_price_lists list,scope WHERE list.company_id=scope.company_id AND FALSE\n UNION ALL SELECT 'followup',followup.id,to_jsonb(followup),followup.status='open' OR NOT EXISTS(SELECT 1 FROM orders o JOIN customer_followup_events event ON event.followup_id=followup.id AND event.version=followup.version AND event.action=CASE followup.status WHEN 'completed' THEN 'complete' WHEN 'cancelled' THEN 'cancel' END JOIN command_receipts receipt ON event.id='followup-event-'||receipt.command_id AND receipt.operation='customer.followup.'||event.action AND receipt.record_id=followup.id AND receipt.actor_id=event.actor_id AND receipt.authority_json::jsonb->>'companyId'=followup.company_id WHERE o.id=followup.order_id AND receipt.result_json::jsonb->>'status'=followup.status AND receipt.result_json::jsonb->>'version'=followup.version::text) FROM customer_followups followup,scope WHERE followup.company_id=scope.company_id AND EXISTS(SELECT 1 FROM orders o WHERE o.id=followup.order_id)\n UNION ALL SELECT 'customer-notice',notice.id,to_jsonb(notice),notice.status NOT IN ('sent','cancelled') OR NOT EXISTS(SELECT 1 FROM deliveries f WHERE f.id=notice.fulfillment_id AND f.order_id=notice.order_id AND f.company_id=notice.company_id AND f.party_id=notice.party_id) OR NOT EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.operation='commerce.customer-notification.queue' AND receipt.record_id=notice.fulfillment_id AND receipt.actor_id=notice.created_by AND receipt.authority_json::jsonb->>'companyId'=notice.company_id AND receipt.result_json::jsonb->>'id'=notice.id) OR (notice.status='sent' AND COALESCE(notice.provider_message_id,'')='') OR EXISTS(SELECT 1 FROM sales_notification_execution_attempts attempt WHERE attempt.notification_id=notice.id AND (attempt.company_id<>notice.company_id OR (attempt.state='sending' OR attempt.state='unknown' AND NOT EXISTS(SELECT 1 FROM sales_notification_reconciliations resolution JOIN command_receipts receipt ON receipt.command_id=resolution.command_id AND receipt.record_id=notice.id AND receipt.operation='commerce.customer-notification.reconcile' AND receipt.actor_id=resolution.actor_id AND receipt.authority_json::jsonb->>'companyId'=notice.company_id JOIN audit_events audit ON audit.command_id=resolution.command_id AND audit.record_id=notice.id AND audit.record_version=resolution.notification_version AND audit.action=receipt.operation JOIN sales_notification_execution_authorizations authority ON authority.command_id=attempt.authorization_command_id WHERE resolution.attempt_id=attempt.id AND resolution.notification_id=notice.id AND resolution.company_id=notice.company_id AND resolution.source_hash=attempt.source_hash AND resolution.provider_message_id=attempt.provider_message_id AND resolution.provider_message_id=notice.provider_message_id AND resolution.actor_id<>authority.actor_id AND resolution.actor_id<>notice.created_by AND resolution.notification_version=notice.version AND resolution.outcome=notice.status AND receipt.result_json::jsonb->>'reconciliationId'=resolution.id AND receipt.result_json::jsonb->>'status'=resolution.outcome AND receipt.result_json::jsonb->>'version'=resolution.notification_version::text AND resolution.provider_observation_json::jsonb->>'id'=resolution.provider_message_id AND resolution.provider_observation_json::jsonb->'to'=jsonb_build_array(notice.recipient_email) AND resolution.provider_observation_json::jsonb->>'subject'=notice.subject AND resolution.provider_observation_json::jsonb->>'text'=notice.body_text AND resolution.provider_observation_json::jsonb->>'last_event'=resolution.provider_event AND resolution.outcome=CASE WHEN resolution.provider_event IN ('sent','delivered','opened','clicked') THEN 'sent' ELSE 'cancelled' END)))) FROM commerce_customer_notifications notice,scope WHERE notice.company_id=scope.company_id AND EXISTS(SELECT 1 FROM orders o WHERE o.id=notice.order_id)\n UNION ALL SELECT 'notice-authorization',authority.command_id,to_jsonb(authority),authority.company_id<>notice.company_id FROM sales_notification_execution_authorizations authority JOIN commerce_customer_notifications notice ON notice.id=authority.notification_id CROSS JOIN scope WHERE (authority.company_id=scope.company_id OR notice.company_id=scope.company_id) AND EXISTS(SELECT 1 FROM orders o WHERE o.id=notice.order_id)\n UNION ALL SELECT 'notice-attempt',attempt.id,to_jsonb(attempt),attempt.company_id<>notice.company_id FROM sales_notification_execution_attempts attempt JOIN commerce_customer_notifications notice ON notice.id=attempt.notification_id CROSS JOIN scope WHERE (attempt.company_id=scope.company_id OR notice.company_id=scope.company_id) AND EXISTS(SELECT 1 FROM orders o WHERE o.id=notice.order_id)\n UNION ALL SELECT 'notice-reconciliation',resolution.id,to_jsonb(resolution),resolution.company_id<>notice.company_id OR NOT EXISTS(SELECT 1 FROM sales_notification_execution_attempts attempt WHERE attempt.id=resolution.attempt_id AND attempt.notification_id=notice.id AND attempt.company_id=notice.company_id AND attempt.state='unknown' AND EXISTS(SELECT 1 FROM sales_notification_reconciliations resolution JOIN command_receipts receipt ON receipt.command_id=resolution.command_id AND receipt.record_id=notice.id AND receipt.operation='commerce.customer-notification.reconcile' AND receipt.actor_id=resolution.actor_id AND receipt.authority_json::jsonb->>'companyId'=notice.company_id JOIN audit_events audit ON audit.command_id=resolution.command_id AND audit.record_id=notice.id AND audit.record_version=resolution.notification_version AND audit.action=receipt.operation JOIN sales_notification_execution_authorizations authority ON authority.command_id=attempt.authorization_command_id WHERE resolution.attempt_id=attempt.id AND resolution.notification_id=notice.id AND resolution.company_id=notice.company_id AND resolution.source_hash=attempt.source_hash AND resolution.provider_message_id=attempt.provider_message_id AND resolution.provider_message_id=notice.provider_message_id AND resolution.actor_id<>authority.actor_id AND resolution.actor_id<>notice.created_by AND resolution.notification_version=notice.version AND resolution.outcome=notice.status AND receipt.result_json::jsonb->>'reconciliationId'=resolution.id AND receipt.result_json::jsonb->>'status'=resolution.outcome AND receipt.result_json::jsonb->>'version'=resolution.notification_version::text AND resolution.provider_observation_json::jsonb->>'id'=resolution.provider_message_id AND resolution.provider_observation_json::jsonb->'to'=jsonb_build_array(notice.recipient_email) AND resolution.provider_observation_json::jsonb->>'subject'=notice.subject AND resolution.provider_observation_json::jsonb->>'text'=notice.body_text AND resolution.provider_observation_json::jsonb->>'last_event'=resolution.provider_event AND resolution.outcome=CASE WHEN resolution.provider_event IN ('sent','delivered','opened','clicked') THEN 'sent' ELSE 'cancelled' END)) FROM sales_notification_reconciliations resolution JOIN commerce_customer_notifications notice ON notice.id=resolution.notification_id CROSS JOIN scope WHERE (resolution.company_id=scope.company_id OR notice.company_id=scope.company_id) AND EXISTS(SELECT 1 FROM orders o WHERE o.id=notice.order_id)\n UNION ALL SELECT 'notice-provider',settings.company_id,to_jsonb(settings),settings.adapter<>'disabled' FROM commerce_customer_notification_settings settings,scope WHERE settings.company_id=scope.company_id AND FALSE ORDER BY kind,id";
const READ_PACKAGE_SETTLEMENT_ECOMMERCE: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_PACKAGE_SETTLEMENT_ECOMMERCE,
    sql: SQL_PACKAGE_SETTLEMENT_ECOMMERCE,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript owner-name projection fragment.
/// Fixed HR people source, no binds; byte-identical to the retired literal.
#[cfg(test)]
pub const RD_OWNER_NAME_PROJECTION: &str = "sales_rd_owner_name_projection";
#[cfg(test)]
const SQL_OWNER_NAME_PROJECTION: &str = "(SELECT legal_name FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE company_id=c.company_id AND user_id=c.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name";

/// Native successor of the TypeScript clock SQL fragment. Fixed owner SQL,
/// no binds; byte-identical to the retired literal.
#[cfg(test)]
pub const RD_CLOCK_NOW_MS: &str = "sales_rd_clock_now_ms";
#[cfg(test)]
const SQL_CLOCK_NOW_MS: &str =
    "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms";

/// Native successor of the TypeScript evidence SQL fragment. Fixed owner SQL,
/// no binds; byte-identical to the retired literal.
#[cfg(test)]
pub const RD_FOLLOWUP_EVIDENCE_PREFIX: &str = "sales_rd_followup_evidence_prefix";
#[cfg(test)]
const SQL_FOLLOWUP_EVIDENCE_PREFIX: &str = "SELECT c.id,c.order_id,c.next_action,c.due_date,c.status,c.version,o.number order_number FROM ";

/// Native successor of the TypeScript followups `evidence` read (non-enforced purchase scope).
/// The caller binds [company, branch, branch, department, department, id, from, to, beforeDate];
/// the statement is byte-identical to the retired TS-composed literal.
pub const RD_FOLLOWUP_EVIDENCE_TRUE: &str = "sales_rd_followup_evidence_true";
const SQL_FOLLOWUP_EVIDENCE_TRUE: &str = "SELECT c.id,c.order_id,c.next_action,c.due_date,c.status,c.version,o.number order_number FROM customer_followups c\n JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) p ON p.id=o.party_id AND p.company_id=o.company_id\n WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND TRUE AND c.id=? AND o.kind IN ('sales','quote') AND c.status='open' AND c.due_date BETWEEN ? AND ? AND c.due_date<? LIMIT 1";
const READ_FOLLOWUP_EVIDENCE_TRUE: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_FOLLOWUP_EVIDENCE_TRUE,
    sql: SQL_FOLLOWUP_EVIDENCE_TRUE,
    bind_count: 9,
    scope: "holding",
};

/// Native successor of the TypeScript followups `evidence` read (enforced purchase scope, commerce.read).
/// The caller binds [company, branch, branch, department, department, branch, branch, department,
/// department, assignment, user, role, id, from, to, beforeDate]; byte-identical to the retired
/// TS-composed literal with the `sales_rd_purchase_projection_c_read` EXISTS inlined.
pub const RD_FOLLOWUP_EVIDENCE_PURCHASE_READ: &str = "sales_rd_followup_evidence_purchase_read";
const SQL_FOLLOWUP_EVIDENCE_PURCHASE_READ: &str = "SELECT c.id,c.order_id,c.next_action,c.due_date,c.status,c.version,o.number order_number FROM customer_followups c\n JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) p ON p.id=o.party_id AND p.company_id=o.company_id\n WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND TRUE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END) AND c.id=? AND o.kind IN ('sales','quote') AND c.status='open' AND c.due_date BETWEEN ? AND ? AND c.due_date<? LIMIT 1";
const READ_FOLLOWUP_EVIDENCE_PURCHASE_READ: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_FOLLOWUP_EVIDENCE_PURCHASE_READ,
    sql: SQL_FOLLOWUP_EVIDENCE_PURCHASE_READ,
    bind_count: 16,
    scope: "holding",
};

/// Native successor of the TypeScript followups `evidence` read (enforced purchase scope, no commerce.read).
/// The caller binds [company, branch, branch, department, department, branch, branch, department,
/// department, assignment, user, role, id, from, to, beforeDate]; byte-identical to the retired
/// TS-composed literal with the `sales_rd_purchase_projection_c_deny` EXISTS inlined.
pub const RD_FOLLOWUP_EVIDENCE_PURCHASE_DENY: &str = "sales_rd_followup_evidence_purchase_deny";
const SQL_FOLLOWUP_EVIDENCE_PURCHASE_DENY: &str = "SELECT c.id,c.order_id,c.next_action,c.due_date,c.status,c.version,o.number order_number FROM customer_followups c\n JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) p ON p.id=o.party_id AND p.company_id=o.company_id\n WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND FALSE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END) AND c.id=? AND o.kind IN ('sales','quote') AND c.status='open' AND c.due_date BETWEEN ? AND ? AND c.due_date<? LIMIT 1";
const READ_FOLLOWUP_EVIDENCE_PURCHASE_DENY: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_FOLLOWUP_EVIDENCE_PURCHASE_DENY,
    sql: SQL_FOLLOWUP_EVIDENCE_PURCHASE_DENY,
    bind_count: 16,
    scope: "holding",
};

/// Native successor of the TypeScript metric SQL fragment. Fixed owner SQL,
/// no binds; byte-identical to the retired literal.
#[cfg(test)]
pub const RD_FOLLOWUP_METRIC_PREFIX: &str = "sales_rd_followup_metric_prefix";
#[cfg(test)]
const SQL_FOLLOWUP_METRIC_PREFIX: &str =
    "SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind";

/// Native successor of the TypeScript notification-settings point read. The
/// caller binds `[company_id]`; byte-identical to the retired owner literal.
pub const RD_NOTIFICATION_SETTINGS: &str = "sales_rd_notification_settings";
const SQL_NOTIFICATION_SETTINGS: &str =
    "SELECT * FROM commerce_customer_notification_settings WHERE company_id=?";
const READ_NOTIFICATION_SETTINGS: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_NOTIFICATION_SETTINGS,
    sql: SQL_NOTIFICATION_SETTINGS,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript customer-notification fulfillment read.
/// The caller binds `[fulfillment_id]`.
pub const RD_NOTIFICATION_BY_FULFILLMENT: &str = "sales_rd_notification_by_fulfillment";
const SQL_NOTIFICATION_BY_FULFILLMENT: &str =
    "SELECT id FROM commerce_customer_notifications WHERE fulfillment_id=?";
const READ_NOTIFICATION_BY_FULFILLMENT: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_NOTIFICATION_BY_FULFILLMENT,
    sql: SQL_NOTIFICATION_BY_FULFILLMENT,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript follow-up event history read. The caller
/// binds `[followup_id, guard, cursorVersion, limit]`; `UNIQUE(followup_id,
/// version)` makes `ORDER BY version DESC` total, so the null-guard version
/// cursor pages the complete history at 500 (price-list items precedent:
/// separate guard bind keeps the numeric cursor never-null).
pub const RD_FOLLOWUP_EVENTS: &str = "sales_rd_followup_events";
const SQL_FOLLOWUP_EVENTS: &str = "SELECT * FROM customer_followup_events WHERE followup_id=? AND (?::text IS NULL OR version<?) ORDER BY version DESC LIMIT ?";
const READ_FOLLOWUP_EVENTS: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_FOLLOWUP_EVENTS,
    sql: SQL_FOLLOWUP_EVENTS,
    bind_count: 4,
    scope: "holding",
};

/// Native successor of the TypeScript plain follow-up existence guard. The
/// caller binds `[followup_id]`; the row shape is the pre-existing `1`.
pub const RD_FOLLOWUP_GUARD: &str = "sales_rd_followup_guard";
const SQL_FOLLOWUP_GUARD: &str = "SELECT 1 FROM customer_followups WHERE id=?";
const READ_FOLLOWUP_GUARD: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_FOLLOWUP_GUARD,
    sql: SQL_FOLLOWUP_GUARD,
    bind_count: 1,
    scope: "holding",
};

/// Native successor of the TypeScript Company pricing authority read for
/// `commerce.read`. The caller binds `[assignment,user,role,company]`.
pub const RD_PRICING_SCOPE_READ: &str = "sales_rd_pricing_scope_read";
const SQL_PRICING_SCOPE_READ: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pricing_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pricing_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pricing_scope.department_id)) allowed FROM (SELECT ?::text company_id,NULL::text branch_id,NULL::text department_id) pricing_scope";
const READ_PRICING_SCOPE_READ: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_PRICING_SCOPE_READ,
    sql: SQL_PRICING_SCOPE_READ,
    bind_count: 4,
    scope: "holding",
};

/// Native successor of the same Company pricing authority read for
/// `commerce.sales`.
pub const RD_PRICING_SCOPE_SALES: &str = "sales_rd_pricing_scope_sales";
const SQL_PRICING_SCOPE_SALES: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pricing_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.sales')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pricing_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pricing_scope.department_id)) allowed FROM (SELECT ?::text company_id,NULL::text branch_id,NULL::text department_id) pricing_scope";
const READ_PRICING_SCOPE_SALES: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_PRICING_SCOPE_SALES,
    sql: SQL_PRICING_SCOPE_SALES,
    bind_count: 4,
    scope: "holding",
};

/// Native successor of the TypeScript follow-up authority read. The caller
/// binds `[assignment,user,role,company,branch,department]`.
pub const RD_FOLLOWUP_AUTHORITY: &str = "sales_rd_followup_authority";
const SQL_FOLLOWUP_AUTHORITY: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_authority.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_authority.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_authority.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) followup_authority";
const READ_FOLLOWUP_AUTHORITY: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_FOLLOWUP_AUTHORITY,
    sql: SQL_FOLLOWUP_AUTHORITY,
    bind_count: 6,
    scope: "holding",
};

/// Native successor of the TypeScript metric authority read. The caller binds
/// `[assignment,user,role,assignment,company,branch,department]`; the CRM
/// membership predicate remains the same owner-local fragment.
pub const RD_METRIC_AUTHORITY: &str = "sales_rd_metric_authority";
const SQL_METRIC_AUTHORITY: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=sales_metric_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=sales_metric_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=sales_metric_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments WHERE id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('crm'::text))) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) sales_metric_scope";
const READ_METRIC_AUTHORITY: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_METRIC_AUTHORITY,
    sql: SQL_METRIC_AUTHORITY,
    bind_count: 7,
    scope: "holding",
};

/// Native successor of the TypeScript followups `list` read (non-enforced purchase scope).
/// Fixed owner projections only; the retired composed literal plus the executive-search
/// (due_date,id) cursor predicate and `LIMIT ?` for adapter paging (binds: cursorDue,
/// cursorDue, cursorId, limit; first page binds '' sentinels). The caller binds [company,
/// branch, branch, department, department, id, id, order, order, cursorDue, cursorDue, cursorId, limit].
pub const RD_FOLLOWUP_LIST_TRUE: &str = "sales_rd_followup_list_true";
const SQL_FOLLOWUP_LIST_TRUE: &str = "SELECT c.*,(SELECT legal_name FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE company_id=c.company_id AND user_id=c.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name,o.number order_number,o.branch_id,o.department_id,p.name customer_name,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=o.company_id AND a.user_id=c.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=o.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END owner_eligible FROM customer_followups c JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) p ON p.id=o.party_id AND p.company_id=o.company_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND TRUE AND (?::text IS NULL OR c.id=?) AND (?::text IS NULL OR c.order_id=?) AND (c.due_date>? OR (c.due_date=? AND c.id>?)) ORDER BY c.due_date,c.id LIMIT ?";
const READ_FOLLOWUP_LIST_TRUE: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_FOLLOWUP_LIST_TRUE,
    sql: SQL_FOLLOWUP_LIST_TRUE,
    bind_count: 13,
    scope: "holding",
};

/// Native successor of the TypeScript followups `list` read (enforced purchase scope, commerce.read).
/// Fixed owner projections and the enforced c-read purchase projection are inlined;
/// the retired composed literal plus the (due_date,id) cursor predicate and `LIMIT ?`
/// for adapter paging. The caller binds [company, branch, branch, department, department,
/// branch, branch, department, department, assignment, user, role, id, id, order, order,
/// cursorDue, cursorDue, cursorId, limit].
pub const RD_FOLLOWUP_LIST_PURCHASE_READ: &str = "sales_rd_followup_list_purchase_read";
const SQL_FOLLOWUP_LIST_PURCHASE_READ: &str = "SELECT c.*,(SELECT legal_name FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE company_id=c.company_id AND user_id=c.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name,o.number order_number,o.branch_id,o.department_id,p.name customer_name,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=o.company_id AND a.user_id=c.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=o.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END owner_eligible FROM customer_followups c JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) p ON p.id=o.party_id AND p.company_id=o.company_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND TRUE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END) AND (?::text IS NULL OR c.id=?) AND (?::text IS NULL OR c.order_id=?) AND (c.due_date>? OR (c.due_date=? AND c.id>?)) ORDER BY c.due_date,c.id LIMIT ?";
const READ_FOLLOWUP_LIST_PURCHASE_READ: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_FOLLOWUP_LIST_PURCHASE_READ,
    sql: SQL_FOLLOWUP_LIST_PURCHASE_READ,
    bind_count: 20,
    scope: "holding",
};

/// Native successor of the TypeScript followups `list` read (enforced purchase scope, no commerce.read).
/// Fixed owner projections and the enforced c-deny purchase projection are inlined;
/// the retired composed literal plus the (due_date,id) cursor predicate and `LIMIT ?`
/// for adapter paging. The caller binds [company, branch, branch, department, department,
/// branch, branch, department, department, assignment, user, role, id, id, order, order,
/// cursorDue, cursorDue, cursorId, limit].
pub const RD_FOLLOWUP_LIST_PURCHASE_DENY: &str = "sales_rd_followup_list_purchase_deny";
const SQL_FOLLOWUP_LIST_PURCHASE_DENY: &str = "SELECT c.*,(SELECT legal_name FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE company_id=c.company_id AND user_id=c.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name,o.number order_number,o.branch_id,o.department_id,p.name customer_name,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=o.company_id AND a.user_id=c.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=o.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END owner_eligible FROM customer_followups c JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) p ON p.id=o.party_id AND p.company_id=o.company_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND FALSE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END) AND (?::text IS NULL OR c.id=?) AND (?::text IS NULL OR c.order_id=?) AND (c.due_date>? OR (c.due_date=? AND c.id>?)) ORDER BY c.due_date,c.id LIMIT ?";
const READ_FOLLOWUP_LIST_PURCHASE_DENY: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_FOLLOWUP_LIST_PURCHASE_DENY,
    sql: SQL_FOLLOWUP_LIST_PURCHASE_DENY,
    bind_count: 20,
    scope: "holding",
};

/// Native successor of the TypeScript customers `followups` read (non-enforced purchase scope).
/// Fixed owner projections; byte-identical to the retired composed literal. The caller binds [company, branch, branch, department, department, party_id].
pub const RD_CUSTOMER_FOLLOWUPS_TRUE: &str = "sales_rd_customer_followups_true";
const SQL_CUSTOMER_FOLLOWUPS_TRUE: &str = "SELECT c.id,c.next_action,c.due_date,c.status,c.order_id,o.number order_number FROM customer_followups c JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND TRUE AND o.party_id=? AND c.status='open' ORDER BY c.due_date,c.id LIMIT 30";
const READ_CUSTOMER_FOLLOWUPS_TRUE: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_CUSTOMER_FOLLOWUPS_TRUE,
    sql: SQL_CUSTOMER_FOLLOWUPS_TRUE,
    bind_count: 6,
    scope: "holding",
};

/// Native successor of the TypeScript customers `followups` read (enforced purchase scope, commerce.read).
/// Fixed owner projections; byte-identical to the retired composed literal. The caller binds [company, branch, branch, department, department, branch, branch, department, department, assignment, user, role, party_id].
pub const RD_CUSTOMER_FOLLOWUPS_PURCHASE_READ: &str = "sales_rd_customer_followups_purchase_read";
const SQL_CUSTOMER_FOLLOWUPS_PURCHASE_READ: &str = "SELECT c.id,c.next_action,c.due_date,c.status,c.order_id,o.number order_number FROM customer_followups c JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND TRUE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END) AND o.party_id=? AND c.status='open' ORDER BY c.due_date,c.id LIMIT 30";
const READ_CUSTOMER_FOLLOWUPS_PURCHASE_READ: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_CUSTOMER_FOLLOWUPS_PURCHASE_READ,
    sql: SQL_CUSTOMER_FOLLOWUPS_PURCHASE_READ,
    bind_count: 13,
    scope: "holding",
};

/// Native successor of the TypeScript customers `followups` read (enforced purchase scope, no commerce.read).
/// Fixed owner projections; byte-identical to the retired composed literal. The caller binds [company, branch, branch, department, department, branch, branch, department, department, assignment, user, role, party_id].
pub const RD_CUSTOMER_FOLLOWUPS_PURCHASE_DENY: &str = "sales_rd_customer_followups_purchase_deny";
const SQL_CUSTOMER_FOLLOWUPS_PURCHASE_DENY: &str = "SELECT c.id,c.next_action,c.due_date,c.status,c.order_id,o.number order_number FROM customer_followups c JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND FALSE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END) AND o.party_id=? AND c.status='open' ORDER BY c.due_date,c.id LIMIT 30";
const READ_CUSTOMER_FOLLOWUPS_PURCHASE_DENY: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_CUSTOMER_FOLLOWUPS_PURCHASE_DENY,
    sql: SQL_CUSTOMER_FOLLOWUPS_PURCHASE_DENY,
    bind_count: 13,
    scope: "holding",
};

/// Native successor of the TypeScript customers `followupHeads` read (non-enforced purchase scope).
/// ANY rewrite of the former variable-IN party list: single joined bind in the exact former
/// IN-list bind position; empty ids never reach here (`followupHeads` returns [] first).
/// The caller binds [company, branch, branch, department, department, joined_party_ids].
pub const RD_CUSTOMER_FOLLOWUP_HEADS_TRUE: &str = "sales_rd_customer_followup_heads_true";
const SQL_CUSTOMER_FOLLOWUP_HEADS_TRUE: &str = "SELECT DISTINCT ON (o.party_id) o.party_id,c.id,c.due_date,c.next_action,c.order_id FROM customer_followups c JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND TRUE AND o.party_id = ANY(string_to_array(?::text,',')) AND c.status='open' ORDER BY o.party_id,c.due_date,c.id";
const READ_CUSTOMER_FOLLOWUP_HEADS_TRUE: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_CUSTOMER_FOLLOWUP_HEADS_TRUE,
    sql: SQL_CUSTOMER_FOLLOWUP_HEADS_TRUE,
    bind_count: 6,
    scope: "holding",
};

/// Native successor of the TypeScript customers `followupHeads` read (enforced purchase scope, commerce.read).
/// ANY rewrite of the former variable-IN party list; empty ids never reach here (guard above).
/// The caller binds [company, branch, branch, department, department, branch, branch,
/// department, department, assignment, user, role, joined_party_ids].
pub const RD_CUSTOMER_FOLLOWUP_HEADS_PURCHASE_READ: &str =
    "sales_rd_customer_followup_heads_purchase_read";
const SQL_CUSTOMER_FOLLOWUP_HEADS_PURCHASE_READ: &str = "SELECT DISTINCT ON (o.party_id) o.party_id,c.id,c.due_date,c.next_action,c.order_id FROM customer_followups c JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND TRUE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END) AND o.party_id = ANY(string_to_array(?::text,',')) AND c.status='open' ORDER BY o.party_id,c.due_date,c.id";
const READ_CUSTOMER_FOLLOWUP_HEADS_PURCHASE_READ: NativeSalesReadStatement =
    NativeSalesReadStatement {
        kind: RD_CUSTOMER_FOLLOWUP_HEADS_PURCHASE_READ,
        sql: SQL_CUSTOMER_FOLLOWUP_HEADS_PURCHASE_READ,
        bind_count: 13,
        scope: "holding",
    };

/// Native successor of the TypeScript customers `followupHeads` read (enforced purchase scope, no commerce.read).
/// ANY rewrite of the former variable-IN party list; empty ids never reach here (guard above).
/// The caller binds [company, branch, branch, department, department, branch, branch,
/// department, department, assignment, user, role, joined_party_ids].
pub const RD_CUSTOMER_FOLLOWUP_HEADS_PURCHASE_DENY: &str =
    "sales_rd_customer_followup_heads_purchase_deny";
const SQL_CUSTOMER_FOLLOWUP_HEADS_PURCHASE_DENY: &str = "SELECT DISTINCT ON (o.party_id) o.party_id,c.id,c.due_date,c.next_action,c.order_id FROM customer_followups c JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND FALSE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END) AND o.party_id = ANY(string_to_array(?::text,',')) AND c.status='open' ORDER BY o.party_id,c.due_date,c.id";
const READ_CUSTOMER_FOLLOWUP_HEADS_PURCHASE_DENY: NativeSalesReadStatement =
    NativeSalesReadStatement {
        kind: RD_CUSTOMER_FOLLOWUP_HEADS_PURCHASE_DENY,
        sql: SQL_CUSTOMER_FOLLOWUP_HEADS_PURCHASE_DENY,
        bind_count: 13,
        scope: "holding",
    };

/// Native successor of the TypeScript `filterFollowupPurchasedWork` read (enforced purchase scope,
/// commerce.read, actor holds commerce.sales). ANY rewrite of the former variable-IN followup-id
/// list: single joined bind in the exact former IN-list bind position; an empty selection returns
/// before this read. The caller binds [assignment, user, role, user, company, joined_followup_ids,
/// branch, branch, department, department, assignment, user, role].
pub const RD_FOLLOWUP_FILTER_PURCHASE_READ_SALES: &str =
    "sales_rd_followup_filter_purchase_read_sales";
const SQL_FOLLOWUP_FILTER_PURCHASE_READ_SALES: &str = "SELECT c.id,native.order_kind,TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.sales')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=native.branch_id OR g.scope_kind='department' AND g.scope_node_id=native.department_id)) AND c.status='open' AND c.owner_id=? AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=o.company_id AND a.user_id=c.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=o.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) can_act FROM customer_followups c JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) native ON native.id=c.id AND native.company_id=c.company_id WHERE c.company_id=? AND c.id = ANY(string_to_array(?::text,',')) AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND TRUE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END)";
const READ_FOLLOWUP_FILTER_PURCHASE_READ_SALES: NativeSalesReadStatement =
    NativeSalesReadStatement {
        kind: RD_FOLLOWUP_FILTER_PURCHASE_READ_SALES,
        sql: SQL_FOLLOWUP_FILTER_PURCHASE_READ_SALES,
        bind_count: 13,
        scope: "holding",
    };

/// Native successor of the TypeScript `filterFollowupPurchasedWork` read (enforced purchase scope,
/// commerce.read, actor lacks commerce.sales). ANY rewrite as in the sales variant.
/// The caller binds [assignment, user, role, user, company, joined_followup_ids,
/// branch, branch, department, department, assignment, user, role].
pub const RD_FOLLOWUP_FILTER_PURCHASE_READ_NOSALES: &str =
    "sales_rd_followup_filter_purchase_read_nosales";
const SQL_FOLLOWUP_FILTER_PURCHASE_READ_NOSALES: &str = "SELECT c.id,native.order_kind,FALSE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.sales')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=native.branch_id OR g.scope_kind='department' AND g.scope_node_id=native.department_id)) AND c.status='open' AND c.owner_id=? AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=o.company_id AND a.user_id=c.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=o.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) can_act FROM customer_followups c JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) native ON native.id=c.id AND native.company_id=c.company_id WHERE c.company_id=? AND c.id = ANY(string_to_array(?::text,',')) AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND TRUE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END)";
const READ_FOLLOWUP_FILTER_PURCHASE_READ_NOSALES: NativeSalesReadStatement =
    NativeSalesReadStatement {
        kind: RD_FOLLOWUP_FILTER_PURCHASE_READ_NOSALES,
        sql: SQL_FOLLOWUP_FILTER_PURCHASE_READ_NOSALES,
        bind_count: 13,
        scope: "holding",
    };

/// Native successor of the TypeScript `filterFollowupPurchasedWork` read (enforced purchase scope,
/// no commerce.read, actor holds commerce.sales). ANY rewrite as in the sales variant.
/// The caller binds [assignment, user, role, user, company, joined_followup_ids,
/// branch, branch, department, department, assignment, user, role].
pub const RD_FOLLOWUP_FILTER_PURCHASE_DENY_SALES: &str =
    "sales_rd_followup_filter_purchase_deny_sales";
const SQL_FOLLOWUP_FILTER_PURCHASE_DENY_SALES: &str = "SELECT c.id,native.order_kind,TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.sales')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=native.branch_id OR g.scope_kind='department' AND g.scope_node_id=native.department_id)) AND c.status='open' AND c.owner_id=? AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=o.company_id AND a.user_id=c.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=o.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) can_act FROM customer_followups c JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) native ON native.id=c.id AND native.company_id=c.company_id WHERE c.company_id=? AND c.id = ANY(string_to_array(?::text,',')) AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND FALSE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END)";
const READ_FOLLOWUP_FILTER_PURCHASE_DENY_SALES: NativeSalesReadStatement =
    NativeSalesReadStatement {
        kind: RD_FOLLOWUP_FILTER_PURCHASE_DENY_SALES,
        sql: SQL_FOLLOWUP_FILTER_PURCHASE_DENY_SALES,
        bind_count: 13,
        scope: "holding",
    };

/// Native successor of the TypeScript `filterFollowupPurchasedWork` read (enforced purchase scope,
/// no commerce.read, actor lacks commerce.sales). ANY rewrite as in the sales variant.
/// The caller binds [assignment, user, role, user, company, joined_followup_ids,
/// branch, branch, department, department, assignment, user, role].
pub const RD_FOLLOWUP_FILTER_PURCHASE_DENY_NOSALES: &str =
    "sales_rd_followup_filter_purchase_deny_nosales";
const SQL_FOLLOWUP_FILTER_PURCHASE_DENY_NOSALES: &str = "SELECT c.id,native.order_kind,FALSE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.sales')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=native.branch_id OR g.scope_kind='department' AND g.scope_node_id=native.department_id)) AND c.status='open' AND c.owner_id=? AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=o.company_id AND a.user_id=c.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=o.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) can_act FROM customer_followups c JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) native ON native.id=c.id AND native.company_id=c.company_id WHERE c.company_id=? AND c.id = ANY(string_to_array(?::text,',')) AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND FALSE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END)";
const READ_FOLLOWUP_FILTER_PURCHASE_DENY_NOSALES: NativeSalesReadStatement =
    NativeSalesReadStatement {
        kind: RD_FOLLOWUP_FILTER_PURCHASE_DENY_NOSALES,
        sql: SQL_FOLLOWUP_FILTER_PURCHASE_DENY_NOSALES,
        bind_count: 13,
        scope: "holding",
    };

/// Native successor of the TypeScript calendar customer-followups facts read (non-enforced
/// purchase scope). Fixed owner fragments inlined; the caller binds
/// [company, branch, branch, department, department, id_list, after_from, before_until,
/// mode, owner, owner, owner_id, owner_id, search, search, cursor_due, cursor_due,
/// cursor_id, limit]. The (due_date,id) cursor predicate pages the read at
/// 500 rows per execute adapter-side ('' sentinels on the first page:
/// due_date is TEXT NOT NULL and id is the primary key).
pub const RD_CALENDAR_FOLLOWUPS_TRUE: &str = "sales_rd_calendar_followups_true";
const SQL_CALENDAR_FOLLOWUPS_TRUE: &str = "SELECT c.*,o.branch_id,o.department_id,(SELECT legal_name FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE company_id=c.company_id AND user_id=c.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM customer_followups c JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id WHERE c.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND c.status='open' AND c.due_date>=? AND c.due_date<? AND (?='team' OR c.owner_id=? OR c.created_by=?) AND (?::text IS NULL OR c.owner_id IN(SELECT user_id FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE id=? AND company_id=c.company_id)) AND (?='' OR c.next_action ILIKE '%'||?||'%') AND TRUE AND (c.due_date>? OR (c.due_date=? AND c.id>?)) ORDER BY c.due_date,c.id LIMIT ?";
const READ_CALENDAR_FOLLOWUPS_TRUE: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_CALENDAR_FOLLOWUPS_TRUE,
    sql: SQL_CALENDAR_FOLLOWUPS_TRUE,
    bind_count: 19,
    scope: "holding",
};

/// Native successor of the TypeScript calendar customer-followups facts read (enforced purchase
/// scope, commerce.read). The caller binds the 15 calendar values, then
/// [branch, branch, department, department, assignment, user, role], then
/// [cursor_due, cursor_due, cursor_id, limit] (500-row pages adapter-side).
pub const RD_CALENDAR_FOLLOWUPS_PURCHASE_READ: &str = "sales_rd_calendar_followups_purchase_read";
const SQL_CALENDAR_FOLLOWUPS_PURCHASE_READ: &str = "SELECT c.*,o.branch_id,o.department_id,(SELECT legal_name FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE company_id=c.company_id AND user_id=c.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM customer_followups c JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id WHERE c.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND c.status='open' AND c.due_date>=? AND c.due_date<? AND (?='team' OR c.owner_id=? OR c.created_by=?) AND (?::text IS NULL OR c.owner_id IN(SELECT user_id FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE id=? AND company_id=c.company_id)) AND (?='' OR c.next_action ILIKE '%'||?||'%') AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND TRUE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END) AND (c.due_date>? OR (c.due_date=? AND c.id>?)) ORDER BY c.due_date,c.id LIMIT ?";
const READ_CALENDAR_FOLLOWUPS_PURCHASE_READ: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_CALENDAR_FOLLOWUPS_PURCHASE_READ,
    sql: SQL_CALENDAR_FOLLOWUPS_PURCHASE_READ,
    bind_count: 26,
    scope: "holding",
};

/// Native successor of the TypeScript calendar customer-followups facts read (enforced purchase
/// scope, no commerce.read). Bind order as in the purchase_read variant.
pub const RD_CALENDAR_FOLLOWUPS_PURCHASE_DENY: &str = "sales_rd_calendar_followups_purchase_deny";
const SQL_CALENDAR_FOLLOWUPS_PURCHASE_DENY: &str = "SELECT c.*,o.branch_id,o.department_id,(SELECT legal_name FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE company_id=c.company_id AND user_id=c.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM customer_followups c JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id WHERE c.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND coalesce(o.department_id,o.branch_id,o.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND c.status='open' AND c.due_date>=? AND c.due_date<? AND (?='team' OR c.owner_id=? OR c.created_by=?) AND (?::text IS NULL OR c.owner_id IN(SELECT user_id FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE id=? AND company_id=c.company_id)) AND (?='' OR c.next_action ILIKE '%'||?||'%') AND EXISTS(WITH followup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind,jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) followup_native CROSS JOIN followup_clock WHERE followup_native.id=c.id AND followup_native.company_id=c.company_id AND FALSE AND (?::text IS NULL OR followup_native.branch_id=?) AND (?::text IS NULL OR followup_native.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=followup_native.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=followup_native.branch_id OR g.scope_kind='department' AND g.scope_node_id=followup_native.department_id)) AND CASE WHEN followup_native.order_kind='quote' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=followup_native.company_id AND starts_at<=followup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=followup_native.company_id AND retained_at<=followup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) END) AND (c.due_date>? OR (c.due_date=? AND c.id>?)) ORDER BY c.due_date,c.id LIMIT ?";
const READ_CALENDAR_FOLLOWUPS_PURCHASE_DENY: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_CALENDAR_FOLLOWUPS_PURCHASE_DENY,
    sql: SQL_CALENDAR_FOLLOWUPS_PURCHASE_DENY,
    bind_count: 26,
    scope: "holding",
};

/// Native successor of the TypeScript executive `searchRows1` read (metric projection (non-enforced) with base conditions only).
/// The caller binds no purchased binds; caller binds [company, branch, branch, department, department, from, to, referenceDate, limitPlusOne]; byte-identical to the retired TS-composed literal with the
/// evidence prefix, purchased metric source, `commerce_orders` and `finance_parties` projections inlined.
pub const RD_EXECUTIVE_SEARCH_PROJECTION: &str = "sales_rd_executive_search_projection";
const SQL_EXECUTIVE_SEARCH_PROJECTION: &str = "SELECT c.id,c.order_id,c.next_action,c.due_date,c.status,c.version,o.number order_number FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind FROM customer_followups followup JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) c\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) p ON p.id=o.party_id AND p.company_id=o.company_id\n    WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind IN ('sales','quote') AND c.status='open' AND c.due_date BETWEEN ? AND ? AND c.due_date<? ORDER BY c.due_date,c.id LIMIT ?";
const READ_EXECUTIVE_SEARCH_PROJECTION: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_EXECUTIVE_SEARCH_PROJECTION,
    sql: SQL_EXECUTIVE_SEARCH_PROJECTION,
    bind_count: 9,
    scope: "holding",
};

/// Native successor of the TypeScript executive `searchRows1` read (metric projection (non-enforced) with cursor condition).
/// The caller binds no purchased binds; caller binds [company, branch, branch, department, department, from, to, referenceDate, cursorDueDate, cursorDueDate, cursorId, limitPlusOne]; byte-identical to the retired TS-composed literal with the
/// evidence prefix, purchased metric source, `commerce_orders` and `finance_parties` projections inlined.
pub const RD_EXECUTIVE_SEARCH_PROJECTION_CURSOR: &str =
    "sales_rd_executive_search_projection_cursor";
const SQL_EXECUTIVE_SEARCH_PROJECTION_CURSOR: &str = "SELECT c.id,c.order_id,c.next_action,c.due_date,c.status,c.version,o.number order_number FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind FROM customer_followups followup JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) c\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) p ON p.id=o.party_id AND p.company_id=o.company_id\n    WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind IN ('sales','quote') AND c.status='open' AND c.due_date BETWEEN ? AND ? AND c.due_date<? AND (c.due_date>? OR (c.due_date=? AND c.id>?)) ORDER BY c.due_date,c.id LIMIT ?";
const READ_EXECUTIVE_SEARCH_PROJECTION_CURSOR: NativeSalesReadStatement =
    NativeSalesReadStatement {
        kind: RD_EXECUTIVE_SEARCH_PROJECTION_CURSOR,
        sql: SQL_EXECUTIVE_SEARCH_PROJECTION_CURSOR,
        bind_count: 12,
        scope: "holding",
    };

/// Native successor of the TypeScript executive `searchRows1` read (metric projection (non-enforced) with query condition).
/// The caller binds no purchased binds; caller binds [company, branch, branch, department, department, from, to, referenceDate, query, query, query, limitPlusOne]; byte-identical to the retired TS-composed literal with the
/// evidence prefix, purchased metric source, `commerce_orders` and `finance_parties` projections inlined.
pub const RD_EXECUTIVE_SEARCH_PROJECTION_QUERY: &str = "sales_rd_executive_search_projection_query";
const SQL_EXECUTIVE_SEARCH_PROJECTION_QUERY: &str = "SELECT c.id,c.order_id,c.next_action,c.due_date,c.status,c.version,o.number order_number FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind FROM customer_followups followup JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) c\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) p ON p.id=o.party_id AND p.company_id=o.company_id\n    WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind IN ('sales','quote') AND c.status='open' AND c.due_date BETWEEN ? AND ? AND c.due_date<? AND (position(lower(?) in lower(c.next_action))>0 OR position(lower(?) in lower(o.number))>0 OR position(lower(?) in lower(c.due_date))>0) ORDER BY c.due_date,c.id LIMIT ?";
const READ_EXECUTIVE_SEARCH_PROJECTION_QUERY: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_EXECUTIVE_SEARCH_PROJECTION_QUERY,
    sql: SQL_EXECUTIVE_SEARCH_PROJECTION_QUERY,
    bind_count: 12,
    scope: "holding",
};

/// Native successor of the TypeScript executive `searchRows1` read (metric projection (non-enforced) with query and cursor conditions).
/// The caller binds no purchased binds; caller binds [company, branch, branch, department, department, from, to, referenceDate, query, query, query, cursorDueDate, cursorDueDate, cursorId, limitPlusOne]; byte-identical to the retired TS-composed literal with the
/// evidence prefix, purchased metric source, `commerce_orders` and `finance_parties` projections inlined.
pub const RD_EXECUTIVE_SEARCH_PROJECTION_QUERY_CURSOR: &str =
    "sales_rd_executive_search_projection_query_cursor";
const SQL_EXECUTIVE_SEARCH_PROJECTION_QUERY_CURSOR: &str = "SELECT c.id,c.order_id,c.next_action,c.due_date,c.status,c.version,o.number order_number FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind FROM customer_followups followup JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id) c\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) p ON p.id=o.party_id AND p.company_id=o.company_id\n    WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind IN ('sales','quote') AND c.status='open' AND c.due_date BETWEEN ? AND ? AND c.due_date<? AND (position(lower(?) in lower(c.next_action))>0 OR position(lower(?) in lower(o.number))>0 OR position(lower(?) in lower(c.due_date))>0) AND (c.due_date>? OR (c.due_date=? AND c.id>?)) ORDER BY c.due_date,c.id LIMIT ?";
const READ_EXECUTIVE_SEARCH_PROJECTION_QUERY_CURSOR: NativeSalesReadStatement =
    NativeSalesReadStatement {
        kind: RD_EXECUTIVE_SEARCH_PROJECTION_QUERY_CURSOR,
        sql: SQL_EXECUTIVE_SEARCH_PROJECTION_QUERY_CURSOR,
        bind_count: 15,
        scope: "holding",
    };

/// Native successor of the TypeScript executive `searchRows1` read (metric source (enforced) with base conditions only).
/// The caller binds caller binds [assignment, user, role, assignment, company, branch, branch, department, department, from, to, referenceDate, limitPlusOne]; byte-identical to the retired TS-composed literal with the
/// evidence prefix, purchased metric source, `commerce_orders` and `finance_parties` projections inlined.
pub const RD_EXECUTIVE_SEARCH_SOURCE: &str = "sales_rd_executive_search_source";
const SQL_EXECUTIVE_SEARCH_SOURCE: &str = "SELECT c.id,c.order_id,c.next_action,c.due_date,c.status,c.version,o.number order_number FROM (WITH sales_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT sales_metric_owned.* FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind FROM customer_followups followup JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id WHERE actual.kind IN ('sales','quote')) sales_metric_owned CROSS JOIN sales_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=sales_metric_owned.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=sales_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=sales_metric_owned.department_id)) AND ((sales_metric_owned.order_kind='quote' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=sales_metric_owned.company_id AND starts_at<=sales_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=sales_metric_owned.company_id AND retained_at<=sales_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) OR (sales_metric_owned.order_kind='sales' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=sales_metric_owned.company_id AND starts_at<=sales_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=sales_metric_owned.company_id AND retained_at<=sales_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))))) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('crm'::text)))) c\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) p ON p.id=o.party_id AND p.company_id=o.company_id\n    WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind IN ('sales','quote') AND c.status='open' AND c.due_date BETWEEN ? AND ? AND c.due_date<? ORDER BY c.due_date,c.id LIMIT ?";
const READ_EXECUTIVE_SEARCH_SOURCE: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_EXECUTIVE_SEARCH_SOURCE,
    sql: SQL_EXECUTIVE_SEARCH_SOURCE,
    bind_count: 13,
    scope: "holding",
};

/// Native successor of the TypeScript executive `searchRows1` read (metric source (enforced) with cursor condition).
/// The caller binds caller binds [assignment, user, role, assignment, company, branch, branch, department, department, from, to, referenceDate, cursorDueDate, cursorDueDate, cursorId, limitPlusOne]; byte-identical to the retired TS-composed literal with the
/// evidence prefix, purchased metric source, `commerce_orders` and `finance_parties` projections inlined.
pub const RD_EXECUTIVE_SEARCH_SOURCE_CURSOR: &str = "sales_rd_executive_search_source_cursor";
const SQL_EXECUTIVE_SEARCH_SOURCE_CURSOR: &str = "SELECT c.id,c.order_id,c.next_action,c.due_date,c.status,c.version,o.number order_number FROM (WITH sales_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT sales_metric_owned.* FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind FROM customer_followups followup JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id WHERE actual.kind IN ('sales','quote')) sales_metric_owned CROSS JOIN sales_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=sales_metric_owned.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=sales_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=sales_metric_owned.department_id)) AND ((sales_metric_owned.order_kind='quote' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=sales_metric_owned.company_id AND starts_at<=sales_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=sales_metric_owned.company_id AND retained_at<=sales_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) OR (sales_metric_owned.order_kind='sales' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=sales_metric_owned.company_id AND starts_at<=sales_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=sales_metric_owned.company_id AND retained_at<=sales_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))))) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('crm'::text)))) c\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) p ON p.id=o.party_id AND p.company_id=o.company_id\n    WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind IN ('sales','quote') AND c.status='open' AND c.due_date BETWEEN ? AND ? AND c.due_date<? AND (c.due_date>? OR (c.due_date=? AND c.id>?)) ORDER BY c.due_date,c.id LIMIT ?";
const READ_EXECUTIVE_SEARCH_SOURCE_CURSOR: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_EXECUTIVE_SEARCH_SOURCE_CURSOR,
    sql: SQL_EXECUTIVE_SEARCH_SOURCE_CURSOR,
    bind_count: 16,
    scope: "holding",
};

/// Native successor of the TypeScript executive `searchRows1` read (metric source (enforced) with query condition).
/// The caller binds caller binds [assignment, user, role, assignment, company, branch, branch, department, department, from, to, referenceDate, query, query, query, limitPlusOne]; byte-identical to the retired TS-composed literal with the
/// evidence prefix, purchased metric source, `commerce_orders` and `finance_parties` projections inlined.
pub const RD_EXECUTIVE_SEARCH_SOURCE_QUERY: &str = "sales_rd_executive_search_source_query";
const SQL_EXECUTIVE_SEARCH_SOURCE_QUERY: &str = "SELECT c.id,c.order_id,c.next_action,c.due_date,c.status,c.version,o.number order_number FROM (WITH sales_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT sales_metric_owned.* FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind FROM customer_followups followup JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id WHERE actual.kind IN ('sales','quote')) sales_metric_owned CROSS JOIN sales_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=sales_metric_owned.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=sales_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=sales_metric_owned.department_id)) AND ((sales_metric_owned.order_kind='quote' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=sales_metric_owned.company_id AND starts_at<=sales_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=sales_metric_owned.company_id AND retained_at<=sales_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) OR (sales_metric_owned.order_kind='sales' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=sales_metric_owned.company_id AND starts_at<=sales_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=sales_metric_owned.company_id AND retained_at<=sales_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))))) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('crm'::text)))) c\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) p ON p.id=o.party_id AND p.company_id=o.company_id\n    WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind IN ('sales','quote') AND c.status='open' AND c.due_date BETWEEN ? AND ? AND c.due_date<? AND (position(lower(?) in lower(c.next_action))>0 OR position(lower(?) in lower(o.number))>0 OR position(lower(?) in lower(c.due_date))>0) ORDER BY c.due_date,c.id LIMIT ?";
const READ_EXECUTIVE_SEARCH_SOURCE_QUERY: NativeSalesReadStatement = NativeSalesReadStatement {
    kind: RD_EXECUTIVE_SEARCH_SOURCE_QUERY,
    sql: SQL_EXECUTIVE_SEARCH_SOURCE_QUERY,
    bind_count: 16,
    scope: "holding",
};

/// Native successor of the TypeScript executive `searchRows1` read (metric source (enforced) with query and cursor conditions).
/// The caller binds caller binds [assignment, user, role, assignment, company, branch, branch, department, department, from, to, referenceDate, query, query, query, cursorDueDate, cursorDueDate, cursorId, limitPlusOne]; byte-identical to the retired TS-composed literal with the
/// evidence prefix, purchased metric source, `commerce_orders` and `finance_parties` projections inlined.
pub const RD_EXECUTIVE_SEARCH_SOURCE_QUERY_CURSOR: &str =
    "sales_rd_executive_search_source_query_cursor";
const SQL_EXECUTIVE_SEARCH_SOURCE_QUERY_CURSOR: &str = "SELECT c.id,c.order_id,c.next_action,c.due_date,c.status,c.version,o.number order_number FROM (WITH sales_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT sales_metric_owned.* FROM (SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind FROM customer_followups followup JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id WHERE actual.kind IN ('sales','quote')) sales_metric_owned CROSS JOIN sales_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=sales_metric_owned.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=sales_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=sales_metric_owned.department_id)) AND ((sales_metric_owned.order_kind='quote' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=sales_metric_owned.company_id AND starts_at<=sales_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=sales_metric_owned.company_id AND retained_at<=sales_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) OR (sales_metric_owned.order_kind='sales' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=sales_metric_owned.company_id AND starts_at<=sales_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=sales_metric_owned.company_id AND retained_at<=sales_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))))) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('crm'::text)))) c\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) p ON p.id=o.party_id AND p.company_id=o.company_id\n    WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND o.kind IN ('sales','quote') AND c.status='open' AND c.due_date BETWEEN ? AND ? AND c.due_date<? AND (position(lower(?) in lower(c.next_action))>0 OR position(lower(?) in lower(o.number))>0 OR position(lower(?) in lower(c.due_date))>0) AND (c.due_date>? OR (c.due_date=? AND c.id>?)) ORDER BY c.due_date,c.id LIMIT ?";
const READ_EXECUTIVE_SEARCH_SOURCE_QUERY_CURSOR: NativeSalesReadStatement =
    NativeSalesReadStatement {
        kind: RD_EXECUTIVE_SEARCH_SOURCE_QUERY_CURSOR,
        sql: SQL_EXECUTIVE_SEARCH_SOURCE_QUERY_CURSOR,
        bind_count: 19,
        scope: "holding",
    };

const READS: &[NativeSalesReadStatement] = &[
    READ_PRICE_LIST_ACTIVE,
    READ_PRICE_LIST_ITEMS_ACTIVE,
    READ_NOTIFICATION_ATTEMPT,
    READ_NOTIFICATION_RECONCILIATION_INSTALLED,
    READ_FOLLOWUP_RECIPIENTS,
    READ_PRICING_LIST_ACTIVE_BY_ID,
    READ_PRICING_LIST_ACTIVE,
    READ_PRICING_ITEMS_BY_LIST_PRODUCTS,
    READ_FOLLOWUP_SOURCE_FOLLOWUP,
    READ_FOLLOWUP_SOURCE_ORDER,
    READ_NOTIFICATION_SOURCE_DEV,
    READ_NOTIFICATION_SOURCE_PROD,
    READ_FOLLOWUP_SOURCE_SCOPE_RECORDS_READ,
    READ_FOLLOWUP_SOURCE_SCOPE_RECORDS_DENY,
    READ_FOLLOWUP_SOURCE_SCOPE_STAFF_READ,
    READ_FOLLOWUP_SOURCE_SCOPE_STAFF_DENY,
    READ_FOLLOWUP_SOURCE_SCOPE_INBOX_READ,
    READ_FOLLOWUP_SOURCE_SCOPE_INBOX_DENY,
    READ_PACKAGE_SETTLEMENT_SALES,
    READ_PACKAGE_SETTLEMENT_ECOMMERCE,
    READ_FOLLOWUP_EVIDENCE_TRUE,
    READ_FOLLOWUP_EVIDENCE_PURCHASE_READ,
    READ_FOLLOWUP_EVIDENCE_PURCHASE_DENY,
    READ_NOTIFICATION_SETTINGS,
    READ_NOTIFICATION_BY_FULFILLMENT,
    READ_FOLLOWUP_EVENTS,
    READ_FOLLOWUP_GUARD,
    READ_PRICING_SCOPE_READ,
    READ_PRICING_SCOPE_SALES,
    READ_FOLLOWUP_AUTHORITY,
    READ_METRIC_AUTHORITY,
    READ_FOLLOWUP_LIST_TRUE,
    READ_FOLLOWUP_LIST_PURCHASE_READ,
    READ_FOLLOWUP_LIST_PURCHASE_DENY,
    READ_CUSTOMER_FOLLOWUPS_TRUE,
    READ_CUSTOMER_FOLLOWUPS_PURCHASE_READ,
    READ_CUSTOMER_FOLLOWUPS_PURCHASE_DENY,
    READ_CUSTOMER_FOLLOWUP_HEADS_TRUE,
    READ_CUSTOMER_FOLLOWUP_HEADS_PURCHASE_READ,
    READ_CUSTOMER_FOLLOWUP_HEADS_PURCHASE_DENY,
    READ_FOLLOWUP_FILTER_PURCHASE_READ_SALES,
    READ_FOLLOWUP_FILTER_PURCHASE_READ_NOSALES,
    READ_FOLLOWUP_FILTER_PURCHASE_DENY_SALES,
    READ_FOLLOWUP_FILTER_PURCHASE_DENY_NOSALES,
    READ_CALENDAR_FOLLOWUPS_TRUE,
    READ_CALENDAR_FOLLOWUPS_PURCHASE_READ,
    READ_CALENDAR_FOLLOWUPS_PURCHASE_DENY,
    READ_EXECUTIVE_SEARCH_PROJECTION,
    READ_EXECUTIVE_SEARCH_PROJECTION_CURSOR,
    READ_EXECUTIVE_SEARCH_PROJECTION_QUERY,
    READ_EXECUTIVE_SEARCH_PROJECTION_QUERY_CURSOR,
    READ_EXECUTIVE_SEARCH_SOURCE,
    READ_EXECUTIVE_SEARCH_SOURCE_CURSOR,
    READ_EXECUTIVE_SEARCH_SOURCE_QUERY,
    READ_EXECUTIVE_SEARCH_SOURCE_QUERY_CURSOR,
];

/// Whether a kind is an allow-listed owner read (never a write command).
pub fn is_read(kind: &str) -> bool {
    read_statement(kind).is_some()
}

/// Resolve an owner read kind to its planned statement.
pub fn read_statement(kind: &str) -> Option<&'static NativeSalesReadStatement> {
    READS.iter().find(|statement| statement.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn followup_recipients_read_is_allow_listed_and_byte_stable() {
        let read = read_statement(RD_FOLLOWUP_RECIPIENTS).expect("read kind");
        assert_eq!(read.kind, "sales_rd_followup_recipients");
        assert_eq!(read.bind_count, 11);
        assert_eq!(read.sql.matches('?').count(), 11);
        assert_eq!(read.sql.len(), 2829);
        assert!(
            read.sql
                .starts_with("SELECT DISTINCT c.owner_id id,p.legal_name name")
        );
        assert!(read.sql.ends_with(
            "AND (p.legal_name,c.owner_id)>(?,?) ORDER BY p.legal_name,c.owner_id LIMIT ?"
        ));
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_FOLLOWUP_RECIPIENTS));
    }

    #[test]
    fn price_list_read_plan_is_holding_scoped_and_ledger_free() {
        let read = read_statement(RD_PRICE_LIST_ACTIVE).expect("read kind");
        let upper = read.sql.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT"), "{}", read.kind);
        assert!(!upper.contains("INSERT"));
        assert!(!upper.contains("UPDATE"));
        assert!(!upper.contains("DELETE"));
        assert_eq!(read.bind_count, 7);
        assert_eq!(read.sql.matches('?').count(), 7);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_PRICE_LIST_ACTIVE));
        assert!(!is_read("sales_stmt_1"));
        assert!(read_statement("not_a_native_read").is_none());
    }

    #[test]
    fn price_list_read_sql_matches_retired_typescript_literal() {
        let read = read_statement(RD_PRICE_LIST_ACTIVE).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT id,name,customer_id,valid_from,valid_until,max_auto_discount_bps,version FROM sales_price_lists WHERE company_id=? AND status='active' AND (customer_id>? OR (customer_id IS NOT DISTINCT FROM ? AND (name,id)>(?,?)) OR (customer_id IS NULL AND ?::text IS NOT NULL)) ORDER BY customer_id NULLS LAST,name,id LIMIT ?"
        );
    }

    #[test]
    fn price_list_items_read_plan_is_holding_scoped_and_ledger_free() {
        let read = read_statement(RD_PRICE_LIST_ITEMS_ACTIVE).expect("read kind");
        let upper = read.sql.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT"), "{}", read.kind);
        assert!(!upper.contains("INSERT"));
        assert!(!upper.contains("UPDATE"));
        assert!(!upper.contains("DELETE"));
        assert_eq!(read.bind_count, 5);
        assert_eq!(read.sql.matches('?').count(), 5);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_PRICE_LIST_ITEMS_ACTIVE));
    }

    #[test]
    fn price_list_items_read_sql_matches_retired_typescript_literal() {
        let read = read_statement(RD_PRICE_LIST_ITEMS_ACTIVE).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT i.* FROM sales_price_list_items i JOIN sales_price_lists l ON l.id=i.price_list_id WHERE l.company_id=? AND l.status='active' AND (?::text IS NULL OR (i.price_list_id,i.ordinal)>(?,?)) ORDER BY i.price_list_id,i.ordinal LIMIT ?"
        );
    }

    #[test]
    fn notification_attempt_read_plan_is_holding_scoped_with_three_binds() {
        let read = read_statement(RD_NOTIFICATION_ATTEMPT).expect("read kind");
        let upper = read.sql.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT"), "{}", read.kind);
        assert!(!upper.contains("INSERT"));
        assert!(!upper.contains("UPDATE"));
        assert!(!upper.contains("DELETE"));
        assert_eq!(read.bind_count, 3);
        assert_eq!(read.sql.matches('?').count(), 3);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_NOTIFICATION_ATTEMPT));
    }

    #[test]
    fn notification_attempt_read_sql_matches_retired_typescript_literal() {
        let read = read_statement(RD_NOTIFICATION_ATTEMPT).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT attempt.id,attempt.source_hash,attempt.provider_message_id,authority.actor_id FROM sales_notification_execution_attempts attempt JOIN sales_notification_execution_authorizations authority ON authority.command_id=attempt.authorization_command_id AND authority.company_id=attempt.company_id AND authority.notification_id=attempt.notification_id WHERE attempt.notification_id=? AND attempt.company_id=? AND attempt.attempt=? AND attempt.state='unknown'"
        );
        assert_eq!(read.sql.len(), 456);
    }

    #[test]
    fn reconciliation_installed_read_plan_is_holding_scoped_with_no_binds() {
        let read = read_statement(RD_NOTIFICATION_RECONCILIATION_INSTALLED).expect("read kind");
        let upper = read.sql.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT"), "{}", read.kind);
        assert!(!upper.contains("INSERT"));
        assert!(!upper.contains("UPDATE"));
        assert!(!upper.contains("DELETE"));
        assert_eq!(read.bind_count, 0);
        assert_eq!(read.sql.matches('?').count(), 0);
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_NOTIFICATION_RECONCILIATION_INSTALLED));
    }

    #[test]
    fn reconciliation_installed_read_sql_matches_retired_typescript_literal() {
        let read = read_statement(RD_NOTIFICATION_RECONCILIATION_INSTALLED).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT to_regclass('sales_notification_reconciliations') IS NOT NULL installed"
        );
        assert_eq!(read.sql.len(), 78);
    }

    #[test]
    fn byId_read_is_allow_listed_and_byte_stable_wire_kind_retired() {
        assert_eq!(SQL_PRICING_LIST_BY_ID.len(), 59);
        assert_eq!(SQL_PRICING_LIST_BY_ID.matches('?').count(), 2);
        assert!(SQL_PRICING_LIST_BY_ID.starts_with("SELECT"));
        assert!(read_statement(RD_PRICING_LIST_BY_ID).is_none());
        assert!(!is_read(RD_PRICING_LIST_BY_ID));
    }

    #[test]
    fn byIdActive_read_is_allow_listed_and_byte_stable() {
        let read = read_statement(RD_PRICING_LIST_ACTIVE_BY_ID).expect("read kind");
        assert_eq!(read.kind, "sales_rd_pricing_list_active_by_id");
        assert_eq!(read.bind_count, 6);
        assert_eq!(read.sql.matches('?').count(), 6);
        assert_eq!(read.sql.len(), 501);
        assert!(read.sql.starts_with("SELECT"));
        assert!(read.sql.ends_with(" LIMIT 1"));
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_PRICING_LIST_ACTIVE_BY_ID));
    }

    #[test]
    fn active_read_is_allow_listed_and_byte_stable() {
        let read = read_statement(RD_PRICING_LIST_ACTIVE).expect("read kind");
        assert_eq!(read.kind, "sales_rd_pricing_list_active");
        assert_eq!(read.bind_count, 6);
        assert_eq!(read.sql.matches('?').count(), 6);
        assert_eq!(read.sql.len(), 577);
        assert!(read.sql.starts_with("SELECT"));
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_PRICING_LIST_ACTIVE));
    }

    #[test]
    fn items_read_is_a_retired_cfg_test_oracle() {
        assert_eq!(RD_PRICING_ITEMS_BY_LIST, "sales_rd_pricing_items_by_list");
        assert_eq!(SQL_PRICING_ITEMS_BY_LIST.matches('?').count(), 1);
        assert_eq!(SQL_PRICING_ITEMS_BY_LIST.len(), 58);
        assert!(SQL_PRICING_ITEMS_BY_LIST.starts_with("SELECT"));
        assert!(read_statement(RD_PRICING_ITEMS_BY_LIST).is_none());
        assert!(!is_read(RD_PRICING_ITEMS_BY_LIST));
    }

    #[test]
    fn items_by_list_products_read_is_allow_listed_and_byte_stable() {
        let read = read_statement(RD_PRICING_ITEMS_BY_LIST_PRODUCTS).expect("read kind");
        assert_eq!(read.kind, "sales_rd_pricing_items_by_list_products");
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), 2);
        assert_eq!(read.sql.len(), 127);
        assert!(
            read.sql
                .contains("product_id=ANY(string_to_array(?::text,','))")
        );
        assert!(read.sql.ends_with("ORDER BY ordinal,id"));
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_PRICING_ITEMS_BY_LIST_PRODUCTS));
    }

    #[test]
    fn followup_source_read_is_allow_listed_and_byte_stable() {
        let read = read_statement(RD_FOLLOWUP_SOURCE_FOLLOWUP).expect("read kind");
        assert_eq!(read.kind, "sales_rd_followup_source_followup");
        assert_eq!(read.bind_count, 6);
        assert_eq!(read.sql.matches('?').count(), 6);
        assert_eq!(read.sql.len(), 1066);
        assert!(
            read.sql
                .starts_with("SELECT id,company_id,branch_id,department_id")
        );
        assert!(
            read.sql
                .ends_with("AND (?::text IS NULL OR department_id=?)")
        );
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_FOLLOWUP_SOURCE_FOLLOWUP));
    }

    #[test]
    fn order_source_read_is_allow_listed_and_byte_stable() {
        let read = read_statement(RD_FOLLOWUP_SOURCE_ORDER).expect("read kind");
        assert_eq!(read.kind, "sales_rd_followup_source_order");
        assert_eq!(read.bind_count, 6);
        assert_eq!(read.sql.matches('?').count(), 6);
        assert_eq!(read.sql.len(), 815);
        assert!(
            read.sql
                .starts_with("SELECT id,company_id,branch_id,department_id")
        );
        assert!(
            read.sql
                .ends_with("AND (?::text IS NULL OR department_id=?)")
        );
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_FOLLOWUP_SOURCE_ORDER));
    }

    #[test]
    fn notification_source_dev_read_is_allow_listed_and_byte_stable() {
        let read = read_statement(RD_NOTIFICATION_SOURCE_DEV).expect("read kind");
        assert_eq!(read.kind, "sales_rd_notification_source_dev");
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('?').count(), 1);
        assert_eq!(read.sql.len(), 1438);
        assert!(read.sql.starts_with("SELECT n.*,delivery.department_id"));
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_NOTIFICATION_SOURCE_DEV));
    }

    #[test]
    fn notification_source_prod_read_is_allow_listed_and_byte_stable() {
        let read = read_statement(RD_NOTIFICATION_SOURCE_PROD).expect("read kind");
        assert_eq!(read.kind, "sales_rd_notification_source_prod");
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('?').count(), 1);
        assert_eq!(read.sql.len(), 1439);
        assert!(read.sql.starts_with("SELECT n.*,delivery.department_id"));
        assert_eq!(read.scope, "holding");
        assert!(is_read(RD_NOTIFICATION_SOURCE_PROD));
    }

    #[test]
    fn calendar_jsonb_member_fragment_is_allow_listed_and_byte_stable_wire_kind_retired() {
        assert_eq!(SQL_CALENDAR_JSONB_MEMBER.len(), 47);
        assert_eq!(SQL_CALENDAR_JSONB_MEMBER.matches('?').count(), 1);
        assert!(SQL_CALENDAR_JSONB_MEMBER.starts_with("IN"));
        assert!(read_statement(RD_CALENDAR_JSONB_MEMBER).is_none());
        assert!(!is_read(RD_CALENDAR_JSONB_MEMBER));
    }

    #[test]
    fn calendar_owner_member_fragment_is_allow_listed_and_byte_stable_wire_kind_retired() {
        assert_eq!(SQL_CALENDAR_OWNER_MEMBER.len(), 286);
        assert_eq!(SQL_CALENDAR_OWNER_MEMBER.matches('?').count(), 1);
        assert!(SQL_CALENDAR_OWNER_MEMBER.starts_with("IN"));
        assert!(read_statement(RD_CALENDAR_OWNER_MEMBER).is_none());
        assert!(!is_read(RD_CALENDAR_OWNER_MEMBER));
    }

    #[test]
    fn followup_orders_source_is_allow_listed_and_byte_stable_wire_kind_retired() {
        assert_eq!(SQL_FOLLOWUP_ORDERS.len(), 476);
        assert_eq!(SQL_FOLLOWUP_ORDERS.matches('?').count(), 0);
        assert!(SQL_FOLLOWUP_ORDERS.starts_with("SELECT actual.*,jsonb_build_array("));
        assert!(read_statement(RD_FOLLOWUP_ORDERS).is_none());
        assert!(!is_read(RD_FOLLOWUP_ORDERS));
    }

    #[test]
    fn purchase_projection_c_true_is_byte_stable_wire_kind_retired() {
        assert_eq!(SQL_PURCHASE_PROJECTION_C_READ.len(), 2920);
        assert_eq!(SQL_PURCHASE_PROJECTION_C_READ.matches('?').count(), 7);
        assert!(
            SQL_PURCHASE_PROJECTION_C_READ
                .starts_with("EXISTS(WITH followup_clock AS MATERIALIZED(")
        );
        assert!(read_statement(RD_PURCHASE_PROJECTION_C_READ).is_none());
        assert!(!is_read(RD_PURCHASE_PROJECTION_C_READ));
    }

    #[test]
    fn purchase_projection_c_false_is_byte_stable_wire_kind_retired() {
        assert_eq!(SQL_PURCHASE_PROJECTION_C_DENY.len(), 2921);
        assert_eq!(SQL_PURCHASE_PROJECTION_C_DENY.matches('?').count(), 7);
        assert!(
            SQL_PURCHASE_PROJECTION_C_DENY
                .starts_with("EXISTS(WITH followup_clock AS MATERIALIZED(")
        );
        assert!(read_statement(RD_PURCHASE_PROJECTION_C_DENY).is_none());
        assert!(!is_read(RD_PURCHASE_PROJECTION_C_DENY));
    }

    #[test]
    fn purchase_projection_followup_projection_true_is_byte_stable_wire_kind_retired() {
        assert_eq!(SQL_PURCHASE_PROJECTION_FP_READ.len(), 2956);
        assert_eq!(SQL_PURCHASE_PROJECTION_FP_READ.matches('?').count(), 7);
        assert!(
            SQL_PURCHASE_PROJECTION_FP_READ
                .starts_with("EXISTS(WITH followup_clock AS MATERIALIZED(")
        );
        assert!(read_statement(RD_PURCHASE_PROJECTION_FP_READ).is_none());
        assert!(!is_read(RD_PURCHASE_PROJECTION_FP_READ));
    }

    #[test]
    fn purchase_projection_followup_projection_false_is_byte_stable_wire_kind_retired() {
        assert_eq!(SQL_PURCHASE_PROJECTION_FP_DENY.len(), 2957);
        assert_eq!(SQL_PURCHASE_PROJECTION_FP_DENY.matches('?').count(), 7);
        assert!(
            SQL_PURCHASE_PROJECTION_FP_DENY
                .starts_with("EXISTS(WITH followup_clock AS MATERIALIZED(")
        );
        assert!(read_statement(RD_PURCHASE_PROJECTION_FP_DENY).is_none());
        assert!(!is_read(RD_PURCHASE_PROJECTION_FP_DENY));
    }

    #[test]
    fn followup_source_scope_reads_are_allow_listed_and_byte_stable() {
        let cases = [
            (
                RD_FOLLOWUP_SOURCE_SCOPE_RECORDS_READ,
                "sales_rd_followup_source_scope_records_read",
                3229,
                "EXISTS(SELECT 1 FROM customer_followups native WHERE native.id=workspace_records.id) OR EXISTS(SELECT 1 FROM customer_followups followup_projection WHERE followup_projection.id=workspace_records.id AND followup_projection.company_id=workspace_records.company_id AND ",
                SQL_PURCHASE_PROJECTION_FP_READ,
            ),
            (
                RD_FOLLOWUP_SOURCE_SCOPE_RECORDS_DENY,
                "sales_rd_followup_source_scope_records_deny",
                3230,
                "EXISTS(SELECT 1 FROM customer_followups native WHERE native.id=workspace_records.id) OR EXISTS(SELECT 1 FROM customer_followups followup_projection WHERE followup_projection.id=workspace_records.id AND followup_projection.company_id=workspace_records.company_id AND ",
                SQL_PURCHASE_PROJECTION_FP_DENY,
            ),
            (
                RD_FOLLOWUP_SOURCE_SCOPE_STAFF_READ,
                "sales_rd_followup_source_scope_staff_read",
                3306,
                "(staff_notifications.record_type='customer_followup' OR EXISTS(SELECT 1 FROM customer_followups native WHERE native.id=staff_notifications.record_id)) OR EXISTS(SELECT 1 FROM customer_followups followup_projection WHERE followup_projection.id=staff_notifications.record_id AND followup_projection.company_id=staff_notifications.company_id AND ",
                SQL_PURCHASE_PROJECTION_FP_READ,
            ),
            (
                RD_FOLLOWUP_SOURCE_SCOPE_STAFF_DENY,
                "sales_rd_followup_source_scope_staff_deny",
                3307,
                "(staff_notifications.record_type='customer_followup' OR EXISTS(SELECT 1 FROM customer_followups native WHERE native.id=staff_notifications.record_id)) OR EXISTS(SELECT 1 FROM customer_followups followup_projection WHERE followup_projection.id=staff_notifications.record_id AND followup_projection.company_id=staff_notifications.company_id AND ",
                SQL_PURCHASE_PROJECTION_FP_DENY,
            ),
            (
                RD_FOLLOWUP_SOURCE_SCOPE_INBOX_READ,
                "sales_rd_followup_source_scope_inbox_read",
                3234,
                "(e.source_type='customer_followup' OR EXISTS(SELECT 1 FROM customer_followups native WHERE native.id=e.source_id)) OR EXISTS(SELECT 1 FROM customer_followups followup_projection WHERE followup_projection.id=e.source_id AND followup_projection.company_id=e.company_id AND ",
                SQL_PURCHASE_PROJECTION_FP_READ,
            ),
            (
                RD_FOLLOWUP_SOURCE_SCOPE_INBOX_DENY,
                "sales_rd_followup_source_scope_inbox_deny",
                3235,
                "(e.source_type='customer_followup' OR EXISTS(SELECT 1 FROM customer_followups native WHERE native.id=e.source_id)) OR EXISTS(SELECT 1 FROM customer_followups followup_projection WHERE followup_projection.id=e.source_id AND followup_projection.company_id=e.company_id AND ",
                SQL_PURCHASE_PROJECTION_FP_DENY,
            ),
        ];
        for (constant, kind, len, fragment, projection) in cases {
            let read = read_statement(constant).expect("read kind");
            assert_eq!(read.kind, kind);
            assert_eq!(read.bind_count, 0);
            assert_eq!(read.sql.matches('?').count(), 7, "{kind}");
            assert_eq!(read.sql.len(), len, "{kind}");
            assert_eq!(read.sql, format!("(NOT {fragment}{projection}))"), "{kind}");
            assert_eq!(read.scope, "holding");
            assert!(is_read(constant));
        }
        assert!(!is_read("sales_rd_followup_source_scope_unknown"));
    }

    #[test]
    fn crm_assignment_plain_is_allow_listed_and_byte_stable_wire_kind_retired() {
        assert_eq!(SQL_CRM_ASSIGNMENT_PLAIN.len(), 149);
        assert_eq!(SQL_CRM_ASSIGNMENT_PLAIN.matches('?').count(), 1);
        assert!(SQL_CRM_ASSIGNMENT_PLAIN.starts_with("EXISTS(SELECT 1 FROM assignments"));
        assert!(read_statement(RD_CRM_ASSIGNMENT_PLAIN).is_none());
        assert!(!is_read(RD_CRM_ASSIGNMENT_PLAIN));
    }

    #[test]
    fn crm_assignment_aliased_is_allow_listed_and_byte_stable_wire_kind_retired() {
        assert_eq!(SQL_CRM_ASSIGNMENT_ALIASED.len(), 185);
        assert_eq!(SQL_CRM_ASSIGNMENT_ALIASED.matches('?').count(), 1);
        assert!(SQL_CRM_ASSIGNMENT_ALIASED.starts_with("EXISTS(SELECT 1 FROM assignments"));
        assert!(read_statement(RD_CRM_ASSIGNMENT_ALIASED).is_none());
        assert!(!is_read(RD_CRM_ASSIGNMENT_ALIASED));
    }

    #[test]
    fn package_settlement_sales_read_is_allow_listed_and_byte_stable() {
        let read = read_statement(RD_PACKAGE_SETTLEMENT_SALES).expect("read kind");
        assert_eq!(read.kind, "sales_rd_package_settlement_sales");
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('?').count(), 1);
        assert_eq!(read.sql.len(), 18424);
        assert!(read.sql.starts_with("WITH scope AS"));
        assert_eq!(read.scope, "holding");
        // S4 exemption shape: deliberately unbounded (no LIMIT
        // clause), ordered by (kind,id); only the caller-unit
        // transaction returns the complete set. A LIMIT here
        // requires the S3 in-transaction transport, never a cap.
        assert!(read.sql.ends_with("ORDER BY kind,id"));
        assert!(!read.sql.to_ascii_uppercase().contains("LIMIT"));
        assert!(is_read(RD_PACKAGE_SETTLEMENT_SALES));
    }

    #[test]
    fn package_settlement_ecommerce_read_is_allow_listed_and_byte_stable() {
        let read = read_statement(RD_PACKAGE_SETTLEMENT_ECOMMERCE).expect("read kind");
        assert_eq!(read.kind, "sales_rd_package_settlement_ecommerce");
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('?').count(), 1);
        assert_eq!(read.sql.len(), 26250);
        assert!(read.sql.starts_with("WITH scope AS"));
        assert_eq!(read.scope, "holding");
        // S4 exemption shape: deliberately unbounded (no LIMIT
        // clause), ordered by (kind,id); only the caller-unit
        // transaction returns the complete set. A LIMIT here
        // requires the S3 in-transaction transport, never a cap.
        assert!(read.sql.ends_with("ORDER BY kind,id"));
        assert!(!read.sql.to_ascii_uppercase().contains("LIMIT"));
        assert!(is_read(RD_PACKAGE_SETTLEMENT_ECOMMERCE));
    }

    #[test]
    fn owner_name_projection_is_allow_listed_and_byte_stable_wire_kind_retired() {
        assert_eq!(SQL_OWNER_NAME_PROJECTION.len(), 347);
        assert_eq!(SQL_OWNER_NAME_PROJECTION.matches('?').count(), 0);
        assert!(SQL_OWNER_NAME_PROJECTION.starts_with("(SELECT legal_name FROM ("));
        assert!(read_statement(RD_OWNER_NAME_PROJECTION).is_none());
        assert!(!is_read(RD_OWNER_NAME_PROJECTION));
    }

    #[test]
    fn clock_fragment_is_allow_listed_and_byte_stable_wire_kind_retired() {
        assert_eq!(SQL_CLOCK_NOW_MS.len(), 71);
        assert_eq!(SQL_CLOCK_NOW_MS.matches('?').count(), 0);
        assert!(SQL_CLOCK_NOW_MS.starts_with("SELECT"));
        assert!(read_statement(RD_CLOCK_NOW_MS).is_none());
        assert!(!is_read(RD_CLOCK_NOW_MS));
    }

    #[test]
    fn evidence_fragment_is_allow_listed_and_byte_stable_wire_kind_retired() {
        assert_eq!(SQL_FOLLOWUP_EVIDENCE_PREFIX.len(), 94);
        assert_eq!(SQL_FOLLOWUP_EVIDENCE_PREFIX.matches('?').count(), 0);
        assert!(SQL_FOLLOWUP_EVIDENCE_PREFIX.starts_with("SELECT"));
        assert!(read_statement(RD_FOLLOWUP_EVIDENCE_PREFIX).is_none());
        assert!(!is_read(RD_FOLLOWUP_EVIDENCE_PREFIX));
    }

    #[test]
    fn metric_fragment_is_allow_listed_and_byte_stable_wire_kind_retired() {
        assert_eq!(SQL_FOLLOWUP_METRIC_PREFIX.len(), 78);
        assert_eq!(SQL_FOLLOWUP_METRIC_PREFIX.matches('?').count(), 0);
        assert!(SQL_FOLLOWUP_METRIC_PREFIX.starts_with("SELECT"));
        assert!(read_statement(RD_FOLLOWUP_METRIC_PREFIX).is_none());
        assert!(!is_read(RD_FOLLOWUP_METRIC_PREFIX));
    }

    #[test]
    fn r18_tail_reads_are_allow_listed_and_bind_stable() {
        for (kind, binds) in [
            (RD_NOTIFICATION_SETTINGS, 1usize),
            (RD_NOTIFICATION_BY_FULFILLMENT, 1),
            (RD_FOLLOWUP_EVENTS, 4),
            (RD_FOLLOWUP_GUARD, 1),
            (RD_PRICING_SCOPE_READ, 4),
            (RD_PRICING_SCOPE_SALES, 4),
            (RD_FOLLOWUP_AUTHORITY, 6),
            (RD_METRIC_AUTHORITY, 7),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
        }
        assert!(
            read_statement(RD_NOTIFICATION_SETTINGS)
                .unwrap()
                .sql
                .contains("commerce_customer_notification_settings")
        );
        assert!(
            read_statement(RD_METRIC_AUTHORITY)
                .unwrap()
                .sql
                .contains("jsonb_build_array('crm'::text)")
        );
    }

    #[test]
    fn followup_list_reads_are_allow_listed_and_byte_stable() {
        for (kind, binds, len) in [
            (RD_FOLLOWUP_LIST_TRUE, 13usize, 3218usize),
            (RD_FOLLOWUP_LIST_PURCHASE_READ, 20usize, 6134usize),
            (RD_FOLLOWUP_LIST_PURCHASE_DENY, 20usize, 6135usize),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
            assert_eq!(read.sql.len(), len, "{kind}");
            assert!(read.sql.starts_with("SELECT c.*,(SELECT legal_name FROM ("));
            assert!(read.sql.ends_with("ORDER BY c.due_date,c.id LIMIT ?"));
            assert_eq!(read.scope, "holding");
            assert!(is_read(kind));
        }
        assert!(read_statement(RD_FOLLOWUP_LIST_TRUE)
            .unwrap()
            .sql
            .contains("AND TRUE AND (?::text IS NULL OR c.id=?)")
            || read_statement(RD_FOLLOWUP_LIST_TRUE)
                .unwrap()
                .sql
                .contains("WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND TRUE AND"));
        assert!(
            read_statement(RD_FOLLOWUP_LIST_PURCHASE_READ)
                .unwrap()
                .sql
                .contains("followup_native.company_id=c.company_id AND TRUE AND")
        );
        assert!(
            read_statement(RD_FOLLOWUP_LIST_PURCHASE_DENY)
                .unwrap()
                .sql
                .contains("followup_native.company_id=c.company_id AND FALSE AND")
        );
        for kind in [
            RD_FOLLOWUP_LIST_TRUE,
            RD_FOLLOWUP_LIST_PURCHASE_READ,
            RD_FOLLOWUP_LIST_PURCHASE_DENY,
        ] {
            assert!(
                read_statement(kind)
                    .unwrap()
                    .sql
                    .contains("(c.due_date>? OR (c.due_date=? AND c.id>?)) ORDER BY"),
                "{kind}"
            );
        }
    }

    #[test]
    fn customer_followups_reads_are_allow_listed_and_byte_stable() {
        for (kind, binds, len) in [
            (RD_CUSTOMER_FOLLOWUPS_TRUE, 6usize, 745usize),
            (RD_CUSTOMER_FOLLOWUPS_PURCHASE_READ, 13usize, 3661usize),
            (RD_CUSTOMER_FOLLOWUPS_PURCHASE_DENY, 13usize, 3662usize),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
            assert_eq!(read.sql.len(), len, "{kind}");
            assert!(read.sql.starts_with(
                "SELECT c.id,c.next_action,c.due_date,c.status,c.order_id,o.number order_number"
            ));
            assert!(read.sql.ends_with("ORDER BY c.due_date,c.id LIMIT 30"));
            assert_eq!(read.scope, "holding");
            assert!(is_read(kind));
        }
        assert!(
            read_statement(RD_CUSTOMER_FOLLOWUPS_TRUE)
                .unwrap()
                .sql
                .contains("AND TRUE AND o.party_id=?")
        );
        assert!(
            read_statement(RD_CUSTOMER_FOLLOWUPS_PURCHASE_READ)
                .unwrap()
                .sql
                .contains("followup_native.company_id=c.company_id AND TRUE AND")
        );
        assert!(
            read_statement(RD_CUSTOMER_FOLLOWUPS_PURCHASE_DENY)
                .unwrap()
                .sql
                .contains("followup_native.company_id=c.company_id AND FALSE AND")
        );
    }

    #[test]
    fn sales3_reads_are_allow_listed_and_byte_stable() {
        for (kind, binds, len) in [
            (RD_CUSTOMER_FOLLOWUP_HEADS_TRUE, 6usize, 786usize),
            (RD_CUSTOMER_FOLLOWUP_HEADS_PURCHASE_READ, 13, 3702),
            (RD_CUSTOMER_FOLLOWUP_HEADS_PURCHASE_DENY, 13, 3703),
            (RD_FOLLOWUP_FILTER_PURCHASE_READ_SALES, 13, 6715),
            (RD_FOLLOWUP_FILTER_PURCHASE_READ_NOSALES, 13, 6716),
            (RD_FOLLOWUP_FILTER_PURCHASE_DENY_SALES, 13, 6716),
            (RD_FOLLOWUP_FILTER_PURCHASE_DENY_NOSALES, 13, 6717),
            (RD_CALENDAR_FOLLOWUPS_TRUE, 19, 1639),
            (RD_CALENDAR_FOLLOWUPS_PURCHASE_READ, 26, 4555),
            (RD_CALENDAR_FOLLOWUPS_PURCHASE_DENY, 26, 4556),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
            assert_eq!(read.sql.len(), len, "{kind}");
            assert!(read.sql.starts_with("SELECT"), "{kind}");
            assert_eq!(read.scope, "holding");
            assert!(is_read(kind));
        }
        assert!(
            read_statement(RD_CUSTOMER_FOLLOWUP_HEADS_TRUE)
                .unwrap()
                .sql
                .starts_with("SELECT DISTINCT ON (o.party_id) o.party_id,c.id")
        );
        assert!(
            read_statement(RD_CUSTOMER_FOLLOWUP_HEADS_TRUE)
                .unwrap()
                .sql
                .contains("o.party_id = ANY(string_to_array(?::text,',')) AND c.status='open'")
        );
        assert!(
            read_statement(RD_FOLLOWUP_FILTER_PURCHASE_READ_SALES)
                .unwrap()
                .sql
                .contains("native.order_kind,TRUE AND EXISTS(SELECT 1 FROM assignments g")
        );
        assert!(
            read_statement(RD_FOLLOWUP_FILTER_PURCHASE_READ_NOSALES)
                .unwrap()
                .sql
                .contains("native.order_kind,FALSE AND EXISTS(SELECT 1 FROM assignments g")
        );
        assert!(
            read_statement(RD_FOLLOWUP_FILTER_PURCHASE_READ_SALES)
                .unwrap()
                .sql
                .contains("c.id = ANY(string_to_array(?::text,','))")
        );
        assert!(
            read_statement(RD_CALENDAR_FOLLOWUPS_TRUE)
                .unwrap()
                .sql
                .starts_with("SELECT c.*,o.branch_id,o.department_id,(SELECT legal_name FROM (")
        );
        assert!(
            read_statement(RD_CALENDAR_FOLLOWUPS_PURCHASE_READ)
                .unwrap()
                .sql
                .contains("followup_native.company_id=c.company_id AND TRUE AND")
        );
        assert!(
            read_statement(RD_CALENDAR_FOLLOWUPS_PURCHASE_DENY)
                .unwrap()
                .sql
                .contains("followup_native.company_id=c.company_id AND FALSE AND")
        );
    }

    #[test]
    fn followup_evidence_reads_are_allow_listed_and_byte_stable() {
        for (kind, binds, len) in [
            (RD_FOLLOWUP_EVIDENCE_TRUE, 9usize, 1167usize),
            (RD_FOLLOWUP_EVIDENCE_PURCHASE_READ, 16, 4083),
            (RD_FOLLOWUP_EVIDENCE_PURCHASE_DENY, 16, 4084),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
            assert_eq!(read.sql.len(), len, "{kind}");
            assert!(read
                .sql
                .starts_with("SELECT c.id,c.order_id,c.next_action,c.due_date,c.status,c.version,o.number order_number FROM customer_followups c"));
            assert!(
                read.sql
                    .ends_with("c.due_date BETWEEN ? AND ? AND c.due_date<? LIMIT 1")
            );
            assert_eq!(read.scope, "holding");
            assert!(is_read(kind));
        }
        assert!(
            read_statement(RD_FOLLOWUP_EVIDENCE_TRUE)
                .unwrap()
                .sql
                .contains("AND TRUE AND c.id=?")
        );
        assert!(
            read_statement(RD_FOLLOWUP_EVIDENCE_PURCHASE_READ)
                .unwrap()
                .sql
                .contains("followup_native.company_id=c.company_id AND TRUE AND")
        );
        assert!(
            read_statement(RD_FOLLOWUP_EVIDENCE_PURCHASE_DENY)
                .unwrap()
                .sql
                .contains("followup_native.company_id=c.company_id AND FALSE AND")
        );
    }

    #[test]
    fn executive_search_reads_are_allow_listed_and_byte_stable() {
        for (kind, binds, len) in [
            (RD_EXECUTIVE_SEARCH_PROJECTION, 9, 1459),
            (RD_EXECUTIVE_SEARCH_PROJECTION_CURSOR, 12, 1507),
            (RD_EXECUTIVE_SEARCH_PROJECTION_QUERY, 12, 1598),
            (RD_EXECUTIVE_SEARCH_PROJECTION_QUERY_CURSOR, 15, 1646),
            (RD_EXECUTIVE_SEARCH_SOURCE, 13, 3828),
            (RD_EXECUTIVE_SEARCH_SOURCE_CURSOR, 16, 3876),
            (RD_EXECUTIVE_SEARCH_SOURCE_QUERY, 16, 3967),
            (RD_EXECUTIVE_SEARCH_SOURCE_QUERY_CURSOR, 19, 4015),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('?').count(), binds, "{kind}");
            assert_eq!(read.sql.len(), len, "{kind}");
            assert!(read.sql.starts_with("SELECT c.id,c.order_id,c.next_action,c.due_date,c.status,c.version,o.number order_number FROM ("));
            assert!(read.sql.ends_with("ORDER BY c.due_date,c.id LIMIT ?"));
            assert_eq!(read.scope, "holding");
            assert!(is_read(kind));
        }
        assert!(
            read_statement(RD_EXECUTIVE_SEARCH_PROJECTION)
                .unwrap()
                .sql
                .contains("FROM (SELECT followup.*")
        );
        assert!(
            read_statement(RD_EXECUTIVE_SEARCH_SOURCE)
                .unwrap()
                .sql
                .contains("FROM (WITH sales_metric_clock")
        );
        assert!(
            read_statement(RD_EXECUTIVE_SEARCH_PROJECTION_QUERY)
                .unwrap()
                .sql
                .contains("(position(lower(?) in lower(c.next_action))>0")
        );
        assert!(
            read_statement(RD_EXECUTIVE_SEARCH_PROJECTION_CURSOR)
                .unwrap()
                .sql
                .contains("(c.due_date>? OR (c.due_date=? AND c.id>?)) ORDER BY")
        );
        assert!(
            read_statement(RD_EXECUTIVE_SEARCH_SOURCE_QUERY_CURSOR)
                .unwrap()
                .sql
                .contains("position(lower(?) in lower(c.due_date))>0) AND (c.due_date>?")
        );
    }

    #[test]
    fn only_owner_read_kinds_are_registered() {
        assert_eq!(READS.len(), 55);
        assert!(READS.iter().all(|read| is_read(read.kind)));
        assert!(read_statement(RD_PRICING_LIST_BY_ID).is_none());
        assert!(read_statement(RD_CALENDAR_JSONB_MEMBER).is_none());
        assert!(read_statement(RD_CALENDAR_OWNER_MEMBER).is_none());
        assert!(read_statement(RD_FOLLOWUP_ORDERS).is_none());
        assert!(read_statement(RD_PURCHASE_PROJECTION_C_READ).is_none());
        assert!(read_statement(RD_PURCHASE_PROJECTION_C_DENY).is_none());
        assert!(read_statement(RD_PURCHASE_PROJECTION_FP_READ).is_none());
        assert!(read_statement(RD_PURCHASE_PROJECTION_FP_DENY).is_none());
        assert!(read_statement(RD_CRM_ASSIGNMENT_PLAIN).is_none());
        assert!(read_statement(RD_CRM_ASSIGNMENT_ALIASED).is_none());
        assert!(read_statement(RD_OWNER_NAME_PROJECTION).is_none());
        assert!(read_statement(RD_CLOCK_NOW_MS).is_none());
        assert!(read_statement(RD_FOLLOWUP_EVIDENCE_PREFIX).is_none());
        assert!(read_statement(RD_FOLLOWUP_METRIC_PREFIX).is_none());
        assert!(read_statement(RD_PRICING_ITEMS_BY_LIST).is_none());
        assert!(!is_read("sales_price_lists"));
        assert!(!is_read("SELECT 1"));
    }
}
