import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {COMMERCE_LOCK_WAREHOUSE_PRODUCT_SHARE,nativeCommerceLockContract} from "./native-commerce-lock";
export function manufacturingCommerceSourceReadLocks(database:SqlDatabase){return nativeCommerceLockContract(COMMERCE_LOCK_WAREHOUSE_PRODUCT_SHARE,database);}
