//! Owner-owned caller-unit read plans for the CRM lead and purchase witness
//! families. Each kind resolves to the exact retired TypeScript SELECT literal
//! and its positional bind count; the caller executes the statement on its own
//! already-open unit. No SQL is accepted from the wire and no TypeScript SQL
//! remains for these kinds.

use super::native_read_sql::NativeReadStatement;

/// Native successor of the fixed CRM campaign option list read.
pub const CRM_RD_LEAD_CAMPAIGN_OPTIONS: &str = "crm_rd_lead_campaign_options";
const SQL_LEAD_CAMPAIGN_OPTIONS: &str = r#"SELECT id,code,name FROM (SELECT "id","company_id","code","name","created_by","created_at","version" FROM marketing_campaigns) marketing_campaigns WHERE company_id=? ORDER BY code"#;
const READ_LEAD_CAMPAIGN_OPTIONS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_LEAD_CAMPAIGN_OPTIONS,
    sql: SQL_LEAD_CAMPAIGN_OPTIONS,
    bind_count: 1,
};

/// Native successor of the fixed CRM company currency read.
pub const CRM_RD_LEAD_CURRENCY: &str = "crm_rd_lead_currency";
const SQL_LEAD_CURRENCY: &str = r#"SELECT currency FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) commerce_settings WHERE company_id=?"#;
const READ_LEAD_CURRENCY: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_LEAD_CURRENCY,
    sql: SQL_LEAD_CURRENCY,
    bind_count: 1,
};

/// Native successor of the fixed CRM lead recipient owners read.
pub const CRM_RD_LEAD_RECIPIENT_OWNERS: &str = "crm_rd_lead_recipient_owners";
const SQL_LEAD_RECIPIENT_OWNERS: &str = r#"SELECT DISTINCT c.owner_id id,p.legal_name name FROM (SELECT DISTINCT user_id owner_id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) assignments WHERE company_id=?) c JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.user_id=c.owner_id AND p.company_id=? JOIN crm_leads l ON l.id=? WHERE EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=l.company_id AND a.user_id=c.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=l.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=l.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) ORDER BY p.legal_name"#;
const READ_LEAD_RECIPIENT_OWNERS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_LEAD_RECIPIENT_OWNERS,
    sql: SQL_LEAD_RECIPIENT_OWNERS,
    bind_count: 3,
};

/// Native successor of the fixed CRM active customer parties read.
pub const CRM_RD_ACTIVE_CUSTOMER_PARTIES: &str = "crm_rd_active_customer_parties";
const SQL_ACTIVE_CUSTOMER_PARTIES: &str = r#"SELECT id,name FROM (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) finance_parties WHERE company_id=? AND kind='customer' AND status='active' ORDER BY name"#;
const READ_ACTIVE_CUSTOMER_PARTIES: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ACTIVE_CUSTOMER_PARTIES,
    sql: SQL_ACTIVE_CUSTOMER_PARTIES,
    bind_count: 1,
};

/// Native successor of the fixed CRM lead quote options read.
pub const CRM_RD_LEAD_QUOTES: &str = "crm_rd_lead_quotes";
const SQL_LEAD_QUOTES: &str = r#"SELECT o.id,o.number,o.version,o.state FROM (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o WHERE o.company_id=? AND o.party_id=? AND o.branch_id=? AND o.department_id IS NOT DISTINCT FROM ?::text AND o.kind='quote' AND o.state='confirmed' ORDER BY o.updated_at DESC"#;
const READ_LEAD_QUOTES: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_LEAD_QUOTES,
    sql: SQL_LEAD_QUOTES,
    bind_count: 4,
};

/// Native successor of the fixed CRM lead sales options read.
pub const CRM_RD_LEAD_SALES: &str = "crm_rd_lead_sales";
const SQL_LEAD_SALES: &str = r#"SELECT id,number,version,state FROM (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) commerce_orders WHERE company_id=? AND source_id=? AND kind='sales' AND state IN ('confirmed','partially_fulfilled','fulfilled') ORDER BY updated_at DESC"#;
const READ_LEAD_SALES: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_LEAD_SALES,
    sql: SQL_LEAD_SALES,
    bind_count: 2,
};

