import {packageGrantStore} from "@erpx/commercial-server/public/package-grants";
import { beforeAll, beforeEach, afterEach, expect, it, vi } from "vitest";

import { applyMigrations, env, type TestMigration } from "../../support/runtime-env";
import { expenseDb as db, expenseFixture, key } from "../../support/helpers/expense-fixture";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {applyEmployeeRequestFixture} from '../../support/helpers/engineering-service-hospitality-attachment-owners';
import { seedServiceTeam } from "../../support/helpers/service-team-seed";
import {serviceTeamSchema} from '../../support/service-team-schema';
import {assignFlowPrimary,resolveFlow} from '@erpx/workflow-server/public/flow-routing';
import {} from "@erpx/procurement-server/public/supplier-bill-matching";

vi.mock("server-only", () => ({}));
vi.mock("@erpx/platform-runtime-server/adapters/runtime", () => ({
  holdingResources: async () => ({ write: env.H001_DB, files: env.H001_FILES }),
  runtimeEnv: async () => env,
}));

afterEach(()=>vi.unstubAllEnvs());
let f: Awaited<ReturnType<typeof expenseFixture>>;
let buyer: WorkContext;
let purchasingManager: WorkContext;
let warehouse: WorkContext;

beforeAll(async () => {
  await applyMigrations(db, env.STAFF_TEST_MIGRATIONS as TestMigration[]);
});

beforeEach(async () => {
  f = await expenseFixture();
  buyer = { ...f.it, role: "purchasing_operator", assignmentId: await f.grant(f.it, "purchasing_operator") };
  purchasingManager = { ...f.tie, role: "purchasing_manager", assignmentId: await f.grant(f.tie, "purchasing_manager") };
  warehouse = { ...f.head, role: "warehouse_manager", assignmentId: await f.grant(f.head, "warehouse_manager") };
  await db.batch([
    db.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES(?,?,?,?,?,'asset','THB',1,1)").bind(`${f.company}-inventory`, f.chart, f.company, "INVENTORY", "Inventory"),
    db.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES(?,?,?,?,?,'liability','THB',1,1)").bind(`${f.company}-clearing`, f.chart, f.company, "CLEARING", "Goods received clearing"),
    db.prepare("UPDATE commerce_settings SET inventory_account_id=?,clearing_account_id=? WHERE company_id=?").bind(`${f.company}-inventory`, `${f.company}-clearing`, f.company),
  ]);
  await seedServiceTeam(f.company,f.owner.userId,serviceTeamSchema.parse({
    name: "Purchasing acceptance team",
    members: [{ userId: buyer.userId, responsibility: "lead" }],
    coverage: [{ category: "purchasing", scopeKind: "holding", scopeNodeId: f.company }],
  }),`team-${key()}`);
});

async function act(actor: WorkContext, requestId: string, action: string, extra: Record<string, unknown> = {}, patch?:{state?:string;teamId?:string;approvalJson?:string;blockedReason?:string}) {
  return applyEmployeeRequestFixture(db, requestId, {
    actorId: actor.userId, action, note: "Purchase-to-payment acceptance evidence",
    assigneeUserId: extra.assigneeUserId as string | null | undefined, patch,
  });
}

async function assign(kind: "order" | "journal" | "invoice", id: string, stepKey: string, actor: WorkContext) {
  const flow = await resolveFlow(db, f.owner, kind, id);
  await assignFlowPrimary(db, f.owner, kind, id, {
    stepKey,
    userId: actor.userId,
    reason: "Cross-department acceptance owner",
    saveDefault: false,
    expectedVersion: flow.version,
    recordVersion: flow.recordVersion,
  }, key());
}

