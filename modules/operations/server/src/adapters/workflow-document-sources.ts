import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {Row} from '@erpx/workflow-server/public/flow-routing-contract';
import {
  nativeOperationsReadFirst,
  nativeOperationsReadAll,
} from './native-operations-read';

const kinds={
  staff_task:{row:'operations_rd_workflow_document_detail',page:'operations_rd_workflow_document_page'},
} as const;

export function workflowDocument(db:SqlDatabase,kind:'staff_task',companyId:string,id:string){return nativeOperationsReadFirst<Row>(kinds[kind].row,[companyId,id],db);}
export function workflowDocumentPage(db:SqlDatabase,kind:'staff_task',companyId:string,after:string){return nativeOperationsReadAll<Row>(kinds[kind].page,[companyId,after],db);}
