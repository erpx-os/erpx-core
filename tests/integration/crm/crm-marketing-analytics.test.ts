import {seedCommerceFulfillment} from "../../support/helpers/commerce-fulfillment-seed";
import {afterEach,beforeAll,beforeEach,expect,it,vi} from 'vitest';
import {applyMigrations,env} from "../../support/runtime-env";
import {expenseDb as db,expenseFixture,fixtureNativeContext,key} from "../../support/helpers/expense-fixture";
import {withSessionActor} from "../../support/helpers/native-session-actor";
import {builtInPermissions} from "@erpx/platform-contracts/permissions";
import {saveMaster,saveOrder,orderSchema,transitionOrder,invoiceFulfillment} from '@erpx/commerce-server/public/commerce';
import {getOrder} from '@erpx/commerce-server/public/commerce-order-read';
import {assignFlowPrimary,resolveFlow} from '@erpx/workflow-server/public/flow-routing';
import {withFinanceFlowAssignment} from "@erpx/finance-server/public/document-purchases";
import {postInvoice} from '@erpx/finance-server/public/finance';
import {seedFinanceJournal} from '../../support/helpers/finance-journal-seed';
import {bookRuleSchema,prepareBookRule,decideBookRule} from "@erpx/finance-server/public/finance-books";
import {createCRMLead as createCRMLeadNative,changeCRMOpportunity as changeCRMOpportunityNative,getCRMLead} from "@erpx/crm-server/public/crm";
const createCRMLead=withSessionActor(createCRMLeadNative),changeCRMOpportunity=withSessionActor(changeCRMOpportunityNative);
import {changeCRMIdentity as changeCRMIdentityNative,crmIdentities} from "@erpx/crm-server/public/crm-identities";
const changeCRMIdentity=withSessionActor(changeCRMIdentityNative);
import {linkNativeQuote,qualifyNativeLead,winNativePmsLead} from "./crm-lead-command-oracle";
import {marketingCostSources} from "@erpx/marketing-server/adapters/campaigns";
import {createMarketingAsset as createMarketingAssetNative,createMarketingCandidate as createMarketingCandidateNative,changeMarketing as changeMarketingNative} from "@erpx/marketing-server/public/marketing";
const createMarketingAsset=withSessionActor(createMarketingAssetNative),createMarketingCandidate=withSessionActor(createMarketingCandidateNative),changeMarketing=withSessionActor(changeMarketingNative);
import {crmAnalytics,marketingAnalytics,analyticsOptions} from "@erpx/crm-server/public/crm-marketing-report";
vi.mock("@erpx/platform-runtime-server/adapters/runtime",()=>({holdingResources:async()=>({write:env.H001_DB,files:env.H001_FILES}),runtimeEnv:async()=>env}));
vi.mock('next/headers',()=>({headers:async()=>{const g=globalThis as {__erpxNativeSessionAls?:{getStore():Headers|undefined}};const holder=g.__erpxNativeSessionAls?.getStore();if(!holder)throw new Error('headers() was called outside a request scope');return holder;}}));
let f:Awaited<ReturnType<typeof expenseFixture>>;
const date='2026-09-25',range={from:'2026-09-01',to:'2026-09-30'};
// Native-seeding oracles: the deleted TypeScript qualify/win-pms writers are
// replaced by rows matching modules/crm/server/src/adapters/leads_native.rs.
// Authority, purchase and Workflow coverage lives in the Rust CRM suites.
const qualify=(leadId:string,customerId:string,expectedValue:string,reason:string,actor:typeof f.owner=f.owner)=>qualifyNativeLead(db,{key:key(),leadId,customerId,expectedVersion:1,expectedValue,closeDate:date,reason,scope:{companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId,actorId:actor.userId}});
const winPms=(leadId:string,reservationId:string,propertyId:string,reason:string)=>winNativePmsLead(db,{key:key(),leadId,reservationId,propertyId,expectedVersion:1,leadVersion:2,reason,scope:{companyId:f.owner.companyId,branchId:f.owner.branchId,departmentId:f.owner.departmentId,actorId:f.owner.userId}});
beforeAll(async()=>{
 const lane40Source=process.env.ERPX_NATIVE_MARKETING_READ_CONFIG;
 if(lane40Source){
  const parsed=JSON.parse(lane40Source) as {holdings:{companyId?:string;host?:string;origin?:string}[]};
  const seen=new Set<string>();
  for(const holding of parsed.holdings)holding.host??=holding.origin?new URL(holding.origin).host:holding.host;
  parsed.holdings=parsed.holdings.filter(holding=>{if(holding.companyId===undefined)return true;if(seen.has(holding.companyId))return false;seen.add(holding.companyId);return true;});
  process.env.ERPX_NATIVE_MARKETING_LANE40_CONFIG=JSON.stringify(parsed);
 }
 await applyMigrations(db,env.STAFF_TEST_MIGRATIONS);
});
// Fixture event timestamps belong to the fixed September reporting window.
beforeEach(async()=>{vi.setSystemTime(new Date('2026-09-25T09:00:00Z'));f=await expenseFixture();f.tie.role='holding_owner';f.tie.branchId=null;f.tie.departmentId=null;f.tie.assignmentId=await f.grant(f.tie,'holding_owner');});
afterEach(()=>{vi.useRealTimers();vi.unstubAllEnvs();});
it('keeps a confirmed PMS win after cancellation and only counts posted journal revenue',async()=>{
 const campaign={id:key()};await db.prepare('INSERT INTO marketing_campaigns(id,company_id,code,name,created_by,created_at) VALUES(?,?,?,?,?,?)').bind(campaign.id,f.owner.companyId,`HOTEL_${key().slice(0,8)}`,'Hotel campaign',f.owner.userId,Date.now()).run();
 const customer=String((await saveMaster(f.owner,'parties',null,{kind:'customer',code:key(),name:'Hotel customer'},key())).id);
 const leadId=String((await createCRMLead(f.owner,{branchId:f.branch,title:'Hotel inquiry',contactName:'Test guest',contactDetail:'Staff-recorded phone number',source:'Direct inquiry',brief:'Guest needs a room.',dueDate:date,campaignId:campaign.id},key())).id),lead=await getCRMLead(f.owner,leadId);
 await changeCRMIdentity(f.tie,{action:'link-finance',accountId:lead.account_id,customerId:customer,expectedVersion:1,evidence:'Independent customer record review'},key());
 await qualify(leadId,customer,'50','Room requirement confirmed');
 const property=key(),guest=key(),reservation=key(),stay=key(),guestAccount=key(),entry=key(),now=Date.now();
 await db.prepare("INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,created_by,updated_at) VALUES(?,?,?,?,?,'open','{}',?,?)").bind(property,f.company,f.branch,'Hotel',date,f.owner.userId,now).run();
 for(const [id,kind,data] of [[guest,'guest',{name:'Test guest'}],[reservation,'reservation',{number:'PMS-TEST',guestId:guest,state:'confirmed',campaignCode:''}],[stay,'stay',{reservationId:reservation,guestId:guest,prices:[{net:5000}]}],[guestAccount,'guest_account',{reservationId:reservation,guestId:guest}],[entry,'entry',{guestAccountId:guestAccount,kind:'charge'}]] as const)
  await db.prepare('INSERT INTO pms_records(id,property_id,kind,data_json,updated_at) VALUES(?,?,?,?,?)').bind(id,property,kind,JSON.stringify(data),now).run();
 await changeCRMIdentity(f.tie,{action:'link-guest',sharingEvidence:'Mock guest authorized hotel service history sharing',contactId:lead.contact_id,guestId:guest,propertyId:property,evidence:'Reviewed the guest booking identity'},key());
 await winPms(leadId,reservation,property,'Confirmed hotel reservation');
 expect(await getCRMLead(f.owner,leadId)).toMatchObject({stage:'won',win_source:'pms',expected_minor:5000});
 const before=await crmAnalytics(f.owner,range);expect(before.metrics.find(m=>m.id==='recognized')?.value).toBe(0);
 await db.transaction(async tx=>{await tx.prepare("SELECT set_config('erpx.pms_write','on',true)").first();await tx.prepare("UPDATE pms_records SET data_json=jsonb_set(data_json::jsonb,'{state}','\"cancelled\"')::text WHERE id=?").bind(reservation).run();});
 const after=await crmAnalytics(f.owner,range);expect(after.metrics.find(m=>m.id==='won')?.value).toBe(1);expect(after.outcomes[0]?.currentSourceState).toBe('cancelled');
 expect(after.transitions.find(t=>t.action==='qualify')?.count).toBe(1);
 expect(after.transitions.find(t=>t.action==='win-pms')?.count).toBe(1);
 expect(after.transitions.find(t=>t.action==='opportunity-win-pms')).toBeUndefined();
 await db.transaction(async tx=>{await tx.prepare("SELECT set_config('erpx.pms_write','on',true)").first();await tx.prepare("UPDATE pms_records SET data_json=jsonb_set(data_json::jsonb,'{state}','\"no_show\"')::text WHERE id=?").bind(reservation).run();});
 const noShow=await crmAnalytics(f.owner,range);expect(noShow.metrics.find(m=>m.id==='won')?.value).toBe(1);expect(noShow.outcomes[0]?.currentSourceState).toBe('no_show');
 const revenueAccount=key(),assetAccount=key(),journal=key();
 for(const [id,category] of [[revenueAccount,'revenue'],[assetAccount,'asset']])await db.prepare('INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?)').bind(id,f.chart,f.company,key(),category,category,now,now).run();
 await db.transaction(async tx=>{await tx.prepare("SELECT set_config('erpx.pms_write','on',true)").first();
  await tx.prepare("INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,source_id,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES(?,?,?,?,? ,?,'THB','pms',?,'posted',?,?,?,?,?)").bind(journal,f.company,f.chart,f.period,key(),date,entry,f.owner.userId,f.owner.userId,now,now,now).run();
  await tx.prepare('INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES(?,?,?,0,5000,0,5000,0),(?,?,?,5000,0,5000,0,1)').bind(key(),journal,revenueAccount,key(),journal,assetAccount).run();
  await tx.prepare('INSERT INTO pms_postings(id,property_id,source_key,record_id,journal_id,business_date) VALUES(?,?,?,?,?,?)').bind(key(),property,key(),entry,journal,date).run();});
 const posted=await crmAnalytics(f.owner,range);expect(posted.metrics.find(m=>m.id==='recognized')?.value).toBe(5000);
 const marketing=await marketingAnalytics({...f.owner,modules:['marketing']},range);expect(marketing.metrics.find(m=>m.id==='received')?.value).toBe(0);
 vi.stubEnv('ERPX_COMMERCE_PACKAGE_ENFORCEMENT','enforced');vi.stubEnv('ERPX_FINANCE_PACKAGE_ENFORCEMENT','enforced');vi.stubEnv('ERPX_PMS_PACKAGE_ENFORCEMENT','enforced');await reportPackage('sales');await reportPackage('pms');
 const purchased=await crmAnalytics(f.owner,range);expect(purchased.access).toMatchObject({hotel:true,hotelRevenue:true});expect(purchased.outcomes[0]).toMatchObject({sourceId:reservation,currentSourceState:'no_show',sourceAvailable:true});expect(purchased.metrics.find(metric=>metric.id==='recognized')?.value).toBe(5000);
 const sharing=await db.prepare('SELECT id,version FROM crm_guest_links WHERE company_id=? AND contact_id=? AND property_id=? AND guest_id=?').bind(f.company,lead.contact_id,property,guest).first<{id:string;version:number}>();if(!sharing)throw Error('Actual reviewed Hotel sharing source missing');await changeCRMIdentity(f.tie,{action:'guest-sharing',linkId:sharing.id,expectedVersion:sharing.version,state:'revoked',evidence:'Guest withdrew private Hotel service-history consent'},key());
 const withdrawn=await crmAnalytics(f.owner,range);expect(withdrawn.outcomes[0]).toMatchObject({sourceId:'',currentSourceState:'Restricted',sourceAvailable:false});expect(withdrawn.metrics.find(metric=>metric.id==='repeat')?.value).toBeNull();expect(withdrawn.metrics.find(metric=>metric.id==='won')?.value).toBe(1);expect(withdrawn.metrics.find(metric=>metric.id==='recognized')?.value).toBe(5000);expect(JSON.stringify(withdrawn.outcomes)).not.toContain(reservation);
 await reportPackage('sales','draining');await reportPackage('pms','draining');expect((await crmAnalytics(f.owner,range)).metrics.find(metric=>metric.id==='recognized')?.value).toBe(5000);

});
it('counts repeat hotel guests only after two linked stays have checked in',async()=>{
 const customer=String((await saveMaster(f.owner,'parties',null,{kind:'customer',code:key(),name:'Returning guest'},key())).id);
 const property=key(),guest=key(),now=Date.now();
 await db.prepare("INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,created_by,updated_at) VALUES(?,?,?,?,?,'open','{}',?,?)").bind(property,f.company,f.branch,'Repeat hotel',date,f.owner.userId,now).run();
 await db.prepare('INSERT INTO pms_records(id,property_id,kind,data_json,updated_at) VALUES(?,?,?,?,?)').bind(guest,property,'guest',JSON.stringify({name:'Returning guest'}),now).run();
 let accountId='',contactId='';
 const stays:string[]=[];
 for(let i=0;i<2;i++){
  const leadId=String((await createCRMLead(f.owner,{branchId:f.branch,title:`Stay inquiry ${i}`,contactName:'Returning guest',contactDetail:'Staff-recorded phone number',source:'Direct',brief:'Guest needs a room.',dueDate:date,...(accountId?{accountId,contactId}:{})},key())).id),lead=await getCRMLead(f.owner,leadId);
  if(!accountId){accountId=String(lead.account_id);contactId=String(lead.contact_id);await changeCRMIdentity(f.tie,{action:'link-finance',accountId,customerId:customer,expectedVersion:1,evidence:'Independent customer review'},key());await changeCRMIdentity(f.tie,{action:'link-guest',sharingEvidence:'Mock guest authorized hotel service history sharing',contactId,guestId:guest,propertyId:property,evidence:'Reviewed PMS guest identity'},key());}
  await qualify(leadId,customer,'50','Room requirement confirmed');
  const reservation=key(),stay=key();stays.push(stay);
  for(const [id,kind,data] of [[reservation,'reservation',{guestId:guest,state:'confirmed'}],[stay,'stay',{reservationId:reservation,guestId:guest,state:'reserved',prices:[{net:5000}]}]] as const)
   await db.prepare('INSERT INTO pms_records(id,property_id,kind,data_json,updated_at) VALUES(?,?,?,?,?)').bind(id,property,kind,JSON.stringify(data),now).run();
  await winPms(leadId,reservation,property,'Confirmed reservation');
 }
 expect((await crmAnalytics(f.owner,range)).metrics.find(m=>m.id==='repeat')?.value).toBe(0);
 await db.transaction(async tx=>{await tx.prepare("SELECT set_config('erpx.pms_write','on',true)").first();for(const stay of stays)await tx.prepare("UPDATE pms_records SET data_json=jsonb_set(data_json::jsonb,'{state}','\"in_house\"')::text WHERE id=?").bind(stay).run();});
 expect((await crmAnalytics(f.owner,range)).metrics.find(m=>m.id==='repeat')?.value).toBe(1);
 await db.transaction(async tx=>{await tx.prepare("SELECT set_config('erpx.pms_write','on',true)").first();await tx.prepare("UPDATE pms_records SET data_json=jsonb_set(data_json::jsonb,'{checkedInAt}',to_jsonb(?::bigint))::text WHERE id=?").bind(Date.parse('2026-08-01T00:00:00Z'),stays[0]).run();});
 expect((await crmAnalytics(f.owner,range)).metrics.find(m=>m.id==='repeat')?.value).toBe(1);
 await db.transaction(async tx=>{await tx.prepare("SELECT set_config('erpx.pms_write','on',true)").first();await tx.prepare("UPDATE pms_records SET data_json=jsonb_set(data_json::jsonb,'{checkedInAt}',to_jsonb(?::bigint))::text WHERE id=?").bind(Date.parse('2026-08-01T00:00:00Z'),stays[1]).run();});
 expect((await crmAnalytics(f.owner,range)).metrics.find(m=>m.id==='repeat')?.value).toBe(0);
});
it('reports first and last touch separately and leaves ROI empty without linked cost',async()=>{
 const creatorAssignment=f.owner.assignmentId,reviewerAssignment=f.tie.assignmentId;
 await db.prepare("UPDATE assignments SET modules_json=? WHERE id=?").bind(JSON.stringify(['marketing','crm']),creatorAssignment).run();
 await db.prepare("UPDATE assignments SET modules_json=? WHERE id=?").bind(JSON.stringify(['marketing','crm']),reviewerAssignment).run();
 const seededBranch=await db.prepare('SELECT slug,display_name FROM organization_nodes WHERE id=?').bind(f.branch).first<{slug:string;display_name:string}>();
 const creatorBase={...f.owner,branchId:f.branch,departmentId:f.department,assignmentId:creatorAssignment,modules:['marketing','crm'],iam:{permissions:builtInPermissions(f.owner.role).filter((permission)=>['records.read','records.write','finance.read','commerce.read','commerce.sales','commerce.approve'].includes(permission)),grantablePermissions:[],principalId:f.owner.userId,personId:null,roleRevision:1,identityVersion:1,hrAppointmentVersion:1,emergencyUntil:null,freshUntil:null}},reviewerBase={...f.tie,branchId:f.branch,departmentId:f.department,assignmentId:reviewerAssignment,modules:['marketing','crm'],iam:{permissions:builtInPermissions('holding_owner').filter((permission)=>['records.read','records.write','finance.read','commerce.read','commerce.sales','commerce.approve'].includes(permission)),grantablePermissions:[],principalId:f.tie.userId,personId:null,roleRevision:1,identityVersion:1,hrAppointmentVersion:1,emergencyUntil:null,freshUntil:null}};
 const creatorContext=await fixtureNativeContext(creatorBase as typeof f.owner),reviewerContext=await fixtureNativeContext(reviewerBase as typeof f.owner);
 if(creatorContext.context['x-erpx-context-assignment']!==creatorAssignment||reviewerContext.context['x-erpx-context-assignment']!==reviewerAssignment)throw Error('FIXTURE_WORKSPACE_SLUG_MISMATCH');
 if(!seededBranch)throw Error('Actual seeded branch organization node missing');
 const branchSlug=seededBranch.slug;
 const scope={...f.owner.scope,kind:'branch' as const,companyId:f.company,branchId:f.branch,branchSlug,branchName:seededBranch.display_name};
 const creator={...creatorBase,scope},reviewer={...reviewerBase,scope};
 await reportPackage('sales');await reportPackage('sales-marketing');
 const first={id:key()};await db.prepare('INSERT INTO marketing_campaigns(id,company_id,code,name,created_by,created_at) VALUES(?,?,?,?,?,?)').bind(first.id,creator.companyId,`FIRST_${key().slice(0,8)}`,'First touch',creator.userId,Date.now()).run();
 const last={id:key()};await db.prepare('INSERT INTO marketing_campaigns(id,company_id,code,name,created_by,created_at) VALUES(?,?,?,?,?,?)').bind(last.id,creator.companyId,`LAST_${key().slice(0,8)}`,'Last touch',creator.userId,Date.now()).run();
 const form=await createMarketingAsset(creator,{kind:'form',name:'Hotel inquiry form',configuration:{consentRequired:true},preview:{headline:'Contact us'}},key());
 await changeMarketing(reviewer,'asset',form.id,{action:'activate',expectedVersion:1,reason:'Reviewed consent requirements'},key());
 const candidate=await createMarketingCandidate(creator,{formId:form.id,formVersion:2,branchId:f.branch,contactName:'Guest inquiry',contactDetail:'A recorded phone contact',consentEvidence:'Consent recorded on the form',attribution:{campaignId:first.id,campaign:'First touch',source:'web'},brief:'Guest is considering a room.'},key());
 const handoff=await changeMarketing(reviewer,'candidate',candidate.id,{action:'handoff',expectedVersion:1,reason:'Reviewed consent and source',dueDate:date},key());if(typeof handoff.crmLeadId!=='string')throw new Error('CRM handoff did not create a lead');
 await db.prepare('INSERT INTO marketing_touches(id,company_id,lead_id,campaign_id,source,evidence,source_kind,source_id,occurred_at,created_by) VALUES(?,?,?,?,?,?,?,?,?,?)').bind(key(),f.company,handoff.crmLeadId,last.id,'hotel','Staff recorded later campaign code','pms',key(),Date.now()+1000,reviewer.userId).run();
 const before=await marketingAnalytics(creator,range);
 expect(before.firstTouch.find(x=>x.campaignId===first.id)).toMatchObject({leads:1,costMinor:null,roi:null});
 expect(before.lastTouch.find(x=>x.campaignId===last.id)).toMatchObject({leads:1,costMinor:null,roi:null});
 const lastCampaign=await marketingAnalytics(creator,{...range,campaignId:last.id});
 expect(lastCampaign.metrics.find(x=>x.id==='handed_off')?.value).toBe(1);
 expect(lastCampaign.lastTouch.find(x=>x.campaignId===last.id)?.leads).toBe(1);
 const lead=await getCRMLead(reviewer,handoff.crmLeadId);
 const customer=String((await saveMaster(creator,'parties',null,{kind:'customer',code:key(),name:'Marketing customer'},key())).id);
 await changeCRMIdentity(creator,{action:'link-finance',accountId:lead.account_id,customerId:customer,expectedVersion:1,evidence:'Reviewed the marketing prospect with Finance'},key());
 await qualify(handoff.crmLeadId,customer,'100','Marketing inquiry requirements confirmed',reviewer);
 expect((await marketingAnalytics(creator,range)).metrics.find(x=>x.id==='qualified')?.value).toBe(1);
 const expense=key(),asset=key(),journal=key(),line=key(),now=Date.now();
 for(const [id,category] of [[expense,'expense'],[asset,'asset']])await db.prepare('INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?)').bind(id,f.chart,f.company,key(),category,category,now,now).run();
 await db.prepare("INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,status,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,'THB','draft',?,?,?)").bind(journal,f.company,f.chart,f.period,key(),date,creator.userId,now,now).run();
 await db.prepare('INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES(?,?,?,1000,0,1000,0,0),(?,?,?,0,1000,0,1000,1)').bind(line,journal,expense,key(),journal,asset).run();
 await db.prepare("UPDATE finance_journals SET status='posted',posted_by=?,posted_at=? WHERE id=?").bind(reviewer.userId,now,journal).run();
 expect(await marketingCostSources(creator)).toContainEqual(expect.objectContaining({source_line_id:line,debit_minor:'1000',currency:'THB'}));
 await db.prepare('INSERT INTO marketing_campaign_costs(id,company_id,campaign_id,journal_line_id,evidence,reviewed_by,created_at) VALUES(?,?,?,?,?,?,?)').bind(key(),creator.companyId,first.id,line,'Posted Finance campaign invoice expense',creator.userId,now).run();
 expect((await marketingCostSources(creator)).some(source=>source.source_line_id===line)).toBe(false);
 const after=await marketingAnalytics(creator,range);
 expect(after.firstTouch.find(x=>x.campaignId===first.id)).toMatchObject({costMinor:1000,recognizedMinor:0,roi:-1});
 expect(after.lastTouch.find(x=>x.campaignId===last.id)).toMatchObject({costMinor:null,roi:null});
 const unattributed=await createMarketingCandidate(creator,{formId:form.id,formVersion:2,branchId:f.branch,contactName:'Unattributed guest',contactDetail:'A recorded phone contact',consentEvidence:'Consent recorded on the form',attribution:{source:'web'},brief:'A room inquiry with no campaign evidence'},key());
 await changeMarketing(reviewer,'candidate',unattributed.id,{action:'handoff',expectedVersion:1,reason:'Reviewed consent without campaign evidence',dueDate:date},key());
 const withUnknown=await marketingAnalytics(creator,range);expect(withUnknown.unattributed).toBe(1);expect(withUnknown.firstTouch.find(x=>x.campaignId===null)).toMatchObject({costMinor:null,roi:null});
 expect((await marketingAnalytics({...creator,companyId:'other'},range)).metrics.find(x=>x.id==='received')?.value).toBe(0);
});
it('uses the Thai business day for time-stamped lead cohorts',async()=>{
 const leadId=String((await createCRMLead(f.owner,{branchId:f.branch,title:'After-midnight Thai inquiry',contactName:'Test prospect',contactDetail:'Staff-recorded phone number',source:'Direct',brief:'Room inquiry after midnight.',dueDate:date},key())).id);
 await db.prepare('UPDATE crm_leads SET created_at=? WHERE id=?').bind(Date.parse('2026-09-24T18:00:00Z'),leadId).run();
 expect((await crmAnalytics(f.owner,{from:date,to:date})).metrics.find(m=>m.id==='received')?.value).toBe(1);
 expect((await crmAnalytics(f.owner,{from:'2026-09-24',to:'2026-09-24'})).metrics.find(m=>m.id==='received')?.value).toBe(0);
});

