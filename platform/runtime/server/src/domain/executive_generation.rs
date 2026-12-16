//! Pure cancel contract for Executive report generation jobs.
//!
//! Mirrors the retained TypeScript command
//! (`platform/runtime/server/src/application/executive/generation.ts:107`):
//! operation `executive.generation.cancel`, input `{jobId}`, result
//! `{id: jobId}`, and its single ownership-bound effect
//! `runtime_stmt_13` (`crate::adapters::native_command_sql`). The native
//! statement additionally binds `company_id`: the PostgreSQL holding
//! database can hold several companies, and the actor's current company is
//! part of the authority the composition ledger verifies before this effect
//! runs. Report-access authorization and the command receipt stay with the
//! caller (composition ledger), exactly as the TypeScript `reportAccess` +
//! `executeCommand` split; this module owns only the bounded request, its
//! validation and the effect's written form.
use erpx_platform_shared_server::public::BusinessError;
use serde::Deserialize;
use serde_json::{Value, json};

pub const CANCEL_OPERATION: &str = "executive.generation.cancel";

/// Binds in order: now, job id, report id, company id, user id, assignment id.
pub const CANCEL_SQL: &str = "UPDATE executive_generation_jobs SET state='cancelled',updated_at=$1 \
     WHERE id=$2 AND report_id=$3 AND company_id=$4 AND user_id=$5 AND assignment_id=$6 \
     AND state IN ('queued','running')";

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "EXECUTIVE_GENERATION_CANCEL_INVALID",
        "Provide one Executive generation job to cancel.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value
            .chars()
            .all(|character| !character.is_control() && !character.is_whitespace())
}

/// The ownership facts the cancel effect binds. `company_id`, `user_id` and
/// `assignment_id` come from the caller's current verified work authority,
/// never from the request body.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutiveGenerationCancel {
    pub company_id: String,
    pub report_id: String,
    pub job_id: String,
    pub user_id: String,
    pub assignment_id: String,
}

impl ExecutiveGenerationCancel {
    pub fn new(
        company_id: String,
        report_id: String,
        job_id: String,
        user_id: String,
        assignment_id: String,
    ) -> Result<Self, BusinessError> {
        let request = Self {
            company_id,
            report_id,
            job_id,
            user_id,
            assignment_id,
        };
        request.validate()?;
        Ok(request)
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if valid_id(&self.company_id)
            && valid_id(&self.report_id)
            && valid_id(&self.job_id)
            && valid_id(&self.user_id)
            && valid_id(&self.assignment_id)
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CancelBody {
    job_id: String,
}

/// The request body's only field, mirroring the retained route's
/// `{jobId: z.string()}` parse (`products/apps/ui/.../executive/[[...path]]/route.ts:96`),
/// bounded here instead of unbounded.
pub fn parse_job_id(body: &[u8]) -> Result<String, BusinessError> {
    let parsed: CancelBody = serde_json::from_slice(body).map_err(|_| invalid())?;
    if valid_id(&parsed.job_id) {
        Ok(parsed.job_id)
    } else {
        Err(invalid())
    }
}

/// Rows-affected outcome of the single cancel UPDATE. A zero-row update is
/// the retained command's success-no-op: the job is missing, belongs to
/// another company/report/user/assignment, or already reached a terminal
/// state (`ready`/`failed`/`cancelled`), and the receipt still commits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutiveGenerationCancelOutcome {
    Cancelled,
    NotActive,
}

impl ExecutiveGenerationCancelOutcome {
    pub fn from_rows(rows: u64) -> Self {
        if rows == 0 {
            Self::NotActive
        } else {
            Self::Cancelled
        }
    }

    pub fn cancelled(&self) -> bool {
        *self == Self::Cancelled
    }
}

/// The retained command result committed by the ledger: `{id: jobId}`.
pub fn cancel_result(job_id: &str) -> Value {
    json!({"id": job_id})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> ExecutiveGenerationCancel {
        ExecutiveGenerationCancel::new(
            "company".into(),
            "report-1".into(),
            "job-1".into(),
            "user-1".into(),
            "assignment-1".into(),
        )
        .unwrap()
    }

    #[test]
    fn valid_request_passes() {
        assert_eq!(request().validate(), Ok(()));
    }

    #[test]
    fn every_identity_field_is_bounded() {
        for field in 0..5 {
            let mut fields = ["company", "report-1", "job-1", "user-1", "assignment-1"];
            for bad in ["", "has space", "tab\tid", &"x".repeat(201)] {
                fields[field] = bad;
                let value: Vec<String> = fields.iter().map(|v| (*v).to_owned()).collect();
                let error = ExecutiveGenerationCancel::new(
                    value[0].clone(),
                    value[1].clone(),
                    value[2].clone(),
                    value[3].clone(),
                    value[4].clone(),
                )
                .unwrap_err();
                assert_eq!(error, invalid(), "field {field} bad {bad:?}");
            }
        }
    }

    #[test]
    fn parse_job_id_mirrors_route_body() {
        assert_eq!(
            parse_job_id(br#"{"jobId":"job-1"}"#).unwrap(),
            "job-1".to_owned()
        );
        for body in [
            &br#"{}"#[..],
            br#"{"jobId":""}"#,
            br#"{"jobId":7}"#,
            br#"{"jobId":"job-1","extra":true}"#,
            br#"{"jobid":"job-1"}"#,
            b"not json",
        ] {
            assert_eq!(parse_job_id(body), Err(invalid()), "body {body:?}");
        }
        let long = format!(r#"{{"jobId":"{}"}}"#, "x".repeat(201));
        assert_eq!(parse_job_id(long.as_bytes()), Err(invalid()));
    }

    #[test]
    fn cancel_sql_binds_actor_ownership_and_active_states() {
        assert_eq!(
            CANCEL_SQL,
            "UPDATE executive_generation_jobs SET state='cancelled',updated_at=$1 \
             WHERE id=$2 AND report_id=$3 AND company_id=$4 AND user_id=$5 AND assignment_id=$6 \
             AND state IN ('queued','running')"
        );
        assert_eq!(CANCEL_OPERATION, "executive.generation.cancel");
    }

    #[test]
    fn outcome_maps_rows_affected() {
        assert_eq!(
            ExecutiveGenerationCancelOutcome::from_rows(1),
            ExecutiveGenerationCancelOutcome::Cancelled
        );
        assert!(ExecutiveGenerationCancelOutcome::from_rows(1).cancelled());
        assert_eq!(
            ExecutiveGenerationCancelOutcome::from_rows(0),
            ExecutiveGenerationCancelOutcome::NotActive
        );
        assert!(!ExecutiveGenerationCancelOutcome::from_rows(0).cancelled());
    }

    #[test]
    fn result_shape_matches_retained_command() {
        assert_eq!(cancel_result("job-1"), json!({"id": "job-1"}));
    }
}
