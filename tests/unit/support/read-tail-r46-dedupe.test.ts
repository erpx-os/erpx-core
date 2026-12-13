import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { socialPmsSourceFacts } from '@erpx/pms-server/public/social-source-facts';

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const rustLiteral = (name: string): string => {
  const match = src('native_support_read_sql.rs').match(new RegExp(`const SQL_${name}: &str =\\s*("(?:[^"\\\\]|\\\\.)*");`));
  if (!match) throw new Error(`missing SQL_${name}`);
  return JSON.parse(match[1]!) as string;
};
const totalSelects = () => {
  let total = 0;
  for (const rel of readdirSync(srcRoot, { recursive: true })) {
    if (!String(rel).endsWith('.ts')) continue;
    total += readFileSync(resolve(srcRoot, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
  }
  return total;
};

describe('support read-tail r46 selected-bindings retirement', () => {
  test('the selected-bindings CTE and its TS renderer are gone', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'ticket-portal-image-sql.ts'))).toBe(false);
    const sources = src('ticket-portal-sources.ts');
    expect(sources).not.toContain('portalImageSelectedCte');
    expect(sources).toContain('support_rd_ticket_portal_image_full');
    expect(sources).not.toContain('SUPPORT_RD_TICKET_PORTAL_IMAGE_CORE');
    expect(sources).toContain('JSON.stringify(bindingIds)');
  });

  test('the native image kinds own the complete selected CTE and aggregate', () => {
    const registry = src('native_support_read_sql.rs');
    for (const [name, macroName] of [['FULL', 'full'], ['CORE', 'core']] as const) {
      expect(registry).toContain(`const SQL_TICKET_PORTAL_IMAGE_${name}: &str = concat!(`);
      expect(registry).toContain(`"WITH selected AS(SELECT * FROM support_ticket_portal_bindings WHERE id IN (SELECT jsonb_array_elements_text(?::jsonb))) "`);
      expect(registry).toContain(`sql_ticket_portal_image_aggregate_${macroName}!()`);
      expect(registry).toContain(`macro_rules! sql_ticket_portal_image_aggregate_${macroName}`);
    }
    expect(registry).toContain('support_ticket_portal_reads');
    expect(registry).toContain('support_ticket_portal_acknowledgements');
    const coreMacro = registry.slice(registry.indexOf('macro_rules! sql_ticket_portal_image_aggregate_core'), registry.indexOf('/// Native successor of the TypeScript full ticket-portal image read'));
    expect(coreMacro).not.toContain('support_ticket_portal_reads');
    expect(coreMacro).not.toContain('support_ticket_portal_acknowledgements');
  });

  test('the r43 renderer is retired', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r43-sql.ts'))).toBe(false);
    const sources = src('ticket-portal-sources.ts');
    expect(sources).not.toContain('readTailR43ColumnsFromSql');
    expect(sources).not.toContain('portalValidBindingRead');
  });

  test('native registry kinds and caller-unit locks stay fixed', () => {
    const registry = src('native_support_read_sql.rs');
    const bridge = src('native-support-read.ts');
    expect(registry).toContain('assert_eq!(STATEMENTS.len(), 72);');
    expect(bridge).toContain('support_lock_ticket_portal_company');
    expect(bridge).toContain('support_lock_ticket_portal_unit');
    expect(bridge).not.toContain('SUPPORT_RD_TICKET_WORK');
    expect(bridge).not.toContain('SUPPORT_RD_INCIDENT_WORK');
    const ticket = src('support-ticket-read.ts');
    expect(ticket).toContain("nativeSupportLock('support_lock_ticket_source_row'");
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r44-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r45-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'eligibility-projection-sources.ts'))).toBe(false);
  });

  test('reads the PMS attachment witness directly on the Support SQLx transaction', () => {
    const bridge = src('native-support-read.ts');
    const registry = src('native_support_read_sql.rs');
    expect(bridge).not.toContain('support_rd_attachment_pms_source_image');
    expect(registry).not.toContain('READ_ATTACHMENT_PMS_SOURCE_IMAGE');
    expect(registry).toContain('sqlx::query_scalar(SQL_ATTACHMENT_PMS_SOURCE_IMAGE)');
    const expected = `SELECT jsonb_agg(to_jsonb(source) ORDER BY source.kind)::text image FROM (${socialPmsSourceFacts}) source WHERE source.id=$1 AND source.company_id=$2`;
    expect(rustLiteral('ATTACHMENT_PMS_SOURCE_IMAGE')).toBe(expected);
    expect(expected).not.toMatch(/\bINSERT\b|\bUPDATE\b|\bDELETE\b|FOR UPDATE|FOR SHARE|LOCK TABLE/i);
  });

  test('retirement:ts-statements is 1 with only the bridge doc comment remaining', () => {
    expect(totalSelects()).toBe(1);
    expect(totalSelects()).toBeLessThan(24);
  });
});
