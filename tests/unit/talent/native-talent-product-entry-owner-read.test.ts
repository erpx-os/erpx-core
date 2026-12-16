import {describe,it,expect,vi,beforeEach,afterEach} from 'vitest';
vi.mock('server-only',()=>({}));
const { nativeRequest } = vi.hoisted(() => ({ nativeRequest: vi.fn() }));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest }));
vi.mock('@erpx/commercial-server/public/purchase-boundary-client', () => ({
  readPurchasedAccesses: vi.fn(async()=>({ 'recruit.offers': { newWork: true, settleExisting: true, history: true, revision: 'r1' } })),
  checkPurchasedCapability: vi.fn(async()=>undefined),
}));
const { holdingResources } = vi.hoisted(() => ({ holdingResources: vi.fn() }));
vi.mock('../../../platform/runtime/server/src/public/runtime', () => ({ holdingResources }));
// Downstream gates inside purchases.ts stay inert: this file pins only the
// product-entry owner-read adoption, not guard/effects construction.
vi.mock('@erpx/workflow-server/public/native-workflow-evidence', () => ({ executeWithNativeEffects: vi.fn(async()=>undefined) }));
vi.mock('@erpx/workflow-server/public/command-guards', () => ({ workContextGuards: () => [] }));
vi.mock('@erpx/identity-access-server/public/iam-store', () => ({ iamMutationGuards: () => [] }));
vi.mock('@erpx/collaboration-server/public/native/native-command-assertions', () => ({ nativeClearCommandAssertions: vi.fn(async()=>({})) }));

import {talentHireProductSourceEntry,talentCandidatePrivacyProductSourceEntry,beginTalentProductSourceRead} from '../../../modules/talent/server/src/adapters/product-entry';

const ENV='ERPX_NATIVE_TALENT_READ_CONFIG';
const config=()=>JSON.stringify({
  privateBaseUrl:'http://127.0.0.1:44995',
  timeoutMs:1000,
  holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001'}],
});
const ok=(value:unknown,status=200)=>new Response(JSON.stringify(value),{status,headers:{'content-type':'application/json'}});
const scope={companyId:'company',branchId:null,departmentId:null,userId:'user',assignmentId:'assignment',assignmentVersion:3,role:'people_manager'};
const adoptedScope={...scope,holdingSlug:'acme',holdingId:'h001'};
const noDb={prepare:()=>{throw new Error('adopted reads must not prepare on the caller unit');}} as never;

let previous:string|undefined;
beforeEach(()=>{ previous=process.env[ENV]; nativeRequest.mockReset(); holdingResources.mockReset(); });
afterEach(()=>{ if(previous===undefined)delete process.env[ENV]; else process.env[ENV]=previous; });