async function rawSupplyFinance(){const {withPackageSettlementSources}=await import("@erpx/commercial-server/public/package-settlement-sources"),{lockSupplyProcurementPackageObligationSources}=await import("@erpx/procurement-server/public/package-obligations"),{lockSupplyInventoryPackageObligationSources}=await import("@erpx/inventory-server/public/supply-package-obligations"),{lockSupplyFinancePackageObligationSources,supplyFinancePackageObligations}=await import("@erpx/finance-server/public/supply-package-obligations");return withPackageSettlementSources(db,f.company,[lock=>lockSupplyProcurementPackageObligationSources(db,lock),lock=>lockSupplyInventoryPackageObligationSources(db,lock),lock=>lockSupplyFinancePackageObligationSources(db,lock)],database=>supplyFinancePackageObligations(db,database,{companyId:f.company,packageId:"supply",packageVersion:1,moduleId:"finance",now:Date.now()}));}
// The native Finance supplier-batch command owns create/decide/export/confirm.
// Procurement integration tests seed the retained exported and confirmed rows
// directly instead of calling the retired TypeScript writer.
async function seedExportedSupplierBatch(invoiceId:string,amountMinor:number,expectedVersion:number){
 const command=key(),batchId=`supplier-batch-${command}`,instructionId=`${batchId}-0`,now=Date.now();
 const invoice=await db.prepare("SELECT currency FROM finance_invoices WHERE id=?").bind(invoiceId).first<{currency:string}>();
 if(!invoice)throw Error("Seeded supplier batch requires an original invoice");
 await db.batch([
  db.prepare("INSERT INTO finance_supplier_batches(id,company_id,currency,bank_account_id,planned_date,status,approved_by,approval_reason,exported_by,export_command_id,export_hash,version,created_by,created_at,updated_at) VALUES(?,?,?,?,?,'exported',?,?,?,?,?,3,?,?,?)").bind(batchId,f.company,invoice.currency,f.accounts.cash,"2026-11-15",f.manager.userId,"Seeded independent approval",f.payer.userId,`${command}-export`,"0".repeat(64),f.reviewer.userId,now,now),
  db.prepare("INSERT INTO finance_supplier_instructions(id,batch_id,invoice_id,invoice_version,amount_minor,beneficiary_name,beneficiary_account,status,version,created_at,updated_at) VALUES(?,?,?,?,?,?,?,'exported',2,?,?)").bind(instructionId,batchId,invoiceId,expectedVersion+1,amountMinor,"Demo laptop supplier","SANDBOX-ACCOUNT-001",now,now),
  db.prepare("UPDATE finance_invoices SET version=version+1,updated_at=? WHERE id=?").bind(now,invoiceId),
 ]);
 return {id:batchId,instructionId,command,invoiceId,amountMinor};
}
async function seedSupplierConfirmation(seed:Awaited<ReturnType<typeof seedExportedSupplierBatch>>,bank:{id:string;version:number},periodId:string,bankReference:string){
 const now=Date.now(),paymentId=`supplier-payment-${seed.command}`,journalId=`journal-${seed.command}`;
 const [invoice,batch]=await Promise.all([
  db.prepare("SELECT currency,party_id,credit_account_id FROM finance_invoices WHERE id=?").bind(seed.invoiceId).first<{currency:string;party_id:string;credit_account_id:string}>(),
  db.prepare("SELECT bank_account_id,created_by,approved_by FROM finance_supplier_batches WHERE id=?").bind(seed.id).first<{bank_account_id:string;created_by:string;approved_by:string}>(),
 ]);
 if(!invoice||!batch)throw Error("Seeded supplier confirmation requires its original source");
 let rateId=await db.prepare("SELECT id FROM company_fx_rates WHERE company_id=? AND currency=? ORDER BY effective_date DESC LIMIT 1").bind(f.company,invoice.currency).first<string>("id");
 if(!rateId){rateId=`seeded-rate-${key()}`;await db.prepare("INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES(?,?,?,'2026-09-01',36,?,?,'Seeded native supplier confirmation quote')").bind(rateId,f.company,invoice.currency,f.manager.userId,now).run();}
 const usdUnits=Math.max(0,Math.round(seed.amountMinor/36));

 await db.batch([
  db.prepare("INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,is_opening,status,created_by,posted_by,posted_at,created_at,updated_at) SELECT ?,i.company_id,j.chart_id,?,'SB-'||?,?, ?,1000000,'supplier_batch',?,?,0,'posted',?,?,?,?,? FROM finance_invoices i JOIN finance_journals j ON j.id=i.journal_id WHERE i.id=?").bind(journalId,periodId,seed.command,"2026-11-16",invoice.currency,seed.instructionId,`Supplier payment: ${bankReference}`,f.payer.userId,f.payer.userId,now,now,now,seed.invoiceId),
  db.prepare("INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) VALUES(?,?,?,'',?,0,?,0,'{}',0)").bind(`${journalId}-0`,journalId,invoice.credit_account_id,seed.amountMinor,seed.amountMinor),
  db.prepare("INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) VALUES(?,?,?,'',0,?,0,?,'{}',1)").bind(`${journalId}-1`,journalId,batch.bank_account_id,seed.amountMinor,seed.amountMinor),
  db.prepare("INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,status,journal_id,fx_rate_micros,base_amount_minor,created_by,approved_by,released_by,created_at,updated_at) VALUES(?,?,?,'payment',?,?,?,?,0,?,'settled',?,1000000,?,?,?,?,?,?)").bind(paymentId,f.company,invoice.party_id,`SB-${seed.command}`,"2026-11-16",invoice.currency,seed.amountMinor,batch.bank_account_id,journalId,seed.amountMinor,batch.created_by,batch.approved_by,f.payer.userId,now,now),
  db.prepare("INSERT INTO finance_allocations(id,company_id,payment_id,invoice_id,amount_minor,base_invoice_minor,base_payment_minor,created_by,created_at) VALUES(?,?,?,?,?,?,?,?,?)").bind(`allocation-${seed.command}`,f.company,paymentId,seed.invoiceId,seed.amountMinor,seed.amountMinor,seed.amountMinor,f.payer.userId,now),
  db.prepare("UPDATE finance_invoices SET outstanding_minor=outstanding_minor-?,base_outstanding_minor=base_outstanding_minor-?,status=CASE WHEN outstanding_minor=? THEN 'paid' ELSE 'partially_paid' END,version=version+1,updated_at=? WHERE id=?").bind(seed.amountMinor,seed.amountMinor,seed.amountMinor,now,seed.invoiceId),
  db.prepare("UPDATE finance_bank_transactions SET match_status='matched',matched_type='payment',matched_id=?,version=version+1 WHERE id=?").bind(paymentId,bank.id),
  db.prepare("UPDATE finance_supplier_instructions SET status='confirmed',bank_reference=?,evidence=?,payment_id=?,bank_transaction_id=?,resolved_by=?,version=version+1,updated_at=? WHERE id=?").bind(bankReference,"Seeded native supplier confirmation",paymentId,bank.id,f.payer.userId,now,seed.instructionId),
  db.prepare("UPDATE finance_supplier_batches SET version=version+1,updated_at=? WHERE id=?").bind(now,seed.id),
  db.prepare("INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES(?,'finance.supplier_batch.export',?,?,?,?,?,?)").bind(`${seed.command}-export`,f.payer.userId,'seeded-export',seed.id,JSON.stringify({id:seed.id,content:'seeded-export',sha256:'0'.repeat(64),rows:1,confirmationRequired:true}),now,JSON.stringify({companyId:f.company})),
  db.prepare("INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES(?,'finance.supplier_batch.confirm',?,?,?,?,?,?)").bind(`${seed.command}-confirm`,f.payer.userId,'seeded-confirm',seed.instructionId,JSON.stringify({id:seed.instructionId,status:'confirmed',version:3,paymentId,journalId}),now,JSON.stringify({companyId:f.company})),
  db.prepare("INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES(?,'finance_payment',?,'settled','2026-11-16',?,2,?,?,?,false,?)").bind(f.company,paymentId,invoice.currency,seed.amountMinor,usdUnits,rateId,now),
  db.prepare("INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES(?,'finance_supplier_instruction',?,'settled','2026-11-16',?,2,?,?,?,false,?)").bind(f.company,seed.instructionId,invoice.currency,seed.amountMinor,usdUnits,rateId,now),
 ]);
 return {id:seed.instructionId,status:"confirmed",version:3,paymentId,journalId};
}

// OC738: purchaseToPayment() and its five cases were built on the deleted
// supplier-bill-oracle capture/decide writers (consolidated AP capture at the
// receipts step). The writers have no TS successor; the Rust
// supplier_bill_command_http owns capture/decide and is covered by the Rust
// supplier-bill suites. The flow is retired here rather than re-seeded
// against the native command without a fixture transport.

type PostingSetupInput = import("@erpx/commerce-server/public/posting-setup").CommercePostingSetupInput;
const postingFields = ['receivableAccountId','payableAccountId','revenueAccountId','inventoryAccountId','clearingAccountId','cogsAccountId','inputTaxAccountId','outputTaxAccountId','cashAccountId'] as const;