/// Native successor of the fixed CRM lead guest candidates read.
pub const CRM_RD_LEAD_GUEST_CANDIDATES: &str = "crm_rd_lead_guest_candidates";
const SQL_LEAD_GUEST_CANDIDATES: &str = r#"SELECT g.id,g.data_json::jsonb->>'name' name,p.id property_id,p.name property_name FROM (SELECT "id","property_id","kind","data_json","version","updated_at" FROM pms_records) g JOIN (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) p ON p.id=g.property_id AND p.company_id=? WHERE g.kind='guest' AND (?::text IS NULL OR p.branch_id=?) ORDER BY g.updated_at DESC LIMIT 200"#;
const READ_LEAD_GUEST_CANDIDATES: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_LEAD_GUEST_CANDIDATES,
    sql: SQL_LEAD_GUEST_CANDIDATES,
    bind_count: 3,
};

/// Native successor of the fixed CRM lead guest reservations read.
pub const CRM_RD_LEAD_GUEST_RESERVATIONS: &str = "crm_rd_lead_guest_reservations";
const SQL_LEAD_GUEST_RESERVATIONS: &str = r#"SELECT r.id,r.data_json::jsonb->>'number' number,r.data_json::jsonb->>'state' state,p.id property_id FROM crm_guest_links g JOIN (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) p ON p.id=g.property_id AND p.company_id=g.company_id JOIN (SELECT "id","property_id","kind","data_json","version","updated_at" FROM pms_records) r ON r.property_id=p.id AND r.kind='reservation' AND r.data_json::jsonb->>'guestId'=g.guest_id WHERE g.sharing_state='granted' AND g.contact_id=? AND g.company_id=? AND (?::text IS NULL OR p.branch_id=?) ORDER BY r.updated_at DESC"#;
const READ_LEAD_GUEST_RESERVATIONS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_LEAD_GUEST_RESERVATIONS,
    sql: SQL_LEAD_GUEST_RESERVATIONS,
    bind_count: 4,
};

/// Native successor of the fixed CRM lead source orders read.
pub const CRM_RD_LEAD_SOURCE_ORDERS: &str = "crm_rd_lead_source_orders";
const SQL_LEAD_SOURCE_ORDERS: &str = r#"SELECT id,number,kind,state,order_date FROM (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) commerce_orders WHERE company_id=? AND party_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) ORDER BY updated_at DESC LIMIT 50"#;
const READ_LEAD_SOURCE_ORDERS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_LEAD_SOURCE_ORDERS,
    sql: SQL_LEAD_SOURCE_ORDERS,
    bind_count: 6,
};

/// Native successor of the fixed CRM lead source followups read.
pub const CRM_RD_LEAD_SOURCE_FOLLOWUPS: &str = "crm_rd_lead_source_followups";
const SQL_LEAD_SOURCE_FOLLOWUPS: &str = r#"SELECT f.id,f.status,f.due_date,f.order_id FROM (SELECT "id","company_id","order_id","owner_id","due_date","next_action","status","outcome","version","created_by","created_at","updated_at" FROM customer_followups) f JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) o ON o.id=f.order_id WHERE f.company_id=? AND o.party_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) ORDER BY f.updated_at DESC LIMIT 50"#;
const READ_LEAD_SOURCE_FOLLOWUPS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_LEAD_SOURCE_FOLLOWUPS,
    sql: SQL_LEAD_SOURCE_FOLLOWUPS,
    bind_count: 6,
};

/// Native successor of the fixed CRM opportunity lead probe read.
pub const CRM_RD_OPPORTUNITY_LEAD: &str = "crm_rd_opportunity_lead";
const SQL_OPPORTUNITY_LEAD: &str = r#"SELECT lead_id FROM crm_opportunities WHERE id=?"#;
const READ_OPPORTUNITY_LEAD: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_OPPORTUNITY_LEAD,
    sql: SQL_OPPORTUNITY_LEAD,
    bind_count: 1,
};

