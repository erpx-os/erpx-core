/** Owner-local byte-identical read SQL shared across Learning adapters. A single
 * text source keeps equivalent actor-scope, clock and course-image fragments
 * from drifting apart. */
import {packageClockSql} from "@erpx/commercial-server/public/purchased-capability-sql";
import {assignmentReadSql} from "@erpx/identity-access-server/public/record-source-authority";
import contract from './learning-native-sources.json' with {type:'json'};

/** Substitute only the closed owner-controlled tokens in a native contract
 * template; a template that lost one of its tokens fails closed. */
const fill = (template: string, values: Record<string, string>) => {
  let rendered = template;
  for (const [name, value] of Object.entries(values)) {
    const token = `{${name}}`;
    if (!rendered.includes(token)) throw new Error('LEARNING_NATIVE_SOURCES_CONTRACT_INVALID');
    rendered = rendered.split(token).join(value);
  }
  return rendered;
};


/** r15 — assignment-child image frame. The three nested child reads of the
 * attachment image share the same subquery framing; only the aggregate, source
 * and separator vary. Binds stay at the caller so each rendered frame keeps its
 * exact pre-dedupe bytes.
 * r25 — the clock probe and the actor-scope EXISTS head are the same frame
 * with empty source and separator (the frame paren serves as the MATERIALIZED
 * / EXISTS paren), so this renderer now owns the file's only query head. */
const imageChildFrame = (aggregate: string, source: string, separator = ' ') =>
  `(SELECT ${aggregate}${separator}${source})`;


/** r16 — scope row. The actor-scope, source-record and settlement-scope rows
 * share the same parenthesized column list; only the columns vary. Binds stay
 * with the callers, so every rendered row keeps its exact pre-dedupe bytes.
 * r23 — that frame is exactly the r15 imageChildFrame head with empty source
 * and separator; its one query head now lives in that owner-local renderer. */
const scopeRow = (columns: string) => imageChildFrame(columns, '', '');


const clockProbe = `MATERIALIZED ${imageChildFrame(`${packageClockSql} now_ms`, '', '')}`;

/** The Learning source-union rows are emitted byte-identically by every ownership
 * probe; the exact union and its probe head now live in the native owner
 * contract, so no statement byte remains in TypeScript. */
const learningNativeSources=contract.nativeSources;

/** Native-source existence probe, parameterized only by the source alias; every
 * caller renders the same SQL bytes with its own alias. */
export const nativeSourceProbe = (alias: string) =>
  fill(contract.nativeSourceProbe, {nativeSources: learningNativeSources, alias});


/** r7 — actor-scope existence probe. The spacing parameter preserves the two
 * byte-identical renderings already emitted by the read tail. */
export const actorScopeExistsProbe = (columns: string, spacing = '') => `EXISTS${imageChildFrame(`1 FROM${spacing}${scopeRow(columns)}${spacing}learning_actor_scope WHERE ${assignmentReadSql('learning_actor_scope','records.read')}`, '', '')}`;




/** r13 — clocked source CTE head. The three clocked read sites share the same
 * WITH frame; only the clock alias and the MATERIALIZED spacing vary. clockProbe
 * remains the single byte source for the clock body. */
export const clockedSourceCte = (alias: string, separator = ' ') =>
  `WITH ${alias} AS ${clockProbe.replace('MATERIALIZED (', `MATERIALIZED${separator}(`)}`;


