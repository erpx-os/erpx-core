import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type { CalendarAccess } from "../../domain/calendar/access";
import 'server-only';
import type { CalendarQuery } from "@erpx/work-projection-ui/lib/calendar";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeCrmCalendarLeadFacts } from "@erpx/crm-server/public/native-crm-calendar-lead-facts";
import { createCalendarCrm, type CalendarCrmUnit } from "../../application/calendar/crm";
const service = createCalendarCrm();
function calendarCrmUnit(_db: SqlDatabase,actor:WorkContext): CalendarCrmUnit { return { read1: facts => nativeCrmCalendarLeadFacts(actor,{companyId:facts.value1,branchId:facts.value2,departmentId:facts.value3,scopeIds:facts.value4,from:facts.value5,to:facts.value6,mode:facts.value7,userId:facts.value8,personId:facts.value9,search:facts.value10,limit:facts.value11}) }; }
export function crmCalendarItems(db: SqlDatabase, a: CalendarAccess, q: CalendarQuery, from: string, to: string, limit: number) { return service.crmCalendarItems(calendarCrmUnit(db,a.actor), a, q, from, to, limit); }
