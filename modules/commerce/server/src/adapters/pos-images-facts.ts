import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeCommerceReadFirst} from './native-commerce-read';
import {COMMERCE_LOCK_PRODUCT_WRITER,nativeCommerceLock} from './native-commerce-lock';
export function posImagesCommerceFacts(db: SqlDatabase) {
    return {
        readCommerceProducts1: (facts: {
            productId: string;
            companyId: string;
        }) => nativeCommerceReadFirst<{version:number}>('commerce_rd_pos_product_version',[facts.productId,facts.companyId],db)
    };
}
/** Establish the native product source before the POS private-read snapshot. */
export function posImageProductSourceLocks(db:SqlDatabase){return nativeCommerceLock(COMMERCE_LOCK_PRODUCT_WRITER,db);}
export function posImageProductSourceImage(db:SqlDatabase,companyId:string,productId:string){
    return nativeCommerceReadFirst<string>('commerce_rd_pos_product_image',[productId,companyId],db);
}
