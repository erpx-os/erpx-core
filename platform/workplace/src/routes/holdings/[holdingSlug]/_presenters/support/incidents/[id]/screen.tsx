import { canonicalUiHref } from "@erpx/work-projection-ui/lib/destination-registry";
import { InlineNotice } from "@erpx/platform-ui/components/foundation";
import { RecordLink as Link } from "@erpx/records-ui/components/record-link";
import {currentSession,requireWorkContext,publicScope} from "@erpx/identity-access-server/public/authorization";
import {workspaceBase} from "@erpx/work-projection-ui/lib/workspace";
import {pageError} from "@erpx/work-projection-server/public/page-error";
import {createNativeSupportReader} from "@erpx/support-ui/lib/native-support-read";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import { SupportIncidentConsole } from "@erpx/records-ui/components/loaders/modules--support-incident-console";
import { PageContent, Card } from "@erpx/platform-ui/components/foundation";
export const dynamic='force-dynamic';
export default async function Page({params}:{params:Promise<{holdingSlug:string;id:string}>}) {
 const {holdingSlug,id}=await params,a=await requireWorkContext(holdingSlug),base=workspaceBase(publicScope(a)),config=process.env.ERPX_NATIVE_SUPPORT_READ_CONFIG;if(!config)throw new ApiError(503,'NATIVE_SUPPORT_READ_UNAVAILABLE','The native Support reader is unavailable.');const data=await createNativeSupportReader(config).incident((await currentSession()).requestHeaders,holdingSlug,id).catch(e=>pageError(e,holdingSlug)),r=data.row;
 return <PageContent as="div" className="ui-page-content"><Link href={canonicalUiHref(`${base}/support/incidents`)}>Shared incidents</Link><h1>{String(r.title)}</h1><Card as="section" appearance="standard" className="ui-panel"><p>{String(r.severity)} · {String(r.status)} · Next update {String(r.due_date)}</p><p>{String(r.impact)}</p>{r.root_cause&&<p>Root cause: {String(r.root_cause)}</p>}{r.mitigation&&<p>Mitigation: {String(r.mitigation)}</p>}{!['closed','cancelled'].includes(String(r.status))&&!Number(r.owner_eligible)&&<InlineNotice tone="danger" role="alert">Incident owner is no longer eligible. A Support manager must reassign the incident.</InlineNotice>}{r.status==='mitigated'&&!Number(r.reviewer_count)&&<InlineNotice tone="danger" role="alert">No independent eligible reviewer. Administrator coverage is required.</InlineNotice>}</Card><Card as="section" appearance="standard" className="ui-panel"><h2>Affected customer cases</h2><p>Confirming this incident does not close these cases or stop their clocks.</p>{data.links.map(t=><Link className="ui-record-item" key={String(t.id)} href={canonicalUiHref(`${base}/support/${t.id}`)}>{String(t.title)} · {String(t.status)}</Link>)}</Card><SupportIncidentConsole key={String(r.version)} base={base} detail={data}/><Card as="section" appearance="standard" className="ui-panel"><h2>Incident history</h2>{data.history.map(e=><p key={String(e.id)}>Version {String(e.version)} · {String(e.action)} · {String(e.reason)}</p>)}</Card></PageContent>;
}
