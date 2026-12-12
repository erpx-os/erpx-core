import { nativeIdentityWrite } from '@erpx/identity-access-server/public/native-identity-write';
import { stageLifecycleAppliedPackage } from "@erpx/people-payroll-server/public/identity-applied-package-effects";
import { executeNativeQuery } from '@erpx/platform-runtime-server/public/native-plan';
import { planIdentityControlRead } from './native-control-read-plan';
import type { PoolClient, QueryResult } from 'pg';
export function lifecycleIdentityEffects(client: PoolClient) {
    return { async applyEffect(company_id: string, person_id: string, effective_at: number) { return executeNativeQuery(client, await planIdentityControlRead('pc_lifecycle_worker_revoke_assignments', [company_id, person_id, effective_at])); },
        async applyEffect2(company_id: string, person_id: string) { return executeNativeQuery(client, await planIdentityControlRead('pc_lifecycle_worker_clear_active_contexts', [company_id, person_id])); },
        async readValid(authorizing_assignment_id: string, now: number) { const plan = await planIdentityControlRead('pc_lifecycle_worker_authority', [authorizing_assignment_id, now]); return executeNativeQuery<QueryResult<Record<string, unknown>>>(client, plan); },
        async applyEffect7(company_id: string, person_id: string, effective_at: number, id: string) { return executeNativeQuery(client, await planIdentityControlRead('pc_lifecycle_worker_revoke_case_assignments', [company_id, person_id, effective_at, id])); },
        async applyEffect8(company_id: string, person_id: string, effective_at: number, id: string) { return executeNativeQuery(client, await planIdentityControlRead('pc_lifecycle_worker_revoke_cutoff', [company_id, person_id, effective_at, id])); },
        applyEffect11(id: string, now: number) { return stageLifecycleAppliedPackage(client,id,now); },
        async applyEffect22(value: string, company_id: string, id: string, value2: string, now: number) { return executeNativeQuery(client, await planIdentityControlRead('pc_lifecycle_applied_audit_insert', [value, company_id, id, value2, now])); } };
}
