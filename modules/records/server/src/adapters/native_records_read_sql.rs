//! Records-owned source image for a caller-owned PostgreSQL unit.
//!
//! The legacy `records/command-plan` route still returns this statement for
//! retained TypeScript callers. Native consumers call the connection-bound
//! port directly. Neither path owns the File or Legal read authorization.

use crate::adapters::field_service_record_scope::{
    FIELD_SERVICE_SOURCE_FRAGMENT_SQL, FIELD_SERVICE_SOURCE_SCOPE_BIND_COUNT,
    FIELD_WORKSPACE_RECORD_PROBE_SQL, FRAG_FIELD_SERVICE_SOURCE_RECORDS,
    RD_FIELD_WORKSPACE_RECORD_PROBE,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, RecordId};
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

/// A planned owner read. `values` are the caller's exact positional payload;
/// `bind_count` is validated by the transport before the statement is returned.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeReadStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub scope: &'static str,
}

/// Rust-owned guard-head contract for the TypeScript plan bridge
/// (`native-records-read.ts`): the exact fragment/point heads and bind
/// counts the bridge checks on every planned statement. Byte-identical to
/// the retired TypeScript literals; the bridge imports the same JSON.
#[cfg(test)]
pub const RECORDS_READ_GUARD_HEADS_JSON: &str = include_str!("records-read-guard-heads.json");

/// Native successor of the TypeScript `legalRequestAttachmentSourceImage`
/// literal. Files and Legal execute this statement on their already-open unit
/// with the unchanged `[id, company_id]` bind, so the request, its children,
/// events, approvals, steps and decisions come from one snapshot.
pub const RD_LEGAL_REQUEST_SOURCE_IMAGE: &str = "records_rd_legal_request_source_image";
/// One statement in two bind dialects: the retained `records/command-plan`
/// route answers the `?` dialect for the remaining TypeScript callers, and
/// native consumers execute the `$` dialect on their own connection.
/// `both_bind_dialects_stay_one_statement` pins them together, and the
/// TypeScript SHA-256 oracle reads the `?` literal byte-for-byte.
const SQL_LEGAL_REQUEST_SOURCE_IMAGE: &str = r#"SELECT jsonb_build_object('request',to_jsonb(r),'events',(SELECT jsonb_agg(to_jsonb(e) ORDER BY e.created_at,e.id) FROM employee_request_events e WHERE e.request_id=r.id AND e.company_id=r.company_id),'children',(SELECT jsonb_agg(to_jsonb(child) ORDER BY child.id) FROM employee_requests child WHERE child.parent_request_id=r.id AND child.company_id=r.company_id),'approvals',(SELECT jsonb_agg(jsonb_build_object('instance',to_jsonb(i),'steps',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.id) FROM approval_steps s WHERE s.instance_id=i.id),'decisions',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM approval_decisions d WHERE d.instance_id=i.id)) ORDER BY i.id) FROM approval_instances i WHERE i.record_id=r.id AND i.company_id=r.company_id))::text image FROM employee_requests r WHERE r.id=? AND r.company_id=?"#;
const PG_LEGAL_REQUEST_SOURCE_IMAGE: &str = r#"SELECT jsonb_build_object('request',to_jsonb(r),'events',(SELECT jsonb_agg(to_jsonb(e) ORDER BY e.created_at,e.id) FROM employee_request_events e WHERE e.request_id=r.id AND e.company_id=r.company_id),'children',(SELECT jsonb_agg(to_jsonb(child) ORDER BY child.id) FROM employee_requests child WHERE child.parent_request_id=r.id AND child.company_id=r.company_id),'approvals',(SELECT jsonb_agg(jsonb_build_object('instance',to_jsonb(i),'steps',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.id) FROM approval_steps s WHERE s.instance_id=i.id),'decisions',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM approval_decisions d WHERE d.instance_id=i.id)) ORDER BY i.id) FROM approval_instances i WHERE i.record_id=r.id AND i.company_id=r.company_id))::text image FROM employee_requests r WHERE r.id=$1 AND r.company_id=$2"#;
const READ_LEGAL_REQUEST_SOURCE_IMAGE: NativeReadStatement = NativeReadStatement {
    kind: RD_LEGAL_REQUEST_SOURCE_IMAGE,
    sql: SQL_LEGAL_REQUEST_SOURCE_IMAGE,
    bind_count: 2,
    scope: "holding",
};

/// Native successors of the fixed Records employee-request point reads and
/// their bounded detail aggregates. Each keeps the retired TypeScript literal
/// and positional binds; the caller executes it on its already-open unit.
pub const RD_EMPLOYEE_REQUEST_ROW: &str = "records_rd_employee_request_row";
pub const RD_EMPLOYEE_REQUEST_EVENTS: &str = "records_rd_employee_request_events";
pub const RD_EMPLOYEE_REQUEST_CHILDREN: &str = "records_rd_employee_request_children";
const SQL_EMPLOYEE_REQUEST_ROW: &str =
    "SELECT * FROM employee_requests WHERE id=? AND company_id=?";
const SQL_EMPLOYEE_REQUEST_EVENTS: &str = r#"SELECT e.id,e.action,e.actor_id,COALESCE((SELECT legal_name FROM hr_people p WHERE p.company_id=e.company_id AND p.user_id=e.actor_id AND p.merged_into_id IS NULL LIMIT 1),'Company member') actor_name,e.note,e.evidence_json,e.request_version,e.created_at FROM employee_request_events e WHERE request_id=? AND company_id=? ORDER BY created_at,id LIMIT 250"#;
const SQL_EMPLOYEE_REQUEST_CHILDREN: &str = "SELECT id,title,kind,state FROM employee_requests WHERE parent_request_id=? AND company_id=? ORDER BY created_at LIMIT 50";

/// Native successors of the Records workflow-document detail/page reads. The
/// table is selected by the kind; the detail and page predicates stay exact.
pub const RD_WORKFLOW_DOCUMENT_REQUEST: &str = "records_rd_workflow_document_request";
pub const RD_WORKFLOW_DOCUMENT_RECORD: &str = "records_rd_workflow_document_record";
pub const RD_WORKFLOW_DOCUMENT_PAGE_REQUEST: &str = "records_rd_workflow_document_page_request";
pub const RD_WORKFLOW_DOCUMENT_PAGE_RECORD: &str = "records_rd_workflow_document_page_record";
const SQL_WORKFLOW_DOCUMENT_REQUEST: &str =
    "SELECT * FROM employee_requests WHERE company_id=? AND id=?";
