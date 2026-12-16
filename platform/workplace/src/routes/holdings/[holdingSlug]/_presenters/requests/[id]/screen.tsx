import type { ComponentProps } from "react";
import { canonicalUiHref } from "@erpx/work-projection-ui/lib/destination-registry";
import { recordsPresentationQueries } from "@erpx/records-server/public/presentation-queries";

import { RecordSections } from "@erpx/records-ui/components/loaders/workplace--record-sections";
import { InlineNotice } from "@erpx/platform-ui/components/foundation";

import { ActionLink as UiActionLink } from "@erpx/platform-ui/components/foundation";
import { FeaturePage, FeatureWidget,WidgetGrid } from "@erpx/platform-shared-ui/components/features/feature-page";
import { EmbeddedPageHeader } from "@erpx/records-ui/components/embedded-page-header";
import { FlowPanel,documentFlow } from "@erpx/platform-workplace/components/flow-panel";
import { RecordNextAction } from "@erpx/platform-workplace/components/record-next-action";
import { PurchaseRequestProgress } from "@erpx/platform-workplace/components/purchase-request-progress";
import { RequestAi } from "@erpx/records-ui/components/loaders/workplace--request-ai";
import { RequestActions, RequestEditor, RequestFiles, RequestHistory, RequestState } from "@erpx/records-ui/components/loaders/workplace--request-controls";
import styles from "@erpx/platform-workplace/components/services.module.css";
import { approvalAdminHref } from "@erpx/platform-shared-ui/lib/administration";
import { categoryLabel,requestKinds } from "@erpx/people-payroll-ui/lib/employee-services";
import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { publicScope,requireWorkContext } from "@erpx/identity-access-server/public/authorization";
import {commercePermissions} from '@erpx/commerce-server/public/commerce';
import { headers } from "next/headers";

import { pageError } from "@erpx/work-projection-server/public/page-error";

