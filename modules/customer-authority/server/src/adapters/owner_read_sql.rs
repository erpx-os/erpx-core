//! Owner-owned caller-unit read plans for Customer Authority. The SQL is the
//! native authority: it was copied from the retired TypeScript read literal
//! with the exact positional payloads. Statements are written with `$1..$n`
//! placeholders; the mounted customer-access `command-plan` route resolves the
//! allow-listed kind, converts them to the caller's `?` dialect and returns the
//! statement. The TypeScript caller prepares and executes it on its own
//! already-open unit. No SQL is accepted from the wire and no TypeScript
//! mirror remains for these reads.
//!
//! Reads carry no receipt/audit/outbox ledger: the caller executes them on the
//! same unit as the surrounding command, so they observe uncommitted effects.

/// A planned owner read. `kind` is the allow-listed discriminator, `sql` the
/// exact statement the retired owner literal bound, and `bind_count` the
/// positional argument count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeReadStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

/// Native successor of the TypeScript `sales-review-counts` read. The owner
/// plans the literal; the caller binds `[companyId, companyId, companyId,
/// branchId, branchId, departmentId, departmentId]` on its open unit.
pub const RD_SALES_REVIEW_COUNTS: &str = "customer_authority_rd_sales_review_counts";

/// The closed commerce order projection is inlined verbatim from the owner
/// projection contract so the planned statement is byte-equal to the retired
/// TypeScript statement.
const SQL_RD_SALES_REVIEW_COUNTS: &str = concat!(
    "SELECT 'identity' kind,COUNT(*) count FROM customer_identity_changes WHERE company_id=$1 AND status='pending' ",
    "UNION ALL SELECT 'duplicates',COUNT(*) FROM customer_duplicate_reviews WHERE company_id=$2 AND status='pending' ",
    "UNION ALL SELECT 'access',COUNT(*) FROM customer_access_bindings b JOIN (",
    "SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",",
    "\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",",
    "\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",",
    "\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders",
    ") o ON o.id=b.order_id AND o.company_id=b.company_id ",
    "WHERE o.company_id=$3 AND ($4::text IS NULL OR o.branch_id=$5) AND ($6::text IS NULL OR o.department_id=$7) AND b.status='pending'",
);

const READ_SALES_REVIEW_COUNTS: NativeReadStatement = NativeReadStatement {
    kind: RD_SALES_REVIEW_COUNTS,
    sql: SQL_RD_SALES_REVIEW_COUNTS,
    bind_count: 7,
};

/// Native successor of the TypeScript `identity.ts` change-history read. The
/// owner plans the literal; the caller binds `[changeId]` on its open unit.
pub const RD_IDENTITY_CHANGE_HISTORY: &str = "customer_authority_rd_identity_change_history";

const SQL_RD_IDENTITY_CHANGE_HISTORY: &str =
    "SELECT * FROM customer_identity_change_events WHERE change_id=$1 ORDER BY version";

const READ_IDENTITY_CHANGE_HISTORY: NativeReadStatement = NativeReadStatement {
    kind: RD_IDENTITY_CHANGE_HISTORY,
    sql: SQL_RD_IDENTITY_CHANGE_HISTORY,
    bind_count: 1,
};

/// Native successor of the TypeScript `duplicates.ts` review-history read.
pub const RD_DUPLICATE_REVIEW_HISTORY: &str = "customer_authority_rd_duplicate_review_history";

const SQL_RD_DUPLICATE_REVIEW_HISTORY: &str =
    "SELECT * FROM customer_duplicate_events WHERE review_id=$1 ORDER BY version";

const READ_DUPLICATE_REVIEW_HISTORY: NativeReadStatement = NativeReadStatement {
    kind: RD_DUPLICATE_REVIEW_HISTORY,
    sql: SQL_RD_DUPLICATE_REVIEW_HISTORY,
    bind_count: 1,
};

/// Native successors of the TypeScript customer-access history reads. The
/// owner plans the literal; the caller binds `[bindingId]` on its open unit.
pub const RD_ACCESS_EVENTS: &str = "customer_authority_rd_access_events";
pub const RD_ACCESS_READS: &str = "customer_authority_rd_access_reads";

const SQL_RD_ACCESS_EVENTS: &str = "SELECT version,action,actor_id,reason,created_at FROM customer_access_events WHERE binding_id=$1 ORDER BY version";

const SQL_RD_ACCESS_READS: &str = "SELECT binding_version,user_id,read_at,projection_version FROM customer_access_reads WHERE binding_id=$1 ORDER BY read_at DESC LIMIT 100";

const READ_ACCESS_EVENTS: NativeReadStatement = NativeReadStatement {
    kind: RD_ACCESS_EVENTS,
    sql: SQL_RD_ACCESS_EVENTS,
    bind_count: 1,
};

const READ_ACCESS_READS: NativeReadStatement = NativeReadStatement {
    kind: RD_ACCESS_READS,
    sql: SQL_RD_ACCESS_READS,
    bind_count: 1,
};

/// Native successor of the TypeScript `access.ts` bound-identity existence
/// read. The owner plans the literal; the caller binds `[bindingId]` on its
/// open unit and treats any row as "an identity is already bound".
pub const RD_ACCESS_IDENTITIES: &str = "customer_authority_rd_access_identities";

const SQL_RD_ACCESS_IDENTITIES: &str =
    "SELECT 1 FROM customer_access_identities WHERE binding_id=$1";

const READ_ACCESS_IDENTITIES: NativeReadStatement = NativeReadStatement {
    kind: RD_ACCESS_IDENTITIES,
    sql: SQL_RD_ACCESS_IDENTITIES,
    bind_count: 1,
};

/// Native successor of the TypeScript `executive-metric-projections.ts`
/// pending duplicate-review metric count. The owner plans the literal; the
/// caller binds `[companyId]` on its own unit and reuses the exact planned
/// statement for executive source drill-down. It is a distinct owner-local
/// count read, not the duplicate review-history event read.
pub const RD_DUPLICATE_REVIEWS_PENDING: &str = "customer_authority_rd_duplicate_reviews_pending";

const SQL_RD_DUPLICATE_REVIEWS_PENDING: &str = "SELECT 'Pending reviews' label,count(*)::text value FROM customer_duplicate_reviews WHERE company_id=$1 AND status='pending'";

const READ_DUPLICATE_REVIEWS_PENDING: NativeReadStatement = NativeReadStatement {
    kind: RD_DUPLICATE_REVIEWS_PENDING,
    sql: SQL_RD_DUPLICATE_REVIEWS_PENDING,
    bind_count: 1,
};

/// Native successors of the TypeScript `executive-metric-projections.ts`
/// identity-change-events breakdown. The owner plans the literal; the caller
/// binds `[companyId, from, to]` on its own unit and reuses the exact planned
/// statement for executive source drill-down. The month/default and action
/// breakdowns are distinct owner-local fixed statements; no TypeScript mirror
/// remains for either.
pub const RD_IDENTITY_CHANGE_EVENTS_MONTH: &str =
    "customer_authority_rd_identity_change_events_month";
pub const RD_IDENTITY_CHANGE_EVENTS_ACTION: &str =
    "customer_authority_rd_identity_change_events_action";

const SQL_RD_IDENTITY_CHANGE_EVENTS_MONTH: &str = concat!(
    "SELECT to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value ",
    "FROM customer_identity_change_events e JOIN customer_identity_changes c ON c.id=e.change_id ",
    "WHERE c.company_id=$1 AND e.created_at>=$2 AND e.created_at<$3 GROUP BY 1 ORDER BY 1",
);

const SQL_RD_IDENTITY_CHANGE_EVENTS_ACTION: &str = concat!(
    "SELECT e.action label,count(*)::text value ",
    "FROM customer_identity_change_events e JOIN customer_identity_changes c ON c.id=e.change_id ",
    "WHERE c.company_id=$1 AND e.created_at>=$2 AND e.created_at<$3 GROUP BY 1 ORDER BY 1",
);

const READ_IDENTITY_CHANGE_EVENTS_MONTH: NativeReadStatement = NativeReadStatement {
    kind: RD_IDENTITY_CHANGE_EVENTS_MONTH,
    sql: SQL_RD_IDENTITY_CHANGE_EVENTS_MONTH,
    bind_count: 3,
};

const READ_IDENTITY_CHANGE_EVENTS_ACTION: NativeReadStatement = NativeReadStatement {
    kind: RD_IDENTITY_CHANGE_EVENTS_ACTION,
    sql: SQL_RD_IDENTITY_CHANGE_EVENTS_ACTION,
    bind_count: 3,
};

/// Native successor of the TypeScript `access.ts` sources read: confirmed or
/// converted sales/quote orders joined to their customer party. The caller
/// binds `[companyId, branchId, branchId, departmentId, departmentId]` on its
/// own unit. Both closed owner-owned source projections are inlined verbatim.
pub const RD_ACCESS_SOURCES: &str = "customer_authority_rd_access_sources";

const SQL_RD_ACCESS_SOURCES: &str = concat!(
    "SELECT o.id,o.number,o.version,p.name FROM (",
    "SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",",
    "\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",",
    "\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",",
    "\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",",
    "\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders",
    ") o JOIN (",
    "SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",",
    "\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",",
    "\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",",
    "\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties",
    ") p ON p.id=o.party_id AND p.company_id=o.company_id ",
    "WHERE o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$3) ",
    "AND ($4::text IS NULL OR o.department_id=$5) ",
    "AND o.kind IN ('sales','quote') ",
    "AND o.state IN ('confirmed','converted','partially_fulfilled','fulfilled') ",
    "ORDER BY o.updated_at DESC LIMIT 250"
);

const READ_ACCESS_SOURCES: NativeReadStatement = NativeReadStatement {
    kind: RD_ACCESS_SOURCES,
    sql: SQL_RD_ACCESS_SOURCES,
    bind_count: 5,
};

/// Closed commerce order projection reused verbatim by the portal reads. The
/// owner inlines it at plan time; no caller supplies a projection.
macro_rules! commerce_orders {
    () => {
        "SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders"
    };
}

