import {describe,it,expect,vi,beforeEach,afterEach} from 'vitest';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
vi.mock('server-only',()=>({}));
import {executiveMainEvidenceSources} from '../../../modules/inventory/server/src/adapters/executive-main-evidence-sources';
import {commerceInventoryJoinedFacts} from '../../../modules/inventory/server/src/adapters/commerce-joined-facts';

const root=resolve(new URL('.',import.meta.url).pathname,'../../..');
const actor={companyId:'company',branchId:'branch',departmentId:null} as never;

describe('native Inventory executive and commerce return-allocation reads',()=>{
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
  const rows=[{id:'row-1'}];
  const fakeDb=()=>{
    const bound:unknown[][]=[];
    const db={
      prepare(_sql:string){return {bind(...values:unknown[]){bound.push(values);return this;},async all(){return {results:rows,success:true,meta:{changes:0,duration:0}};},async first(){return rows[0]??null;},async run(){return {results:[],success:true,meta:{changes:1,duration:0}};}};},
      async batch(statements:readonly {values?:unknown[]}[]){return statements.map(()=>({results:rows,success:true,meta:{changes:1,duration:0}}));},
      async exec(){return {count:0,duration:0};},
    };
    return {db,bound};
  };
  const stub=(sql:string)=>{
    const bodies:{kind:string;values:unknown[];operation?:string}[]=[];
    vi.stubGlobal('fetch',vi.fn(async (_url:URL,init:RequestInit)=>{
      const body=JSON.parse(String(init.body)) as {kind:string;values:unknown[];operation?:string};
      bodies.push(body);
      return new Response(JSON.stringify({data:{statements:[{sql,values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    }));
    return bodies;
  };

  it('plans all four executive point reads with caller-unit binds',async()=>{
    const bodies=stub('SELECT 1'),{db}=fakeDb(),facts=executiveMainEvidenceSources(db as never);
    await facts.factsReadAvailableStockEvidence(actor,{warehouseId:'w1',productId:'p1'});
    await facts.factsReadInventoryShortageEvidence(actor,{warehouseId:'w1',productId:'p1'});
    await facts.factsReadStockedLocationEvidence(actor,{warehouseId:'w1',productId:'p1'});
    await facts.factsReadInventoryMovementEvidence(actor,{from:'2026-01-01',to:'2026-12-31',currency:'THB'},{movementId:'m1'});
    expect(bodies.map(x=>x.kind)).toEqual([
      'inventory_rd_executive_available_stock_point','inventory_rd_executive_inventory_shortage_point',
      'inventory_rd_executive_stocked_location_point','inventory_rd_executive_inventory_movement_point',
    ]);
    expect(bodies.map(x=>x.values)).toEqual([
      ['company','branch','branch','w1','p1'],['company','branch','branch','w1','p1'],
      ['company','w1','p1'],['company','branch','branch','2026-01-01','2026-12-31','m1'],
    ]);
  });

  it('plans the three commerce return-allocation reads and the order-line guard',async()=>{
    const bodies=stub('SELECT 1'),{db}=fakeDb(),facts=commerceInventoryJoinedFacts(db as never);
    await facts.readCommerceReturnLotAllocations1({id:'order-1'});
    await facts.readCommerceReturnLotAllocations2({id:'order-1'});
    await facts.readCommerceReturnLotAllocations4({id:'line-1'});
    await facts.guardRule2({key:'command-key-1',guardId:'order-line-1',values:['line-1',2]}).withContext({db:db as never}).run();
    expect(bodies.map(x=>x.kind)).toEqual([
      'inventory_rd_commerce_return_allocations_returned','inventory_rd_commerce_return_allocations_order',
      'inventory_rd_commerce_return_allocations_line','inventory_guard_commerce_order_line_available',
    ]);
    expect(bodies.map(x=>x.values)).toEqual([['order-1'],['order-1'],['line-1'],['line-1',2]]);
    expect(bodies[3]?.operation).toBe('order-line-1');
  });

  it('fails closed when the native read service is unavailable',async()=>{
    vi.stubGlobal('fetch',vi.fn(async ()=>new Response('down',{status:503})));
    const {db}=fakeDb();
    await expect(commerceInventoryJoinedFacts(db as never).readCommerceReturnLotAllocations1({id:'order-1'})).rejects.toMatchObject({status:503});
    await expect(executiveMainEvidenceSources(db as never).factsReadAvailableStockEvidence(actor,{warehouseId:'w1',productId:'p1'})).rejects.toMatchObject({status:503});
  });

  it('plans the four executive searches with null query/cursor sentinels',async()=>{
    const bodies=stub('SELECT 1'),{db}=fakeDb(),facts=executiveMainEvidenceSources(db as never);
    await facts.factsSearchAvailableStockEvidence({filters:{from:'',to:'',currency:''},query:'',limit:10,metric:'available-stock'},actor,null);
    await facts.factsSearchInventoryShortageEvidence({filters:{from:'',to:'',currency:''},query:'',limit:10,metric:'inventory-shortages'},actor,null);
    await facts.factsSearchStockedLocationEvidence({filters:{from:'',to:'',currency:''},query:'',limit:10,metric:'inventory'},actor,null);
    await facts.factsSearchInventoryMovementEvidence({filters:{from:'2026-01-01',to:'2026-12-31',currency:'THB'},query:'',limit:10,metric:'inventory-movements'},actor,null);
    expect(bodies.map(x=>x.kind)).toEqual([
      'inventory_rd_executive_available_stock_search','inventory_rd_executive_inventory_shortage_search',
      'inventory_rd_executive_stocked_location_search','inventory_rd_executive_inventory_movement_search',
    ]);
    expect(bodies.map(x=>x.values)).toEqual([
      ['company','branch','branch',null,null,null,null,null,null,null,11],
      ['company','branch','branch',null,null,null,null,null,null,null,11],
      ['company',null,null,null,null,null,null,null,11],
      ['company','branch','branch','2026-01-01','2026-12-31',null,null,null,null,null,null,null,null,null,11],
    ]);
    await facts.factsSearchAvailableStockEvidence({filters:{from:'',to:'',currency:''},query:'abc',limit:5,metric:'available-stock'},actor,{warehouseId:'w1',productId:'p1'});
    expect(bodies.at(-1)?.values).toEqual(['company','branch','branch','abc','abc','abc','abc','cursor','w1','p1',6]);
  });

  it('deleted the retired SQL and referenced the owner plans',()=>{
    const em=readFileSync(`${root}/modules/inventory/server/src/adapters/executive-main-evidence-sources.ts`,'utf8');
    expect(em).not.toContain('executivePositionPointSql');
    expect(em).not.toContain('.bind(actor.companyId, actor.branchId, actor.branchId, ids.warehouseId, ids.productId).first');
    for(const kind of [
      'inventory_rd_executive_available_stock_point','inventory_rd_executive_inventory_shortage_point',
      'inventory_rd_executive_stocked_location_point','inventory_rd_executive_inventory_movement_point',
      'inventory_rd_executive_available_stock_search','inventory_rd_executive_inventory_shortage_search',
      'inventory_rd_executive_stocked_location_search','inventory_rd_executive_inventory_movement_search',
    ]) expect(em).toContain(kind);
    expect(em).toContain('nativeInventoryReadAll<');
    const joined=readFileSync(`${root}/modules/inventory/server/src/adapters/commerce-joined-facts.ts`,'utf8');
    expect(joined).not.toContain('database.prepare');
    expect(joined).not.toContain('assertion');
    expect(joined).not.toContain('reservedStockAggSql');
    for(const kind of [
      'inventory_rd_commerce_return_allocations_returned','inventory_rd_commerce_return_allocations_order',
      'inventory_rd_commerce_return_allocations_line','inventory_guard_commerce_order_line_available',
    ]) expect(joined).toContain(kind);
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    for(const kind of [
      'inventory_rd_executive_available_stock_point','inventory_rd_executive_inventory_shortage_point',
      'inventory_rd_executive_stocked_location_point','inventory_rd_executive_inventory_movement_point',
      'inventory_rd_commerce_return_allocations_returned','inventory_rd_commerce_return_allocations_order',
      'inventory_rd_commerce_return_allocations_line','inventory_guard_commerce_order_line_available',
    ]) expect(rust).toContain(kind);
  });
});
