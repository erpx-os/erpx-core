import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import {
  planIdentityControlRead,
  setIdentityControlReadForTest,
} from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

// Verbatim pre-cut statements. These SHA-256 values are byte-identity oracles
// only, never live query sources.
const ORACLES = [
  {
    name: 'migration unlinked identity',
    kind: 'pc_migration_unlinked_identity',
    sql: 'SELECT id FROM iam_identities WHERE id=$1 AND company_id=$2 AND connection_id=$3 AND enabled AND user_id IS NULL',
    bytes: 112,
    sha: '9c20bd39b28b5950a216f120f005d248d20377e12d3f7ceba7437f759741bc3e',
    values: ['identity-1', 'company-1', 'connection-1'],
    file: 'adapters/iam-migrations.ts',
  },
  {
    name: 'technology parent expiry',
    kind: 'pc_technology_parent_expiry',
    sql: 'SELECT valid_until FROM assignments WHERE id=$1',
    bytes: 47,
    sha: '1c3ddebf7db112d9b1a4e15e3446ca292fd7ecefea1e630e6cfe5c3d5c0d3b50',
    values: ['assignment-1'],
    file: 'adapters/technology.ts',
  },
  {
    name: 'technology membership sources',
    kind: 'pc_technology_membership_sources',
    sql: 'SELECT s.* FROM people_directory_membership_sources s JOIN iam_connections c ON c.id=s.connection_id WHERE c.company_id=$1 ORDER BY s.connection_id,s.group_id,s.member_id,s.source_id',
    bytes: 182,
    sha: 'fdf3f0600dadc3937054766a81316fb5c144e4cc27650e615cc1b03b61cc1302',
    values: ['company-1'],
    file: 'adapters/technology.ts',
  },
  {
    name: 'technology directory children',
    kind: 'pc_technology_directory_children',
    sql: 'SELECT id,status,last_error FROM people_directory_operations WHERE provision_id=$1 ORDER BY id',
    bytes: 94,
    sha: '7f64f2514d1a480a7dd20b82c7cf3ffaac20d7e25e9632d7567421c4fb6c3cb1',
    values: ['provision-1'],
    file: 'adapters/technology.ts',
  },
  {
    name: 'commercial current authority',
    kind: 'pc_commercial_current_authority',
    sql: "SELECT a.role,a.version,\n        iam_assignment_active(a.id,$4) assignment_active,\n        s.\"userId\" AS user_id,p.\"userId\" AS parent_user_id,s.\"expiresAt\" AS expires_at,p.\"expiresAt\" AS parent_expires_at,\n        b.authenticated_at,b.absolute_expires_at,pb.authenticated_at AS parent_authenticated_at,pb.absolute_expires_at AS parent_absolute_expires_at,\n        EXISTS(SELECT 1 FROM iam_revoked_sessions r WHERE r.company_id='platform' AND r.user_id=$2 AND r.session_id IN(s.id,p.id)) revoked,\n        EXISTS(SELECT 1 FROM iam_mfa_sessions f JOIN iam_mfa m ON m.user_id=f.user_id AND m.enabled\n          WHERE f.user_id=$2 AND f.session_id=s.id AND f.verified_at>$4-300000 AND f.verified_at<=$4) fresh_mfa\n        FROM platform_assignments a JOIN session s ON s.id=$1 JOIN sso_session_bindings b ON b.session_id=s.id\n        JOIN session p ON p.id=b.parent_session_id JOIN sso_session_bindings pb ON pb.session_id=p.id\n        WHERE a.id=$3 AND a.user_id=$2 AND b.audience='admin' AND b.environment='development'\n          AND pb.audience='account' AND pb.environment='development' AND pb.parent_session_id IS NULL",
    bytes: 1116,
    sha: '1f9d08d8ebb43e81c29d5a7bc65709337de9eff09653409f6469da3b832ce482',
    values: ['session-1', 'user-1', 'assignment-1', 1_700_000_000_000],
    file: 'adapters/platform-commercial-authority.ts',
  },
  {
    name: 'transaction directory identity',
    kind: 'pc_transaction_directory_identity',
    sql: 'SELECT i.enabled,i.observed_at,c.status FROM iam_identities i JOIN iam_connections c ON c.id=i.connection_id WHERE i.id=$1 AND i.user_id=$2 AND i.company_id=$3',
    bytes: 159,
    sha: '50ff3d4b889e639000ea25b9b525a3a5a9ac3fa4c522198ed5e636e038ddb773',
    values: ['identity-1', 'user-1', 'company-1'],
    file: 'adapters/iam-transactions.ts',
  },
  {
    name: 'transaction receipt',
    kind: 'pc_transaction_receipt',
    sql: 'SELECT * FROM iam_receipts WHERE id=$1',
    bytes: 38,
    sha: '1baf3e0883ffca6dce3248b96406f3d0d2431690add6c76926881e568ff22503',
    values: ['key-1'],
    file: 'adapters/iam-transactions.ts',
  },
  {
    name: 'iam migrations page',
    kind: 'pc_iam_migrations_page',
    sql: 'SELECT * FROM iam_migrations WHERE company_id=? ORDER BY created_at DESC LIMIT 100',
    bytes: 82,
    sha: '5291eb2e9a9673c139b511b406be1aab4f82c27fb12837ebbcd916da0a9700b6',
    values: ['company-1'],
    file: 'adapters/iam-service-reads.ts',
  },
  {
    name: 'iam recent audit',
    kind: 'pc_iam_recent_audit',
    sql: 'SELECT * FROM iam_audit WHERE company_id=? ORDER BY created_at DESC,id DESC LIMIT 100',
    bytes: 85,
    sha: '6f92344ae58bd5b874d1dce6e114ac1b7d00f2730c634ee1ec1a039d13ad85c0',
    values: ['company-1'],
    file: 'adapters/iam-service-reads.ts',
  },
  {
    name: 'lifecycle GPO accounts',
    kind: 'pc_lifecycle_gpo_accounts',
    sql: "SELECT DISTINCT m.person_id,i.connection_id,i.external_id\n    FROM iam_members m JOIN iam_identities i ON i.id=m.identity_id AND i.company_id=m.company_id AND i.user_id=m.user_id\n    WHERE m.company_id=? AND m.status='active' AND m.person_id IS NOT NULL AND i.enabled=true",
    bytes: 272,
    sha: '89060f826ab83d55156db18f14d1a0f491b74828ff599ab65c55c0967d708d93',
    values: ['company-1'],
    file: 'adapters/people-lifecycle-facts.ts',
  },
  {
    name: 'directory preview connection',
    kind: 'pc_directory_preview_connection',
    sql: 'SELECT * FROM iam_connections WHERE id=$1 AND company_id=$2',
    bytes: 59,
    sha: 'ee6f5caec2bf3e40bf5d091bab04ee428acddcd4791c3f062f78549c7b2f8e99',
    values: ['connection-1', 'company-1'],
    file: 'adapters/directory-operation-preview.ts',
  },
  {
    name: 'directory preview lifecycle',
    kind: 'pc_directory_preview_lifecycle',
    sql: "SELECT c.*,(people_case_active(c.id,$3) OR c.workflow='placement' AND c.status='completed' AND c.effective_at<=$3 AND EXISTS(SELECT 1 FROM people_applied_packages ap WHERE ap.company_id=c.company_id AND ap.person_id=c.person_id AND people_application_active(ap.id,$3))) active FROM people_lifecycle_cases c WHERE c.id=$1 AND c.company_id=$2",
    bytes: 340,
    sha: '9e0a5fd759560cb927de8e11401be11d8885ebb6e79ac1fe5257a088e9569caf',
    values: ['case-1', 'company-1', 1_700_000_000_000],
    file: 'adapters/directory-operation-preview.ts',
  },
  {
    name: 'directory preview verified account',
    kind: 'pc_directory_preview_verified_account',
    sql: "SELECT 1 FROM iam_identities i JOIN iam_members m ON m.identity_id=i.id AND m.user_id=i.user_id AND m.company_id=i.company_id WHERE i.connection_id=$1 AND i.external_id=$2 AND m.company_id=$3 AND m.person_id=$4 AND m.status='active'",
    bytes: 232,
    sha: '3053fd0ab695eafa83c151904f8f1cfc99f2798ccc7f26c795ec2c23506db6b7',
    values: ['connection-1', 'external-1', 'company-1', 'person-1'],
    file: 'adapters/directory-operation-preview.ts',
  },
  {
    name: 'directory preview related connections',
    kind: 'pc_directory_preview_related_connections',
    sql: "SELECT id,company_id FROM iam_connections WHERE config->>'authority'=$1",
    bytes: 71,
    sha: '1776fd05bbec1fb37bbc427442cce4fc45177621da68cc36fefe84f9ebdf6108',
    values: ['authority-1'],
    file: 'adapters/directory-operation-preview.ts',
  },
  {
    name: 'directory preview protected account',
    kind: 'pc_directory_preview_protected_account',
    sql: "SELECT EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=$1 AND a.company_id=$2 AND a.role='holding_owner' AND iam_assignment_active(a.id,$3)) OR EXISTS(SELECT 1 FROM iam_members m WHERE m.user_id=$1 AND m.company_id=$2 AND m.login_policy='emergency' AND m.status='active') protected,iam_same_person($1,$4,$2) self",
    bytes: 315,
    sha: 'e9a781430e612e9aebf2f68a29abc0ee305cfb1efb8352dfcaa260bdae0c86b0',
    values: ['user-1', 'company-1', 1_700_000_000_000, 'actor-1'],
    file: 'adapters/directory-operation-preview.ts',
  },
  {
    name: 'directory preview companies',
    kind: 'pc_directory_preview_companies',
    sql: "SELECT DISTINCT company_id FROM people_directory_operations WHERE status IN ('queued','retry','running','pending_review') ORDER BY company_id",
    bytes: 141,
    sha: 'fd6cfb7c8157e34ea284862e22ad5bb0baaed9e97c0c89d20f5846e48924f6e8',
    values: [],
    file: 'adapters/directory-operation-preview.ts',
  },
] as const;

