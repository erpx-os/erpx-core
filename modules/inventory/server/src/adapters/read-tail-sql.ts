import 'server-only';
import {assignmentReadSql} from '@erpx/identity-access-server/public/record-source-authority';
import {packageClockSql} from '@erpx/commercial-server/public/purchased-capability-sql';

/** Byte-identical SQL text shared by the retained TypeScript read tail.
 * Every consumer issues its own independent statement with its own binds; only
 * the literal text is deduplicated. */
/** r11: the reservations rollup and the single-count-line marker are each
 * byte-identical across their consumers; only the literal text is shared. */
export const singleCountLineMarkerSql='(SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1';
/** r12-r49: the initial/POS/manufacturing schema-readiness probes are planned by
 * the native read registry (`inventory_rd_schema_ready_*`); their former shared
 * builder and statement literal are retired. */
/** r13: byte-identical read-tail fragments. Only the literal text is shared;
 * every consumer issues its own statement with its own rows, binds and scope. */
export const countCreateMarkedRowsSql=(marker:string)=>`SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'${marker}')`;
export const countMarkedJournalSql=(rows:string)=>`SELECT c.company_id,c.journal_id id FROM inventory_counts c JOIN (${rows}) marker ON marker.id=c.id WHERE c.journal_id IS NOT NULL`;
export const allInitialPhysicalStockMarkedRowsSql=(...rows:string[])=>`SELECT 1 FROM (${rows.join(' UNION ALL ')})`;
/** r14: runner-up byte-identical fragments. Only the literal text is shared;
 * every consumer keeps its own rows, alias, binds and independent statement. */
export const countInitialMarkedExistsSql=(rows:string,id:string,alias='initial_marker')=>`EXISTS(SELECT 1 FROM (${rows}) ${alias} WHERE ${alias}.id=${id})`;
export const initialPhysicalCountJournalSql=(rows:string,tail:string)=>`SELECT source.company_id,c.journal_id id FROM (${rows}) source JOIN inventory_counts c ON c.id=source.id AND c.company_id=source.company_id AND c.status='posted' JOIN finance_journals j ON j.id=c.journal_id AND j.company_id=c.company_id AND j.chart_id=source.source_proof->>'chartId' AND j.currency=source.source_proof->>'currency' AND j.source_type='stock_count' AND j.source_id=c.id AND j.status='posted' AND j.is_opening=0${tail}`;
/** r15: parameterized child-document selectors. The table, row alias, join and
 * scope vary per consumer; only the SQL text is shared. Every caller still
 * prepares its own statement with its own rows, binds and scope. r11-r14
 * helpers above are left untouched. */
const childJsonAggHeadSql=(table:string,alias:string)=>`(SELECT jsonb_agg(to_jsonb(${alias}) ORDER BY ${alias}.id) FROM ${table} ${alias}`;
export const childJsonAggSql=(table:string,alias:string,where:string)=>`${childJsonAggHeadSql(table,alias)} WHERE ${where})`;
export const childJoinJsonAggSql=(table:string,alias:string,join:string,where:string)=>`${childJsonAggHeadSql(table,alias)} JOIN ${join} WHERE ${where})`;
/** r16: remaining parameterized EXISTS guard families. The terminal-receipt
 * match and the transit loss-decision guard are each byte-identical across
 * their consumers; only the rows, kind, alias and row expression vary. Every
 * caller keeps its own rows, binds and independent statement. r11-r15 helpers
 * above are left untouched. */
export const terminalReceiptMatchSql = (rows: string, kind: string, id: string, company: string, status: string, version: string) =>
  `EXISTS(SELECT 1 FROM (${rows}) terminal WHERE terminal.kind='${kind}' AND terminal.id=${id} AND terminal.company_id=${company} AND terminal.status=${status} AND terminal.version=${version})`;
/** r17: remaining parameterized aggregate/EXISTS families. The active-reservation
 * SUM, the quality-hold quality_held guard and the initial-count image probe are
 * each byte-identical across their consumers; only the scope predicate, the hold
 * source and the image source vary. Every caller keeps its own binds and its own
 * independent statement. r11-r16 helpers above are left untouched. */
export const reservedStockAggSql = (predicate: string) =>
  `COALESCE((SELECT SUM(r.quantity_milli) FROM inventory_active_reservations r WHERE ${predicate}),0)`;

/** r19: parameterized settlement-move SUM. The delivery and return stock
 * reconciliations repeat the same COALESCE(sum(...)) probe; only the metric,
 * move source and scope predicate vary. Every caller keeps its own source,
 * binds and independent statement. r11-r18 helpers above are left untouched. */
