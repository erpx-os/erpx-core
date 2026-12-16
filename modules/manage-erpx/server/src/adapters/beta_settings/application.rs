//! Application port and handler for the native beta settings owner facts.
//!
//! No SQL lives here: the sqlx adapter implements the owner port and this
//! handler only enforces the Company and month boundaries and the response
//! invariants.

use crate::adapters::beta_settings::domain::{
    BetaSettingsFacts, invalid_request, valid_month,
};
use crate::adapters::native_lane_34::domain::valid_company_id;
use erpx_platform_shared_server::public::BusinessError;
use std::{future::Future, pin::Pin};

pub type BetaSettingsFuture<'a> =
    Pin<Box<dyn Future<Output = Result<BetaSettingsFacts, BusinessError>> + Send + 'a>>;

/// Owner settings port. The Postgres adapter owns both registered
/// statements, their bind order and the transaction; the HTTP router only
/// transports the validated result.
pub trait BetaSettingsQuery: Send + Sync {
    fn settings<'a>(&'a self, company: &'a str, month: &'a str) -> BetaSettingsFuture<'a>;
}

/// Validate the Company scope and month, run the owner read and pin the
/// projection.
pub async fn load(
    query: &dyn BetaSettingsQuery,
    company: &str,
    month: &str,
) -> Result<BetaSettingsFacts, BusinessError> {
    if !valid_company_id(company) || !valid_month(month) {
        return Err(invalid_request());
    }
    query.settings(company, month).await?.validated()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::beta_settings::domain::{
        BetaSettingsPolicy, BetaSettingsUsage, unavailable,
    };

    struct Stub {
        fail: bool,
    }

    impl BetaSettingsQuery for Stub {
        fn settings<'a>(&'a self, company: &'a str, month: &'a str) -> BetaSettingsFuture<'a> {
            let company = company.to_owned();
            let month = month.to_owned();
            let fail = self.fail;
            Box::pin(async move {
                if fail {
                    return Err(unavailable());
                }
                Ok(BetaSettingsFacts {
                    policy: Some(BetaSettingsPolicy {
                        company_id: company,
                        member_limit: 10,
                        branch_limit: 3,
                        ai_monthly_limit: 100,
                        storage_bytes: 1_000,
                        created_at: 1_700_000_000_000,
                    }),
                    usage: Some(BetaSettingsUsage {
                        requests: if month == "2026-01" { 1 } else { 0 },
                        input_tokens: Some(7),
                        output_tokens: Some(9),
                    }),
                })
            })
        }
    }

    #[tokio::test]
    async fn load_returns_the_pinned_owner_facts() {
        let facts = load(&Stub { fail: false }, "acme:co", "2026-01")
            .await
            .expect("facts");
        assert_eq!(facts.policy.expect("policy").company_id, "acme:co");
        assert_eq!(facts.usage.expect("usage").requests, 1);
    }

    #[tokio::test]
    async fn load_fails_closed_on_bad_company_month_and_owner_failure() {
        assert_eq!(
            load(&Stub { fail: false }, "bad/id", "2026-01")
                .await
                .unwrap_err(),
            invalid_request()
        );
        assert_eq!(
            load(&Stub { fail: false }, "acme:co", "2026-13")
                .await
                .unwrap_err(),
            invalid_request()
        );
        assert_eq!(
            load(&Stub { fail: false }, "acme:co", "")
                .await
                .unwrap_err(),
            invalid_request()
        );
        assert_eq!(
            load(&Stub { fail: true }, "acme:co", "2026-01")
                .await
                .unwrap_err(),
            unavailable()
        );
    }
}
