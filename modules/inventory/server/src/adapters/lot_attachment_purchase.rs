//! Owner-local lot attachment read witness for Files operations.
//!
//! Rust port of the retained TypeScript
//! `authorizeInventoryLotAttachmentRead`
//! (`adapters/lot-attachment-purchases.ts`), the **first** witness
//! in the retained Files dispatcher chain (right after the generic
//! scope decision, before the commerce-product witness):
//!
//! 1. outside `inventory_lot`, for any non-read operation, or with
//!    commerce enforcement disabled, there is nothing to check
//!    (`Ok(None)`, no port call);
//! 2. purchased codes are read for `supply.stock` and
//!    `inventory.stock-core` through the composition-supplied
//!    [`InventoryPurchasedAccessCodesPort`]; the retained
//!    capability selection is code-based: `supply.stock` when its
//!    `history` decision is `GRANTED`, otherwise the included
//!    foundation `inventory.stock-core` — existing Supply stock or
//!    the foundation permits retained read history only;
//! 3. the selected capability's `history` purpose is checked:
//!    shadow never refuses (raw codes still select, exactly like
//!    retained `readPurchasedAccesses`); enforced refusal surfaces
//!    the exact decision code (`PACKAGE_REQUIRED` /
//!    `PACKAGE_DRAINING` / `PACKAGE_INACTIVE` /
//!    `DEPENDENCY_REQUIRED`) with the retained
//!    `checkPurchasedCapability` message — the codes-aware port
//!    exists precisely so this, unlike the boolean-axes witnesses,
//!    keeps the code split composition-side mapping 1:1.
//!
//! There are no owner reads in this witness: the complete original
//! Files IAM/Company policy has already authorized the target
//! before this runs, and lot/serial evidence is shared stock
//! property. Unbound composition fails loud via
//! [`UnavailableInventoryPurchasedAccessCodesPort`].
//!
//! Composition binding contract: implement
//! [`InventoryPurchasedAccessCodesPort`] over the Commercial
//! reader's `PurchasedAccess.codes` (raw decisions in every
//! non-disabled mode), then call
//! [`authorize_inventory_lot_attachment_read_pg`] in the Files
//! authorize chain at the retained position (immediately after the
//! generic scope decision), returning the selected capability for
//! observability — retained callers ignore it.
use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryPackageDecisionCode, InventoryPurchasedAccessCodesPort,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;
type TxResult<T> = Result<T, Error>;

/// Contract version of this purchase-witness port.
pub const CONTRACT_VERSION: &str = "inventory.lot-attachment-purchase.v1";

/// The only target type this witness covers.
pub const LOT_ATTACHMENT_TARGET_TYPE: &str = "inventory_lot";

/// Existing Supply stock capability, selected when its history
/// decision is `GRANTED`.
pub const LOT_SUPPLY_CAPABILITY: &str = "supply.stock";

/// Included stock foundation, selected otherwise.
pub const LOT_CORE_CAPABILITY: &str = "inventory.stock-core";

/// Attachment operation, mirroring the TypeScript
/// `AttachmentOperation` union. Only reads are witnessed; every
/// other operation returns before any purchase read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LotAttachmentOperation {
    Read,
    Write,
    Bind,
    Publish,
    Withdraw,
    Revoke,
    RevokeHistory,
}

impl LotAttachmentOperation {
    pub fn is_read(self) -> bool {
        matches!(self, Self::Read)
    }

    /// Wire spelling used by the TypeScript policy surface.
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            "bind" => Some(Self::Bind),
            "publish" => Some(Self::Publish),
            "withdraw" => Some(Self::Withdraw),
            "revoke" => Some(Self::Revoke),
            "revoke-history" => Some(Self::RevokeHistory),
            _ => None,
        }
    }
}

/// Retained capability selection (`access['supply.stock']
/// .codes.history === 'GRANTED' ? 'supply.stock' :
/// 'inventory.stock-core'`).
pub fn lot_attachment_capability(
    supply_stock_history: InventoryPackageDecisionCode,
) -> &'static str {
    if supply_stock_history.is_granted() {
        LOT_SUPPLY_CAPABILITY
    } else {
        LOT_CORE_CAPABILITY
    }
}

fn package_denied(code: InventoryPackageDecisionCode) -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        code.wire(),
        "This package does not permit the requested work.",
    )
}