async function supplyInitialPostingFixture(currency = 'THB') {
  // The existing expense fixture imports a preconfigured legacy mapping. This
  // diagnostic removal models an unconfigured source; it is not evidence of
  // normal new-Company creation. Every replacement account/mapping below is
  // created through the original normal owner APIs.
  expect(await db.prepare('SELECT count(*) n FROM commerce_orders WHERE company_id=?').bind(f.company).first('n')).toBe(0);
  expect(await db.prepare('SELECT count(*) n FROM commerce_goods_valuations WHERE company_id=?').bind(f.company).first('n')).toBe(0);
  expect(await db.prepare('SELECT 1 FROM commerce_settings WHERE company_id=?').bind(f.company).first()).not.toBeNull();
  await db.prepare('DELETE FROM commerce_settings WHERE company_id=?').bind(f.company).run();
  const store = packageGrantStore(db, {authorize:async()=>({userId:'isolated-initial-Supply-provider'}), obligations:async()=>{throw Error('INITIAL_POSTING_FIXTURE_HAS_NO_WITHDRAWAL_WITNESS');}});
  const grant = {companyId:f.company,packageId:'supply',packageVersion:1,state:'active' as const,startsAt:0,endsAt:null,version:1,reason:'Initial native receiving and valuation foundation',evidence:'test:supply-initial-posting'};
  await store.apply({expectedVersion:0,idempotencyKey:key(),grant});
  vi.stubEnv('ERPX_COMMERCE_PACKAGE_ENFORCEMENT','enforced');
  vi.stubEnv('ERPX_FINANCE_PACKAGE_ENFORCEMENT','enforced');
  vi.stubEnv('ERPX_PEOPLE_PACKAGE_ENFORCEMENT','enforced');
  const {loadIamAuthority} = await import('@erpx/identity-access-server/public/iam-store');
  for (const actor of [f.owner,f.reviewer,f.manager,buyer,purchasingManager,warehouse]) actor.iam = await loadIamAuthority(db,actor.companyId,actor.userId,actor.role);
  const definitions = [
    ['receivableAccountId','asset','receivable',currency],
    ['payableAccountId','liability','payable',currency],
    ['revenueAccountId','revenue','none','THB'],
    ['inventoryAccountId','asset','none','THB'],
    ['clearingAccountId','liability','none','THB'],
    ['cogsAccountId','expense','none','THB'],
    ['inputTaxAccountId','asset','none','THB'],
    ['outputTaxAccountId','liability','none','THB'],
    ['cashAccountId','asset','bank',currency],
  ] as const;
  const mapping:Pick<PostingSetupInput,typeof postingFields[number]> = {receivableAccountId:'',payableAccountId:'',revenueAccountId:'',inventoryAccountId:'',clearingAccountId:'',cogsAccountId:'',inputTaxAccountId:'',outputTaxAccountId:'',cashAccountId:''};
  for (const [field,category,controlKind,accountCurrency] of definitions) {
    // Native create_account owns the command; seed its persisted account row.
    const accountId = `acct-${key()}`;
    await db.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,control_kind,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)").bind(accountId,f.chart,f.company,key(),`Initial Supply ${field}`,category,accountCurrency,controlKind==='none'?0:1,controlKind,Date.now(),Date.now()).run();
    mapping[field] = accountId;
  }
  const api = await import('@erpx/commerce-server/public/posting-setup');
  const view = await api.commercePostingSetup(f.reviewer);
  expect(view).toMatchObject({available:true,configured:false,version:0,canConfigure:true,configuration:null});
  expect(view.contextKey).toMatch(/^[a-f0-9]{64}$/);
  if (!view.contextKey) throw Error('Native initial posting context required');
  const input:PostingSetupInput = {expectedVersion:0,contextKey:view.contextKey,chartId:f.chart,currency,reason:'Original Company Finance preparer reviewed all nine real account meanings',...mapping};
  return {...api,input,view,store,grant};
}

async function postingCommandImage(command:string) {
  return Promise.all(['command_receipts','audit_events','outbox_events'].map(async table=>(await db.prepare(`SELECT to_jsonb(r)::text image FROM ${table} r WHERE command_id=? ORDER BY image`).bind(command).all()).results));
}

it('initial Supply posting setup rejects every wrong native account meaning plus inactive, foreign-chart, foreign-Company and unrelated-currency references',async()=>{
  const setup=await supplyInitialPostingFixture();
  const invalidId=`acct-${key()}`;await db.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,control_kind,created_at,updated_at) VALUES(?,?,?,?,'Normal equity cannot stand in for any posting role','equity','THB',0,'none',?,?)").bind(invalidId,f.chart,f.company,key(),Date.now(),Date.now()).run();const invalid={id:invalidId};
  let context=(await setup.commercePostingSetup(f.reviewer)).contextKey!;
  for(const field of postingFields){const command=key();await expect(setup.initializeCommercePostingSetup(f.reviewer,{...setup.input,contextKey:context,[field]:invalid.id},command)).rejects.toMatchObject({code:'COMMERCE_POSTING_ACCOUNTS_INVALID'});expect(await postingCommandImage(command)).toEqual([[],[],[]]);}
  // Correct category with an incorrect control remains invalid for all three
  // original control accounts, rather than merely passing a category check.
  for(const [field,wrong] of [['receivableAccountId',setup.input.inventoryAccountId],['payableAccountId',setup.input.clearingAccountId],['cashAccountId',setup.input.inventoryAccountId]] as const) await expect(setup.initializeCommercePostingSetup(f.reviewer,{...setup.input,contextKey:context,[field]:wrong},key())).rejects.toMatchObject({code:'COMMERCE_POSTING_ACCOUNTS_INVALID'});
  const otherChartId=`chart-${key()}`,otherAccountId=`acct-${key()}`,thirdCurrencyId=`acct-${key()}`;await db.batch([db.prepare("INSERT INTO finance_charts(id,company_id,name,base_currency,accounting_basis,created_by,created_at,updated_at) VALUES(?,?,?,'THB','IFRS',?,1,1)").bind(otherChartId,f.company,'Other normal Company chart',f.reviewer.userId),db.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,control_kind,created_at,updated_at) VALUES(?,?,?,?,'Other chart native inventory','asset','THB',0,'none',1,1)").bind(otherAccountId,otherChartId,f.company,key()),db.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,control_kind,created_at,updated_at) VALUES(?,?,?,?,'Unrelated EUR asset','asset','EUR',0,'none',1,1)").bind(thirdCurrencyId,f.chart,f.company,key())]);const otherChart={id:otherChartId},otherAccount={id:otherAccountId},thirdCurrency={id:thirdCurrencyId},foreign=await expenseFixture();
  context=(await setup.commercePostingSetup(f.reviewer)).contextKey!;
  for(const input of [{...setup.input,chartId:otherChart.id},{...setup.input,inventoryAccountId:otherAccount.id},{...setup.input,inventoryAccountId:foreign.accounts.cash},{...setup.input,inventoryAccountId:thirdCurrency.id}]) await expect(setup.initializeCommercePostingSetup(f.reviewer,{...input,contextKey:context},key())).rejects.toMatchObject({code:'COMMERCE_POSTING_ACCOUNTS_INVALID'});
  await db.prepare("UPDATE finance_accounts SET status='inactive',version=version+1,updated_at=? WHERE id=? AND chart_id=? AND company_id=? AND version=1 AND status='active'").bind(Date.now(),setup.input.inventoryAccountId,f.chart,f.company).run();
  context=(await setup.commercePostingSetup(f.reviewer)).contextKey!;
  await expect(setup.initializeCommercePostingSetup(f.reviewer,{...setup.input,contextKey:context},key())).rejects.toMatchObject({code:'COMMERCE_POSTING_ACCOUNTS_INVALID'});
  expect(await db.prepare('SELECT 1 FROM commerce_settings WHERE company_id=?').bind(f.company).first()).toBeNull();
});

