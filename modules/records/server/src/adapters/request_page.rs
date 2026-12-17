use crate::application::request_page::{
    RequestPageFuture, RequestPageRepository, StaffScopePort,
};
use crate::domain::request_page::{RequestPageActor, unavailable};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgConnection, Row};
use std::time::{SystemTime, UNIX_EPOCH};

pub const NODES_SQL: &str = "SELECT id,kind,display_name,branch_id FROM organization_nodes WHERE company_id=$1 AND status='active' AND kind IN ('company','branch','department') AND ($2::text IS NULL OR id=$3 OR branch_id=$4) AND ($5::text IS NULL OR kind='branch' OR id=$6) ORDER BY display_name";
pub const CURRENCY_SQL: &str = "SELECT currency FROM commerce_settings WHERE company_id=$1";

pub fn nodes_binds(
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    (
        company_id.to_owned(),
        branch_id.map(str::to_owned),
        branch_id.map(str::to_owned),
        branch_id.map(str::to_owned),
        department_id.map(str::to_owned),
        department_id.map(str::to_owned),
    )
}

async fn read_nodes(
    connection: &mut PgConnection,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> Result<Vec<Value>, BusinessError> {
    let (company, branch_a, branch_b, branch_c, department_a, department_b) =
        nodes_binds(company_id, branch_id, department_id);
    let rows = sqlx::query(AssertSqlSafe(NODES_SQL))
        .bind(company)
        .bind(branch_a)
        .bind(branch_b)
        .bind(branch_c)
        .bind(department_a)
        .bind(department_b)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    rows.into_iter()
        .map(|row| {
            Ok(json!({
                "id": row.try_get::<String, _>("id").map_err(|_| unavailable())?,
                "kind": row.try_get::<String, _>("kind").map_err(|_| unavailable())?,
                "display_name": row
                    .try_get::<String, _>("display_name")
                    .map_err(|_| unavailable())?,
                "branch_id": row
                    .try_get::<Option<String>, _>("branch_id")
                    .map_err(|_| unavailable())?,
            }))
        })
        .collect()
}

async fn read_currency(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<Option<String>, BusinessError> {
    let row = sqlx::query(AssertSqlSafe(CURRENCY_SQL))
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    row.map(|row| row.try_get::<String, _>("currency").map_err(|_| unavailable()))
        .transpose()
}

pub struct PgRequestPageRepository {
    pool: DatabasePool,
}

impl PgRequestPageRepository {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

impl RequestPageRepository for PgRequestPageRepository {
    fn nodes<'a>(
        &'a self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> RequestPageFuture<'a, Vec<Value>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company_id = company_id.to_owned();
        let branch_id = branch_id.map(str::to_owned);
        let department_id = department_id.map(str::to_owned);
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company_id = company_id.clone();
                let branch_id = branch_id.clone();
                let department_id = department_id.clone();
                Box::pin(async move {
                    read_nodes(
                        &mut *connection,
                        &company_id,
                        branch_id.as_deref(),
                        department_id.as_deref(),
                    )
                    .await
                    .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(business)
        })
    }

    fn currency<'a>(
        &'a self,
        company_id: &'a str,
    ) -> RequestPageFuture<'a, Option<String>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company_id = company_id.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company_id = company_id.clone();
                Box::pin(async move {
                    read_currency(&mut *connection, &company_id)
                        .await
                        .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(business)
        })
    }
}

pub const STAFF_SCOPE_SQL: &str = "SELECT e.branch_id,e.department_id FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=p.user_id AND a.company_id=p.company_id AND a.revoked_at IS NULL AND iam_assignment_active(a.id,$2) AND iam_principal_active(a.user_id,a.company_id,$2) AND a.valid_from<=$2 AND a.valid_until>$3) AND iam_same_person(p.user_id,$4,p.company_id)";

pub fn staff_scope_binds(
    company_id: &str,
    user_id: &str,
    now_ms: i64,
) -> (String, i64, i64, String) {
    (
        company_id.to_owned(),
        now_ms,
        now_ms,
        user_id.to_owned(),
    )
}

