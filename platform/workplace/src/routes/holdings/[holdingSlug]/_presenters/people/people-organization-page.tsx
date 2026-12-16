import {forbidden} from 'next/navigation';
import {headers} from 'next/headers';
import {peopleExplorerDetail} from "@erpx/people-payroll-server/public/people-explorer-detail";
import type {OrganizationSelection} from "@erpx/people-payroll-ui/components/organization-explorer";
import { FeaturePage } from "@erpx/platform-shared-ui/components/features/feature-page";
import { PeopleNavigation } from "@erpx/people-payroll-ui/components/people-navigation";
import { PeopleOrganizationWorkspace } from "@erpx/people-payroll-ui/components/people-organization-workspace";
import { PeopleStructureWorkspace } from "@erpx/people-payroll-ui/components/people-structure-workspace";
import { emptyDraft } from "@erpx/organization-ui/lib/organization-draft";
import {
  nativeOrganizationDetail,
  nativeOrganizationFailure,
  nativeOrganizationPage,
} from "@erpx/organization-ui/lib/native-organization";
import { PageHeader } from "@erpx/platform-ui/components/primitives";
import { hasPermission } from "@erpx/identity-access-ui/lib/permissions";
import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { publicScope, type WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { pageError } from "@erpx/work-projection-server/public/page-error";
import { peopleWorkspaceData } from "@erpx/people-payroll-server/public/people-workspace";
import styles from "@erpx/platform-workplace/routes/holdings/[holdingSlug]/_presenters/people/people-organization-page.module.css";

export async function PeopleOrganizationPage({ actor, search }: {
  actor: WorkContext;
  search: { [key:string]:string|undefined; status?: string; view?: string; person?: string; department?: string; team?: string; tab?: string; edit?: string; changeId?: string; changeState?: string; changeQuery?: string; changePage?: string };
}) {
  const base = workspaceBase(publicScope(actor));
  const incoming = await headers();
  const { directory, archivedPeople, accessOrganization: retainedOrganization, canManage, canManageStructure,purchases } =
    await peopleWorkspaceData(actor, search, incoming).catch(error => pageError(error, actor.holdingSlug));
  // Organization-owned page facts come from the native workspace when it is
  // configured. A configured failure is closed by the route error boundary;
  // only an absent configuration keeps the retained Organization read.
  const nativeOrganization = retainedOrganization
    ? await nativeOrganizationPage(
        actor,
        actor.holdingSlug,
        {
          changeId: search.changeId,
          changeState: search.changeState,
          changeQuery: search.changeQuery,
          changePage: search.changePage,
        },
        incoming,
        retainedOrganization,
      ).catch(error => {
        const failure = nativeOrganizationFailure(error);
        return pageError(
          failure ? new ApiError(failure.status, failure.code, failure.message) : error,
          actor.holdingSlug,
        );
      })
    : undefined;
  const accessOrganization = nativeOrganization?.access ?? retainedOrganization;
  const kind=["person","company","branch","department","team","position","level","unassigned"].find(kind=>search[kind]);
  if(search.tab==='working-time'&&!canManage)forbidden();
  let initialDetail=kind&&!search.new&&!search.panel?await peopleExplorerDetail(actor,{kind:kind as OrganizationSelection['kind'],id:search[kind]!},search.tab==='working-time'?(kind==='person'?'profile':'overview'):search.tab??(kind==='person'?'profile':'overview'),search.status==='archived',search).catch(error=>pageError(error,actor.holdingSlug)):undefined;
  if (nativeOrganization && initialDetail?.organization) {
    // Keep the retained People/default fields the native workspace cannot
    // represent, but replace every Organization-owned fact.
    initialDetail = {
      ...initialDetail,
      organization: nativeOrganizationDetail(
        nativeOrganization.overview,
        initialDetail.organization,
        nativeOrganization.access.canManage,
      ),
    };
  }
  const canReadPay = hasPermission(actor, "people.compensation.read") || hasPermission(actor, "people.compensation.payroll");
  const workspaceProps = {
    purchases,
    base,
    initialDetail,
    holdingName: actor.holdingName,
    currentCompanyId: actor.companyId,
    actorId: actor.userId,
    data: directory,
    archivedPeople,
    accessOrganization,
    organization: nativeOrganization?.overview ?? null,
    privatePerson: null,
    groups: [],
    editorNodes: [],
    staffOptions: null,
    lifecycle: null,
    history: [],
    branding: null,
    authority: null,
    canManage,
    canManageStructure,
    canReadPay,
    canApprovePay: hasPermission(actor, "people.compensation.approve"),
    canOpenHrSettings: !actor.branchId && !actor.departmentId && (hasPermission(actor, "people.payroll.details") || hasPermission(actor, "leave.policy.manage") || canManage && hasPermission(actor, "organization.manage")),
  };
  const workspace = search.view === "legacy"
    ? <PeopleStructureWorkspace
        key={`${actor.userId}:${actor.companyId}`}
        people={workspaceProps}
        definition={emptyDraft()}
      />
    : <PeopleOrganizationWorkspace {...workspaceProps} />;
  return <FeaturePage className={`content-stack ${styles.page}`} data-source="live">
    <PageHeader appearance="standard" eyebrow="Your team" title="People" description="Choose a unit to manage its positions, people, and team schedule." />
    <PeopleNavigation base={base} actor={actor} scopeKind={actor.scope.kind} active="directory" />
    {workspace}
  </FeaturePage>;
}
