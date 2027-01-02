/** Explicit byte-preserving development storage adjudication; preview by default. */
import { userInfo } from "node:os";
import { dirname, join } from "node:path";
import { LocalFileStore } from "@erpx/platform-runtime-server/adapters/runtime/filesystem";
import { getRuntime, closeRuntime } from "@erpx/platform-runtime-server/adapters/runtime/env";
import { resourceSlots, registeredResources } from "@erpx/platform-runtime-ui/lib/holding-registry";
import { reconcileAttachmentStorage } from "@erpx/files-server/public/attachments/migration";
import { activeHoldingHosts } from "@erpx/platform-runtime-ui/lib/holding-hosts";
import { orphanObjectReferences, preserveUnreferencedFiles, sealUnreferencedStoredObjects } from "@erpx/files-server/public/attachments/orphan-preservation";

const apply=process.argv.includes("--apply"),env=getRuntime();
if(env.ERPX_ENVIRONMENT!=="local")throw new Error("DEVELOPMENT_FILE_PRESERVATION_ONLY");
try {
  const holdings=[];
  for(const slot of resourceSlots(env)) {
    const {write,files}=registeredResources(env,slot.id),slug=activeHoldingHosts().find(host=>host.holdingId===slot.id)?.holdingSlug;
    if(!slug)throw new Error(`HOLDING_SLUG_UNRESOLVED:${slot.id}`);
    const context={holdingId:slot.id,holdingSlug:slug},database=await write.prepare("SELECT current_database() name").first<{name:string}>();
    if(!database||!/^erpx_dev_/.test(database.name))throw new Error("LOCAL_DEVELOPMENT_STORE_REQUIRED");
    const report=await reconcileAttachmentStorage(write,files,{verifyChecksums:true},context);
    const references=await orphanObjectReferences(write,report.orphanObjects,context),eligible=report.orphanObjects.filter(key=>!key.startsWith("legal/")&&!references.get(key)!.length);
    const blocked=report.orphanObjects.filter(key=>!eligible.includes(key)).map(key=>({objectKey:key,references:references.get(key),reason:key.startsWith("legal/")?"Legal owner decision required":"Persisted text/JSON reference requires owner investigation"}));
    const common={db:write,files,objectKeys:eligible,operatorId:`os:${userInfo().username}`,reason:"Preserve every byte and version outside canonical Company quota pending a record-owner decision; grant no file access."};
    const moved=apply&&eligible.length?files instanceof LocalFileStore
      ?await preserveUnreferencedFiles({...common,holding:context,files,preservationRoot:join(dirname(files.root),`preserved-orphans-${slot.id}`)})
      :await sealUnreferencedStoredObjects({...common,holding:context,storeId:slot.id}):[];
    holdings.push({holdingId:slot.id,orphanCount:report.orphanObjects.length,eligible,blocked,preserved:moved,
      after:apply?await reconcileAttachmentStorage(write,files,{verifyChecksums:true},context):null});
  }
  console.log(JSON.stringify({mode:apply?"preserve-pending-owner":"read-only-preview",ownershipAssigned:false,bytesDeleted:false,holdings},null,2));
} finally { await closeRuntime(); }
