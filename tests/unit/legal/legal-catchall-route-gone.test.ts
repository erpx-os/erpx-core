import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

/**
 * Legal holdings catch-all route-retirement pin (current truth, r16w18).
 *
 * `POST /api/v1/holdings/{holdingSlug}/legal` is served owner-side by the
 * single action dispatcher `legal_catchall_http`, which selects the
 * already-ported family services (records, operations, features,
 * governance, law-corpus, references, signing, trust, retention, ai) in
 * retained-route order. Every GET read is served owner-side by the
 * auxiliary catch-all router (`UNPORTED_READS` is empty), the records
 * router, rule-impact and processing-status. The legal-portal catch-all
 * entry is served by `native_r3_legal_portal` (its quick-access sibling
 * entry is pinned by `legal-portal-quick-access-route-gone.test.ts` and
 * is not duplicated here).
 *
 * Owner ports now also cover binary downloads (`legal_http_downloads`),
 * upload staging + inspection (`legal_http_uploads`), `source.attach`
 * (`legal_http_sources`), records settings/create/update
 * (`legal_http_records_write` via `postgres_legal_records_write`) and the
 * bare register/detail reads (auxiliary `Register`/`Detail`). Release-
 * acceptance writes moved to the platform-administration owner router.
 *
 * Landed (r18 legal bind): PDA mounts the dispatcher service + family
 * backends + downloads/uploads/sources routers, the §4 gateway pins are
 * present, and the TS handler + app re-export + lib gate are deleted.
 * Waivers: W-WAVE3 (plan-only statement replies stay unpinned),
 * W-SSR (screen presenter overlay removed), W-REFERENCES (person/expense
 * target reads fail closed), W-UPLOAD-STAGING (staging ports fail
 * closed; inspect works), W-SOURCES (cross-owner ports fail closed).
 */
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const DISPATCHER =
  'modules/legal/server/src/adapters/legal_catchall_http.rs';
const AI_APP = 'modules/legal/server/src/application/legal_ai.rs';
const AI_POSTGRES =
  'modules/legal/server/src/adapters/postgres_legal_ai.rs';
const AI_HTTP = 'modules/legal/server/src/adapters/legal_http_ai.rs';
const OPERATIONS_HTTP =
  'modules/legal/server/src/adapters/legal_http_operations.rs';
const AUX_HTTP = 'modules/legal/server/src/adapters/legal_http_auxiliary.rs';
const AUX_APP = 'modules/legal/server/src/application/auxiliary.rs';
const PORTAL_HTTP =
  'modules/legal/server/src/adapters/native_r3_legal_portal/http.rs';
const COMPOSITION = 'platform/composition/src/private_development_api.rs';
const GATEWAY_PATHS = 'scripts/local/native-api-paths.json';

const HOLDINGS_HANDLER =
  'modules/legal/ui/src/routes/api/v1/holdings/[holdingSlug]/legal/[[...path]]/route.ts';
const HOLDINGS_REEXPORT =
  'apps/legal/src/app/api/v1/holdings/[holdingSlug]/legal/[[...path]]/route.ts';
const PORTAL_HANDLER =
  'products/legal-portal/ui/src/routes/api/legal-portal/[holdingSlug]/[[...path]]/route.ts';

