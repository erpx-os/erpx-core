import "server-only";
import contract from './marketing-select-head.json' with {type:'json'};
import {packageClockSql} from '@erpx/commercial-server/public/purchased-capability-sql';
import {marketingSelectHeadSql}from './select-head-sql';

/** Owner-local MATERIALIZED clock CTE body shared by Marketing purchase-scoped
 * reads. `gap` is each caller's exact spacing after MATERIALIZED, so every
 * admitted statement keeps its original text byte for byte.
 * Fam5: the body frame and now_ms suffix live in the native owner contract;
 * the commercial clock value stays the fill input. */
const fill = (template: string, values: Record<string, string>): string =>
  template.replace(/\{([A-Za-z]+)\}/g, (_match, key: string) => values[key] ?? _match);
export const marketingClockBody = (gap: '' | ' '): string => fill(contract.clockBodyFrame, {gap, body: marketingSelectHeadSql(`${packageClockSql}${contract.clockNowMsSuffix}`)});
