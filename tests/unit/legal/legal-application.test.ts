import type {DocumentStorage,DocumentProvider} from "@erpx/legal-server/application/documents";
import {readFile,readdir} from "node:fs/promises";
import {resolve} from "node:path";
import approvalContract from "../../../modules/legal/server/src/adapters/legal-approval-sources.json" with {type:"json"};
import runtimeContract from "../../../modules/legal/server/src/adapters/legal-runtime-gate-sources.json" with {type:"json"};
import accessContract from "../../../modules/legal/server/src/adapters/legal-access-sources.json" with {type:"json"};
import operationsContract from "../../../modules/legal/server/src/adapters/legal-operations-sources.json" with {type:"json"};
import recordContract from "../../../modules/legal/server/src/adapters/legal-record-sources.json" with {type:"json"};
import integrationsContract from "../../../modules/legal/server/src/adapters/legal-integrations-sources.json" with {type:"json"};
import serviceContract from "../../../modules/legal/server/src/adapters/legal-service-sources.json" with {type:"json"};
import purchasesContract from "../../../modules/legal/server/src/adapters/legal-purchases-sources.json" with {type:"json"};
import portalContract from "../../../modules/legal/server/src/adapters/legal-portal-purchases-sources.json" with {type:"json"};
import attachmentContract from "../../../modules/legal/server/src/adapters/legal-attachment-facts-sources.json" with {type:"json"};
import canonicalContract from "../../../modules/legal/server/src/adapters/legal-canonical-attachment-sources.json" with {type:"json"};
type LegalReferenceRepository=Parameters<typeof import("@erpx/legal-server/application/references").createLegalReferencesApplication>[0]["repository"];
type LegalDocumentRepository=Parameters<typeof import("@erpx/legal-server/application/documents").createLegalDocumentApplication>[0]["repository"];
type DocumentIntake=Parameters<typeof import("@erpx/legal-server/application/documents").createLegalDocumentApplication>[0]["fileIntake"];
type LegalRegisterRepository=Parameters<typeof import("@erpx/legal-server/application/service").createLegalRegisterApplication>[0]["repository"];
import { expect, it } from "vitest";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { createLegalAccessApplication } from "@erpx/legal-server/application/access";
type LegalAccessRepository=Parameters<typeof createLegalAccessApplication>[0]["repository"];
import { createLegalPeopleQuery } from "@erpx/legal-server/application/assignees";
import { createLegalEnrollmentAccess } from "@erpx/legal-server/application/enrollment";
import { createLegalInvitationWorker } from "@erpx/legal-server/application/invitations";
type LegalInvitationRepository=Parameters<typeof createLegalInvitationWorker>[0]["repository"];
import { readBoundedLegalBody } from "@erpx/legal-server/application/body";
import { createLegalRuntimeApplication } from "@erpx/legal-server/application/runtime-gate";
import { createLegalKnowledgeApplication } from "@erpx/legal-server/application/knowledge";
import { createLegalCitationQuery } from "@erpx/legal-server/application/citations";
import { validateLegalAiCitations, type LegalEvidenceSource } from "@erpx/legal-server/domain/knowledge";
import type { LegalItem } from "@erpx/legal-server/domain/model";
import { createNativeLegalClient, nativeLegalConfiguration, nativeLegalFailure, NativeLegalError, type NativeLegalPageContext } from "../../../modules/legal/ui/src/adapters/server/native-legal";
import { nativeLegalCitation, nativeLegalCommandSelected, nativeLegalCitationPageError } from "../../../modules/legal/ui/src/lib/native-legal";
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { ZodError } from 'zod';

function repository<T extends object>(operations: Partial<T>): T { return new Proxy(operations as T, { get(target, name) { if (name === "then") return undefined; if (name in target) return Reflect.get(target, name); return () => { throw new Error(`unexpected operation: ${String(name)}`); }; } }); }
const error = (_status: number, code: string) => Object.assign(new Error(code), {code});
const actor = { userId: "person", name: "Current person", companyId: "company", branchId: "branch", departmentId: "department", role: "legal_editor" } as WorkContext;
const item = { id: "item", kind: "contract", branch_id: "branch", department_id: "department" } as LegalItem;
const access = (source: LegalAccessRepository) => createLegalAccessApplication({ actor, repository: source, require: () => {}, error });

it("a missing visible Legal record cannot disclose its data or Company settings", async () => {
  await expect(access(repository<LegalAccessRepository>({ visible: async () => null })).access("missing")).rejects.toThrow("LEGAL_NOT_FOUND");
});
it("disabled Legal remains readable but blocks mutations before loading subtype data", async () => {
  const source = repository<LegalAccessRepository>({ visible: async () => item, enabled: async () => false, data: async () => ({ data: { terms: "retained" } }) });
  expect(await access(source).access(item.id)).toMatchObject({ data: { terms: "retained" } });
  await expect(access(source).access(item.id, "legal.edit")).rejects.toThrow("LEGAL_DISABLED");
});
it("an editor needs explicit record membership even with Company edit permission", async () => {
  const source = repository<LegalAccessRepository>({ visible: async () => item, enabled: async () => true, editor: async () => false });
  await expect(access(source).access(item.id, "legal.edit")).rejects.toThrow("LEGAL_EDITOR_REQUIRED");
});
it("a record outside the current Department cannot reveal eligible people", async () => {
  const application = createLegalPeopleQuery({ actor, require: () => {}, error, item: async () => ({ ...item, department_id: "other" }), activeUnit: async () => { throw new Error("unexpected unit read"); }, departmentInBranch: async () => false, people: async () => { throw new Error("unexpected people read"); } });
  await expect(application({ itemId: item.id })).rejects.toThrow("LEGAL_SCOPE");
});
it("reviewer selection requires approval eligibility and retains current actor label while deduplicating assignments", async () => {
  const application = createLegalPeopleQuery({ actor, require: () => {}, error, item: async () => item, activeUnit: async () => true, departmentInBranch: async () => true, people: async (_query, scope) => { expect(scope).toEqual({ branch: "branch", department: "department", permission: "legal.approve", itemId: "item" }); return [{ id: "person", name: "Stored person", role: "legal_editor" }, { id: "person", name: "Stored person", role: "legal_manager" }]; } });
  expect(await application({ purpose: "reviewer", itemId: "item" })).toEqual([{ id: "person", name: "Current person", role: "legal_manager" }]);
});
it("invalid enrollment tokens cannot resolve a Holding or consult the application clock", async () => {
  const application = createLegalEnrollmentAccess({ verify: async () => { throw new Error("invalid signature"); }, load: async () => { throw new Error("unexpected Holding"); }, clock: { now: () => { throw new Error("unexpected clock"); } }, error });
  await expect(application("tampered")).rejects.toThrow("LEGAL_INVITATION_UNAVAILABLE");
});
it("accepted or expired invitations never return the resolved Company resources", async () => {
  const application = createLegalEnrollmentAccess({ verify: async () => ({ slug: "holding", shareId: "share" }), load: async () => ({ resource: { marker: "private" }, share: async (id, now) => { expect([id, now]).toEqual(["share", 100]); return null; } }), clock: { now: () => 100 }, error });
  await expect(application("valid")).rejects.toThrow("LEGAL_INVITATION_UNAVAILABLE");
});
const job = { id: "job", share_id: "share", holding_slug: "holding", attempts: 6 };
const invitation = (source: LegalInvitationRepository, overrides: Partial<Parameters<typeof createLegalInvitationWorker>[0]> = {}) => createLegalInvitationWorker({ repository: source, clock: { now: () => 100 }, identifiers: { next: () => "lease" }, publicOrigin: "https://console.example.test", enrollmentEnabled: false, enrollmentToken: async () => { throw new Error("unexpected enrollment token"); }, send: async () => { throw new Error("unexpected delivery"); }, ...overrides });
it("a revoked or expired share cancels its claimed invitation before any delivery", async () => {
  const actions: string[] = [], source = repository<LegalInvitationRepository>({ recover: async () => {}, claim: async () => job, share: async () => null, cancel: async (id, token) => { expect([id, token]).toEqual(["job", "lease"]); actions.push("cancel"); } });
  await invitation(source)(); expect(actions).toEqual(["cancel"]);
});
it("the sixth failed invitation becomes terminal and keeps a bounded deterministic retry time", async () => {
  const source = repository<LegalInvitationRepository>({ recover: async () => {}, claim: async () => job, share: async () => ({ email: "external@example.test", expires_at: 1000 }), failed: async (id, token, state, code, nextAttempt) => { expect([id, token, state, code, nextAttempt]).toEqual(["job", "lease", "failed", "EMAIL_DELIVERY_FAILED", 100 + 30000 * 64]); } });
  await invitation(source)();
});
it("a missing public origin preserves its explicit prerequisite failure without calling a provider", async () => {
  const source = repository<LegalInvitationRepository>({ recover: async () => {}, claim: async () => ({ ...job, attempts: 1 }), share: async () => ({ email: "external@example.test", expires_at: 1000 }), failed: async (_id, _token, state, code) => { expect([state, code]).toEqual(["queued", "PUBLIC_ORIGIN_NOT_CONFIGURED"]); } });
  await invitation(source, { publicOrigin: undefined })();
});
it("a declared oversized body is cancelled before acquiring a stream reader", async () => {
  let cancelled = false;
  await expect(readBoundedLegalBody({ declaredLength: "2049", cancel: async () => { cancelled = true; }, reader: () => { throw new Error("unexpected reader"); } }, 2048, error)).rejects.toThrow("BODY_TOO_LARGE");
  expect(cancelled).toBe(true);
});
it("an oversized streamed body cancels and releases the reader even without a declared size", async () => {
  const order: string[] = [];
  await expect(readBoundedLegalBody({ declaredLength: null, cancel: async () => {}, reader: () => ({ read: async () => ({ done: false, value: new Uint8Array(3) }), cancel: async () => { order.push("cancel"); }, releaseLock: () => { order.push("release"); } }) }, 2, error)).rejects.toThrow("BODY_TOO_LARGE");
  expect(order).toEqual(["cancel", "release"]);
});
it("a runtime heartbeat becomes stale strictly after five minutes", async () => {
  const application = createLegalRuntimeApplication({ require: () => {}, clock: { now: () => 300001 }, ready: async () => false, tasks: async () => [{ task: "documents", heartbeat_at: 1, last_success_at: null, failure_count: 0, last_error: null }, { task: "invitations", heartbeat_at: 0, last_success_at: null, failure_count: 1, last_error: "prior failure" }] });
  expect(await application.legalRuntimeHealth()).toMatchObject({ companyReady: false, tasks: [{ stale: false }, { stale: true }] });
});
const source: LegalEvidenceSource = { id: "chunk", sourceId: "law:chunk", kind: "law", item_id: "rule", title: "Official original", document_id: "document", version: 1, checksum: "digest", text: "An exact retained quotation supports review.", excerpt: "An exact retained quotation supports review.", page: 1, section: "Section 1" };
it("overlapping approved law revisions keep AI evidence insufficient despite accessible documents", async () => {
  const application = createLegalKnowledgeApplication({ require: () => {}, access: async () => item, document: async () => { throw new Error("unexpected document"); }, clock: { now: () => 100 }, identifiers: { next: () => "event" }, error, repository: repository<LegalKnowledgeRepository>({ reviewed: async () => [], authored: async () => [], lawSources: async () => [source], lawConflicts: async () => 1, authoredItem: async () => [], recordReads: async rows => { expect(rows).toHaveLength(1); } }) });
  expect(await application.retrieveLegalAiEvidence(item.id, "quotation")).toMatchObject({ conflicts: 1, insufficientEvidence: true, sources: [source] });
});
it("citation presence cannot replace an exact supplied quotation or independent legal review", () => {
  const evidence = { sources: [source], asOf: "2026-10-06", conflicts: 0, insufficientEvidence: false, notice: "review required" };
  expect(() => validateLegalAiCitations({ sources: [source.sourceId], claims: [{ text: "Conclusion", sources: [source.sourceId], quotes: [{ sourceId: source.sourceId, quote: "invented quotation" }] }] }, evidence, error)).toThrow("LEGAL_AI_CITATION");
  expect(validateLegalAiCitations({ sources: [source.sourceId], claims: [{ text: "Conclusion", sources: [source.sourceId], quotes: [{ sourceId: source.sourceId, quote: "An exact retained quotation" }] }] }, evidence, error)).toMatchObject({ evidenceStatus: "pending_legal_review", claims: [{ supportStatus: "quotation_verified_pending_legal_review", requiresHumanReview: true }] });
});

