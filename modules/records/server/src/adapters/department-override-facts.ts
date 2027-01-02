import "server-only";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import type {RecordScope} from '@erpx/operations-server/public/staff-policy';
import type {RequestKind} from '@erpx/people-payroll-ui/lib/employee-services';
type EmployeeRequest = RecordScope & {
    engagement_id?: string | null;
    id: string;
    kind: RequestKind;
    category: string;
    title: string;
    description: string;
    location: string;
    impact: string;
    needed_date: string | null;
    items_json: string;
    currency: string;
    requester_user_id: string;
    created_by: string;
    parent_request_id: string | null;
    state: string;
    team_id: string | null;
    assignee_user_id: string | null;
    routing_json: string;
    approval_json: string;
    blocked_reason: string | null;
    resolution: string;
    purchase_order_id: string | null;
    handover_json: string;
    version: number;
    evidence_version: number;
    created_at: number;
    updated_at: number;
};
import {nativeDepartmentOverridePendingRequests, type NativePendingActor} from './native-department-override-read/client';
export type {NativePendingActor};
/** The owner executes the pending department-override statement on its Holding
 *  pool and returns typed rows. No TypeScript SQL or fallback remains for this
 *  family; the `db` argument stays for the out-of-owner callers. */
export async function departmentOverridePendingRequests(db: SqlDatabase, companyId: string, actor: NativePendingActor): Promise<EmployeeRequest[]> {
  return nativeDepartmentOverridePendingRequests(companyId, actor);
}
