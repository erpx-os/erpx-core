import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import { crmHotelReservationSourceSql } from './pms-read-tail-r31-sql';
import { pmsRecordPropertyJoinSql } from './pms-read-tail-r45-sql';
import {nativePmsLockStatement} from './native-pms-read';
export const crmHotelGuestSources=pmsRecordPropertyJoinSql('crmGuestSource') + " WHERE guest.kind='guest'";
export const crmHotelReservationSources=`${crmHotelReservationSourceSql(false)} WHERE reservation.kind='reservation'`;
export function crmHotelSourceReadLocks(database:SqlDatabase){return [nativePmsLockStatement('pms_lock_crm_hotel_sources',[],database)];}
