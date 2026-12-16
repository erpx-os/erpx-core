import "server-only";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import {legalPortalStorageAllowance} from "@erpx/manage-erpx-server/public/legal-portal-storage-allowance";
import type {PortalAttachmentWrite,PortalAttachmentUnit,PortalAttachmentRepository,PortalAttachmentStageScope,PortalAttachmentRecoverySource} from "@erpx/legal-server/public/portal-attachment-contracts";
import { legalPortalStagedStatements } from '@erpx/collaboration-server/public/native/native-legal-portal-staged';
import {nativeFilesRead} from './native-files-command';
function unit(db:SqlDatabase):PortalAttachmentUnit{const nativeStaged=legalPortalStagedStatements(db);const writes=new WeakMap<PortalAttachmentWrite,SqlStatement>();function stage(statement:SqlStatement):PortalAttachmentWrite{const write:PortalAttachmentWrite={owner:"files"};writes.set(write,statement);return write;}
function stagedSource(facts:PortalAttachmentStageScope){return nativeFilesRead<PortalAttachmentRecoverySource>('RD_FILES_LEGAL_PORTAL_STAGED',[facts.itemId,facts.actorId,facts.objectKey,facts.name,facts.uploadId,facts.linkId,facts.setId,facts.commandId,facts.shareId,facts.sourceId,facts.companyId],db,facts.companyId);}
return {
existing:stagedSource,
recoverySource:stagedSource,
usedStorage:(facts:{companyId:string;})=>nativeFilesRead<{coalesce:number}>('RD_FILES_USED_STORAGE',[facts.companyId],db,facts.companyId).then(row=>row?.coalesce??0),
pendingStorage:(facts:{companyId:string;now:number;})=>nativeFilesRead<{coalesce:number}>('RD_FILES_PENDING_STORAGE',[facts.companyId,facts.now],db,facts.companyId).then(row=>row?.coalesce??0),
storageAllowance:facts=>legalPortalStorageAllowance(db,facts.companyId),
raced:stagedSource,
async draftSet(facts){return stage(await nativeStaged.draftSet(facts));},
async draftLink(facts){return stage(await nativeStaged.draftLink(facts));},
async uploadedIntent(facts){return stage(await nativeStaged.uploadedIntent(facts));},
async quarantinedSource(facts){return stage(await nativeStaged.quarantinedSource(facts));},
async linkUpload(facts){return stage(await nativeStaged.linkUpload(facts));},
async pendingScan(facts){return stage(await nativeStaged.pendingScan(facts));},
async storedOriginal(facts){return stage(await nativeStaged.storedOriginal(facts));},
async quarantineEvent(facts){return stage(await nativeStaged.quarantineEvent(facts));},
batch:steps=>db.batch(steps.map(write=>{const statement=writes.get(write);if(!statement)throw new Error("LEGAL_PORTAL_FILES_REPOSITORY_MISMATCH");return statement;})),};}
export function legalPortalRepository(db:SqlDatabase):PortalAttachmentRepository{return {...unit(db),transaction:work=>{if(!(db instanceof PostgresDatabase))throw new Error("LEGAL_PORTAL_FILES_TRANSACTION_REQUIRED");return db.transaction(tx=>work(unit(tx)));}};}
