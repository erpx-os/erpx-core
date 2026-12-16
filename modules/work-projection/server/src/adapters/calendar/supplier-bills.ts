import type { CalendarAccess } from "../../domain/calendar/access";
import 'server-only';
import type { CalendarQuery } from "@erpx/work-projection-ui/lib/calendar";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { calendarSupplierBillsFinanceFacts } from "@erpx/finance-server/public/calendar-supplier-bills-facts";
import { createCalendarSupplierBills, type CalendarSupplierBillsUnit } from "../../application/calendar/supplier-bills";
const service = createCalendarSupplierBills();
function calendarSupplierBillsUnit(db: SqlDatabase,actor?:CalendarAccess["actor"]): CalendarSupplierBillsUnit { return { read1: facts => calendarSupplierBillsFinanceFacts(db,actor).read1(facts) }; }
export function supplierBillCalendarItems(db: SqlDatabase, a: CalendarAccess, q: CalendarQuery, from: string, to: string, limit: number) { return service.supplierBillCalendarItems(calendarSupplierBillsUnit(db,a.actor), a, q, from, to, limit); }