/// Native successors of the TypeScript portal purchase witness. Staff reads
/// bind `[targetId, companyId, branchId, branchId, departmentId,
/// departmentId]`; external reads bind `[userId, email, targetId, companyId,
/// email]` and keep the approved, unexpired, identity-bound policy.
pub const RD_PORTAL_PURCHASE_WITNESS_STAFF: &str =
    "customer_authority_rd_portal_purchase_witness_staff";
pub const RD_PORTAL_PURCHASE_WITNESS_EXTERNAL: &str =
    "customer_authority_rd_portal_purchase_witness_external";

const SQL_RD_PORTAL_PURCHASE_WITNESS_STAFF: &str = concat!(
    "SELECT jsonb_build_array(to_jsonb(b)-'version'-'updated_at',o.id,o.company_id,o.branch_id,o.department_id,o.kind,o.party_id,o.version,o.state)::text witness ",
    " FROM customer_access_bindings b JOIN (",
    commerce_orders!(),
    ") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id AND o.kind IN ('sales','quote') ",
    " WHERE b.id=$1 AND b.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$4) AND ($5::text IS NULL OR o.department_id=$6)",
);

const SQL_RD_PORTAL_PURCHASE_WITNESS_EXTERNAL: &str = concat!(
    "SELECT jsonb_build_array(to_jsonb(b)-'version'-'updated_at',o.id,o.company_id,o.branch_id,o.department_id,o.kind,o.party_id,o.version,o.state,i.binding_id,i.user_id,i.email,i.bound_at)::text witness ",
    " FROM customer_access_bindings b JOIN (",
    commerce_orders!(),
    ") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id AND o.kind IN ('sales','quote') AND o.state IN ('confirmed','converted','partially_fulfilled','fulfilled') ",
    " JOIN customer_access_identities i ON i.binding_id=b.id AND i.user_id=$1 AND i.email=$2 ",
    " WHERE b.id=$3 AND b.company_id=$4 AND b.status='approved' AND b.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND b.email=$5",
);

const READ_PORTAL_PURCHASE_WITNESS_STAFF: NativeReadStatement = NativeReadStatement {
    kind: RD_PORTAL_PURCHASE_WITNESS_STAFF,
    sql: SQL_RD_PORTAL_PURCHASE_WITNESS_STAFF,
    bind_count: 6,
};

const READ_PORTAL_PURCHASE_WITNESS_EXTERNAL: NativeReadStatement = NativeReadStatement {
    kind: RD_PORTAL_PURCHASE_WITNESS_EXTERNAL,
    sql: SQL_RD_PORTAL_PURCHASE_WITNESS_EXTERNAL,
    bind_count: 5,
};

/// Native successor of the TypeScript portal attachment source witness. The
/// caller binds `[bindingId, companyId]` and receives the closed binding/order/
/// identity image.
pub const RD_PORTAL_ATTACHMENT_WITNESS: &str = "customer_authority_rd_portal_attachment_witness";

const SQL_RD_PORTAL_ATTACHMENT_WITNESS: &str = concat!(
    "SELECT jsonb_build_object('binding',to_jsonb(b),'order',to_jsonb(o),\n",
    " 'identities',(SELECT jsonb_agg(to_jsonb(i) ORDER BY i.user_id) FROM customer_access_identities i WHERE i.binding_id=b.id))::text image\n",
    " FROM customer_access_bindings b JOIN (",
    commerce_orders!(),
    ") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id AND o.kind IN ('sales','quote')\n",
    " WHERE b.id=$1 AND b.company_id=$2",
);

const READ_PORTAL_ATTACHMENT_WITNESS: NativeReadStatement = NativeReadStatement {
    kind: RD_PORTAL_ATTACHMENT_WITNESS,
    sql: SQL_RD_PORTAL_ATTACHMENT_WITNESS,
    bind_count: 2,
};

/// Native successor of the TypeScript portal attachment staff authority read.
/// The caller binds `[assignmentId, userId, role, assignmentId, userId, role,
/// targetId, companyId]` and treats any truthy `allowed` as current staff
/// authority over the actual binding/order scope.
pub const RD_PORTAL_ATTACHMENT_STAFF_AUTHORITY: &str =
    "customer_authority_rd_portal_attachment_staff_authority";

const SQL_RD_PORTAL_ATTACHMENT_STAFF_AUTHORITY: &str = concat!(
    "SELECT (SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=portal_file_staff.company_id\n",
    "    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
    "    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
    "    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n",
    "    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=portal_file_staff.branch_id OR g.scope_kind='department' AND g.scope_node_id=portal_file_staff.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=portal_file_staff.company_id\n",
    "    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
    "    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
    "    AND iam_role_allows(g.role,g.company_id,'support.read')\n",
    "    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=portal_file_staff.branch_id OR g.scope_kind='department' AND g.scope_node_id=portal_file_staff.department_id))) FROM (SELECT o.company_id,o.branch_id,o.department_id FROM customer_access_bindings b JOIN (",
    commerce_orders!(),
    ") o ON o.id=b.order_id AND o.company_id=b.company_id WHERE b.id=$7 AND b.company_id=$8) portal_file_staff) allowed",
);

const READ_PORTAL_ATTACHMENT_STAFF_AUTHORITY: NativeReadStatement = NativeReadStatement {
    kind: RD_PORTAL_ATTACHMENT_STAFF_AUTHORITY,
    sql: SQL_RD_PORTAL_ATTACHMENT_STAFF_AUTHORITY,
    bind_count: 8,
};

/// Native successor of the TypeScript portal purchase source. The caller binds
/// `[bindingId, companyId, branchId, branchId, departmentId, departmentId]`.
pub const RD_PORTAL_PURCHASE_SOURCE: &str = "customer_authority_rd_portal_purchase_source";

const SQL_RD_PORTAL_PURCHASE_SOURCE: &str = concat!(
    "SELECT b.id,b.company_id,o.branch_id,o.department_id,b.created_by,b.version,o.state source_state,\n",
    "  jsonb_build_array(b.id,b.company_id,b.order_id,b.customer_id,b.email,o.id,o.company_id,o.branch_id,o.department_id,o.kind,o.party_id,o.state)::text identity,\n",
    "  jsonb_build_array(to_jsonb(b),o.id,o.company_id,o.branch_id,o.department_id,o.kind,o.party_id,o.state)::text image\n",
    " FROM customer_access_bindings b JOIN (",
    commerce_orders!(),
    ") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id AND o.kind IN ('quote','sales') WHERE b.id=$1 AND b.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$4) AND ($5::text IS NULL OR o.department_id=$6)",
);

const READ_PORTAL_PURCHASE_SOURCE: NativeReadStatement = NativeReadStatement {
    kind: RD_PORTAL_PURCHASE_SOURCE,
    sql: SQL_RD_PORTAL_PURCHASE_SOURCE,
    bind_count: 6,
};

/// Native successor of the TypeScript portal access binding scope. The caller
/// binds `[userId, email, bindingId, email, now]` and separately proves the
/// portal purchase entitlement through `CA_RD_PORTAL_PURCHASE_*`.
pub const RD_PORTAL_BINDING_SCOPE: &str = "customer_authority_rd_portal_binding_scope";

const SQL_RD_PORTAL_BINDING_SCOPE: &str = concat!(
    "SELECT b.id,b.company_id,o.branch_id,o.department_id,b.version\n",
    "    FROM customer_access_bindings b\n",
    "    JOIN (",
    commerce_orders!(),
    ") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id\n",
    "    JOIN customer_access_identities i ON i.binding_id=b.id AND i.user_id=$1 AND i.email=$2\n",
    "    WHERE b.id=$3 AND b.email=$4 AND b.status='approved' AND b.expires_at>$5\n",
    "      AND o.kind IN ('sales','quote') AND o.state IN ('confirmed','converted','partially_fulfilled','fulfilled')",
);

const READ_PORTAL_BINDING_SCOPE: NativeReadStatement = NativeReadStatement {
    kind: RD_PORTAL_BINDING_SCOPE,
    sql: SQL_RD_PORTAL_BINDING_SCOPE,
    bind_count: 5,
};

/// Native successors of the TypeScript portal attachment binding facts. Staff
/// bind `[bindingId, companyId]`; external bind `[userId, email, bindingId,
/// companyId, now]`. The purchase entitlement is a separate fixed read.
pub const RD_PORTAL_BINDING_FACTS_STAFF: &str = "customer_authority_rd_portal_binding_facts_staff";
pub const RD_PORTAL_BINDING_FACTS_EXTERNAL: &str =
    "customer_authority_rd_portal_binding_facts_external";

const SQL_RD_PORTAL_BINDING_FACTS_STAFF: &str = concat!(
    "SELECT b.company_id,o.branch_id,o.department_id,b.version\n",
    "    FROM customer_access_bindings b\n",
    "    JOIN (",
    commerce_orders!(),
    ") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id\n",
    "    WHERE b.id=$1 AND b.company_id=$2\n",
    "      AND o.kind IN ('sales','quote')",
);

const SQL_RD_PORTAL_BINDING_FACTS_EXTERNAL: &str = concat!(
    "SELECT b.company_id,o.branch_id,o.department_id,b.version\n",
    "    FROM customer_access_bindings b\n",
    "    JOIN (",
    commerce_orders!(),
    ") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id\n",
    "    JOIN customer_access_identities i ON i.binding_id=b.id AND i.user_id=$1 AND i.email=$2\n",
    "    WHERE b.id=$3 AND b.company_id=$4 AND b.status='approved' AND b.expires_at>$5\n",
    "      AND o.kind IN ('sales','quote') AND o.state IN ('confirmed','converted','partially_fulfilled','fulfilled')",
);

const READ_PORTAL_BINDING_FACTS_STAFF: NativeReadStatement = NativeReadStatement {
    kind: RD_PORTAL_BINDING_FACTS_STAFF,
    sql: SQL_RD_PORTAL_BINDING_FACTS_STAFF,
    bind_count: 2,
};

