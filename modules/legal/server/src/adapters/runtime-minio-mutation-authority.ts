import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {runtimeMinioPreservationSources} from '@erpx/files-server/public/runtime-minio-preservation-sources';
import {runNativeLegalLock,LEGAL_LOCK_FILES_ADVISORY} from './native-legal-lock';
import {nativeLegalReadFirst} from './native-legal-read';
/** The original remote-store hold reads stay on their supplied transaction. */
export function runtimeMinioMutationAuthority(db:SqlDatabase){const files=runtimeMinioPreservationSources(db);return {lock:()=>runNativeLegalLock(db, LEGAL_LOCK_FILES_ADVISORY),preservationReady:files.ready,pendingOwner:files.pendingOwner,held:(key:string)=>nativeLegalReadFirst('legal_rd_runtime_minio_held',[key,key],db)};}