it('initial Supply posting setup binds fresh references, current Company Finance IAM and actual purchased authority',async()=>{
  const {commercePostingSetup,initializeCommercePostingSetup}=await import('@erpx/commerce-server/public/posting-setup');
  const unavailable=await commercePostingSetup(f.reviewer);
  expect(unavailable).toMatchObject({available:false,configured:null,version:null,configuration:null,charts:[],accounts:[],contextKey:null,unavailableReason:'purchase-required'});
  await expect(initializeCommercePostingSetup(f.reviewer,{},key())).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});
  const setup=await supplyInitialPostingFixture();
  const freshAccountId=`acct-${key()}`;await db.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,control_kind,created_at,updated_at) VALUES(?,?,?,?,'Normal new source invalidates the captured reference context','asset','THB',0,'none',?,?)").bind(freshAccountId,f.chart,f.company,key(),Date.now(),Date.now()).run();
  await expect(setup.initializeCommercePostingSetup(f.reviewer,setup.input,key())).rejects.toMatchObject({code:'COMMERCE_POSTING_CONTEXT_CHANGED'});
  for(const actor of [{...f.reviewer,branchId:f.branch},buyer]){
    expect(await setup.commercePostingSetup(actor)).toMatchObject({available:false,configuration:null,charts:[],accounts:[],contextKey:null});
    await expect(setup.initializeCommercePostingSetup(actor,setup.input,key())).rejects.toMatchObject({status:403});
  }
  const authorityContext=(await setup.commercePostingSetup(f.reviewer)).contextKey;
  await db.prepare('UPDATE assignments SET version=version+1 WHERE id=?').bind(f.reviewer.assignmentId).run();
  await expect(setup.initializeCommercePostingSetup(f.reviewer,{...setup.input,contextKey:authorityContext},key())).rejects.toMatchObject({code:'COMMERCE_POSTING_CONTEXT_CHANGED'});
  await setup.store.apply({expectedVersion:1,idempotencyKey:key(),grant:{...setup.grant,state:'draining',version:2}});
  expect(await setup.commercePostingSetup(f.reviewer)).toMatchObject({available:true,configured:false,canConfigure:false});
  await expect(setup.initializeCommercePostingSetup(f.reviewer,{...setup.input,contextKey:(await setup.commercePostingSetup(f.reviewer)).contextKey},key())).rejects.toMatchObject({code:'PACKAGE_DRAINING'});
  await db.prepare('UPDATE assignments SET revoked_at=1,version=version+1 WHERE id=?').bind(f.reviewer.assignmentId).run();
  await expect(setup.initializeCommercePostingSetup(f.reviewer,setup.input,key())).rejects.toMatchObject({code:'QUEUED_AUTHORITY_CHANGED'});
  expect(await db.prepare('SELECT 1 FROM commerce_settings WHERE company_id=?').bind(f.company).first()).toBeNull();
});

it('initial Supply posting setup serializes duplicate and competing normal initializers without retry-masked conflicts',async()=>{
  const setup=await supplyInitialPostingFixture(),{measureReads}=await import('@erpx/platform-runtime-server/public/runtime/read-metrics'),commands=[key(),key()];
  const observed=await measureReads(()=>Promise.allSettled(commands.map(command=>setup.initializeCommercePostingSetup(f.reviewer,setup.input,command))));
  expect(observed.result.filter(result=>result.status==='fulfilled')).toHaveLength(1);
  expect(observed.result.filter(result=>result.status==='rejected')).toHaveLength(1);
  const winner=observed.result.findIndex(result=>result.status==='fulfilled'),successful=observed.result[winner],rejected=observed.result.find(result=>result.status==='rejected');
  if(!successful||successful.status!=='fulfilled'||!rejected||rejected.status!=='rejected')throw Error('Exactly one normal initializer must commit');
  expect(rejected.reason).toMatchObject({code:'COMMERCE_POSTING_ALREADY_CONFIGURED'});
  const command=commands[winner],duplicates=await measureReads(()=>Promise.all([setup.initializeCommercePostingSetup(f.reviewer,setup.input,command),setup.initializeCommercePostingSetup(f.reviewer,setup.input,command)]));
  expect(duplicates.result).toEqual([successful.value,successful.value]);
  for(const field of ['deadlockFailures','serializationFailures','transactionRetries'] as const)expect(observed.metrics[field]??0).toBe(0);
  for(const field of ['deadlockFailures','serializationFailures','transactionRetries'] as const)expect(duplicates.metrics[field]??0).toBe(0);
  expect(await db.prepare('SELECT count(*) n FROM commerce_settings WHERE company_id=?').bind(f.company).first('n')).toBe(1);
  await expect(setup.initializeCommercePostingSetup(f.reviewer,setup.input,key())).rejects.toMatchObject({code:'COMMERCE_POSTING_ALREADY_CONFIGURED'});
  expect(await db.prepare('SELECT operation,actor_id,record_id FROM command_receipts WHERE command_id=?').bind(command).first()).toEqual({operation:'commerce.posting-setup.initialize',actor_id:f.reviewer.userId,record_id:f.company});
  expect(await postingCommandImage(commands[1-winner])).toEqual([[],[],[]]);
});