const READ_PORTAL_BINDING_FACTS_EXTERNAL: NativeReadStatement = NativeReadStatement {
    kind: RD_PORTAL_BINDING_FACTS_EXTERNAL,
    sql: SQL_RD_PORTAL_BINDING_FACTS_EXTERNAL,
    bind_count: 5,
};

/// Native successor of the shared portal binding-identity current probe. The
/// caller binds `[bindingId, companyId, userId, email, email]`.
pub const RD_PORTAL_IDENTITY_CURRENT: &str = "customer_authority_rd_portal_identity_current";

const SQL_RD_PORTAL_IDENTITY_CURRENT: &str = "SELECT 1 FROM customer_access_bindings binding JOIN customer_access_identities identity ON identity.binding_id=binding.id WHERE binding.id=$1 AND binding.company_id=$2 AND binding.status='approved' AND binding.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND identity.user_id=$3 AND identity.email=$4 AND binding.email=$5";

const READ_PORTAL_IDENTITY_CURRENT: NativeReadStatement = NativeReadStatement {
    kind: RD_PORTAL_IDENTITY_CURRENT,
    sql: SQL_RD_PORTAL_IDENTITY_CURRENT,
    bind_count: 5,
};

/// Fixed portal purchase entitlements. The owner plans the exact capability
/// predicate per purpose; callers bind `[companyId]` on their open unit. The
/// scheduled release gate stays a separate owner read so environment release
/// policy is never copied into the native SQL.
pub const RD_PORTAL_PURCHASE_HISTORY: &str = "customer_authority_rd_portal_purchase_history";
pub const RD_PORTAL_PURCHASE_SETTLE_EXISTING: &str =
    "customer_authority_rd_portal_purchase_settle_existing";
pub const RD_PORTAL_PURCHASE_NEW_WORK: &str = "customer_authority_rd_portal_purchase_new_work";

macro_rules! portal_purchase_head {
    () => {
        "SELECT EXISTS(WITH portal_purchase_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms),portal_purchase_scope AS MATERIALIZED(SELECT $1::text company_id) SELECT 1 FROM portal_purchase_clock,portal_purchase_scope WHERE "
    };
}

const SQL_PORTAL_PURCHASE_HISTORY: &str = concat!(
    portal_purchase_head!(),
    "((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=portal_purchase_scope.company_id AND starts_at<=portal_purchase_clock.now_ms AND state<>'inactive'\n",
    "      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=portal_purchase_scope.company_id AND retained_at<=portal_purchase_clock.now_ms\n",
    "        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales-portal' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=portal_purchase_scope.company_id AND starts_at<=portal_purchase_clock.now_ms AND state<>'inactive'\n",
    "      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=portal_purchase_scope.company_id AND retained_at<=portal_purchase_clock.now_ms\n",
    "        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='sales' AND parent.package_version IN (1))))) allowed",
);

const SQL_PORTAL_PURCHASE_SETTLE_EXISTING: &str = concat!(
    portal_purchase_head!(),
    "((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=portal_purchase_scope.company_id AND purchase.package_id='sales-portal' AND purchase.package_version=1 AND purchase.starts_at<=portal_purchase_clock.now_ms AND purchase.state<>'inactive') AND EXISTS(SELECT 1 FROM company_package_grants parent WHERE parent.company_id=portal_purchase_scope.company_id AND parent.package_id='sales' AND parent.package_version IN (1) AND parent.starts_at<=portal_purchase_clock.now_ms AND parent.state<>'inactive')))) allowed",
);

const SQL_PORTAL_PURCHASE_NEW_WORK: &str = concat!(
    portal_purchase_head!(),
    "((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=portal_purchase_scope.company_id AND purchase.package_id='sales-portal' AND purchase.package_version=1 AND purchase.starts_at<=portal_purchase_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>portal_purchase_clock.now_ms)) AND EXISTS(SELECT 1 FROM company_package_grants parent WHERE parent.company_id=portal_purchase_scope.company_id AND parent.package_id='sales' AND parent.package_version IN (1) AND parent.starts_at<=portal_purchase_clock.now_ms AND parent.state='active' AND (parent.ends_at IS NULL OR parent.ends_at>portal_purchase_clock.now_ms))))) allowed",
);

const READ_PORTAL_PURCHASE_HISTORY: NativeReadStatement = NativeReadStatement {
    kind: RD_PORTAL_PURCHASE_HISTORY,
    sql: SQL_PORTAL_PURCHASE_HISTORY,
    bind_count: 1,
};

const READ_PORTAL_PURCHASE_SETTLE_EXISTING: NativeReadStatement = NativeReadStatement {
    kind: RD_PORTAL_PURCHASE_SETTLE_EXISTING,
    sql: SQL_PORTAL_PURCHASE_SETTLE_EXISTING,
    bind_count: 1,
};

const READ_PORTAL_PURCHASE_NEW_WORK: NativeReadStatement = NativeReadStatement {
    kind: RD_PORTAL_PURCHASE_NEW_WORK,
    sql: SQL_PORTAL_PURCHASE_NEW_WORK,
    bind_count: 1,
};

/// Native successor of the TypeScript Files-link withdraw scope. The caller
/// binds `[linkId, companyId, targetType]`.
pub const RD_PORTAL_WITHDRAW_LINK: &str = "customer_authority_rd_portal_withdraw_link";

const SQL_RD_PORTAL_WITHDRAW_LINK: &str = "SELECT s.id set_id,s.company_id,s.target_id binding_id FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$1 AND s.company_id=$2 AND s.target_type=$3";

const READ_PORTAL_WITHDRAW_LINK: NativeReadStatement = NativeReadStatement {
    kind: RD_PORTAL_WITHDRAW_LINK,
    sql: SQL_RD_PORTAL_WITHDRAW_LINK,
    bind_count: 3,
};

/// Native successor of the TypeScript `package-obligations.ts` fact UNION.
/// The caller binds `[companyId]` on its already-open settlement unit; every
/// nested witness, projection and source is owner-inlined verbatim. The
/// statement shape is fixed and the caller only supplies its Company value.
pub const RD_PACKAGE_OBLIGATION_FACTS: &str = "customer_authority_rd_package_obligation_facts";

