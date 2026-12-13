import 'server-only';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import type {StaffActor} from '@erpx/operations-server/public/staff-policy';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import {readPurchasedAccess, checkPurchasedCapability} from '@erpx/commercial-server/public/purchase-command-boundary';
import {projectsPackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {purchasedCapabilityPredicate} from '@erpx/commercial-server/public/purchased-capability-sql';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import {hasPermission} from '@erpx/platform-contracts/permissions';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {projectOwnerOrMemberColumnSql} from '@erpx/projects-server/adapters/project-read-projections';
import {staffProjectByRefHead} from './read-tail-r34';
import {nativeProjectGuard,nativeProjectReadAll,nativeProjectReadFirst} from './native-projects-read';


/** Positional binds for the native audience kinds registered in Rust
 * (`native_read_sql.rs`): workforce scope, member scope and, when enforced,
 * the trailing role bind. The SQL conditions themselves live only in the
 * Rust registry; no TypeScript `where` fragment remains for either prepare
 * (the id/title options read and the image source read). */
function audienceScope(actor:StaffActor,enforced:boolean){
    const current=currentAssignmentReadScope(actor,'workforce_actor_scope');
    return {args:[actor.companyId,actor.branchId,actor.departmentId,...current.args,actor.userId,actor.userId,...(enforced?[actor.role]:[])]};
}

/** Census dispatch for the native audience reads (see the Rust registry
 * blocks): the kind splits on enforced mode, the records.read arm, current
 * work-context authority and the HR appointment version, mirroring the
 * conditions encoded in the Rust registry blocks for the scope binds
 * computed by audienceScope/currentAssignmentReadScope.
 * At this site the fixed production `FALSE` render selects the `_PROD`
 * kinds and any other (engineering) render selects the `_ENG` template
 * with the exact predicate string returned as the trailing wire value;
 * the native planner strictly validates it. Site 2
 * (audienceSourceKind) uses the same three-way gate: `TRUE` selects the
 * enforced kinds, production `FALSE` the `_PROD` kinds, and any other
 * (engineering) render the `_ENG` templates with the scheduled value
 * trailing; the native planner strictly validates it and no TypeScript
 * fallback remains. */
function audienceOptionsKind(actor:StaffActor,enforced:boolean){
    const scheduled=enforced?scheduledFeaturePredicate('p.company_id','projects'):null;
    const auth=!!actor.authority,hr=actor.iam?.hrAppointmentVersion!==undefined;
    if(!enforced)return {kind:auth?(hr?'projects_rd_social_audience_options_open_auth_hr':'projects_rd_social_audience_options_open_auth'):(hr?'projects_rd_social_audience_options_open_hr':'projects_rd_social_audience_options_open'),scheduled:null};
    if(scheduled==='FALSE')return {kind:hasPermission(actor,'records.read')?(auth?(hr?'projects_rd_social_audience_options_enf_auth_hr_prod':'projects_rd_social_audience_options_enf_auth_prod'):(hr?'projects_rd_social_audience_options_enf_hr_prod':'projects_rd_social_audience_options_enf_prod')):(auth?(hr?'projects_rd_social_audience_options_enf_noperm_auth_hr_prod':'projects_rd_social_audience_options_enf_noperm_auth_prod'):(hr?'projects_rd_social_audience_options_enf_noperm_hr_prod':'projects_rd_social_audience_options_enf_noperm_prod')),scheduled:null};
    if(scheduled==='TRUE')return {kind:hasPermission(actor,'records.read')?(auth?(hr?'projects_rd_social_audience_options_enf_auth_hr':'projects_rd_social_audience_options_enf_auth'):(hr?'projects_rd_social_audience_options_enf_hr':'projects_rd_social_audience_options_enf')):(auth?(hr?'projects_rd_social_audience_options_enf_noperm_auth_hr':'projects_rd_social_audience_options_enf_noperm_auth'):(hr?'projects_rd_social_audience_options_enf_noperm_hr':'projects_rd_social_audience_options_enf_noperm')),scheduled:null};
    return {kind:hasPermission(actor,'records.read')?(auth?(hr?'projects_rd_social_audience_options_enf_auth_hr_eng':'projects_rd_social_audience_options_enf_auth_eng'):(hr?'projects_rd_social_audience_options_enf_hr_eng':'projects_rd_social_audience_options_enf_eng')):(auth?(hr?'projects_rd_social_audience_options_enf_noperm_auth_hr_eng':'projects_rd_social_audience_options_enf_noperm_auth_eng'):(hr?'projects_rd_social_audience_options_enf_noperm_hr_eng':'projects_rd_social_audience_options_enf_noperm_eng')),scheduled};
}
function audienceSourceKind(actor:StaffActor){
    const scheduled=scheduledFeaturePredicate('p.company_id','projects');
    const auth=!!actor.authority,hr=actor.iam?.hrAppointmentVersion!==undefined;
    if(scheduled==='FALSE')return {kind:hasPermission(actor,'records.read')?(auth?(hr?'projects_rd_social_audience_source_enf_auth_hr_prod':'projects_rd_social_audience_source_enf_auth_prod'):(hr?'projects_rd_social_audience_source_enf_hr_prod':'projects_rd_social_audience_source_enf_prod')):(auth?(hr?'projects_rd_social_audience_source_enf_noperm_auth_hr_prod':'projects_rd_social_audience_source_enf_noperm_auth_prod'):(hr?'projects_rd_social_audience_source_enf_noperm_hr_prod':'projects_rd_social_audience_source_enf_noperm_prod')),scheduled:null};
    if(scheduled==='TRUE')return {kind:hasPermission(actor,'records.read')?(auth?(hr?'projects_rd_social_audience_source_enf_auth_hr':'projects_rd_social_audience_source_enf_auth'):(hr?'projects_rd_social_audience_source_enf_hr':'projects_rd_social_audience_source_enf')):(auth?(hr?'projects_rd_social_audience_source_enf_noperm_auth_hr':'projects_rd_social_audience_source_enf_noperm_auth'):(hr?'projects_rd_social_audience_source_enf_noperm_hr':'projects_rd_social_audience_source_enf_noperm')),scheduled:null};
    return {kind:hasPermission(actor,'records.read')?(auth?(hr?'projects_rd_social_audience_source_enf_auth_hr_eng':'projects_rd_social_audience_source_enf_auth_eng'):(hr?'projects_rd_social_audience_source_enf_hr_eng':'projects_rd_social_audience_source_enf_eng')):(auth?(hr?'projects_rd_social_audience_source_enf_noperm_auth_hr_eng':'projects_rd_social_audience_source_enf_noperm_auth_eng'):(hr?'projects_rd_social_audience_source_enf_noperm_hr_eng':'projects_rd_social_audience_source_enf_noperm_eng')),scheduled};
}

/** A Social audience is a member reference, not Project management. Keep the
 * original owner/member scope, with current selected authority and purchased
 * history checked in the source statement before its limit. */
export async function socialProjectAudienceOptions(db:SqlDatabase,actor:StaffActor){
    const mode=await projectsPackageEnforcementMode();
    if(mode==='shadow')await readPurchasedAccess(db,mode,{companyId:actor.companyId,capability:'projects.wbs'});
    const scope=audienceScope(actor,mode==='enforced');
    const dispatch=audienceOptionsKind(actor,mode==='enforced');
    return (await nativeProjectReadAll<{id:string;title:string}>(dispatch.kind,dispatch.scheduled?[...scope.args,dispatch.scheduled]:scope.args,db)).results;
}

/** Called inside the existing source-first Social owner unit. That unit already
 * leases native Projects/members, purchase facts and IAM through final effects. */
export async function socialProjectAudienceSource(db:SqlDatabase,actor:StaffActor,id:string){
    const mode=await projectsPackageEnforcementMode();
    if(mode!=='enforced'){
      if(mode==='shadow')await readPurchasedAccess(db,mode,{companyId:actor.companyId,capability:'projects.wbs'});
      return null;
    }
    await checkPurchasedCapability(db,mode,{companyId:actor.companyId,capability:'projects.wbs',purpose:'history'});
    const scope=audienceScope(actor,true);
    const dispatch=audienceSourceKind(actor);
    const row=await nativeProjectReadFirst<{image:string}>(dispatch.kind,dispatch.scheduled?[...scope.args,id,dispatch.scheduled]:[...scope.args,id],db);
    if(!row)throw new ApiError(403,'PROJECT_AUDIENCE_FORBIDDEN','The original Project audience is unavailable in the current assignment.');
    return row.image;
}

/** Fixed native Social aliases; no caller-provided source label or authority.
 * Retained TypeScript fragment: the sole caller (collaboration
 * `work-social-read-policy.ts` `projectRead`) embeds this predicate text
 * into a larger native-planned statement, so it cannot be a standalone
 * planned read. Converting it needs a fragment fetch in that caller plus a
 * fragment registry entry in the Projects native planner — both outside
 * this task's allowlist (`native_read_plan.rs`, collaboration adapters).
 * Exact rendered bytes are pinned in
 * `tests/unit/projects/read-tail-r25-dedupe.test.ts`; delete this export
 * only once that caller fetches the fragment natively (zero TS callers). */
export function socialProjectAudienceReadPredicate(){
    return `(p.audience_kind IS DISTINCT FROM 'project' OR EXISTS(${staffProjectByRefHead('1','audience_project','p.audience_id','p.company_id','\n      ')}
      AND ${projectOwnerOrMemberColumnSql('audience_project','social_purchase_actor.user_id','m')}
      AND iam_role_allows(social_purchase_actor.role,p.company_id,'records.read')
      AND ${purchasedCapabilityPredicate('p.company_id','projects.wbs','history','social_purchase_actor.now_ms')}
      AND ${scheduledFeaturePredicate('p.company_id','projects')}))`;
}

export function collaborationHomeSources(db: SqlDatabase) {
    return { async projects(companyId: string, userId: string, userId2: string) {
            return nativeProjectReadAll<{
                id: string;
                title: string;
            }>('projects_rd_collaboration_home_projects',[companyId,userId,userId2],db);
        }, guardProjectAudience(key: string, value: "audience-project", id: string, companyId: string, userId: string, userId2: string) {
            return nativeProjectGuard('projects_guard_member_scope', key, value, [id, companyId, userId, userId2], db, companyId);
        } };
}
