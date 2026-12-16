import { nativePrepare } from '@erpx/identity-access-server/public/native-identity-write';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {planIdentityGuard} from './native-control-read-plan';
import { executeNativeFirst } from '@erpx/platform-runtime-server/public/native-plan';
import {planIdentityControlRead} from './native-control-read-plan';
export function betaInvitationSources(db:SqlDatabase){return {async acceptedAssignment(value:string,id:string,now:number){return executeNativeFirst(db, await planIdentityControlRead('pc_beta_accepted_assignment', [value, id, now]));},
async reviewedInvitation(company_id:string,id:string){return executeNativeFirst<{
      payload: {
        parentId: string;
        grants: {
          roleId: string;
          expectedRoleRevision: number;
          scopeKind: string;
          scopeNodeId: string | null;
          validUntil: number;
        }[];
      };
    }>(db, await planIdentityControlRead('pc_beta_reviewed_invitation', [company_id, id]));},
guardInviter(key:string,value:"inviter-still-authorized",invited_by:string,company_id:string,now:number,now2:number){return planIdentityGuard(db, company_id, key, value, 'pc_beta_inviter_guard', [invited_by, company_id, now, now2]);},
guardReviewedParent(key:string,value:"reviewed-parent",parentId:string,now:number,id:string,company_id:string,now2:number){return planIdentityGuard(db, company_id, key, value, 'pc_beta_reviewed_parent_guard', [parentId, now, id, company_id, now2]);},
guardReviewedRole(key:string,value:string,roleId:string,company_id:string,expectedRoleRevision:number){return planIdentityGuard(db, company_id, key, value, 'pc_beta_reviewed_role_guard', [roleId, company_id, expectedRoleRevision]);},
prepareItAssignment(value:string,id:string,company_id:string,now:number,validUntil:number,parentId:string){return nativePrepare("w_ca99a9314958")
              .bind(
                value,
                id,
                company_id,
                now,
                validUntil,
                parentId,
              );}};}