it('keeps hotel history private until authority is reviewed and hides it after withdrawal',async()=>{
 const leadId=String((await createCRMLead(f.owner,{branchId:f.branch,title:'Guest service inquiry',contactName:'Mock guest',contactDetail:'mock@example.test',source:'Hotel',brief:'Service history requested',dueDate:date},key())).id),lead=await getCRMLead(f.owner,leadId);
 const property=key(),guest=key(),reservation=key(),stay=key(),now=Date.now();
 await db.prepare("INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,created_by,updated_at) VALUES(?,?,?,?,?,'open','{}',?,?)").bind(property,f.company,f.branch,'Mock service hotel',date,f.owner.userId,now).run();
 for(const [id,kind,data] of [[guest,'guest',{name:'Mock guest'}],[reservation,'reservation',{guestId:guest,state:'confirmed'}],[stay,'stay',{reservationId:reservation,state:'checked_out',arrival:'2026-09-01',departure:'2026-09-03'}]] as const)await db.prepare('INSERT INTO pms_records(id,property_id,kind,data_json,updated_at) VALUES(?,?,?,?,?)').bind(id,property,kind,JSON.stringify(data),now).run();
 const command={action:'link-guest',contactId:lead.contact_id,guestId:guest,propertyId:property,evidence:'Independent identity check'};
 await expect(changeCRMIdentity(f.owner,command,key())).rejects.toThrow();
 const linkKey=key();await changeCRMIdentity(f.tie,command,linkKey);const linkId=`guest-link-${linkKey}`;
 const grantKey=key(),grant={action:'guest-sharing',linkId,expectedVersion:1,state:'granted',evidence:'Mock guest agreed to hotel service history sharing'};
 await changeCRMIdentity(f.tie,grant,grantKey);await changeCRMIdentity(f.tie,grant,grantKey);
 const otherBranch={...f.owner,branchId:'not-the-hotel-branch'};expect((await crmIdentities(otherBranch)).guestLinks).toHaveLength(0);
 await expect(changeCRMIdentity(otherBranch,{...grant,expectedVersion:2,state:'revoked'},key())).rejects.toThrow();
 await changeCRMIdentity(f.owner,{action:'guest-sharing',linkId,expectedVersion:2,state:'revoked',evidence:'Mock guest withdrew service history authority'},key());
 const events=(await db.prepare('SELECT state,version FROM crm_guest_sharing_events WHERE link_id=? ORDER BY version').bind(linkId).all<{state:string;version:number}>()).results;
 expect(events).toEqual([{state:'granted',version:2},{state:'revoked',version:3}]);
 await expect(db.prepare('DELETE FROM crm_guest_sharing_events WHERE link_id=?').bind(linkId).run()).rejects.toThrow('CRM_GUEST_SHARING_EVIDENCE_IMMUTABLE');
 expect((await db.prepare('SELECT evidence FROM crm_guest_links WHERE id=?').bind(linkId).first<{evidence:string}>())!.evidence).toBe('Independent identity check');
});
async function reportPackage(packageId:'sales'|'sales-marketing'|'pms'|'finance',state:'active'|'draining'='active'){
 const {packageGrantStore,readCompanyPackageGrants}=await import('@erpx/commercial-server/public/package-grants'),prior=(await readCompanyPackageGrants(db,f.company)).find(row=>row.packageId===packageId);return packageGrantStore(db,{authorize:async()=>({userId:'isolated-crm-report-provider'}),obligations:async()=>{throw Error('REPORT_FIXTURE_CANNOT_INACTIVATE');}}).apply({expectedVersion:prior?.version??0,idempotencyKey:key(),grant:{companyId:f.company,packageId,packageVersion:1,state,startsAt:0,endsAt:null,version:(prior?.version??0)+1,reason:'Isolated actual customer report source history',evidence:'test:crm-report-source'}});
}
it('keeps basic Sales-only CRM reporting while hiding unpurchased private campaign Hotel selectors and invalid native source rows',async()=>{
 const actor={...f.owner,modules:[]},lead=await createCRMLead(actor,{branchId:f.branch,title:'Actual purchased report prospect',contactName:'Synthetic report contact',contactDetail:'Declared synthetic source channel',source:'Staff direct source',brief:'Ordinary CRM reporting does not buy Marketing or Hotel',dueDate:date},key()),campaign={id:key()},property=key(),other=await expenseFixture(),foreign=await createCRMLead(other.owner,{branchId:other.branch,title:'Other Company report source',contactName:'Other Company contact',contactDetail:'Other declared source channel',source:'Staff source',brief:'This cannot supply the report contact lineage.',dueDate:date},key()),foreignRow=await getCRMLead(other.owner,String(foreign.id)),bad=key();
 await db.prepare('INSERT INTO marketing_campaigns(id,company_id,code,name,created_by,created_at) VALUES(?,?,?,?,?,?)').bind(campaign.id,f.owner.companyId,`PRIVATE_${key().slice(0,8)}`,'Private unpurchased campaign',f.owner.userId,Date.now()).run();
 await db.prepare("INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,created_by,updated_at) VALUES(?,?,?,?,?,'open','{}',?,?)").bind(property,f.company,f.branch,'Private unpurchased Hotel',date,actor.userId,Date.now()).run();await db.prepare("INSERT INTO crm_leads(id,company_id,branch_id,department_id,title,contact_name,contact_detail,source,brief,owner_id,due_date,created_by,created_at,updated_at,account_id,contact_id) SELECT ?,company_id,branch_id,department_id,'Invalid private report lead',contact_name,contact_detail,source,brief,owner_id,due_date,created_by,created_at,updated_at,account_id,? FROM crm_leads WHERE id=?").bind(bad,foreignRow.contact_id,lead.id).run();
 vi.stubEnv('ERPX_COMMERCE_PACKAGE_ENFORCEMENT','enforced');vi.stubEnv('ERPX_FINANCE_PACKAGE_ENFORCEMENT','enforced');await expect(crmAnalytics(actor,range)).rejects.toMatchObject({code:'REPORT_ACCESS_REQUIRED'});await expect(analyticsOptions(actor)).rejects.toMatchObject({code:'REPORT_ACCESS_REQUIRED'});await reportPackage('sales');const report=await crmAnalytics(actor,range),options=await analyticsOptions(actor);expect(report.metrics.find(metric=>metric.id==='received')?.value).toBe(1);expect(report.metrics.find(metric=>metric.id==='recognized')?.value).toBe(0);expect(report.access).toMatchObject({crm:true,marketing:false,hotel:false,salesRevenue:true,hotelRevenue:false,costs:false});expect(options.campaigns).toEqual([]);expect(options.properties).toEqual([]);expect(JSON.stringify({report,options})).not.toContain(bad);expect(JSON.stringify({report,options})).not.toContain(String(campaign.id));expect(JSON.stringify({report,options})).not.toContain(property);await expect(crmAnalytics(actor,{...range,campaignId:campaign.id})).rejects.toMatchObject({code:'REPORT_FILTER_UNAVAILABLE'});await expect(crmAnalytics(actor,{...range,propertyId:property})).rejects.toMatchObject({code:'REPORT_FILTER_UNAVAILABLE'});await expect(marketingAnalytics({...actor,modules:['marketing']},range)).rejects.toMatchObject({code:'REPORT_ACCESS_REQUIRED'});
 await reportPackage('sales','draining');expect((await crmAnalytics(actor,range)).metrics.find(metric=>metric.id==='received')?.value).toBe(1);await db.prepare('UPDATE assignments SET revoked_at=? WHERE id=?').bind(Date.now(),actor.assignmentId).run();await expect(crmAnalytics(actor,range)).rejects.toMatchObject({code:'REPORT_ACCESS_REQUIRED'});
});
it('retains actual Marketing submissions and completed handoffs for a records-only role without exposing private CRM outcomes or Finance costs',async()=>{
 const creator={...f.owner,branchId:f.branch,departmentId:f.department,modules:['marketing']},reviewer={...f.tie,branchId:f.branch,departmentId:f.department,modules:['marketing']},reader={...f.claimant,modules:['marketing']},form=await createMarketingAsset(creator,{kind:'form',name:'Owned consented reporting form',configuration:{consentRequired:true},preview:{}},key());await changeMarketing(reviewer,'asset',String(form.id),{action:'activate',expectedVersion:1,reason:'Independent original report form consent review'},key());
 const body={formId:form.id,formVersion:2,branchId:f.branch,contactName:'Synthetic owned Marketing contact',contactDetail:'Declared synthetic report channel',brief:'Own source counts do not expose private CRM or Finance',consentEvidence:'Explicit synthetic consent captured for this exact form',attribution:{}},candidate=await createMarketingCandidate(creator,body,key()),handoff=await changeMarketing(reviewer,'candidate',String(candidate.id),{action:'handoff',expectedVersion:1,dueDate:date,reason:'Independent original candidate review before reporting'},key());await createMarketingCandidate(creator,body,key());await db.prepare('UPDATE assignments SET modules_json=? WHERE id=?').bind(JSON.stringify(reader.modules),reader.assignmentId).run();vi.stubEnv('ERPX_COMMERCE_PACKAGE_ENFORCEMENT','enforced');await reportPackage('sales');await reportPackage('sales-marketing');const report=await marketingAnalytics(reader,range),options=await analyticsOptions(reader);expect(report.metrics.map(metric=>[metric.id,metric.value])).toEqual([['received',2],['pending',1],['handed_off',1],['qualified',null],['won',null]]);expect(report.access).toMatchObject({crm:false,marketing:true,hotel:false,costs:false});expect(report.firstTouch).toEqual([]);expect(report.unattributed).toBeNull();expect(options.owners).toEqual([]);expect(options.properties).toEqual([]);expect(JSON.stringify(report)).not.toContain(String(handoff.crmLeadId));await expect(crmAnalytics(reader,range)).rejects.toMatchObject({code:'REPORT_ACCESS_REQUIRED'});await db.prepare("UPDATE assignments SET modules_json='[\"crm\"]' WHERE id=?").bind(reader.assignmentId).run();await expect(marketingAnalytics(reader,range)).rejects.toMatchObject({code:'REPORT_ACCESS_REQUIRED'});
});

