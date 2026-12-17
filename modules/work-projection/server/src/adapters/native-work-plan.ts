import 'server-only';
import { randomUUID } from 'node:crypto';
import { nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeOwnerWriteRow } from './native-owner-write';

/** Fixed caller-unit read kinds shared with `domain/native_read_registry.rs`.
 * The owner resolves the SQL by kind; callers pass positional values only. */
export const WP_RD_WORK_CACHE_REVISIONS = 'wp_rd_work_cache_revisions';
export const WP_RD_WORK_CACHE_REVISIONS_FILTERED = 'wp_rd_work_cache_revisions_filtered';
export const WP_RD_WORK_CACHE_FENCE = 'wp_rd_work_cache_fence';
export const WP_RD_CALENDAR_ANNOUNCEMENT_AUTHORITY = 'wp_rd_calendar_announcement_authority';
export const WP_RD_CALENDAR_APPOINTMENT_AUTHORITY = 'wp_rd_calendar_appointment_authority';
export const WP_RD_CALENDAR_APPOINTMENT_EXISTS = 'wp_rd_calendar_appointment_exists';
export const WP_RD_CALENDAR_APPOINTMENT_VERSION = 'wp_rd_calendar_appointment_version';
export const WP_RD_CALENDAR_ANNOUNCEMENT_VERSION = 'wp_rd_calendar_announcement_version';
export const WP_RD_CALENDAR_ANNOUNCEMENT_IMAGE = 'wp_rd_calendar_announcement_image';
export const WP_RD_CALENDAR_APPOINTMENT_IMAGE = 'wp_rd_calendar_appointment_image';
export const WP_RD_CALENDAR_ROLE_PUBLISH = 'wp_rd_calendar_role_publish';
export const WP_RD_CALENDAR_ACTOR_SCOPE = 'wp_rd_calendar_actor_scope';
export const WP_RD_CALENDAR_ACTOR_SCOPE_CONTEXT = 'wp_rd_calendar_actor_scope_context';
export const WP_RD_CALENDAR_MANUAL_RELEASE = 'wp_rd_calendar_manual_release';
export const WP_RD_CALENDAR_ROLE_MANAGE = 'wp_rd_calendar_role_manage';
export const WP_RD_CALENDAR_INVITED_ATTENDEE = 'wp_rd_calendar_invited_attendee';
export const WP_RD_CALENDAR_COMMAND_RECEIPT = 'wp_rd_calendar_command_receipt';
export const WP_RD_CALENDAR_REMINDER_CONFIGURATION = 'wp_rd_calendar_reminder_configuration';
export const WP_RD_CALENDAR_REMINDER_RECIPIENTS = 'wp_rd_calendar_reminder_recipients';
export const WP_RD_CALENDAR_REMINDER_RECIPIENT = 'wp_rd_calendar_reminder_recipient';
export const WP_RD_CALENDAR_REMINDER_SOURCE = 'wp_rd_calendar_reminder_source';
export const WP_RD_CALENDAR_OCCURRENCE_EXCEPTION = 'wp_rd_calendar_occurrence_exception';
export const WP_RD_CALENDAR_ORGANIZER_PERSON = 'wp_rd_calendar_organizer_person';
export const WP_RD_COLLABORATION_CALENDAR_APPOINTMENT = 'wp_rd_collaboration_calendar_appointment';
export const WP_RD_COLLABORATION_CALENDAR_RECIPIENT = 'wp_rd_collaboration_calendar_recipient';
export const WP_RD_PAGE_LAYOUT = 'wp_rd_page_layout';
export const WP_RD_PAGE_LAYOUT_RECEIPT = 'wp_rd_page_layout_receipt';
export const WP_LOCK_CALENDAR_MANUAL_SOURCES = 'wp_lock_calendar_manual_sources';
export const WP_LOCK_CALENDAR_SETTLEMENT_SOURCES = 'wp_lock_calendar_settlement_sources';
export const WP_LOCK_PAGE_LAYOUT = 'wp_lock_page_layout';
export const WP_RD_CALENDAR_REMINDER_CANDIDATES = 'wp_rd_calendar_reminder_candidates';
export const WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED = 'wp_rd_calendar_reminder_candidates_enforced';
export const WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED_PROD = 'wp_rd_calendar_reminder_candidates_enforced_prod';
export const WP_RD_LIST_PAGE_NO_CURSOR_ASC = 'wp_rd_list_page_no_cursor_asc';
export const WP_RD_LIST_PAGE_NO_CURSOR_DESC = 'wp_rd_list_page_no_cursor_desc';
export const WP_RD_LIST_PAGE_CURSOR_ASC = 'wp_rd_list_page_cursor_asc';
export const WP_RD_LIST_PAGE_CURSOR_DESC = 'wp_rd_list_page_cursor_desc';
/** Marker spliced by the Rust list-page planner; mirrors
 * `LIST_PAGE_FRAGMENT_MARKER` in `domain/native_read_registry.rs`. */
