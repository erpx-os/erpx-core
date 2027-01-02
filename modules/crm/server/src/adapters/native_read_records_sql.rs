//! Owner-owned caller-unit read plans for the CRM lead records, Sales
//! projection, calendar fact and package-obligation families. Each kind
//! resolves to the exact retired TypeScript SELECT literal and its positional
//! bind count; the caller executes the statement on its own already-open unit.
//! No SQL is accepted from the wire and no TypeScript SQL remains for these
//! kinds.

use super::native_read_sql::NativeReadStatement;

/// Native successor of the lead records read.
pub const CRM_RD_LEAD_RECORDS: &str = "crm_rd_lead_records";
const SQL_LEAD_RECORDS: &str = r#"SELECT l.*,v.id opportunity_id,v.stage,v.expected_minor,v.currency,v.close_date,v.quote_id,v.quote_version,v.sales_id,v.reservation_id,v.win_source,v.won_at,v.version opportunity_version,v.customer_id,p.name customer_name,ca.finance_party_id account_customer_id,ca.version account_version,q.state quote_state,q.version current_quote_version,s.version sales_version,pp.property_id property_id,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=l.company_id AND user_id=l.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name,CASE WHEN EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=l.company_id AND a.user_id=l.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=l.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=l.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END owner_eligible FROM crm_leads l LEFT JOIN crm_accounts ca ON ca.id=l.account_id AND ca.company_id=l.company_id LEFT JOIN crm_opportunities v ON v.lead_id=l.id LEFT JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=v.customer_id AND p.company_id=l.company_id LEFT JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) q ON q.id=v.quote_id AND q.company_id=l.company_id LEFT JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at"  FROM commerce_orders) s ON s.id=v.sales_id AND s.company_id=l.company_id LEFT JOIN (SELECT reservation.id,reservation.property_id property_id,property.company_id company_id,property.branch_id branch_id,reservation.data_json::jsonb->>'guestId' guest_id,reservation.data_json::jsonb->>'state' state FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id WHERE reservation.kind='reservation') pp ON pp.id=v.reservation_id AND pp.company_id=l.company_id AND pp.branch_id=l.branch_id AND pp.state='confirmed' AND EXISTS(SELECT 1 FROM crm_guest_links gl WHERE gl.contact_id=l.contact_id AND gl.company_id=l.company_id AND gl.guest_id=pp.guest_id AND gl.property_id=pp.property_id AND gl.sharing_state='granted') WHERE l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?) AND true AND (?::text IS NULL OR l.id=?) ORDER BY l.updated_at DESC,l.id"#;
const READ_LEAD_RECORDS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_LEAD_RECORDS,
    sql: SQL_LEAD_RECORDS,
    bind_count: 7,
};
/// Native successor of the lead records filtered read.
pub const CRM_RD_LEAD_RECORDS_FILTERED: &str = "crm_rd_lead_records_filtered";
const SQL_LEAD_RECORDS_FILTERED: &str = r#"SELECT l.*,v.id opportunity_id,v.stage,v.expected_minor,v.currency,v.close_date,v.quote_id,v.quote_version,v.sales_id,v.reservation_id,v.win_source,v.won_at,v.version opportunity_version,v.customer_id,p.name customer_name,ca.finance_party_id account_customer_id,ca.version account_version,q.state quote_state,q.version current_quote_version,s.version sales_version,pp.property_id property_id,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=l.company_id AND user_id=l.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name,CASE WHEN EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=l.company_id AND a.user_id=l.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=l.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=l.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END owner_eligible FROM crm_leads l LEFT JOIN crm_accounts ca ON ca.id=l.account_id AND ca.company_id=l.company_id LEFT JOIN crm_opportunities v ON v.lead_id=l.id LEFT JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=v.customer_id AND p.company_id=l.company_id LEFT JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders) q ON q.id=v.quote_id AND q.company_id=l.company_id LEFT JOIN (SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at"  FROM commerce_orders) s ON s.id=v.sales_id AND s.company_id=l.company_id LEFT JOIN (SELECT reservation.id,reservation.property_id property_id,property.company_id company_id,property.branch_id branch_id,reservation.data_json::jsonb->>'guestId' guest_id,reservation.data_json::jsonb->>'state' state FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id WHERE reservation.kind='reservation') pp ON pp.id=v.reservation_id AND pp.company_id=l.company_id AND pp.branch_id=l.branch_id AND pp.state='confirmed' AND EXISTS(SELECT 1 FROM crm_guest_links gl WHERE gl.contact_id=l.contact_id AND gl.company_id=l.company_id AND gl.guest_id=pp.guest_id AND gl.property_id=pp.property_id AND gl.sharing_state='granted') WHERE l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) crm_native WHERE crm_native.id=l.id AND crm_native.company_id=l.company_id) AND (NOT EXISTS(SELECT 1 FROM crm_opportunities native_opportunity WHERE native_opportunity.lead_id=l.id) OR EXISTS(SELECT 1 FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,jsonb_build_object('lead',lead.witness,'opportunity',jsonb_build_array(opportunity.id,opportunity.lead_id,opportunity.customer_id,opportunity.currency,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id),'quote',to_jsonb(quote),'sale',to_jsonb(sale),'reservation',to_jsonb(reservation)) witness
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
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) native_opportunity WHERE native_opportunity.id=l.id AND native_opportunity.company_id=l.company_id)) AND (?::text IS NULL OR l.id=?) ORDER BY l.updated_at DESC,l.id"#;
const READ_LEAD_RECORDS_FILTERED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_LEAD_RECORDS_FILTERED,
    sql: SQL_LEAD_RECORDS_FILTERED,
    bind_count: 7,
};
/// Native successor of the sales open opportunities read.
pub const CRM_RD_SALES_OPEN_OPPORTUNITIES: &str = "crm_rd_sales_open_opportunities";
const SQL_SALES_OPEN_OPPORTUNITIES: &str = r#"SELECT l.id,l.title,l.due_date,v.stage,v.close_date,v.expected_minor,v.currency FROM crm_leads l JOIN crm_opportunities v ON v.lead_id=l.id WHERE l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?) AND TRUE AND v.customer_id=? AND l.status='qualified' AND v.stage NOT IN ('won','lost') ORDER BY v.close_date,l.id LIMIT 30"#;
const READ_SALES_OPEN_OPPORTUNITIES: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_SALES_OPEN_OPPORTUNITIES,
    sql: SQL_SALES_OPEN_OPPORTUNITIES,
    bind_count: 6,
};
/// Native successor of the sales open opportunities scoped read.
pub const CRM_RD_SALES_OPEN_OPPORTUNITIES_SCOPED: &str = "crm_rd_sales_open_opportunities_scoped";
const SQL_SALES_OPEN_OPPORTUNITIES_SCOPED: &str = r#"SELECT l.id,l.title,l.due_date,v.stage,v.close_date,v.expected_minor,v.currency FROM crm_leads l JOIN crm_opportunities v ON v.lead_id=l.id WHERE l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?) AND EXISTS(WITH crm_projection_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT lead.* FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead WHERE NOT EXISTS(SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=lead.id) OR EXISTS(SELECT 1 FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,jsonb_build_object('lead',lead.witness,'opportunity',jsonb_build_array(opportunity.id,opportunity.lead_id,opportunity.customer_id,opportunity.currency,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id),'quote',to_jsonb(quote),'sale',to_jsonb(sale),'reservation',to_jsonb(reservation)) witness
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
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE opportunity.id=lead.id AND opportunity.company_id=lead.company_id)) crm_projection CROSS JOIN crm_projection_clock WHERE crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_projection.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_projection.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_projection.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_projection.company_id AND starts_at<=crm_projection_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=crm_projection.company_id AND retained_at<=crm_projection_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) AND v.customer_id=? AND l.status='qualified' AND v.stage NOT IN ('won','lost') ORDER BY v.close_date,l.id LIMIT 30"#;
const READ_SALES_OPEN_OPPORTUNITIES_SCOPED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_SALES_OPEN_OPPORTUNITIES_SCOPED,
    sql: SQL_SALES_OPEN_OPPORTUNITIES_SCOPED,
    bind_count: 9,
};
/// Native successor of the sales open opportunities denied read.
pub const CRM_RD_SALES_OPEN_OPPORTUNITIES_DENIED: &str = "crm_rd_sales_open_opportunities_denied";
const SQL_SALES_OPEN_OPPORTUNITIES_DENIED: &str = r#"SELECT l.id,l.title,l.due_date,v.stage,v.close_date,v.expected_minor,v.currency FROM crm_leads l JOIN crm_opportunities v ON v.lead_id=l.id WHERE l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?) AND EXISTS(WITH crm_projection_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT lead.* FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead WHERE NOT EXISTS(SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=lead.id) OR EXISTS(SELECT 1 FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,jsonb_build_object('lead',lead.witness,'opportunity',jsonb_build_array(opportunity.id,opportunity.lead_id,opportunity.customer_id,opportunity.currency,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id),'quote',to_jsonb(quote),'sale',to_jsonb(sale),'reservation',to_jsonb(reservation)) witness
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
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE opportunity.id=lead.id AND opportunity.company_id=lead.company_id)) crm_projection CROSS JOIN crm_projection_clock WHERE crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND FALSE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_projection.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_projection.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_projection.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_projection.company_id AND starts_at<=crm_projection_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=crm_projection.company_id AND retained_at<=crm_projection_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) AND v.customer_id=? AND l.status='qualified' AND v.stage NOT IN ('won','lost') ORDER BY v.close_date,l.id LIMIT 30"#;
const READ_SALES_OPEN_OPPORTUNITIES_DENIED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_SALES_OPEN_OPPORTUNITIES_DENIED,
    sql: SQL_SALES_OPEN_OPPORTUNITIES_DENIED,
    bind_count: 9,
};
/// Native successor of the calendar lead facts read.
pub const CRM_RD_CALENDAR_LEAD_FACTS: &str = "crm_rd_calendar_lead_facts";
const SQL_CALENDAR_LEAD_FACTS: &str = r#"SELECT l.id,l.title,COALESCE(v.close_date,l.due_date) due_date,COALESCE(v.stage,l.status) status,l.version,l.branch_id,l.department_id,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=l.company_id AND user_id=l.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM crm_leads l LEFT JOIN crm_opportunities v ON v.lead_id=l.id WHERE l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?) AND coalesce(l.department_id,l.branch_id,l.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND l.status<>'disqualified' AND (v.stage IS NULL OR v.stage NOT IN ('won','lost')) AND COALESCE(v.close_date,l.due_date)>=? AND COALESCE(v.close_date,l.due_date)<? AND (?='team' OR l.owner_id=? OR l.created_by=?) AND (?::text IS NULL OR l.owner_id IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=l.company_id)) AND (?='' OR l.title ILIKE '%'||?||'%') AND TRUE ORDER BY due_date,l.id LIMIT ?"#;
const READ_CALENDAR_LEAD_FACTS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_CALENDAR_LEAD_FACTS,
    sql: SQL_CALENDAR_LEAD_FACTS,
    bind_count: 16,
};
/// Native successor of the calendar lead facts scoped read.
pub const CRM_RD_CALENDAR_LEAD_FACTS_SCOPED: &str = "crm_rd_calendar_lead_facts_scoped";
const SQL_CALENDAR_LEAD_FACTS_SCOPED: &str = r#"SELECT l.id,l.title,COALESCE(v.close_date,l.due_date) due_date,COALESCE(v.stage,l.status) status,l.version,l.branch_id,l.department_id,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=l.company_id AND user_id=l.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM crm_leads l LEFT JOIN crm_opportunities v ON v.lead_id=l.id WHERE l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?) AND coalesce(l.department_id,l.branch_id,l.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND l.status<>'disqualified' AND (v.stage IS NULL OR v.stage NOT IN ('won','lost')) AND COALESCE(v.close_date,l.due_date)>=? AND COALESCE(v.close_date,l.due_date)<? AND (?='team' OR l.owner_id=? OR l.created_by=?) AND (?::text IS NULL OR l.owner_id IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=l.company_id)) AND (?='' OR l.title ILIKE '%'||?||'%') AND EXISTS(WITH crm_projection_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT lead.* FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead WHERE NOT EXISTS(SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=lead.id) OR EXISTS(SELECT 1 FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,jsonb_build_object('lead',lead.witness,'opportunity',jsonb_build_array(opportunity.id,opportunity.lead_id,opportunity.customer_id,opportunity.currency,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id),'quote',to_jsonb(quote),'sale',to_jsonb(sale),'reservation',to_jsonb(reservation)) witness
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
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE opportunity.id=lead.id AND opportunity.company_id=lead.company_id)) crm_projection CROSS JOIN crm_projection_clock WHERE crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_projection.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_projection.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_projection.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_projection.company_id AND starts_at<=crm_projection_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=crm_projection.company_id AND retained_at<=crm_projection_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) ORDER BY due_date,l.id LIMIT ?"#;
const READ_CALENDAR_LEAD_FACTS_SCOPED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_CALENDAR_LEAD_FACTS_SCOPED,
    sql: SQL_CALENDAR_LEAD_FACTS_SCOPED,
    bind_count: 19,
};
/// Native successor of the calendar lead facts denied read.
pub const CRM_RD_CALENDAR_LEAD_FACTS_DENIED: &str = "crm_rd_calendar_lead_facts_denied";
const SQL_CALENDAR_LEAD_FACTS_DENIED: &str = r#"SELECT l.id,l.title,COALESCE(v.close_date,l.due_date) due_date,COALESCE(v.stage,l.status) status,l.version,l.branch_id,l.department_id,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=l.company_id AND user_id=l.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM crm_leads l LEFT JOIN crm_opportunities v ON v.lead_id=l.id WHERE l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?) AND coalesce(l.department_id,l.branch_id,l.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND l.status<>'disqualified' AND (v.stage IS NULL OR v.stage NOT IN ('won','lost')) AND COALESCE(v.close_date,l.due_date)>=? AND COALESCE(v.close_date,l.due_date)<? AND (?='team' OR l.owner_id=? OR l.created_by=?) AND (?::text IS NULL OR l.owner_id IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=l.company_id)) AND (?='' OR l.title ILIKE '%'||?||'%') AND EXISTS(WITH crm_projection_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT lead.* FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead WHERE NOT EXISTS(SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=lead.id) OR EXISTS(SELECT 1 FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,jsonb_build_object('lead',lead.witness,'opportunity',jsonb_build_array(opportunity.id,opportunity.lead_id,opportunity.customer_id,opportunity.currency,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id),'quote',to_jsonb(quote),'sale',to_jsonb(sale),'reservation',to_jsonb(reservation)) witness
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
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE opportunity.id=lead.id AND opportunity.company_id=lead.company_id)) crm_projection CROSS JOIN crm_projection_clock WHERE crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND FALSE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_projection.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_projection.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_projection.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_projection.company_id AND starts_at<=crm_projection_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=crm_projection.company_id AND retained_at<=crm_projection_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) ORDER BY due_date,l.id LIMIT ?"#;
const READ_CALENDAR_LEAD_FACTS_DENIED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_CALENDAR_LEAD_FACTS_DENIED,
    sql: SQL_CALENDAR_LEAD_FACTS_DENIED,
    bind_count: 19,
};
/// Native successor of the marketing package obligations read.
pub const CRM_RD_MARKETING_PACKAGE_OBLIGATIONS: &str = "crm_rd_marketing_package_obligations";
const SQL_MARKETING_PACKAGE_OBLIGATIONS: &str = r#"WITH scope AS(SELECT ?::text company_id),candidates AS MATERIALIZED(SELECT candidate.* FROM (SELECT c.*,valid.id IS NOT NULL AND EXISTS(SELECT 1 FROM marketing_assets form JOIN marketing_asset_events activated ON activated.asset_id=form.id AND activated.version=c.form_version AND activated.action='activate' AND activated.actor_id<>form.created_by JOIN command_receipts command ON activated.id='marketing-asset-event-'||command.command_id AND command.operation='marketing.asset.activate' AND command.record_id=form.id AND command.actor_id=activated.actor_id AND command.authority_json::jsonb->>'companyId'=c.company_id WHERE form.id=c.form_id AND form.company_id=c.company_id) source_valid FROM marketing_lead_candidates c LEFT JOIN (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) valid ON valid.id=c.id AND valid.company_id=c.company_id) candidate,scope WHERE candidate.company_id=scope.company_id)
 SELECT 'handoff' kind,c.id,to_jsonb(c)||jsonb_build_object('parent',to_jsonb(parent),'child',to_jsonb(child),'create',to_jsonb(created),'handoff',to_jsonb(handoff),'lead',to_jsonb(lead)) fact,
 c.status='handed_off' AND NOT COALESCE(c.source_valid AND c.reviewed_by<>c.created_by AND parent.command_id IS NOT NULL AND child.command_id IS NOT NULL AND created.id IS NOT NULL AND handoff.id IS NOT NULL AND native.id IS NOT NULL AND lead.created_by=c.reviewed_by AND lead.branch_id=c.branch_id AND lead.department_id IS NOT DISTINCT FROM NULLIF(child.authority_json::jsonb->>'departmentId','') AND lead.company_id=c.company_id AND c.crm_lead_id='lead-'||parent.command_id||'-crm'
 AND parent.operation='marketing.candidate.handoff' AND parent.record_id=c.id AND parent.actor_id=c.reviewed_by AND parent.authority_json::jsonb->>'companyId'=c.company_id AND parent.result_json::jsonb->>'id'=c.id AND parent.result_json::jsonb->>'crmLeadId'=c.crm_lead_id AND parent.result_json::jsonb->>'status'='handed_off' AND parent.result_json::jsonb->>'version'=c.version::text
 AND child.operation='crm.lead.create' AND child.record_id=c.crm_lead_id AND child.actor_id=c.reviewed_by AND child.authority_json::jsonb->>'companyId'=c.company_id AND child.result_json::jsonb->>'id'=c.crm_lead_id
 AND created.action='create' AND created.actor_id=c.reviewed_by AND created.snapshot_json::jsonb->>'sourceKind'='form' AND created.snapshot_json::jsonb->>'sourceId'=c.id AND created.snapshot_json::jsonb->>'branchId'=c.branch_id AND created.snapshot_json::jsonb->>'contactName'=c.contact_name AND created.snapshot_json::jsonb->>'contactDetail'=c.contact_detail AND created.snapshot_json::jsonb->>'brief'=c.brief AND created.snapshot_json::jsonb->>'source'='Marketing form '||c.form_id||'; attribution '||c.attribution_json AND created.snapshot_json::jsonb->>'sourceEvidence'='Reviewed candidate '||c.id||' from form '||c.form_id||' version '||c.form_version::text
 AND handoff.version=c.version AND handoff.event_type='crm_handoff' AND handoff.actor_id=c.reviewed_by
 AND EXISTS(SELECT 1 FROM (SELECT * FROM marketing_touches) touch WHERE touch.id='touch-'||child.command_id AND touch.company_id=c.company_id AND touch.lead_id=c.crm_lead_id AND touch.source_kind='form' AND touch.source_id=c.id AND touch.campaign_id IS NOT DISTINCT FROM NULLIF(c.attribution_json::jsonb->>'campaignId','')),false) pending
 FROM candidates c LEFT JOIN command_receipts parent ON parent.record_id=c.id AND parent.operation='marketing.candidate.handoff' LEFT JOIN command_receipts child ON child.command_id=parent.command_id||'-crm' LEFT JOIN crm_case_events created ON created.id='crm-event-'||child.command_id||'-lead' AND created.lead_id=c.crm_lead_id LEFT JOIN (SELECT * FROM marketing_engagement_events) handoff ON handoff.id='marketing-engagement-'||parent.command_id AND handoff.candidate_id=c.id LEFT JOIN crm_leads lead ON lead.id=c.crm_lead_id LEFT JOIN (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) native ON native.id=lead.id AND native.company_id=c.company_id
 UNION ALL SELECT 'attribution',touch.id,to_jsonb(touch),NOT COALESCE(lead.id IS NOT NULL AND (touch.campaign_id IS NULL OR campaign.id IS NOT NULL) AND (touch.source_kind='staff' AND touch.source_id=touch.lead_id OR touch.source_kind='form' AND EXISTS(SELECT 1 FROM candidates c WHERE c.id=touch.source_id AND c.source_valid AND c.status='handed_off' AND c.crm_lead_id=touch.lead_id) OR touch.source_kind='pms' AND EXISTS(SELECT 1 FROM (SELECT reservation.id,property.company_id,property.branch_id,property.id property_id,reservation.data_json::jsonb->>'guestId' guest_id FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id WHERE reservation.kind='reservation') reservation JOIN crm_opportunities opportunity ON opportunity.lead_id=touch.lead_id AND opportunity.reservation_id=reservation.id WHERE reservation.id=touch.source_id AND reservation.company_id=touch.company_id AND reservation.branch_id=lead.branch_id)),false)
 FROM (SELECT * FROM marketing_touches) touch CROSS JOIN scope LEFT JOIN (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead ON lead.id=touch.lead_id AND lead.company_id=touch.company_id LEFT JOIN (SELECT * FROM marketing_campaigns) campaign ON campaign.id=touch.campaign_id AND campaign.company_id=touch.company_id WHERE touch.company_id=scope.company_id AND (touch.source_kind='form' OR touch.campaign_id IS NOT NULL) ORDER BY kind,id"#;
const READ_MARKETING_PACKAGE_OBLIGATIONS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_MARKETING_PACKAGE_OBLIGATIONS,
    sql: SQL_MARKETING_PACKAGE_OBLIGATIONS,
    bind_count: 1,
};
/// Native successor of the sales package obligations read.
pub const CRM_RD_SALES_PACKAGE_OBLIGATIONS: &str = "crm_rd_sales_package_obligations";
const SQL_SALES_PACKAGE_OBLIGATIONS: &str = r#"WITH scope AS(SELECT ?::text company_id),leads AS MATERIALIZED(SELECT l.* FROM crm_leads l,scope WHERE l.company_id=scope.company_id)
 SELECT 'lead' kind,l.id,to_jsonb(l) fact,NOT COALESCE((l.status='disqualified' AND EXISTS(SELECT 1 FROM crm_case_events event JOIN command_receipts receipt ON event.id='crm-event-'||receipt.command_id||'-lead' AND receipt.record_id=l.id AND receipt.operation='crm.lead.disqualify' AND receipt.actor_id=event.actor_id AND receipt.authority_json::jsonb->>'companyId'=l.company_id WHERE event.lead_id=l.id AND event.opportunity_id IS NULL AND event.version=l.version AND event.action='disqualify' AND receipt.result_json::jsonb->>'version'=l.version::text)) OR(l.status='qualified' AND EXISTS(SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=l.id AND opportunity.stage IN ('won','lost'))),false) pending FROM leads l
 UNION ALL SELECT 'lead-identity',l.id,jsonb_build_object('lead',to_jsonb(l),'account',to_jsonb(account),'contact',to_jsonb(contact)),account.id IS NULL OR contact.id IS NULL OR(account.finance_party_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM (SELECT id,company_id,kind,status FROM finance_parties) customer WHERE customer.id=account.finance_party_id AND customer.company_id=l.company_id AND customer.kind='customer')) FROM leads l LEFT JOIN crm_accounts account ON account.id=l.account_id AND account.company_id=l.company_id LEFT JOIN crm_contacts contact ON contact.id=l.contact_id AND contact.company_id=l.company_id AND contact.account_id=account.id
 UNION ALL SELECT 'opportunity',o.id,to_jsonb(o),NOT COALESCE(o.stage IN ('won','lost') AND EXISTS(SELECT 1 FROM crm_case_events event JOIN command_receipts receipt ON event.id='crm-event-'||receipt.command_id||'-deal' AND receipt.record_id=l.id AND receipt.actor_id=event.actor_id AND receipt.operation=CASE WHEN o.stage='lost' THEN 'crm.opportunity.lose' WHEN o.win_source='pms' THEN 'crm.opportunity.win-pms' ELSE 'crm.opportunity.win' END AND receipt.authority_json::jsonb->>'companyId'=l.company_id WHERE event.lead_id=l.id AND event.opportunity_id=o.id AND event.version=o.version AND event.action=CASE WHEN o.stage='lost' THEN 'lose' WHEN o.win_source='pms' THEN 'win-pms' ELSE 'win' END AND event.snapshot_json->>'stage'=o.stage)
 AND(o.stage='lost' OR o.win_source='sales' AND EXISTS(SELECT 1 FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) actual_sale JOIN (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) quote ON quote.id=actual_sale.source_id AND quote.company_id=actual_sale.company_id AND quote.kind='quote' WHERE actual_sale.id=o.sales_id AND actual_sale.kind='sales' AND actual_sale.company_id=l.company_id AND actual_sale.party_id=o.customer_id AND actual_sale.currency=o.currency AND actual_sale.branch_id=l.branch_id AND actual_sale.department_id IS NOT DISTINCT FROM l.department_id AND quote.id=o.quote_id)
 OR o.win_source='pms' AND EXISTS(SELECT 1 FROM (SELECT reservation.id,property.company_id,property.branch_id,property.id property_id,reservation.data_json::jsonb->>'guestId' guest_id FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id WHERE reservation.kind='reservation') reservation JOIN crm_guest_links guest ON guest.guest_id=reservation.guest_id AND guest.property_id=reservation.property_id AND guest.company_id=reservation.company_id AND guest.contact_id=l.contact_id WHERE reservation.id=o.reservation_id AND reservation.company_id=l.company_id AND reservation.branch_id=l.branch_id)),false) FROM crm_opportunities o JOIN leads l ON l.id=o.lead_id
 UNION ALL SELECT 'activity',activity.id,to_jsonb(activity),l.id IS NULL OR activity.company_id<>l.company_id OR activity.status='open' OR NOT EXISTS(SELECT 1 FROM crm_lead_activity_events event JOIN command_receipts receipt ON event.id='crm-activity-event-'||receipt.command_id AND receipt.record_id=activity.id AND receipt.operation='crm.activity.'||event.action AND receipt.actor_id=event.actor_id AND receipt.authority_json::jsonb->>'companyId'=activity.company_id WHERE event.activity_id=activity.id AND event.version=activity.version AND event.action=CASE activity.status WHEN 'completed' THEN 'complete' WHEN 'cancelled' THEN 'cancel' END AND event.owner_id=activity.owner_id AND event.due_date=activity.due_date AND receipt.result_json::jsonb->>'version'=activity.version::text) FROM crm_lead_activities activity LEFT JOIN crm_leads l ON l.id=activity.lead_id CROSS JOIN scope WHERE activity.company_id=scope.company_id OR l.company_id=scope.company_id
 UNION ALL SELECT 'lead-history',event.id,to_jsonb(event),false FROM crm_case_events event JOIN leads l ON l.id=event.lead_id
 UNION ALL SELECT 'activity-history',event.id,to_jsonb(event),false FROM crm_lead_activity_events event JOIN crm_lead_activities activity ON activity.id=event.activity_id CROSS JOIN scope WHERE activity.company_id=scope.company_id
 UNION ALL SELECT 'guest-sharing-history',event.id,to_jsonb(event),false FROM crm_guest_sharing_events event,scope WHERE event.company_id=scope.company_id
 UNION ALL SELECT 'account',account.id,to_jsonb(account),account.finance_party_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM (SELECT id,company_id,kind,status FROM finance_parties) customer WHERE customer.id=account.finance_party_id AND customer.company_id=account.company_id AND customer.kind='customer') FROM crm_accounts account,scope WHERE account.company_id=scope.company_id
 UNION ALL SELECT 'contact',contact.id,to_jsonb(contact),NOT EXISTS(SELECT 1 FROM crm_accounts account WHERE account.id=contact.account_id AND account.company_id=contact.company_id) FROM crm_contacts contact,scope WHERE contact.company_id=scope.company_id
 UNION ALL SELECT 'guest-identity',guest.id,to_jsonb(guest),NOT EXISTS(SELECT 1 FROM crm_contacts contact JOIN (SELECT guest.id,property.company_id,property.branch_id,property.id property_id FROM pms_records guest JOIN pms_properties property ON property.id=guest.property_id WHERE guest.kind='guest') original ON original.id=guest.guest_id AND original.property_id=guest.property_id AND original.company_id=guest.company_id WHERE contact.id=guest.contact_id AND contact.company_id=guest.company_id) FROM crm_guest_links guest,scope WHERE guest.company_id=scope.company_id ORDER BY kind,id"#;
