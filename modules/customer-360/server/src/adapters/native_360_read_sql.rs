//! Native Customer 360 read and lock plan registry.
//!
//! Closed kinds copied byte-for-byte from the TypeScript statements they
//! replace. A caller asks the mounted owner route for a plan and executes the
//! returned statement on its own already-open unit; no TypeScript SQL mirror
//! remains. Live kinds: the whole portal package-obligation fact UNION
//! (in-transaction caller), the two dynamic timeline-metric planners
//! (autocommit executive caller), and the portal action source lease lock.
//! The 66 retired family-2 kinds (portal-action lookups x2, timeline
//! directory x16, visible-customer x16, events x32) had zero production
//! executors: the native portal/timeline/directory ports execute their own
//! SQL on the owner connection. The portal-release probe kinds
//! (TRUE/FALSE/ENG) are likewise retired under customer-authority.
//! Cross-owner projections and the native timeline/directory/activity ports
//! are unchanged.
use erpx_platform_shared_server::public::BusinessError;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Allow-listed native Customer 360 read kind: the whole portal package-obligation fact UNION.
pub const RD_PORTAL_PACKAGE_OBLIGATIONS: &str = "c360_rd_portal_package_obligations";
/// Allow-listed native Customer 360 lock kind: the portal action source lease.
pub const LK_PORTAL_ACTIONS_SOURCE: &str = "c360_lk_portal_actions_source";
/// Exact one-bind portal package-obligation fact UNION retired from
/// `package-obligations.ts`. The former TypeScript template composed native
/// heads with the Customer Authority support-conclusion projection; the retired
/// render is owner-inlined verbatim so the caller supplies only its Company.
const SQL_PORTAL_PACKAGE_OBLIGATIONS: &str = r#"WITH scope AS(SELECT ?::text company_id)
 SELECT 'action' kind,request.id,to_jsonb(request) fact,NOT COALESCE(request.company_id=binding.company_id AND request.order_id=binding.order_id AND request.customer_id=binding.customer_id AND original.company_id=request.company_id AND original.party_id=request.customer_id AND original.kind IN ('quote','sales') AND request.source_version<=original.version AND identity.user_id=request.user_id AND identity.email=binding.email AND EXISTS(SELECT 1 FROM audit_events audit JOIN outbox_events event ON event.command_id=audit.command_id AND event.event_type=audit.action AND event.aggregate_id=request.order_id AND event.aggregate_version=request.source_version WHERE audit.command_id=request.request_key AND audit.actor_id=request.user_id AND audit.assignment_id='external-customer' AND audit.action='customer.portal.'||request.action AND audit.record_id=request.order_id AND audit.record_version=request.source_version AND audit.authority_json::jsonb->>'bindingId'=request.binding_id AND event.payload_json::jsonb->>'bindingId'=request.binding_id AND event.payload_json::jsonb->>'customerId'=request.customer_id AND event.payload_json::jsonb->>'userId'=request.user_id AND event.payload_json::jsonb->>'note'=request.note) AND(request.action='acknowledge_delivery' OR request.action='request_cancellation' OR request.action='request_support' AND EXISTS(SELECT 1 FROM (
 SELECT ack.request_id,ack.company_id,ack.id,'acknowledged' outcome FROM customer_portal_support_acknowledgements ack JOIN customer_portal_support_responses response ON response.id=ack.response_id AND response.request_id=ack.request_id AND response.response_version=ack.response_version AND response.company_id=ack.company_id AND response.binding_id=ack.binding_id AND response.order_id=ack.order_id AND response.customer_id=ack.customer_id AND response.customer_user_id=ack.user_id JOIN customer_portal_actions request ON request.id=ack.request_id AND request.company_id=ack.company_id AND request.binding_id=ack.binding_id AND request.order_id=ack.order_id AND request.customer_id=ack.customer_id AND request.user_id=ack.user_id AND request.action='request_support'
 WHERE response.response_version=(SELECT max(latest.response_version) FROM customer_portal_support_responses latest WHERE latest.request_id=ack.request_id) AND NOT EXISTS(SELECT 1 FROM customer_portal_support_closures closure WHERE closure.request_id=ack.request_id) AND EXISTS(SELECT 1 FROM audit_events audit JOIN outbox_events event ON event.command_id=audit.command_id AND event.event_type=audit.action AND event.aggregate_id=audit.record_id AND event.aggregate_version=audit.record_version WHERE audit.command_id=ack.request_key AND audit.actor_id=ack.user_id AND audit.assignment_id='external-customer' AND audit.action='customer.portal.support.acknowledge' AND audit.record_id=ack.request_id AND audit.record_version=ack.response_version AND audit.authority_json::jsonb->>'bindingId'=ack.binding_id AND event.payload_json::jsonb->>'responseId'=ack.response_id AND event.payload_json::jsonb->>'bindingId'=ack.binding_id AND event.payload_json::jsonb->>'userId'=ack.user_id)
 UNION ALL SELECT closure.request_id,closure.company_id,closure.id,closure.outcome FROM customer_portal_support_closures closure JOIN customer_portal_actions request ON request.id=closure.request_id AND request.company_id=closure.company_id AND request.binding_id=closure.binding_id AND request.action='request_support' JOIN customer_access_bindings binding ON binding.id=closure.binding_id AND binding.company_id=closure.company_id AND binding.version=closure.binding_version JOIN command_receipts receipt ON receipt.command_id=closure.command_id AND receipt.record_id=closure.request_id AND receipt.operation='customer.portal.support.close' AND receipt.actor_id=closure.actor_id AND receipt.authority_json::jsonb->>'companyId'=closure.company_id JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=closure.request_id AND audit.record_version=closure.response_version+1 AND audit.action=receipt.operation AND audit.actor_id=closure.actor_id
 WHERE closure.outcome='closed_without_customer_acknowledgement' AND closure.actor_id<>binding.created_by AND (binding.status IN ('revoked','rejected') OR binding.expires_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND closure.response_version=COALESCE((SELECT max(response.response_version) FROM customer_portal_support_responses response WHERE response.request_id=closure.request_id),0) AND NOT EXISTS(SELECT 1 FROM customer_portal_support_responses response WHERE response.request_id=closure.request_id AND response.response_version=closure.response_version AND response.actor_id=closure.actor_id) AND NOT EXISTS(SELECT 1 FROM customer_portal_support_acknowledgements ack WHERE ack.request_id=closure.request_id) AND receipt.result_json::jsonb->>'id'=closure.id AND receipt.result_json::jsonb->>'status'=closure.outcome AND receipt.result_json::jsonb->>'requestId'=closure.request_id AND receipt.result_json::jsonb->>'bindingId'=closure.binding_id AND receipt.result_json::jsonb->>'version'=(closure.response_version+1)::text) conclusion WHERE conclusion.request_id=request.id AND conclusion.company_id=request.company_id)),false) pending FROM customer_portal_actions request LEFT JOIN customer_access_bindings binding ON binding.id=request.binding_id LEFT JOIN commerce_orders original ON original.id=request.order_id LEFT JOIN customer_access_identities identity ON identity.binding_id=request.binding_id CROSS JOIN scope WHERE request.company_id=scope.company_id OR binding.company_id=scope.company_id
 UNION ALL SELECT 'acknowledgement',ack.id,to_jsonb(ack),NOT EXISTS(SELECT 1 FROM (
 SELECT ack.request_id,ack.company_id,ack.id,'acknowledged' outcome FROM customer_portal_support_acknowledgements ack JOIN customer_portal_support_responses response ON response.id=ack.response_id AND response.request_id=ack.request_id AND response.response_version=ack.response_version AND response.company_id=ack.company_id AND response.binding_id=ack.binding_id AND response.order_id=ack.order_id AND response.customer_id=ack.customer_id AND response.customer_user_id=ack.user_id JOIN customer_portal_actions request ON request.id=ack.request_id AND request.company_id=ack.company_id AND request.binding_id=ack.binding_id AND request.order_id=ack.order_id AND request.customer_id=ack.customer_id AND request.user_id=ack.user_id AND request.action='request_support'
 WHERE response.response_version=(SELECT max(latest.response_version) FROM customer_portal_support_responses latest WHERE latest.request_id=ack.request_id) AND NOT EXISTS(SELECT 1 FROM customer_portal_support_closures closure WHERE closure.request_id=ack.request_id) AND EXISTS(SELECT 1 FROM audit_events audit JOIN outbox_events event ON event.command_id=audit.command_id AND event.event_type=audit.action AND event.aggregate_id=audit.record_id AND event.aggregate_version=audit.record_version WHERE audit.command_id=ack.request_key AND audit.actor_id=ack.user_id AND audit.assignment_id='external-customer' AND audit.action='customer.portal.support.acknowledge' AND audit.record_id=ack.request_id AND audit.record_version=ack.response_version AND audit.authority_json::jsonb->>'bindingId'=ack.binding_id AND event.payload_json::jsonb->>'responseId'=ack.response_id AND event.payload_json::jsonb->>'bindingId'=ack.binding_id AND event.payload_json::jsonb->>'userId'=ack.user_id)
 UNION ALL SELECT closure.request_id,closure.company_id,closure.id,closure.outcome FROM customer_portal_support_closures closure JOIN customer_portal_actions request ON request.id=closure.request_id AND request.company_id=closure.company_id AND request.binding_id=closure.binding_id AND request.action='request_support' JOIN customer_access_bindings binding ON binding.id=closure.binding_id AND binding.company_id=closure.company_id AND binding.version=closure.binding_version JOIN command_receipts receipt ON receipt.command_id=closure.command_id AND receipt.record_id=closure.request_id AND receipt.operation='customer.portal.support.close' AND receipt.actor_id=closure.actor_id AND receipt.authority_json::jsonb->>'companyId'=closure.company_id JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=closure.request_id AND audit.record_version=closure.response_version+1 AND audit.action=receipt.operation AND audit.actor_id=closure.actor_id
 WHERE closure.outcome='closed_without_customer_acknowledgement' AND closure.actor_id<>binding.created_by AND (binding.status IN ('revoked','rejected') OR binding.expires_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND closure.response_version=COALESCE((SELECT max(response.response_version) FROM customer_portal_support_responses response WHERE response.request_id=closure.request_id),0) AND NOT EXISTS(SELECT 1 FROM customer_portal_support_responses response WHERE response.request_id=closure.request_id AND response.response_version=closure.response_version AND response.actor_id=closure.actor_id) AND NOT EXISTS(SELECT 1 FROM customer_portal_support_acknowledgements ack WHERE ack.request_id=closure.request_id) AND receipt.result_json::jsonb->>'id'=closure.id AND receipt.result_json::jsonb->>'status'=closure.outcome AND receipt.result_json::jsonb->>'requestId'=closure.request_id AND receipt.result_json::jsonb->>'bindingId'=closure.binding_id AND receipt.result_json::jsonb->>'version'=(closure.response_version+1)::text) conclusion WHERE conclusion.id=ack.id AND conclusion.company_id=scope.company_id) FROM customer_portal_support_acknowledgements ack CROSS JOIN scope LEFT JOIN customer_access_bindings binding ON binding.id=ack.binding_id WHERE ack.company_id=scope.company_id OR binding.company_id=scope.company_id ORDER BY kind,id"#;

/// Native-owned synchronous lock-plan SQL contract shared with the TypeScript
/// caller-unit bridge. The exact `LOCK TABLE` text is never mirrored in owner
/// TypeScript; Rust parses this same file for the async plan route.
pub const C360_LOCK_PLAN_SOURCES_JSON: &str = include_str!("customer-360-lock-plan-sources.json");

static LOCKS: OnceLock<BTreeMap<String, String>> = OnceLock::new();

fn locks() -> &'static BTreeMap<String, String> {
    LOCKS.get_or_init(|| {
        serde_json::from_str(C360_LOCK_PLAN_SOURCES_JSON)
            .expect("customer 360 lock-plan SQL contract must be valid JSON")
    })
}

fn lock_sql(kind: &str) -> Option<&'static str> {
    locks().get(kind).map(String::as_str)
}