const WP_LIST_PAGE_FRAGMENT_MARKER = '__ERPX_LIST_PAGE_FRAGMENT__';

type NativeWorkPlan = Readonly<{ sql: string; values: unknown[] }>;

const unavailable = (): never => {
  throw new ApiError(503, 'NATIVE_WORK_PLAN_UNAVAILABLE', 'The native Work plan is unavailable.');
};

async function plan(
  kind: string,
  values: readonly unknown[],
  companyId?: string,
): Promise<NativeWorkPlan> {
  if (!/^wp_(?:rd|lock)_[a-z0-9_]{1,100}$/.test(kind) || values.length > 64) return unavailable();
  const result = await nativeOwnerWriteRow<NativeWorkPlan>(
    kind,
    values,
    `wp-plan:${kind}:${randomUUID()}`,
    companyId ? { companyId } : {},
  );
  if (
    !result ||
    typeof result.sql !== 'string' ||
    !result.sql.trim() ||
    result.sql.length > 16 * 1024 ||
    !Array.isArray(result.values) ||
    result.values.length > 64
  )
    return unavailable();
  return { sql: result.sql, values: result.values };
}

async function executedRows(
  kind: string,
  values: readonly unknown[],
  companyId?: string,
): Promise<unknown[]> {
  if (!/^wp_(?:rd|lock)_[a-z0-9_]{1,100}$/.test(kind) || values.length > 64) return unavailable();
  const result = await nativeOwnerWriteRow<{ rows?: unknown }>(
    kind,
    values,
    `wp-plan:${kind}:${randomUUID()}`,
    companyId ? { companyId } : {},
  );
  if (!result || !Array.isArray(result.rows)) return unavailable();
  return result.rows;
}

function sqlResult<T>(rows: unknown[]): SqlResult<T> {
  return { results: rows as T[], success: true, meta: { changes: 0, duration: 0 } };
}

/** Execute one fixed owner read in Rust and return its full rows. */
export async function nativeWorkAll<T = Record<string, unknown>>(
  kind: string,
  values: readonly unknown[],
  _db: SqlDatabase,
  companyId?: string,
): Promise<SqlResult<T>> {
  return sqlResult<T>(await executedRows(kind, values, companyId));
}

/** Byte bound for a list-page inner fragment; mirrors
 * `LIST_PAGE_FRAGMENT_MAX_BYTES` in the Rust registry. The bound keeps the
 * assembled statement inside the 16 KiB reply limit enforced by `plan()`. */
const WP_LIST_PAGE_FRAGMENT_MAX_BYTES = 16_000;

/** Validate a server-composed inner fragment for the list-page planner.
 * These cheap guards are a subset of the Rust planner's: non-empty,
 * bounded, no `;`, `--` or `/*`, no marker text. The query-shape guard
 * (query-headed first token, no bare write-capable tokens outside
 * literals) is enforced authoritatively by the Rust planner, so a
 * fragment passing here but failing there still fails closed with this
 * bridge's 503 via `plan()`; callers that need a retained fallback —
 * instead of that fail-closed error — pre-check with this predicate. */
export function validListPageFragment(fragment: string): boolean {
  return (
    fragment.trim().length > 0 &&
    new TextEncoder().encode(fragment).length <= WP_LIST_PAGE_FRAGMENT_MAX_BYTES &&
    !fragment.includes(';') &&
    !fragment.includes('--') &&
    !fragment.includes('/*') &&
    !fragment.includes(WP_LIST_PAGE_FRAGMENT_MARKER)
  );
}

/** Execute one fragment read in Rust. The Rust owner splices the validated
 * fragment into its fixed template at the registered marker, executes the
 * assembled statement and returns its full rows; binds stay in caller order
 * (inner binds, cursor binds, limit). */
export async function nativeWorkFragmentAll<T = Record<string, unknown>>(
  kind: string,
  values: readonly unknown[],
  fragment: string,
  _db: SqlDatabase,
  companyId?: string,
): Promise<SqlResult<T>> {
  if (!validListPageFragment(fragment)) return unavailable();
  return sqlResult<T>(await executedRows(kind, [fragment, ...values], companyId));
}

/** Execute one fixed owner read in Rust and take the first row or column. */
export async function nativeWorkFirst<T = Record<string, unknown>>(
  kind: string,
  values: readonly unknown[],
  _db: SqlDatabase,
  companyId?: string,
  column?: string,
): Promise<T | null> {
  const rows = await executedRows(kind, values, companyId);
  const row = rows[0] ?? null;
  if (row === null || column === undefined) return row as T | null;
  const value = (row as Record<string, unknown>)[column];
  return (value === undefined ? null : value) as T | null;
}

/** Plan one fixed caller-unit lock statement for the caller to batch in order. */
export async function nativeWorkLock(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
  companyId?: string,
): Promise<SqlStatement[]> {
  if (!kind.startsWith('wp_lock_')) return unavailable();
  return [nativeStatement(db, await plan(kind, values, companyId))];
}

/* Caller-unit guards execute in the native registry plans; no TypeScript guard executor remains (it had no consumer). */