const SQL_WORKFLOW_DOCUMENT_RECORD: &str =
    "SELECT * FROM workspace_records WHERE company_id=? AND id=?";
const SQL_WORKFLOW_DOCUMENT_PAGE_REQUEST: &str =
    "SELECT * FROM employee_requests WHERE company_id=? AND id>? ORDER BY id LIMIT 100";
const SQL_WORKFLOW_DOCUMENT_PAGE_RECORD: &str =
    "SELECT * FROM workspace_records WHERE company_id=? AND id>? ORDER BY id LIMIT 100";

/// Native successors of the Records workflow flow-routing source reads. The
/// owner fixed join keeps the retired Commerce projection bytes and the
/// caller's `[company_id]` / `[source_id, company_id]` binds.
pub const RD_FLOW_ROUTING_WORKFLOW_REQUESTS: &str = "records_rd_flow_routing_workflow_requests";
pub const RD_FLOW_ROUTING_DEFINITIONS_REQUEST: &str = "records_rd_flow_routing_definitions_request";
const SQL_FLOW_ROUTING_WORKFLOW_REQUESTS: &str = r#"SELECT f.id source_id,r.requester_user_id,r.created_by,r.approval_json FROM employee_requests r JOIN (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f ON f.order_id=r.purchase_order_id JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=f.order_id AND o.company_id=r.company_id WHERE r.company_id=?"#;
const SQL_FLOW_ROUTING_DEFINITIONS_REQUEST: &str = r#"SELECT r.requester_user_id,r.created_by,r.approval_json FROM employee_requests r JOIN (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f ON f.order_id=r.purchase_order_id JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=f.order_id AND o.company_id=r.company_id WHERE f.id=? AND r.company_id=?"#;

/// Native successor of the Records source-policy task grant probe. The owner
/// fixed SELECT keeps the exact Identity Access assignment projection and the
/// caller's `[assignment, company, user, role, now, now]` binds.
pub const RD_SOURCE_POLICY_ASSIGNMENT_GRANT: &str = "records_rd_source_policy_assignment_grant";
const SQL_SOURCE_POLICY_ASSIGNMENT_GRANT: &str = r#"SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) assignments WHERE id=? AND company_id=? AND user_id=? AND role=? AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?) AND iam_role_allows(role,company_id,'records.read')"#;

/// Native successors of the three scope variants of the workspace-record point
/// read. The selected scope binds `[module, record, company]` or
/// `[module, record, company, branch|department]`.
pub const RD_WORKSPACE_RECORD_COMPANY: &str = "records_rd_workspace_record_company";
pub const RD_WORKSPACE_RECORD_BRANCH: &str = "records_rd_workspace_record_branch";
pub const RD_WORKSPACE_RECORD_DEPARTMENT: &str = "records_rd_workspace_record_department";
/// The three scope variants share one planned row head; only the scope
/// tail differs. Folded once here (OCW981,
/// retire.records.row-projection-head) so the variants cannot drift and
/// the TypeScript SHA pins in `native-records-read.test.ts` keep passing
/// on the rendered bytes.
macro_rules! workspace_record_sql {
    ($tail:literal) => {
        concat!(
            r#"SELECT module_id,id,section_id,title,description,status,fields_json,version,created_by,updated_at
    FROM workspace_records WHERE archived_at IS NULL AND module_id=? AND id=? AND company_id=?"#,
            $tail
        )
    };
}
const SQL_WORKSPACE_RECORD_COMPANY: &str = workspace_record_sql!("");
const SQL_WORKSPACE_RECORD_BRANCH: &str = workspace_record_sql!(" AND branch_id=?");
const SQL_WORKSPACE_RECORD_DEPARTMENT: &str = workspace_record_sql!(" AND department_id=?");

/// Native successor of the Commerce entrypoint linked-request read.
pub const RD_COMMERCE_ENTRYPOINT_LINKED_REQUEST: &str =
    "records_rd_commerce_entrypoint_linked_request";
const SQL_COMMERCE_ENTRYPOINT_LINKED_REQUEST: &str =
    "SELECT id,title FROM employee_requests WHERE company_id=? AND purchase_order_id=?";

/// Marker at which a validated caller-unit purchase fragment is spliced into
/// a fragment-kind template. Fragment kinds carry only their template binds
/// in `bind_count`; the assembled statement's placeholders are the template
/// binds followed by the fragment's own placeholders, in caller order.
pub const FRAGMENT_MARKER: &str = "__ERPX_RECORDS_FRAGMENT__";

/// Marker at which the validated module IN-list placeholders are generated
/// for search fragment kinds. The Rust owner builds the `?,?,…` list from
/// the validated module count; callers never supply placeholder text.
pub const MODULE_LIST_MARKER: &str = "__ERPX_RECORDS_MODULE_LIST__";

/// Native successors of the workspace-record search read (`records.ts`
/// site 2): clocked (finance search clock CTE present) and unclocked
/// variants of the three scope variants. Template binds are
/// `[…scope, term, term]`; fragment binds and module binds follow in
/// caller order.
pub const RD_WORKSPACE_SEARCH_CLOCK_COMPANY: &str = "records_rd_workspace_search_clock_company";
pub const RD_WORKSPACE_SEARCH_CLOCK_BRANCH: &str = "records_rd_workspace_search_clock_branch";
pub const RD_WORKSPACE_SEARCH_CLOCK_DEPARTMENT: &str =
    "records_rd_workspace_search_clock_department";
pub const RD_WORKSPACE_SEARCH_NOCLOCK_COMPANY: &str =
    "records_rd_workspace_search_noclock_company";
pub const RD_WORKSPACE_SEARCH_NOCLOCK_BRANCH: &str = "records_rd_workspace_search_noclock_branch";
pub const RD_WORKSPACE_SEARCH_NOCLOCK_DEPARTMENT: &str =
    "records_rd_workspace_search_noclock_department";
