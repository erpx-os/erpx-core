import {nativeReleaseGuard} from "./native-release-guard";
import {nativePlatformLock} from "./native-platform-lock";
import {nativeReleaseAcceptanceInputFacts,nativeReleaseAcceptanceRow,nativeReleaseAcceptanceLatest,nativeReleaseAcceptanceReviews,nativeReleaseAcceptanceEvidenceRow} from "./native-release-acceptance-read/client";
import "server-only";
import {createHash} from "node:crypto";
import artifact from "@erpx/platform-catalogue/release-artifact.json";
import {productionScope,legalProductionScope,type ReleaseScopeVersion} from "@erpx/platform-catalogue/production-scope";
import { samePerson } from "@erpx/platform-contracts/iam";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {executeReleaseCommand} from "./native-release-command";
import { nativeOwnerWrite } from "./native-owner-write";
import {authorityGuard,companyAuthority} from "@erpx/operations-server/public/staff-policy";
import {prepareAttachmentBinding} from "@erpx/files-server/public/attachments/service";
import {createReleaseAcceptanceApplication,type ReleaseRepository} from "../application/release-acceptance";
import { nativeReleaseEvents } from '@erpx/collaboration-server/public/native/native-release-events';

/** Code-owned SQL expressions only. Used by owner, API, queue and scheduled guards. */


async function inputsGuard(db: SqlDatabase, actor: WorkContext, key: string, revision: number, setupVersion: number, scope: ReleaseScopeVersion) {
  return [
    await nativeOwnerWrite(db,scope===legalProductionScope.version?'pl_legal_release_revision_init':'pl_release_revision_init',[actor.companyId],`pl-revision:${key}:${scope}`,{companyId:actor.companyId}),
    nativePlatformLock(db,scope===legalProductionScope.version?"pl_lock_legal_release_revision_share":"pl_lock_release_revision_share",[actor.companyId]),
    nativeReleaseGuard(db, key, 'release-configuration', scope===legalProductionScope.version?'pl_guard_legal_release_configuration':'pl_guard_release_configuration', [actor.companyId, revision]),
    nativeReleaseGuard(db, key, 'release-setup', 'pl_guard_release_setup', [actor.companyId, setupVersion]),
    ...(scope === productionScope.version ? [nativeReleaseGuard(db, key, 'release-establishment', 'pl_guard_release_establishment', [actor.companyId]),
    nativeReleaseGuard(db, key, 'release-currency', 'pl_guard_release_currency', [actor.companyId])] : []),
  ];
}


