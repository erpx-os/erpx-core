import type {SqlDatabase,SqlStatement,FileStore} from '@erpx/platform-runtime-server/public/runtime/types';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {BusinessRuleError} from '@erpx/platform-shared-server/index';
import {nativeFilesGuard} from "./native-files-command";
import {replayCommand} from '@erpx/workflow-server/public/commands';
import {nativeFilesCommandCommit} from './native-files-commit';
import {nativeFilesRead} from './native-files-command';
import {expenseAiSource,expenseAiAllowed} from '@erpx/people-payroll-server/public/expense-ai-source';
import {expenseAuthoritySnapshot} from '@erpx/people-payroll-server/public/expense-routing';
import {documentPageExpensePaymentSource} from '@erpx/people-payroll-server/public/document-page-payment-source';
import {sha256} from '@erpx/platform-runtime-server/public/crypto';
import {attachmentUploadsFrozen,attachmentsV2ReadOnly} from '@erpx/files-server/public/attachments/feature';
import {createDocumentDerivativeApplication,type DocumentDerivativeRepository} from '@erpx/files-server/application/document-derivatives';
import type {DocumentPageInput,DocumentPageSource} from '@erpx/files-server/domain/document-derivatives';
import { nativeDocumentDerivativeStatements } from '@erpx/collaboration-server/public/native/native-document-derivatives';
export async function saveDocumentPage(db:SqlDatabase,files:FileStore,actor:WorkContext,attachmentId:string,input:DocumentPageInput,key:string){
 const native=nativeDocumentDerivativeStatements(db,actor.userId);
 const repository:DocumentDerivativeRepository<SqlStatement>={attachment:(id,company)=>nativeFilesRead<DocumentPageSource>('RD_FILES_DOCUMENT_SOURCE',[id,company],db),paymentExpense:(id,company)=>documentPageExpensePaymentSource(db,id,company),existing:(id,page,checksum)=>nativeFilesRead<{id:string;checksum_sha256:string}>('RD_FILES_DOCUMENT_DERIVATIVE',[id,page,checksum],db),pageCountGuard:(key,id,checksum,pages)=>nativeFilesGuard('files_guard_document_page_count',key,'page-count',[id,checksum,pages]),storageGuard:(key,company,bytes)=>nativeFilesGuard('files_guard_document_storage',key,'page-storage',[company,company,bytes,company]),document:(id,company,checksum,pages,now)=>native.document(id,company,checksum,pages,now),derivative:(id,attachment,company,page,key,checksum,original,bytes,user,now)=>native.derivative(id,attachment,company,page,key,checksum,original,bytes,user,now),storage:(id,company,attachment,key,bytes,now)=>native.storage(id,company,attachment,key,bytes,now)};
 try{return await createDocumentDerivativeApplication<SqlStatement>({repository,clock:{now:Date.now},identifiers:{next:()=>crypto.randomUUID()},commands:{replay:(...args)=>replayCommand(db,...args),commit:(...args)=>nativeFilesCommandCommit(db,...args)},readOnly:attachmentsV2ReadOnly,uploadsFrozen:attachmentUploadsFrozen,authority:id=>expenseAuthoritySnapshot(db,id),source:(...args)=>expenseAiSource(db,...args),allowed:(...args)=>expenseAiAllowed(db,...args),digest:sha256,put:async(key,bytes,checksum)=>{await files.put(key,bytes,{httpMetadata:{contentType:'image/jpeg'},customMetadata:{sha256:checksum}});},remove:async key=>{await files.delete(key);}}).saveDocumentPage(actor,attachmentId,input,key);}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}
}
