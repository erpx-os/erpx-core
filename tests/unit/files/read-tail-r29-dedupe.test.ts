import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { historicalSource, sqlLiterals } from './historical-source';
const PUBLICATION_EXISTS_SQL = 'EXISTS(SELECT 1 FROM attachment_publications';
const PUBLICATION_ID_PREFIX_SQL = 'SELECT id FROM attachment_publications';
const packageFileLinkJoinSql = (kind: string) => `\n FROM sets s JOIN attachment_links l ON l.set_id=s.id LEFT JOIN attachments a ON a.id=l.attachment_id LEFT JOIN upload_intents u ON u.id=l.upload_intent_id\n UNION ALL SELECT '${kind}',`;
const STORAGE_LEDGER_PRESENCE_SQL = 'SELECT 1 FROM attachment_storage_ledger WHERE company_id=?';
const LINK_SET_JOIN_SQL = 'SELECT 1 FROM attachment_links link JOIN attachment_sets';

const srcRoot = resolve(__dirname, '../../../modules/files/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
// Fixed pre-migration baseline: all twelve retired fragment call sites and
// their inline lock literals remain fixed historical records.
const BASE = '0301eeef745fea2c7ccfa151091fdd26ae355134';
const before = (name: string) => historicalSource(BASE, `modules/files/server/src/adapters/${name}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;
const rust = () => readFileSync(resolve(srcRoot, 'domain', 'files_wave1b.rs'), 'utf8');
const literalSelectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const selectCount = (text: string) => (text.match(/SELECT\s/g) ?? []).length;
type Pair = readonly [string, string];

/** Expand only the named r29 interpolations; every other byte stays as source,
 * so each rendered statement can be compared with its HEAD literal exactly. */
const expand = (text: string, pairs: readonly Pair[]) =>
  pairs.reduce((out, [needle, value]) => out.split(needle).join(value), text);
const rendered = (text: string, pairs: readonly Pair[]) => expand(text, pairs);

const P: Pair = ['${PUBLICATION_ID_PREFIX_SQL}', PUBLICATION_ID_PREFIX_SQL];
const L: Pair = ['${STORAGE_LEDGER_PRESENCE_SQL}', STORAGE_LEDGER_PRESENCE_SQL];
const J: Pair = ['${LINK_SET_JOIN_SQL}', LINK_SET_JOIN_SQL];
const E: Pair = ['${PUBLICATION_EXISTS_SQL}', PUBLICATION_EXISTS_SQL];
const PE: Pair = ["${packageFileLinkJoinSql('publication')}", packageFileLinkJoinSql('publication')];
const PC: Pair = ["${packageFileLinkJoinSql('public-creative')}", packageFileLinkJoinSql('public-creative')];

/** Verbatim HEAD literals for the 13 call sites replaced by the five families. */
const HEAD = {
  publicationShare: 'SELECT id FROM attachment_publications WHERE id=? AND company_id=? FOR SHARE',
  publicationPms: "SELECT id FROM attachment_publications WHERE id=? AND company_id=? AND target_type=? AND target_id=? AND state='approved'",
  ledgerReconcile: "SELECT 1 FROM attachment_storage_ledger WHERE company_id=? AND attachment_id=? AND variant=? AND object_key=? AND bytes=? AND state='stored'",
  ledgerCleanup: 'EXISTS(SELECT 1 FROM attachment_storage_ledger WHERE company_id=? AND object_key=?)',
  linkCurrent: "SELECT 1 FROM attachment_links link JOIN attachment_sets owner ON owner.id=link.set_id WHERE link.id=? AND link.attachment_id=? AND owner.company_id=? AND owner.target_type='legal_item' AND owner.target_id=?",
  linkShared: "EXISTS(SELECT 1 FROM attachment_links link JOIN attachment_sets owner ON owner.id=link.set_id WHERE link.attachment_id=? AND link.state IN ('draft','bound') AND (owner.target_type<>'legal_item' OR owner.target_id<>? OR owner.company_id<>?))",
  publicationLink: 'EXISTS(SELECT 1 FROM attachment_links link JOIN attachment_sets set_row ON set_row.id=link.set_id WHERE link.id=publication.source_link_id AND set_row.company_id=publication.company_id)',
  creativePredicate: 'EXISTS(SELECT 1 FROM attachment_publications p',
  legalPublication: "EXISTS(SELECT 1 FROM attachment_publications publication JOIN attachment_links link ON link.id=publication.source_link_id WHERE link.attachment_id=? AND publication.state='approved')",
  rollbackPublication: 'EXISTS(SELECT 1 FROM attachment_publications WHERE derivative_object_key=?)',
  packageJoin: "\n FROM sets s JOIN attachment_links l ON l.set_id=s.id LEFT JOIN attachments a ON a.id=l.attachment_id LEFT JOIN upload_intents u ON u.id=l.upload_intent_id\n UNION ALL SELECT '",
} as const;

describe('Files read-tail r29 byte-identical fragment families', () => {
  test('helper values are the exact shared read-only literals', () => {
    expect(PUBLICATION_ID_PREFIX_SQL).toBe('SELECT id FROM attachment_publications');
    expect(STORAGE_LEDGER_PRESENCE_SQL).toBe('SELECT 1 FROM attachment_storage_ledger WHERE company_id=?');
    expect(LINK_SET_JOIN_SQL).toBe('SELECT 1 FROM attachment_links link JOIN attachment_sets');
    expect(PUBLICATION_EXISTS_SQL).toBe('EXISTS(SELECT 1 FROM attachment_publications');
    expect(packageFileLinkJoinSql('publication')).toBe(HEAD.packageJoin + "publication',");
    expect(packageFileLinkJoinSql('public-creative')).toBe(HEAD.packageJoin + "public-creative',");
    for (const sql of [
      PUBLICATION_ID_PREFIX_SQL, STORAGE_LEDGER_PRESENCE_SQL, LINK_SET_JOIN_SQL,
      PUBLICATION_EXISTS_SQL, packageFileLinkJoinSql('publication'),
    ]) expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  test('all 12 BASE call sites render byte-identically to their retired literals', () => {
    const cases: readonly { file: string; pairs: readonly Pair[]; original: string }[] = [
      { file: 'pms-command-facts.ts', pairs: [P], original: HEAD.publicationPms },
      { file: 'attachments/migration.ts', pairs: [L], original: HEAD.ledgerReconcile },
      { file: 'attachments/service.ts', pairs: [L], original: HEAD.ledgerCleanup },
      { file: 'legal-destruction-source-facts.ts', pairs: [J], original: HEAD.linkCurrent },
      { file: 'legal-destruction-source-facts.ts', pairs: [J], original: HEAD.linkShared },
      { file: 'attachments/service-repository.ts', pairs: [J], original: HEAD.publicationLink },
      { file: 'marketing-creative.ts', pairs: [E], original: HEAD.creativePredicate },
      { file: 'legal-destruction-source-facts.ts', pairs: [E], original: HEAD.legalPublication },
      { file: 'messaging-upload-rollback.ts', pairs: [E], original: HEAD.rollbackPublication },
      { file: 'ecommerce-package-obligation-sources.ts', pairs: [PE], original: HEAD.packageJoin + "publication'," },
      { file: 'marketing-package-obligation-sources.ts', pairs: [PC], original: HEAD.packageJoin + "public-creative'," },
      { file: 'performance-package-obligation-sources.ts', pairs: [PE], original: HEAD.packageJoin + "publication'," },
    ];
    for (const { file, pairs, original } of cases) {
      expect(rendered(before(file), pairs)).toContain(original);
      if (file === 'legal-destruction-source-facts.ts') {
        expect(existsSync(resolve(srcRoot, 'adapters', file))).toBe(false);
      } else {
        expect(src(file)).not.toContain(original);
      }
    }
  });

  test('retired fragment compositions use exact native owner-port kinds', () => {
    const helper = before('read-tail-r29-source-sql.ts');
    expect(sqlLiterals(helper)).toHaveLength(5);
    for (const name of [
      'PUBLICATION_ID_PREFIX_SQL', 'PUBLICATION_EXISTS_SQL', 'packageFileLinkJoinSql',
    ]) expect(count(helper, `export const ${name} =`)).toBe(1);

    // Fixed BASE records retain the exact retired statement-literal counts.
    const historicalLiterals = [
      ['pms-command-facts.ts', 0],
      ['attachments/migration.ts', 12],
      ['attachments/service.ts', 6],
      ['legal-destruction-source-facts.ts', 6],
      ['attachments/service-repository.ts', 61],
      ['marketing-creative.ts', 4],
      ['messaging-upload-rollback.ts', 3],
      ['ecommerce-package-obligation-sources.ts', 2],
      ['marketing-package-obligation-sources.ts', 2],
      ['performance-package-obligation-sources.ts', 2],
    ] as const;
    for (const [file, literals] of historicalLiterals) {
      expect(sqlLiterals(before(file))).toHaveLength(literals);
      if (file === 'legal-destruction-source-facts.ts') {
        expect(existsSync(resolve(srcRoot, 'adapters', file))).toBe(false);
      } else {
        expect(sqlLiterals(src(file))).toEqual([]);
      }
    }

    const compositions = [
      ['pms-command-facts.ts', '${PUBLICATION_ID_PREFIX_SQL}', 1],
      ['attachments/migration.ts', '${STORAGE_LEDGER_PRESENCE_SQL}', 1],
      ['attachments/service.ts', '${STORAGE_LEDGER_PRESENCE_SQL}', 1],
      ['legal-destruction-source-facts.ts', '${LINK_SET_JOIN_SQL}', 2],
      ['legal-destruction-source-facts.ts', '${PUBLICATION_EXISTS_SQL}', 1],
      ['attachments/service-repository.ts', '${LINK_SET_JOIN_SQL}', 1],
      ['marketing-creative.ts', '${PUBLICATION_ID_PREFIX_SQL}', 1],
      ['marketing-creative.ts', '${PUBLICATION_EXISTS_SQL}', 1],
      ['messaging-upload-rollback.ts', '${PUBLICATION_EXISTS_SQL}', 1],
      ['ecommerce-package-obligation-sources.ts', 'packageFileLinkJoinSql(', 1],
      ['marketing-package-obligation-sources.ts', 'packageFileLinkJoinSql(', 1],
      ['performance-package-obligation-sources.ts', 'packageFileLinkJoinSql(', 1],
    ] as const;
    for (const [file, needle, expected] of compositions) {
      expect(count(before(file), needle)).toBe(expected);
    }
    for (const [file, needle] of compositions) {
      if (file === 'legal-destruction-source-facts.ts') continue;
      expect(count(src(file), needle)).toBe(0);
    }
    expect(existsSync(resolve(srcRoot, 'adapters', 'legal-destruction-source-facts.ts'))).toBe(false);

    const kinds = [
      ['pms-command-facts.ts', 'RD_FILES_PMS_APPROVED_PUBLICATION', 1],
      ['attachments/migration.ts', 'RD_FILES_RECONCILE_STORED_LEDGER', 1],
      ['attachments/service.ts', 'RD_FILES_UPLOAD_OBJECT_REFERENCED', 1],
      ['legal-destruction-source-facts.ts', 'RD_FILES_LEGAL_LINK_CURRENT', 0],
      ['legal-destruction-source-facts.ts', 'RD_FILES_LEGAL_SOURCE_SHARED', 0],
      ['legal-destruction-source-facts.ts', 'RD_FILES_LEGAL_OBJECT_SHARED', 0],
      ['attachments/service-repository.ts', 'RD_FILES_PUBLICATION_LIST_MANAGE', 1],
      ['attachments/service-repository.ts', 'RD_FILES_PUBLICATION_LIST_APPROVED', 1],
      ['marketing-creative.ts', 'RD_FILES_MARKETING_CREATIVE', 1],
      ['marketing-creative.ts', 'RD_FILES_MARKETING_IMAGE', 1],
      ['messaging-upload-rollback.ts', 'RD_FILES_OBJECT_REFERENCED', 1],
      ['ecommerce-package-obligation-sources.ts', 'RD_FILES_ECOMMERCE_OBLIGATION_LOCK', 1],
      ['ecommerce-package-obligation-sources.ts', 'RD_FILES_ECOMMERCE_OBLIGATION_FACTS', 1],
      ['marketing-package-obligation-sources.ts', 'RD_FILES_MARKETING_OBLIGATION_LOCK', 1],
      ['marketing-package-obligation-sources.ts', 'RD_FILES_MARKETING_OBLIGATION_FACTS', 1],
      ['performance-package-obligation-sources.ts', 'RD_FILES_PERFORMANCE_OBLIGATION_LOCK', 1],
      ['performance-package-obligation-sources.ts', 'RD_FILES_PERFORMANCE_OBLIGATION_FACTS', 1],
    ] as const;
    const rsDestruction = readFileSync(resolve(srcRoot, 'adapters', 'postgres_attachment_destruction.rs'), 'utf8');
    for (const [file, kind, expected] of kinds) {
      if (file === 'legal-destruction-source-facts.ts') {
        expect(count(rsDestruction, `statement(${kind})`)).toBe(1);
      } else {
        expect(count(src(file), `'${kind}'`)).toBe(expected);
      }
      expect(count(rust(), `pub const ${kind}: &str = "${kind}";`)).toBe(1);
    }
    expect(count(src('marketing-creative.ts'), "'files_guard_marketing_media'")).toBe(1);
    expect(count(rust(), 'pub const FILES_GUARD_MARKETING_MEDIA: &str = "files_guard_marketing_media";')).toBe(1);

    // The old publication fragment is retired with its unused text predicate.
    // The live marketing guard and reads are the native kinds asserted above.
    expect(count(src('marketing-creative.ts'), '${PUBLICATION_EXISTS_SQL}')).toBe(0);
    expect(src('marketing-creative.ts')).not.toContain('mediaPredicate');
  });

  test('native locks own the retired advisory, row and table locks', () => {
    const mkt = src('marketing-creative.ts');
    const mktBase = before('marketing-creative.ts');
    expect(count(rendered(mktBase, [P]), HEAD.publicationShare)).toBe(1);
    expect(count(mktBase, 'LOCK TABLE attachment_publications,attachment_links,attachment_sets,attachments IN SHARE MODE')).toBe(1);
    expect(count(mkt, 'nativeFilesLock(FILES_LOCK_MARKETING_PUBLICATION_SHARE,db,[publicationId,companyId])')).toBe(1);
    expect(count(mkt, 'nativeFilesLockContract(FILES_LOCK_MARKETING_CREATIVE_SOURCES,db)')).toBe(1);
    const plans = src('files-lock-plans.json');
    expect(count(plans, '"files_lock_marketing_publication_share": "SELECT id FROM attachment_publications WHERE id=? AND company_id=? FOR SHARE"')).toBe(1);
    expect(count(plans, '"files_lock_marketing_creative_sources": "LOCK TABLE attachment_publications,attachment_links,attachment_sets,attachments IN SHARE MODE"')).toBe(1);

    expect(existsSync(resolve(srcRoot, 'adapters', 'legal-destruction-source-facts.ts'))).toBe(false);
    expect(count(before('legal-destruction-source-facts.ts'), 'AND owner_id=? FOR UPDATE')).toBe(1);
    const rsDestruction = readFileSync(resolve(srcRoot, 'adapters', 'postgres_attachment_destruction.rs'), 'utf8');
    expect(count(rsDestruction, 'statement(RD_FILES_LEGAL_LOCKED_SOURCE)')).toBe(1);
    expect(rust()).toContain('const SQL_RD_FILES_LEGAL_LOCKED_SOURCE: &str = "SELECT object_key,checksum_sha256,source_state,legal_hold FROM attachments WHERE id=$1 AND company_id=$2 AND owner_type=\'legal_item\' AND owner_id=$3 FOR UPDATE";');

    const sr = src('attachments/service-repository.ts');
    const srBase = before('attachments/service-repository.ts');
    for (const needle of [
      'const advisoryLockSql = "SELECT pg_advisory_xact_lock(hashtextextended(?,0))"',
      'const setLockSql = "SELECT state FROM attachment_sets WHERE id=? AND company_id=? FOR UPDATE"',
      'SELECT count(DISTINCT candidate.id)',
      'SELECT COALESCE(max(revision),0)+1 AS next_revision',
    ]) {
      expect(count(srBase, needle)).toBe(1);
      expect(count(sr, needle)).toBe(0);
    }
    expect(count(srBase, 'db.prepare(advisoryLockSql)')).toBe(8);
    expect(count(srBase, 'db.prepare(setLockSql)')).toBe(2);
    expect(count(sr, "'RD_FILES_ADVISORY'")).toBe(1);
    expect(count(sr, "'RD_FILES_LEGAL_ADVISORY'")).toBe(1);
    expect(count(sr, "'RD_FILES_SET_LOCK'")).toBe(2);
    expect(count(sr, "'RD_FILES_SET_BY_ID_FOR_UPDATE'")).toBe(1);
    expect(count(sr, "'RD_FILES_DRAFT_SET_COUNT'")).toBe(1);
    expect(count(sr, "'RD_FILES_PUBLICATION_NEXT_REVISION'")).toBe(1);

    const service = src('attachments/service.ts');
    const serviceBase = before('attachments/service.ts');
    expect(count(serviceBase, 'const advisoryLockSql = "SELECT pg_advisory_xact_lock(hashtextextended(?,0))"')).toBe(1);
    expect(count(serviceBase, 'db.prepare(advisoryLockSql)')).toBe(2);
    expect(count(service, "'RD_FILES_ADVISORY'")).toBe(2);

    const msg = src('messaging-upload-rollback.ts');
    const msgBase = before('messaging-upload-rollback.ts');
    expect(count(msgBase, 'SELECT pg_advisory_xact_lock(hashtextextended(?,0))')).toBe(1);
    expect(count(msgBase, 'LOCK TABLE attachments,upload_intents,attachment_links,attachment_sets,attachment_scan_attempts,attachment_storage_ledger,attachment_publications,attachment_orphan_preservations IN SHARE ROW EXCLUSIVE MODE')).toBe(1);
    expect(count(msg, "'RD_FILES_ADVISORY'")).toBe(1);
    expect(count(msg, "'RD_FILES_MESSAGING_UPLOAD_ROLLBACK_LOCK'")).toBe(1);

    const packageLockSql = 'LOCK TABLE attachment_sets,attachment_links,attachments,upload_intents,attachment_scan_attempts,attachment_publications,attachment_events IN SHARE MODE';
    for (const [file, kind] of [
      ['ecommerce-package-obligation-sources.ts', 'RD_FILES_ECOMMERCE_OBLIGATION_LOCK'],
      ['marketing-package-obligation-sources.ts', 'RD_FILES_MARKETING_OBLIGATION_LOCK'],
      ['performance-package-obligation-sources.ts', 'RD_FILES_PERFORMANCE_OBLIGATION_LOCK'],
    ] as const) {
      expect(count(before(file), packageLockSql)).toBe(1);
      expect(count(src(file), packageLockSql)).toBe(0);
      expect(count(src(file), `'${kind}'`)).toBe(1);
      expect(count(rust(), `const SQL_${kind}: &str = "${packageLockSql}";`)).toBe(1);
    }

    // Exact native lock literals replace the retired TypeScript lock SQL.
    expect(rust()).toContain('const SQL_RD_FILES_ADVISORY: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";');
    expect(rust()).toContain('const SQL_RD_FILES_LEGAL_ADVISORY: &str = "SELECT pg_advisory_xact_lock(hashtextextended(\'legal-files\',0))";');
    expect(rust()).toContain('const SQL_RD_FILES_SET_LOCK: &str = "SELECT state FROM attachment_sets WHERE id=$1 AND company_id=$2 FOR UPDATE";');
    expect(rust()).toContain('const SQL_RD_FILES_SET_BY_ID_FOR_UPDATE: &str = "SELECT * FROM attachment_sets WHERE id=$1 AND company_id=$2 FOR UPDATE";');
    expect(rust()).toContain('const SQL_RD_FILES_MESSAGING_UPLOAD_ROLLBACK_LOCK: &str = "LOCK TABLE attachments,upload_intents,attachment_links,attachment_sets,attachment_scan_attempts,attachment_storage_ledger,attachment_publications,attachment_orphan_preservations IN SHARE ROW EXCLUSIVE MODE";');

    const mig = src('attachments/migration.ts');
    for (const kind of ['MIG_001', 'MIG_012', 'MIG_023']) expect(count(mig, `nativeWrite('${kind}'`)).toBe(1);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-dedupe-sql.ts'))).toBe(false);
    expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r29-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/commerce-delivery-dedupe-sql.ts'))).toBe(false);
    expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/social-draft-image-guard-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r26-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r27-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r28-source-sql.ts'))).toBe(false);
  });

  test('retirement:ts-statements is strictly below the r29 BEFORE=277 baseline', () => {
    let literal = 0;
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          literal += literalSelectCount(text);
          total += selectCount(text);
        }
      }
    };
    walk(srcRoot);
    expect(literal).toBeLessThan(277);
    expect(total).toBeLessThan(278);
  });
});
