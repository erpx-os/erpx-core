import {decodePmsRecord,type PmsStoredRecord} from "@erpx/pms-server/domain/stored-record";
import { roomChargeReversalWork } from "@erpx/pos-server/public/room-charge-reversal-queue";
import { withPmsPurchasedCommand } from "@erpx/pms-server/adapters/purchase-boundary";
import {readPurchasedAccesses, type PurchasedAccess} from "@erpx/commercial-server/public/purchase-boundary-client";
import {pmsPackageEnforcementMode} from "@erpx/commercial-server/public/development-package-enforcement";
import { hasPermission } from "@erpx/identity-access-ui/lib/permissions";
import "server-only";
import { preparePmsAccounting } from "@erpx/finance-server/public/hospitality-accounting";
import { createHash, randomUUID } from "node:crypto";
import { z } from "zod";
import { type Effects } from "@erpx/pms-ui/lib/pms-engine";
import { type Snapshot } from "@erpx/pms-server/public/rules/pms";
import { roomChargeSchema } from "@erpx/pms-ui/lib/pms-room-charge";
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
import { hospitalityDayControls } from "@erpx/pms-server/public/hospitality-day-controls";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { replayCommand } from "@erpx/workflow-server/public/commands";
import { nativePmsExecuteCommand } from "./native-pms-command-ledger";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import {prepareJournal} from '@erpx/finance-server/public/journal-planning';
import { prepareAttachmentBinding } from "@erpx/files-server/public/attachments/service";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {snapshotMoney,snapshotMoneyBatch,snapshotMoneyCarry,snapshotMoneyReversal} from '@erpx/finance-server/public/company-money';
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { readPmsInventoryCommand, readAllPmsRecords, readPmsCalendar, readPmsDashboard, readPmsDetail, readPmsSetupFacts, readPmsOperationsList, readPmsConfiguration, readPmsChoices } from "@erpx/pms-server/public/pms/read-repository";
import { type PmsReadSelection } from "@erpx/pms-ui/lib/pms-read-selection";
import { isTransactionalSqlDatabase, type SqlDatabase, type TransactionalSqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import type { Kind } from "@erpx/pms-server/domain/pms-model";
import { createPmsApplication, type PmsUnit, type PropertyRow, type TransferRequestRow, type ChargeCorrectionRow } from "@erpx/pms-server/application/pms";
import type { LaneActor } from "./native-lane-20/client";
import { pmsOperationalWork } from "@erpx/pms-server/public/pms/home";
import { pmsIdentityAccessFacts } from "@erpx/identity-access-server/public/pms-command-facts";
import { pmsOrganizationFacts } from "@erpx/organization-server/public/pms-command-facts";
import { pmsFinanceFacts } from "@erpx/finance-server/public/pms-command-facts";
import { pmsCommerceFacts } from "@erpx/commerce-server/public/pms-command-facts";
import { pmsPosFacts } from "@erpx/pos-server/public/pms-command-facts";
import { pmsWorkflowFacts } from "@erpx/workflow-server/public/pms-command-facts";
import { pmsFilesFacts } from "@erpx/files-server/public/pms-command-facts";
import { nativePmsOwnerWrite } from "@erpx/pms-ui/public/native-pms";
import { nativePmsLockFirst, nativePmsReadAll, nativePmsReadFirst } from "./native-pms-read";
type Rows = { results: Record<string, unknown>[] };
type Write = Promise<Rows> & Readonly<{ __pmsOwnerWrite: true; run(): Promise<Rows> }>;
type WriteEffect = SqlStatement | Write;
function isRecord(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}
function isWrite(step: WriteEffect): step is Write {
    return '__pmsOwnerWrite' in step && step.__pmsOwnerWrite === true;
}
async function rowsOf(write: ReturnType<typeof nativePmsOwnerWrite>): Promise<Rows> {
    const result = await write.run();
    if (result.ok !== true)
        throw new ApiError(503, 'NATIVE_PMS_OWNER_WRITE_FAILED', 'The native Hotel write failed.');
    if (result.row === null || result.row === undefined)
        return { results: [] };
    if (!isRecord(result.row))
        throw new ApiError(503, 'NATIVE_PMS_OWNER_WRITE_INVALID', 'The native Hotel write acknowledgement was invalid.');
    return { results: [result.row] };
}
function unit(db: SqlDatabase, companyId = '', actor: LaneActor = {}): PmsUnit<WriteEffect> {
    const write = (kind: string, values: unknown[]): Write => {
        const native = nativePmsOwnerWrite(companyId, kind, values);
        let pending: Promise<Rows> | null = null;
        const run = (): Promise<Rows> => (pending ??= rowsOf(native));
        return {
            __pmsOwnerWrite: true,
            run,
            then: (onfulfilled, onrejected) => run().then(onfulfilled, onrejected),
            catch: onrejected => run().catch(onrejected),
            finally: onfinally => run().finally(onfinally),
            [Symbol.toStringTag]: 'Write',
        };
    };
    const identity_access = pmsIdentityAccessFacts(db);
    const organization = pmsOrganizationFacts(db);
    const finance = pmsFinanceFacts(db, actor);
    const commerce = pmsCommerceFacts(db);
    const pos = pmsPosFacts(db);
    const workflow = pmsWorkflowFacts(db);
    const files = pmsFilesFacts(db);
    return {
        readPmsProperties: (facts: {
            id: string;
            companyId: string;
            lock: boolean;
        }) => facts.lock
            ? nativePmsLockFirst<PropertyRow>('pms_lock_property_command', [facts.id, facts.id, facts.companyId], db)
            : nativePmsReadFirst<PropertyRow>('pms_rd_property_point', [facts.id, facts.companyId], db),
        readPmsProperties2: (facts: {
            companyId: string;
            fact1: readonly string[];
            actor: WorkContext;
        }) => nativePmsReadAll<PropertyRow>(facts.actor.branchId ? 'pms_rd_property_list_branch' : 'pms_rd_property_list', [facts.companyId, ...facts.fact1], db).then(result => result.results),
        readAssignments: facts => identity_access.readAssignments(facts),
        readOrganizationNodes: facts => organization.readOrganizationNodes(facts),
        readFinanceAccounts: facts => finance.readFinanceAccounts(facts),
        readFinanceCharts: facts => finance.readFinanceCharts(facts),
        readFinanceParties: facts => finance.readFinanceParties(facts),
        readCommerceProducts: facts => commerce.readCommerceProducts(facts),
        readCommerceWarehouses: facts => commerce.readCommerceWarehouses(facts),
        readPmsDocuments: (facts: {
            id: string;
            fact1: string | null;
            fact2: string | null;
        }) => nativePmsReadAll<{
            id: string;
            guest_account_id: string;
            kind: string;
            created_at: number;
        }>('pms_rd_documents', [facts.id, facts.fact1, facts.fact2], db).then(result => result.results),
        readFinanceJournalLines: facts => finance.readFinanceJournalLines(facts),
        readReceiptAllocationCredits: async facts => {
            const postings=await nativePmsReadAll<{entryId:string;date:string;journalId:string}>('pms_rd_receipt_allocation_credits', [JSON.stringify(facts.entries), facts.propertyId], db).then(result => result.results);
            if(!postings.length)return [];
            return (await finance.readReceiptAllocationCredits({...facts,postings}))
                .map(row=>({entryId:row.entryId,amount:Number(row.amount)}));
        },
        readPmsRecords: (facts: {
            id: string;
        }) => nativePmsReadFirst<{
            due: number;
            advance: number;
            deposit: number;
        }>('pms_rd_guest_account_sums', [facts.id], db),
        readPmsTransferRequests: (facts: {
            companyId: string;
            id: string;
        }) => nativePmsReadAll<TransferRequestRow>('pms_rd_transfer_requests', [facts.companyId, facts.id], db).then(result=>result.results),
        readPmsChargeCorrections: (facts: {
            companyId: string;
            id: string;
            fact2: readonly string[];
            frontMode: boolean;
        }) => nativePmsReadAll<{
            id: string;
            entry_id: string;
            guest_account_id: string;
            status: string;
            version: number;
            reason: string;
            requested_by: string;
            reviewed_by: string | null;
            review_reason: string | null;
            reversal_entry_id: string | null;
            created_at: number;
            entry_kind: string;
            entry_description: string;
            entry_total: number;
        }>(facts.frontMode ? 'pms_rd_charge_corrections_front' : 'pms_rd_charge_corrections', [facts.companyId, facts.id, ...facts.fact2], db).then(result => result.results),
        readPmsBookingEmails: (facts: {
            id: string;
        }) => nativePmsReadAll<{
            id: string;
            reservation_id: string;
            state: string;
            attempts: number;
            last_error: string | null;
        }>('pms_rd_booking_emails', [facts.id], db).then(result => result.results),
        readPosConnections: facts => pos.readPosConnections(facts),
        readPmsStripeRefunds: propertyId => nativePmsReadAll<{id:string;property_id:string;guest_account_id:string;amount_minor:number;refund_amount_minor:number|null;refund_state:string;last_error:string|null;refund_reason:string|null;payer_email:string|null}>('pms_rd_stripe_refunds_property', [propertyId], db).then(result => result.results),
        readPmsStripePayments: (facts: {
            id: string;
        }) => nativePmsReadAll<{
            id: string;
            guest_account_id: string;
            state: string;
            kind: string;
            amount_minor: number;
            refund_state: string | null;
            payer_email: string | null;
        }>('pms_rd_stripe_payments_property', [facts.id], db).then(result => result.results),
        readPmsRecords2: (facts: {
            companyId: string;
            propertyId: string;
        }) => nativePmsReadAll<{
            id: string;
            property_id: string;
            amount_minor: number;
            status: string;
            refund_state: string;
            created_at: number;
            last_error: string | null;
            needs_receipt_recovery: boolean;
        }>('pms_rd_refund_detail_receipts', [facts.companyId, facts.propertyId], db).then(result => result.results),
        readFinanceBankTransactions: facts => finance.readFinanceBankTransactions(facts),
        readPosConnections2: facts => pos.readPosConnections2(facts),
        readFinanceCharts2: facts => finance.readFinanceCharts2(facts),
        readFinanceAccounts2: facts => finance.readFinanceAccounts2(facts),
        readFinanceAccounts3: facts => finance.readFinanceAccounts3(facts),
        readFinanceAccounts4: facts => finance.readFinanceAccounts4(facts),
        readFinancePeriods: facts => finance.readFinancePeriods(facts),
        insertPmsPostings: (facts: {
            id: `${string}-${string}-${string}-${string}-${string}`;
            id2: string;
            source: string;
            recordId: string;
            id3: string;
            date: string;
        }) => write('pms_w074', [facts.id, facts.id2, facts.source, facts.recordId, facts.id3, facts.date]),
        deleteCommandAssertions: facts => workflow.deleteCommandAssertions(facts),
        readCommerceWarehouses2: facts => commerce.readCommerceWarehouses2(facts),
        readCommerceStock: facts => commerce.readCommerceStock(facts),
        readInventoryLedger: (facts: {
            warehouseId: string;
            productId: string;
            date: string;
        }) => nativePmsReadFirst('pms_rd_command_inventory_ledger',[facts.warehouseId, facts.productId, facts.date],db),
        updateCommerceStock: facts => commerce.updateCommerceStock(facts),
        insertPmsStockMoves: (facts: {
            id: string;
            id2: string;
            warehouseId: string;
            productId: string;
            fact4: number;
            fact5: number;
            date: string;
            fact7: number;
            description: string;
        }) => write('pms_w075', [facts.id, facts.id2, facts.warehouseId, facts.productId, facts.fact4, facts.fact5, facts.date, facts.fact7, facts.description]),
        insertPmsSources: (facts: {
            id: string;
            key: string;
            id2: string;
        }) => write('pms_w076', [facts.id, facts.key, facts.id2]),
        insertFinanceParties: facts => finance.insertFinanceParties(facts),
        readPmsPostings: (facts: {
            id: string;
            id2: string;
            id3: string;
        }) => nativePmsReadFirst<{ journal_id: string }>('pms_rd_posting_charge', [facts.id, facts.id2, facts.id3], db),
        insertFinanceInvoices: facts => finance.insertFinanceInvoices(facts),
        readPmsPostings2: (facts: {
            id: string;
            entryId: string | undefined;
        }) => nativePmsReadFirst<{ journal_id: string }>('pms_rd_posting_by_record', [facts.id, facts.entryId], db),
        insertFinancePayments: facts => finance.insertFinancePayments(facts),
        insertPmsDocuments: (facts: {
            id: string;
            id2: string;
            id3: string;
            kind: "refund" | "receipt" | "invoice" | "credit_note";
            financeId: string | null;
            fact5: string;
            now: number;
        }) => write('pms_w077', [facts.id, facts.id2, facts.id3, facts.kind, facts.financeId, facts.fact5, facts.now]),
        readPmsImportBalances: (facts: {
            id: string;
            guestAccountId: string;
        }) => nativePmsReadAll<{
            id: string;
            total: number;
        }>('pms_rd_import_balances', [facts.id, facts.guestAccountId], db),
        readPmsDocuments2: (facts: {
            id: string;
            guestAccountId: string;
        }) => nativePmsReadAll<{
            id: string;
            snapshot_json: string;
        }>('pms_rd_guest_documents', [facts.id, facts.guestAccountId], db).then(result=>result.results),
        deleteFinanceAllocations: facts => finance.deleteFinanceAllocations(facts),
        updateFinanceInvoices: facts => finance.updateFinanceInvoices(facts),
        insertFinanceAllocations: facts => finance.insertFinanceAllocations(facts),
        readAssignments2: facts => identity_access.readAssignments2(facts),
        readFinanceParties2: facts => finance.readFinanceParties2(facts),
        readCommerceProducts2: facts => commerce.readCommerceProducts2(facts),
        readContext: () => nativePmsReadFirst('pms_rd_write_context', [], db),
        readOrganizationNodes2: facts => organization.readOrganizationNodes2(facts),
        insertPmsProperties: (facts: {
            target: string;
            companyId: string;
            branchId: string;
            name: string;
            businessDate: string;
            fact5: string;
            userId: string;
            fact7: number;
        }) => write('pms_w078', [facts.target, facts.companyId, facts.branchId, facts.name, facts.businessDate, facts.fact5, facts.userId, facts.fact7]),
        readPmsChargeCorrections2: (facts: {
            id: string;
        }) => nativePmsReadFirst('pms_rd_charge_correction_pending', [facts.id], db),
        insertPmsChargeCorrections: (facts: {
            id: string;
            companyId: string;
            id2: string;
            id3: string;
            guestAccountId: string;
            reason: string;
            userId: string;
            now: number;
            now2: number;
        }) => write('pms_w079', [facts.id, facts.companyId, facts.id2, facts.id3, facts.guestAccountId, facts.reason, facts.userId, facts.now, facts.now2]),
        insertPmsChargeCorrectionEvents: (facts: {
            fact0: string;
            id: string;
            companyId: string;
            id2: string;
            id3: string;
            userId: string;
            reason: string;
            now: number;
        }) => write('pms_w080', [facts.fact0, facts.id, facts.companyId, facts.id2, facts.id3, facts.userId, facts.reason, facts.now]),
        updatePmsProperties: (facts: {
            nextVersion: number;
            now: number;
            id: string;
            companyId: string;
            version: number;
        }) => write('pms_w081', [facts.nextVersion, facts.now, facts.id, facts.companyId, facts.version]),
        readPmsChargeCorrections3: (facts: {
            id: string;
            companyId: string;
            id2: string;
        }) => nativePmsLockFirst<ChargeCorrectionRow>('pms_lock_charge_correction', [facts.id, facts.companyId, facts.id2], db),
        updatePmsChargeCorrections: (facts: {
            status: string;
            correctionVersion: number;
            userId: string;
            reason: string;
            reversalEntryId: string | null;
            now: number;
            now2: number;
            id: string;
            companyId: string;
            id2: string;
            expectedVersion: number;
        }) => write('pms_w082', [facts.status, facts.correctionVersion, facts.userId, facts.reason, facts.reversalEntryId, facts.now, facts.now2, facts.id, facts.companyId, facts.id2, facts.expectedVersion]),
        insertPmsChargeCorrectionEvents2: (facts: {
            fact0: string;
            id: string;
            companyId: string;
            id2: string;
            entry_id: string;
            status: string;
            userId: string;
            correctionVersion: number;
            reason: string;
            reversalEntryId: string | null;
            now: number;
        }) => write('pms_w083', [facts.fact0, facts.id, facts.companyId, facts.id2, facts.entry_id, facts.status, facts.userId, facts.correctionVersion, facts.reason, facts.reversalEntryId, facts.now]),
        updatePmsProperties2: (facts: {
            propertyVersionAfter: number;
            now: number;
            id: string;
            companyId: string;
            propertyVersion: number;
        }) => write('pms_w084', [facts.propertyVersionAfter, facts.now, facts.id, facts.companyId, facts.propertyVersion]),
        readAttachmentSets: facts => files.readAttachmentSets(facts),
        insertPmsTransferRequests: (facts: {
            id: `${string}-${string}-${string}-${string}-${string}`;
            companyId: string;
            id2: string;
            guestAccountId: string;
            shiftId: string;
            kind: "deposit" | "receipt";
            businessDate: string;
            currency: string;
            amount: number;
            reference: string;
            userId: string;
            now: number;
            now2: number;
        }) => write('pms_w085', [facts.id, facts.companyId, facts.id2, facts.guestAccountId, facts.shiftId, facts.kind, facts.businessDate, facts.currency, facts.amount, facts.reference, facts.userId, facts.now, facts.now2]),
        readPmsTransferRequests2: (facts: {
            id: string;
            companyId: string;
            id2: string;
        }) => nativePmsLockFirst<TransferRequestRow>('pms_lock_transfer_request', [facts.id, facts.companyId, facts.id2], db),
        updatePmsTransferRequests: (facts: {
            userId: string;
            fact1: number;
            id: string;
            version: number;
        }) => write('pms_w086', [facts.userId, facts.fact1, facts.id, facts.version]),
        readCompanyFxRates: (facts: {
            companyId: string;
            requestedCurrency: string;
        }) => nativePmsReadFirst('pms_rd_command_fx_rate',[facts.companyId, facts.requestedCurrency],db),
        readMarketingCampaigns: (facts: {
            companyId: string;
            fact1: string;
        }) => nativePmsReadFirst('pms_rd_command_marketing_campaign',[facts.companyId, facts.fact1],db),
        readPmsTransferRequests3: (facts: {
            id: string;
            companyId: string;
            id2: string;
        }) => nativePmsLockFirst<TransferRequestRow>('pms_lock_transfer_request', [facts.id, facts.companyId, facts.id2], db),
        updateFinanceBankTransactions: facts => finance.updateFinanceBankTransactions(facts),
        readPmsBookingPayments: (facts: {
            id: string;
        }) => nativePmsReadFirst('pms_rd_booking_payment_probe_property_pending', [facts.id], db),
        readPmsBookingAllocations: (facts: {
            id: string;
            toGuestAccountId: string;
        }) => nativePmsReadFirst<{ id: string }>('pms_rd_booking_allocation_exists', [facts.id, facts.toGuestAccountId], db),
        readPmsBookingPayments2: (facts: {
            reservationId: string;
        }) => nativePmsReadFirst('pms_rd_booking_payment_probe_reservation_pending', [facts.reservationId], db),
        readPmsBookingPayments3: (facts: {
            reservationId: string;
        }) => nativePmsReadFirst('pms_rd_booking_payment_probe_reservation_confirmed', [facts.reservationId], db),
        readAttachmentPublications: facts => files.readAttachmentPublications(facts),
        readPosConnections3: facts => pos.readPosConnections3(facts),
        updatePmsBookingEmails: (facts: {
            fact0: number;
            emailId: string;
            id: string;
        }) => write('pms_w087', [facts.fact0, facts.emailId, facts.id]).then(result => result.results[0] ?? null),
        updatePmsDocuments: (facts: {
            toGuestAccountId: string;
            id: string;
            id2: string;
        }) => write('pms_w088', [facts.toGuestAccountId, facts.id, facts.id2]),
        updatePmsTransferRequests2: (facts: {
            userId: string;
            matchedBankId: string;
            id: string;
            id2: string;
            fact4: number;
            id3: string;
        }) => write('pms_w089', [facts.userId, facts.matchedBankId, facts.id, facts.id2, facts.fact4, facts.id3]),
        updateFinanceBankTransactions2: facts => finance.updateFinanceBankTransactions2(facts),
        updatePmsProperties3: (facts: {
            name: string;
            businessDate: string;
            state: "setup" | "open" | "closing";
            fact3: string;
            version: number;
            fact5: number;
            id: string;
        }) => write('pms_w090', [facts.name, facts.businessDate, facts.state, facts.fact3, facts.version, facts.fact5, facts.id]),
        insertPmsJobs: (facts: {
            nightJob: string;
            id: string;
            businessDate: string;
            fact3: string;
            fact4: number;
        }) => write('pms_w091', [facts.nightJob, facts.id, facts.businessDate, facts.fact3, facts.fact4]),
        updatePmsJobs: (facts: {
            fact0: "pending" | "completed";
            fact1: number;
            id: string;
        }) => write('pms_w092', [facts.fact0, facts.fact1, facts.id]),
        readPmsJobs: (facts: {
            fact0: string | null;
            fact1: string | null;
            fact2: string | null;
            fact3: string | null;
        }) => nativePmsReadAll<{
            id: string;
            property_id: string;
            actor_json: string;
        }>('pms_rd_pending_jobs', [facts.fact0, facts.fact1, facts.fact2, facts.fact3], db).then(result=>result.results),
        readPmsProperties3: (facts: {
            property_id: string;
        }) => nativePmsLockFirst('pms_lock_property_id', [facts.property_id], db),
        updatePmsJobs2: (facts: {
            code: string;
            fact1: number;
            id: string;
        }) => write('pms_w093', [facts.code, facts.fact1, facts.id]),
        updatePmsRecords: (facts: {
            code: string;
            fact1: number;
            id: string;
        }) => write('pms_w094', [facts.code, facts.fact1, facts.id]),
        readContext2: () => nativePmsReadFirst('pms_rd_write_context', [], db),
        updatePmsProperties4: (facts: {
            version: number;
            fact1: number;
            id: string;
        }) => write('pms_w095', [facts.version, facts.fact1, facts.id]),
        readContext3: () => nativePmsReadFirst('pms_rd_write_context', [], db),
        updatePmsProperties5: (facts: {
            version: number;
            fact1: number;
            id: string;
        }) => write('pms_w096', [facts.version, facts.fact1, facts.id]),
        insertPmsRecordsBatch: (facts: Array<{
            id: string;
            id2: string;
            kind: Kind;
            fact3: string;
            version: number;
            updatedAt: number;
        }>) => write('pms_w097', [JSON.stringify(facts)]),
        readMoneyTransactionSnapshots: (facts: {
            companyId: string;
            fact1: string;
            date: string;
            fact3: string;
        }) => nativePmsReadAll<{
            source_id: string;
        }>('pms_rd_command_money_snapshot',[facts.companyId, facts.fact1, facts.date, facts.fact3],db),
        readPmsDashboard: (arg0: string, arg1: string) => readPmsDashboard(db, actor.holdingId ? actor : { companyId }, arg0, arg1),
        readPmsOperationsList: (arg0: string, arg1: string, arg2: {
            view: "list";
            section: "inventory" | "reservations" | "front-desk" | "rooms" | "housekeeping" | "guest-accounts" | "cashier" | "guests" | "night-audit";
            page: number;
            q: string;
        building?: string;
        floor?: string;
        typeId?: string;
            status: "" | "arrivals" | "departures" | "reserved" | "in_house" | "cancelled" | "no_show" | "completed" | "checked_out" | "payment_pending" | "confirmed" | "open" | "closed" | "reviewed" | "dirty" | "clean" | "inspected" | "running" | "blocked";
            from?: string | undefined;
            to?: string | undefined;
            selectedId?: string | undefined;
        }) => readPmsOperationsList(db, arg0, arg1, arg2),
        readPmsCalendar: (arg0: string, arg1: string, arg2: string) => readPmsCalendar(db, arg0, arg1, arg2),
        readPmsDetail: (arg0: string, arg1: string) => readPmsDetail(db, arg0, arg1),
        readPmsConfiguration: (arg0: string) => readPmsConfiguration(db, arg0),
        readAllPmsRecords: (arg0: string) => readAllPmsRecords(db, arg0),
        readPmsInventoryCommand: (propertyId: string) => readPmsInventoryCommand(db,propertyId),
        readPmsReservationCommand:(propertyId:string,guestId:string,source:string,externalRef:string)=>nativePmsReadAll<PmsStoredRecord>('pms_rd_reservation_command_records', [propertyId,propertyId,propertyId,guestId,propertyId,externalRef,source,externalRef], db).then(rows=>rows.results.map(decodePmsRecord)),
        readPmsHousekeepingCommand:(propertyId:string,targetId:string,targetKind:'task'|'room')=>nativePmsReadAll<PmsStoredRecord>('pms_rd_housekeeping_command', [propertyId,targetKind,targetId,propertyId], db)
            .then(rows=>rows.results.map(decodePmsRecord)),
        readPmsStayCommand: (propertyId, targetId, targetKind, guestId, guestAccountId, roomId) => nativePmsReadAll<PmsStoredRecord>('pms_rd_stay_command', [propertyId, targetId, targetKind, guestId, guestAccountId, roomId], db)
            .then(rows => rows.results.map(decodePmsRecord)),
        readPmsCashierCommand: (propertyId, targetId, targetKind, shiftId, userId) => nativePmsReadAll<PmsStoredRecord>('pms_rd_cashier_command', [propertyId, targetId, targetKind, shiftId, userId], db)
            .then(rows => rows.results.map(decodePmsRecord)),
        readPmsPosCommand: (propertyId, stayId, sourceKey) => nativePmsReadAll<PmsStoredRecord>('pms_rd_pos_command', [propertyId, stayId, sourceKey], db)
            .then(rows => rows.results.map(decodePmsRecord)),
        readPmsNightCommand: (propertyId, businessDate, targetId) => nativePmsReadAll<PmsStoredRecord>('pms_rd_night_command', [propertyId, businessDate, targetId], db)
            .then(rows => rows.results.map(decodePmsRecord)),
        readPmsGuestCommandRecord: (propertyId: string, guestId: string) => nativePmsReadAll<PmsStoredRecord>('pms_rd_guest_command_record', [propertyId, guestId], db).then(rows => rows.results.map(decodePmsRecord)),
        readPmsChoices: (id,selection) => readPmsChoices(db,id,selection),
        readPmsSetupFacts: (arg0: string) => readPmsSetupFacts(db, actor.holdingId ? actor : { companyId }, arg0),
        hospitalityDayControls: (arg0: string, arg1: string, arg2: string, arg3: string) => hospitalityDayControls(db, arg0, arg1, arg2, arg3),
        prepareJournal: (arg0: WorkContext, arg1: {
            chartId: string;
            periodId: string;
            entryDate: string;
            currency: string;
            sourceType: string;
            sourceId: string;
            memo: string;
            isOpening: false;
            lines: {
                accountId: string;
                debit: string;
                credit: string;
                dimensions: {
                    branchId: string;
                    propertyId: string;
                    recordId: string;
                };
                description: string;
            }[];
        }, arg2: `${string}-${string}-${string}-${string}-${string}`, arg3: "posted") => prepareJournal(db, arg0, arg1, arg2, arg3),
        assertProductionModuleEnabled: (arg0: string, arg1: "pms") => assertProductionModuleEnabled(db, arg0, arg1),
        prepareAttachmentBinding: (arg0: WorkContext, arg1: {
            attachmentSetIds: string[];
            bindingContract: {
                targetType: string;
                bindingType: string;
                contexts: {
                    purposeKey: string;
                    componentKind: "action";
                    componentRef: string;
                }[];
            };
            targetId: string;
            expectedTargetVersion: number;
            commandId: string;
            bindingId: string;
        }) => prepareAttachmentBinding(db, arg0, arg1),
        preparePmsAccounting: (arg0: WorkContext, arg1: Snapshot, arg2: unknown) => preparePmsAccounting(db, arg0, arg1, arg2),
        captureMoneySnapshots: async (actor, inputs) => {
            const prepared = await snapshotMoneyBatch(db, actor, inputs);
            if (prepared.statements.length) await db.batch(prepared.statements);
        },
        snapshotMoney: (arg0: WorkContext | {
            companyId: string;
        }, arg1: {
            sourceType: string;
            sourceId: string;
            amountKind: string;
            transactionDate: string;
            currency: string;
            currencyScale: number;
            amountUnits: string;
        } | {
            sourceType: string;
            sourceId: string;
            amountKind: string;
            amountUnits: string;
            transactionDate: string;
            currency: string;
            currencyScale: number;
        }) => snapshotMoney(db, arg0, arg1),
        pmsOperationalWork: (arg0: WorkContext) => pmsOperationalWork(db, arg0),
        snapshotMoneyReversal: (arg0: {
            companyId: string;
        }, arg1: {
            amountKind: string;
            amountUnits: string;
            original: {
                sourceType: string;
                sourceId: string;
                amountKind: string;
            };
            sourceType: string;
            sourceId: string;
            transactionDate: string;
        } | {
            amountUnits: string;
            original: {
                sourceType: string;
                sourceId: string;
                amountKind: string;
            };
            sourceType: string;
            sourceId: string;
            amountKind: string;
            transactionDate: string;
        }) => snapshotMoneyReversal(db, arg0, arg1),
        snapshotMoneyCarry: (arg0: {
            companyId: string;
        }, arg1: {
            amountUnits: string;
            allocationOffsetUnits: string;
            original: {
                sourceType: string;
                sourceId: string;
                amountKind: string;
            };
            sourceType: string;
            sourceId: string;
            amountKind: string;
            transactionDate: string;
        } | {
            amountUnits: string;
            original: {
                sourceType: string;
                sourceId: string;
                amountKind: string;
            };
            sourceType: string;
            sourceId: string;
            amountKind: string;
            transactionDate: string;
        } | {
            amountKind: string;
            amountUnits: string;
            original: {
                sourceType: string;
                sourceId: string;
                amountKind: string;
            };
            sourceType: string;
            sourceId: string;
            transactionDate: string;
        }) => snapshotMoneyCarry(db, arg0, arg1), transactional: isTransactionalSqlDatabase(db), transaction: (work,propertyLockId,command) => { if (!isTransactionalSqlDatabase(db))
            throw new Error("POSTGRES_REQUIRED"); const options=propertyLockId?{sessionLock:{namespace:'erpx:pms:property',key:propertyLockId},preferIndexedReads:true,pipelineBatches:true}:undefined;
            return command ? withPmsPurchasedCommand(db,command,tx=>work(unit(tx, companyId, actor)),options) : db.transaction(tx => work(unit(tx, companyId, actor)),options); }, batch: steps => { const statements: SqlStatement[] = []; for (const step of steps) { if (isWrite(step)) throw new ApiError(503, 'PMS_NATIVE_WRITE_BATCH_UNSUPPORTED', 'Native Hotel writes cannot join a database batch.'); statements.push(step); } return db.batch(statements); }, replay: (...args) => replayCommand(db, ...args), execute: (...args) => nativePmsExecuteCommand(db, ...args)
    };
}
const application = createPmsApplication<WriteEffect>({ forActor: async (actor) => unit((await holdingResources(actor.holdingId)).write, actor.companyId, actor), clock: { now: () => Date.now() }, uuid: randomUUID, hash: value => createHash("sha256").update(value).digest("hex"), require: requirePermission, error: (status, code, message,details) => new ApiError(status, code, message,details), isBusinessError: (error): error is ApiError => error instanceof ApiError, environment: key => process.env[key] });
/** Private owner bridge for other locked PMS command snapshots. */
export function hydratePmsReceiptAllocationCredits(db:SqlDatabase,s:Snapshot){return application.hydrateReceiptAllocationCredits(unit(db, s.property.companyId),s);}
export function loadPms(db: SqlDatabase, actor: WorkContext, id: string, lock = false, selection?: PmsReadSelection) { return application.loadPms(unit(db, actor.companyId, actor), actor, id, lock, selection); }
export async function pmsWorkspace(actor: WorkContext, propertyId?: string, includeDayControls = false, frontMode = false, selection?: PmsReadSelection) {
    requirePermission(actor, "pms.read");
    const mode = await pmsPackageEnforcementMode(), purchases = mode === "disabled" ? undefined
      : await readPurchasedAccesses(async () => (await holdingResources(actor.holdingId)).write, mode, actor.companyId,
        ["pms.reservations", "pms.front-desk", "pms.rooms", "pms.housekeeping", "pms.guest-accounts", "pms.night-audit", "pms.minibar", "pms.linen", "inventory.stock-core", "finance.hotel-posting"]);
    if (purchases && !purchases["pms.front-desk"].history) throw new ApiError(403, "PACKAGE_REQUIRED", "This package does not permit the requested Hotel workspace.");
    const data: Awaited<ReturnType<typeof application.pmsWorkspace>> & { purchases?: Record<string, PurchasedAccess> } = await application.pmsWorkspace(actor, propertyId, includeDayControls, frontMode, selection);
    if (purchases) data.purchases = purchases;
    return data;
}
export function effects(db: SqlDatabase, actor: WorkContext, s: Snapshot, e: Effects) { return application.effects(unit(db, actor.companyId, actor), actor, s, e); }
export function pmsCommand(db: TransactionalSqlDatabase, actor: WorkContext, raw: unknown, key: string, worker = false) { return application.pmsCommand(unit(db, actor.companyId, actor), actor, raw, key, worker); }
export function drainPms(db: TransactionalSqlDatabase, propertyId?: string, jobId?: string) { return application.drainPms(unit(db, ''), propertyId, jobId); }
export async function pmsWork(actor: WorkContext): Promise<import("@erpx/work-projection-ui/lib/work-item").WorkItem[]> {
    if (!(hasPermission(actor, "pms.read") || hasPermission(actor, "finance.read") && hasPermission(actor, "pms.reports")) || actor.departmentId || actor.beta) return [];
    const mode = await pmsPackageEnforcementMode(), access = mode === "disabled" ? undefined
      : (await readPurchasedAccesses(async () => (await holdingResources(actor.holdingId)).write, mode, actor.companyId, ["pms.front-desk"]))["pms.front-desk"];
    if (access && !access.history) return [];
    const rows = [...await application.pmsWork(actor), ...await roomChargeReversalWork(actor, "pms")];
    return access && !access.settleExisting ? rows.map(row => ({ ...row, canAct: false, queue: "waiting" })) : rows;
}
export function applyPosRoomCharge(tx: SqlDatabase, actor: WorkContext, raw: z.infer<typeof roomChargeSchema>, expectedPropertyVersion: number) { return application.applyPosRoomCharge(unit(tx, actor.companyId, actor), actor, raw, expectedPropertyVersion); }
export function reversePosRoomCharge(tx: SqlDatabase, actor: WorkContext, input: {
    propertyId: string;
    sourceKey: string;
    expectedPropertyVersion: number;
    reason: string;
    total: number;
}) { return application.reversePosRoomCharge(unit(tx, actor.companyId, actor), actor, input); }
export function persistPmsRecords(tx: SqlDatabase, s: Snapshot, original: Map<string, string>) { return application.persistPmsRecords(unit(tx, s.property.companyId), s, original); }
export type PmsWorkspace = Awaited<ReturnType<typeof pmsWorkspace>>;
