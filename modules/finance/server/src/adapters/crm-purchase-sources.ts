import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeFinanceLockEffect} from './native-finance-lock';
/** Sales customer reference retains Finance's actual independently reviewed
 * identity; it does not confer generic Finance management authority. */
export function crmFinanceSourceReadLocks(database:SqlDatabase){return [nativeFinanceLockEffect('finance_lock_parties_share',[],database)];}
