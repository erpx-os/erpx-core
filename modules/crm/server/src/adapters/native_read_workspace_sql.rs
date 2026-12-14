//! Owner-owned caller-unit read plans for the CRM identity, record, attachment,
//! purchase and analytics workspaces. Each kind resolves to the exact retired
//! TypeScript SELECT literal and its positional bind count; the caller executes
//! the statement on its own already-open unit. No SQL is accepted from the wire
//! and no TypeScript SQL remains for these kinds.

use super::native_read_sql::NativeReadStatement;

/// Native successor of the fixed CRM account attachment image read.
pub const CRM_RD_ATTACHMENT_ACCOUNT_IMAGE: &str = "crm_rd_attachment_account_image";
const SQL_ATTACHMENT_ACCOUNT_IMAGE: &str = r#"SELECT jsonb_build_object('account',to_jsonb(account),
  'contacts',(SELECT jsonb_agg(to_jsonb(contact) ORDER BY contact.id) FROM crm_contacts contact WHERE contact.account_id=account.id AND contact.company_id=account.company_id),
  'leads',(SELECT jsonb_agg(to_jsonb(lead) ORDER BY lead.id) FROM crm_leads lead WHERE lead.account_id=account.id AND lead.company_id=account.company_id),
  'native',(SELECT jsonb_agg(to_jsonb(native)) FROM (SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,jsonb_build_array(account.id,account.company_id,account.kind,account.created_by) witness FROM crm_accounts account LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=account.company_id AND customer.kind='customer' WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) native WHERE native.id=account.id AND native.company_id=account.company_id))::text image,
  account.finance_party_id customer_id,NULL::text quote_id,NULL::text sales_id,NULL::text reservation_id FROM crm_accounts account WHERE account.id=? AND account.company_id=?"#;
const READ_ATTACHMENT_ACCOUNT_IMAGE: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ATTACHMENT_ACCOUNT_IMAGE,
    sql: SQL_ATTACHMENT_ACCOUNT_IMAGE,
    bind_count: 2,
};

/// Native successor of the fixed CRM opportunity attachment image read.
pub const CRM_RD_ATTACHMENT_OPPORTUNITY_IMAGE: &str = "crm_rd_attachment_opportunity_image";
const SQL_ATTACHMENT_OPPORTUNITY_IMAGE: &str = r#"SELECT jsonb_build_object('opportunity',to_jsonb(opportunity),'lead',to_jsonb(lead),'account',to_jsonb(account),'contact',to_jsonb(contact),
  'guestLinks',(SELECT jsonb_agg(to_jsonb(link) ORDER BY link.id) FROM crm_guest_links link WHERE link.company_id=lead.company_id AND link.contact_id=lead.contact_id),
  'native',(SELECT jsonb_agg(to_jsonb(native)) FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,jsonb_build_object('lead',lead.witness,'opportunity',jsonb_build_array(opportunity.id,opportunity.lead_id,opportunity.customer_id,opportunity.currency,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id),'quote',to_jsonb(quote),'sale',to_jsonb(sale),'reservation',to_jsonb(reservation)) witness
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
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) native WHERE native.id=lead.id AND native.company_id=lead.company_id))::text image,
  opportunity.customer_id,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id FROM crm_opportunities opportunity JOIN crm_leads lead ON lead.id=opportunity.lead_id
  LEFT JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
  LEFT JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
  WHERE opportunity.id=? AND lead.company_id=?"#;
const READ_ATTACHMENT_OPPORTUNITY_IMAGE: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ATTACHMENT_OPPORTUNITY_IMAGE,
    sql: SQL_ATTACHMENT_OPPORTUNITY_IMAGE,
    bind_count: 2,
};

