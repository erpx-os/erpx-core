import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// DRAFT (r54w02 lane file; supersedes the r51w11 route-gone draft for
// the Phase P rows — lands at
// tests/unit/legal/native-legal-route-gone.test.ts in the deletion
// commit, with suite id legal.native-legal-route-gone.unit per r51w11
// SUITE-ENTRY.json). Fails pre-land by construction where noted:
//  - "P1-PROBE" describes pass as soon as the 9 Phase P pins land
//    (667 -> 676 holdingPaths; 30 -> 39 legal pins), well before deletion.
//  - "route gone" describes pass only in the deletion commit.
// Lead may split the P1-PROBE describes into a separate early suite.
//
// Covers register entry routes[138]
// (/api/v1/holdings/{holdingSlug}/legal/{...path}, lane L09).
// r51w11 draft pinned only the 30 C3 rows and said: "Lead: extend PINS
// with every waiver-clearing pin in the same commit". This draft adds
// the 9 Phase P pins: probe-clear rule-impact + ocr/verify, and the
// shape-migration records/commands/native-command/trust/retention.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const gone = [
  'modules/legal/ui/src/routes/api/v1/holdings/[holdingSlug]/legal/[[...path]]/route.ts',
  'apps/legal/src/app/api/v1/holdings/[holdingSlug]/legal/[[...path]]/route.ts',
  'modules/legal/ui/src/lib/native-legal.ts',
];

// The 30 r50w04 C3 rows (25 auxiliary GETs + processing GET +
// 3 release-acceptance POSTs + document download GET).
const C3_PINS: Array<{ method: string; path: string }> = [
  { method: 'GET', path: 'legal/workspace' },
  { method: 'GET', path: 'legal/reports' },
  { method: 'GET', path: 'legal/trust' },
  { method: 'GET', path: 'legal/runtime-health' },
  { method: 'GET', path: 'legal/release-acceptance' },
  { method: 'GET', path: 'legal/people' },
  { method: 'GET', path: 'legal/views' },
  { method: 'GET', path: 'legal/laws' },
  { method: 'GET', path: 'legal/knowledge' },
  { method: 'GET', path: 'legal/citations' },
  { method: 'GET', path: 'legal/retention' },
  { method: 'GET', path: 'legal/governance' },
  { method: 'GET', path: 'legal/retention/{id}' },
  { method: 'GET', path: 'legal/governance/{id}' },
  { method: 'GET', path: 'legal/law-citations/{id}' },
  { method: 'GET', path: 'legal/citations/{id}' },
  { method: 'GET', path: 'legal/references/{id}' },
  { method: 'GET', path: 'legal/inspection-source/{id}' },
  { method: 'GET', path: 'legal/ai/{id}' },
  { method: 'GET', path: 'legal/approval/{id}' },
  { method: 'GET', path: 'legal/features/{id}' },
  { method: 'GET', path: 'legal/export/{kind}' },
  { method: 'GET', path: 'legal/evidence/{id}' },
  { method: 'GET', path: 'legal/hold-preview/{id}' },
  { method: 'GET', path: 'legal/items/{id}/executed-copies' },
  { method: 'GET', path: 'legal/processing/{id}' },
  { method: 'POST', path: 'legal/release-acceptance' },
  { method: 'POST', path: 'legal/release-acceptance/{id}/review' },
  { method: 'POST', path: 'legal/release-acceptance/{id}/revoke' },
  { method: 'GET', path: 'legal/documents/{id}' },
];

// Phase P (r53w03, re-anchored r54w02 at 5e7751f4f5): paste order is
// the order asserted here. First 3 are probe-clear; last 6 are
// shape-migration (Rust URL form only — never the bare browser form).
const PHASE_P_PINS: Array<{ method: string; path: string }> = [
  { method: 'GET', path: 'legal/rule-impact/{id}' },
  { method: 'POST', path: 'legal/documents/{id}/ocr' },
  { method: 'POST', path: 'legal/documents/{id}/verify' },
  { method: 'GET', path: 'legal/records' },
  { method: 'GET', path: 'legal/records/{id}' },
  { method: 'POST', path: 'legal/commands' },
  { method: 'POST', path: 'legal/native-command' },
  { method: 'POST', path: 'legal/trust/commands' },
  { method: 'POST', path: 'legal/retention/commands' },
];
const PINS = [...C3_PINS, ...PHASE_P_PINS];

