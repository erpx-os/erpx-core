import {describe,expect,test} from "vitest";
import {createAssetApplication,type AssetPorts} from "@erpx/marketing-server/application/asset";
import {formRequiresConsent} from "@erpx/marketing-server/domain/asset";
import {createMarketingApplication,type MarketingRepository,type MarketingMutation} from "@erpx/marketing-server/application/marketing";
import {createMarketingCampaignApplication} from "@erpx/marketing-server/application/campaigns";
import {createMarketingPresentationApplication} from "@erpx/marketing-server/application/public-form";
type MarketingPresentationPorts = Parameters<typeof createMarketingPresentationApplication>[0];

type Command=Parameters<AssetPorts["persist"]>[0];
function fixture(){const commands:Command[]=[],calls:string[]=[];const ports={clock:{now:()=>42},branchId:"actor-branch" as string|null,departmentId:"actor-department" as string|null,companyScope:true,async authorize(){calls.push("authorize");},validatePresentation(){calls.push("presentation");},async replay():Promise<{id:string;version:number;status:string}|null>{calls.push("replay");return null;},async persist(command:Command):Promise<{id:string;version:number;status:string}>{commands.push(command);return {id:command.id,version:1,status:"draft"};}};return {ports,calls,commands};}

describe("remaining business owners use semantic ports",()=>{
 // Field agreement scope/input-normalization/receipt-identity and date-range
 // validation now execute through native agreement create/activate/review
 // commands (service-only, no-charge and startup native cases); the TS
 // agreement application is retired with its producer. Customer Authority
 // duplicate requests now run through the native owner (`customer_duplicate`
 // request cases), so only the retained semantic ports below remain.
 test("Operations queue policy is Rust-owned (operations_commands queue_policy)",async()=>{
  const {readFileSync,existsSync}=await import("node:fs");
  const rs=readFileSync(new URL('../../../modules/operations/server/src/application/operations_commands.rs',import.meta.url),'utf8');
  expect(rs).toContain('queue_policy_record_id');
  expect(rs).toContain('operations.policy.draft');
  expect(existsSync(new URL('../../../modules/operations/server/src/application/queue-policy.ts',import.meta.url))).toBe(false);
 });
 test("Marketing validates presentation then explicit consent before replay",async()=>{
  const f=fixture(),input={kind:"form",name:"Contact form",configuration:{consentRequired:false},preview:{}};
  await expect(createAssetApplication(f.ports)(input,"key")).rejects.toMatchObject({code:"MARKETING_CONSENT_REQUIRED"});expect(f.calls).toEqual(["authorize","presentation"]);
  await createAssetApplication(f.ports)({...input,configuration:{consentRequired:true}},"key");expect(f.commands[0]).toMatchObject({id:"marketing-form-key",operation:"marketing.asset.create",now:42,result:{status:"draft",version:1}});
  expect(formRequiresConsent('{"consentRequired":true}')).toBe(true);expect(formRequiresConsent("invalid")).toBe(false);expect(formRequiresConsent({consentRequired:"true"})).toBe(false);
 });
});

describe("Maintenance wall-clock recurrence is Rust-owned",()=>{
 test("retires the TS recurrence module; the Rust recurrence port owns DST resolution",()=>{
  const ts=readFileSync(new URL('../../../modules/maintenance/server/src/domain/recurrence.ts',import.meta.url),'utf8');
  expect(ts.trim()).toBe('export {};');
  expect(ts).not.toContain('nextOccurrence');
  const rs=readFileSync(new URL('../../../modules/maintenance/server/src/domain/recurrence.rs',import.meta.url),'utf8');
  expect(rs).toContain('pub struct NextOccurrence');
 });
});

