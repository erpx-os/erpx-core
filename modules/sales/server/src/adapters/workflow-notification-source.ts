import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeSalesReadRows} from './native-sales-read';
export async function workflowCustomerNotificationId(_database:SqlDatabase,fulfillmentId:string){return (await nativeSalesReadRows<{id:string}>('sales_rd_notification_by_fulfillment',[fulfillmentId]))[0]?.id??null;}
