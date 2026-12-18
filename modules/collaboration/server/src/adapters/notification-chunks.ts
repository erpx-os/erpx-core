import 'server-only';

/** One already-computed owner scope fragment (predicate + ordered binds).
 * `alternatives`, when present, are builder-authored OR disjuncts of this
 * scope (union semantics, exact binds); the chunked read unions them
 * instead of textually expanding the joined predicate. */
export type NotificationScope = Readonly<{ where: string; args: readonly unknown[]; alternatives?: readonly NotificationScope[]; key?: string }>;

/**
 * Request-shape budgets for one chunked staff-notification plan request.
 * The composition ingress rejects bodies over 32KB
 * (`notification_statement_http.rs` BODY_LIMIT); the predicate text and the
 * serialized binds dominate, so both are bounded independently with head
 * room for the fixed envelope (kind/company/key/now fields).
 */
const NOTIFICATION_PREDICATE_BUDGET = 12000;
const NOTIFICATION_VALUES_BUDGET = 20000;
/** A single scope predicate above this is expanded into OR alternatives
 * (see `expandPredicate`) before chunking. Kept below the ingress body cap
 * with room for binds and the projected native-rows JSON. */
const NOTIFICATION_ALTERNATIVE_BUDGET = 24000;

/** Greedily group ordered scopes so each chunk's joined predicate and
 * serialized binds stay within budget. A single scope larger than the
 * budget stays alone in its chunk (see `expandPredicate` for the
 * within-scope split used before chunking). */
function chunkNotificationScopes(
  scopes: readonly NotificationScope[],
  headValues: readonly unknown[],
  tailValues: readonly unknown[] = [],
  predicateBudget = NOTIFICATION_PREDICATE_BUDGET,
  valuesBudget = NOTIFICATION_VALUES_BUDGET,
): NotificationScope[][] {
  const chunks: NotificationScope[][] = [];
  let current: NotificationScope[] = [];
  let predicateChars = 0;
  const argsOf = (group: readonly NotificationScope[]) => group.flatMap(scope => scope.args);
  for (const scope of scopes) {
    const joined = (scope.key ? scope.key.length + 6 : scope.where.length) + (current.length ? 5 : 0);
    const candidate = [...current, scope];
    const valuesChars = JSON.stringify([...headValues, ...argsOf(candidate), ...tailValues]).length;
    if (current.length && (predicateChars + joined > predicateBudget || valuesChars > valuesBudget)) {
      chunks.push(current);
      current = [scope];
      predicateChars = scope.key ? scope.key.length + 6 : scope.where.length;
    } else {
      current = candidate;
      predicateChars += joined;
    }
  }
  if (current.length) chunks.push(current);
  return chunks;
}

type Segment = Readonly<{ text: string; marks: readonly number[] }>;

function placeholderCount(text: string): number {
  let count = 0;
  let quote: string | null = null;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (quote) {
      if (ch === quote) {
        if (text[i + 1] === quote) i++;
        else quote = null;
      }
      continue;
    }
    if (ch === "'" || ch === '"') quote = ch;
    else if (ch === '?') count++;
  }
  return count;
}

function splitSegment(segment: Segment, parts: string[]): Segment[] {
  const out: Segment[] = [];
  let markIndex = 0;
  for (const part of parts) {
    const count = placeholderCount(part);
    out.push({ text: part, marks: segment.marks.slice(markIndex, markIndex + count) });
    markIndex += count;
  }
  return out;
}

/** Split at top-level (paren depth 0, outside quotes) keyword operators. */
function splitTopLevel(segment: Segment, operator: 'AND' | 'OR'): Segment[] {
  const { text } = segment;
  const parts: string[] = [];
  let depth = 0;
  let quote: string | null = null;
  let start = 0;
  const isWord = (ch: string | undefined) => ch !== undefined && /[A-Za-z0-9_]/.test(ch);
  let caseDepth = 0;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (quote) {
      if (ch === quote) {
        if (text[i + 1] === quote) i++;
        else quote = null;
      }
      continue;
    }
    if (ch === "'" || ch === '"') { quote = ch; continue; }
    if (ch === '(') depth++;
    else if (ch === ')') depth--;
    else if ((ch === 'C' || ch === 'c') && text.slice(i, i + 4).toUpperCase() === 'CASE' && !isWord(text[i - 1]) && !isWord(text[i + 4])) caseDepth++;
    else if ((ch === 'E' || ch === 'e') && text.slice(i, i + 3).toUpperCase() === 'END' && !isWord(text[i - 1]) && !isWord(text[i + 3])) caseDepth = Math.max(0, caseDepth - 1);
    else if (depth === 0 && caseDepth === 0 && (text[i] === 'O' || text[i] === 'o' || text[i] === 'A' || text[i] === 'a')) {
      const word = text.slice(i, i + operator.length);
      if (word.toUpperCase() === operator && !isWord(text[i - 1]) && !isWord(text[i + operator.length])) {
        parts.push(text.slice(start, i));
        i += operator.length - 1;
        start = i + 1;
      }
    }
  }
  if (parts.length === 0) return [segment];
  parts.push(text.slice(start));
  return splitSegment(segment, parts);
}

