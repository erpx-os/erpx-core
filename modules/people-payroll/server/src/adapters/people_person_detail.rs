//! Owner-local people person-detail read (explorer `privatePerson` leg).
//!
//! Ports retained `getPerson` branch-for-branch: TS entry
//! `adapters/people-payroll.ts:393` (`withPeoplePurchasedRead`
//! "people.directory" wraps the application read; the wrapper and its
//! `workforcePurchase` merge are composition-owned, r66g04 file 05) ->
//! `application/people-payroll.ts:680-698` -> `directoryPerson`
//! (`application/people-directory.ts:92-98`, 404 PERSON_NOT_FOUND).
//! SQL resolves by registered RD kind via `read_statement` and `?` ->
//! `$n` renumbering only (people_lifecycle_data.rs precedent); no
//! statement is retyped. Every decode/SQL miss fails closed
//! `unavailable()` (PEOPLE_PAYROLL_EXPLORER_DETAIL_UNAVAILABLE).

use crate::adapters::native_read_sql::{
    read_statement, RD_ORG_DIRECTORY_PERSON, RD_PAYROLL_LEAVE_ASSIGNMENT,
    RD_PAYROLL_PERSON_COMPENSATION, RD_PAYROLL_PERSON_REVISIONS,
    RD_PAYROLL_RECOMMENDED_LEAVE, RD_PAYROLL_RECOMMENDED_PAY, RD_PERSON_LEAVE_ENFORCED,
    RD_PERSON_LEAVE_OPEN, RD_PERSON_TIME_ENFORCED, RD_PERSON_TIME_OPEN,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value, json};
use sqlx::{Column, Row};
use std::future::Future;
use std::pin::Pin;

pub type PersonFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Actor projection composed by the purchased-read wrapper (enterprise
/// fields only; never synthesized). `enforced` is the composition probe
/// `people_enforcement_mode() == Enforced` selecting the RD leave/time
/// kind pair (adapters/people-payroll.ts:77-78); the owner reads no env.
#[derive(Clone, Debug)]
pub struct PersonDetailActor {
    pub company_id: String,
    pub user_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub enforced: bool,
}

impl PersonDetailActor {
    /// Retained `canManagePeople` (domain/people-directory.ts:33-35).
    pub fn can_manage_people(&self) -> bool {
        self.has("people.manage")
    }
    /// Retained `canReadCompensation` (domain/people-directory.ts:36-42):
    /// compensation.read || compensation.payroll || self.
    pub fn can_read_compensation(&self, user_id: Option<&str>) -> bool {
        self.has("people.compensation.read")
            || self.has("people.compensation.payroll")
            || user_id == Some(self.user_id.as_str())
    }
    fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

pub trait PersonDetailPort: Send + Sync {
    fn person_detail<'a>(
        &'a self,
        actor: &'a PersonDetailActor,
        person_id: &'a str,
        engagement_id: Option<&'a str>,
    ) -> PersonFuture<'a, Value>;
}

pub struct PgPersonDetail {
    pool: DatabasePool,
}

impl PgPersonDetail {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

fn unavailable() -> BusinessError {
    crate::adapters::native_r3_explorer_detail::unavailable()
}

fn person_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PERSON_NOT_FOUND",
        "Person not found in this workspace.",
    )
}

fn person_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERSON_DETAILS_FORBIDDEN",
        "Open the Holding directory to view this person's work contact details.",
    )
}

/// `?` -> `$n` renumbering (people_lifecycle_data.rs precedent).
fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn plan_sql(kind: &str, binds: usize) -> Result<String, BusinessError> {
    let statement = read_statement(kind).ok_or_else(unavailable)?;
    if statement.bind_count != binds {
        return Err(unavailable());
    }
    Ok(numbered(statement.sql))
}

type Binds = Vec<Option<String>>;

async fn fetch_kind(
    connection: &mut sqlx::PgConnection,
    kind: &str,
    binds: Binds,
) -> Result<Vec<sqlx::postgres::PgRow>, BusinessError> {
    let sql = plan_sql(kind, binds.len())?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for value in &binds {
        query = query.bind(value.as_deref());
    }
    query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())
}

/// Map one Postgres column to its JSON value (authority rows_value
/// precedent, native_r3_authority.rs:250-282): text/integer/bool/float/
/// jsonb decode in that order; NULL or unrecognised stays JSON null,
/// which is what the retained `Response.json(all())` produced for the
/// `SELECT p.*` directory row and the `SELECT *` revisions rows.
fn column_value(row: &sqlx::postgres::PgRow, name: &str) -> Value {
    if let Ok(Some(value)) = row.try_get::<Option<String>, _>(name) {
        return Value::String(value);
    }
    if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(name) {
        return json!(value);
    }
    if let Ok(Some(value)) = row.try_get::<Option<bool>, _>(name) {
        return json!(value);
    }
    if let Ok(Some(value)) = row.try_get::<Option<f64>, _>(name) {
        return json!(value);
    }
    if let Ok(Some(value)) = row.try_get::<Option<Value>, _>(name) {
        return value;
    }
    Value::Null
}

fn rows_value(rows: Vec<sqlx::postgres::PgRow>) -> Vec<Value> {
    rows.into_iter()
        .map(|row| {
            let mut object = Map::new();
            for column in row.columns() {
                object.insert(
                    column.name().to_owned(),
                    column_value(&row, column.name()),
                );
            }
            Value::Object(object)
        })
        .collect()
}

fn text_of(person: &Value, key: &str) -> Option<String> {
    person.get(key).and_then(Value::as_str).map(str::to_owned)
}

