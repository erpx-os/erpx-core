//! Application queries and owner port for the native Talent executive
//! evidence-search and metric-row reads.
//!
//! SQL, connections and row mapping stay in the Postgres adapter; this
//! layer validates every wire fact and owns the enforced-mode session
//! gate. The database authority/history witnesses live inside the
//! adapter's owner unit, exactly as the retired TypeScript gate split
//! its session checks from the `talent_rd_metric_*` plan reads.

use crate::native_talent_evidence::application_native_talent_evidence::EvidenceRange;
use crate::native_talent_evidence::domain_native_talent_evidence::{
    EvidenceMetric, invalid, validate_id, validate_optional_scope,
};
use crate::native_talent_evidence::domain_native_talent_exec::{MetricBreakdown, metric_source_unavailable};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin, sync::Arc};

pub type TalentExecFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner port injected by composition. The reader executes the
/// owner-authored SELECTs (and, in enforced mode, the metric gate
/// witnesses) and returns complete rows; there is no TypeScript
/// preparation or execution behind this port.
pub trait TalentExecRead: Send + Sync {
    fn evidence_search<'a>(
        &'a self,
        query: &'a EvidenceSearchQuery,
    ) -> TalentExecFuture<'a, Vec<Value>>;
    fn metric_rows<'a>(&'a self, query: &'a MetricRowsQuery) -> TalentExecFuture<'a, MetricRows>;
}

/// Metric rows plus the retired plan identity (registry kind and the
/// exact positional bind tuple) the drilldown consumer forwards.
#[derive(Clone, Debug)]
pub struct MetricRows {
    pub rows: Vec<Value>,
    pub kind: String,
    pub values: Vec<Value>,
}

/// Pagination cursor, metric-shaped exactly as the evidence contract
/// validates it before the retired TypeScript read bound it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EvidenceCursor {
    Requisition { job_title: String, id: String },
    Application { updated_at: i64, id: String },
}

fn validate_gate(
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    actor_id: &str,
    assignment_id: Option<&str>,
    role: Option<&str>,
    enforced: bool,
) -> Result<(), BusinessError> {
    validate_id(actor_id)?;
    validate_optional_scope(Some(company_id))?;
    validate_optional_scope(branch_id)?;
    validate_optional_scope(department_id)?;
    if company_id.is_empty() {
        return Err(invalid());
    }
    if enforced {
        let assignment = assignment_id.ok_or_else(invalid)?;
        let role = role.ok_or_else(invalid)?;
        validate_optional_scope(Some(assignment))?;
        validate_optional_scope(Some(role))?;
        if assignment.is_empty() || role.is_empty() {
            return Err(invalid());
        }
    } else {
        if let Some(value) = assignment_id {
            validate_optional_scope(Some(value))?;
        }
        if let Some(value) = role {
            validate_optional_scope(Some(value))?;
        }
    }
    Ok(())
}

fn validate_range(
    metric: EvidenceMetric,
    range: Option<EvidenceRange>,
) -> Result<Option<EvidenceRange>, BusinessError> {
    if metric.requires_range() && range.is_none() {
        return Err(invalid());
    }
    Ok(range)
}

/// Evidence list search carrying only validated wire facts. `limit` is
/// the page size (1..=50 as the evidence contract bounds it); the owner
/// binds `limit + 1` exactly as the retired TypeScript read did.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EvidenceSearchQuery {
    pub metric: EvidenceMetric,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub actor_id: String,
    pub assignment_id: Option<String>,
    pub role: Option<String>,
    pub enforced: bool,
    pub session_ok: bool,
    pub search_query: Option<String>,
    pub cursor: Option<EvidenceCursor>,
    pub range: Option<EvidenceRange>,
    pub limit: i64,
}

