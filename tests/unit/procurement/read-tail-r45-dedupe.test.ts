import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');
const count = (s: string, needle: string) => s.split(needle).length - 1;
const SEED = "CASE WHEN command.result_json::jsonb->>'version' ~ '^[1-9][0-9]*$' THEN (command.result_json::jsonb->>'version')::bigint END";

// Byte oracles recorded verbatim from the BEFORE=99 source renderings.
const RETURNED_WITNESS =
  "  AND EXISTS(WITH RECURSIVE versions(version) AS(SELECT CASE WHEN command.result_json::jsonb->>'version' ~ '^[1-9][0-9]*$' THEN (command.result_json::jsonb->>'version')::bigint END UNION SELECT binding.next_version FROM versions\n" +
  '   JOIN (STEPS) binding ON binding.previous_version=versions.version AND binding.company_id=returned.company_id\n' +
  "   AND binding.target_type='commerce_return' AND binding.target_id=returned.id WHERE binding.next_version<=returned.version)\n" +
  '   SELECT 1 FROM versions WHERE version=returned.version)';

describe('Procurement read-tail r45 native attachment source-image cut', () => {
  test('r28 defaults are retired (lane 147): witnesses plan in Rust', () => {
    expect(existsSync(adapters('read-tail-r28.ts'))).toBe(false);
    const o = src('package-obligations.ts');
    expect(o).toContain('procurement_rd_supply_package_obligations');
    expect(o).not.toContain('attachmentVersionWitness');
  });

  test('parameterized seed renders the RETURNED command-receipt witness byte-identically (lane 147 literal)', () => {
    expect(RETURNED_WITNESS).toContain(SEED);
    expect(`NOT EXISTS(SELECT 1 FROM command_receipts command WHERE command.record_id=returned.id AND ${RETURNED_WITNESS})`)
      .toContain("AND binding.target_type='commerce_return' AND binding.target_id=returned.id");
    expect(existsSync(adapters('read-tail-r44.ts'))).toBe(false); // lane 147 retired commandReceiptMissing
  });

  test('package-obligations RETURNED frame delegates and keeps the command alias', () => {
    const o = src('package-obligations.ts');
    expect(o).not.toContain("import {attachmentVersionWitness} from './read-tail-r28';"); // RETURNED frame now plans in Rust
    expect(count(o, '${attachmentVersionWitness(')).toBe(0);
    expect(o).not.toContain('${attachmentVersionWitness(recordAttachmentVersionSteps,"r","procurement_rfq")}');
    expect(o).not.toContain('${attachmentVersionWitness(recordAttachmentVersionSteps,"bill","supplier_bill_match")}');
    expect(o).not.toContain('${attachmentVersionWitness(recordAttachmentVersionSteps,"returned","commerce_return",');
    expect(o).not.toContain(SEED);
    expect(o).toContain('procurement_rd_supply_package_obligations');
    expect(count(o, "AND binding.target_type='commerce_return' AND binding.target_id=returned.id")).toBe(0);
    expect(count(o, '${commandReceiptMissing(')).toBe(0);
  });

  test('attachment-read-sources plans both attachment source images natively', () => {
    const a = src('attachment-read-sources.ts');
    expect(a).toContain("import {nativeProcurementReadFirst} from './native-procurement-read';");
    expect(a).toContain("target==='procurement_rfq'?'procurement_rd_attachment_rfq_source_image':'procurement_rd_attachment_bill_source_image'");
    expect(a).not.toContain('read-tail-r45');
    expect(a).not.toContain('procurementAttachmentReadOuterFrame');
    expect(a).not.toContain('arraySelectBy');
    expect(a).not.toContain('procurementCommandSourceImage');
    expect(a).not.toContain('jsonbAggBy');
    expect(a).not.toContain('db.prepare(');
  });

  test('the r45 SQL helper is deleted while writes, locks and native readers stay untouched', () => {
    expect(readdirSync(new URL('../../../modules/procurement/server/src/adapters/', import.meta.url)).includes('read-tail-r45.ts')).toBe(false);
    expect(existsSync(adapters('read-tail-sql.ts'))).toBe(false); // lane 168 retired
    expect(existsSync(adapters('read-tail-r19.ts'))).toBe(false); // lane 186 retired tableRead
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
    expect(existsSync(adapters('read-tail-r44.ts'))).toBe(false); // lane 147 retired
    expect(existsSync(adapters('read-tail-r33.ts'))).toBe(false); // OCW956 retired r33 quotedProjection to Rust-owned JSON contract; lane 254 retired r35 quotedFromSource; lane 147 retired r24/r26/r27/r28/r29/r32/r34/r38/r40/r41/r44
  });

  test('worktree SELECT count is strictly lower than the recorded BEFORE=73', () => {
    const root = new URL('../../../modules/procurement/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(root);
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(73);
    expect(total).toBe(0); // retire.procurement.native-read-r46 retired bill-source-sql/r23/r25/r39/r50/r52 TS fragments to Rust fragment kinds (8 -> 4); lane 168 retired r20 receiptCount, r19 requestOrderLink/receiptImage, read-tail-sql pointRead/orderedRead/workforce/inList, r25 sourceScopeExists, r21/r22/r51/r31/r54/r53 (22 -> 11); lane 186 retired tableRead (11 -> 10); lane 254 retired r35 quotedFromSource (10 -> 9); retire.procurement.read-tail-r45 lane retired dead returnedWithoutReplacement TS duplicate (9 -> 8); OCW956 retired r33 quotedProjection to Rust-owned JSON contract (4 -> 3); R7T9W27 retired record-purchases promise-source head to procurement_frag_promise_source_visible (3 -> 2); R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