const SQL_WORKSPACE_SEARCH_CLOCK_COMPANY: &str = r#"WITH finance_search_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT module_id,id,title,status,version FROM workspace_records WHERE archived_at IS NULL AND company_id=?
    AND __ERPX_RECORDS_FRAGMENT__ AND module_id IN (__ERPX_RECORDS_MODULE_LIST__) AND (module_id||'/'||id ILIKE ? OR title ILIKE ?) ORDER BY updated_at DESC LIMIT 12"#;
const SQL_WORKSPACE_SEARCH_CLOCK_BRANCH: &str = r#"WITH finance_search_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT module_id,id,title,status,version FROM workspace_records WHERE archived_at IS NULL AND company_id=? AND branch_id=?
    AND __ERPX_RECORDS_FRAGMENT__ AND module_id IN (__ERPX_RECORDS_MODULE_LIST__) AND (module_id||'/'||id ILIKE ? OR title ILIKE ?) ORDER BY updated_at DESC LIMIT 12"#;
const SQL_WORKSPACE_SEARCH_CLOCK_DEPARTMENT: &str = r#"WITH finance_search_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT module_id,id,title,status,version FROM workspace_records WHERE archived_at IS NULL AND company_id=? AND department_id=?
    AND __ERPX_RECORDS_FRAGMENT__ AND module_id IN (__ERPX_RECORDS_MODULE_LIST__) AND (module_id||'/'||id ILIKE ? OR title ILIKE ?) ORDER BY updated_at DESC LIMIT 12"#;
const SQL_WORKSPACE_SEARCH_NOCLOCK_COMPANY: &str = r#"SELECT module_id,id,title,status,version FROM workspace_records WHERE archived_at IS NULL AND company_id=?
    AND __ERPX_RECORDS_FRAGMENT__ AND module_id IN (__ERPX_RECORDS_MODULE_LIST__) AND (module_id||'/'||id ILIKE ? OR title ILIKE ?) ORDER BY updated_at DESC LIMIT 12"#;
const SQL_WORKSPACE_SEARCH_NOCLOCK_BRANCH: &str = r#"SELECT module_id,id,title,status,version FROM workspace_records WHERE archived_at IS NULL AND company_id=? AND branch_id=?
    AND __ERPX_RECORDS_FRAGMENT__ AND module_id IN (__ERPX_RECORDS_MODULE_LIST__) AND (module_id||'/'||id ILIKE ? OR title ILIKE ?) ORDER BY updated_at DESC LIMIT 12"#;
const SQL_WORKSPACE_SEARCH_NOCLOCK_DEPARTMENT: &str = r#"SELECT module_id,id,title,status,version FROM workspace_records WHERE archived_at IS NULL AND company_id=? AND department_id=?
    AND __ERPX_RECORDS_FRAGMENT__ AND module_id IN (__ERPX_RECORDS_MODULE_LIST__) AND (module_id||'/'||id ILIKE ? OR title ILIKE ?) ORDER BY updated_at DESC LIMIT 12"#;

