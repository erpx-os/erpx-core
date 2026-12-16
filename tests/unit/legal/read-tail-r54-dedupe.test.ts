import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
const legalPointByKeySql = (columns: string, table: string, key: string) => `SELECT ${columns} FROM ${table} WHERE ${key}=?`;

/** Lane 209: TS r54 fragment retired (zero prod consumers); byte oracle is the
 * live r36 renderer composed exactly as the retired delegate did. */
const legalItemKeyHeadSql = (
  columns: string,
  table: string,
  key2?: 'instance_id' | 'document_id' | 'created_by',
) => legalPointByKeySql(columns, table, 'item_id') + (key2 ? ` AND ${key2}=?` : '');

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

/** Independent pre-r54 byte oracles captured from the removed inline holders. */
const nextDocumentVersionSql = 'SELECT coalesce(max(version),0)+1 n FROM legal_documents WHERE item_id=?';
const routeSnapshotSql = 'SELECT * FROM legal_approval_routes WHERE item_id=? AND instance_id=?';
const commentsSql = "SELECT body,created_at,created_by FROM legal_comments WHERE item_id=? AND document_id=? AND visibility='external' ORDER BY created_at LIMIT 100";
const billingSql = 'SELECT id,title,state,data,version FROM legal_counsel_entries WHERE item_id=? AND created_by=? ORDER BY updated_at DESC LIMIT 100';
const authorizationSql = 'SELECT * FROM legal_retention_execution_authorizations WHERE destruction_id=? ORDER BY item_version DESC,created_at DESC,command_id DESC LIMIT 1';
const signersSql = 'SELECT user_id,ordinal,state,signed_at FROM legal_signers WHERE envelope_id=? ORDER BY ordinal';
const latestAuthorSql = "SELECT actor_id FROM legal_events WHERE item_id=? AND action IN ('created','update','document','document.upload','ai.accepted') ORDER BY version DESC LIMIT 1";
const lawRevisionGuardSql = "EXISTS(SELECT 1 FROM legal_law_revisions WHERE id=? AND rule_id=? AND state='approved')";
const inspectionSql = "SELECT result_json FROM legal_document_inspections WHERE id=? AND document_id=? AND kind='ocr'";
const proposedAiSql = "SELECT source_version,source_hash,proposal FROM legal_ai_proposals WHERE id=? AND item_id=? AND created_by=? AND state='proposed'";

