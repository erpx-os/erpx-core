/** Native business sources for one disposable normal-login browser run. */
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/adapters/runtime/types";
import {PostgresDatabase} from "@erpx/platform-runtime-server/adapters/runtime/postgres";
import {moduleRegistry} from "@erpx/platform-catalogue/module-registry";
import type {seedExpenseCompany} from "../../expenses/company";
import {projectSchema,taskSchema} from '@erpx/operations-server/public/staff-tasks';
import {saveTask} from '../../../tests/support/operations/staff-tasks-fixture';
import {seedProjectFor} from '../../../tests/integration/projects/project-actual-fixtures';
import {seedFinanceJournal} from '../../../tests/support/helpers/finance-journal-seed';
import {saveMaster,saveOrder,orderSchema,transitionOrder} from '@erpx/commerce-server/public/commerce';
import {assignFlowPrimary,resolveFlow} from '@erpx/workflow-server/public/flow-routing';
import {saveCount,transitionCount,countSchema} from "@erpx/inventory-server/public/inventory-counts";
import {saveProductionResource,saveProductionResourceCalendar} from "../../../tests/support/planning";
import {createChannel,createListing,createCart,addCartLine,changeEcommerce} from "@erpx/ecommerce-server/public/ecommerce";
import {posCommand} from '@erpx/pos-server/public/pos-core';
import {posCommerceAccountDefaults,posGeneratedAccountSpecs} from "@erpx/pos-ui/lib/pos-bootstrap";