const READ_SALES_PACKAGE_OBLIGATIONS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_SALES_PACKAGE_OBLIGATIONS,
    sql: SQL_SALES_PACKAGE_OBLIGATIONS,
    bind_count: 1,
};

/// The lead-records statement for one enforcement selection (family-25):
/// the filtered variant when the commerce-package mode is not `disabled`,
/// the unfiltered variant when it is. Both arms are the registered
/// entries above, so per-mode SQL bytes and the bind count (7) never
/// change; the planner strips the leading mode plan value.
pub fn lead_records_statement(filtered: bool) -> &'static NativeReadStatement {
    if filtered {
        &READ_LEAD_RECORDS_FILTERED
    } else {
        &READ_LEAD_RECORDS
    }
}

/// Allow-listed fixed CRM record, projection, calendar and obligation reads.
pub const READS: &[NativeReadStatement] = &[
    READ_LEAD_RECORDS,
    READ_LEAD_RECORDS_FILTERED,
    READ_SALES_OPEN_OPPORTUNITIES,
    READ_SALES_OPEN_OPPORTUNITIES_SCOPED,
    READ_SALES_OPEN_OPPORTUNITIES_DENIED,
    READ_CALENDAR_LEAD_FACTS,
    READ_CALENDAR_LEAD_FACTS_SCOPED,
    READ_CALENDAR_LEAD_FACTS_DENIED,
    READ_MARKETING_PACKAGE_OBLIGATIONS,
    READ_SALES_PACKAGE_OBLIGATIONS,
];

