import type { CalendarAccess } from "../../domain/calendar/access";
import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { activeStaff } from "@erpx/operations-server/public/staff-policy";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
export function fail(message: string, code = "CALENDAR_FORBIDDEN", status = 403): never {
    throw new ApiError(status, code, message);
}
import { createCalendarAccess, type CalendarAccessUnit } from "@erpx/work-projection-server/application/calendar/access";
import { calendarAccessOrganizationFacts } from "@erpx/organization-server/public/calendar-access-facts";
import { calendarAccessIdentityAccessFacts } from "@erpx/identity-access-server/public/calendar-access-facts";
import { calendarAccessPeoplePayrollFacts } from "@erpx/people-payroll-server/public/calendar-access-facts";
import {calendarPurchaseControls,requireCalendarCurrentActor} from './purchases';
function calendarAccessUnit(db: SqlDatabase): CalendarAccessUnit { return { activeStaff: actor => activeStaff(db, actor.companyId, actor.userId), organizationNodes: companyId => calendarAccessOrganizationFacts(db).organizationNodes(companyId), permission: (actor, permission) => calendarAccessIdentityAccessFacts(db).permission(actor, permission), people: input => calendarAccessPeoplePayrollFacts(db).people(input) }; }
const service = createCalendarAccess({ errorCode: error => error instanceof ApiError ? error.code : undefined, fail });
export async function calendarAccess(db: SqlDatabase, actor: WorkContext) { await requireCalendarCurrentActor(db,actor);const access=await service.calendarAccess(calendarAccessUnit(db), actor),manualPurchase=await calendarPurchaseControls(db,actor);return {...access,...(manualPurchase?{manualPurchase}:{})}; }
export function requirePlacement(access: CalendarAccess, branch: string | null, department: string | null) { return service.requirePlacement(access, branch, department); }
export function needPermission(db: SqlDatabase, actor: WorkContext, permission: string) { return service.needPermission(calendarAccessUnit(db), actor, permission); }
export async function calendarHierarchy(db: SqlDatabase, actor: WorkContext, query: {
    cursor?: number;
    search?: string;
    limit?: number;
} = {}) { await requireCalendarCurrentActor(db,actor);return service.calendarHierarchy(calendarAccessUnit(db), actor, query); }
