import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {CommercePostingSetupConfiguration} from '@erpx/commerce-server/domain/posting-setup';
import {nativeCommerceReadFirst} from './native-commerce-read';
import {COMMERCE_LOCK_POSTING_SOURCES_SHARE,nativeCommerceLockContract} from './native-commerce-lock';
/** The same Commerce→Inventory→POS→Finance SHARE order used by
 * source readers. No business writer leases are acquired by page discovery. */
export function posStartupCommerceReadLocks(database:SqlDatabase){return nativeCommerceLockContract(COMMERCE_LOCK_POSTING_SOURCES_SHARE,database);}
export async function posStartupMappingState(database:SqlDatabase,companyId:string){return nativeCommerceReadFirst<CommercePostingSetupConfiguration>('commerce_rd_posting_mapping_state', [companyId], database);}
export {manufacturingPostingDocumentState as posStartupDocumentState} from '@erpx/commerce-server/adapters/sales-goods-posting-setup';
