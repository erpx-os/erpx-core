import {diagnosedHoldingBinding} from '@erpx/platform-runtime-server/public/identity-management-binding-facts';
import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { redirect } from 'next/navigation';
import { currentSession, requireWorkContext, requirePlatformContext, resolveWorkspaceScope } from '@erpx/identity-access-server/public/authorization';
import { holdingResources, runtimeEnv, type HoldingId } from '../../../../../platform/runtime/server/src/public/runtime';
import { createAccessDiagnosis } from '@erpx/identity-access-server/application/access-diagnosis';
import { executeNativeAll, executeNativeFirst } from '@erpx/platform-runtime-server/public/native-plan';
import {planIdentityControlRead} from './native-control-read-plan';
export const accessDiagnosis = createAccessDiagnosis({ session: currentSession, platform: requirePlatformContext, work: requireWorkContext, scope: resolveWorkspaceScope, now: Date.now, apiError: (error): error is ApiError => error instanceof ApiError, redirect,
    platformAssignments: async (userId) => { const env = await runtimeEnv(); const plan = await planIdentityControlRead('pc_diagnosis_platform_assignments', [userId]); return (await executeNativeAll<{
        role: string;
        valid_from: number;
        valid_until: number;
        revoked_at: number | null;
    }>(env.CONTROL_DB, plan)).results; },
    binding: async (slug) => { const env = await runtimeEnv(); return diagnosedHoldingBinding(env.CONTROL_DB, slug); },
    member: async (holdingId, userId) => { const { write } = await holdingResources(holdingId as HoldingId); const plan = await planIdentityControlRead('pc_diagnosis_member_probe', [userId]); return !!await executeNativeFirst(write, plan); },
    scopedNode: async (holdingId, kind, slug, branchSlug, userId) => {
        const { write } = await holdingResources(holdingId as HoldingId);
        type Node = {
            id: string;
            parent_id: string | null;
            company_id: string;
            status: string;
        };
        const plan = await planIdentityControlRead('pc_access_diagnosis_node', [kind, slug, branchSlug, branchSlug, userId]);
        return await executeNativeFirst<Node>(write, plan);
    },
    parent: async (holdingId, id, companyId) => { const { write } = await holdingResources(holdingId as HoldingId); const plan = await planIdentityControlRead('pc_access_diagnosis_parent', [id, companyId]); return executeNativeFirst<{
        id: string;
        parent_id: string | null;
        company_id: string;
        status: string;
    }>(write, plan); },
    assignments: async (scope, userId) => { const { write } = await holdingResources(scope.holdingId); type AssignmentRow = {
        role: string;
        company_id: string;
        branch_id: string | null;
        scope_kind: 'holding' | 'branch' | 'department';
        scope_node_id: string | null;
        valid_from: number;
        valid_until: number;
        revoked_at: number | null;
    }; const plan = await planIdentityControlRead('pc_diagnosis_assignments', [userId]); return (await executeNativeAll<AssignmentRow>(write, plan)).results; }
});