/// Retained `authorizeInventoryLotAttachmentRead` read half.
/// Returns the selected capability (`supply.stock` /
/// `inventory.stock-core`) for observability, or `Ok(None)` when
/// the witness does not run (outside `inventory_lot`, non-read
/// operation, or disabled enforcement — no port call in any case).
pub async fn authorize_inventory_lot_attachment_read_pg(
    connection: &mut PgConnection,
    company_id: &str,
    target_type: &str,
    operation: LotAttachmentOperation,
    mode: InventoryEnforcementMode,
    now: TimestampMillis,
    codes: &dyn InventoryPurchasedAccessCodesPort,
) -> TxResult<Option<&'static str>> {
    if target_type != LOT_ATTACHMENT_TARGET_TYPE
        || !operation.is_read()
        || mode == InventoryEnforcementMode::Disabled
    {
        return Ok(None);
    }
    let accesses = codes
        .purchased_access_codes(
            connection,
            company_id,
            &[LOT_SUPPLY_CAPABILITY, LOT_CORE_CAPABILITY],
            mode,
            now,
        )
        .await?;
    let supply_history = accesses
        .get(LOT_SUPPLY_CAPABILITY)
        .map(|access| access.history);
    let capability = match supply_history {
        Some(code) => lot_attachment_capability(code),
        // Retained would dereference the missing entry; the port
        // contract resolves every requested capability, and an
        // absent `supply.stock` entry is by construction not
        // GRANTED, so the foundation is selected (and its own
        // entry decides below, fail-closed when also absent).
        None => LOT_CORE_CAPABILITY,
    };
    if mode == InventoryEnforcementMode::Enforced {
        match accesses.get(capability).map(|access| access.history) {
            Some(code) if code.is_granted() => {}
            Some(code) => return Err(package_denied(code).into()),
            None => {
                return Err(package_denied(InventoryPackageDecisionCode::PackageRequired).into());
            }
        }
    }
    Ok(Some(capability))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::adapters::flow_purchase_guard::{
        InventoryPurchasedAccessCodes, UnavailableInventoryPurchasedAccessCodesPort,
    };
    use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const NOW: i64 = 1_700_000_000_000;

    fn codes(history: InventoryPackageDecisionCode) -> InventoryPurchasedAccessCodes {
        InventoryPurchasedAccessCodes {
            new_work: InventoryPackageDecisionCode::Granted,
            settle_existing: InventoryPackageDecisionCode::Granted,
            history,
        }
    }

    /// Scripted raw decision codes per capability (shadow still
    /// reports raw codes, exactly like retained); records calls so
    /// skip paths can prove the port was never consulted.
    struct FakeCodes {
        scripted: BTreeMap<String, InventoryPurchasedAccessCodes>,
        calls: AtomicUsize,
    }

    impl FakeCodes {
        fn new(
            supply_history: InventoryPackageDecisionCode,
            core_history: InventoryPackageDecisionCode,
        ) -> Self {
            Self {
                scripted: BTreeMap::from([
                    (LOT_SUPPLY_CAPABILITY.to_owned(), codes(supply_history)),
                    (LOT_CORE_CAPABILITY.to_owned(), codes(core_history)),
                ]),
                calls: AtomicUsize::new(0),
            }
        }
    }

    impl InventoryPurchasedAccessCodesPort for FakeCodes {
        fn purchased_access_codes<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            company: &'a str,
            capabilities: &'a [&'a str],
            _mode: InventoryEnforcementMode,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, BTreeMap<String, InventoryPurchasedAccessCodes>, BusinessError>
        {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                assert_eq!(company, "company");
                assert_eq!(capabilities, [LOT_SUPPLY_CAPABILITY, LOT_CORE_CAPABILITY]);
                Ok(capabilities
                    .iter()
                    .filter_map(|capability| {
                        self.scripted
                            .get(*capability)
                            .map(|codes| ((*capability).to_owned(), *codes))
                    })
                    .collect())
            })
        }
    }

    fn code(error: Error) -> (FailureKind, String, String) {
        match error {
            PgTransactionError::Business(error) => (
                error.kind,
                error.code.to_string(),
                error.message.to_string(),
            ),
            PgTransactionError::Persistence(error) => {
                panic!("business error must stay business: {error:?}")
            }
        }
    }

    #[test]
    fn capability_selection_and_code_wire_match_retained() {
        use InventoryPackageDecisionCode as Code;
        assert_eq!(lot_attachment_capability(Code::Granted), "supply.stock");
        for code in [
            Code::PackageRequired,
            Code::PackageDraining,
            Code::PackageInactive,
            Code::DependencyRequired,
        ] {
            assert_eq!(
                lot_attachment_capability(code),
                "inventory.stock-core",
                "{code:?}"
            );
            assert!(!code.is_granted());
        }
        assert!(Code::Granted.is_granted());
        assert_eq!(Code::Granted.wire(), "GRANTED");
        assert_eq!(Code::PackageRequired.wire(), "PACKAGE_REQUIRED");
        assert_eq!(Code::PackageDraining.wire(), "PACKAGE_DRAINING");
        assert_eq!(Code::PackageInactive.wire(), "PACKAGE_INACTIVE");
        assert_eq!(Code::DependencyRequired.wire(), "DEPENDENCY_REQUIRED");
        assert_eq!(Code::from_wire("GRANTED"), Some(Code::Granted));
        assert_eq!(Code::from_wire("granted"), None);
        assert_eq!(LOT_ATTACHMENT_TARGET_TYPE, "inventory_lot");
        assert_eq!(
            LotAttachmentOperation::from_wire("read"),
            Some(LotAttachmentOperation::Read)
        );
        assert_eq!(
            LotAttachmentOperation::from_wire("bind"),
            Some(LotAttachmentOperation::Bind)
        );
        assert_eq!(LotAttachmentOperation::from_wire("delete"), None);
    }

    // The witness performs no owner reads: the fake codes port never
    // touches the connection, so proofs run on a leased fixture
    // database handle (skipped without a test admin URL, like every
    // other DB-gated proof in this crate).
    #[tokio::test]
    async fn lot_attachment_read_witness_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let now = TimestampMillis::new(NOW);
            let enforced = InventoryEnforcementMode::Enforced;
            use InventoryPackageDecisionCode as Code;
            use LotAttachmentOperation as Op;

            // Skip paths never consult the codes port: wrong target
            // type, non-read operation, disabled enforcement.
            let fake = FakeCodes::new(Code::PackageRequired, Code::PackageRequired);
            for (target_type, operation, mode) in [
                ("stock_count", Op::Read, enforced),
                ("inventory_lot", Op::Bind, enforced),
                ("inventory_lot", Op::Publish, enforced),
                (
                    "inventory_lot",
                    Op::Read,
                    InventoryEnforcementMode::Disabled,
                ),
            ] {
                let selected = authorize_inventory_lot_attachment_read_pg(
                    &mut connection,
                    "company",
                    target_type,
                    operation,
                    mode,
                    now,
                    &fake,
                )
                .await
                .unwrap();
                assert_eq!(selected, None, "{target_type} {operation:?}");
            }
            assert_eq!(fake.calls.load(Ordering::SeqCst), 0);

            // GRANTED supply history selects supply.stock and passes.
            let fake = FakeCodes::new(Code::Granted, Code::PackageRequired);
            let selected = authorize_inventory_lot_attachment_read_pg(
                &mut connection,
                "company",
                "inventory_lot",
                Op::Read,
                enforced,
                now,
                &fake,
            )
            .await
            .unwrap();
            assert_eq!(selected, Some("supply.stock"));
            assert_eq!(fake.calls.load(Ordering::SeqCst), 1);

            // Non-granted supply history falls back to the included
            // foundation, which then decides on its own code.
            let fake = FakeCodes::new(Code::PackageInactive, Code::Granted);
            let selected = authorize_inventory_lot_attachment_read_pg(
                &mut connection,
                "company",
                "inventory_lot",
                Op::Read,
                enforced,
                now,
                &fake,
            )
            .await
            .unwrap();
            assert_eq!(selected, Some("inventory.stock-core"));

            // Enforced denials surface the exact decision code of
            // the selected capability, retained message.
            for (supply, core, expected) in [
                (
                    Code::PackageRequired,
                    Code::PackageRequired,
                    "PACKAGE_REQUIRED",
                ),
                (
                    Code::PackageDraining,
                    Code::PackageDraining,
                    "PACKAGE_DRAINING",
                ),
                (
                    Code::PackageInactive,
                    Code::DependencyRequired,
                    "DEPENDENCY_REQUIRED",
                ),
                (Code::Granted, Code::Granted, "unreachable"),
            ] {
                if expected == "unreachable" {
                    continue;
                }
                let fake = FakeCodes::new(supply, core);
                let error = authorize_inventory_lot_attachment_read_pg(
                    &mut connection,
                    "company",
                    "inventory_lot",
                    Op::Read,
                    enforced,
                    now,
                    &fake,
                )
                .await
                .unwrap_err();
                assert_eq!(
                    code(error),
                    (
                        FailureKind::Forbidden,
                        expected.to_owned(),
                        "This package does not permit the requested work.".into()
                    ),
                    "supply={supply:?} core={core:?}"
                );
            }

            // Shadow never refuses, but selection still follows the
            // raw supply code.
            let fake = FakeCodes::new(Code::PackageInactive, Code::PackageInactive);
            let selected = authorize_inventory_lot_attachment_read_pg(
                &mut connection,
                "company",
                "inventory_lot",
                Op::Read,
                InventoryEnforcementMode::Shadow,
                now,
                &fake,
            )
            .await
            .unwrap();
            assert_eq!(selected, Some("inventory.stock-core"));

            // Unbound codes port fails loud.
            let error = authorize_inventory_lot_attachment_read_pg(
                &mut connection,
                "company",
                "inventory_lot",
                Op::Read,
                enforced,
                now,
                &UnavailableInventoryPurchasedAccessCodesPort,
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (
                    FailureKind::Unavailable,
                    "INVENTORY_PURCHASE_ACCESS_UNAVAILABLE".into(),
                    "Bind the inventory purchased-access codes port.".into()
                )
            );
        })
        .await;
    }
}
