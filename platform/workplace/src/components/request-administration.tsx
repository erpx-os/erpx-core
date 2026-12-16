import { canonicalUiHref } from "@erpx/work-projection-ui/lib/destination-registry";
import Link from "@erpx/platform-workplace/components/workspace-link";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { requestAdministrationData } from "@erpx/records-server/public/request-administration";
import { RequestRepair } from "@erpx/platform-workplace/components/service-teams";
import { approvalAdminHref } from "@erpx/platform-shared-ui/lib/administration";
import { Card } from "@erpx/platform-ui/components/foundation";
import { headers } from "next/headers";
export async function RequestAdministration({
  actor,
  base,
  record,
}: {
  actor: WorkContext;
  base: string;
  record?: string;
}) {
  const cookie = (await headers()).get("cookie");
  // The native detail payload carries title, version and nextAction; the administration port type omits them.
  type Issue = NonNullable<Awaited<ReturnType<typeof requestAdministrationData>>>[number];
  const issues = (await requestAdministrationData(actor, record, cookie)) as (Issue & {
    request: Issue["request"] & { title: string; version: number };
    nextAction: string;
  })[] | null;
  if (!issues) return null;
  return (
    <Card as="section" appearance="standard" className="ui-panel">
      <h2>Employee request routing</h2>
      <p>
        Resolve missing service coverage, unavailable handlers, or independent
        department approval.
      </p>
      <p>
        <Link href={canonicalUiHref(`${base}/settings?section=organization#service-teams`)}>
          Configure service teams and coverage
        </Link>
      </p>
      {!issues.length && (
        <p>No employee request routing issues in this scope.</p>
      )}
      {issues.map((d) => {
        const route = d.route;
        return (
          <Card as="article" appearance="standard" className="ui-panel" key={d.request.id}>
            <h3>
              <Link href={canonicalUiHref(`${base}/requests/${d.request.id}`)}>
                {d.request.title || "Untitled request"}
              </Link>
            </h3>
            <p>{d.blockedReason ?? d.nextAction}</p>
            {record ? (
              <RequestRepair
                base={base}
                id={d.request.id}
                version={d.request.version}
                approvers={route?.steps[0]?.candidateUserIds ?? []}
                companyId={actor.companyId}
                userId={actor.userId}
              />
            ) : (
              <Link href={approvalAdminHref(base, "request", d.request.id)}>
                Resolve routing issue
              </Link>
            )}
          </Card>
        );
      })}
    </Card>
  );
}