/// One planned read: the exact retired statement and its positional bind count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeReadStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

/// One planned caller-unit lock: a fixed statement and its positional bind count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeLockStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_360_NATIVE_READ_INVALID",
        "Use one registered Customer 360 native plan.",
    )
}

/// Resolve a registered read kind. Unknown kinds and lock kinds fail closed;
/// no caller can supply SQL.
pub fn plan_for(kind: &str, binds: usize) -> Result<NativeReadStatement, BusinessError> {
    let planned = match kind {
        RD_PORTAL_PACKAGE_OBLIGATIONS => NativeReadStatement {
            kind: RD_PORTAL_PACKAGE_OBLIGATIONS,
            sql: SQL_PORTAL_PACKAGE_OBLIGATIONS,
            bind_count: 1,
        },
        _ => return Err(invalid()),
    };
    if binds != planned.bind_count {
        return Err(invalid());
    }
    Ok(planned)
}

/// Resolve a registered caller-unit lock kind. Read kinds fail closed so a
/// caller cannot run arbitrary registered reads as locks.
pub fn lock_for(kind: &str, binds: usize) -> Result<NativeLockStatement, BusinessError> {
    if kind != LK_PORTAL_ACTIONS_SOURCE {
        return Err(invalid());
    }
    let sql = lock_sql(kind).ok_or_else(invalid)?;
    let bind_count = sql.matches('?').count();
    if binds != bind_count {
        return Err(invalid());
    }
    Ok(NativeLockStatement {
        kind: LK_PORTAL_ACTIONS_SOURCE,
        sql,
        bind_count,
    })
}

