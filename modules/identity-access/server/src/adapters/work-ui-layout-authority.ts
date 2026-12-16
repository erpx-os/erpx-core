import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import { executeNativeFirst } from "@erpx/platform-runtime-server/public/native-plan";
import { planIdentityControlRead } from "./native-control-read-plan";
export function workLayoutAuthorityFacts(db:SqlDatabase){return {currentSession:async (session:string,user:string)=>executeNativeFirst(db, await planIdentityControlRead('pc_session_local_share', [session, user])),currentPlatform:async (assignment:string,user:string,role:string,now:number,now2:number)=>executeNativeFirst(db, await planIdentityControlRead('pc_platform_assignment_share', [assignment, user, role, now, now2]))};}