it('initial Supply posting setup exact product entry uses original module-free Finance authority and current source readiness without selecting a role',async()=>{
  const {commercePostingSetupProductEntry}=await import('@erpx/commerce-server/public/posting-setup'),scope={companyId:f.company,branchId:null,departmentId:null,userId:f.reviewer.userId,assignmentId:f.reviewer.assignmentId,assignmentVersion:Number(await db.prepare('SELECT version FROM assignments WHERE id=?').bind(f.reviewer.assignmentId).first('version')),role:f.reviewer.role,sessionId:key()};
  expect(await commercePostingSetupProductEntry(db,scope)).toBeNull();
  await supplyInitialPostingFixture();
  expect(await db.prepare('SELECT modules_json FROM assignments WHERE id=?').bind(scope.assignmentId).first('modules_json')).toBe('[]');
  const image=()=>Promise.all([
    db.prepare('SELECT to_jsonb(a)::text image FROM assignments a WHERE company_id=? ORDER BY id').bind(f.company).all().then(rows=>rows.results),
    db.prepare('SELECT to_jsonb(c)::text image FROM active_work_contexts c WHERE company_id=? ORDER BY session_id').bind(f.company).all().then(rows=>rows.results),
  ]);
  const before=await image();
  expect(await commercePostingSetupProductEntry(db,scope)).toMatchObject({revision:expect.stringMatching(/^[a-f0-9]{64}$/),purchasePurpose:'history'});
  for(const invalid of [{...scope,branchId:f.branch},{...scope,departmentId:f.department},{...scope,assignmentVersion:scope.assignmentVersion+1},{...scope,userId:buyer.userId},{...scope,companyId:`foreign-${f.company}`},{...scope,sessionId:''}])expect(await commercePostingSetupProductEntry(db,invalid)).toBeNull();
  vi.stubEnv('NODE_ENV','production');
  expect(await commercePostingSetupProductEntry(db,scope)).toBeNull();
  vi.stubEnv('NODE_ENV','test');
  expect(await image()).toEqual(before);
  await db.prepare('UPDATE assignments SET revoked_at=1,version=version+1 WHERE id=?').bind(scope.assignmentId).run();
  expect(await commercePostingSetupProductEntry(db,scope)).toBeNull();
});

it('initial Supply posting setup waits for an actual normal account writer before its first snapshot without deadlocks or retries',async()=>{
  const setup=await supplyInitialPostingFixture(),{measureReads}=await import('@erpx/platform-runtime-server/public/runtime/read-metrics'),command=key(),fault=`posting_writer_${key().replaceAll('-','')}`;
  await db.exec(`CREATE SEQUENCE ${fault};CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${fault}');PERFORM pg_sleep(0.5);RETURN NEW;END $$;CREATE TRIGGER ${fault} AFTER INSERT ON command_receipts FOR EACH ROW WHEN(NEW.command_id='${command}') EXECUTE FUNCTION ${fault}()`);
  try{
    const observed=await measureReads(async()=>{
      const writer=(async()=>{await db.batch([db.prepare("LOCK TABLE command_receipts,finance_accounts IN SHARE ROW EXCLUSIVE MODE"),db.prepare("INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES(?,'finance.account.inactive',?,? ,?,?,?,?)").bind(command,f.reviewer.userId,'0'.repeat(64),setup.input.inventoryAccountId,JSON.stringify({id:setup.input.inventoryAccountId,status:'inactive',version:2}),Date.now(),JSON.stringify({userId:f.reviewer.userId,companyId:f.company})),db.prepare("UPDATE finance_accounts SET status='inactive',version=version+1,updated_at=? WHERE id=? AND chart_id=? AND company_id=? AND version=1 AND status='active'").bind(Date.now(),setup.input.inventoryAccountId,f.chart,f.company)]);return {id:setup.input.inventoryAccountId,status:'inactive',version:2};})();
      let staged=false;
      for(let i=0;i<100;i++){staged=!!await db.prepare(`SELECT is_called FROM ${fault}`).first('is_called');if(staged)break;await new Promise(resolve=>setTimeout(resolve,10));}
      expect(staged).toBe(true);
      await expect(setup.initializeCommercePostingSetup(f.reviewer,setup.input,key())).rejects.toMatchObject({code:'COMMERCE_POSTING_CONTEXT_CHANGED'});
      await writer;
    });
    expect({deadlockFailures:observed.metrics.deadlockFailures??0,serializationFailures:observed.metrics.serializationFailures??0,transactionRetries:observed.metrics.transactionRetries??0}).toEqual({deadlockFailures:0,serializationFailures:0,transactionRetries:0});
    expect(await db.prepare('SELECT status FROM finance_accounts WHERE id=?').bind(setup.input.inventoryAccountId).first('status')).toBe('inactive');
    expect(await db.prepare('SELECT 1 FROM commerce_settings WHERE company_id=?').bind(f.company).first()).toBeNull();
  }finally{await db.exec(`DROP TRIGGER ${fault} ON command_receipts;DROP FUNCTION ${fault}();DROP SEQUENCE ${fault}`);}
});