/// Native successor of the fixed CRM purchase opportunity existence probe read.
pub const CRM_RD_PURCHASE_OPPORTUNITY_EXISTS: &str = "crm_rd_purchase_opportunity_exists";
const SQL_PURCHASE_OPPORTUNITY_EXISTS: &str = r#"SELECT 1 FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,jsonb_build_object('lead',lead.witness,'opportunity',jsonb_build_array(opportunity.id,opportunity.lead_id,opportunity.customer_id,opportunity.currency,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id),'quote',to_jsonb(quote),'sale',to_jsonb(sale),'reservation',to_jsonb(reservation)) witness
 FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead JOIN crm_leads native ON native.id=lead.id JOIN crm_accounts account ON account.id=native.account_id
 JOIN crm_opportunities opportunity ON opportunity.lead_id=lead.id JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=opportunity.customer_id AND customer.company_id=lead.company_id AND customer.kind='customer' AND account.finance_party_id=customer.id AND account.reviewed_by IS NOT NULL
 LEFT JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) quote ON quote.id=opportunity.quote_id AND quote.company_id=lead.company_id AND quote.branch_id=lead.branch_id AND quote.department_id IS NOT DISTINCT FROM lead.department_id AND quote.party_id=customer.id AND quote.currency=opportunity.currency AND quote.kind='quote'
 LEFT JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) sale ON sale.id=opportunity.sales_id AND sale.company_id=lead.company_id AND sale.branch_id=lead.branch_id AND sale.department_id IS NOT DISTINCT FROM lead.department_id AND sale.party_id=customer.id AND sale.currency=opportunity.currency AND sale.kind='sales' AND sale.source_id=quote.id
 LEFT JOIN (SELECT reservation.id,property.company_id,property.branch_id,property.id property_id,reservation.data_json::jsonb->>'guestId' guest_id FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id WHERE reservation.kind='reservation') reservation ON reservation.id=opportunity.reservation_id AND reservation.company_id=lead.company_id AND reservation.branch_id=lead.branch_id AND EXISTS(SELECT 1 FROM crm_guest_links guest_link WHERE guest_link.contact_id=native.contact_id AND guest_link.company_id=lead.company_id AND guest_link.guest_id=reservation.guest_id AND guest_link.property_id=reservation.property_id)
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE id=? AND company_id=?"#;
const READ_PURCHASE_OPPORTUNITY_EXISTS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_PURCHASE_OPPORTUNITY_EXISTS,
    sql: SQL_PURCHASE_OPPORTUNITY_EXISTS,
    bind_count: 2,
};

/// Native successor of the fixed CRM purchase opportunity witness read.
pub const CRM_RD_PURCHASE_OPPORTUNITY_WITNESS: &str = "crm_rd_purchase_opportunity_witness";
const SQL_PURCHASE_OPPORTUNITY_WITNESS: &str = r#"SELECT witness::text witness FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,jsonb_build_object('lead',lead.witness,'opportunity',jsonb_build_array(opportunity.id,opportunity.lead_id,opportunity.customer_id,opportunity.currency,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id),'quote',to_jsonb(quote),'sale',to_jsonb(sale),'reservation',to_jsonb(reservation)) witness
 FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead JOIN crm_leads native ON native.id=lead.id JOIN crm_accounts account ON account.id=native.account_id
 JOIN crm_opportunities opportunity ON opportunity.lead_id=lead.id JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=opportunity.customer_id AND customer.company_id=lead.company_id AND customer.kind='customer' AND account.finance_party_id=customer.id AND account.reviewed_by IS NOT NULL
 LEFT JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) quote ON quote.id=opportunity.quote_id AND quote.company_id=lead.company_id AND quote.branch_id=lead.branch_id AND quote.department_id IS NOT DISTINCT FROM lead.department_id AND quote.party_id=customer.id AND quote.currency=opportunity.currency AND quote.kind='quote'
 LEFT JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) sale ON sale.id=opportunity.sales_id AND sale.company_id=lead.company_id AND sale.branch_id=lead.branch_id AND sale.department_id IS NOT DISTINCT FROM lead.department_id AND sale.party_id=customer.id AND sale.currency=opportunity.currency AND sale.kind='sales' AND sale.source_id=quote.id
 LEFT JOIN (SELECT reservation.id,property.company_id,property.branch_id,property.id property_id,reservation.data_json::jsonb->>'guestId' guest_id FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id WHERE reservation.kind='reservation') reservation ON reservation.id=opportunity.reservation_id AND reservation.company_id=lead.company_id AND reservation.branch_id=lead.branch_id AND EXISTS(SELECT 1 FROM crm_guest_links guest_link WHERE guest_link.contact_id=native.contact_id AND guest_link.company_id=lead.company_id AND guest_link.guest_id=reservation.guest_id AND guest_link.property_id=reservation.property_id)
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE id=? AND company_id=?"#;
const READ_PURCHASE_OPPORTUNITY_WITNESS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_PURCHASE_OPPORTUNITY_WITNESS,
    sql: SQL_PURCHASE_OPPORTUNITY_WITNESS,
    bind_count: 2,
};

