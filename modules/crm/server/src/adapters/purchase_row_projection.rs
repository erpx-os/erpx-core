//! Rust successor of the `read-tail-r25-sql.ts` purchase-row projection
//! family: one parameterized renderer for the fixed
//! `id,company_id,<branch>,<department>,` projection prefix shared by the
//! six purchase source row reads in `purchases.ts` (account, contact, lead,
//! activity, opportunity, guest-link). Rendered text stays byte-identical
//! to the retired TypeScript literals.
//!
//! The executable owner for the purchase source reads remains the mounted
//! native read registry (`crm_rd_purchase_source_*` kinds in
//! `native_read_workspace_sql`): each registered statement embeds this
//! exact projection prefix. This module adds the owner-local Rust handler
//! for the account purchase-source read on top of that registry statement;
//! it never opens a transaction and carries no ledger.

use crate::adapters::native_read_sql::read_statement;
use crate::adapters::native_read_workspace_sql::CRM_RD_PURCHASE_SOURCE_ACCOUNT;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};
use std::fmt::Write as _;

type Error = PgTransactionError<BusinessError>;

/// Owner select-body plan (successor of `crmSelectBodySql` in
/// `read-tail-r46-sql.ts`).
pub fn select_body_sql(body: &str) -> String {
    format!("SELECT {body}")
}

/// Successor of `crmPurchaseRowProjection(alias, branch, department)`:
/// the fixed id/company/branch/department projection prefix. Callers pass
/// only the row alias and the branch/department expressions.
pub fn crm_purchase_row_projection(alias: &str, branch: &str, department: &str) -> String {
    select_body_sql(&format!("{alias}.id,{alias}.company_id,{branch},{department},"))
}


