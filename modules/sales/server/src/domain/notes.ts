import type {Row} from '@erpx/commerce-server/public/commerce';
export type ContactNote={id:string;company_id:string;customer_id:string;order_id:string|null;channel:string;occurred_at:number;body:string;status:string;version:number;created_by:string;created_at:number;updated_at:number};
export type CustomerNotesView={customer:{id:string;name:string;code:string;version:number};order?:{id:string;party_id:string;party_name:string;number:string;version:number};notes:(ContactNote&{canChange:boolean})[];history:Row[];canCreate:boolean};
