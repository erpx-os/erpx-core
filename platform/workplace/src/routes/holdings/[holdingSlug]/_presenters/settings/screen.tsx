import { canonicalUiHref } from "@erpx/work-projection-ui/lib/destination-registry";
import {sectionWorkspaceTopics,workspaceTopicLinks} from "@erpx/work-projection-ui/lib/section-workspaces";
import {SectionWorkspace} from "@erpx/platform-workplace/components/section-workspace";
import {BrandIdentityConsole} from "@erpx/brand-ui/components/brand-identity-console";
import {authorizeWorkspaceBrand} from "@erpx/brand-ui/lib/native-brand-identity";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {type RouteSearch} from "@erpx/platform-shared-ui/lib/route-context";
import { operationsPresentationQueries } from "@erpx/operations-server/public/presentation-queries";


import { ActionLink as UiActionLink } from "@erpx/platform-ui/components/foundation";
import { BetaSettings } from "@erpx/collaboration-ui/components/settings";
import {
  FeatureWidget,
  WidgetGrid,
} from "@erpx/platform-shared-ui/components/features/feature-page";
import { AiProviders } from "@erpx/platform-administration-ui/components/ai-providers";
import { ApprovalAdministration } from "@erpx/workflow-ui/components/approval-administration";
import { BrandAdministration } from "@erpx/brand-ui/components/brand-administration";
import { StaffSettingsControls } from "@erpx/people-payroll-ui/components/staff-settings-controls";
import { FlowSettingsHub } from "@erpx/platform-workplace/components/flow-settings-hub";
import { RequestAdministration } from "@erpx/platform-workplace/components/request-administration";
import { ServiceTeams } from "@erpx/platform-workplace/components/service-teams";
import { adminSections, type AdminSection } from "@erpx/platform-shared-ui/lib/administration";
import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { peopleContextHref } from "@erpx/people-payroll-ui/lib/people-route-context";
import { hasPermission } from "@erpx/identity-access-ui/lib/permissions";
import { administrationAccess } from "@erpx/platform-runtime-server/public/administration";

import { publicScope, requireWorkContext } from "@erpx/identity-access-server/public/authorization";

import { accessPage } from "@erpx/work-projection-server/public/page-error";