const READ_EMPLOYEE_REQUEST_ROW: NativeReadStatement = NativeReadStatement {
    kind: RD_EMPLOYEE_REQUEST_ROW,
    sql: SQL_EMPLOYEE_REQUEST_ROW,
    bind_count: 2,
    scope: "holding",
};
const READ_EMPLOYEE_REQUEST_EVENTS: NativeReadStatement = NativeReadStatement {
    kind: RD_EMPLOYEE_REQUEST_EVENTS,
    sql: SQL_EMPLOYEE_REQUEST_EVENTS,
    bind_count: 2,
    scope: "holding",
};
const READ_EMPLOYEE_REQUEST_CHILDREN: NativeReadStatement = NativeReadStatement {
    kind: RD_EMPLOYEE_REQUEST_CHILDREN,
    sql: SQL_EMPLOYEE_REQUEST_CHILDREN,
    bind_count: 2,
    scope: "holding",
};
const READ_WORKFLOW_DOCUMENT_REQUEST: NativeReadStatement = NativeReadStatement {
    kind: RD_WORKFLOW_DOCUMENT_REQUEST,
    sql: SQL_WORKFLOW_DOCUMENT_REQUEST,
    bind_count: 2,
    scope: "holding",
};
const READ_WORKFLOW_DOCUMENT_RECORD: NativeReadStatement = NativeReadStatement {
    kind: RD_WORKFLOW_DOCUMENT_RECORD,
    sql: SQL_WORKFLOW_DOCUMENT_RECORD,
    bind_count: 2,
    scope: "holding",
};
const READ_WORKFLOW_DOCUMENT_PAGE_REQUEST: NativeReadStatement = NativeReadStatement {
    kind: RD_WORKFLOW_DOCUMENT_PAGE_REQUEST,
    sql: SQL_WORKFLOW_DOCUMENT_PAGE_REQUEST,
    bind_count: 2,
    scope: "holding",
};
const READ_WORKFLOW_DOCUMENT_PAGE_RECORD: NativeReadStatement = NativeReadStatement {
    kind: RD_WORKFLOW_DOCUMENT_PAGE_RECORD,
    sql: SQL_WORKFLOW_DOCUMENT_PAGE_RECORD,
    bind_count: 2,
    scope: "holding",
};
const READ_FLOW_ROUTING_WORKFLOW_REQUESTS: NativeReadStatement = NativeReadStatement {
    kind: RD_FLOW_ROUTING_WORKFLOW_REQUESTS,
    sql: SQL_FLOW_ROUTING_WORKFLOW_REQUESTS,
    bind_count: 1,
    scope: "holding",
};
const READ_FLOW_ROUTING_DEFINITIONS_REQUEST: NativeReadStatement = NativeReadStatement {
    kind: RD_FLOW_ROUTING_DEFINITIONS_REQUEST,
    sql: SQL_FLOW_ROUTING_DEFINITIONS_REQUEST,
    bind_count: 2,
    scope: "holding",
};
const READ_SOURCE_POLICY_ASSIGNMENT_GRANT: NativeReadStatement = NativeReadStatement {
    kind: RD_SOURCE_POLICY_ASSIGNMENT_GRANT,
    sql: SQL_SOURCE_POLICY_ASSIGNMENT_GRANT,
    bind_count: 6,
    scope: "holding",
};
const READ_WORKSPACE_RECORD_COMPANY: NativeReadStatement = NativeReadStatement {
    kind: RD_WORKSPACE_RECORD_COMPANY,
    sql: SQL_WORKSPACE_RECORD_COMPANY,
    bind_count: 3,
    scope: "holding",
};
const READ_WORKSPACE_RECORD_BRANCH: NativeReadStatement = NativeReadStatement {
    kind: RD_WORKSPACE_RECORD_BRANCH,
    sql: SQL_WORKSPACE_RECORD_BRANCH,
    bind_count: 4,
    scope: "holding",
};
const READ_WORKSPACE_RECORD_DEPARTMENT: NativeReadStatement = NativeReadStatement {
    kind: RD_WORKSPACE_RECORD_DEPARTMENT,
    sql: SQL_WORKSPACE_RECORD_DEPARTMENT,
    bind_count: 4,
    scope: "holding",
};
const READ_COMMERCE_ENTRYPOINT_LINKED_REQUEST: NativeReadStatement = NativeReadStatement {
    kind: RD_COMMERCE_ENTRYPOINT_LINKED_REQUEST,
    sql: SQL_COMMERCE_ENTRYPOINT_LINKED_REQUEST,
    bind_count: 2,
    scope: "holding",
};
const READ_WORKSPACE_SEARCH_CLOCK_COMPANY: NativeReadStatement = NativeReadStatement {
    kind: RD_WORKSPACE_SEARCH_CLOCK_COMPANY,
    sql: SQL_WORKSPACE_SEARCH_CLOCK_COMPANY,
    bind_count: 3,
    scope: "holding",
};
const READ_WORKSPACE_SEARCH_CLOCK_BRANCH: NativeReadStatement = NativeReadStatement {
    kind: RD_WORKSPACE_SEARCH_CLOCK_BRANCH,
    sql: SQL_WORKSPACE_SEARCH_CLOCK_BRANCH,
    bind_count: 4,
    scope: "holding",
};
const READ_WORKSPACE_SEARCH_CLOCK_DEPARTMENT: NativeReadStatement = NativeReadStatement {
    kind: RD_WORKSPACE_SEARCH_CLOCK_DEPARTMENT,
    sql: SQL_WORKSPACE_SEARCH_CLOCK_DEPARTMENT,
    bind_count: 4,
    scope: "holding",
};
const READ_WORKSPACE_SEARCH_NOCLOCK_COMPANY: NativeReadStatement = NativeReadStatement {
    kind: RD_WORKSPACE_SEARCH_NOCLOCK_COMPANY,
    sql: SQL_WORKSPACE_SEARCH_NOCLOCK_COMPANY,
    bind_count: 3,
    scope: "holding",
};
const READ_WORKSPACE_SEARCH_NOCLOCK_BRANCH: NativeReadStatement = NativeReadStatement {
    kind: RD_WORKSPACE_SEARCH_NOCLOCK_BRANCH,
    sql: SQL_WORKSPACE_SEARCH_NOCLOCK_BRANCH,
    bind_count: 4,
    scope: "holding",
};
const READ_WORKSPACE_SEARCH_NOCLOCK_DEPARTMENT: NativeReadStatement = NativeReadStatement {
    kind: RD_WORKSPACE_SEARCH_NOCLOCK_DEPARTMENT,
    sql: SQL_WORKSPACE_SEARCH_NOCLOCK_DEPARTMENT,
    bind_count: 4,
    scope: "holding",
};
/// Field Service partition fragment kind (`records_frag_field_service_*`):
/// the statement is the rendered predicate fragment itself, binds `[]`.
/// The fragment planner dispatches it in `plan_read` with the same
/// zero-bind validation; the listed statement keeps the kind resolvable
/// here byte-identically (it carries no fragment marker, so it never
/// assembles as a fragment template read).
const READ_FIELD_SERVICE_SOURCE_RECORDS: NativeReadStatement = NativeReadStatement {
    kind: FRAG_FIELD_SERVICE_SOURCE_RECORDS,
    sql: FIELD_SERVICE_SOURCE_FRAGMENT_SQL,
    bind_count: FIELD_SERVICE_SOURCE_SCOPE_BIND_COUNT,
    scope: "holding",
};
/// Field Service workspace-record point probe (`records_rd_field_*`):
/// the owner-fixed `workspaceRecordProbe` statement, binds `[id]`.
/// `plan_read` additionally validates the non-empty id before resolving.
const READ_FIELD_WORKSPACE_RECORD_PROBE: NativeReadStatement = NativeReadStatement {
    kind: RD_FIELD_WORKSPACE_RECORD_PROBE,
    sql: FIELD_WORKSPACE_RECORD_PROBE_SQL,
    bind_count: 1,
    scope: "holding",
};

const READS: &[NativeReadStatement] = &[
    READ_LEGAL_REQUEST_SOURCE_IMAGE,
    READ_EMPLOYEE_REQUEST_ROW,
    READ_EMPLOYEE_REQUEST_EVENTS,
    READ_EMPLOYEE_REQUEST_CHILDREN,
    READ_WORKFLOW_DOCUMENT_REQUEST,
    READ_WORKFLOW_DOCUMENT_RECORD,
    READ_WORKFLOW_DOCUMENT_PAGE_REQUEST,
    READ_WORKFLOW_DOCUMENT_PAGE_RECORD,
    READ_FLOW_ROUTING_WORKFLOW_REQUESTS,
    READ_FLOW_ROUTING_DEFINITIONS_REQUEST,
    READ_SOURCE_POLICY_ASSIGNMENT_GRANT,
    READ_WORKSPACE_RECORD_COMPANY,
    READ_WORKSPACE_RECORD_BRANCH,
    READ_WORKSPACE_RECORD_DEPARTMENT,
    READ_COMMERCE_ENTRYPOINT_LINKED_REQUEST,
    READ_WORKSPACE_SEARCH_CLOCK_COMPANY,
    READ_WORKSPACE_SEARCH_CLOCK_BRANCH,
    READ_WORKSPACE_SEARCH_CLOCK_DEPARTMENT,
    READ_WORKSPACE_SEARCH_NOCLOCK_COMPANY,
    READ_WORKSPACE_SEARCH_NOCLOCK_BRANCH,
    READ_WORKSPACE_SEARCH_NOCLOCK_DEPARTMENT,
    READ_FIELD_SERVICE_SOURCE_RECORDS,
    READ_FIELD_WORKSPACE_RECORD_PROBE,
];