async function reportAssign(kind:'order'|'invoice'|'journal',id:string,stepKey:string,userId:string){const flow=await resolveFlow(db,f.owner,kind,id),input={stepKey,userId,reason:'Original independent customer reporting source responsibility',saveDefault:false,expectedVersion:flow.version,recordVersion:flow.recordVersion},command=key();if(kind==='order')await assignFlowPrimary(db,f.owner,kind,id,input,command);else await withFinanceFlowAssignment(f.owner,command,tx=>assignFlowPrimary(tx??db,f.owner,kind,id,input,command),{kind,id});}
it('reports actual Sales-only posted customer revenue once across reviewed books and excludes a posted caller source label',async()=>{
 const customer=String((await saveMaster(f.owner,'parties',null,{kind:'customer',code:key(),name:'Actual customer report invoice'},key())).id),product=String((await saveMaster(f.owner,'products',null,{sku:key(),name:'Completed customer reporting service',itemType:'service',price:'50'},key())).id),created=await createCRMLead(f.owner,{branchId:f.branch,title:'Independently approved service sale',contactName:'Synthetic customer report contact',contactDetail:'Declared synthetic source channel',source:'Staff direct source',brief:'Actual original quotation Sales service completion and posted invoice',dueDate:date},key()),leadId=String(created.id),lead=await getCRMLead(f.owner,leadId);await changeCRMIdentity(f.tie,{action:'link-finance',accountId:lead.account_id,customerId:customer,expectedVersion:1,evidence:'Independent original customer identity review'},key());await qualify(leadId,customer,'100','Original customer requirements confirmed');
 const warehouse=await saveMaster(f.owner,'warehouses',null,{branchId:f.branch,code:key(),name:'Original customer service branch'},key());const quote=await saveOrder(f.owner,null,orderSchema.parse({kind:'quote',partyId:customer,warehouseId:String(warehouse.id),orderDate:date,dueDate:date,lines:[{productId:product,quantity:'2',price:'50',taxBps:0}]}),key()),quoteId=String(quote.id);await transitionOrder(f.owner,quoteId,{action:'submit',expectedVersion:1},key());await transitionOrder(f.tie,quoteId,{action:'approve',expectedVersion:2},key());await linkNativeQuote(db,{leadId:leadId,quoteId,key:key(),reason:'Independently approved actual commercial terms',scope:{companyId:f.owner.companyId,branchId:f.owner.branchId,departmentId:f.owner.departmentId,actorId:f.owner.userId}});await reportAssign('order',quoteId,'confirmed',f.owner.userId);const converted=await transitionOrder(f.owner,quoteId,{action:'convert',expectedVersion:3},key()),salesId=String(converted.salesId);await transitionOrder(f.owner,salesId,{action:'submit',expectedVersion:1},key());await transitionOrder(f.tie,salesId,{action:'approve',expectedVersion:2},key());await changeCRMOpportunity(f.owner,leadId,{action:'win',expectedVersion:2,leadVersion:3,salesId,salesVersion:3,reason:'Actual original independently approved customer sale'},key());
 await reportAssign('order',salesId,'confirmed',f.owner.userId);const order=await getOrder(f.owner,salesId),completion=await seedCommerceFulfillment(db, f.owner,salesId,{completionMode:'service',expectedVersion:3,date,evidenceNote:'Customer confirmed this exact completed service',lines:[{lineId:String(order.lines[0].id),quantity:'2'}]},key());await reportAssign('order',salesId,'invoicing',f.owner.userId);const invoice=await invoiceFulfillment(f.owner,String(completion.fulfillmentId),{expectedVersion:1,date,dueDate:date},key()),invoiceId=String(invoice.invoiceId);
 const secondary=key();await db.prepare("INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES(?,?,?,'THB',?,1,1)").bind(secondary,f.company,'Original reviewed reporting secondary book',f.owner.userId).run();const mappings=[];for(const account of (await db.prepare('SELECT id FROM finance_accounts WHERE chart_id=? ORDER BY id').bind(f.chart).all<{id:string}>()).results){const target=key();await db.prepare('INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,control_kind,created_at,updated_at) SELECT ?,?,company_id,code,name,category,currency,is_control,control_kind,created_at,updated_at FROM finance_accounts WHERE id=?').bind(target,secondary,account.id).run();mappings.push({primaryAccountId:account.id,secondaryAccountId:target});}const rule=await prepareBookRule(f.owner,bookRuleSchema.parse({primaryChartId:f.chart,secondaryChartId:secondary,effectiveDate:'2026-09-01',openingPeriodId:f.period,reason:'Original reviewed customer reporting book mappings',mappings}),key());await decideBookRule(f.manager,String(rule.id),{expectedVersion:1,reason:'Independent review of exact account book mappings'},'approve',key());
 await reportAssign('invoice',invoiceId,'draft',f.manager.userId);await postInvoice(f.manager,invoiceId,{expectedVersion:1,periodId:f.period,entryDate:date},key());const journalId=String(await db.prepare('SELECT journal_id FROM finance_invoices WHERE id=?').bind(invoiceId).first('journal_id'));expect(await db.prepare('SELECT count(*) n FROM finance_book_postings WHERE primary_journal_id=?').bind(journalId).first('n')).toBe(1);
 const forged=await seedFinanceJournal(db,{companyId:f.company,chartId:f.chart,periodId:f.period,entryDate:date,currency:'THB',sourceType:'invoice',sourceId:invoiceId,memo:'Caller label is not the original customer invoice posting',key:key(),createdBy:f.owner.userId,status:'posted',lines:[{accountId:f.accounts.cash,debit:'900',credit:'0'},{accountId:f.accounts.revenue,debit:'0',credit:'900'}]});
 vi.stubEnv('ERPX_COMMERCE_PACKAGE_ENFORCEMENT','enforced');vi.stubEnv('ERPX_FINANCE_PACKAGE_ENFORCEMENT','enforced');await reportPackage('sales');const report=await crmAnalytics({...f.owner,modules:[]},range);expect(report.metrics.find(metric=>metric.id==='won')?.value).toBe(1);expect(report.metrics.find(metric=>metric.id==='recognized')).toMatchObject({value:10000,drilldown:[leadId]});expect(report.outcomes[0]).toMatchObject({sourceId:salesId,sourceAvailable:true});expect(report.access).toMatchObject({salesRevenue:true,costs:false,hotelRevenue:false});await reportPackage('sales','draining');expect((await crmAnalytics(f.owner,range)).metrics.find(metric=>metric.id==='recognized')?.value).toBe(10000);
});
