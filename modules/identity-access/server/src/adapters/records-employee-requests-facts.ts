import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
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
import { planIdentityStatement } from './native-control-read-plan';
export function EmployeeRequestsIdentityAccessFacts(database: SqlDatabase) {
    return { readActOnEmployeeRequestEffect(company_id: string) {
            return planIdentityStatement(database, 'pc_employee_request_act_on', [company_id])
                .all<{
                user_id: string;
            }>();
        },
        readListEmployeeRequestsRows(companyId: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null, value: 0 | 1, userId: string, userId2: string, userId3: string, userId4: string, userId5: string, userId6: string) {
            return planIdentityStatement(database, 'pc_employee_request_list', [companyId, branchId, branchId2, departmentId, departmentId2, value, userId, userId2, userId3, userId4, userId5, userId6])
                .all<EmployeeRequest>();
        } };
}
