import {describe,it,expect,vi,beforeEach,afterEach} from 'vitest';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
vi.mock('server-only',()=>({}));
import {readScopedCount} from '../../../modules/inventory/server/src/adapters/inventory-counts';
import {nativeInventoryReadAll,nativeInventoryReadFirst} from '../../../modules/inventory/server/src/adapters/native-inventory-read';

const root=resolve(new URL('.',import.meta.url).pathname,'../../..');
const actor={companyId:'company',branchId:'b1'} as never;

describe('native Inventory count repository reads',()=>{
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

  it('reads the scoped count through the owner kind and caller-unit binds',async()=>{
    const bodies:{kind:string;values:unknown[]}[]=[];
    vi.stubGlobal('fetch',vi.fn(async (_url:URL,init:RequestInit)=>{
      const body=JSON.parse(String(init.body)) as {kind:string;values:unknown[]};
      bodies.push(body);
      return new Response(JSON.stringify({data:{statements:[{sql:'SELECT 1',values:body.values}]}}),{status:200,headers:{'content-type':'application/json'}});
    }));
    const row={id:'count-1',status:'draft'},{db,bound}=fakeDb([row]);
    expect(await readScopedCount(db as never,actor,'count-1')).toEqual(row);
    expect(bodies.map(x=>x.kind)).toEqual(['inventory_rd_count_scoped']);
    expect(bodies.map(x=>x.values)).toEqual([['count-1','company','b1','b1']]);
    expect(bound).toEqual([['count-1','company','b1','b1']]);
  });

  it('fails closed when the native read service is unavailable',async()=>{
    vi.stubGlobal('fetch',vi.fn(async ()=>new Response('down',{status:503})));
    const {db}=fakeDb([]);
    await expect(readScopedCount(db as never,actor,'count-1')).rejects.toMatchObject({status:503});
  });

  it('plans every closed count-history list and probe variant with the three original binds',async()=>{
    const lists=['inventory_rd_count_history_list_contextless','inventory_rd_count_history_list_enforced_current','inventory_rd_count_history_list_plain_current','inventory_rd_count_history_list_enforced_stale','inventory_rd_count_history_list_plain_stale'];
    for(const kind of lists){
      const bodies=stub(),{db,bound}=fakeDb([{id:'count-1'}]);
      expect((await nativeInventoryReadAll(kind,['company','b1','b2'],db as never)).results).toEqual([{id:'count-1'}]);
      expect(bodies.map(x=>x.kind)).toEqual([kind]);
      expect(bodies.map(x=>x.values)).toEqual([['company','b1','b2']]);
      expect(bound).toEqual([['company','b1','b2']]);
    }
    const probes=['inventory_rd_count_history_probe_enforced_current','inventory_rd_count_history_probe_plain_current','inventory_rd_count_history_probe_enforced_stale','inventory_rd_count_history_probe_plain_stale'];
    for(const kind of probes){
      const bodies=stub(),{db,bound}=fakeDb([{exists:true}]);
      expect(await nativeInventoryReadFirst(kind,['company','b1','b2'],db as never)).toEqual({exists:true});
      expect(bodies.map(x=>x.kind)).toEqual([kind]);
      expect(bodies.map(x=>x.values)).toEqual([['company','b1','b2']]);
      expect(bound).toEqual([['company','b1','b2']]);
    }
  });

  it('plans the closed count-record destination array with one JSON bind',async()=>{
    const bodies=stub(),{db,bound}=fakeDb([{id:'count-1',kind:'pos'}]);
    expect((await nativeInventoryReadAll('inventory_rd_count_initial_destinations',['company','["count-1"]','b1','b2'],db as never)).results).toEqual([{id:'count-1',kind:'pos'}]);
    expect(bodies.map(x=>x.kind)).toEqual(['inventory_rd_count_initial_destinations']);
    expect(bodies.map(x=>x.values)).toEqual([['company','["count-1"]','b1','b2']]);
    expect(bound).toEqual([['company','["count-1"]','b1','b2']]);
  });

  it('deleted the replaced count-line and decision SQL and kept the dynamic list read',()=>{
    const source=readFileSync(`${root}/modules/inventory/server/src/adapters/inventory-counts.ts`,'utf8');
    expect(source).not.toContain('decisionActorRowsSql');
    expect(source).not.toContain('countLineStockHeadSql');
    expect(source).toContain('inventory_rd_count_scoped');
    expect(source).toContain('inventory_rd_count_lines');
    expect(source).toContain('inventory_rd_count_decisions');
    // Generic GET list/page/probe moved to the native mount (native-count-read
    // transport + Rust registry); the in-unit adapter must not re-inline them.
    expect(source).not.toContain('inventory_rd_count_history_list_');
    expect(source).not.toContain('inventory_rd_count_history_probe_');
    expect(source).not.toContain('inventory_rd_count_history_page_enforced_current');
    expect(source).not.toContain('countSelectHeadSql');
    expect(source).not.toContain('FROM inventory_counts c WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND ${where}');
    const destinations=readFileSync(`${root}/modules/inventory/server/src/adapters/count-record-purchases.ts`,'utf8');
    expect(destinations).toContain("'inventory_rd_count_initial_destinations'");
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    for(const kind of ['inventory_rd_count_scoped','inventory_rd_count_lines','inventory_rd_count_decisions','inventory_rd_count_history_list_enforced_current','inventory_rd_count_history_probe_plain_stale','inventory_rd_count_history_page_enforced_current','inventory_rd_count_history_page_plain_stale','inventory_rd_count_initial_destinations']) expect(rust).toContain(kind);
  });
});