function marketingFixture(overrides:Partial<MarketingRepository<string>>={}){
 const calls:string[]=[],mutations:MarketingMutation<string>[]=[];
 const repository:MarketingRepository<string>={
  async assets(){return [];},async candidates(){return [];},async branches(){return [];},async campaignSummary(){return [];},async campaigns(){return [];},async costSources(){return [];},
  async formReadiness(){return {ready:true,blockers:[],content:null,media:null};},async publications(){return [];},async sourceForm(){return null;},async preparePresentation(){return "presentation";},
  async asset(){return null;},async candidate(){return null;},async detail(){return null;},async history(){return [];},async workRows(){return [];},async evidence(){return null;},
  async replay(){return null;},async createCRMLead(){throw new Error("unexpected CRM handoff");},async commit(mutation,result){mutations.push(mutation);return result;},...overrides,
 };
 repository.transaction??=async action=>action(repository);
 const ports={actorId:"reviewer",clock:{now:()=>Date.UTC(2026,9,6)},canRead:true,canLinkCost:false,publicationsReadable:false,authorize(write?:boolean){calls.push(write?"write":"read");},async repository(){return repository;}};
 return {repository,ports,calls,mutations,app:createMarketingApplication(ports)};
}
const marketingCandidate={formId:"form",formVersion:2,branchId:"branch",contactName:"Prospective customer",contactDetail:"customer@example.com",consentEvidence:"Customer accepted the published notice",attribution:{campaignId:"campaign"},brief:"Please review the requested service"};
const candidateRow={id:"candidate",version:1,status:"pending",created_by:"creator",branch_id:"branch",contact_name:"Prospective customer",contact_detail:"customer@example.com",form_id:"form",form_version:2,attribution_json:'{"campaignId":"campaign"}',brief:"Please review the requested service"};

describe("Marketing owner application ports",()=>{
 test("workspace omits foreign expense and public creative projections when the facts deny access",async()=>{
  const f=marketingFixture({async assets(){return [{id:"content",kind:"content",status:"active",configuration_json:"{}"},{id:"form",kind:"form",status:"draft",configuration_json:"{}"}];},async costSources(){throw new Error("expense projection denied");},async publications(){throw new Error("creative projection denied");}});
  expect(await f.app.workspace()).toMatchObject({canLinkCost:false,costSources:[],contentPublications:[],formReadiness:[{id:"form",ready:true}]});
  expect(f.calls).toEqual(["read"]);
 });
 test("candidate receipt replay survives a retired source form and a newer candidate version",async()=>{
  const f=marketingFixture({async replay<Result>(){return {id:"saved",status:"pending",version:1} as Result;},async sourceForm(){throw new Error("retired form must not be read");},async candidate(){return {...candidateRow,version:9};}});
  expect(await f.app.createCandidate(marketingCandidate,"saved-key")).toEqual({id:"saved",status:"pending",version:1});
  expect(await f.app.change("candidate","candidate",{action:"handoff",expectedVersion:1,reason:"Consent independently reviewed"},"saved-key")).toEqual({id:"saved",status:"pending",version:1});
  expect(f.mutations).toEqual([]);
 });
 test("asset independent review remains a prerequisite before a receipt can be returned",async()=>{
  const f=marketingFixture({async asset(){return {kind:"content",status:"draft",version:1,created_by:"reviewer"};},async replay(){throw new Error("receipt must not precede independent review");}});
  await expect(f.app.change("asset","content",{action:"activate",expectedVersion:1,reason:"Approve this content"},"key")).rejects.toMatchObject({status:409,message:"Independent review is required."});
  expect(f.mutations).toEqual([]);
 });
 test("handoff binds CRM creation and the Marketing commit to the same supplied transaction",async()=>{
  const f=marketingFixture();const effects:string[]=[];
  const transaction:MarketingRepository<string>={...f.repository,
   async candidate(_id,lock){expect(lock).toBe(true);return candidateRow;},
   async createCRMLead(raw,key){expect(key).toBe("handoff-key-crm");expect(raw).toMatchObject({branchId:"branch",sourceKind:"form",sourceId:"candidate",campaignId:"campaign",dueDate:"2026-10-13"});effects.push("crm");return {id:"crm-lead"};},
   async commit(mutation,result){expect(mutation).toMatchObject({action:"handoff",operation:"marketing.candidate.handoff",crm:{id:"crm-lead"},now:Date.UTC(2026,9,6)});effects.push("marketing");return result;},
  };
  f.repository.transaction=async action=>{effects.push("begin");const result=await action(transaction);effects.push("commit");return result;};
  expect(await f.app.change("candidate","candidate",{action:"handoff",expectedVersion:1,reason:"Consent independently reviewed"},"handoff-key")).toEqual({id:"candidate",status:"handed_off",version:2,crmLeadId:"crm-lead"});
  expect(effects).toEqual(["begin","crm","marketing","commit"]);expect(f.mutations).toEqual([]);
 });
 test("a late Marketing failure leaves no committed handoff effects in the transaction port",async()=>{
  const f=marketingFixture();const durable:string[]=[],pending:string[]=[];
  const transaction:MarketingRepository<string>={...f.repository,async candidate(){return candidateRow;},async createCRMLead(){pending.push("crm-lead");return {id:"crm-lead"};},async commit(){throw new Error("late rollback");}};
  f.repository.transaction=async action=>{try{const result=await action(transaction);durable.push(...pending);return result;}finally{pending.length=0;}};
  await expect(f.app.change("candidate","candidate",{action:"handoff",expectedVersion:1,reason:"Consent independently reviewed"},"key")).rejects.toThrow("late rollback");
  expect(durable).toEqual([]);expect(pending).toEqual([]);
 });
 test("handoff fails before creating CRM data when a transaction port is unavailable",async()=>{
  const f=marketingFixture();delete f.repository.transaction;
  await expect(f.app.change("candidate","candidate",{action:"handoff",expectedVersion:1,reason:"Consent independently reviewed"},"key")).rejects.toMatchObject({status:503,code:"MARKETING_TRANSACTION_REQUIRED"});
  expect(f.mutations).toEqual([]);
 });
 test("campaign cost linking requires Finance access before receipt replay",async()=>{
  const calls:string[]=[];const app=createMarketingCampaignApplication({clock:{now(){throw new Error("replay must not read the clock");}},authorize(){calls.push("marketing");},authorizeFinance(){calls.push("finance");throw new Error("finance revoked");},async campaigns(){return [];},async costSources(){return [];},async replay<Result>(){calls.push("receipt");return {id:"saved"} as Result;},async commit(){throw new Error("no commit");}});
  await expect(app.change({action:"link-cost",campaignId:"campaign",journalLineId:"line",evidence:"Approved expense allocation"},"key")).rejects.toThrow("finance revoked");
  expect(calls).toEqual(["marketing","finance"]);
 });
});

