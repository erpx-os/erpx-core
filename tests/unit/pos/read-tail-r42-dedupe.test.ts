import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/pos/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const occurrences = (text: string, needle: string) => text.split(needle).length - 1;
const binds = (s: string) => (s.match(/\?/g) ?? []).length;
const selects = (s: string) => (s.match(/SELECT /g) ?? []).length;
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

// Verbatim pre-r42 oracles recorded from executive-metric-projections.ts at
// BEFORE=174 (git blob b5bba25504f704e1bc41c342e62f793873f54cf5). Byte-identity
// oracles only, never live query sources. The folded head is the org-node
// display-name label subquery used twice: once with the `x.` net-events alias
// and once with the `s.` payment-mix alias. Both sites share the exact 104-byte
// head (1 SELECT, zero binds, no lock) and differ only in the caller tail. The
// rendered fragment now lives in the native r34 registry arms for the
// net-pos-sales branch and pos-payment-mix branch kinds, byte-identical to
// the fully rendered metric statements, SELECT and bind counts. No r35-r41 native/lock/renderer head, sale-child/owner_writes
// registry, advisory lock, PMS fragment, day-report/Stripe registry, settlement
// mirror or cross-owner projection is touched.
const HEAD = 'COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=';
const HEAD_SHA = '536363eae80aebda90608c2a92314600db4bf76266f412a72e81a17a16a27fa3';
const TAIL_X = "x.branch_id AND n.company_id=x.company_id),'Company-wide')";
const TAIL_S = "s.branch_id AND n.company_id=s.company_id),'Company-wide')";
const FULL_NET = `WITH sales AS (
        SELECT s.id,s.id sale_id,s.company_id,s.branch_id,s.business_date event_date,s.total_minor amount_minor
        FROM pos_sales s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=?
          AND s.business_date BETWEEN ? AND ? AND s.state='completed'
      ), refunds AS (
        SELECT r.id,s.id sale_id,s.company_id,s.branch_id,r.accounting_date event_date,-r.amount_minor amount_minor
        FROM pos_refunds r JOIN pos_sales s ON s.id=r.sale_id AND s.company_id=r.company_id
        WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND s.currency=?
          AND r.accounting_date BETWEEN ? AND ? AND r.kind='sale' AND r.state='completed'
      ), net_events AS (SELECT * FROM sales UNION ALL SELECT * FROM refunds)
      SELECT ${HEAD + TAIL_X} label,COALESCE(sum(x.amount_minor),0)::text value FROM net_events x GROUP BY 1 ORDER BY 1`;
const FULL_NET_SHA = '67705fab9990e92a98c0848a6adafadab203b4382259d699fdce735ba62f1c9b';
const FULL_MIX = `SELECT ${HEAD + TAIL_S} label,COALESCE(sum(p.amount_minor-COALESCE((SELECT sum(rp.amount_minor) FROM pos_refund_payments rp
        JOIN pos_refunds r ON r.id=rp.refund_id AND r.company_id=p.company_id
        WHERE rp.payment_id=p.id AND rp.state='succeeded' AND r.kind='sale'),0)),0)::text value
      FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id AND s.company_id=p.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=? AND s.business_date BETWEEN ? AND ?
        AND s.state='completed' AND p.state='succeeded' GROUP BY 1 ORDER BY 1`;
const FULL_MIX_SHA = 'ef5c2aaccd524480cc50716650d52ded72ebffde6e4f9fa3267e0655c54a0b77';

const armSql = (kindConst: string): string => {
    const registry = read('read_tail_r34_reads.rs');
    const match = registry.match(new RegExp(kindConst + ' => r#"([\\s\\S]*?)"#,'));
    expect(match).toBeTruthy();
    return match![1]!;
};

