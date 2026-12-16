import { nativeCommerceReadAll, nativeCommerceReadFirst } from './native-commerce-read';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
export function createFlowRoutingSourceRepository(database:SqlDatabase){return {readServiceOrder(companyId:string,id:string){return nativeCommerceReadFirst('commerce_rd_flow_service_order',[id,companyId],database);},readWorkFulfillmentsRows(companyId:string){return nativeCommerceReadAll<{id:string;order_id:string;invoice_id:string|null;journal_status:string|null;ready:boolean}>('commerce_rd_work_fulfillments_rows',[companyId],database).then(results=>({results}));},
readDefinitionsPending(id:string | number | null){return nativeCommerceReadFirst<Record<string, unknown>>('commerce_rd_flow_fulfillment_pending',[id],database);},
readDefinitionsReady(id:string | number | null){return nativeCommerceReadFirst('commerce_rd_flow_definitions_ready',[id],database);},
readDefinitionsStockGl(id:string | number | null){return nativeCommerceReadFirst('commerce_rd_flow_definitions_stock_gl',[id],database);},
readDefinitionsDelivery(source_id:string | number | null){return nativeCommerceReadFirst<{order_id:string}>('commerce_rd_fulfillment_order_id',[source_id],database);},
readPrepareFlowCommandParent(id:string,companyId:string){return nativeCommerceReadFirst<{order_id:string}>('commerce_rd_flow_parent',[id,companyId],database);},
readAssignFlowPrimaryParent(id:string,companyId:string){return nativeCommerceReadFirst<{order_id:string}>('commerce_rd_flow_parent',[id,companyId],database);}};}
