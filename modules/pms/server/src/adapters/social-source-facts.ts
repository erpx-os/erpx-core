import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {pmsSourcesSql} from '@erpx/pms-server/adapters/pms/source-query';
import {nativePmsLockStatement} from './native-pms-read';
/** Closed original PMS identity; this port changes no PMS read, release,
 * purchase, property, business-date, or participant policy. */
export const socialPmsSourceFacts=pmsSourcesSql;
export function socialPmsSourceReadLocks(database:SqlDatabase){return nativePmsLockStatement('pms_lock_social_sources',[],database);}

/** Private-file audit effects may write native source rows in this unit. */
export function socialPmsAttachmentSourceReadLocks(database:SqlDatabase){return nativePmsLockStatement('pms_lock_social_attachment_sources',[],database);}