it("a Legal command replay returns retained results before stale-version checks or staging writes", async () => {
  const { createLegalRegisterApplication } = await import("@erpx/legal-server/application/service");
  const source = repository<LegalRegisterRepository>({ replay: async () => ({ id: "item", version: 2 }) as never });
  const application = createLegalRegisterApplication({ actor, repository: source, require: () => {}, can: () => true, samePerson: () => false, permissionCatalog: [], clock: { now: () => { throw new Error("unexpected clock"); } }, identifiers: { next: () => { throw new Error("unexpected identifier"); } }, error, hash: () => "digest", utf8Length: () => 0, access: async () => ({ ...item, version: 99, state: "active" }), eligible: async () => {}, people: async () => [] });
  expect(await application.legalCommand({ action: "update", id: "item", expectedVersion: 1 }, "key")).toEqual({ id: "item", version: 2 });
});
it("a requester cannot change a submitted question despite current edit permission", async () => {
  const { createLegalRegisterApplication } = await import("@erpx/legal-server/application/service");
  const application = createLegalRegisterApplication({ actor: { ...actor, role: "legal_requester" }, repository: repository<LegalRegisterRepository>({ replay: async () => null }), require: () => {}, can: () => true, samePerson: () => false, permissionCatalog: [], clock: { now: () => { throw new Error("unexpected clock"); } }, identifiers: { next: () => "identifier" }, error, hash: () => "digest", utf8Length: () => 0, access: async () => ({ ...item, kind: "request", version: 1, state: "review" }), eligible: async () => {}, people: async () => [] });
  await expect(application.legalCommand({ action: "update", id: "item", expectedVersion: 1 }, "key")).rejects.toThrow("LEGAL_REQUESTER_SCOPE");
});
it("the native Legal command set owns assignment, discussion, linking, counsel spending and contract approval", () => {
  for (const action of ["assign", "comment", "link", "hold.acknowledge", "approve", "finance.prepare"])
    expect(nativeLegalCommandSelected({ action })).toBe(true);
});

it("a trust manager cannot approve their own proposed CA material", async () => {
  const { createLegalTrustApplication } = await import("@erpx/legal-server/application/trust");
  const application = createLegalTrustApplication({ companyScope: true, require: () => {}, samePerson: id => id === "person", certificate: () => { throw new Error("unexpected certificate"); }, decodeBase64: () => new Uint8Array(), encodeBase64: () => "encoded", hash: () => "digest", clock: { now: () => 100 }, error, repository: repository<import("@erpx/legal-server/application/trust").LegalTrustRepository>({ replay: async () => null, lock: () => ({ owner: "legal" }), material: async () => ({ id: "material", state: "proposed", version: 1, created_by: "person" }) }) });
  await expect(application.trustCommand({ action: "trust.approve", materialId: "material", materialVersion: 1 }, "key")).rejects.toThrow("LEGAL_INDEPENDENT_REVIEW");
});
it("an expired or non-CA certificate cannot stage proposed trust material", async () => {
  const { createLegalTrustApplication } = await import("@erpx/legal-server/application/trust");
  for (const certificate of [{ ca: false, validTo: "2027-01-01", raw: new Uint8Array() }, { ca: true, validTo: "2000-01-01", raw: new Uint8Array() }]) {
    const application = createLegalTrustApplication({ companyScope: true, require: () => {}, samePerson: () => false, certificate: () => certificate, decodeBase64: () => new Uint8Array(), encodeBase64: () => "encoded", hash: () => "digest", clock: { now: () => 1800000000000 }, error, repository: repository<import("@erpx/legal-server/application/trust").LegalTrustRepository>({ replay: async () => null, lock: () => ({ owner: "legal" }) }) });
    await expect(application.trustCommand({ action: "trust.add", kind: "root", name: "Root CA", source: "https://official.example.test", content: "Declared fake certificate input" }, "key")).rejects.toThrow("LEGAL_INVALID");
  }
});

it("an executed-copy replay still rechecks current eligibility and explicit reviewer membership",async()=>{
 const {createExecutedCopyApplication}=await import("@erpx/legal-server/application/executed-copies");
 const actions:string[]=[];const application=createExecutedCopyApplication({access:async()=>({...item,version:99}),eligible:async()=>{actions.push("eligible");},clock:{now:()=>{throw new Error("unexpected clock");}},identifiers:{next:()=>"unused"},error,repository:repository<ExecutedCopyRepository>({member:async()=>{actions.push("member");return true;},replay:async()=>({retained:true})})});
 expect(await application.reviewExecutedCopy({action:"executed.review",id:"item",expectedVersion:1,executedCopyId:"copy",decision:"confirm",checks:{contentMatches:true,pagesComplete:true,partiesVerified:true,signaturesComplete:true,authorityVerified:true},reason:"Independent review completed"},"key")).toEqual({retained:true});expect(actions).toEqual(["eligible","member"]);
});
it("references conceal inaccessible target existence and labels while keeping accessible order",async()=>{
 const {createLegalReferencesApplication}=await import("@erpx/legal-server/application/references");
 const application=createLegalReferencesApplication({access:async()=>item,requirePeople:()=>{throw new Error("denied");},target:async(kind,id)=>{if(id==="private")throw new Error("private");return{order_number:"Visible order",version:2};},repository:repository<LegalReferenceRepository>({list:async()=>[{target_module:"person",target_id:"person"},{target_module:"commerce_order",target_id:"private"},{target_module:"commerce_order",target_id:"visible"}]}),clock:{now:()=>0},identifiers:{next:()=>"event"}});
 expect(await application.legalReferences("item")).toEqual([{kind:"commerce_order",id:"visible",label:"Visible order",version:2,path:"commerce/orders/visible"}]);
});
// The TypeScript processing drain was retired with the native Legal document
// worker; the equivalent withdrawn-assignment ordering invariant is covered by
// tests/integration/legal/rust-processing-postgres.test.rs
// (`denial_committed_while_owner_lock_waits_is_seen_before_the_first_snapshot`).
it("destruction refuses a shared canonical source before any ledger retirement (native Rust assert_destruction owns it)",async()=>{
 await expect(readFile(new URL("../../../modules/legal/server/src/application/runtime-preservation-authority.ts",import.meta.url),"utf8")).rejects.toThrow();
 const application=await readFile(new URL("../../../modules/legal/server/src/application/runtime_preservation_authority.rs",import.meta.url),"utf8");
 expect(application).toContain("pub async fn assert_destruction");
 expect(application.indexOf("LEGAL_DESTRUCTION_NOT_AUTHORIZED")).toBeLessThan(application.indexOf("LEGAL_DESTRUCTION_SCOPE"));
 const sources=await readFile(new URL("../../../modules/legal/server/src/application/destruction_sources.rs",import.meta.url),"utf8");
 expect(sources).toContain("LEGAL_DESTRUCTION_SOURCE_SHARED");
});
it("privacy validation compares the known time against its injected clock",async()=>{
 const {validatePrivacyCase}=await import("@erpx/legal-ui/lib/legal/features-domain");
 const data={caseType:"breach",knownAt:"2026-10-06T03:00:00Z"};
 expect(()=>validatePrivacyCase(data,Date.parse("2026-10-06T02:59:59Z"))).toThrow("future");expect(()=>validatePrivacyCase(data,Date.parse(data.knownAt))).not.toThrow();
});

