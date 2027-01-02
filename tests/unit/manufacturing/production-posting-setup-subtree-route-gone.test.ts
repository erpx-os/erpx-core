// Register [42]: TS catch-all deleted; subtree served by the native
// posting_setup_subtree_router behind exact gateway pins (712).
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const route = 'api/v1/holdings/[holdingSlug]/production/posting-setup/[...path]/route.ts';

describe('production posting-setup subtree route is retired native', () => {
  it('has no Next handler and no app re-export', () => {
    expect(existsSync(resolve(root, `modules/manufacturing/ui/src/routes/${route}`))).toBe(false);
    expect(existsSync(resolve(root, `apps/manufacturing/src/app/${route}`))).toBe(false);
  });

  const owner = (file: string) =>
    read(`modules/manufacturing/server/src/${file}.rs`).split('#[cfg(test)]')[0]!;
  const backend = owner('adapters/production_subtrees_postgres');
  const family = owner('application/posting_setup_family');
  const writer = owner('adapters/posting_setup_family_postgres');
  const ordered = (source: string, ...steps: string[]) => {
    let offset = 0;
    for (const step of steps) {
      const index = source.indexOf(step, offset);
      expect(index, step).toBeGreaterThanOrEqual(offset);
      offset = index + step.length;
    }
  };

  it('mounts the owner router for each Holding through the private API', () => {
    const api = read('platform/composition/src/private_development_api.rs');
    const mount = read('platform/composition/src/native_lane_mounts.rs');
    const bind = read('platform/composition/src/manufacturing_posting_setup.rs');
    expect(api).toContain('crate::native_lane_mounts::mount(router, config, pools, holding_product_pools)');
    ordered(mount, 'manufacturing_posting_targets.push(', 'PostingSubtreeTarget {',
      'host: holding.host.clone()', 'holding_slug: holding.registration.slug.clone()',
      'origin: format!("https://{}", holding.host)', 'manufacturing_posting_subtree_backend(',
      'pools[i + 1].clone()', 'holding.registration.holding_id.clone()',
      'router = router.merge(', 'production_subtrees::posting_setup_subtree_router(',
      'manufacturing_posting_targets,');
    ordered(bind, 'fn manufacturing_posting_subtree_backend(', 'PgPostingSubtreeBackend::new(',
      'SubtreeSessionAdapter {', 'SubtreePurchaseAdapter(');
    expect(backend).toContain('impl PostingSubtreeBackend for PgPostingSubtreeBackend');
  });

  it('keeps exact native paths and checks the origin and key before dispatch', () => {
    const http = owner('adapters/production_subtrees_http');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/production/posting-setup"');
    ordered(http, 'pub fn posting_setup_subtree_router(', 'target.host.clone(), target.holding_slug.clone()',
      '{POSTING_BASE}/profiles', 'get(get_profiles).post(post_profile_create)',
      '{POSTING_BASE}/existing"', 'get(get_existing)', '{POSTING_BASE}/charts', 'post(post_chart)',
      '{POSTING_BASE}/accounts', 'post(post_account)', '{POSTING_BASE}/periods', 'post(post_period)',
      '{POSTING_BASE}/rates', 'post(post_rate)', '{POSTING_BASE}/existing/confirm', 'post(post_existing_confirm)',
      '{POSTING_BASE}/profiles/{{profile_id}}/decide', 'post(post_profile_review)');
    ordered(http, 'fn posting_post_target', 'lookup(&state.targets, headers, slug)?',
      'check_origin(headers, &target.origin)?', 'macro_rules! posting_write',
      'posting_post_target(&state, request.headers(), &slug)?', 'require_key(request.headers())?',
      'input_object(request).await?', 'StatusCode::CREATED', 'posting_write!(post_rate, confirm_rate)',
      'posting_write!(post_existing_confirm, confirm_existing)', 'async fn post_profile(',
      'posting_post_target(state, request.headers(), slug)?', 'target.backend.accounting_available()',
      'require_key(request.headers())?', 'profile_input(&body, review_id.is_some())', '.accounting_profile(');
  });

  it('checks existing mapping authority, replay and transactional owner effects', () => {
    ordered(backend, "fn existing<'a>", 'actor.has_permission("finance.read")',
      'actor.has_permission("finance.write")', 'flags_all(&flags, |value| value.history)',
      'confirmation_image(', 'existing_image(&parts)', '"canConfirm":', 'value.new_work',
      "fn confirm_existing<'a>", 'require_write_authority(&actor)?', 'PgUnitOfWork::new(',
      'let facts = probe.facts().await?', 'if prior_receipt.0', 'value.history', 'value.new_work',
      'confirm_existing(&input, &key_owned, &company, &mut repository)');
    ordered(family, 'pub async fn confirm_existing', 'validate_existing_confirm(raw)?',
      '.replay(', 'guard_existing_confirm(', 'repository.commit(&request, key)');
    ordered(backend, 'impl ExistingConfirmRepository for PgExistingConfirm', "fn commit<'a>",
      'sqlx::query(RECEIPTS_INSERT_SQL)', 'INSERT INTO commerce_mfg_existing_posting_confirmations',
      'sqlx::query(AUDIT_INSERT_SQL)', 'sqlx::query(OUTBOX_INSERT_SQL)', 'SET CONSTRAINTS ALL IMMEDIATE');
  });

  it('binds the profile and prerequisite guards to the public owner writer', () => {
    expect(owner('public/posting_setup_family')).toContain('PgPostingFamilyCommand');
    ordered(backend, 'async fn create_prerequisite_kind(', 'require_write_authority(&actor)?',
      'actor.has_permission(kind.permission())', 'PgUnitOfWork::new(', 'value.new_work',
      'PgPostingFamilyCommand::new(', 'create_prerequisite(kind,', 'posting_profiles_view(',
      'fn accounting_available(&self) -> bool {', 'true', "fn accounting_profile<'a>",
      'create_profile(', 'review_profile(');
    ordered(family, 'validate_family_request(kind, raw)?', 'repository.receipt(key, operation)',
      'repository.snapshot()', 'guard_before_create(', 'repository.create(kind,',
      'created_reference_matches(', 'unchanged_before_creation(');
  });

  it('locks rate confirmation before the receipt read and records the write in the same unit', () => {
    expect(owner('domain/posting_setup_family')).toContain('Self::Rate => "finance.approve"');
    ordered(backend, "fn confirm_rate<'a>", 'self.create_prerequisite_kind(&request, PostingKind::Rate');
    ordered(writer, 'async fn create_rate(', 'rate_is_zero(quote)', 'sqlx::query(RATE_INSERT_SQL)',
      'impl FamilyCommandRepository for PgPostingFamilyCommand', "fn receipt<'a>", 'self.ready().await?',
      'if operation == PostingKind::Rate.operation()', 'LOCK TABLE company_fx_rates IN ROW EXCLUSIVE MODE',
      '.execute(&mut *self.connection)', 'RECEIPT_RECORD_SQL', "fn create<'a>",
      'PostingKind::Rate => self.create_rate(input, &id).await?', 'self.ledger(kind, key, &id, &request_hash)');
    ordered(writer, 'async fn ledger(', 'sqlx::query(RECEIPTS_INSERT_SQL)',
      'sqlx::query(AUDIT_INSERT_SQL)', 'sqlx::query(OUTBOX_INSERT_SQL)');
  });

  it('routes every subpath to native by exact gateway entries', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    const pins = config.holdingPaths.filter((e) => e.path.startsWith('production/posting-setup/'));
    expect(pins).toEqual([
      { method: 'GET', path: 'production/posting-setup/prerequisites' },
      { method: 'GET', path: 'production/posting-setup/profiles' },
      { method: 'POST', path: 'production/posting-setup/profiles' },
      { method: 'GET', path: 'production/posting-setup/existing' },
      { method: 'POST', path: 'production/posting-setup/existing/confirm' },
      { method: 'POST', path: 'production/posting-setup/charts' },
      { method: 'POST', path: 'production/posting-setup/accounts' },
      { method: 'POST', path: 'production/posting-setup/periods' },
      { method: 'POST', path: 'production/posting-setup/rates' },
      { method: 'POST', path: 'production/posting-setup/profiles/{id}/decide' },
    ]);
  });
});
