import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { nativeLane24BranchOptions } from './native-lane-24/client';
import { nativeOrgLock } from './native-organization-owner-write';

/**
 * PMS branch option facts. The axum lane-24 owner owns the SQL, the Company
 * bind, the projection and the response shape; the caller WorkContext selects
 * the registered Holding. No local SQL and no fallback remain here.
 */
export function pmsOrganizationFacts(_db: SqlDatabase) {
    return {
        readOrganizationNodes: (facts: {
            companyId: string;
            fact1: readonly string[];
            actor: WorkContext;
        }) => nativeLane24BranchOptions(facts.actor, facts.companyId, facts.actor.branchId),
        // Fixed branch lock planned by the native owner; the caller unit keeps
        // the statement inside its existing transaction and batch order.
        readOrganizationNodes2: (facts: {
            branchId: string;
            companyId: string;
        }) => nativeOrgLock(_db, facts.companyId, 'org_lock_pms_branch_active', [facts.branchId, facts.companyId]).then(statement => statement.first())
    };
}