it('initial Supply posting setup rolls back its entire receipt, mapping and evidence after real deferred account, authority or purchase loss',async()=>{
  const setup=await supplyInitialPostingFixture();
  for(const faultKind of ['account','authority','purchase'] as const){
    if(faultKind==='purchase')await setup.store.apply({expectedVersion:1,idempotencyKey:key(),grant:{...setup.grant,endsAt:Date.now()+1500,version:2,reason:'Actual dated purchase expires during deferred owner effects',evidence:'test:initial-posting-final-purchase-clock'}});
    const command=key(),fault=`posting_final_${key().replaceAll('-','')}`,before={account:await db.prepare('SELECT to_jsonb(a)::text image FROM finance_accounts a WHERE id=?').bind(setup.input.inventoryAccountId).first('image'),assignment:await db.prepare('SELECT to_jsonb(a)::text image FROM assignments a WHERE id=?').bind(f.reviewer.assignmentId).first('image'),grant:await db.prepare("SELECT to_jsonb(g)::text image FROM company_package_grants g WHERE company_id=? AND package_id='supply'").bind(f.company).first('image')};
    const effect=faultKind==='account'?`UPDATE finance_accounts SET name='Unreviewed deferred reference',version=version+1 WHERE id='${setup.input.inventoryAccountId}'`:faultKind==='authority'?`UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='${f.reviewer.assignmentId}'`:'PERFORM pg_sleep(1.7)';
    await db.exec(`CREATE SEQUENCE ${fault};CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${fault}');${effect};RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON command_receipts DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.command_id='${command}') EXECUTE FUNCTION ${fault}()`);
    try{
      await expect(setup.initializeCommercePostingSetup(f.reviewer,setup.input,command)).rejects.toMatchObject({code:faultKind==='authority'?'QUEUED_AUTHORITY_CHANGED':faultKind==='account'?'COMMERCE_POSTING_SOURCE_CHANGED':'PACKAGE_CAPABILITY_CHANGED'});
      expect(await db.prepare(`SELECT is_called FROM ${fault}`).first('is_called')).toBe(true);
      expect(await db.prepare('SELECT 1 FROM commerce_settings WHERE company_id=?').bind(f.company).first()).toBeNull();
      expect(await postingCommandImage(command)).toEqual([[],[],[]]);
      expect({account:await db.prepare('SELECT to_jsonb(a)::text image FROM finance_accounts a WHERE id=?').bind(setup.input.inventoryAccountId).first('image'),assignment:await db.prepare('SELECT to_jsonb(a)::text image FROM assignments a WHERE id=?').bind(f.reviewer.assignmentId).first('image'),grant:await db.prepare("SELECT to_jsonb(g)::text image FROM company_package_grants g WHERE company_id=? AND package_id='supply'").bind(f.company).first('image')}).toEqual(before);
    }finally{await db.exec(`DROP TRIGGER ${fault} ON command_receipts;DROP FUNCTION ${fault}();DROP SEQUENCE ${fault}`);}
  }
  await setup.store.apply({expectedVersion:2,idempotencyKey:key(),grant:{...setup.grant,version:3,reason:'Normal provider renews the isolated fixture after the clock proof',evidence:'test:initial-posting-after-clock'}});
  expect(await setup.initializeCommercePostingSetup(f.reviewer,setup.input,key())).toMatchObject({status:'configured'});
});

async function zeroLedgerSupplyCompany() {
  // Seed organization and actual native worker/assignment authority only.
  // This Company has NEVER had a chart/account/period/quote/settings row.
  // It is a disposable Company fixture, not normal Company onboarding proof.
  const company=`zero-supply-${key()}`,branch=`${company}-branch`,department=`${company}-department`;
  await db.batch([
    db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,company_id) VALUES(?,'company',?,'Zero ledger Supply fixture',?)").bind(company,company,company),
    db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,'branch',?,'Native receiving branch',?,?,?)").bind(branch,branch,company,company,branch),
    db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,'department',?,'Native Supply team',?,?,?)").bind(department,department,branch,company,branch),
  ]);
  async function actor(name:string,role:string):Promise<WorkContext>{
    const userId=`${company}-${name}`,assignmentId=`assignment-${userId}`;
    await db.batch([
      db.prepare("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES(?,?,?,'[]',?,0,9999999999999,'holding')").bind(assignmentId,userId,role,company),
      db.prepare("INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES(?,?,?,?,'TH','fixture',1,1)").bind(`person-${userId}`,userId,company,name),
      db.prepare("INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES(?,?,?,?,?,'employee','salaried','active','2020-01-01','Native worker','THB','fixture',1,1)").bind(`eng-${userId}`,`person-${userId}`,company,branch,department),
    ]);
    const context:WorkContext={userId,assignmentId,role,companyId:company,branchId:null,departmentId:null,holdingId:'h001',holdingSlug:'test',holdingName:'Test',name,email:`${name}@example.test`,assignmentScope:'holding',inherited:false,modules:[],assignments:[],workspaces:[],scope:{kind:'holding',holdingId:'h001',holdingSlug:'test',holdingName:'Test',companyId:company}};
    const {loadIamAuthority}=await import('@erpx/identity-access-server/public/iam-store');
    context.iam=await loadIamAuthority(db,company,userId,role);
    return context;
  }
  const owner=await actor('owner','holding_owner'),reviewer=await actor('reviewer','finance_preparer'),manager=await actor('manager','finance_approver'),buyer=await actor('buyer','purchasing_operator'),purchasingManager=await actor('purchasing-manager','purchasing_manager'),warehouse=await actor('warehouse','warehouse_manager');
  const {positionSchema}=await import('@erpx/organization-server/public/organization');const {savePosition}=await import('../../support/helpers/organization-positions');const {installStaffLevels}=await import('../../support/helpers/organization-levels');
  await installStaffLevels(db,owner,key());
  const ceo=String((await savePosition(db,owner,null,positionSchema.parse({title:'Fixture accountable owner',levelId:`org-level-${company}-1`,branchId:null,departmentId:null,isCeo:true,reportsToPositionId:null,expectedVersion:0,reason:'Native organizational authority fixture'}),key())).id);
  for(const [member,rank] of [[owner,1],[reviewer,5],[manager,4],[buyer,4],[purchasingManager,3],[warehouse,4]] as const){
    const position=rank===1?ceo:String((await savePosition(db,owner,null,positionSchema.parse({title:`Fixture ${member.role}`,levelId:`org-level-${company}-${rank}`,branchId:null,departmentId:null,reportsToPositionId:ceo,expectedVersion:0,reason:'Native selected worker authority fixture'}),key())).id);
    await db.prepare('UPDATE hr_engagements SET level_id=?,position_id=?,manager_person_id=? WHERE id=?').bind(`org-level-${company}-${rank}`,position,rank===1?null:`person-${owner.userId}`,`eng-${member.userId}`).run();
  }
  await db.prepare("INSERT INTO authority_seats(company_id,kind,scope_id,version,position_id,person_id,effective_at) VALUES(?,'ceo',?,1,?,?,1) ON CONFLICT(company_id,kind,scope_id) DO UPDATE SET version=1,position_id=excluded.position_id,person_id=excluded.person_id,effective_at=1").bind(company,company,ceo,`person-${owner.userId}`).run();
  const counts=()=>Promise.all(['finance_charts','finance_accounts','finance_periods','company_fx_rates','commerce_settings','commerce_orders','finance_journals','finance_invoices'].map(table=>db.prepare(`SELECT count(*) n FROM ${table} WHERE company_id=?`).bind(company).first<number>('n')));
  expect(await counts()).toEqual([0,0,0,0,0,0,0,0]);
  const store=packageGrantStore(db,{authorize:async()=>({userId:'isolated-zero-ledger-Supply-provider'}),obligations:async()=>{throw Error('ZERO_LEDGER_FIXTURE_CANNOT_WITHDRAW');}}),grant={companyId:company,packageId:'supply',packageVersion:1,state:'active' as const,startsAt:0,endsAt:null,version:1,reason:'Reviewed isolated zero-ledger receiving foundation',evidence:'test:zero-ledger-Supply'};
  async function purchase(){await store.apply({expectedVersion:0,idempotencyKey:key(),grant});}
  vi.stubEnv('ERPX_COMMERCE_PACKAGE_ENFORCEMENT','enforced');vi.stubEnv('ERPX_FINANCE_PACKAGE_ENFORCEMENT','enforced');vi.stubEnv('ERPX_PEOPLE_PACKAGE_ENFORCEMENT','enforced');
  return {company,branch,department,owner,reviewer,manager,buyer,purchasingManager,warehouse,counts,purchase,store,grant};
}

