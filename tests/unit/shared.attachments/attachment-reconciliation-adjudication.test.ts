import { describe,expect,it } from "vitest";
import { readFile } from "node:fs/promises";
import { buildAttachmentAdjudicationManifest,holdingAttachmentReconciliationReady,type AttachmentReconciliationSnapshot } from "@erpx/files-server/public/attachments/reconciliation-adjudication";
import { ephemeralFilesActor,validatedOfflineFilesConfig } from "../../../scripts/local/offline-files-config";
import { selectedHoldingIds } from "../../../scripts/local/reconcile-holdings-selector";

function cleanStorage(){
  return {unknownOwnership:0,unavailable:0,sealedMalware:0,unknownOwnershipSources:[],unavailableSources:[],crossCompanyLinks:[],crossCompanyIntents:[],crossCompanyStorage:[],crossCompanyDerivatives:[],crossCompanyPublications:[],missingObjects:[],sizeMismatches:[],checksumMismatches:[],missingLedger:[],orphanObjects:[],quotaDeltaBytes:0,duplicateLedgerObjects:0};
}

function cleanSnapshot():AttachmentReconciliationSnapshot{
  return {
    apply:true,verifyChecksums:true,final:true,freezeConfirmed:true,gateReady:true,
    scanner:{enabled:true,ready:true,error:null},preview:{ready:true,error:null},billing:{ready:true},
    billingReconciliation:{ready:true,report:cleanStorage()},
    results:[{holdingId:"h001",backfill:{unknown:[]},specialized:{unknown:[]},reconciliation:cleanStorage()}],
  };
}