const gateway = () =>
  JSON.parse(read('scripts/local/native-api-paths.json')) as {
    holdingPaths: Array<{ method: string; path: string }>;
    holdingPrefixes: string[];
  };

describe('legal pins exactly once, no bare forms (P1-PROBE)', () => {
  it('pins every C3 + Phase P row exactly once, with no legal prefix', () => {
    const config = gateway();
    for (const pin of PINS) {
      expect(
        config.holdingPaths.filter(
          (entry) => entry.method === pin.method && entry.path === pin.path,
        ),
        `${pin.method} ${pin.path}`,
      ).toEqual([pin]);
    }
    expect(config.holdingPrefixes.filter((prefix) => prefix.includes('legal'))).toEqual([]);
  });

  it('never pins the bare browser shapes legal or legal/{id}', () => {
    const config = gateway();
    expect(config.holdingPaths.filter((e) => e.path === 'legal')).toEqual([]);
    expect(config.holdingPaths.filter((e) => e.path === 'legal/{id}')).toEqual([]);
    const reg = JSON.parse(read('docs/status/next-api-route-retirement.json')) as {
      routes: Array<{ path: string; gatewayEntries?: string[] }>;
    };
    const route138 = reg.routes.find(
      (r) => r.path === '/api/v1/holdings/{holdingSlug}/legal/{...path}',
    );
    expect(route138, 'routes[138] legal catch-all').toBeTruthy();
    for (const pin of PHASE_P_PINS) {
      const entry = `acme.jesadakorn.com|${pin.method}|/api/v1/holdings/{holdingSlug}/${pin.path}`;
      expect(
        (route138!.gatewayEntries ?? []).filter((g) => g === entry),
        entry,
      ).toEqual([entry]);
    }
    for (const g of route138!.gatewayEntries ?? []) {
      expect(g.endsWith('/legal'), g).toBe(false);
      expect(g.endsWith('/legal/{id}'), g).toBe(false);
    }
  });
});

describe('legal probe-clear templates and mounts (P1-PROBE)', () => {
  it('keeps the rule-impact template mounted in native_lane_mounts', () => {
    expect(
      read('modules/legal/server/src/adapters/native_rule_impact/http.rs'),
    ).toContain('"/api/v1/holdings/{holding_slug}/legal/rule-impact/{id}"');
    expect(read('platform/composition/src/native_lane_mounts.rs')).toContain(
      'native_rule_impact::router_for_holdings(',
    );
  });

  it('keeps ocr/verify business_http templates ({record_id} serves pin {id})', () => {
    // Pin/gateway segment is {id} by the finance precedent: holdingPaths
    // finance/journals/{id}/post serves the {record_id} template.
    const business = read('platform/composition/src/business_http.rs');
    expect(business).toContain(
      '"/api/v1/holdings/{holding_slug}/legal/documents/{record_id}/ocr"',
    );
    expect(business).toContain(
      '"/api/v1/holdings/{holding_slug}/legal/documents/{record_id}/verify"',
    );
    // PDA mounts business_router only when post_targets is non-empty.
    expect(read('platform/composition/src/private_development_api.rs')).toContain(
      'business_router(',
    );
  });
});

describe('legal shape-migration templates and mounts (P1-PROBE pins, P2 clients)', () => {
  it('keeps records/commands templates in legal_router, mounted in PDA', () => {
    const http = read('modules/legal/server/src/adapters/legal_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/legal/records"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/legal/records/{id}"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/legal/commands"');
    expect(read('platform/composition/src/private_development_api.rs')).toContain(
      'legal_records::legal_router(legal_targets)',
    );
  });

  it('keeps native-command, trust/commands, retention/commands mounted', () => {
    expect(
      read('modules/legal/server/src/adapters/native_command_http.rs'),
    ).toContain('"/api/v1/holdings/{holding_slug}/legal/native-command"');
    expect(read('platform/composition/src/native_lane_mounts.rs')).toContain(
      'native_legal_command_router(',
    );
    expect(
      read('modules/legal/server/src/adapters/legal_trust_http.rs'),
    ).toContain('"/api/v1/holdings/{holding_slug}/legal/trust/commands"');
    expect(
      read('modules/legal/server/src/adapters/legal_http_retention.rs'),
    ).toContain('"/api/v1/holdings/{holding_slug}/legal/retention/commands"');
    const pda = read('platform/composition/src/private_development_api.rs');
    expect(pda).toContain('legal_trust_router(legal_trust_targets)');
    expect(pda).toContain('legal_retention_router(');
  });
});
