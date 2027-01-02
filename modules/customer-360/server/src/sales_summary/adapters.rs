use crate::timeline::adapters::PgCustomerTimelineRead;
use crate::sales_summary::application::CustomerSalesSummaryRepository;
use crate::timeline::application::CustomerTimelineFuture;
use crate::sales_summary::domain::{
    CustomerSalesSummaryFacts, CustomerSalesSummaryView, NextFollowup,
};
use crate::timeline::domain::{
    CustomerAccount, CustomerTimelineActor, CustomerTimelineView,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const PURCHASE_ORDER: &str = "AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$6 AND g.user_id=$7 AND g.role=$8 AND g.company_id=o.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(g.role,g.company_id,'commerce.read') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=o.branch_id OR g.scope_kind='department' AND g.scope_node_id=o.department_id)) AND (NOT $5::boolean OR EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=o.company_id AND starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND state<>'inactive' UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=o.company_id AND retained_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))";

const PURCHASE_LEAD: &str = "AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$6 AND g.user_id=$7 AND g.role=$8 AND g.company_id=l.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(g.role,g.company_id,'commerce.read') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=l.branch_id OR g.scope_kind='department' AND g.scope_node_id=l.department_id)) AND (NOT $5::boolean OR EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=l.company_id AND starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND state<>'inactive' UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=l.company_id AND retained_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))";

const PURCHASE_LEAD_WITNESS: &str = "AND (NOT $5::boolean OR EXISTS(SELECT 1 FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by,jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer' WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead WHERE NOT EXISTS(SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=lead.id) OR EXISTS(SELECT 1 FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,jsonb_build_object('lead',lead.witness,'opportunity',jsonb_build_array(opportunity.id,opportunity.lead_id,opportunity.customer_id,opportunity.currency,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id),'quote',to_jsonb(quote),'sale',to_jsonb(sale),'reservation',to_jsonb(reservation)) witness FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by,jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer' WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead JOIN crm_leads native ON native.id=lead.id JOIN crm_accounts account ON account.id=native.account_id JOIN crm_opportunities opportunity ON opportunity.lead_id=lead.id JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=opportunity.customer_id AND customer.company_id=lead.company_id AND customer.kind='customer' AND account.finance_party_id=customer.id AND account.reviewed_by IS NOT NULL LEFT JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) quote ON quote.id=opportunity.quote_id AND quote.company_id=lead.company_id AND quote.branch_id=lead.branch_id AND quote.department_id IS NOT DISTINCT FROM lead.department_id AND quote.party_id=customer.id AND quote.currency=opportunity.currency AND quote.kind='quote' LEFT JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) sale ON sale.id=opportunity.sales_id AND sale.company_id=lead.company_id AND sale.branch_id=lead.branch_id AND sale.department_id IS NOT DISTINCT FROM lead.department_id AND sale.party_id=customer.id AND sale.currency=opportunity.currency AND sale.kind='sales' AND sale.source_id=quote.id LEFT JOIN (SELECT reservation.id,property.company_id,property.branch_id,property.id property_id,reservation.data_json::jsonb->>'guestId' guest_id FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id WHERE reservation.kind='reservation') reservation ON reservation.id=opportunity.reservation_id AND reservation.company_id=lead.company_id AND reservation.branch_id=lead.branch_id AND EXISTS(SELECT 1 FROM crm_guest_links guest_link WHERE guest_link.contact_id=native.contact_id AND guest_link.company_id=lead.company_id AND guest_link.guest_id=reservation.guest_id AND guest_link.property_id=reservation.property_id) WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) opportunity WHERE opportunity.id=lead.id AND opportunity.company_id=lead.company_id)) crm_projection WHERE crm_projection.id=l.id AND crm_projection.company_id=l.company_id))";

async fn serializable(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("CUSTOMER_SALES_SUMMARY_READ_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("CUSTOMER_SALES_SUMMARY_READ_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn timeline_view(
    actor: &CustomerTimelineActor,
    view: CustomerSalesSummaryView,
) -> CustomerTimelineView {
    CustomerTimelineView {
        support: view.support,
        field_service: actor.field_service_visible(),
        finance: actor.finance_visible(),
        legal: actor.legal_visible(),
    }
}

pub struct PgCustomerSalesSummaryRead<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgCustomerSalesSummaryRead<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    async fn customer(
        &mut self,
        actor: &CustomerTimelineActor,
        customer_id: &str,
        view: CustomerSalesSummaryView,
    ) -> Result<Option<CustomerAccount>, Error> {
        PgCustomerTimelineRead::new(&mut *self.connection)
            .customer(actor, customer_id, timeline_view(actor, view))
            .await
    }

    async fn facts(
        &mut self,
        actor: &CustomerTimelineActor,
        customer_id: &str,
        view: CustomerSalesSummaryView,
    ) -> Result<CustomerSalesSummaryFacts, Error> {
        let open_orders = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
            "SELECT COUNT(*) FROM commerce_orders o \
             WHERE o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$2) \
             AND ($3::text IS NULL OR o.department_id=$3) AND o.party_id=$4 \
             AND o.kind IN ('quote','sales') \
             AND o.state NOT IN ('fulfilled','converted','cancelled') {}",
            PURCHASE_ORDER
        )))
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_ref().map(|value| value.as_str()))
        .bind(actor.department_id.as_ref().map(|value| value.as_str()))
        .bind(customer_id)
        .bind(view.purchase_enforced)
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.role.as_str())
        .fetch_one(&mut *self.connection)
        .await?;
        let followup = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT c.id,c.due_date::text due_date,c.next_action,c.order_id \
             FROM customer_followups c \
             JOIN commerce_orders o ON o.id=c.order_id AND o.company_id=c.company_id \
             WHERE o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$2) \
             AND ($3::text IS NULL OR o.department_id=$3) AND o.party_id=$4 \
             AND o.kind IN ('quote','sales') AND c.status='open' {} ORDER BY c.due_date,c.id LIMIT 1",
            PURCHASE_ORDER
        )))
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_ref().map(|value| value.as_str()))
        .bind(actor.department_id.as_ref().map(|value| value.as_str()))
        .bind(customer_id)
        .bind(view.purchase_enforced)
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.role.as_str())
        .fetch_optional(&mut *self.connection)
        .await?;
        let next_followup = followup
            .map(|row| {
                Ok::<NextFollowup, Error>(NextFollowup {
                    id: row.try_get("id")?,
                    due_date: row.try_get("due_date")?,
                    action: row.try_get("next_action")?,
                    order_id: row.try_get("order_id")?,
                })
            })
            .transpose()?;
        let open_opportunities = if view.pipeline {
            Some(
                sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
                    "SELECT COUNT(*) FROM crm_opportunities v \
                     JOIN crm_leads l ON l.id=v.lead_id \
                     WHERE l.company_id=$1 AND ($2::text IS NULL OR l.branch_id=$2) \
                     AND ($3::text IS NULL OR l.department_id=$3) \
                     AND v.customer_id=$4 AND l.status='qualified' \
                     AND v.stage NOT IN ('won','lost') {} {}",
                    PURCHASE_LEAD, PURCHASE_LEAD_WITNESS
                )))
                .bind(actor.company_id.as_str())
                .bind(actor.branch_id.as_ref().map(|value| value.as_str()))
                .bind(actor.department_id.as_ref().map(|value| value.as_str()))
                .bind(customer_id)
                .bind(view.purchase_enforced)
                .bind(actor.assignment_id.as_str())
                .bind(actor.user_id.as_str())
                .bind(actor.role.as_str())
                .fetch_one(&mut *self.connection)
                .await?,
            )
        } else {
            None
        };
        let open_support = if view.support {
            Some(
                sqlx::query_scalar::<_, i64>(
                    "SELECT COUNT(*) FROM support_tickets t \
                     JOIN commerce_orders o ON o.id=t.order_id AND o.company_id=t.company_id \
                     AND o.party_id=t.customer_id \
                     WHERE t.company_id=$1 AND ($2::text IS NULL OR t.branch_id=$2) \
                     AND ($3::text IS NULL OR t.department_id=$3) \
                     AND o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$2) \
                     AND ($3::text IS NULL OR o.department_id=$3) \
                     AND t.customer_id=$4 \
                     AND t.status NOT IN ('closed','cancelled') \
                     AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$5 AND g.user_id=$6 AND g.role=$7 \
                       AND g.company_id=t.company_id \
                       AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
                       AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
                       AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id \
                         OR g.scope_kind='department' AND g.scope_node_id=t.department_id) \
                       AND (iam_role_allows(g.role,g.company_id,'support.read') \
                         OR t.source_kind<>'sales_order' AND t.created_by=g.user_id \
                         AND iam_role_allows(g.role,g.company_id,'records.read')))",
                )
                .bind(actor.company_id.as_str())
                .bind(actor.branch_id.as_ref().map(|value| value.as_str()))
                .bind(actor.department_id.as_ref().map(|value| value.as_str()))
                .bind(customer_id)
                .bind(actor.assignment_id.as_str())
                .bind(actor.user_id.as_str())
                .bind(actor.role.as_str())
                .fetch_one(&mut *self.connection)
                .await?,
            )
        } else {
            None
        };
        Ok(CustomerSalesSummaryFacts {
            open_orders,
            next_followup,
            open_opportunities,
            open_support,
        })
    }
}