/// Allow-listed native Customer 360 dynamic metric kind: recent-customer
/// activity grouped by month. Values are `[legal_requester, service, finance,
/// legal, support, ...binds]`; flags select closed fragments below.
pub const RD_TIMELINE_METRIC_MONTH: &str = "c360_rd_timeline_metric_month";
/// Allow-listed native Customer 360 dynamic metric kind: recent-customer
/// activity grouped by source type. Same validated flag/binds layout.
pub const RD_TIMELINE_METRIC_SOURCE: &str = "c360_rd_timeline_metric_source";

const FRAGMENT_TIMELINE_HEAD_STD: &str = r#"WITH scoped_orders AS (SELECT id,company_id,party_id,kind,number,state,version,created_at,updated_at FROM (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) commerce_orders WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) AND kind IN ('sales','quote')),scoped_leads AS (SELECT l.id,l.title,l.status,l.version,l.created_at,l.updated_at,v.customer_id,v.stage FROM (SELECT "id","company_id","branch_id","department_id","title","contact_name","contact_detail","source","brief","owner_id","due_date","status","version","created_by","created_at","updated_at","account_id","contact_id" FROM crm_leads) l JOIN (SELECT "id","lead_id","customer_id","stage","expected_minor","currency","close_date","quote_id","quote_version","sales_id","version","created_by","created_at","updated_at","reservation_id","win_source","won_at" FROM crm_opportunities) v ON v.lead_id=l.id WHERE l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?)),scoped_service AS (SELECT g.id,g.customer_id,g.branch_id,g.department_id FROM field_service_agreements g WHERE g.company_id=? AND (?::text IS NULL OR g.branch_id=?) AND (?::text IS NULL OR g.department_id=?)),scoped_invoices AS (SELECT i.id,i.party_id FROM (SELECT "id","company_id","party_id","kind","invoice_number","invoice_date","due_date","currency","subtotal_minor","tax_minor","total_minor","outstanding_minor","tax_code","debit_account_id","credit_account_id","source_type","source_id","status","journal_id","version","created_by","approved_by","posted_at","created_at","updated_at","tax_account_id","fx_rate_micros","base_total_minor","base_outstanding_minor","line_mode","line_revision" FROM finance_invoices) i WHERE i.company_id=?),scoped_legal AS (SELECT i.id,i.title,i.state,i.version,i.updated_at,n.target_id order_id FROM (SELECT "id","company_id","branch_id","department_id","kind","title","description","classification","country","jurisdiction","language","currency","timezone","priority","due_date","owner_id","created_by","state","version","created_at","updated_at","escalation_owner","sla_started_at","sla_due_at","intake_form_id","intake_answers" FROM legal_items) i JOIN (SELECT "item_id","target_module","target_id","ordinal","created_by","created_at" FROM legal_native_references) n ON n.item_id=i.id WHERE i.company_id=? AND (?::text IS NULL OR i.branch_id=?) AND (?::text IS NULL OR i.department_id=?) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.id AND lm.user_id=?)) AND n.target_module='commerce_order')"#;
const FRAGMENT_TIMELINE_HEAD_REQ: &str = r#"WITH scoped_orders AS (SELECT id,company_id,party_id,kind,number,state,version,created_at,updated_at FROM (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) commerce_orders WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) AND kind IN ('sales','quote')),scoped_leads AS (SELECT l.id,l.title,l.status,l.version,l.created_at,l.updated_at,v.customer_id,v.stage FROM (SELECT "id","company_id","branch_id","department_id","title","contact_name","contact_detail","source","brief","owner_id","due_date","status","version","created_by","created_at","updated_at","account_id","contact_id" FROM crm_leads) l JOIN (SELECT "id","lead_id","customer_id","stage","expected_minor","currency","close_date","quote_id","quote_version","sales_id","version","created_by","created_at","updated_at","reservation_id","win_source","won_at" FROM crm_opportunities) v ON v.lead_id=l.id WHERE l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?)),scoped_service AS (SELECT g.id,g.customer_id,g.branch_id,g.department_id FROM field_service_agreements g WHERE g.company_id=? AND (?::text IS NULL OR g.branch_id=?) AND (?::text IS NULL OR g.department_id=?)),scoped_invoices AS (SELECT i.id,i.party_id FROM (SELECT "id","company_id","party_id","kind","invoice_number","invoice_date","due_date","currency","subtotal_minor","tax_minor","total_minor","outstanding_minor","tax_code","debit_account_id","credit_account_id","source_type","source_id","status","journal_id","version","created_by","approved_by","posted_at","created_at","updated_at","tax_account_id","fx_rate_micros","base_total_minor","base_outstanding_minor","line_mode","line_revision" FROM finance_invoices) i WHERE i.company_id=?),scoped_legal AS (SELECT i.id,i.title,i.state,i.version,i.updated_at,n.target_id order_id FROM (SELECT "id","company_id","branch_id","department_id","kind","title","description","classification","country","jurisdiction","language","currency","timezone","priority","due_date","owner_id","created_by","state","version","created_at","updated_at","escalation_owner","sla_started_at","sla_due_at","intake_form_id","intake_answers" FROM legal_items) i JOIN (SELECT "item_id","target_module","target_id","ordinal","created_by","created_at" FROM legal_native_references) n ON n.item_id=i.id WHERE i.company_id=? AND (?::text IS NULL OR i.branch_id=?) AND (?::text IS NULL OR i.department_id=?) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.id AND lm.user_id=?)) AND i.kind='request' AND i.created_by=? AND n.target_module='commerce_order')"#;
const FRAGMENT_TIMELINE_CUSTOMERS: &str = r#"SELECT id,name FROM (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) finance_parties WHERE company_id=? AND kind='customer'"#;
const FRAGMENT_TIMELINE_BASE_ARMS: &str = r#"SELECT 'order:'||o.id id,o.id source_id,'order' source_type,o.kind||' · '||o.number title,o.state status,o.version,o.updated_at at,'/commerce/orders/'||o.id href,o.party_id customer_id,p.name customer_name FROM scoped_orders o JOIN customers p ON p.id=o.party_id UNION ALL SELECT 'fulfillment:'||f.id,f.id,'fulfillment','Fulfillment · '||f.number,'recorded',f.version,f.created_at,'/commerce/orders/'||o.id,o.party_id,p.name FROM (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f JOIN scoped_orders o ON o.id=f.order_id JOIN customers p ON p.id=o.party_id UNION ALL SELECT 'return:'||r.id,r.id,'return','Customer return · '||r.number,r.status,r.version,r.updated_at,'/commerce/orders/'||o.id,o.party_id,p.name FROM (SELECT "id","company_id","branch_id","order_id","fulfillment_id","invoice_id","kind","number","return_date","reason","status","subtotal_minor","tax_minor","total_minor","stock_journal_id","credit_journal_id","version","requested_by","approved_by","created_at","updated_at","credited_minor","refund_minor","base_credit_minor","base_credited_minor","base_refund_minor","fx_journal_id","goods_fx_journal_id" FROM commerce_returns) r JOIN scoped_orders o ON o.id=r.order_id AND o.company_id=r.company_id JOIN customers p ON p.id=o.party_id WHERE r.kind='customer_return' UNION ALL SELECT 'contact:'||h.id,n.id,'contact','Contact · '||n.channel,h.action,h.version,h.created_at,'/commerce/orders/'||o.id||'/notes',o.party_id,p.name FROM (SELECT "id","note_id","version","action","body","reason","actor_id","created_at" FROM customer_contact_note_history) h JOIN (SELECT "id","company_id","customer_id","order_id","channel","occurred_at","body","status","version","created_by","created_at","updated_at" FROM customer_contact_notes) n ON n.id=h.note_id JOIN scoped_orders o ON o.id=n.order_id AND o.company_id=n.company_id JOIN customers p ON p.id=o.party_id UNION ALL SELECT 'followup:'||e.id,c.id,'followup','Customer follow-up',e.action,e.version,e.created_at,'/customer-followups/'||c.id,o.party_id,p.name FROM (SELECT "id","followup_id","version","action","actor_id","owner_id","due_date","reason","created_at" FROM customer_followup_events) e JOIN (SELECT "id","company_id","order_id","owner_id","due_date","next_action","status","outcome","version","created_by","created_at","updated_at" FROM customer_followups) c ON c.id=e.followup_id JOIN scoped_orders o ON o.id=c.order_id AND o.company_id=c.company_id JOIN customers p ON p.id=o.party_id"#;
const FRAGMENT_TIMELINE_CRM_ARMS: &str = r#"SELECT 'crm:'||e.id,l.id,'crm',l.title,e.action,e.version,e.created_at,'/crm/'||l.id,l.customer_id,p.name FROM (SELECT "id","lead_id","opportunity_id","version","action","actor_id","reason","snapshot_json","created_at" FROM crm_case_events) e JOIN scoped_leads l ON l.id=e.lead_id JOIN customers p ON p.id=l.customer_id WHERE e.opportunity_id IS NULL UNION ALL SELECT 'crm-activity:'||x.id,x.id,'crm_activity','CRM activity · '||x.activity_type,x.status,x.version,x.updated_at,'/crm/'||l.id||'#crm-activities',l.customer_id,p.name FROM (SELECT "id","company_id","lead_id","activity_type","subject","details","owner_id","due_date","status","outcome","version","created_by","created_at","updated_at" FROM crm_lead_activities) x JOIN scoped_leads l ON l.id=x.lead_id JOIN customers p ON p.id=l.customer_id"#;
const FRAGMENT_TIMELINE_ARM_SUPPORT: &str = r#"SELECT 'support:'||e.id,t.id,'support',t.title,e.action,e.version,e.created_at,'/support/'||t.id,o.party_id,p.name FROM (SELECT "id","ticket_id","version","action","actor_id","reason","owner_id","due_date","status","created_at","evidence_json" FROM support_ticket_events) e JOIN (SELECT "id","company_id","branch_id","department_id","order_id","customer_id","title","issue","owner_id","due_date","status","blocked_reason","resolution","resolved_by","resolved_at","confirmation_note_id","confirmation_note_version","version","created_by","created_at","updated_at","sla_policy_id","sla_policy_version","sla_clock_json","source_kind","confirmed_by","confirmed_at","confirmation_reason","source_record_json" FROM support_tickets) t ON t.id=e.ticket_id JOIN scoped_orders o ON o.id=t.order_id AND o.company_id=t.company_id JOIN customers p ON p.id=o.party_id WHERE EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id
   AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
   AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)
   AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read')))"#;
