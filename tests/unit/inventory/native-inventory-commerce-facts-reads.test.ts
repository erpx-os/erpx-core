import {describe,it,expect,vi,beforeEach,afterEach} from 'vitest';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
vi.mock('server-only',()=>({}));
import {CommerceInventoryFacts} from '../../../modules/inventory/server/src/adapters/commerce-facts';
import {resolveNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';

const root=resolve(new URL('.',import.meta.url).pathname,'../../..');

describe('native Inventory commerce-facts owner reads and guards',()=>{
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
      async batch(){return [{results:rows,success:true,meta:{changes:1,duration:0}}];},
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

  it('switches all six fixed commerce reads to owner kinds with caller-unit binds',async()=>{
    const bodies=stub('SELECT 1'),{db,bound}=fakeDb(),facts=CommerceInventoryFacts(db as never);
    await facts.readInventoryActiveReservations1({companyId:'company',branchId:'b1',branchId2:'b2'});
    await facts.readInventoryLedger1({companyId:'company',branchId:'b1',branchId2:'b2'});
    await facts.readInventoryActiveReservations2({id:'order-1'});
    await facts.readInventoryOrderReservations1({id:'order-1'});
    await facts.readInventoryQualityHolds1({id:'order-1',warehouse_id:'w1'});
    await facts.readInventoryQualityHolds2({id:'order-1'});
    expect(bodies.map(x=>x.kind)).toEqual([
      'inventory_rd_commerce_stock_reservations','inventory_rd_commerce_ledger_head','inventory_rd_commerce_order_line_stock',
      'inventory_rd_commerce_order_reservations','inventory_rd_commerce_lot_availability','inventory_rd_commerce_quality_hold_lines',
    ]);
    expect(bodies.map(x=>x.values)).toEqual([
      ['company','b1','b2'],['company','b1','b2'],['order-1'],['order-1'],['order-1','w1'],['order-1'],
    ]);
    expect(bound).toEqual(bodies.map(x=>x.values));
  });

  it('fails closed when the native read service is unavailable',async()=>{
    vi.stubGlobal('fetch',vi.fn(async ()=>new Response('down',{status:503})));
    const {db}=fakeDb();
    await expect(CommerceInventoryFacts(db as never).readInventoryLedger1({companyId:'company',branchId:null,branchId2:null})).rejects.toMatchObject({status:503});
  });

  it('plans the three fixed commerce guards through the guard route',async()=>{
    const bodies=stub('INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (condition) THEN 1 ELSE 0 END)'),{db}=fakeDb(),facts=CommerceInventoryFacts(db as never);
    await facts.guardRule9({key:'command-key-1',guardId:'return-date-0',values:['w1','p1','2026-12-05']}).withContext({db:db as never}).run();
    await facts.guardRule11({key:'command-key-1',guardId:'return-lot-0-0',values:['lot1','w1']}).withContext({db:db as never}).run();
    await facts.guardRule12({key:'command-key-1',guardId:'return-lot-1-0',values:['lot1','w1',2,1000,500]}).withContext({db:db as never}).run();
    expect(bodies.map(x=>x.kind)).toEqual(['inventory_guard_no_later_ledger_movement','inventory_guard_no_lot_balance','inventory_guard_lot_balance_tuple']);
    expect(bodies.map(x=>x.values)).toEqual([['w1','p1','2026-12-05'],['lot1','w1'],['lot1','w1',2,1000,500]]);
    expect(bodies.map(x=>x.operation)).toEqual(['return-date-0','return-lot-0-0','return-lot-1-0']);
  });

  it('executes through the commerce native-effect resolver without a SQL batch',async()=>{
    stub('INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (condition) THEN 1 ELSE 0 END)');
    const {db}=fakeDb(),guard=CommerceInventoryFacts(db as never).guardRule9({key:'command-key-1',guardId:'return-date-0',values:['w1','p1','2026-12-05']});
    const resolved=await resolveNativeEffects([guard],{now:123,db:db as never,companyId:'company',key:'command-key-1'});
    expect(resolved.statements).toEqual([]);
    expect(resolved.native).toHaveLength(1);
  });

  it('deleted the replaced TypeScript SQL and registered the owner plans',()=>{
    const source=readFileSync(`${root}/modules/inventory/server/src/adapters/commerce-facts.ts`,'utf8');
    expect(source).not.toContain('reservedStockAggSql');
    expect(source).not.toContain('qualityHeldExistsSql');
    expect(source).not.toContain('noLaterLedgerMovementSql');
    expect(source).not.toContain('database.prepare');
    expect(source).toContain('inventory_rd_commerce_quality_hold_lines');
    const rust=readFileSync(`${root}/modules/inventory/server/src/adapters/native_command_sql.rs`,'utf8');
    for(const kind of [
      'inventory_rd_commerce_stock_reservations','inventory_rd_commerce_ledger_head','inventory_rd_commerce_order_line_stock',
      'inventory_rd_commerce_order_reservations','inventory_rd_commerce_lot_availability','inventory_rd_commerce_quality_hold_lines',
      'inventory_guard_no_later_ledger_movement','inventory_guard_no_lot_balance','inventory_guard_lot_balance_tuple',
    ]) expect(rust).toContain(kind);
  });
});
