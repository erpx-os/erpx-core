//! PostgreSQL read adapter for the native CRM sales-projection slice.
//!
//! This is the only layer in the migrated path that holds or executes
//! SQL. It executes the exact retired owner statements (`?` markers
//! became positional `$n`) on the caller's retained serializable
//! Holding unit and maps every row to the stable owner type. It never
//! opens a transaction or writes a row. The statements are mechanical
//! positional copies of the registered
//! `crm_rd_analytics_sales_opportunity_counts` (+scoped/denied) plans
//! in `native_read_analytics_sql.rs` and
//! `crm_rd_sales_open_opportunities` (+scoped/denied) plans in
//! `native_read_records_sql.rs`; the purchase tier arrives as data
//! from the application port and only selects the statement and its
//! binds.
use crate::application::sales_projection::{SalesProjectionFuture, SalesProjectionRepository};
use crate::domain::sales_projection::{
    SalesOpenOpportunities, SalesOpenOpportunityRow, SalesOpportunityCountRow,
    SalesOpportunityCounts, SalesProjectionActor, SalesProjectionTier,
    validate_sales_open_opportunities, validate_sales_opportunity_counts,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::postgres::PgRow;
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Exact retired `crm_rd_analytics_sales_opportunity_counts` literal with positional binds.
pub const COUNTS_SQL: &str = r#"SELECT v.customer_id,COUNT(*) count FROM crm_opportunities v JOIN crm_leads l ON l.id=v.lead_id WHERE l.company_id=$1 AND ($2::text IS NULL OR l.branch_id=$3) AND ($4::text IS NULL OR l.department_id=$5) AND TRUE AND v.customer_id = ANY(string_to_array($6::text,',')) AND l.status='qualified' AND v.stage NOT IN ('won','lost') GROUP BY v.customer_id"#;

/// Exact retired `crm_rd_analytics_sales_opportunity_counts_scoped` literal with positional binds.
pub const COUNTS_SCOPED_SQL: &str = r#"SELECT v.customer_id,COUNT(*) count FROM crm_opportunities v JOIN crm_leads l ON l.id=v.lead_id WHERE l.company_id=$1 AND ($2::text IS NULL OR l.branch_id=$3) AND ($4::text IS NULL OR l.department_id=$5) AND EXISTS(WITH crm_projection_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT lead.* FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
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
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE opportunity.id=lead.id AND opportunity.company_id=lead.company_id)) crm_projection CROSS JOIN crm_projection_clock WHERE crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$6 AND g.user_id=$7 AND g.role=$8 AND g.company_id=crm_projection.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_projection.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_projection.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_projection.company_id AND starts_at<=crm_projection_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=crm_projection.company_id AND retained_at<=crm_projection_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) AND v.customer_id = ANY(string_to_array($9::text,',')) AND l.status='qualified' AND v.stage NOT IN ('won','lost') GROUP BY v.customer_id"#;

/// Exact retired `crm_rd_analytics_sales_opportunity_counts_denied` literal with positional binds.
pub const COUNTS_DENIED_SQL: &str = r#"SELECT v.customer_id,COUNT(*) count FROM crm_opportunities v JOIN crm_leads l ON l.id=v.lead_id WHERE l.company_id=$1 AND ($2::text IS NULL OR l.branch_id=$3) AND ($4::text IS NULL OR l.department_id=$5) AND EXISTS(WITH crm_projection_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT lead.* FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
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
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE opportunity.id=lead.id AND opportunity.company_id=lead.company_id)) crm_projection CROSS JOIN crm_projection_clock WHERE crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND FALSE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$6 AND g.user_id=$7 AND g.role=$8 AND g.company_id=crm_projection.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_projection.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_projection.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_projection.company_id AND starts_at<=crm_projection_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=crm_projection.company_id AND retained_at<=crm_projection_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) AND v.customer_id = ANY(string_to_array($9::text,',')) AND l.status='qualified' AND v.stage NOT IN ('won','lost') GROUP BY v.customer_id"#;

/// Exact retired `crm_rd_sales_open_opportunities` literal with positional binds.
pub const OPEN_SQL: &str = r#"SELECT l.id,l.title,l.due_date,v.stage,v.close_date,v.expected_minor,v.currency FROM crm_leads l JOIN crm_opportunities v ON v.lead_id=l.id WHERE l.company_id=$1 AND ($2::text IS NULL OR l.branch_id=$3) AND ($4::text IS NULL OR l.department_id=$5) AND TRUE AND v.customer_id=$6 AND l.status='qualified' AND v.stage NOT IN ('won','lost') ORDER BY v.close_date,l.id LIMIT 30"#;

