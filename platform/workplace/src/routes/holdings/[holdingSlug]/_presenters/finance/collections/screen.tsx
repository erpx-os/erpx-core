import { FeaturePage } from "@erpx/platform-shared-ui/components/features/feature-page";
import { FinanceWorkspace } from "@erpx/finance-ui/components/finance-workspace";
import { FinanceCollectionControls } from "@erpx/finance-ui/components/finance-collection-controls";
import {
  FormLayout,
  Field,
  Select,
  TextInput,
  Button,
} from "@erpx/platform-ui/components/foundation";
import { publicScope, requireWorkContext } from "@erpx/identity-access-server/public/authorization";
import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { hasPermission } from "@erpx/identity-access-ui/lib/permissions";
import { nativeJournalList } from "@erpx/finance-ui/lib/native-journal-list";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {
  collectionWorkspace,
  cashDueForecast,
} from "@erpx/finance-server/public/finance-collections";
import { financeCompanyTools } from "@erpx/finance-server/public/finance-company-tools";
export const dynamic = "force-dynamic";
export default async function CollectionsPage({
  params,
  searchParams,
}: {
  params: Promise<{ holdingSlug: string }>;
  searchParams: Promise<{ chart?: string; asOf?: string; invoiceCursor?: string; caseCursor?: string; q?: string }>;
}) {
  const actor = await requireWorkContext((await params).holdingSlug),
    base = workspaceBase(publicScope(actor)),
    query = await searchParams;
  const nativeActor = actor.authority && actor.iam
    ? {
        userId: actor.userId,
        holdingId: actor.holdingId,
        holdingSlug: actor.holdingSlug,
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
  const ledger = await nativeJournalList(nativeActor, actor.holdingSlug, { chart: query.chart });
  if (!ledger)
    throw new ApiError(503, "NATIVE_FINANCE_UNAVAILABLE", "The native Finance journal-list service is unavailable.");
  const asOf = query.asOf ?? new Date().toISOString().slice(0, 10),
    [data, forecast, tools] = await Promise.all([
      collectionWorkspace(actor, asOf, query),
      cashDueForecast(actor, { chartId: String(ledger.chart.id), asOf }),
      financeCompanyTools(actor),
    ]),
    enabled = tools.some((r) => r.tool === "collections" && r.enabled === 1);
  return (
    <FeaturePage className="ui-page-content" data-source="live">
      <FinanceWorkspace actor={actor}
        base={base}
        active="cash"
        title="Collections and cash forecast"
        description="Review overdue obligations and cash due dates"
        context={{
          chartId: String(ledger.chart.id),
          chartName: String(ledger.chart.name),
          currency: String(ledger.chart.base_currency),
        }}
      >
        <FormLayout className="ui-form-grid">
          <Field appearance="standard">
            Book
            <Select
              appearance="standard"
              name="chart"
              defaultValue={String(ledger.chart.id)}
            >
              {ledger.charts.map((c) => (
                <option key={String(c.id)} value={String(c.id)}>
                  {String(c.name)}
                </option>
              ))}
            </Select>
          </Field>
          <Field appearance="standard">Customer, invoice or message<TextInput appearance="standard" name="q" defaultValue={query.q ?? ""}/></Field>
          <Field appearance="standard">
            As of
            <TextInput
              appearance="standard"
              name="asOf"
              type="date"
              defaultValue={asOf}
            />
          </Field>
          <Button appearance="standard" type="submit">
            Show forecast
          </Button>
        </FormLayout>
        <FinanceCollectionControls
          base={base}
          data={data}
          query={query}
          forecast={forecast}
          canWrite={hasPermission(actor, "finance.write") && enabled}
          canApprove={hasPermission(actor, "finance.approve")}
          userId={actor.userId}
        />
      </FinanceWorkspace>
    </FeaturePage>
  );
}