/// Byte-identical purchase-row fragment texts retired from `purchases.ts`
/// (family-18): each is the owner-planned `SELECT ` head plus the exact
/// row body the retired TypeScript builders rendered. Macros because
/// `concat!` composes only literals; the record-scope consts in
/// `record_source_scope` compose them at compile time.
macro_rules! crm_account_rows { () => { r#"SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,jsonb_build_array(account.id,account.company_id,account.kind,account.created_by) witness FROM crm_accounts account LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=account.company_id AND customer.kind='customer' WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL"# }; }
pub(crate) use crm_account_rows;
macro_rules! crm_contact_rows { () => { r#"SELECT contact.id,contact.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by) witness FROM crm_contacts contact JOIN (SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,jsonb_build_array(account.id,account.company_id,account.kind,account.created_by) witness FROM crm_accounts account LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=account.company_id AND customer.kind='customer' WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) account ON account.id=contact.account_id AND account.company_id=contact.company_id"# }; }
pub(crate) use crm_contact_rows;
macro_rules! crm_lead_rows { () => { r#"SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL"# }; }
pub(crate) use crm_lead_rows;
macro_rules! crm_activity_rows { () => { r#"SELECT activity.id,activity.company_id,lead.branch_id,lead.department_id,jsonb_build_object('activity',jsonb_build_array(activity.id,activity.company_id,activity.lead_id,activity.created_by),'lead',lead.witness) witness FROM crm_lead_activities activity JOIN (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead ON lead.id=activity.lead_id AND lead.company_id=activity.company_id"# }; }
pub(crate) use crm_activity_rows;
macro_rules! crm_opportunity_rows { () => { r#"SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,jsonb_build_object('lead',lead.witness,'opportunity',jsonb_build_array(opportunity.id,opportunity.lead_id,opportunity.customer_id,opportunity.currency,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id),'quote',to_jsonb(quote),'sale',to_jsonb(sale),'reservation',to_jsonb(reservation)) witness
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
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)"# }; }
pub(crate) use crm_opportunity_rows;
macro_rules! crm_guest_link_rows { () => { r#"SELECT link.id,link.company_id,guest.branch_id,NULL::text department_id,account.created_by,
 jsonb_build_object('link',jsonb_build_array(link.id,link.company_id,link.contact_id,link.guest_id,link.property_id),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'guest',to_jsonb(guest)) witness FROM crm_guest_links link
 JOIN crm_contacts contact ON contact.id=link.contact_id AND contact.company_id=link.company_id
 JOIN crm_accounts account ON account.id=contact.account_id AND account.company_id=link.company_id
 JOIN (SELECT guest.id,property.company_id,property.branch_id,property.id property_id FROM pms_records guest JOIN pms_properties property ON property.id=guest.property_id WHERE guest.kind='guest') guest ON guest.id=link.guest_id AND guest.property_id=link.property_id AND guest.company_id=link.company_id"# }; }
pub(crate) use crm_guest_link_rows;
macro_rules! crm_opportunity_lead_head { () => { r#"SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id="# }; }
pub(crate) use crm_opportunity_lead_head;
macro_rules! crm_opportunity_exists_head { () => { concat!("SELECT 1 FROM (", crm_opportunity_rows!(), ") opportunity WHERE ") }; }
pub(crate) use crm_opportunity_exists_head;

/// Convert a registered plan's `?` markers to Postgres `$n` binds, in
/// placeholder order (same conversion as `crm_work::positional`).
fn positional(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut chunks = sql.split('?');
    if let Some(first) = chunks.next() {
        out.push_str(first);
        for (index, chunk) in chunks.enumerate() {
            let _ = write!(out, "${}", index + 1);
            out.push_str(chunk);
        }
    }
    out
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

/// One purchase-source witness row (`id,company_id,branch_id,
/// department_id,witness`), as selected by the registry statement.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PurchaseSourceRow {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub witness: String,
}

/// Read the account purchase source on the caller's already-open unit.
/// Bind order matches the TypeScript `source()` account/contact/
/// guest-link shape `[branch, userId, branch, department, department]`
/// after `[id, companyId]`, against the mounted
/// `crm_rd_purchase_source_account` registry statement (bind_count 7).
pub async fn read_purchase_source_account(
    connection: &mut PgConnection,
    account_id: &str,
    company_id: &str,
    branch_id: Option<&str>,
    actor_id: &str,
    department_id: Option<&str>,
) -> Result<Option<PurchaseSourceRow>, Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("CRM_PURCHASE_SOURCE_TRANSACTION_REQUIRED").into());
    }
    if !valid_id(account_id) || !valid_id(company_id) || !valid_id(actor_id) {
        return Err(PersistenceError::new("CRM_PURCHASE_SOURCE_REQUEST_INVALID").into());
    }
    let statement = read_statement(CRM_RD_PURCHASE_SOURCE_ACCOUNT)
        .expect("purchase source account kind is registered in the owner registry");
    let row = sqlx::query(AssertSqlSafe(positional(statement.sql)))
        .bind(account_id)
        .bind(company_id)
        .bind(branch_id)
        .bind(actor_id)
        .bind(branch_id)
        .bind(department_id)
        .bind(department_id)
        .fetch_optional(&mut *connection)
        .await?;
    row.map(|row| {
        Ok::<PurchaseSourceRow, Error>(PurchaseSourceRow {
            id: row.try_get("id")?,
            company_id: row.try_get("company_id")?,
            branch_id: row.try_get("branch_id")?,
            department_id: row.try_get("department_id")?,
            witness: row.try_get("witness")?,
        })
    })
    .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_read_lead_sql::CRM_RD_PURCHASE_OPPORTUNITY_WITNESS;
    use crate::adapters::native_read_workspace_sql::{
        CRM_RD_PURCHASE_SOURCE_ACTIVITY, CRM_RD_PURCHASE_SOURCE_CONTACT,
        CRM_RD_PURCHASE_SOURCE_GUEST_LINK, CRM_RD_PURCHASE_SOURCE_LEAD,
    };

    /// The six retired `purchases.ts` call sites, byte for byte.
    const RETIRED: [(&str, &str, &str, &str); 6] = [
        (
            "account",
            "NULL::text branch_id",
            "NULL::text department_id",
            "SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,",
        ),
        (
            "contact",
            "NULL::text branch_id",
            "NULL::text department_id",
            "SELECT contact.id,contact.company_id,NULL::text branch_id,NULL::text department_id,",
        ),
        (
            "lead",
            "lead.branch_id",
            "lead.department_id",
            "SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,",
        ),
        (
            "activity",
            "lead.branch_id",
            "lead.department_id",
            "SELECT activity.id,activity.company_id,lead.branch_id,lead.department_id,",
        ),
        (
            "lead",
            "lead.branch_id",
            "lead.department_id",
            "SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,",
        ),
        (
            "link",
            "guest.branch_id",
            "NULL::text department_id",
            "SELECT link.id,link.company_id,guest.branch_id,NULL::text department_id,",
        ),
    ];

    #[test]
    fn renders_are_byte_identical_and_read_only() {
        for (alias, branch, department, expected) in RETIRED {
            let rendered = crm_purchase_row_projection(alias, branch, department);
            assert_eq!(rendered, expected, "{alias}");
            let upper = rendered.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT "));
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "FOR UPDATE", "LOCK TABLE"] {
                assert!(!upper.contains(forbidden), "{forbidden}");
            }
        }
    }

    #[test]
    fn renders_fold_into_the_select_body_plan() {
        for (alias, branch, department, _) in RETIRED {
            assert_eq!(
                crm_purchase_row_projection(alias, branch, department),
                select_body_sql(&format!("{alias}.id,{alias}.company_id,{branch},{department},"))
            );
        }
    }

    #[test]
    fn renders_prefix_the_mounted_registry_statements() {
        // Each rendered prefix is embedded verbatim in the mounted
        // registry successor statement for that purchase source.
        let kinds = [
            CRM_RD_PURCHASE_SOURCE_ACCOUNT,
            CRM_RD_PURCHASE_SOURCE_CONTACT,
            CRM_RD_PURCHASE_SOURCE_LEAD,
            CRM_RD_PURCHASE_SOURCE_ACTIVITY,
            CRM_RD_PURCHASE_OPPORTUNITY_WITNESS,
            CRM_RD_PURCHASE_SOURCE_GUEST_LINK,
        ];
        for ((alias, branch, department, _), kind) in RETIRED.iter().zip(kinds) {
            let rendered = crm_purchase_row_projection(alias, branch, department);
            let sql = read_statement(kind)
                .unwrap_or_else(|| panic!("{kind} registered"))
                .sql;
            assert!(sql.contains(&rendered), "{kind} embeds r25 prefix");
        }
    }

    #[test]
    fn account_handler_statement_is_the_registered_seven_bind_read() {
        let statement = read_statement(CRM_RD_PURCHASE_SOURCE_ACCOUNT).expect("registered");
        assert_eq!(statement.bind_count, 7);
        assert_eq!(statement.sql.matches('?').count(), 7);
        let sql = positional(statement.sql);
        for index in 1..=7 {
            assert_eq!(sql.matches(&format!("${index}")).count(), 1, "${index}");
        }
        assert!(!sql.contains('?'));
        let upper = sql.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT "));
        for forbidden in ["INSERT", "UPDATE ", "DELETE ", "FOR UPDATE", "LOCK TABLE"] {
            assert!(!upper.contains(forbidden), "{forbidden}");
        }
        assert!(valid_id("account-1"));
        assert!(!valid_id(""));
        assert!(!valid_id("line\nbreak"));
    }
}
