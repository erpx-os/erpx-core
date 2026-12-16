import 'server-only';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import {nativeCommerceGuard} from "./native-commerce-read";
export function withholdingCreditGuard(db: SqlDatabase, actor: WorkContext, key: string, invoiceId: string) { return nativeCommerceGuard(db, key, `credit-${invoiceId}`, 'commerce_rd_guard_return_invoice_unrejected', [invoiceId]); }
