import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {posFinanceRecordSourceReadLocks} from '@erpx/pos-server/public/finance-record-sources';
import {pmsFinanceRecordSourceReadLocks} from '@erpx/pms-server/public/finance-record-sources';
import {payrollFinanceRecordSourceReadLocks} from '@erpx/people-payroll-server/public/finance-record-sources';
import {financeSourceDocumentReadLeases} from '@erpx/finance-server/adapters/document-purchases';
import {nativeFinanceLock,nativeFinanceLockEffect} from './native-finance-lock';
import {nativeFinanceReadScalarFirst} from './native-finance-read';
/** Closed actual Finance File owners. Tax identity uses its separately
 * registered original approval/payment/certificate reader. */
export const financeAttachmentReadTables={
 finance_billing_correction:'finance_billing_corrections',finance_business_bill:'finance_business_billing_runs',finance_plan_edition:'finance_plan_editions',finance_book_rule:'finance_book_rules',finance_book_adjustment:'finance_book_adjustments',finance_bank_match_group:'finance_bank_match_groups',finance_collection_case:'finance_collection_cases',finance_business_contract:'finance_business_contracts',finance_recognition_run:'finance_recognition_runs',finance_instrument:'finance_instrument_editions',finance_instrument_run:'finance_instrument_runs',finance_asset_policy:'finance_asset_policy_editions',finance_asset_policy_run:'finance_asset_policy_runs',finance_group_report:'finance_group_report_editions',finance_ownership_interest:'finance_ownership_interests',finance_acquisition:'finance_acquisitions',finance_intercompany_pair:'finance_intercompany_document_pairs',finance_journal:'finance_journals',finance_bank_statement:'finance_bank_statements',finance_bank_transaction:'finance_bank_transactions',finance_period:'finance_periods',finance_accrual_schedule:'finance_accrual_schedules',finance_asset:'finance_assets',finance_lease:'finance_leases',finance_loan:'finance_loans',finance_revenue_contract:'finance_revenue_contracts',finance_payment:'finance_payments',finance_refund_obligation:'finance_refund_obligations',finance_supplier_batch:'finance_supplier_batches',
} as const;
export type FinanceAttachmentReadTarget=keyof typeof financeAttachmentReadTables;
export function isFinanceAttachmentReadTarget(target:string):target is FinanceAttachmentReadTarget{return Object.hasOwn(financeAttachmentReadTables,target);}
export async function financeAttachmentReadSourceLocks(database:SqlDatabase,companyId:string){return [
 ...await financeSourceDocumentReadLeases(database,companyId),posFinanceRecordSourceReadLocks(database),pmsFinanceRecordSourceReadLocks(database),payrollFinanceRecordSourceReadLocks(database),
 nativeFinanceLockEffect('finance_lock_attachment_read_sources_sre',[],database),
];}

/** Closed Manufacturing journal readers only. A pool marker selects this lease
 * path, never authority. Repeat raw marker selection after all leases and at
 * final read; a changed selection fails instead of upgrading/falling back. */
export async function manufacturingInitialStockJournalReadSourceLocks(database:SqlDatabase,companyId:string){return [
 ...(await nativeFinanceLock('finance_lock_company_package_grants_sre', [], database)),
 ...(await nativeFinanceLock('finance_lock_receipts_inventory_sre', [], database)),
 ...(await financeAttachmentReadSourceLocks(database,companyId)),
];}

/** POS Count journals use the same receipt-before-Count writer-safe order. */
export async function serviceInitialStockJournalReadSourceLocks(database:SqlDatabase,companyId:string){return [...(await nativeFinanceLock('finance_lock_company_package_grants_sre', [], database)),...(await nativeFinanceLock('finance_lock_receipts_inventory_sre', [], database)),...(await financeAttachmentReadSourceLocks(database,companyId))];}
export async function posInitialStockJournalReadSourceLocks(database:SqlDatabase,companyId:string){return [...(await nativeFinanceLock('finance_lock_company_package_grants_sre', [], database)),...(await nativeFinanceLock('finance_lock_receipts_inventory_sre', [], database)),...(await financeAttachmentReadSourceLocks(database,companyId))];}
const attachmentImageKinds:Record<FinanceAttachmentReadTarget,string>={finance_billing_correction:'finance_rd_attachment_image_finance_billing_correction',finance_business_bill:'finance_rd_attachment_image_finance_business_bill',finance_plan_edition:'finance_rd_attachment_image_finance_plan_edition',finance_book_rule:'finance_rd_attachment_image_finance_book_rule',finance_book_adjustment:'finance_rd_attachment_image_finance_book_adjustment',finance_bank_match_group:'finance_rd_attachment_image_finance_bank_match_group',finance_collection_case:'finance_rd_attachment_image_finance_collection_case',finance_business_contract:'finance_rd_attachment_image_finance_business_contract',finance_recognition_run:'finance_rd_attachment_image_finance_recognition_run',finance_instrument:'finance_rd_attachment_image_finance_instrument',finance_instrument_run:'finance_rd_attachment_image_finance_instrument_run',finance_asset_policy:'finance_rd_attachment_image_finance_asset_policy',finance_asset_policy_run:'finance_rd_attachment_image_finance_asset_policy_run',finance_group_report:'finance_rd_attachment_image_finance_group_report',finance_ownership_interest:'finance_rd_attachment_image_finance_ownership_interest',finance_acquisition:'finance_rd_attachment_image_finance_acquisition',finance_intercompany_pair:'finance_rd_attachment_image_finance_intercompany_pair',finance_journal:'finance_rd_attachment_image_finance_journal',finance_bank_statement:'finance_rd_attachment_image_finance_bank_statement',finance_bank_transaction:'finance_rd_attachment_image_finance_bank_transaction',finance_period:'finance_rd_attachment_image_finance_period',finance_accrual_schedule:'finance_rd_attachment_image_finance_accrual_schedule',finance_asset:'finance_rd_attachment_image_finance_asset',finance_lease:'finance_rd_attachment_image_finance_lease',finance_loan:'finance_rd_attachment_image_finance_loan',finance_revenue_contract:'finance_rd_attachment_image_finance_revenue_contract',finance_payment:'finance_rd_attachment_image_finance_payment',finance_refund_obligation:'finance_rd_attachment_image_finance_refund_obligation',finance_supplier_batch:'finance_rd_attachment_image_finance_supplier_batch'};
/** Full native headers and child evidence stay server-only. Included source
 * membership is closed owner SQL; the original File purchase reader decides
 * which actual owner capability is valid again after whole deferred effects. */
export function financeAttachmentReadSourceImage(database:SqlDatabase,companyId:string,target:FinanceAttachmentReadTarget,id:string){
 return nativeFinanceReadScalarFirst<string>(attachmentImageKinds[target],[id,companyId],database,'image');
}
