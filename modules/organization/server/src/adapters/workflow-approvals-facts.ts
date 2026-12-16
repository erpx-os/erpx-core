import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeOrgGuard, nativeOrgOne} from './native-organization-owner-write';
export function createApprovalsSourceRepository(database:SqlDatabase){return {readCanOverrideStaffStepAppointed(companyId:string,person_id:string,now:number){return nativeOrgOne(database,companyId,'org_read_appointed_authority',[companyId,person_id,now]);},
guard12(key:string,value:string,company_id:string,appointedPersonId:string,userId:string){return nativeOrgGuard('org_guard_appointed_hr_seat',key,value,[company_id,appointedPersonId,userId],database,company_id);},
guard33(key:string,value:"appointed-approval-current",value2:(string | null)[], policyStep:boolean){return policyStep
      ? nativeOrgGuard('org_guard_appointed_policy_person',key,value,value2,database,value2[1]!)
      : nativeOrgGuard('org_guard_appointed_policy_authority',key,value,value2,database,value2[0]!);}};}
