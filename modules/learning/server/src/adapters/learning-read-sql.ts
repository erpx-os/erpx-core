/** Owner-local read fragments shared across Learning adapters. Every byte
 * now lives in the native owner contract (`learning-native-sources.json`,
 * bound into Rust with `include_str!`); this module only substitutes the
 * closed owner-controlled tokens and fails closed on a missing token. */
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

/** The Learning source-union rows are emitted byte-identically by every ownership
 * probe; the exact union and its probe head live in the native owner contract. */
const learningNativeSources=contract.nativeSources;

/** Native-source existence probe, parameterized only by the source alias; every
 * caller renders the same SQL bytes with its own alias. */
export const nativeSourceProbe = (alias: string) =>
  fill(contract.nativeSourceProbe, {nativeSources: learningNativeSources, alias});

/** Actor-scope existence probe. The spacing parameter preserves the two
 * byte-identical renderings already emitted by the read tail. */
export const actorScopeExistsProbe = (columns: string, spacing = '') =>
  fill(contract.actorScopeExistsProbe, {spacing, columns, assignmentReadSql: assignmentReadSql('learning_actor_scope','records.read')});

/** Clocked source CTE head. The clock body stays the single byte source in
 * the native contract; only the clock alias and the MATERIALIZED spacing vary. */
const clockProbe = fill(contract.clockProbe, {clockSql: packageClockSql});

export const clockedSourceCte = (alias: string, separator = ' ') =>
  `WITH ${alias} AS ${clockProbe.replace('MATERIALIZED (', `MATERIALIZED${separator}(`)}`;
