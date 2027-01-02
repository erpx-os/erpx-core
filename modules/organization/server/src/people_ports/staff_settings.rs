//! Organization-owned facts for native Operations staff-settings commands.
//!
//! The caller owns the serializable Holding transaction; every statement below
//! runs on its connection. The validation rules are the exact retained
//! `validateStaffOrganization` rules; the leave statements are the retained
//! `recommendationStatements` leave branch; the head statements are the
//! `changeAppointment` power guard and appointment evidence write.

use crate::organization_access::domain::{AccessPerson, AccessPosition, reporting_issues};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Connection, PgConnection, Row, postgres::PgRow};

type Error = PgTransactionError<BusinessError>;

type EngagementRow = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    String,
);

fn business(kind: FailureKind, code: &'static str, message: &'static str) -> Error {
    BusinessError::new(kind, code, message).into()
}

fn transaction() -> Error {
    PersistenceError::new("ORGANIZATION_STAFF_SETTINGS_TRANSACTION_REQUIRED").into()
}

/// Map an owner fact failure back to the caller's portable business error.
pub fn into_business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "ORGANIZATION_STAFF_SETTINGS_UNAVAILABLE",
            "The Organization staff-settings port could not complete.",
        ),
    }
}

#[derive(Clone, Debug)]
pub struct StaffOrganizationRequest<'a> {
    pub company_id: &'a str,
    pub engagement_id: &'a str,
    pub level_id: &'a str,
    pub require_active: bool,
    pub now: i64,
}

#[derive(Clone, Debug)]
pub struct LeaveDefaultRequest<'a> {
    pub company_id: &'a str,
    pub engagement_id: &'a str,
    pub level_id: &'a str,
    pub prior_level_id: Option<&'a str>,
    pub command_key: &'a str,
    pub actor_id: &'a str,
    pub now: i64,
}

#[derive(Clone, Debug)]
pub struct HeadAppointmentRequest<'a> {
    pub company_id: &'a str,
    pub department_id: &'a str,
    pub person_id: &'a str,
    pub user_id: &'a str,
    pub assignment_id: &'a str,
    pub command_key: &'a str,
    pub reason: &'a str,
    pub version: i64,
    pub now: i64,
}

// UTC calendar conversion: `Date.toISOString().slice(0,10)` without a date crate.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - if month <= 2 { 1 } else { 0 };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn format_date(year: i64, month: i64, day: i64) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

fn utc_date(now: i64) -> String {
    let (year, month, day) = civil_from_days(now.div_euclid(86_400_000));
    format_date(year, month, day)
}

fn previous_date(date: &str) -> String {
    let year = date[0..4].parse::<i64>().unwrap_or(1970);
    let month = date[5..7].parse::<i64>().unwrap_or(1);
    let day = date[8..10].parse::<i64>().unwrap_or(1);
    let (year, month, day) = civil_from_days(days_from_civil(year, month, day) - 1);
    format_date(year, month, day)
}

fn year_of(date: &str) -> i64 {
    date[0..4].parse::<i64>().unwrap_or(1970)
}

fn person(row: &PgRow) -> Result<AccessPerson, Error> {
    Ok(AccessPerson {
        person_id: row.try_get("person_id")?,
        user_id: row.try_get("user_id")?,
        legal_name: row.try_get("legal_name")?,
        email: row.try_get("email")?,
        engagement_id: row.try_get("engagement_id")?,
        engagement_version: row.try_get("engagement_version")?,
        person_version: row.try_get("person_version")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        department_id: row.try_get("department_id")?,
        position_id: row.try_get("position_id")?,
        manager_person_id: row.try_get("manager_person_id")?,
        level_id: row.try_get("level_id")?,
        level_number: row.try_get("level_number")?,
        level_name: row.try_get("level_name")?,
        status: row.try_get("status")?,
        person_status: row.try_get("person_status")?,
        start_date: row.try_get("start_date")?,
        end_date: row.try_get("end_date")?,
        job_title: row.try_get("job_title")?,
        issues: Vec::new(),
    })
}

/// Exact `org_readrosterpeople` source (`$1` renders the retained `?` bind).
const ROSTER_PEOPLE_SQL: &str = "SELECT p.id person_id,p.user_id,p.legal_name,p.email,p.version person_version,p.status person_status,e.id engagement_id,e.version engagement_version,e.company_id,e.branch_id,e.department_id,e.position_id,e.manager_person_id,e.level_id,l.level_number,l.name level_name,e.status,e.start_date,e.end_date,e.job_title FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id LEFT JOIN (SELECT \"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id AND l.active=1 WHERE p.company_id=$1 AND p.merged_into_id IS NULL AND p.status!='archived' AND e.worker_type='employee' AND e.status!='ended' ORDER BY p.legal_name,e.id";