const SQL_RD_PACKAGE_OBLIGATION_FACTS: &str = r#"WITH scope AS(SELECT $1::text company_id),bindings AS MATERIALIZED(SELECT binding.* FROM customer_access_bindings binding,scope WHERE binding.company_id=scope.company_id)
 SELECT 'binding' kind,binding.id,to_jsonb(binding) fact,binding.status='pending' OR binding.status='approved' AND binding.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint OR original.id IS NULL OR original.company_id<>binding.company_id OR original.party_id<>binding.customer_id OR original.kind NOT IN ('quote','sales') OR NOT EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=binding.id AND audit.action=receipt.operation WHERE receipt.record_id=binding.id AND receipt.operation='customer.access.request' AND receipt.actor_id=binding.created_by AND receipt.authority_json::jsonb->>'companyId'=binding.company_id AND receipt.result_json::jsonb->>'id'=binding.id) OR NOT EXISTS(SELECT 1 FROM customer_access_events event WHERE event.binding_id=binding.id AND event.version=binding.version AND (event.action='portal-evidence-bind' AND EXISTS(SELECT 1 FROM customer_portal_actions request WHERE event.id='customer-access-event-'||request.request_key AND request.binding_id=binding.id AND request.action='request_support') OR event.action IN ('request','approve','reject','revoke') AND EXISTS(SELECT 1 FROM command_receipts receipt WHERE event.id='customer-access-event-'||receipt.command_id AND receipt.record_id=binding.id AND receipt.operation='customer.access.'||event.action AND receipt.actor_id=event.actor_id AND receipt.authority_json::jsonb->>'companyId'=binding.company_id AND receipt.result_json::jsonb->>'status'=binding.status AND receipt.result_json::jsonb->>'version'=binding.version::text))) pending FROM bindings binding LEFT JOIN commerce_orders original ON original.id=binding.order_id
 UNION ALL SELECT 'binding-event',event.id,to_jsonb(event),false FROM customer_access_events event JOIN bindings binding ON binding.id=event.binding_id
 UNION ALL SELECT 'identity',identity.binding_id,to_jsonb(identity),identity.email<>binding.email FROM customer_access_identities identity JOIN bindings binding ON binding.id=identity.binding_id
 UNION ALL SELECT 'read',read.id,to_jsonb(read),false FROM customer_access_reads read JOIN bindings binding ON binding.id=read.binding_id
 UNION ALL SELECT 'portal-invitation',invitation.id,jsonb_build_object('id',invitation.id,'binding_id',invitation.binding_id,'holding_slug',invitation.holding_slug,'generation',invitation.generation,'state',invitation.state,'token_expires_at',invitation.token_expires_at,'created_by',invitation.created_by,'created_at',invitation.created_at,'sent_at',invitation.sent_at,'accepted_at',invitation.accepted_at,'accepted_user_id',invitation.accepted_user_id),invitation.state IN ('queued','running','sent') AND invitation.token_expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint OR NOT EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=invitation.binding_id AND audit.action=receipt.operation AND audit.actor_id=receipt.actor_id WHERE receipt.command_id=invitation.command_id AND receipt.record_id=invitation.binding_id AND receipt.operation IN ('customer.access.invite','customer.access.resend') AND receipt.actor_id=invitation.created_by AND receipt.authority_json::jsonb->>'companyId'=binding.company_id AND receipt.result_json::jsonb->>'id'=invitation.binding_id AND receipt.result_json::jsonb->>'invitationId'=invitation.id AND receipt.result_json::jsonb->>'bindingId'=invitation.binding_id AND receipt.result_json::jsonb->>'generation'=invitation.generation::text AND EXISTS(SELECT 1 FROM customer_portal_invitation_events issued WHERE issued.id='customer-portal-invite-event-'||receipt.command_id AND issued.invitation_id=invitation.id AND issued.action='issued' AND issued.actor_id=receipt.actor_id)) FROM customer_portal_invitations invitation JOIN bindings binding ON binding.id=invitation.binding_id
 UNION ALL SELECT 'portal-invitation-event',event.id,to_jsonb(event),false FROM customer_portal_invitation_events event JOIN customer_portal_invitations invitation ON invitation.id=event.invitation_id JOIN bindings binding ON binding.id=invitation.binding_id
 UNION ALL SELECT 'response',response.id,to_jsonb(response),NOT COALESCE(response.company_id=binding.company_id AND response.order_id=binding.order_id AND response.customer_id=binding.customer_id AND response.customer_user_id=request.user_id AND response.source_version=request.source_version AND response.binding_version<=binding.version AND response.actor_id<>binding.created_by AND request.binding_id=binding.id AND request.action='request_support' AND EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=response.request_id AND audit.record_version=response.response_version AND audit.action=receipt.operation AND audit.actor_id=response.actor_id WHERE receipt.command_id=response.command_id AND receipt.operation='customer.portal.support.respond' AND receipt.record_id=response.request_id AND receipt.actor_id=response.actor_id AND receipt.authority_json::jsonb->>'companyId'=response.company_id AND receipt.result_json::jsonb->>'id'=response.id AND receipt.result_json::jsonb->>'requestId'=response.request_id AND receipt.result_json::jsonb->>'bindingId'=response.binding_id AND receipt.result_json::jsonb->>'version'=response.response_version::text AND receipt.result_json::jsonb->>'status'='published' AND receipt.result_json::jsonb->>'message'=response.message),false) FROM customer_portal_support_responses response LEFT JOIN customer_access_bindings binding ON binding.id=response.binding_id LEFT JOIN customer_portal_actions request ON request.id=response.request_id CROSS JOIN scope WHERE response.company_id=scope.company_id OR binding.company_id=scope.company_id
 UNION ALL SELECT 'closure',closure.id,to_jsonb(closure),NOT EXISTS(SELECT 1 FROM (
 SELECT ack.request_id,ack.company_id,ack.id,'acknowledged' outcome FROM customer_portal_support_acknowledgements ack JOIN customer_portal_support_responses response ON response.id=ack.response_id AND response.request_id=ack.request_id AND response.response_version=ack.response_version AND response.company_id=ack.company_id AND response.binding_id=ack.binding_id AND response.order_id=ack.order_id AND response.customer_id=ack.customer_id AND response.customer_user_id=ack.user_id JOIN customer_portal_actions request ON request.id=ack.request_id AND request.company_id=ack.company_id AND request.binding_id=ack.binding_id AND request.order_id=ack.order_id AND request.customer_id=ack.customer_id AND request.user_id=ack.user_id AND request.action='request_support'
 WHERE response.response_version=(SELECT max(latest.response_version) FROM customer_portal_support_responses latest WHERE latest.request_id=ack.request_id) AND NOT EXISTS(SELECT 1 FROM customer_portal_support_closures closure WHERE closure.request_id=ack.request_id) AND EXISTS(SELECT 1 FROM audit_events audit JOIN outbox_events event ON event.command_id=audit.command_id AND event.event_type=audit.action AND event.aggregate_id=audit.record_id AND event.aggregate_version=audit.record_version WHERE audit.command_id=ack.request_key AND audit.actor_id=ack.user_id AND audit.assignment_id='external-customer' AND audit.action='customer.portal.support.acknowledge' AND audit.record_id=ack.request_id AND audit.record_version=ack.response_version AND audit.authority_json::jsonb->>'bindingId'=ack.binding_id AND event.payload_json::jsonb->>'responseId'=ack.response_id AND event.payload_json::jsonb->>'bindingId'=ack.binding_id AND event.payload_json::jsonb->>'userId'=ack.user_id)
 UNION ALL SELECT closure.request_id,closure.company_id,closure.id,closure.outcome FROM customer_portal_support_closures closure JOIN customer_portal_actions request ON request.id=closure.request_id AND request.company_id=closure.company_id AND request.binding_id=closure.binding_id AND request.action='request_support' JOIN customer_access_bindings binding ON binding.id=closure.binding_id AND binding.company_id=closure.company_id AND binding.version=closure.binding_version JOIN command_receipts receipt ON receipt.command_id=closure.command_id AND receipt.record_id=closure.request_id AND receipt.operation='customer.portal.support.close' AND receipt.actor_id=closure.actor_id AND receipt.authority_json::jsonb->>'companyId'=closure.company_id JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=closure.request_id AND audit.record_version=closure.response_version+1 AND audit.action=receipt.operation AND audit.actor_id=closure.actor_id
 WHERE closure.outcome='closed_without_customer_acknowledgement' AND closure.actor_id<>binding.created_by AND (binding.status IN ('revoked','rejected') OR binding.expires_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND closure.response_version=COALESCE((SELECT max(response.response_version) FROM customer_portal_support_responses response WHERE response.request_id=closure.request_id),0) AND NOT EXISTS(SELECT 1 FROM customer_portal_support_responses response WHERE response.request_id=closure.request_id AND response.response_version=closure.response_version AND response.actor_id=closure.actor_id) AND NOT EXISTS(SELECT 1 FROM customer_portal_support_acknowledgements ack WHERE ack.request_id=closure.request_id) AND receipt.result_json::jsonb->>'id'=closure.id AND receipt.result_json::jsonb->>'status'=closure.outcome AND receipt.result_json::jsonb->>'requestId'=closure.request_id AND receipt.result_json::jsonb->>'bindingId'=closure.binding_id AND receipt.result_json::jsonb->>'version'=(closure.response_version+1)::text) conclusion WHERE conclusion.id=closure.id AND conclusion.company_id=scope.company_id) FROM customer_portal_support_closures closure CROSS JOIN scope LEFT JOIN customer_access_bindings binding ON binding.id=closure.binding_id WHERE closure.company_id=scope.company_id OR binding.company_id=scope.company_id ORDER BY kind,id"#;

const READ_PACKAGE_OBLIGATION_FACTS: NativeReadStatement = NativeReadStatement {
    kind: RD_PACKAGE_OBLIGATION_FACTS,
    sql: SQL_RD_PACKAGE_OBLIGATION_FACTS,
    bind_count: 1,
};

/// Native successors of the TypeScript review-workspace row reads. The caller
/// binds `[userId, companyId]` on its own unit; the manager-eligibility
/// predicate and the closed finance-party projection are owner-inlined.
pub const RD_IDENTITY_CHANGE_ROWS: &str = "customer_authority_rd_identity_change_rows";
pub const RD_DUPLICATE_REVIEW_ROWS: &str = "customer_authority_rd_duplicate_review_rows";

const SQL_RD_IDENTITY_CHANGE_ROWS: &str = r#"SELECT c.*,p.name customer_name,p.code customer_code,p.version current_customer_version,CASE WHEN EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=c.company_id AND a.user_id=$1 AND a.scope_kind='holding' AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.approve') AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END actor_eligible FROM customer_identity_changes c JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=c.customer_id AND p.company_id=c.company_id WHERE c.company_id=$2 ORDER BY c.updated_at DESC,c.id"#;

const SQL_RD_DUPLICATE_REVIEW_ROWS: &str = r#"SELECT r.*,l.name left_name,l.code left_code,l.tax_registration left_tax,l.status left_status,l.merged_into_id left_merged_into_id,q.name right_name,q.code right_code,q.tax_registration right_tax,q.status right_status,q.merged_into_id right_merged_into_id,CASE WHEN EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=r.company_id AND a.user_id=$1 AND a.scope_kind='holding' AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.approve') AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END actor_eligible FROM customer_duplicate_reviews r JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) l ON l.id=r.left_customer_id JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) q ON q.id=r.right_customer_id WHERE r.company_id=$2 ORDER BY r.updated_at DESC,r.id"#;

const READ_IDENTITY_CHANGE_ROWS: NativeReadStatement = NativeReadStatement {
    kind: RD_IDENTITY_CHANGE_ROWS,
    sql: SQL_RD_IDENTITY_CHANGE_ROWS,
    bind_count: 2,
};

const READ_DUPLICATE_REVIEW_ROWS: NativeReadStatement = NativeReadStatement {
    kind: RD_DUPLICATE_REVIEW_ROWS,
    sql: SQL_RD_DUPLICATE_REVIEW_ROWS,
    bind_count: 2,
};

/// Native successors of the TypeScript `access.ts` binding detail and
/// workspace row reads. The caller binds `[userId, bindingId, companyId,
/// branchId, branchId, departmentId, departmentId]` for the detail and
/// `[userId, companyId, branchId, branchId, departmentId, departmentId]` for
/// the rows on its open unit; the closed commerce-order projection and the
/// eligibility/reviewer predicates are owner-inlined.
pub const RD_ACCESS_BINDING: &str = "customer_authority_rd_access_binding";
pub const RD_ACCESS_ROWS: &str = "customer_authority_rd_access_rows";

const SQL_RD_ACCESS_BINDING: &str = concat!(
    "SELECT b.*,o.number,o.state order_state,o.branch_id,o.department_id,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id",
    "\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"",
    "scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m WHERE m.company_id=o.company_",
    "id AND m.user_id<>b.created_by AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000",
    ")::bigint) AND iam_role_allows(m.role,m.company_id,'commerce.approve') AND (m.scope_kind='holding' OR (m.scope",
    "_kind='branch' AND m.scope_node_id=o.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=o.department",
    "_id)) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_fr",
    "om\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM as",
    "signments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_c",
    "ode\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM",
    " hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",",
    "\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_i",
    "d\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position",
    "_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a",
    ".company_id=o.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock",
    "_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_ti",
    "mestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role",
    ",a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.bra",
    "nch_id) OR (a.scope_kind='department' AND a.scope_node_id=o.department_id)) AND p.status='active' AND p.merged",
    "_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM",
    "-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) AND ",
    "m.user_id=$1) THEN 1 ELSE 0 END actor_eligible FROM customer_access_bindings b JOIN (SELECT \"id\",\"company_id\",",
    "\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note",
    "\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_",
    "at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\"",
    ",\"discount_approved_at\" FROM commerce_orders) o ON o.id=b.order_id AND o.company_id=b.company_id WHERE b.id=$2",
    " AND o.company_id=$3 AND ($4::text IS NULL OR o.branch_id=$5) AND ($6::text IS NULL OR o.department_id=$7)\n",
);

const SQL_RD_ACCESS_ROWS: &str = concat!(
    "SELECT b.*,o.number,o.state order_state,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_",
    "json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",",
    "\"parent_id\",\"source\",\"source_id\" FROM assignments) m WHERE m.company_id=o.company_id AND m.user_id<>b.created_",
    "by AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allo",
    "ws(m.role,m.company_id,'commerce.approve') AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_n",
    "ode_id=o.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=o.department_id)) AND EXISTS(SELECT 1 FR",
    "OM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_a",
    "t\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"i",
    "d\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"cre",
    "ated_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a",
    ".user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",",
    "\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"v",
    "ersion\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level",
    "\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=o.company_id AND",
    " a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
    " AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AN",
    "D iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read",
    "') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) OR (a.scope_kind='de",
    "partment' AND a.scope_node_id=o.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.statu",
    "s='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NUL",
    "L OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) AND m.user_id=$1) THEN 1 ELSE 0 ",
    "END actor_eligible,(SELECT COUNT(DISTINCT m.user_id) FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"compan",
    "y_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"",
    "source\",\"source_id\" FROM assignments) m WHERE m.company_id=o.company_id AND m.user_id<>b.created_by AND iam_as",
    "signment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.c",
    "ompany_id,'commerce.approve') AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=o.bran",
    "ch_id) OR (m.scope_kind='department' AND m.scope_node_id=o.department_id)) AND EXISTS(SELECT 1 FROM (SELECT \"i",
    "d\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",",
    "\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",",
    "\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"cre",
    "ated_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND ",
    "p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\"",
    ",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"crea",
    "ted_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_eng",
    "agements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=o.company_id AND a.user_id=m.",
    "user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_prin",
    "cipal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_al",
    "lows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.sco",
    "pe_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) OR (a.scope_kind='department' AND",
    " a.scope_node_id=o.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AN",
    "D e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_da",
    "te>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))) reviewers FROM customer_access_bindings b JO",
    "IN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",",
    "\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approv",
    "ed_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_req",
    "uired\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=b.order_id AND o.company_",
    "id=b.company_id WHERE o.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$4) AND ($5::text IS NULL OR o.depa",
    "rtment_id=$6) ORDER BY b.updated_at DESC,b.id\n",
);

/// Native successors of the TypeScript `executive-main-evidence-sources.ts`
/// duplicate-review and identity-change evidence reads. Search callers bind the
/// Company, the optional query (twice), the optional cursor triple and the row
/// limit; point callers bind the Company plus the row identity. Optional filters
/// are SQL NULLs, so the statement stays fixed while preserving the retired
/// predicate semantics and result shape.
pub const RD_EXEC_DUPLICATE_SEARCH: &str = "customer_authority_rd_exec_duplicate_search";
pub const RD_EXEC_DUPLICATE_READ: &str = "customer_authority_rd_exec_duplicate_read";
pub const RD_EXEC_IDENTITY_SEARCH: &str = "customer_authority_rd_exec_identity_search";
pub const RD_EXEC_IDENTITY_READ: &str = "customer_authority_rd_exec_identity_read";

const SQL_RD_EXEC_DUPLICATE_SEARCH: &str = concat!(
    "SELECT r.id,l.name left_name,l.code left_code,q.name right_name,q.code right_code,r.status,r.created_at,r.upda",
    "ted_at,r.version\n",
    "    FROM customer_duplicate_reviews r\n",
    "    JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"cr",
    "edit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_",
    "consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) l ON l.id=r.lef",
    "t_customer_id AND l.company_id=r.company_id AND l.kind='customer'\n",
    "    JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"cr",
    "edit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_",
    "consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) q ON q.id=r.rig",
    "ht_customer_id AND q.company_id=r.company_id AND q.kind='customer'\n",
    "    WHERE r.company_id=$1 AND r.status='pending' AND ($2::text IS NULL OR position(lower($3::text) in lower(co",
    "ncat_ws(' ',r.id,r.status,l.name,l.code,q.name,q.code)))>0) AND ($4::bigint IS NULL OR (r.updated_at<$5 OR (r.",
    "updated_at=$6 AND r.id>$7))) ORDER BY r.updated_at DESC,r.id ASC LIMIT $8\n",
);

const SQL_RD_EXEC_DUPLICATE_READ: &str = concat!(
    "SELECT r.id,l.name left_name,l.code left_code,q.name right_name,q.code right_code,r.status,r.created_at,r.upda",
    "ted_at,r.version\n",
    "    FROM customer_duplicate_reviews r\n",
    "    JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"cr",
    "edit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_",
    "consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) l ON l.id=r.lef",
    "t_customer_id AND l.company_id=r.company_id AND l.kind='customer'\n",
    "    JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"cr",
    "edit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_",
    "consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) q ON q.id=r.rig",
    "ht_customer_id AND q.company_id=r.company_id AND q.kind='customer'\n",
    "    WHERE r.company_id=$1 AND r.status='pending' AND r.id=$2 LIMIT 1\n",
);

const SQL_RD_EXEC_IDENTITY_SEARCH: &str = concat!(
    "SELECT e.id,e.change_id,e.action,e.customer_version,e.created_at,e.version,c.status change_status,c.version ch",
    "ange_version,p.name customer_name,p.code customer_code\n",
    "  FROM customer_identity_change_events e\n",
    "  JOIN customer_identity_changes c ON c.id=e.change_id\n",
    "  JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"cred",
    "it_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_co",
    "nsent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) p ON p.id=c.custo",
    "mer_id AND p.company_id=c.company_id AND p.kind='customer'\n",
    "  WHERE c.company_id=$1 AND e.created_at>=$2 AND e.created_at<$3 AND ($4::text IS NULL OR position(lower($5::t",
    "ext) in lower(concat_ws(' ',e.id,e.action,c.status,p.name,p.code)))>0) AND ($6::bigint IS NULL OR (e.created_a",
    "t<$7 OR (e.created_at=$8 AND e.id>$9))) ORDER BY e.created_at DESC,e.id ASC LIMIT $10\n",
);

const SQL_RD_EXEC_IDENTITY_READ: &str = concat!(
    "SELECT e.id,e.change_id,e.action,e.customer_version,e.created_at,e.version,c.status change_status,c.version ch",
    "ange_version,p.name customer_name,p.code customer_code\n",
    "  FROM customer_identity_change_events e\n",
    "  JOIN customer_identity_changes c ON c.id=e.change_id\n",
    "  JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"cred",
    "it_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_co",
    "nsent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) p ON p.id=c.custo",
    "mer_id AND p.company_id=c.company_id AND p.kind='customer'\n",
    "  WHERE c.company_id=$1 AND e.created_at>=$2 AND e.created_at<$3 AND e.id=$4 LIMIT 1\n",
);

/// Retired TypeScript `portal-release-gate.ts` read kind. The caller binds
/// `[companyId]` on its open unit and receives today's closed `TRUE` value.
/// This is not the production scheduled-feature decision: that requires the
/// Platform Administration attested engineering verification and native
/// database identity, neither of which is a fixed SQL kind. Replace this
/// statement only after that owner publishes a caller-unit read.
pub const RD_PORTAL_RELEASE_ALLOWED: &str = "customer_authority_rd_portal_release_allowed";

const SQL_RD_PORTAL_RELEASE_ALLOWED: &str =
    concat!("SELECT TRUE allowed FROM (SELECT $1::text company_id) portal_release_gate\n",);

/// Native successor of the TypeScript `portal-projection-unit.ts` customer
/// document projection core. The caller binds `[email, userId, supportInstalled]`
/// on its open unit; the support aggregate is selected by the owner statement
/// rather than interpolated by the caller. The identity and read image columns
/// remain byte-identical to the retired projection.
pub const RD_PORTAL_PROJECTION_CORE: &str = "customer_authority_rd_portal_projection_core";

const SQL_RD_PORTAL_PROJECTION_CORE: &str = concat!(
    "WITH bindings AS(SELECT * FROM customer_access_bindings WHERE email=$1)\n",
    " SELECT jsonb_build_array(\n",
    " (SELECT jsonb_agg(to_jsonb(b) ORDER BY b.id) FROM bindings b),\n",
    " (SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind",
    "\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_m",
    "inor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_v",
    "ersion\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM comm",
    "erce_orders) o WHERE EXISTS(SELECT 1 FROM bindings b WHERE b.order_id=o.id AND b.company_id=o.company_id)),\n",
    " (SELECT jsonb_agg(to_jsonb(f) ORDER BY f.id) FROM (SELECT \"id\",\"order_id\",\"number\",\"fulfillment_date\",\"create",
    "d_by\",\"created_at\",\"journal_id\",\"invoice_id\",\"version\",\"evidence_note\" FROM commerce_fulfillments) f JOIN (SEL",
    "ECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_",
    "date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",",
    "\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",",
    "\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=f.order_id WHERE EXISTS(SELECT 1",
    " FROM bindings b WHERE b.order_id=f.order_id AND b.company_id=o.company_id)),\n",
    " (SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM customer_portal_actions a WHERE EXISTS(SELECT 1 FROM bindin",
    "gs b WHERE b.id=a.binding_id)),CASE WHEN $3::boolean THEN jsonb_build_array((SELECT jsonb_agg(to_jsonb(r) ORDE",
    "R BY r.id) FROM customer_portal_support_responses r JOIN bindings b ON b.id=r.binding_id),(SELECT jsonb_agg(to_",
    "jsonb(a) ORDER BY a.id) FROM customer_portal_support_acknowledgements a JOIN bindings b ON b.id=a.binding_id),(",
    "SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM customer_portal_support_closures c JOIN bindings b ON b.id=c.",
    "binding_id)) ELSE NULL END)::text core,\n",
    " COALESCE((SELECT jsonb_agg(jsonb_build_object('id',i.binding_id,'image',to_jsonb(i)::text,'userId',i.user_id,",
    "'email',i.email) ORDER BY i.binding_id) FROM customer_access_identities i JOIN bindings b ON b.id=i.binding_id",
    "),'[]'::jsonb) identities,\n",
    " COALESCE((SELECT jsonb_agg(jsonb_build_object('id',r.id,'image',to_jsonb(r)::text,'bindingId',r.binding_id,'u",
    "serId',r.user_id,'bindingVersion',r.binding_version,'projectionVersion',r.projection_version) ORDER BY r.id) F",
    "ROM customer_access_reads r JOIN bindings b ON b.id=r.binding_id WHERE r.user_id=$2),'[]'::jsonb) reads\n",
);

const READ_ACCESS_BINDING: NativeReadStatement = NativeReadStatement {
    kind: RD_ACCESS_BINDING,
    sql: SQL_RD_ACCESS_BINDING,
    bind_count: 7,
};

const READ_ACCESS_ROWS: NativeReadStatement = NativeReadStatement {
    kind: RD_ACCESS_ROWS,
    sql: SQL_RD_ACCESS_ROWS,
    bind_count: 6,
};

const READ_EXEC_DUPLICATE_SEARCH: NativeReadStatement = NativeReadStatement {
    kind: RD_EXEC_DUPLICATE_SEARCH,
    sql: SQL_RD_EXEC_DUPLICATE_SEARCH,
    bind_count: 8,
};

const READ_EXEC_DUPLICATE_READ: NativeReadStatement = NativeReadStatement {
    kind: RD_EXEC_DUPLICATE_READ,
    sql: SQL_RD_EXEC_DUPLICATE_READ,
    bind_count: 2,
};

const READ_EXEC_IDENTITY_SEARCH: NativeReadStatement = NativeReadStatement {
    kind: RD_EXEC_IDENTITY_SEARCH,
    sql: SQL_RD_EXEC_IDENTITY_SEARCH,
    bind_count: 10,
};

const READ_EXEC_IDENTITY_READ: NativeReadStatement = NativeReadStatement {
    kind: RD_EXEC_IDENTITY_READ,
    sql: SQL_RD_EXEC_IDENTITY_READ,
    bind_count: 4,
};

const READ_PORTAL_RELEASE_ALLOWED: NativeReadStatement = NativeReadStatement {
    kind: RD_PORTAL_RELEASE_ALLOWED,
    sql: SQL_RD_PORTAL_RELEASE_ALLOWED,
    bind_count: 1,
};

/// Native successor of the TypeScript portal projection `current` fence. The
/// caller binds the new read ids as one JSON text array, its user id, email and
/// clock; the statement stays fixed while the owner list is a single value.
/// Purchase entitlement remains a separate owner read per returned company.
pub const RD_PORTAL_PROJECTION_CURRENT: &str = "customer_authority_rd_portal_projection_current";

const SQL_RD_PORTAL_PROJECTION_CURRENT: &str = concat!(
    "SELECT count(*)::int n,COALESCE(jsonb_agg(DISTINCT b.company_id),'[]'::jsonb)::text companies\n",
    " FROM customer_access_reads r JOIN customer_access_bindings b ON b.id=r.binding_id AND b.version=r.binding_version JOIN customer_access_identities i ON i.binding_id=b.id AND i.user_id=r.user_id AND i.email=b.email JOIN (",
    commerce_orders!(),
    ") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id",
    " WHERE r.id IN (SELECT jsonb_array_elements_text($1::jsonb)) AND r.user_id=$2 AND b.email=$3 AND b.status='approved' AND b.expires_at>$4",
    " AND o.kind IN ('quote','sales') AND o.state IN ('confirmed','converted','partially_fulfilled','fulfilled')",
);

const READ_PORTAL_PROJECTION_CURRENT: NativeReadStatement = NativeReadStatement {
    kind: RD_PORTAL_PROJECTION_CURRENT,
    sql: SQL_RD_PORTAL_PROJECTION_CURRENT,
    bind_count: 4,
};

const READ_PORTAL_PROJECTION_CORE: NativeReadStatement = NativeReadStatement {
    kind: RD_PORTAL_PROJECTION_CORE,
    sql: SQL_RD_PORTAL_PROJECTION_CORE,
    bind_count: 3,
};

/// A fixed owner command-assertion condition. Unlike a read, a guard returns a
/// scalar predicate that the caller passes to the existing Workflow assertion
/// path on its own open unit; it never executes as a standalone statement.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeGuardStatement {
    pub kind: &'static str,
    pub condition: &'static str,
    pub bind_count: usize,
}