/// Native successor of the fixed CRM account attachment source witness read.
pub const CRM_RD_ATTACHMENT_ACCOUNT_SOURCE: &str = "crm_rd_attachment_account_source";
const SQL_ATTACHMENT_ACCOUNT_SOURCE: &str = r#"SELECT (SELECT jsonb_build_object('account',to_jsonb(account)-'version'-'updated_at','native',native.witness)::text
 FROM crm_accounts account JOIN (SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,jsonb_build_array(account.id,account.company_id,account.kind,account.created_by) witness FROM crm_accounts account LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=account.company_id AND customer.kind='customer' WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) native ON native.id=account.id AND native.company_id=account.company_id
 WHERE account.id=? AND account.company_id=? AND (?::text IS NULL OR account.created_by=? OR EXISTS(SELECT 1 FROM crm_leads lead WHERE lead.account_id=account.id AND lead.company_id=account.company_id AND lead.branch_id=? AND (?::text IS NULL OR lead.department_id=?)))) witness"#;
const READ_ATTACHMENT_ACCOUNT_SOURCE: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ATTACHMENT_ACCOUNT_SOURCE,
    sql: SQL_ATTACHMENT_ACCOUNT_SOURCE,
    bind_count: 7,
};

/// Native successor of the fixed CRM opportunity attachment source witness read.
pub const CRM_RD_ATTACHMENT_OPPORTUNITY_SOURCE: &str = "crm_rd_attachment_opportunity_source";
const SQL_ATTACHMENT_OPPORTUNITY_SOURCE: &str = r#"SELECT (SELECT jsonb_build_object('opportunity',to_jsonb(opportunity)-'version'-'updated_at','lead',to_jsonb(lead)-'version'-'updated_at','native',native.witness)::text
 FROM crm_opportunities opportunity JOIN crm_leads lead ON lead.id=opportunity.lead_id JOIN (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,jsonb_build_object('lead',lead.witness,'opportunity',jsonb_build_array(opportunity.id,opportunity.lead_id,opportunity.customer_id,opportunity.currency,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id),'quote',to_jsonb(quote),'sale',to_jsonb(sale),'reservation',to_jsonb(reservation)) witness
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
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) native ON native.id=lead.id AND native.company_id=lead.company_id
 WHERE opportunity.id=? AND lead.company_id=? AND (?::text IS NULL OR lead.branch_id=?) AND (?::text IS NULL OR lead.department_id=?)) witness"#;
const READ_ATTACHMENT_OPPORTUNITY_SOURCE: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ATTACHMENT_OPPORTUNITY_SOURCE,
    sql: SQL_ATTACHMENT_OPPORTUNITY_SOURCE,
    bind_count: 6,
};

/// Native successor of the fixed CRM analytics property option read.
pub const CRM_RD_ANALYTICS_PROPERTY_OPTIONS: &str = "crm_rd_analytics_property_options";
const SQL_ANALYTICS_PROPERTY_OPTIONS: &str = r#"WITH report_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT property.id,property.name FROM pms_properties property CROSS JOIN report_clock WHERE property.company_id=? AND (?::text IS NULL OR property.branch_id=?)  ORDER BY property.name"#;
const READ_ANALYTICS_PROPERTY_OPTIONS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ANALYTICS_PROPERTY_OPTIONS,
    sql: SQL_ANALYTICS_PROPERTY_OPTIONS,
    bind_count: 3,
};

/// Native successor of the scoped CRM analytics property option read.
pub const CRM_RD_ANALYTICS_PROPERTY_OPTIONS_SCOPED: &str =
    "crm_rd_analytics_property_options_scoped";
const SQL_ANALYTICS_PROPERTY_OPTIONS_SCOPED: &str = r#"WITH report_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT property.id,property.name FROM pms_properties property CROSS JOIN report_clock WHERE property.company_id=? AND (?::text IS NULL OR property.branch_id=?) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=property.company_id AND starts_at<=report_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=property.company_id AND retained_at<=report_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) AND EXISTS(SELECT 1 FROM (SELECT property.company_id,property.branch_id,?::text department_id) hotel_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=hotel_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'pms.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=hotel_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=hotel_scope.department_id))) ORDER BY property.name"#;
const READ_ANALYTICS_PROPERTY_OPTIONS_SCOPED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ANALYTICS_PROPERTY_OPTIONS_SCOPED,
    sql: SQL_ANALYTICS_PROPERTY_OPTIONS_SCOPED,
    bind_count: 7,
};

