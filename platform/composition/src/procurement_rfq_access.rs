//! Initial Records requestAccess evaluation with actual owner facts. This is
//! not complete visibility: owner/team/approval history and routing remain.
use erpx_identity_access_server::public::rfq_request_membership::{
    rfq_request_current_principals, rfq_request_service_member,
};
use erpx_people_payroll_server::public::rfq_request_people::rfq_request_people_sql;
use erpx_records_server::public::rfq_request_source::rfq_request_events_sql;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use erpx_support_server::public::rfq_request_access::rfq_request_team_sources_sql;
use sqlx::PgConnection;
use std::collections::HashMap;
type Error = PgTransactionError<BusinessError>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RfqRequestTeamHandler {
    pub user_id: String,
    pub responsibility: String,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RfqRequestDetailEvent {
    pub id: String,
    pub action: String,
    pub actor_id: String,
    pub actor_name: String,
    pub note: String,
    pub evidence_json: String,
    pub request_version: i64,
    pub created_at: i64,
}

/// Execute Records and People's original event/name query as one statement,
/// even when there are no events. Caller must authorize before this read and
/// preserve source fences; it establishes neither permission nor visibility.
type DetailEventRow = (String, String, String, String, String, String, i64, i64);

pub(crate) async fn rfq_request_detail_events(
    c: &mut PgConnection,
    company: &str,
    request: &str,
) -> Result<Vec<RfqRequestDetailEvent>, Error> {
    let sql = format!(
        "WITH {}, {} SELECT e.id,e.action,e.actor_id,COALESCE((SELECT legal_name FROM rfq_request_people p WHERE p.company_id=e.company_id AND p.user_id=e.actor_id AND p.merged_into_id IS NULL LIMIT 1),'Company member'),e.note,e.evidence_json,e.request_version,e.created_at FROM rfq_request_events e WHERE request_id=$1 AND company_id=$2 ORDER BY created_at,id LIMIT 250",
        rfq_request_events_sql(),
        rfq_request_people_sql()
    );
    let rows: Vec<DetailEventRow> =
        sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(request)
            .bind(company)
            .fetch_all(c)
            .await?;
    if rows.iter().any(|row| {
        row.6.unsigned_abs() > 9_007_199_254_740_991 || row.7.unsigned_abs() > 9_007_199_254_740_991
    }) {
        // Unmounted signal; HTTP must preserve JS RangeError, not map this to
        // access denial. The cross-command error boundary remains pending.
        return Err(PersistenceError::new("DATABASE_NUMBER_OUT_OF_RANGE").into());
    }
    Ok(rows
        .into_iter()
        .map(
            |(
                id,
                action,
                actor_id,
                actor_name,
                note,
                evidence_json,
                request_version,
                created_at,
            )| RfqRequestDetailEvent {
                id,
                action,
                actor_id,
                actor_name,
                note,
                evidence_json,
                request_version,
                created_at,
            },
        )
        .collect())
}

/// Compose Support's active team rows, People names, Identity's current
/// principal mapping and the original scoped assignment predicate. This is
/// not a request visibility grant. Invoke only at TS teamHandlers' position,
/// after owner lookup, and retain/recheck all source facts at the boundary.
pub(crate) async fn rfq_request_team_handlers(
    c: &mut PgConnection,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    team: Option<&str>,
) -> Result<Vec<RfqRequestTeamHandler>, Error> {
    let Some(team) = team.filter(|id| !id.is_empty()) else {
        return Ok(Vec::new());
    };
    let sql = format!(
        "WITH {}, {} SELECT m.user_id,m.responsibility,COALESCE(p.legal_name,m.user_id) FROM rfq_request_team_members m JOIN rfq_request_teams t ON t.id=m.team_id AND t.company_id=m.company_id LEFT JOIN rfq_request_people p ON p.company_id=m.company_id AND p.user_id=m.user_id AND p.merged_into_id IS NULL WHERE t.id=$1 AND t.company_id=$2 AND t.active=1 ORDER BY m.user_id",
        rfq_request_team_sources_sql(),
        rfq_request_people_sql()
    );
    let rows: Vec<(String, String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(team)
        .bind(company)
        .fetch_all(&mut *c)
        .await?;
    let ids: Vec<String> = rows.iter().map(|row| row.0.clone()).collect();
    let principals: HashMap<String, String> =
        rfq_request_current_principals(&mut *c, company, &ids)
            .await?
            .into_iter()
            .collect();
    // JS Map preserves a key's first insertion position while replacing its
    // value on later duplicates after principal resolution.
    let mut positions = HashMap::<String, usize>::new();
    let mut unique = Vec::<RfqRequestTeamHandler>::new();
    for (user, responsibility, name) in rows {
        let current = principals.get(&user).cloned().unwrap_or(user);
        let handler = RfqRequestTeamHandler {
            user_id: current.clone(),
            responsibility,
            name,
        };
        if let Some(index) = positions.get(&current) {
            unique[*index] = handler;
        } else {
            positions.insert(current, unique.len());
            unique.push(handler);
        }
    }
    let mut eligible = Vec::new();
    for handler in unique {
        if rfq_request_service_member(&mut *c, company, &handler.user_id, branch, department)
            .await?
        {
            eligible.push(handler);
        }
    }
    Ok(eligible)
}
