import {requestProductOrigin} from '@erpx/platform-runtime-ui/lib/product-hosts';
import "server-only";
import {productHostForHost,configuredProductOrigin} from "@erpx/platform-runtime-ui/lib/product-hosts";

import { holdingBindingBySlug, holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { workspaceChoices } from "@erpx/organization-server/public/workspace-choices";
import { currentSession, requireAccountAccess, requireWorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { frontOrigin } from "@erpx/platform-shared-ui/lib/front-host";
import { iamRoles } from "@erpx/identity-access-server/public/iam-store";
import { readWorkSelection, selectWorkRole, restoreWorkSelection } from "@erpx/work-projection-server/public/work-role-store";
import {authorizeWorkspaceBrand} from "@erpx/brand-ui/lib/native-brand-identity";


import type {SqlDatabase,FileStore} from "@erpx/platform-runtime-server/public/runtime/types";
import {createFrontAppService,type FrontFacts} from "@erpx/work-projection-server/application/front-app";
import {frontCompanyFacts} from "@erpx/organization-server/public/front-company-facts";
import {frontLogoFacts} from "@erpx/files-server/public/front-logo-facts";
export {frontOperationAllowed,frontPmsSections,frontCookieName,frontLocationScope,frontRouteForLocation} from "@erpx/work-projection-server/domain/front-app";
function bind(){let write:SqlDatabase,files:FileStore;const service=createFrontAppService({error:(status,code,message)=>new ApiError(status,code,message),isApiError:(error):error is ApiError=>error instanceof ApiError,now:Date.now,prepareSlug:holdingBindingBySlug,prepareHolding:async id=>{({write,files}=await holdingResources(id));},accountAccess:requireAccountAccess,roles:(company,ids)=>iamRoles(write,company,ids),selection:(session,user,company)=>readWorkSelection(write,session,user,company),select:input=>selectWorkRole(write,input),restore:access=>restoreWorkSelection(write,{sessionId:access.sessionId,userId:access.userId,companyId:access.scope.companyId,expiresAt:access.expiresAt},access.assignments),publishedBrand:async(company,holding)=>{try{const actor=await requireWorkContext(holding);if(actor.companyId!==company)return null;const data=await authorizeWorkspaceBrand(actor,holding);return data?.active??null;}catch{return null;}},workspaces:workspaceChoices,currentUserId:async()=>{const {session}=await currentSession();return session.user.id;},file:key=>files.get(key),origin:frontOrigin,facts:{companyBrand:(...args:Parameters<FrontFacts["companyBrand"]>)=>frontCompanyFacts(write).companyBrand(...args),branch:(...args:Parameters<FrontFacts["branch"]>)=>frontCompanyFacts(write).branch(...args),department:(...args:Parameters<FrontFacts["department"]>)=>frontCompanyFacts(write).department(...args),branchDepartment:(...args:Parameters<FrontFacts["branchDepartment"]>)=>frontCompanyFacts(write).branchDepartment(...args),logoPublication:(...args:Parameters<FrontFacts["logoPublication"]>)=>frontLogoFacts(write).logoPublication(...args),actorCompany:(...args:Parameters<FrontFacts["actorCompany"]>)=>frontCompanyFacts(write).actorCompany(...args)}});return {service,db:()=>write};}
export async function frontRoleState(...args:Parameters<ReturnType<typeof createFrontAppService>["frontRoleState"]>){const bound=bind();const result=await bound.service.frontRoleState(...args);return {...result,write:bound.db()};}
export async function ensureFrontRole(...args:Parameters<ReturnType<typeof createFrontAppService>["ensureFrontRole"]>){const bound=bind();const result=await bound.service.ensureFrontRole(...args);return {...result,write:bound.db()};}
export async function ensureFrontRoleSnapshot(...args:Parameters<ReturnType<typeof createFrontAppService>["ensureFrontRoleSnapshot"]>){const bound=bind();const result=await bound.service.ensureFrontRoleSnapshot(...args);return {...result,write:bound.db()};}
export async function frontCompanyBrand(...args:Parameters<ReturnType<typeof createFrontAppService>["frontCompanyBrand"]>){const bound=bind();const result=await bound.service.frontCompanyBrand(...args);return result;}
export async function frontCompanyApp(...args:Parameters<ReturnType<typeof createFrontAppService>["frontCompanyApp"]>){const bound=bind();const result=await bound.service.frontCompanyApp(...args);return result;}
export async function frontScopeFromLocation(...args:Parameters<ReturnType<typeof createFrontAppService>["frontScopeFromLocation"]>){const bound=bind();const result=await bound.service.frontScopeFromLocation(...args);return result;}
export async function storefrontLogo(...args:Parameters<ReturnType<typeof createFrontAppService>["storefrontLogo"]>){const bound=bind();const result=await bound.service.storefrontLogo(...args);return result;}
export async function frontWorkspaceHref(...args:Parameters<ReturnType<typeof createFrontAppService>["frontWorkspaceHref"]>){
 const bound=bind(),result=await bound.service.frontWorkspaceHref(...args);
 if(result&&productHostForHost((await currentSession()).requestHeaders.get("host"))===args[1]){
  const origin=requestProductOrigin(args[1],(await currentSession()).requestHeaders);
  if(origin){const url=new URL(result,"https://front.invalid");return new URL(url.pathname+url.search+url.hash,origin).toString();}
 }
 return result;
}
