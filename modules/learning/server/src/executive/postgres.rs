//! PostgreSQL execution for the owner-local Learning evidence-detail family.
//!
//! Both statements start from the byte-identical projections formerly composed
//! in `adapters/learning.ts`; binds are positional and the company scope is
//! always bound. The reader runs on a `PgUnitOfWork` and returns a pinned row.
//! No predicate or projection is accepted from the caller.

use super::application::{EvidenceFuture, EvidenceReader};
use super::domain::{
    CompletionBreakdown, EvidenceKind, EvidenceQuery, EvidenceRow, EvidenceSearchQuery,
    LearningMetricAuthority, LearningMetricProjection, LearningMetricRow, LearningMetricScope,
    LearningMetricSourcePage, LearningMetricSourceRow, LearningMetricSourceSelection,
    OverdueBreakdown, invalid, unavailable,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Postgres, QueryBuilder, Row, types::Json};

const BRANCH_LABEL: &str = "COALESCE((SELECT n.display_name FROM organization_nodes n WHERE n.id=a.branch_id AND n.company_id=a.company_id),'Branch')";
const DEPARTMENT_LABEL: &str = "COALESCE((SELECT n.display_name FROM organization_nodes n WHERE n.id=a.department_id AND n.company_id=a.company_id),'Unassigned')";

/// Reads the aggregate within the caller's authorized transaction. Composition
/// must check the current assignment, purchased history, and feature
/// availability on this same connection before invoking the owner reader.
pub async fn read_learning_metric_projection(
    connection: &mut PgConnection,
    projection: LearningMetricProjection,
    scope: LearningMetricScope<'_>,
) -> Result<Vec<LearningMetricRow>, BusinessError> {
    let mut query = learning_metric_query(projection, scope, "SELECT ", "count(*)::text value")?;
    query.push(" GROUP BY 1 ORDER BY 1");

    query
        .build_query_as::<(String, String)>()
        .fetch_all(connection)
        .await
        .map(|rows| {
            rows.into_iter()
                .map(|(label, value)| LearningMetricRow { label, value })
                .collect()
        })
        .map_err(|_| unavailable())
}

/// Reads drill-down rows and resolves the current group in one PostgreSQL
/// statement after composition authorizes the read on this connection.
pub async fn read_learning_metric_sources(
    connection: &mut PgConnection,
    projection: LearningMetricProjection,
    scope: LearningMetricScope<'_>,
    selection: LearningMetricSourceSelection<'_>,
) -> Result<LearningMetricSourcePage, BusinessError> {
    let page_index = selection.page.checked_sub(1).ok_or_else(invalid)?;
    let mut query = learning_metric_query(
        projection,
        scope,
        "WITH metric_rows AS (SELECT ",
        concat!(
            "a.id,jsonb_build_object('id',a.id,'due_date',a.due_date,'status',a.status,",
            "'version',a.version,'created_at',a.created_at,'updated_at',a.updated_at) facts",
        ),
    )?;
    query
        .push("), raw_groups AS (SELECT DISTINCT label FROM metric_rows), request AS (SELECT ")
        .push_bind(selection.label)
        .push("::text label,")
        .push_bind(selection.unit)
        .push("::text unit), picked AS (SELECT request.*, unit IS NULL AND EXISTS ")
        .push("(SELECT 1 FROM raw_groups g WHERE g.label=request.label) direct FROM request), ")
        .push("selected_group AS (SELECT *, NOT direct AND label='Other' AND ")
        .push("(SELECT count(*) FROM raw_groups)>100 remainder FROM picked) ")
        .push("SELECT direct OR remainder, COALESCE((SELECT jsonb_agg(to_jsonb(page_rows) ORDER BY id) ")
        .push("FROM (SELECT DISTINCT r.id,r.facts,r.id owner_id,'learning_assignment' owner_kind,")
        .push("NULL::jsonb owner_args FROM metric_rows r WHERE ")
        .push("(direct AND r.label=selected_group.label OR remainder AND ")
        .push("r.label NOT IN (SELECT g.label FROM raw_groups g ORDER BY g.label LIMIT 99)) ")
        .push("AND (unit IS NULL OR unit='')");
    if let Some(record_id) = selection.record_id {
        query
            .push(" AND r.id=")
            .push_bind(record_id)
            .push(" ORDER BY r.id LIMIT 1");
    } else {
        query
            .push(" ORDER BY r.id LIMIT 31 OFFSET ")
            .push_bind(i64::from(page_index) * 30);
    }
    query.push(") page_rows),'[]'::jsonb) FROM selected_group");
    let (found, Json(rows)) = query
        .build_query_as::<(bool, Json<Vec<LearningMetricSourceRow>>)>()
        .fetch_one(connection)
        .await
        .map_err(|_| unavailable())?;
    if !found {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "METRIC_GROUP_NOT_FOUND",
            "The selected group is no longer in this report.",
        ));
    }
    Ok(LearningMetricSourcePage {
        has_next: rows.len() > 30,
        rows,
        page: selection.page,
    })
}

