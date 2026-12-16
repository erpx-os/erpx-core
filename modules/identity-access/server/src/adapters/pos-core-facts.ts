import "server-only";
import {executeNativeFirst} from '@erpx/platform-runtime-server/public/native-plan';
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {planIdentityControlRead} from './native-control-read-plan';
export function posCoreIdentityAccessFacts(db:SqlDatabase){return {
readAssignments1:async(facts:{assignmentId:string;userId:string;companyId:string;role:string;fact4:number;fact5:number;branchId:string | null;})=>executeNativeFirst(db, await planIdentityControlRead('pc_pos_assignment_lock',[facts.assignmentId,facts.userId,facts.companyId,facts.role,facts.fact4,facts.fact5,facts.branchId]))
};}
