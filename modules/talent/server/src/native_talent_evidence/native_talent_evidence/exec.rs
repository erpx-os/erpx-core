//! sqlx/Postgres execution of the native Talent executive
//! evidence-search and metric-row reads.
//!
//! In enforced mode the reader first evaluates the two metric gate
//! witnesses (`talent_rd_metric_authority`, then
//! `talent_rd_metric_history`) inside the same owner unit, mirroring
//! the retired TypeScript gate order, then executes the selected
//! owner variant. Non-enforced modes execute the open variant only.
//! Every statement is a domain const; only validated wire facts bind.

use crate::native_talent_evidence::native_talent_evidence::postgres::PgTalentEvidenceRead;
use crate::native_talent_evidence::application_native_talent_evidence::EvidenceRange;
use crate::native_talent_evidence::application_native_talent_exec::{
    EvidenceCursor, EvidenceSearchQuery, MetricRows, MetricRowsQuery, TalentExecFuture,
    TalentExecRead,
};
use crate::native_talent_evidence::domain_native_talent_evidence::{EvidenceMetric, unavailable};
use crate::native_talent_evidence::domain_native_talent_exec::{
    RD_METRIC_AUTHORITY_SQL, RD_METRIC_HISTORY_SQL, evidence_variant, metric_source_unavailable,
    metric_variant,
};
use erpx_platform_runtime_server::public::postgres::{
    PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{AssertSqlSafe, Row};

type Error = PgTransactionError<BusinessError>;

fn unavailable_error() -> Error {
    unavailable().into()
}

#[derive(Clone)]
enum Bind {
    Text(String),
    OptText(Option<String>),
    Int(i64),
}

impl Bind {
    fn value(&self) -> Value {
        match self {
            Bind::Text(value) => Value::String(value.clone()),
            Bind::OptText(Some(value)) => Value::String(value.clone()),
            Bind::OptText(None) => Value::Null,
            Bind::Int(value) => serde_json::json!(value),
        }
    }
}

fn gate_binds(
    enforced: bool,
    assignment: &Option<String>,
    actor: &str,
    role: &Option<String>,
) -> Vec<Bind> {
    if !enforced {
        return Vec::new();
    }
    let assignment = assignment.clone().unwrap_or_default();
    let role = role.clone().unwrap_or_default();
    vec![
        Bind::Text(assignment.clone()),
        Bind::Text(actor.to_owned()),
        Bind::Text(role.clone()),
        Bind::Text(assignment),
        Bind::Text(actor.to_owned()),
        Bind::Text(role),
    ]
}

fn scope_binds(company: &str, branch: &Option<String>, department: &Option<String>) -> Vec<Bind> {
    vec![
        Bind::Text(company.to_owned()),
        Bind::OptText(branch.clone()),
        Bind::OptText(branch.clone()),
        Bind::OptText(department.clone()),
        Bind::OptText(department.clone()),
    ]
}

fn range_binds(range: Option<EvidenceRange>) -> Vec<Bind> {
    match range {
        Some(range) => vec![Bind::Int(range.from), Bind::Int(range.to_exclusive)],
        None => Vec::new(),
    }
}

fn search_binds(query: &EvidenceSearchQuery) -> Vec<Bind> {
    let mut binds = gate_binds(
        query.enforced,
        &query.assignment_id,
        &query.actor_id,
        &query.role,
    );
    binds.extend(scope_binds(
        &query.company_id,
        &query.branch_id,
        &query.department_id,
    ));
    match query.metric {
        EvidenceMetric::OpenRequisitions => {
            if let Some(text) = &query.search_query {
                binds.extend([
                    Bind::Text(text.clone()),
                    Bind::Text(text.clone()),
                    Bind::Text(text.clone()),
                ]);
            }
            if let Some(EvidenceCursor::Requisition { job_title, id }) = &query.cursor {
                binds.extend([
                    Bind::Text(job_title.clone()),
                    Bind::Text(job_title.clone()),
                    Bind::Text(id.clone()),
                ]);
            }
        }
        EvidenceMetric::ApplicationStageCounts => {
            binds.extend(range_binds(query.range));
            if let Some(text) = &query.search_query {
                binds.extend([
                    Bind::Text(text.clone()),
                    Bind::Text(text.clone()),
                    Bind::Text(text.clone()),
                ]);
            }
            if let Some(EvidenceCursor::Application { updated_at, id }) = &query.cursor {
                binds.extend([
                    Bind::Int(*updated_at),
                    Bind::Int(*updated_at),
                    Bind::Text(id.clone()),
                ]);
            }
        }
    }
    binds.push(Bind::Int(query.limit + 1));
    binds
}

fn metric_binds(query: &MetricRowsQuery) -> Vec<Bind> {
    let mut binds = gate_binds(
        query.enforced,
        &query.assignment_id,
        &query.actor_id,
        &query.role,
    );
    binds.extend(scope_binds(
        &query.company_id,
        &query.branch_id,
        &query.department_id,
    ));
    if query.metric == EvidenceMetric::ApplicationStageCounts {
        binds.extend(range_binds(query.range));
    }
    binds
}

struct Authority<'a> {
    assignment: &'a Option<String>,
    actor: &'a str,
    role: &'a Option<String>,
}

