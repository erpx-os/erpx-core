import { canonicalUiHref } from "@erpx/work-projection-ui/lib/destination-registry";
import { SectionWorkspace } from "@erpx/platform-workplace/components/section-workspace";
import { sectionWorkspaceTopics, workspaceTopicLinks } from "@erpx/work-projection-ui/lib/section-workspaces";
import { ActionLink as UiActionLink } from "@erpx/platform-ui/components/foundation";

import { FeaturePage } from "@erpx/platform-shared-ui/components/features/feature-page";
import { FinanceWorkspace, financeStyles as styles } from "@erpx/finance-ui/components/finance-workspace";

import { OpeningBalanceImport } from "@erpx/finance-ui/components/ledger-controls";
import { hasPermission } from "@erpx/identity-access-ui/lib/permissions";
import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { publicScope, requireWorkContext } from "@erpx/identity-access-server/public/authorization";
import { readFinanceSetup } from "../_native-setup";
import { nativeJournalList } from "@erpx/finance-ui/lib/native-journal-list";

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
    const step = "opening";
    
    
    const complete = setup.checks.filter(check => check.complete).length;
    
    
    return <FeaturePage className="ui-page-content" data-source="live"><FinanceWorkspace base={base} context={ledger ? { chartId: String(ledger.chart.id), chartName: String(ledger.chart.name), currency: String(ledger.chart.base_currency) } : undefined} active="setup" title="Finance setup" description="Prepare the company before receiving documents and posting">
    <SectionWorkspace nested showHeading={false} title="Finance setup" items={workspaceTopicLinks(base, query, sectionWorkspaceTopics.finance)} selected={step} context={ledger ? `${ledger.chart.name} · ${ledger.chart.base_currency}` : "Company setup"}>
    {false}
    {setup.charts.length > 1 && <section className={styles.panel} aria-label="Finance chart selector"><h2>{"Opening balance chart"}</h2><p className="muted">The selected chart controls the accounts and periods shown below.</p><div className="ui-form-actions">{setup.charts.map(chart => <UiActionLink appearance="standard" variant="secondary" data-active={ledger?.chart.id === chart.id || undefined} href={canonicalUiHref(`${base}/finance/setup?step=${step}&chart=${encodeURIComponent(String(chart.id))}`)} key={String(chart.id)}>{String(chart.name)} · {String(chart.base_currency)}</UiActionLink>)}</div></section>}
    {false}
    {false}
    {false}
    {hasPermission(actor, "finance.write") && ledger && <OpeningBalanceImport base={base} chart={ledger.chart} accounts={ledger.accounts} periods={ledger.periods} parties={setup.parties}/>}
    {!ledger && <p className={styles.empty}>Create a chart of accounts before importing opening balances.</p>}
    {false}
    {false}
    {false}
    {false}
    {false}
  </SectionWorkspace></FinanceWorkspace></FeaturePage>;
}
