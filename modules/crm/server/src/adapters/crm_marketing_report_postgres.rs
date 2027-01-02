//! PostgreSQL executor for the native CRM/marketing report read.
//!
//! The `crm` kind delegates to the owner-complete `read_sales_report`;
//! the `marketing` kind executes the existing `crm_rd_analytics_*`
//! owner read plans (`native_read_analytics_sql`) on the caller's
//! serializable unit and reduces the rows through the native
//! marketing-attribution application, mirroring the retired TypeScript
//! `crmAnalytics`/`marketingAnalytics` composition in
//! `adapters/analytics.ts` (kind selection and bind order included).
//! No SQL is duplicated here: each family resolves its allow-listed
//! plan kind and binds positionally, exactly as the retired
//! `nativeCrmReadAll` bridge did.
use crate::adapters::native_read_analytics_sql::{
    CRM_RD_ANALYTICS_BASE_ROWS, CRM_RD_ANALYTICS_BASE_ROWS_SCOPED,
    CRM_RD_ANALYTICS_BASE_ROWS_SCOPED_HOTEL_DENIED, CRM_RD_ANALYTICS_BASE_ROWS_SCOPED_PMS_DENIED,
    CRM_RD_ANALYTICS_BASE_ROWS_SCOPED_RECORDS_DENIED,
    CRM_RD_ANALYTICS_BASE_ROWS_SCOPED_RECORDS_DENIED_HOTEL_DENIED,
    CRM_RD_ANALYTICS_BASE_ROWS_SCOPED_RECORDS_DENIED_PMS_DENIED, CRM_RD_ANALYTICS_BASE_ROWS_SHADOW,
    CRM_RD_ANALYTICS_BASE_ROWS_SHADOW_HOTEL_DENIED, CRM_RD_ANALYTICS_CANDIDATES,
    CRM_RD_ANALYTICS_CANDIDATES_ENFORCED, CRM_RD_ANALYTICS_COSTS, CRM_RD_ANALYTICS_COSTS_ENFORCED,
    CRM_RD_ANALYTICS_COSTS_SHADOW, CRM_RD_ANALYTICS_QUALIFICATION_EVENTS,
    CRM_RD_ANALYTICS_QUALIFICATION_EVENTS_SCOPED, CRM_RD_ANALYTICS_REVENUE,
    CRM_RD_ANALYTICS_REVENUE_SCOPED, CRM_RD_ANALYTICS_REVENUE_SCOPED_HOTEL_DENIED,
    CRM_RD_ANALYTICS_REVENUE_SCOPED_SALES_DENIED,
    CRM_RD_ANALYTICS_REVENUE_SCOPED_SALES_DENIED_HOTEL_DENIED, CRM_RD_ANALYTICS_REVENUE_SHADOW,
    CRM_RD_ANALYTICS_REVENUE_SHADOW_HOTEL_DENIED, CRM_RD_ANALYTICS_TOUCHES,
    CRM_RD_ANALYTICS_TOUCHES_ENFORCED, CRM_RD_ANALYTICS_TOUCHES_ENFORCED_PMS_DENIED,
};
use crate::adapters::native_read_sql::read_statement;
use crate::adapters::sales_report::read_sales_report;
use crate::adapters::workspace_detail::sql_with_dollar_binds;
use crate::application::crm_marketing_analytics::{
    MarketingAnalyticsFuture, MarketingAnalyticsRepository, crm_marketing_analytics,
};
use crate::domain::crm_marketing_analytics::{
    MarketingAnalyticsAccess, MarketingAnalyticsFilters, MarketingCandidateRow, MarketingCostRow,
    MarketingLeadRow, MarketingTouchRow,
};
use crate::domain::crm_marketing_report::{
    CrmMarketingReportKind, CrmMarketingReportQuery, CrmMarketingReportScope, request_invalid,
};
use crate::domain::sales_report::scope_denied;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};
use std::collections::HashMap;