/// Native successor of the fixed CRM marketing assignment guard read.
pub const CRM_RD_MARKETING_ASSIGNMENT_ALLOWED: &str = "crm_rd_marketing_assignment_allowed";
const SQL_MARKETING_ASSIGNMENT_ALLOWED: &str = r#"SELECT (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('marketing'::text)) allowed FROM assignments WHERE id=?"#;
const READ_MARKETING_ASSIGNMENT_ALLOWED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_MARKETING_ASSIGNMENT_ALLOWED,
    sql: SQL_MARKETING_ASSIGNMENT_ALLOWED,
    bind_count: 1,
};

/// Native successor of the fixed CRM scoped marketing candidate read.
pub const CRM_RD_MARKETING_CANDIDATE_SCOPED: &str = "crm_rd_marketing_candidate_scoped";
const SQL_MARKETING_CANDIDATE_SCOPED: &str = r#"SELECT * FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) candidate WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?)"#;
const READ_MARKETING_CANDIDATE_SCOPED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_MARKETING_CANDIDATE_SCOPED,
    sql: SQL_MARKETING_CANDIDATE_SCOPED,
    bind_count: 6,
};

/// Native successor of the fixed CRM case-event create snapshot read.
pub const CRM_RD_CASE_EVENT_CREATE_SNAPSHOT: &str = "crm_rd_case_event_create_snapshot";
const SQL_CASE_EVENT_CREATE_SNAPSHOT: &str = r#"SELECT snapshot_json::text snapshot_json FROM crm_case_events WHERE id=? AND lead_id=? AND action='create' AND actor_id=?"#;
const READ_CASE_EVENT_CREATE_SNAPSHOT: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_CASE_EVENT_CREATE_SNAPSHOT,
    sql: SQL_CASE_EVENT_CREATE_SNAPSHOT,
    bind_count: 3,
};

/// Native successor of the fixed CRM marketing candidate read.
pub const CRM_RD_MARKETING_CANDIDATE: &str = "crm_rd_marketing_candidate";
const SQL_MARKETING_CANDIDATE: &str = r#"SELECT * FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) candidate WHERE id=? AND company_id=?"#;
const READ_MARKETING_CANDIDATE: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_MARKETING_CANDIDATE,
    sql: SQL_MARKETING_CANDIDATE,
    bind_count: 2,
};

/// Native successor of the fixed CRM marketing campaign existence probe read.
pub const CRM_RD_MARKETING_CAMPAIGN_EXISTS: &str = "crm_rd_marketing_campaign_exists";
const SQL_MARKETING_CAMPAIGN_EXISTS: &str = r#"SELECT 1 FROM (SELECT id,company_id FROM marketing_campaigns) campaign WHERE id=? AND company_id=?"#;
const READ_MARKETING_CAMPAIGN_EXISTS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_MARKETING_CAMPAIGN_EXISTS,
    sql: SQL_MARKETING_CAMPAIGN_EXISTS,
    bind_count: 2,
};

