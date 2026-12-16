import {describe,it,expect,vi,beforeEach,afterEach} from 'vitest';
vi.mock('server-only',()=>({}));
import {attachmentServiceInventoryFacts} from '../../../modules/inventory/server/src/adapters/attachments-service-facts';
import {OperationalAttachmentInventoryFacts} from '../../../modules/inventory/server/src/adapters/attachments-operational-facts';
describe('native Inventory attachment version steps (sync SqlStatement contract)',()=>{
  const envKey='ERPX_NATIVE_INVENTORY_CONFIG';
  const original=process.env[envKey];
  beforeEach(()=>{
    process.env[envKey]=JSON.stringify({privateBaseUrl:'http://127.0.0.1:44991',timeoutMs:1000,
      holdings:[{origin:'https://acme.example.com',holdingSlug:'acme',holdingId:'h001',companyId:'company'}]});
  });
  afterEach(()=>{
    if(original===undefined)delete process.env[envKey]; else process.env[envKey]=original;
    vi.unstubAllGlobals();
  });
  const fakeDb=()=>{
    const prepared:string[]=[];
    const db={
      prepare(sql:string){prepared.push(sql);return {bind(..._values:unknown[]){return this;},
        async run(){return {results:[],success:true,meta:{changes:1,duration:0}};},
        async all(){return {results:[],success:true,meta:{changes:1,duration:0}};},
        async first(){return null;}};},
      async batch(){return [{results:[],success:true,meta:{changes:1,duration:0}}];},
      async exec(){return {count:0,duration:0};},
    };
    return {db,prepared};
  };
  const stub=()=>{
    const bodies:{kind:string;values:unknown[]}[]=[];
    vi.stubGlobal('fetch',vi.fn(async (_url:URL,init:RequestInit)=>{
      const body=JSON.parse(String(init.body)) as {kind:string;values:unknown[]};
      bodies.push(body);
      return new Response(JSON.stringify({data:{statements:[{sql:'UPDATE x SET version=version+1',values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    }));
    return bodies;
  };

  it('plans the five reachable UPDATE shapes synchronously with retired bind order',async()=>{
    const cases:[string,string,unknown[]][]=[
      ['stock_count','inventory_write_attachment_version_counts',[42,'t1',7]],
      ['inventory_stock_count','inventory_write_attachment_version_counts',[42,'t1',7]],
      ['stock_transfer','inventory_write_attachment_version_transfers',[42,'t1',7]],
      ['inventory_transfer','inventory_write_attachment_version_transfers',[42,'t1',7]],
      ['inventory_transit','inventory_write_attachment_version_transit',[42,'t1',7]],
      ['inventory_lot','inventory_write_attachment_version_lots',['t1',7]],
      ['landed_cost','inventory_write_attachment_version_landed_costs',[42,'t1',7]],
    ];
    for(const [targetType,kind,values] of cases){
      const bodies=stub(),{db}=fakeDb();
      const facts=attachmentServiceInventoryFacts(db as never);
      const step=facts.versionStep(targetType,'t1',7,42);
      expect(step,targetType).not.toBeNull();
      // Synchronous descriptor: no fetch until executed on the caller's unit.
      expect(bodies,targetType).toEqual([]);
      await (step as never as {run():Promise<unknown>}).run();
      expect(bodies.map(x=>x.kind),targetType).toEqual([kind]);
      expect(bodies.map(x=>x.values),targetType).toEqual([values]);
      vi.unstubAllGlobals();
    }
  });

  it('returns null outside the allowed targets and rejects unmapped allowed targets',()=>{
    const {db}=fakeDb();
    const facts=attachmentServiceInventoryFacts(db as never);
    expect(facts.versionStep('unknown_target','t1',7,42)).toBeNull();
    expect(facts.versionGuard('command-key-1','unknown_target','t1',{companyId:'company'} as never,7,0)).toBeNull();
  });

  it('operational facts expose the empty-owner null fallthrough for guard and step',()=>{
    const {db}=fakeDb();
    const facts=OperationalAttachmentInventoryFacts(db as never);
    for(const target of ['inventory_transfer','stock_count','anything'])
      expect(facts.versionGuard('command-key-1',target,'t1','company',7,0)).toBeNull();
    for(const target of ['inventory_transfer','stock_count','anything'])
      expect(facts.versionStep(target,'t1',7,42)).toBeNull();
  });
});
