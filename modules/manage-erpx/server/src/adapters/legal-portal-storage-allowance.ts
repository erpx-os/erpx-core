import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeManageOwnerReadFirst} from "./native-owner-read";
export function legalPortalStorageAllowance(db:SqlDatabase,companyId:string){return nativeManageOwnerReadFirst<{storage_bytes:number}>('manage_rd_beta_policy_point_storage',[companyId],db);}