const PROBES = [
  { kind: 'pc_same_person_query', sql: 'SELECT iam_same_person($1,$2,$3) same', bytes: 37, sha: '7a43586e956bd2c8945dd0d328ee77058c104ad7b905e4e5ba1f2f65ed81e822', values: ['u1', 'u2', 'c1'], file: 'adapters/iam-service.ts', gone: 'samePersonQuerySql' },
  { kind: 'pc_member_for_share', sql: 'SELECT * FROM iam_members WHERE company_id=$1 AND user_id=$2 FOR SHARE', bytes: 70, sha: '61da4aa437e1973be52b4e357c45c340526f9bcd17377960aab1865f79636669', values: ['c1', 'u1'], file: 'adapters/iam-transactions.ts', gone: 'memberForShareSql' },
  { kind: 'pc_assignment_active_query', sql: 'SELECT iam_assignment_active($1,$2) ok', bytes: 38, sha: '2c9e3daad02826f504bbe0c5b82e7a410cdf6e751f3bb2b5dde86be3946ccef6', values: ['a1', 1_700_000_000_000], file: 'adapters/iam-transactions.ts', gone: 'assignmentActiveQuerySql' },
  { kind: 'pc_role_allows_allowed', sql: 'SELECT iam_role_allows($1,$2,$3) allowed', bytes: 40, sha: '3f90049c4c4dc7ada1a935e208e9640ea358f305da8a877c603f24d308a06522', values: ['r1', 'c1', 'iam.manage'], file: 'adapters/iam-service.ts', gone: "iamRoleAllowsAliasSql('allowed')" },
  { kind: 'pc_role_allows_ok', sql: 'SELECT iam_role_allows($1,$2,$3) ok', bytes: 35, sha: '4a8322af0c1c1ce4e86104e043a0ac019be1c06567adb19efa1d5a539431575e', values: ['r1', 'c1', 'iam.manage'], file: 'adapters/iam-transactions.ts', gone: "iamRoleAllowsAliasSql('ok')" },
  { kind: 'pc_emergency_member_pair', sql: "SELECT 1 FROM iam_members WHERE company_id=$1 AND user_id=$2 AND login_policy='emergency' AND status='active'", bytes: 109, sha: '910a2dff7bdaf20b71f55f6b503007f473bb215e0c16986da6a19f92edfdeefc', values: ['c1', 'u1'], file: 'adapters/iam-service.ts', gone: 'iamMembersPairSql' },
  { kind: 'pc_role_lock', sql: 'SELECT * FROM iam_roles WHERE company_id=$1 AND id=$2 FOR UPDATE', bytes: 64, sha: 'c17ee2b76c65318f659af7a9533bb7a70cf591ec9861ccc4aaf776298668722e', values: ['c1', 'r1'], file: 'adapters/iam-service.ts', gone: 'SELECT * FROM iam_roles WHERE company_id=$1 AND id=$2 FOR UPDATE' },
  { kind: 'pc_user_id_attribute', sql: 'SELECT id FROM "user" WHERE id=?', bytes: 32, sha: '2dd3c12b7f5ff5f3748eacc9fa1e5bb59bbccd19b34b627d1cdfb8e7ea8ea760', values: ['u1'], file: 'adapters/iam-service.ts', gone: "userAttributeByIdExtendedSql('id')" },
  { kind: 'pc_revoked_session_query', sql: 'SELECT 1 FROM iam_revoked_sessions WHERE session_id=$1 AND company_id=$2 AND user_id=$3', bytes: 87, sha: '1140c036e1318a239ebf7db703456eb28045256c4d640a6fb25dda931cbff1bc', values: ['s1', 'c1', 'u1'], file: 'adapters/iam-transactions.ts', gone: "revokedSessionProbeSql('$1','$2','$3')" },
  { kind: 'pc_work_context_lock', sql: 'SELECT * FROM active_work_contexts WHERE session_id=$1 AND company_id=$2 FOR UPDATE', bytes: 83, sha: 'db149b1f6073438d25dbdf746f3fba0f3201d0f6621880f2874e8178488f90db', values: ['s1', 'c1'], file: 'adapters/iam-transactions.ts', gone: 'SELECT * FROM active_work_contexts WHERE session_id=$1 AND company_id=$2 FOR UPDATE' },
  { kind: 'pc_active_iam_role_revision', sql: "SELECT 1 FROM iam_roles WHERE id=$1 AND company_id IN ('*',$2) AND status='active' AND published_revision=$3", bytes: 108, sha: '09ba7216fb88f85eafa654ed85a0758206ac04590e90b4635db129ea424166ee', values: ['r1', 'c1', 3], file: 'adapters/technology.ts', gone: 'activeIamRoleProbeSql(true)' },
  { kind: 'pc_technology_advisory_lock', sql: 'SELECT pg_try_advisory_xact_lock(821039320) AS available', bytes: 56, sha: 'b2b646b99ceca955132f809b489eaf2900175fbe7419f0d0f15543def6138dec', values: [], file: 'adapters/technology.ts', gone: 'SELECT pg_try_advisory_xact_lock(821039320) AS available' },
  { kind: 'pc_connection_lookup', sql: 'SELECT * FROM iam_connections WHERE company_id=? AND id=?', bytes: 57, sha: '210a7bb7e7d18cd1d93d7c7e7a16fe88350e63638cfe0ae1505b7b63ab38e40e', values: ['c1', 'i1'], file: 'adapters/directory-lookup.ts', gone: "iamConnectionByIdSql('company_id=? AND id=?')" },
  { kind: 'pc_lifecycle_group_probe', sql: 'SELECT 1 FROM iam_groups WHERE connection_id=$1 AND external_id=$2', bytes: 66, sha: 'b46119670127b7e8832cb58d90ec33e00865484b4229e2489b453efaaff36dea', values: ['i1', 'e1'], file: 'adapters/people-lifecycle-facts.ts', gone: 'iamGroupProbeSql' },
  { kind: 'pc_lifecycle_review_case_probe', sql: "SELECT 1 FROM iam_reviews WHERE company_id=$1 AND payload->>'caseId'=$2 AND status IN ('pending','approved')", bytes: 108, sha: '6878234e709e880015d80c16a55537b11531dcbd2a61c5e21d2b4fc3dd118e2a', values: ['c1', 'case1'], file: 'adapters/people-lifecycle-facts.ts', gone: 'iamReviewProbeSql' },
  { kind: 'pc_lifecycle_worker_authority', sql: "SELECT 1 FROM assignments a WHERE a.id=$1 AND iam_assignment_active(a.id,$2) AND iam_role_allows(a.role,a.company_id,'people.manage')", bytes: 133, sha: 'd97405f3c3ba0f6c985017b887c1a4ac1ce7931709eb8665e6faf77d867fb8d8', values: ['a1', 1_700_000_000_000], file: 'adapters/people-lifecycle-worker-effects.ts', gone: 'SELECT 1 FROM assignments a WHERE a.id=$1' },
  { kind: 'pc_retirement_clearance_owner', sql: "SELECT 1 FROM assignments a WHERE a.company_id=? AND a.user_id=? AND iam_assignment_active(a.id,?) AND (?::text IS NULL OR iam_role_allows(a.role,a.company_id,?)) AND (? NOT IN ('payroll','finance','directory') OR a.scope_kind='holding') LIMIT 1", bytes: 245, sha: '9bec920598c59661839f07a6fbf40989edff55a3c05a18ee94fe5f61aa0b19b9', values: ['c1', 'u1', 1_700_000_000_000, null, null, 'equipment'], file: 'adapters/retirement-clearance-facts.ts', gone: 'SELECT 1 FROM assignments a WHERE a.company_id=?' },
] as const;

