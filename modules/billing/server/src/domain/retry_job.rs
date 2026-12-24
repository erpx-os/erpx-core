//! Native Billing job retry facts.
//!
//! The command requeues one Holding-owned billing job or a pending Stripe
//! inbox event. It never reconstructs an ambiguous Stripe operation and never
//! issues an invoice.

use crate::domain::command::{js_trim, request_invalid};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, RecordId};

const REASON_LIMIT: usize = 1_000;

#[derive(Clone, Debug)]
pub struct RetryJob {
    pub key: CommandKey,
    pub reason: String,
    pub job_id: RecordId,
}

impl RetryJob {
    pub fn validate(&self) -> Result<ValidatedRetryJob, BusinessError> {
        let reason = js_trim(&self.reason);
        if !(3..=REASON_LIMIT).contains(&reason.chars().count())
            || reason
                .chars()
                .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
            || self.job_id.as_str().is_empty()
            || self.job_id.as_str().chars().count() > 100
        {
            return Err(request_invalid());
        }
        Ok(ValidatedRetryJob {
            key: self.key.clone(),
            reason: reason.to_owned(),
            job_id: self.job_id.as_str().to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_id_bound_counts_unicode_scalars() {
        let job = RetryJob {
            key: CommandKey::new("billing:retry:1").unwrap(),
            reason: "needs retry".into(),
            job_id: RecordId::new("ก".repeat(100)).unwrap(),
        };
        assert!(job.validate().is_ok());
        let oversized = RetryJob {
            key: CommandKey::new("billing:retry:3").unwrap(),
            reason: "needs retry".into(),
            job_id: RecordId::new("ก".repeat(101)).unwrap(),
        };
        assert!(oversized.validate().is_err());
        let mut astral = RetryJob {
            key: CommandKey::new("billing:retry:2").unwrap(),
            reason: "😀".repeat(1000),
            job_id: RecordId::new("job-1").unwrap(),
        };
        assert!(astral.validate().is_ok());
        astral.reason = "ก".repeat(1001);
        assert!(astral.validate().is_err());
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedRetryJob {
    pub key: CommandKey,
    pub reason: String,
    pub job_id: String,
}
