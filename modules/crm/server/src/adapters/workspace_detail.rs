//! PostgreSQL adapter for the native CRM workspace/detail reads.
//!
//! Every read executes an existing allow-listed owner read plan
//! (`native_read_sql::read_statement`) on the caller's retained serializable
//! Holding unit: the plan's `?` binds become `$1..$n` and only the retained
//! positional values cross into the statement. No SQL is duplicated here and
//! no caller SQL is accepted. Case-event history reuses the owner
//! `PgCrmCaseEventHistory` adapter on the same connection. Cross-owner
//! purchase accesses and Support source cases are composition ports (see
//! the application layer), never tables read here.
use crate::adapters::crm_case_event_history_postgres::PgCrmCaseEventHistory;
use crate::adapters::native_read_access_sql::{
    CRM_RD_ASSIGNMENT_ALLOWED_COMMERCE_READ, CRM_RD_REFERENCE_ALLOWED_PMS_READ,
    CRM_RD_REFERENCE_ALLOWED_RECORDS_READ,
};
use crate::adapters::native_read_lead_sql::{
    CRM_RD_ACTIVE_CUSTOMER_PARTIES, CRM_RD_LEAD_CAMPAIGN_OPTIONS, CRM_RD_LEAD_CURRENCY,
    CRM_RD_LEAD_GUEST_CANDIDATES, CRM_RD_LEAD_GUEST_RESERVATIONS, CRM_RD_LEAD_QUOTES,
    CRM_RD_LEAD_RECIPIENT_OWNERS, CRM_RD_LEAD_SALES, CRM_RD_LEAD_SOURCE_FOLLOWUPS,
    CRM_RD_LEAD_SOURCE_ORDERS, CRM_RD_PURCHASE_OPPORTUNITY_EXISTS,
};
use crate::adapters::native_read_records_sql::{CRM_RD_LEAD_RECORDS, CRM_RD_LEAD_RECORDS_FILTERED};
use crate::adapters::native_read_sql::read_statement;
use crate::adapters::native_read_workspace_sql::{
    CRM_RD_LEAD_BRANCH_OPTIONS, CRM_RD_OPPORTUNITY_LEAD_EXISTS, CRM_RD_PURCHASE_SOURCE_LEAD,
};
use crate::application::workspace_detail::{
    CrmWorkspaceDetailFuture, CrmWorkspaceDetailRepository,
};
use crate::domain::crm_case_event_history::validate_history;
use crate::domain::workspace_detail::{
    CrmReferenceCapability, CrmWorkspaceDetailActor, CrmWorkspaceScope,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Map, Value, json};
use sqlx::{AssertSqlSafe, Column, Connection, PgConnection, Row, TypeInfo};

type Error = PgTransactionError<BusinessError>;

