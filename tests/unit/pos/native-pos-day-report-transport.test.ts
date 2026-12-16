import {afterEach,beforeEach,describe,expect,it,vi} from 'vitest';
vi.mock('server-only',()=>({}));
import {nativePosDayReport,validPosDayReport} from '../../../modules/pos/ui/src/adapters/server/native-pos-workspace';
import {startNativeTransport,type NativeTransport} from '../../support/native-transport/server';
const previous=process.env.ERPX_NATIVE_POS_CASH_CONFIG;let server:NativeTransport;
const actor={userId:'reporter',holdingId:'h004',holdingSlug:'ezze',companyId:'ezze-co',branchId:'ezze-main',departmentId:null,assignmentId:'assignment',authority:{revision:7,assignmentVersion:4},scope:{kind:'branch',branchSlug:'ezze-main'}};
const context={...actor,revision:7,assignmentVersion:4};
const incoming=new Headers({host:'ezze.example.test',origin:'https://ezze.example.test'});
function report():Record<string,unknown>{
 const totals:Record<string,unknown>={received:{cash:1995},returned:{}};
 for(const key of ['bills','grossMinor','discountMinor','salesMinor','taxMinor','refundMinor','refundTaxMinor','netTaxMinor','netMinor','costMinor','wasteMinor','cashVarianceMinor','roomChargeMinor'])totals[key]=0;
 return {companyId:'ezze-co',branchId:'ezze-main',businessDate:'2026-11-28',currency:'USD',digest:'a'.repeat(64),totals,blockers:[],sources:Object.fromEntries(['sales','shifts','payments','refunds','refundPayments','stockMoves','journals','kitchen','pendingCash'].map(key=>[key,[]])),pendingPayouts:[],stripeClearingMinor:0};
}
beforeEach(async()=>{server=await startNativeTransport();process.env.ERPX_NATIVE_POS_CASH_CONFIG=JSON.stringify({privateBaseUrl:server.baseUrl,timeoutMs:1000,holdings:[{origin:'https://ezze.example.test',holdingSlug:'ezze',holdingId:'h004'}]});});
afterEach(async()=>{await server.close();if(previous===undefined)delete process.env.ERPX_NATIVE_POS_CASH_CONFIG;else process.env.ERPX_NATIVE_POS_CASH_CONFIG=previous;});
const query=()=>new URLSearchParams({branch:'ezze-main',date:'2026-11-28'});
describe('native POS day report execution transport',()=>{
 it('uses the actual native report endpoint and preserves digest and typed sources',async()=>{const data=report();server.enqueueJson({data,context});await expect(nativePosDayReport(actor as never,incoming,query())).resolves.toEqual(data);expect(server.requests[0]!.url).toBe('/api/v1/holdings/ezze/pos/day-report?branch=ezze-main&date=2026-11-28');expect(server.requests[0]!.headers['x-erpx-workspace-branch']).toBe('ezze-main');});
 it('rejects missing sources, unsafe money and provider secrets',()=>{expect(validPosDayReport(report())).toBe(true);const partial=report();delete partial.sources;expect(validPosDayReport(partial)).toBe(false);const secret=report();secret.sources={payments:[{payload_json:'private'}]};expect(validPosDayReport(secret)).toBe(false);const unsafe=report();unsafe.stripeClearingMinor=Number.MAX_SAFE_INTEGER+1;expect(validPosDayReport(unsafe)).toBe(false);});
 it('rejects cross-branch or changed-context results',async()=>{server.enqueueJson({data:{...report(),branchId:'other'},context});await expect(nativePosDayReport(actor as never,incoming,query())).rejects.toMatchObject({code:'NATIVE_POS_DAY_REPORT_RESPONSE_INVALID'});server.enqueueJson({data:report(),context:{...context,assignmentVersion:5}});await expect(nativePosDayReport(actor as never,incoming,query())).rejects.toMatchObject({code:'NATIVE_POS_WORKSPACE_CONTEXT_CHANGED'});});
 it('never invokes a retained read after native denial or absent configuration',async()=>{server.enqueueJson({error:{code:'PERMISSION_REQUIRED'}},{status:403});await expect(nativePosDayReport(actor as never,incoming,query())).rejects.toMatchObject({code:'PERMISSION_REQUIRED',status:403});delete process.env.ERPX_NATIVE_POS_CASH_CONFIG;await expect(nativePosDayReport(actor as never,incoming,query())).rejects.toMatchObject({code:'NATIVE_POS_DAY_REPORT_UNAVAILABLE',status:503});expect(server.requests).toHaveLength(1);});
});
