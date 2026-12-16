import {workflowReferenceRows} from "@erpx/finance-server/adapters/workflow-document-sources";
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFinanceReadFirst} from './native-finance-read';
export function createFlowRoutingSourceRepository(database:SqlDatabase){return {async readWorkflowJournals(companyId:string){return {results:(await workflowReferenceRows(database,"journal",companyId)).results.map(row=>({id:String(row.id),posted_by:row.posted_by as string}))};},
readDefinitionsJournal(journal_id:string | number,company_id:string){return nativeFinanceReadFirst<{posted_by: string}>('finance_rd_workflow_journal_posted_by',[journal_id,company_id],database);},
readDefinitionsJournal2(journal_id:string | number,company_id:string){return nativeFinanceReadFirst<{posted_by:string}>('finance_rd_workflow_journal_posted_by',[journal_id,company_id],database);}};}
