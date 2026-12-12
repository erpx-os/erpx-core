import { platformOwnerProjectionSources as people_payrollPlatformSources } from "@erpx/people-payroll-server/public/platform-owner-projection-sources";
import "server-only";
import type { PoolClient } from "pg";
import { type PeopleLifecycleData } from "@erpx/people-payroll-ui/lib/people-lifecycle";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { type LifecyclePositionFact } from '@erpx/people-payroll-server/public/people-lifecycle-contract';
import { transactionDatabase } from '@erpx/platform-runtime-server/public/runtime/postgres';
import { nativeOrgAll, nativeOrgLock, nativeOrgOne, nativeOrgStatement } from './native-organization-owner-write';
import { organizationLevelPolicy, organizationPositionPackageByPosition, organizationPositionPackagesByPackage, organizationPositionPackagesByPosition } from '@erpx/people-payroll-server/public/organization-authority-people';
export function peopleLifecycleOrganizationFacts(database: SqlDatabase, client?: PoolClient) {
    return { readPeopleLifecycleDataPositions(companyId: string) {
            return organizationPositionPackagesByPosition(database, companyId) as unknown as Promise<{ results: PeopleLifecycleData["positions"][number][] }>;
        },
        readPeopleLifecycleDataNodes(companyId: string) {
            return nativeOrgAll<{
                id: string;
                name: string;
                kind: string;
            }>(database, companyId, 'people_lifecycle_data_nodes', [companyId]).then(results => ({ results }));
        },
        readPackageImpactPositions(companyId: string, id: string) {
            return organizationPositionPackagesByPackage(database, companyId, id) as unknown as Promise<{
                results: {
                id: string;
                title: string;
                version: number;
            }[]}>;
        },
        readPreviewLifecyclePosition(companyId: string, positionId: string) {
            return organizationPositionPackageByPosition<{
                id: string;
                branch_id: string | null;
                department_id: string | null;
                level_id: string;
                package_id: string | null;
                revision: number | null;
            }>(database, companyId, positionId);
        },
        readPreviewLifecycleRecommendedPay(companyId: string, id: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null) { return nativeOrgOne<{
            currency: string;
            monthly_amount_minor: number;
        }>(database, companyId, 'lifecycle_read_recommended_pay', [companyId, id, branchId, branchId2, departmentId, departmentId2]); },
        readPreviewLifecycleRecommendedLeave(companyId: string, level_id: string) {
            return organizationLevelPolicy(database, companyId, level_id);
        },
        readSaveLifecyclePosition(companyId: string, positionId: string) {
            return nativeOrgOne<{
                level_id: string;
                branch_id: string | null;
                department_id: string | null;
            }>(database, companyId, 'lifecycle_read_save_position', [companyId, positionId]);
        },
        readCreateRehireEngagementPosition(companyId: string, positionId: string) {
            return nativeOrgOne<{
                branch_id: string | null;
                department_id: string | null;
                level_id: string;
                title: string;
            }>(database, companyId, 'lifecycle_read_rehire_position', [companyId, positionId]);
        },
        applyValidatePackageEffect2(companyId: unknown, scopeNodeId: unknown, scopeKind: unknown) { return nativeOrgAll<Record<string,unknown>>(transactionDatabase(client!), String(companyId), 'lifecycle_guard_node_active', [companyId, scopeNodeId, scopeKind]).then(rows=>({rows,rowCount:rows.length})); },
        readBindPositionPackageposition(companyId: unknown, positionId: unknown) { return nativeOrgLock(transactionDatabase(client!), String(companyId), 'org_lock_lifecycle_position_row', [companyId, positionId]).then(statement=>statement.all<LifecyclePositionFact>()).then(result=>({rows:result.results,rowCount:result.results.length})); },
        async applyBindPositionPackageEffect2(companyId: unknown, id: unknown) { const key=`lifecycle-position-version:${String(companyId)}:${String(id)}`;const statement=await nativeOrgStatement(transactionDatabase(client!), String(companyId), 'lifecycle_position_version_step', [companyId, id], key);const result=await statement.run();return { results: [], success: true, meta: { changes: result.meta.changes, duration: 0 } }; } };
}