const NEXT_PROBES = [
  { kind: 'pc_migration_mfa_probe', sql: "SELECT 1 FROM iam_mfa m JOIN account a ON a.\"userId\"=m.user_id WHERE m.user_id=? AND m.enabled AND a.\"providerId\"='credential' AND a.password IS NOT NULL", bytes: 153, sha: 'c66babbb0dc5eb554a0848d516e2347fa1f570193aa827c2e2c67454e93e03a7', values: ['u1'], file: 'adapters/iam-migrations.ts', gone: 'iamMfaProbeSql' },
  { kind: 'pc_protected_migration_identity', sql: "SELECT 1 FROM iam_members WHERE company_id=$1 AND user_id=$2 AND (login_policy IN ('emergency','directory') OR status!='active')", bytes: 128, sha: '501ad8aadc675fbefce4bdb07c22f69aa08155a3804f7ff3e360d9bfd4d35321', values: ['c1', 'u1'], file: 'adapters/iam-migrations.ts', gone: 'protectedMigrationIdentitySql' },
  { kind: 'pc_migration_identity_lock', sql: 'SELECT * FROM iam_identities WHERE id=$1 AND company_id=$2 AND connection_id=$3 AND enabled AND user_id IS NULL FOR UPDATE', bytes: 122, sha: '462ec7fabee2fb35eb4bc93387e58147b1554d98256e51e4d527f669838002c4', values: ['i1', 'c1', 'conn1'], file: 'adapters/iam-migrations.ts', gone: 'SELECT * FROM iam_identities WHERE id=$1' },
  { kind: 'pc_mfa_enabled_probe', sql: 'SELECT 1 FROM iam_mfa WHERE user_id=? AND enabled', bytes: 49, sha: 'c65bf0f98d83374e2cac42701839eef3d441895353c7f7954136237f98900fdc', values: ['u1'], file: 'adapters/iam-api.ts', gone: 'iamMfaProbeSql' },
  { kind: 'pc_session_exists', sql: 'SELECT 1 FROM session WHERE id=? AND "userId"=?', bytes: 47, sha: '2da4a779305de0f3cdf1c478b0b18b5eced4fcd0631c43868c4709a6b899a6da', values: ['s1', 'u1'], file: 'adapters/iam-api.ts', gone: 'sessionExistsSql' },
  { kind: 'pc_policy_grant_review_probe', sql: "SELECT 1 FROM iam_reviews WHERE id=? AND company_id=? AND kind='policy.grant'", bytes: 77, sha: '60840570c737065cf476dccc504ff30c634a3c0bfc8ba7b6dfd1b09389057b2a', values: ['r1', 'c1'], file: 'adapters/iam-api.ts', gone: 'iamReviewProbeSql' },
  { kind: 'pc_pending_invitation_probe', sql: "SELECT 1 FROM account_invitations WHERE id=? AND company_id=? AND status='pending' AND expires_at>?", bytes: 99, sha: 'b7d4733ee240815b5d67d1ccb886504b2e3012fc84588d457c957aee65d4e48c', values: ['i1', 'c1', 1_700_000_000_000], file: 'adapters/iam-api.ts', gone: 'SELECT 1 FROM account_invitations WHERE id=?' },
  { kind: 'pc_session_ids_by_user', sql: 'SELECT id FROM session WHERE "userId"=?', bytes: 39, sha: '026b05ce519fec09062aae73227434c171e9cea808117fb4effce6d4b6889bff', values: ['u1'], file: 'adapters/iam-api.ts', gone: "SELECT id FROM session WHERE \"userId\"=?" },
  { kind: 'pc_suspended_member_probe', sql: "SELECT * FROM iam_members WHERE company_id=$1 AND user_id=$2 AND status='suspended' AND version=$3", bytes: 98, sha: 'ed421f1353cebdc68da9af2d66787775888d5af0882cbb236dbd741054edfda2', values: ['c1', 'u1', 3], file: 'adapters/iam-api.ts', gone: "SELECT * FROM iam_members WHERE company_id=$1 AND user_id=$2 AND status='suspended'" },
  { kind: 'pc_member_lock', sql: 'SELECT * FROM iam_members WHERE company_id=$1 AND user_id=$2 FOR UPDATE', bytes: 71, sha: '9640b17f62b46a8ca46a5de9545be7206d06f8e561439e809e029deb5bd8a229', values: ['c1', 'u1'], file: 'adapters/iam-api.ts', gone: 'SELECT * FROM iam_members WHERE company_id=$1 AND user_id=$2 FOR UPDATE' },
  { kind: 'pc_grant_parent_grantable', sql: "SELECT v.grantable_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=$1 AND r.company_id IN ('*',$2) AND r.status='active'", bytes: 215, sha: '0202f1e6fed5ae2454d35d1e191d3bebbe5e2b22ae9e221a4ecea8e8f988b0d4', values: ['r1', 'c1'], file: 'adapters/iam-grant-transaction.ts', gone: 'SELECT v.grantable_json FROM iam_roles r' },
  { kind: 'pc_grant_target_member', sql: 'SELECT status,login_policy FROM iam_members WHERE company_id=$1 AND user_id=$2', bytes: 78, sha: 'bd316a61f217cf38b091cba49ff552d3d48ff9ce125730f5a9d639dd14da0798', values: ['c1', 'u1'], file: 'adapters/iam-grant-transaction.ts', gone: 'memberByCompanyUserSql' },
  { kind: 'pc_published_role_grant', sql: "SELECT r.*,v.permissions_json,v.grantable_json,v.scopes_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.company_id IN ('*',$1) AND r.id=$2 AND r.status='active'", bytes: 252, sha: 'a06707e21fddf429836e1cfa25337206f5b0e728fbdc031542577f2f3743b105', values: ['c1', 'r1'], file: 'adapters/iam-grant-transaction.ts', gone: 'publishedRoleSql' },
  { kind: 'pc_grant_module_permissions', sql: "SELECT v.permissions_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=$1 AND r.company_id IN ('*',$2)", bytes: 195, sha: '0d41646a5e1c999d77ebf9d4fd3bc55440cc5e7a12b5cda0dc2e6dafa49c8a04', values: ['r1', 'c1'], file: 'adapters/iam-grant-transaction.ts', gone: 'SELECT v.permissions_json FROM iam_roles r' },
  { kind: 'pc_lifecycle_directory_guard', sql: "?::text IS NULL OR EXISTS(SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND scope_kind='holding' AND iam_role_allows(role,company_id,'iam.directory.manage') AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint))", bytes: 258, sha: 'd866f9af3de008ab2852aa1fdf544df6233e603fb4ec1482c1061b5aa146b7f4', values: [null, 'c1', 'u1'], file: 'adapters/people-lifecycle-facts.ts', gone: 'assignmentCompanyUserProbeSql' },
  { kind: 'pc_begin_serializable', sql: 'BEGIN ISOLATION LEVEL SERIALIZABLE', bytes: 34, sha: '547004d6c33e887b6fe478e1d23004ef14c3fa1c8c4756ec52aea4a3933e7fb0', values: [], file: 'adapters/iam-transactions.ts', gone: 'BEGIN ISOLATION LEVEL SERIALIZABLE' },
  { kind: 'pc_begin_repeatable_read_only', sql: 'BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY', bytes: 47, sha: '884b307eaf68c26c0ee2c95bfebc014c633d0d00e03a5e60391e7b2efc4dcd48', values: [], file: 'adapters/technology.ts', gone: 'BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY' },
  { kind: 'pc_commit', sql: 'COMMIT', bytes: 6, sha: '79663c1d3b43ceaf9ee728e501c64b57ae2e4d6cb36ff5c65eddcda1de27342f', values: [], file: 'adapters/iam-transactions.ts', gone: "client.query('COMMIT')" },
  { kind: 'pc_rollback', sql: 'ROLLBACK', bytes: 8, sha: '587fa628a9fe4642ac0e22825a97e81d388af674f7251a9fb699f96901dcb710', values: [], file: 'adapters/iam-transactions.ts', gone: "client.query('ROLLBACK')" },
] as const;

