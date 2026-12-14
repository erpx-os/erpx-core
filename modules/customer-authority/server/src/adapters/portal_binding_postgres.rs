//! PostgreSQL execution of the portal binding scope/facts/withdraw reads.
//!
//! This is the only layer that prepares or executes SQL. Every statement is
//! the executable `$n` form of the owner's registered read in
//! `owner_read_sql` (`read_statement`/`guard_statement`); no SQL is accepted
//! from a caller and no plan-only reply is returned. Rows are mapped into the
//! owner domain types before the application layer applies the purchase gate
//! and the withdraw owner checks.
use crate::adapters::owner_read_sql::{
    GD_PORTAL_BINDING_VERSION, RD_PORTAL_BINDING_FACTS_EXTERNAL, RD_PORTAL_BINDING_FACTS_STAFF,
    RD_PORTAL_BINDING_SCOPE, RD_PORTAL_IDENTITY_CURRENT, RD_PORTAL_PURCHASE_HISTORY,
    RD_PORTAL_PURCHASE_NEW_WORK, RD_PORTAL_PURCHASE_SETTLE_EXISTING, RD_PORTAL_RELEASE_ALLOWED,
    RD_PORTAL_WITHDRAW_LINK, guard_statement, read_statement,
};
use crate::application::portal_binding::{PortalBindingFuture, PortalBindingSource};
use crate::domain::portal_binding::{
    BindingFactsQuery, BindingScopeQuery, PortalBindingFacts, PortalBindingScope, TARGET_TYPE,
    WithdrawLink, unavailable,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Connection, PgConnection, Row};

fn read_sql(kind: &str) -> &'static str {
    read_statement(kind)
        .unwrap_or_else(|| panic!("portal binding read kind must be registered: {kind}"))
        .sql
}

/// Caller-owned PostgreSQL source. Composition supplies the unit of work; this
/// adapter never opens a connection, commits a transaction or accepts SQL.
pub struct PgPortalBinding<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgPortalBinding<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    fn ready(&self) -> Result<(), BusinessError> {
        if !self.connection.is_in_transaction() {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "CUSTOMER_PORTAL_BINDING_TRANSACTION_REQUIRED",
                "The portal binding read requires the caller's transaction.",
            ));
        }
        Ok(())
    }
}

