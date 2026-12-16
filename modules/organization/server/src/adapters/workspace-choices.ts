import "server-only";
import {cache} from "react";
import {measureReadPhase} from "@erpx/platform-runtime-server/public/runtime/read-metrics";
import {currentSession} from "@erpx/identity-access-server/public/authorization";
import {iamRoles} from "@erpx/identity-access-server/public/iam-store";
import {activeHoldingBindings,holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {workspaceChoiceBrands} from "@erpx/brand-server/public/workspace-choice-brand";
import {createWorkspaceChoiceApplication} from "@erpx/organization-server/application/workspace-choices";
import type {AssignmentRow,NodeRow} from "@erpx/organization-server/domain/workspace-choices";
import {nativeOrgAll,nativeOrgUnboundAll} from './native-organization-owner-write';
function application(){const databases=new Map<string,Promise<SqlDatabase>>(),database=(id:string)=>{let value=databases.get(id);if(!value){value=holdingResources(id).then(x=>x.write);databases.set(id,value);}return value;};return createWorkspaceChoiceApplication({clock:{now:()=>Date.now()},userId:async()=>(await currentSession()).session.user.id,holdings:activeHoldingBindings,
 assignments:async(holdingId,userId,assignmentId,now)=>{const write=await database(holdingId);
  return nativeOrgUnboundAll<AssignmentRow>(write,assignmentId?'workspace_choice_assignment_by_id':'workspace_choice_assignments',[userId,...(assignmentId?[assignmentId]:[]),now,now]);
},roleScopes:async(holdingId,companyId,roles)=>new Map([...(await iamRoles(await database(holdingId),companyId,roles))].map(([id,role])=>[id,role.scopes])),nodes:async(holdingId,companyIds)=>{if(!companyIds.length)return [];const write=await database(holdingId);return nativeOrgAll<NodeRow>(write,companyIds[0],'workspace_choice_nodes',companyIds);},brands:async(holdingId,companyIds)=>{const binding=(await activeHoldingBindings()).find(h=>h.id===holdingId);return workspaceChoiceBrands(await database(holdingId),companyIds,binding?{holdingId,holdingSlug:binding.slug}:undefined)}});}
export const workspaceChoices=cache(()=>measureReadPhase('workspace_choices',()=>application().all()));
export const workspaceChoicesForAssignment=(holdingId:string,assignmentId:string)=>application().forAssignment(holdingId,assignmentId);

/** Product selection lists each accessible Company, Branch and Department explicitly. */
export const productWorkspaceChoices=cache(()=>measureReadPhase('product_workspace_choices',()=>application().all(true)));
