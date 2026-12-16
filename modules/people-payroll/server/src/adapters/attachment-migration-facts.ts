import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
export function attachmentMigrationpeoplepayroll(database:SqlDatabase){return {
readReconcileAttachmentStoragePaymentExports(){return nativePeoplePayrollReadAll<{id:string;file_key:string;file_checksum:string|null}>('people_payroll_rd_attachment_migration_payment_exports',[],database);},
readReconcileAttachmentStoragePayrollReviewExports(){return nativePeoplePayrollReadAll<{id:string;file_key:string;checksum_sha256:string}>('people_payroll_rd_attachment_migration_payroll_review_exports',[],database);}};}