/// Exact retired `crm_rd_sales_open_opportunities_scoped` literal with positional binds.
pub const OPEN_SCOPED_SQL: &str = r#"SELECT l.id,l.title,l.due_date,v.stage,v.close_date,v.expected_minor,v.currency FROM crm_leads l JOIN crm_opportunities v ON v.lead_id=l.id WHERE l.company_id=$1 AND ($2::text IS NULL OR l.branch_id=$3) AND ($4::text IS NULL OR l.department_id=$5) AND EXISTS(WITH crm_projection_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT lead.* FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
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
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE opportunity.id=lead.id AND opportunity.company_id=lead.company_id)) crm_projection CROSS JOIN crm_projection_clock WHERE crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$6 AND g.user_id=$7 AND g.role=$8 AND g.company_id=crm_projection.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_projection.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_projection.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_projection.company_id AND starts_at<=crm_projection_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=crm_projection.company_id AND retained_at<=crm_projection_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) AND v.customer_id=$9 AND l.status='qualified' AND v.stage NOT IN ('won','lost') ORDER BY v.close_date,l.id LIMIT 30"#;

/// Exact retired `crm_rd_sales_open_opportunities_denied` literal with positional binds.
pub const OPEN_DENIED_SQL: &str = r#"SELECT l.id,l.title,l.due_date,v.stage,v.close_date,v.expected_minor,v.currency FROM crm_leads l JOIN crm_opportunities v ON v.lead_id=l.id WHERE l.company_id=$1 AND ($2::text IS NULL OR l.branch_id=$3) AND ($4::text IS NULL OR l.department_id=$5) AND EXISTS(WITH crm_projection_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT lead.* FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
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
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE opportunity.id=lead.id AND opportunity.company_id=lead.company_id)) crm_projection CROSS JOIN crm_projection_clock WHERE crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND FALSE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$6 AND g.user_id=$7 AND g.role=$8 AND g.company_id=crm_projection.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_projection.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_projection.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_projection.company_id AND starts_at<=crm_projection_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=crm_projection.company_id AND retained_at<=crm_projection_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) AND v.customer_id=$9 AND l.status='qualified' AND v.stage NOT IN ('won','lost') ORDER BY v.close_date,l.id LIMIT 30"#;

