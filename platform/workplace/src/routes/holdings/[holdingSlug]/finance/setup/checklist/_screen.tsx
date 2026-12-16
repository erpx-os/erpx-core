import { SectionWorkspace } from "@erpx/platform-workplace/components/section-workspace";
import { sectionWorkspaceTopics, workspaceTopicLinks } from "@erpx/work-projection-ui/lib/section-workspaces";

import { FeaturePage } from "@erpx/platform-shared-ui/components/features/feature-page";
import { FinanceWorkspace, financeStyles as styles } from "@erpx/finance-ui/components/finance-workspace";

import { hasPermission } from "@erpx/identity-access-ui/lib/permissions";
import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { publicScope, requireWorkContext } from "@erpx/identity-access-server/public/authorization";
import { readFinanceSetup } from "../_native-setup";
import { nativeJournalList } from "@erpx/finance-ui/lib/native-journal-list";
import { FinanceStarterControls } from "@erpx/finance-ui/components/finance-starter-controls";

export default async function FinanceSetupPage({ params, searchParams }: {
    params: Promise<{
        holdingSlug: string;
    }>;
    searchParams?: Promise<Record<string, string | string[] | undefined>>;
}) {
    const { holdingSlug } = await params, query = searchParams ? await searchParams : {}, requestedChart = typeof query.chart === "string" ? query.chart : null;
    const actor = await requireWorkContext(holdingSlug), base = workspaceBase(publicScope(actor));
    
    const nativeActor = actor.authority && actor.iam
      ? {
          userId: actor.userId,
          holdingId: actor.holdingId,
          holdingSlug,
          companyId: actor.companyId,
          branchId: actor.branchId,
          departmentId: actor.departmentId,
          assignmentId: actor.assignmentId,
          role: actor.role,
          assignmentScope: actor.assignmentScope,
          scope:
            actor.scope.kind === "holding"
              ? { kind: "holding" as const }
              : actor.scope.kind === "branch"
                ? { kind: "branch" as const, branchSlug: actor.scope.branchSlug ?? "" }
                : {
                    kind: "department" as const,
                    branchSlug: actor.scope.branchSlug ?? undefined,
                    departmentSlug: actor.scope.departmentSlug ?? "",
                  },
          authority: { revision: actor.authority.revision, assignmentVersion: actor.authority.assignmentVersion },
          modules: actor.modules,
          iam: { permissions: actor.iam.permissions },
        }
      : undefined;
    const setup = (await readFinanceSetup(actor, holdingSlug)).setup, ledger = setup.charts.length ? await nativeJournalList(nativeActor, holdingSlug, { chart: requestedChart ?? undefined }) ?? null : null;
    const step = "checklist";
    
    
    const complete = setup.checks.filter(check => check.complete).length;
    
    
    return <FeaturePage className="ui-page-content" data-source="live"><FinanceWorkspace base={base} context={ledger ? { chartId: String(ledger.chart.id), chartName: String(ledger.chart.name), currency: String(ledger.chart.base_currency) } : undefined} active="setup" title="Finance setup" description="Prepare the company before receiving documents and posting">
    <SectionWorkspace nested showHeading={false} title="Finance setup" items={workspaceTopicLinks(base, query, sectionWorkspaceTopics.finance)} selected={step} context={ledger ? `${ledger.chart.name} · ${ledger.chart.base_currency}` : "Company setup"}>
    {<><section className={styles.hero}><div><p className="eyebrow">Readiness</p><strong>{complete}/{setup.checks.length}</strong><p>Key setup checks found by the system</p></div><aside><b>{complete === setup.checks.length ? "Ready to test the workflow" : "Setup still required"}</b><span className="muted">Go-live requires a close simulation and accountable data review.</span></aside></section>
    <section className={styles.panel}><h2>Getting-started checklist</h2>{setup.checks.map(check => <div className={styles.check} data-complete={check.complete} key={check.id}><span className={styles.checkMark}>{check.complete ? "✓" : "·"}</span><b>{check.label}</b><span className="muted">{check.detail}</span></div>)}</section></>}
    {false}
    {!setup.charts.length && actor.scope.kind === "holding" && hasPermission(actor, "finance.write") && <FinanceStarterControls base={base}/>}
    {false}
    {false}
    {false}
    {false}
    {false}
    {false}
    {false}
    {false}
    {false}
  </SectionWorkspace></FinanceWorkspace></FeaturePage>;
}