function unwrapSegment(segment: Segment): Segment | null {
  const text = segment.text.trim();
  if (!text.startsWith('(') || !text.endsWith(')')) return null;
  let depth = 0;
  let quote: string | null = null;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (quote) {
      if (ch === quote) {
        if (text[i + 1] === quote) i++;
        else quote = null;
      }
      continue;
    }
    if (ch === "'" || ch === '"') quote = ch;
    else if (ch === '(') depth++;
    else if (ch === ')') {
      depth--;
      if (depth === 0 && i < text.length - 1) return null;
    }
  }
  if (depth !== 0) return null;
  const inner = text.slice(1, -1);
  return { text: inner, marks: segment.marks.slice(0, placeholderCount(inner)) };
}

function joinSegments(segments: readonly Segment[], operator: string): Segment {
  return { text: segments.map(s => s.text).join(operator), marks: segments.flatMap(s => [...s.marks]) };
}

/** Expand one CASE at depth 0 over alternatives of its ELSE branch:
 * `CASE WHEN c THEN t ELSE e END` with e ≡ e1 ∨ e2 expands to
 * `(CASE WHEN c THEN t ELSE e1 END) OR (CASE WHEN c THEN t ELSE e2 END)`,
 * which is equivalent for every row (both branches share c/t). */
function splitCase(segment: Segment): { head: Segment; elseBranch: Segment; tail: Segment } | null {
  const text = segment.text;
  const upper = text.toUpperCase();
  const caseAt = upper.indexOf('CASE');
  if (caseAt < 0 || !upper.endsWith('END')) return null;
  // Locate WHEN/THEN/ELSE at CASE depth 1 (outside quotes/parens).
  let depth = 0;
  let quote: string | null = null;
  let nested = 0;
  const marks: Record<string, number> = {};
  let whenAt = -1, thenAt = -1, elseAt = -1;
  const isWord = (ch: string | undefined) => ch !== undefined && /[A-Za-z0-9_]/.test(ch);
  for (let i = caseAt; i < text.length; i++) {
    const ch = text[i];
    if (quote) {
      if (ch === quote) {
        if (text[i + 1] === quote) i++;
        else quote = null;
      }
      continue;
    }
    if (ch === "'" || ch === '"') { quote = ch; continue; }
    if (ch === '(') { depth++; continue; }
    if (ch === ')') { depth--; continue; }
    if (depth !== 0) continue;
    const wordAt = (word: string) => upper.startsWith(word, i) && !isWord(text[i - 1]) && !isWord(text[i + word.length]);
    if (wordAt('CASE')) nested++;
    else if (wordAt('END')) { nested--; if (nested === 0) break; }
    else if (nested === 1) {
      if (whenAt < 0 && wordAt('WHEN')) whenAt = i;
      else if (whenAt >= 0 && thenAt < 0 && wordAt('THEN')) thenAt = i;
      else if (thenAt >= 0 && elseAt < 0 && wordAt('ELSE')) elseAt = i;
    }
  }
  if (whenAt < 0 || thenAt < 0 || elseAt < 0) return null;
  const headText = text.slice(0, elseAt);
  const elseText = text.slice(elseAt + 4, text.length - 3);
  const q = (s: string) => placeholderCount(s);
  const headQ = q(headText), elseQ = q(elseText);
  void marks;
  const head: Segment = { text: headText, marks: segment.marks.slice(0, headQ) };
  const elseBranch: Segment = { text: elseText, marks: segment.marks.slice(headQ, headQ + elseQ) };
  const tail: Segment = { text: text.slice(text.length - 3), marks: segment.marks.slice(headQ + elseQ) };
  return { head, elseBranch, tail };
}

const MAX_ALTERNATIVES = 32;