#[cfg(test)]
mod tests {
    use super::*;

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
                read.sql.to_ascii_uppercase().starts_with("SELECT")
                    || read.sql.to_ascii_uppercase().starts_with("WITH"),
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
    fn lead_records_mode_selection_keeps_per_mode_bytes_and_binds() {
        // Family-25 per-pair case: mode selection returns the exact
        // registered statement for each mode at the unchanged bind count.
        assert_eq!(lead_records_statement(false).sql, SQL_LEAD_RECORDS);
        assert_eq!(lead_records_statement(false).bind_count, 7);
        assert_eq!(lead_records_statement(true).sql, SQL_LEAD_RECORDS_FILTERED);
        assert_eq!(lead_records_statement(true).bind_count, 7);
        let disabled = crate::adapters::native_read_sql::enforcement_mode_statement(
            CRM_RD_LEAD_RECORDS,
            "disabled",
        )
        .expect("disabled mode");
        assert_eq!(disabled.kind, CRM_RD_LEAD_RECORDS);
        assert_eq!(disabled.sql, SQL_LEAD_RECORDS);
        assert_eq!(disabled.bind_count, 7);
        for mode in ["shadow", "enforced"] {
            let selected = crate::adapters::native_read_sql::enforcement_mode_statement(
                CRM_RD_LEAD_RECORDS,
                mode,
            )
            .expect(mode);
            assert_eq!(selected.kind, CRM_RD_LEAD_RECORDS_FILTERED, "{mode}");
            assert_eq!(selected.sql, SQL_LEAD_RECORDS_FILTERED, "{mode}");
            assert_eq!(selected.bind_count, 7, "{mode}");
            assert_eq!(selected.sql.matches('?').count(), 7, "{mode}");
        }
        assert!(
            crate::adapters::native_read_sql::enforcement_mode_statement(
                CRM_RD_LEAD_RECORDS,
                "bogus"
            )
            .is_none()
        );
    }

    #[test]
    fn lead_records_project_trusted_property_and_keep_sales_version() {
        for sql in [SQL_LEAD_RECORDS, SQL_LEAD_RECORDS_FILTERED] {
            assert!(sql.contains("pp.property_id property_id"));
            assert!(sql.contains("pp.company_id=l.company_id"));
            assert!(sql.contains("pp.branch_id=l.branch_id"));
            assert!(sql.contains("pp.state='confirmed'"));
            assert!(sql.contains("gl.sharing_state='granted'"));
            assert!(sql.contains("s.version sales_version"));
            assert_eq!(sql.matches('?').count(), 7);
        }
    }

    #[test]
    fn duplicate_or_write_kinds_are_not_admitted() {
        let mut kinds = std::collections::BTreeSet::new();
        for read in READS {
            assert!(kinds.insert(read.kind), "{}", read.kind);
            assert!(
                crate::adapters::native_read_sql::read_statement(read.kind).is_some(),
                "{}",
                read.kind
            );
        }
        assert!(
            crate::adapters::native_read_sql::read_statement("crm_rd_not_registered").is_none()
        );
    }
}