describe("Marketing public form projection",()=>{
 test("missing exact content and creative revisions produce blockers without exposing the form",async()=>{
  const configuration={consentRequired:true,contentAssetId:"content",contentVersion:2,mediaPublicationId:"creative"};
  const ports:MarketingPresentationPorts={async content(company,refs){expect(company).toBe("company");expect(refs).toMatchObject({contentAssetId:"content",contentVersion:2});return null;},async media(){return null;},async form(){return {id:"form",company_id:"company",name:"Contact us",version:1,preview_json:"{}",configuration_json:JSON.stringify(configuration)};}};
  const app=createMarketingPresentationApplication(ports);
  expect(await app.readiness("company",configuration)).toEqual({ready:false,blockers:["reviewed_content_unavailable","approved_creative_unavailable"],content:null,media:null});
  await expect(app.load("form")).rejects.toMatchObject({status:404,code:"FORM_NOT_READY"});
 });
 test("valid projection returns only typed preview fields and explicit consent is still required",async()=>{
  const configuration={consentRequired:true,contentAssetId:"content",contentVersion:2,mediaPublicationId:"creative"};
  const ports:MarketingPresentationPorts={async content(){return {id:"content",version:2,preview_json:'{"headline":"Reviewed headline","summary":42,"internal":"private"}'};},async media(){return {id:"creative",alt_text:"Public image",revision:3,derivative_media_type:"image/webp"};},async form(){return {id:"form",company_id:"company",name:"Contact us",version:1,preview_json:"{}",configuration_json:JSON.stringify(configuration)};}};
  const app=createMarketingPresentationApplication(ports);
  expect((await app.load("form")).presentation).toEqual({ready:true,blockers:[],content:{id:"content",version:2,headline:"Reviewed headline",summary:null},media:{id:"creative",altText:"Public image",revision:3,mediaType:"image/webp"}});
  ports.form=async()=>({id:"form",company_id:"company",name:"Contact us",version:1,preview_json:"{}",configuration_json:'{"consentRequired":false}'});
  await expect(app.load("form")).rejects.toMatchObject({code:"FORM_NOT_FOUND"});
 });
});

import {existsSync,readFileSync} from 'node:fs';
describe('Public Marketing submission TS application is retired (native owner)',()=>{
 test('application and adapter public-submission modules are deleted; the native public-submission route owns submission',()=>{
  expect(existsSync(new URL('../../../modules/marketing/server/src/application/public-submission.ts',import.meta.url))).toBe(false);
  expect(existsSync(new URL('../../../modules/marketing/server/src/adapters/public-submission.ts',import.meta.url))).toBe(false);
 });
});
