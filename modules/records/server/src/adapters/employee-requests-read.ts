import { EmployeeRequestsSupportOwnedFacts } from '@erpx/support-server/public/records-employee-requests-owned-facts';
import { EmployeeRequestsFilesOwnedFacts } from '@erpx/files-server/public/records-employee-requests-owned-facts';
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { type EmployeeRequest } from '@erpx/records-server/domain/employee-requests';
import{createEmployeeRequestRead}from '@erpx/records-server/application/employee-requests';
import { nativeRecordsReadAll, nativeRecordsReadFirst } from './native-records-read';

/** Records-owned canonical native employee-request read. Every fixed SELECT
 * is planned by the owner registry and executed on the caller's already-open
 * unit; no duplicate TypeScript SQL is retained. */
export function nativeEmployeeRequestReadRepository(database:SqlDatabase):Parameters<typeof createEmployeeRequestRead<SqlStatement>>[0]['repository']{
    const readRow = (id: string, companyId: string) => nativeRecordsReadFirst<EmployeeRequest>('records_rd_employee_request_row', [id, companyId], companyId, database);
    return{readReadRequestForOverrideRow: readRow,readReadEmployeeRequestRow: readRow,readRequestAttachmentsEffect(...args) { return EmployeeRequestsFilesOwnedFacts(database).readRequestAttachmentsEffect(...args); },readEmployeeRequestDetailEvents(id: string, companyId: string) {
            return nativeRecordsReadAll<{
                id: string;
                action: string;
                actor_id: string;
                actor_name: string;
                note: string;
                evidence_json: string;
                request_version: number;
                created_at: number;
            }>('records_rd_employee_request_events', [id, companyId], companyId, database);
        },readEmployeeRequestDetailTeam(...args) { return EmployeeRequestsSupportOwnedFacts(database).readEmployeeRequestDetailTeam(...args); },readEmployeeRequestDetailChildren(id: string, companyId: string) {
            return nativeRecordsReadAll<{
                id: string;
                title: string;
                kind: string;
                state: string;
            }>('records_rd_employee_request_children', [id, companyId], companyId, database);
        }};}
