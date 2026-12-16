import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeCommerceReadFirst} from './native-commerce-read';
const ownerKinds:Record<string,string>={"commerce_order_delivery":'commerce_rd_legacy_attachment_scope'};
export function legacyAttachmentScopecommerce(db:SqlDatabase,kind:string,id:string){const ownerKind=ownerKinds[kind];if(!ownerKind)return Promise.resolve(null);return nativeCommerceReadFirst<{company_id:string;branch_id:string|null;department_id:string|null;version:number}>(ownerKind,[id],db);}