type Error = PgTransactionError<BusinessError>;

/// One positional bind: epoch windows bind as `bigint`, dates and scopes
/// as text, exactly as the retired plans consumed them.
#[derive(Clone, Debug, PartialEq)]
enum Bind {
    Text(Option<String>),
    Int(i64),
}

fn text(value: &str) -> Bind {
    Bind::Text(Some(value.to_owned()))
}

fn opt(value: &Option<String>) -> Bind {
    Bind::Text(value.clone())
}

fn texts(values: Vec<Option<String>>) -> Vec<Bind> {
    values.into_iter().map(Bind::Text).collect()
}

fn chain(mut head: Vec<Bind>, tail: Vec<Bind>) -> Vec<Bind> {
    head.extend(tail);
    head
}

/// Base-rows plan selection and binds, mirroring the retired adapter:
/// unscoped legacy, shadow (present but not enforced), then the scoped
/// permission/module matrix.
fn base_rows_plan(
    scope: &CrmMarketingReportScope,
    filters: &MarketingAnalyticsFilters,
) -> (&'static str, Vec<Bind>) {
    let sales = texts(scope.sales_history_args(false));
    let hotel = texts(scope.hotel_history_args(true));
    let touch = texts(scope.marketing_args(true));
    let crm = texts(scope.crm_args());
    let records_marketing = scope.records_read && scope.marketing_module;
    let kind = if !scope.present {
        CRM_RD_ANALYTICS_BASE_ROWS
    } else if crm.is_empty() {
        if hotel.is_empty() {
            CRM_RD_ANALYTICS_BASE_ROWS_SHADOW_HOTEL_DENIED
        } else {
            CRM_RD_ANALYTICS_BASE_ROWS_SHADOW
        }
    } else if scope.pms_read {
        if records_marketing {
            if hotel.is_empty() {
                CRM_RD_ANALYTICS_BASE_ROWS_SCOPED_HOTEL_DENIED
            } else {
                CRM_RD_ANALYTICS_BASE_ROWS_SCOPED
            }
        } else if hotel.is_empty() {
            CRM_RD_ANALYTICS_BASE_ROWS_SCOPED_RECORDS_DENIED_HOTEL_DENIED
        } else {
            CRM_RD_ANALYTICS_BASE_ROWS_SCOPED_RECORDS_DENIED
        }
    } else if records_marketing {
        CRM_RD_ANALYTICS_BASE_ROWS_SCOPED_PMS_DENIED
    } else {
        CRM_RD_ANALYTICS_BASE_ROWS_SCOPED_RECORDS_DENIED_PMS_DENIED
    };
    let sales_scope = &scope.sales;
    let mut binds = chain(
        chain(sales, hotel),
        vec![
            text(&sales_scope.company_id),
            opt(&sales_scope.branch_id),
            opt(&sales_scope.branch_id),
            opt(&sales_scope.department_id),
            opt(&sales_scope.department_id),
            opt(&filters.branch_id),
            opt(&filters.branch_id),
            opt(&filters.owner_id),
            opt(&filters.owner_id),
            opt(&filters.property_id),
            opt(&filters.property_id),
            opt(&filters.campaign_id),
        ],
    );
    binds = chain(binds, touch);
    binds.push(opt(&filters.campaign_id));
    binds = chain(binds, crm);
    (kind, binds)
}

