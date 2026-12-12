import 'server-only';
import {nativeFilesRead,nativeFilesReadAll} from './native-files-command';
import type {FileMetadata,FileStore,SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {isTransactionalSqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {assertNativeLegalRuntimeMutation} from '@erpx/platform-runtime-server/public/runtime/native-legal-mutation';

/** The caller supplies only normal reserve results. Keys eligible for rollback
 * are observed successful create-only puts, never an HTTP supplied object key.
 * Ambiguous writes and surviving references remain for normal preservation. */
export async function withMessagingUploadRollback<Result>(owner:SqlDatabase,store:FileStore,scope:{companyId:string;holdingId:string},run:(ports:{files:FileStore;rememberIntent:(id:string)=>void})=>Promise<Result>):Promise<Result>{
 const intents=new Set<string>(),created=new Map<string,{intent:string;metadata:FileMetadata}>();
 const files:FileStore={supportsTransactionDeletion:store.supportsTransactionDeletion,
  put:async(key,value,options)=>{const result=await store.put(key,value,options);if(result&&options?.onlyIf?.etagDoesNotMatch==='*'&&result.key===key){for(const intent of intents){const prefix=`${scope.holdingId}/quarantine/${intent}/`,suffix=key.startsWith(prefix)?key.slice(prefix.length):'';if(suffix==='original'||/^preview-[a-f0-9]{64}\.(jpg|webp)$/.test(suffix))created.set(key,{intent,metadata:result});}}return result;},
  get:(...args)=>store.get(...args),head:key=>store.head(key),delete:(...args)=>store.delete(...args),list:options=>store.list(options),...(store.destroyPreserved?{destroyPreserved:(...args:Parameters<NonNullable<FileStore['destroyPreserved']>>)=>store.destroyPreserved!(...args)}:{})};
 try{return await run({files,rememberIntent:id=>intents.add(id)});}catch(error){
  if(isTransactionalSqlDatabase(owner)&&created.size)await owner.transaction(async database=>{
   // All native metadata leases precede the first advisory/data SELECT. A
   // competing normal reservation/source must finish before absence is read.
   await nativeFilesReadAll('RD_FILES_MESSAGING_UPLOAD_ROLLBACK_LOCK',[],database);
   for(const intent of [...new Set([...created.values()].map(item=>item.intent))].sort())await nativeFilesRead('RD_FILES_ADVISORY', [`attachment-upload:${scope.companyId}:${intent}`], database);
   for(const [key,item] of created){
    const referenced=await nativeFilesRead<Record<string,unknown>>('RD_FILES_OBJECT_REFERENCED',[key,key,key,key,key,key,key],database);
    if(referenced)continue;
    const current=await store.head(key);if(!current||current.key!==key||current.etag!==item.metadata.etag||current.size!==item.metadata.size)continue;
    await assertNativeLegalRuntimeMutation(scope.holdingId,[key]);
    await store.delete(key,store.supportsTransactionDeletion?{database}:undefined);
   }
  }).catch(()=>undefined);
  throw error;
 }
}
