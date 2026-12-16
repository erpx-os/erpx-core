import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
const scopeKinds:Record<string,string>={"leave_request":'people_payroll_rd_legacy_attachment_leave',"expense_claim":'people_payroll_rd_legacy_attachment_expense'};
type Scope={company_id:string;branch_id:string|null;department_id:string|null;version:number};
export function legacyAttachmentScopepeoplepayroll(db:SqlDatabase,kind:string,id:string){const nativeKind=scopeKinds[kind];if(!nativeKind)return Promise.resolve(null);return nativePeoplePayrollReadAll<Scope>(nativeKind,[id],db).then(result=>result.results[0]??null);}
export function legacyExpensePaymentScope(db:SqlDatabase,id:string){return nativePeoplePayrollReadAll<Scope>('people_payroll_rd_legacy_attachment_payment',[id],db).then(result=>result.results[0]??null);}