/// Revenue plan selection and binds, mirroring the retired adapter.
fn revenue_plan(
    scope: &CrmMarketingReportScope,
    filters: &MarketingAnalyticsFilters,
) -> (&'static str, Vec<Bind>) {
    let sales = texts(scope.sales_history_args(true));
    let hotel = texts(scope.hotel_history_args(false));
    let crm = texts(scope.crm_args());
    let kind = if !scope.present {
        CRM_RD_ANALYTICS_REVENUE
    } else if crm.is_empty() {
        if hotel.is_empty() {
            CRM_RD_ANALYTICS_REVENUE_SHADOW_HOTEL_DENIED
        } else {
            CRM_RD_ANALYTICS_REVENUE_SHADOW
        }
    } else if !sales.is_empty() {
        if hotel.is_empty() {
            CRM_RD_ANALYTICS_REVENUE_SCOPED_HOTEL_DENIED
        } else {
            CRM_RD_ANALYTICS_REVENUE_SCOPED
        }
    } else if hotel.is_empty() {
        CRM_RD_ANALYTICS_REVENUE_SCOPED_SALES_DENIED_HOTEL_DENIED
    } else {
        CRM_RD_ANALYTICS_REVENUE_SCOPED_SALES_DENIED
    };
    let company = &scope.sales.company_id;
    let mut binds = vec![text(company), text(&filters.from), text(&filters.to)];
    binds = chain(binds, sales);
    binds = chain(binds, crm.clone());
    binds.extend([text(company), text(&filters.from), text(&filters.to)]);
    binds = chain(binds, hotel);
    binds = chain(binds, crm);
    (kind, binds)
}

/// Candidates plan selection and binds, mirroring the retired adapter.
fn candidates_plan(
    scope: &CrmMarketingReportScope,
    filters: &MarketingAnalyticsFilters,
    start: i64,
    end: i64,
) -> (&'static str, Vec<Bind>) {
    let marketing = texts(scope.marketing_args(false));
    let kind = if marketing.is_empty() {
        CRM_RD_ANALYTICS_CANDIDATES
    } else {
        CRM_RD_ANALYTICS_CANDIDATES_ENFORCED
    };
    let sales_scope = &scope.sales;
    let binds = chain(
        marketing,
        vec![
            text(&sales_scope.company_id),
            opt(&sales_scope.branch_id),
            opt(&sales_scope.branch_id),
            opt(&sales_scope.department_id),
            opt(&sales_scope.department_id),
            opt(&filters.branch_id),
            opt(&filters.branch_id),
            Bind::Int(start),
            Bind::Int(end),
        ],
    );
    (kind, binds)
}

/// Touches plan selection and binds, mirroring the retired adapter.
fn touches_plan(scope: &CrmMarketingReportScope) -> (&'static str, Vec<Bind>) {
    let marketing = texts(scope.marketing_args(true));
    let kind = if marketing.is_empty() {
        CRM_RD_ANALYTICS_TOUCHES
    } else if scope.pms_read {
        CRM_RD_ANALYTICS_TOUCHES_ENFORCED
    } else {
        CRM_RD_ANALYTICS_TOUCHES_ENFORCED_PMS_DENIED
    };
    let mut binds = chain(marketing, vec![text(&scope.sales.company_id)]);
    binds = chain(binds, texts(scope.crm_args()));
    (kind, binds)
}

/// Qualification-events plan selection and binds.
fn qualification_plan(scope: &CrmMarketingReportScope, end: i64) -> (&'static str, Vec<Bind>) {
    let crm = texts(scope.crm_args());
    let kind = if crm.is_empty() {
        CRM_RD_ANALYTICS_QUALIFICATION_EVENTS
    } else {
        CRM_RD_ANALYTICS_QUALIFICATION_EVENTS_SCOPED
    };
    let mut binds = vec![text(&scope.sales.company_id), Bind::Int(end)];
    binds = chain(binds, crm);
    (kind, binds)
}

/// Posted-costs plan selection and binds, mirroring the retired adapter.
fn costs_plan(
    scope: &CrmMarketingReportScope,
    filters: &MarketingAnalyticsFilters,
) -> (&'static str, Vec<Bind>) {
    let marketing = texts(scope.marketing_args(false));
    let kind = if !scope.present {
        CRM_RD_ANALYTICS_COSTS
    } else if marketing.is_empty() {
        CRM_RD_ANALYTICS_COSTS_SHADOW
    } else {
        CRM_RD_ANALYTICS_COSTS_ENFORCED
    };
    let mut binds = chain(
        marketing,
        vec![
            text(&scope.sales.company_id),
            text(&filters.from),
            text(&filters.to),
        ],
    );
    if scope.present {
        binds.extend([
            opt(&scope.sales.branch_id),
            opt(&scope.sales.department_id),
            text(&scope.assignment_id),
            text(&scope.user_id),
            text(&scope.role),
        ]);
    }
    (kind, binds)
}

