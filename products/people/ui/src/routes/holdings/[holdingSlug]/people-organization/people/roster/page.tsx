import {RosterOwnerWorkspace} from '@erpx/people-payroll-ui/components/roster-owner-workspace';
import {requireWorkContext,publicScope} from '@erpx/identity-access-server/public/authorization';
import {holdingWrite} from '@erpx/product-people-ui/lib/holding-write';
import {workspaceBase} from '@erpx/work-projection-ui/lib/workspace';
import {rosterData} from '@erpx/people-payroll-server/public/people-roster';
export default async function Page({params,searchParams}:{params:Promise<{holdingSlug:string}>;searchParams:Promise<Record<string,string|undefined>>}){const query=await searchParams,actor=await requireWorkContext((await params).holdingSlug),write=await holdingWrite(actor.holdingId);const data=await rosterData(write,actor,query);return <RosterOwnerWorkspace appearance="standard" initial={data} base={workspaceBase(publicScope(actor))} initialView={query.view} requestId={query.request}/>;}
