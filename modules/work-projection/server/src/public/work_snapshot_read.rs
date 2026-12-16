//! Native Work Projection snapshot composition contract.
pub use crate::adapters::work_snapshot_read::{
    DomainWorkProbe, EXPENSE_WORK_LABEL, LEAVE_WORK_LABEL, NativeWorkSnapshot,
    STAFF_TASK_WORK_LABEL, STOCK_COUNT_WORK_LABEL, TRANSFER_WORK_LABEL, WorkSnapshotOptions,
    read_native_work_snapshot, read_native_work_snapshot_with_domain_probe,
    read_native_work_snapshot_with_options,
};
pub use crate::adapters::work_snapshot_sources::{
    BenefitWorkRows, CrmWorkPresentationRow, CustomerAccessWorkRows,
    CustomerFollowupWorkPresentationRow, EmployeeRequestWorkPresentationRow, ExpenseWorkAuthority,
    ExpenseWorkRow, FieldFinancialWorkRows, FinanceExpansionWorkRows,
    LandedCostWorkPresentationRow, LeaveWorkRow, LegalApprovalWorkRow, LegalAssignedTaskWorkRow,
    LegalWorkRow, LegalWorkRows, ManufacturingWorkPresentationRow, OvertimeWorkPresentationRow,
    PeopleLifecycleWorkPresentationRow, PmsWorkPresentationRow, PmsWorkPurchaseTransport,
    PmsWorkRows, PosWorkPresentationRow, PosWorkRows, ProjectHandoffWorkPresentationRow,
    QualityAlertWorkRow, RefundWorkRows, RetirementWorkPresentationRow, RfqWorkPresentationRow,
    StaffTaskWorkRow, StockCountWorkAuthority, StockCountWorkRow, SupplierBatchWorkPresentationRow,
    SupplierBillWorkRows, SupplierPromiseWorkPresentationRow, SupportAlertWorkRows,
    TalentWorkPresentationRow, TransferWorkAuthority, TransferWorkRow, TransitWorkPresentationRow,
};