async function documentApplication(overrides:Partial<Parameters<typeof import("@erpx/legal-server/application/documents").createLegalDocumentApplication>[0]>={}){
 const {createLegalDocumentApplication}=await import("@erpx/legal-server/application/documents");
 return createLegalDocumentApplication({actor,repository:repository<LegalDocumentRepository>({}),storage:repository<DocumentStorage>({}),fileIntake:repository<DocumentIntake>({}),provider:repository<DocumentProvider>({}),access:async()=>({...item,state:"draft",version:1}),clock:{now:()=>100},identifiers:{next:()=>"inspection"},hash:()=>"digest",utf8:value=>new TextEncoder().encode(value),ascii:bytes=>new TextDecoder().decode(bytes),hex:bytes=>Array.from(bytes).map(value=>value.toString(16).padStart(2,"0")).join(""),error,...overrides});
}
it("a Legal upload rejects mismatched file signatures before reserving or replaying evidence",async()=>{
 const application=await documentApplication();
 await expect(application.uploadDocument("item",1,"scan.pdf","application/pdf",new TextEncoder().encode("text"),"key")).rejects.toThrow("LEGAL_INVALID");
});
it("malware rejection blocks document binding and owner commit after the scanner result",async()=>{
 const application=await documentApplication({repository:repository<LegalDocumentRepository>({replay:async()=>null}),fileIntake:repository<DocumentIntake>({readOnly:()=>false,createSet:async()=>({id:"set"}),reserve:async()=>({uploadIntentId:"intent"}),complete:async()=>({sourceId:"source",attachmentLinkId:"link"}),scan:async()=>"malware_rejected"})});
 await expect(application.uploadDocument("item",1,"scan.pdf","application/pdf",new TextEncoder().encode("%PDF-"),"key")).rejects.toThrow("LEGAL_UPLOAD_REJECTED");
});
it("a stored source checksum mismatch blocks Legal document binding and all staged writes",async()=>{
 const application=await documentApplication({repository:repository<LegalDocumentRepository>({replay:async()=>null,cleanSource:async()=>({object_key:"original",checksum_sha256:"different",media_type:"application/pdf",bytes:5})}),fileIntake:repository<DocumentIntake>({readOnly:()=>false,createSet:async()=>({id:"set"}),reserve:async()=>({uploadIntentId:"intent"}),complete:async()=>({sourceId:"source",attachmentLinkId:"link"}),scan:async()=>"available"})});
 await expect(application.uploadDocument("item",1,"scan.pdf","application/pdf",new TextEncoder().encode("%PDF-"),"key")).rejects.toThrow("LEGAL_INTEGRITY");
});
it("an unmigrated stored document cannot bypass the canonical attachment authorization port",async()=>{
 const application=await documentApplication({repository:repository<LegalDocumentRepository>({document:async()=>({id:"document",item_id:"item",object_key:"old-object",attachment_link_id:null}) as import("@erpx/legal-server/domain/model").DocumentVersion,disposed:async()=>null,destroying:async()=>null})});
 await expect(application.documentExport("document",null)).rejects.toThrow("LEGAL_ATTACHMENT_LINK_REQUIRED");
});
it("the inspection provider session is cleaned after a current preservation guard refuses persistence",async()=>{
 const actions:string[]=[];const document={id:"document",item_id:"item",object_key:null,body:"retained",checksum:"digest",media_type:"text/plain"} as import("@erpx/legal-server/domain/model").DocumentVersion;
 const application=await documentApplication({repository:repository<LegalDocumentRepository>({document:async()=>document,disposed:async()=>null,destroying:async()=>null,preservationLock:()=>({owner:"legal"}),insertInspection:async()=>({owner:"legal"}),persistInspection:async()=>0}),provider:repository<DocumentProvider>({prepare:async()=>({write:async()=>{},extract:async()=>({text:"retained",pages:[],pageMapping:true}),close:async()=>{actions.push("close");}})})});
 await expect(application.inspectDocument("document","ocr")).rejects.toThrow("LEGAL_DOCUMENT_FROZEN");expect(actions).toEqual(["close"]);
});
it("document OCR evidence clips the total retained text and pages while preserving inspection identity",async()=>{
 const text="x".repeat(200001),document={id:"document",item_id:"item",object_key:null,body:"retained",checksum:"digest",media_type:"text/plain"} as import("@erpx/legal-server/domain/model").DocumentVersion;
 const application=await documentApplication({repository:repository<LegalDocumentRepository>({document:async()=>document,disposed:async()=>null,destroying:async()=>null,preservationLock:()=>({owner:"legal"}),insertInspection:async()=>({owner:"legal"}),persistInspection:async()=>1,recordInspectionRead:async()=>{}}),provider:repository<DocumentProvider>({prepare:async()=>({write:async()=>{},extract:async()=>({text,pages:[{page:1,text:text.slice(0,150000)},{page:2,text:text.slice(0,100000)}],pageMapping:true}),close:async()=>{}})})});
 const result=await application.inspectDocument("document","ocr");expect(result).toMatchObject({inspectionId:"inspection",pageMapping:false,truncated:true,requiresReview:true,checksum:"digest"});expect(String(result.text)).toHaveLength(200000);expect((result.pages as {text:string}[]).map(page=>page.text.length)).toEqual([150000,50000]);
});

type PortalPorts=Parameters<typeof import("@erpx/legal-server/application/portal").createLegalPortalApplication>[0];
type PortalAttachmentPorts=Parameters<typeof import("@erpx/legal-server/application/portal-attachments").createPortalAttachmentApplication>[0];
type OperationsPorts=Parameters<typeof import("@erpx/legal-server/application/operations").createLegalOperationsApplication>[0];
const share={id:"share",item_id:"item",document_id:"document",company_id:"company",branch_id:null,department_id:null,item_version:2,kind:"contract",version:1};
const portalKey="8fa507ae-c8f2-48a7-b056-5c4efc7085bd";
async function portalApplication(overrides:Partial<PortalPorts>={}){
 const {createLegalPortalApplication}=await import("@erpx/legal-server/application/portal");
 return createLegalPortalApplication({actor:{userId:"outside",email:"outside@example.test",sessionId:"session"},repository:repository<PortalPorts["repository"]>({}),clock:{now:()=>100},identifiers:{next:()=>"event"},hash:()=>"digest",decode:bytes=>new TextDecoder().decode(bytes),error,attachments:repository<PortalPorts["attachments"]>({}),...overrides});
}
async function portalAttachmentApplication(overrides:Partial<PortalAttachmentPorts>={}){
 const {createPortalAttachmentApplication}=await import("@erpx/legal-server/application/portal-attachments");
 return createPortalAttachmentApplication({repository:repository<PortalAttachmentPorts["repository"]>({}),storage:repository<PortalAttachmentPorts["storage"]>({}),clock:{now:()=>100},identifiers:{next:()=>"identifier"},hash:()=>"digest",reservationMs:300000,readOnly:()=>false,uploadsFrozen:()=>false,readiness:async()=>[{enabled:true,ready:true},{ready:true}],policy:()=>({version:1,classification:"restricted",retentionPolicyKey:"legal-managed",requiredCount:0,maxFiles:10}),assertMedia:()=>{},detectMedia:()=>"application/pdf",scan:async()=>{throw new Error("unexpected scanner");},error,errorCode:value=>value instanceof Error&&"code"in value?String(value.code):null,...overrides});
}
async function operationsApplication(overrides:Partial<OperationsPorts>={}){
 const {createLegalOperationsApplication}=await import("@erpx/legal-server/application/operations");
 return createLegalOperationsApplication({actor,repository:repository<OperationsPorts["repository"]>({}),clock:{now:()=>100},identifiers:{next:()=>"identifier"},hash:()=>"digest",byteLength:text=>new TextEncoder().encode(text).byteLength,require:()=>{},error,...overrides});
}
it("a revoked portal share conceals its existence before retention or document reads",async()=>{
 const application=await portalApplication({repository:repository<PortalPorts["repository"]>({share:async()=>null})});
 await expect(application.portalDetail("share")).rejects.toThrow("LEGAL_SHARE_UNAVAILABLE");
});
it("the TS portal download chain is retired; the native owner serves portal.download (deletion pin)",async()=>{
 const application=await portalApplication();
 expect(application).not.toHaveProperty("portalDownload");
});
it("the TS portal upload recovery chain is retired; the native owner serves upload recovery (deletion pin)",async()=>{
 const application=await portalApplication();
 expect(application).not.toHaveProperty("portalUploadRecovery");
});
it("new portal signing is disabled before a transaction or MFA provider can be reached",async()=>{
 const application=await portalApplication();
 for(const action of ["sign","decline"])await expect(application.portalCommand({shareId:"share",action},portalKey)).rejects.toThrow("LEGAL_SIGNING_DISABLED");
});
it("a portal receipt for another actor cannot replay despite an otherwise current share",async()=>{
 const unit=repository<import("@erpx/legal-server/application/portal").LegalPortalUnit>({share:async()=>share,retentionFrozen:async()=>null,lock:async()=>{},receipt:async()=>({user_id:"other",request_hash:"digest",result_json:'{"id":"share"}'})});
 const application=await portalApplication({repository:repository<PortalPorts["repository"]>({transaction:async work=>work(unit)})});
 await expect(application.portalCommand({shareId:"share",action:"accept"},portalKey)).rejects.toThrow("IDEMPOTENCY_CONFLICT");
});
it("a Legal item changed during portal scanning cannot bind the clean source or create a receipt",async()=>{
 const unit=repository<import("@erpx/legal-server/application/portal").LegalPortalUnit>({lock:async()=>{},share:async()=>({...share,item_version:3}),retentionFrozen:async()=>null,uploadEnabled:async()=>({}),uploadReplay:async()=>null});
 const application=await portalApplication({repository:repository<PortalPorts["repository"]>({share:async()=>share,retentionFrozen:async()=>null,uploadReceipt:async()=>null,transaction:async work=>work(unit)}),attachments:repository<PortalPorts["attachments"]>({stage:async()=>({setId:"set",linkId:"link",sourceId:"source",objectKey:"original",checksum:"digest",mediaType:"application/pdf",bytes:5,expectedTargetVersion:2})})});
 await expect(application.portalUpload("share","Original.pdf","application/pdf",new TextEncoder().encode("%PDF-"),portalKey)).rejects.toThrow("LEGAL_VERSION_CONFLICT");
});
it("portal file intake refuses unavailable scanner prerequisites before reading quotas or storing bytes",async()=>{
 const application=await portalAttachmentApplication({readiness:async()=>[{enabled:true,ready:false},{ready:true}]});
 await expect(application.stagePortalAttachment("outside",{companyId:"company",branchId:null,departmentId:null,itemId:"item",itemVersion:1,shareId:"share"},"original.pdf","application/pdf",new Uint8Array([1]),portalKey)).rejects.toThrow("ATTACHMENT_SCANNER_UNAVAILABLE");
});
it("an existing portal upload key cannot be reused for different file content",async()=>{
 const application=await portalAttachmentApplication({repository:repository<PortalAttachmentPorts["repository"]>({existing:async()=>({object_key:"original",checksum_sha256:"different",media_type:"application/pdf",bytes:1,expected_target_version:1,scope_matches:1})})});
 await expect(application.stagePortalAttachment("outside",{companyId:"company",branchId:null,departmentId:null,itemId:"item",itemVersion:1,shareId:"share"},"original.pdf","application/pdf",new Uint8Array([1]),portalKey)).rejects.toThrow("IDEMPOTENCY_CONFLICT");
});
it("reserved and pending portal bytes both count toward Company storage before object writes",async()=>{
 const application=await portalAttachmentApplication({repository:repository<PortalAttachmentPorts["repository"]>({existing:async()=>null,usedStorage:async()=>8,pendingStorage:async()=>2,storageAllowance:async()=>({storage_bytes:10})})});
 await expect(application.stagePortalAttachment("outside",{companyId:"company",branchId:null,departmentId:null,itemId:"item",itemVersion:1,shareId:"share"},"original.pdf","application/pdf",new Uint8Array([1]),portalKey)).rejects.toThrow("STORAGE_QUOTA");
});
it("the TS portal attachment byte read is retired; the native owner serves it (deletion pin)",async()=>{
 const application=await portalAttachmentApplication();
 expect(application).not.toHaveProperty("portalAttachmentBytes");
});
it("the TS portal attachment readable/allowed/denied read ports are retired; the native owner serves them (deletion pin)",async()=>{
 const [unit,repository]=await Promise.all([readFile(resolve("modules/legal/server/src/application/portal-attachments.ts"),"utf8"),readFile(resolve("modules/files/server/src/adapters/legal-portal-repository.ts"),"utf8")]);
 for(const port of ["readableSource","allowedRead","deniedRead"]){expect(unit).not.toContain(port);expect(repository).not.toContain(port);}
 expect(unit).toContain("stagePortalAttachment");
});
it("a changed Legal import digest cannot open its unit of work",async()=>{
 const application=await operationsApplication();
 await expect(application.importCommit({rows:[{kind:"contract",title:"Isolated agreement",data:{contractType:"Supply",parties:"Company and Supplier"}}],digest:"changed"},portalKey)).rejects.toThrow("LEGAL_INVALID");
});