/// Allow-listed fixed reads owned by the CRM lead application and purchase
/// witness families. Callers supply only the positional values.
pub const READS: &[NativeReadStatement] = &[
    READ_LEAD_CAMPAIGN_OPTIONS,
    READ_LEAD_CURRENCY,
    READ_LEAD_RECIPIENT_OWNERS,
    READ_ACTIVE_CUSTOMER_PARTIES,
    READ_LEAD_QUOTES,
    READ_LEAD_SALES,
    READ_LEAD_GUEST_CANDIDATES,
    READ_LEAD_GUEST_RESERVATIONS,
    READ_LEAD_SOURCE_ORDERS,
    READ_LEAD_SOURCE_FOLLOWUPS,
    READ_OPPORTUNITY_LEAD,
    READ_PURCHASE_OPPORTUNITY_EXISTS,
    READ_PURCHASE_OPPORTUNITY_WITNESS,
    READ_MARKETING_ASSIGNMENT_ALLOWED,
    READ_MARKETING_CANDIDATE_SCOPED,
    READ_CASE_EVENT_CREATE_SNAPSHOT,
    READ_MARKETING_CANDIDATE,
    READ_MARKETING_CAMPAIGN_EXISTS,
];

#[cfg(test)]
mod tests {
    use super::*;

    const FIXED: &[(&str, &str, usize)] = &[
        (
            CRM_RD_LEAD_CAMPAIGN_OPTIONS,
            "SELECT id,code,name FROM (SELECT \"id\",\"company_id\",\"code\",\"name\",\"created_by\",\"created_at\",\"version\" FROM marketing_campaigns) marketing_campaigns WHERE company_id=? ORDER BY code",
            1,
        ),
        (
            CRM_RD_LEAD_CURRENCY,
            "SELECT currency FROM (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) commerce_settings WHERE company_id=?",
            1,
        ),
        (
            CRM_RD_OPPORTUNITY_LEAD,
            "SELECT lead_id FROM crm_opportunities WHERE id=?",
            1,
        ),
        (
            CRM_RD_MARKETING_ASSIGNMENT_ALLOWED,
            "SELECT (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('marketing'::text)) allowed FROM assignments WHERE id=?",
            1,
        ),
        (
            CRM_RD_CASE_EVENT_CREATE_SNAPSHOT,
            "SELECT snapshot_json::text snapshot_json FROM crm_case_events WHERE id=? AND lead_id=? AND action='create' AND actor_id=?",
            3,
        ),
        (
            CRM_RD_MARKETING_CANDIDATE,
            "SELECT * FROM (SELECT candidate.* FROM marketing_lead_candidates candidate\n JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version\n JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'\n JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'\n WHERE length(trim(candidate.consent_evidence))>=3) candidate WHERE id=? AND company_id=?",
            2,
        ),
        (
            CRM_RD_MARKETING_CAMPAIGN_EXISTS,
            "SELECT 1 FROM (SELECT id,company_id FROM marketing_campaigns) campaign WHERE id=? AND company_id=?",
            2,
        ),
    ];

    #[test]
    fn fixed_read_literals_are_byte_identical() {
        for (kind, sql, binds) in FIXED {
            let read = crate::adapters::native_read_sql::read_statement(kind).expect("read kind");
            assert_eq!(read.sql, *sql, "{kind}");
            assert_eq!(read.bind_count, *binds, "{kind}");
        }
    }

    #[test]
    fn reads_declare_matching_placeholder_counts_and_stay_ledger_free() {
        for read in READS {
            assert_eq!(
                read.sql.matches('?').count(),
                read.bind_count,
                "{}",
                read.kind
            );
            assert!(
                read.sql.to_ascii_uppercase().starts_with("SELECT"),
                "{}",
                read.kind
            );
            let upper = read.sql.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{}", read.kind);
            assert!(!upper.contains("UPDATE "), "{}", read.kind);
            assert!(!upper.contains("DELETE "), "{}", read.kind);
            assert!(!upper.contains("FOR UPDATE"), "{}", read.kind);
            assert!(!upper.contains("LOCK TABLE"), "{}", read.kind);
        }
    }

    #[test]
    fn duplicate_or_write_kinds_are_not_admitted() {
        let mut kinds = std::collections::BTreeSet::new();
        for read in READS {
            assert!(kinds.insert(read.kind), "{}", read.kind);
        }
        assert!(crate::adapters::native_read_sql::read_statement("crm_stmt_1").is_none());
        assert!(crate::adapters::native_read_sql::read_statement("not_a_native_read").is_none());
    }
}
