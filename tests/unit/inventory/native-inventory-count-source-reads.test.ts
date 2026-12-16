import {describe,it,expect,vi,beforeEach,afterEach} from 'vitest';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
vi.mock('server-only',()=>({}));
import {initialPhysicalStockCountMarked,initialPhysicalStockCountSource} from '../../../modules/inventory/server/src/adapters/initial-physical-stock-count-source';
import {posInitialPhysicalStockCountMarked,posInitialPhysicalStockCountSource} from '../../../modules/inventory/server/src/adapters/pos-initial-physical-stock-count-source';
import {manufacturingInitialPhysicalStockCountMarked,manufacturingInitialPhysicalStockCountSource} from '../../../modules/inventory/server/src/adapters/manufacturing-initial-physical-stock-count-source';
import {serviceInitialPhysicalStockCountMarked,serviceInitialPhysicalStockCountSource} from '../../../modules/inventory/server/src/adapters/service-initial-physical-stock-count-source';
const root=resolve(new URL('.',import.meta.url).pathname,'../../..');

describe('native Inventory initial-count marked and source reads',()=>{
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
  const fakeDb=(rows:unknown[])=>{
    const bound:unknown[][]=[];
    const db={
      prepare(_sql:string){return {bind(...values:unknown[]){bound.push(values);return this;}};},
      async batch(){return [{results:rows,success:true,meta:{changes:0,duration:0}}];},
      async exec(){return {count:0,duration:0};},
    };
    return {db,bound};
  };
  const stub=()=>{
    const bodies:{kind:string;values:unknown[]}[]=[];
    vi.stubGlobal('fetch',vi.fn(async (_url:URL,init:RequestInit)=>{
      const body=JSON.parse(String(init.body)) as {kind:string;values:unknown[]};
      bodies.push(body);
      return new Response(JSON.stringify({data:{statements:[{sql:'SELECT 1',values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    }));
    return bodies;
  };
  const cases=[
    ['_initialPhysicalStockCount',initialPhysicalStockCountMarked,initialPhysicalStockCountSource,'inventory_rd_initial_count_source_proof'],
    ['_posInitialPhysicalStockCount',posInitialPhysicalStockCountMarked,posInitialPhysicalStockCountSource,'inventory_rd_pos_count_source_proof'],
    ['_manufacturingInitialPhysicalStockCount',manufacturingInitialPhysicalStockCountMarked,manufacturingInitialPhysicalStockCountSource,'inventory_rd_manufacturing_count_source_proof'],
    ['_serviceInitialPhysicalStockCount',serviceInitialPhysicalStockCountMarked,serviceInitialPhysicalStockCountSource,'inventory_rd_service_count_source_proof'],
  ] as const;

  for(const [marker,marked,source,sourceKind] of cases){
    it(`plans ${marker} marker and source proof on the caller unit`,async()=>{
      const markedBodies=stub(),markedDb=fakeDb([{id:'count-1'}]).db;
      expect(await marked(markedDb as never,'count-1')).toBe(true);
      const markedBody=markedBodies.at(-1)!;
      expect(markedBody.kind).toBe('inventory_rd_count_marked_exists');
      expect(markedBody.values).toEqual([marker,'count-1']);
      const sourceBodies=stub(),sourceDb=fakeDb([{proof:'{"kind":"initial"}'}]).db;
      expect(await source(sourceDb as never,{companyId:'company',branchId:'b1'},'count-1')).toBe('{"kind":"initial"}');
      expect(sourceBodies.at(-1)!.kind).toBe(sourceKind);
      expect(sourceBodies.at(-1)!.values).toEqual(['count-1','company','b1','b1']);
    });
  }

  it('returns null when the owner source row is absent',async()=>{
    vi.stubGlobal('fetch',vi.fn(async (_url:URL,init:RequestInit)=>{
      const body=JSON.parse(String(init.body)) as {values:unknown[]};
      return new Response(JSON.stringify({data:{statements:[{sql:'SELECT 1',values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    }));
    const {db}=fakeDb([]);
    expect(await initialPhysicalStockCountSource(db as never,{companyId:'company',branchId:null},'missing')).toBeNull();
    expect(await initialPhysicalStockCountMarked(db as never,'missing')).toBe(false);
  });

  it('fails closed when the native read service is unavailable',async()=>{
    vi.stubGlobal('fetch',vi.fn(async ()=>new Response('down',{status:503})));
    const {db}=fakeDb([]);
    await expect(initialPhysicalStockCountSource(db as never,{companyId:'company',branchId:null},'count-1')).rejects.toMatchObject({status:503});
  });

  it('deleted the replaced TypeScript SQL from all four source adapters',()=>{
    for(const [file,markedKind] of [['initial-physical-stock-count-source','inventory_rd_count_marked_exists'],['pos-initial-physical-stock-count-source','inventory_rd_count_marked_exists'],['manufacturing-initial-physical-stock-count-source','inventory_rd_count_marked_exists'],['service-initial-physical-stock-count-source','inventory_rd_count_marked_exists']] as const){
      const source=readFileSync(`${root}/modules/inventory/server/src/adapters/${file}.ts`,'utf8');
      expect(source,`${file}`).not.toContain('countMarkedExistsSql');
      expect(source,`${file}`).not.toContain('countSourceProofSql');
      expect(source,`${file}`).toContain(markedKind);
    }
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    for(const kind of ['inventory_rd_count_marked_exists','inventory_rd_initial_count_source_proof','inventory_rd_pos_count_source_proof','inventory_rd_manufacturing_count_source_proof','inventory_rd_service_count_source_proof']) expect(rust).toContain(kind);
  });
});
