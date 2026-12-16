import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeOrgLockStatement} from './native-organization-lock';
/** Source locks only, before an irreversible owner's first snapshot. */
export async function lockQueuedOrganizationAuthority(database:SqlDatabase){await nativeOrgLockStatement(database,'org_lock_legacy_authority').run();}