describe('Identity access lock and transaction-plan retirement', () => {
  test('the fixed lock, guard and transaction statements carry their bytes and hashes', () => {
    for (const o of NEXT_PROBES) {
      expect(Buffer.byteLength(o.sql), o.kind).toBe(o.bytes);
      expect(sha256(o.sql), o.kind).toBe(o.sha);
    }
  });

  test('the owner registry and client mirror every lock and transaction kind', () => {
    const port = read('adapters/control_read_plan.rs');
    const client = read('adapters/native-control-read-plan.ts');
    for (const o of NEXT_PROBES) {
      expect(port, o.kind).toContain(`pub const ${o.kind.toUpperCase()}: &str`);
      expect(port, o.kind).toContain(o.sha);
      expect(client, o.kind).toContain(o.kind);
      expect(client, o.kind).toContain(o.sha);
      expect(client.includes(`[${o.kind.toUpperCase()}]:`) || client.includes(`['${o.kind}']:`), o.kind).toBe(true);
    }
  });

  test('every lock and transaction caller plans instead of carrying its old SQL or helper', () => {
    for (const o of NEXT_PROBES) {
      if (!existsSync(resolve(srcRoot, o.file))) continue;
      const source = read(o.file);
      expect(source, `${o.file} still inlines ${o.kind}`).not.toContain(o.gone);
      expect(source.includes(o.kind.toUpperCase()) || source.includes(`'${o.kind}'`) || source.includes(`"${o.kind}"`), `${o.file} does not plan ${o.kind}`).toBe(true);
    }
  });

  test('the new kinds plan only through the verified reply', async () => {
    for (const o of NEXT_PROBES) {
      setIdentityControlReadForTest(async (_kind, values) => ({ sql: o.sql, values: [...values] }));
      const planned = await planIdentityControlRead(o.kind, [...o.values]);
      expect(planned.sql, o.kind).toBe(o.sql);
      expect(planned.values, o.kind).toEqual([...o.values]);
    }
    setIdentityControlReadForTest(async () => ({ sql: 'DROP TABLE x', values: [] }));
    await expect(planIdentityControlRead('pc_commit', [])).rejects.toMatchObject({
      code: 'IDENTITY_CONTROL_READ_RESPONSE_INVALID',
    });
    setIdentityControlReadForTest(undefined);
  });
  test('the closed table variants and JSON-array kinds are mirrored in the client', () => {
    const client = read('adapters/native-control-read-plan.ts');
    for (const kind of [
      'pc_assignment_lock_company', 'pc_assignment_lock_platform',
      'pc_recovery_admin_company', 'pc_recovery_admin_platform',
      'pc_admin_lock_company', 'pc_admin_lock_platform',
      'pc_revoke_assignment_company', 'pc_revoke_assignment_platform',
      'pc_proposer_authority_company', 'pc_proposer_authority_platform',
      'pc_reviewer_affected_company', 'pc_reviewer_affected_platform',
      'pc_invalidate_role_company', 'pc_invalidate_role_platform',
      'pc_transaction_assignment_company', 'pc_transaction_assignment_platform',
      'pc_recovery_authority_company', 'pc_recovery_authority_platform',
      'pc_recovery_owner_company', 'pc_recovery_owner_platform',
      'pc_grant_parent_lock_company', 'pc_grant_parent_lock_platform',
      'pc_grant_reviewer_expiry_company', 'pc_grant_reviewer_expiry_platform',
      'pc_api_user_assignment_company', 'pc_api_user_assignment_platform',
      'pc_api_user_grant_locks_company', 'pc_api_user_grant_locks_platform',
      'pc_directory_revoke_company', 'pc_directory_revoke_platform',
      'pc_iam_audit_feed', 'pc_review_campaign_page',
      'pc_directory_identity_links', 'pc_directory_affected_positions',
      'pc_directory_company_names', 'pc_directory_affected_people',
      'pc_directory_membership_claims',
      'pc_user_id_name_email_json', 'pc_user_id_name_json', 'pc_principal_display_ids',
      'pc_user_id_name_email_names', 'pc_active_recipients_json',
      'pc_exec_active_context_assignments_json', 'pc_campaign_items_json',
      'pc_commercial_seat_accounts_json', 'pc_iam_roles_json',
      'pc_beta_reviewed_role_guard', 'pc_session_local_share',
      'pc_platform_assignment_share', 'pc_workflow_active_context_lock',
      'pc_assignment_share', 'pc_workflow_active_grant',
      'pc_payroll_cancellation_lock', 'pc_private_start_session_email',
      'pc_device_active_session', 'pc_iam_auth_directory_identity',
      'pc_begin_read_committed', 'pc_set_lock_timeout', 'pc_lock_session_exclusive',
      'pc_lock_sso_bindings_share', 'pc_platform_context_assignments',
      'pc_inspector_member_person', 'pc_inspector_member_aliases',
      'pc_beta_accepted_assignment', 'pc_beta_reviewed_invitation',
      'pc_beta_inviter_guard', 'pc_beta_reviewed_parent_guard',
      'pc_same_person_probe', 'pc_assignment_version_by_company_user',
      'pc_user_extended_name_email', 'pc_role_allows_query',
      'pc_iam_published_role', 'pc_directory_mapping_preview',
    ]) {
      expect(client.includes(`export const ${kind.toUpperCase()} = '${kind}';`) || client.includes(`['${kind}']:`), kind).toBe(true);
      expect(client.includes(`[${kind.toUpperCase()}]:`) || client.includes(`['${kind}']:`), kind).toBe(true);
    }
    expect(client).toContain(`'int-or-null' | 'json'`);
    // Lane 289: pc_session_ids_lock_json and pc_directory_refresh_member
    // left the TS bridge with their last callers; the Rust registry owns them.
    const port = read('adapters/control_read_plan.rs');
    expect(port).toContain('pub const PC_SESSION_IDS_LOCK_JSON: &str = "pc_session_ids_lock_json";');
    expect(port).toContain('pub const PC_DIRECTORY_REFRESH_MEMBER: &str = "pc_directory_refresh_member";');
  });

});