async fn read_unit(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("CRM_SALES_PROJECTION_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("CRM_SALES_PROJECTION_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn count_row(row: &PgRow) -> Result<SalesOpportunityCountRow, Error> {
    Ok(SalesOpportunityCountRow {
        customer_id: row.try_get("customer_id")?,
        count: row.try_get::<i64, _>("count")?,
    })
}

fn open_row(row: &PgRow) -> Result<SalesOpenOpportunityRow, Error> {
    Ok(SalesOpenOpportunityRow {
        id: row.try_get("id")?,
        title: row.try_get("title")?,
        due_date: row.try_get("due_date")?,
        stage: row.try_get("stage")?,
        close_date: row.try_get("close_date")?,
        expected_minor: row.try_get::<i64, _>("expected_minor")?,
        currency: row.try_get("currency")?,
    })
}

/// CRM-owned sales-projection rows on the caller's serializable unit.
pub struct PgSalesProjection<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgSalesProjection<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    /// Execute the tier's real counts statement and map every row to
    /// the domain. Bind order is the retired adapter order: the five
    /// scope facts (branch and department each bound twice), then the
    /// three purchase binds in enforced tiers, then the comma-joined
    /// customer ids.
    pub async fn counts(
        &mut self,
        actor: &SalesProjectionActor,
        facts: &SalesOpportunityCounts,
        tier: SalesProjectionTier,
    ) -> Result<Vec<SalesOpportunityCountRow>, Error> {
        read_unit(&mut *self.connection).await?;
        if let Err(error) = validate_sales_opportunity_counts(facts) {
            return Err(error.into());
        }
        let prefix = sqlx::query(match tier {
            SalesProjectionTier::Unenforced => COUNTS_SQL,
            SalesProjectionTier::Scoped => COUNTS_SCOPED_SQL,
            SalesProjectionTier::Denied => COUNTS_DENIED_SQL,
        })
        .bind(&facts.company_id)
        .bind(facts.branch_id.as_deref())
        .bind(facts.branch_id.as_deref())
        .bind(facts.department_id.as_deref())
        .bind(facts.department_id.as_deref());
        let rows = match tier {
            SalesProjectionTier::Unenforced => {
                prefix
                    .bind(&facts.customer_ids)
                    .fetch_all(&mut *self.connection)
                    .await?
            }
            SalesProjectionTier::Scoped | SalesProjectionTier::Denied => {
                prefix
                    .bind(&actor.assignment_id)
                    .bind(&actor.user_id)
                    .bind(&actor.role)
                    .bind(&facts.customer_ids)
                    .fetch_all(&mut *self.connection)
                    .await?
            }
        };
        rows.iter().map(count_row).collect()
    }

    /// Execute the tier's real open-opportunities statement and map
    /// every row to the domain, in the retired adapter bind order.
    pub async fn open(
        &mut self,
        actor: &SalesProjectionActor,
        facts: &SalesOpenOpportunities,
        tier: SalesProjectionTier,
    ) -> Result<Vec<SalesOpenOpportunityRow>, Error> {
        read_unit(&mut *self.connection).await?;
        if let Err(error) = validate_sales_open_opportunities(facts) {
            return Err(error.into());
        }
        let prefix = sqlx::query(match tier {
            SalesProjectionTier::Unenforced => OPEN_SQL,
            SalesProjectionTier::Scoped => OPEN_SCOPED_SQL,
            SalesProjectionTier::Denied => OPEN_DENIED_SQL,
        })
        .bind(&facts.company_id)
        .bind(facts.branch_id.as_deref())
        .bind(facts.branch_id.as_deref())
        .bind(facts.department_id.as_deref())
        .bind(facts.department_id.as_deref());
        let rows = match tier {
            SalesProjectionTier::Unenforced => {
                prefix
                    .bind(&facts.customer_id)
                    .fetch_all(&mut *self.connection)
                    .await?
            }
            SalesProjectionTier::Scoped | SalesProjectionTier::Denied => {
                prefix
                    .bind(&actor.assignment_id)
                    .bind(&actor.user_id)
                    .bind(&actor.role)
                    .bind(&facts.customer_id)
                    .fetch_all(&mut *self.connection)
                    .await?
            }
        };
        rows.iter().map(open_row).collect()
    }
}

impl SalesProjectionRepository for PgSalesProjection<'_> {
    type Error = Error;

    fn opportunity_counts<'a>(
        &'a mut self,
        actor: &'a SalesProjectionActor,
        facts: &'a SalesOpportunityCounts,
        tier: SalesProjectionTier,
    ) -> SalesProjectionFuture<'a, Vec<SalesOpportunityCountRow>, Self::Error> {
        Box::pin(PgSalesProjection::counts(self, actor, facts, tier))
    }

    fn open_opportunities<'a>(
        &'a mut self,
        actor: &'a SalesProjectionActor,
        facts: &'a SalesOpenOpportunities,
        tier: SalesProjectionTier,
    ) -> SalesProjectionFuture<'a, Vec<SalesOpenOpportunityRow>, Self::Error> {
        Box::pin(PgSalesProjection::open(self, actor, facts, tier))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sales_projection_statements_are_the_exact_retired_owner_reads() {
        assert!(
            COUNTS_SQL.starts_with("SELECT v.customer_id,COUNT(*) count FROM crm_opportunities v")
        );
        assert!(COUNTS_SQL.ends_with("GROUP BY v.customer_id"));
        assert_eq!(COUNTS_SQL.matches('$').count(), 6);
        assert_eq!(COUNTS_SCOPED_SQL.matches('$').count(), 9);
        assert_eq!(COUNTS_DENIED_SQL.matches('$').count(), 9);
        assert!(OPEN_SQL.starts_with("SELECT l.id,l.title,l.due_date,v.stage"));
        assert!(OPEN_SQL.ends_with("ORDER BY v.close_date,l.id LIMIT 30"));
        assert_eq!(OPEN_SQL.matches('$').count(), 6);
        assert_eq!(OPEN_SCOPED_SQL.matches('$').count(), 9);
        assert_eq!(OPEN_DENIED_SQL.matches('$').count(), 9);
        assert_eq!(
            COUNTS_SCOPED_SQL.replacen("AND TRUE AND EXISTS", "AND FALSE AND EXISTS", 1),
            COUNTS_DENIED_SQL
        );
        assert_eq!(
            OPEN_SCOPED_SQL.replacen("AND TRUE AND EXISTS", "AND FALSE AND EXISTS", 1),
            OPEN_DENIED_SQL
        );
        for sql in [
            COUNTS_SQL,
            COUNTS_SCOPED_SQL,
            COUNTS_DENIED_SQL,
            OPEN_SQL,
            OPEN_SCOPED_SQL,
            OPEN_DENIED_SQL,
        ] {
            let upper = sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT "));
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "FOR UPDATE", "LOCK TABLE"] {
                assert!(!upper.contains(forbidden), "forbidden {forbidden}");
            }
            assert!(!sql.contains('?'), "unpositional bind marker remains");
        }
    }

    #[test]
    fn tier_statements_bind_purchase_facts_before_the_customer_filter() {
        for sql in [COUNTS_SCOPED_SQL, COUNTS_DENIED_SQL] {
            let assignment = sql.find("g.id=$6").expect("assignment bind");
            let customers = sql.find("string_to_array($9").expect("customers bind");
            assert!(assignment < customers);
        }
        for sql in [OPEN_SCOPED_SQL, OPEN_DENIED_SQL] {
            let assignment = sql.find("g.id=$6").expect("assignment bind");
            let customer = sql.find("v.customer_id=$9").expect("customer bind");
            assert!(assignment < customer);
        }
    }
}
