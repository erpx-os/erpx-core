import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeManageOwnerReadFirst} from './native-owner-read';
/** Native beta_bootstrap binding and scope reads; the Rust owner registry
 * owns both statement literals and this adapter carries no SQL. */
export function aiGatewayBootstrapSources(db:SqlDatabase){return {
 async binding(){return nativeManageOwnerReadFirst<{holding_id:string}>('manage_rd_beta_bootstrap_binding',[],db);},
 async scope(holdingId:string){return (await nativeManageOwnerReadFirst('manage_rd_beta_bootstrap_scope',[holdingId],db))!==null;},
};}