/** r20/lane824: the four initial-physical source markers are planned by the
 * native read registry (`native-inventory-counts-head.sql` /
 * `native-inventory-counts-page-head.sql`, embedded in the
 * `inventory_rd_count_history_list_*` / `inventory_rd_count_history_page_*`
 * kinds); the former shared builder and its statement literals are retired.
 * r11-r19 helpers above are left untouched. */
/** r20: the posted initial-physical stock source probe is byte-identical across
 * the sales, manufacturing and POS package-obligation reads; only the source
 * rows and the posted alias vary. Every caller keeps its own statement, scope
 * and binds. */

/** r21: parameterized count-source EXISTS guards. The source rows, row alias,
 *  scope and capability/module predicates vary per consumer; only the SQL text
 *  is shared. Every caller keeps its own binds and independent statement.
 *  r11-r20 helpers above are left untouched. */
export const sourceRowsExistsSql = (rows: string, alias: string, id: string, company: string, predicates: string) =>
  `EXISTS(SELECT 1 FROM (${rows}) ${alias} WHERE ${alias}.id=${id} AND ${alias}.company_id=${company} AND ${predicates})`;
/** r21: parameterized attachment source-proof EXISTS guard. The source rows,
 *  row alias and feature-module predicates vary per consumer; only the SQL text
 *  is shared. Every caller keeps its own binds and independent statement. */

/** r22: parameterized source-proof EXISTS guards without capability or module
 * predicates. The source rows, row alias and count scope vary per consumer;
 * only the SQL text is shared. Every caller keeps its own binds and statement.
 * r11-r21 helpers above are left untouched. */

/** r22: parameterized journal-line aggregate. The debit/credit column varies
 * per term; only the literal text is shared. Every caller keeps its own binds
 * and independent statement. r11-r21 helpers above are left untouched. */
export const journalLineSumSql = (column: string) =>
  `(SELECT sum(${column}) FROM finance_journal_lines WHERE journal_id=j.id)`;
/** r24: parameterized native-record identity EXISTS guard. A records-surface
 *  filter admits a row only while its backing native Inventory document still
 *  exists. The table, row alias and id expression vary per consumer; only the
 *  SQL text is shared. Every caller keeps its own binds and independent
 *  statement. r11-r23 helpers above are left untouched. */
export const nativeRecordExistsSql = (table: string, alias: string, id: string) =>
  `EXISTS(SELECT 1 FROM ${table} ${alias} WHERE ${alias}.id=${id})`;
/** r24: parameterized branch-scope tuple. A branch-restricted read keeps both
 *  the null-branch and matching-branch cases in a single bind pair. Only the
 *  row alias varies; every caller supplies its own two branch binds. */
export const branchScopeTupleSql = (alias: string) =>
  `(?::text IS NULL OR ${alias}.branch_id=?)`;
/** r25: parameterized two-predicate table EXISTS guard. A source/child row is
 *  admitted only while exactly two scope columns match their caller values. The
 *  relation, row alias, both columns and both right-hand expressions vary per
 *  consumer; only the SQL text is shared. Every caller keeps its own statement,
 *  binds and scope. r11-r24 helpers above are left untouched. */

/** r25: parameterized posted-journal account-line EXISTS guard. A count's
 *  inventory/variance journal leg must carry the exact net value on its debit or
 *  credit column with the opposite leg zero. The source-proof key and the two
 *  amount columns vary per term; only the SQL text is shared. Every caller keeps
 *  its own statement, binds and journal scope. r11-r24 helpers above are left
 *  untouched. */
export const journalAccountLineExistsSql = (accountKey: string, amountColumn: string, zeroColumn: string) =>
  `EXISTS(SELECT 1 FROM finance_journal_lines line WHERE line.journal_id=j.id AND line.account_id=source.source_proof->>'${accountKey}' AND line.${amountColumn}=c.net_value_minor AND line.${zeroColumn}=0)`;
/** r26: parameterized source-row scope projection. A purchase/quality read wraps
 *  its proven source rows in a uniform scope relation that exposes a NULL
 *  department_id for assignment authority checks. The source rows and row alias
 *  vary per consumer; only the SQL text is shared. Every caller keeps its own
 *  statement, binds and scope. r11-r25 helpers above are left untouched. */
export const sourceScopeRowsSql = (rows: string, alias: string) =>
  `SELECT ${alias}.*,NULL::text department_id FROM (${rows}) ${alias}`;
/** r27: parameterized package-obligation document rows. The transfer, transit
 *  and valuation pending-document probes are byte-identical across the POS and
 *  PMS package reads except for the trailing pending projection. Only the SQL
 *  text is shared; every caller keeps its own statement, binds and scope.
 *  r11-r26 helpers above are left untouched. */