const FRAGMENT_TIMELINE_ARM_SERVICE: &str = r#"SELECT 'service-agreement:'||e.id,g.id,'field_service','Field service agreement · '||g.title,e.action,e.version,e.created_at,'/field-service',g.customer_id,p.name FROM field_service_agreement_events e JOIN field_service_agreements g ON g.id=e.agreement_id JOIN scoped_service sg ON sg.id=g.id JOIN customers p ON p.id=g.customer_id UNION ALL SELECT 'service-order:'||e.id,o.id,'field_service','Field service · '||t.title,e.action,e.version,e.created_at,'/field-service/'||o.id,so.party_id,p.name FROM field_service_order_events e JOIN field_service_orders o ON o.id=e.order_id JOIN (SELECT "id","company_id","branch_id","department_id","order_id","customer_id","title","issue","owner_id","due_date","status","blocked_reason","resolution","resolved_by","resolved_at","confirmation_note_id","confirmation_note_version","version","created_by","created_at","updated_at","sla_policy_id","sla_policy_version","sla_clock_json","source_kind","confirmed_by","confirmed_at","confirmation_reason","source_record_json" FROM support_tickets) t ON t.id=o.ticket_id JOIN scoped_orders so ON so.id=t.order_id AND so.company_id=t.company_id JOIN scoped_service sg ON sg.id=o.agreement_id AND sg.customer_id=so.party_id AND o.company_id=so.company_id AND (sg.branch_id IS NULL OR o.branch_id=sg.branch_id) AND (sg.department_id IS NULL OR o.department_id=sg.department_id) JOIN customers p ON p.id=so.party_id"#;
const FRAGMENT_TIMELINE_ARM_LEGAL: &str = r#"SELECT 'legal:'||e.id,i.id,'legal','Legal · '||i.title,e.action,e.version,e.created_at,'/legal',o.party_id,p.name FROM (SELECT "id","item_id","action","actor_id","note","version","created_at","snapshot" FROM legal_events) e JOIN scoped_legal i ON i.id=e.item_id JOIN scoped_orders o ON o.id=i.order_id JOIN customers p ON p.id=o.party_id"#;
const FRAGMENT_TIMELINE_ARM_FINANCE: &str = r#"SELECT 'invoice:'||i.id,i.id,'invoice','Invoice · '||i.invoice_number,i.status,i.version,i.updated_at,'/finance/invoices/'||i.id,i.party_id,p.name FROM (SELECT "id","company_id","party_id","kind","invoice_number","invoice_date","due_date","currency","subtotal_minor","tax_minor","total_minor","outstanding_minor","tax_code","debit_account_id","credit_account_id","source_type","source_id","status","journal_id","version","created_by","approved_by","posted_at","created_at","updated_at","tax_account_id","fx_rate_micros","base_total_minor","base_outstanding_minor","line_mode","line_revision" FROM finance_invoices) i JOIN scoped_invoices si ON si.id=i.id JOIN customers p ON p.id=i.party_id"#;