describe('legal catch-all POST dispatcher', () => {
  it('mounts the exact public path and selects every ported family', () => {
    const http = read(DISPATCHER);
    expect(http).toContain(
      '"/api/v1/holdings/{holding_slug}/legal"',
    );
    expect(http).toContain('pub fn select_family(action: &str)');
    expect(http).toContain('pub const RECORDS_ACTIONS');
    for (const action of [
      '"document"',
      '"hold.create"',
      '"executed.review"',
      '"approval.open"',
      '"executed.import"',
      '"document.import"',
      '"document.inspect"',
      '"finance.prepare"',
    ]) {
      expect(http).toContain(action);
    }
    for (const family of [
      'LegalCatchallFamily::Features',
      'LegalCatchallFamily::Governance',
      'LegalCatchallFamily::LawCorpus',
      'LegalCatchallFamily::References',
      'LegalCatchallFamily::Signing',
      'LegalCatchallFamily::Trust',
      'LegalCatchallFamily::Retention',
      'LegalCatchallFamily::Ai',
      'LegalCatchallFamily::Operations',
    ]) {
      expect(http).toContain(family);
    }
  });

  it('fails closed when a family is unmounted and strips records context', () => {
    const http = read(DISPATCHER);
    expect(http).toContain('"LEGAL_UNAVAILABLE"');
    expect(http).toContain('fn strip_records_context(');
    expect(http).toContain('map.remove("context")');
    expect(http).toContain('"Unknown Legal action."');
  });

  it('exports the dispatcher and AI contracts from the public surface', () => {
    expect(read('modules/legal/server/src/public/mod.rs')).toContain(
      'pub mod legal_catchall_http;',
    );
    expect(read('modules/legal/server/src/public/mod.rs')).toContain(
      'pub mod legal_ai_http;',
    );
    expect(read('modules/legal/server/src/public/legal_catchall_http.rs')).toContain(
      'legal_catchall_router',
    );
  });
});

describe('legal AI commands are ported', () => {
  it('parses and executes ai.generate and ai.apply in the application layer', () => {
    const app = read(AI_APP);
    expect(app).toContain('pub fn parse_ai_command');
    expect(app).toContain('execute_ai_queue_command');
    expect(app).toContain('execute_ai_apply_command');
    expect(app).toContain('"LEGAL_AI_DISABLED"');
    expect(app).toContain('"LEGAL_AI_CONFLICT"');
    expect(app).toContain('"legal.ai.queue"');
    expect(app).toContain('"legal.ai.apply"');
  });

  it('owns the proposal and document SQL in Rust and serves the family route', () => {
    const postgres = read(AI_POSTGRES);
    expect(postgres).toContain('INSERT INTO legal_ai_proposals');
    expect(postgres).toContain('INSERT INTO legal_documents');
    expect(postgres).toContain("state='accepted'");
    expect(postgres).toContain('pub async fn execute_ai(');
    expect(read(AI_HTTP)).toContain(
      '"/api/v1/holdings/{holding_slug}/legal/ai/commands"',
    );
  });

  it('no longer lists ai actions as unported operations', () => {
    const operations = read(OPERATIONS_HTTP);
    const block = operations.slice(
      operations.indexOf('pub const UNPORTED_OPERATIONS'),
      operations.indexOf('];', operations.indexOf('pub const UNPORTED_OPERATIONS')),
    );
    expect(block).not.toContain('"ai.apply"');
    expect(block).not.toContain('"ai.generate"');
    expect(block).not.toContain('"source.attach"');
    expect(block).toContain('"signing.*"');
  });
});

describe('legal catch-all GET reads are ported', () => {
  it('keeps the auxiliary read list empty and parses every retained read', () => {
    expect(read(AUX_HTTP)).toContain('pub const UNPORTED_READS: [&str; 0] = [];');
    const app = read(AUX_APP);
    for (const read_name of [
      'LegalAuxiliaryRead::Workspace',
      'LegalAuxiliaryRead::People',
      'LegalAuxiliaryRead::RuntimeHealth',
      'LegalAuxiliaryRead::ReleaseAcceptance',
      'LegalAuxiliaryRead::LawCorpus',
      'LegalAuxiliaryRead::Knowledge',
      'LegalAuxiliaryRead::Governance',
      'LegalAuxiliaryRead::Retention',
      'LegalAuxiliaryRead::Trust',
      'LegalAuxiliaryRead::Reports',
      'LegalAuxiliaryRead::Approval',
      'LegalAuxiliaryRead::FeatureDetail',
      'LegalAuxiliaryRead::RegisterExport',
      'LegalAuxiliaryRead::EvidenceBundle',
      'LegalAuxiliaryRead::HoldPreview',
      'LegalAuxiliaryRead::AiHistory',
      'LegalAuxiliaryRead::SavedViews',
      'LegalAuxiliaryRead::ExecutedCopies',
      'LegalAuxiliaryRead::References',
    ]) {
      expect(app).toContain(read_name);
    }
  });
});

