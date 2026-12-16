import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {Row} from '@erpx/workflow-server/public/flow-routing-contract';
import {
  nativeRecordsReadAll,
  nativeRecordsReadFirst,
} from './native-records-read';
const kinds={
  request:{row:'records_rd_workflow_document_request',page:'records_rd_workflow_document_page_request'},
  record:{row:'records_rd_workflow_document_record',page:'records_rd_workflow_document_page_record'},
} as const;
/** Native owner plans for the Records workflow-document reads. The kind selects
 * the exact fixed statement; the caller's unit and `[company_id,id]` bind are
 * unchanged, so the read observes the same snapshot. */
export function workflowDocument(db:SqlDatabase,kind:'request' | 'record',companyId:string,id:string){return nativeRecordsReadFirst<Row>(kinds[kind].row,[companyId,id],companyId,db);}
export function workflowDocumentPage(db:SqlDatabase,kind:'request' | 'record',companyId:string,after:string){return nativeRecordsReadAll<Row>(kinds[kind].page,[companyId,after],companyId,db);}
