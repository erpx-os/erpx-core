import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeProjectReadAll} from './native-projects-read';
/** Single fixed-SQL read of Project member ids, shared by the Work UI, People entrypoint and purchase command consumers. */
export function projectMemberRows(db:SqlDatabase,projectId:string,companyId=''){return nativeProjectReadAll<{user_id:string}>('projects_rd_project_member_rows',[projectId,companyId],db);}
export function workUiStaffFacts(db:SqlDatabase){return {
async projectMembers(value:string){return projectMemberRows(db,value);}
};}
