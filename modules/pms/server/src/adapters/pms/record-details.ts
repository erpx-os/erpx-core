import "server-only";
import { holdingResources } from "../../../../../../platform/runtime/server/src/public/runtime";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { loadPms } from "../../public/pms";
import { pmsHotelOverview } from "@erpx/pms-server/adapters/pms/home";
import { pmsRecordDetailFacts } from "@erpx/finance-server/public/pms-record-details-facts";
import { createPmsRecordDetails, type PmsRecordDetailsRepository } from "@erpx/pms-server/application/record-details";
import { nativePmsReadFirst } from "../native-pms-read";
function repository(db: SqlDatabase): PmsRecordDetailsRepository {
    const financial = pmsRecordDetailFacts(db);
    return {
        refund: (facts: {
            id: string;
            companyId: string;
            kind: "booking" | "counter";
        }) => nativePmsReadFirst<Record<string, string | number | null>>(facts.kind === 'booking' ? 'pms_rd_refund_detail_booking' : 'pms_rd_refund_detail_counter', [facts.id, facts.companyId], db),
        document: (facts: {
            documentId: string;
        }) => nativePmsReadFirst<{
            property_id: string;
            snapshot_json: string;
        }>('pms_rd_document_snapshot', [facts.documentId], db),
        controlRows: facts => financial.controlRows(facts),
        controlBalance: facts => financial.controlBalance(facts), hotel: (actor, id) => loadPms(db, actor, id), hotels: (actor, id) => pmsHotelOverview(db, actor, id)
    };
}
const application = createPmsRecordDetails({ repository: async (actor) => repository((await holdingResources(actor.holdingId)).write), clock: { now: () => Date.now() }, require: requirePermission, error: (status, code, message) => new ApiError(status, code, message) });
export const pmsRefundRecord = application.pmsRefundRecord;
export const pmsSnapshotEntry = application.pmsSnapshotEntry;
export const pmsControlSources = application.pmsControlSources;
