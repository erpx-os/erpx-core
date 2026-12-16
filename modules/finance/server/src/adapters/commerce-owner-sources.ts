import {nativeFinanceLockEffect} from './native-finance-read';
import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
/** Commerce's actual independent customer/supplier, chart, period, FX and book
 * references plus original posted invoice/payment/refund effects. This is a
 * source lease, with no generic Finance permission or purchase decision. */
export function commerceOwnerFinanceSourceReadLocks(database:SqlDatabase){return [
 nativeFinanceLockEffect('finance_lock_commerce_owner_refs_share',[],database),
 nativeFinanceLockEffect('finance_lock_commerce_owner_docs_sre',[],database),
 nativeFinanceLockEffect('finance_lock_commerce_owner_instructions_share',[],database)
];}
