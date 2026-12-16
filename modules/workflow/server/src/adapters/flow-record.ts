import type{SqlDatabase}from '@erpx/platform-runtime-server/public/runtime/types';
import type{FlowKind}from '@erpx/platform-shared-ui/lib/flow';
import{type Row}from '@erpx/workflow-server/domain/flow-routing';
import{createFlowRecordReader}from '@erpx/workflow-server/application/flow-routing';
import{workflowRecord}from '@erpx/workflow-server/adapters/document-sources';
import{policyRead}from '@erpx/identity-access-server/public/iam-read-snapshot';
import{BusinessRuleError}from '@erpx/platform-shared-server/index';
import{ApiError as NativeApiError}from '@erpx/platform-runtime-server/public/http';
function application(database:SqlDatabase){return{flowRecord:createFlowRecordReader({repository:{readFlowRecordRow:async(companyId,id,kind)=>{const row=await workflowRecord(database,kind,companyId,id);if(row&&kind==='order')return {...row,has_service_lines:await commerceFlowRouting(database).readServiceOrder(companyId,id)?1:0};return row;}},policyRead:(key,read)=>policyRead(database,key,read)})};}
import{createFlowRoutingSourceRepository as commerceFlowRouting}from '@erpx/commerce-server/public/workflow-flow-routing-facts';
async function invoke<Result>(run: () => Promise<Result>) { try {
    return await run();
}
catch (error) {
    if (error instanceof BusinessRuleError)
        throw new NativeApiError(error.status, error.code, error.message);
    throw error;
} }
export async function flowRecord(db: SqlDatabase, companyId: string, kind: FlowKind, id: string): Promise<Row> { return invoke(() => application(db).flowRecord(companyId, kind, id)); }