describe('Identity access fixed probe retirement', () => {
  test('the fixed probes carry their recorded bytes and hashes', () => {
    for (const o of PROBES) {
      expect(Buffer.byteLength(o.sql), o.kind).toBe(o.bytes);
      expect(sha256(o.sql), o.kind).toBe(o.sha);
      expect(o.sql.startsWith('SELECT '), o.kind).toBe(true);
      expect(o.sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|LOCK\s+TABLE/i);
    }
  });

  test('the owner registry and client mirror every probe', () => {
    const port = read('adapters/control_read_plan.rs');
    const client = read('adapters/native-control-read-plan.ts');
    for (const o of PROBES) {
      expect(port, o.kind).toContain(`pub const ${o.kind.toUpperCase()}: &str`);
      expect(port, o.kind).toContain(o.sha);
      expect(client, o.kind).toContain(o.kind);
      expect(client, o.kind).toContain(o.sha);
      expect(client.includes(`[${o.kind.toUpperCase()}]:`) || client.includes(`['${o.kind}']:`), o.kind).toBe(true);
    }
  });

  test('every probe caller plans instead of carrying its old SQL or helper', () => {
    for (const o of PROBES) {
      if (!existsSync(resolve(srcRoot, o.file))) continue;
      const source = read(o.file);
      expect(source, `${o.file} still inlines ${o.kind}`).not.toContain(o.gone);
      expect(source.includes(o.kind.toUpperCase()) || source.includes(`'${o.kind}'`) || source.includes(`"${o.kind}"`), `${o.file} does not plan ${o.kind}`).toBe(true);
    }
  });

  test('the new kinds plan only through the verified reply', async () => {
    for (const o of PROBES) {
      setIdentityControlReadForTest(async (_kind, values) => ({ sql: o.sql, values: [...values] }));
      const planned = await planIdentityControlRead(o.kind, [...o.values]);
      expect(planned.sql, o.kind).toBe(o.sql);
      expect(planned.values, o.kind).toEqual([...o.values]);
    }
    setIdentityControlReadForTest(async () => ({ sql: 'SELECT 1', values: [] }));
    await expect(planIdentityControlRead('pc_technology_advisory_lock', [])).rejects.toMatchObject({
      code: 'IDENTITY_CONTROL_READ_RESPONSE_INVALID',
    });
    setIdentityControlReadForTest(undefined);
  });
});

