import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeWorkflowWrite} from './native-workflow-write';
export function assertion(db:SqlDatabase,id:string,step:string,query:string,args:(string|number|null)[]=[]){return nativeWorkflowWrite('wf_native_command_assertions_3', [id,step,...args, query]);}
/** Stage one approval-route snapshot check through the native route-check
 * kind. The Rust planner admits only its closed owner conditions and renders
 * from its own copy; an unknown producer check fails closed there. */
export function routeCheckAssertion(db:SqlDatabase,id:string,step:string,check:{query:string;args:(string|number|null)[]}={query:'',args:[]}){return nativeWorkflowWrite('wf_native_route_check_assertion', [id,step,...(check.args ?? []), check.query]);}
/** Package an owner-planned caller-unit guard for the native assertion writer. */
export function assertionPlan(db:SqlDatabase,id:string,step:string,plan:{sql:string;values:readonly unknown[]}){return nativeWorkflowWrite('wf_native_command_assertions_3', [id,step,...plan.values, plan.sql]);}
