import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeWorkLock,WP_LOCK_CALENDAR_SETTLEMENT_SOURCES} from './native-work-plan';
/** Manual calendar records only. Leave, Roster, lifecycle and other products'
 * minimal busy projections are neither read nor licensed by this contract. */
export async function lockWorkCalendarSettlementSources(database:SqlDatabase){return database.batch(await nativeWorkLock(WP_LOCK_CALENDAR_SETTLEMENT_SOURCES,[],database));}
