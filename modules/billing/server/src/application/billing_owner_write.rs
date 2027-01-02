use crate::domain::billing_owner_write::{
    BillingOwnerStatement, BillingOwnerWriteInput, OwnerWriteKind,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId};

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "BILLING_OWNER_WRITE_INVALID",
        "Review the Billing owner write request.",
    )
}

pub trait BillingOwnerStatementPort: Send {
    fn statement(
        &self,
        holding: &HoldingId,
        input: &BillingOwnerWriteInput,
    ) -> Result<BillingOwnerStatement, BusinessError>;
}

pub fn build_owner_write_with<P: BillingOwnerStatementPort>(
    port: &P,
    holding: &HoldingId,
    command: &BillingOwnerWriteInput,
) -> Result<BillingOwnerStatement, BusinessError> {
    OwnerWriteKind::parse(&command.kind).map_err(|_| invalid())?;
    if holding.as_str() == "h003" {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ERPX_NOT_CUSTOMER",
            "ERPX is not a customer billing account.",
        ));
    }
    port.statement(holding, command)
}
