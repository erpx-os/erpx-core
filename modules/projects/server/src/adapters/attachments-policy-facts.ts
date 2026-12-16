import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeProjectReadFirst} from './native-projects-read';
type TargetRow={company_id:string;branch_id:string|null;department_id:string|null;version:number};
type OwnerRow=TargetRow&{lifecycle_status:string;is_owner:number};
export function policyProjectsFacts(db:SqlDatabase){return {
 readDescriptor:(facts:{targetId:string;companyId:string;targetType:string;}):Promise<TargetRow|null>=>facts.targetType==="project"?nativeProjectReadFirst<TargetRow>('projects_rd_attachment_project_descriptor',[facts.targetId,facts.companyId],db):Promise.resolve(null),
 readProject:(facts:{userId:string;targetId:string;companyId:string;}):Promise<OwnerRow|null>=>nativeProjectReadFirst<OwnerRow>('projects_rd_attachment_project_owner',[facts.userId,facts.targetId,facts.companyId,facts.userId,facts.userId],db)
};}
