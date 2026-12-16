import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFinanceReadFirst} from './native-finance-read';
import {nativeFinanceLockEffect} from './native-finance-lock';
/** Exact posted-FK observations for Inventory private evidence. This reader
 * neither interprets caller source labels nor grants any Finance operation. */
export function inventoryAttachmentFinanceSourceLocks(database:SqlDatabase){return nativeFinanceLockEffect('finance_lock_inventory_attachment_sre',[],database);}
export function inventoryAttachmentFinanceSourceImage(database:SqlDatabase,companyId:string,journalIds:readonly string[]){return nativeFinanceReadFirst<string>('finance_rd_inventory_attachment_image',[companyId,JSON.stringify(journalIds)],database);}