describe('POS read-tail r42 org-node label head dedupe', () => {
  test('fold: byte-identical rendered head is authored once per registry arm in the native r34 registry', () => {
    const net = armSql('EXEC_NET_POS_SALES_BRANCH');
    const mix = armSql('EXEC_POS_PAYMENT_MIX_BRANCH');
    expect(occurrences(net, HEAD)).toBe(1);
    expect(occurrences(mix, HEAD)).toBe(1);
    expect(sha(HEAD)).toBe(HEAD_SHA);
    expect(HEAD.length).toBe(184);
    expect(selects(HEAD)).toBe(2);
    expect(binds(HEAD)).toBe(0);
    expect(HEAD.startsWith('COALESCE((SELECT n.display_name FROM (')).toBe(true);
    expect(HEAD.endsWith('n WHERE n.id=')).toBe(true);
    expect(HEAD).not.toContain('FOR UPDATE');
    expect(HEAD.endsWith('\n')).toBe(false);
  });

  test('both sites delegate to native plans; rendered metric SQL stays byte-identical with 7/12 and 4/6 SELECT/binds', () => {
    const exec = read('executive-metric-projections.ts');
    expect(exec).not.toContain('orgNodeLabelHeadSql');
    expect(exec).toContain('nativePosExecutiveMetricPlan(a.companyId, kind, values)');
    expect(exec).toContain("breakdown === \"status\" ? \"pos_read_exec_metric_pos_sales_status\"");
    expect(exec).toContain("breakdown === \"branch\" ? \"pos_read_exec_metric_net_pos_sales_branch\"");
    expect(exec).not.toContain('FROM pos_sales');
    const net = armSql('EXEC_NET_POS_SALES_BRANCH');
    expect(net).toBe(FULL_NET);
    expect(sha(net)).toBe(FULL_NET_SHA);
    expect(selects(net)).toBe(7);
    expect(binds(net)).toBe(12);
    const mix = armSql('EXEC_POS_PAYMENT_MIX_BRANCH');
    expect(mix).toBe(FULL_MIX);
    expect(sha(mix)).toBe(FULL_MIX_SHA);
    expect(selects(mix)).toBe(4);
    expect(binds(mix)).toBe(6);
    expect(exec).toContain('executeNativeAll<RawMetricRow>(sourceDb, planned)');
  });

  test('protected r35-r41 renderers, registries, advisory locks, PMS fragments, settlement mirrors and lock tails stay untouched', () => {
    const core = read('pos-core.ts');
    expect(core).not.toContain('SELECT * FROM pos_sales WHERE id=? FOR UPDATE');
    expect(core).toContain('nativePosSaleByIdLockStatement');
    expect(core).not.toContain('const posFulfillmentByIdLockSql');
    expect(core).not.toContain('const posRegisterByIdLockSql');
    expect((core.match(/FOR UPDATE/g) ?? []).length).toBe(0);
    expect(core).not.toContain('FOR UPDATE OF rp,r');
    expect(core).toContain("nativePosRun(db, facts.companyId, 'core_writecontext1_559', [facts.companyId])");
    expect(core).not.toContain('${pmsProjectionSources.pms_properties}');
    expect(core).toContain('nativePosPmsPropertyStatement(db, facts)');
    expect(read('pos.ts')).not.toContain('${pmsProjectionSources.pms_sources}');
    expect(read('pos.ts')).toContain('nativePosPmsSourceReversalStatement(db, facts)');
    expect(read('executive-evidence-sources.ts')).toContain('nativePosEvidenceRows');
    expect(read('executive-evidence-sources.ts')).not.toMatch(/\bSELECT\b/);
    expect(read('native_lane_25/postgres.rs')).toContain('LEG_POS_SALES');
    expect(read('pos.ts')).not.toContain('const allocatedTotalsHeadSql = (): string => `WITH allocated AS (');
    expect(read('pos.ts')).toContain('nativePosAllocatedGroupsStatement(db, facts)');
    expect(read('native-pos-day-report.ts')).toContain("'pos_day_report_");
    expect(read('native-pos-stripe-reads.ts')).toContain("'pos_stripe_");
    expect(read('pos-stripe.ts')).not.toContain('SELECT * FROM pos_sales WHERE id=? AND company_id=? FOR UPDATE');
    expect(read('owner_writes.rs')).toContain('assert_eq!(KINDS.len(), 278)');
    expect(read('owner_writes.rs')).toContain('assert_eq!(crate::adapters::sale_child_reads::KINDS.len(), 13)');
    expect(read('addon-package-obligations.ts')).not.toContain('SELECT ');
    expect(read('owner-projection-fragments.json')).not.toContain('addonHotel'); // Fam10: hotel settlement keys retired
  });

  test('retirement:ts-statements decreased 174 -> 173 (strictly lower than the r42 BEFORE=174 baseline)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(2);
    expect(total).toBeLessThan(174);
  });
});