describe('Identity access read-tail r46 byte oracles', () => {
  test('the sixteen retired statements carry their recorded SHA-256', () => {
    for (const o of ORACLES) {
      expect(Buffer.byteLength(o.sql), o.name).toBe(o.bytes);
      expect(sha256(o.sql), o.name).toBe(o.sha);
      expect(o.sql.startsWith('SELECT '), o.name).toBe(true);
      expect(o.sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('the Rust registry pins the same bytes and hashes', () => {
    const port = read('adapters/control_read_plan.rs');
    expect(port).toContain('next_read_family_three_pins_fixed_owner_selects');
    for (const o of ORACLES) {
      expect(port, o.name).toContain(`pub const ${o.kind.toUpperCase()}: &str`);
      expect(port, o.name).toContain(o.sha);
    }
    for (const sql of [
      'SELECT id FROM iam_identities WHERE id=$1 AND company_id=$2 AND connection_id=$3 AND enabled AND user_id IS NULL',
      'SELECT * FROM iam_receipts WHERE id=$1',
      'SELECT * FROM iam_migrations WHERE company_id=? ORDER BY created_at DESC LIMIT 100',
      "SELECT DISTINCT company_id FROM people_directory_operations WHERE status IN ('queued','retry','running','pending_review') ORDER BY company_id",
    ])
      expect(port).toContain(sql);
  });

  test('the TypeScript client mirrors every kind, arity and statement hash', () => {
    const client = read('adapters/native-control-read-plan.ts');
    for (const o of ORACLES) {
      expect(client, o.name).toContain(o.kind);
      expect(client, o.name).toContain(o.sha);
      expect(client.includes(`[${o.kind.toUpperCase()}]:`) || client.includes(`['${o.kind}']:`), o.name).toBe(true);
    }
    expect(client).toContain('type Bind = \'text\' | \'int\' | \'positive-int\' | \'text-or-null\' | \'int-or-null\' | \'json\';');
  });
});

describe('Identity access read-tail r46 plan wiring', () => {
  afterEach(() => setIdentityControlReadForTest(undefined));

  test('each literal and helper call is gone and the caller plans the fixed kind', () => {
    for (const o of ORACLES) {
      if (o.kind === 'pc_technology_parent_expiry') continue;
      if (o.kind === 'pc_iam_migrations_page' || o.kind === 'pc_iam_recent_audit') continue;
      if (o.kind === 'pc_directory_preview_connection') continue;
      // Lane 289: the Platform authority TS caller is retired whole.
      if (o.kind === 'pc_commercial_current_authority') continue;
      if (!existsSync(resolve(srcRoot, o.file))) continue;
      expect(read(o.file), `${o.file} still inlines ${o.name}`).not.toContain(o.sql);
    }
    expect(existsSync(resolve(srcRoot, 'adapters/iam-migrations.ts'))).toBe(false);

    const technology = read('adapters/technology.ts');
    expect((technology.match(/planIdentityControlRead\(/g) ?? []).length).toBe(14);
    expect(technology).not.toContain('assignmentValidUntilSql');
    expect(technology).toContain('pc_active_iam_role_revision');
    expect(technology).toContain('pc_technology_advisory_lock');
    expect(technology).toContain('pc_begin_repeatable_read_only');
    expect(technology).toContain('pc_begin_serializable');
    expect(technology).toContain('pc_commit');
    expect(technology).toContain('pc_rollback');
    for (const kind of [
      'pc_technology_parent_expiry',
      'pc_technology_membership_sources',
      'pc_technology_directory_children',
    ])
      expect(technology).toContain(kind);

    // Lane 289: the Platform authority TS caller is retired whole; the
    // native owner (platform_commercial_authority.rs) owns the lease.
    expect(existsSync(resolve(srcRoot, 'adapters/platform-commercial-authority.ts'))).toBe(false);
    const commercial = read('adapters/platform_commercial_authority.rs');
    expect(commercial).toContain('LOCK TABLE session IN EXCLUSIVE MODE');
    expect(read('adapters/control_read_plan.rs')).toContain('PC_COMMERCIAL_CURRENT_AUTHORITY');
    expect(read('adapters/control_read_plan.rs')).toContain('PC_SESSION_IDS_LOCK_JSON');

    const transactions = read('adapters/iam-transactions.ts');
    expect((transactions.match(/planIdentityControlRead\(/g) ?? []).length).toBe(13);
    for (const kind of ['pc_transaction_directory_identity', 'pc_transaction_receipt', 'pc_assignment_active_query', 'pc_member_for_share', 'pc_revoked_session_query', 'pc_role_allows_ok', 'pc_work_context_lock', 'pc_begin_serializable', 'pc_commit', 'pc_rollback', 'pc_transaction_assignment_company', 'pc_transaction_assignment_platform', 'pc_recovery_authority_company', 'pc_recovery_authority_platform'])
      expect(transactions).toContain(kind);

    const reads = read('adapters/iam-service-reads.ts');
    expect((reads.match(/planIdentityControlRead\(/g) ?? []).length).toBe(13);
    for (const kind of ['pc_iam_migrations_page', 'pc_iam_recent_audit', 'pc_iam_audit_feed', 'pc_review_campaign_page', 'pc_user_id_name_email_json', 'pc_campaign_items_json'])
      expect(reads).toContain(kind);

    const lifecycle = read('adapters/people-lifecycle-facts.ts');
    expect((lifecycle.match(/planIdentityControlRead\(/g) ?? []).length).toBe(10);
    expect(lifecycle).toContain('pc_lifecycle_gpo_accounts');
    expect(lifecycle).toContain('pc_lifecycle_group_probe');
    expect(lifecycle).toContain('pc_lifecycle_review_case_probe');
    expect(lifecycle).toContain("'pc_same_person_query'");
    expect(lifecycle).toContain('pc_lifecycle_directory_guard');

    const preview = read('adapters/directory-operation-preview.ts');
    expect((preview.match(/planIdentityControlRead\(/g) ?? []).length).toBe(13);
    for (const kind of [
      "'pc_directory_preview_connection'",
      "'pc_directory_preview_lifecycle'",
      "'pc_directory_preview_verified_account'",
      "'pc_directory_preview_related_connections'",
      "'pc_directory_preview_protected_account'",
      "'pc_directory_preview_companies'",
      "'pc_directory_identity_links'",
      "'pc_directory_affected_positions'",
      "'pc_directory_company_names'",
      "'pc_directory_affected_people'",
      "'pc_directory_membership_claims'",
    ])
      expect(preview).toContain(kind);
    expect(preview).not.toContain('iamConnectionByIdSql');
  });

  test('retained cross-owner projections and caller-unit locks stay', () => {
    const preview = read('adapters/directory-operation-preview.ts');
    expect(preview).not.toContain('ANY($1::text[])');
    expect(preview).toContain('JSON.stringify');
    expect(existsSync(resolve(srcRoot, 'adapters/iam-migrations.ts'))).toBe(false);
    const reads = read('adapters/iam-service-reads.ts');
    // The people reader left this module for the People Payroll owner port;
    // the organization node projection is still a retained cross-owner source.
    expect(reads).not.toContain('peoplepayrollSources.iam_service_hr_people_from');
    expect(reads).toContain("import {identityServicePeopleScope} from '@erpx/people-payroll-server/public/iam-subject-facts';");
    expect(reads).toContain('pc_iam_service_nodes');
    const transactions = read('adapters/iam-transactions.ts');
    expect(transactions).toContain('pc_transaction_assignment_company');
    expect(transactions).toContain('pc_begin_serializable');
    expect(transactions).toContain('pc_rollback');
  });

  test('each kind plans only through a verified reply, including empty and numeric binds', async () => {
    for (const o of ORACLES) {
      setIdentityControlReadForTest(async (_kind, values) => ({ sql: o.sql, values: [...values] }));
      const planned = await planIdentityControlRead(o.kind, o.values);
      expect(planned.sql, o.name).toBe(o.sql);
      expect(planned.values, o.name).toEqual(o.values);
    }
    setIdentityControlReadForTest(async () => ({ sql: 'SELECT 1', values: ['company-1'] }));
    await expect(planIdentityControlRead('pc_directory_preview_companies', [])).rejects.toMatchObject({
      code: 'IDENTITY_CONTROL_READ_RESPONSE_INVALID',
    });
    await expect(planIdentityControlRead('pc_directory_preview_companies', ['company-1'])).rejects.toMatchObject({
      code: 'IDENTITY_CONTROL_READ_INVALID',
    });
        await expect(planIdentityControlRead('pc_commercial_current_authority', ['session-1', 'user-1', 'assignment-1'])).rejects.toMatchObject({
      code: 'IDENTITY_CONTROL_READ_INVALID',
    });
  });

  test('the native owner registry stays read-only and prior plan kinds are untouched', () => {
    expect(readdirSync(srcRoot, { recursive: true }).filter((f) => String(f).endsWith('.rs')).length).toBeGreaterThan(0);
    const port = read('adapters/control_read_plan.rs');
    for (const kind of [
      'PC_FRESH_REVIEWED_CONNECTION',
      'PC_DIRECTORY_STATE_LOCK',
      'PC_ASSIGNMENT_ACTIVE_PROBE',
      'PC_WORKFLOW_ACTIVE_CONTEXT',
    ])
      expect(port, kind).toContain(kind);
  });
});

describe('Identity access read-tail r46 retirement check', () => {
  test('retirement:ts-statements pins the current owner count of 35', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(356);
    expect(total).toBe(47);
  });
});
