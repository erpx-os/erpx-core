import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';import type {Source} from '@erpx/people-payroll-server/public/people-handoff-contract';import {executeNativeAll,executeNativeFirst} from '@erpx/platform-runtime-server/public/native-plan';import {nativeTalentGuard,nativeTalentPlan,nativeTalentStatement,nativeTalentWriteStatement} from "./native-talent-read";
// The hire-consumption receipt insert is planned by the native Talent write
// registry and executed by the People Payroll hire-consume caller on its own
// already-open unit beside its person/engagement/compensation effects; no
// SQL is composed here.
export function peopleHireHandoffFacts(database:SqlDatabase){return {async readHireSourceRow(id:string,companyId:string){return executeNativeFirst<Source>(database,await nativeTalentPlan('talent_rd_hire_source_row',[id,companyId]));},
async readHireHandoffQueueEffect(companyId:string){const results=(await executeNativeAll<Record<string,unknown>>(database,await nativeTalentPlan('talent_rd_hire_handoff_queue',[companyId]))).results;return {results};},
async readConsumeHireHandoffReceipt(id:string,companyId:string){return executeNativeFirst<Record<string,unknown>>(database,await nativeTalentPlan('talent_rd_consume_hire_handoff_receipt',[id,companyId]));},
stageConsumeHireHandoffEffect2(candidate_id:string){return nativeTalentStatement(database,"talent_rd_consume_hire_candidate_lock",[candidate_id]);},
guard9(key:string,value:"hire-source",id:string,companyId:string,expectedOfferVersion:number,expectedCandidateVersion:number,today:string){return nativeTalentGuard(database,key,value,"talent_gd_hire_source",[id,companyId,expectedOfferVersion,expectedCandidateVersion,today]);},
guard10(key:string,value:"hire-not-consumed",id:string){return nativeTalentGuard(database,key,value,"talent_gd_hire_not_consumed",[id]);},
stageConsumeHireHandoffEffect6(id:string,handoffId:string,companyId:string,personId:string,engagementId:string,compensationId:string,offerVersion:number,candidateVersion:number,digest:string,evidenceRef:string,userId:string,key:string,now:number){return nativeTalentWriteStatement(database,'talent_write_hire_consumption_receipt',[id,handoffId,companyId,personId,engagementId,compensationId,offerVersion,candidateVersion,digest,evidenceRef,userId,key,now]);}};}