it('sends configured development document and central enrollment links separately while keeping the invitation token only in its fragment',async()=>{
 const sent:string[]=[],source=repository<LegalInvitationRepository>({recover:async()=>{},claim:async()=>job,share:async()=>({email:'invited@example.test',expires_at:1000}),sent:async()=>{}});await invitation(source,{publicOrigin:'https://legal-portal-dev-erpx.jesadakorn.com',enrollmentOrigin:'https://account-dev-erpx.jesadakorn.com',shareSpecificLink:true,enrollmentEnabled:true,enrollmentToken:async()=> 'signed.actual.invitation',send:async(_email,_subject,body)=>{sent.push(body);}})();expect(sent).toEqual(['https://legal-portal-dev-erpx.jesadakorn.com/legal-portal/holding?share=share\n\nNew invited account: https://account-dev-erpx.jesadakorn.com/legal-portal/enroll#token=signed.actual.invitation']);expect(sent[0]).not.toContain('?token=');
 const legacy:string[]=[];await invitation(source,{enrollmentEnabled:true,enrollmentToken:async()=> 'legacy.signed.invitation',send:async(_email,_subject,body)=>{legacy.push(body);}})();expect(legacy).toEqual(['https://console.example.test/legal-portal/holding\n\nNew invited account: https://console.example.test/legal-portal/enroll#token=legacy.signed.invitation']);
});


const nativeActor: NativeLegalPageContext = {
  userId: "user", holdingId: "holding", holdingSlug: "acme", companyId: "company",
  branchId: null, departmentId: null, assignmentId: "assignment", role: "legal_manager",
  assignmentScope: "holding", scope: {kind: "holding"},
  authority: {revision: 4, assignmentVersion: 2}, modules: ["legal"],
  iam: {permissions: ["legal.read", "legal.edit"]},
};
const nativeConfig = {
  privateBaseUrl: "http://127.0.0.1:3199", timeoutMs: 5000,
  holdings: [{origin: "https://acme.example.test", holdingSlug: "acme", holdingId: "holding"}],
};
const nativeHeaders = {get: (name: string) => ({host: "acme.example.test", cookie: "session=value", origin: "https://acme.example.test"})[name] ?? null};
const nativeContext = {userId: "user", holdingId: "holding", companyId: "company", branchId: null, departmentId: null, assignmentId: "assignment", revision: 4, assignmentVersion: 2, expiresAt: 9007199254740991};
const nativeRecord = {id: "item", company_id: "company", branch_id: null, department_id: null, kind: "contract", title: "Agreement", description: "", classification: "internal", country: "TH", jurisdiction: "Thailand", language: "th", currency: "THB", timezone: "Asia/Bangkok", priority: "normal", due_date: null, owner_id: "user", created_by: "user", state: "draft", version: 1, created_at: 0, updated_at: 0, data: {}};
function nativeResponse(data: unknown) {
  return new Response(JSON.stringify({data, context: nativeContext}), {status: 200, headers: {"content-type": "application/json"}});
}
function nativeTransport(response: (method: string, url: URL, headers: Headers, body: string | undefined) => Response = () => nativeResponse({})) {
  const calls: {method: string; url: URL; headers: Headers; body: string | undefined}[] = [];
  return {calls, transport: async (method: "GET" | "POST", url: URL, headers: Headers, body: string | undefined) => {
    calls.push({method, url, headers, body});
    return response(method, url, headers, body);
  }};
}

it('native citation preserves the complete document and law response', async () => {
  const document = {kind:'document',title:'Matter',name:'document.txt',item_id:'item',document_id:'doc',version:1,checksum:'abc',page:null,page_mapping:false,section:'',text:'Full text',notice:'Review'};
  const law = {kind:'law',title:'Law',item_id:'rule',document_id:'doc',version:2,checksum:'def',page:1,page_mapping:true,section:'§ 1',text:'Quoted',notice:'Review',asOf:'2026-11-15',href:'/legal?record=rule',originalUrl:'https://example.test/law.pdf#page=1',revision_label:'v2',published_on:'2026-01-01',effective_from:'2026-02-01',effective_until:null,source_url:'https://example.test/law.pdf',sourceId:'law:one',id:'one',excerpt:'Quoted',revision_id:'rev'};
  const captured = nativeTransport((_method, url) => new Response(JSON.stringify(url.searchParams.get('sourceId')?.startsWith('law:') ? law : document), {status:200,headers:{'content-type':'application/json'}}));
  const client = createNativeLegalClient(nativeConfig, captured.transport);
  expect(await client.citation(nativeHeaders,nativeActor,'document:one')).toEqual(document);
  expect(await client.citation(nativeHeaders,nativeActor,'law:one','2026-11-15')).toEqual(law);
  expect(captured.calls[1]!.url.pathname).toBe('/api/v1/holdings/acme/legal/citations');
  expect(captured.calls[1]!.url.searchParams.get('sourceId')).toBe('law:one');
  expect(captured.calls[1]!.url.searchParams.get('asOf')).toBe('2026-11-15');
  await client.citation(nativeHeaders,nativeActor,'law:one',['2024-01-01','2024-02-01']);
  expect(captured.calls[2]!.url.searchParams.get('asOf')).toBe('');
  const malformed = createNativeLegalClient(nativeConfig,nativeTransport(() => new Response(JSON.stringify({...document,text:42}),{status:200})).transport);
  await expect(malformed.citation(nativeHeaders,nativeActor,'document:one')).rejects.toMatchObject({code:'NATIVE_LEGAL_RESPONSE_INVALID'});
  const denied = createNativeLegalClient(nativeConfig,nativeTransport(() => new Response(JSON.stringify({error:{code:'LEGAL_CITATION_UNAVAILABLE',message:'Unavailable'}}),{status:404})).transport);
  await expect(denied.citation(nativeHeaders,nativeActor,'document:one')).rejects.toMatchObject({code:'LEGAL_CITATION_UNAVAILABLE',status:404});
});

it('native citation transports opaque document IDs without a synthetic size or asOf bound', async () => {
  const document = {kind:'document',title:'Matter',name:'document.txt',item_id:'item',document_id:'doc',version:1,checksum:'abc',page:null,page_mapping:false,section:'',text:'Full text',notice:'Review'};
  const captured = nativeTransport(() => new Response(JSON.stringify(document), {status:200,headers:{'content-type':'application/json'}}));
  const client = createNativeLegalClient(nativeConfig, captured.transport);
  for (const id of ['เอกสาร'.repeat(40), '.', '..', 'document:a/b%2Fc']) {
    await expect(client.citation(nativeHeaders,nativeActor,id,'x'.repeat(300))).resolves.toEqual(document);
    const url = captured.calls.at(-1)!.url;
    expect(url.searchParams.get('sourceId')).toBe(id);
    expect(url.searchParams.has('asOf')).toBe(false);
  }
});

it('legacy law citation validates the complete UTF-16 ID after its exact date', async () => {
  const seen: string[] = [];
  const app = createLegalKnowledgeApplication({require:()=>{}, access:async()=>{throw Error('unexpected')}, document:async()=>{throw Error('unexpected')}, clock:{now:()=>0}, identifiers:{next:()=> 'event'}, error:(status,code,message)=>Object.assign(new Error(message),{status,code}), repository:repository<LegalKnowledgeRepository>({lawSource:async id=>{seen.push(id); return null;}})});
  for (const id of ['law: x ', 'law:', 'law:law:x', `law:${'ก'.repeat(60)}`]) {
    await expect(app.lawCitation(id,'2024-02-29')).rejects.toMatchObject({code:'LEGAL_CITATION_UNAVAILABLE'});
    expect(seen.at(-1)).toBe(id.slice(4));
  }
  const prior=seen.length;
  for (const date of ['', ' ', ' 2024-02-29 ', '2024-02-30', ['2024-02-29','2024-02-29'], ['', '2024-02-29'], ['2024-02-29','']]) await expect(app.lawCitation('law:x',date)).rejects.toThrow();
  await expect(app.lawCitation(`law:${'x'.repeat(197)}`,'2024-02-29')).rejects.toThrow();
  expect(seen).toHaveLength(prior);
});

it('legacy document citation ignores repeated asOf values', async () => {
  const doc={id:'doc',item_id:'item',version:1,name:'source.txt',media_type:'text/plain',checksum:'x',body:'body',object_key:null};
  const query=createLegalCitationQuery({law:async()=>{throw Error('unexpected')},chunk:async()=>null,document:async()=>doc as never,item:async()=>({id:'item',title:'Matter',kind:'matter'}) as never,available:async()=>true,recordRead:async()=>{},clock:{now:()=>0},identifiers:{next:()=> 'event'},error:(_status,_code,message)=>Error(message)});
  for(const date of [['2024-02-29','2024-02-29'],['','2024-02-29'],['2024-02-29','']]) expect(await query('doc',date)).toMatchObject({document_id:'doc',text:'body'});
});

it('citation page maps authorized native outcomes through the actual page-error adapter', async () => {
  const {pageError}=await import('@erpx/work-projection-server/public/page-error');
  for (const status of [404,410]) {
    const mapped=nativeLegalCitationPageError(new NativeLegalError('LEGAL_CITATION_UNAVAILABLE',status,'Missing'),'law:x','2024-02-29');
    expect(mapped).toBeInstanceOf(ApiError);
    await expect(pageError(mapped,'acme')).rejects.toMatchObject({digest:'NEXT_HTTP_ERROR_FALLBACK;404'});
  }
  for (const date of ['', ' 2024-02-29 ', ['2024-02-29','2024-02-29']]) {
    try { nativeLegalCitationPageError(new NativeLegalError('LEGAL_CITATION_VALIDATION',422,'invalid'),'law:x',date); throw Error('expected ZodError'); }
    catch (error) { expect(error).toBeInstanceOf(ZodError); await expect(pageError(error,'acme')).rejects.toBe(error); }
  }
  const overlong=`law:${'x'.repeat(197)}`;
  try { nativeLegalCitationPageError(new NativeLegalError('LEGAL_CITATION_VALIDATION',422),overlong,'2024-02-29'); throw Error('expected ZodError'); }
  catch(error) { expect(error).toBeInstanceOf(ZodError); expect((error as ZodError).issues[0]?.code).toBe('too_big'); }
  try { nativeLegalCitationPageError(new NativeLegalError('LEGAL_CITATION_VALIDATION',422),overlong,''); throw Error('expected ZodError'); }
  catch(error) { expect(error).toBeInstanceOf(ZodError); expect((error as ZodError).issues[0]?.code).not.toBe('too_big'); }
  // A denied native request must not parse the invalid date before IAM.
  const denied=nativeLegalCitationPageError(new NativeLegalError('PERMISSION_REQUIRED',403,'Denied'),'law:x','');
  expect(denied).toBeInstanceOf(ApiError); expect(denied).toMatchObject({status:403,code:'PERMISSION_REQUIRED'});
  const {createPageErrorService}=await import('@erpx/work-projection-server/application/page-error');
  const navigation=await import('next/navigation');
  const service=createPageErrorService({headers:async()=>new Headers({'x-erpx-page-path':'/holdings/acme/services/legal/citations/law%3Ax'}),requestedHoldingScope:async()=>{throw Error('unexpected scope read')},forbidden:navigation.forbidden,notFound:navigation.notFound,redirect:navigation.redirect,unstableRethrow:navigation.unstable_rethrow,isApiError:(error):error is ApiError=>error instanceof ApiError});
  const priorInterrupts=process.env.__NEXT_EXPERIMENTAL_AUTH_INTERRUPTS;
  try {
    process.env.__NEXT_EXPERIMENTAL_AUTH_INTERRUPTS='true';
    await expect(service.pageError(denied,'acme')).rejects.toMatchObject({digest:'NEXT_HTTP_ERROR_FALLBACK;403'});
  } finally {
    if(priorInterrupts===undefined) delete process.env.__NEXT_EXPERIMENTAL_AUTH_INTERRUPTS; else process.env.__NEXT_EXPERIMENTAL_AUTH_INTERRUPTS=priorInterrupts;
  }
  const conflict=nativeLegalCitationPageError(new NativeLegalError('LEGAL_RETENTION_FROZEN',409,'Frozen'),'document:x',undefined);
  await expect(service.pageError(conflict,'acme')).rejects.toMatchObject({digest:expect.stringContaining('NEXT_REDIRECT;replace;/access?reason=conflict')});
  const login=nativeLegalCitationPageError(new NativeLegalError('UNAUTHENTICATED',401,'Sign in'),'law:x','');
  await expect(service.pageError(login,'acme')).rejects.toMatchObject({digest:expect.stringContaining('NEXT_REDIRECT;replace;/login?')});
  const unavailable=nativeLegalCitationPageError(new NativeLegalError('NATIVE_LEGAL_UNAVAILABLE',503),'law:x','');
  await expect(pageError(unavailable,'acme')).rejects.toBe(unavailable);
});