/// Exact `org_readrosterpositions` source (`$1` renders the retained `?` bind).
const ROSTER_POSITIONS_SQL: &str = "SELECT p.*,l.level_number FROM organization_positions p JOIN staff_levels l ON l.id=p.level_id AND l.company_id=p.company_id WHERE p.company_id=$1 ORDER BY l.level_number,p.title,p.id";

fn position(row: &PgRow) -> Result<AccessPosition, Error> {
    Ok(AccessPosition {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        department_id: row.try_get("department_id")?,
        title: row.try_get("title")?,
        level_id: row.try_get("level_id")?,
        level_number: row.try_get("level_number")?,
        reports_to_position_id: row.try_get("reports_to_position_id")?,
        requirements: row.try_get("requirements")?,
        is_ceo: row.try_get("is_ceo")?,
        roster_required: row.try_get("roster_required")?,
        active: row.try_get("active")?,
        version: row.try_get("version")?,
    })
}

/// Retained `validateStaffOrganization`: graph issues, direct-report seniority,
/// and (when the engagement is not active) position/manager placement checks.
pub async fn validate_staff_organization(
    connection: &mut PgConnection,
    request: &StaffOrganizationRequest<'_>,
) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(transaction());
    }
    let today = utc_date(request.now);
    let engagement: Option<EngagementRow> =
        sqlx::query_as(
            "SELECT person_id,branch_id,department_id,position_id,manager_person_id,status,start_date \
             FROM hr_engagements WHERE id=$1 AND company_id=$2",
        )
        .bind(request.engagement_id)
        .bind(request.company_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some((person_id, branch_id, department_id, position_id, manager_person_id, status, start_date)) =
        engagement
    else {
        return Err(business(
            FailureKind::NotFound,
            "ENGAGEMENT_NOT_FOUND",
            "Engagement not found.",
        ));
    };
    let people_rows = sqlx::query(ROSTER_PEOPLE_SQL)
        .bind(request.company_id)
        .fetch_all(&mut *connection)
        .await?;
    let people = people_rows.iter().map(person).collect::<Result<Vec<_>, _>>()?;
    let position_rows = sqlx::query(ROSTER_POSITIONS_SQL)
        .bind(request.company_id)
        .fetch_all(&mut *connection)
        .await?;
    let positions = position_rows.iter().map(position).collect::<Result<Vec<_>, _>>()?;
    let level_number: Option<i64> = sqlx::query_scalar::<_, Option<i64>>(
        "SELECT level_number FROM staff_levels WHERE company_id=$1 AND id=$2 AND active=1",
    )
    .bind(request.company_id)
    .bind(request.level_id)
    .fetch_optional(&mut *connection)
    .await?
    .flatten();

    let mut candidate = people
        .iter()
        .find(|value| value.person_id == person_id)
        .cloned()
        .unwrap_or_else(|| AccessPerson {
            person_id: person_id.clone(),
            user_id: None,
            legal_name: String::new(),
            email: None,
            engagement_id: request.engagement_id.to_owned(),
            engagement_version: 0,
            person_version: 0,
            company_id: request.company_id.to_owned(),
            branch_id: None,
            department_id: None,
            position_id: None,
            manager_person_id: None,
            level_id: None,
            level_number: None,
            level_name: None,
            status: status.clone(),
            person_status: String::new(),
            start_date: start_date.clone(),
            end_date: None,
            job_title: String::new(),
            issues: Vec::new(),
        });
    candidate.company_id = request.company_id.to_owned();
    candidate.branch_id = branch_id;
    candidate.department_id = department_id;
    candidate.position_id = position_id;
    candidate.manager_person_id = manager_person_id;
    candidate.level_id = Some(request.level_id.to_owned());
    candidate.level_number = level_number;
    candidate.status = status;
    candidate.start_date = start_date;
    let roster = people
        .iter()
        .filter(|value| value.person_id != candidate.person_id)
        .cloned()
        .chain(std::iter::once(candidate.clone()))
        .collect::<Vec<_>>();
    let issues = reporting_issues(&candidate, &roster, &positions, &today);
    for report in &roster {
        if report.person_id == candidate.person_id
            || report.manager_person_id.as_deref() != Some(candidate.person_id.as_str())
            || report.status != "active"
            || report.level_number.is_none()
        {
            continue;
        }
        if let Some(level) = candidate.level_number
            && report.level_number.unwrap_or(0) <= level
        {
            return Err(business(
                FailureKind::InvalidInput,
                "MANAGER_LEVEL_INVALID",
                "Reassign direct reports before changing their manager to an equal or less senior level.",
            ));
        }
    }
    if request.require_active && !issues.is_empty() {
        return Err(business(
            FailureKind::InvalidInput,
            "STAFF_ORGANIZATION_INCOMPLETE",
            "Complete the reporting and placement facts for this engagement.",
        ));
    }
    if !request.require_active {
        if let Some(id) = candidate.position_id.as_deref() {
            let matched = positions.iter().any(|value| {
                value.id == id
                    && value.active == 1
                    && value
                        .branch_id
                        .as_deref()
                        .is_none_or(|branch| Some(branch) == candidate.branch_id.as_deref())
                    && value.department_id.as_deref().is_none_or(|department| {
                        Some(department) == candidate.department_id.as_deref()
                    })
            });
            if !matched {
                return Err(business(
                    FailureKind::InvalidInput,
                    "POSITION_INVALID",
                    "Choose an active position matching the staff placement.",
                ));
            }
        }
        if let Some(manager) = candidate.manager_person_id.as_deref() {
            if issues.iter().any(|value| value.contains("circular")) {
                return Err(business(
                    FailureKind::InvalidInput,
                    "REPORTING_CYCLE",
                    "Correct the circular reporting relationship.",
                ));
            }
            let managers = roster
                .iter()
                .filter(|value| {
                    value.manager_person_id.as_deref() == Some(manager)
                        && value.status == "active"
                        && value.person_status == "active"
                })
                .collect::<Vec<_>>();
            if managers.len() != 1 {
                return Err(business(
                    FailureKind::InvalidInput,
                    "MANAGER_INVALID",
                    "Choose one active manager in this company.",
                ));
            }
            if let Some(level) = candidate.level_number
                && let Some(manager_level) = managers[0].level_number
                && manager_level >= level
            {
                return Err(business(
                    FailureKind::InvalidInput,
                    "MANAGER_LEVEL_INVALID",
                    "The reporting manager must be more senior.",
                ));
            }
        }
    }
    Ok(())
}

