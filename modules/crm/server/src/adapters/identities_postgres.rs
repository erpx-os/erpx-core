use crate::adapters::native_read_identity_sql::{
    CRM_RD_IDENTITY_ACCOUNTS, CRM_RD_IDENTITY_CONTACTS, CRM_RD_IDENTITY_GUEST_LINKS,
    identity_statement,
};
use crate::adapters::native_read_lead_sql::CRM_RD_ACTIVE_CUSTOMER_PARTIES;
use crate::adapters::native_read_sql::{NativeReadStatement, read_statement};
use crate::application::identities::{
    CrmIdentitiesFuture, CrmIdentitiesRepository,
};
use crate::domain::identities::{
    CrmIdentitiesActor, IdentityAccountRow, IdentityContactRow, IdentityCustomerRow,
    IdentityGuestLinkRow, source_invalid,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::postgres::PgRow;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

fn positional(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut chunks = sql.split('?');
    if let Some(first) = chunks.next() {
        out.push_str(first);
        for (index, chunk) in chunks.enumerate() {
            out.push_str(&format!("${}", index + 1));
            out.push_str(chunk);
        }
    }
    out
}

fn scoped_binds(actor: &CrmIdentitiesActor) -> Vec<Option<String>> {
    vec![
        Some(actor.company_id.as_str().to_owned()),
        actor.branch_id.clone(),
        Some(actor.user_id.clone()),
        actor.branch_id.clone(),
        actor.department_id.clone(),
        actor.department_id.clone(),
    ]
}

fn guest_link_binds(actor: &CrmIdentitiesActor) -> Vec<Option<String>> {
    vec![
        Some(actor.company_id.as_str().to_owned()),
        actor.branch_id.clone(),
        actor.branch_id.clone(),
        actor.branch_id.clone(),
        Some(actor.user_id.clone()),
        actor.branch_id.clone(),
        actor.department_id.clone(),
        actor.department_id.clone(),
    ]
}

fn customer_binds(actor: &CrmIdentitiesActor) -> Vec<Option<String>> {
    vec![Some(actor.company_id.as_str().to_owned())]
}

async fn ready(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("CRM_IDENTITIES_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("CRM_IDENTITIES_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

pub struct PgCrmIdentities<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgCrmIdentities<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    async fn rows(
        &mut self,
        statement: &NativeReadStatement,
        binds: &[Option<String>],
    ) -> Result<Vec<PgRow>, Error> {
        ready(&mut *self.connection).await?;
        if statement.bind_count != binds.len() {
            return Err(source_invalid().into());
        }
        let mut query = sqlx::query(AssertSqlSafe(positional(statement.sql)));
        for value in binds {
            query = query.bind(value.as_deref());
        }
        let rows = query.fetch_all(&mut *self.connection).await?;
        Ok(rows)
    }

    pub async fn accounts(
        &mut self,
        actor: &CrmIdentitiesActor,
    ) -> Result<Vec<IdentityAccountRow>, Error> {
        let statement = identity_statement(CRM_RD_IDENTITY_ACCOUNTS, actor.filtered)
            .ok_or_else(|| Error::from(source_invalid()))?;
        let binds = scoped_binds(actor);
        let mut out = Vec::new();
        for row in self.rows(statement, &binds).await? {
            out.push(IdentityAccountRow {
                id: row.try_get("id")?,
                kind: row.try_get("kind")?,
                name: row.try_get("name")?,
                finance_party_id: row.try_get("finance_party_id")?,
                review_evidence: row.try_get("review_evidence")?,
                version: row.try_get("version")?,
                finance_customer_name: row.try_get("finance_customer_name")?,
            });
        }
        Ok(out)
    }

    pub async fn contacts(
        &mut self,
        actor: &CrmIdentitiesActor,
    ) -> Result<Vec<IdentityContactRow>, Error> {
        let statement = identity_statement(CRM_RD_IDENTITY_CONTACTS, actor.filtered)
            .ok_or_else(|| Error::from(source_invalid()))?;
        let binds = scoped_binds(actor);
        let mut out = Vec::new();
        for row in self.rows(statement, &binds).await? {
            out.push(IdentityContactRow {
                id: row.try_get("id")?,
                account_id: row.try_get("account_id")?,
                name: row.try_get("name")?,
                detail: row.try_get("detail")?,
                version: row.try_get("version")?,
            });
        }
        Ok(out)
    }

    pub async fn customers(
        &mut self,
        actor: &CrmIdentitiesActor,
    ) -> Result<Vec<IdentityCustomerRow>, Error> {
        let statement = read_statement(CRM_RD_ACTIVE_CUSTOMER_PARTIES)
            .ok_or_else(|| Error::from(source_invalid()))?;
        let binds = customer_binds(actor);
        let mut out = Vec::new();
        for row in self.rows(statement, &binds).await? {
            out.push(IdentityCustomerRow {
                id: row.try_get("id")?,
                name: row
                    .try_get::<Option<String>, _>("name")?
                    .unwrap_or_default(),
            });
        }
        Ok(out)
    }

    pub async fn guest_links(
        &mut self,
        actor: &CrmIdentitiesActor,
    ) -> Result<Vec<IdentityGuestLinkRow>, Error> {
        let statement = identity_statement(CRM_RD_IDENTITY_GUEST_LINKS, actor.filtered)
            .ok_or_else(|| Error::from(source_invalid()))?;
        let binds = guest_link_binds(actor);
        let mut out = Vec::new();
        for row in self.rows(statement, &binds).await? {
            out.push(IdentityGuestLinkRow {
                id: row.try_get("id")?,
                contact_id: row.try_get("contact_id")?,
                guest_id: row.try_get("guest_id")?,
                property_id: row.try_get("property_id")?,
                sharing_state: row.try_get("sharing_state")?,
                sharing_evidence: row.try_get("sharing_evidence")?,
                version: row.try_get("version")?,
                property_name: row.try_get("property_name")?,
            });
        }
        Ok(out)
    }
}

impl CrmIdentitiesRepository for PgCrmIdentities<'_> {
    type Error = Error;

    fn accounts<'a>(
        &'a mut self,
        actor: &'a CrmIdentitiesActor,
    ) -> CrmIdentitiesFuture<'a, Vec<IdentityAccountRow>, Self::Error> {
        Box::pin(PgCrmIdentities::accounts(self, actor))
    }

    fn contacts<'a>(
        &'a mut self,
        actor: &'a CrmIdentitiesActor,
    ) -> CrmIdentitiesFuture<'a, Vec<IdentityContactRow>, Self::Error> {
        Box::pin(PgCrmIdentities::contacts(self, actor))
    }

    fn customers<'a>(
        &'a mut self,
        actor: &'a CrmIdentitiesActor,
    ) -> CrmIdentitiesFuture<'a, Vec<IdentityCustomerRow>, Self::Error> {
        Box::pin(PgCrmIdentities::customers(self, actor))
    }

    fn guest_links<'a>(
        &'a mut self,
        actor: &'a CrmIdentitiesActor,
    ) -> CrmIdentitiesFuture<'a, Vec<IdentityGuestLinkRow>, Self::Error> {
        Box::pin(PgCrmIdentities::guest_links(self, actor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::CompanyId;

    fn actor() -> CrmIdentitiesActor {
        CrmIdentitiesActor {
            user_id: "user-1".to_owned(),
            company_id: CompanyId::new("company").expect("company"),
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("dept-1".to_owned()),
            permissions: vec!["commerce.read".to_owned()],
            modules: vec!["crm".to_owned()],
            crm_purchased: true,
            hotel_history: true,
            filtered: true,
            expires_at: 500,
        }
    }

    #[test]
    fn scoped_binds_follow_the_retained_accounts_and_contacts_order() {
        let binds = scoped_binds(&actor());
        assert_eq!(
            binds,
            vec![
                Some("company".to_owned()),
                Some("branch-1".to_owned()),
                Some("user-1".to_owned()),
                Some("branch-1".to_owned()),
                Some("dept-1".to_owned()),
                Some("dept-1".to_owned()),
            ]
        );
        let mut wide = actor();
        wide.branch_id = None;
        wide.department_id = None;
        assert_eq!(
            scoped_binds(&wide),
            vec![
                Some("company".to_owned()),
                None,
                Some("user-1".to_owned()),
                None,
                None,
                None
            ]
        );
    }

    #[test]
    fn guest_link_binds_follow_the_retained_eight_value_order() {
        let binds = guest_link_binds(&actor());
        assert_eq!(binds.len(), 8);
        assert_eq!(
            binds,
            vec![
                Some("company".to_owned()),
                Some("branch-1".to_owned()),
                Some("branch-1".to_owned()),
                Some("branch-1".to_owned()),
                Some("user-1".to_owned()),
                Some("branch-1".to_owned()),
                Some("dept-1".to_owned()),
                Some("dept-1".to_owned()),
            ]
        );
        assert_eq!(customer_binds(&actor()), vec![Some("company".to_owned())]);
    }

    #[test]
    fn plans_select_filtered_variants_and_carry_tenant_predicates() {
        for (base, binds) in [
            (CRM_RD_IDENTITY_ACCOUNTS, scoped_binds(&actor())),
            (CRM_RD_IDENTITY_CONTACTS, scoped_binds(&actor())),
            (CRM_RD_IDENTITY_GUEST_LINKS, guest_link_binds(&actor())),
        ] {
            let filtered = identity_statement(base, true).expect(base);
            let plain = identity_statement(base, false).expect(base);
            assert!(filtered.kind.ends_with("_filtered"), "{base}");
            assert!(filtered.sql.contains("crm_native"), "{base} filtered witness");
            assert!(plain.sql.contains("AND true AND"), "{base} disabled filter");
            assert_eq!(filtered.bind_count, binds.len(), "{base}");
            assert_eq!(plain.bind_count, binds.len(), "{base}");
            assert_eq!(filtered.sql.matches('?').count(), binds.len(), "{base}");
            assert!(filtered.sql.contains("company_id=?"), "{base} tenant predicate");
            assert!(plain.sql.contains("company_id=?"), "{base} tenant predicate");
            assert_eq!(
                positional("SELECT ?::text IS NULL OR x=?"),
                "SELECT $1::text IS NULL OR x=$2"
            );
        }
        let customers = read_statement(CRM_RD_ACTIVE_CUSTOMER_PARTIES).expect("customers");
        assert_eq!(customers.bind_count, 1);
        assert!(customers.sql.contains("company_id=?"));
        assert!(customers.sql.contains("kind='customer'"));
        assert!(customers.sql.contains("status='active'"));
    }
}