impl PortalBindingSource for PgPortalBinding<'_> {
    fn binding_scope<'a>(
        &'a mut self,
        query: &'a BindingScopeQuery,
    ) -> PortalBindingFuture<'a, Option<PortalBindingScope>> {
        Box::pin(async move {
            self.ready()?;
            // Binds `[userId, email, bindingId, email, now]`.
            let row = sqlx::query(read_sql(RD_PORTAL_BINDING_SCOPE))
                .bind(&query.user_id)
                .bind(&query.email)
                .bind(&query.binding_id)
                .bind(&query.email)
                .bind(query.now)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            row.map(|row| {
                Ok::<_, BusinessError>(PortalBindingScope {
                    id: row.try_get("id").map_err(|_| unavailable())?,
                    company_id: row.try_get("company_id").map_err(|_| unavailable())?,
                    branch_id: row.try_get("branch_id").map_err(|_| unavailable())?,
                    department_id: row.try_get("department_id").map_err(|_| unavailable())?,
                    version: row.try_get("version").map_err(|_| unavailable())?,
                })
            })
            .transpose()
        })
    }

    fn binding_facts<'a>(
        &'a mut self,
        query: &'a BindingFactsQuery,
    ) -> PortalBindingFuture<'a, Option<PortalBindingFacts>> {
        Box::pin(async move {
            self.ready()?;
            let row = match query {
                // Staff binds `[bindingId, companyId]`.
                BindingFactsQuery::Staff {
                    binding_id,
                    company_id,
                } => {
                    sqlx::query(read_sql(RD_PORTAL_BINDING_FACTS_STAFF))
                        .bind(binding_id)
                        .bind(company_id)
                        .fetch_optional(&mut *self.connection)
                        .await
                }
                // External binds `[userId, email, bindingId, companyId, now]`.
                BindingFactsQuery::External {
                    user_id,
                    email,
                    binding_id,
                    company_id,
                    now,
                } => {
                    sqlx::query(read_sql(RD_PORTAL_BINDING_FACTS_EXTERNAL))
                        .bind(user_id)
                        .bind(email)
                        .bind(binding_id)
                        .bind(company_id)
                        .bind(*now)
                        .fetch_optional(&mut *self.connection)
                        .await
                }
            }
            .map_err(|_| unavailable())?;
            row.map(|row| {
                Ok::<_, BusinessError>(PortalBindingFacts {
                    company_id: row.try_get("company_id").map_err(|_| unavailable())?,
                    branch_id: row.try_get("branch_id").map_err(|_| unavailable())?,
                    department_id: row.try_get("department_id").map_err(|_| unavailable())?,
                    version: row.try_get("version").map_err(|_| unavailable())?,
                })
            })
            .transpose()
        })
    }

    fn withdraw_link<'a>(
        &'a mut self,
        company_id: &'a str,
        link_id: &'a str,
    ) -> PortalBindingFuture<'a, Option<WithdrawLink>> {
        Box::pin(async move {
            self.ready()?;
            // Binds `[linkId, companyId, targetType]`.
            let row = sqlx::query(read_sql(RD_PORTAL_WITHDRAW_LINK))
                .bind(link_id)
                .bind(company_id)
                .bind(TARGET_TYPE)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            row.map(|row| {
                Ok::<_, BusinessError>(WithdrawLink {
                    set_id: row.try_get("set_id").map_err(|_| unavailable())?,
                    company_id: row.try_get("company_id").map_err(|_| unavailable())?,
                    binding_id: row.try_get("binding_id").map_err(|_| unavailable())?,
                })
            })
            .transpose()
        })
    }

    fn identity_current<'a>(
        &'a mut self,
        binding_id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
        email: &'a str,
    ) -> PortalBindingFuture<'a, bool> {
        Box::pin(async move {
            self.ready()?;
            // Binds `[bindingId, companyId, userId, email, email]`.
            let row = sqlx::query(read_sql(RD_PORTAL_IDENTITY_CURRENT))
                .bind(binding_id)
                .bind(company_id)
                .bind(user_id)
                .bind(email)
                .bind(email)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn purchase_allowed_read<'a>(
        &'a mut self,
        kind: &'a str,
        company_id: &'a str,
    ) -> PortalBindingFuture<'a, bool> {
        Box::pin(async move {
            self.ready()?;
            let kind = match kind {
                k if k == RD_PORTAL_PURCHASE_HISTORY => RD_PORTAL_PURCHASE_HISTORY,
                k if k == RD_PORTAL_PURCHASE_SETTLE_EXISTING => RD_PORTAL_PURCHASE_SETTLE_EXISTING,
                k if k == RD_PORTAL_PURCHASE_NEW_WORK => RD_PORTAL_PURCHASE_NEW_WORK,
                _ => return Err(crate::domain::portal_binding::invalid()),
            };
            sqlx::query_scalar::<_, bool>(read_sql(kind))
                .bind(company_id)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())
        })
    }

    fn release_allowed<'a>(&'a mut self, company_id: &'a str) -> PortalBindingFuture<'a, bool> {
        Box::pin(async move {
            self.ready()?;
            sqlx::query_scalar::<_, bool>(read_sql(RD_PORTAL_RELEASE_ALLOWED))
                .bind(company_id)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())
        })
    }

    fn binding_version_current<'a>(
        &'a mut self,
        binding_id: &'a str,
        company_id: &'a str,
        version: i64,
    ) -> PortalBindingFuture<'a, bool> {
        Box::pin(async move {
            self.ready()?;
            let condition = guard_statement(GD_PORTAL_BINDING_VERSION)
                .expect("portal binding version guard must be registered")
                .condition;
            sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(format!("SELECT {condition}")))
                .bind(binding_id)
                .bind(company_id)
                .bind(version)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::portal_binding::PortalPurchasePurpose;

    #[test]
    fn every_executed_statement_is_the_registered_owner_read() {
        for (kind, binds) in [
            (RD_PORTAL_BINDING_SCOPE, 5),
            (RD_PORTAL_BINDING_FACTS_STAFF, 2),
            (RD_PORTAL_BINDING_FACTS_EXTERNAL, 5),
            (RD_PORTAL_WITHDRAW_LINK, 3),
            (RD_PORTAL_IDENTITY_CURRENT, 5),
            (RD_PORTAL_PURCHASE_HISTORY, 1),
            (RD_PORTAL_PURCHASE_SETTLE_EXISTING, 1),
            (RD_PORTAL_PURCHASE_NEW_WORK, 1),
            (RD_PORTAL_RELEASE_ALLOWED, 1),
        ] {
            let statement = read_statement(kind).unwrap_or_else(|| panic!("{kind}"));
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert_eq!(read_sql(kind), statement.sql, "{kind}");
            assert!(statement.sql.starts_with("SELECT "), "{kind}");
            assert!(!statement.sql.contains('?'), "{kind} uses $n");
        }
        // The domain purpose discriminators are exactly the registry kinds.
        assert_eq!(
            PortalPurchasePurpose::History.kind(),
            RD_PORTAL_PURCHASE_HISTORY
        );
        assert_eq!(
            PortalPurchasePurpose::SettleExisting.kind(),
            RD_PORTAL_PURCHASE_SETTLE_EXISTING
        );
        assert_eq!(
            PortalPurchasePurpose::NewWork.kind(),
            RD_PORTAL_PURCHASE_NEW_WORK
        );
        let guard = guard_statement(GD_PORTAL_BINDING_VERSION).unwrap();
        assert_eq!(guard.bind_count, 3);
        assert!(
            guard
                .condition
                .starts_with("EXISTS(SELECT 1 FROM customer_access_bindings")
        );
    }
}
