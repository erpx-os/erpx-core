import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {StaffActor} from '@erpx/operations-server/public/staff-policy';
import {projectsPackageEnforcementMode} from '@erpx/commercial-server/public/development-package-enforcement';
import {projectPurchaseControls} from '@erpx/projects-server/adapters/purchases';
import {listProjects} from '@erpx/projects-server/adapters/staff-projects';
import {betaAccess} from '@erpx/identity-access-server/public/beta-access';
import {nativeProjectReadFirst} from './native-projects-read';

async function strictReferenceReady(database:SqlDatabase,actor:StaffActor){
 if(await betaAccess(database,actor.companyId,new Headers()))return false;
 const readiness=await nativeProjectReadFirst<{allowed:boolean}>('projects_rd_optional_project_reference',[actor.companyId],database,{companyId:actor.companyId,userId:actor.userId,assignmentId:actor.assignmentId,role:actor.role});
 return readiness?.allowed===true;
}

/** Optional references never grant Project management. A configured Work host
 * uses the current purchased history even while legacy enforcement is disabled;
 * Console callers retain the existing mode and original Project record policy. */
export async function optionalProjectOptions(database:SqlDatabase,actor:StaffActor,options?:{strictProduct?:boolean}){
 const strict=options?.strictProduct===true;
 if(strict||await projectsPackageEnforcementMode()==='enforced'){
  const access=await projectPurchaseControls(database,actor,strict?{strictProduct:true}:undefined);
  if(!access?.['projects.wbs'].history)return [];
  if(strict&&!await strictReferenceReady(database,actor))return [];
 }
 const projects=await listProjects(database,actor);
 if(strict&&(!((await projectPurchaseControls(database,actor,{strictProduct:true}))?.['projects.wbs'].history)||!await strictReferenceReady(database,actor)))return [];
 return projects;
}
