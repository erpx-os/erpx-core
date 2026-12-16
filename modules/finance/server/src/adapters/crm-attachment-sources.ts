import {nativeFinanceReadScalarFirst} from './native-finance-read';
import {nativeFinanceLockEffect} from './native-finance-lock';
import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
/** Actual reviewed CRM FK only; the CRM owner retains its complete original
 * record policy. No Finance management capability or collection is exposed. */
export function crmAttachmentCustomerSourceLocks(database:SqlDatabase){return nativeFinanceLockEffect('finance_lock_parties_sre',[],database);}
export function crmAttachmentCustomerSourceImage(database:SqlDatabase,companyId:string,id:string){return nativeFinanceReadScalarFirst<string>('finance_rd_crm_attachment_customer_image',[id,companyId],database,'image');}