/// Native successors of the TypeScript portal file purchase/support/source
/// guards. The caller binds the exact positional payload on its open unit and
/// passes the owner condition to the unchanged `assertion` path.
pub const GD_PORTAL_FILE_SOURCE_STAFF: &str = "customer_authority_gd_portal_file_source_staff";
pub const GD_PORTAL_FILE_SOURCE_EXTERNAL: &str =
    "customer_authority_gd_portal_file_source_external";
pub const GD_PORTAL_FILE_STAFF_AUTHORITY: &str =
    "customer_authority_gd_portal_file_staff_authority";
pub const GD_PORTAL_FILE_RELEASE: &str = "customer_authority_gd_portal_file_release";
pub const GD_PORTAL_BINDING_VERSION: &str = "customer_authority_gd_portal_binding_version";

const SQL_GD_PORTAL_FILE_SOURCE_STAFF: &str = concat!(
    "(SELECT jsonb_build_array(to_jsonb(b)-'version'-'updated_at',o.id,o.company_id,o.branch_id,o.department_id,o.k",
    "ind,o.party_id,o.version,o.state)::text\n",
    " FROM customer_access_bindings b JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"p",
    "arty_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source",
    "_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"disc",
    "ount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) ",
    "o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id AND o.kind IN ('sales','quote'",
    ") \n",
    " \n",
    " WHERE b.id=$1 AND b.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$4) AND ($5::text IS NULL OR o.departm",
    "ent_id=$6))::jsonb=$7::jsonb\n",
);

