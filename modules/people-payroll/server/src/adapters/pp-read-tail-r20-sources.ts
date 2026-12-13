import 'server-only';
import contract from './pp-read-tail-r20-sources.json' with { type: 'json' };
/** Canonical byte-identical SELECT-only owner fragments shared across People Payroll
 * adapters (G4 read-tail r20): the literals' exact bytes now live in the Rust-owned
 * `pp-read-tail-r20-sources.json` contract (`pp_read_tail_r20_sources`); this adapter
 * carries no statement token and keeps the export shape unchanged. Consumers embed the
 * text inside composite snapshot/projection reads, so they cannot move to a native
 * point-read transport without a composition-mounted owner port (outside this scope).
 * Pure reads: no writes, locks or binds. */
export const PP_RD20_PAYROLL_RUNS_SQL = contract.ppRd20PayrollRuns;
export const PP_RD20_PAYROLL_POSTINGS_SQL = contract.ppRd20PayrollPostings;
export const PP_RD20_STATUTORY_REMITTANCES_SQL = contract.ppRd20StatutoryRemittances;
export const PP_RD20_PAYROLL_ITEMS_SQL = contract.ppRd20PayrollItems;
export const PP_RD20_PAYMENT_BATCHES_SQL = contract.ppRd20PaymentBatches;
export const PP_RD20_PAYMENT_BATCH_ITEMS_SQL = contract.ppRd20PaymentBatchItems;
export const PP_RD20_PAYROLL_PAYMENT_SETTLEMENTS_SQL = contract.ppRd20PayrollPaymentSettlements;
export const PP_RD20_PAYROLL_RECOVERIES_SQL = contract.ppRd20PayrollRecoveries;
export const PP_RD20_PAYROLL_ADVANCES_SQL = contract.ppRd20PayrollAdvances;
export const PP_RD20_PAYROLL_ADVANCE_REPAYMENTS_SQL = contract.ppRd20PayrollAdvanceRepayments;
export const PP_RD20_HR_ENGAGEMENTS_FROM_SQL = contract.ppRd20HrEngagementsFrom;
export const PP_RD20_LIFECYCLE_CASES_C_FROM_SQL = contract.ppRd20LifecycleCasesCFrom;
export const PP_RD20_LIFECYCLE_CASES_C_JOIN_SQL = contract.ppRd20LifecycleCasesCJoin;
export const PP_RD20_APPLIED_PACKAGES_AP_FROM_SQL = contract.ppRd20AppliedPackagesApFrom;
export const PP_RD20_HR_PEOPLE_H_JOIN_SQL = contract.ppRd20HrPeopleHJoin;
export const PP_RD20_HR_PEOPLE_P_COMPACT_JOIN_SQL = contract.ppRd20HrPeoplePCompactJoin;
export const PP_RD20_HR_ENGAGEMENTS_COMPACT_SQL = contract.ppRd20HrEngagementsCompact;
