import { legalPresentationQueries } from "@erpx/legal-server/public/presentation-queries";

import { PageContent } from "@erpx/platform-ui/components/patterns";
import { requireWorkContext, publicScope } from "@erpx/identity-access-server/public/authorization";

import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";

import { LegalWorkspace } from "@erpx/records-ui/components/loaders/legal--legal-workspace";
import { kinds, type LegalKind } from "@erpx/legal-server/public/rules/model";
export const dynamic = "force-dynamic";
export default async function LegalPage({
  params,
  searchParams,
}: {
  params: Promise<{ holdingSlug: string }>;
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const { holdingSlug } = await params,
    a = await requireWorkContext(holdingSlug),
    presentation = await legalPresentationQueries(a.holdingId),
    q = await searchParams,
    // The register data is required even when the initial work view is
    // "mine"/"deadlines": the workspace tab switch is client-side and must not
    // render an empty register until a full reload.
    retained = await presentation.legalData(a, { ...q, kind: q.kind ?? "request" }),
    // W-SSR waiver (legal bind): the optional native-register SSR overlay
    // is removed with the TS handler; the browser register hydrates from
    // the pinned native GET legal route. Retained read always ran first.
    initial = retained;
  return (
    <PageContent  data-source="live">
      <LegalWorkspace
        base={workspaceBase(publicScope(a))}
        initial={initial}
        initialKind={typeof q.kind === "string" && kinds.includes(q.kind as LegalKind) ? q.kind as LegalKind : "request"}
        initialCreate={q.new === "request"}
        initialDetail={
          typeof q.record === "string" ? await presentation.detail(a, q.record) : null
        }
      />
    </PageContent>
  );
}