/// Resolve an allow-listed owner read kind to its planned statement.
pub fn read_statement(kind: &str) -> Option<&'static NativeReadStatement> {
    READS.iter().find(|statement| statement.kind == kind)
}

/// Whether a kind is a fragment read whose fixed template carries exactly
/// one purchase-fragment marker.
pub fn is_fragment_read(kind: &str) -> bool {
    read_statement(kind).is_some_and(|statement| {
        statement.sql.matches(FRAGMENT_MARKER).count() == 1
    })
}

/// Assemble a fragment-kind statement by splicing the caller-supplied
/// fragment at the marker. Mirrors the Operations/Collaboration fragment
/// planner guards, widened for owner purchase fragments: the fragment must
/// be non-empty, at most 512 KiB, and contain no `;` or comment markers.
/// Unknown kinds resolve to `None`; non-fragment kinds, unsafe fragments,
/// and templates without exactly one marker fail closed as `Err`.
pub fn assembled_fragment_read(kind: &str, fragment: &str) -> Option<Result<String, ()>> {
    let statement = read_statement(kind)?;
    if fragment.is_empty()
        || fragment.chars().count() > 512 * 1024
        || fragment.contains(';')
        || fragment.contains("--")
        || fragment.contains("/*")
        || fragment.contains("*/")
        || statement.sql.matches(FRAGMENT_MARKER).count() != 1
    {
        return Some(Err(()));
    }
    Some(Ok(statement.sql.replace(FRAGMENT_MARKER, fragment)))
}

/// Whether a kind is a search fragment read whose template also carries
/// exactly one module-list marker.
pub fn is_search_read(kind: &str) -> bool {
    read_statement(kind).is_some_and(|statement| {
        statement.sql.matches(MODULE_LIST_MARKER).count() == 1
    })
}

/// Assemble a search fragment-kind statement: splice the validated
/// fragment at the fragment marker and generate the module IN-list
/// placeholders (`?,?,…`, comma-joined with no spaces, matching the
/// retained TypeScript composition) from the validated module count.
/// The fragment guards are those of [`assembled_fragment_read`]; the
/// module count must be in `1..=128`. Unknown kinds resolve to `None`;
/// non-search kinds, unsafe fragments, invalid counts, and templates
/// without exactly one of each marker fail closed as `Err`.
pub fn assembled_search_fragment_read(
    kind: &str,
    fragment: &str,
    module_count: usize,
) -> Option<Result<String, ()>> {
    let statement = read_statement(kind)?;
    if fragment.is_empty()
        || fragment.chars().count() > 512 * 1024
        || fragment.contains(';')
        || fragment.contains("--")
        || fragment.contains("/*")
        || fragment.contains("*/")
        || !(1..=128).contains(&module_count)
        || statement.sql.matches(FRAGMENT_MARKER).count() != 1
        || statement.sql.matches(MODULE_LIST_MARKER).count() != 1
    {
        return Some(Err(()));
    }
    let placeholders = std::iter::repeat_n("?", module_count)
        .collect::<Vec<_>>()
        .join(",");
    Some(Ok(statement
        .sql
        .replace(FRAGMENT_MARKER, fragment)
        .replace(MODULE_LIST_MARKER, &placeholders)))
}

/// Take the source leases on the caller's connection, in the established order,
/// before it observes any protected source. Use the canonical Holding search
/// path and the enclosing owner's transaction and lock order.
pub async fn lock_legal_request_attachment_sources(
    connection: &mut PgConnection,
) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("RECORDS_LEGAL_REQUEST_TRANSACTION_REQUIRED").into());
    }
    sqlx::query("LOCK TABLE employee_requests,employee_request_events IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut *connection)
        .await?;
    sqlx::query("LOCK TABLE approval_instances,approval_steps,approval_decisions IN SHARE ROW EXCLUSIVE MODE")
        .execute(connection)
        .await?;
    Ok(())
}