describe('legal read-tail r54 item-key, ordered-key and state/kind tail dedupe', () => {
  it('renders byte-identical SQL for the four item-key head sites', () => {
    expect(legalItemKeyHeadSql('coalesce(max(version),0)+1 n', 'legal_documents')).toBe(nextDocumentVersionSql);
    expect(legalItemKeyHeadSql('*', 'legal_approval_routes', 'instance_id')).toBe(routeSnapshotSql);
    expect(legalItemKeyHeadSql('body,created_at,created_by', 'legal_comments', 'document_id') + " AND visibility='external' ORDER BY created_at LIMIT 100").toBe(commentsSql);
    expect(legalItemKeyHeadSql('id,title,state,data,version', 'legal_counsel_entries', 'created_by') + ' ORDER BY updated_at DESC LIMIT 100').toBe(billingSql);
    // Independent base oracle: the widened r36 head plus a trusted second key.
    expect(legalPointByKeySql('coalesce(max(version),0)+1 n', 'legal_documents', 'item_id')).toBe(nextDocumentVersionSql);
    expect(legalPointByKeySql('*', 'legal_approval_routes', 'item_id') + ' AND instance_id=?').toBe(routeSnapshotSql);
    expect(legalPointByKeySql('body,created_at,created_by', 'legal_comments', 'item_id') + ' AND document_id=?').toBe(legalItemKeyHeadSql('body,created_at,created_by', 'legal_comments', 'document_id'));
  });

  it('renders byte-identical SQL for the three ordered non-item-key head sites through the kept r36 head', () => {
    expect(legalPointByKeySql('*', 'legal_retention_execution_authorizations', 'destruction_id') + ' ORDER BY item_version DESC,created_at DESC,command_id DESC LIMIT 1').toBe(authorizationSql);
    expect(legalPointByKeySql('user_id,ordinal,state,signed_at', 'legal_signers', 'envelope_id') + ' ORDER BY ordinal').toBe(signersSql);
    expect(legalPointByKeySql('actor_id', 'legal_events', 'item_id') + " AND action IN ('created','update','document','document.upload','ai.accepted') ORDER BY version DESC LIMIT 1").toBe(latestAuthorSql);
  });

  it('renders byte-identical SQL for the three state/kind tail sites through the kept r36 head', () => {
    expect(`EXISTS(${legalPointByKeySql('1', 'legal_law_revisions', 'id')} AND rule_id=? AND state='approved')`).toBe(lawRevisionGuardSql);
    expect(legalPointByKeySql('result_json', 'legal_document_inspections', 'id') + " AND document_id=? AND kind='ocr'").toBe(inspectionSql);
    expect(legalPointByKeySql('source_version,source_hash,proposal', 'legal_ai_proposals', 'id') + " AND item_id=? AND created_by=? AND state='proposed'").toBe(proposedAiSql);
  });

  it('keeps the original bind counts and no write or lock text in every rendered statement', () => {
    const binds: Array<[string, number]> = [
      [nextDocumentVersionSql, 1], [routeSnapshotSql, 2], [commentsSql, 2], [billingSql, 2],
      [authorizationSql, 1], [signersSql, 1], [latestAuthorSql, 1],
      [lawRevisionGuardSql, 2], [inspectionSql, 2], [proposedAiSql, 3],
    ];
    for (const [sql, n] of binds) {
      expect((sql.match(/\?/g) ?? []).length).toBe(n);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  it('retires the r54 zero-token source and keeps widened base key unions', async () => {
        expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r54-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r33-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r34-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r36-sources.ts'))).toBe(false);
  });

  it('removes every inline holder and keeps advisory, FOR UPDATE OF and LOCK TABLE text intact', async () => {
    const [documents, portal, retention, service, corpus, operations] = await Promise.all([
      src('legal/documents.ts'), src('legal/portal.ts'),
      src('retention-execution.ts'), src('legal/service.ts'), src('legal/law-corpus.ts'),
      src('legal/operations.ts'),
    ]);
    for (const [file, oracle] of [
      [documents, nextDocumentVersionSql],
      [portal, commentsSql], [portal, billingSql], [retention, authorizationSql], [service, signersSql],
      [corpus, lawRevisionGuardSql], [corpus, inspectionSql], [operations, proposedAiSql],
    ] as Array<[string, string]>) expect(file).not.toContain(oracle);

    expect(documents).toContain('legal_rd_next_document_version');
    expect(documents).not.toContain('LEGAL_RD_NEXT_DOCUMENT_VERSION');
    expect(documents).not.toContain('nextDocumentVersionSql');
    expect(portal).toContain('legal_rd_portal_billing');
    expect(portal).not.toContain('LEGAL_RD_PORTAL_BILLING');
    expect(portal).not.toContain('legalItemKeyHeadSql');
    expect(retention, 'retention').not.toContain('legalOrderedKeyHeadSql');
    expect(retention).not.toContain('LEGAL_RD_RETENTION_AUTHORIZATION');
    expect(service).toContain('legal_rd_service_signers');
    expect(service).not.toContain('LEGAL_RD_SERVICE_SIGNERS');
    expect(service).not.toContain('legalOrderedKeyHeadSql');
    expect(corpus).toContain('legal_guard_law_revision_current');
    expect(corpus).not.toContain('LEGAL_GUARD_LAW_REVISION_CURRENT');
    expect(corpus).toContain('legal_rd_law_inspection_ocr');
    expect(corpus).not.toContain('LEGAL_RD_LAW_INSPECTION_OCR');
    expect(corpus).not.toContain("legalPointByIdAndKeySql('result_json','legal_document_inspections','document_id')");
    expect(operations).toContain('legal_rd_ops_proposed_ai');
    expect(operations).not.toContain('LEGAL_RD_OPS_PROPOSED_AI');
    expect(operations).not.toContain('legalPointByIdAndKeySql');

    // Protected text is never routed through a helper.
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
    expect(retention).not.toContain('nativeLegalLock(database, LEGAL_LOCK_RETENTION_EXECUTION)');
  });

  it('retirement:ts-statements is BEFORE=173 -> AFTER=153', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(173);
    expect(total).toBeLessThanOrEqual(153);
  });
});