const SQL_GD_PORTAL_FILE_SOURCE_EXTERNAL: &str = concat!(
    "(SELECT jsonb_build_array(to_jsonb(b)-'version'-'updated_at',o.id,o.company_id,o.branch_id,o.department_id,o.k",
    "ind,o.party_id,o.version,o.state,i.binding_id,i.user_id,i.email,i.bound_at)::text\n",
    " FROM customer_access_bindings b JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"p",
    "arty_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source",
    "_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"disc",
    "ount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) ",
    "o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id AND o.kind IN ('sales','quote'",
    ") AND o.state IN ('confirmed','converted','partially_fulfilled','fulfilled')\n",
    " JOIN customer_access_identities i ON i.binding_id=b.id AND i.user_id=$1 AND i.email=$2\n",
    " WHERE b.id=$3 AND b.company_id=$4 AND b.status='approved' AND b.expires_at>floor(extract(epoch FROM clock_tim",
    "estamp())*1000)::bigint AND b.email=$5)::jsonb=$6::jsonb\n",
);

const SQL_GD_PORTAL_FILE_STAFF_AUTHORITY: &str = concat!(
    "(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=port",
    "al_file_staff.company_id\n",
    "    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
    "    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
    "    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n",
    "    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=portal_file_staff.branch_id OR g.",
    "scope_kind='department' AND g.scope_node_id=portal_file_staff.department_id)) OR EXISTS(SELECT 1 FROM assignme",
    "nts g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=portal_file_staff.company_id\n",
    "    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
    "    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
    "    AND iam_role_allows(g.role,g.company_id,'support.read')\n",
    "    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=portal_file_staff.branch_id OR g.",
    "scope_kind='department' AND g.scope_node_id=portal_file_staff.department_id))) FROM (SELECT o.company_id,o.bra",
    "nch_id,o.department_id FROM customer_access_bindings b JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_",
    "id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_mino",
    "r\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"pri",
    "ce_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" ",
    "FROM commerce_orders) o ON o.id=b.order_id AND o.company_id=b.company_id WHERE b.id=$7 AND b.company_id=$8) po",
    "rtal_file_staff)\n",
);

const SQL_GD_PORTAL_FILE_RELEASE: &str =
    concat!("(SELECT TRUE FROM (SELECT $1::text company_id) portal_release_gate)\n",);

const SQL_GD_PORTAL_BINDING_VERSION: &str = concat!(
    "EXISTS(SELECT 1 FROM customer_access_bindings WHERE id=$1 AND company_id=$2 AND version=$3 ",
    "AND status='approved' AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
);

const GUARD_PORTAL_FILE_SOURCE_STAFF: NativeGuardStatement = NativeGuardStatement {
    kind: GD_PORTAL_FILE_SOURCE_STAFF,
    condition: SQL_GD_PORTAL_FILE_SOURCE_STAFF,
    bind_count: 7,
};

const GUARD_PORTAL_FILE_SOURCE_EXTERNAL: NativeGuardStatement = NativeGuardStatement {
    kind: GD_PORTAL_FILE_SOURCE_EXTERNAL,
    condition: SQL_GD_PORTAL_FILE_SOURCE_EXTERNAL,
    bind_count: 6,
};

const GUARD_PORTAL_FILE_STAFF_AUTHORITY: NativeGuardStatement = NativeGuardStatement {
    kind: GD_PORTAL_FILE_STAFF_AUTHORITY,
    condition: SQL_GD_PORTAL_FILE_STAFF_AUTHORITY,
    bind_count: 8,
};

const GUARD_PORTAL_FILE_RELEASE: NativeGuardStatement = NativeGuardStatement {
    kind: GD_PORTAL_FILE_RELEASE,
    condition: SQL_GD_PORTAL_FILE_RELEASE,
    bind_count: 1,
};

const GUARD_PORTAL_BINDING_VERSION: NativeGuardStatement = NativeGuardStatement {
    kind: GD_PORTAL_BINDING_VERSION,
    condition: SQL_GD_PORTAL_BINDING_VERSION,
    bind_count: 3,
};

