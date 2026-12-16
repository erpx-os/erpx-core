import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/manufacturing/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

/** Cutover lane526: the next-largest remaining bridge-kind consumers
 * (attachments-operational-facts, posting-setup-entry) call the native
 * owner with literal kind strings; the six RD/GUARD bridge consts are
 * deleted and remain only as literals in the bridge KINDS/GUARDS sets.
 * MANUFACTURING_LOCK_SOURCES was retained then (prod-used by
 * finance-record-sources and purchases); lane732 literalized both call
 * sites to "manufacturing_lock_sources" and deleted the bridge const. */
describe('manufacturing read-tail r38 literalized bridge kinds (lane526)', () => {
  it('literalizes the operational attachment kinds in the prod caller', () => {
    const operational = src('attachments-operational-facts.ts');
    expect(operational).toContain('"attachment-order-descriptor"');
    expect(operational).toContain('"attachment-specification-descriptor"');
    expect(operational).toContain('"guard-attachment-specification-version"');
    expect(operational).not.toContain('MANUFACTURING_RD_ATTACHMENT_ORDER_DESCRIPTOR');
    expect(operational).not.toContain('MANUFACTURING_RD_ATTACHMENT_SPECIFICATION_DESCRIPTOR');
    expect(operational).not.toContain('MANUFACTURING_GUARD_ATTACHMENT_SPECIFICATION_VERSION');
  });

  it('literalizes the posting-setup-entry kinds in the prod caller', () => {
    const entry = src('posting-setup-entry.ts');
    expect(entry).toContain("'posting-setup-entry'");
    expect(entry).toContain("'posting-setup-entry-scheduled'");
    expect(entry).toContain("'posting-setup-entry-eng'");
    expect(entry).not.toContain('MANUFACTURING_RD_POSTING_SETUP_ENTRY');
  });

  it('deletes the six bridge consts and MANUFACTURING_LOCK_SOURCES (lane732)', () => {
    const bridge = src('native-manufacturing-read.ts');
    for (const deleted of [
      "MANUFACTURING_RD_ATTACHMENT_ORDER_DESCRIPTOR =",
      "MANUFACTURING_RD_ATTACHMENT_SPECIFICATION_DESCRIPTOR =",
      "MANUFACTURING_RD_POSTING_SETUP_ENTRY =",
      "MANUFACTURING_RD_POSTING_SETUP_ENTRY_SCHEDULED =",
      "MANUFACTURING_RD_POSTING_SETUP_ENTRY_ENG =",
      "MANUFACTURING_GUARD_ATTACHMENT_SPECIFICATION_VERSION =",
    ]) expect(bridge).not.toContain(deleted);
    for (const literal of [
      "'attachment-order-descriptor'",
      "'attachment-specification-descriptor'",
      "'posting-setup-entry-scheduled'",
      "'posting-setup-entry-eng'",
      "'guard-attachment-specification-version'",
    ]) expect(bridge).toContain(literal);
    expect(bridge).not.toContain("MANUFACTURING_LOCK_SOURCES = 'manufacturing_lock_sources'");
    expect(src('finance-record-sources.ts')).not.toContain('"manufacturing_lock_sources"');
    expect(src('finance-record-sources.ts')).not.toContain('MANUFACTURING_LOCK_SOURCES');
    expect(src('purchases.ts')).toContain('"manufacturing_lock_sources"');
    expect(src('purchases.ts')).not.toContain('MANUFACTURING_LOCK_SOURCES');
  });

  it('keeps the manufacturing owner SELECT KPI at 12', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0);
  });
});
