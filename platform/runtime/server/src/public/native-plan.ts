import type { SqlDatabase, SqlResult, SqlStatement } from './runtime/types';

/**
 * Execute a fixed native-owner plan on the caller's open unit. The SQL text and
 * positional values come only from the owner plan route; this transport never
 * mints SQL or a transaction of its own. JSON values are serialized for the
 * driver so jsonb casts receive their expected text form.
 */
type NativeStatement = Readonly<{ sql: string; values: readonly unknown[] }>;
type Prepare = Pick<SqlDatabase, 'prepare'>;

function boundValues(values: readonly unknown[]): unknown[] {
  return values.map(value =>
    value !== null && typeof value === 'object' ? JSON.stringify(value) : value,
  );
}

/** Prepare one owner-planned caller-unit statement for a later batch. */
export function nativeStatement(database: Prepare, plan: NativeStatement): SqlStatement {
  return database.prepare(plan.sql).bind(...boundValues(plan.values));
}

function statement(database: Prepare, plan: NativeStatement) {
  return nativeStatement(database, plan);
}

/** Execute one owner-planned caller-unit statement with the driver's `first`
 * semantics (`LIMIT 1` parity without depending on a result-set shape). */
export async function executeNativeFirst<T = Record<string, unknown>>(
  database: Prepare,
  plan: NativeStatement,
  column?: string,
): Promise<T | null> {
  return statement(database, plan).first<T>(column);
}

/** Execute one owner-planned caller-unit statement with `all` semantics. */
export async function executeNativeAll<T = Record<string, unknown>>(
  database: Prepare,
  plan: NativeStatement,
): Promise<SqlResult<T>> {
  return statement(database, plan).all<T>();
}

/** Execute one owner-planned caller-unit statement with `run` semantics. */
export async function executeNativeRun<T = Record<string, unknown>>(
  database: Prepare,
  plan: NativeStatement,
): Promise<SqlResult<T>> {
  return statement(database, plan).run<T>();
}

/** Execute one owner-planned statement through a pg PoolClient-style query. */
export async function executeNativeQuery<T = unknown>(
  client: { query: (sql: string, values: readonly unknown[]) => Promise<T> },
  plan: NativeStatement,
): Promise<T> {
  return client.query(plan.sql, plan.values);
}

export async function executeNativePlan<T = Record<string, unknown>>(
  database: SqlDatabase,
  statements: readonly Readonly<{ sql: string; values: readonly unknown[] }>[],
): Promise<SqlResult<T>[]> {
  const results: SqlResult<T>[] = [];
  for (const statement of statements) {
    results.push(await database.prepare(statement.sql).bind(...boundValues(statement.values)).all<T>());
  }
  return results;
}

/** Execute a caller-unit plan as one driver batch so per-statement row counts
 * stay available to the owner command receipt. */
export async function executeNativeBatch<T = Record<string, unknown>>(
  database: SqlDatabase,
  statements: readonly Readonly<{ sql: string; values: readonly unknown[] }>[],
): Promise<SqlResult<T>[]> {
  return database.batch<T>(statements.map(statement =>
    database.prepare(statement.sql).bind(...boundValues(statement.values)),
  ));
}
