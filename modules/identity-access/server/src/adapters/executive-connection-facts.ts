import "server-only";
import { planIdentityStatement } from "./native-control-read-plan";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {ExecutiveConnectionGrant} from "@erpx/platform-runtime-server/public/executive/connections";
export function executiveConnectionIdentityAccessFacts(db:SqlDatabase){return {activeGrant:(facts:{value1:string;value2:string;value3:string;value4:string;value5:number;value6:"holding" | "branch" | "department";value7:string | null;value8:number;value9:number;value10:number;value11:number;})=>planIdentityStatement(db,'pc_executive_active_grant',[facts.value1,facts.value2,facts.value3,facts.value4,facts.value5,facts.value6,facts.value7,facts.value8,facts.value9,facts.value10,facts.value11]).first<ExecutiveConnectionGrant>(),
selectedGrant:(facts:{value1:string;value2:string;value3:string;})=>planIdentityStatement(db,'pc_executive_connection_selected_grant',[facts.value1,facts.value2,facts.value3]).first<ExecutiveConnectionGrant>()};}
