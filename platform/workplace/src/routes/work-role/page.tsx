import type { PageProps } from "@erpx/platform-contracts/next-routes";
import {workRoleDisplayChoices} from "@erpx/identity-access-ui/lib/work-role-display";

import { PageContent } from "@erpx/platform-ui/components/patterns";
import { assignmentApplies, canEnterManageErpx } from "@erpx/identity-access-server/public/authorization";
import { WorkspaceMenu } from "@erpx/platform-workplace/components/workspace-menu";
import { workspaceChoices } from "@erpx/organization-server/public/workspace-choices";
import { redirect } from 'next/navigation';
import { safeReturnPath } from "@erpx/platform-shared-ui/lib/access-problem";
import { parseHoldingWorkspace,workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { workRoleOptions } from "@erpx/work-projection-server/public/work-role-options";
import { WorkRolePicker } from '@erpx/platform-workplace/components/work-role-picker';
import { pageError } from "@erpx/work-projection-server/public/page-error";
import { accountQuickAccessItems } from "@erpx/identity-access-server/public/account-quick-access";
import { readNativeQuickAccessPreferenceForRequest } from "@erpx/identity-access-server/public/native-quick-access";
import { QuickAccessShelf } from "@erpx/work-projection-ui/components/quick-access/shelf";
import rail from "@erpx/work-projection-ui/components/quick-access/area-rail.module.css";
export const dynamic='force-dynamic';
export default async function WorkRolePage({searchParams}:PageProps<'/work-role'>){
 const from=safeReturnPath((await searchParams).from);if(!from)redirect('/');
 const parts=new URL(from,'https://erpx.invalid').pathname.split('/').filter(Boolean);
 const parsed=parseHoldingWorkspace(parts[1],parts.slice(2));if(!parsed)redirect('/');
 const {access,options,selection,selected}=await workRoleOptions(parsed.scope).catch(error=>pageError(error,parts[1]));
 if(selected && assignmentApplies(selected,access.scope))redirect(from);
 const [canManageErpx,choices] = await Promise.all([
  canEnterManageErpx().catch(()=>false),
  workspaceChoices(),
 ]);
 const items=accountQuickAccessItems('work-role',{hasWorkspace:choices.length>0,hasRoles:options.length>0});
 const preferences=await readNativeQuickAccessPreferenceForRequest('account-work-role',workspaceBase(parsed.scope),items.map(item=>item.id));
 const current =
  access.scope.kind === "holding"
   ? {
      kind: "holding" as const,
      holdingSlug: access.scope.holdingSlug,
      companyId: access.scope.companyId,
     }
   : access.scope.kind === "branch"
    ? {
       kind: "branch" as const,
       holdingSlug: access.scope.holdingSlug,
       companyId: access.scope.companyId,
       branchId: access.scope.branchId,
      }
    : {
       kind: "department" as const,
       holdingSlug: access.scope.holdingSlug,
       companyId: access.scope.companyId,
       branchId: access.scope.branchId,
       departmentId: access.scope.departmentId,
      };
 return (
  <>
  <a href="#work-role-content" className="skip-link">Skip to work role</a>
  <PageContent as="main" style={{maxWidth:1360}}>
   <header style={{maxWidth:700,marginBottom:24}}>
    <h1>Choose your work role</h1>
    <p>Each role uses only its own permissions. Select the company and team scope you need.</p>
    <p>{access.email}</p>
   </header>
   <div className={rail.layout}>
   <aside className={rail.rail} aria-label="Quick access">
    <QuickAccessShelf appearance="standard" items={items} initialPreferences={preferences} defaultIds={items.map(item=>item.id)} endpoint={`/api/v1/account/quick-access/work-role?from=${encodeURIComponent(from)}`} requestMode="plain" embedded placement="rail" />
   </aside>
   <div id="work-role-content" tabIndex={-1} className={rail.content}>
   <section style={{display:"grid",gap:16,maxWidth:520}}>
    <div id="role-picker"><WorkRolePicker base={workspaceBase(parsed.scope)} options={workRoleDisplayChoices(options)} revision={selection?.revision??0} from={from} companyId={access.scope.companyId} activeAssignmentId={selected?.id} /></div>
    <div id="available-workspaces"><WorkspaceMenu appearance="standard" label={access.scope.holdingSlug} choices={choices} current={current} canManageErpx={canManageErpx} /></div>
   </section>
   </div>
   </div>
  </PageContent>
  </>
 );
}
