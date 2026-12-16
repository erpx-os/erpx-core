import 'server-only';
import { randomUUID } from 'node:crypto';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeNotificationStatement } from '@erpx/collaboration-server/public/native/native-notification-statement';
import type { PosRow } from '@erpx/pos-server/domain/pos-model';

/** Owner-issued POS registers list for caller-owned workspace transactions.
 * The SQL text (with the commerce warehouse fragment inlined byte-identically)
 * and scope binds are issued by the native owner against the authorized
 * session selection; the caller executes the statement inside its own
 * serializable unit, so uncommitted workspace work stays observable and
 * out-of-scope rows never leak. */
export async function nativePosRegistersStatement(db: SqlDatabase, actor: WorkContext): Promise<PosRow[]> {
  const statement = await nativeNotificationStatement(
    db,
    actor,
    {
      companyId: actor.companyId,
      userId: actor.userId,
      recordType: 'pos_register',
      recordId: 'registers',
      recordVersion: 1,
      message: 'pos registers read',
      kind: 'pos_registers',
    },
    randomUUID(),
    Date.now(),
  );
  return (await statement.all<PosRow>()).results;
}

/** Owner-issued POS sale row. Company scoping stays with the caller's
 * scopeRow exactly like the retained read. */
export async function nativePosSaleStatement(db: SqlDatabase, actor: WorkContext, saleId: string): Promise<PosRow | null> {
  const statement = await nativeNotificationStatement(
    db,
    actor,
    {
      companyId: actor.companyId,
      userId: actor.userId,
      recordType: 'pos_sale',
      recordId: saleId,
      recordVersion: 1,
      message: 'pos sale read',
      kind: 'pos_sale',
    },
    randomUUID(),
    Date.now(),
  );
  return statement.first<PosRow>();
}

/** Owner-issued POS registers with hotel front-desk state. Scope comes
 * from the authorized selection. */
export async function nativePosRegistersFrontStatement(db: SqlDatabase, actor: WorkContext): Promise<PosRow[]> {
  const statement = await nativeNotificationStatement(
    db,
    actor,
    {
      companyId: actor.companyId,
      userId: actor.userId,
      recordType: 'pos_register',
      recordId: 'registers-front',
      recordVersion: 1,
      message: 'pos registers front read',
      kind: 'pos_registers_front',
    },
    randomUUID(),
    Date.now(),
  );
  return (await statement.all<PosRow>()).results;
}

/** Owner-issued POS settings row. The caller already authorizes Company
 * scope before reading; the Company bind comes from the session. */
export async function nativePosSettingsStatement(db: SqlDatabase, actor: WorkContext): Promise<PosRow | null> {
  const statement = await nativeNotificationStatement(
    db,
    actor,
    {
      companyId: actor.companyId,
      userId: actor.userId,
      recordType: 'pos_settings',
      recordId: actor.companyId,
      recordVersion: 1,
      message: 'pos settings read',
      kind: 'pos_settings',
    },
    randomUUID(),
    Date.now(),
  );
  return statement.first<PosRow>();
}
