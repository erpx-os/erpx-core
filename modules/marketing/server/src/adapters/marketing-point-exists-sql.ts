import 'server-only';
import contract from './marketing-select-head.json' with {type:'json'};
import { marketingSelectHeadSql } from './select-head-sql';

/** Owner-local point-existence head (r44, delegated in r66). The two admitted
 * Marketing probes share one byte-identical point-existence head: a caller
 * passes an owner-owned source fragment and its fixed WHERE tail, plus the
 * admitted FROM gap. The selection head is the registered owner head, so each
 * probe emits its original statement byte for byte and keeps its bind order;
 * no caller-authored SQL crosses this boundary. FOR SHARE locks,
 * command_receipts settlement and native read ports stay untouched.
 * Fam5: the point-existence tail lives in the native owner contract; this
 * module fills gap, source and where slots only. */
const fill = (template: string, values: Record<string, string>): string =>
  template.replace(/\{([A-Za-z]+)\}/g, (_match, key: string) => values[key] ?? _match);
export const marketingPointExistsSql = (
  source: string,
  where: string,
  gap: '' | ' ' = ' ',
): string => marketingSelectHeadSql('1', fill(contract.pointExistsTail, {gap, source, where}));
