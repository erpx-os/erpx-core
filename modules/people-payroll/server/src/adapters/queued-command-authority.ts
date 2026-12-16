import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {PP_LOCK_TABLE_QUEUED_AUTHORITY, ppLockRows} from './pp-lock-tail-r68-native';
/** The worker/lifecycle facts used by native IAM remain shared foundation. */
export async function lockQueuedPeopleAuthority(database:SqlDatabase){await ppLockRows(PP_LOCK_TABLE_QUEUED_AUTHORITY, [], database);}
