import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFinanceReadFirst} from './native-finance-read';

/** Legacy attachment owner scope for Finance. The retired `invoice_payment`
 *  descriptor SQL now lives in the native read registry; this adapter only
 *  admits the closed kind and plans the owner read on the caller's open unit,
 *  returning null for any other kind exactly as before. */
export function legacyAttachmentScopefinance(db:SqlDatabase,kind:string,id:string){
  if(kind!=='invoice_payment')return Promise.resolve(null);
  return nativeFinanceReadFirst<{company_id:string;branch_id:string|null;department_id:string|null;version:number}>('finance_rd_legacy_attachment_invoice_payment',[id],db);
}