#[allow(clippy::too_many_arguments)]
impl EvidenceSearchQuery {
    pub fn new(
        metric: EvidenceMetric,
        company_id: &str,
        branch_id: Option<&str>,
        department_id: Option<&str>,
        actor_id: &str,
        assignment_id: Option<&str>,
        role: Option<&str>,
        enforced: bool,
        session_ok: bool,
        search_query: Option<String>,
        cursor: Option<EvidenceCursor>,
        range: Option<EvidenceRange>,
        limit: i64,
    ) -> Result<Self, BusinessError> {
        validate_gate(
            company_id,
            branch_id,
            department_id,
            actor_id,
            assignment_id,
            role,
            enforced,
        )?;
        if search_query
            .as_ref()
            .is_some_and(|value| value.chars().count() > 100)
        {
            return Err(invalid());
        }
        match (&cursor, metric) {
            (
                Some(EvidenceCursor::Requisition { job_title, id }),
                EvidenceMetric::OpenRequisitions,
            ) => {
                if job_title.is_empty() || job_title.chars().count() > 160 {
                    return Err(invalid());
                }
                validate_id(id)?;
            }
            (
                Some(EvidenceCursor::Application { updated_at, id }),
                EvidenceMetric::ApplicationStageCounts,
            ) => {
                if *updated_at < 1 {
                    return Err(invalid());
                }
                validate_id(id)?;
            }
            (Some(_), _) => return Err(invalid()),
            (None, _) => {}
        }
        let range = validate_range(metric, range)?;
        if !(1..=50).contains(&limit) {
            return Err(invalid());
        }
        Ok(Self {
            metric,
            company_id: company_id.to_owned(),
            branch_id: branch_id.map(str::to_owned),
            department_id: department_id.map(str::to_owned),
            actor_id: actor_id.to_owned(),
            assignment_id: assignment_id.map(str::to_owned),
            role: role.map(str::to_owned),
            enforced,
            session_ok,
            search_query,
            cursor,
            range,
            limit,
        })
    }
}

/// Metric-row read carrying only validated wire facts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MetricRowsQuery {
    pub metric: EvidenceMetric,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub actor_id: String,
    pub assignment_id: Option<String>,
    pub role: Option<String>,
    pub enforced: bool,
    pub session_ok: bool,
    pub breakdown: MetricBreakdown,
    pub range: Option<EvidenceRange>,
}

#[allow(clippy::too_many_arguments)]
impl MetricRowsQuery {
    pub fn new(
        metric: EvidenceMetric,
        company_id: &str,
        branch_id: Option<&str>,
        department_id: Option<&str>,
        actor_id: &str,
        assignment_id: Option<&str>,
        role: Option<&str>,
        enforced: bool,
        session_ok: bool,
        breakdown: MetricBreakdown,
        range: Option<EvidenceRange>,
    ) -> Result<Self, BusinessError> {
        validate_gate(
            company_id,
            branch_id,
            department_id,
            actor_id,
            assignment_id,
            role,
            enforced,
        )?;
        let range = validate_range(metric, range)?;
        Ok(Self {
            metric,
            company_id: company_id.to_owned(),
            branch_id: branch_id.map(str::to_owned),
            department_id: department_id.map(str::to_owned),
            actor_id: actor_id.to_owned(),
            assignment_id: assignment_id.map(str::to_owned),
            role: role.map(str::to_owned),
            enforced,
            session_ok,
            breakdown,
            range,
        })
    }
}

#[derive(Clone)]
pub struct TalentExecHandler {
    reader: Arc<dyn TalentExecRead>,
}

impl TalentExecHandler {
    pub fn new(reader: Arc<dyn TalentExecRead>) -> Self {
        Self { reader }
    }

