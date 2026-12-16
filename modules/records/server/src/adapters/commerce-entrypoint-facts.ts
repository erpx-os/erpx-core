import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeRecordsReadFirst } from './native-records-read';
export function commerceEntrypointRecordFacts(db:SqlDatabase){return {
 linkedRequest:(companyId:string,orderId:string)=>nativeRecordsReadFirst<{id:string;title:string}>('records_rd_commerce_entrypoint_linked_request',[companyId,orderId],companyId,db)
 };}
