import {withFinancePurchasedCommand,withFinancePurchasedRead} from "@erpx/finance-server/adapters/purchase-boundary";
import {nativeFinanceGuard, nativeFinanceReadAll, nativeFinanceReadFirst, nativeFinanceReadScalarFirst} from './native-finance-read';

import { nativeFinanceTaxRegister } from '@erpx/collaboration-server/public/native/native-finance-tax-register';
import { financeOwnerDecisionEffects } from "@erpx/workflow-server/public/finance-owner-decision-effects";
import {financeTaxSourceVersion} from "@erpx/commerce-server/public/finance-tax-source-version";
import { createVatRegister } from '@erpx/finance-server/application/vat-register';
import { type VatTaxEntryPlan, monthDates, vatEntrySchema, taxReviewSchema, vatCorrectionSchema, vatPackageSchema, vatFilingSchema, type TaxRow, type VatSourceType, type VatCloseEvidence } from '@erpx/finance-server/domain/vat-register';
export { vatEntrySchema, taxReviewSchema, vatCorrectionSchema, vatPackageSchema, vatFilingSchema } from '@erpx/finance-server/domain/vat-register';
export type { TaxRow, VatCloseEvidence, VatCorrectionDetail } from '@erpx/finance-server/domain/vat-register';
import "server-only";
import { createHash } from "node:crypto";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
const digest = (value: unknown) => createHash("sha256").update(JSON.stringify(value)).digest("hex");
async function vatSourceRow(write: SqlDatabase, actor: WorkContext, sourceType: VatSourceType, id: string) {
    if (sourceType === "invoice")
        return nativeFinanceReadFirst<TaxRow>('finance_rd_tax_register_source_invoice', [id, actor.companyId], write);
    if (sourceType === 'billing_credit')
        return nativeFinanceReadFirst<TaxRow>('finance_rd_tax_register_source_billing_credit', [id, actor.companyId], write);
    return nativeFinanceReadFirst<TaxRow>('finance_rd_tax_register_source_commerce_return', [id, actor.companyId], write);
}
function sourceGuards(write: SqlDatabase, actor: WorkContext, key: string, type: "invoice" | "commerce_return" | "billing_credit", source: TaxRow, prefix = "") {
    return [
        type === "invoice" ? nativeFinanceGuard('finance_guard_tax_source_version_invoice', key, `${prefix}tax-source-version`, [source.id, actor.companyId, source.version]) : type === "billing_credit" ? nativeFinanceGuard('finance_guard_tax_source_version_billing', key, `${prefix}tax-source-version`, [source.id, actor.companyId, source.version]) : financeTaxSourceVersion(write).guard(key, `${prefix}tax-source-version`, source.id as string, actor.companyId, source.version as number),
        nativeFinanceGuard('finance_guard_tax_party_version', key, `${prefix}tax-party-version`, [source.party_id, actor.companyId, source.party_version]),
        nativeFinanceGuard('finance_guard_tax_profile_statutory', key, `${prefix}statutory-profile`, [actor.companyId, source.chart_id, source.accounting_date]),
    ];
}
function decision(write: SqlDatabase, actor: WorkContext, key: string, id: string, operation: string, version: number, input: unknown) {
    return financeOwnerDecisionEffects(write).appendRetainedLayoutDecision({id:crypto.randomUUID(),commandId:key,recordId:id,action:operation,actorId:actor.userId,assignmentId:actor.assignmentId,reviewedVersion:version,inputDigest:digest(input),createdAt:Date.now()});
}
async function insertTaxEntry(write: SqlDatabase, actor: WorkContext, p: VatTaxEntryPlan) {
    return await nativeFinanceTaxRegister(write, actor.companyId).taxEntryInsert([p.id, actor.companyId, p.chartId, p.financialEventId, p.taxAccountId, p.sourceType, p.sourceId, p.sourceVersion, p.originalEntryId, p.direction, p.documentDate, p.accountingDate, p.taxPointDate, p.claimMonth, p.documentReference, p.treatment, p.deductibleBps, p.taxableMinor, p.taxMinor, p.deductibleMinor, p.sourceHash, p.evidenceJson, actor.userId, p.createdAt, p.replacesEntryId, p.correctionId]);
}
async function originalVatEntry(write: SqlDatabase, actor: WorkContext, source: TaxRow) {
    return nativeFinanceReadFirst<TaxRow>('finance_rd_tax_original_entry',[actor.companyId, source.invoice_id],write);
}
export async function prepareVatEntry(actor: WorkContext, raw: z.infer<typeof vatEntrySchema>, key: string) { return withFinancePurchasedCommand(actor,{key:key,operation:"finance.tax.prepare",purpose:"settle-existing",capability:"finance.tax"},tx=>vatService(tx).prepareVatEntry(actor, raw, key)); }
export async function reviewVatEntry(actor: WorkContext, id: string, action: "approve" | "reject", raw: z.infer<typeof taxReviewSchema>, key: string) { return withFinancePurchasedCommand(actor,{key:key,operation:`finance.tax.${action}`,purpose:"settle-existing",capability:"finance.tax"},tx=>vatService(tx).reviewVatEntry(actor, id, action, raw, key)); }
async function familyEvidence(write: SqlDatabase, actor: WorkContext, familyId: string) {
    return String(await nativeFinanceReadScalarFirst<string>('finance_rd_tax_family_evidence',[actor.companyId, familyId, actor.companyId, familyId, actor.companyId, familyId, actor.companyId, familyId, actor.companyId, familyId],write,"value"));
}
function familyGuard(write: SqlDatabase, actor: WorkContext, key: string, familyId: string, json: string) {
    return nativeFinanceGuard('finance_guard_tax_family_evidence',key,"vat-correction-family",[actor.companyId, familyId, actor.companyId, familyId, actor.companyId, familyId, actor.companyId, familyId, actor.companyId, familyId, json]);
}
export async function prepareVatCorrection(actor: WorkContext, entryId: string, raw: z.infer<typeof vatCorrectionSchema>, key: string) { return withFinancePurchasedCommand(actor,{key:key,operation:"finance.vat-correction.prepare",purpose:"settle-existing",capability:"finance.tax"},tx=>vatService(tx).prepareVatCorrection(actor, entryId, raw, key)); }
export async function reviewVatCorrection(actor: WorkContext, id: string, action: "approve" | "reject", raw: z.infer<typeof taxReviewSchema>, key: string) { return withFinancePurchasedCommand(actor,{key:key,operation:`finance.vat-correction.${action}`,purpose:"settle-existing",capability:"finance.tax"},tx=>vatService(tx).reviewVatCorrection(actor, id, action, raw, key)); }
// The hash covers the complete reviewed register for the month. List limits in
// the workspace do not truncate calculation or source-change checks.
function reconciliationGuards(write: SqlDatabase, actor: WorkContext, key: string, chartId: string, endDate: string, effectiveDate: string, rows: TaxRow[]) {
    const args = [actor.companyId, chartId, effectiveDate, endDate];
    return [
        nativeFinanceGuard('finance_guard_tax_reconciliation_evidence',key,"vat-gl-evidence",[...args, ...args, ...args, ...args, JSON.stringify(rows)]),
        nativeFinanceGuard('finance_guard_tax_missing_sources',key,"vat-missing-sources",[...args, ...args, ...args]),
        nativeFinanceGuard('finance_guard_tax_pending_corrections',key,"vat-pending-corrections",[actor.companyId, chartId, endDate]),
    ];
}
export async function calculateVatCloseEvidence(write: SqlDatabase, actor: WorkContext, endDate: string): Promise<VatCloseEvidence | null> { return vatService(write).calculateVatCloseEvidence(actor, endDate); }
function registerGuard(write: SqlDatabase, actor: WorkContext, key: string, p: TaxRow, json: string) {
    return nativeFinanceGuard('finance_guard_tax_register_json',key,"vat-register",[actor.companyId, p.chart_id, p.filing_month, json]);
}
async function packageEvent(write: SqlDatabase, actor: WorkContext, key: string, id: string, version: number, action: string, evidence: unknown) {
    return await nativeFinanceTaxRegister(write, actor.companyId).packageEvent([crypto.randomUUID(), id, key, version, action, actor.userId, JSON.stringify(evidence), Date.now()]);
}
export async function prepareVatPackage(actor: WorkContext, raw: z.infer<typeof vatPackageSchema>, key: string) { return withFinancePurchasedCommand(actor,{key:key,operation:"finance.vat-package.prepare",purpose:"settle-existing",capability:"finance.tax"},tx=>vatService(tx).prepareVatPackage(actor, raw, key)); }
export async function approveVatPackage(actor: WorkContext, id: string, raw: z.infer<typeof taxReviewSchema>, key: string) { return withFinancePurchasedCommand(actor,{key:key,operation:"finance.vat-package.approve",purpose:"settle-existing",capability:"finance.tax"},tx=>vatService(tx).approveVatPackage(actor, id, raw, key)); }
export async function exportVatWorkpaper(actor: WorkContext, id: string, raw: z.infer<typeof taxReviewSchema>, key: string) { return withFinancePurchasedCommand(actor,{key:key,operation:"finance.vat-package.export",purpose:"settle-existing",capability:"finance.tax"},tx=>vatService(tx).exportVatWorkpaper(actor, id, raw, key)); }
export async function recordVatFiling(actor: WorkContext, id: string, raw: z.infer<typeof vatFilingSchema>, key: string) { return withFinancePurchasedCommand(actor,{key:key,operation:"finance.vat-package.file",purpose:"settle-existing",capability:"finance.tax"},tx=>vatService(tx).recordVatFiling(actor, id, raw, key)); }
export async function supersedeVatPackage(actor: WorkContext, id: string, raw: z.infer<typeof taxReviewSchema>, key: string) { return withFinancePurchasedCommand(actor,{key:key,operation:"finance.vat-package.supersede",purpose:"settle-existing",capability:"finance.tax"},tx=>vatService(tx).supersedeVatPackage(actor, id, raw, key)); }
export async function vatWorkspace(actor: WorkContext, query: {
    chartId?: string;
    filingMonth?: string;
} = {}) { return withFinancePurchasedRead(actor,db=>vatService(db).vatWorkspace(actor, query),"finance.tax"); }
export async function vatCorrectionDetail(actor: WorkContext, id: string) { return withFinancePurchasedRead(actor,db=>vatService(db).vatCorrectionDetail(actor, id),"finance.tax"); }
export async function taxEntryDetail(actor: WorkContext, id: string) { return withFinancePurchasedRead(actor,db=>vatService(db).taxEntryDetail(actor, id),"finance.tax"); }
export async function vatPackageDetail(actor: WorkContext, id: string) { return withFinancePurchasedRead(actor,db=>vatService(db).vatPackageDetail(actor, id),"finance.tax"); }
export async function vatPackageExport(actor: WorkContext, id: string) { return withFinancePurchasedRead(actor,db=>vatService(db).vatPackageExport(actor, id),"finance.tax"); }
function vatService(provided?: SqlDatabase) {
    let pending: Promise<SqlDatabase> | undefined;
    const db = (actor: WorkContext) => provided ? Promise.resolve(provided) : pending ??= holdingResources(actor.holdingId).then(r => r.write);
    return createVatRegister({ error: (...args) => new ApiError(...args), permission: requirePermission, ready: async (actor) => { await db(actor); }, now: Date.now, digest, hashBytes: value => createHash('sha256').update(value).digest('hex'), replay: async <Result>(actor: WorkContext, key: string, operation: string, id: string, input: unknown) => replayCommand<Result>(await db(actor), actor, key, operation, id, input), vatSource: async (actor, type, id) => vatSourceRow(await db(actor), actor, type, id), profile: async (actor, chartId, date) => nativeFinanceReadFirst<TaxRow>('finance_rd_tax_profile',[actor.companyId, chartId, date],await db(actor)), package: async (actor, id) => nativeFinanceReadFirst<TaxRow>('finance_rd_tax_package',[id, actor.companyId],await db(actor)), correction: async (actor, id) => nativeFinanceReadFirst<TaxRow>('finance_rd_tax_correction',[id, actor.companyId],await db(actor)), originalVatEntry: async (actor, source) => originalVatEntry(await db(actor), actor, source), familyEvidence: async (actor, id) => familyEvidence(await db(actor), actor, id), fullRegister: async (actor, chartId, filingMonth) => nativeFinanceReadScalarFirst<string>('finance_rd_tax_register_json',[actor.companyId, chartId, filingMonth],await db(actor),'value'), reconciliationRows: async (actor, chartId, start, end) => { const args = [actor.companyId, chartId, start, end]; return (await nativeFinanceReadAll<TaxRow>('finance_rd_tax_register_reconciliation_rows', [...args, ...args, ...args, ...args], await db(actor))).results; }, missingSources: async (actor, chartId, start, end) => { const args = [actor.companyId, chartId, start, end]; return nativeFinanceReadScalarFirst<number>('finance_rd_tax_register_missing_sources', [...args, ...args, ...args], await db(actor),'count'); }, pendingCorrectionCount: async (actor, chartId, end) => nativeFinanceReadScalarFirst<number>('finance_rd_tax_pending_correction_count',[actor.companyId, chartId, end],await db(actor),'count'), commitPrepareVatEntry: async (facts) => {
            const { actor, key, input, id, ledger, deductible, source, familyId, taxEntry } = facts;
            const write = await db(actor);
            return nativeFinanceCommit(write, actor, key, "finance.tax.prepare", input, id, 1, { id, status: "prepared", version: 1, taxMinor: ledger, deductibleMinor: deductible }, 'collab_tax_entry_insert', [taxEntry.id, actor.companyId, taxEntry.chartId, taxEntry.financialEventId, taxEntry.taxAccountId, taxEntry.sourceType, taxEntry.sourceId, taxEntry.sourceVersion, taxEntry.originalEntryId, taxEntry.direction, taxEntry.documentDate, taxEntry.accountingDate, taxEntry.taxPointDate, taxEntry.claimMonth, taxEntry.documentReference, taxEntry.treatment, taxEntry.deductibleBps, taxEntry.taxableMinor, taxEntry.taxMinor, taxEntry.deductibleMinor, taxEntry.sourceHash, taxEntry.evidenceJson, actor.userId, taxEntry.createdAt, taxEntry.replacesEntryId, taxEntry.correctionId], [
                ...sourceGuards(write, actor, key, input.sourceType, source),
                nativeFinanceGuard('finance_guard_tax_family_correction_absent', key, "tax-family-correction", [actor.companyId, familyId]),
            ]);
        }, entry: async (facts) => { const { id, actor } = facts; return nativeFinanceReadFirst<TaxRow>('finance_rd_tax_entry',[id, actor.companyId],await db(actor)); }, commitReviewVatEntry: async (facts) => {
            const { actor, key, operation, input, id, status, verifiedSource, entry } = facts;
            const write = await db(actor);
            return nativeFinanceCommit(write, actor, key, operation, input, id, input.expectedVersion + 1, { id, status, version: input.expectedVersion + 1 }, 'collab_tax_entry_decision', [status, actor.userId, input.reason, Date.now(), id], [
                nativeFinanceGuard('finance_guard_tax_entry_prepared', key, "tax-entry", [id, actor.companyId, input.expectedVersion]), ...(verifiedSource ? sourceGuards(write, actor, key, entry.source_type as VatSourceType, verifiedSource.source) : []),
                decision(write, actor, key, id, operation, input.expectedVersion, input),
            ]);
        }, previousEntry: async (facts) => { const { entryId, actor } = facts; return nativeFinanceReadFirst<TaxRow>('finance_rd_tax_previous_entry',[entryId, actor.companyId],await db(actor)); }, pendingFamily: async (facts) => { const { actor, familyId } = facts; return nativeFinanceReadFirst<{ id: string }>('finance_rd_tax_pending_family',[actor.companyId, familyId],await db(actor)); }, commitPrepareVatCorrection: async (facts) => {
            const { actor, key, operation, entryId, input, id, members, taxEntries, familyId, json, previous } = facts;
            const write = await db(actor), now = Date.now();
            const entries = taxEntries.flatMap(p => [p.id, actor.companyId, p.chartId, p.financialEventId, p.taxAccountId, p.sourceType, p.sourceId, p.sourceVersion, p.originalEntryId, p.direction, p.documentDate, p.accountingDate, p.taxPointDate, p.claimMonth, p.documentReference, p.treatment, p.deductibleBps, p.taxableMinor, p.taxMinor, p.deductibleMinor, p.sourceHash, p.evidenceJson, actor.userId, p.createdAt, p.replacesEntryId, p.correctionId]);
            return nativeFinanceCommit(write, actor, key, operation, { entryId, ...input }, id, 1, { id, status: "prepared", version: 1, entryCount: members.length }, 'collab_vat_correction_prepare', [
                id, actor.companyId, previous.chart_id, entryId, familyId, input.reason, json, actor.userId, now, taxEntries.length, ...entries,
            ], [
                familyGuard(write, actor, key, familyId, json),
                nativeFinanceGuard('finance_guard_tax_current_entry_approved', key, "vat-correction-current", [entryId, actor.companyId, input.expectedEntryVersion]),
                nativeFinanceGuard('finance_guard_tax_vat_correction_volume', key, "vat-correction-volume", [actor.companyId]),
                ...members.flatMap((member, index) => sourceGuards(write, actor, key, member.facts.sourceType, member.current.source, `replacement-${index}-`)),
            ]);
        }, replacementEntries: async (facts) => { const { id, actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<TaxRow>('finance_rd_tax_register_replacement_entries', [id], write)).results; }, commitReviewVatCorrection: async (facts) => {
            const { actor, key, operation, input, id, status, entries, verifiedFamilyJson, correction, verifiedSources, now } = facts;
            const write = await db(actor);
            return nativeFinanceCommit(write, actor, key, operation, input, id, input.expectedVersion + 1, { id, status, version: input.expectedVersion + 1, entryCount: entries.length }, 'collab_vat_correction_decide', [status, actor.userId, input.reason, now, id, status, actor.userId, input.reason, now, id], [
                nativeFinanceGuard('finance_guard_tax_vat_correction_prepared', key, "vat-correction-version", [id, actor.companyId, input.expectedVersion]),
                nativeFinanceGuard('finance_guard_tax_correction_family', key, "vat-correction-entries", [id, JSON.stringify(entries)]), ...(verifiedFamilyJson !== null ? [familyGuard(write, actor, key, String(correction.family_source_id), verifiedFamilyJson), ...verifiedSources.flatMap((current, index) => sourceGuards(write, actor, key, entries[index].source_type as VatSourceType, current.source, `replacement-${index}-`))] : []),
                decision(write, actor, key, id, operation, input.expectedVersion, input),
            ]);
        }, commitPrepareVatPackage: async (facts) => {
            const { actor, key, operation, input, id, result, r, dates, p, reconciliation, runId, now, snapshot, original } = facts;
            const write = await db(actor);
            return nativeFinanceCommit(write, actor, key, operation, input, id, 1, { id, status: "prepared", version: 1, result }, 'collab_tax_package_prepare', [
                runId, actor.companyId, actor.holdingId, r.sourceHash, JSON.stringify({ registerEntryIds: r.entries.map(e => e.id) }), JSON.stringify(result), JSON.stringify({ engine: "source-vat-register-v1", preparationOnly: true, priorCreditsIncluded: false }), actor.userId, now, now,
                id, actor.companyId, input.filingKind, runId, dates.end, actor.userId, now, now, input.chartId, input.filingMonth, r.sourceHash, JSON.stringify(snapshot), original?.id ?? null, JSON.stringify({ preparationReason: input.reason }),
                crypto.randomUUID(), id, key, 1, "prepare", actor.userId, JSON.stringify({ sourceHash: r.sourceHash, reason: input.reason }), now,
            ], [
                registerGuard(write, actor, key, { chart_id: input.chartId, filing_month: input.filingMonth }, r.json),
                ...reconciliationGuards(write, actor, key, input.chartId, dates.end, String(p.effective_date), reconciliation.rows),
                nativeFinanceGuard('finance_guard_tax_profile_approved', key, "vat-profile", [p.id, actor.companyId]),
            ]);
        }, commitApproveVatPackage: async (facts) => {
            const { actor, key, operation, input, id, p, r, currentProfile, current } = facts;
            const write = await db(actor), now = Date.now();
            return nativeFinanceCommit(write, actor, key, operation, input, id, input.expectedVersion + 1, { id, status: "approved_for_export", version: input.expectedVersion + 1 }, 'collab_tax_package_approve', [
                actor.userId, actor.userId, input.reason, now, id,
                actor.userId, actor.userId, now, p.calculation_run_id,
            ], [
                nativeFinanceGuard('finance_guard_tax_statutory_package_prepared', key, "vat-package", [id, actor.companyId, input.expectedVersion]),
                nativeFinanceGuard('finance_guard_tax_calculation_prepared', key, "vat-calculation", [p.calculation_run_id, actor.companyId]),
                registerGuard(write, actor, key, p, r.json),
                ...reconciliationGuards(write, actor, key, String(p.chart_id), String(p.effective_date), String(currentProfile.effective_date), current.rows),
                decision(write, actor, key, id, operation, input.expectedVersion, input),
            ]);
        }, commitExportVatWorkpaper: async (facts) => {
            const { actor, key, operation, input, id, p, content, exportHash, r, currentProfile, current } = facts;
            const write = await db(actor), now = Date.now();
            return nativeFinanceCommit(write, actor, key, operation, input, id, input.expectedVersion + 1, { id, status: "exported", version: input.expectedVersion + 1, filename: `ERPX-PP30-workpaper-${p.filing_month}.csv`, content, exportHash }, 'collab_tax_package_export', [
                content, exportHash, now, id,
                crypto.randomUUID(), id, key, input.expectedVersion + 1, "export", actor.userId, JSON.stringify({ exportHash, reason: input.reason }), now,
            ], [
                nativeFinanceGuard('finance_guard_tax_statutory_package_approved_for_export', key, "vat-package", [id, actor.companyId, input.expectedVersion]), registerGuard(write, actor, key, p, r.json),
                ...reconciliationGuards(write, actor, key, String(p.chart_id), String(p.effective_date), String(currentProfile.effective_date), current.rows),
            ]);
        }, commitRecordVatFiling: async (facts) => {
            const { actor, key, operation, input, id } = facts;
            const write = await db(actor), now = Date.now();
            return nativeFinanceCommit(write, actor, key, operation, input, id, input.expectedVersion + 1, { id, status: "filed", version: input.expectedVersion + 1 }, 'collab_tax_package_file', [
                input.filingReference, Date.parse(`${input.filedDate}T00:00:00+07:00`), JSON.stringify({ filing: input }), now, id,
                crypto.randomUUID(), id, key, input.expectedVersion + 1, "file", actor.userId, JSON.stringify(input), now,
            ], [
                nativeFinanceGuard('finance_guard_tax_statutory_package_exported', key, "vat-package", [id, actor.companyId, input.expectedVersion]),
            ]);
        }, commitSupersedeVatPackage: async (facts) => {
            const { actor, key, operation, input, id } = facts;
            const write = await db(actor), now = Date.now();
            return nativeFinanceCommit(write, actor, key, operation, input, id, input.expectedVersion + 1, { id, status: "superseded", version: input.expectedVersion + 1 }, 'collab_tax_package_supersede', [
                now, id,
                crypto.randomUUID(), id, key, input.expectedVersion + 1, "supersede", actor.userId, JSON.stringify(input), now,
            ], [
                nativeFinanceGuard('finance_guard_tax_statutory_package_open', key, "vat-package", [id, actor.companyId, input.expectedVersion]),
            ]);
        }, profiles: async (facts) => { const { actor } = facts; return (await nativeFinanceReadAll<TaxRow>('finance_rd_tax_profiles',[actor.companyId],await db(actor))).results; }, chart: async (facts) => { const { chartId, actor } = facts; return nativeFinanceReadFirst<{ id: string }>('finance_rd_tax_chart',[chartId, actor.companyId],await db(actor)); }, workspaceEntries: async (facts) => { const { actor, chartId, filingMonth } = facts; const write = await db(actor); return (await nativeFinanceReadAll<TaxRow>('finance_rd_tax_register_workspace_entries', [actor.companyId, chartId, filingMonth], write)).results; }, workspaceCandidates: async (facts) => {
            const { actor, chartId } = facts;
            const write = await db(actor);
            return (await nativeFinanceReadAll<TaxRow>('finance_rd_tax_register_workspace_candidates', [actor.companyId, chartId, actor.companyId, chartId, actor.companyId, chartId], write)).results;
        }, workspacePackages: async (facts) => { const { actor, chartId, filingMonth } = facts; const write = await db(actor); return (await nativeFinanceReadAll<TaxRow>('finance_rd_tax_register_workspace_packages', [actor.companyId, chartId, filingMonth], write)).results; }, workspaceCorrections: async (facts) => { const { actor, chartId } = facts; const write = await db(actor); return (await nativeFinanceReadAll<TaxRow>('finance_rd_tax_register_workspace_corrections', [actor.companyId, chartId], write)).results; }, correctionDetailRows: async (facts) => { const { id, actor, correction } = facts; const write = await db(actor); return (await nativeFinanceReadAll<TaxRow>('finance_rd_tax_register_correction_detail_rows', [id, actor.companyId, correction.root_entry_id], write)).results; }, entryHistory: async (facts) => { const { actor, entry } = facts; const write = await db(actor); return (await nativeFinanceReadAll<TaxRow>('finance_rd_tax_register_entry_history', [actor.companyId, entry.source_type, entry.source_id], write)).results; }, currentEntry: async (facts) => { const { actor, entry } = facts; return nativeFinanceReadFirst<TaxRow>('finance_rd_tax_current_entry',[actor.companyId, entry.source_type, entry.source_id],await db(actor)); }, sourceVersion: async (facts) => { const { entry, actor } = facts; const write = await db(actor); return entry.source_type === "invoice" ? nativeFinanceReadFirst<TaxRow>('finance_rd_tax_source_version_invoice',[entry.source_id,actor.companyId],write) : entry.source_type === "billing_credit" ? nativeFinanceReadFirst<TaxRow>('finance_rd_tax_source_version_billing',[entry.source_id,actor.companyId],write) : financeTaxSourceVersion(write).read(String(entry.source_id),actor.companyId); }, packageEvents: async (facts) => { const { id, actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<TaxRow>('finance_rd_tax_register_package_events', [id], write)).results; }, registerJson: async (facts) => { const { actor, p } = facts; return nativeFinanceReadScalarFirst<string>('finance_rd_tax_register_json',[actor.companyId, p.chart_id, p.filing_month],await db(actor),"value"); }, pendingCorrections: async (facts) => { const { actor, p } = facts; return nativeFinanceReadScalarFirst<number>('finance_rd_tax_pending_correction_count',[actor.companyId, p.chart_id, monthDates(String(p.filing_month)).end],await db(actor),'count'); }, closeProfile: async (facts) => { const { actor, endDate } = facts; return nativeFinanceReadFirst<TaxRow>('finance_rd_tax_close_profile',[actor.companyId, endDate],await db(actor)); } });
}
