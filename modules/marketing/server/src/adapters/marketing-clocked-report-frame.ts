import 'server-only';
import contract from './marketing-select-head.json' with {type:'json'};
import {marketingClockBody} from './materialized-clock-body-sql';
import {marketingSelectHeadSql} from './select-head-sql';

/** Owner-local MATERIALIZED clocked report frame shared by Marketing's
 * purchase-scoped report readers. Callers pass their exact clock alias, gap,
 * projection, source and row alias; the single admitted head keeps every
 * statement byte-identical while the tail (scope, authority, PMS touch and
 * EXISTS wrapper) stays at the call site.
 * Fam5: the frame prefix and tail live in the native owner contract; this
 * module fills clock, body, source and alias slots only. */
const fill = (template: string, values: Record<string, string>): string =>
  template.replace(/\{([A-Za-z]+)\}/g, (_match, key: string) => values[key] ?? _match);
export const marketingClockedReportFrameSql = (
  clock: string,
  gap: '' | ' ',
  projection: string,
  source: string,
  alias: string,
): string => `${fill(contract.clockedReportFramePrefix, {clock, body: marketingClockBody(gap)})}${marketingSelectHeadSql(projection, fill(contract.clockedReportFrameTail, {source, alias, clock}))}`;