/// Native successor of the fixed CRM native identity existence probe.
pub const CRM_RD_NATIVE_IDENTITY_EXISTS: &str = "crm_rd_native_identity_exists";
const SQL_NATIVE_IDENTITY_EXISTS: &str = r#"SELECT 1 FROM (SELECT id FROM crm_leads UNION ALL SELECT id FROM crm_lead_activities UNION ALL SELECT id FROM crm_opportunities UNION ALL SELECT id FROM crm_accounts UNION ALL SELECT id FROM crm_contacts UNION ALL SELECT id FROM crm_guest_links) actual WHERE id=?"#;
const READ_NATIVE_IDENTITY_EXISTS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_NATIVE_IDENTITY_EXISTS,
    sql: SQL_NATIVE_IDENTITY_EXISTS,
    bind_count: 1,
};

/// Native successor of the fixed CRM account attachment policy read.
pub const CRM_RD_ATTACHMENT_ACCOUNT_POLICY: &str = "crm_rd_attachment_account_policy";
const SQL_ATTACHMENT_ACCOUNT_POLICY: &str = r#"SELECT account.company_id,account.version
    FROM crm_accounts account
    WHERE account.id=? AND account.company_id=?
      AND (?::text IS NULL OR account.created_by=? OR EXISTS(SELECT 1 FROM crm_leads lead WHERE lead.account_id=account.id AND lead.company_id=account.company_id AND lead.branch_id=? AND (?::text IS NULL OR lead.department_id=?)))"#;
pub const READ_ATTACHMENT_ACCOUNT_POLICY: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ATTACHMENT_ACCOUNT_POLICY,
    sql: SQL_ATTACHMENT_ACCOUNT_POLICY,
    bind_count: 7,
};

/// Native successor of the fixed CRM opportunity attachment policy read.
pub const CRM_RD_ATTACHMENT_OPPORTUNITY_POLICY: &str = "crm_rd_attachment_opportunity_policy";
const SQL_ATTACHMENT_OPPORTUNITY_POLICY: &str = r#"SELECT l.company_id,l.branch_id,l.department_id,l.owner_id,o.version,
      CASE WHEN EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=l.company_id AND a.user_id=l.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=l.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=l.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END owner_eligible
    FROM crm_opportunities o JOIN crm_leads l ON l.id=o.lead_id
    WHERE o.id=? AND l.company_id=?
      AND (?::text IS NULL OR l.branch_id=?)
      AND (?::text IS NULL OR l.department_id=?)"#;
pub const READ_ATTACHMENT_OPPORTUNITY_POLICY: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ATTACHMENT_OPPORTUNITY_POLICY,
    sql: SQL_ATTACHMENT_OPPORTUNITY_POLICY,
    bind_count: 6,
};

/// Native successor of the fixed CRM purchase command-receipt probe read.
pub const CRM_RD_COMMAND_RECEIPT_EXISTS: &str = "crm_rd_command_receipt_exists";
const SQL_COMMAND_RECEIPT_EXISTS: &str = r#"SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"#;
const READ_COMMAND_RECEIPT_EXISTS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_COMMAND_RECEIPT_EXISTS,
    sql: SQL_COMMAND_RECEIPT_EXISTS,
    bind_count: 5,
};

/// Native successor of the fixed CRM lead opportunity existence probe read.
pub const CRM_RD_OPPORTUNITY_LEAD_EXISTS: &str = "crm_rd_opportunity_lead_exists";
const SQL_OPPORTUNITY_LEAD_EXISTS: &str = r#"SELECT 1 FROM crm_opportunities WHERE lead_id=?"#;
const READ_OPPORTUNITY_LEAD_EXISTS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_OPPORTUNITY_LEAD_EXISTS,
    sql: SQL_OPPORTUNITY_LEAD_EXISTS,
    bind_count: 1,
};

