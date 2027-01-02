import 'server-only';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeHoldingNotificationStatement } from './native-system-notification';
import { legalPackageEnforcementMode } from '@erpx/commercial-server/public/development-package-enforcement';

async function legalKey(kind: string) { return `legal:${await legalPackageEnforcementMode() === 'enforced' ? 1 : 0}:${kind}`; }

/** Native-owned legal reminder notification statements. */
export async function legalFeatureNotices(db: SqlDatabase, holdingId: string, table: string, runtimePredicate: string): Promise<void> {
  void runtimePredicate;
  const stmt = await nativeHoldingNotificationStatement(db, holdingId,
    { userId: '', recordType: 'legal', recordId: '', recordVersion: 1, message: '', kind: 'legal_feature', table_name: table, runtime_predicate: await legalKey('feature') }, '', Date.now());
  await stmt.run();
}
export async function legalSlaNotices(db: SqlDatabase, holdingId: string, runtimePredicate: string, now: number): Promise<void> {
  void runtimePredicate;
  const stmt = await nativeHoldingNotificationStatement(db, holdingId,
    { userId: '', recordType: 'legal', recordId: '', recordVersion: 1, message: '', kind: 'legal_sla', runtime_predicate: await legalKey('operations') }, '', now);
  await stmt.run();
}
export async function legalEscalationNotices(db: SqlDatabase, holdingId: string, runtimePredicate: string): Promise<void> {
  void runtimePredicate;
  const stmt = await nativeHoldingNotificationStatement(db, holdingId,
    { userId: '', recordType: 'legal', recordId: '', recordVersion: 1, message: '', kind: 'legal_escalation', runtime_predicate: await legalKey('operations') }, '', Date.now());
  await stmt.run();
}
/** Full legal-deadline CTE: caller supplies the fixed `WITH due/added` prefix. */
export async function legalDeadlineNotice(db: SqlDatabase, holdingId: string, ctePrefix: string): Promise<void> {
  void ctePrefix;
  const stmt = await nativeHoldingNotificationStatement(db, holdingId,
    { userId: '', recordType: 'legal', recordId: '', recordVersion: 1, message: '', kind: 'legal_deadline', runtime_predicate: await legalKey('operations') }, '', Date.now());
  await stmt.run();
}


/** Native-owned legal envelope expiry with caller-supplied fixed CTE prefix. */
export async function legalEnvelopeExpire(
  db: SqlDatabase, holdingId: string, ctePrefix: string,
  expires: number, updated: number, event: number,
): Promise<void> {
  void ctePrefix;
  const stmt = await nativeHoldingNotificationStatement(db, holdingId,
    { userId: '', recordType: 'legal', recordId: '', recordVersion: 1, message: '', kind: 'legal_envelope_expire',
      values_json: JSON.stringify([expires, updated, event]) }, '', event);
  await stmt.run();
}