function expandSegment(segment: Segment, budget: number, depth: number): Segment[] {
  if (segment.text.length <= budget || depth > 8) return [segment];
  const unwrapped = unwrapSegment(segment);
  if (unwrapped) {
    const alts = expandSegment(unwrapped, budget, depth + 1);
    if (alts.length > 1) return alts.map(alt => ({ text: `(${alt.text})`, marks: alt.marks }));
  }
  const orParts = splitTopLevel(segment, 'OR');
  if (orParts.length > 1) {
    const expanded = orParts.flatMap(part => expandSegment(part, budget, depth + 1));
    return expanded.length <= MAX_ALTERNATIVES ? expanded : [segment];
  }
  const andParts = splitTopLevel(segment, 'AND');
  if (andParts.length > 1) {
    for (let i = 0; i < andParts.length; i++) {
      const left = joinSegments(andParts.slice(0, i + 1), ' AND ');
      const right = joinSegments(andParts.slice(i + 1), ' AND ');
      for (const [fixed, movable, swapped] of [[left, right, false], [right, left, true]] as const) {
        const alts = expandSegment(movable, budget, depth + 1);
        if (alts.length > 1) {
          const combined = alts.map(alt => joinSegments(swapped ? [alt, fixed] : [fixed, alt], ' AND '));
          const expanded = combined.flatMap(part => expandSegment(part, budget, depth + 1));
          return expanded.length <= MAX_ALTERNATIVES ? expanded : [segment];
        }
      }
    }
  }
  const caseParts = splitCase(segment);
  if (caseParts) {
    const elseBudget = Math.max(1, budget - caseParts.head.text.length - caseParts.tail.text.length - 4);
    const elseAlts = expandSegment(caseParts.elseBranch, elseBudget, depth + 1);
    if (elseAlts.length > 1) {
      const combined = elseAlts.map(alt => joinSegments([caseParts.head, alt, caseParts.tail], ' '));
      const expanded = combined.flatMap(part => expandSegment(part, budget, depth + 1));
      return expanded.length <= MAX_ALTERNATIVES ? expanded : [segment];
    }
  }
  return [segment];
}

/** Expand one oversized scope predicate into equivalent OR alternatives,
 * each carrying only its own binds (tracked by placeholder order).
 * Unioning the alternatives reproduces the original predicate exactly. */
function expandNotificationScope(scope: NotificationScope, budget = NOTIFICATION_ALTERNATIVE_BUDGET): NotificationScope[] {
  if (scope.key) return [scope];
  if (scope.alternatives?.length) return [...scope.alternatives];
  if (scope.where.length <= budget) return [scope];
  const marks = scope.args.map((_, index) => index);
  const alternatives = expandSegment({ text: scope.where, marks }, budget, 0);
  if (alternatives.length < 2) return [scope];
  return alternatives.map(alt => ({ where: alt.text, args: alt.marks.map(index => scope.args[index]) }));
}

type NotificationOrder = 'list' | 'page-desc' | 'page-asc' | 'inbox-desc';

function compareRows(order: NotificationOrder, a: Record<string, unknown>, b: Record<string, unknown>): number {
  const by = (x: unknown, y: unknown) => {
    const nx = typeof x === 'number' ? x : (/^-?\d+$/.test(String(x)) ? Number(x) : NaN);
    const ny = typeof y === 'number' ? y : (/^-?\d+$/.test(String(y)) ? Number(y) : NaN);
    if (Number.isSafeInteger(nx) && Number.isSafeInteger(ny)) return nx < ny ? -1 : nx > ny ? 1 : 0;
    return String(x) < String(y) ? -1 : String(x) > String(y) ? 1 : 0;
  };
  if (order === 'list') return by(b.created_at, a.created_at) || by(a.id, b.id);
  if (order === 'inbox-desc') return by(b.delivered_at, a.delivered_at) || by(b.id, a.id);
  if (order === 'page-desc') return by(b.page_key, a.page_key) || by(b.id, a.id);
  return by(a.page_key, b.page_key) || by(a.id, b.id);
}

