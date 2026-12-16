import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeFilesGuard,nativeFilesReadAll,nativeFilesRead} from "./native-files-command";
import type { Row } from "@erpx/commerce-server/public/commerce-contracts";
export function CommerceFilesFacts(db: SqlDatabase) {
    return {
        readAttachments1: (facts: {
            id: string;
        }) => nativeFilesReadAll<Row>('RD_FILES_COMMERCE_DELIVERY_ROWS', [facts.id], db),
        readAttachments2: (facts: {
            attachmentId: string;
            id: string;
        }) => nativeFilesRead<Record<string,unknown>>('RD_FILES_COMMERCE_DELIVERY_EXISTS', [facts.attachmentId, facts.id], db),
        readAttachmentSets1: (facts: {
            companyId: string;
            invoiceId: string;
            expectedVersion: number;
            paymentSlipId: string;
        }) => nativeFilesRead<{ id: string }>('RD_FILES_COMMERCE_DRAFT_SET', [facts.companyId, facts.invoiceId, facts.expectedVersion, facts.paymentSlipId], db, facts.companyId),
        guardRule23: (facts: {
            key: string;
            guardId: string;
            values: string[];
        }) => nativeFilesGuard('files_guard_commerce_delivery', facts.key, facts.guardId, facts.values),
        guardRule32: (facts: {
            key: string;
            guardId: string;
            values: (string | null)[];
        }) => nativeFilesGuard('files_guard_commerce_invoice_payment', facts.key, facts.guardId, facts.values)
    };
}
