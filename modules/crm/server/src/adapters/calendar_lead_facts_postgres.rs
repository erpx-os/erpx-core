//! PostgreSQL read adapter for the native CRM calendar lead-facts slice.
//!
//! This is the only layer in the migrated path that holds or executes SQL.
//! It executes the exact retired owner statements (`?` markers became
//! positional `$n`) on the caller's retained serializable Holding unit
//! and maps every row to the stable owner type. It never opens a
//! transaction or writes a row. The statements are mechanical positional
//! copies of the registered `crm_rd_calendar_lead_facts`,
//! `crm_rd_calendar_lead_facts_scoped` and
//! `crm_rd_calendar_lead_facts_denied` plans in
//! `native_read_records_sql.rs`; the purchase tier arrives as data from
//! the application port and only selects the statement and its binds.
use crate::application::calendar_lead_facts::{
    CalendarLeadFactsFuture, CalendarLeadFactsRepository,
};
use crate::domain::calendar_lead_facts::{
    CalendarLeadFacts, CalendarLeadFactsActor, CalendarLeadFactsRow, CalendarLeadFactsTier,
    validate_calendar_lead_facts,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::postgres::PgRow;
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Exact retired `crm_rd_calendar_lead_facts` literal with positional binds.
pub const LEAD_FACTS_SQL: &str = r#"SELECT l.id,l.title,COALESCE(v.close_date,l.due_date) due_date,COALESCE(v.stage,l.status) status,l.version,l.branch_id,l.department_id,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=l.company_id AND user_id=l.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM crm_leads l LEFT JOIN crm_opportunities v ON v.lead_id=l.id WHERE l.company_id=$1 AND ($2::text IS NULL OR l.branch_id=$3) AND ($4::text IS NULL OR l.department_id=$5) AND coalesce(l.department_id,l.branch_id,l.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND l.status<>'disqualified' AND (v.stage IS NULL OR v.stage NOT IN ('won','lost')) AND COALESCE(v.close_date,l.due_date)>=$7 AND COALESCE(v.close_date,l.due_date)<$8 AND ($9='team' OR l.owner_id=$10 OR l.created_by=$11) AND ($12::text IS NULL OR l.owner_id IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$13 AND company_id=l.company_id)) AND ($14='' OR l.title ILIKE '%'||$15||'%') AND TRUE ORDER BY due_date,l.id LIMIT $16"#;

/// Exact retired `crm_rd_calendar_lead_facts_scoped` literal with
/// positional binds.
pub const LEAD_FACTS_SCOPED_SQL: &str = r#"SELECT l.id,l.title,COALESCE(v.close_date,l.due_date) due_date,COALESCE(v.stage,l.status) status,l.version,l.branch_id,l.department_id,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=l.company_id AND user_id=l.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM crm_leads l LEFT JOIN crm_opportunities v ON v.lead_id=l.id WHERE l.company_id=$1 AND ($2::text IS NULL OR l.branch_id=$3) AND ($4::text IS NULL OR l.department_id=$5) AND coalesce(l.department_id,l.branch_id,l.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND l.status<>'disqualified' AND (v.stage IS NULL OR v.stage NOT IN ('won','lost')) AND COALESCE(v.close_date,l.due_date)>=$7 AND COALESCE(v.close_date,l.due_date)<$8 AND ($9='team' OR l.owner_id=$10 OR l.created_by=$11) AND ($12::text IS NULL OR l.owner_id IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$13 AND company_id=l.company_id)) AND ($14='' OR l.title ILIKE '%'||$15||'%') AND EXISTS(WITH crm_projection_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT lead.* FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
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
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE opportunity.id=lead.id AND opportunity.company_id=lead.company_id)) crm_projection CROSS JOIN crm_projection_clock WHERE crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$16 AND g.user_id=$17 AND g.role=$18 AND g.company_id=crm_projection.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_projection.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_projection.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_projection.company_id AND starts_at<=crm_projection_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=crm_projection.company_id AND retained_at<=crm_projection_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) ORDER BY due_date,l.id LIMIT $19"#;

/// Exact retired `crm_rd_calendar_lead_facts_denied` literal with
/// positional binds.
pub const LEAD_FACTS_DENIED_SQL: &str = r#"SELECT l.id,l.title,COALESCE(v.close_date,l.due_date) due_date,COALESCE(v.stage,l.status) status,l.version,l.branch_id,l.department_id,(SELECT legal_name FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE company_id=l.company_id AND user_id=l.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM crm_leads l LEFT JOIN crm_opportunities v ON v.lead_id=l.id WHERE l.company_id=$1 AND ($2::text IS NULL OR l.branch_id=$3) AND ($4::text IS NULL OR l.department_id=$5) AND coalesce(l.department_id,l.branch_id,l.company_id) IN (SELECT jsonb_array_elements_text($6::jsonb)) AND l.status<>'disqualified' AND (v.stage IS NULL OR v.stage NOT IN ('won','lost')) AND COALESCE(v.close_date,l.due_date)>=$7 AND COALESCE(v.close_date,l.due_date)<$8 AND ($9='team' OR l.owner_id=$10 OR l.created_by=$11) AND ($12::text IS NULL OR l.owner_id IN(SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=$13 AND company_id=l.company_id)) AND ($14='' OR l.title ILIKE '%'||$15||'%') AND EXISTS(WITH crm_projection_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT lead.* FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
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
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE opportunity.id=lead.id AND opportunity.company_id=lead.company_id)) crm_projection CROSS JOIN crm_projection_clock WHERE crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND FALSE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$16 AND g.user_id=$17 AND g.role=$18 AND g.company_id=crm_projection.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_projection.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_projection.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_projection.company_id AND starts_at<=crm_projection_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=crm_projection.company_id AND retained_at<=crm_projection_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))) ORDER BY due_date,l.id LIMIT $19"#;

