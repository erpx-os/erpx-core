import { thaiStatutoryEmployees } from './pp-read-tail-r65-native';
import { thaiProfilesEffective, thaiProfilesOptional } from './pp-read-tail-r67-native';
import {
    PP_GUARD_THAI_ENGAGEMENT_VERSION,
    PP_GUARD_THAI_PROFILE_APPROVED,
    PP_GUARD_THAI_PROFILE_OVERLAP,
    PP_GUARD_THAI_PROFILE_VERSION,
    PP_GUARD_THAI_PACK_EFFECTIVE,
    PP_GUARD_THAI_RETAINED_YTD_COUNT,
    PP_GUARD_THAI_RETAINED_YTD_ITEM,
    thaiPayrollPriorItems,
    thaiPayrollProfile,
} from './pp-read-tail-r26-native';
import { readRetainedPack, readStatutoryCountryPack, readStatutoryItems, readStatutoryPayGroup, readStatutoryRun } from './native-lane-8/client';
import { nativePpGuard, nativePpLock } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import { PP_LOCK_ADVISORY } from './pp-read-tail-r67-native';
import { payrollStatutory } from '@erpx/collaboration-server/public/native/native-payroll-statutory';
import { withPayrollPurchasedCommand, withPayrollPurchasedRead } from "@erpx/people-payroll-server/adapters/payroll-purchases";
import {payrollStatutoryDecisionEffects} from '@erpx/workflow-server/public/payroll-statutory-decision-effects';
import "server-only";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativePpLedgerCommit} from './native-people-payroll-commit';
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { type PayrollStatutoryRun, type PackRow, thaiPayrollProfileSchema, thaiPayrollProfileDecisionSchema, type Profile, type PriorItem, type ThaiPayrollEvidence, type Calculated } from '@erpx/people-payroll-server/domain/payroll-statutory';
import { createPayrollStatutoryApplication, type PayrollStatutoryRepository } from '@erpx/people-payroll-server/application/payroll-statutory';
export { thaiPayrollProfileSchema, thaiPayrollProfileDecisionSchema } from '@erpx/people-payroll-server/domain/payroll-statutory';
export type { PayrollStatutoryRun, ThaiPayrollEvidence } from '@erpx/people-payroll-server/domain/payroll-statutory';
/** The native row exposes a numeric `version`; the owner application pins the
 * historical string-typed `PackRow` contract. */
const asPackRow = (row: Awaited<ReturnType<typeof readStatutoryCountryPack>>): PackRow | null =>
    row ? { ...row, version: String(row.version) } : null;