type Fixture=Awaited<ReturnType<typeof seedExpenseCompany>>;
type Input={run:string;db:SqlDatabase;f:Fixture};
type CustomerAuthorityState={bindingId:string;orderId:string;excludedOrderId:string;recipientUserId:string;recipientEmail:string;invitedBindingId:string;invitedEmail:string;unrelatedUserId:string};
type ViewportState=Record<string,unknown>&{customerAuthority:CustomerAuthorityState};
const key=()=>crypto.randomUUID();
export async function seedEngineeringBusinessBrowser({run,db,f}:Input){
 if(!/^[a-f0-9]{12}$/.test(run)||!(db instanceof PostgresDatabase))throw new Error('EXACT_ENGINEERING_BROWSER_DATABASE_REQUIRED');
 const connection=new URL(String(db.pool.options.connectionString));
 if(connection.hostname!=='127.0.0.1'||!['5432','49152'].includes(connection.port)||connection.username!=='erpx_test_admin'||connection.pathname!==`/erpx_browser_${run}_h001_db`)throw new Error('EXACT_ENGINEERING_BROWSER_DATABASE_REQUIRED');
 const modules=moduleRegistry.map(module=>module.id),today=new Date().toISOString().slice(0,10),now=Date.now();
 async function normalOwner(person:WorkContext){
  const assignment=await db.prepare("SELECT id FROM assignments WHERE company_id=? AND user_id=? AND role='holding_owner' AND iam_assignment_active(id,?) ORDER BY valid_from DESC,id DESC LIMIT 1").bind(f.company,person.userId,now).first<{id:string}>();
  if(!assignment)throw new Error('INDEPENDENT_NORMAL_BROWSER_OWNER_GRANT_REQUIRED');
  return {...person,role:'holding_owner',assignmentId:assignment.id,holdingSlug:'simulation',branchId:null,departmentId:null,modules} satisfies WorkContext;
 }
 const source=await normalOwner(f.owner),reviewer=await normalOwner(f.payer);
 // Operational assets are seeded as the owner rows the native register command
 // persists; the TypeScript createAsset writer is retired.
 async function operationalAsset(input:{branchId:string;departmentId?:string|null;code:string;name:string;category:string;currency?:string;costMinor?:number;acquiredDate:string;warrantyEnd?:string|null}){
  const id=`asset-${key()}`,at=Date.now();
  await db.batch([
   db.prepare("INSERT INTO operational_assets(id,company_id,branch_id,department_id,code,name,category,currency,cost_minor,acquired_date,warranty_end,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)").bind(id,f.company,input.branchId,input.departmentId??null,input.code,input.name,input.category,input.currency??'THB',input.costMinor??0,input.acquiredDate,input.warrantyEnd??null,source.userId,at,at),
   db.prepare("INSERT INTO operational_asset_events VALUES(?,?,1,'register',?,'Asset registered','good','registered',NULL,NULL,?)").bind(`asset-event-${key()}`,id,source.userId,at),
  ]);
  return {id,version:1};
 }
 const settings=await db.prepare('SELECT inventory_account_id,cash_account_id FROM commerce_settings WHERE company_id=?').bind(f.company).first<{inventory_account_id:string;cash_account_id:string}>();
 if(!settings)throw new Error('BROWSER_COMMERCE_ACCOUNT_PROFILE_REQUIRED');
 let inventoryId=settings.inventory_account_id;
 if(inventoryId===settings.cash_account_id||inventoryId===f.accounts.cash){
  if(await db.prepare('SELECT 1 FROM commerce_stock s JOIN commerce_warehouses w ON w.id=s.warehouse_id WHERE w.company_id=? AND s.value_minor>0 LIMIT 1').bind(f.company).first())throw new Error('EXISTING_STOCK_MAPPING_RECONCILIATION_REQUIRED');
  // Native create_account owns the command; seed its persisted account row.
  inventoryId=`acct-${key()}`;
  await db.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,control_kind,created_at,updated_at) VALUES(?,?,?,'BROWSER-INVENTORY','Fictional business stock asset','asset','THB',0,'none',?,?)").bind(inventoryId,f.chart,f.company,now,now).run();
  await db.prepare('UPDATE commerce_settings SET inventory_account_id=? WHERE company_id=?').bind(inventoryId,f.company).run();
 }
 const accounting={inventory:inventoryId,wip:`${f.company}-browser-wip`,labor:`${f.company}-browser-labor`,overhead:`${f.company}-browser-overhead`};
 await db.batch((['wip','labor','overhead'] as const).map(name=>db.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES(?,?,?,?,?,?,'THB',?,?)").bind(accounting[name],f.chart,f.company,`BROWSER-${name.toUpperCase()}`,`Fictional browser ${name}`,name==='wip'?'asset':'liability',now,now)));
 await db.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) SELECT ?,?,?,'5400','Declared browser stock count variance','expense','THB',?,? WHERE NOT EXISTS(SELECT 1 FROM finance_accounts WHERE chart_id=? AND company_id=? AND code='5400')").bind(`${f.company}-browser-count-variance`,f.chart,f.company,now,now,f.chart,f.company).run();
  // The approved production profile is seeded as the exact row the native
  // accounting-profile command persists. The dead TypeScript create/review
  // writers were retired; the native HTTP entrypoint needs a configured
  // transport and the shared Holding database, not this disposable browser DB.
  const profileId=`mfg-accounting-${key()}`;
  await db.prepare(`INSERT INTO manufacturing_accounting_profiles(id,company_id,chart_id,currency,inventory_account_id,wip_account_id,labor_account_id,overhead_account_id,scrap_account_id,status,version,created_by,reviewed_by,created_at,updated_at)
    VALUES(?,?,?,'THB',?,?,?,?,?,'approved',2,?,?,?,?)`)
   .bind(profileId,f.company,f.chart,accounting.inventory,accounting.wip,accounting.labor,accounting.overhead,f.accounts.expense,source.userId,f.manager.userId,now,now).run();
  async function routedJournal(input:{chartId:string;periodId:string;entryDate:string;currency:string;sourceType?:string;memo?:string;lines:{accountId:string;debit:string;credit:string}[]}){
  return seedFinanceJournal(db,{companyId:f.company,chartId:input.chartId,periodId:input.periodId,entryDate:input.entryDate,currency:input.currency,memo:input.memo,key:key(),createdBy:source.userId,status:'posted',sourceType:input.sourceType,lines:input.lines});
 }
 async function openingStock(warehouseId:string,productId:string,quantity:string,unitCost:string){
  const count=await saveCount(source,null,countSchema.parse({warehouseId,countDate:today,reason:'Declared fictional opening stock counted through the native controlled inventory command.',lines:[{productId,countedQuantity:quantity,unitCost}]}),key());
  await transitionCount(source,String(count.id),'submit',{expectedVersion:1,attachmentSetIds:[]},key());const flow=await resolveFlow(db,source,'stock_count',String(count.id));
  await assignFlowPrimary(db,source,'stock_count',String(count.id),{stepKey:'submitted',userId:f.manager.userId,expectedVersion:flow.version,recordVersion:2,reason:'Independent Finance checks initial counted valuation.',saveDefault:false},key());
  await transitionCount(f.manager,String(count.id),'approve',{expectedVersion:2,attachmentSetIds:[],reason:'Independent review of the fictional counted opening quantity and cost.'},key());
  const approvedFlow=await resolveFlow(db,source,'stock_count',String(count.id));await assignFlowPrimary(db,source,'stock_count',String(count.id),{stepKey:'approved',userId:f.manager.userId,expectedVersion:approvedFlow.version,recordVersion:3,reason:'Finance posts the already independently approved opening valuation.',saveDefault:false},key());
  await transitionCount(f.manager,String(count.id),'post',{expectedVersion:3,attachmentSetIds:[],reason:'Post the independently approved fictional stock quantity and original value.'},key());return count.id;
 }
 const fixtures:Record<string,ViewportState>={};
 for(const viewport of ['desktop','mobile'] as const){
  const label=`${viewport} · Business engineering ${run}`;
  const project=await seedProjectFor(db,source,null,projectSchema.parse({title:`${label} customer delivery`,description:'Fictional normal-login engineering workflow only.',memberUserIds:[reviewer.userId,f.manager.userId]}),key());
  const milestone=async(title:string,parent:string|null=null,depends:string[]=[],position=0)=>{
   const id=`milestone-${key()}`;
   await db.batch([
    db.prepare("INSERT INTO staff_project_milestones(id,company_id,project_id,title,description,due_at,owner_user_id,parent_milestone_id,ordinal_position,state,version,created_by,completed_at,created_at,updated_at) VALUES(?,?,?,?,'',?,?,?,?,'planned',1,?,NULL,?,?)")
     .bind(id,f.company,String(project.id),title,now+7*86400000,source.userId,parent,position,source.userId,now,now),
    ...depends.map(predecessor=>db.prepare("INSERT INTO staff_project_milestone_dependencies(company_id,project_id,predecessor_milestone_id,successor_milestone_id,created_by,created_at) VALUES(?,?,?,?,?,?)")
     .bind(f.company,String(project.id),predecessor,id,source.userId,now)),
   ]);
   return {id};
  };
  const root=await milestone('Customer delivery'),discovery=await milestone('Approved discovery',String(root.id),[],1),build=await milestone('Implemented release',String(root.id),[String(discovery.id)],2);
  const task=await saveTask(db,source,null,taskSchema.parse({title:`${label} implement customer work`,description:'Record source work and hand it back to the project owner.',assigneeUserId:reviewer.userId,projectId:project.id}),key());
  const costJournal=await routedJournal({chartId:f.chart,periodId:f.period,entryDate:today,currency:'THB',sourceType:'manual',memo:`${label} real project expense source`,lines:[{accountId:f.accounts.expense,debit:'75.01',credit:'0'},{accountId:f.accounts.payable,debit:'0',credit:'75.01'}]});
  const cost={id:`project-cost-${key()}`};
  await db.prepare("INSERT INTO staff_project_cost_allocations(id,company_id,project_id,journal_line_id,amount_minor,state,version,created_by,approved_by,rejected_by,rejection_reason,created_at,updated_at) VALUES(?,?,?,?,7501,'approved',2,?,?,NULL,'',?,?)")
   .bind(cost.id,f.company,String(project.id),`${costJournal.id}-0`,source.userId,f.manager.userId,now,now).run();
  const asset=await operationalAsset({branchId:f.branch,code:`BROWSER-${viewport}-${run}`,name:`${label} zero-cost safety station`,category:'Engineering inspection fixture',currency:'THB',costMinor:0,acquiredDate:today});
  // The preventive plan definition is stored directly as the owner row the
 // native command unit would persist; the TypeScript writer was retired
 // (maintenance.rust-preventive-plan-command-postgres.integration covers the
 // command). The draft still awaits another normally authenticated reviewer.
 const firstDueAt=now-86400000,firstDueLocal=new Intl.DateTimeFormat('en-CA',{timeZone:'Asia/Bangkok',year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hour12:false}).format(new Date(firstDueAt)).replace(', ','T'),planId=`maintenance-plan-${key()}`;
 await db.batch([
  db.prepare("INSERT INTO maintenance_preventive_plans(id,company_id,branch_id,department_id,asset_id,title,priority,owner_id,interval_days,time_zone,first_due_local,next_due_local,next_due_at,lead_days,status,version,created_by,edited_by,approved_by,approved_at,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,1,'Asia/Bangkok',?,?,?,0,'draft',1,?,?,NULL,NULL,?,?)").bind(planId,f.company,f.branch,f.department,String(asset.id),`${label} daily safety inspection`,'normal',source.userId,firstDueLocal,firstDueLocal,firstDueAt,source.userId,source.userId,now,now),
  db.prepare("INSERT INTO maintenance_preventive_events(id,plan_id,version,action,actor_id,reason,snapshot_json,created_at) SELECT ?,id,version,'create',?,?,to_jsonb(p),? FROM maintenance_preventive_plans p WHERE id=?").bind(`preventive-event-${key()}`,source.userId,'Native draft definition awaits another normally authenticated reviewer.',now,planId),
 ]);
 const preventive={id:planId};
  const warehouse=await saveMaster(source,'warehouses',null,{branchId:f.branch,code:`BROWSER-${viewport}-${run}`,name:`${label} controlled warehouse`},key());
  const material=await saveMaster(source,'products',null,{sku:`BROWSER-RAW-${viewport}-${run}`,name:`${label} raw material`,price:'5'},key()),output=await saveMaster(source,'products',null,{sku:`BROWSER-OUTPUT-${viewport}-${run}`,name:`${label} finished item`,price:'20'},key()),online=await saveMaster(source,'products',null,{sku:`BROWSER-ONLINE-${viewport}-${run}`,name:`${label} online item`,price:'20'},key());
  const spare=await saveMaster(source,'products',null,{sku:`BROWSER-SPARE-${viewport}-${run}`,name:`${label} replacement fuse`,price:'3.33'},key());
  const rawOpeningCount=await openingStock(String(warehouse.id),String(material.id),'10','5'),onlineOpeningCount=await openingStock(String(warehouse.id),String(online.id),'3','4'),spareOpeningCount=await openingStock(String(warehouse.id),String(spare.id),'3','3.33');
  const retailProduct=await saveMaster(source,'products',null,{sku:`BROWSER-RETAIL-${viewport}-${run}`,name:`${label} retail notebook`,price:'12.50',taxBps:0},key());
  const retailOpeningCount=await openingStock(String(warehouse.id),String(retailProduct.id),'3','3.33');
  let retailRegisterId='';
  if(viewport==='desktop') {
   const commerce=await db.prepare('SELECT chart_id,currency,cash_account_id,receivable_account_id,revenue_account_id,output_tax_account_id,cogs_account_id FROM commerce_settings WHERE company_id=?').bind(f.company).first<{chart_id:string;currency:string;cash_account_id:string;receivable_account_id:string;revenue_account_id:string;output_tax_account_id:string;cogs_account_id:string}>();
   if(!commerce)throw new Error('POS_COMMERCE_SETUP_REQUIRED');
   const accounts:Record<string,string>={chartId:commerce.chart_id};
   for(const spec of posCommerceAccountDefaults){
    const accountId=spec.key==='inventory'?inventoryId:String(commerce[spec.field]);
    const account=await db.prepare("SELECT id FROM finance_accounts WHERE id=? AND company_id=? AND chart_id=? AND category=? AND status='active' AND (currency IS NULL OR currency=?)").bind(accountId,f.company,commerce.chart_id,spec.category,commerce.currency).first();
    if(!account)throw new Error('POS_COMMERCE_ACCOUNT_INVALID');
    accounts[spec.key]=accountId;
   }
   const bankAccounts=await db.prepare("SELECT id FROM finance_accounts WHERE company_id=? AND chart_id=? AND category='asset' AND control_kind='bank' AND status='active' AND (currency IS NULL OR currency=?) ORDER BY code,id").bind(f.company,commerce.chart_id,commerce.currency).all<{id:string}>();
   if(bankAccounts.results.length>1)throw new Error('POS_BANK_ACCOUNT_SELECTION_REQUIRED');
   const bankAccountId=bankAccounts.results[0]?.id??null;
   for(const spec of posGeneratedAccountSpecs){
    if(spec.key==='bank'&&bankAccountId){accounts.bank=bankAccountId;continue;}
    let code:string=spec.code,suffix=2;
    while(await db.prepare('SELECT id FROM finance_accounts WHERE chart_id=? AND code=?').bind(commerce.chart_id,code).first())code=`${spec.code}-${suffix++}`;
    const accountId=key();
    await db.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,control_kind,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)").bind(accountId,commerce.chart_id,f.company,code,spec.name,spec.category,spec.key==='bank'?commerce.currency:null,spec.key==='bank'?1:0,spec.controlKind,now,now).run();
    accounts[spec.key]=accountId;
   }
   const warehouseRow=await db.prepare('SELECT branch_id FROM commerce_warehouses WHERE id=?').bind(String(warehouse.id)).first<{branch_id:string}>();
   if(!warehouseRow)throw new Error('POS_WAREHOUSE_INVALID');
   const baseRegisterName=`${label} retail register`;
   let registerName=baseRegisterName,nameSuffix=2;
   while(await db.prepare('SELECT id FROM pos_registers WHERE company_id=? AND branch_id=? AND name=?').bind(f.company,warehouseRow.branch_id,registerName).first())registerName=`${baseRegisterName} ${nameSuffix++}`;
   retailRegisterId=key();
   await db.prepare("INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode,active) VALUES(?,?,?,?,?,'retail',true)").bind(retailRegisterId,f.company,warehouseRow.branch_id,String(warehouse.id),registerName).run();
   await db.prepare("INSERT INTO pos_settings(company_id,enabled,currency,timezone,accounts_json,cashier_discount_bps,accounting_prepared_by) VALUES(?,true,?,'Asia/Bangkok',?,0,?)").bind(f.company,commerce.currency,JSON.stringify(accounts),source.userId).run();
   const mapping=await db.prepare('SELECT version FROM pos_settings WHERE company_id=?').bind(f.company).first<{version:number}>();
   if(!mapping)throw new Error('RETAIL_ACCOUNTING_MAPPING_REQUIRED');
   await posCommand(db,{...f.manager,holdingSlug:'simulation'},'accounting.approve',{expectedVersion:Number(mapping.version)},key());
  } else {
   const retailRegister=await posCommand(db,source,'register.save',{mode:'retail',warehouseId:String(warehouse.id),name:`${label} retail register`,expectedVersion:0},key());
   retailRegisterId=String(retailRegister.id);
  }
  await posCommand(db,source,'catalog.save',{productId:String(retailProduct.id),barcode:`RETAIL-${viewport}-${run}`,category:'Fictional retail',kind:'stock',station:'Retail counter',recipe:[],modifiers:[],taxInclusive:false,expectedVersion:0,registerIds:[retailRegisterId]},key());
  const resource=await saveProductionResource(reviewer,null,{branchId:f.branch,code:`BROWSER-${viewport}-${run}`,name:`${label} assembly cell`,dailyMinutes:20,workWeekdays:[0,1,2,3,4,5,6]},key());
  await saveProductionResourceCalendar(reviewer,String(resource.id),{expectedVersion:0,resourceVersion:1,workDate:today,availableMinutes:0,reason:'Fictional scheduled equipment shutdown on the initial planning day.'},key());
  const specificationId=`mfg-spec-${key()}`;
  await db.batch([
   db.prepare("INSERT INTO manufacturing_specifications(id,company_id,name,mode,output_product_id,batch_quantity_milli,expected_yield_bps,status,created_by,reviewed_by,version,created_at,updated_at) VALUES(?,?,?,?,?,?,?,'draft',?,NULL,1,?,?)").bind(specificationId,f.company,`${label} routed assembly`,'bom',String(output.id),1000,10000,source.userId,now,now),
   db.prepare("INSERT INTO manufacturing_specification_lines VALUES(?,?,?,?,?,?)").bind(`${specificationId}-line-0`,specificationId,String(material.id),2000,null,0),
   db.prepare("INSERT INTO manufacturing_specification_operations VALUES(?,?,?,?,?,?,?)").bind(`${specificationId}-operation-0`,specificationId,String(resource.id),'Prepare and assemble',5,10,0),
   db.prepare("INSERT INTO manufacturing_specification_operations VALUES(?,?,?,?,?,?,?)").bind(`${specificationId}-operation-1`,specificationId,String(resource.id),'Package and inspect',0,5,1),
   db.prepare("UPDATE manufacturing_specifications SET status='approved',reviewed_by='native-reviewer',version=2,updated_at=? WHERE id=?").bind(now,specificationId),
  ]);
  const specification={id:specificationId};
  const customer=await saveMaster(source,'parties',null,{kind:'customer',code:`BROWSER-${viewport}-${run}`,name:`${label} fictional customer`,currency:'THB',creditLimit:'10000'},key());
  const tomorrow=new Date(Date.parse(`${today}T00:00:00Z`)+86400000).toISOString().slice(0,10),supplier=await saveMaster(source,'parties',null,{kind:'supplier',code:`BROWSER-SUPPLIER-${viewport}-${run}`,name:`${label} fictional supply partner`,currency:'THB'},key());
  async function confirmedOrder(kind:'sales'|'purchase'|'quote',partyId:string,productId:string,price:string){const order=await saveOrder(source,null,orderSchema.parse({kind,partyId,warehouseId:warehouse.id,orderDate:today,dueDate:tomorrow,lines:[{productId,quantity:'2',price,taxBps:0}]}),key());await transitionOrder(source,String(order.id),{action:'submit',expectedVersion:1,reason:'Fictional owner submits the actual source demand or incoming supply.'},key());const flow=await resolveFlow(db,source,'order',String(order.id));await assignFlowPrimary(db,source,'order',String(order.id),{stepKey:'submitted',userId:reviewer.userId,expectedVersion:flow.version,recordVersion:2,reason:'Independent normally authenticated source reviewer.',saveDefault:false},key());await transitionOrder(reviewer,String(order.id),{action:'approve',expectedVersion:2,reason:'Independent review confirms the actual upstream order source.'},key());return String(order.id);}
  const salesDemandId=await confirmedOrder('sales',String(customer.id),String(output.id),'20'),incomingSupplyId=await confirmedOrder('purchase',String(supplier.id),String(material.id),'5');
  const portalOrderId=await confirmedOrder('quote',String(customer.id),String(online.id),'10'),portalUser=viewport==='desktop'?f.claimant:f.head,unrelatedUser=viewport==='desktop'?f.head:f.claimant;
  const portalEmail=await db.prepare('SELECT email FROM hr_people WHERE company_id=? AND user_id=?').bind(f.company,portalUser.userId).first<string>('email');
  if(!portalEmail)throw new Error('NORMAL_VERIFIED_CUSTOMER_BROWSER_IDENTITY_REQUIRED');
  // The access request command is native-owned. Seed the exact pending rows the
  // owner persists so the browser journey exercises the native decision path.
  async function accessRequest(orderId:string,email:string,reason:string){
   const command=key(),id=`customer-access-${key()}`,createdAt=Date.now(),expiresAt=createdAt+7*86400000;
   const party=await db.prepare('SELECT party_id FROM commerce_orders WHERE id=? AND company_id=?').bind(orderId,f.company).first<string>('party_id');
   if(!party)throw new Error('CUSTOMER_ACCESS_FIXTURE_SOURCE_REQUIRED');
   await db.batch([
    db.prepare('INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at) VALUES(?,?,?,?,?,?,?)').bind(command,'customer.access.request',source.userId,'0'.repeat(64),id,JSON.stringify({id,version:1,status:'pending'}),createdAt),
    db.prepare('INSERT INTO customer_access_bindings(id,company_id,order_id,customer_id,email,expires_at,status,reason,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)').bind(id,f.company,orderId,party,email,expiresAt,'pending',reason,source.userId,createdAt,createdAt),
    db.prepare("INSERT INTO customer_access_events VALUES(?,?,1,'request',?,?,?)").bind(`customer-access-event-${command}`,id,source.userId,reason,createdAt),
   ]);
   return {id};
  }
  const portalBinding=await accessRequest(portalOrderId,portalEmail,'Fictional customer controls the normal verified account; independent Sales authority review is required before this one quotation can be shared.');
  const invitedEmail=`portal-invite-${viewport}-${run}@example.test`,invitedBinding=await accessRequest(portalOrderId,invitedEmail,'Fresh fictional external recipient has no pre-existing Account; independent Sales review is required before this one quotation can be shared.');
  const channel=await createChannel(source,{name:`${label} web channel`,channelType:'web',configuration:{storefront:'Declared sandbox only'}},key());
  await changeEcommerce(reviewer,'channel',String(channel.id),{action:'activate',expectedVersion:1,reason:'Independent review of the sandbox channel.'},key());
  const listing=await createListing(source,{channelId:channel.id,productId:online.id,title:`${label} published online item`,currency:'THB',price:'20.01'},key());
  await changeEcommerce(reviewer,'listing',String(listing.id),{action:'publish',expectedVersion:1,reason:'Independent review of the exact published price snapshot.'},key());
  const cart=await createCart(source,{channelId:channel.id,partyId:customer.id,warehouseId:warehouse.id,currency:'THB'},key());
  await addCartLine(source,{cartId:cart.id,expectedVersion:1,listingId:listing.id,listingVersion:2,quantity:'1'},key());
  // Field is not seeded through this legacy multi-owner database. Its retained
  // browser case must receive the native normal-auth fixture before it can pass;
  // preserve all journey assertions and keep unrelated owner fixtures runnable.
  fixtures[viewport]={project:{id:project.id,rootId:root.id,discoveryId:discovery.id,buildId:build.id,taskId:task.id,costId:cost.id,costJournalId:costJournal.id,costMinor:7501,recipientId:reviewer.userId},preventive:{id:preventive.id,assetId:asset.id,firstDueAt:now-86400000,warehouseId:warehouse.id,spareId:spare.id,openingCountId:spareOpeningCount,initialValueMinor:999},production:{warehouseId:warehouse.id,materialId:material.id,outputId:output.id,specificationId:specification.id,resourceId:resource.id,openingCountId:rawOpeningCount,initialQuantityMilli:10000,initialValueMinor:5000,salesDemandId,incomingSupplyId},ecommerce:{channelId:channel.id,listingId:listing.id,cartId:cart.id,warehouseId:warehouse.id,productId:online.id,partyId:customer.id,openingCountId:onlineOpeningCount,initialQuantityMilli:3000,initialValueMinor:1200,amountMinor:2001},retail:{registerId:retailRegisterId,registerName:`${label} retail register`,warehouseId:warehouse.id,productId:retailProduct.id,productName:`${label} retail notebook`,openingCountId:retailOpeningCount,initialQuantityMilli:3000,initialValueMinor:999,priceMinor:1250},customerAuthority:{bindingId:String(portalBinding.id),orderId:portalOrderId,excludedOrderId:salesDemandId,recipientUserId:portalUser.userId,recipientEmail:portalEmail,invitedBindingId:String(invitedBinding.id),invitedEmail,unrelatedUserId:unrelatedUser.userId}};
 }
 return {synthetic:true,environment:'Disposable PostgreSQL browser workspace; normal credential authentication and assignments',companyId:f.company,branchId:f.branch,chartId:f.chart,periodId:f.period,today,accounting,personas:{sourceUserId:source.userId,reviewerUserId:reviewer.userId,financeUserId:f.manager.userId,inspectorUserId:f.reviewer.userId},viewports:fixtures};
}
