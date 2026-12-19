use crate::adapters::work_capability_probes::{
    EXPENSE_CREATION_CAPABILITY, PeopleEnforcementMode,
};
use crate::adapters::work_intake_review_backend::{
    ExpenseDetailPurchase, ExpenseDetailPurchaseProbe, LeavePurchaseProbe,
};
use erpx_commercial_server::public::capability_decision::{
    PgCapabilityDecisionReader, PurchasedAccess,
};
use erpx_commercial_server::public::purchases::{
    CommercialCatalogue, PackageEnforcementMode, current_package_catalogue,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::sync::Arc;

pub const WORKFORCE_PURCHASE_CAPABILITY: &str = "people.workforce";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORK_INTAKE_REVIEW_BACKEND_UNAVAILABLE",
        "The native Work intake/review service is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn package_mode(mode: PeopleEnforcementMode) -> PackageEnforcementMode {
    match mode {
        PeopleEnforcementMode::Disabled => PackageEnforcementMode::Disabled,
        PeopleEnforcementMode::Shadow => PackageEnforcementMode::Shadow,
        PeopleEnforcementMode::Enforced => PackageEnforcementMode::Enforced,
    }
}

fn controls_value(access: &PurchasedAccess) -> Value {
    json!({
        "newWork": access.new_work,
        "settleExisting": access.settle_existing,
        "history": access.history,
        "revision": access.revision,
    })
}

fn detail_of(access: &PurchasedAccess) -> ExpenseDetailPurchase {
    ExpenseDetailPurchase {
        new_work: access.new_work,
        settle_existing: access.settle_existing,
        history: access.history,
    }
}

async fn purchased(
    catalogue: &CommercialCatalogue,
    connection: &mut PgConnection,
    company_id: &str,
    capability: &str,
    mode: PeopleEnforcementMode,
    now: TimestampMillis,
) -> Result<PurchasedAccess, BusinessError> {
    let company = CompanyId::new(company_id.to_owned()).map_err(|_| unavailable())?;
    PgCapabilityDecisionReader::new(company, connection, catalogue)
        .access(capability, package_mode(mode), now)
        .await
        .map_err(business)
}

pub struct PgWorkforcePurchaseProbe {
    catalogue: Arc<CommercialCatalogue>,
}

impl PgWorkforcePurchaseProbe {
    pub fn new(catalogue: Arc<CommercialCatalogue>) -> Self {
        Self { catalogue }
    }

    pub fn with_current_catalogue() -> Result<Self, BusinessError> {
        Ok(Self::new(Arc::new(current_package_catalogue()?)))
    }
}

impl LeavePurchaseProbe for PgWorkforcePurchaseProbe {
    fn leave_purchase_controls<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        mode: PeopleEnforcementMode,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<Value>, BusinessError> {
        Box::pin(async move {
            let access = purchased(
                &self.catalogue,
                connection,
                company_id,
                WORKFORCE_PURCHASE_CAPABILITY,
                mode,
                now,
            )
            .await?;
            Ok(Some(controls_value(&access)))
        })
    }
}

pub struct PgExpenseDetailPurchaseProbe {
    catalogue: Arc<CommercialCatalogue>,
}

impl PgExpenseDetailPurchaseProbe {
    pub fn new(catalogue: Arc<CommercialCatalogue>) -> Self {
        Self { catalogue }
    }

    pub fn with_current_catalogue() -> Result<Self, BusinessError> {
        Ok(Self::new(Arc::new(current_package_catalogue()?)))
    }
}

impl ExpenseDetailPurchaseProbe for PgExpenseDetailPurchaseProbe {
    fn expense_detail_purchase<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        mode: PeopleEnforcementMode,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, ExpenseDetailPurchase, BusinessError> {
        Box::pin(async move {
            let access = purchased(
                &self.catalogue,
                connection,
                company_id,
                EXPENSE_CREATION_CAPABILITY,
                mode,
                now,
            )
            .await?;
            Ok(detail_of(&access))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_commercial_server::public::capability_decision::{
        PurchasedAccessCodes, purchased_access,
    };
    use erpx_commercial_server::public::purchases::{
        CompanyPurchaseFacts, PackageDecisionCode,
    };

    fn access(new_work: bool, settle_existing: bool, history: bool, revision: &str) -> PurchasedAccess {
        PurchasedAccess {
            new_work,
            settle_existing,
            history,
            revision: revision.to_owned(),
            codes: PurchasedAccessCodes {
                new_work: PackageDecisionCode::Granted,
                settle_existing: PackageDecisionCode::Granted,
                history: PackageDecisionCode::Granted,
            },
        }
    }

    #[test]
    fn modes_map_exactly() {
        assert_eq!(
            package_mode(PeopleEnforcementMode::Disabled),
            PackageEnforcementMode::Disabled
        );
        assert_eq!(
            package_mode(PeopleEnforcementMode::Shadow),
            PackageEnforcementMode::Shadow
        );
        assert_eq!(
            package_mode(PeopleEnforcementMode::Enforced),
            PackageEnforcementMode::Enforced
        );
    }

    #[test]
    fn controls_value_is_the_minimal_presentation_object() {
        let value = controls_value(&access(true, false, true, "r9"));
        assert_eq!(
            value,
            json!({"newWork": true, "settleExisting": false, "history": true, "revision": "r9"})
        );
    }

    #[test]
    fn detail_of_drops_revision_and_codes() {
        assert_eq!(
            detail_of(&access(false, true, false, "r3")),
            ExpenseDetailPurchase {
                new_work: false,
                settle_existing: true,
                history: false,
            }
        );
    }

    #[test]
    fn current_catalogue_resolves_both_capabilities() {
        let catalogue = current_package_catalogue().unwrap();
        let facts = CompanyPurchaseFacts {
            grants: Vec::new(),
            history: Vec::new(),
        };
        for capability in [WORKFORCE_PURCHASE_CAPABILITY, EXPENSE_CREATION_CAPABILITY] {
            let disabled = purchased_access(
                &catalogue,
                &facts,
                "company-1",
                capability,
                PackageEnforcementMode::Disabled,
                TimestampMillis::new(0),
            )
            .unwrap();
            assert_eq!(controls_value(&disabled)["revision"], "disabled");
            assert_eq!(
                detail_of(&disabled),
                ExpenseDetailPurchase {
                    new_work: true,
                    settle_existing: true,
                    history: true,
                }
            );
        }
    }

    #[test]
    fn probes_construct_from_current_catalogue() {
        assert!(PgWorkforcePurchaseProbe::with_current_catalogue().is_ok());
        assert!(PgExpenseDetailPurchaseProbe::with_current_catalogue().is_ok());
    }
}