describe('legal-portal catch-all entry (quick-access pinned by sibling)', () => {
  it('mounts every served portal subpath and method in Rust', () => {
    const http = read(PORTAL_HTTP);
    for (const route of [
      '"/api/legal-portal/{holding_slug}"',
      '"/api/legal-portal/{holding_slug}/{share_id}"',
      '"/api/legal-portal/{holding_slug}/presentation-snapshot"',
      '"/api/legal-portal/{holding_slug}/{share_id}/download"',
      '"/api/legal-portal/{holding_slug}/{share_id}/upload"',
      '"/api/legal-portal/{holding_slug}/continue"',
      '"/api/legal-portal/enroll"',
    ]) {
      expect(http).toContain(route);
    }
    expect(http).toContain('"Unknown portal resource."');
  });
});

describe('legal downloads, uploads and bare reads are ported', () => {
  it('serves submissions and documents with retained binary disposition', () => {
    const http = read(
      'modules/legal/server/src/adapters/legal_http_downloads.rs',
    );
    expect(http).toContain(
      '"/api/v1/holdings/{holding_slug}/legal/submissions/{id}"',
    );
    expect(http).toContain(
      '"/api/v1/holdings/{holding_slug}/legal/documents/{id}"',
    );
    expect(http).toContain('filename=');
    expect(http).toContain("filename*=UTF-8''");
    expect(http).toContain('"private, no-store"');
  });

  it('stages uploads fail-closed with retained scanner mapping', () => {
    const http = read(
      'modules/legal/server/src/adapters/legal_http_uploads.rs',
    );
    for (const route of [
      '"/api/v1/holdings/{holding_slug}/legal/upload/{id}"',
      '"/api/v1/holdings/{holding_slug}/legal/items/{id}/executed-copies"',
      '"/api/v1/holdings/{holding_slug}/legal/documents/{id}/{kind}"',
    ]) {
      expect(http).toContain(route);
    }
    expect(http).toContain('pub const UPLOAD_BODY_LIMIT');
    const app = read('modules/legal/server/src/application/legal_uploads.rs');
    expect(app).toContain('FailClosedLegalUploadStagingPorts');
    expect(app).toContain('LEGAL_UPLOAD_REJECTED');
    expect(app).toContain('"LEGAL_SCAN_UNAVAILABLE"');
    expect(app).toContain('execute_inspect_command');
  });

  it('merges bare register/detail reads with purchases owner-side', () => {
    const app = read(AUX_APP);
    expect(app).toContain('LegalAuxiliaryRead::Register');
    expect(app).toContain('LegalAuxiliaryRead::Detail');
    expect(app).toContain('pub fn public_register_value');
    expect(app).toContain('pub fn with_purchases');
    expect(read(AUX_HTTP)).toContain(
      '"/api/v1/holdings/{holding_slug}/legal", get(read_root)',
    );
  });
});