const GUARDS: &[NativeGuardStatement] = &[
    GUARD_PORTAL_FILE_SOURCE_STAFF,
    GUARD_PORTAL_FILE_SOURCE_EXTERNAL,
    GUARD_PORTAL_FILE_STAFF_AUTHORITY,
    GUARD_PORTAL_FILE_RELEASE,
    GUARD_PORTAL_BINDING_VERSION,
];

/// Resolve an owner guard condition. `None` for every unregistered
/// discriminator; guards are never reported as reads.
pub fn guard_statement(kind: &str) -> Option<&'static NativeGuardStatement> {
    GUARDS.iter().find(|guard| guard.kind == kind)
}

/// Whether a discriminator is an owner guard kind (never a read or write kind).
pub fn is_guard(kind: &str) -> bool {
    guard_statement(kind).is_some()
}

/// Convert owner `$n` placeholders to the caller's `?` dialect. Repeated
/// placeholders expand into one value per occurrence so the caller binds the
/// exact positional payload. Any out-of-range or malformed index is rejected.
pub fn question_placeholders(
    statement: &str,
    values: &[serde_json::Value],
) -> Option<(String, Vec<serde_json::Value>)> {
    // Portal read plans already use the caller's `?` dialect; their positional
    // values pass through unchanged.
    if !statement.contains('$') {
        return Some((statement.to_owned(), values.to_vec()));
    }
    let mut sql = String::with_capacity(statement.len());
    let mut expanded = Vec::new();
    let mut chars = statement.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '$' {
            sql.push(ch);
            continue;
        }
        let mut digits = String::new();
        while let Some(next) = chars.peek().copied() {
            if next.is_ascii_digit() {
                digits.push(next);
                chars.next();
            } else {
                break;
            }
        }
        let index: usize = digits.parse().ok()?;
        if index == 0 || index > values.len() {
            return None;
        }
        sql.push('?');
        expanded.push(values[index - 1].clone());
    }
    Some((sql, expanded))
}

const READS: &[NativeReadStatement] = &[
    READ_SALES_REVIEW_COUNTS,
    READ_IDENTITY_CHANGE_HISTORY,
    READ_DUPLICATE_REVIEW_HISTORY,
    READ_ACCESS_EVENTS,
    READ_ACCESS_READS,
    READ_ACCESS_IDENTITIES,
    READ_DUPLICATE_REVIEWS_PENDING,
    READ_IDENTITY_CHANGE_EVENTS_MONTH,
    READ_IDENTITY_CHANGE_EVENTS_ACTION,
    READ_ACCESS_SOURCES,
    READ_PORTAL_PURCHASE_WITNESS_STAFF,
    READ_PORTAL_PURCHASE_WITNESS_EXTERNAL,
    READ_PORTAL_ATTACHMENT_WITNESS,
    READ_PORTAL_ATTACHMENT_STAFF_AUTHORITY,
    READ_PORTAL_PURCHASE_SOURCE,
    READ_PORTAL_BINDING_SCOPE,
    READ_PORTAL_BINDING_FACTS_STAFF,
    READ_PORTAL_BINDING_FACTS_EXTERNAL,
    READ_PORTAL_IDENTITY_CURRENT,
    READ_PORTAL_PURCHASE_HISTORY,
    READ_PORTAL_PURCHASE_SETTLE_EXISTING,
    READ_PORTAL_PURCHASE_NEW_WORK,
    READ_PORTAL_WITHDRAW_LINK,
    READ_ACCESS_BINDING,
    READ_ACCESS_ROWS,
    READ_EXEC_DUPLICATE_SEARCH,
    READ_EXEC_DUPLICATE_READ,
    READ_EXEC_IDENTITY_SEARCH,
    READ_EXEC_IDENTITY_READ,
    READ_PORTAL_RELEASE_ALLOWED,
    READ_PORTAL_PROJECTION_CORE,
    READ_PORTAL_PROJECTION_CURRENT,
    READ_PACKAGE_OBLIGATION_FACTS,
    READ_IDENTITY_CHANGE_ROWS,
    READ_DUPLICATE_REVIEW_ROWS,
];

/// Resolve an owner read kind. `None` for every unregistered discriminator.
pub fn read_statement(kind: &str) -> Option<&'static NativeReadStatement> {
    READS.iter().find(|read| read.kind == kind)
}