/// Assemble the federated timeline source from closed fragments. The five
/// leading values are axis flags (0/1): legal_requester role, field-service
/// module, finance.read, legal.read, and support visibility (support.read
/// AND purchased support.tickets history, computed customer-side). Every
/// other value is a positional bind in source order. Any unknown kind,
/// non-binary flag, or placeholder/bind mismatch fails closed.
pub fn plan_timeline_metric(
    kind: &str,
    values: &[serde_json::Value],
) -> Option<(String, Vec<serde_json::Value>)> {
    let label = match kind {
        RD_TIMELINE_METRIC_MONTH => {
            "to_char(to_timestamp(e.at/1000.0) AT TIME ZONE 'UTC','YYYY-MM')"
        }
        RD_TIMELINE_METRIC_SOURCE => "e.source_type",
        _ => return None,
    };
    if values.len() < 5 {
        return None;
    }
    let mut flags = [false; 5];
    for (slot, value) in flags.iter_mut().zip(values.iter().take(5)) {
        *slot = match value.as_i64() {
            Some(0) => false,
            Some(1) => true,
            _ => return None,
        };
    }
    let [requester, service, finance, legal, support] = flags;
    let mut arms = String::from(FRAGMENT_TIMELINE_BASE_ARMS);
    if support {
        arms.push_str(" UNION ALL ");
        arms.push_str(FRAGMENT_TIMELINE_ARM_SUPPORT);
    }
    if service {
        arms.push_str(" UNION ALL ");
        arms.push_str(FRAGMENT_TIMELINE_ARM_SERVICE);
    }
    if legal {
        arms.push_str(" UNION ALL ");
        arms.push_str(FRAGMENT_TIMELINE_ARM_LEGAL);
    }
    if finance {
        arms.push_str(" UNION ALL ");
        arms.push_str(FRAGMENT_TIMELINE_ARM_FINANCE);
    }
    arms.push_str(" UNION ALL ");
    arms.push_str(FRAGMENT_TIMELINE_CRM_ARMS);
    let head = if requester {
        FRAGMENT_TIMELINE_HEAD_REQ
    } else {
        FRAGMENT_TIMELINE_HEAD_STD
    };
    let source = format!(
        "{head}, customers AS ({FRAGMENT_TIMELINE_CUSTOMERS}), events AS ({arms}{SELECT_TAIL}"
    );
    let sql = format!(
        "SELECT {label} label,count(*)::text value FROM ({source}) e WHERE e.at>=? AND e.at<? GROUP BY 1 ORDER BY 1"
    );
    let binds: Vec<serde_json::Value> = values[5..].to_vec();
    if sql.matches('?').count() != binds.len() {
        return None;
    }
    Some((sql, binds))
}