it('native citation wrapper fails closed without private configuration', async () => {
  const prior = process.env.ERPX_NATIVE_LEGAL_RECORDS_CONFIG;
  delete process.env.ERPX_NATIVE_LEGAL_RECORDS_CONFIG;
  try {
    await expect(nativeLegalCitation({} as Parameters<typeof nativeLegalCitation>[0], 'acme', 'doc', undefined, nativeHeaders)).rejects.toMatchObject({code:'NATIVE_LEGAL_UNAVAILABLE'});
  } finally {
    if (prior === undefined) delete process.env.ERPX_NATIVE_LEGAL_RECORDS_CONFIG;
    else process.env.ERPX_NATIVE_LEGAL_RECORDS_CONFIG = prior;
  }
});

it("native Legal accepts a bounded contributor Holding port and prefers the forwarded host", async () => {
  const contributorConfig = {...nativeConfig, holdings: [{...nativeConfig.holdings[0], origin: "https://acme.example.test:3443"}]};
  expect(() => nativeLegalConfiguration(JSON.stringify(contributorConfig))).not.toThrow();
  const captured = nativeTransport(() => nativeResponse({records: [], total: 0, page: 1, counts: [], enabled: true, can_edit: true, can_hold: true, can_release_hold: true, can_share: true}));
  const client = createNativeLegalClient(contributorConfig, captured.transport);
  await client.register({get: (name: string) => ({host: "127.0.0.1:3209", "x-forwarded-host": "acme.example.test:3443", cookie: "session=value"})[name] ?? null}, nativeActor, new URLSearchParams());
  expect(captured.calls[0]!.headers.get("host")).toBe("acme.example.test:3443");
});

it("native Legal configuration rejects reserved, non-loopback and duplicate targets", () => {
  expect(() => nativeLegalConfiguration(JSON.stringify({...nativeConfig, privateBaseUrl: "http://127.0.0.1:3101"}))).toThrow(NativeLegalError);
  expect(() => nativeLegalConfiguration(JSON.stringify({...nativeConfig, privateBaseUrl: "http://192.168.1.1:3199"}))).toThrow(NativeLegalError);
  expect(() => nativeLegalConfiguration(JSON.stringify({...nativeConfig, holdings: [...nativeConfig.holdings, ...nativeConfig.holdings]}))).toThrow(NativeLegalError);
  expect(() => nativeLegalConfiguration(JSON.stringify({...nativeConfig, holdings: [{...nativeConfig.holdings[0], origin: "http://acme.example.test"}]}))).toThrow(NativeLegalError);
});

it("native Legal register forwards the actual session, scope and query and validates the reply", async () => {
  const captured = nativeTransport(() => nativeResponse({records: [nativeRecord], total: 1, page: 1, counts: [{state: "draft", count: 1}], enabled: true, can_edit: true, can_hold: true, can_release_hold: true, can_share: true}));
  const client = createNativeLegalClient(nativeConfig, captured.transport);
  const register = await client.register(nativeHeaders, nativeActor, new URLSearchParams({kind: "contract", page: "2"}));
  expect(register).toMatchObject({total: 1, page: 1, records: [{id: "item"}], enabled: true});
  const call = captured.calls[0]!;
  expect(call.method).toBe("GET");
  expect(call.url.pathname).toBe("/api/v1/holdings/acme/legal/records");
  expect(call.url.searchParams.get("kind")).toBe("contract");
  expect(call.url.searchParams.get("page")).toBe("2");
  expect(call.headers.get("host")).toBe("acme.example.test");
  expect(call.headers.get("cookie")).toBe("session=value");
  expect(call.headers.get("x-erpx-context-company")).toBe("company");
  expect(call.headers.get("x-erpx-context-revision")).toBe("4");
});

it("native Legal rejects malformed, over-broad and foreign-context replies", async () => {
  const malformed = createNativeLegalClient(nativeConfig, nativeTransport(() => nativeResponse({records: [{...nativeRecord, extra: true}], total: 1, page: 1, counts: [], enabled: true, can_edit: true, can_hold: true, can_release_hold: true, can_share: true})).transport);
  await expect(malformed.register(nativeHeaders, nativeActor, new URLSearchParams())).rejects.toMatchObject({code: "NATIVE_LEGAL_RESPONSE_INVALID"});
  const foreign = createNativeLegalClient(nativeConfig, nativeTransport(() => new Response(JSON.stringify({data: {}, context: {...nativeContext, companyId: "foreign"}}), {status: 200})).transport);
  await expect(foreign.register(nativeHeaders, nativeActor, new URLSearchParams())).rejects.toMatchObject({code: "NATIVE_LEGAL_RESPONSE_INVALID"});
  const missingAuthority = createNativeLegalClient(nativeConfig, nativeTransport().transport);
  await expect(missingAuthority.register(nativeHeaders, {...nativeActor, authority: undefined}, new URLSearchParams())).rejects.toMatchObject({code: "NATIVE_LEGAL_CONTEXT_CHANGED"});
});

it("native Legal command requires the exact origin and key and returns the persisted receipt", async () => {
  const captured = nativeTransport(() => nativeResponse({id: "item", version: 2, state: "draft", documentId: "doc"}));
  const client = createNativeLegalClient(nativeConfig, captured.transport);
  await expect(client.command({get: () => "acme.example.test"}, nativeActor, {action: "document", id: "item"}, "legal-command-key-0001")).rejects.toMatchObject({code: "NATIVE_LEGAL_REQUEST_INVALID"});
  const result = await client.command(nativeHeaders, nativeActor, {action: "document", id: "item"}, "legal-command-key-0001");
  expect(result).toEqual({id: "item", version: 2, state: "draft", documentId: "doc"});
  const call = captured.calls[0]!;
  expect(call.method).toBe("POST");
  expect(call.url.pathname).toBe("/api/v1/holdings/acme/legal/commands");
  expect(call.headers.get("origin")).toBe("https://acme.example.test");
  expect(call.headers.get("idempotency-key")).toBe("legal-command-key-0001");
  expect(call.headers.get("content-type")).toBe("application/json");
  const purchase = nativeTransport(() => nativeResponse({id: "item", version: 2, requestId: "request-finance-0001"}));
  const purchaseClient = createNativeLegalClient(nativeConfig, purchase.transport);
  expect(await purchaseClient.command(nativeHeaders, nativeActor, {action: "finance.prepare", id: "item", expectedVersion: 1, summary: "Fictional legal research", estimatedCost: "10.00"}, "legal-purchase-key-0001")).toEqual({id: "item", version: 2, requestId: "request-finance-0001"});
  const invalid = createNativeLegalClient(nativeConfig, nativeTransport(() => nativeResponse({id: "item", version: 2})).transport);
  await expect(invalid.command(nativeHeaders, nativeActor, {action: "finance.prepare"}, "legal-purchase-key-0002")).rejects.toMatchObject({code: "NATIVE_LEGAL_RESPONSE_INVALID"});
});

it("native Legal selection covers the bounded record commands", () => {
  expect(nativeLegalCommandSelected({action: "document"})).toBe(true);
  expect(nativeLegalCommandSelected({action: "hold.create"})).toBe(true);
  expect(nativeLegalCommandSelected({action: "transition", state: "archived"})).toBe(true);
  expect(nativeLegalCommandSelected({action: "transition", state: "approved"})).toBe(true);
  expect(nativeLegalCommandSelected({action: "approve"})).toBe(true);
  expect(nativeLegalCommandSelected({action: "assign"})).toBe(true);
  expect(nativeLegalCommandSelected({action: "comment"})).toBe(true);
  expect(nativeLegalCommandSelected({action: "link"})).toBe(true);
  expect(nativeLegalCommandSelected({action: "hold.acknowledge"})).toBe(true);
  expect(nativeLegalCommandSelected({action: "finance.prepare"})).toBe(true);
  expect(nativeLegalCommandSelected({action: "settings"})).toBe(false);
  expect(nativeLegalCommandSelected(null)).toBe(false);
});

it("native Legal failures retain verified status codes without inventing success", () => {
  expect(nativeLegalFailure(new NativeLegalError("LEGAL_VERSION_CONFLICT", 409, "changed"))).toMatchObject({status: 409, code: "LEGAL_VERSION_CONFLICT"});
  expect(nativeLegalFailure(new NativeLegalError("LEGAL_NOT_FOUND", 404, "missing"))).toMatchObject({status: 404, code: "LEGAL_NOT_FOUND"});
  expect(nativeLegalFailure(new NativeLegalError("NATIVE_LEGAL_RESPONSE_LIMIT"))).toMatchObject({status: 502, code: "NATIVE_LEGAL_RESPONSE_INVALID"});
  expect(nativeLegalFailure(new NativeLegalError("NATIVE_LEGAL_CONFIGURATION_INVALID"))).toMatchObject({status: 503, code: "NATIVE_LEGAL_UNAVAILABLE"});
  expect(nativeLegalFailure(new Error("plain"))).toBeUndefined();
});