import { notFound, redirect } from "next/navigation";
import styles from "@erpx/platform-workplace/routes/holdings/[holdingSlug]/_presenters/settings/settings.module.css";
import { Card } from "@erpx/platform-ui/components/foundation";
export default async function Settings({
  params,
  searchParams,
}: {
  params: Promise<{ holdingSlug: string }>;
  searchParams: Promise<RouteSearch>;
}) {
  const actor = await requireWorkContext((await params).holdingSlug),
    base = workspaceBase(publicScope(actor));
  const access = await administrationAccess(actor),
    query = await searchParams;
  const section = (typeof query.section === "string" ? query.section : (actor.beta?access.sections[0]:sectionWorkspaceTopics.administration.find(topic=>access.sections.includes(topic.query.section as AdminSection))?.query.section)??"feedback") as AdminSection;
  if (!actor.beta && section === "organization")
    redirect(canonicalUiHref(`${base}/people?company=${encodeURIComponent(actor.companyId)}&tab=settings`));
  if (!actor.beta && section === "people") redirect(peopleContextHref(base, query, { panel: "settings", section: null }));
  // Preserve the legacy staff-settings read-only organization view.
  const readOnlyOrganization =
    !actor.beta && section === "organization" && !access.manageOrganization;
  if (!adminSections.some(([id]) => id === section)) notFound();
  if (!access.sections.includes(section) && !readOnlyOrganization)
    return accessPage("permission", actor.holdingSlug);
  if (
    section === "approvals" &&
    !access.manageOrganization &&
    ((typeof query.record==="string"?query.record:undefined) || (typeof query.kind==="string"?query.kind:undefined))
  )
    return accessPage("permission", actor.holdingSlug);
  const presentation = await operationsPresentationQueries(actor.holdingId);
  const options =
    section === "organization" ? await presentation.staffSettings(actor) : null;
  const branches = options
    ? await presentation.scopedBranchNames(actor.companyId, actor.branchId, actor.branchId)
    : null;
  const canOpenReadiness =
    access.manageOrganization && !actor.branchId && !actor.departmentId;
  const canOpenStripe =
    !actor.branchId &&
    !actor.departmentId &&
    (hasPermission(actor, "finance.approve") ||
      hasPermission(actor, "pos.payments.configure"));
  const sharedTopics=sectionWorkspaceTopics.administration.filter(topic=>access.sections.includes(topic.query.section as AdminSection)&&(topic.id!=='brand:media'||access.manageOrganization||access.owner));
  const topics=workspaceTopicLinks(base,query,sharedTopics);
  if(actor.beta)for(const [id,title] of adminSections.filter(([id])=>access.sections.includes(id)&&['people','organization'].includes(id)))topics.push({id,title,description:undefined,href:canonicalUiHref(`${base}/settings?section=${id}`)});
  const approvalTab=typeof query.tab==='string'&&['templates','issues','history'].includes(query.tab)?query.tab:'templates';
  const brandTab=typeof query.tab==='string'?query.tab:'identity';
  if(section==='brand'&&!['identity','media','history'].includes(brandTab))notFound();
  if(section==='brand'&&!topics.some(topic=>topic.id===`brand:${brandTab}`))return accessPage('permission',actor.holdingSlug);
  const brandData=section==='brand'&&brandTab!=='media'?await (async()=>{const data=await authorizeWorkspaceBrand(actor,actor.holdingSlug);if(!data)throw new ApiError(503,'NATIVE_BRAND_UNAVAILABLE','The native Brand identity reader is unavailable.');return data;})():undefined;
  return (
    <SectionWorkspace title="Administration settings" items={topics} selected={section==='brand'?`brand:${brandTab}`:section==='approvals'?`approvals:${approvalTab}`:section} context={section==='brand'?topics.find(topic=>topic.id===`brand:${brandTab}`)?.title:adminSections.find(([id])=>id===section)?.[1]}>



      {(canOpenReadiness || canOpenStripe) && (
        <nav className={styles.shortcuts} aria-label="Related settings">
          {canOpenReadiness && (
            <UiActionLink appearance="standard" variant="secondary"

              href={canonicalUiHref(`${base}/settings/business-readiness`)}
            >
              Business readiness · A–J
            </UiActionLink>
          )}
          {canOpenStripe && (
            <UiActionLink appearance="standard" variant="secondary" href={canonicalUiHref(`${base}/settings/stripe`)}>
              Company Stripe · POS and PMS
            </UiActionLink>
          )}
        </nav>
      )}
      {section === "approvals" && !(typeof query.record==="string"?query.record:undefined) && <FlowSettingsHub embedded actor={actor} base={base} tab={typeof query.tab==="string"&&["templates","issues","history"].includes(query.tab)?query.tab:"templates"}/>}
      {section==='brand'&&(brandTab==='media'?<BrandAdministration appearance="standard" base={base} {...await presentation.listBrandProfiles(actor)} canHolding={access.owner} canBranches={access.manageOrganization} canStorefront={access.manageOrganization&&actor.scope.kind==='holding'} canReviewPublications={hasPermission(actor,'records.review')||hasPermission(actor,'commerce.approve')}/>:<BrandIdentityConsole base={base} data={brandData!} section={brandTab==='history'?'history':'identity'} embedded/>)}
      <WidgetGrid>
        {section === "people" && (
          <FeatureWidget
            id="people-settings-people-access"
            title="People & access"
          >
            <Card as="section" appearance="standard" className="ui-panel">
              <UiActionLink appearance="standard" variant="secondary" href={canonicalUiHref(`${base}/iam`)}>
                Identity & access administration
              </UiActionLink>
              <p>
                Manage employee details and individual access from each person’s
                profile.
              </p>
              <UiActionLink appearance="standard" variant="primary" href={canonicalUiHref(`${base}/people`)}>
                Open people directory
              </UiActionLink>
              {!actor.beta && (
                <p className="muted">
                  To invite someone, open their profile and choose Invite to
                  ERPX. An independent administrator approves the request before
                  ERPX sends the activation email. Delivery status and recovery
                  actions appear below.
                </p>
              )}
            </Card>
          </FeatureWidget>
        )}
        {section === "ai" && access.manageAiProviders && (
          <AiProviders
            base={base}
            canBilling={access.owner}
            data={await presentation.aiProviderOverview(actor)}
          />
        )}
        {section === "organization" && options && (
          <>
            <BrandAdministration appearance="standard"
              base={base}
              {...await presentation.listBrandProfiles(actor)}
              canHolding={access.owner}
              canBranches={access.manageOrganization}
              canStorefront={
                access.manageOrganization && actor.scope.kind === "holding"
              }
              canReviewPublications={
                hasPermission(actor, "records.review") ||
                hasPermission(actor, "commerce.approve")
              }
            />
            <FeatureWidget
              id="people-settings-organization-chart-and-positions"
              title="Organization chart and positions"
            >
              <Card as="section" appearance="standard" className="ui-panel">
                <p>
                  Manage staff levels, reporting managers, vacancies, and
                  reusable organization templates.
                </p>
                <UiActionLink appearance="standard" variant="primary" href={canonicalUiHref(`${base}/people?company=${encodeURIComponent(actor.companyId)}&tab=settings`)}>
                  Open organization
                </UiActionLink>
              </Card>
            </FeatureWidget>
            {access.owner && (
              <ServiceTeams
                base={base}
                options={await presentation.serviceTeamOptions(actor)}
                companyId={actor.companyId}
                userId={actor.userId}
              />
            )}
            <FeatureWidget appearance="standard" id="people-settings-branches" title="Branches">
              <Card as="section" appearance="standard" className="ui-panel">
                {branches?.results.map((b) => (
                  <p key={b.display_name}>{b.display_name}</p>
                ))}
              </Card>
            </FeatureWidget>
            {access.manageOrganization ? (
              <StaffSettingsControls base={base} options={options} />
            ) : (
              <FeatureWidget
                id="people-settings-staff-levels-and-department-heads"
                title="Staff levels and department heads"
              >
                <Card as="section" appearance="standard" className="ui-panel">
                  {options.levels.map((l) => (
                    <p key={l.id}>
                      {l.name} ·{" "}
                      {l.level_number
                        ? `Level ${l.level_number}`
                        : "Legacy level"}
                    </p>
                  ))}
                  {options.departments.map((d) => (
                    <p key={d.id}>
                      {d.display_name} · {d.head_name}
                    </p>
                  ))}
                </Card>
              </FeatureWidget>
            )}
          </>
        )}
        {section === "approvals" && ((typeof query.record==="string"?query.record:undefined) || query.tab === "issues" || !access.manageOrganization) &&
          (access.manageOrganization ? (
            (typeof query.kind==="string"?query.kind:undefined) === "request" ? (
              <RequestAdministration
                actor={actor}
                base={base}
                record={(typeof query.record==="string"?query.record:undefined)}
              />
            ) : (
              <ApprovalAdministration
                actor={actor}
                base={base}
                kind={(typeof query.kind==="string"?query.kind:undefined)}
                record={(typeof query.record==="string"?query.record:undefined)}
              />
            )
          ) : (
            <FeatureWidget appearance="standard" id="people-settings-routines" title="Routines">
              <Card as="section" appearance="standard" className="ui-panel">
                <p>
                  Browse published routines and manage the templates you own.
                </p>
                <UiActionLink appearance="standard" variant="primary" href={canonicalUiHref(`${base}/routine-templates`)}>
                  Routine templates
                </UiActionLink>
              </Card>
            </FeatureWidget>
          ))}
        {section === "approvals" && access.owner && !(typeof query.record==="string"?query.record:undefined) && query.tab === "issues" && (
          <RequestAdministration actor={actor} base={base} />
        )}
        {(section === "usage" ||
          section === "feedback" ||
          (actor.beta && ["people", "organization"].includes(section))) && (
          <BetaSettings
            key={section}
            base={base}
            owner={access.owner}
            section={section}
            beta={!!actor.beta}
          />
        )}
      </WidgetGrid>
    </SectionWorkspace>
  );
}