/**
 * Execute the staff-notification owner statement per scope chunk (and per
 * predicate alternative for oversized scopes) and merge exactly.
 *
 * Semantics contract (composition caller loop): the caller supplies the
 * ordered scope fragments exactly as the unsplit read composed them; this
 * helper runs the identical registered statement per chunk with only that
 * chunk's predicates/binds (head/tail binds unchanged), then keeps rows
 * present in EVERY chunk, in first-chunk order. That is exactly the unsplit
 * `AND` of all predicates: legacy rows survive iff they pass every chunk,
 * and native rows (the unfiltered UNION branch) appear in every chunk.
 * Each chunk read is ordered and limited exactly like the unsplit read, and
 * is a superset of the unsplit result, so intersecting preserves the
 * original ordering and the global limit (a row in the unsplit top-N ranks
 * no worse than N in every chunk superset). Oversized single scopes are
 * first expanded into OR alternatives (`expandNotificationScope`); the
 * per-alternative intersections are unioned and re-sorted with `order`.
 */
/**
 * Document kinds an alternative predicate can pass, derived from its text.
 * Only *mandatory* kind constraints count: an exact
 * `record_type='x'` / `<alias>.source_type IN (...)` at the top of the
 * predicate, a top-level conjunct carrying one (possibly nested in a
 * parenthesised AND group), or a top-level disjunction whose every
 * disjunct carries one (union). Anything else — pass-through
 * `NOT IN (...)`, leading `NOT (...)`, CASE expressions, kind literals
 * inside subqueries, or mixed ORs — returns `undefined` (always run),
 * so pruning can only skip alternatives that provably cannot match any
 * candidate row kind.
 */
function alternativeKinds(where: string): string[] | undefined {
  const mandatory = (expr: string): string[] | undefined => {
    let segment: Segment = { text: expr.trim(), marks: [] };
    for (;;) {
      const unwrapped = unwrapSegment(segment);
      if (!unwrapped) break;
      segment = unwrapped;
    }
    const text = segment.text.trim();
    if (!text || /^NOT\b/i.test(text)) return undefined;
    const orParts = splitTopLevel(segment, 'OR');
    if (orParts.length > 1) {
      const union = new Set<string>();
      for (const part of orParts) {
        const kinds = mandatory(part.text);
        if (!kinds) return undefined;
        kinds.forEach(kind => union.add(kind));
      }
      return [...union];
    }
    const andParts = splitTopLevel(segment, 'AND');
    if (andParts.length > 1) {
      let intersection: Set<string> | undefined;
      for (const part of andParts) {
        const kinds = mandatory(part.text);
        if (!kinds) continue;
        intersection = intersection
          ? new Set([...intersection].filter(kind => kinds.includes(kind)))
          : new Set(kinds);
        if (!intersection.size) return undefined;
      }
      return intersection ? [...intersection] : undefined;
    }
    const equality = text.match(/^(?:[\w]+\.)?(?:record_type|source_type)\s*=\s*'([^']+)'$/i);
    if (equality) return [equality[1]];
    const list = text.match(/^(?:[\w]+\.)?(?:record_type|source_type)\s+IN\s*\(([^)]*)\)$/i);
    if (list) {
      const kinds = [...list[1].matchAll(/'([^']+)'/g)].map(match => match[1]);
      const rest = list[1].replace(/'[^']*'/g, '').replace(/[,\s]/g, '');
      return kinds.length && !rest ? kinds : undefined;
    }
    return undefined;
  };
  const kinds = mandatory(where);
  return kinds?.length ? kinds : undefined;
}

/** Record kinds carried by the native-row projection JSON (head bind 0). */
function headKinds(headValues: readonly unknown[]): Set<string> | undefined {
  const first = headValues[0];
  if (typeof first !== 'string' || !first.startsWith('[')) return undefined;
  try {
    const parsed = JSON.parse(first) as Array<Record<string, unknown>>;
    if (!Array.isArray(parsed)) return undefined;
    const kinds = new Set<string>();
    for (const row of parsed) {
      for (const key of ['record_type', 'source_type', 'kind']) {
        const value = row?.[key];
        if (typeof value === 'string') kinds.add(value);
      }
    }
    return kinds;
  } catch {
    return undefined;
  }
}