import { RecordLink as Link } from "@erpx/records-ui/components/record-link";
import { Card } from "@erpx/platform-ui/components/foundation";
export default async function RequestPage({
  params,
  searchParams,
}: {
  params: Promise<{ holdingSlug: string; id: string }>;
  searchParams: Promise<{ return?: string }>;
}) {
  const cookie = (await headers()).get("cookie");
  const { holdingSlug, id } = await params,
    actor = await requireWorkContext(holdingSlug),
    base = workspaceBase(publicScope(actor)),
    presentation = await recordsPresentationQueries(actor.holdingId),
    detail = await presentation.employeeRequestDetail(actor, id, cookie).catch(
      (e: unknown) => {
        return pageError(e, actor.holdingSlug);
      },
    ),
    row = detail.request,
    query = await searchParams;
  // The native detail payload carries the control shapes; its port type leaves handlers and children untyped.
  const uiDetail = detail as unknown as ComponentProps<typeof RequestFiles>["detail"];
  const children = detail.children as unknown as { id: string; title: string; kind: string; state: string }[];
  const purchaseProgress = row.kind === "purchase"
    ? await presentation.purchaseRequestProgress(actor, row.id, cookie)
    : null;
  const back = new URLSearchParams(query.return ?? "");
  for (const key of [...back.keys()])
    if (!["view", "q", "queue", "type", "responsibility", "offset", "tracking"].includes(key))
      back.delete(key);
  const latestMessage = [...uiDetail.events].reverse().find((e) => e.note);
  const flow = await documentFlow(actor,"request",id);
  const savedApproval = JSON.parse(row.approval_json) as {route?:{steps?:{userId:string}[]};decisions?:{userId?:string;originalApproverUserId?:string;actualApproverUserId?:string}[]};
  const approverIds = [...new Set([...(savedApproval.route?.steps??[]).map(step=>step.userId),...(savedApproval.decisions??[]).flatMap(decision=>[decision.userId,decision.originalApproverUserId,decision.actualApproverUserId].filter((id):id is string=>!!id))])];
  const approverNames = Object.fromEntries(await Promise.all(approverIds.map(async userId=>{
    const person=await presentation.requestApproverLegalName(actor.companyId, userId);
    return [userId,person?.legal_name??userId] as const;
  })));
  const quotation = row.kind === "purchase" && commercePermissions(actor).purchase ? await presentation.requestQuotation(id, actor.companyId) : null;
  return (
    <FeaturePage className={`content ${styles.stack}`} data-source="live">
      <Link href={canonicalUiHref(`${base}/work${back.size ? `?${back}` : ""}`)}>
        ← Back to Work
      </Link>
      <EmbeddedPageHeader appearance="standard"
        title={row.title || "Untitled request"}
        description={`${requestKinds.find(([id]) => id === row.kind)?.[1]} · ${categoryLabel(row.category)}`}
        action={<RequestState state={row.state} />}
      /><RecordSections evidence={<RequestFiles base={base} detail={uiDetail} />} history={<RequestHistory detail={uiDetail} approverNames={approverNames} />}><WidgetGrid pageKey="requests-detail">
      <FlowPanel flow={flow} actor={actor} kind="request" id={id} base={base}/>
      {purchaseProgress && <FeatureWidget appearance="standard" id="requests-detail-purchase-progress" title="Purchase-to-payment progress"><PurchaseRequestProgress base={base} progress={purchaseProgress}/></FeatureWidget>}
      <section data-critical-notice><RecordNextAction flow={flow}/></section><RequestActions
        base={base}
        detail={{...uiDetail,actions:detail.actions.filter(a=>flow.canAct||["edit","cancel","repair","comment","resource-request"].includes(a))}}
        userId={actor.userId}
        companyId={actor.companyId}
      />
      <Card as="section" appearance="standard" className="ui-panel">
        <div className={styles.status}>
          <div>
            <small>Responsible queue</small>
            <strong>{detail.responsibleQueue}</strong>
            {detail.assigneeName && <p>{detail.assigneeName}</p>}
          </div>
          <div>
            <small>Next action</small>
            <strong>{detail.nextAction}</strong>
          </div>
          <div>
            <small>Location</small>
            <strong>{row.location || "Not set"}</strong>
          </div>
        </div>
        {detail.blockedReason && (
          <InlineNotice tone="info" role="status">
            <p>{detail.blockedReason}</p>
            {detail.actions.includes("repair") ? (
              <Link href={approvalAdminHref(base, "request", id)}>
                Resolve routing issue
              </Link>
            ) : (
              <p className={styles.quiet}>
                A company owner can resolve this under Projects & workflows →
                Approvals.
              </p>
            )}
            <p>
              <Link href={canonicalUiHref(`${base}/people?member=${row.requester_user_id}`)}>
                Review requester’s People setup
              </Link>
            </p>
          </InlineNotice>
        )}
      </Card>
      {detail.actions.includes("edit") ? (
        <RequestEditor
          base={base}
          kind={row.kind}
          options={await presentation.requestPageOptions(actor)}
          request={row}
          returnTo={back.toString()}
        />
      ) : (
        <FeatureWidget appearance="standard" id="requests-detail-request-details" title="Request details"><Card as="section" appearance="standard" className="ui-panel">

          <p className={styles.article}>{row.description}</p>
          {detail.items.map((item, i) => (
            <p key={i}>
              {item.description} · {item.quantity} {item.unit ?? "each"}
              {item.estimatedCost
                ? ` · Estimated ${row.currency} ${item.estimatedCost}`
                : ""}
            </p>
          ))}
          {row.needed_date && <p>Needed by {row.needed_date}</p>}
          {row.resolution && (
            <p className={styles.article}>
              <strong>Resolution / handover</strong>
              <br />
              {row.resolution}
            </p>
          )}
        </Card></FeatureWidget>
      )}
      {latestMessage && (
        <FeatureWidget appearance="standard" id="requests-detail-latest-message" title="Latest message"><Card as="section" appearance="standard" className="ui-panel">

          <p className={styles.article}>{latestMessage.note}</p>
        </Card></FeatureWidget>
      )}
      <details><summary>Ask AI about this request</summary><RequestAi
        base={base}
        id={id}
        version={row.version}
        kind={row.kind}
        editable={detail.actions.includes("edit")}
      /></details>

      {row.kind === "purchase" &&
        ![
          "draft",
          "returned",
          "awaiting_approval",
          "blocked",
          "rejected",
          "cancelled",
        ].includes(row.state) && (
          <FeatureWidget appearance="standard" id="requests-detail-purchasing-handoff" title="Purchasing handoff"><Card as="section" appearance="standard" className="ui-panel">

            {actor.beta ? (
              <p>
                Purchasing execution is unavailable in this beta workspace. Your
                approved request remains saved.
              </p>
            ) : commercePermissions(actor).purchase &&
              (row.purchase_order_id ||
                detail.actions.includes("link-order")) ? (
              <Link
                href={
                  row.purchase_order_id
                    ? canonicalUiHref(`${base}/commerce/orders/${row.purchase_order_id}`)
                    : quotation ? canonicalUiHref(`${base}/procurement-rfqs/${quotation.id}`) : canonicalUiHref(`${base}/commerce?view=purchase&request=${row.id}`)
                }
              >
                {row.purchase_order_id
                  ? "Open linked purchase order"
                  : quotation ? "Continue awarded quotation handoff" : "Prepare purchase order in Purchasing"}
              </Link>
            ) : (
              <p>
                Your assigned team will coordinate the purchase order and
                fulfillment.
              </p>
            )}
            {!actor.beta && !row.purchase_order_id && commercePermissions(actor).purchase && detail.actions.includes("link-order") && <p><Link href={quotation?canonicalUiHref(`${base}/procurement-rfqs/${quotation.id}`):canonicalUiHref(`${base}/procurement-rfqs?request=${row.id}`)}>{quotation?"Continue supplier quotation review":"Compare supplier quotations before ordering"}</Link></p>}
            <p className={styles.quiet}>
              Existing purchasing, stock, and finance permissions apply.
            </p>
          </Card></FeatureWidget>
        )}
      {(detail.actions.includes("resource-request") ||
        row.parent_request_id ||
        detail.children.length > 0) && (
        <FeatureWidget appearance="standard" id="requests-detail-related-requests" title="Related requests"><Card as="section" appearance="standard" className="ui-panel">

          {row.parent_request_id && (
            <Link href={canonicalUiHref(`${base}/requests/${row.parent_request_id}`)}>
              Original service request
            </Link>
          )}
          {children.map((c) => (
            <p key={c.id}>
              <Link href={canonicalUiHref(`${base}/requests/${c.id}`)}>{c.title || c.kind}</Link>{" "}
              · <RequestState state={c.state} />
            </p>
          ))}
          {detail.actions.includes("resource-request") && (
            <div className={styles.actions}>
              <UiActionLink appearance="standard" variant="secondary"

                href={canonicalUiHref(`${base}/work?new=equipment_request&from=${row.id}`)}
              >
                Request equipment
              </UiActionLink>
              <UiActionLink appearance="standard" variant="secondary"

                href={canonicalUiHref(`${base}/work?new=purchase_request&from=${row.id}`)}
              >
                Request purchase
              </UiActionLink>
            </div>
          )}
        </Card></FeatureWidget>
      )}
    </WidgetGrid></RecordSections></FeaturePage>
  );
}
