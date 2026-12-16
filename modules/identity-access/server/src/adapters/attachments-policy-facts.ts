import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {planIdentityStatement} from "./native-control-read-plan";
export function policyIdentityAccessFacts(db:SqlDatabase){return {readCurrentAssignment:(facts:{assignmentId:string;companyId:string;userId:string;role:string;now:number;branchId:string | null;departmentId:string | null;})=>{return planIdentityStatement(db,'pc_current_assignment_policy',[facts.assignmentId,facts.companyId,facts.userId,facts.role,facts.now,facts.now,facts.branchId,facts.departmentId]).first<{ role: string; modules_json: string; role_permissions: string; permissions: string; }>();}};}