async fn serializable(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("CRM_WORKSPACE_READ_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("CRM_WORKSPACE_READ_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Rule only outside string literals: `'?'` inside a quoted literal is data,
/// never a bind. The retained plans bind positionally in order.
pub fn sql_with_dollar_binds(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut bind = 0usize;
    let mut chars = sql.chars().peekable();
    let mut in_single = false;
    let mut in_double = false;
    while let Some(ch) = chars.next() {
        if in_single {
            out.push(ch);
            if ch == '\'' {
                if chars.peek() == Some(&'\'') {
                    out.push(chars.next().expect("escaped quote"));
                } else {
                    in_single = false;
                }
            }
            continue;
        }
        if in_double {
            out.push(ch);
            if ch == '"' {
                in_double = false;
            }
            continue;
        }
        match ch {
            '\'' => {
                in_single = true;
                out.push(ch);
            }
            '"' => {
                in_double = true;
                out.push(ch);
            }
            '?' => {
                bind += 1;
                out.push('$');
                out.push_str(&bind.to_string());
            }
            _ => out.push(ch),
        }
    }
    out
}

fn cell<T>(row: &PgRow_, index: usize) -> Result<Option<T>, Error>
where
    T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
{
    row.try_get::<Option<T>, _>(index).map_err(Error::from)
}

type PgRow_ = sqlx::postgres::PgRow;

fn row_json(row: &PgRow_) -> Result<Value, Error> {
    let mut object = Map::new();
    for (index, column) in row.columns().iter().enumerate() {
        let value = match column.type_info().name() {
            "BOOL" => cell::<bool>(row, index)?.map(Value::Bool),
            "INT2" => cell::<i16>(row, index)?.map(|value| json!(i64::from(value))),
            "INT4" => cell::<i32>(row, index)?.map(|value| json!(i64::from(value))),
            "INT8" => cell::<i64>(row, index)?.map(|value| json!(value)),
            "FLOAT4" | "FLOAT8" => cell::<f64>(row, index)?.map(|value| json!(value)),
            "JSON" | "JSONB" => cell::<Value>(row, index)?,
            "DATE" => {
                cell::<sqlx::types::time::Date>(row, index)?.map(|value| json!(value.to_string()))
            }
            "TIMESTAMP" => cell::<sqlx::types::time::PrimitiveDateTime>(row, index)?
                .map(|value| json!(value.to_string())),
            "TIMESTAMPTZ" => cell::<sqlx::types::time::OffsetDateTime>(row, index)?
                .map(|value| json!(value.to_string())),
            "UUID" => cell::<sqlx::types::Uuid>(row, index)?.map(|value| json!(value.to_string())),
            _ => cell::<String>(row, index)?.map(Value::String),
        };
        object.insert(column.name().to_owned(), value.unwrap_or(Value::Null));
    }
    Ok(Value::Object(object))
}

pub struct PgCrmWorkspaceDetail<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgCrmWorkspaceDetail<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    async fn run(&mut self, kind: &str, binds: Vec<Option<String>>) -> Result<Vec<Value>, Error> {
        serializable(self.connection).await?;
        let statement = read_statement(kind).ok_or_else(|| -> Error {
            PersistenceError::new("CRM_WORKSPACE_READ_KIND_UNAVAILABLE").into()
        })?;
        if statement.bind_count != binds.len() {
            return Err(PersistenceError::new("CRM_WORKSPACE_READ_BIND_COUNT_INVALID").into());
        }
        let sql = sql_with_dollar_binds(statement.sql);
        // Audited: `sql` is an allow-listed owner plan constant with only
        // its `?` placeholders renumbered; values bind separately.
        let mut query = sqlx::query(AssertSqlSafe(sql.as_str()));
        for bind in &binds {
            query = query.bind(bind.clone());
        }
        let rows = query.fetch_all(&mut *self.connection).await?;
        rows.iter().map(row_json).collect()
    }

    async fn run_first(
        &mut self,
        kind: &str,
        binds: Vec<Option<String>>,
    ) -> Result<Option<Value>, Error> {
        Ok(self.run(kind, binds).await?.into_iter().next())
    }

    async fn allowed(
        &mut self,
        kind: &str,
        actor: &CrmWorkspaceDetailActor,
        scope: &CrmWorkspaceScope,
    ) -> Result<bool, Error> {
        let binds = vec![
            Some(actor.assignment_id.clone()),
            Some(actor.user_id.clone()),
            Some(actor.role.clone()),
            Some(scope.company_id.clone()),
            scope.branch_id.clone(),
            scope.department_id.clone(),
        ];
        let row = self.run_first(kind, binds).await?;
        Ok(row
            .as_ref()
            .and_then(|row| row.get("allowed"))
            .and_then(Value::as_bool)
            .unwrap_or(false))
    }
}

fn text(value: &str) -> Option<String> {
    Some(value.to_owned())
}

#[allow(clippy::too_many_arguments)]
impl CrmWorkspaceDetailRepository for PgCrmWorkspaceDetail<'_> {
    type Error = Error;

    fn records<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        lead_id: Option<&'a str>,
        filtered: bool,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let kind = if filtered {
                CRM_RD_LEAD_RECORDS_FILTERED
            } else {
                CRM_RD_LEAD_RECORDS
            };
            self.run(
                kind,
                vec![
                    text(company_id),
                    branch_id.map(str::to_owned),
                    branch_id.map(str::to_owned),
                    department_id.map(str::to_owned),
                    department_id.map(str::to_owned),
                    lead_id.map(str::to_owned),
                    lead_id.map(str::to_owned),
                ],
            )
            .await
        })
    }

    fn branches<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            self.run(
                CRM_RD_LEAD_BRANCH_OPTIONS,
                vec![
                    text(company_id),
                    branch_id.map(str::to_owned),
                    branch_id.map(str::to_owned),
                ],
            )
            .await
        })
    }

    fn campaigns<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            self.run(CRM_RD_LEAD_CAMPAIGN_OPTIONS, vec![text(company_id)])
                .await
        })
    }

    fn currency<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Option<Value>, Self::Error> {
        Box::pin(async move {
            self.run_first(CRM_RD_LEAD_CURRENCY, vec![text(company_id)])
                .await
        })
    }

    fn recipients<'a>(
        &'a mut self,
        company_id: &'a str,
        lead_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            self.run(
                CRM_RD_LEAD_RECIPIENT_OWNERS,
                vec![text(company_id), text(company_id), text(lead_id)],
            )
            .await
        })
    }

    fn customers<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            self.run(CRM_RD_ACTIVE_CUSTOMER_PARTIES, vec![text(company_id)])
                .await
        })
    }

    fn quotes<'a>(
        &'a mut self,
        company_id: &'a str,
        customer_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            self.run(
                CRM_RD_LEAD_QUOTES,
                vec![
                    text(company_id),
                    text(customer_id),
                    branch_id.map(str::to_owned),
                    department_id.map(str::to_owned),
                ],
            )
            .await
        })
    }

    fn sales<'a>(
        &'a mut self,
        company_id: &'a str,
        quote_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            self.run(CRM_RD_LEAD_SALES, vec![text(company_id), text(quote_id)])
                .await
        })
    }

    fn guest_candidates<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            self.run(
                CRM_RD_LEAD_GUEST_CANDIDATES,
                vec![
                    text(company_id),
                    branch_id.map(str::to_owned),
                    branch_id.map(str::to_owned),
                ],
            )
            .await
        })
    }

    fn reservations<'a>(
        &'a mut self,
        contact_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            self.run(
                CRM_RD_LEAD_GUEST_RESERVATIONS,
                vec![
                    text(contact_id),
                    text(company_id),
                    branch_id.map(str::to_owned),
                    branch_id.map(str::to_owned),
                ],
            )
            .await
        })
    }

    fn source_orders<'a>(
        &'a mut self,
        company_id: &'a str,
        account_customer_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            self.run(
                CRM_RD_LEAD_SOURCE_ORDERS,
                vec![
                    text(company_id),
                    text(account_customer_id),
                    branch_id.map(str::to_owned),
                    branch_id.map(str::to_owned),
                    department_id.map(str::to_owned),
                    department_id.map(str::to_owned),
                ],
            )
            .await
        })
    }

    fn source_followups<'a>(
        &'a mut self,
        company_id: &'a str,
        account_customer_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            self.run(
                CRM_RD_LEAD_SOURCE_FOLLOWUPS,
                vec![
                    text(company_id),
                    text(account_customer_id),
                    branch_id.map(str::to_owned),
                    branch_id.map(str::to_owned),
                    department_id.map(str::to_owned),
                    department_id.map(str::to_owned),
                ],
            )
            .await
        })
    }

    fn purchase_source_lead<'a>(
        &'a mut self,
        lead_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Option<Value>, Self::Error> {
        Box::pin(async move {
            self.run_first(
                CRM_RD_PURCHASE_SOURCE_LEAD,
                vec![
                    text(lead_id),
                    text(company_id),
                    branch_id.map(str::to_owned),
                    branch_id.map(str::to_owned),
                    department_id.map(str::to_owned),
                    department_id.map(str::to_owned),
                ],
            )
            .await
        })
    }

    fn opportunity_lead_exists<'a>(
        &'a mut self,
        lead_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            Ok(!self
                .run(CRM_RD_OPPORTUNITY_LEAD_EXISTS, vec![text(lead_id)])
                .await?
                .is_empty())
        })
    }

    fn purchase_opportunity_exists<'a>(
        &'a mut self,
        lead_id: &'a str,
        company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            Ok(!self
                .run(
                    CRM_RD_PURCHASE_OPPORTUNITY_EXISTS,
                    vec![text(lead_id), text(company_id)],
                )
                .await?
                .is_empty())
        })
    }

    fn assignment_allowed_commerce_read<'a>(
        &'a mut self,
        actor: &'a CrmWorkspaceDetailActor,
        scope: &'a CrmWorkspaceScope,
    ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.allowed(CRM_RD_ASSIGNMENT_ALLOWED_COMMERCE_READ, actor, scope)
                .await
        })
    }

    fn reference_allowed<'a>(
        &'a mut self,
        actor: &'a CrmWorkspaceDetailActor,
        capability: CrmReferenceCapability,
    ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            let kind = match capability {
                CrmReferenceCapability::Marketing => CRM_RD_REFERENCE_ALLOWED_RECORDS_READ,
                CrmReferenceCapability::Hotel => CRM_RD_REFERENCE_ALLOWED_PMS_READ,
            };
            let scope = actor.scope();
            self.allowed(kind, actor, &scope).await
        })
    }

    fn history<'a>(
        &'a mut self,
        lead_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut history = PgCrmCaseEventHistory::new(&mut *self.connection);
            let rows = history.lead_events(lead_id).await?;
            let rows = validate_history(lead_id, rows)
                .map_err(|error: BusinessError| -> Error { error.into() })?;
            let value = serde_json::to_value(rows).map_err(|_| -> Error {
                PersistenceError::new("CRM_WORKSPACE_HISTORY_SERIALIZATION_FAILED").into()
            })?;
            Ok(value.as_array().cloned().unwrap_or_default())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dollar_binds_number_placeholders_outside_literals_only() {
        assert_eq!(
            sql_with_dollar_binds("SELECT '?' WHERE a=? AND b='it''s ?' AND c=?::text"),
            "SELECT '?' WHERE a=$1 AND b='it''s ?' AND c=$2::text"
        );
        assert_eq!(sql_with_dollar_binds("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn every_workspace_read_kind_resolves_to_its_retained_bind_count() {
        for (kind, binds) in [
            (CRM_RD_LEAD_RECORDS, 7),
            (CRM_RD_LEAD_RECORDS_FILTERED, 7),
            (CRM_RD_LEAD_BRANCH_OPTIONS, 3),
            (CRM_RD_LEAD_CAMPAIGN_OPTIONS, 1),
            (CRM_RD_LEAD_CURRENCY, 1),
            (CRM_RD_LEAD_RECIPIENT_OWNERS, 3),
            (CRM_RD_ACTIVE_CUSTOMER_PARTIES, 1),
            (CRM_RD_LEAD_QUOTES, 4),
            (CRM_RD_LEAD_SALES, 2),
            (CRM_RD_LEAD_GUEST_CANDIDATES, 3),
            (CRM_RD_LEAD_GUEST_RESERVATIONS, 4),
            (CRM_RD_LEAD_SOURCE_ORDERS, 6),
            (CRM_RD_LEAD_SOURCE_FOLLOWUPS, 6),
            (CRM_RD_PURCHASE_SOURCE_LEAD, 6),
            (CRM_RD_OPPORTUNITY_LEAD_EXISTS, 1),
            (CRM_RD_PURCHASE_OPPORTUNITY_EXISTS, 2),
            (CRM_RD_ASSIGNMENT_ALLOWED_COMMERCE_READ, 6),
            (CRM_RD_REFERENCE_ALLOWED_RECORDS_READ, 6),
            (CRM_RD_REFERENCE_ALLOWED_PMS_READ, 6),
        ] {
            let statement = read_statement(kind).expect("read kind");
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert_eq!(
                sql_with_dollar_binds(statement.sql).matches('$').count(),
                binds,
                "{kind} binds convert cleanly"
            );
            let upper = statement.sql.to_ascii_uppercase();
            assert!(
                upper.starts_with("SELECT") || upper.starts_with("WITH"),
                "{kind}"
            );
        }
    }
}