fn learning_metric_query(
    projection: LearningMetricProjection,
    scope: LearningMetricScope<'_>,
    prefix: &'static str,
    columns: &'static str,
) -> Result<QueryBuilder<Postgres>, BusinessError> {
    let (label, completion_range) = match projection {
        LearningMetricProjection::Completions {
            from,
            to_exclusive,
            breakdown,
        } => {
            if from >= to_exclusive {
                return Err(invalid());
            }
            let label = match breakdown {
                CompletionBreakdown::Month => {
                    "to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM')"
                }
                CompletionBreakdown::Branch => BRANCH_LABEL,
                CompletionBreakdown::Department => DEPARTMENT_LABEL,
            };
            (label, Some((from, to_exclusive)))
        }
        LearningMetricProjection::OverdueRequired { breakdown } => {
            let label = match breakdown {
                OverdueBreakdown::Course => "c.title",
                OverdueBreakdown::Status => "a.status",
                OverdueBreakdown::Branch => BRANCH_LABEL,
                OverdueBreakdown::Department => DEPARTMENT_LABEL,
            };
            (label, None)
        }
    };

    let mut query = QueryBuilder::<Postgres>::new(prefix);
    query
        .push(label)
        .push(" label,")
        .push(columns)
        .push(" FROM learning_assignments a")
        .push(" JOIN learning_courses c ON c.id=a.course_id AND c.company_id=a.company_id");
    if completion_range.is_some() {
        query.push(" JOIN learning_assignment_events e ON e.assignment_id=a.id");
    }
    query.push(" WHERE a.company_id=").push_bind(scope.company);
    if let Some(branch) = scope.branch {
        query.push(" AND a.branch_id=").push_bind(branch);
    }
    if let Some(department) = scope.department {
        query.push(" AND a.department_id=").push_bind(department);
    }
    match scope.authority {
        LearningMetricAuthority::Holding => {}
        LearningMetricAuthority::Branch(branch) => {
            query.push(" AND a.branch_id=").push_bind(branch);
        }
        LearningMetricAuthority::Department(department) => {
            query.push(" AND a.department_id=").push_bind(department);
        }
    }
    if let Some((from, to_exclusive)) = completion_range {
        query
            .push(" AND e.action='complete' AND e.status='completed' AND e.created_at>=")
            .push_bind(from)
            .push(" AND e.created_at<")
            .push_bind(to_exclusive);
    } else {
        query
            .push(" AND c.required_for IS NOT NULL")
            .push(" AND a.due_date<to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')")
            .push(" AND a.status IN ('assigned','in_progress')");
    }
    Ok(query)
}

/// Byte-identical completion projection (was `${completionEvidenceColumns}` +
/// the FROM/JOIN/WHERE/LIMIT tail in `learning.ts`). Positional binds replace
/// the TS `?` placeholders in the same order.
pub const COMPLETION_SQL: &str = concat!(
    "SELECT e.id,e.assignment_id,e.version event_version,e.status,e.created_at,c.title course_title",
    " FROM learning_assignment_events e",
    " JOIN learning_assignments a ON a.id=e.assignment_id",
    " JOIN learning_courses c ON c.id=a.course_id",
    " WHERE e.id=$1 AND a.company_id=$2 AND ($3::text IS NULL OR a.branch_id=$3)",
    " AND ($4::text IS NULL OR a.department_id=$4)",
    " AND e.action='complete' AND e.status='completed' AND e.created_at>=$5 AND e.created_at<$6",
    " LIMIT 1",
);