/// Native successor of the fixed CRM lead purchase source witness read.
pub const CRM_RD_PURCHASE_SOURCE_LEAD: &str = "crm_rd_purchase_source_lead";
const SQL_PURCHASE_SOURCE_LEAD: &str = r#"SELECT id,company_id,branch_id,department_id,witness::text witness FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) actual WHERE id=? AND company_id=? AND (?::text IS NULL OR actual.branch_id=?) AND (?::text IS NULL OR actual.department_id=?)"#;
const READ_PURCHASE_SOURCE_LEAD: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_PURCHASE_SOURCE_LEAD,
    sql: SQL_PURCHASE_SOURCE_LEAD,
    bind_count: 6,
};

/// Native successor of the fixed CRM activity purchase source witness read.
pub const CRM_RD_PURCHASE_SOURCE_ACTIVITY: &str = "crm_rd_purchase_source_activity";
const SQL_PURCHASE_SOURCE_ACTIVITY: &str = r#"SELECT id,company_id,branch_id,department_id,witness::text witness FROM (SELECT activity.id,activity.company_id,lead.branch_id,lead.department_id,jsonb_build_object('activity',jsonb_build_array(activity.id,activity.company_id,activity.lead_id,activity.created_by),'lead',lead.witness) witness FROM crm_lead_activities activity JOIN (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead ON lead.id=activity.lead_id AND lead.company_id=activity.company_id) actual WHERE id=? AND company_id=? AND (?::text IS NULL OR actual.branch_id=?) AND (?::text IS NULL OR actual.department_id=?)"#;
const READ_PURCHASE_SOURCE_ACTIVITY: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_PURCHASE_SOURCE_ACTIVITY,
    sql: SQL_PURCHASE_SOURCE_ACTIVITY,
    bind_count: 6,
};

/// Native successor of the fixed CRM account purchase source witness read.
pub const CRM_RD_PURCHASE_SOURCE_ACCOUNT: &str = "crm_rd_purchase_source_account";
const SQL_PURCHASE_SOURCE_ACCOUNT: &str = r#"SELECT id,company_id,branch_id,department_id,witness::text witness FROM (SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,jsonb_build_array(account.id,account.company_id,account.kind,account.created_by) witness FROM crm_accounts account LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=account.company_id AND customer.kind='customer' WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) actual WHERE id=? AND company_id=? AND (?::text IS NULL OR actual.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.account_id=actual.id AND l.company_id=actual.company_id AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?)))"#;
const READ_PURCHASE_SOURCE_ACCOUNT: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_PURCHASE_SOURCE_ACCOUNT,
    sql: SQL_PURCHASE_SOURCE_ACCOUNT,
    bind_count: 7,
};

/// Native successor of the fixed CRM contact purchase source witness read.
pub const CRM_RD_PURCHASE_SOURCE_CONTACT: &str = "crm_rd_purchase_source_contact";
const SQL_PURCHASE_SOURCE_CONTACT: &str = r#"SELECT id,company_id,branch_id,department_id,witness::text witness FROM (SELECT contact.id,contact.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by) witness FROM crm_contacts contact JOIN (SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,jsonb_build_array(account.id,account.company_id,account.kind,account.created_by) witness FROM crm_accounts account LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=account.company_id AND customer.kind='customer' WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) account ON account.id=contact.account_id AND account.company_id=contact.company_id) actual WHERE id=? AND company_id=? AND (?::text IS NULL OR actual.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.contact_id=actual.id AND l.company_id=actual.company_id AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?)))"#;
const READ_PURCHASE_SOURCE_CONTACT: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_PURCHASE_SOURCE_CONTACT,
    sql: SQL_PURCHASE_SOURCE_CONTACT,
    bind_count: 7,
};