/** r28: parameterized executive-evidence position page wrapper. The available-stock,
 *  inventory-shortage and stocked-location searches wrap their source relation and
 *  caller conditions before a uniform warehouse/product order and limit. Only the
 *  SQL text is shared; every caller keeps its own source rows, binds and conditions.
 *  r11-r27 helpers above are left untouched. */

/** r29/r49: the record id-existence probes are planned by the native read
 * registry (`inventory_rd_record_exists_*`); the former table-parameterized
 * helper and its statement literal are retired. */
/** r30: parameterized child-line row selector. The transfer lot-allocation and
 *  transit-lot reads share the same projection, single line-FK predicate and id
 *  order; only the backing table and its FK column vary. Every caller keeps its
 *  own bind and independent statement. r11-r29 helpers above are left untouched. */

/** r31: parameterized current-assignment scope probe. The landed-cost, count and
 *  transfer purchased-read gates share one assignment/authority envelope plus a
 *  NULL department scope; only the scope alias and permission vary. Every caller
 *  keeps its own binds and independent statement. r11-r30 helpers above are left
 *  untouched. */

/** r33: both single-field row probes are now planned by the native read
 *  registry (`inventory_rd_lot_balance_version` / `inventory_rd_transfer_status`);
 *  the former shared helper and its statement literal are retired. */
/** r34: parameterized clock-scoped purchase existence envelope. The transfer
 *  and landed-cost record-purchase guards share one byte-identical clock CTE,
 *  two-key scope relation, branch/assignment authority and capability tail;
 *  only the source rows, row alias, permission and capability predicate vary.
 *  Every caller keeps its own binds and independent statement. Locks, count
 *  sources, count adapters and the native registry stay untouched, and the
 *  count-record-purchases count source is deliberately not folded in. r11-r33
 *  helpers above are left unchanged. */
export const clockScopedPurchaseExistsSql = async (alias: string, rows: string, id: string, company: string, permission: string, capability: string) =>
  `EXISTS(WITH ${alias}_clock AS MATERIALIZED (SELECT ${packageClockSql} now_ms) SELECT 1 FROM (${rows}) ${alias} CROSS JOIN ${alias}_clock WHERE ${alias}.id=${id} AND ${alias}.company_id=${company} AND ${branchScopeTupleSql(alias)} AND ${await assignmentReadSql(alias, permission)} AND ${capability})`;
/** r36: parameterized executive position source CTE and projection anchor. The
 *  available-stock and stocked-location reads share one byte-identical reservation
 *  CTE and projection through the warehouse scope; only the warehouse projection
 *  rows and the trailing status/scope predicate vary. Every caller keeps its own
 *  binds and independent statement. r11-r35 helpers above are left untouched. */

/** r36: parameterized inventory-movement evidence row projection. The search
 *  and point reads share one byte-identical projection/join anchor; only the
 *  warehouse/product projection rows and the trailing predicate vary. Every
 *  caller keeps its own binds and independent statement. r11-r35 helpers above
 *  are left untouched. */

/** r36: parameterized maintenance-settlement stock source columns. The product
 *  and warehouse source probes share one byte-identical two-column projection;
 *  only the column and table vary. Every caller keeps its own bind shape. The
 *  lot source, locks, count sources/adapters and native registry stay untouched.
 *  r11-r35 helpers above are left unchanged. */

/** r37/r49: the attachment-owner version guards are planned by the native guard
 *  registry (`inventory_guard_attachment_owner_*`); the former table/fragment
 *  helper and its condition literal are retired. The version-step UPDATEs stay
 *  in the attachment owner. r11-r36 helpers above are left unchanged. */
/** r39: parameterized reserved-stock availability SUM. The production joined
 *  projection's reserved-stock and reserved-availability facts share one
 *  byte-identical SQL head; only the reservation alias and WHERE tail vary.
 *  Every consumer keeps its own binds and independent statement. Locks, count
 *  sources/adapters, the clock CTE and native transport stay untouched.
 *  r11-r38 helpers above are left unchanged. */

/** r41: parameterized MATERIALIZED clock-CTE envelope. The five retained
 *  read-tail guards share one byte-identical clock CTE; only the alias varies.
 *  Every caller keeps its own statement, binds and capability/scope tail. Locks,
 *  count sources/adapters, native transport and r11-r40 helpers stay untouched. */
export const clockCteSql = (alias: string) =>
  `${alias} AS MATERIALIZED (SELECT ${packageClockSql} now_ms)`;
/** r42: the POS and PMS package-obligation count-projection heads are
 *  byte-identical; only the trailing projection and scope tail vary. Every
 *  caller keeps its own statement, binds and independent tail. Locks, count
 *  sources/adapters, native transport and r11-r41 helpers stay untouched. */

