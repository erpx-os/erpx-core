import 'server-only';
import contract from './marketing-select-head.json' with {type:'json'};

/** Owner-local Marketing head renderer (r46; contract form W566). The
 * module-membership probes and the public-form image point reads share one
 * byte-identical selection head; each caller supplies only its own
 * closed-variant head and tail fragments, and every admitted pair emits
 * its original statement byte for byte. The exact head bytes live in the
 * native owner contract (`marketing-select-head.json`, bound into Rust
 * with `include_str!`); this module only substitutes the head and tail
 * tokens and fails closed on a missing or duplicated token. Text only —
 * binds, ORDER and FOR UPDATE/FOR SHARE tails stay at the call sites.
 * Native ports, the protected r38/r40/r45 heads and settlement statements
 * are outside this family. */
const fill = (head: string, tail: string): string => {
  const parts = contract.selectHead.split('{head}');
  const tailParts = parts[1]?.split('{tail}') ?? [];
  if (parts.length !== 2 || tailParts.length !== 2)
    throw new Error('MARKETING_HEAD_CONTRACT_INVALID');
  return `${parts[0]}${head}${tailParts[0]}${tail}${tailParts[1]}`;
};

export const marketingSelectHeadSql = (head: string, tail = ''): string =>
  fill(head, tail);
