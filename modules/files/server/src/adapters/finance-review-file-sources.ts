import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFilesGuard} from './native-files-command';
import type {FinanceReviewFileSource} from '@erpx/files-server/domain/finance-review-contract';
import {nativeFilesReadAll} from './native-files-command';
export async function financeReviewFileSources(db:SqlDatabase,companyId:string,targetType:string,targetId:string){return (await nativeFilesReadAll<FinanceReviewFileSource>('RD_FILES_FINANCE_REVIEW_SOURCES',[companyId,targetType,targetId],db,companyId)).results;}
export function financeReviewFileGuards(db:SqlDatabase,companyId:string,targetType:string,targetId:string,commandId:string,files:FinanceReviewFileSource[]){return [nativeFilesGuard('files_guard_finance_review_count',commandId,'finance-review-file-count',[companyId,targetType,targetId,files.length]),...files.map((f,i)=>nativeFilesGuard('files_guard_finance_review_link',commandId,`finance-review-file-${i}`,[f.link_id,companyId,targetType,targetId,f.checksum_sha256]))];}
