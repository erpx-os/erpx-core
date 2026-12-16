import 'server-only';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import type { SqlValueRow } from '@erpx/platform-runtime-server/public/runtime/sql';
import { nativePosAll } from './native-owner-write';

/**
 * Owner-issued POS add-on/package obligation reads for caller-owned
 * transactions. The SQL lives in the native POS owner registry
 * (`erpx-server-pos::adapters::obligation_reads`); this bridge sends a typed
 * kind and positional Company/package values only. The caller executes the
 * statement on its own serializable unit, so no TypeScript SQL, mirror or
 * fallback reader exists for the facts reads. The restaurant and hotel
 * settlement-source projections were retired in
 * retire.pos.next-read-family-9 and retire.pos.next-read-family-10: no
 * production caller embeds them, and Finance/Inventory/PMS facts run
 * through their native owner bridges.
 */

const ADDON_PACKAGES = ['pos-restaurant', 'pos-hotel-charge'] as const;
type AddonPackage = (typeof ADDON_PACKAGES)[number];

function addonKind(packageId: string): string {
  if (!ADDON_PACKAGES.includes(packageId as AddonPackage))
    throw new Error('POS_ADDON_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
  return packageId === 'pos-restaurant'
    ? 'pos_addon_obligations_restaurant'
    : 'pos_addon_obligations_hotel';
}

/** Owner-issued restaurant/hotel addon obligation facts. */
export async function nativePosAddonObligationsStatement(
  db: SqlDatabase,
  company: string,
  packageId: string,
): Promise<SqlValueRow[]> {
  return nativePosAll(db, company, addonKind(packageId), [company, packageId]);
}

/** Owner-issued core POS package obligation facts. */
export async function nativePosPackageObligationsStatement(
  db: SqlDatabase,
  company: string,
): Promise<SqlValueRow[]> {
  return nativePosAll(db, company, 'pos_package_obligations', [company]);
}

/** Owner-issued PMS package obligation facts (Hotel v1). */
export async function nativePosPmsPackageObligationsStatement(
  db: SqlDatabase,
  company: string,
): Promise<SqlValueRow[]> {
  return nativePosAll(db, company, 'pms_pos_package_obligations', [company]);
}