    pub fn evidence_search<'a>(
        &'a self,
        query: EvidenceSearchQuery,
    ) -> TalentExecFuture<'a, Vec<Value>> {
        let reader = self.reader.clone();
        Box::pin(async move {
            if query.enforced && !query.session_ok {
                return Err(metric_source_unavailable());
            }
            reader.evidence_search(&query).await
        })
    }

    pub fn metric_rows<'a>(&'a self, query: MetricRowsQuery) -> TalentExecFuture<'a, MetricRows> {
        let reader = self.reader.clone();
        Box::pin(async move {
            if query.enforced && !query.session_ok {
                return Err(metric_source_unavailable());
            }
            reader.metric_rows(&query).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_talent_evidence::domain_native_talent_exec::MetricBreakdown;

    #[derive(Clone)]
    struct Probe;

    impl TalentExecRead for Probe {
        fn evidence_search<'a>(
            &'a self,
            query: &'a EvidenceSearchQuery,
        ) -> TalentExecFuture<'a, Vec<Value>> {
            let id = query.company_id.clone();
            Box::pin(async move { Ok(vec![serde_json::json!({"id": id})]) })
        }

        fn metric_rows<'a>(
            &'a self,
            query: &'a MetricRowsQuery,
        ) -> TalentExecFuture<'a, MetricRows> {
            let company = query.company_id.clone();
            Box::pin(async move {
                Ok(MetricRows {
                    rows: vec![serde_json::json!({"label": company, "value": "1"})],
                    kind: "talent_rd_exec_metric_open_requisitions_open_default".into(),
                    values: vec![serde_json::json!(company)],
                })
            })
        }
    }

    fn search_query() -> EvidenceSearchQuery {
        EvidenceSearchQuery::new(
            EvidenceMetric::OpenRequisitions,
            "company-1",
            None,
            None,
            "user-1",
            Some("assignment-1"),
            Some("role-1"),
            true,
            true,
            Some("eng".into()),
            Some(EvidenceCursor::Requisition {
                job_title: "Engineer".into(),
                id: "req-1".into(),
            }),
            None,
            25,
        )
        .unwrap()
    }

    #[test]
    fn queries_validate_every_wire_fact_before_reaching_the_owner() {
        assert!(search_query().limit == 25);
        // Enforced mode requires the assignment binds.
        assert!(
            EvidenceSearchQuery::new(
                EvidenceMetric::OpenRequisitions,
                "company-1",
                None,
                None,
                "user-1",
                None,
                Some("role-1"),
                true,
                true,
                None,
                None,
                None,
                25,
            )
            .is_err()
        );
        // Page size is bounded by the evidence contract.
        assert!(
            EvidenceSearchQuery::new(
                EvidenceMetric::OpenRequisitions,
                "company-1",
                None,
                None,
                "user-1",
                None,
                None,
                false,
                false,
                None,
                None,
                None,
                51,
            )
            .is_err()
        );
        // Cursor shape must match the metric.
        assert!(
            EvidenceSearchQuery::new(
                EvidenceMetric::OpenRequisitions,
                "company-1",
                None,
                None,
                "user-1",
                None,
                None,
                false,
                false,
                None,
                Some(EvidenceCursor::Application {
                    updated_at: 1,
                    id: "app-1".into(),
                }),
                None,
                25,
            )
            .is_err()
        );
        // The application metric requires its update window.
        assert!(
            EvidenceSearchQuery::new(
                EvidenceMetric::ApplicationStageCounts,
                "company-1",
                None,
                None,
                "user-1",
                None,
                None,
                false,
                false,
                None,
                None,
                None,
                25,
            )
            .is_err()
        );
        assert!(
            MetricRowsQuery::new(
                EvidenceMetric::ApplicationStageCounts,
                "company-1",
                None,
                None,
                "user-1",
                None,
                None,
                false,
                false,
                MetricBreakdown::Branch,
                Some(EvidenceRange {
                    from: 1,
                    to_exclusive: 2,
                }),
            )
            .is_ok()
        );
    }

    #[tokio::test]
    async fn handler_refuses_enforced_sessions_without_module_or_reviewer_facts() {
        let handler = TalentExecHandler::new(Arc::new(Probe));
        let mut denied = search_query();
        denied.session_ok = false;
        let error = handler.evidence_search(denied).await.unwrap_err();
        assert_eq!(error.code, "METRIC_SOURCE_UNAVAILABLE");
        let rows = handler.evidence_search(search_query()).await.unwrap();
        assert_eq!(rows[0]["id"], "company-1");
        let metric = MetricRowsQuery::new(
            EvidenceMetric::OpenRequisitions,
            "company-1",
            None,
            None,
            "user-1",
            Some("assignment-1"),
            Some("role-1"),
            true,
            true,
            MetricBreakdown::Default,
            None,
        )
        .unwrap();
        let result = handler.metric_rows(metric).await.unwrap();
        assert_eq!(result.rows[0]["value"], "1");
        assert!(result.kind.starts_with("talent_rd_exec_metric_"));
    }
}
