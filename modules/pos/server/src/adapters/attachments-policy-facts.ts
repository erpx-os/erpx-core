import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativePosAttachmentPolicyProductStatement} from './native-pos-core-statement';
export function policyPosFacts(db:SqlDatabase){return {readPosProduct:(facts:{targetId:string;companyId:string;departmentId:string | null;assignmentId:string;userId:string;role:string;now:number;permission:"pos.read" | "pos.configure";branchId:string | null;})=>{return nativePosAttachmentPolicyProductStatement<{ company_id: string; version: number; }>(db,facts);}};}