/** r42: the manufacturing and POS package-obligation explicit count-scope
 *  rows share one byte-identical guard and marker projection; only the marked
 *  row source varies. Every caller supplies its own rows and binds. Locks,
 *  count sources/adapters, native transport and r11-r41 helpers stay untouched. */

/** r43: the four initial-physical-stock evidence readers and the quality
 *  disposal evidence reader all project the same c-alias four-column head.
 *  Each caller supplies the remaining projection/joins verbatim, so every
 *  emitted statement stays byte-identical with its own binds and tail. Locks,
 *  native transport, count adapters and r11-r42 helpers stay untouched. */
export const countEvidenceRowHeadSql = (tail: string) =>
  `SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,${tail}`;

/** r44: all three initial-physical-count SourceImages projections are planned
 *  by the native read registry (`inventory_rd_*_count_source_image`); the
 *  former shared head literal is retired. */
/** r44: the count-file authority scope relation is byte-identical across the
 *  attachment and record purchase reads; only the relation alias varies. */
export const countAuthorityScopeSql = (alias: string) =>
  `(SELECT id,company_id,branch_id,NULL::text department_id FROM inventory_counts) ${alias}`;

/** r45: the completed-transit receipt and loss-approval guards project the
 *  same byte-identical transit-event quantity aggregate; only the event kind
 *  varies. Each caller keeps its own statement and binds. Locks, count
 *  sources/adapters, native transport and r11-r44 helpers stay untouched. */


/** r46: the jsonb_array_elements_text membership fragment is shared by the
 *  attachment lot-image read and the calendar transit read. Only the expression
 *  varies; every caller keeps its own statement, binds and independent rows.
 *  The native command SQL mirror is deliberately left untouched. */


/** r47: the reservations CTE head is shared by the executive metric and
 *  evidence reads; only the literal text is deduplicated and the head carries
 *  zero binds. Every caller keeps its own byte-identical tail, statement and
 *  binds. Locks, native transport, count adapters and r11-r46 helpers stay
 *  untouched. */

/** r47: the positive marked-count EXISTS guard in the manufacturing and POS
 *  package-obligation reads shares one byte-identical literal; only the marked
 *  row source varies and the scope.full prefix stays outside. Every caller
 *  keeps its own statement, binds and tail. */

/** r47: both command-receipt replay probes are now planned by the native read
 *  registry (`inventory_rd_purchase_replay` / `inventory_rd_command_replay`). */

/** r53/lane824: the count-list and paged-list projection heads are planned
 *  by the native read registry (`inventory_rd_count_history_list_*` /
 *  `inventory_rd_count_history_page_*`); the former shared head literal is
 *  retired. Locks, native transport, count sources/adapters and r11-r47
 *  helpers stay untouched. */

/** r54: the three package-obligation stock heads share one byte-identical
 *  projection; only the kind literal varies. Only the SQL text is shared;
 *  every caller keeps its own statement, binds and guard/ORDER tail. */


/** r55: the sales quality-hold and supply transit-cancel purchase guards share
 *  one byte-identical command-receipt record-id head; only the record id varies.
 *  Only the SQL text is shared; every caller keeps its own guard/ORDER tail,
 *  binds and independent statement. Locks, native transport, count
 *  sources/adapters and r11-r54 helpers stay untouched. */


/** r57: the quality-disposal count source's same-product line guard and its
 *  NOT-prefixed cross-product exclusion share one byte-identical, bind-free
 *  EXISTS head; only the closing tail varies. Every caller keeps its own NOT
 *  prefix, tail, binds and independent statement. Locks, native transport,
 *  count sources/adapters and r11-r56 helpers stay untouched. */
export const countLineProductGuardSql = (tail: string) =>
  `EXISTS(SELECT 1 FROM inventory_count_lines line WHERE line.count_id=c.id AND line.product_id${tail}`;

/** r59: the manufacturing and PMS package-obligation stock rows share one
 *  byte-identical, bind-free projection head; only the projection tail, source
 *  scope and statement vary. Every caller keeps its own tail and independent
 *  statement. Locks, native transport, count sources/adapters and r11-r58
 *  helpers stay untouched. */


/** r60: the transfer detail read and the transfer record-purchase source read
 *  share one byte-identical, bind-free projection head; only the projection
 *  tail, parent scope and statement vary. Every caller keeps its own tail,
 *  binds and independent statement. Locks, native transport, count
 *  sources/adapters and r11-r59 helpers stay untouched. */
export const transferDetailHeadSql = 'SELECT d.id,d.company_id,d.source_branch_id,';
