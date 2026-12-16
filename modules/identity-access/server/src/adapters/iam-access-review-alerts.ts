import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {planIdentityStatement} from "./native-control-read-plan";
/**
 * Emits one durable reminder per eligible reviewer before a campaign is due,
 * and one further escalation after it becomes overdue. Current assignment and
 * principal authority are rechecked by PostgreSQL on every scheduled run.
 */
export async function canReadAccessReviewAlert(db: SqlDatabase, companyId: string, userId: string, campaignId: string, now = Date.now()) {
    return Boolean(await planIdentityStatement(db,'pc_access_review_alert_authority',[userId,campaignId,companyId,now]).first());
}