async fn serializable(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("CRM_MARKETING_REPORT_READ_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("CRM_MARKETING_REPORT_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Resolve the Bangkok date window exactly like the native `sales-crm`
/// report: absent dates default to the trailing 30 days ending today,
/// and impossible calendar dates are request-invalid.
async fn date_window(
    connection: &mut PgConnection,
    from: Option<String>,
    to: Option<String>,
    now: i64,
) -> Result<(String, String, i64, i64), Error> {
    let row = sqlx::query(
        "WITH wanted AS (
            SELECT coalesce($1::text, to_char(bangkok - interval '30 days','YYYY-MM-DD')) AS from_date,
                   coalesce($2::text, to_char(bangkok,'YYYY-MM-DD')) AS to_date
            FROM (SELECT to_timestamp($3::bigint::double precision / 1000) AT TIME ZONE 'Asia/Bangkok' AS bangkok) local_time
        ), dates AS (
            SELECT from_date, to_date,
                CASE WHEN pg_input_is_valid(from_date,'date') THEN
                    (extract(epoch FROM (from_date::date::timestamp AT TIME ZONE 'Asia/Bangkok')) * 1000)::bigint END AS start_at,
                CASE WHEN pg_input_is_valid(to_date,'date') THEN
                    (extract(epoch FROM ((to_date::date + 1)::timestamp AT TIME ZONE 'Asia/Bangkok')) * 1000)::bigint - 1 END AS end_at
            FROM wanted
        )
        SELECT * FROM dates",
    )
    .bind(from)
    .bind(to)
    .bind(now)
    .fetch_one(connection)
    .await?;
    let start = row.try_get::<Option<i64>, _>("start_at")?;
    let end = row.try_get::<Option<i64>, _>("end_at")?;
    let (Some(start), Some(end)) = (start, end) else {
        return Err(Error::Business(request_invalid()));
    };
    if start > end {
        return Err(Error::Business(BusinessError::invalid(
            "REPORT_DATE_RANGE",
            "The start date must not follow the end date.",
        )));
    }
    Ok((
        row.try_get("from_date")?,
        row.try_get("to_date")?,
        start,
        end,
    ))
}

fn non_empty(value: &Option<String>) -> Option<String> {
    value.clone().filter(|item| !item.is_empty())
}

fn revenue_amount(value: &str) -> Result<i64, Error> {
    value.trim().parse::<i64>().map_err(|_| {
        Error::from(PersistenceError::new(
            "CRM_MARKETING_REPORT_REVENUE_AMOUNT_INVALID",
        ))
    })
}

/// PostgreSQL marketing-attribution repository over the caller's
/// serializable unit. Composition supplies the scope and access facts;
/// this adapter only plans and executes the owner read families.
pub struct PgCrmMarketingReport<'a> {
    connection: &'a mut PgConnection,
    scope: CrmMarketingReportScope,
    start: i64,
    end: i64,
}

impl<'a> PgCrmMarketingReport<'a> {
    pub fn new(
        connection: &'a mut PgConnection,
        scope: CrmMarketingReportScope,
        start: i64,
        end: i64,
    ) -> Self {
        Self {
            connection,
            scope,
            start,
            end,
        }
    }