async function zeroSupplyEnvelope(actor:WorkContext) {
  const {supplyPostingPrerequisites}=await import('@erpx/finance-server/public/supply-posting-prerequisites');
  const view=await supplyPostingPrerequisites(actor);
  expect(view.available).toBe(true);expect(view.contextKey).toMatch(/^[a-f0-9]{64}$/);
  if(!view.contextKey)throw Error('Current original Supply prerequisite context required');
  return {expectedVersion:0 as const,contextKey:view.contextKey};
}

// OC738: zeroSupplyReceipt() and the zero-ledger receiving/AP case seeded
// the first bill through the deleted oracle writers and are retired with
// them (see purchaseToPayment note above); prerequisite-command cases stay.

it('zero-ledger Supply prerequisite commands retain current Company authority purchase gates reference context and exact command bodies',async()=>{
  const z=await zeroLedgerSupplyCompany(),api=await import('@erpx/finance-server/public/supply-posting-prerequisites'),chartInput={name:'Initial guarded Supply chart',baseCurrency:'THB',accountingBasis:'IFRS'},emptyEnvelope={expectedVersion:0 as const,contextKey:'0'.repeat(64)};
  expect(await api.supplyPostingPrerequisites(z.reviewer)).toMatchObject({available:false,contextKey:null,charts:[],accounts:[],periods:[],rates:[]});
  await expect(api.createSupplyPostingChart(z.reviewer,{...emptyEnvelope,input:chartInput},key())).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});
  expect(await z.counts()).toEqual([0,0,0,0,0,0,0,0]);await z.purchase();
  const initial=await zeroSupplyEnvelope(z.reviewer);
  vi.stubEnv('NODE_ENV','production');
  try{
    const production=await Promise.allSettled([api.supplyPostingPrerequisites(z.reviewer),api.createSupplyPostingChart(z.reviewer,{...initial,input:chartInput},key())]);
    expect(production).toMatchObject([{status:'rejected',reason:{code:'FEATURE_COMING_SOON'}},{status:'rejected',reason:{code:'FEATURE_COMING_SOON'}}]);
    expect(await z.counts()).toEqual([0,0,0,0,0,0,0,0]);
  }finally{vi.stubEnv('NODE_ENV','test');}
  for(const actor of [z.buyer,{...z.reviewer,branchId:z.branch},{...z.reviewer,departmentId:z.department}]){
    const command=key();await expect(api.createSupplyPostingChart(actor,{...initial,input:chartInput},command)).rejects.toMatchObject({status:403});expect(await postingCommandImage(command)).toEqual([[],[],[]]);
  }
  const command=key(),body={...initial,input:chartInput},chart=await api.createSupplyPostingChart(z.reviewer,body,command);
  await expect(api.createSupplyPostingChart(z.reviewer,{...body,input:{...chartInput,name:'Different original chart request'}},command)).rejects.toMatchObject({code:'IDEMPOTENCY_CONFLICT'});
  const accountInput={chartId:chart.id,code:key(),name:'Current native bank',category:'asset' as const,currency:'THB',isControl:true,controlKind:'bank' as const};
  await expect(api.createSupplyPostingAccount(z.reviewer,{...initial,input:accountInput},key())).rejects.toMatchObject({code:'COMMERCE_POSTING_CONTEXT_CHANGED'});
  await expect(api.createSupplyPostingAccount(z.reviewer,{...await zeroSupplyEnvelope(z.reviewer),input:{...accountInput,chartId:f.chart}},key())).rejects.toMatchObject({code:'CHART_NOT_FOUND'});
  const current=await zeroSupplyEnvelope(z.reviewer);
  await db.prepare('UPDATE assignments SET version=version+1 WHERE id=?').bind(z.reviewer.assignmentId).run();
  await expect(api.createSupplyPostingAccount(z.reviewer,{...current,input:accountInput},key())).rejects.toMatchObject({code:'COMMERCE_POSTING_CONTEXT_CHANGED'});
  const writeEnvelope=await zeroSupplyEnvelope(z.reviewer),approveEnvelope=await zeroSupplyEnvelope(z.manager);
  await z.store.apply({expectedVersion:1,idempotencyKey:key(),grant:{...z.grant,state:'draining',version:2}});
  for(const run of [
    ()=>api.createSupplyPostingChart(z.reviewer,{...writeEnvelope,input:{...chartInput,name:'New draining chart'}},key()),
    ()=>api.createSupplyPostingAccount(z.reviewer,{...writeEnvelope,input:accountInput},key()),
    ()=>api.createSupplyPostingPeriod(z.reviewer,{...writeEnvelope,input:{name:'New draining period',startDate:'2026-01-01',endDate:'2026-12-31'}},key()),
    ()=>api.confirmSupplyPostingRate(z.manager,{...approveEnvelope,input:{currency:'THB',effectiveDate:'2026-09-01',currencyPerUsd:'36',note:'New draining quote'}},key()),
  ])await expect(run()).rejects.toMatchObject({code:'PACKAGE_DRAINING'});
  expect(await api.supplyPostingPrerequisites(z.reviewer)).toMatchObject({available:true,canCreateChart:false,canCreateAccount:false,canCreatePeriod:false,canConfirmRate:false});
  // Committed receipt replay retains the original body despite changed source
  // catalogue, while current authority still has to exist.
  expect(await api.createSupplyPostingChart(z.reviewer,body,command)).toEqual(chart);
  await db.prepare('UPDATE assignments SET revoked_at=1,version=version+1 WHERE id=?').bind(z.reviewer.assignmentId).run();
  await expect(api.createSupplyPostingChart(z.reviewer,body,command)).rejects.toMatchObject({code:'QUEUED_AUTHORITY_CHANGED'});
  expect(await z.counts()).toEqual([1,0,0,0,0,0,0,0]);
});

