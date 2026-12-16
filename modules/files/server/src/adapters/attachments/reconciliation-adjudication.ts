import {createHash} from "node:crypto";
import {createAttachmentAdjudication} from "@erpx/files-server/application/attachments/reconciliation-adjudication";
export type {AttachmentReconciliationSnapshot} from "@erpx/files-server/application/attachments/reconciliation-adjudication";
export const {holdingAttachmentReconciliationReady,buildAttachmentAdjudicationManifest}=createAttachmentAdjudication(value=>createHash("sha256").update(value).digest("hex"));