const SELECT_TAIL: &str = ") SELECT e.id,e.source_id,e.source_type,e.title,e.status,e.version,e.at,e.href,e.customer_id,e.customer_name FROM events e";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retired_family2_plan_kinds_fail_closed() {
        // Family-2: portal-action lookups, timeline directory,
        // visible-customer and events kinds had zero production executors
        // (the native portal/timeline/directory ports execute their own SQL
        // on the owner connection); registrations are deleted.
        for kind in [
            "c360_rd_portal_action_by_key",
            "c360_rd_portal_action_by_binding",
            "c360_rd_timeline_directory_1",
            "c360_rd_timeline_directory_16",
            "c360_rd_timeline_visible_customer_1",
            "c360_rd_timeline_visible_customer_16",
            "c360_rd_timeline_events_1",
            "c360_rd_timeline_events_32",
        ] {
            assert!(plan_for(kind, 1).is_err(), "{kind}");
            assert!(lock_for(kind, 1).is_err(), "{kind}");
        }
    }

    /// FNV-1a over the retired TypeScript render so one changed byte fails.
    fn fnv1a(value: &str) -> u64 {
        value.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
    }

    #[test]
    fn portal_package_obligations_is_retired_render_plus_request_cancellation_clause() {
        // Retired render: SHA-256 815cc026b794298425fd2e4ef6b96f91647e6399fbe484b10223308c710ec5e5.
        let planned = plan_for(RD_PORTAL_PACKAGE_OBLIGATIONS, 1).expect("registered kind");
        const CANCELLATION_CLAUSE: &str = " OR request.action='request_cancellation'";
        assert_eq!(planned.sql.matches(CANCELLATION_CLAUSE).count(), 1);
        assert!(
            planned
                .sql
                .contains(" OR request.action='request_cancellation' OR request.action='request_support' AND EXISTS(")
        );
        let retired = planned.sql.replacen(CANCELLATION_CLAUSE, "", 1);
        assert_eq!(retired.len(), 9783);
        assert_eq!(fnv1a(&retired), 0xad8869199a92384d);
        assert_eq!(planned.sql.len(), 9824);
        assert_eq!(fnv1a(planned.sql), 0xbcbb1062355680ef);
        assert_eq!(planned.sql.matches('?').count(), 1);
        assert!(
            planned
                .sql
                .starts_with("WITH scope AS(SELECT ?::text company_id)\n SELECT 'action' kind,")
        );
        assert!(planned.sql.ends_with("ORDER BY kind,id"));
        assert_eq!(planned.bind_count, 1);
        assert!(!planned.sql.contains(';'));
    }

    #[test]
    fn portal_action_source_lock_is_byte_identical_to_the_retired_typescript_literal() {
        // Verbatim pre-cut literal shared by package-obligations.ts and portal-source-locks.ts.
        const TS_LOCK: &str = "LOCK TABLE customer_portal_actions IN SHARE ROW EXCLUSIVE MODE";
        let planned = lock_for(LK_PORTAL_ACTIONS_SOURCE, 0).expect("registered lock");
        assert_eq!(planned.sql, TS_LOCK);
        assert_eq!(planned.bind_count, 0);
        assert!(!planned.sql.contains(';'));
    }

    #[test]
    fn lock_plan_contract_is_exact_bounded_and_lock_only() {
        let contract = locks();
        assert_eq!(contract.len(), 1);
        let sql = lock_sql(LK_PORTAL_ACTIONS_SOURCE).expect("registered lock");
        assert!(sql.starts_with("LOCK TABLE "));
        assert!(!sql.contains(';'));
        assert!(!sql.contains("INSERT INTO"));
        assert!(!sql.contains("DELETE FROM"));
        assert!(!sql.contains("UPDATE "));
        assert!(!sql.contains("FOR UPDATE"));
        assert!(!sql.contains("FOR SHARE"));
        assert_eq!(sql.matches('?').count(), 0);
        assert!(lock_sql("c360_lk_unknown").is_none());
    }

    #[test]
    fn unknown_kind_or_wrong_bind_count_fails_closed() {
        assert!(plan_for("c360_rd_unknown", 1).is_err());
        // Retired family-2 portal-action kinds fail closed at any bind count.
        assert!(plan_for("c360_rd_portal_action_by_key", 0).is_err());
        assert!(plan_for("c360_rd_portal_action_by_key", 1).is_err());
        assert!(plan_for("c360_rd_portal_action_by_key", 2).is_err());
        assert!(plan_for("c360_rd_portal_action_by_binding", 1).is_err());
        assert!(plan_for(RD_PORTAL_PACKAGE_OBLIGATIONS, 0).is_err());
        assert!(plan_for(RD_PORTAL_PACKAGE_OBLIGATIONS, 2).is_err());
        // Retired fragment kinds fail closed; their text survives only inside
        // the portal-release and timeline-events statements that replaced them.
        assert!(plan_for("c360_rd_company_scope_portal_release", 0).is_err());
        assert!(plan_for("c360_rd_timeline_order_event", 0).is_err());
        // Retired family-3 portal-release probe kinds fail closed; the
        // release decision is executed natively by customer-authority.
        assert!(plan_for("c360_rd_portal_release_true", 1).is_err());
        assert!(plan_for("c360_rd_portal_release_false", 1).is_err());
        // Retired family-4 portal-release ENG planner fails closed on every
        // closed planner; zero callers remained (TS bridge excluded it since
        // family-1, no Rust/composition caller plans it).
        assert!(plan_for("c360_rd_portal_release_eng", 2).is_err());
        assert!(plan_timeline_metric("c360_rd_portal_release_eng", &[]).is_none());
        assert!(plan_for(LK_PORTAL_ACTIONS_SOURCE, 0).is_err());
        assert!(lock_for("c360_lk_unknown", 0).is_err());
        assert!(lock_for(LK_PORTAL_ACTIONS_SOURCE, 1).is_err());
        assert!(lock_for("c360_rd_portal_action_by_key", 1).is_err());
        assert!(!SQL_PORTAL_PACKAGE_OBLIGATIONS.contains(";"));
    }
    /// The dynamic timeline-metric planner assembles the federated source
    /// from closed fragments for every axis combination and fails closed
    /// on non-binary flags or placeholder/bind mismatches. The retired
    /// events-page kinds that pinned its output byte-for-byte are deleted
    /// family-2; the fragments themselves are unchanged.
    #[test]
    fn timeline_metric_planner_covers_all_axes_and_fails_closed() {
        for n in 1..=32usize {
            let index = n - 1;
            let flags = [
                index / 16 % 2,
                index / 8 % 2,
                index / 4 % 2,
                index / 2 % 2,
                index % 2,
            ];
            for (kind, label) in [
                (
                    RD_TIMELINE_METRIC_MONTH,
                    "to_char(to_timestamp(e.at/1000.0) AT TIME ZONE 'UTC','YYYY-MM')",
                ),
                (RD_TIMELINE_METRIC_SOURCE, "e.source_type"),
            ] {
                let mut found = None;
                for len in 0..64usize {
                    let mut values: Vec<serde_json::Value> =
                        flags.iter().map(|flag| serde_json::json!(flag)).collect();
                    values.extend((0..len).map(|_| serde_json::json!("b")));
                    if let Some((sql, binds)) = plan_timeline_metric(kind, &values) {
                        assert_eq!(binds.len(), len, "{kind} variant {n}");
                        found = Some(sql);
                        break;
                    }
                }
                let sql = found.unwrap_or_else(|| panic!("{kind} variant {n} must plan"));
                assert!(
                    sql.starts_with(&format!(
                        "SELECT {label} label,count(*)::text value FROM (WITH scoped_orders AS ("
                    )),
                    "{kind} variant {n} head"
                );
                assert!(
                    sql.ends_with("GROUP BY 1 ORDER BY 1"),
                    "{kind} variant {n} tail"
                );
                assert!(
                    sql.contains("'order:'||o.id"),
                    "{kind} variant {n} order arm"
                );
                assert!(sql.contains("'crm:'||e.id"), "{kind} variant {n} crm arm");
                if flags[4] == 1 {
                    assert!(
                        sql.contains("'support:'||e.id"),
                        "{kind} variant {n} support arm"
                    );
                } else {
                    assert!(
                        !sql.contains("'support:'||e.id"),
                        "{kind} variant {n} support arm"
                    );
                }
                if flags[1] == 1 {
                    assert!(
                        sql.contains("'service-agreement:'||e.id"),
                        "{kind} variant {n} service arm"
                    );
                    assert!(
                        sql.contains(
                            "JOIN scoped_service sg ON sg.id=o.agreement_id AND sg.customer_id=so.party_id AND o.company_id=so.company_id AND (sg.branch_id IS NULL OR o.branch_id=sg.branch_id) AND (sg.department_id IS NULL OR o.department_id=sg.department_id)"
                        ),
                        "{kind} variant {n} service-order scope"
                    );
                } else {
                    assert!(
                        !sql.contains("sg.id=o.agreement_id"),
                        "{kind} variant {n} service-order scope absent"
                    );
                }
                if flags[2] == 1 {
                    assert!(
                        sql.contains("'invoice:'||i.id"),
                        "{kind} variant {n} finance arm"
                    );
                    // Source type must match the certified timeline and the executive
                    // metric domain (SOURCE_TYPES); the retired TS 'finance' alias
                    // would fail validate_groups on the source-type breakdown.
                    assert!(
                        sql.contains("'invoice','Invoice · '"),
                        "{kind} variant {n} invoice source type"
                    );
                    assert!(
                        !sql.contains("'finance','Invoice · '"),
                        "{kind} variant {n} retired finance alias"
                    );
                }
                if flags[3] == 1 {
                    assert!(
                        sql.contains("'legal:'||e.id"),
                        "{kind} variant {n} legal arm"
                    );
                }
            }
        }
        let good: Vec<serde_json::Value> = [0, 0, 0, 0, 0]
            .iter()
            .map(|flag| serde_json::json!(flag))
            .chain((0..25).map(|_| serde_json::json!("b")))
            .collect();
        assert!(plan_timeline_metric(RD_TIMELINE_METRIC_MONTH, &good).is_some());
        let mut bad_flag = good.clone();
        bad_flag[0] = serde_json::json!(2);
        assert!(plan_timeline_metric(RD_TIMELINE_METRIC_MONTH, &bad_flag).is_none());
        assert!(plan_timeline_metric(RD_TIMELINE_METRIC_MONTH, &good[..6]).is_none());
        assert!(plan_timeline_metric("c360_rd_timeline_metric_unknown", &good).is_none());
    }
}