    async fn run(
        &mut self,
        kind: &str,
        binds: Vec<Bind>,
    ) -> Result<Vec<sqlx::postgres::PgRow>, Error> {
        let statement = read_statement(kind).ok_or_else(|| -> Error {
            PersistenceError::new("CRM_MARKETING_REPORT_KIND_UNAVAILABLE").into()
        })?;
        if statement.bind_count != binds.len() {
            return Err(PersistenceError::new("CRM_MARKETING_REPORT_BIND_COUNT_INVALID").into());
        }
        let sql = sql_with_dollar_binds(statement.sql);
        // Audited: `sql` is an allow-listed owner plan constant with only
        // its `?` placeholders renumbered; values bind separately.
        let mut query = sqlx::query(AssertSqlSafe(sql.as_str()));
        for bind in &binds {
            query = match bind {
                Bind::Text(value) => query.bind(value.clone()),
                Bind::Int(value) => query.bind(*value),
            };
        }
        Ok(query.fetch_all(&mut *self.connection).await?)
    }
}

impl MarketingAnalyticsRepository for PgCrmMarketingReport<'_> {
    type Error = Error;

    fn base_rows<'a>(
        &'a mut self,
        filters: &'a MarketingAnalyticsFilters,
    ) -> MarketingAnalyticsFuture<'a, Vec<MarketingLeadRow>, Self::Error> {
        Box::pin(async move {
            let (kind, binds) = base_rows_plan(&self.scope, filters);
            let mut leads = Vec::new();
            for row in self.run(kind, binds).await? {
                leads.push(MarketingLeadRow {
                    id: row.try_get("id")?,
                    stage: row.try_get("stage")?,
                });
            }
            Ok(leads)
        })
    }

    fn candidates<'a>(
        &'a mut self,
        filters: &'a MarketingAnalyticsFilters,
    ) -> MarketingAnalyticsFuture<'a, Vec<MarketingCandidateRow>, Self::Error> {
        Box::pin(async move {
            // Retired adapter parity: a present actor without marketing
            // history never fetches candidates.
            if self.scope.present && !self.scope.sales.access.marketing {
                return Ok(Vec::new());
            }
            let (kind, binds) = candidates_plan(&self.scope, filters, self.start, self.end);
            let mut candidates = Vec::new();
            for row in self.run(kind, binds).await? {
                let attribution: Option<String> = row.try_get("attribution_json")?;
                candidates.push(MarketingCandidateRow {
                    id: row.try_get("id")?,
                    crm_lead_id: row.try_get("crm_lead_id")?,
                    status: row.try_get("status")?,
                    attribution_json: attribution.and_then(|text| serde_json::from_str(&text).ok()),
                });
            }
            Ok(candidates)
        })
    }

    fn touches<'a>(
        &'a mut self,
        _filters: &'a MarketingAnalyticsFilters,
    ) -> MarketingAnalyticsFuture<'a, Vec<MarketingTouchRow>, Self::Error> {
        Box::pin(async move {
            let (kind, binds) = touches_plan(&self.scope);
            let mut touches = Vec::new();
            for row in self.run(kind, binds).await? {
                touches.push(MarketingTouchRow {
                    lead_id: row.try_get("lead_id")?,
                    campaign_id: row.try_get("campaign_id")?,
                    source_kind: row.try_get("source_kind")?,
                });
            }
            Ok(touches)
        })
    }

    fn qualification_lead_ids<'a>(
        &'a mut self,
        _filters: &'a MarketingAnalyticsFilters,
    ) -> MarketingAnalyticsFuture<'a, Vec<String>, Self::Error> {
        Box::pin(async move {
            let (kind, binds) = qualification_plan(&self.scope, self.end);
            let mut ids = Vec::new();
            for row in self.run(kind, binds).await? {
                ids.push(row.try_get::<String, _>("lead_id")?);
            }
            Ok(ids)
        })
    }

    fn costs<'a>(
        &'a mut self,
        filters: &'a MarketingAnalyticsFilters,
    ) -> MarketingAnalyticsFuture<'a, Vec<MarketingCostRow>, Self::Error> {
        Box::pin(async move {
            let (kind, binds) = costs_plan(&self.scope, filters);
            let mut costs = Vec::new();
            for row in self.run(kind, binds).await? {
                costs.push(MarketingCostRow {
                    campaign_id: row.try_get("campaign_id")?,
                    amount_minor: row.try_get("amount")?,
                });
            }
            Ok(costs)
        })
    }

    fn revenue<'a>(
        &'a mut self,
        filters: &'a MarketingAnalyticsFilters,
    ) -> MarketingAnalyticsFuture<'a, HashMap<String, i64>, Self::Error> {
        Box::pin(async move {
            let (kind, binds) = revenue_plan(&self.scope, filters);
            let mut revenue = HashMap::new();
            for row in self.run(kind, binds).await? {
                let lead_id: String = row.try_get("lead_id")?;
                let amount: String = row.try_get("amount")?;
                let amount = revenue_amount(&amount)?;
                revenue.insert(lead_id, amount);
            }
            Ok(revenue)
        })
    }
}

