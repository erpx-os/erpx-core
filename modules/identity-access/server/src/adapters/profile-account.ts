import "server-only";
import {runtimeEnv} from "../../../../../platform/runtime/server/src/public/runtime";
import {planIdentityStatement} from './native-control-read-plan';
export async function memberProfileAccount(userId:string){return planIdentityStatement((await runtimeEnv()).CONTROL_DB,'pc_profile_account_user',[userId]).first<{id:string;name:string}>();}