export async function notificationChunkedRead<T extends { id: string }>(
  read: (predicate: string, args: readonly unknown[]) => Promise<readonly T[]>,
  scopes: readonly NotificationScope[],
  headValues: readonly unknown[],
  tailValues: readonly unknown[] = [],
  order: NotificationOrder = 'list',
): Promise<T[]> {
  const expanded = scopes.map(scope => expandNotificationScope(scope));
  const comboCount = expanded.reduce((total, alts) => total * alts.length, 1);
  if (comboCount > 64) {
    // Per-scope isolation: a row passes a scope iff it appears in the union
    // of that scope's alternative reads (each read carries only that
    // alternative's predicate/binds, so it is a superset of the full read
    // under the same ordering/limit). Intersecting the per-scope unions
    // equals the unsplit AND with Σ alternatives reads instead of Π combos.
    // Scopes run cheapest-first; once a candidate set exists, alternatives
    // whose document kinds (derived from their predicate text) are disjoint
    // from the kinds present in the candidates (plus native-row kinds from
    // the head JSON) are skipped — candidates always remain a superset of
    // the final result, so pruning cannot drop a surviving row. TRUE-only
    // scopes contribute nothing and are skipped outright.
    const ordered = expanded
      .map(alternatives => ({ alternatives }))
      .sort((a, b) => a.alternatives.length - b.alternatives.length);
    let candidates: Map<string, T> | undefined;
    let presentKinds: Set<string> | undefined;
    const nativeKinds = headKinds(headValues);
    for (const { alternatives } of ordered) {
      if (alternatives.every(alt => alt.where.trim() === 'TRUE' || alt.where.trim() === '(TRUE)')) continue;
      const relevant = candidates === undefined
        ? alternatives
        : alternatives.filter(alt => {
            const kinds = alternativeKinds(alt.where);
            return !kinds || !presentKinds || kinds.some(kind => presentKinds!.has(kind));
          });
      const union = new Map<string, T>();
      for (const alt of relevant) {
        const rows = await read(alt.key ? `keys:${alt.key}` : alt.where, [...headValues, ...alt.args, ...tailValues]);
        for (const row of rows) if (!union.has(row.id)) union.set(row.id, row);
      }
      candidates = candidates === undefined
        ? union
        : new Map([...candidates].filter(([id]) => union.has(id)));
      if (!candidates.size) return [];
      presentKinds = new Set(nativeKinds ?? []);
      for (const row of candidates.values()) {
        // Collect every kind-shaped field (staff rows carry record_type,
        // inbox rows source_type); a superset of present kinds can only
        // reduce pruning, never cause a wrong skip.
        for (const key of ['record_type', 'source_type', 'kind']) {
          const kind = (row as Record<string, unknown>)[key];
          if (typeof kind === 'string') presentKinds.add(kind);
        }
      }
    }
    return [...(candidates?.values() ?? [])]
      .sort((a, b) => compareRows(order, a as Record<string, unknown>, b as Record<string, unknown>));
  }
  const combos: NotificationScope[][] = [[]];
  for (const alternatives of expanded) {
    const next: NotificationScope[][] = [];
    for (const combo of combos) for (const alt of alternatives) next.push([...combo, alt]);
    if (next.length > 1024) return notificationChunkedReadUnsplit(read, scopes, headValues, tailValues);
    combos.length = 0;
    combos.push(...next);
  }
  const union = new Map<string, T>();
  for (const combo of combos) {
    const rows = await notificationChunkedIntersect(read, combo, headValues, tailValues);
    for (const row of rows) if (!union.has(row.id)) union.set(row.id, row);
  }
  return [...union.values()].sort((a, b) => compareRows(order, a as Record<string, unknown>, b as Record<string, unknown>));
}

async function notificationChunkedIntersect<T extends { id: string }>(
  read: (predicate: string, args: readonly unknown[]) => Promise<readonly T[]>,
  scopes: readonly NotificationScope[],
  headValues: readonly unknown[],
  tailValues: readonly unknown[],
): Promise<T[]> {
  const chunks = chunkNotificationScopes(scopes, headValues, tailValues);
  if (!chunks.length) return [];
  let merged: readonly T[] | undefined;
  for (const chunk of chunks) {
const rows = await read(chunk.every(scope => scope.key) ? `keys:${chunk.map(scope => scope.key).join(',')}` : chunk.map(scope => scope.where).join(' AND '), [...headValues, ...chunk.flatMap(scope => scope.args), ...tailValues]);
    if (merged === undefined) {
      merged = rows;
    } else {
      const ids = new Set(rows.map(row => row.id));
      merged = merged.filter(row => ids.has(row.id));
    }
    if (!merged.length) break;
  }
  return [...(merged ?? [])];
}

async function notificationChunkedReadUnsplit<T extends { id: string }>(
  read: (predicate: string, args: readonly unknown[]) => Promise<readonly T[]>,
  scopes: readonly NotificationScope[],
  headValues: readonly unknown[],
  tailValues: readonly unknown[],
): Promise<T[]> {
  return notificationChunkedIntersect(read, scopes, headValues, tailValues);
}