/// Observe the exact unredacted owner image on the consumer's already-open,
/// source-leased serializable transaction. The image is a change witness for
/// the authorized evidence read and must never be returned to an HTTP caller.
pub async fn legal_request_attachment_source_image(
    connection: &mut PgConnection,
    company: &CompanyId,
    request: &RecordId,
) -> Result<Option<String>, Error> {
    if !connection.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *connection)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("RECORDS_LEGAL_REQUEST_SERIALIZABLE_REQUIRED").into());
    }
    Ok(sqlx::query_scalar(PG_LEGAL_REQUEST_SOURCE_IMAGE)
        .bind(request.as_str())
        .bind(company.as_str())
        .fetch_optional(connection)
        .await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::field_service_record_scope::{
        FIELD_SERVICE_SOURCE_FRAGMENT_SQL, FRAG_FIELD_SERVICE_SOURCE_RECORDS,
        RD_FIELD_WORKSPACE_RECORD_PROBE,
    };

    #[test]
    fn legal_request_source_image_is_holding_scoped_and_ledger_free() {
        let read = read_statement(RD_LEGAL_REQUEST_SOURCE_IMAGE).expect("read kind");
        let upper = read.sql.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT"), "{}", read.kind);
        assert!(!upper.contains("INSERT"));
        assert!(!upper.contains("UPDATE"));
        assert!(!upper.contains("DELETE"));
        assert!(!upper.contains("LOCK TABLE"));
        assert!(!upper.contains(";"));
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), 2);
        assert_eq!(read.scope, "holding");
        assert!(read_statement("records_rd_unknown").is_none());
    }

    #[test]
    fn legal_request_source_image_keeps_the_retired_projection_and_scope() {
        let read = read_statement(RD_LEGAL_REQUEST_SOURCE_IMAGE).expect("read kind");
        assert!(read
            .sql
            .contains("jsonb_build_object('request',to_jsonb(r)"));
        assert!(read.sql.contains("ORDER BY e.created_at,e.id"));
        assert!(read.sql.contains("child.parent_request_id=r.id"));
        assert!(read
            .sql
            .contains("FROM approval_instances i WHERE i.record_id=r.id"));
        assert!(read.sql.contains("ORDER BY s.id"));
        assert!(read.sql.contains("ORDER BY d.id"));
        assert!(read.sql.contains("WHERE r.id=? AND r.company_id=?"));
    }

    #[test]
    fn every_registered_read_is_a_bounded_select() {
        assert_eq!(READS.len(), 23);
        for read in READS {
            let upper = read.sql.to_ascii_uppercase();
            if read.kind == FRAG_FIELD_SERVICE_SOURCE_RECORDS {
                // The Field partition kind registers the rendered
                // predicate fragment itself, not a SELECT statement.
                assert_eq!(read.sql, FIELD_SERVICE_SOURCE_FRAGMENT_SQL, "{}", read.kind);
            } else {
                assert!(
                    upper.starts_with("SELECT")
                        || upper.starts_with(
                            "WITH FINANCE_SEARCH_CLOCK AS MATERIALIZED(SELECT "
                        ),
                    "{}",
                    read.kind
                );
            }
            assert!(!upper.contains("INSERT"), "{}", read.kind);
            assert!(!upper.contains(" UPDATE "), "{}", read.kind);
            assert!(!upper.contains("DELETE"), "{}", read.kind);
            assert!(!upper.contains("FOR UPDATE"), "{}", read.kind);
            assert!(!upper.contains("FOR SHARE"), "{}", read.kind);
            assert!(!upper.contains("LOCK TABLE"), "{}", read.kind);
            assert!(!read.sql.contains(';'), "{}", read.kind);
            assert_eq!(
                read.sql.matches('?').count(),
                read.bind_count,
                "{}",
                read.kind
            );
            assert_eq!(read.scope, "holding", "{}", read.kind);
            assert!(read_statement(read.kind).is_some(), "{}", read.kind);
        }
        assert!(read_statement("records_rd_unknown").is_none());
    }

    #[test]
    fn field_service_kinds_keep_the_owner_probe_bytes_and_binds() {
        use crate::adapters::field_service_record_scope::{
            FIELD_SERVICE_SOURCE_SCOPE_BIND_COUNT, FIELD_WORKSPACE_RECORD_PROBE_BIND_COUNT,
        };
        let fragment = read_statement(FRAG_FIELD_SERVICE_SOURCE_RECORDS).expect("frag kind");
        assert_eq!(fragment.sql, FIELD_SERVICE_SOURCE_FRAGMENT_SQL);
        assert_eq!(fragment.bind_count, FIELD_SERVICE_SOURCE_SCOPE_BIND_COUNT);
        assert_eq!(fragment.scope, "holding");
        assert!(!is_fragment_read(FRAG_FIELD_SERVICE_SOURCE_RECORDS));
        assert_eq!(
            assembled_fragment_read(FRAG_FIELD_SERVICE_SOURCE_RECORDS, "TRUE"),
            Some(Err(()))
        );
        let probe = read_statement(RD_FIELD_WORKSPACE_RECORD_PROBE).expect("probe kind");
        assert_eq!(probe.sql, FIELD_WORKSPACE_RECORD_PROBE_SQL);
        assert_eq!(probe.bind_count, FIELD_WORKSPACE_RECORD_PROBE_BIND_COUNT);
        assert_eq!(probe.scope, "holding");
        assert!(probe
            .sql
            .starts_with("SELECT 1 FROM (SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders) native_field_record WHERE id=?"));
        assert!(!is_fragment_read(RD_FIELD_WORKSPACE_RECORD_PROBE));
    }

    #[test]
    fn retired_point_reads_keep_their_exact_columns_and_binds() {
        let cases = [
            (
                RD_EMPLOYEE_REQUEST_ROW,
                "SELECT * FROM employee_requests WHERE id=? AND company_id=?",
            ),
            (
                RD_EMPLOYEE_REQUEST_CHILDREN,
                "SELECT id,title,kind,state FROM employee_requests WHERE parent_request_id=? AND company_id=? ORDER BY created_at LIMIT 50",
            ),
            (
                RD_WORKFLOW_DOCUMENT_REQUEST,
                "SELECT * FROM employee_requests WHERE company_id=? AND id=?",
            ),
            (
                RD_WORKFLOW_DOCUMENT_RECORD,
                "SELECT * FROM workspace_records WHERE company_id=? AND id=?",
            ),
            (
                RD_WORKFLOW_DOCUMENT_PAGE_REQUEST,
                "SELECT * FROM employee_requests WHERE company_id=? AND id>? ORDER BY id LIMIT 100",
            ),
            (
                RD_WORKFLOW_DOCUMENT_PAGE_RECORD,
                "SELECT * FROM workspace_records WHERE company_id=? AND id>? ORDER BY id LIMIT 100",
            ),
            (
                RD_COMMERCE_ENTRYPOINT_LINKED_REQUEST,
                "SELECT id,title FROM employee_requests WHERE company_id=? AND purchase_order_id=?",
            ),
        ];
        for (kind, literal) in cases {
            assert_eq!(read_statement(kind).expect("read kind").sql, literal);
        }
        assert!(read_statement(RD_EMPLOYEE_REQUEST_EVENTS)
            .expect("events kind")
            .sql
            .contains("COALESCE((SELECT legal_name FROM hr_people p"));
    }

    #[test]
    fn scope_and_flow_reads_keep_the_retired_join_and_predicates() {
        let workflow = read_statement(RD_FLOW_ROUTING_WORKFLOW_REQUESTS).expect("workflow kind");
        assert!(workflow.sql.contains("FROM employee_requests r JOIN ("));
        assert!(workflow
            .sql
            .contains(") f ON f.order_id=r.purchase_order_id JOIN ("));
        assert!(workflow
            .sql
            .contains(") o ON o.id=f.order_id AND o.company_id=r.company_id"));
        assert!(workflow.sql.ends_with("WHERE r.company_id=?"));
        let definitions =
            read_statement(RD_FLOW_ROUTING_DEFINITIONS_REQUEST).expect("definitions kind");
        assert!(definitions.sql.ends_with("WHERE f.id=? AND r.company_id=?"));

        let grant = read_statement(RD_SOURCE_POLICY_ASSIGNMENT_GRANT).expect("grant kind");
        assert!(grant.sql.starts_with("SELECT 1 FROM (SELECT \"id\""));
        assert!(grant
            .sql
            .contains("FROM assignments) assignments WHERE id=?"));
        assert!(grant
            .sql
            .ends_with("iam_role_allows(role,company_id,'records.read')"));

        for (kind, scoped) in [
            (
                RD_WORKSPACE_RECORD_COMPANY,
                "AND module_id=? AND id=? AND company_id=?",
            ),
            (
                RD_WORKSPACE_RECORD_BRANCH,
                "AND module_id=? AND id=? AND company_id=? AND branch_id=?",
            ),
            (
                RD_WORKSPACE_RECORD_DEPARTMENT,
                "AND module_id=? AND id=? AND company_id=? AND department_id=?",
            ),
        ] {
            let read = read_statement(kind).expect("record kind");
            assert!(read.sql.starts_with("SELECT module_id,id,section_id"));
            assert!(read.sql.contains("\n    FROM workspace_records"));
            assert!(read.sql.ends_with(scoped), "{}", kind);
        }
    }

    #[test]
    fn workspace_record_variants_keep_the_retired_bytes_through_the_fold() {
        let head = "SELECT module_id,id,section_id,title,description,status,fields_json,version,created_by,updated_at\n    FROM workspace_records WHERE archived_at IS NULL AND module_id=? AND id=? AND company_id=?";
        assert_eq!(read_statement(RD_WORKSPACE_RECORD_COMPANY).expect("company kind").sql, head);
        assert_eq!(
            read_statement(RD_WORKSPACE_RECORD_BRANCH).expect("branch kind").sql,
            format!("{head} AND branch_id=?")
        );
        assert_eq!(
            read_statement(RD_WORKSPACE_RECORD_DEPARTMENT).expect("department kind").sql,
            format!("{head} AND department_id=?")
        );
        // Byte lengths behind the TypeScript SHA-256 pins
        // (968f8314… / 4b20d343… / ac31b9ee…) in
        // tests/unit/records/native-records-read.test.ts.
        assert_eq!(SQL_WORKSPACE_RECORD_COMPANY.len(), 192);
        assert_eq!(SQL_WORKSPACE_RECORD_BRANCH.len(), 208);
        assert_eq!(SQL_WORKSPACE_RECORD_DEPARTMENT.len(), 212);
    }

    #[test]
    fn workspace_search_fragment_templates_keep_the_retired_skeleton() {
        let clock = "WITH finance_search_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) ";
        for (kind, binds, scoped, clocked) in [
            (RD_WORKSPACE_SEARCH_CLOCK_COMPANY, 3, "company_id=?", true),
            (RD_WORKSPACE_SEARCH_CLOCK_BRANCH, 4, "company_id=? AND branch_id=?", true),
            (
                RD_WORKSPACE_SEARCH_CLOCK_DEPARTMENT,
                4,
                "company_id=? AND department_id=?",
                true,
            ),
            (RD_WORKSPACE_SEARCH_NOCLOCK_COMPANY, 3, "company_id=?", false),
            (RD_WORKSPACE_SEARCH_NOCLOCK_BRANCH, 4, "company_id=? AND branch_id=?", false),
            (
                RD_WORKSPACE_SEARCH_NOCLOCK_DEPARTMENT,
                4,
                "company_id=? AND department_id=?",
                false,
            ),
        ] {
            let read = read_statement(kind).expect("search kind");
            let expected = format!(
                "{}SELECT module_id,id,title,status,version FROM workspace_records WHERE archived_at IS NULL AND {}\n    AND __ERPX_RECORDS_FRAGMENT__ AND module_id IN (__ERPX_RECORDS_MODULE_LIST__) AND (module_id||'/'||id ILIKE ? OR title ILIKE ?) ORDER BY updated_at DESC LIMIT 12",
                if clocked { clock } else { "" },
                scoped,
            );
            assert_eq!(read.sql, expected, "{}", kind);
            assert_eq!(read.sql.matches('?').count(), binds, "{}", kind);
            assert_eq!(read.bind_count, binds, "{}", kind);
            assert!(is_fragment_read(kind), "{}", kind);
            assert!(is_search_read(kind), "{}", kind);
        }
        assert!(!is_search_read(RD_EMPLOYEE_REQUEST_ROW));
    }

    #[test]
    fn assembled_search_fragment_read_generates_the_module_list() {
        let assembled = assembled_search_fragment_read(
            RD_WORKSPACE_SEARCH_CLOCK_COMPANY,
            "TRUE AND x=?",
            3,
        )
        .expect("known kind")
        .expect("safe fragment and count");
        assert!(assembled.starts_with(
            "WITH finance_search_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT module_id,id,title,status,version FROM workspace_records WHERE archived_at IS NULL AND company_id=?\n    AND TRUE AND x=? AND module_id IN (?,?,?) AND (module_id||'/'||id ILIKE ? OR title ILIKE ?) ORDER BY updated_at DESC LIMIT 12"
        ));
        assert!(!assembled.contains(FRAGMENT_MARKER));
        assert!(!assembled.contains(MODULE_LIST_MARKER));
        // Bind arithmetic: template + fragment + module placeholders.
        let read = read_statement(RD_WORKSPACE_SEARCH_CLOCK_COMPANY).expect("search kind");
        assert_eq!(
            assembled.matches('?').count(),
            read.bind_count + "TRUE AND x=?".matches('?').count() + 3
        );
        for count in [0usize, 129, usize::MAX] {
            assert_eq!(
                assembled_search_fragment_read(
                    RD_WORKSPACE_SEARCH_CLOCK_COMPANY,
                    "TRUE",
                    count
                ),
                Some(Err(())),
                "count={count}"
            );
        }
        assert!(assembled_search_fragment_read(
            RD_WORKSPACE_SEARCH_CLOCK_COMPANY,
            "TRUE",
            128
        )
        .expect("known kind")
        .is_ok());
        for unsafe_fragment in ["", "TRUE; DROP TABLE workspace_records", "x=1 -- y", "x/*y"] {
            assert_eq!(
                assembled_search_fragment_read(
                    RD_WORKSPACE_SEARCH_CLOCK_COMPANY,
                    unsafe_fragment,
                    2
                ),
                Some(Err(())),
                "{unsafe_fragment:?}"
            );
        }
        // List/non-search and unknown kinds fail closed.
        assert_eq!(
            assembled_search_fragment_read(RD_WORKSPACE_RECORD_COMPANY, "TRUE", 2),
            Some(Err(()))
        );
        assert_eq!(
            assembled_search_fragment_read("records_rd_unknown", "TRUE", 2),
            None
        );
    }

    #[test]
    fn fragment_bound_counts_unicode_scalars() {
        assert!(assembled_search_fragment_read(
            RD_WORKSPACE_SEARCH_CLOCK_COMPANY,
            &"ก".repeat(512 * 1024),
            2
        )
        .expect("known kind")
        .is_ok());
        assert_eq!(
            assembled_search_fragment_read(
                RD_WORKSPACE_SEARCH_CLOCK_COMPANY,
                &"😀".repeat(512 * 1024 + 1),
                2
            ),
            Some(Err(()))
        );
    }

    #[test]
    fn both_bind_dialects_stay_one_statement() {
        let legacy = read_statement(RD_LEGAL_REQUEST_SOURCE_IMAGE).expect("read kind");
        let mut positional = String::with_capacity(legacy.sql.len());
        let mut binds = 0usize;
        for segment in legacy.sql.split('?') {
            if binds > 0 {
                positional.push('$');
                positional.push_str(&binds.to_string());
            }
            binds += 1;
            positional.push_str(segment);
        }
        assert_eq!(binds - 1, legacy.bind_count);
        assert_eq!(positional, PG_LEGAL_REQUEST_SOURCE_IMAGE);
        assert_eq!(legacy.sql, SQL_LEGAL_REQUEST_SOURCE_IMAGE);
        assert!(!legacy.sql.contains('$'), "the planned dialect keeps `?`");
        assert!(
            !PG_LEGAL_REQUEST_SOURCE_IMAGE.contains('?'),
            "the executed dialect keeps `$`"
        );
    }

    #[test]
    fn guard_heads_contract_matches_rust_renderers() {
        use crate::adapters::field_service_record_scope::FIELD_WORKSPACE_RECORD_PROBE_BIND_COUNT;
        use crate::adapters::manufacturing_record_scope::{
            manufacturing_source_scope_fragment, ManufacturingRecordScopeActor,
        };
        use crate::adapters::talent_record_scope::{
            talent_source_scope_fragment, talent_workspace_record_read_sql,
            talent_workspace_record_source_sql, TalentRecordScopeActor,
            TALENT_WORKSPACE_RECORD_READ_BIND_COUNT, TALENT_WORKSPACE_RECORD_SOURCE_BIND_COUNT,
        };
        let contract: serde_json::Value =
            serde_json::from_str(RECORDS_READ_GUARD_HEADS_JSON).expect("guard heads JSON");
        let head = |section: &str, kind: &str| -> String {
            let value = &contract[section][kind];
            value
                .as_str()
                .map(str::to_string)
                .or_else(|| value["head"].as_str().map(str::to_string))
                .expect("guard head")
        };
        assert_eq!(contract["selectHead"].as_str(), Some("SELECT "));
        let talent = TalentRecordScopeActor {
            company_id: Some("company-1"),
            branch_id: None,
            department_id: Some("dept-1"),
            assignment_id: "assignment-1",
            user_id: "user-1",
            role: "recruiter",
        };
        for kind in [
            "records_frag_talent_source_records",
            "records_frag_talent_source_records_unpermitted",
            "records_frag_talent_source_staff",
            "records_frag_talent_source_staff_unpermitted",
            "records_frag_talent_source_inbox",
            "records_frag_talent_source_inbox_unpermitted",
        ] {
            let scope = talent_source_scope_fragment(kind, &talent).expect("talent scope");
            assert!(scope.where_clause.starts_with(&head("talentFragmentHeads", kind)), "{kind}");
        }
        let manuf = ManufacturingRecordScopeActor {
            department_id: Some("dept-1"),
            branch_id: Some("branch-1"),
            assignment_id: "assignment-1",
            user_id: "user-1",
            role: "holding_owner",
            modules_json: "[\"manufacturing\"]",
        };
        for kind in [
            "records_frag_manufacturing_source_records",
            "records_frag_manufacturing_source_records_unenforced",
            "records_frag_manufacturing_source_staff",
            "records_frag_manufacturing_source_staff_unenforced",
            "records_frag_manufacturing_source_inbox",
            "records_frag_manufacturing_source_inbox_unenforced",
        ] {
            let scope =
                manufacturing_source_scope_fragment(kind, &manuf).expect("manufacturing scope");
            assert!(
                scope.where_clause.starts_with(&head("manufacturingFragmentHeads", kind)),
                "{kind}"
            );
        }
        let source_head = head("talentPointHeads", "records_rd_talent_workspace_record_source");
        assert!(talent_workspace_record_source_sql().starts_with(&source_head));
        assert_eq!(
            contract["talentPointHeads"]["records_rd_talent_workspace_record_source"]["binds"]
                .as_u64(),
            Some(TALENT_WORKSPACE_RECORD_SOURCE_BIND_COUNT as u64)
        );
        for (kind, permitted) in [
            ("records_rd_talent_workspace_record_read", true),
            ("records_rd_talent_workspace_record_read_unpermitted", false),
        ] {
            assert!(
                talent_workspace_record_read_sql(&talent, permitted)
                    .starts_with(&head("talentPointHeads", kind)),
                "{kind}"
            );
            assert_eq!(
                contract["talentPointHeads"][kind]["binds"].as_u64(),
                Some(TALENT_WORKSPACE_RECORD_READ_BIND_COUNT as u64),
                "{kind}"
            );
        }
        assert!(FIELD_SERVICE_SOURCE_FRAGMENT_SQL
            .starts_with(&head("fieldServiceFragmentHeads", FRAG_FIELD_SERVICE_SOURCE_RECORDS)));
        assert!(FIELD_WORKSPACE_RECORD_PROBE_SQL
            .starts_with(&head("fieldServicePointHeads", RD_FIELD_WORKSPACE_RECORD_PROBE)));
        assert_eq!(
            contract["fieldServicePointHeads"][RD_FIELD_WORKSPACE_RECORD_PROBE]["binds"].as_u64(),
            Some(FIELD_WORKSPACE_RECORD_PROBE_BIND_COUNT as u64)
        );
        let bridge = include_str!("native-records-read.ts");
        assert!(!bridge.contains("SELECT "));
        assert!(bridge.contains("records-read-guard-heads.json"));
    }
}