impl<'a> CustomerSalesSummaryRepository for PgCustomerSalesSummaryRead<'a> {
    type Error = Error;

    fn summary_facts<'b>(
        &'b mut self,
        actor: &'b CustomerTimelineActor,
        customer_id: &'b str,
        view: CustomerSalesSummaryView,
    ) -> CustomerTimelineFuture<'b, Option<(CustomerAccount, CustomerSalesSummaryFacts)>, Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let Some(customer) = self.customer(actor, customer_id, view).await? else {
                return Ok(None);
            };
            Ok(Some((customer, self.facts(actor, customer_id, view).await?)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(constant: &str, company: &str) {
        let bypass = constant.find("NOT $5").expect("purchase gate");
        assert_eq!(constant.matches("NOT $5").count(), 1);
        assert!(constant.contains("AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$6 AND g.user_id=$7 AND g.role=$8"));
        assert!(constant.contains(company));
        assert!(constant.find("iam_assignment_active").expect("assignment") < bypass);
        assert!(constant.find("iam_principal_active").expect("principal") < bypass);
        assert!(constant.find("iam_role_allows").expect("role") < bypass);
        assert!(constant.contains("AND (NOT $5::boolean OR EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants"));
    }

    #[test]
    fn assignment_recheck_is_unconditional_and_purchase_is_conditional() {
        check(PURCHASE_ORDER, "g.company_id=o.company_id");
        check(PURCHASE_LEAD, "g.company_id=l.company_id");
    }

    #[test]
    fn timeline_view_mirrors_actor_source_gates() {
        use erpx_platform_shared_server::public::CompanyId;

        let actor = CustomerTimelineActor {
            user_id: "user-1".into(),
            company_id: CompanyId::new("company-1").expect("company"),
            branch_id: None,
            department_id: None,
            role: "sales_operator".into(),
            permissions: vec!["finance.read".into(), "legal.read".into()],
            modules: vec!["field_service".into()],
            assignment_id: "assignment-1".into(),
            expires_at: 10_000,
        };
        let view = CustomerSalesSummaryView { pipeline: true, support: true, purchase_enforced: true };
        assert_eq!(
            timeline_view(&actor, view),
            CustomerTimelineView { support: true, field_service: true, finance: true, legal: true }
        );
        let bare = CustomerTimelineActor { permissions: vec![], modules: vec![], ..actor };
        assert_eq!(
            timeline_view(&bare, view),
            CustomerTimelineView { support: true, field_service: false, finance: false, legal: false }
        );
    }

    #[test]
    fn enforced_opportunity_count_requires_crm_witness() {
        assert_eq!(PURCHASE_LEAD_WITNESS.matches("NOT $5").count(), 1);
        assert!(PURCHASE_LEAD_WITNESS.contains("crm_projection.id=l.id AND crm_projection.company_id=l.company_id"));
        assert!(PURCHASE_LEAD_WITNESS.contains("account.reviewed_by IS NOT NULL"));
        assert!(PURCHASE_LEAD_WITNESS.contains("quote.kind='quote'"));
        assert!(PURCHASE_LEAD_WITNESS.contains("sale.kind='sales' AND sale.source_id=quote.id"));
        assert!(PURCHASE_LEAD_WITNESS.contains("(opportunity.quote_id IS NULL OR quote.id IS NOT NULL)"));
        assert!(PURCHASE_LEAD_WITNESS.contains("(opportunity.sales_id IS NULL OR sale.id IS NOT NULL)"));
        assert!(PURCHASE_LEAD_WITNESS.contains("(opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)"));
        assert!(PURCHASE_LEAD_WITNESS.contains("crm_guest_links guest_link"));
    }
}