impl PersonDetailPort for PgPersonDetail {
    fn person_detail<'a>(
        &'a self,
        actor: &'a PersonDetailActor,
        person_id: &'a str,
        engagement_id: Option<&'a str>,
    ) -> PersonFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let actor = actor.clone();
        let person_id = person_id.to_owned();
        let engagement = engagement_id.map(str::to_owned);
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let person_id = person_id.clone();
                let engagement = engagement.clone();
                Box::pin(async move {
                    let result = async move {
                    // directoryPerson: engagement duplicated x4 in the
                    // 10 binds (people-directory.ts:94); None -> NULLs.
                    let binds: Binds = vec![
                        engagement.clone(),
                        engagement.clone(),
                        Some(person_id.clone()),
                        Some(actor.company_id.clone()),
                        engagement.clone(),
                        engagement.clone(),
                        actor.branch_id.clone(),
                        actor.branch_id.clone(),
                        actor.department_id.clone(),
                        actor.department_id.clone(),
                    ];
                    let rows = fetch_kind(connection, RD_ORG_DIRECTORY_PERSON, binds).await?;
                    let mut person = rows_value(rows)
                        .into_iter()
                        .next()
                        .ok_or_else(person_not_found)?;
                    let user_id = text_of(&person, "user_id");
                    let private_access = actor.can_read_compensation(user_id.as_deref());
                    if !actor.can_manage_people() && !private_access {
                        return Err(person_forbidden());
                    }
                    let row_engagement = text_of(&person, "engagement_id");
                    let position_id = text_of(&person, "position_id");
                    let level_id = text_of(&person, "level_id");
                    // compensation (privateAccess only): one(...) row or
                    // null; merged over person (spread order, :698).
                    let mut compensation: Option<Map<String, Value>> = None;
                    if private_access {
                        let rows = fetch_kind(
                            connection,
                            RD_PAYROLL_PERSON_COMPENSATION,
                            vec![row_engagement.clone()],
                        )
                        .await?;
                        compensation = rows_value(rows).into_iter().next().and_then(|value| match value {
                            Value::Object(map) => Some(map),
                            _ => None,
                        });
                    }
                    let (leave, time) = if private_access {
                        let leave_kind = if actor.enforced {
                            RD_PERSON_LEAVE_ENFORCED
                        } else {
                            RD_PERSON_LEAVE_OPEN
                        };
                        let time_kind = if actor.enforced {
                            RD_PERSON_TIME_ENFORCED
                        } else {
                            RD_PERSON_TIME_OPEN
                        };
                        let leave = rows_value(
                            fetch_kind(
                                connection,
                                leave_kind,
                                vec![
                                    Some(person_id.clone()),
                                    Some(actor.company_id.clone()),
                                    actor.branch_id.clone(),
                                    actor.branch_id.clone(),
                                ],
                            )
                            .await?,
                        );
                        let time = rows_value(
                            fetch_kind(connection, time_kind, vec![row_engagement.clone()])
                                .await?,
                        );
                        (leave, time)
                    } else {
                        (Vec::new(), Vec::new())
                    };
                    if !private_access {
                        if let Some(object) = person.as_object_mut() {
                            object.insert("phone".to_owned(), Value::Null);
                        }
                    }
                    let revisions = if private_access {
                        rows_value(
                            fetch_kind(
                                connection,
                                RD_PAYROLL_PERSON_REVISIONS,
                                vec![row_engagement.clone()],
                            )
                            .await?,
                        )
                    } else {
                        Vec::new()
                    };
                    let recommended_pay = if private_access {
                        match &position_id {
                            Some(position) => {
                                let rows = fetch_kind(
                                    connection,
                                    RD_PAYROLL_RECOMMENDED_PAY,
                                    vec![
                                        Some(actor.company_id.clone()),
                                        Some(position.clone()),
                                    ],
                                )
                                .await?;
                                rows_value(rows).into_iter().next().unwrap_or(Value::Null)
                            }
                            None => Value::Null,
                        }
                    } else {
                        Value::Null
                    };
                    // recommendedLeave is NOT privateAccess-gated (:696).
                    let recommended_leave = match &level_id {
                        Some(level) => {
                            let rows = fetch_kind(
                                connection,
                                RD_PAYROLL_RECOMMENDED_LEAVE,
                                vec![Some(actor.company_id.clone()), Some(level.clone())],
                            )
                            .await?;
                            rows_value(rows).into_iter().next().unwrap_or(Value::Null)
                        }
                        None => Value::Null,
                    };
                    let leave_assignment = match &row_engagement {
                        Some(engagement_id) => {
                            let rows = fetch_kind(
                                connection,
                                RD_PAYROLL_LEAVE_ASSIGNMENT,
                                vec![
                                    Some(actor.company_id.clone()),
                                    Some(engagement_id.clone()),
                                ],
                            )
                            .await?;
                            rows_value(rows).into_iter().next().unwrap_or(Value::Null)
                        }
                        None => Value::Null,
                    };
                    if let (Some(person_object), Some(compensation)) =
                        (person.as_object_mut(), compensation)
                    {
                        for (key, value) in compensation {
                            person_object.insert(key, value);
                        }
                    }
                    Ok(json!({
                        "person": person,
                        "leave": leave,
                        "time": time,
                        "privateAccess": private_access,
                        "revisions": revisions,
                        "recommendedPay": recommended_pay,
                        "recommendedLeave": recommended_leave,
                        "leaveAssignment": leave_assignment,
                    }))
                    }.await;
                    result.map_err(PgTransactionError::Business)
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
