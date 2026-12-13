import {holdingRoutingEnabled,holdingOrigin} from '@erpx/platform-runtime-ui/lib/holding-hosts';
import {publicSurfaceOrigin} from '@erpx/identity-access-server/public/public-surface-entry';
import "server-only";
import {enrollmentToken} from "@erpx/legal-server/adapters/legal/enrollment";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {BetaEnvironment} from "@erpx/manage-erpx-server/public/beta-config";
import {sendBetaEmail} from "@erpx/manage-erpx-server/public/beta-email";
import {legalQueuedPurchasePredicate} from '@erpx/legal-server/adapters/queued-purchases';
import {legalRuntimePredicate} from "@erpx/legal-server/adapters/legal/runtime-gate";
import {scheduledFeaturePredicate} from "@erpx/pms-server/public/feature-availability";
import {nativeLegalReadFirst} from "../native-legal-read";
import {legalPackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {createLegalInvitationWorker,type LegalInvitationJob} from "@erpx/legal-server/application/invitations";
import {legalWave3Statement} from "../native-legal-wave3";
export function drainLegalInvitations(db:SqlDatabase,env:BetaEnvironment&{BETTER_AUTH_URL?:string;BETTER_AUTH_SECRET?:string},send=sendBetaEmail){const portalOrigin=publicSurfaceOrigin('legal-portal',undefined);return createLegalInvitationWorker({clock:{now:()=>Date.now()},identifiers:{next:()=>crypto.randomUUID()},publicOrigin:portalOrigin??env.BETTER_AUTH_URL,shareSpecificLink:!!portalOrigin||holdingRoutingEnabled(process.env),documentUrl:slug=>holdingRoutingEnabled(process.env)&&holdingOrigin(slug)?new URL('/legal-portal',holdingOrigin(slug)!).href:null,enrollmentOrigin:publicSurfaceOrigin('account',env.BETTER_AUTH_URL),enrollmentEnabled:Boolean(env.BETTER_AUTH_SECRET),enrollmentToken:(slug,shareId,expiresAt)=>enrollmentToken(env.BETTER_AUTH_SECRET!,slug,shareId,expiresAt),send:async(email,subject,body,key)=>{await send(env,email,subject,body,key,{sensitive:true});},repository:{
recover:async now=>{await (await legalWave3Statement(db,{kind:'system'},'legal_invite_recover',[now],`legal-invite-recover:${now}`,now)).run();},
claim:async(token,now)=>(await legalWave3Statement(db,{kind:'system'},'legal_invite_claim',[token,now+30000,now,`${legalRuntimePredicate('i.company_id','invitations')} AND ${await legalQueuedPurchasePredicate(db,'i','invitations')}`],`legal-invite-claim:${token}`,now)).first<LegalInvitationJob>(),
/* retire.legal.next-read-family-12: trailing scheduled bind restores the segment legalRuntimePredicate rendered inline; both planners validate+strip it. */
share:async(id,now)=>(await legalPackageEnforcementMode()==='enforced'?nativeLegalReadFirst<{email:string;expires_at:number}>('legal_rd_invitation_share_enforced',[id,now,scheduledFeaturePredicate('runtime_legal_settings.company_id','legal')],db):nativeLegalReadFirst<{email:string;expires_at:number}>('legal_rd_invitation_share',[id,now,scheduledFeaturePredicate('runtime_legal_settings.company_id','legal')],db)),
cancel:async(id,token)=>{await (await legalWave3Statement(db,{kind:'system'},'legal_invite_cancel',[id,token],`legal-invite-cancel:${id}`,Date.now())).run();},
sent:async(id,token,now)=>{await (await legalWave3Statement(db,{kind:'system'},'legal_invite_sent',[now,id,token],`legal-invite-sent:${id}`,now)).run();},
failed:async(id,token,state,error,nextAttempt)=>{await (await legalWave3Statement(db,{kind:'system'},'legal_invite_fail',[state,error,nextAttempt,id,token],`legal-invite-fail:${id}`,Date.now())).run();}
}})();}
