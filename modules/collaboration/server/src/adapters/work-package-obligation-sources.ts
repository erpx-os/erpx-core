import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {COLLABORATION_LOCK_WORK_SOCIAL_SETTLEMENT,nativeCollaborationLock} from './native-collaboration-lock';
export async function lockWorkSocialSettlementSources(database:SqlDatabase){return (await nativeCollaborationLock(database,'system',COLLABORATION_LOCK_WORK_SOCIAL_SETTLEMENT)).run();}
