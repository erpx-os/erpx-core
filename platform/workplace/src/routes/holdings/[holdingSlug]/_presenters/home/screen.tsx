import { Suspense } from "react";
import {notFound} from "next/navigation";
import {holdingOrigin, holdingUiUrl, originProfile} from "@erpx/platform-runtime-ui/lib/holding-hosts";
import { SocialPage } from "@erpx/collaboration-ui/components/social-page";
import { oasisDemoStagingEnabled } from "@erpx/platform-contracts/holding-hosts";
import { currentSession, publicScope, requireWorkContext } from "@erpx/identity-access-server/public/authorization";
import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { OasisFeed } from "./oasis-feed";
import { EzzeDocumentsPage, EzzeExecutivePage, EzzeFeedHeader, EzzeFeedRail, nativeEzzeMetrics } from "./ezze-demo";
import { contextLine, firstParam, inboxHref, modeLine } from "./inbox-entry-model";
import { InboxEntry } from "./inbox-entry";
export default async function Home({params,searchParams}:{ params: Promise<{ holdingSlug: string;  }>; searchParams: Promise<Record<string,string|string[]|undefined>> }) {
  const {holdingSlug}=await params;
  const actor = await requireWorkContext(holdingSlug);
  const incoming=(await currentSession()).requestHeaders;
  const pluginId=incoming.get("x-erpx-plugin-id");
  if(pluginId){
    const scope=publicScope(actor);
    const company=incoming.get("x-erpx-route-company");
    const origin=holdingOrigin(holdingSlug);
    if(!origin||!company)notFound();
    const workspace=workspaceBase(scope);
    const result=await fetch(`${origin}/__erpx/apps/api/v1${workspace}/plugins?catalogue=0`,{
      headers:{cookie:incoming.get("cookie")??"",origin,"x-erpx-requested-company":company},
      cache:"no-store",signal:AbortSignal.timeout(5000),
    });
    if([401,403,404,409].includes(result.status))notFound();
    if(!result.ok)throw new Error("PLUGIN_CATALOGUE_UNAVAILABLE");
    const {data}=await result.json() as {data?:{installed:{id:string;manifest:{name:string}}[];siteMeasurement?:{subject:string;dueDate:string;leadId:string}}};
    const installed=data?.installed.find(item=>item.id===pluginId);
    if(!installed)notFound();
    const measurement=data?.siteMeasurement;
    const crm=measurement&&holdingUiUrl(`${workspace}/customers-sales/sales/pipeline/${encodeURIComponent(measurement.leadId)}/overview#crm-activities`,company);
    return <main><h1>{installed.manifest.name}</h1>{measurement
      ? <><p>{measurement.subject} · <time dateTime={measurement.dueDate}>{measurement.dueDate}</time></p>{crm&&<a href={crm}>Open in CRM</a>}</>
      : <p>No upcoming site measurements</p>}</main>;
  }
  if (oasisDemoStagingEnabled(process.env)) {
    return <OasisFeed api={`/api/v1${workspaceBase(publicScope(actor))}`} />;
  }
  const query = await searchParams;
  // Native Executive owns the demo gate: denied/failed read = no Ezze chrome; the single read is shared with Executive/rail.
  const metrics = await nativeEzzeMetrics(actor).catch(() => null);
  if (metrics && query.view === "executive") return <EzzeExecutivePage metrics={metrics} />;
  if (metrics && query.view === "documents") return <EzzeDocumentsPage actor={actor} />;
  const task=firstParam(query.task);
  const tiles=firstParam(query.tiles)==="1";
  return <><InboxEntry context={contextLine(actor.holdingName, actor.scope, actor.role)} mode={modeLine(originProfile())} href={inboxHref(holdingOrigin(holdingSlug), task, tiles)} /><SocialPage actor={actor} heading={metrics ? <EzzeFeedHeader /> : undefined}
    rail={metrics ? <Suspense><EzzeFeedRail metrics={metrics} /></Suspense> : undefined} tag={typeof query.tag === "string" ? query.tag.normalize("NFC").toLowerCase() : undefined}/></>;
}
