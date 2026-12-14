import { hasPermission } from "@erpx/identity-access-ui/lib/permissions";
import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { StaffActor } from "@erpx/operations-server/public/staff-policy";
import { pmsSourceRecipients as recipients } from "@erpx/identity-access-server/public/pms-source-recipients";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { pmsSourceReadableSql } from "@erpx/pms-server/adapters/pms/source-policy";
import { PMS_RECIPIENT_FROM_SQL } from "../pms-read-tail-r22-sql";
import { PMS_PURCHASE_CLOCK_CTE_SQL } from "../pms-read-tail-r27-sql";
import { createPmsSourceApplication } from "@erpx/pms-server/application/source";
import type { PmsSource } from "@erpx/pms-server/domain/source";
import {readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {pmsPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import { nativeCommercialCapabilityPredicate } from "@erpx/commercial-server/public/purchased-capability-sql";
import { nativePmsReadFirst } from "../native-pms-read";
import contract from "../read-tail-fragments.json" with { type: "json" };
export { pmsSourceLink } from "@erpx/pms-server/domain/source";
function application(db: SqlDatabase) {
    return createPmsSourceApplication({ clock: { now: () => Date.now() }, error: (status, code, message) => new ApiError(status, code, message), repository: { source: async (actor, id) => {
      if (!(await readPurchasedAccess(db,await pmsPackageEnforcementMode(),{companyId:actor.companyId,capability:'pms.front-desk'})).history) return null;
      return nativePmsReadFirst<PmsSource>(actor.assignmentId ? 'pms_rd_pms_source_assignment' : 'pms_rd_pms_source',
        [actor.userId, id, actor.companyId, actor.branchId, actor.branchId, actor.departmentId, ...(actor.assignmentId ? [actor.assignmentId] : [])], db); }, recipients: async (actor, now) => {
                  if (!(await readPurchasedAccess(db,await pmsPackageEnforcementMode(),{companyId:actor.companyId,capability:'pms.front-desk'})).history) return [];
                  return recipients(db, actor, now);
                } } });
}
export function readablePmsSource(db: SqlDatabase, actor: StaffActor, id: string) { return application(db).readablePmsSource(actor, id); }
export function pmsSourceRecipients(db: SqlDatabase, actor: WorkContext) { return application(db).pmsSourceRecipients(actor); }

/** Set projection of the public source reader; never returns source bodies.
 * The snapshot permission groups cross as scalar flag/range binds on one fixed
 * statement shape per enforcement mode (none/open/cashier-scoped ranges with
 * the owner-match CASE), and the assignment bind is always present (null when
 * the actor carries none), so the rendered text has exactly two executable
 * forms. `enforced` names which form was rendered for native dispatch. The
 * denied branch carries `denied: true` beside its sentinel sql; structured
 * consumers gate on the flag instead of sniffing the sql text. */
export async function readablePmsSourceIds(actor: StaffActor) {
    if (!hasPermission(actor, "pms.read") || actor.departmentId) return { sql: contract.pmsDeniedSourceSql, bindings: [] as unknown[], enforced: false, denied: true };
    const can = (permission: string) => hasPermission(actor, permission);
    const room = can("pms.housekeeping") || can("pms.inspect") || can("pms.maintenance");
    const stay = can("pms.frontdesk") || can("pms.reservations") || can("pms.cashier");
    const guest = can("pms.cashier") || can("pms.reports");
    const refundMode = can("pms.approve") ? 1 : can("pms.cashier") ? 2 : 0;
    const transferMode = can("finance.approve") ? 1 : can("pms.cashier") ? 2 : 0;
    const shiftMode = can("pms.approve") || can("pms.audit") ? 1 : can("pms.cashier") ? 2 : 0;
    const night = can("pms.audit") || can("pms.reports");
    const enforced = await pmsPackageEnforcementMode() === 'enforced';
    const clock = enforced ? PMS_PURCHASE_CLOCK_CTE_SQL : '', join = enforced ? ' CROSS JOIN purchase_clock' : '';
    const purchase = enforced ? await nativeCommercialCapabilityPredicate('pr.company_id', 'pms.front-desk', 'history', 'purchase_clock.observed_at') : 'TRUE';
    const assignment = actor.assignmentId || null;
    const readable = (await pmsSourceReadableSql("pr", "recipient.user_id", "?::text")).replace("pa.id=?::text", "(?::text IS NULL OR pa.id=?::text)");
    return { sql: `${clock}${contract.pmsSourceIdsHead}${PMS_RECIPIENT_FROM_SQL}${join} WHERE pr.company_id=? AND ${purchase}
      AND (?::text IS NULL OR pr.branch_id=?) AND ((?=1 AND pr.kind IN ('room','task','block')) OR (?=1 AND pr.kind IN ('stay','reservation')) OR (?=1 AND pr.kind='guest_account') OR (pr.kind IN ('refund','correction') AND (CASE ? WHEN 1 THEN TRUE WHEN 2 THEN pr.data->>'requestedBy'=recipient.user_id ELSE FALSE END)) OR (pr.kind='transfer' AND (CASE ? WHEN 1 THEN TRUE WHEN 2 THEN pr.data->>'recordedBy'=recipient.user_id ELSE FALSE END)) OR (pr.kind='shift' AND (CASE ? WHEN 1 THEN TRUE WHEN 2 THEN pr.data->>'userId'=recipient.user_id ELSE FALSE END)) OR (?=1 AND pr.kind='night'))
      AND ${readable}`,
      bindings: [actor.userId, actor.companyId, actor.branchId, actor.branchId, room ? 1 : 0, stay ? 1 : 0, guest ? 1 : 0, refundMode, transferMode, shiftMode, night ? 1 : 0, assignment, assignment],
      enforced, denied: false };
}
