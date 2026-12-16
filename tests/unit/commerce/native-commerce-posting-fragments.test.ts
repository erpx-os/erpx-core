import { createServer, type Server } from 'node:http';
import { readFile } from 'node:fs/promises';
import { afterAll, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import {
  commerceBuiltStamp,
  commerceRolloutHead,
  isCommerceEngScheduledFragment,
  isCommerceProdScheduledFragment,
} from '../../../modules/commerce/server/src/adapters/native-commerce-read';

// Family-26: the scheduled-fragment contract texts are Rust-owned
// (`commerce_rd_scheduled_feature_*` kinds in native_commerce_read_sql.rs)
// and planned once through the owner command-plan route. This mock serves
// the exact fragment oracles per kind; the byte pins below tie them to the
// Rust consts, and the bridge test pins zero fragment literals in TS.
const FRAGMENTS: Record<string, string> = {
  commerce_rd_scheduled_feature_exists_head:
    "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id={company} AND f.module_id='{module}' AND ",
  commerce_rd_scheduled_feature_eng_prefix: '(SELECT (',
  commerce_rd_scheduled_feature_eng_tail:
    'FROM (SELECT {company}::text company_id) engineering_subject)',
  commerce_rd_scheduled_feature_prod_tail: 'AND FALSE)) END))',
};

const server: Server = createServer((req, res) => {
  const chunks: Buffer[] = [];
  req.on('data', chunk => chunks.push(Buffer.from(chunk)));
  req.on('end', () => {
    const kind = (JSON.parse(Buffer.concat(chunks).toString('utf8') || '{}') as { kind?: string }).kind ?? '';
    const sql = FRAGMENTS[kind];
    if (sql === undefined) {
      res.writeHead(400, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ error: { code: 'UNKNOWN_KIND', message: 'unknown kind' } }));
      return;
    }
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify({ data: { statements: [{ sql, values: [] }] } }));
  });
});
await new Promise<void>(resolve => server.listen(0, '127.0.0.1', resolve));
const address = server.address();
if (!address || typeof address === 'string') throw new Error('no listener');
process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = JSON.stringify({
  privateBaseUrl: `http://127.0.0.1:${address.port}`,
  host: 'acme.example.com',
  holdingSlug: 'acme',
  origin: 'https://acme.example.com',
  timeoutMs: 1000,
});
afterAll(() => server.close());

const rust = await readFile(
  new URL('../../../modules/commerce/server/src/adapters/native_commerce_read_sql.rs', import.meta.url),
  'utf8',
);
const bridge = await readFile(
  new URL('../../../modules/commerce/server/src/adapters/native-commerce-read.ts', import.meta.url),
  'utf8',
);
const rustContract = (name: string) => {
  const match = rust.match(new RegExp(`pub const ${name}: &str =\\s*"([^"]*)";`));
  if (!match) throw new Error(`MISSING_RUST_SCHEDULED_CONTRACT:${name}`);
  return match[1]!;
};

const head = await commerceRolloutHead('posting_entry_scope.company_id', 'procurement');
const prodFragment = `${head}(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))`;
const builtFragment = `${head}(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release WHERE release.software_version='release-abc123') ELSE FALSE END))`;
const engFragment = `(SELECT (${head}(CASE WHEN f.module_id='legal' THEN TRUE ELSE FALSE END)) OR EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.enabled)) FROM (SELECT posting_entry_scope.company_id::text company_id) engineering_subject)`;

describe('native Commerce posting scheduled-fragment contract', () => {
  it('shares byte-identical heads and tails with the Rust registry', () => {
    expect(rustContract('COMMERCE_SCHEDULED_FEATURE_EXISTS_HEAD')).toBe(
      "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id={company} AND f.module_id='{module}' AND ",
    );
    expect(rustContract('COMMERCE_SCHEDULED_FEATURE_ENG_PREFIX')).toBe('(SELECT (');
    expect(rustContract('COMMERCE_SCHEDULED_FEATURE_ENG_TAIL')).toBe(
      'FROM (SELECT {company}::text company_id) engineering_subject)',
    );
    expect(rustContract('COMMERCE_SCHEDULED_FEATURE_PROD_TAIL')).toBe('AND FALSE)) END))');
    for (const kind of Object.keys(FRAGMENTS)) {
      expect(rust).toContain(`"${kind}"`);
      expect(bridge).toContain(`'${kind}'`);
    }
    expect(bridge).not.toMatch(/SELECT/);
  });

  it('fills rollout heads for both posting scopes without re-substitution', async () => {
    expect(await commerceRolloutHead('posting_entry_scope.company_id', 'finance')).toBe(
      "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=posting_entry_scope.company_id AND f.module_id='finance' AND ",
    );
    expect(await commerceRolloutHead('entry_scope.company_id', 'inventory')).toContain("f.company_id=entry_scope.company_id AND f.module_id='inventory'");
    expect(await commerceRolloutHead('{module}', 'finance')).toContain('f.company_id={module} AND');
  });

  it('accepts only the exact production unbuilt shape', async () => {
    expect(await isCommerceProdScheduledFragment(prodFragment, head)).toBe(true);
    // Tampered head, acceptance segment, engineering segment, missing tail,
    // and a second rollout occurrence all fail closed.
    expect(await isCommerceProdScheduledFragment(`x${prodFragment}`, head)).toBe(false);
    expect(await isCommerceProdScheduledFragment(`${prodFragment} OR TRUE`, head)).toBe(false);
    expect(await isCommerceProdScheduledFragment(builtFragment, head)).toBe(false);
    expect(await isCommerceProdScheduledFragment(`${prodFragment} FROM company_feature_rollouts`, head)).toBe(false);
    expect(await isCommerceProdScheduledFragment(prodFragment.replace('posting_entry_scope.company_id', 'other.company_id'), head)).toBe(false);
  });

  it('extracts the built stamp only from the exact stamped shape', async () => {
    expect(commerceBuiltStamp(builtFragment, head)).toBe('release-abc123');
    expect(commerceBuiltStamp(prodFragment, head)).toBeUndefined();
    expect(commerceBuiltStamp(builtFragment.replace('release-abc123', 'unbuilt'), head)).toBeUndefined();
    expect(commerceBuiltStamp(`${builtFragment} EXISTS(SELECT 1 FROM engineering_verification_contexts)`, head)).toBeUndefined();
    expect(commerceBuiltStamp(builtFragment, await commerceRolloutHead('posting_entry_scope.company_id', 'finance'))).toBeUndefined();
  });

  it('accepts only the exact engineering wrap for the posting scope', async () => {
    expect(await isCommerceEngScheduledFragment(engFragment, 'posting_entry_scope.company_id')).toBe(true);
    // FALSE-accepted segment (non-release module) still validates.
    const falseEng = `(SELECT (FALSE OR EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.enabled)) FROM (SELECT entry_scope.company_id::text company_id) engineering_subject)`;
    expect(await isCommerceEngScheduledFragment(falseEng, 'entry_scope.company_id')).toBe(true);
    expect(await isCommerceEngScheduledFragment(engFragment, 'entry_scope.company_id')).toBe(false);
    expect(await isCommerceEngScheduledFragment(engFragment.replace('engineering_verification_contexts', 'other_contexts'), 'posting_entry_scope.company_id')).toBe(false);
    expect(await isCommerceEngScheduledFragment(` ${engFragment}`, 'posting_entry_scope.company_id')).toBe(false);
  });
});