/// Native successor of the fixed CRM guest-link purchase source witness read.
pub const CRM_RD_PURCHASE_SOURCE_GUEST_LINK: &str = "crm_rd_purchase_source_guest_link";
const SQL_PURCHASE_SOURCE_GUEST_LINK: &str = r#"SELECT id,company_id,branch_id,department_id,witness::text witness FROM (SELECT link.id,link.company_id,guest.branch_id,NULL::text department_id,account.created_by,
 jsonb_build_object('link',jsonb_build_array(link.id,link.company_id,link.contact_id,link.guest_id,link.property_id),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'guest',to_jsonb(guest)) witness FROM crm_guest_links link
 JOIN crm_contacts contact ON contact.id=link.contact_id AND contact.company_id=link.company_id
 JOIN crm_accounts account ON account.id=contact.account_id AND account.company_id=link.company_id
 JOIN (SELECT guest.id,property.company_id,property.branch_id,property.id property_id FROM pms_records guest JOIN pms_properties property ON property.id=guest.property_id WHERE guest.kind='guest') guest ON guest.id=link.guest_id AND guest.property_id=link.property_id AND guest.company_id=link.company_id) actual WHERE id=? AND company_id=? AND (?::text IS NULL OR actual.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.contact_id=(SELECT contact_id FROM crm_guest_links WHERE id=actual.id) AND l.company_id=actual.company_id AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?)))"#;
const READ_PURCHASE_SOURCE_GUEST_LINK: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_PURCHASE_SOURCE_GUEST_LINK,
    sql: SQL_PURCHASE_SOURCE_GUEST_LINK,
    bind_count: 7,
};

/// Native successor of the fixed CRM eligible lead owner probe read.
pub const CRM_RD_LEAD_ELIGIBLE_OWNER: &str = "crm_rd_lead_eligible_owner";
const SQL_LEAD_ELIGIBLE_OWNER: &str = r#"SELECT 1 FROM crm_leads l WHERE l.id=? AND l.company_id=? AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=l.company_id AND a.user_id=l.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=l.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=l.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))"#;
const READ_LEAD_ELIGIBLE_OWNER: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_LEAD_ELIGIBLE_OWNER,
    sql: SQL_LEAD_ELIGIBLE_OWNER,
    bind_count: 2,
};

/// Native successor of the fixed CRM eligible activity owner probe read.
pub const CRM_RD_LEAD_ACTIVITY_ELIGIBLE_OWNER: &str = "crm_rd_lead_activity_eligible_owner";
const SQL_LEAD_ACTIVITY_ELIGIBLE_OWNER: &str = r#"SELECT 1 FROM crm_lead_activities c JOIN crm_leads l ON l.id=c.lead_id AND l.company_id=c.company_id WHERE c.id=? AND c.company_id=? AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=l.company_id AND a.user_id=c.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=l.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=l.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))"#;
const READ_LEAD_ACTIVITY_ELIGIBLE_OWNER: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_LEAD_ACTIVITY_ELIGIBLE_OWNER,
    sql: SQL_LEAD_ACTIVITY_ELIGIBLE_OWNER,
    bind_count: 2,
};

/// Native successor of the fixed CRM hotel reservation reference probe read.
pub const CRM_RD_HOTEL_RESERVATION_EXISTS: &str = "crm_rd_hotel_reservation_exists";
const SQL_HOTEL_RESERVATION_EXISTS: &str = r#"SELECT 1 FROM (SELECT reservation.id,property.company_id,property.branch_id,property.id property_id,reservation.data_json::jsonb->>'guestId' guest_id FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id WHERE reservation.kind='reservation') reservation WHERE id=? AND company_id=? AND branch_id=?"#;
const READ_HOTEL_RESERVATION_EXISTS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_HOTEL_RESERVATION_EXISTS,
    sql: SQL_HOTEL_RESERVATION_EXISTS,
    bind_count: 3,
};

