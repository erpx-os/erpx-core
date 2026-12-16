export * from "@erpx/work-projection-server/public/rules/calendar-domain";
export {today} from "@erpx/work-projection-ui/lib/calendar-date";
export {itemOnDate} from "./calendar-domain";
import {today} from "@erpx/work-projection-ui/lib/calendar-date";
import {createCalendarQuerySchema} from "@erpx/work-projection-server/public/rules/calendar-domain";
/** UI/native query compatibility; core composition supplies its date. */
export const calendarQuerySchema=createCalendarQuerySchema(()=>today());