describe('talent product-entry owner-read adoption (r10w129)',()=>{
  it('reads the hire entry witness from the mounted owner-read route with exact binds',async()=>{
    process.env[ENV]=config();
    nativeRequest.mockImplementation(async(url:unknown,init:{body?:string})=>{
      expect(String(url)).toContain('/api/v1/holdings/acme/talent/owner-read');
      expect(JSON.parse(String(init.body))).toEqual({kind:'talent_rd_product_hire_entry',values:['company','handoff-1','assignment','user','people_manager','assignment',3]});
      return ok({data:{rows:[{id:'handoff-1'}]}});
    });
    await expect(talentHireProductSourceEntry(noDb,adoptedScope,'handoff-1')).resolves.toEqual({capability:'recruit.offers',purchasePurpose:'history'});
    expect(nativeRequest).toHaveBeenCalledTimes(1);
  });

  it('returns null when the owner-read hire witness has no row',async()=>{
    process.env[ENV]=config();
    nativeRequest.mockImplementation(async()=>ok({data:{rows:[]}}));
    await expect(talentHireProductSourceEntry(noDb,adoptedScope,'missing')).resolves.toBeNull();
  });

  it('reads the candidate privacy witness from the owner-read route with the exact 16 binds',async()=>{
    process.env[ENV]=config();
    nativeRequest.mockImplementation(async(url:unknown,init:{body?:string})=>{
      expect(String(url)).toContain('/api/v1/holdings/acme/talent/owner-read');
      expect(JSON.parse(String(init.body))).toEqual({kind:'talent_rd_product_candidate_privacy',values:['company','cand-1',...Array.from({length:4}).flatMap(()=>['assignment','user','people_manager']),'assignment',3]});
      return ok({data:{rows:[{id:'cand-1'}]}});
    });
    await expect(talentCandidatePrivacyProductSourceEntry(noDb,adoptedScope,'cand-1')).resolves.toEqual({capability:'recruit.candidates',purchasePurpose:'history'});
    expect(nativeRequest).toHaveBeenCalledTimes(1);
  });

  it('keeps the branch/department/version guards before any owner call',async()=>{
    delete process.env[ENV];
    await expect(talentHireProductSourceEntry(noDb,{...adoptedScope,branchId:'branch'},'handoff-1')).resolves.toBeNull();
    await expect(talentHireProductSourceEntry(noDb,{...adoptedScope,assignmentVersion:0},'handoff-1')).resolves.toBeNull();
    await expect(talentCandidatePrivacyProductSourceEntry(noDb,{...adoptedScope,departmentId:'dept'},'cand-1')).resolves.toBeNull();
    await expect(talentCandidatePrivacyProductSourceEntry(noDb,{...adoptedScope,assignmentVersion:1.5},'cand-1')).resolves.toBeNull();
    expect(nativeRequest).not.toHaveBeenCalled();
  });

  it('fails closed 503 for adopted reads without config, on a mismatched holding, and on non-200 replies',async()=>{
    delete process.env[ENV];
    await expect(talentHireProductSourceEntry(noDb,adoptedScope,'handoff-1')).rejects.toMatchObject({status:503,code:'NATIVE_TALENT_READ_UNAVAILABLE'});
    expect(nativeRequest).not.toHaveBeenCalled();
    process.env[ENV]=config();
    await expect(talentHireProductSourceEntry(noDb,{...adoptedScope,holdingId:'other-holding'},'handoff-1')).rejects.toMatchObject({status:503,code:'NATIVE_TALENT_READ_UNAVAILABLE'});
    expect(nativeRequest).not.toHaveBeenCalled();
    nativeRequest.mockImplementation(async()=>ok({error:{code:'TALENT_OWNER_READ_INVALID',message:'no'}},422));
    await expect(talentCandidatePrivacyProductSourceEntry(noDb,adoptedScope,'cand-1')).rejects.toMatchObject({status:503,code:'NATIVE_TALENT_READ_UNAVAILABLE'});
  });

  it('keeps the caller-unit planned read for holding-unknown legacy scopes',async()=>{
    process.env[ENV]=config();
    const plannedSql='SELECT h.id FROM talent_hire_handoffs h WHERE h.id=?';
    nativeRequest.mockImplementation(async(url:unknown,init:{body?:string})=>{
      expect(String(url)).toContain('/api/v1/holdings/acme/talent/command-plan');
      expect(JSON.parse(String(init.body))).toEqual({kind:'talent_rd_product_hire_entry',values:['company','handoff-1','assignment','user','people_manager','assignment',3]});
      return ok({data:{statements:[{sql:plannedSql,values:['company','handoff-1','assignment','user','people_manager','assignment',3]}]}});
    });
    const seen:string[]=[];
    const db={prepare(sql:string){seen.push(sql);return{bind(...values:unknown[]){expect(values).toEqual(['company','handoff-1','assignment','user','people_manager','assignment',3]);return{first:async()=>({id:'handoff-1'})};}};}} as never;
    await expect(talentHireProductSourceEntry(db,scope,'handoff-1')).resolves.toEqual({capability:'recruit.offers',purchasePurpose:'history'});
    expect(seen).toEqual([plannedSql]);
  });

  it('resolves assignment version, authority and hire entry through the owner-read route in beginTalentProductSourceRead',async()=>{
    process.env[ENV]=config();
    const db={prepare:()=>{throw new Error('adopted reads must not prepare on the caller unit');}} as never;
    holdingResources.mockResolvedValue({write:db});
    const actor={holdingSlug:'acme',holdingId:'h001',companyId:'company',branchId:null,departmentId:null,userId:'user',assignmentId:'assignment',role:'people_manager'} as never;
    const kinds:string[]=[];
    nativeRequest.mockImplementation(async(url:unknown,init:{body?:string})=>{
      expect(String(url)).toContain('/api/v1/holdings/acme/talent/owner-read');
      const body=JSON.parse(String(init.body)) as {kind:string;values:unknown[]};
      kinds.push(body.kind);
      if(body.kind==='talent_rd_assignment_version'){expect(body.values).toEqual(['assignment','user','company','people_manager']);return ok({data:{rows:[{version:3}]}});}
      if(body.kind==='talent_rd_scope_people_manage'){expect(body.values).toEqual(['assignment','user','people_manager','company',null,null]);return ok({data:{rows:[{allowed:true}]}});}
      if(body.kind==='talent_rd_product_hire_entry'){expect(body.values).toEqual(['company','handoff-1','assignment','user','people_manager','assignment',3]);return ok({data:{rows:[{id:'handoff-1'}]}});}
      throw new Error(`unexpected kind ${body.kind}`);
    });
    const verify=await beginTalentProductSourceRead(actor,{kind:'hire',id:'handoff-1'});
    expect(typeof verify).toBe('function');
    expect(kinds).toEqual(['talent_rd_assignment_version','talent_rd_scope_people_manage','talent_rd_product_hire_entry']);
  });
});