/// Native successor of the fixed CRM Sales order reference probe read.
pub const CRM_RD_OPPORTUNITY_SALES_SOURCE: &str = "crm_rd_opportunity_sales_source";
const SQL_OPPORTUNITY_SALES_SOURCE: &str = r#"SELECT id FROM (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) actual WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?) AND kind=? AND (?::text IS NULL OR department_id=?)"#;
const READ_OPPORTUNITY_SALES_SOURCE: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_OPPORTUNITY_SALES_SOURCE,
    sql: SQL_OPPORTUNITY_SALES_SOURCE,
    bind_count: 7,
};

/// Native successor of the fixed CRM hotel reservation reference probe read.
pub const CRM_RD_OPPORTUNITY_RESERVATION_SOURCE: &str = "crm_rd_opportunity_reservation_source";
const SQL_OPPORTUNITY_RESERVATION_SOURCE: &str = r#"SELECT id FROM (SELECT reservation.id,property.company_id,property.branch_id,property.id property_id,reservation.data_json::jsonb->>'guestId' guest_id FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id WHERE reservation.kind='reservation') actual WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?) "#;
const READ_OPPORTUNITY_RESERVATION_SOURCE: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_OPPORTUNITY_RESERVATION_SOURCE,
    sql: SQL_OPPORTUNITY_RESERVATION_SOURCE,
    bind_count: 4,
};

/// Native successor of the fixed CRM workspace record source read.
pub const CRM_RD_WORKSPACE_RECORD_SOURCE: &str = "crm_rd_workspace_record_source";
const SQL_WORKSPACE_RECORD_SOURCE: &str = r#"SELECT kind,target_id FROM (SELECT lead.id,'lead' kind,lead.id target_id,lead.company_id,lead.branch_id,lead.department_id,NULL::text created_by,NULL::text account_id,NULL::text contact_id FROM (SELECT lead.* FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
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
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE opportunity.id=lead.id AND opportunity.company_id=lead.company_id)) lead
 UNION ALL SELECT activity.id,'activity',activity.id,activity.company_id,activity.branch_id,activity.department_id,NULL,NULL,NULL FROM (SELECT activity.id,activity.company_id,lead.branch_id,lead.department_id,jsonb_build_object('activity',jsonb_build_array(activity.id,activity.company_id,activity.lead_id,activity.created_by),'lead',lead.witness) witness FROM crm_lead_activities activity JOIN (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead ON lead.id=activity.lead_id AND lead.company_id=activity.company_id) activity JOIN (SELECT lead.* FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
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
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE opportunity.id=lead.id AND opportunity.company_id=lead.company_id)) lead ON lead.id=(SELECT lead_id FROM crm_lead_activities WHERE id=activity.id) AND lead.company_id=activity.company_id
 UNION ALL SELECT opportunity.id,'lead',lead.id,lead.company_id,lead.branch_id,lead.department_id,NULL,NULL,NULL FROM crm_opportunities opportunity JOIN (SELECT lead.* FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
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
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE opportunity.id=lead.id AND opportunity.company_id=lead.company_id)) lead ON lead.id=opportunity.lead_id
 UNION ALL SELECT account.id,'account',account.id,account.company_id,NULL,NULL,account.created_by,account.id,NULL FROM (SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,jsonb_build_array(account.id,account.company_id,account.kind,account.created_by) witness FROM crm_accounts account LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=account.company_id AND customer.kind='customer' WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) account
 UNION ALL SELECT contact.id,'contact',contact.id,contact.company_id,NULL,NULL,contact.created_by,NULL,contact.id FROM (SELECT contact.id,contact.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by) witness FROM crm_contacts contact JOIN (SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,jsonb_build_array(account.id,account.company_id,account.kind,account.created_by) witness FROM crm_accounts account LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=account.company_id AND customer.kind='customer' WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) account ON account.id=contact.account_id AND account.company_id=contact.company_id) contact
 UNION ALL SELECT link.id,'guest-link',link.id,link.company_id,link.branch_id,NULL,link.created_by,NULL,native.contact_id FROM (SELECT link.id,link.company_id,guest.branch_id,NULL::text department_id,account.created_by,
 jsonb_build_object('link',jsonb_build_array(link.id,link.company_id,link.contact_id,link.guest_id,link.property_id),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'guest',to_jsonb(guest)) witness FROM crm_guest_links link
 JOIN crm_contacts contact ON contact.id=link.contact_id AND contact.company_id=link.company_id
 JOIN crm_accounts account ON account.id=contact.account_id AND account.company_id=link.company_id
 JOIN (SELECT guest.id,property.company_id,property.branch_id,property.id property_id FROM pms_records guest JOIN pms_properties property ON property.id=guest.property_id WHERE guest.kind='guest') guest ON guest.id=link.guest_id AND guest.property_id=link.property_id AND guest.company_id=link.company_id) link JOIN crm_guest_links native ON native.id=link.id) actual WHERE id=? AND company_id=?"#;