it("native Legal reports adapter keeps the exact native response, auth, errors and fails closed", async () => {
  const { legalReports } = await import("@erpx/legal-server/public/legal/reports");
  const categories = ["case_event","compliance_action","privacy_case","corporate_action","ip_action","counsel_entry","schedule","custody","policy_ack","intake"];
  // Exact authoritative projection of the native `reports` read: every field,
  // the compile-owned workflow order and no request-selected relation.
  const native = {
    asOf: 1794330000000,
    registers: [{kind:"matter",state:"open",count:1,overdue:1,sla_breached:1}],
    upcoming: [{id:"u1",title:"U",kind:"matter",due_date:"2026-11-30",owner_id:"user-one",state:"open"}],
    workflows: categories.map(category=>({category,rows:[]})),
    costs: [{currency:"THB",budget_minor:0,fees_minor:0}],
    access: [{id:"matter-open",title:"Open matter",classification:"internal",members:1,external_shares:0}],
    jobs: [],
    invitations: [],
  };
  const config = {privateBaseUrl:"http://127.0.0.1:44999",timeoutMs:2000,holdings:[{origin:"http://acme.example.test:3443",holdingSlug:"acme",holdingId:"holding-a"}]};
  const prior = process.env.ERPX_NATIVE_LEGAL_RECORDS_CONFIG, originalFetch = globalThis.fetch;
  const actor = {
    userId:"user-one", holdingSlug:"acme", holdingId:"holding-a", companyId:"company-a",
    assignmentId:"assignment-user-one", branchId:undefined, departmentId:undefined,
    role:"legal_manager", permissions:["legal.read"], authority:{revision:4,assignmentVersion:2},
  } as unknown as WorkContext;
  try {
    process.env.ERPX_NATIVE_LEGAL_RECORDS_CONFIG = JSON.stringify(config);
    const calls: {url:string;init?:RequestInit}[] = [];
    globalThis.fetch = (async (url:RequestInfo|URL,init?:RequestInit) => {
      calls.push({url:String(url),init});
      return Response.json(native);
    }) as typeof fetch;
    expect(await legalReports({} as never, actor)).toEqual(native);
    expect(calls).toHaveLength(1);
    expect(new URL(calls[0]!.url).pathname).toBe("/api/v1/holdings/acme/legal/reports");
    expect(new Headers(calls[0]!.init?.headers).get("x-erpx-context-company")).toBe("company-a");

    // No private configuration: fail closed with no SQL fallback.
    process.env.ERPX_NATIVE_LEGAL_RECORDS_CONFIG = "";
    await expect(legalReports({} as never, actor)).rejects.toMatchObject({status:503,code:"NATIVE_LEGAL_UNAVAILABLE"});
    // Authorization still fails before transport configuration is consulted.
    const deniedActor = {...actor, permissions:[]} as unknown as WorkContext;
    await expect(legalReports({} as never, deniedActor)).rejects.toMatchObject({status:403,code:"PERMISSION_REQUIRED"});

    // Native authority denial is passed through unchanged.
    process.env.ERPX_NATIVE_LEGAL_RECORDS_CONFIG = JSON.stringify(config);
    globalThis.fetch = (async () => Response.json({error:{code:"PERMISSION_REQUIRED",message:"Denied"}},{status:403})) as unknown as typeof fetch;
    await expect(legalReports({} as never, actor)).rejects.toMatchObject({status:403,code:"PERMISSION_REQUIRED",message:"Denied"});
  } finally {
    globalThis.fetch = originalFetch;
    if (prior===undefined) delete process.env.ERPX_NATIVE_LEGAL_RECORDS_CONFIG;
    else process.env.ERPX_NATIVE_LEGAL_RECORDS_CONFIG = prior;
  }
});

it("native Legal retention adapter keeps the exact native projection, auth, errors and fails closed", async () => {
  const { retentionView } = await import("@erpx/legal-server/public/legal/retention");
  const { nativeLegalAuxiliaryRead } = await import("../../../modules/legal/server/src/adapters/native-legal-auxiliary");
  // Exact authoritative projection of the native `retention` read: no SQL text
  // remains in TypeScript and every authoritative field reaches the caller.
  const native = {
    policies: [{id:"policy-one",company_id:"company-a",state:"approved",days:30,version:2}],
    assignment: null,
    requests: [],
  };
  const config = {privateBaseUrl:"http://127.0.0.1:44999",timeoutMs:2000,holdings:[{origin:"http://acme.example.test:3443",holdingSlug:"acme",holdingId:"holding-a"}]};
  const prior = process.env.ERPX_NATIVE_LEGAL_RECORDS_CONFIG, originalFetch = globalThis.fetch;
  const actor = {
    userId:"user-one", holdingSlug:"acme", holdingId:"holding-a", companyId:"company-a",
    assignmentId:"assignment-user-one", branchId:undefined, departmentId:undefined,
    role:"legal_manager", permissions:["legal.read"], authority:{revision:4,assignmentVersion:2},
  } as unknown as WorkContext;
  try {
    process.env.ERPX_NATIVE_LEGAL_RECORDS_CONFIG = JSON.stringify(config);
    const calls: {url:string;init?:RequestInit}[] = [];
    globalThis.fetch = (async (url:RequestInfo|URL,init?:RequestInit) => {
      calls.push({url:String(url),init});
      return Response.json(native);
    }) as typeof fetch;

    // List view: exact response, bounded path and private Company header.
    expect(await retentionView({} as never, actor)).toEqual(native);
    expect(calls).toHaveLength(1);
    expect(new URL(calls[0]!.url).pathname).toBe("/api/v1/holdings/acme/legal/retention");
    expect(new Headers(calls[0]!.init?.headers).get("x-erpx-context-company")).toBe("company-a");

    // Item view: the bridge appends one encoded opaque id segment.
    calls.length = 0;
    await nativeLegalAuxiliaryRead(actor, 'retention', 'item/one');
    expect(new URL(calls[0]!.url).pathname).toBe("/api/v1/holdings/acme/legal/retention/item%2Fone");

    // Authorization still fails before transport configuration is consulted.
    process.env.ERPX_NATIVE_LEGAL_RECORDS_CONFIG = "";
    const deniedActor = {...actor, permissions:[]} as unknown as WorkContext;
    await expect(retentionView({} as never, deniedActor)).rejects.toMatchObject({status:403,code:"PERMISSION_REQUIRED"});
    // No private configuration: fail closed with no SQL fallback.
    await expect(retentionView({} as never, actor)).rejects.toMatchObject({status:503,code:"NATIVE_LEGAL_UNAVAILABLE"});

    // Native authority denial is passed through unchanged.
    process.env.ERPX_NATIVE_LEGAL_RECORDS_CONFIG = JSON.stringify(config);
    globalThis.fetch = (async () => Response.json({error:{code:"NOT_FOUND",message:"Denied"}},{status:404})) as unknown as typeof fetch;
    await expect(retentionView({} as never, actor)).rejects.toMatchObject({status:404,code:"NOT_FOUND",message:"Denied"});
  } finally {
    globalThis.fetch = originalFetch;
    if (prior===undefined) delete process.env.ERPX_NATIVE_LEGAL_RECORDS_CONFIG;
    else process.env.ERPX_NATIVE_LEGAL_RECORDS_CONFIG = prior;
  }
});

it("keeps the approval reviewer-membership and current-route guards in the native contract", async () => {
  const rust = await readFile(new URL("../../../modules/legal/server/src/adapters/legal_approval_sources.rs", import.meta.url), "utf8");
  expect(approvalContract.reviewerMembership).toContain("{assignments}");
  expect(approvalContract.currentRoute).toContain("{approvalInstances}");
  expect(approvalContract.reviewerMembership).toContain("iam_role_allows(a.role,a.company_id,'legal.approve')");
  expect(approvalContract.currentRoute).toContain("state='pending'");
  expect(rust).toContain('include_str!("legal-approval-sources.json")');
  expect(rust).toContain('render_legal_reviewer_membership');
  expect(rust).toContain('render_legal_approval_current_route');
  expect(rust).toContain('286fa722cfa7b01624a03669e3ab6442c9784f6d6ad58fcde4f53cf62530afed');
  let total = 0;
  const walk = async (dir: string) => {
    for (const entry of await readdir(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) await walk(path);
      else if (entry.name.endsWith(".ts")) total += ((await readFile(path, "utf8")).match(/SELECT /g) ?? []).length;
    }
  };
  await walk(resolve(__dirname, "../../../modules/legal/server/src"));
  expect(total).toBeLessThan(41);
  expect(total).toBe(0); // fam22 removed the visibility/prod-scheduled planner consts
});


it("keeps the runtime-gate settings predicate, capability probe and health read in the native contract", async () => {
  const [shared, rust, planSources] = await Promise.all([
    readFile(new URL("../../../modules/legal/server/src/adapters/legal/runtime-gate.ts", import.meta.url), "utf8"),
    readFile(new URL("../../../modules/legal/server/src/adapters/legal_runtime_gate_sources.rs", import.meta.url), "utf8"),
    readFile(new URL("../../../modules/legal/server/src/adapters/legal-read-plan-sources.json", import.meta.url), "utf8"),
  ]);
  expect(shared.match(/SELECT /g) ?? []).toHaveLength(0);
  expect(shared).toContain("legal-runtime-gate-sources.json");
  expect(runtimeContract.settingsPredicate).toContain("{companyExpression}");
  expect(runtimeContract.settingsPredicate).toContain("{aiEnabled}");
  expect(runtimeContract.settingsPredicate).toContain("{scheduledFeaturePredicate}");
  expect(runtimeContract.capabilityProbe).toContain("{predicate}");
  expect(runtimeContract.health).toContain("FROM legal_runtime_health");
  expect(rust).toContain('include_str!("legal-runtime-gate-sources.json")');
  expect(rust).toContain('render_legal_runtime_predicate');
  expect(rust).toContain('render_legal_capability_probe');
  expect(rust).toContain('5364f62235b3dd24ee136f4f62c903101acb29845924cf3ac74ad301fcb51c9e');
  // retire.legal.next-read-family-11: the capability kinds splice one
  // validated scheduled segment instead of the hardcoded TRUE tail.
  const reads = JSON.parse(planSources) as Record<string, string>;
  for (const kind of ["legal_rd_runtime_capability", "legal_rd_runtime_capability_ai"]) {
    expect(reads[kind].match(/__SCHED__/g) ?? []).toHaveLength(1);
    expect(reads[kind].match(/\?/g) ?? []).toHaveLength(1);
    expect(reads[kind]).not.toContain("AND TRUE");
  }
  expect(shared).toContain("scheduledFeaturePredicate('runtime_legal_settings.company_id','legal')");
  expect(shared).toContain("'legal_rd_runtime_capability_ai' : 'legal_rd_runtime_capability'");
  const planRust = await readFile(new URL("../../../modules/legal/server/src/adapters/native_read_plan.rs", import.meta.url), "utf8");
  expect(planRust).toContain("plan_runtime_capability");
  expect(planRust).toContain("RUNTIME_PROD_SCHEDULED");
  expect(planRust).toContain("86a1e77037d74e0da5870530ae1c7f11dc5544e47976d60789ee4cc31ef5e56a");
  // retire.legal.next-read-family-12: invitation share kinds embed the same
  // runtime-settings predicate and splice the same scheduled slot.
  for (const kind of ["legal_rd_invitation_share", "legal_rd_invitation_share_enforced"]) {
    expect(reads[kind].match(/__SCHED__/g) ?? []).toHaveLength(1);
    expect(reads[kind].match(/\?/g) ?? []).toHaveLength(2);
    expect(reads[kind]).toContain("runtime_legal_settings.enabled AND __SCHED__)");
  }
  expect(reads["legal_rd_invitation_share"]).toContain("AND __SCHED__) AND TRUE");
  expect(reads["legal_rd_invitation_share_enforced"]).toContain("legal_queued_clock");
  expect(planRust).toContain("INVITATION_SHARE_KINDS");
  // retire.legal.next-read-family-13: portal enforced kinds embed the portal
  // purchase predicate, whose scheduled segment is scoped to i.company_id.
  for (const [kind, binds] of [["legal_rd_portal_share_enforced", 4], ["legal_rd_portal_shares_enforced", 3], ["legal_rd_portal_snapshot_image_enforced", 6]] as const) {
    expect(reads[kind].match(/__SCHED__/g) ?? []).toHaveLength(1);
    expect(reads[kind].match(/\?/g) ?? []).toHaveLength(binds);
    expect(reads[kind]).toContain("AND __SCHED__)");
    expect(reads[kind]).toContain("legal_portal_purchase_clock");
    expect(reads[kind]).not.toContain("AND TRUE)");
  }
  expect(planRust).toContain("PORTAL_ENFORCED_SCHED_KINDS");
  expect(planRust).toContain("plan_portal_enforced_scheduled");
  // retire.legal.next-read-family-14: service register + ops hold-preview
  // enforced kinds embed legalReadScope's release segment (scheduled, or
  // the manager release) as a __SCHED__ slot with trailing [dim, scheduled].
  for (const [kind, binds] of [["legal_rd_service_items_n_enf", 17], ["legal_rd_service_total_n_enf", 16], ["legal_rd_service_counts_n_enf", 6], ["legal_rd_service_items_r_enf", 18], ["legal_rd_service_total_r_enf", 17], ["legal_rd_service_counts_r_enf", 7], ["legal_rd_ops_hold_preview_n_enf", 7], ["legal_rd_ops_hold_preview_r_enf", 8]] as const) {
    expect(reads[kind].match(/__SCHED__/g) ?? []).toHaveLength(1);
    expect(reads[kind].match(/\?/g) ?? []).toHaveLength(binds);
    expect(reads[kind]).toContain("AND __SCHED__");
    expect(reads[kind]).toContain("legal_purchase_clock");
    expect(reads[kind]).not.toContain("AND TRUE");
  }
  expect(planRust).toContain("READ_SCOPE_ENFORCED_SCHED_KINDS");
  expect(planRust).toContain("plan_read_scope_enforced_scheduled");
});


