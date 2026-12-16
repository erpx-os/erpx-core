import type { CalendarAccess } from "../../domain/calendar/access";
import "server-only";
import type { CalendarQuery } from "@erpx/work-projection-ui/lib/calendar";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { calendarAccess } from "@erpx/work-projection-server/adapters/calendar/access";
import { calendarAnnouncementsWorkProjectionFacts } from "../calendar-announcements-facts";
import { createCalendarAnnouncements, type CalendarAnnouncementsUnit } from "../../application/calendar/announcements";
import {calendarPurchaseControls,calendarPurchasedItems} from './purchases';
import { bindLane29Context } from '../native-lane-29/client';
const service = createCalendarAnnouncements();
function calendarAnnouncementsUnit(db: SqlDatabase, actor?: WorkContext): CalendarAnnouncementsUnit {
    if (actor) bindLane29Context(db, actor);
    return { read1: facts => calendarAnnouncementsWorkProjectionFacts(db).read1(facts),
        access: actor => calendarAccess(db, actor) };
}
export async function announcementItems(db: SqlDatabase, a: CalendarAccess, q: CalendarQuery, from: string, to: string, limit: number, publishedOnly = false) {const access=a.manualPurchase??await calendarPurchaseControls(db,a.actor);if(access&&!access.history)return [];return calendarPurchasedItems(await service.announcementItems(calendarAnnouncementsUnit(db, a.actor), a, q, from, to, limit, publishedOnly),access); }
export async function publishedAnnouncements(db: SqlDatabase, actor: WorkContext, day: string) {const access=await calendarPurchaseControls(db,actor);if(access&&!access.history)return [];return calendarPurchasedItems(await service.publishedAnnouncements(calendarAnnouncementsUnit(db, actor), actor, day),access); }
export type { AnnouncementRow } from "../../domain/calendar/announcements";