const READ_WORKSPACE_RECORD_SOURCE: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_WORKSPACE_RECORD_SOURCE,
    sql: SQL_WORKSPACE_RECORD_SOURCE,
    bind_count: 2,
};

/// Native successor of the fixed CRM lead branch option read.
pub const CRM_RD_LEAD_BRANCH_OPTIONS: &str = "crm_rd_lead_branch_options";
const SQL_LEAD_BRANCH_OPTIONS: &str = r#"SELECT id,display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=? AND kind IN ('branch','headquarters') AND status='active' AND (?::text IS NULL OR id=?) ORDER BY display_name"#;
const READ_LEAD_BRANCH_OPTIONS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_LEAD_BRANCH_OPTIONS,
    sql: SQL_LEAD_BRANCH_OPTIONS,
    bind_count: 3,
};

/// Native successor of the fixed CRM analytics branch option read.
pub const CRM_RD_ANALYTICS_BRANCH_OPTIONS: &str = "crm_rd_analytics_branch_options";
const SQL_ANALYTICS_BRANCH_OPTIONS: &str = r#"SELECT id,display_name name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=? AND kind IN ('branch','headquarters') AND (?::text IS NULL OR id=?) ORDER BY display_name"#;
const READ_ANALYTICS_BRANCH_OPTIONS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ANALYTICS_BRANCH_OPTIONS,
    sql: SQL_ANALYTICS_BRANCH_OPTIONS,
    bind_count: 3,
};

/// Native successor of the fixed CRM lead opportunity evidence read.
pub const CRM_RD_LEAD_OPPORTUNITY_EVIDENCE: &str = "crm_rd_lead_opportunity_evidence";
const SQL_LEAD_OPPORTUNITY_EVIDENCE: &str = r#"SELECT v.id,v.lead_id,l.title,l.status lead_status,l.version lead_version,v.stage,v.expected_minor,v.currency,v.close_date,v.version opportunity_version
 FROM crm_opportunities v JOIN crm_leads l ON l.id=v.lead_id WHERE l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?) AND v.id=? LIMIT 1"#;
const READ_LEAD_OPPORTUNITY_EVIDENCE: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_LEAD_OPPORTUNITY_EVIDENCE,
    sql: SQL_LEAD_OPPORTUNITY_EVIDENCE,
    bind_count: 6,
};