function repository(db:SqlDatabase,companyId:string,work?:WorkContext):ReleaseRepository {
  const workActor=()=>{if(!work)throw new ApiError(403,'RELEASE_REVIEW_AUTHORITY_REQUIRED','Open the Company workspace.');return work;};
  return {
  // Native axum reads own these statements; no TypeScript SQL remains for
  // this family. Guards below stay on the caller's unit by design.
  inputFacts:scope=>nativeReleaseAcceptanceInputFacts(companyId,scope),
  row:(releaseId,scope)=>nativeReleaseAcceptanceRow(companyId,releaseId,scope),
  latest:scope=>nativeReleaseAcceptanceLatest(companyId,scope),
  reviews:row=>nativeReleaseAcceptanceReviews(companyId,row.id,row.requested_by),
  replay:command=>replayCommand(db,workActor(),command.key,command.operation,command.id,command.input),
  submit:async(command,facts)=>{const {key,operation,input}=command,{id,now,current,evidence,digest}=facts,a=workActor(),actor=a,result={id,version:1,state:'pending' as const};return executeReleaseCommand(db,actor,key,operation,id,input,result,{
    now,
    guards:[
      authorityGuard(db,key,actor,'organization.manage'),
      ...(await inputsGuard(db,actor,key,current.configurationRevision,current.setupVersion,input.scopeVersion)),
    ],
    writes:[{kind:'pl_release_acceptance_insert',values:[
      id,actor.companyId,input.scopeVersion,input.softwareVersion,current.configurationRevision,
      current.setupVersion,digest,evidence,actor.userId,input.reason,now,now,
    ]}],
    events:[await nativeReleaseEvents(db).submitted({key,companyId:actor.companyId,releaseId:id,version:1,userId:actor.userId,detail:JSON.stringify({reason:input.reason,evidenceSha256:digest}),now})],
  }) as Promise<typeof result>;},
  review:async(command,row,facts)=>{const {key,operation,id,input}=command,{inputs,scope,version,now}=facts,a=workActor(),actor=a,criterion={permission:facts.permission},result={id,version,criterionId:input.criterionId,state:input.state};return executeReleaseCommand(db,actor,key,operation,id,input,result,{
    now,
    guards:[
      authorityGuard(db,key,actor,criterion.permission),
      ...(await inputsGuard(db,actor,key,inputs.configurationRevision,inputs.setupVersion,scope)),
      nativePlatformLock(db,"pl_lock_release_row",[actor.companyId,id]),
      nativeReleaseGuard(db,key,'release-version','pl_guard_release_version',[actor.companyId,id,input.expectedVersion]),
      nativeReleaseGuard(db,key,'release-latest','pl_guard_release_latest',[actor.companyId,id,actor.companyId,scope]),
      assertion(db,key,'release-independent','NOT iam_same_person(?,?,?)',[actor.userId,row.requested_by,actor.companyId]),
    ],
    writes:[
      {kind:'pl_release_gate_review_upsert',values:[
        actor.companyId,id,input.criterionId,input.state,actor.userId,actor.assignmentId,criterion.permission,input.reason,now,
      ]},
      {kind:'pl_release_version_step',values:[version,now,actor.companyId,id]},
    ],
    events:[await nativeReleaseEvents(db).reviewed({key,companyId:actor.companyId,releaseId:id,version,userId:actor.userId,detail:JSON.stringify(input),now})],
  }) as Promise<typeof result>;},
  revoke:async(command,facts)=>{const {key,operation,id,input}=command,{version,now}=facts,a=workActor(),actor=a,result={id,version,state:'pending' as const};return executeReleaseCommand(db,actor,key,operation,id,input,result,{
    now,
    guards:[
      authorityGuard(db,key,actor,'organization.manage'),
      nativePlatformLock(db,"pl_lock_release_row",[actor.companyId,id]),
      nativeReleaseGuard(db,key,'release-version','pl_guard_release_version',[actor.companyId,id,input.expectedVersion]),
    ],
    writes:[{kind:'pl_release_revoke',values:[now,version,now,actor.companyId,id]}],
    events:[await nativeReleaseEvents(db).revoked({key,companyId:actor.companyId,releaseId:id,version,userId:actor.userId,detail:JSON.stringify(input),now})],
  }) as Promise<typeof result>;},
  evidenceRow:id=>nativeReleaseAcceptanceEvidenceRow(companyId,id),
  prepareEvidence:async(command,version)=>{const {key,operation,id,input}=command,a=workActor(),actor=a,prepared=await prepareAttachmentBinding(db,actor,{
  attachmentSetIds:input.attachmentSetIds,
  bindingContract:{targetType:'company_release_acceptance',bindingType:'release_acceptance_evidence',contexts:[{purposeKey:'sanitized_release_evidence',componentKind:'action',componentRef:'company_release_acceptance:evidence'}]},
  targetId:id,expectedTargetVersion:input.expectedVersion,commandId:key,bindingId:`${id}:evidence:${version}`,
  });return {commit:async now=>(await executeReleaseCommand(db,actor,key,operation,id,input,{id,version,manifest:prepared.manifest},{
    now,
    guards:[
      authorityGuard(db,key,actor,'organization.manage'),
      nativeReleaseGuard(db,key,'release-evidence-current','pl_guard_release_version',[actor.companyId,id,input.expectedVersion]),
      ...prepared.guards,
    ],
    writes:[{kind:'pl_release_version_step',values:[version,now,actor.companyId,id]}],
    events:prepared.steps,
  })) as Record<string,unknown> };},
  };}
function application(db:SqlDatabase,companyId:string,actor?:WorkContext){return createReleaseAcceptanceApplication({companyId,companyScope:Boolean(actor&&!actor.branchId&&!actor.departmentId&&actor.scope.kind==='holding'),samePerson:id=>Boolean(actor&&samePerson(actor,id)),authority:async permission=>Boolean(actor&&await companyAuthority(db,actor,permission)),softwareVersion:artifact.softwareVersion,clock:{now:()=>Date.now()},identifiers:{next:()=>crypto.randomUUID()},hash:value=>createHash('sha256').update(value).digest('hex'),repository:repository(db,companyId,actor),error:(status,code,message)=>new ApiError(status,code,message)});}
export function currentReleaseInputs(db:SqlDatabase,companyId:string,scope:ReleaseScopeVersion=productionScope.version){return application(db,companyId).currentReleaseInputs(scope);}
export function companyReleaseStatus(db:SqlDatabase,companyId:string,releaseId?:string,scope:ReleaseScopeVersion=productionScope.version){return application(db,companyId).companyReleaseStatus(releaseId,scope);}
export function releaseAcceptance(db:SqlDatabase,actor:WorkContext,releaseId?:string,scope:ReleaseScopeVersion=productionScope.version){return application(db,actor.companyId,actor).releaseAcceptance(releaseId,scope);}
export function submitReleaseAcceptance(db:SqlDatabase,actor:WorkContext,raw:unknown,key:string){return application(db,actor.companyId,actor).submitReleaseAcceptance(raw,key);}
export function reviewReleaseAcceptance(db:SqlDatabase,actor:WorkContext,id:string,raw:unknown,key:string){return application(db,actor.companyId,actor).reviewReleaseAcceptance(id,raw,key);}
export function revokeReleaseAcceptance(db:SqlDatabase,actor:WorkContext,id:string,raw:unknown,key:string){return application(db,actor.companyId,actor).revokeReleaseAcceptance(id,raw,key);}
export function bindReleaseEvidence(db:SqlDatabase,actor:WorkContext,id:string,raw:unknown,key:string){return application(db,actor.companyId,actor).bindReleaseEvidence(id,raw,key);}