it("keeps the access visibility member guard in the native contract with fixed native reads and guards", async () => {
  const [shared, rust] = await Promise.all([
    readFile(new URL("../../../modules/legal/server/src/adapters/legal/access.ts", import.meta.url), "utf8"),
    readFile(new URL("../../../modules/legal/server/src/adapters/legal_access_sources.rs", import.meta.url), "utf8"),
  ]);
  expect(shared.match(/SELECT /g) ?? []).toHaveLength(0);
  expect(shared).toContain("legal-access-sources.json");
  expect(accessContract.visibilityMemberGuard).toContain("{alias}");
  expect(shared).toContain("legal_rd_eligible_probe");
  expect(shared).not.toContain('LEGAL_RD_ELIGIBLE_PROBE');
  expect(shared).toContain("legal_rd_member_edit_point");
  expect(shared).not.toContain('LEGAL_RD_MEMBER_EDIT_POINT');
  expect(shared).toContain("legal_guard_items_preparation");
  expect(shared).not.toContain('LEGAL_GUARD_ITEMS_PREPARATION');
  expect(rust).toContain('include_str!("legal-access-sources.json")');
  expect(rust).toContain('render_legal_visibility_member_guard');
  expect(rust).toContain('3c3fac29cdeec1715348d9d136b884a3d09a91322aab0a2f0c7983b1da954de6');
});


it("keeps the operations register, recursive hold preview and rule-impact reads in the native contract", async () => {
  const [shared, rust] = await Promise.all([
    readFile(new URL("../../../modules/legal/server/src/adapters/legal/operations.ts", import.meta.url), "utf8"),
    readFile(new URL("../../../modules/legal/server/src/adapters/legal_operations_sources.rs", import.meta.url), "utf8"),
  ]);
  expect(shared.match(/SELECT /g) ?? []).toHaveLength(0);
  expect(shared).not.toContain("legal-operations-sources.json"); // native-only fail-closed; JSON/Rust contract below remains pinned
  expect(shared).not.toContain("fill(contract.registerRows");
  expect(shared).toContain("legal_rd_ops_register_rows_open");
  expect(shared).not.toContain('LEGAL_RD_OPS_REGISTER_ROWS_OPEN');
  expect(shared).toContain("legal_rd_ops_register_rows_enf");
  expect(shared).not.toContain('LEGAL_RD_OPS_REGISTER_ROWS_ENF');
  expect(shared).not.toContain("NATIVE_LEGAL_READ_PLAN_INVALID"); // registerRows delegates segment validation to the native planner (fam21)
  expect(shared).toContain("legal_rd_ops_hold_preview_n_open");
  expect(shared).not.toContain('LEGAL_RD_OPS_HOLD_PREVIEW_N_OPEN');
  expect(shared).toContain("legal_rd_ops_hold_preview_n_enf");
  expect(shared).not.toContain('LEGAL_RD_OPS_HOLD_PREVIEW_N_ENF');
  expect(shared).toContain("legal_rd_ops_hold_preview_r_open");
  expect(shared).not.toContain('LEGAL_RD_OPS_HOLD_PREVIEW_R_OPEN');
  expect(shared).toContain("legal_rd_ops_hold_preview_r_enf");
  expect(shared).not.toContain('LEGAL_RD_OPS_HOLD_PREVIEW_R_ENF');
  expect(operationsContract.registerRows).toBe(
    "SELECT i.*,t.data FROM legal_items i JOIN {table} t ON t.item_id=i.id WHERE {visibility} AND {purchase} AND i.kind=? ORDER BY i.id LIMIT 10001",
  );
  expect(operationsContract.holdPreview).toContain(
    "WITH RECURSIVE linked(id) AS (SELECT ?::text UNION SELECT l.target_id FROM linked t JOIN legal_links l ON l.source_id=t.id WHERE l.relation IN ('evidence','derived','amends','obligation'))",
  );
  expect(operationsContract.holdPreview).toContain("{visibility} AND {purchase}");
  expect(rust).toContain('include_str!("legal-operations-sources.json")');
  expect(rust).toContain('render_legal_register_rows');
  expect(rust).toContain('render_legal_hold_preview');
  expect(rust).toContain('3016fe25f76067a306bc08dab6fa11187a892ebb6dd29f647b4a26b1df507877');
});


it("keeps the record-source guards in the native contract", async () => {
  const [shared, rust] = await Promise.all([
    readFile(new URL("../../../modules/legal/server/src/adapters/record-purchases.ts", import.meta.url), "utf8"),
    readFile(new URL("../../../modules/legal/server/src/adapters/legal_record_sources.rs", import.meta.url), "utf8"),
  ]);
  expect(shared.match(/SELECT /g) ?? []).toHaveLength(0);
  expect(shared).toContain("legal-record-sources.json");
  expect(shared).toContain("fill(contract.nativeSource");
  expect(shared).toContain("fill(contract.actualSource");
  expect(shared).not.toContain("fill(contract.workspaceGuard"); // 28 native guard kinds; no fill fallback remains
  expect(shared).not.toContain("'legal_rd_record_workspace_guard_n_true_enf'");
  expect(shared).not.toContain("'legal_rd_record_workspace_guard_n_true_enf_prod'");
  expect(shared).not.toContain("'legal_rd_record_workspace_guard_n_true_eng'");
  expect(shared).not.toContain("'legal_rd_record_workspace_guard_n_true_enf_built'");
  expect(shared).not.toContain("'legal_rd_record_workspace_guard_r_false_mgr_built'");
  expect(shared).not.toContain("NATIVE_LEGAL_READ_PLAN_INVALID");
  expect(recordContract.nativeSource).toContain("FROM legal_items legal_native");
  expect(recordContract.nativeSource).toContain("{scope}");
  expect(recordContract.nativeSource).toContain("{permission}");
  expect(recordContract.nativeSource).toContain("{assignment}");
  expect(recordContract.nativeSource).toContain("{release}");
  expect(recordContract.nativeSource).toContain("{purchase}");
  expect(recordContract.actualSource).toBe(
    "EXISTS(SELECT 1 FROM legal_items actual_legal_source WHERE actual_legal_source.id={id})",
  );
  expect(recordContract.workspaceGuard).toBe(
    "SELECT 1 FROM workspace_records WHERE module_id='legal' AND id=? AND {scope}",
  );
  expect(rust).toContain('include_str!("legal-record-sources.json")');
  expect(rust).toContain('render_legal_native_source');
  expect(rust).toContain('render_legal_actual_source');
  expect(rust).toContain('render_legal_workspace_guard');
  expect(rust).toContain('87383a387e26c6a0b271882ec448a6168421c23e7f111ebc3ab672171db64038');
});


it("keeps the integrations task, approval and calendar reads in the native contract", async () => {
  const [shared, rust] = await Promise.all([
    readFile(new URL("../../../modules/legal/server/src/adapters/legal/integrations.ts", import.meta.url), "utf8"),
    readFile(new URL("../../../modules/legal/server/src/adapters/legal_integrations_sources.rs", import.meta.url), "utf8"),
  ]);
  expect(shared.match(/SELECT /g) ?? []).toHaveLength(0);
  expect(shared).not.toContain("legal-integrations-sources.json"); // fallbacks deleted; native-only fail-closed
  expect(shared).not.toContain("fill(contract.tasks");
  expect(shared).not.toContain("fill(contract.approvals");
  expect(shared).not.toContain("fill(contract.calendarRows");
  expect(shared).toContain("NATIVE_LEGAL_READ_PLAN_INVALID");
  expect(integrationsContract.tasks).toContain("FROM {table} f JOIN legal_items i");
  expect(integrationsContract.tasks).toContain("{visibility} AND {purchase}");
  expect(integrationsContract.tasks).toContain("LIMIT 200");
  expect(integrationsContract.approvals).toContain("({approvalInstances}) ai");
  expect(integrationsContract.approvals).toContain("({approvalSteps}) st");
  expect(integrationsContract.approvals).toContain("iam_same_person");
  expect(integrationsContract.calendarBase).toBe(
    "SELECT id,id item_id,title,description,due_date,timezone,department_id,branch_id,owner_id,state,version,company_id,classification,kind,created_by FROM legal_items",
  );
  expect(integrationsContract.calendarFeature).toContain("FROM {table} f JOIN legal_items i");
  expect(integrationsContract.calendarRows).toContain("FROM ({sources}) i");
  expect(integrationsContract.calendarRows).toContain("LIMIT ?");
  expect(rust).toContain('include_str!("legal-integrations-sources.json")');
  expect(rust).toContain('render_legal_tasks');
  expect(rust).toContain('render_legal_approvals');
  expect(rust).toContain('render_legal_calendar_feature');
  expect(rust).toContain('render_legal_calendar_rows');
  expect(rust).toContain('ba25c8d2234a49630ba7df9caaa14b5c47642700a28da066c7872749a7b24e13');
});


