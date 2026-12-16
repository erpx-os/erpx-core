import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFilesRead,nativeFilesReadAll} from './native-files-command';
export function leaveEvidenceSources(database:SqlDatabase){return {availableCanonical(leaveRequestId:string,purposeKey:"medical_certificate" | "leave_supporting_photo"){return nativeFilesReadAll<{id:string;source_id:string}>('RD_FILES_LEAVE_AVAILABLE_CANONICAL',[leaveRequestId, purposeKey],database)
      ;},
availableLegacy(leaveRequestId:string,purposeKey:"medical_certificate" | "leave_supporting_photo"){return nativeFilesReadAll<{id:string}>('RD_FILES_LEAVE_AVAILABLE_LEGACY',[leaveRequestId, purposeKey],database)
        ;},
canonicalManifest(leaveRequestId:string){return nativeFilesReadAll<{set_id:string;set_state:"draft" | "bound";purpose_key:string;link_id:string;source_id:string;checksum_sha256:string;detected_media_type:string|null;media_type:string;bytes:number}>('RD_FILES_LEAVE_CANONICAL_MANIFEST',[leaveRequestId],database)
      ;},
legacyManifest(leaveRequestId:string){return nativeFilesReadAll<{id:string;checksum_sha256:string;detected_media_type:string|null;media_type:string;bytes:number;purpose:string}>('RD_FILES_LEAVE_LEGACY_MANIFEST',[leaveRequestId],database)
        ;},
pendingEvidence(leaveRequestId:string){return nativeFilesRead<{count:number}>('RD_FILES_LEAVE_PENDING',[leaveRequestId],database)
    ;}};}
