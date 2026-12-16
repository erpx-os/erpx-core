import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { PmsReadSelection } from "@erpx/pms-ui/lib/pms-read-selection";
import type { PmsSetupFacts } from "@erpx/pms-ui/lib/pms-read";
import { decodePmsRecord, type PmsStoredRecord } from "@erpx/pms-server/domain/stored-record";
import { nativePmsReadAll } from "../native-pms-read";
import { propertyReadinessFacts, type LaneActor } from "../native-lane-20/client";
import { roomSummaryFacts } from "../native-lane-20/room-summary-client";
import * as application from "@erpx/pms-server/application/read-repository";
function repository(db: SqlDatabase, actor: LaneActor = {}): application.PmsReadRepository {
    return {
        // Room aggregates belong to the native axum owner. No SQL is issued
        // here; the owner scopes by Company and projects the bounded counts.
        roomSummary: async (facts: {
            propertyId: string;
            businessDate: string;
            status: string;
            q: string;
            building: string;
            floor: string;
            typeId: string;
        }): Promise<application.PmsRoomSummary | null> => roomSummaryFacts(db, actor, {
            propertyId: facts.propertyId,
            status: facts.status,
            q: facts.q,
            building: facts.building,
            floor: facts.floor,
            typeId: facts.typeId,
        }),
        operationsPage: (facts: {
            propertyId: string;
            kind: "reservation" | "stay";
            status: "" | "arrivals" | "departures" | "reserved" | "in_house" | "cancelled" | "no_show" | "completed" | "checked_out" | "payment_pending" | "confirmed" | "open" | "closed" | "reviewed" | "dirty" | "clean" | "inspected" | "running" | "blocked";
            status2: "" | "arrivals" | "departures" | "reserved" | "in_house" | "cancelled" | "no_show" | "completed" | "checked_out" | "payment_pending" | "confirmed" | "open" | "closed" | "reviewed" | "dirty" | "clean" | "inspected" | "running" | "blocked";
            status3: "" | "arrivals" | "departures" | "reserved" | "in_house" | "cancelled" | "no_show" | "completed" | "checked_out" | "payment_pending" | "confirmed" | "open" | "closed" | "reviewed" | "dirty" | "clean" | "inspected" | "running" | "blocked";
            businessDate: string;
            status4: "" | "arrivals" | "departures" | "reserved" | "in_house" | "cancelled" | "no_show" | "completed" | "checked_out" | "payment_pending" | "confirmed" | "open" | "closed" | "reviewed" | "dirty" | "clean" | "inspected" | "running" | "blocked";
            businessDate2: string;
            status5: "" | "arrivals" | "departures" | "reserved" | "in_house" | "cancelled" | "no_show" | "completed" | "checked_out" | "payment_pending" | "confirmed" | "open" | "closed" | "reviewed" | "dirty" | "clean" | "inspected" | "running" | "blocked";
            to: string;
            from: string;
            to2: string;
            from2: string;
            q: string;
            q2: string;
            offset: number;
        }) => nativePmsReadAll<{ id: string }>('pms_rd_operations_page', [facts.propertyId, facts.kind, facts.status, facts.status2, facts.status3, facts.businessDate, facts.status4, facts.businessDate2, facts.status5, facts.to, facts.from, facts.to2, facts.from2, facts.q, facts.q2, facts.offset], db),
        sectionPage: (facts: {
            propertyId: string;
            kind: "shift" | "room" | "guest" | "guest_account" | "item" | "night";
            status: "" | "arrivals" | "departures" | "reserved" | "in_house" | "cancelled" | "no_show" | "completed" | "checked_out" | "payment_pending" | "confirmed" | "open" | "closed" | "reviewed" | "dirty" | "clean" | "inspected" | "running" | "blocked";
            status2: "" | "arrivals" | "departures" | "reserved" | "in_house" | "cancelled" | "no_show" | "completed" | "checked_out" | "payment_pending" | "confirmed" | "open" | "closed" | "reviewed" | "dirty" | "clean" | "inspected" | "running" | "blocked";
            q: string;
            q2: string;
        building: string;
        floor: string;
        typeId: string;
            from: string;
            to: string;
            offset: number;
        }) => nativePmsReadAll<{ id: string }>('pms_rd_section_page', [facts.propertyId, facts.kind, facts.status, facts.status2, facts.q, facts.q2, facts.building, facts.building, facts.floor, facts.floor, facts.typeId, facts.typeId, facts.from, facts.to, facts.offset], db),
        // Setup/stay readiness is owned by the native axum reader. No SQL is
        // issued here; the owner scopes by Company and projects the booleans.
        setupFacts: async (facts: {
            propertyId: string;
            propertyId2: string;
            propertyId3: string;
        }): Promise<PmsSetupFacts | null> => {
            const readiness = await propertyReadinessFacts(db, actor, facts.propertyId);
            if (!readiness) return null;
            return {
                hasRoomTypes: readiness.hasRoomTypes,
                hasActiveRooms: readiness.hasActiveRooms,
                hasActiveRates: readiness.hasActiveRates,
            };
        },
        hasStays: async (facts: {
            propertyId: string;
        }): Promise<{ present: boolean } | null> => {
            const readiness = await propertyReadinessFacts(db, actor, facts.propertyId);
            return readiness ? { present: readiness.hasStays } : null;
        },
        allRecords: (facts: {
            propertyId: string;
        }) => nativePmsReadAll<PmsStoredRecord>('pms_rd_all_records', [facts.propertyId], db).then(rows => rows.results.map(decodePmsRecord)),
        configuration: (facts: {
            propertyId: string;
            propertyId2: string;
        }) => nativePmsReadAll<PmsStoredRecord>('pms_rd_configuration_records', [facts.propertyId, facts.propertyId2], db).then(rows => rows.results.map(decodePmsRecord)),
        operationRelatedRecords: (facts: {
            propertyId: string;
            seedsJson: string;
            propertyId2: string;
            propertyId3: string;
        }) => nativePmsReadAll<PmsStoredRecord>('pms_rd_operation_related_records', [facts.propertyId, facts.seedsJson, facts.propertyId2, facts.propertyId3, facts.propertyId3], db).then(rows => rows.results.map(decodePmsRecord)),
        sectionRelatedRecords: (facts: {
            propertyId: string;
            seedsJson: string;
            propertyId2: string;
            propertyId3: string;
            roomView: boolean;
            inventoryView: boolean;
            nightView: boolean;
            businessDate: string;
            propertyId4: string;
            roomView2: boolean;
            propertyId5: string;
            inventoryView2: boolean;
            from: string;
            to: string;
            from2: string;
            to2: string;
            propertyId6: string;
            inventoryView3: boolean;
            inventoryView4: boolean;
            propertyId7: string;
            roomView3: boolean;
            nightView2: boolean;
            roomView4: boolean;
            roomView5: boolean;
            fact24: boolean;
            nightView3: boolean;
            nightView4: boolean;
        }) => nativePmsReadAll<PmsStoredRecord>('pms_rd_section_related_records', [facts.propertyId, facts.seedsJson, facts.propertyId2, facts.propertyId3, facts.propertyId3, facts.roomView, facts.inventoryView, facts.nightView, facts.businessDate, facts.propertyId4, facts.roomView2, facts.propertyId5, facts.inventoryView2, facts.from, facts.to, facts.from2, facts.to2, facts.propertyId6, facts.inventoryView3, facts.inventoryView4, facts.propertyId7, facts.roomView3, facts.nightView2, facts.roomView4, facts.roomView5, facts.fact24, facts.nightView3, facts.nightView4, facts.propertyId6], db)
            .then(rows => rows.results.map(decodePmsRecord)),
        dashboard: (facts: {
            propertyId: string;
            date: string;
            date2: string;
            propertyId2: string;
            date3: string;
            date4: string;
        }) => nativePmsReadAll<PmsStoredRecord>('pms_rd_dashboard_records', [facts.propertyId, facts.date, facts.date2, facts.propertyId2], db).then(rows => rows.results.map(decodePmsRecord)),
        calendar: (facts: {
            propertyId: string;
            to: string;
            from: string;
            to2: string;
            from2: string;
            to3: string;
            from3: string;
        }) => nativePmsReadAll<PmsStoredRecord>('pms_rd_calendar_records', [facts.propertyId, facts.to, facts.from, facts.to2, facts.from2, facts.to3, facts.from3], db).then(rows => rows.results.map(decodePmsRecord)),
        detail: (facts: {
            propertyId: string;
            id: string;
            propertyId2: string;
        }) => nativePmsReadAll<PmsStoredRecord>('pms_rd_record_detail', [facts.propertyId, facts.id, facts.propertyId2], db).then(rows => rows.results.map(decodePmsRecord))
    };
}
export function readAllPmsRecords(db: SqlDatabase, propertyId: string) { return repository(db).allRecords({ propertyId }); }
export function readPmsConfiguration(db: SqlDatabase, propertyId: string) { return repository(db).configuration({ propertyId, propertyId2: propertyId }); }
export function readPmsOperationsList(db: SqlDatabase, propertyId: string, businessDate: string, selection: Extract<PmsReadSelection, {
    view: 'list';
}>) { return application.readPmsOperationsList(repository(db), propertyId, businessDate, selection); }
/** Bounded selector facts only; callers retain Property scope and permission checks. */
export async function readPmsChoices(db:SqlDatabase,propertyId:string,selection:Extract<PmsReadSelection,{view:'choices'}>){
 const rows=await nativePmsReadAll<PmsStoredRecord>(
  selection.kind==='block'?'pms_rd_pms_choices_block':'pms_rd_pms_choices',
  [propertyId,selection.kind,selection.q,selection.q,propertyId,selection.kind,selection.selectedId??''], db);
 return rows.results.map(decodePmsRecord);
}
export async function readPmsSetupFacts(db: SqlDatabase, actor: LaneActor, propertyId: string) { return (await repository(db, actor).setupFacts({ propertyId, propertyId2: propertyId, propertyId3: propertyId }))!; }
export function readPmsDashboard(db: SqlDatabase, actor: LaneActor, propertyId: string, date: string) { return application.readPmsDashboard(repository(db, actor), propertyId, date); }
export function readPmsCalendar(db: SqlDatabase, propertyId: string, from: string, to: string) { return repository(db).calendar({ propertyId, to, from, to2: to, from2: from, to3: to, from3: from }); }
export function readPmsDetail(db: SqlDatabase, propertyId: string, id: string) { return repository(db).detail({ propertyId, id, propertyId2: propertyId }); }

/** Authoritative configuration command facts; the caller owns Property scope/version/lock.
 * The owner plans this exact statement in Rust; no TypeScript SQL remains. */
export function readPmsInventoryCommand(db: SqlDatabase, propertyId: string) {
    return nativePmsReadAll<PmsStoredRecord>('pms_rd_inventory_command', [propertyId, propertyId], db)
        .then(rows=>rows.results.map(decodePmsRecord));
}
