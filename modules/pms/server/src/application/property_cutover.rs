//! Native PMS property cutover-facts use case.
//!
//! This is the read the retained import flow performs through its snapshot
//! before `checkCutover`: one bounded Company/Property selection returning
//! the property version, open business date, state, THB/chart/approval
//! config facts and branch. The repository is a read-only PMS port bound to
//! the caller's connection; this layer validates the selection, conceals a
//! missing or foreign property as absence, and applies the retained gate.
//! No SQL, no lock and no command receipt lives here.
use crate::domain::property_cutover::{CutoverFacts, check_cutover, not_found, validate};
use erpx_platform_shared_server::public::BusinessError;
use std::{future::Future, pin::Pin};

pub type PmsPropertyCutoverFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// Read-only PMS property-cutover repository. One method, no authority of
/// its own; the caller supplies the connection and the Company selection.
pub trait PmsPropertyCutoverRepository: Send {
    type Error: From<BusinessError> + Send;

    fn cutover_facts<'a>(
        &'a mut self,
        company_id: &'a str,
        property_id: &'a str,
    ) -> PmsPropertyCutoverFuture<'a, Option<CutoverFacts>, Self::Error>;
}

/// Load the cutover facts for one Company-scoped property. A missing or
/// foreign property reads as `Ok(None)`; the gate helper below turns that
/// absence into the retained `PMS_NOT_FOUND` concealment.
pub async fn property_cutover_facts<R: PmsPropertyCutoverRepository>(
    company_id: &str,
    property_id: &str,
    repository: &mut R,
) -> Result<Option<CutoverFacts>, R::Error> {
    validate(company_id, property_id)?;
    repository.cutover_facts(company_id, property_id).await
}

/// Load the facts and apply the retained `checkCutover` gate for one
/// definition (`expectedVersion`, `cutoverDate`). This is the hook the
/// import commands call immediately after their replay check (preview) or
/// batch load (approve/apply), on the same connection and unit.
pub async fn check_property_cutover<R: PmsPropertyCutoverRepository>(
    company_id: &str,
    property_id: &str,
    expected_version: i64,
    cutover_date: &str,
    repository: &mut R,
) -> Result<CutoverFacts, R::Error> {
    let facts = property_cutover_facts(company_id, property_id, repository)
        .await?
        .ok_or_else(|| R::Error::from(not_found()))?;
    check_cutover(&facts, expected_version, cutover_date).map_err(R::Error::from)?;
    Ok(facts)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        facts: Option<CutoverFacts>,
        calls: usize,
    }

    impl PmsPropertyCutoverRepository for Fake {
        type Error = BusinessError;

        fn cutover_facts<'a>(
            &'a mut self,
            _company_id: &'a str,
            _property_id: &'a str,
        ) -> PmsPropertyCutoverFuture<'a, Option<CutoverFacts>, Self::Error> {
            self.calls += 1;
            let facts = self.facts.clone();
            Box::pin(async move { Ok(facts) })
        }
    }

    fn facts() -> CutoverFacts {
        CutoverFacts {
            property_version: 3,
            business_date: "2026-11-01".into(),
            state: "open".into(),
            currency: Some("THB".into()),
            currency_scale: 2,
            chart_id: Some("chart-1".into()),
            accounts: crate::domain::property_cutover::CutoverAccounts::default(),
            approved_by: Some("reviewer".into()),
            branch_id: "north".into(),
            name: "Riverside".into(),
            revision: Some(serde_json::json!(1)),
            pricing: crate::domain::import_simulate::PricingConfig::default(),
            booking: None,
        }
    }

    #[tokio::test]
    async fn loads_facts_and_passes_the_gate() {
        let mut repo = Fake {
            facts: Some(facts()),
            calls: 0,
        };
        let loaded = check_property_cutover("company", "property-1", 3, "2026-11-01", &mut repo)
            .await
            .unwrap();
        assert_eq!(loaded.branch_id, "north");
        assert_eq!(loaded.chart_id.as_deref(), Some("chart-1"));
        assert_eq!(repo.calls, 1);
    }

    #[tokio::test]
    async fn missing_property_is_concealed_as_not_found() {
        let mut missing = Fake {
            facts: None,
            calls: 0,
        };
        assert!(
            property_cutover_facts("company", "property-x", &mut missing)
                .await
                .unwrap()
                .is_none()
        );
        let mut repo = Fake {
            facts: None,
            calls: 0,
        };
        assert_eq!(
            check_property_cutover("company", "property-x", 1, "2026-11-01", &mut repo)
                .await
                .unwrap_err()
                .code,
            "PMS_NOT_FOUND"
        );
    }

    #[tokio::test]
    async fn gate_rejects_stale_version_before_any_other_failure() {
        let mut repo = Fake {
            facts: Some(facts()),
            calls: 0,
        };
        assert_eq!(
            check_property_cutover("company", "property-1", 2, "2026-11-01", &mut repo)
                .await
                .unwrap_err()
                .code,
            "PMS_IMPORT_STALE"
        );
    }

    #[tokio::test]
    async fn invalid_selection_never_reaches_the_repository() {
        let mut repo = Fake {
            facts: Some(facts()),
            calls: 0,
        };
        let bad_property = "x".repeat(161);
        assert_eq!(
            property_cutover_facts("company", &bad_property, &mut repo)
                .await
                .unwrap_err()
                .code,
            "PMS_CUTOVER_FACTS_REQUEST_INVALID"
        );
        assert_eq!(repo.calls, 0);
    }
}