describe('legal catch-all composition and gateway pins today', () => {
  it('mounts the already-live legal routers in composition', () => {
    const composition = read(COMPOSITION);
    for (const mount of [
      'legal_trust_router(legal_trust_targets)',
      'legal_retention_router(',
      'legal_auxiliary_router(',
      'legal_records::legal_router(legal_targets)',
      'native_r3_legal_portal::router_with_snapshot(',
      'native_r3_legal_portal::continue_router(',
      'native_r3_legal_portal::enroll_router(',
    ]) {
      expect(composition).toContain(mount);
    }
  });

  it('mounts the catch-all dispatcher and family command routers', () => {
    const composition = read(COMPOSITION);
    for (const mount of [
      'legal_catchall_router(',
      'LegalCatchallHttpService::new(',
      'legal_features_router',
      'LegalFeaturesHttpService::new(',
      'legal_governance_router',
      'LegalGovernanceHttpService::new(',
      'legal_lawcorpus_router',
      'LegalLawCorpusHttpService::new(',
      'legal_references_router',
      'LegalReferencesHttpService::new(',
      'legal_signing_router',
      'LegalSigningHttpService::new(',
      'legal_ai_router(',
      'LegalAiHttpService::new(',
      'legal_records_write_router',
      'LegalRecordsWriteHttpService::new(',
      'legal_sources_router(',
      'LegalSourcesHttpService::new(',
      'legal_download_router(',
      'legal_uploads_router(',
      'PgLegalPurchaseControls',
      'FailClosedLegalUploadStagingPorts',
      'FailClosedLegalSourcesHttpBackend',
    ]) {
      expect(composition, mount).toContain(mount);
    }
    // Operations dispatch goes through the catch-all service only; the
    // duplicate bare POST operations router must not be mounted.
    expect(composition).not.toContain('legal_operations_router(');
  });

  it('pins the served legal subpaths including the bare catch-all', () => {
    const gateway = JSON.parse(read(GATEWAY_PATHS)) as {
      holdingPaths: Array<{ method: string; path: string }>;
      holdingPrefixes: Array<string | { method: string; path: string }>;
    };
    const pinned = new Set(
      gateway.holdingPaths.map((entry) => `${entry.method} ${entry.path}`),
    );
    for (const present of [
      'GET legal/submissions/{id}',
      'GET legal/documents/{id}',
      'POST legal/documents/{id}/ocr',
      'POST legal/documents/{id}/verify',
      'GET legal/records',
      'GET legal/records/{id}',
      'POST legal/commands',
      'POST legal/native-command',
      'POST legal/trust/commands',
      'POST legal/retention/commands',
      'POST legal',
      'GET legal',
      'GET legal/{id}',
      'POST legal/upload/{id}',
      'POST legal/items/{id}/executed-copies',
      'POST legal/feature/commands',
      'POST legal/governance/commands',
      'POST legal/law-corpus/commands',
      'POST legal/references/commands',
      'POST legal/signing/commands',
      'POST legal/ai/commands',
      'POST legal/sources/commands',
      'POST legal/records-write/commands',
      'GET legal/native-lane-26/executed-copies/{item_id}',
      'GET legal/native-lane-26/trust-materials/approved',
      'GET legal/native-lane-26/trust-materials/{id}',
      'GET legal/native-lane-26/citation-chunk/{id}',
      'GET legal/native-lane-26/text-approved/{review}/{document}',
    ]) {
      expect(pinned.has(present), present).toBe(true);
    }
    // W-WAVE3: plan-only wave3 command stays unpinned.
    expect(pinned.has('POST legal/wave3-command'), 'POST legal/wave3-command').toBe(false);
  });
});

describe('legal catch-all TS handler deleted', () => {
  it('has no holdings handler, app re-export, lib gate, or css source', () => {
    for (const file of [
      HOLDINGS_HANDLER,
      HOLDINGS_REEXPORT,
      'modules/legal/ui/src/lib/native-legal.ts',
    ]) {
      expect(existsSync(resolve(root, file)), file).toBe(false);
    }
    expect(existsSync(resolve(root, PORTAL_HANDLER)), PORTAL_HANDLER).toBe(
      false,
    );
    expect(read('apps/legal/src/app/globals.css')).not.toContain(
      '[holdingSlug]/legal/[[...path]]/route.ts',
    );
    const pkg = JSON.parse(read('modules/legal/ui/package.json')) as {
      exports?: Record<string, string>;
    };
    expect(pkg.exports).not.toHaveProperty('./lib/native-legal');
    // Retained TS adapters stay (server-side transport + presenters).
    expect(
      existsSync(
        resolve(
          root,
          'modules/legal/ui/src/adapters/server/native-legal.ts',
        ),
      ),
    ).toBe(true);
  });

  it('keeps retained TS source preservation and settings/create/update', () => {
    expect(
      read('modules/legal/server/src/adapters/legal/sources.ts'),
    ).toContain('preserveAttachment');
    const service = read(
      'modules/legal/server/src/application/service.ts',
    );
    for (const action of ['"settings"', '"create"', '"update"']) {
      expect(service).toContain(`b.action === ${action}`);
    }
  });
});
