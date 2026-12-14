import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';

import {readPurchasedAccess} from '@erpx/commercial-server/public/purchase-command-boundary';
import {appsPackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';

export async function authority(actor:WorkContext){return currentAssignmentReadScope(actor,'workforce_actor_scope');}
/** Ordinary-task visibility is Rust-owned (embedded in the native
 *  people-evaluation / record-work probe kinds); no TS fragment remains. */
export async function evaluationOrdinaryTaskReadScope(database:SqlDatabase,actor:WorkContext){
 const mode=await appsPackageEnforcementMode();if(mode!=='enforced'){if(mode==='shadow')await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:'work.actions'});return {where:'TRUE',args:[] as unknown[]};}
 return {where:'TRUE',args:[] as unknown[]};
}