it("keeps the register list, count, hold and link reads in the native contract with hold-preservable guards", async () => {
  const [shared, rust] = await Promise.all([
    readFile(new URL("../../../modules/legal/server/src/adapters/legal/service.ts", import.meta.url), "utf8"),
    readFile(new URL("../../../modules/legal/server/src/adapters/legal_service_sources.rs", import.meta.url), "utf8"),
  ]);
  expect(shared.match(/SELECT /g) ?? []).toHaveLength(0);
  expect(shared).toContain("legal-service-sources.json");
  expect(shared).toContain("fill(contract.listClause");
  expect(shared).toContain("legal_rd_service_items_n_open");
  expect(shared).not.toContain('LEGAL_RD_SERVICE_ITEMS_N_OPEN');
  expect(shared).toContain("legal_rd_service_total_n_open");
  expect(shared).not.toContain('LEGAL_RD_SERVICE_TOTAL_N_OPEN');
  expect(shared).toContain("legal_rd_service_counts_n_open");
  expect(shared).not.toContain('LEGAL_RD_SERVICE_COUNTS_N_OPEN');
  expect(shared).toContain("legal_rd_service_holds_n");
  expect(shared).not.toContain('LEGAL_RD_SERVICE_HOLDS_N');
  expect(shared).toContain("legal_rd_service_links_n");
  expect(shared).not.toContain('LEGAL_RD_SERVICE_LINKS_N');
  expect(shared).toContain('legal_guard_hold_preservable');
  expect(shared).not.toContain('LEGAL_GUARD_HOLD_PRESERVABLE');
  expect(shared).toContain('legal_guard_hold_sources_preservable');
  expect(shared).not.toContain('LEGAL_GUARD_HOLD_SOURCES_PRESERVABLE');
  expect(shared).toContain('legal_guard_settings_enabled');
  expect(shared).not.toContain('LEGAL_GUARD_SETTINGS_ENABLED');
  expect(serviceContract.listClause.startsWith("{visibility} AND (?::text IS NULL OR i.kind=?)")).toBe(true);
  expect(serviceContract.listClause).toContain("SELECT 1 FROM legal_documents d");
  expect(serviceContract.listClause).toContain("SELECT 1 FROM legal_document_inspections x");
  expect(serviceContract.total).toBe(
    "SELECT count(*)::int n FROM legal_items i WHERE {clause} AND {purchase}",
  );
  expect(serviceContract.stateCounts).toBe(
    "SELECT i.state,count(*)::int count FROM legal_items i WHERE {visibility} AND {purchase} GROUP BY i.state",
  );
  expect(serviceContract.holds).toContain("{holdScope}");
  expect(serviceContract.holds).toContain("acknowledged_at");
  expect(serviceContract.links).toContain("{linkScope}");
  expect(rust).toContain('include_str!("legal-service-sources.json")');
  expect(rust).toContain('render_legal_list_clause');
  expect(rust).toContain('render_legal_total');
  expect(rust).toContain('render_legal_state_counts');
  expect(rust).toContain('render_legal_holds');
  expect(rust).toContain('render_legal_links');
  expect(rust).toContain('b97ae8e89901370b82020c1a1e7cb8f1d56e3ff89187640a4c996feeb1ed07ce');
});


it("keeps the purchase authority, configuration, witness and replay reads in the native contract", async () => {
  const [shared, rust] = await Promise.all([
    readFile(new URL("../../../modules/legal/server/src/adapters/purchases.ts", import.meta.url), "utf8"),
    readFile(new URL("../../../modules/legal/server/src/adapters/legal_purchases_sources.rs", import.meta.url), "utf8"),
  ]);
  expect(shared.match(/SELECT /g) ?? []).toHaveLength(0);
  expect(shared).not.toContain("legal-purchases-sources.json");
  expect(shared).not.toContain("fill(contract.authority");
  expect(shared).not.toContain("fill(contract.sourceWitness");
  expect(shared).not.toContain("fill(contract.featureImage");
  expect(shared).toContain("LEGAL_SOURCE_WITNESS_KIND_UNKNOWN");
  expect(shared).toContain("'legal_rd_configuration_settings'");
  expect(shared).toContain("'legal_rd_item_image'");
  expect(shared).toContain("'legal_rd_command_receipt'");
  expect((shared.match(/legalItemsByIdCompanyHead\(/g) ?? [])).toHaveLength(0);
  expect(purchasesContract.authority).toBe(
    "SELECT {assignment} allowed FROM ({actorScope}) legal_current_scope",
  );
  expect(purchasesContract.sourceWitness).toContain("'route',(SELECT to_jsonb(ar) FROM legal_approval_routes ar WHERE ar.item_id=i.id)");
  expect(purchasesContract.sourceWitness).toContain("(SELECT to_jsonb(rp) FROM legal_retention_policies rp WHERE rp.id=ra.policy_id)");
  expect(purchasesContract.sourceWitness).toContain("FROM ({features}) feature))::text image");
  expect(purchasesContract.featureImage).toBe(
    "SELECT to_jsonb(f) image FROM {table} f WHERE f.item_id=i.id",
  );
  expect(rust).toContain('include_str!("legal-purchases-sources.json")');
  expect(rust).toContain('render_legal_authority');
  expect(rust).toContain('render_legal_source_witness');
  expect(rust).toContain('render_legal_feature_image');
  expect(rust).toContain('f15fcfa3a5e258d4b36dfed2c0b5039e797a61da77ceef8f69f675a3bc69b10d');
});


it("keeps the portal image fields and release guard in the native contract", async () => {
  const [shared, rust] = await Promise.all([
    readFile(new URL("../../../modules/legal/server/src/adapters/portal-purchases.ts", import.meta.url), "utf8"),
    readFile(new URL("../../../modules/legal/server/src/adapters/legal_portal_purchases_sources.rs", import.meta.url), "utf8"),
  ]);
  expect(shared.match(/SELECT /g) ?? []).toHaveLength(0);
  expect(shared).toContain("legal-portal-purchases-sources.json");
  expect(shared).toContain("contract.portalImageFields");
  expect(shared).toContain("legal_rd_portal_release_probe"); expect(shared).not.toContain("LEGAL_RD_PORTAL_RELEASE_PROBE");
  expect(portalContract.portalImageFields).toContain("'settings',(SELECT to_jsonb(settings) FROM legal_settings settings");
  expect(portalContract.portalImageFields).toContain("'billing',(SELECT jsonb_agg(to_jsonb(entry) ORDER BY entry.id)");
  expect((portalContract.portalImageFields.match(/SELECT /g) ?? [])).toHaveLength(5);
  expect(portalContract.releaseProbe).toBe(
    "SELECT 1 FROM (SELECT ?::text company_id) legal_portal_release WHERE {scheduledFeaturePredicate}",
  );
  expect(rust).toContain('include_str!("legal-portal-purchases-sources.json")');
  expect(rust).toContain('legal_portal_image_fields_sql');
  expect(rust).toContain('render_legal_portal_release_probe');
  expect(rust).toContain('054dba4eb26908ac6ec28cd79413f57a1490f2b6faf394ef207047c9b9b8c889');
});


it("keeps the owner version guard and active preservation read in the native attachment contract", async () => {
  const [shared, rust] = await Promise.all([
    readFile(new URL("../../../modules/legal/server/src/adapters/attachments-service-facts.ts", import.meta.url), "utf8"),
    readFile(new URL("../../../modules/legal/server/src/adapters/legal_attachment_facts_sources.rs", import.meta.url), "utf8"),
  ]);
  expect(shared.match(/SELECT /g) ?? []).toHaveLength(0);
  expect(shared).not.toContain("fill(contract.");
  expect(shared).toContain("nativeLegalGuard('legal_guard_attachment_owner_version'"); expect(shared).not.toContain('LEGAL_GUARD_ATTACHMENT_OWNER_VERSION');
  expect(shared).toContain('legal_rd_attachment_file_preservations'); expect(shared).not.toContain('LEGAL_RD_ATTACHMENT_FILE_PRESERVATIONS');
  expect(attachmentContract.ownerVersionGuard).toBe(
    "EXISTS(SELECT 1 FROM {table} WHERE id=? AND company_id=? AND version=?{extra})",
  );
  expect(attachmentContract.filePreservations).toContain("SELECT p.item_id FROM legal_file_preservations p");
  expect(attachmentContract.filePreservations).toContain("FROM ({attachmentLinks}) link");
  expect(attachmentContract.filePreservations).toContain("JOIN ({attachmentSets}) set_row");
  expect(attachmentContract.filePreservations).toContain(") active LIMIT 1");
  expect((attachmentContract.filePreservations.match(/SELECT /g) ?? [])).toHaveLength(3);
  expect(rust).toContain('include_str!("legal-attachment-facts-sources.json")');
  expect(rust).toContain('render_legal_owner_version_guard');
  expect(rust).toContain('render_legal_file_preservations');
  expect(rust).toContain('0461327e3e3335332147a3d01a1e40597ec3a841ce0f7d970afebbf5afb21bca');
});


it("keeps the canonical attachment image and current-assignment probe in the native contract", async () => {
  const [shared, rust] = await Promise.all([
    readFile(new URL("../../../modules/legal/server/src/adapters/canonical-attachment-read.ts", import.meta.url), "utf8"),
    readFile(new URL("../../../modules/legal/server/src/adapters/legal_canonical_attachment_sources.rs", import.meta.url), "utf8"),
  ]);
  expect(shared.match(/SELECT /g) ?? []).toHaveLength(0);
  expect(shared).not.toContain("legal-canonical-attachment-sources.json");
  expect(shared).not.toContain("fill(contract.image");
  expect(shared).not.toContain("fill(contract.currentScope");
  expect(shared).toContain("legal_rd_canonical_attachment_image"); expect(shared).not.toContain("LEGAL_RD_CANONICAL_ATTACHMENT_IMAGE");
  expect(shared).toContain("legal_rd_canonical_current_scope_"); expect(shared).not.toContain("LEGAL_RD_CANONICAL_CURRENT_SCOPE_");
  expect(canonicalContract.image).toContain("jsonb_build_object('owner',?::jsonb,'settings',(SELECT to_jsonb(s) FROM legal_settings s");
  expect(canonicalContract.image).toContain("'disposals',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.document_id)");
  expect(canonicalContract.image).toContain("'holds',{holds}");
  expect(canonicalContract.image).toContain("'destructions',{destructions}");
  expect(canonicalContract.image).toContain("'uploads',({uploads}WHERE share.item_id=i.id)");
  expect((canonicalContract.image.match(/SELECT /g) ?? [])).toHaveLength(2);
  expect(canonicalContract.currentScope).toBe(
    "SELECT 1 FROM({actorScope})workforce_actor_scope WHERE {where}",
  );
  expect(rust).toContain('include_str!("legal-canonical-attachment-sources.json")');
  expect(rust).toContain('render_legal_canonical_image');
  expect(rust).toContain('render_legal_canonical_current_scope');
  expect(rust).toContain('0663245d9f91c41f44fb8d68a9c13480a3e8ad535713785428ee848ebf467e3c');
});
