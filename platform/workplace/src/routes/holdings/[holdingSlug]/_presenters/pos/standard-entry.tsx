import {headers} from 'next/headers';
import {nativePosBackofficeWorkspace} from '@erpx/pos-ui/public/native-pos-workspace';
import {hasPermission} from "@erpx/identity-access-ui/lib/permissions";
import { posMovementSaleForPresentation } from "@erpx/pos-server/public/movement-presentation-query";
import { requireWorkContext,publicScope } from "@erpx/identity-access-server/public/authorization";
import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { posWorkspace } from "@erpx/pos-server/public/pos";


import { StandardBackofficePosConsole as PosConsole } from "@erpx/pos-ui/components/standard-pos-backoffice-console";
import { frontWorkspaceHref } from "@erpx/work-projection-server/public/front-app";
import { redirect } from 'next/navigation';
export const dynamic='force-dynamic';
export default async function PosPage({params,searchParams}:{params:Promise<{holdingSlug:string}>;searchParams:Promise<{sale?:string;detailKind?:string;detailId?:string;tab?:string;movement?:string;q?:string;cursor?:string;queue?:string}>}){
 const {holdingSlug}=await params,search=await searchParams,actor=await requireWorkContext(holdingSlug);
 const frontHref=await frontWorkspaceHref(actor,'pos');
 const dailyRoute=!search.tab||['sale','kitchen'].includes(search.tab)||(['history','shifts'].includes(search.tab)&&search.queue!=='approval');
 if(frontHref&&dailyRoute){
  const query=new URLSearchParams({tab:search.tab==='history'?'history':search.tab??'sale'});
  for(const [key,value] of Object.entries({sale:search.sale,detailKind:search.detailKind,detailId:search.detailId,movement:search.movement,q:search.q,cursor:search.cursor}))if(value)query.set(key,value);
  redirect(`${frontHref}?${query}`);
 }
 const financial=!hasPermission(actor,"pos.read")&&!hasPermission(actor,"pos.configure")&&hasPermission(actor,"finance.read"),section=financial?(search.tab==='settings'?'settings':'reports'):search.tab??'sale';
 const nativeBackoffice=['settings','reports'].includes(section);
 const movement=!nativeBackoffice&&search.movement?await posMovementSaleForPresentation(actor, search.movement):null;
 const data=nativeBackoffice?await nativePosBackofficeWorkspace(actor,await headers(),new URLSearchParams({tab:section,...(financial?{finance:"1"}:{}),...(search.sale?{sale:search.sale}:{}),...(search.detailKind==='pos_sale'&&search.detailId?{sale:search.detailId}:{}),...(search.movement?{movement:search.movement}:{}),...(search.q?{q:search.q}:{}),...(search.cursor?{cursor:search.cursor}:{})})):await posWorkspace(actor,(search.detailKind === "pos_sale" ? search.detailId : search.sale)??(movement?String(movement.sale_id):undefined),search.q??'',section,search.cursor,false,financial);return <PosConsole key={`${actor.companyId}:${actor.branchId}:${actor.assignmentId}:${search.tab??'sale'}:${search.sale??''}`} initial={data} base={workspaceBase(publicScope(actor))} initialTab={section} financeMode={financial} initialRead={{sale:(search.detailKind === "pos_sale" ? search.detailId : search.sale)??(movement?String(movement.sale_id):undefined),q:search.q,tab:search.tab,cursor:search.cursor}} frontHref={frontHref??undefined}/>;
}
