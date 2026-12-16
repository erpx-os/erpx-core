import type{SqlDatabase}from '@erpx/platform-runtime-server/public/runtime/types';
import{ApiError}from '@erpx/platform-runtime-server/public/http';
type Unit={companyId:string;checks:(()=>Promise<void>)[];attachmentReadPreparing?:boolean};
export const units=new WeakMap<SqlDatabase,Unit>();
export function requireLegalAttachmentReadPreparation(database:SqlDatabase,companyId:string){
 const unit=units.get(database);if(unit?.companyId!==companyId||!unit.attachmentReadPreparing)throw new ApiError(503,'LEGAL_ATTACHMENT_READ_PREPARATION_REQUIRED','Task evidence requires the original fresh Legal preservation constructor.');
}
export function deferLegalAttachmentReadCheck(database:SqlDatabase,companyId:string,check:()=>Promise<void>){
 const unit=units.get(database);if(unit?.companyId!==companyId||unit.attachmentReadPreparing)throw new ApiError(503,'LEGAL_ATTACHMENT_READ_PARENT_REQUIRED','The original complete Legal preservation transaction is required.');
 unit.checks.push(check);
}
/** Shared retained-denial predicate for both Legal attachment readers: only
 * the missing-object 503 is retained here; each caller keeps its own codes. */
export function denied(error:ApiError){return error.status===503&&error.code==='FILE_UNAVAILABLE';}
