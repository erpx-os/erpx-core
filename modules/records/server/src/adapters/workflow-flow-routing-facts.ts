import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {
  nativeRecordsReadAll,
  nativeRecordsReadFirst,
} from './native-records-read';
/** Native owner plans for the Records workflow flow-routing source reads. The
 * fixed join and both predicates are selected by kind; only the caller's
 * `[company_id]` / `[source_id, company_id]` binds cross the wire. */
export function createFlowRoutingSourceRepository(database:SqlDatabase){return {readWorkflowRequests(companyId:string){return nativeRecordsReadAll<{source_id:string;requester_user_id:string;created_by:string;approval_json:string}>('records_rd_flow_routing_workflow_requests',[companyId],companyId,database);},
readDefinitionsRequest(source_id:string | number | null,company_id:string){return nativeRecordsReadFirst<{requester_user_id:string;created_by:string;approval_json:string}>('records_rd_flow_routing_definitions_request',[source_id,company_id],company_id,database);}};}
