import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeFilesRead,nativeFilesReadAll} from "./native-files-command";
type AppReservedUpload = { declared_bytes: number; media_type: string; attachment_set_id: string; owner_type: string; purpose: string; component_kind: "record" | "action" | "line" | "event" | "message" | "publication"; component_ref: string | null; purpose_key: string; expected_target_version: number; compatibility_adapter: boolean };
/** Endpoint adapters read owner facts on their already authorized supplied database. */
export function appAttachmentSources(db: SqlDatabase) { return {
  portalReservation: (id: string, userId: string, companyId: string) => nativeFilesRead<{ declared_bytes: number; media_type: string }>('RD_FILES_APP_PORTAL_RESERVATION', [id, userId, companyId], db, companyId),
  previousObject: (id: string) => nativeFilesRead<{ object_key: string }>('RD_FILES_APP_PREVIOUS_OBJECT', [id], db),
  finalReconciliation: () => nativeFilesRead<{ ready: boolean }>('RD_FILES_APP_RECONCILIATION_READY', [], db),
  canonicalLinks: async (id: string, companyId: string) => (await nativeFilesReadAll<{ id: string; target_type: string }>('RD_FILES_APP_CANONICAL_LINKS', [id, companyId], db, companyId)).results,
  universalReservation: (id: string, userId: string, companyId: string) => nativeFilesRead<AppReservedUpload>('RD_FILES_APP_UNIVERSAL_RESERVATION', [id, userId, companyId], db, companyId),
}; }
