import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {planIdentityStatement} from './native-control-read-plan';
export function legalAiActorFacts(db:SqlDatabase){return {
actorAssignment:(facts:{assignmentId:string;actorId:string;companyId:string;role:string;fact4:number | null;fact5:number | null;branchId:string | null;departmentId:string | null;now:number;now2:number;})=>planIdentityStatement(db,'pc_legal_ai_assignment',[facts.assignmentId,facts.actorId,facts.companyId,facts.role,facts.fact4,facts.fact5,facts.branchId,facts.departmentId,facts.now,facts.now2]).first(),
actorContext:(facts:{sessionId:string;companyId:string;actorId:string;assignmentId:string;revision:number;assignmentVersion:number;now:number;sessionId2:string;companyId2:string;actorId2:string;})=>planIdentityStatement(db,'pc_legal_ai_context',[facts.sessionId,facts.companyId,facts.actorId,facts.assignmentId,facts.revision,facts.assignmentVersion,facts.now,facts.sessionId2,facts.companyId2,facts.actorId2]).first(),
assignmentLease:(facts:{assignmentId:string;actorId:string;now:number;now2:number;})=>planIdentityStatement(db,'pc_legal_ai_lease',[facts.assignmentId,facts.actorId,facts.now,facts.now2]).first(),
assignmentAfterGeneration:(facts:{assignmentId:string;actorId:string;companyId:string;role:string;now:number;now2:number;})=>planIdentityStatement(db,'pc_legal_ai_after_generation',[facts.assignmentId,facts.actorId,facts.companyId,facts.role,facts.now,facts.now2]).first()
};}