/// Retained `recommendationStatements` leave branch for an assign command:
/// the same policy read, overlap rule and `leave_policy_assignments` effects.
pub async fn stage_leave_default(
    connection: &mut PgConnection,
    request: &LeaveDefaultRequest<'_>,
) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(transaction());
    }
    let policy: Option<(String, String)> = sqlx::query_as(
        "SELECT d.policy_version_id,p.effective_from FROM level_leave_defaults d \
         JOIN leave_policy_versions p ON p.id=d.policy_version_id \
         WHERE d.company_id=$1 AND d.level_id=$2 ORDER BY d.version DESC LIMIT 1",
    )
    .bind(request.company_id)
    .bind(request.level_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some((policy_version_id, effective_from)) = policy else {
        return Ok(());
    };
    let today = utc_date(request.now);
    let existing: Option<(String, String, Option<String>, String)> = sqlx::query_as(
        "SELECT a.id,a.effective_from,a.effective_to,p.policy_key \
         FROM leave_policy_assignments a JOIN leave_policy_versions p ON p.id=a.policy_version_id \
         WHERE a.company_id=$1 AND a.engagement_id=$2 \
         AND (a.effective_to IS NULL OR a.effective_to>=$3) \
         ORDER BY a.effective_from DESC LIMIT 1",
    )
    .bind(request.company_id)
    .bind(request.engagement_id)
    .bind(&today)
    .fetch_optional(&mut *connection)
    .await?;
    let managed = existing.as_ref().is_none_or(|(_, _, _, key)| {
        key == "legacy-untracked"
            || (key.len() == 15
                && key.starts_with("level-")
                && key.ends_with("-default")
                && key.as_bytes()[6].is_ascii_digit()
                && (b'1'..=b'6').contains(&key.as_bytes()[6]))
    });
    let unchanged_assignment = existing.as_ref().is_some_and(|(_, _, _, key)| {
        key != "legacy-untracked" && request.prior_level_id == Some(request.level_id)
    });
    if !managed || unchanged_assignment {
        return Ok(());
    }
    let changed = request.prior_level_id.is_some_and(|value| value != request.level_id);
    let year = year_of(&today);
    let effective = if changed {
        format!("{}-01-01", year + 1)
    } else if today < effective_from {
        effective_from
    } else {
        today
    };
    if let Some((_, from, _, _)) = &existing
        && from >= &effective
    {
        return Err(business(
            FailureKind::Conflict,
            "LEAVE_ASSIGNMENT_OVERLAP",
            "Review the current leave assignment before accepting this default.",
        ));
    }
    let end = if changed {
        format!("{year}-12-31")
    } else {
        previous_date(&effective)
    };
    let end_assignment_id = existing.as_ref().and_then(|(id, from, to, _)| {
        (from <= &end && to.as_deref().is_none_or(|value| value > end.as_str()))
            .then(|| id.clone())
    });
    if let Some(id) = end_assignment_id {
        sqlx::query("UPDATE leave_policy_assignments SET effective_to=$1,version=version+1 WHERE id=$2")
            .bind(&end)
            .bind(id)
            .execute(&mut *connection)
            .await?;
    }
    // Exact `pp_organization_defaults_stmt_6` source (`$n` renders `?` binds).
    sqlx::query(
        "INSERT INTO leave_policy_assignments(id,company_id,engagement_id,policy_version_id,effective_from,created_by,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(format!("leave-default-{}", request.command_key))
    .bind(request.company_id)
    .bind(request.engagement_id)
    .bind(policy_version_id)
    .bind(&effective)
    .bind(request.actor_id)
    .bind(request.now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// Exact `changeAppointment` head power guard and appointment-evidence write.
pub async fn record_head_appointment(
    connection: &mut PgConnection,
    request: &HeadAppointmentRequest<'_>,
) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(transaction());
    }
    let position_id: Option<String> = sqlx::query_scalar::<_, Option<String>>(
        "SELECT e.position_id FROM hr_engagements e JOIN hr_people p \
         ON p.id=e.person_id AND p.company_id=e.company_id \
         WHERE p.id=$1 AND p.company_id=$2 AND e.status='active' LIMIT 1",
    )
    .bind(request.person_id)
    .bind(request.company_id)
    .fetch_optional(&mut *connection)
    .await?
    .flatten();
    let inserted = sqlx::query(
        "WITH authority AS (SELECT EXISTS(SELECT 1 FROM assignments a \
         WHERE a.id=$2 AND a.user_id=$3 AND a.company_id=$1 AND a.role='holding_owner' \
         AND a.scope_kind='holding' AND a.revoked_at IS NULL \
         AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)) \
         OR EXISTS(SELECT 1 FROM authority_seats s \
         JOIN hr_people p ON p.id=s.person_id AND p.company_id=s.company_id \
         JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' \
         WHERE s.company_id=$1 AND s.scope_id=$1 AND s.kind IN ('ceo','hr') \
         AND iam_same_person(p.user_id,$3,s.company_id) \
         AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint \
         AND p.status='active' AND p.merged_into_id IS NULL) ok) \
         INSERT INTO command_assertions(command_id,step,ok) \
         SELECT $4,'appointment-power',ok::bigint FROM authority",
    )
    .bind(request.company_id)
    .bind(request.assignment_id)
    .bind(request.user_id)
    .bind(request.command_key)
    .execute(&mut *connection)
    .await;
    match inserted {
        Ok(_) => {}
        Err(sqlx::Error::Database(failure)) if failure.code().as_deref() == Some("23514") => {
            return Err(business(
                FailureKind::Forbidden,
                "APPOINTMENT_AUTHORITY",
                "The current owner, CEO or HR appointee must make this appointment.",
            ));
        }
        Err(failure) => return Err(failure.into()),
    }
    // Exact `authority_appointment_insert` source (`$n` renders `?` binds).
    sqlx::query(
        "INSERT INTO authority_appointments(id,company_id,kind,scope_id,version,position_id,person_id,\
         effective_at,appointed_by,reason,provenance,command_id,created_at) \
         VALUES($1,$2,'head',$3,$4,$5,$6,$7,$8,$9,'explicit',$10,$11)",
    )
    .bind(format!("appointment-{}", request.command_key))
    .bind(request.company_id)
    .bind(request.department_id)
    .bind(request.version)
    .bind(position_id)
    .bind(request.person_id)
    .bind(request.now)
    .bind(request.user_id)
    .bind(request.reason)
    .bind(request.command_key)
    .bind(request.now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_match_the_retained_iso_slice() {
        assert_eq!(utc_date(1_700_000_000_000), "2023-11-14");
        assert_eq!(previous_date("2023-01-01"), "2022-12-31");
        assert_eq!(year_of("2026-05-02"), 2026);
    }

    #[test]
    fn managed_leave_policy_key_matches_the_retained_pattern() {
        let managed = |key: &str| {
            key == "legacy-untracked"
                || (key.len() == 15
                    && key.starts_with("level-")
                    && key.ends_with("-default")
                    && key.as_bytes()[6].is_ascii_digit()
                    && (b'1'..=b'6').contains(&key.as_bytes()[6]))
        };
        assert!(managed("level-3-default"));
        assert!(!managed("custom-policy"));
    }
}