describe("attachment reconciliation adjudication manifest",()=>{
  it("merges one immutable source's blockers without guessing a replacement purpose",()=>{
    const snapshot=cleanSnapshot(),sourceId="attachment-legacy-leave-1",storage=snapshot.results[0]!.reconciliation;
    snapshot.gateReady=false;
    snapshot.results[0]!.backfill.unknown.push({id:sourceId,ownerType:"leave_request",ownerId:"leave-1",reason:"POLICY_UNKNOWN",targetCompanyId:"acme-co"});
    storage.unknownOwnership=1;storage.unknownOwnershipSources=[sourceId];storage.unavailable=1;
    storage.unavailableSources=[{id:sourceId,companyId:null,ownerType:"leave_request",ownerId:"leave-1",purpose:"leave evidence",mediaType:"application/pdf",bytes:1024,sourceState:"quarantined",scanAttempt:null,scanState:null,scanResult:null,scanError:null}];
    storage.missingLedger=[sourceId];storage.quotaDeltaBytes=-1024;
    snapshot.billing.ready=false;snapshot.billingReconciliation.ready=false;snapshot.billingReconciliation.report.orphanObjects=["billing/unknown-object"];

    const manifest=buildAttachmentAdjudicationManifest(snapshot),source=manifest.items.find(item=>item.subject.id===sourceId);
    expect(source?.blockers).toEqual(["company_scope_unassigned","missing_ledger","policy_unknown","unavailable_source"]);
    expect(source?.allowedResolutions).toContain("confirm canonical owner and an existing policy from source-record evidence");
    expect(source?.findings).toContainEqual(expect.objectContaining({blocker:"policy_unknown",details:expect.objectContaining({targetCompanyId:"acme-co"})}));
    expect(source?.decision).toEqual({status:"pending",resolution:null,evidenceReferences:[],decidedBy:null,decidedAt:null,notes:null});
    expect(manifest.items).toEqual(expect.arrayContaining([
      expect.objectContaining({scope:{kind:"holding",id:"h001"},subject:{kind:"scope",id:"quota"},blockers:["quota_delta"]}),
      expect.objectContaining({scope:{kind:"billing",id:"control"},subject:{kind:"storage_object",id:"billing/unknown-object"},blockers:["orphan_object"]}),
    ]));
    expect(manifest.computedGateReady).toBe(false);
    expect(JSON.stringify(manifest)).not.toContain("medical_certificate");
    expect(JSON.stringify(manifest)).not.toContain("leave_supporting_photo");
    expect(buildAttachmentAdjudicationManifest(snapshot)).toEqual(manifest);
  });

  it("requires a complete source inventory and flags security-scope corruption as critical",()=>{
    const snapshot=cleanSnapshot(),storage=snapshot.results[0]!.reconciliation;
    snapshot.gateReady=false;storage.unavailable=2;storage.crossCompanyLinks=["link-cross-company"];
    const manifest=buildAttachmentAdjudicationManifest(snapshot);
    expect(manifest.items).toEqual(expect.arrayContaining([
      expect.objectContaining({subject:{kind:"scope",id:"unavailable-source-inventory"},blockers:["unavailable_inventory_incomplete"],blocksGate:true}),
      expect.objectContaining({subject:{kind:"legacy_record",id:"link-cross-company"},severity:"critical",blockers:["cross_company_link"],blocksGate:true}),
    ]));
    expect(manifest.prohibitedShortcuts).toContain("copy or link evidence across Companies");
    expect(holdingAttachmentReconciliationReady(snapshot.results[0]!)).toBe(false);
  });

  it("produces an empty, gate-ready worklist only for a frozen verified clean snapshot",()=>{
    const snapshot=cleanSnapshot(),manifest=buildAttachmentAdjudicationManifest(snapshot);
    expect(holdingAttachmentReconciliationReady(snapshot.results[0]!)).toBe(true);
    expect(manifest).toMatchObject({schemaVersion:1,readOnly:true,reportedGateReady:true,computedGateReady:true,summary:{items:0,blockingItems:0,reviewOnlyItems:0,blockerCounts:{}},items:[]});

    snapshot.final=false;snapshot.gateReady=false;
    const nonFinal=buildAttachmentAdjudicationManifest(snapshot);
    expect(nonFinal.items).toContainEqual(expect.objectContaining({subject:{kind:"scope",id:"final-reconciliation"},blockers:["final_reconciliation_required"]}));
    expect(nonFinal.computedGateReady).toBe(false);
  });

  it("streams large reconciliation JSON instead of using Bun's truncated console output",async()=>{
    const reconciler=await readFile("scripts/local/reconcile-attachments.ts","utf8");
    expect(reconciler).toContain("process.stdout.write");
    expect(reconciler).not.toContain("console.log(JSON.stringify");
  });

  it("enrolls exact Files companies per Holding and preserves the real system pair",()=>{
    const pair={systemUserId:"files-system-user",systemAssignmentId:"files-system-assignment"};
    const source=JSON.stringify({version:1,holdings:[{holdingId:"h001",holdingSlug:"simulation",origin:"https://simulation.erpxbrowser.test",host:"simulation.erpxbrowser.test",...pair},{holdingId:"h009",holdingSlug:"other",...pair}]});
    const parsed=JSON.parse(validatedOfflineFilesConfig(source,{h001:["acme-co","acme-co","beta-co"]}));
    expect(parsed.version).toBe(1);
    expect(parsed.holdings).toEqual([
      {holdingId:"h001",holdingSlug:"simulation",origin:"https://simulation.erpxbrowser.test",host:"simulation.erpxbrowser.test",...pair,companyId:"acme-co"},
      {holdingId:"h001",holdingSlug:"simulation",origin:"https://simulation.erpxbrowser.test",host:"simulation.erpxbrowser.test",...pair,companyId:"beta-co"},
    ]);
  });

  it("rejects the ephemeral stub pair outside an explicit ephemeral scope",()=>{
    const source=JSON.stringify({holdings:[{holdingId:"h001",origin:"https://simulation.erpxbrowser.test",...ephemeralFilesActor}]});
    expect(()=>validatedOfflineFilesConfig(source,{h001:["acme-co"]})).toThrow("OFFLINE_FILES_SYSTEM_PAIR_STUB_REJECTED:h001");
    expect(JSON.parse(validatedOfflineFilesConfig(source,{h001:["acme-co"]},{allowEphemeralStub:true})).holdings).toEqual([{holdingId:"h001",origin:"https://simulation.erpxbrowser.test",host:"simulation.erpxbrowser.test",...ephemeralFilesActor,companyId:"acme-co"}]);
  });

  it("requires a complete real system pair unless the ephemeral stub is allowed",()=>{
    const missing=JSON.stringify({holdings:[{holdingId:"h001",origin:"https://simulation.erpxbrowser.test"}]});
    expect(()=>validatedOfflineFilesConfig(missing,{h001:["acme-co"]})).toThrow("OFFLINE_FILES_SYSTEM_PAIR_MISSING:h001");
    expect(JSON.parse(validatedOfflineFilesConfig(missing,{h001:["acme-co"]},{allowEphemeralStub:true})).holdings[0]).toMatchObject({host:"simulation.erpxbrowser.test",...ephemeralFilesActor,companyId:"acme-co"});
    const partial=JSON.stringify({holdings:[{holdingId:"h001",systemUserId:"files-system-user"}]});
    expect(()=>validatedOfflineFilesConfig(partial,{h001:["acme-co"]},{allowEphemeralStub:true})).toThrow("OFFLINE_FILES_SYSTEM_PAIR_INVALID:h001");
    const blank=JSON.stringify({holdings:[{holdingId:"h001",systemUserId:"has space",systemAssignmentId:"files-system-assignment"}]});
    expect(()=>validatedOfflineFilesConfig(blank,{h001:["acme-co"]})).toThrow("OFFLINE_FILES_SYSTEM_PAIR_INVALID:h001");
  });

  it("rejects conflicting duplicate ambient Holdings and missing or empty enrollment",()=>{
    const pair={systemUserId:"files-system-user",systemAssignmentId:"files-system-assignment"};
    const conflicting=JSON.stringify({holdings:[{holdingId:"h001",holdingSlug:"one",...pair},{holdingId:"h001",holdingSlug:"two",...pair}]});
    expect(()=>validatedOfflineFilesConfig(conflicting,{h001:["acme-co"]})).toThrow("OFFLINE_FILES_CONFIG_DUPLICATE_HOLDING:h001");
    const identical=JSON.stringify({holdings:[{holdingId:"h001",origin:"https://simulation.erpxbrowser.test",companyId:"ambient-a",...pair},{holdingId:"h001",origin:"https://simulation.erpxbrowser.test",companyId:"ambient-b",...pair}]});
    expect(JSON.parse(validatedOfflineFilesConfig(identical,{h001:["acme-co"]})).holdings).toEqual([{holdingId:"h001",origin:"https://simulation.erpxbrowser.test",host:"simulation.erpxbrowser.test",...pair,companyId:"acme-co"}]);
    expect(()=>validatedOfflineFilesConfig(identical,{h002:["acme-co"]})).toThrow("OFFLINE_FILES_CONFIG_HOLDING_MISSING:h002");
    expect(()=>validatedOfflineFilesConfig(identical,{h001:[]})).toThrow("OFFLINE_FILES_ENROLLMENT_EMPTY:h001");
    expect(()=>validatedOfflineFilesConfig(undefined,{h001:["acme-co"]})).toThrow("OFFLINE_FILES_CONFIG_REQUIRED");
    expect(()=>validatedOfflineFilesConfig(JSON.stringify({holdings:{}}),{h001:["acme-co"]})).toThrow("OFFLINE_FILES_CONFIG_REQUIRED");
  });

  it("selects exact reconciliation Holdings and rejects empty, duplicate or unknown selectors",()=>{
    const slots=[{id:"h001"},{id:"h002"},{id:"h003"}];
    expect(selectedHoldingIds(slots,["--apply"])).toEqual(["h001","h002","h003"]);
    expect(selectedHoldingIds(slots,["--holdings=h002,h001"])).toEqual(["h002","h001"]);
    expect(selectedHoldingIds(slots,["--holdings= h002 , h001 "])).toEqual(["h002","h001"]);
    expect(()=>selectedHoldingIds(slots,["--holdings="])).toThrow("RECONCILIATION_HOLDINGS_INVALID");
    expect(()=>selectedHoldingIds(slots,["--holdings=h001,h001"])).toThrow("RECONCILIATION_HOLDINGS_INVALID");
    expect(()=>selectedHoldingIds(slots,["--holdings=h009"])).toThrow("RECONCILIATION_HOLDING_UNKNOWN:h009");
  });

  it("preserves supported no-selector and valid holdings flag forms",()=>{
    const slots=[{id:"h001"},{id:"h002"},{id:"h003"}];
    expect(selectedHoldingIds(slots,[])).toEqual(["h001","h002","h003"]);
    expect(selectedHoldingIds(slots,["--apply","--checksum","--scan","--final"])).toEqual(["h001","h002","h003"]);
    expect(selectedHoldingIds(slots,["--apply","--checksum","--scan","--final","--holdings=h002,h001"])).toEqual(["h002","h001"]);
    expect(selectedHoldingIds(slots,["--apply","--holdings=h002","--checksum"])).toEqual(["h002"]);
    expect(selectedHoldingIds(slots,["--apply","--apply","--holdings=h001"])).toEqual(["h001"]);
    expect(selectedHoldingIds(slots,["--","--apply","--holdings=h001"])).toEqual(["h001"]);
    expect(selectedHoldingIds(slots,["/Users/dev/holdings/bun","/Users/dev/holding-tools/reconcile-attachments.mjs","--apply","--holdings=h003"].slice(2))).toEqual(["h003"]);
    expect(selectedHoldingIds(slots,["bun","/private/tmp/holdings/script.mjs","--apply","--checksum","--scan","--final"].slice(2))).toEqual(["h001","h002","h003"]);
  });

  it("rejects bare, repeated, mistyped and malformed holdings selectors instead of widening scope",()=>{
    const slots=[{id:"h001"},{id:"h002"},{id:"h003"}];
    for(const argv of [
      ["--holdings"],["--holdings","h001"],["--apply","--holdings"],["--holdings=","h001"],
      ["--holdings=h001","--holdings=h002"],["--holdings=h001","--holdings=h001"],["--holdings=h001","--holdings="],["--holdings","--holdings=h001"],["--holdings=h001","--holdings"],
      ["--holding=h001"],["--holdigns=h001"],["--holings=h001"],["--holdins=h001"],["--holdin=h001"],["--hold=h001"],["--holding-ids=h001"],["--HOLDINGS=h001"],["--Holdings=h001"],["-holdings=h001"],["---holdings=h001"],["--holdings:h001"],["holdings=h001"],["--holdings =h001"],["--holdings=h001","--holding=h002"],["--holdings=h001","--HOLDINGS=h002"],
      ["--holdings=h001,"],["--holdings=,h001"],["--holdings=h001,,h002"],["--holdings=h001, ,h002"],["--holdings= , "],["--holdings==h001"],["--holdings=h001;h002"],["--holdings=h001,h001 "],
    ])expect(()=>selectedHoldingIds(slots,argv)).toThrow("RECONCILIATION_HOLDINGS_INVALID");
  });

  it("fails closed on unknown arguments instead of guessing a holdings selector",()=>{
    const slots=[{id:"h001"},{id:"h002"},{id:"h003"}];
    for(const argv of [
      ["--bogus"],["--apply","--bogus"],["extra"],["--apply","extra"],[""],["--env-file=/dev/null","--apply"],["--bun","--apply"],
      ["/path/to/holdings/script.mjs","--apply"],["/holdings/h001"],["--holdings=h001","--bogus"],["--apply","--checksum","--scan","--final","--holdings=h001","--bogus"],["--holdings=h001","positional"],
    ])expect(()=>selectedHoldingIds(slots,argv)).toThrow("RECONCILIATION_HOLDINGS_INVALID");
  });

  it("passes only sliced process.argv to the holdings selector",async()=>{
    const reconciler=await readFile("scripts/local/reconcile-attachments.ts","utf8");
    expect(reconciler).toContain("selectedHoldingIds(slots,process.argv.slice(2))");
    expect(reconciler).not.toContain("selectedHoldingIds(slots,process.argv)");
  });

  it("pins enrollment to the exact https origin host and rejects missing or mismatched authority",()=>{
    const pair={systemUserId:"files-system-user",systemAssignmentId:"files-system-assignment"};
    const valid=JSON.stringify({holdings:[{holdingId:"h001",origin:"https://simulation.erpxbrowser.test",...pair}]});
    expect(JSON.parse(validatedOfflineFilesConfig(valid,{h001:["acme-co"]})).holdings).toEqual([{holdingId:"h001",origin:"https://simulation.erpxbrowser.test",host:"simulation.erpxbrowser.test",...pair,companyId:"acme-co"}]);
    const missingOrigin=JSON.stringify({holdings:[{holdingId:"h001",...pair}]});
    expect(()=>validatedOfflineFilesConfig(missingOrigin,{h001:["acme-co"]})).toThrow("OFFLINE_FILES_ORIGIN_INVALID:h001");
    const httpOrigin=JSON.stringify({holdings:[{holdingId:"h001",origin:"http://simulation.erpxbrowser.test",...pair}]});
    expect(()=>validatedOfflineFilesConfig(httpOrigin,{h001:["acme-co"]})).toThrow("OFFLINE_FILES_ORIGIN_INVALID:h001");
    const portOrigin=JSON.stringify({holdings:[{holdingId:"h001",origin:"https://simulation.erpxbrowser.test:8443",...pair}]});
    expect(()=>validatedOfflineFilesConfig(portOrigin,{h001:["acme-co"]})).toThrow("OFFLINE_FILES_ORIGIN_INVALID:h001");
    const mismatchedHost=JSON.stringify({holdings:[{holdingId:"h001",origin:"https://simulation.erpxbrowser.test",host:"other.erpxbrowser.test",...pair}]});
    expect(()=>validatedOfflineFilesConfig(mismatchedHost,{h001:["acme-co"]})).toThrow("OFFLINE_FILES_HOST_MISMATCH:h001");
  });
});