pub fn staff_link_required(count: usize) -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "STAFF_LINK_REQUIRED",
        if count > 1 {
            "Multiple active engagements need correction before this action."
        } else {
            "An active employee or contractor engagement and account are required in this company."
        },
    )
}

pub fn staff_scope_contains(
    actor: &RequestPageActor,
    branch_id: &Option<String>,
    department_id: &Option<String>,
) -> bool {
    actor
        .branch_id
        .as_deref()
        .is_none_or(|branch| Some(branch) == branch_id.as_deref())
        && actor
            .department_id
            .as_deref()
            .is_none_or(|department| Some(department) == department_id.as_deref())
}

pub fn resolve_staff_scope(
    actor: &RequestPageActor,
    rows: &[(Option<String>, Option<String>)],
) -> Result<Option<(Option<String>, Option<String>)>, BusinessError> {
    if rows.len() != 1 {
        return Err(staff_link_required(rows.len()));
    }
    let (branch_id, department_id) = &rows[0];
    if staff_scope_contains(actor, branch_id, department_id) {
        Ok(Some((branch_id.clone(), department_id.clone())))
    } else {
        Ok(None)
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

async fn read_staff_scope(
    connection: &mut PgConnection,
    actor: &RequestPageActor,
) -> Result<Option<(Option<String>, Option<String>)>, BusinessError> {
    let (company, now_a, now_b, user) =
        staff_scope_binds(&actor.company_id, &actor.user_id, now_ms());
    let rows = sqlx::query(AssertSqlSafe(STAFF_SCOPE_SQL))
        .bind(company)
        .bind(now_a)
        .bind(now_b)
        .bind(user)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let rows: Vec<(Option<String>, Option<String>)> = rows
        .into_iter()
        .map(|row| {
            Ok((
                row.try_get::<Option<String>, _>("branch_id")
                    .map_err(|_| unavailable())?,
                row.try_get::<Option<String>, _>("department_id")
                    .map_err(|_| unavailable())?,
            ))
        })
        .collect::<Result<_, BusinessError>>()?;
    resolve_staff_scope(actor, &rows)
}

pub struct PgStaffScope {
    pool: DatabasePool,
}

impl PgStaffScope {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl StaffScopePort for PgStaffScope {
    fn service_scope<'a>(
        &'a self,
        actor: &'a RequestPageActor,
    ) -> RequestPageFuture<'a, Option<(Option<String>, Option<String>)>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let actor = actor.clone();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                Box::pin(async move {
                    read_staff_scope(&mut *connection, &actor)
                        .await
                        .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nodes_statement_is_company_bound_with_scope_windows() {
        assert!(NODES_SQL.starts_with("SELECT id,kind,display_name,branch_id FROM organization_nodes"));
        assert!(NODES_SQL.contains("WHERE company_id=$1 AND status='active'"));
        assert!(NODES_SQL.contains("kind IN ('company','branch','department')"));
        assert!(NODES_SQL.contains("($2::text IS NULL OR id=$3 OR branch_id=$4)"));
        assert!(NODES_SQL.contains("($5::text IS NULL OR kind='branch' OR id=$6)"));
        assert!(NODES_SQL.ends_with("ORDER BY display_name"));
        assert!(!NODES_SQL.contains('?'));
        assert!(!NODES_SQL.contains('{'));
    }

    #[test]
    fn currency_statement_is_company_bound() {
        assert_eq!(
            CURRENCY_SQL,
            "SELECT currency FROM commerce_settings WHERE company_id=$1"
        );
    }

    #[test]
    fn nodes_binds_repeat_branch_and_department_in_statement_order() {
        assert_eq!(
            nodes_binds("c1", Some("b1"), Some("d1")),
            (
                "c1".to_owned(),
                Some("b1".to_owned()),
                Some("b1".to_owned()),
                Some("b1".to_owned()),
                Some("d1".to_owned()),
                Some("d1".to_owned())
            )
        );
        assert_eq!(
            nodes_binds("c1", None, None),
            ("c1".to_owned(), None, None, None, None, None)
        );
    }

    fn scope_actor(branch_id: Option<&str>, department_id: Option<&str>) -> RequestPageActor {
        RequestPageActor {
            company_id: "c1".to_owned(),
            user_id: "u1".to_owned(),
            assignment_id: "a1".to_owned(),
            branch_id: branch_id.map(str::to_owned),
            department_id: department_id.map(str::to_owned),
        }
    }

    #[test]
    fn staff_scope_statement_is_company_and_person_bound() {
        assert!(STAFF_SCOPE_SQL.starts_with("SELECT e.branch_id,e.department_id FROM hr_people p"));
        assert!(STAFF_SCOPE_SQL.contains("WHERE p.company_id=$1 AND p.status='active'"));
        assert!(STAFF_SCOPE_SQL.contains("e.company_id=p.company_id"));
        assert!(STAFF_SCOPE_SQL.contains("iam_assignment_active(a.id,$2)"));
        assert!(STAFF_SCOPE_SQL.contains("a.valid_from<=$2 AND a.valid_until>$3"));
        assert!(STAFF_SCOPE_SQL.contains("iam_same_person(p.user_id,$4,p.company_id)"));
        assert!(!STAFF_SCOPE_SQL.contains('?'));
        assert!(!STAFF_SCOPE_SQL.contains('{'));
    }

    #[test]
    fn staff_scope_binds_repeat_now_in_statement_order() {
        assert_eq!(
            staff_scope_binds("c1", "u1", 42),
            ("c1".to_owned(), 42, 42, "u1".to_owned())
        );
    }

    #[test]
    fn staff_link_gate_keeps_retained_codes_and_messages() {
        let none = staff_link_required(0);
        assert_eq!(none.code, "STAFF_LINK_REQUIRED");
        assert_eq!(none.kind, FailureKind::Conflict);
        assert_eq!(
            none.message,
            "An active employee or contractor engagement and account are required in this company."
        );
        let many = staff_link_required(2);
        assert_eq!(many.code, "STAFF_LINK_REQUIRED");
        assert_eq!(
            many.message,
            "Multiple active engagements need correction before this action."
        );
    }

    #[test]
    fn resolve_staff_scope_requires_exactly_one_engagement() {
        let actor = scope_actor(None, None);
        let error = resolve_staff_scope(&actor, &[]).unwrap_err();
        assert_eq!(error.code, "STAFF_LINK_REQUIRED");
        let rows = vec![
            (Some("b1".to_owned()), None),
            (Some("b2".to_owned()), None),
        ];
        let error = resolve_staff_scope(&actor, &rows).unwrap_err();
        assert_eq!(error.code, "STAFF_LINK_REQUIRED");
        assert!(error.message.starts_with("Multiple active engagements"));
    }

    #[test]
    fn resolve_staff_scope_keeps_scope_only_inside_the_staff_workspace() {
        let rows = vec![(Some("b-staff".to_owned()), Some("d-staff".to_owned()))];
        let unscoped = scope_actor(None, None);
        assert_eq!(
            resolve_staff_scope(&unscoped, &rows).unwrap(),
            Some((Some("b-staff".to_owned()), Some("d-staff".to_owned())))
        );
        let matching = scope_actor(Some("b-staff"), None);
        assert_eq!(
            resolve_staff_scope(&matching, &rows).unwrap(),
            Some((Some("b-staff".to_owned()), Some("d-staff".to_owned())))
        );
        let other_branch = scope_actor(Some("b-other"), None);
        assert_eq!(resolve_staff_scope(&other_branch, &rows).unwrap(), None);
        let other_department = scope_actor(None, Some("d-other"));
        assert_eq!(resolve_staff_scope(&other_department, &rows).unwrap(), None);
    }
}