async fn read_unit(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("CRM_CALENDAR_LEAD_FACTS_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("CRM_CALENDAR_LEAD_FACTS_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn lead_fact_row(row: &PgRow) -> Result<CalendarLeadFactsRow, Error> {
    Ok(CalendarLeadFactsRow {
        id: row.try_get("id")?,
        title: row.try_get("title")?,
        due_date: row.try_get("due_date")?,
        status: row.try_get("status")?,
        version: row.try_get::<i64, _>("version")?,
        branch_id: row.try_get("branch_id")?,
        department_id: row.try_get("department_id")?,
        owner_name: row.try_get("owner_name")?,
    })
}

/// CRM-owned calendar lead rows on the caller's serializable unit.
pub struct PgCalendarLeadFacts<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgCalendarLeadFacts<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    /// Execute the tier's real owner statement and map every row to the
    /// domain. Bind order is the retired adapter order: the fifteen
    /// query facts (branch, department, user, person and search each
    /// bound twice), then the three purchase binds in enforced tiers,
    /// then the limit.
    pub async fn read(
        &mut self,
        actor: &CalendarLeadFactsActor,
        facts: &CalendarLeadFacts,
        tier: CalendarLeadFactsTier,
    ) -> Result<Vec<CalendarLeadFactsRow>, Error> {
        read_unit(&mut *self.connection).await?;
        if let Err(error) = validate_calendar_lead_facts(facts) {
            return Err(error.into());
        }
        let prefix = sqlx::query(match tier {
            CalendarLeadFactsTier::Unenforced => LEAD_FACTS_SQL,
            CalendarLeadFactsTier::Scoped => LEAD_FACTS_SCOPED_SQL,
            CalendarLeadFactsTier::Denied => LEAD_FACTS_DENIED_SQL,
        })
        .bind(&facts.company_id)
        .bind(facts.branch_id.as_deref())
        .bind(facts.branch_id.as_deref())
        .bind(facts.department_id.as_deref())
        .bind(facts.department_id.as_deref())
        .bind(&facts.scope_ids)
        .bind(&facts.from)
        .bind(&facts.to)
        .bind(facts.mode.as_str())
        .bind(&facts.user_id)
        .bind(&facts.user_id)
        .bind(facts.person_id.as_deref())
        .bind(facts.person_id.as_deref())
        .bind(&facts.search)
        .bind(&facts.search);
        let rows = match tier {
            CalendarLeadFactsTier::Unenforced => {
                prefix
                    .bind(facts.limit)
                    .fetch_all(&mut *self.connection)
                    .await?
            }
            CalendarLeadFactsTier::Scoped | CalendarLeadFactsTier::Denied => {
                prefix
                    .bind(&actor.assignment_id)
                    .bind(&actor.user_id)
                    .bind(&actor.role)
                    .bind(facts.limit)
                    .fetch_all(&mut *self.connection)
                    .await?
            }
        };
        rows.iter().map(lead_fact_row).collect()
    }
}

impl CalendarLeadFactsRepository for PgCalendarLeadFacts<'_> {
    type Error = Error;

    fn lead_facts<'a>(
        &'a mut self,
        actor: &'a CalendarLeadFactsActor,
        facts: &'a CalendarLeadFacts,
        tier: CalendarLeadFactsTier,
    ) -> CalendarLeadFactsFuture<'a, Vec<CalendarLeadFactsRow>, Self::Error> {
        Box::pin(PgCalendarLeadFacts::read(self, actor, facts, tier))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lead_fact_statements_are_the_exact_retired_owner_reads() {
        assert!(LEAD_FACTS_SQL.starts_with("SELECT l.id,l.title"));
        assert!(LEAD_FACTS_SQL.contains("FROM crm_leads l LEFT JOIN crm_opportunities v"));
        assert!(LEAD_FACTS_SQL.contains("owner_name FROM crm_leads"));
        assert!(LEAD_FACTS_SQL.ends_with("AND TRUE ORDER BY due_date,l.id LIMIT $16"));
        assert_eq!(LEAD_FACTS_SQL.matches('$').count(), 16);
        assert_eq!(LEAD_FACTS_SCOPED_SQL.matches('$').count(), 19);
        assert_eq!(LEAD_FACTS_DENIED_SQL.matches('$').count(), 19);
        assert!(LEAD_FACTS_SCOPED_SQL.ends_with("ORDER BY due_date,l.id LIMIT $19"));
        assert!(LEAD_FACTS_DENIED_SQL.ends_with("ORDER BY due_date,l.id LIMIT $19"));
        assert!(LEAD_FACTS_SCOPED_SQL.contains(
            "crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND TRUE AND EXISTS"
        ));
        assert!(LEAD_FACTS_DENIED_SQL.contains(
            "crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND FALSE AND EXISTS"
        ));
        assert_eq!(
            LEAD_FACTS_SCOPED_SQL.replacen("AND TRUE AND EXISTS", "AND FALSE AND EXISTS", 1),
            LEAD_FACTS_DENIED_SQL
        );
        for sql in [LEAD_FACTS_SQL, LEAD_FACTS_SCOPED_SQL, LEAD_FACTS_DENIED_SQL] {
            let upper = sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT "));
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "FOR UPDATE", "LOCK TABLE"] {
                assert!(!upper.contains(forbidden), "forbidden {forbidden}");
            }
            assert!(!sql.contains('?'), "unpositional bind marker remains");
        }
    }
}