/// Owner-complete executor for `GET /reports/crm-marketing`, mirroring
/// the retired TypeScript route dispatch: the default `crm` kind is the
/// native sales-CRM report; `marketing` is the attribution report with
/// the retired report-access and filter-availability guards. Runs on
/// the caller's serializable unit; composition owns session, scope and
/// purchased-history resolution.
pub async fn read_crm_marketing_report(
    connection: &mut PgConnection,
    scope: &CrmMarketingReportScope,
    query: CrmMarketingReportQuery,
    now: i64,
) -> Result<Value, Error> {
    serializable(connection).await?;
    query.validate().map_err(Error::Business)?;
    match query.kind() {
        CrmMarketingReportKind::Crm => {
            let read = read_sales_report(connection, &scope.sales, query.sales_report_query(), now)
                .await?;
            Ok(read.report)
        }
        CrmMarketingReportKind::Marketing => {
            let access = &scope.sales.access;
            if scope.present && !access.marketing {
                return Err(Error::Business(scope_denied(
                    "REPORT_ACCESS_REQUIRED",
                    "The original current report authority and purchased history are required.",
                )));
            }
            let branch_id = non_empty(&query.branch_id);
            let property_id = non_empty(&query.property_id);
            let campaign_id = non_empty(&query.campaign_id);
            let owner_id = non_empty(&query.owner_id);
            if scope.present
                && (property_id.is_some() && !access.hotel || owner_id.is_some() && !access.crm)
            {
                return Err(Error::Business(scope_denied(
                    "REPORT_FILTER_UNAVAILABLE",
                    "That report filter is unavailable under current source access.",
                )));
            }
            if let (Some(requested), Some(current)) = (&branch_id, &scope.sales.branch_id)
                && requested != current
            {
                return Err(Error::Business(scope_denied(
                    "REPORT_SCOPE",
                    "Branch is outside your workspace.",
                )));
            }
            let (from, to, start, end) =
                date_window(connection, query.from.clone(), query.to.clone(), now).await?;
            let filters = MarketingAnalyticsFilters {
                from,
                to,
                branch_id,
                property_id,
                campaign_id,
                owner_id,
            };
            let domain_access = MarketingAnalyticsAccess {
                present: scope.present,
                crm: access.crm,
                costs: access.costs,
            };
            let mut repository = PgCrmMarketingReport::new(connection, scope.clone(), start, end);
            crm_marketing_analytics(domain_access, &filters, &mut repository).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::sales_report::{SalesReportAccess, SalesReportScope};

    fn access(crm: bool, marketing: bool, hotel: bool, sales_revenue: bool) -> SalesReportAccess {
        SalesReportAccess {
            crm,
            marketing,
            hotel,
            sales_revenue,
            hotel_revenue: hotel,
            costs: marketing,
            revision: "rev-1".to_owned(),
        }
    }

    fn report_scope(
        present: bool,
        enforced: bool,
        access: SalesReportAccess,
    ) -> CrmMarketingReportScope {
        CrmMarketingReportScope {
            sales: SalesReportScope {
                company_id: "company-1".to_owned(),
                branch_id: Some("branch-1".to_owned()),
                department_id: Some("dept-1".to_owned()),
                sales_orders: true,
                access,
            },
            present,
            enforced,
            assignment_id: "assignment-1".to_owned(),
            user_id: "user-1".to_owned(),
            role: "manager".to_owned(),
            pms_read: true,
            records_read: true,
            marketing_module: true,
        }
    }

    fn filters() -> MarketingAnalyticsFilters {
        MarketingAnalyticsFilters {
            from: "2026-11-01".to_owned(),
            to: "2026-11-30".to_owned(),
            branch_id: None,
            property_id: None,
            campaign_id: Some("camp-1".to_owned()),
            owner_id: None,
        }
    }

    fn assert_bound(kind: &str, binds: &[Bind]) {
        let statement = read_statement(kind).unwrap_or_else(|| panic!("{kind} registered"));
        assert_eq!(statement.bind_count, binds.len(), "{kind} bind parity");
    }

    fn assert_all_plans(scope: &CrmMarketingReportScope) {
        let f = filters();
        let (kind, binds) = base_rows_plan(scope, &f);
        assert_bound(kind, &binds);
        let (kind, binds) = revenue_plan(scope, &f);
        assert_bound(kind, &binds);
        let (kind, binds) = candidates_plan(scope, &f, 10, 20);
        assert_bound(kind, &binds);
        let (kind, binds) = touches_plan(scope);
        assert_bound(kind, &binds);
        let (kind, binds) = qualification_plan(scope, 20);
        assert_bound(kind, &binds);
        let (kind, binds) = costs_plan(scope, &f);
        assert_bound(kind, &binds);
    }

    #[test]
    fn legacy_unscoped_scope_uses_open_plans() {
        let scope = report_scope(false, false, access(false, false, false, false));
        assert_eq!(
            base_rows_plan(&scope, &filters()).0,
            CRM_RD_ANALYTICS_BASE_ROWS
        );
        assert_eq!(revenue_plan(&scope, &filters()).0, CRM_RD_ANALYTICS_REVENUE);
        assert_eq!(
            candidates_plan(&scope, &filters(), 0, 1).0,
            CRM_RD_ANALYTICS_CANDIDATES
        );
        assert_eq!(touches_plan(&scope).0, CRM_RD_ANALYTICS_TOUCHES);
        assert_eq!(costs_plan(&scope, &filters()).0, CRM_RD_ANALYTICS_COSTS);
        assert_all_plans(&scope);
    }

    #[test]
    fn shadow_scope_uses_shadow_plans() {
        let granted = report_scope(true, false, access(true, true, true, true));
        assert_eq!(
            base_rows_plan(&granted, &filters()).0,
            CRM_RD_ANALYTICS_BASE_ROWS_SHADOW
        );
        assert_eq!(
            revenue_plan(&granted, &filters()).0,
            CRM_RD_ANALYTICS_REVENUE_SHADOW
        );
        assert_eq!(
            costs_plan(&granted, &filters()).0,
            CRM_RD_ANALYTICS_COSTS_SHADOW
        );
        assert_all_plans(&granted);

        let denied = report_scope(true, false, access(true, true, false, true));
        assert_eq!(
            base_rows_plan(&denied, &filters()).0,
            CRM_RD_ANALYTICS_BASE_ROWS_SHADOW_HOTEL_DENIED
        );
        assert_eq!(
            revenue_plan(&denied, &filters()).0,
            CRM_RD_ANALYTICS_REVENUE_SHADOW_HOTEL_DENIED
        );
        assert_all_plans(&denied);
    }

    #[test]
    fn enforced_scope_uses_scoped_plans() {
        let scope = report_scope(true, true, access(true, true, true, true));
        assert_eq!(
            base_rows_plan(&scope, &filters()).0,
            CRM_RD_ANALYTICS_BASE_ROWS_SCOPED
        );
        assert_eq!(
            revenue_plan(&scope, &filters()).0,
            CRM_RD_ANALYTICS_REVENUE_SCOPED
        );
        assert_eq!(
            candidates_plan(&scope, &filters(), 0, 1).0,
            CRM_RD_ANALYTICS_CANDIDATES_ENFORCED
        );
        assert_eq!(touches_plan(&scope).0, CRM_RD_ANALYTICS_TOUCHES_ENFORCED);
        assert_eq!(
            qualification_plan(&scope, 1).0,
            CRM_RD_ANALYTICS_QUALIFICATION_EVENTS_SCOPED
        );
        assert_eq!(
            costs_plan(&scope, &filters()).0,
            CRM_RD_ANALYTICS_COSTS_ENFORCED
        );
        assert_all_plans(&scope);
    }

    #[test]
    fn enforced_denied_variants_keep_bind_parity() {
        // No PMS permission (hotel history cannot be granted without it).
        let mut scope = report_scope(true, true, access(true, true, false, true));
        scope.pms_read = false;
        assert_eq!(
            touches_plan(&scope).0,
            CRM_RD_ANALYTICS_TOUCHES_ENFORCED_PMS_DENIED
        );
        assert_all_plans(&scope);
        // No records/marketing module.
        let mut scope = report_scope(true, true, access(true, true, true, true));
        scope.marketing_module = false;
        assert_eq!(
            base_rows_plan(&scope, &filters()).0,
            CRM_RD_ANALYTICS_BASE_ROWS_SCOPED_RECORDS_DENIED
        );
        assert_all_plans(&scope);
        // Neither PMS nor records.
        let mut scope = report_scope(true, true, access(true, true, false, false));
        scope.pms_read = false;
        scope.records_read = false;
        assert_eq!(
            base_rows_plan(&scope, &filters()).0,
            CRM_RD_ANALYTICS_BASE_ROWS_SCOPED_RECORDS_DENIED_PMS_DENIED
        );
        assert_eq!(
            revenue_plan(&scope, &filters()).0,
            CRM_RD_ANALYTICS_REVENUE_SCOPED_SALES_DENIED_HOTEL_DENIED
        );
        assert_all_plans(&scope);
        // Hotel denied only.
        let scope = report_scope(true, true, access(true, true, false, true));
        assert_eq!(
            base_rows_plan(&scope, &filters()).0,
            CRM_RD_ANALYTICS_BASE_ROWS_SCOPED_HOTEL_DENIED
        );
        assert_eq!(
            revenue_plan(&scope, &filters()).0,
            CRM_RD_ANALYTICS_REVENUE_SCOPED_HOTEL_DENIED
        );
        assert_all_plans(&scope);
        // Sales revenue denied only.
        let scope = report_scope(true, true, access(true, true, true, false));
        assert_eq!(
            revenue_plan(&scope, &filters()).0,
            CRM_RD_ANALYTICS_REVENUE_SCOPED_SALES_DENIED
        );
        assert_all_plans(&scope);
    }

    #[test]
    fn revenue_amount_accepts_exact_i64_boundaries() {
        assert_eq!(revenue_amount("9223372036854775807").unwrap(), i64::MAX);
        assert_eq!(revenue_amount("-9223372036854775808").unwrap(), i64::MIN);
        assert_eq!(revenue_amount(" 42 ").unwrap(), 42);
        assert_eq!(revenue_amount("0").unwrap(), 0);
    }

    #[test]
    fn revenue_amount_rejects_overflow_and_malformed_without_rounding() {
        for value in ["9223372036854775808", "-9223372036854775809", "12.34", "", "  ", "abc"] {
            let error = revenue_amount(value).expect_err(value);
            assert!(
                matches!(error, PgTransactionError::Persistence(error) if error.code == "CRM_MARKETING_REPORT_REVENUE_AMOUNT_INVALID"),
                "{value}"
            );
        }
    }
}
