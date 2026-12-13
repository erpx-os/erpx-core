import 'server-only';
import type{SqlDatabase}from '@erpx/platform-runtime-server/public/runtime/types';
import {readPurchasedAccess} from '@erpx/commercial-server/public/purchase-command-boundary';
import {peoplePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
/** Purchase-mode gate for expense history. The enforced predicate SQL is
 * owned by the Rust native read kinds (`*_enforced`/`*_scoped`); callers
 * used to splice the returned fragment but now only compare it with
 * `'TRUE'` to select the open or enforced native kind, so this returns a
 * mode sentinel and carries no SQL. The alias parameter is retained for
 * caller compatibility. */
export async function expenseCompanyHistoryScope(database:SqlDatabase,companyId:string,_alias:"finance_expenses"|"e"="finance_expenses"){
 const mode=await peoplePackageEnforcementMode();if(mode!=="enforced"){if(mode==="shadow")await readPurchasedAccess(database,mode,{companyId,capability:"people.expenses"});return "TRUE";}
 return "ENFORCED";
}