it('zero-ledger Supply prerequisites roll back original chart account period and rate effects on deferred source authority or purchase loss',async()=>{
  const z=await zeroLedgerSupplyCompany();await z.purchase();
  const api=await import('@erpx/finance-server/public/supply-posting-prerequisites');
  const chart=await api.createSupplyPostingChart(z.reviewer,{...await zeroSupplyEnvelope(z.reviewer),input:{name:'Original selected prerequisite chart',baseCurrency:'THB',accountingBasis:'IFRS'}},key());
  const image=()=>Promise.all(['finance_charts','finance_accounts','finance_periods','company_fx_rates','commerce_settings','assignments'].map(async table=>(await db.prepare(`SELECT to_jsonb(r)::text image FROM ${table} r WHERE company_id=? ORDER BY image`).bind(z.company).all()).results));
  for(const kind of ['chart','account','rate','period'] as const){
    if(kind==='period')await z.store.apply({expectedVersion:1,idempotencyKey:key(),grant:{...z.grant,endsAt:Date.now()+1500,version:2,reason:'Actual purchase deadline during deferred prerequisite effects',evidence:'test:zero-ledger-prerequisite-clock'}});
    const actor=kind==='rate'?z.manager:z.reviewer,context=await zeroSupplyEnvelope(actor),command=key(),fault=`zero_prerequisite_${key().replaceAll('-','')}`,before=await image();
    const effect=kind==='account'?`UPDATE finance_charts SET name='Deferred unreviewed chart',version=version+1 WHERE id='${chart.id}'`:kind==='period'?'PERFORM pg_sleep(1.7)':`UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='${actor.assignmentId}'`;
    await db.exec(`CREATE SEQUENCE ${fault};CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${fault}');${effect};RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER ${fault} AFTER INSERT ON command_receipts DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.command_id='${command}') EXECUTE FUNCTION ${fault}()`);
    try{
      const run=kind==='chart'?()=>api.createSupplyPostingChart(actor,{...context,input:{name:'Uncommitted late authority chart',baseCurrency:'THB',accountingBasis:'IFRS'}},command):kind==='account'?()=>api.createSupplyPostingAccount(actor,{...context,input:{chartId:chart.id,code:key(),name:'Uncommitted original parent account',category:'asset',currency:'THB',isControl:false,controlKind:'none'}},command):kind==='period'?()=>api.createSupplyPostingPeriod(actor,{...context,input:{name:'Uncommitted expired period',startDate:'2026-01-01',endDate:'2026-12-31'}},command):()=>api.confirmSupplyPostingRate(actor,{...context,input:{currency:'THB',effectiveDate:'2026-09-01',currencyPerUsd:'36',note:'Uncommitted actual approver quote'}},command);
      await expect(run()).rejects.toMatchObject({code:kind==='account'?'COMMERCE_POSTING_SOURCE_CHANGED':kind==='period'?'PACKAGE_CAPABILITY_CHANGED':'QUEUED_AUTHORITY_CHANGED'});
      expect(await db.prepare(`SELECT is_called FROM ${fault}`).first('is_called')).toBe(true);
      expect(await image()).toEqual(before);expect(await postingCommandImage(command)).toEqual([[],[],[]]);
    }finally{await db.exec(`DROP TRIGGER ${fault} ON command_receipts;DROP FUNCTION ${fault}();DROP SEQUENCE ${fault}`);}
  }
  expect(await z.counts()).toEqual([1,0,0,0,0,0,0,0]);
});

it('zero-ledger Supply sees normal period and quote writers before prerequisite snapshots without masked retries',async()=>{
  const z=await zeroLedgerSupplyCompany();await z.purchase();
  const api=await import('@erpx/finance-server/public/supply-posting-prerequisites'),{createPeriod}=await import('@erpx/finance-server/public/finance'),{confirmManualRate}=await import('@erpx/finance-server/public/company-money'),{measureReads}=await import('@erpx/platform-runtime-server/public/runtime/read-metrics');
  for(const kind of ['period','rate'] as const){
    const context=await zeroSupplyEnvelope(z.reviewer),command=key(),fault=`zero_source_writer_${key().replaceAll('-','')}`;
    await db.exec(`CREATE SEQUENCE ${fault};CREATE FUNCTION ${fault}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('${fault}');PERFORM pg_sleep(0.5);RETURN NEW;END $$;CREATE TRIGGER ${fault} AFTER INSERT ON command_receipts FOR EACH ROW WHEN(NEW.command_id='${command}') EXECUTE FUNCTION ${fault}()`);
    try{
      const measured=await measureReads(async()=>{
        const writer=kind==='period'?createPeriod(z.reviewer,{name:'Normal first period writer',startDate:'2026-01-01',endDate:'2026-12-31'},command):confirmManualRate(z.manager,{currency:'THB',effectiveDate:'2026-09-01',currencyPerUsd:'36',note:'Normal actual approver quote writer'},command);
        let staged=false;
        for(let i=0;i<100;i++){staged=!!await db.prepare(`SELECT is_called FROM ${fault}`).first('is_called');if(staged)break;await new Promise(resolve=>setTimeout(resolve,10));}
        expect(staged).toBe(true);
        await expect(api.createSupplyPostingChart(z.reviewer,{...context,input:{name:'Captured before the original normal writer',baseCurrency:'THB',accountingBasis:'IFRS'}},key())).rejects.toMatchObject({code:'COMMERCE_POSTING_CONTEXT_CHANGED'});
        await writer;
      });
      expect({deadlockFailures:measured.metrics.deadlockFailures??0,serializationFailures:measured.metrics.serializationFailures??0,transactionRetries:measured.metrics.transactionRetries??0}).toEqual({deadlockFailures:0,serializationFailures:0,transactionRetries:0});
    }finally{await db.exec(`DROP TRIGGER ${fault} ON command_receipts;DROP FUNCTION ${fault}();DROP SEQUENCE ${fault}`);}
  }
  expect(await z.counts()).toEqual([0,0,1,1,0,0,0,0]);
});