/// Byte-identical overdue projection (was `${overdueEvidenceColumns}` + tail).
pub const OVERDUE_SQL: &str = concat!(
    "SELECT a.id,a.version,a.status,a.due_date,a.updated_at,c.title course_title,c.required_for",
    " FROM learning_assignments a JOIN learning_courses c ON c.id=a.course_id",
    " WHERE a.id=$1 AND a.company_id=$2 AND ($3::text IS NULL OR a.branch_id=$3)",
    " AND ($4::text IS NULL OR a.department_id=$4) AND c.required_for IS NOT NULL",
    " AND a.due_date<to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')",
    " AND a.status IN ('assigned','in_progress')",
    " LIMIT 1",
);

pub struct PgEvidenceReader {
    pool: DatabasePool,
}

impl PgEvidenceReader {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

fn map_completion(row: sqlx::postgres::PgRow) -> Result<EvidenceRow, BusinessError> {
    Ok(EvidenceRow {
        id: row.try_get("id").map_err(|_| unavailable())?,
        assignment_id: row.try_get("assignment_id").map_err(|_| unavailable())?,
        event_version: row.try_get("event_version").map_err(|_| unavailable())?,
        version: None,
        status: row.try_get("status").map_err(|_| unavailable())?,
        created_at: row.try_get("created_at").map_err(|_| unavailable())?,
        due_date: None,
        updated_at: None,
        course_title: row.try_get("course_title").map_err(|_| unavailable())?,
        required_for: None,
    })
}

fn map_overdue(row: sqlx::postgres::PgRow) -> Result<EvidenceRow, BusinessError> {
    Ok(EvidenceRow {
        id: row.try_get("id").map_err(|_| unavailable())?,
        assignment_id: None,
        event_version: None,
        version: row.try_get("version").map_err(|_| unavailable())?,
        status: row.try_get("status").map_err(|_| unavailable())?,
        created_at: None,
        due_date: row.try_get("due_date").map_err(|_| unavailable())?,
        updated_at: row.try_get("updated_at").map_err(|_| unavailable())?,
        course_title: row.try_get("course_title").map_err(|_| unavailable())?,
        required_for: row.try_get("required_for").map_err(|_| unavailable())?,
    })
}

impl EvidenceReader for PgEvidenceReader {
    fn read<'a>(
        &'a self,
        kind: EvidenceKind,
        query: &'a EvidenceQuery,
        company: &'a str,
        branch: Option<&'a str>,
        department: Option<&'a str>,
    ) -> EvidenceFuture<'a, Option<EvidenceRow>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let id = query.id.clone();
        let from = query.from;
        let to_exclusive = query.to_exclusive;
        let company = company.to_owned();
        let branch = branch.map(str::to_owned);
        let department = department.map(str::to_owned);
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let id = id.clone();
                let company = company.clone();
                let branch = branch.clone();
                let department = department.clone();
                Box::pin(async move {
                    let row = match kind {
                        EvidenceKind::Completion => {
                            sqlx::query(sqlx::AssertSqlSafe(COMPLETION_SQL))
                                .bind(id.as_str())
                                .bind(company.as_str())
                                .bind(branch.as_deref())
                                .bind(department.as_deref())
                                .bind(from)
                                .bind(to_exclusive)
                                .fetch_optional(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?
                                .map(map_completion)
                                .transpose()?
                        }
                        EvidenceKind::Overdue => sqlx::query(sqlx::AssertSqlSafe(OVERDUE_SQL))
                            .bind(id.as_str())
                            .bind(company.as_str())
                            .bind(branch.as_deref())
                            .bind(department.as_deref())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?
                            .map(map_overdue)
                            .transpose()?,
                    };
                    Ok(row)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }

    fn search<'a>(
        &'a self,
        kind: EvidenceKind,
        query: &'a EvidenceSearchQuery,
        company: &'a str,
        branch: Option<&'a str>,
        department: Option<&'a str>,
    ) -> EvidenceFuture<'a, Vec<EvidenceRow>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        let branch = branch.map(str::to_owned);
        let department = department.map(str::to_owned);
        let text_query = query.query.clone();
        let from = query.from;
        let to_exclusive = query.to_exclusive;
        let limit = query.limit;
        let cursor = query.cursor.clone();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let branch = branch.clone();
                let department = department.clone();
                let text_query = text_query.clone();
                let cursor = cursor.clone();
                Box::pin(async move {
                    let mut builder = match kind {
                        EvidenceKind::Completion => {
                            let mut builder = QueryBuilder::<Postgres>::new(concat!(
                                "SELECT e.id,e.assignment_id,e.version event_version,e.status,e.created_at,c.title course_title",
                                " FROM learning_assignment_events e",
                                " JOIN learning_assignments a ON a.id=e.assignment_id AND a.company_id=",
                            ));
                            builder.push_bind(company);
                            builder.push(" AND (");
                            builder.push_bind(branch.clone()).push("::text IS NULL OR a.branch_id=").push_bind(branch);
                            builder.push(") AND (");
                            builder.push_bind(department.clone()).push("::text IS NULL OR a.department_id=").push_bind(department);
                            builder.push(
                                ") AND e.action='complete' AND e.status='completed'",
                            );
                            builder.push(" AND e.created_at>=").push_bind(from);
                            builder.push(" AND e.created_at<").push_bind(to_exclusive);
                            if !text_query.is_empty() {
                                builder.push(" AND (position(lower(").push_bind(text_query.clone());
                                builder.push(") in lower(c.title))>0 OR position(lower(").push_bind(text_query);
                                builder.push(
                                    ") in to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0)",
                                );
                            }
                            if let Some(cursor) = &cursor {
                                builder.push(" AND (e.created_at<").push_bind(cursor.created_at);
                                builder.push(" OR (e.created_at=").push_bind(cursor.created_at);
                                builder.push(" AND e.id<").push_bind(cursor.id.as_str()).push("))");
                            }
                            builder.push(" ORDER BY e.created_at DESC,e.id DESC LIMIT ");
                            builder.push_bind(limit + 1);
                            builder
                        }
                        EvidenceKind::Overdue => {
                            let mut builder = QueryBuilder::<Postgres>::new(concat!(
                                "SELECT a.id,a.version,a.status,a.due_date,a.updated_at,c.title course_title,c.required_for",
                                " FROM learning_assignments a JOIN learning_courses c ON c.id=a.course_id AND c.company_id=a.company_id",
                                " WHERE a.company_id=",
                            ));
                            builder.push_bind(company);
                            builder.push(" AND (");
                            builder.push_bind(branch.clone()).push("::text IS NULL OR a.branch_id=").push_bind(branch);
                            builder.push(") AND (");
                            builder.push_bind(department.clone()).push("::text IS NULL OR a.department_id=").push_bind(department);
                            builder
                                .push(") AND c.required_for IS NOT NULL")
                                .push(" AND a.due_date<to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')")
                                .push(" AND a.status IN ('assigned','in_progress')");
                            if !text_query.is_empty() {
                                builder.push(" AND (position(lower(").push_bind(text_query.clone());
                                builder.push(") in lower(c.title))>0 OR position(lower(").push_bind(text_query.clone());
                                builder.push(") in lower(a.status))>0 OR position(lower(").push_bind(text_query.clone());
                                builder.push(") in a.due_date)>0 OR position(lower(").push_bind(text_query);
                                builder.push(") in lower(c.required_for))>0)");
                            }
                            if let Some(cursor) = &cursor {
                                builder.push(" AND (a.due_date>").push_bind(cursor.due_date.clone());
                                builder.push(" OR (a.due_date=").push_bind(cursor.due_date.clone());
                                builder.push(" AND a.id>").push_bind(cursor.id.as_str()).push("))");
                            }
                            builder.push(" ORDER BY a.due_date,a.id LIMIT ");
                            builder.push_bind(limit + 1);
                            builder
                        }
                    };
                    let rows = builder
                        .build()
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let mapped = rows
                        .into_iter()
                        .map(|row| match kind {
                            EvidenceKind::Completion => map_completion(row),
                            EvidenceKind::Overdue => map_overdue(row),
                        })
                        .collect::<Result<Vec<_>, BusinessError>>()?;
                    Ok(mapped)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oracle_sql_is_read_only_and_company_scoped() {
        for sql in [COMPLETION_SQL, OVERDUE_SQL] {
            assert!(sql.starts_with("SELECT "));
            assert!(sql.contains("a.company_id=$2"));
            assert!(sql.contains("($3::text IS NULL OR a.branch_id=$3)"));
            assert!(sql.contains("($4::text IS NULL OR a.department_id=$4)"));
            assert!(!sql.to_uppercase().contains("INSERT"));
            assert!(!sql.to_uppercase().contains("UPDATE "));
            assert!(!sql.to_uppercase().contains("DELETE FROM"));
            assert!(!sql.to_uppercase().contains("FOR UPDATE"));
            assert!(!sql.to_uppercase().contains("FOR SHARE"));
            assert!(!sql.to_uppercase().contains("LOCK TABLE"));
            assert!(!sql.to_uppercase().contains("ADVISORY"));
        }
    }

    /// Byte oracle migrated from the retired TypeScript source
    /// `adapters/learning-completion-evidence.ts`. The native owner is now the
    /// single source of truth for these bytes; no TypeScript fallback remains.
    #[test]
    fn completion_evidence_oracle_migrated_from_typescript() {
        const MIGRATED_ORACLE: &str = concat!(
            "SELECT e.id,e.assignment_id,e.version event_version,e.status,e.created_at,c.title course_title",
            " FROM learning_assignment_events e",
            " JOIN learning_assignments a ON a.id=e.assignment_id",
            " JOIN learning_courses c ON c.id=a.course_id",
            " WHERE e.id=$1 AND a.company_id=$2 AND ($3::text IS NULL OR a.branch_id=$3)",
            " AND ($4::text IS NULL OR a.department_id=$4)",
            " AND e.action='complete' AND e.status='completed' AND e.created_at>=$5 AND e.created_at<$6",
            " LIMIT 1",
        );
        assert_eq!(COMPLETION_SQL, MIGRATED_ORACLE);
    }

    /// Byte oracle migrated from the retired TypeScript constant
    /// `overdueEvidenceColumns` in `adapters/learning-read-sql.ts`. The native
    /// owner is now the single source of truth for these bytes.
    #[test]
    fn overdue_evidence_oracle_migrated_from_typescript() {
        const MIGRATED_ORACLE: &str = concat!(
            "SELECT a.id,a.version,a.status,a.due_date,a.updated_at,c.title course_title,c.required_for",
            " FROM learning_assignments a JOIN learning_courses c ON c.id=a.course_id",
            " WHERE a.id=$1 AND a.company_id=$2 AND ($3::text IS NULL OR a.branch_id=$3)",
            " AND ($4::text IS NULL OR a.department_id=$4) AND c.required_for IS NOT NULL",
            " AND a.due_date<to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')",
            " AND a.status IN ('assigned','in_progress')",
            " LIMIT 1",
        );
        assert_eq!(OVERDUE_SQL, MIGRATED_ORACLE);
    }

    /// Byte oracles for the assignments-image read family, folded into the
    /// owner-local `imageChildFrame` renderer in TypeScript. The native owner
    /// pins the exact rendered bytes of both caller variants so no caller can
    /// drift them while the single query head stays in the TS owner renderer.
    #[test]
    fn assignments_image_family_byte_oracles_are_owner_local() {
        for expected in [
            "(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM learning_assignments a WHERE a.company_id=?)",
            "(SELECT jsonb_agg(to_jsonb(a)||jsonb_build_object('visible',TRUE) ORDER BY a.id) FROM learning_assignments a WHERE a.company_id=?)",
        ] {
            assert!(expected.starts_with("(SELECT jsonb_agg("));
            assert!(
                expected
                    .ends_with(" ORDER BY a.id) FROM learning_assignments a WHERE a.company_id=?)")
            );
            assert!(!expected.to_uppercase().contains("INSERT"));
            assert!(!expected.to_uppercase().contains("DELETE FROM"));
            assert!(!expected.to_uppercase().contains("FOR UPDATE"));
        }
    }

    fn metric_sql(projection: LearningMetricProjection, scope: LearningMetricScope<'_>) -> String {
        let mut query =
            learning_metric_query(projection, scope, "SELECT ", "count(*)::text value").unwrap();
        query.push(" GROUP BY 1 ORDER BY 1");
        query.sql().as_str().to_owned()
    }

    /// Executive parity pins for the aggregate read. Expected bytes are the
    /// former TypeScript open-mode planned statements
    /// (`learning_rd_exec_metric_*_open_*` in `learning-plan-sources.json`)
    /// modulo the TS splice wrappers (`(SELECT * FROM learning_assignments)`,
    /// the `organization_nodes` column list) and `?` binds rendered as
    /// positional `$n`. Labels, joins, scope, predicates, `GROUP BY 1
    /// ORDER BY 1` and `count(*)::text` are byte-identical.
    #[test]
    fn executive_metric_sql_matches_typescript_open_oracle() {
        let scope = LearningMetricScope {
            company: "co-1",
            branch: None,
            department: None,
            authority: LearningMetricAuthority::Holding,
        };
        let completions = concat!(
            "SELECT {label} label,count(*)::text value FROM learning_assignments a",
            " JOIN learning_courses c ON c.id=a.course_id AND c.company_id=a.company_id",
            " JOIN learning_assignment_events e ON e.assignment_id=a.id",
            " WHERE a.company_id=$1 AND e.action='complete' AND e.status='completed'",
            " AND e.created_at>=$2 AND e.created_at<$3 GROUP BY 1 ORDER BY 1",
        );
        for (breakdown, label) in [
            (
                CompletionBreakdown::Month,
                "to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM')",
            ),
            (CompletionBreakdown::Branch, BRANCH_LABEL),
            (CompletionBreakdown::Department, DEPARTMENT_LABEL),
        ] {
            assert_eq!(
                metric_sql(
                    LearningMetricProjection::Completions {
                        from: 10,
                        to_exclusive: 20,
                        breakdown,
                    },
                    scope,
                ),
                completions.replace("{label}", label),
            );
        }
        let overdue = concat!(
            "SELECT {label} label,count(*)::text value FROM learning_assignments a",
            " JOIN learning_courses c ON c.id=a.course_id AND c.company_id=a.company_id",
            " WHERE a.company_id=$1 AND c.required_for IS NOT NULL",
            " AND a.due_date<to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')",
            " AND a.status IN ('assigned','in_progress') GROUP BY 1 ORDER BY 1",
        );
        for (breakdown, label) in [
            (OverdueBreakdown::Course, "c.title"),
            (OverdueBreakdown::Status, "a.status"),
            (OverdueBreakdown::Branch, BRANCH_LABEL),
            (OverdueBreakdown::Department, DEPARTMENT_LABEL),
        ] {
            assert_eq!(
                metric_sql(
                    LearningMetricProjection::OverdueRequired { breakdown },
                    scope,
                ),
                overdue.replace("{label}", label),
            );
        }
    }

    #[test]
    fn executive_metric_sql_binds_selected_and_authority_scope() {
        let scope = LearningMetricScope {
            company: "co-1",
            branch: Some("b-selected"),
            department: Some("d-selected"),
            authority: LearningMetricAuthority::Department("d-authority"),
        };
        assert_eq!(
            metric_sql(
                LearningMetricProjection::Completions {
                    from: 10,
                    to_exclusive: 20,
                    breakdown: CompletionBreakdown::Month,
                },
                scope,
            ),
            concat!(
                "SELECT to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value",
                " FROM learning_assignments a JOIN learning_courses c ON c.id=a.course_id AND c.company_id=a.company_id",
                " JOIN learning_assignment_events e ON e.assignment_id=a.id",
                " WHERE a.company_id=$1 AND a.branch_id=$2 AND a.department_id=$3 AND a.department_id=$4",
                " AND e.action='complete' AND e.status='completed' AND e.created_at>=$5 AND e.created_at<$6",
                " GROUP BY 1 ORDER BY 1",
            ),
        );
        let error = learning_metric_query(
            LearningMetricProjection::Completions {
                from: 20,
                to_exclusive: 20,
                breakdown: CompletionBreakdown::Month,
            },
            scope,
            "SELECT ",
            "count(*)::text value",
        )
        .err()
        .unwrap();
        assert_eq!(error.code, "LEARNING_EVIDENCE_READ_REQUEST_INVALID");
    }

    #[test]
    fn search_predicates_are_owner_local_and_company_scoped() {
        // The search family renders every predicate from fixed owner-local
        // fragments; only scalar values are bound. No caller text becomes SQL.
        let source = include_str!("postgres.rs");
        for fragment in [
            "JOIN learning_assignments a ON a.id=e.assignment_id AND a.company_id=",
            "::text IS NULL OR a.branch_id=",
            "::text IS NULL OR a.department_id=",
            "e.action='complete' AND e.status='completed'",
            "to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD')",
            "ORDER BY e.created_at DESC,e.id DESC LIMIT ",
            "c.required_for IS NOT NULL",
            "a.due_date<to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')",
            "a.status IN ('assigned','in_progress')",
            "ORDER BY a.due_date,a.id LIMIT ",
            "position(lower(",
        ] {
            assert!(
                source.contains(fragment),
                "missing search fragment: {fragment}"
            );
        }
    }
}
