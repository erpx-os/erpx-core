import { nativeOrgAll } from './native-organization-owner-write';
import { transactionDatabase } from '@erpx/platform-runtime-server/public/runtime/postgres';
import type { PoolClient } from 'pg';
import type { LifecyclePositionFacts } from '@erpx/people-payroll-server/public/lifecycle-worker-contract';
export function lifecycleOrganizationFacts(client: PoolClient) {
    const database = transactionDatabase(client);
    return { readPosition(company_id: string, positionId: string | null) { return nativeOrgAll<LifecyclePositionFacts>(database, company_id, 'lifecycle_read_rehire_position', [company_id, positionId]).then(rows => ({ rows, rowCount: rows.length })); },
        applyEffect6(manager: string, company_id: string, level_id: unknown) { return nativeOrgAll<Record<string, unknown>>(database, company_id, 'lifecycle_read_rehire_engagement', [level_id, manager, company_id]).then(rows => ({ rows, rowCount: rows.length })); },
        readPay(company_id: string, id: unknown) { return nativeOrgAll<{
            pay_group_id: string;
            currency: string;
            monthly_amount_minor: number;
        }>(database, company_id, 'lifecycle_read_position_pay', [company_id, id]).then(rows=>({rows,rowCount:rows.length})); },
        readPolicy(company_id: string, level_id: unknown) { return nativeOrgAll<{
            policy_version_id: string;
            effective_from: string;
        }>(database, company_id, 'lifecycle_read_leave_default', [company_id, level_id]).then(rows=>({rows,rowCount:rows.length})); } };
}