/// Whether a discriminator is an owner read kind (never a write kind).
pub fn is_read(kind: &str) -> bool {
    read_statement(kind).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sales_review_counts_is_a_fixed_select_with_exact_binds() {
        let read = read_statement(RD_SALES_REVIEW_COUNTS).expect("read kind");
        assert!(is_read(RD_SALES_REVIEW_COUNTS));
        assert_eq!(read.bind_count, 7);
        assert_eq!(read.sql.matches('$').count(), 7);
        assert!(
            read.sql
                .starts_with("SELECT 'identity' kind,COUNT(*) count")
        );
        assert!(read.sql.contains("customer_duplicate_reviews"));
        assert!(read.sql.contains("customer_access_bindings"));
        assert!(read.sql.contains("commerce_orders"));
        assert!(!read.sql.to_uppercase().contains("INSERT INTO"));
        assert!(!read.sql.to_uppercase().contains("DELETE FROM"));
        assert!(!read.sql.to_uppercase().contains("UPDATE "));
    }

    #[test]
    fn history_reads_are_fixed_selects_with_exact_binds() {
        for (kind, table) in [
            (
                RD_IDENTITY_CHANGE_HISTORY,
                "customer_identity_change_events",
            ),
            (RD_DUPLICATE_REVIEW_HISTORY, "customer_duplicate_events"),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert!(is_read(kind));
            assert_eq!(read.bind_count, 1);
            assert_eq!(read.sql.matches('$').count(), 1);
            assert!(read.sql.starts_with("SELECT *"));
            assert!(read.sql.contains(table));
            assert!(read.sql.contains("ORDER BY version"));
            assert!(!read.sql.to_uppercase().contains("INSERT INTO"));
            assert!(!read.sql.to_uppercase().contains("DELETE FROM"));
            assert!(!read.sql.to_uppercase().contains("UPDATE "));
        }
    }

    #[test]
    fn access_history_reads_are_fixed_selects_with_exact_binds() {
        for (kind, table) in [
            (RD_ACCESS_EVENTS, "customer_access_events"),
            (RD_ACCESS_READS, "customer_access_reads"),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert!(is_read(kind));
            assert_eq!(read.bind_count, 1);
            assert_eq!(read.sql.matches('$').count(), 1);
            assert!(read.sql.starts_with("SELECT"));
            assert!(read.sql.contains(table));
            assert!(read.sql.contains("binding_id=$1"));
            assert!(!read.sql.to_uppercase().contains("INSERT INTO"));
            assert!(!read.sql.to_uppercase().contains("DELETE FROM"));
            assert!(!read.sql.to_uppercase().contains("UPDATE "));
        }
    }

    #[test]
    fn access_identity_read_is_a_fixed_select_with_exact_binds() {
        let read = read_statement(RD_ACCESS_IDENTITIES).expect("read kind");
        assert!(is_read(RD_ACCESS_IDENTITIES));
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('$').count(), 1);
        assert!(
            read.sql
                .starts_with("SELECT 1 FROM customer_access_identities")
        );
        assert!(read.sql.contains("binding_id=$1"));
        assert!(!read.sql.to_uppercase().contains("INSERT INTO"));
        assert!(!read.sql.to_uppercase().contains("DELETE FROM"));
        assert!(!read.sql.to_uppercase().contains("UPDATE "));
    }

    #[test]
    fn duplicate_reviews_pending_is_a_fixed_select_with_exact_binds() {
        let read = read_statement(RD_DUPLICATE_REVIEWS_PENDING).expect("read kind");
        assert!(is_read(RD_DUPLICATE_REVIEWS_PENDING));
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.sql.matches('$').count(), 1);
        assert_eq!(
            read.sql,
            "SELECT 'Pending reviews' label,count(*)::text value FROM customer_duplicate_reviews WHERE company_id=$1 AND status='pending'"
        );
        assert!(read.sql.contains("count(*)::text value"));
        assert!(read.sql.contains("company_id=$1"));
        assert!(read.sql.contains("status='pending'"));
        assert!(!read.sql.to_uppercase().contains("INSERT INTO"));
        assert!(!read.sql.to_uppercase().contains("DELETE FROM"));
        assert!(!read.sql.to_uppercase().contains("UPDATE "));
    }

    #[test]
    fn identity_change_events_breakdowns_are_fixed_selects_with_exact_binds() {
        for (kind, label) in [
            (
                RD_IDENTITY_CHANGE_EVENTS_MONTH,
                "to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label",
            ),
            (RD_IDENTITY_CHANGE_EVENTS_ACTION, "e.action label"),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert!(is_read(kind));
            assert_eq!(read.bind_count, 3);
            assert_eq!(read.sql.matches('$').count(), 3);
            assert!(
                read.sql
                    .starts_with(&format!("SELECT {label},count(*)::text value"))
            );
            assert!(read.sql.contains("FROM customer_identity_change_events e JOIN customer_identity_changes c ON c.id=e.change_id"));
            assert!(
                read.sql
                    .contains("WHERE c.company_id=$1 AND e.created_at>=$2 AND e.created_at<$3")
            );
            assert!(read.sql.ends_with("GROUP BY 1 ORDER BY 1"));
            assert!(!read.sql.to_uppercase().contains("INSERT INTO"));
            assert!(!read.sql.to_uppercase().contains("DELETE FROM"));
            assert!(!read.sql.to_uppercase().contains("UPDATE "));
        }
    }

    #[test]
    fn access_sources_is_a_fixed_select_with_exact_binds() {
        let read = read_statement(RD_ACCESS_SOURCES).expect("read kind");
        assert!(is_read(RD_ACCESS_SOURCES));
        assert_eq!(read.bind_count, 5);
        assert_eq!(read.sql.matches('$').count(), 5);
        assert!(
            read.sql
                .starts_with("SELECT o.id,o.number,o.version,p.name FROM (")
        );
        assert!(read.sql.contains(" FROM commerce_orders) o JOIN ("));
        assert!(
            read.sql
                .contains(" FROM finance_parties) p ON p.id=o.party_id")
        );
        assert!(read.sql.contains("AND o.kind IN ('sales','quote')"));
        assert!(read.sql.contains(
            "AND o.state IN ('confirmed','converted','partially_fulfilled','fulfilled')"
        ));
        assert!(read.sql.ends_with("ORDER BY o.updated_at DESC LIMIT 250"));
        for banned in [
            "INSERT",
            "DELETE",
            "UPDATE ",
            "LOCK TABLE",
            "FOR UPDATE",
            "pg_advisory",
        ] {
            assert!(!read.sql.contains(banned), "contains {banned}");
        }
    }

    #[test]
    fn unregistered_kinds_are_rejected() {
        assert!(read_statement("unknown_read_kind").is_none());
        assert!(!is_read("portal_access_audit"));
        assert!(guard_statement("unknown_guard_kind").is_none());
        assert!(!is_read(GD_PORTAL_FILE_RELEASE));
        assert!(!is_guard(RD_PORTAL_RELEASE_ALLOWED));
    }

    #[test]
    fn new_reads_are_fixed_selects_with_exact_binds() {
        for (kind, binds, head) in [
            (
                RD_ACCESS_BINDING,
                7,
                "SELECT b.*,o.number,o.state order_state",
            ),
            (RD_ACCESS_ROWS, 6, "SELECT b.*,o.number,o.state order_state"),
            (
                RD_EXEC_DUPLICATE_SEARCH,
                8,
                "SELECT r.id,l.name left_name,l.code left_code",
            ),
            (
                RD_EXEC_DUPLICATE_READ,
                2,
                "SELECT r.id,l.name left_name,l.code left_code",
            ),
            (
                RD_EXEC_IDENTITY_SEARCH,
                10,
                "SELECT e.id,e.change_id,e.action,e.customer_version",
            ),
            (
                RD_EXEC_IDENTITY_READ,
                4,
                "SELECT e.id,e.change_id,e.action,e.customer_version",
            ),
            (
                RD_PORTAL_RELEASE_ALLOWED,
                1,
                "SELECT TRUE allowed FROM (SELECT $1::text company_id) portal_release_gate",
            ),
            (RD_PORTAL_PROJECTION_CORE, 3, "WITH bindings AS("),
            (RD_PORTAL_PROJECTION_CURRENT, 4, "SELECT count(*)::int n"),
            (
                RD_PACKAGE_OBLIGATION_FACTS,
                1,
                "WITH scope AS(SELECT $1::text company_id)",
            ),
            (
                RD_IDENTITY_CHANGE_ROWS,
                2,
                "SELECT c.*,p.name customer_name",
            ),
            (RD_DUPLICATE_REVIEW_ROWS, 2, "SELECT r.*,l.name left_name"),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert!(is_read(kind));
            assert_eq!(read.bind_count, binds, "{kind}");
            assert_eq!(read.sql.matches('$').count(), binds, "{kind}");
            assert!(read.sql.starts_with(head), "{kind}");
            for banned in ["INSERT", "DELETE", "UPDATE ", "LOCK TABLE", "pg_advisory"] {
                assert!(!read.sql.contains(banned), "{kind} contains {banned}");
            }
        }
        let search = read_statement(RD_EXEC_IDENTITY_SEARCH).expect("identity search");
        assert!(
            search
                .sql
                .contains("($4::text IS NULL OR position(lower($5::text)")
        );
        assert!(
            search
                .sql
                .contains("ORDER BY e.created_at DESC,e.id ASC LIMIT $10")
        );
        let projection = read_statement(RD_PORTAL_PROJECTION_CORE).expect("projection");
        assert!(
            projection
                .sql
                .contains("CASE WHEN $3::boolean THEN jsonb_build_array(")
        );
        assert!(projection.sql.contains("WHERE r.user_id=$2"));
        let current = read_statement(RD_PORTAL_PROJECTION_CURRENT).expect("projection current");
        assert!(
            current
                .sql
                .contains("r.id IN (SELECT jsonb_array_elements_text($1::jsonb))")
        );
        assert!(
            current.sql.contains(
                "r.user_id=$2 AND b.email=$3 AND b.status='approved' AND b.expires_at>$4"
            )
        );
        assert!(
            current.sql.ends_with(
                "o.state IN ('confirmed','converted','partially_fulfilled','fulfilled')"
            )
        );
        assert!(!current.sql.contains("sales.portal"));
        let facts = read_statement(RD_PACKAGE_OBLIGATION_FACTS).expect("package facts");
        assert!(facts.sql.contains("UNION ALL SELECT 'closure'"));
        assert!(facts.sql.contains("ORDER BY kind,id"));
        assert!(facts.sql.contains("customer_portal_support_closures"));
    }

    #[test]
    fn guards_are_fixed_conditions_with_exact_binds() {
        for (kind, binds, head) in [
            (
                GD_PORTAL_FILE_SOURCE_STAFF,
                7,
                "(SELECT jsonb_build_array(to_jsonb(b)-'version'-'updated_at'",
            ),
            (
                GD_PORTAL_FILE_SOURCE_EXTERNAL,
                6,
                "(SELECT jsonb_build_array(to_jsonb(b)-'version'-'updated_at'",
            ),
            (
                GD_PORTAL_FILE_STAFF_AUTHORITY,
                8,
                "(SELECT (EXISTS(SELECT 1 FROM assignments g",
            ),
            (
                GD_PORTAL_FILE_RELEASE,
                1,
                "(SELECT TRUE FROM (SELECT $1::text company_id) portal_release_gate)",
            ),
            (
                GD_PORTAL_BINDING_VERSION,
                3,
                "EXISTS(SELECT 1 FROM customer_access_bindings WHERE id=$1",
            ),
        ] {
            let guard = guard_statement(kind).expect("guard kind");
            assert!(is_guard(kind));
            assert!(!is_read(kind));
            assert_eq!(guard.bind_count, binds, "{kind}");
            assert_eq!(guard.condition.matches('$').count(), binds, "{kind}");
            assert!(guard.condition.starts_with(head), "{kind}");
            assert!(!guard.condition.contains('?'), "{kind} must use $n");
            for banned in ["INSERT", "DELETE", "UPDATE ", "LOCK TABLE", "pg_advisory"] {
                assert!(
                    !guard.condition.contains(banned),
                    "{kind} contains {banned}"
                );
            }
        }
    }

    #[test]
    fn every_read_uses_native_numbered_placeholders() {
        for read in READS {
            assert!(
                read.sql.matches('$').count() == read.bind_count,
                "{} placeholder count",
                read.kind
            );
            assert!(!read.sql.contains('?'), "{} must use $n", read.kind);
            for banned in ["INSERT", "DELETE", "UPDATE ", "LOCK TABLE", "pg_advisory"] {
                assert!(
                    !read.sql.contains(banned),
                    "{} contains {banned}",
                    read.kind
                );
            }
        }
        for guard in GUARDS {
            assert!(
                guard.condition.matches('$').count() == guard.bind_count,
                "{} placeholder count",
                guard.kind
            );
            assert!(!guard.condition.contains('?'), "{} must use $n", guard.kind);
            for banned in ["INSERT", "DELETE", "UPDATE ", "LOCK TABLE", "pg_advisory"] {
                assert!(
                    !guard.condition.contains(banned),
                    "{} contains {banned}",
                    guard.kind
                );
            }
        }
    }

    #[test]
    fn portal_reads_are_fixed_selects_with_exact_binds() {
        for (kind, binds) in [
            (RD_PORTAL_PURCHASE_WITNESS_STAFF, 6),
            (RD_PORTAL_PURCHASE_WITNESS_EXTERNAL, 5),
            (RD_PORTAL_ATTACHMENT_WITNESS, 2),
            (RD_PORTAL_ATTACHMENT_STAFF_AUTHORITY, 8),
            (RD_PORTAL_PURCHASE_SOURCE, 6),
            (RD_PORTAL_BINDING_SCOPE, 5),
            (RD_PORTAL_BINDING_FACTS_STAFF, 2),
            (RD_PORTAL_BINDING_FACTS_EXTERNAL, 5),
            (RD_PORTAL_IDENTITY_CURRENT, 5),
            (RD_PORTAL_PURCHASE_HISTORY, 1),
            (RD_PORTAL_PURCHASE_SETTLE_EXISTING, 1),
            (RD_PORTAL_PURCHASE_NEW_WORK, 1),
            (RD_PORTAL_WITHDRAW_LINK, 3),
        ] {
            let read = read_statement(kind).expect("read kind");
            assert!(is_read(kind));
            assert_eq!(read.bind_count, binds, "{kind}");
            assert!(read.sql.starts_with("SELECT "), "{kind}");
        }
        let purchase = read_statement(RD_PORTAL_PURCHASE_HISTORY).expect("purchase");
        assert!(purchase.sql.contains("sales-portal"));
        assert!(purchase.sql.contains("portal_purchase_scope.company_id"));
        assert!(purchase.sql.contains("portal_purchase_clock.now_ms"));
        assert!(purchase.sql.ends_with(") allowed"));
    }

    #[test]
    fn numbered_placeholders_convert_to_the_caller_dialect() {
        let values = vec![
            serde_json::json!("a"),
            serde_json::json!("b"),
            serde_json::json!("c"),
        ];
        let (sql, expanded) = question_placeholders("SELECT $1,$2,$3,$1", &values).expect("plan");
        assert_eq!(sql, "SELECT ?,?,?,?");
        assert_eq!(expanded.len(), 4);
        assert_eq!(expanded[3], serde_json::json!("a"));
        let (plain, same) = question_placeholders("SELECT ?", &values[..1]).expect("plain");
        assert_eq!(plain, "SELECT ?");
        assert_eq!(same.len(), 1);
        assert!(question_placeholders("SELECT $4", &values).is_none());
        assert!(question_placeholders("SELECT $0", &values).is_none());
        assert!(question_placeholders("SELECT $", &values).is_none());
    }
}
