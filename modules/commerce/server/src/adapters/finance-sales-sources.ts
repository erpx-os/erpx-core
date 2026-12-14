import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeCommerceInvoiceSalesLines, type CommerceInvoiceSalesLine } from './native-lane-13/client';
/** Finance must first authorize the Company invoice; the native owner returns only its linked sales lines. */
type CommerceSalesLine = CommerceInvoiceSalesLine;
export async function commerceInvoiceSalesLines(_db: SqlDatabase, companyId: string, invoiceId: string): Promise<CommerceSalesLine[]> {
  return nativeCommerceInvoiceSalesLines(invoiceId, { companyId });
}