/// Allow-listed fixed reads owned by the CRM identity, record, attachment,
/// purchase and analytics workspaces. Callers supply only the positional values.
pub const READS: &[NativeReadStatement] = &[
    READ_ATTACHMENT_ACCOUNT_IMAGE,
    READ_ATTACHMENT_OPPORTUNITY_IMAGE,
    READ_ATTACHMENT_ACCOUNT_SOURCE,
    READ_ATTACHMENT_OPPORTUNITY_SOURCE,
    READ_ANALYTICS_PROPERTY_OPTIONS,
    READ_ANALYTICS_PROPERTY_OPTIONS_SCOPED,
    READ_NATIVE_IDENTITY_EXISTS,
    READ_ATTACHMENT_ACCOUNT_POLICY,
    READ_ATTACHMENT_OPPORTUNITY_POLICY,
    READ_COMMAND_RECEIPT_EXISTS,
    READ_OPPORTUNITY_LEAD_EXISTS,
    READ_PURCHASE_SOURCE_LEAD,
    READ_PURCHASE_SOURCE_ACTIVITY,
    READ_PURCHASE_SOURCE_ACCOUNT,
    READ_PURCHASE_SOURCE_CONTACT,
    READ_PURCHASE_SOURCE_GUEST_LINK,
    READ_LEAD_ELIGIBLE_OWNER,
    READ_LEAD_ACTIVITY_ELIGIBLE_OWNER,
    READ_HOTEL_RESERVATION_EXISTS,
    READ_OPPORTUNITY_SALES_SOURCE,
    READ_OPPORTUNITY_RESERVATION_SOURCE,
    READ_WORKSPACE_RECORD_SOURCE,
    READ_LEAD_BRANCH_OPTIONS,
    READ_ANALYTICS_BRANCH_OPTIONS,
    READ_LEAD_OPPORTUNITY_EVIDENCE,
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
                read.sql.to_ascii_uppercase().contains("SELECT"),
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

    #[test]
    fn small_fixed_literals_are_byte_identical() {
        assert_eq!(
            READ_NATIVE_IDENTITY_EXISTS.sql,
            "SELECT 1 FROM (SELECT id FROM crm_leads UNION ALL SELECT id FROM crm_lead_activities UNION ALL SELECT id FROM crm_opportunities UNION ALL SELECT id FROM crm_accounts UNION ALL SELECT id FROM crm_contacts UNION ALL SELECT id FROM crm_guest_links) actual WHERE id=?"
        );
        assert_eq!(READ_ANALYTICS_PROPERTY_OPTIONS.bind_count, 3);
        assert_eq!(READ_ANALYTICS_PROPERTY_OPTIONS_SCOPED.bind_count, 7);
        assert!(
            READ_ANALYTICS_PROPERTY_OPTIONS_SCOPED
                .sql
                .contains("hotel_scope")
        );
        assert!(!READ_ANALYTICS_PROPERTY_OPTIONS.sql.contains("hotel_scope"));
    }

    #[test]
    fn purchase_and_policy_literals_are_byte_identical() {
        assert_eq!(
            READ_ATTACHMENT_ACCOUNT_POLICY.sql,
            r#"SELECT account.company_id,account.version
    FROM crm_accounts account
    WHERE account.id=? AND account.company_id=?
      AND (?::text IS NULL OR account.created_by=? OR EXISTS(SELECT 1 FROM crm_leads lead WHERE lead.account_id=account.id AND lead.company_id=account.company_id AND lead.branch_id=? AND (?::text IS NULL OR lead.department_id=?)))"#
        );
        assert_eq!(
            READ_COMMAND_RECEIPT_EXISTS.sql,
            r#"SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"#
        );
        assert_eq!(
            READ_OPPORTUNITY_LEAD_EXISTS.sql,
            r#"SELECT 1 FROM crm_opportunities WHERE lead_id=?"#
        );
        assert_eq!(
            READ_HOTEL_RESERVATION_EXISTS.sql,
            r#"SELECT 1 FROM (SELECT reservation.id,property.company_id,property.branch_id,property.id property_id,reservation.data_json::jsonb->>'guestId' guest_id FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id WHERE reservation.kind='reservation') reservation WHERE id=? AND company_id=? AND branch_id=?"#
        );
        assert_eq!(
            READ_OPPORTUNITY_RESERVATION_SOURCE.sql,
            r#"SELECT id FROM (SELECT reservation.id,property.company_id,property.branch_id,property.id property_id,reservation.data_json::jsonb->>'guestId' guest_id FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id WHERE reservation.kind='reservation') actual WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?) "#
        );
    }
}
