import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {Row} from '@erpx/workflow-server/public/flow-routing-contract';
import {
  nativeInventoryReadFirst,
  nativeInventoryReadAll,
} from './native-inventory-read';

const kinds={
  stock_count:{row:'inventory_rd_workflow_document_stock_count',page:'inventory_rd_workflow_document_page_stock_count'},
  transfer:{row:'inventory_rd_workflow_document_transfer',page:'inventory_rd_workflow_document_page_transfer'},
} as const;

export function workflowDocument(db:SqlDatabase,kind:'stock_count' | 'transfer',companyId:string,id:string){return nativeInventoryReadFirst<Row>(kinds[kind].row,[companyId,id],db);}
export function workflowDocumentPage(db:SqlDatabase,kind:'stock_count' | 'transfer',companyId:string,after:string){return nativeInventoryReadAll<Row>(kinds[kind].page,[companyId,after],db);}
