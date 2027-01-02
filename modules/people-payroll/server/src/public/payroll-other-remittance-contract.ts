import {payrollOtherBankEvidenceIgnoreSchema} from '@erpx/people-payroll-server/domain/payroll-other-remittance';
import type {z} from 'zod';
export type PayrollOtherBankEvidenceIgnoreInput=z.infer<typeof payrollOtherBankEvidenceIgnoreSchema>;
export {payrollOtherDescriptions} from '@erpx/people-payroll-server/domain/payroll-other-remittance';
export type {PayrollOtherLiabilityKind,PayrollOtherRemittanceInput,PayrollOtherBankEvidenceInput,PayrollOtherRemittanceResult,PayrollOtherBankEvidenceResult,PayrollOtherBankEvidenceIgnoreResult} from '@erpx/people-payroll-server/domain/payroll-other-remittance';
