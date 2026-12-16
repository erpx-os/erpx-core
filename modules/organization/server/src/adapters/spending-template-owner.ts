import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeOrgGuard, nativeOrgOne, nativeOrgStatement } from './native-organization-owner-write';
export function spendingTemplateOwner(db:SqlDatabase,companyId=''){return {
read:(companyId:string)=>nativeOrgOne<{version:number;exceptions_json:string;reason:string}>(db,companyId,'spending_template_read',[companyId]),
guard:(key:string,companyId:string,expectedVersion:number)=>nativeOrgGuard('spending_template_guard',key,"template-version",[companyId,expectedVersion],db,companyId),
publish:(companyId:string,version:number,exceptionsJson:string,reason:string,userId:string,now:number):Promise<SqlStatement>=>nativeOrgStatement(db,companyId,'spending_template_publish',[companyId,version,exceptionsJson,reason,userId,now],`spending-template:${companyId}:${version}`,now)
};}
