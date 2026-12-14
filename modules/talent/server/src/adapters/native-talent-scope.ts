import 'server-only';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import {executeNativeFirst} from '@erpx/platform-runtime-server/public/native-plan';
import {nativeTalentPlan} from './native-talent-read';

/** Closed current-workforce actor-scope witnesses keyed by the scope helper's
 * bind count: base, authority, HR appointment, or both. An unexpected shape
 * fails closed instead of composing caller SQL. */
const scopeKinds=new Map<number,string>([
 [16,'talent_rd_workforce_actor_scope_base'],
 [22,'talent_rd_workforce_actor_scope_authority'],
 [20,'talent_rd_workforce_actor_scope_hr'],
 [26,'talent_rd_workforce_actor_scope_authority_hr'],
]);

/** Evaluate the current original workforce scope through the native owner plan
 * on the caller's open unit, preserving the Company-first bind order. */
export async function nativeTalentActorScopeExists(database:SqlDatabase,actor:WorkContext):Promise<boolean>{
 const scope=await currentAssignmentReadScope(actor,'workforce_actor_scope'),kind=scopeKinds.get(scope.args.length);
 if(!kind)throw new ApiError(503,'NATIVE_TALENT_READ_UNAVAILABLE','The native Talent read service is unavailable.');
 return !!(await executeNativeFirst<Record<string,unknown>>(database,await nativeTalentPlan(kind,[actor.companyId,actor.branchId,actor.departmentId,...scope.args])));
}