function application(provided?: SqlDatabase) {
    let database = provided!;
    const repository: PayrollStatutoryRepository<SqlStatement> = { countryPack(country_pack_id: string) { return readStatutoryCountryPack(database, country_pack_id).then(asPackRow); },
        payGroup(pay_group_id: string, company_id: string) { return readStatutoryPayGroup(database, company_id, pay_group_id); },
        guardEmployeeEngagement(key: string, value: "engagement", engagementId: string, companyId: string, expectedEngagementVersion: number) { return nativePpGuard(PP_GUARD_THAI_ENGAGEMENT_VERSION, key, value, [engagementId, companyId, expectedEngagementVersion]); },
        insertProfile(id: string, companyId: string, engagementId: string, taxYear: number, effectiveFrom: string, effectiveTo: string, verifiedAnnualDeductionsMinor: number, scheduledPaysInYear: number, socialSecurityEligible: boolean, value: string | null, openingThroughDate: string, openingTaxableMinor: number, openingIrregularMinor: number, openingWithheldMinor: number, priorIncomeComplete: boolean, evidenceRef: string, userId: string, now: number, now2: number) {
            return payrollStatutory(database).insertProfile({ id, companyId, engagementId, taxYear, effectiveFrom, effectiveTo, annualDeductionsMinor: verifiedAnnualDeductionsMinor, scheduledPaysInYear, socialSecurityEligible, exemptionEvidence: value, openingThroughDate, openingTaxableMinor, openingIrregularMinor, openingWithheldMinor, priorIncomeComplete, evidenceRef, userId, now, now2 });
        },
        profile(id: string, companyId: string) { return thaiPayrollProfile<Profile>(database, id, companyId).then(result => result.results[0] ?? null); },
        lockProfile(value: string) { return nativePpLock(PP_LOCK_ADVISORY, [value]); },
        guardProfileVersion(key: string, value: "profile", id: string, companyId: string, status: "draft" | "approved", version: number, userId: string) { return nativePpGuard(PP_GUARD_THAI_PROFILE_VERSION, key, value, [id, companyId, status, version, id, companyId, version, userId]); },
        guardNonOverlappingApproval(key: string, value: "overlap", engagement_id: string, companyId: string, tax_year: number, effective_to: string, effective_from: string, profileId: string) { return nativePpGuard(PP_GUARD_THAI_PROFILE_OVERLAP, key, value, [engagement_id, companyId, tax_year, effective_to, effective_from, profileId]); },
        decideProfile(status: "approved" | "superseded", status2: "approved" | "superseded", userId: string, now: number, id: string, companyId: string, version: number, prestateStatus: "draft" | "approved") { return payrollStatutory(database).decideProfile({ status, status2, userId, now, id, companyId, version, prestateStatus }); },
        ...payrollStatutoryDecisionEffects(()=>database),
        profiles(companyId: string, value: string | null, value2: string | null) { return thaiProfilesOptional(database, companyId, value, value2); },
        employees(companyId: string) { return thaiStatutoryEmployees(database, companyId); },
        employeeProfiles(company_id: string, engagementId: string, year: number, pay_date: string | undefined, pay_date2: string | undefined) { return thaiProfilesEffective<Profile>(database, company_id, engagementId, year, pay_date, pay_date2); },
        priorItems(company_id: string, engagementId: string, opening_through_date: string, pay_date: string | undefined, id: string, value: string) {
            return thaiPayrollPriorItems<PriorItem>(database, company_id, engagementId, opening_through_date, pay_date, id, value);
        },
        lockYtd(value: string) { return nativePpLock(PP_LOCK_ADVISORY, [value]); },
        guardEffectivePack(key: string, value: string, id: string, recordVersion: number, sourceDigest: string, rulesJson: string) { return nativePpGuard(PP_GUARD_THAI_PACK_EFFECTIVE, key, value, [id, recordVersion, sourceDigest, rulesJson]); },
        guardApprovedProfile(key: string, value: string, id: string, company_id: string, engagementId: string, version: number) { return nativePpGuard(PP_GUARD_THAI_PROFILE_APPROVED, key, value, [id, company_id, engagementId, version]); },
        guardRetainedYtdCount(key: string, value: string, company_id: string, engagementId: string, opening_through_date: string, value2: string, id: string, value3: string, length: number) { return nativePpGuard(PP_GUARD_THAI_RETAINED_YTD_COUNT, key, value, [company_id, engagementId, opening_through_date, value2, id, value3, length]); },
        guardRetainedYtdItem(key: string, value: string, id: string, run_id: string, run_version: number, input_digest: string, result_json: string) { return nativePpGuard(PP_GUARD_THAI_RETAINED_YTD_ITEM, key, value, [id, run_id, run_version, input_digest, result_json]); },
        run(runId: string) { return readStatutoryRun(database, runId); },
        items(runId: string) { return readStatutoryItems(database, runId); },
        retainedPack(country_pack_id: string) { return readRetainedPack(database, country_pack_id).then(asPackRow); } };
    return createPayrollStatutoryApplication({ repository, clock: { now: Date.now }, identifiers: { next: () => crypto.randomUUID() }, hash: sha256, authorize: requirePermission, prepare: async (holding) => { database = provided ?? (await holdingResources(holding)).write; }, commands: { replay: (...args) => replayCommand(database, ...args), commit: (...args) => nativePpLedgerCommit(database, ...args) } });
}
function sync<Result>(run: () => Result) { try {
    return run();
}
catch (error) {
    if (error instanceof BusinessRuleError)
        throw new ApiError(error.status, error.code, error.message);
    throw error;
} }
async function invoke<Result>(run: () => Promise<Result>) { try {
    return await run();
}
catch (error) {
    if (error instanceof BusinessRuleError)
        throw new ApiError(error.status, error.code, error.message);
    throw error;
} }
export async function recognizedThaiPack(rules: unknown, countryCode: string, version: string) { return invoke(() => application().recognizedThaiPack(rules, countryCode, version)); }
export async function thaiPackForRun(db: SqlDatabase, run: PayrollStatutoryRun) { return invoke(() => application(db).thaiPackForRun(run)); }
export async function createThaiPayrollProfile(actor: WorkContext, input: z.infer<typeof thaiPayrollProfileSchema>, key: string) { return withPayrollPurchasedCommand(actor, { key: key, operation: "people.thai-profile.create", purpose: "new-work" }, tx => invoke(() => application(tx).createThaiPayrollProfile(actor, input, key))); }
export async function decideThaiPayrollProfile(actor: WorkContext, id: string, input: z.infer<typeof thaiPayrollProfileDecisionSchema>, key: string) { return withPayrollPurchasedCommand(actor, { key: key, operation: `people.thai-profile.${input.action}`, purpose: "settle-existing" }, tx => invoke(() => application(tx).decideThaiPayrollProfile(actor, id, input, key))); }
export async function thaiPayrollConfiguration(actor: WorkContext, engagementId?: string) { return withPayrollPurchasedRead(actor, tx => invoke(() => application(tx).thaiPayrollConfiguration(actor, engagementId))); }
export async function thaiEvidenceForEmployee(db: SqlDatabase, run: PayrollStatutoryRun, engagementId: string) { return invoke(() => application(db).thaiEvidenceForEmployee(run, engagementId)); }
function applyThaiStatutory(calculated: Calculated, evidence: ThaiPayrollEvidence, run: PayrollStatutoryRun, overtimeMinor: number) { return sync(() => application().applyThaiStatutory(calculated, evidence, run, overtimeMinor)); }
export function thaiEvidenceGuards(db: SqlDatabase, key: string, evidence: ThaiPayrollEvidence, run: PayrollStatutoryRun, engagementId: string) { return sync(() => application(db).thaiEvidenceGuards(key, evidence, run, engagementId)); }
export async function assertStatutoryRunReady(db: SqlDatabase, runId: string) { return invoke(() => application(db).assertStatutoryRunReady(runId)); }