async fn require_metric_gate(
    connection: &mut sqlx::PgConnection,
    metric: EvidenceMetric,
    company: &str,
    branch: &Option<String>,
    department: &Option<String>,
    authority: Authority<'_>,
) -> Result<(), Error> {
    if authority
        .assignment
        .as_deref()
        .is_none_or(|value| value.is_empty())
        || authority
            .role
            .as_deref()
            .is_none_or(|value| value.is_empty())
        || authority.actor.is_empty()
    {
        return Err(metric_source_unavailable().into());
    }
    let allowed = sqlx::query_scalar::<_, bool>(RD_METRIC_AUTHORITY_SQL)
        .bind(authority.assignment.clone().unwrap_or_default())
        .bind(authority.actor.to_owned())
        .bind(authority.role.clone().unwrap_or_default())
        .bind(authority.assignment.clone().unwrap_or_default())
        .bind(authority.actor.to_owned())
        .bind(authority.role.clone().unwrap_or_default())
        .bind(company.to_owned())
        .bind(branch.clone())
        .bind(department.clone())
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable_error())?;
    if !allowed {
        return Err(metric_source_unavailable().into());
    }
    let row = sqlx::query(RD_METRIC_HISTORY_SQL)
        .bind(company.to_owned())
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable_error())?;
    let purchased = match metric {
        EvidenceMetric::OpenRequisitions => row.try_get::<bool, _>("positions_history"),
        EvidenceMetric::ApplicationStageCounts => row.try_get::<bool, _>("applications_history"),
    }
    .map_err(|_| unavailable_error())?;
    if !purchased {
        return Err(metric_source_unavailable().into());
    }
    Ok(())
}

async fn run_variant(
    connection: &mut sqlx::PgConnection,
    sql: &'static str,
    binds: Vec<Bind>,
) -> Result<Vec<Value>, Error> {
    let wrapped = format!("SELECT row_to_json(x)::text AS row_json FROM ({sql}) x");
    let mut query = sqlx::query_scalar::<_, Option<String>>(AssertSqlSafe(wrapped));
    for bind in binds {
        query = match bind {
            Bind::Text(value) => query.bind(value),
            Bind::OptText(value) => query.bind(value),
            Bind::Int(value) => query.bind(value),
        };
    }
    let texts = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable_error())?;
    let mut rows = Vec::with_capacity(texts.len());
    for text in texts {
        let text = text.ok_or_else(unavailable_error)?;
        rows.push(serde_json::from_str(&text).map_err(|_| unavailable_error())?);
    }
    Ok(rows)
}

impl TalentExecRead for PgTalentEvidenceRead {
    fn evidence_search<'a>(
        &'a self,
        query: &'a EvidenceSearchQuery,
    ) -> TalentExecFuture<'a, Vec<Value>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let query = query.clone();
        Box::pin(async move {
            let binds = search_binds(&query);
            let (_, sql) = evidence_variant(
                query.metric,
                query.enforced,
                query.search_query.is_some(),
                query.cursor.is_some(),
            );
            let (metric, company, branch, department, assignment, actor, role, enforced) = (
                query.metric,
                query.company_id.clone(),
                query.branch_id.clone(),
                query.department_id.clone(),
                query.assignment_id.clone(),
                query.actor_id.clone(),
                query.role.clone(),
                query.enforced,
            );
            let result = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let binds = binds.clone();
                    let company = company.clone();
                    let branch = branch.clone();
                    let department = department.clone();
                    let assignment = assignment.clone();
                    let actor = actor.clone();
                    let role = role.clone();
                    Box::pin(async move {
                        require_metric_gate(
                            connection,
                            metric,
                            &company,
                            &branch,
                            &department,
                            Authority {
                                assignment: &assignment,
                                actor: &actor,
                                role: &role,
                            },
                        )
                        .await?;
                        run_variant(connection, sql, binds).await
                    })
                })
                .await;
            match result {
                Ok(rows) => Ok(rows),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(unavailable()),
            }
        })
    }

    fn metric_rows<'a>(&'a self, query: &'a MetricRowsQuery) -> TalentExecFuture<'a, MetricRows> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let query = query.clone();
        Box::pin(async move {
            let binds = metric_binds(&query);
            let values: Vec<Value> = binds.iter().map(Bind::value).collect();
            let (kind, sql) = metric_variant(query.metric, query.enforced, query.breakdown);
            let (metric, company, branch, department, assignment, actor, role, enforced) = (
                query.metric,
                query.company_id.clone(),
                query.branch_id.clone(),
                query.department_id.clone(),
                query.assignment_id.clone(),
                query.actor_id.clone(),
                query.role.clone(),
                query.enforced,
            );
            let result = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let binds = binds.clone();
                    let company = company.clone();
                    let branch = branch.clone();
                    let department = department.clone();
                    let assignment = assignment.clone();
                    let actor = actor.clone();
                    let role = role.clone();
                    Box::pin(async move {
                        require_metric_gate(
                            connection,
                            metric,
                            &company,
                            &branch,
                            &department,
                            Authority {
                                assignment: &assignment,
                                actor: &actor,
                                role: &role,
                            },
                        )
                        .await?;
                        run_variant(connection, sql, binds).await
                    })
                })
                .await;
            match result {
                Ok(rows) => Ok(MetricRows {
                    rows,
                    kind: kind.to_owned(),
                    values,
                }),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(unavailable()),
            }
        })
    }
}
