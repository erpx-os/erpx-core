import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativePmsReadFirst } from "./native-pms-read";
export function HandoverPmsFacts(database: SqlDatabase) {
    return { readPublishHandoverAccessible(recipientId: string, id: string, companyId: string) {
            return nativePmsReadFirst('pms_rd_handover_source', [recipientId, id, companyId], database);
        } };
}
