import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {FILES_LOCK_MESSAGING_SETTLEMENT_SOURCES,nativeFilesLock} from './native-files-lock';
export function messagingFileSettlementSourceLocks(database:SqlDatabase){return nativeFilesLock(FILES_LOCK_MESSAGING_SETTLEMENT_SOURCES,database);}
