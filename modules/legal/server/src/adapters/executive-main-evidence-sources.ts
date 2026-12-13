import {legalMetricReadScope} from "@erpx/legal-server/adapters/metric-purchases";
import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import { visibility as legalVisibility } from "@erpx/legal-server/public/legal/access";
import { LegalEvidenceRow, LegalHoldEvidenceRow } from '@erpx/platform-runtime-server/public/executive/evidence-contract';
import { hasPermission } from "@erpx/platform-contracts/permissions";
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import { engineeringVerificationPredicate, engineeringVerificationContext } from "@erpx/platform-administration-server/public/engineering-verification";
import { nativeLegalReadAll, nativeLegalReadFirst } from './native-legal-read';
/** Native-owned evidence projections shared by the search and point reads.
 * Frozen shapes dispatch to the native Legal read contract. Native-only:
 * every unmatched shape fails closed; no TS SQL remains. */
const SEARCH_KINDS = {
    obligation: {
        n: {
            open: { plain: 'legal_rd_evidence_obligation_search_n_open', q: 'legal_rd_evidence_obligation_search_n_open_q', c: 'legal_rd_evidence_obligation_search_n_open_c', qc: 'legal_rd_evidence_obligation_search_n_open_qc' },
            enf: { plain: 'legal_rd_evidence_obligation_search_n_enf', q: 'legal_rd_evidence_obligation_search_n_enf_q', c: 'legal_rd_evidence_obligation_search_n_enf_c', qc: 'legal_rd_evidence_obligation_search_n_enf_qc' },
            mgr: { plain: 'legal_rd_evidence_obligation_search_n_mgr', q: 'legal_rd_evidence_obligation_search_n_mgr_q', c: 'legal_rd_evidence_obligation_search_n_mgr_c', qc: 'legal_rd_evidence_obligation_search_n_mgr_qc' },
            enfProd: { plain: 'legal_rd_evidence_obligation_search_n_enf_prod', q: 'legal_rd_evidence_obligation_search_n_enf_prod_q', c: 'legal_rd_evidence_obligation_search_n_enf_prod_c', qc: 'legal_rd_evidence_obligation_search_n_enf_prod_qc' },
            mgrProd: { plain: 'legal_rd_evidence_obligation_search_n_mgr_prod', q: 'legal_rd_evidence_obligation_search_n_mgr_prod_q', c: 'legal_rd_evidence_obligation_search_n_mgr_prod_c', qc: 'legal_rd_evidence_obligation_search_n_mgr_prod_qc' },
            eng: { plain: 'legal_rd_evidence_obligation_search_n_eng', q: 'legal_rd_evidence_obligation_search_n_eng_q', c: 'legal_rd_evidence_obligation_search_n_eng_c', qc: 'legal_rd_evidence_obligation_search_n_eng_qc' },
        },
        r: {
            open: { plain: 'legal_rd_evidence_obligation_search_r_open', q: 'legal_rd_evidence_obligation_search_r_open_q', c: 'legal_rd_evidence_obligation_search_r_open_c', qc: 'legal_rd_evidence_obligation_search_r_open_qc' },
            enf: { plain: 'legal_rd_evidence_obligation_search_r_enf', q: 'legal_rd_evidence_obligation_search_r_enf_q', c: 'legal_rd_evidence_obligation_search_r_enf_c', qc: 'legal_rd_evidence_obligation_search_r_enf_qc' },
            mgr: { plain: 'legal_rd_evidence_obligation_search_r_mgr', q: 'legal_rd_evidence_obligation_search_r_mgr_q', c: 'legal_rd_evidence_obligation_search_r_mgr_c', qc: 'legal_rd_evidence_obligation_search_r_mgr_qc' },
            enfProd: { plain: 'legal_rd_evidence_obligation_search_r_enf_prod', q: 'legal_rd_evidence_obligation_search_r_enf_prod_q', c: 'legal_rd_evidence_obligation_search_r_enf_prod_c', qc: 'legal_rd_evidence_obligation_search_r_enf_prod_qc' },
            mgrProd: { plain: 'legal_rd_evidence_obligation_search_r_mgr_prod', q: 'legal_rd_evidence_obligation_search_r_mgr_prod_q', c: 'legal_rd_evidence_obligation_search_r_mgr_prod_c', qc: 'legal_rd_evidence_obligation_search_r_mgr_prod_qc' },
            eng: { plain: 'legal_rd_evidence_obligation_search_r_eng', q: 'legal_rd_evidence_obligation_search_r_eng_q', c: 'legal_rd_evidence_obligation_search_r_eng_c', qc: 'legal_rd_evidence_obligation_search_r_eng_qc' },
        },
    },
    hold: {
        n: {
            open: { plain: 'legal_rd_evidence_hold_search_n_open', q: 'legal_rd_evidence_hold_search_n_open_q', c: 'legal_rd_evidence_hold_search_n_open_c', qc: 'legal_rd_evidence_hold_search_n_open_qc' },
            enf: { plain: 'legal_rd_evidence_hold_search_n_enf', q: 'legal_rd_evidence_hold_search_n_enf_q', c: 'legal_rd_evidence_hold_search_n_enf_c', qc: 'legal_rd_evidence_hold_search_n_enf_qc' },
            mgr: { plain: 'legal_rd_evidence_hold_search_n_mgr', q: 'legal_rd_evidence_hold_search_n_mgr_q', c: 'legal_rd_evidence_hold_search_n_mgr_c', qc: 'legal_rd_evidence_hold_search_n_mgr_qc' },
            enfProd: { plain: 'legal_rd_evidence_hold_search_n_enf_prod', q: 'legal_rd_evidence_hold_search_n_enf_prod_q', c: 'legal_rd_evidence_hold_search_n_enf_prod_c', qc: 'legal_rd_evidence_hold_search_n_enf_prod_qc' },
            mgrProd: { plain: 'legal_rd_evidence_hold_search_n_mgr_prod', q: 'legal_rd_evidence_hold_search_n_mgr_prod_q', c: 'legal_rd_evidence_hold_search_n_mgr_prod_c', qc: 'legal_rd_evidence_hold_search_n_mgr_prod_qc' },
            eng: { plain: 'legal_rd_evidence_hold_search_n_eng', q: 'legal_rd_evidence_hold_search_n_eng_q', c: 'legal_rd_evidence_hold_search_n_eng_c', qc: 'legal_rd_evidence_hold_search_n_eng_qc' },
        },
        r: {
            open: { plain: 'legal_rd_evidence_hold_search_r_open', q: 'legal_rd_evidence_hold_search_r_open_q', c: 'legal_rd_evidence_hold_search_r_open_c', qc: 'legal_rd_evidence_hold_search_r_open_qc' },
            enf: { plain: 'legal_rd_evidence_hold_search_r_enf', q: 'legal_rd_evidence_hold_search_r_enf_q', c: 'legal_rd_evidence_hold_search_r_enf_c', qc: 'legal_rd_evidence_hold_search_r_enf_qc' },
            mgr: { plain: 'legal_rd_evidence_hold_search_r_mgr', q: 'legal_rd_evidence_hold_search_r_mgr_q', c: 'legal_rd_evidence_hold_search_r_mgr_c', qc: 'legal_rd_evidence_hold_search_r_mgr_qc' },
            enfProd: { plain: 'legal_rd_evidence_hold_search_r_enf_prod', q: 'legal_rd_evidence_hold_search_r_enf_prod_q', c: 'legal_rd_evidence_hold_search_r_enf_prod_c', qc: 'legal_rd_evidence_hold_search_r_enf_prod_qc' },
            mgrProd: { plain: 'legal_rd_evidence_hold_search_r_mgr_prod', q: 'legal_rd_evidence_hold_search_r_mgr_prod_q', c: 'legal_rd_evidence_hold_search_r_mgr_prod_c', qc: 'legal_rd_evidence_hold_search_r_mgr_prod_qc' },
            eng: { plain: 'legal_rd_evidence_hold_search_r_eng', q: 'legal_rd_evidence_hold_search_r_eng_q', c: 'legal_rd_evidence_hold_search_r_eng_c', qc: 'legal_rd_evidence_hold_search_r_eng_qc' },
        },
    },
} as const;
const POINT_KINDS = {
    obligation: {
        n: { open: 'legal_rd_evidence_obligation_point_n_open', enf: 'legal_rd_evidence_obligation_point_n_enf', mgr: 'legal_rd_evidence_obligation_point_n_mgr', enfProd: 'legal_rd_evidence_obligation_point_n_enf_prod', mgrProd: 'legal_rd_evidence_obligation_point_n_mgr_prod', eng: 'legal_rd_evidence_obligation_point_n_eng' },
        r: { open: 'legal_rd_evidence_obligation_point_r_open', enf: 'legal_rd_evidence_obligation_point_r_enf', mgr: 'legal_rd_evidence_obligation_point_r_mgr', enfProd: 'legal_rd_evidence_obligation_point_r_enf_prod', mgrProd: 'legal_rd_evidence_obligation_point_r_mgr_prod', eng: 'legal_rd_evidence_obligation_point_r_eng' },
    },
    hold: {
        n: { open: 'legal_rd_evidence_hold_point_n_open', enf: 'legal_rd_evidence_hold_point_n_enf', mgr: 'legal_rd_evidence_hold_point_n_mgr', enfProd: 'legal_rd_evidence_hold_point_n_enf_prod', mgrProd: 'legal_rd_evidence_hold_point_n_mgr_prod', eng: 'legal_rd_evidence_hold_point_n_eng' },
        r: { open: 'legal_rd_evidence_hold_point_r_open', enf: 'legal_rd_evidence_hold_point_r_enf', mgr: 'legal_rd_evidence_hold_point_r_mgr', enfProd: 'legal_rd_evidence_hold_point_r_enf_prod', mgrProd: 'legal_rd_evidence_hold_point_r_mgr_prod', eng: 'legal_rd_evidence_hold_point_r_eng' },
    },
} as const;
// Exact gated dispatch (Legal precedent: kinds freeze the non-production
// scheduled render). Native-only: every unmatched shape fails closed.
function evidencePurchaseMode(actor: WorkContext, purchase: { where: string }) {
    if (purchase.where === 'TRUE') return 'open';
    if (scheduledFeaturePredicate('i.company_id', 'legal') !== 'TRUE') return null;
    const manager = !actor.branchId && !actor.departmentId && hasPermission(actor, 'legal.manage');
    if (manager && purchase.where.endsWith("OR i.kind IN ('rule','template'))")) return 'mgr';
    if (!manager && purchase.where.endsWith('AND TRUE')) return 'enf';
    return null;
}
// Production FALSE-segment gate, mirroring integrationsKind exactly.
function evidenceProdMode(actor: WorkContext, purchase: { where: string }) {
    if (process.env.NODE_ENV !== 'production' || engineeringVerificationPredicate('engineering_subject.company_id') !== 'FALSE') return null;
    const scheduled = scheduledFeaturePredicate('i.company_id', 'legal');
    if (!scheduled.startsWith('EXISTS(') || !scheduled.includes("FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal'")) return null;
    const manager = !actor.branchId && !actor.departmentId && hasPermission(actor, 'legal.manage');
    if (manager && purchase.where.endsWith(`(${scheduled} OR i.kind IN ('rule','template'))`)) return 'mgrProd';
    if (!manager && purchase.where.endsWith(`AND ${scheduled}`)) return 'enfProd';
    return null;
}
// Engineering-context gate, mirroring integrations eng dispatch exactly.
function evidenceEngMode(actor: WorkContext, purchase: { where: string }) {
    const engContext = engineeringVerificationContext();
    if (!engContext) return null;
    const scheduled = scheduledFeaturePredicate('i.company_id', 'legal');
    if (!scheduled.includes('engineering_verification_contexts')) return null;
    const manager = !actor.branchId && !actor.departmentId && hasPermission(actor, 'legal.manage');
    if (manager && purchase.where.endsWith(`(${scheduled} OR i.kind IN ('rule','template'))`)) return { dim: 'mgr' as const, scheduled };
    if (!manager && purchase.where.endsWith(`AND ${scheduled}`)) return { dim: 'enf' as const, scheduled };
    return null;
}
export function executiveMainEvidenceSources(db: SqlDatabase) {
    return { async factsSearchLegalEvidence(actor: WorkContext, isObligation: boolean, cursor: {
            id: string;
        } | null, input: {
            filters: {
                from: string;
                to: string;
                currency: string;
            };
            query: string;
            limit: number;
            metric: "active-legal-obligations" | "active-legal-holds";
            cursor?: string | undefined;
        }): Promise<{
            rows: LegalEvidenceRow[] | LegalHoldEvidenceRow[];
        }> {
            const visibility = legalVisibility(actor),purchase=await legalMetricReadScope(db,actor,isObligation?"active-legal-obligations":"active-legal-holds");
            const values: unknown[] = [...visibility.values];
            if (input.query) values.push(input.query);
            if (cursor) values.push(cursor.id);
            const mode = evidencePurchaseMode(actor, purchase);
            const prodMode = mode ? null : evidenceProdMode(actor, purchase);
            const eng = mode || prodMode ? null : evidenceEngMode(actor, purchase);
            const kind = mode ? SEARCH_KINDS[isObligation ? 'obligation' : 'hold'][actor.role === 'legal_requester' ? 'r' : 'n'][mode][input.query ? (cursor ? 'qc' : 'q') : (cursor ? 'c' : 'plain')] : prodMode && isObligation ? SEARCH_KINDS.obligation[actor.role === 'legal_requester' ? 'r' : 'n'][prodMode][input.query ? (cursor ? 'qc' : 'q') : (cursor ? 'c' : 'plain')] : prodMode && !isObligation ? SEARCH_KINDS.hold[actor.role === 'legal_requester' ? 'r' : 'n'][prodMode][input.query ? (cursor ? 'qc' : 'q') : (cursor ? 'c' : 'plain')] : eng ? SEARCH_KINDS[isObligation ? 'obligation' : 'hold'][actor.role === 'legal_requester' ? 'r' : 'n'].eng[input.query ? (cursor ? 'qc' : 'q') : (cursor ? 'c' : 'plain')] : null;
            const nativeValues = [...values, input.limit + 1, ...(eng ? [eng.dim, eng.scheduled] : [])] as (string | number | null)[];
            if (kind && isObligation) return { rows: (await nativeLegalReadAll<LegalEvidenceRow>(kind, nativeValues, db)).results };
            if (kind) return { rows: (await nativeLegalReadAll<LegalHoldEvidenceRow>(kind, nativeValues, db)).results };
            throw new ApiError(500,'NATIVE_LEGAL_READ_PLAN_INVALID','The native Legal read plan was invalid.');
        }, async factsReadLegalEvidence(actor: WorkContext, isObligation: boolean, recordId: string): Promise<{
            row: LegalEvidenceRow | LegalHoldEvidenceRow | null;
        }> {
            const visibility = legalVisibility(actor),purchase=await legalMetricReadScope(db,actor,isObligation?"active-legal-obligations":"active-legal-holds");
            const mode = evidencePurchaseMode(actor, purchase) ?? evidenceProdMode(actor, purchase);
            const eng = mode ? null : evidenceEngMode(actor, purchase);
            const kind = mode ? POINT_KINDS[isObligation ? 'obligation' : 'hold'][actor.role === 'legal_requester' ? 'r' : 'n'][mode] : eng ? POINT_KINDS[isObligation ? 'obligation' : 'hold'][actor.role === 'legal_requester' ? 'r' : 'n'].eng : null;
            const nativeValues = [recordId, ...visibility.values, ...(eng ? [eng.dim, eng.scheduled] : [])] as (string | number | null)[];
            if (kind && isObligation) return { row: await nativeLegalReadFirst<LegalEvidenceRow>(kind, nativeValues, db) };
            if (kind) return { row: await nativeLegalReadFirst<LegalHoldEvidenceRow>(kind, nativeValues, db) };
            throw new ApiError(500,'NATIVE_LEGAL_READ_PLAN_INVALID','The native Legal read plan was invalid.');
        } };
}
