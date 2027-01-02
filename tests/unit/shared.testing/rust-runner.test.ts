import { afterEach, describe, expect, it } from 'vitest';
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import {execFileSync}from'node:child_process';
import { assertCargoBatchSuites, cargoBatchCommand, cargoBatchFailedResults, cargoBatchGroups, cargoBatchResults, cargoCaseResults, cargoChildEnvironment, cargoQualityFeatureArguments, cargoSuiteArguments, cargoTestTargets, validateCargoSuite, type CargoBatchEntry } from '../../../scripts/testing/cargo';
import { parseTestArguments } from '../../../scripts/testing/arguments';
import type { Suite } from '../../../scripts/testing/catalogue';
import { createWorkspaceGraph, dependencyClosure, selectCandidateSuites, selectWorkspaceSuites, workspaceFingerprint,loadWorkspaceGraph,loadRevisionWorkspaceGraph,changedWorkspaceFiles } from '../../../scripts/testing/workspace-graph';
import { runtimeOwnerCycles } from '../../../scripts/architecture/owner-cycles';

const shared = 'platform/shared/server/Cargo.toml', runtime = 'platform/runtime/server/Cargo.toml';
const sharedTest = 'tests/unit/shared.architecture/rust-shared-core.test.rs', runtimeTest = 'tests/unit/shared.architecture/rust-runtime-foundation.test.rs';
function nativeSources() {
  return new Map([
    ['Cargo.toml', '[workspace]\nmembers=["platform/shared/server","platform/runtime/server"]\n[workspace.dependencies]\nerpx-server-shared = { path = "platform/shared/server" }\n'],
    ['Cargo.lock', 'version=4\n'], ['rust-toolchain.toml', '[toolchain]\nchannel="1.99.1"\n'],
    [shared, '[package]\nname="erpx-server-shared"\n[[test]]\nname="shared_core"\npath="../../../tests/unit/shared.architecture/rust-shared-core.test.rs"\n'],
    [runtime, '[package]\nname="erpx-server-runtime"\n[dependencies]\nerpx-server-shared.workspace = true\n[[test]]\nname="runtime_foundation"\npath="../../../tests/unit/shared.architecture/rust-runtime-foundation.test.rs"\n'],
    ['platform/shared/server/src/lib.rs', 'pub mod public;'], ['platform/shared/server/src/domain/money.rs', 'pub struct Amount(i128);'],
    ['platform/runtime/server/src/lib.rs', 'pub mod public;'],
    [sharedTest, '#[test]\nfn exact_money() {}\n'], [runtimeTest, '#[tokio::test]\nasync fn readiness() {}\n'],
  ]);
}
function nativeSuite(packageName = 'erpx-server-shared', target = 'shared_core', file = sharedTest, manifest = shared): Suite {
  return { id: `shared.${target}.rust.unit`, lane: 'unit', owner: 'shared.architecture', modules: ['finance'], files: [file], framework: 'cargo', cargo: { package: packageName, targets: [target] }, verificationInputs: [manifest, 'Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml'], fixture: 'none', requires: { jobs: false, scanner: false }, apps: ['finance'], packages: ['@erpx/platform-shared-server'] };
}
const temporary: string[] = [];
afterEach(() => { for (const directory of temporary.splice(0)) rmSync(directory, { recursive: true, force: true }); });
function fixtureRoot() {
  const root = mkdtempSync(join(tmpdir(), 'erpx-cargo-catalogue-')); temporary.push(root);
  for (const [file, contents] of nativeSources()) { mkdirSync(dirname(join(root, file)), { recursive: true }); writeFileSync(join(root, file), contents); }
  return root;
}

describe('Rust catalogue and source selection', () => {
  it('preserves the fixed CI build profile through actual unit, integration and filtered provider children',()=>{
    const compact={ERPX_CI_CARGO_PROFILE:'compact-v1',CARGO_INCREMENTAL:'0',CARGO_PROFILE_DEV_DEBUG:'0',CARGO_PROFILE_TEST_DEBUG:'0'};
    const provider:Suite={...nativeSuite(),id:'files.profile.provider',lane:'provider',fixture:'provider',provider:{environment:{},required:['ERPX_PROFILE_FIXTURE']}};
    for(const suite of [nativeSuite(),{...nativeSuite(),lane:'integration' as const},provider]){
      const selected=cargoChildEnvironment(suite,{...compact,ERPX_PROFILE_FIXTURE:'owned',CARGO_REGISTRIES_PRIVATE_TOKEN:'private',STRIPE_SECRET_KEY:'private'});
      expect(selected).toMatchObject(compact);
      const actual=execFileSync(process.execPath,['-e',`process.stdout.write(JSON.stringify(Object.fromEntries(${JSON.stringify(Object.keys(compact))}.map(key=>[key,process.env[key]]))))`],{env:{...selected,NODE_ENV:'test'},encoding:'utf8'});
      expect(JSON.parse(actual)).toEqual(compact);
      expect(()=>cargoChildEnvironment(suite,{...compact,ERPX_PROFILE_FIXTURE:'owned',CARGO_PROFILE_TEST_DEBUG:undefined})).toThrow('CI_CARGO_PROFILE_MISMATCH:CARGO_PROFILE_TEST_DEBUG');
      for(const [key,value] of Object.entries({SCCACHE_CACHE_SIZE:'10G',CARGO_PROFILE_DEV_INCREMENTAL:'false',CARGO_PROFILE_TEST_INCREMENTAL:'false'})){
        expect(cargoChildEnvironment(suite,{...compact,ERPX_PROFILE_FIXTURE:'owned',[key]:value})).toMatchObject(compact);
        expect(cargoChildEnvironment(suite,{...compact,ERPX_PROFILE_FIXTURE:'owned',[key]:undefined})).toMatchObject(compact);
        for(const wrong of [value==='10G'?'5G':'0',value==='10G'?'':'1',''])expect(()=>cargoChildEnvironment(suite,{...compact,ERPX_PROFILE_FIXTURE:'owned',[key]:wrong})).toThrow(`CI_CARGO_PROFILE_MISMATCH:${key}`);
      }
      if(suite.lane==='provider'){expect(selected.CARGO_REGISTRIES_PRIVATE_TOKEN).toBeUndefined();expect(selected.STRIPE_SECRET_KEY).toBeUndefined();}
    }
    const original={...compact,ERPX_PROFILE_FIXTURE:'owned'};
    const overrides:Record<string,string>[]=[{CARGO_INCREMENTAL:'1'},{CARGO_PROFILE_DEV_DEBUG:'2'},{CARGO_PROFILE_TEST_DEBUG:''},{ERPX_CI_CARGO_PROFILE:'unknown'},{SCCACHE_CACHE_SIZE:'5G'},{SCCACHE_CACHE_SIZE:''},{CARGO_PROFILE_DEV_INCREMENTAL:'0'},{CARGO_PROFILE_DEV_INCREMENTAL:'1'},{CARGO_PROFILE_DEV_INCREMENTAL:''},{CARGO_PROFILE_TEST_INCREMENTAL:'0'},{CARGO_PROFILE_TEST_INCREMENTAL:'1'},{CARGO_PROFILE_TEST_INCREMENTAL:''}];
    for(const environment of overrides){
      expect(()=>cargoChildEnvironment({...provider,provider:{...provider.provider!,environment}},original)).toThrow('CI_CARGO_PROFILE');
    }
    const allowed:Record<string,string>[]=[{SCCACHE_CACHE_SIZE:'10G'},{CARGO_PROFILE_DEV_INCREMENTAL:'false'},{CARGO_PROFILE_TEST_INCREMENTAL:'false'}];
    for(const environment of allowed){
      expect(()=>cargoChildEnvironment({...provider,provider:{...provider.provider!,environment}},original)).not.toThrow();
    }
    expect(cargoChildEnvironment(nativeSuite(),{CARGO_INCREMENTAL:'1',CARGO_PROFILE_DEV_DEBUG:'2'})).toMatchObject({CARGO_INCREMENTAL:'1',CARGO_PROFILE_DEV_DEBUG:'2'});
    expect(cargoChildEnvironment(provider,{ERPX_PROFILE_FIXTURE:'owned',CARGO_INCREMENTAL:'1'}).CARGO_INCREMENTAL).toBeUndefined();
  });
  it('maps only manifest-declared owner licenses from exact Git revisions without ignoring unknown text changes',()=>{
    const root=fixtureRoot(),commercial='modules/commercial/server/Cargo.toml',legal='modules/legal/server/Cargo.toml';
    const commercialTest='tests/unit/commercial/rust-package-capabilities.test.rs',legalTest='tests/unit/legal/rust-record-policy.test.rs';
    const licenses=['modules/commercial/server/licenses/ICU4X-Unicode-3.0.txt','modules/legal/server/licenses/dingbat-to-unicode-BSD-2-Clause.txt'];
    const write=(file:string,value:string)=>{mkdirSync(dirname(join(root,file)),{recursive:true});writeFileSync(join(root,file),value);};
    const git=(...args:string[])=>execFileSync('git',args,{cwd:root,encoding:'utf8'}).trim();
    for(const[manifest,name,file,target]of[[commercial,'erpx-server-commercial',commercialTest,'package_capabilities'],[legal,'erpx-server-legal',legalTest,'record_policy']]){
      write(manifest,`[package]\nname="${name}"\n[package.metadata.erpx]\nverification-roots=["licenses"${manifest===commercial?',"../../../scripts/testing/declared-generator.mjs"':''}]\n[[test]]\nname="${target}"\npath="../../../${file}"\n`);
      write(manifest.replace('Cargo.toml','licenses/NOTICE.txt'),'retained owner notice');write(file,'#[test] fn real_policy_case() {}');
    }
    const generator='scripts/testing/declared-generator.mjs',transitive='packages/feature-fixture/src/public.ts';
    const businessTarget='products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/billing/target/route.ts';write(businessTarget,'export const GET = () => 1;');
    write(generator,"import { value } from '../../packages/feature-fixture/src/public'; export const generated = value;");write(transitive,'export const value = 1;');
    const privatePaths=['modules/commercial/server/licenses/.scratch/leaked.ts','modules/commercial/server/licenses/target/leaked.rs','modules/commercial/server/licenses/.env.local/leaked.ts'];
    for(const file of privatePaths)write(file,'private fixture sentinel');
    git('init','--quiet');git('add','.');git('-c','user.name=Fixture','-c','user.email=fixture@example.invalid','commit','--quiet','-m','base');
    const baseSha=git('rev-parse','HEAD'),base=loadRevisionWorkspaceGraph(baseSha,root);
    for(const license of licenses)write(license,'new declared third-party license');
    write('platform/shared/server/licenses/undeclared.txt','unknown input');write('modules/legal/server/licenses/.env.local','private fixture sentinel');
    git('add','--',...licenses);git('-c','user.name=Fixture','-c','user.email=fixture@example.invalid','commit','--quiet','-m','licenses');
    const headSha=git('rev-parse','HEAD'),head=loadRevisionWorkspaceGraph(headSha,root),local=loadWorkspaceGraph(root);
    const suites=[nativeSuite('erpx-server-commercial','package_capabilities',commercialTest,commercial),nativeSuite('erpx-server-legal','record_policy',legalTest,legal),nativeSuite()];
    for(const license of licenses){expect(local.files.get(license)).toBe(head.files.get(license));expect(head.files.get(license)).toMatch(/^resource-sha256:[a-f0-9]{64}$/);}
    expect(local.files.has('platform/shared/server/licenses/undeclared.txt')).toBe(false);expect(local.files.has('modules/legal/server/licenses/.env.local')).toBe(false);
    expect(local.files.get(generator)).toBe(head.files.get(generator));expect(local.files.get(generator)).toContain('import { value }');
    expect(dependencyClosure(local,[commercialTest])).toContain(transitive);expect(dependencyClosure(head,[commercialTest])).toContain(transitive);
    expect(selectCandidateSuites(head,base,suites,[transitive]).suites).toEqual([suites[0]]);
    expect(local.files.get(businessTarget)).toContain('export const GET');expect(head.files.get(businessTarget)).toContain('export const GET');
    for(const file of privatePaths){expect(local.files.has(file)).toBe(false);expect(head.files.has(file)).toBe(false);}
    expect(selectCandidateSuites(head,base,suites,changedWorkspaceFiles(root,baseSha,headSha)).suites).toEqual(suites.slice(0,2));
    expect(()=>selectCandidateSuites(local,base,suites,['platform/shared/server/licenses/undeclared.txt'])).toThrow('WORKSPACE_CHANGE_UNMAPPED');
    expect(()=>selectCandidateSuites(local,base,suites,['modules/legal/server/licenses/.env.local'])).toThrow('WORKSPACE_CHANGE_UNMAPPED');
    expect(workspaceFingerprint(head,[commercialTest])).not.toBe(workspaceFingerprint(base,[commercialTest]));expect(workspaceFingerprint(head,[sharedTest])).toBe(workspaceFingerprint(base,[sharedTest]));
  });
  it('requires explicit native provider prerequisites and keeps them outside automatic candidate selection',()=>{
    const root=fixtureRoot(),provider:Suite={...nativeSuite(),id:'files.scanner.provider',lane:'provider',fixture:'provider',provider:{environment:{ERPX_SCANNER_TEST:'1'},required:['ERPX_CLAMD_SOCKET','ERPX_CLAMAV_DATABASE_DIR']}};
    expect(()=>validateCargoSuite(provider,root)).not.toThrow();
    expect(()=>validateCargoSuite({...provider,provider:undefined},root)).toThrow('CARGO_PROVIDER_PREREQUISITES_REQUIRED');
    expect(()=>validateCargoSuite({...provider,postgres:{mode:'raw',slots:['CONTROL_DB'],migratedSlots:[]}},root)).toThrow('CARGO_PROVIDER_PREREQUISITES_REQUIRED');
    expect(()=>cargoChildEnvironment(provider,{ERPX_CLAMD_SOCKET:'/owned/clamd.sock'})).toThrow('PROVIDER_PREREQUISITE_REQUIRED:files.scanner.provider:ERPX_CLAMAV_DATABASE_DIR');
    const ambient={ERPX_CLAMD_SOCKET:'/owned/clamd.sock',ERPX_CLAMAV_DATABASE_DIR:'/owned/definitions',ERPX_TEST_ADMIN_URL:'private-admin',PGPASSWORD:'private',ERPX_SCANNER_TEST:'ambient',PATH:'/owned/tools',HOME:'/owned/home',CARGO_HOME:'/owned/cargo',DATABASE_URL:'private-database',BETTER_AUTH_SECRET:'private-auth',STRIPE_SECRET_KEY:'private-payment',OPENAI_API_KEY:'private-ai',AI_CREDENTIAL_KEYS:'private-keyring',CARGO_REGISTRIES_EXAMPLE_TOKEN:'private-registry'};
    const selected=cargoChildEnvironment(provider,ambient);
    expect(selected).toMatchObject({ERPX_SELECTED_PROVIDER:'1',ERPX_SCANNER_TEST:'1',ERPX_CLAMD_SOCKET:'/owned/clamd.sock'});
    expect(selected.ERPX_TEST_ADMIN_URL).toBeUndefined();expect(selected.PGPASSWORD).toBeUndefined();expect(ambient.ERPX_SCANNER_TEST).toBe('ambient');
    for(const key of ['DATABASE_URL','BETTER_AUTH_SECRET','STRIPE_SECRET_KEY','OPENAI_API_KEY','AI_CREDENTIAL_KEYS','CARGO_REGISTRIES_EXAMPLE_TOKEN'])expect(selected[key],key).toBeUndefined();
    expect(selected).toMatchObject({PATH:'/owned/tools',HOME:'/owned/home',CARGO_HOME:'/owned/cargo'});
    const graph=createWorkspaceGraph(nativeSources());expect(selectCandidateSuites(graph,graph,[provider],['Cargo.lock']).suites).toEqual([]);
    expect(cargoChildEnvironment(nativeSuite(),{ERPX_TEST_ADMIN_URL:'private-admin'}).ERPX_TEST_ADMIN_URL).toBeUndefined();
  });
  it('passes only the explicitly required isolated administrator to a native database provider',()=>{
    const provider:Suite={...nativeSuite(),id:'legal.worker.provider',lane:'provider',fixture:'provider',provider:{environment:{},required:['ERPX_TEST_ADMIN_URL','ERPX_LEGAL_TEST_TESSDATA']}};
    const selected=cargoChildEnvironment(provider,{PATH:'/owned/tools',ERPX_TEST_ADMIN_URL:'synthetic-isolated-admin',ERPX_LEGAL_TEST_TESSDATA:'/owned/models',PGHOST:'private-host',PGPASSWORD:'private-password',DATABASE_URL:'private-runtime',BETTER_AUTH_SECRET:'private-auth',STRIPE_SECRET_KEY:'private-payment'});
    expect(selected).toMatchObject({ERPX_TEST_ADMIN_URL:'synthetic-isolated-admin',ERPX_LEGAL_TEST_TESSDATA:'/owned/models',ERPX_SELECTED_PROVIDER:'1'});
    for(const key of ['PGHOST','PGPASSWORD','DATABASE_URL','BETTER_AUTH_SECRET','STRIPE_SECRET_KEY'])expect(selected[key],key).toBeUndefined();
    expect(()=>cargoChildEnvironment(provider,{ERPX_LEGAL_TEST_TESSDATA:'/owned/models'})).toThrow('PROVIDER_PREREQUISITE_REQUIRED:legal.worker.provider:ERPX_TEST_ADMIN_URL');
    const graph=createWorkspaceGraph(nativeSources());expect(selectCandidateSuites(graph,graph,[provider],['Cargo.lock']).suites).toEqual([]);
  });
  it('refuses exit-zero Cargo summaries with ignored, filtered, missing or empty cases', () => {
    const green = 'running 1 test\ntest money_is_exact ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n';
    expect(cargoCaseResults(green, sharedTest)).toMatchObject({ passed: true, acceptance: false, cases: [{ runner: 'cargo', file: sharedTest, title: 'money_is_exact', status: 'passed' }] });
    for (const output of ['', green.replace('1 passed', '2 passed'), green.replace('0 ignored', '1 ignored'), green.replace('0 filtered out', '1 filtered out'), green.replace('money_is_exact ... ok', 'money_is_exact ... ignored'), 'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;']) expect(cargoCaseResults(output, sharedTest).passed).toBe(false);
  });
  it('dispatches exact registered Cargo targets with locked dependencies and rejects runner-specific filters', () => {
    expect(cargoSuiteArguments(nativeSuite())).toEqual(['test', '--locked', '--package', 'erpx-server-shared', '--test', 'shared_core']);
    expect(() => cargoSuiteArguments(nativeSuite(), ['--testNamePattern=not-a-rust-filter'])).toThrow('CARGO_FORWARD_ARGUMENTS_UNSUPPORTED');
    expect(parseTestArguments([sharedTest]).files).toEqual([sharedTest]);
    expect(parseTestArguments([sharedTest]).forwarded).toEqual([]);
  });

  it('groups only consecutive identical-environment targets and collapses consecutive duplicate commands', () => {
    const entry = (target: string, environment: CargoBatchEntry['environment']): CargoBatchEntry => ({ suite: `shared.${target}.rust.unit`, package: 'erpx-server-shared', target, file: `${target}.test.rs`, arguments: ['test', '--locked', '--package', 'erpx-server-shared', '--test', target], environment });
    const first = entry('one', { B: '2', A: '1', SKIP: undefined }), duplicate = entry('one', { A: '1', B: '2' }), second = entry('two', { A: '1', B: '2' }), other = entry('three', { A: '1', B: '9' }), again = entry('four', { A: '1', B: '2' });
    const groups = cargoBatchGroups([first, duplicate, second, other, again]);
    expect(groups.map(group => group.entries.map(item => item.target))).toEqual([['one', 'one', 'two'], ['three'], ['four']]);
    expect(groups[0].commands).toEqual([first.arguments, second.arguments]);
    expect(groups[0].commandByEntry).toEqual([0, 0, 1]);
    expect(cargoBatchGroups([])).toEqual([]);
    const many = Array.from({ length: 513 }, (_, index) => entry(`t${index}`, { A: '1' }));
    const chunked = cargoBatchGroups(many);
    expect(chunked.map(group => group.commands.length)).toEqual([512, 1]);
    expect(chunked.flatMap(group => group.entries)).toEqual(many);
    const boundary = cargoBatchGroups([...many.slice(0, 512), many[511]]);
    expect(boundary).toHaveLength(1);
    expect(boundary[0].commands).toHaveLength(512);
    expect(boundary[0].entries).toHaveLength(513);
  });
  it('builds one workspace_build batch spawn and rejects empty or non-cargo commands', () => {
    const entry: CargoBatchEntry = { suite: 'shared.one.rust.unit', package: 'erpx-server-shared', target: 'one', file: 'one.test.rs', arguments: ['test', '--locked', '--package', 'erpx-server-shared', '--test', 'one'], environment: {} };
    const [group] = cargoBatchGroups([entry]);
    const command = cargoBatchCommand('/root', group);
    expect(command.slice(0, 3)).toEqual(['python3', '/root/scripts/local/workspace_build.py', '--batch']);
    expect(command.slice(3, 4)).toEqual(['--markers']);
    expect(JSON.parse(command[4])).toEqual([['cargo', ...entry.arguments]]);
    expect(() => cargoBatchCommand('/root', { ...group, commands: [] })).toThrow('CARGO_BATCH_EMPTY');
    expect(() => cargoBatchCommand('/root', { ...group, commands: [['echo', 'x']] })).toThrow('CARGO_BATCH_INVALID');
    for (const subcommand of ['check', 'build', 'clippy']) expect(() => cargoBatchCommand('/root', { ...group, commands: [[subcommand, '--locked']] })).toThrow('CARGO_BATCH_INVALID');
    expect(() => cargoBatchCommand('/root', { ...group, commands: Array.from({ length: 513 }, (_, index) => ['test', `t${index}`]) })).toThrow('CARGO_BATCH_TOO_LARGE:513');
  });
  it('splits batch output by per-command markers, expands duplicates, and never drops missing or extra summaries', () => {
    const entry = (suite: string, target: string): CargoBatchEntry => ({ suite, package: 'erpx-server-shared', target, file: `${target}.test.rs`, arguments: ['test', '--locked', '--package', 'erpx-server-shared', '--test', target], environment: { A: '1' } });
    const duplicate: CargoBatchEntry = { ...entry('shared.one.rust.unit', 'one'), suite: 'shared.copy.rust.unit' };
    const [group] = cargoBatchGroups([entry('shared.one.rust.unit', 'one'), duplicate, entry('shared.two.rust.unit', 'two')]);
    const section = (title: string) => `running 1 test\ntest ${title} ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n`;
    const marked = (...sections: string[]) => sections.map((body, index) => `ERPX_WORKSPACE_BUILD_BATCH_START:${index}\n${body}ERPX_WORKSPACE_BUILD_BATCH_END:${index}\n`).join('');
    const full = marked(section('one_case'), section('two_case'));
    const results = cargoBatchResults(full, group);
    expect(results.map(result => result.passed)).toEqual([true, true, true]);
    expect(results.map(result => result.cases.map(test => test.title))).toEqual([['one_case'], ['one_case'], ['two_case']]);
    expect(results.map(result => result.file)).toEqual(['one.test.rs', 'one.test.rs', 'two.test.rs']);
    expect(() => cargoBatchResults(marked(section('one_case'), ''), group)).toThrow('CARGO_BATCH_SUMMARY_COUNT:1:0');
    expect(cargoBatchResults('', group).every(result => !result.passed)).toBe(true);
    expect(cargoBatchResults(section('one_case') + section('two_case'), group).every(result => !result.passed)).toBe(true);
    expect(() => cargoBatchResults(marked(section('one_case'), section('two_case') + section('extra_case')), group)).toThrow('CARGO_BATCH_SUMMARY_COUNT:1:2');
    const truncated = cargoBatchResults(marked(section('one_case')), group);
    expect(truncated.map(result => result.passed)).toEqual([true, true, false]);
    expect(truncated[2].cases).toEqual([]);
    const failed = cargoBatchResults(marked(section('one_case'), 'running 1 test\ntest two_case ... FAILED\n\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n'), group);
    expect(failed.map(result => result.passed)).toEqual([true, true, false]);
    expect(failed[2].cases).toEqual([{ runner: 'cargo', file: 'two.test.rs', title: 'two_case', status: 'failed' }]);
  });
  it('never passes when one command prints two summaries and the next prints none', () => {
    const entry = (target: string): CargoBatchEntry => ({ suite: `shared.${target}.rust.unit`, package: 'erpx-server-shared', target, file: `${target}.test.rs`, arguments: ['test', '--locked', '--package', 'erpx-server-shared', '--test', target], environment: { A: '1' } });
    const [group] = cargoBatchGroups([entry('one'), entry('two')]);
    const section = (title: string) => `running 1 test\ntest ${title} ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n`;
    const marked = (...sections: string[]) => sections.map((body, index) => `ERPX_WORKSPACE_BUILD_BATCH_START:${index}\n${body}ERPX_WORKSPACE_BUILD_BATCH_END:${index}\n`).join('');
    expect(() => cargoBatchResults(marked(section('one_case') + section('one_again'), ''), group)).toThrow('CARGO_BATCH_SUMMARY_COUNT:0:2');
    expect(() => cargoBatchResults(`ERPX_WORKSPACE_BUILD_BATCH_END:0\nERPX_WORKSPACE_BUILD_BATCH_START:0\n${section('one_case')}`, group)).toThrow('CARGO_BATCH_MARKER_SEQUENCE:4:2');
  });

  it('refuses --batch for explicit non-Cargo suites and keeps default mixed selection', () => {
    const cargo = nativeSuite();
    const vitest = { ...nativeSuite(), id: 'shared.vitest.unit', framework: 'vitest' as const, cargo: undefined };
    expect(() => assertCargoBatchSuites([cargo, vitest], true)).toThrow('CARGO_BATCH_NON_CARGO_SUITE:shared.vitest.unit');
    expect(() => assertCargoBatchSuites([vitest], true)).toThrow('CARGO_BATCH_NON_CARGO_SUITE:shared.vitest.unit');
    expect(() => assertCargoBatchSuites([cargo], true)).not.toThrow();
    expect(() => assertCargoBatchSuites([cargo, vitest], false)).not.toThrow();
    expect(() => assertCargoBatchSuites([vitest], false)).toThrow('CARGO_BATCH_REQUIRES_CARGO_SUITE');
    expect(() => assertCargoBatchSuites([], false)).toThrow('CARGO_BATCH_REQUIRES_CARGO_SUITE');
  });
  it('returns failed batch results for every entry when summaries cannot be parsed', () => {
    const entry: CargoBatchEntry = { suite: 'shared.one.rust.unit', package: 'erpx-server-shared', target: 'one', file: 'one.test.rs', arguments: ['test', '--locked', '--package', 'erpx-server-shared', '--test', 'one'], environment: {} };
    const [group] = cargoBatchGroups([entry, { ...entry, suite: 'shared.copy.rust.unit' }]);
    expect(cargoBatchFailedResults(group)).toEqual(group.entries.map(item => ({ version: 1, framework: 'cargo', acceptance: false, file: item.file, passed: false, cases: [] })));
  });

  it('requires a real declared test target and prevents manifest-to-file substitution', () => {
    const root = fixtureRoot();
    expect(() => validateCargoSuite(nativeSuite(), root)).not.toThrow();
    expect(() => validateCargoSuite({ ...nativeSuite(), cargo: { package: 'erpx-server-shared', targets: ['missing'] } }, root)).toThrow('CARGO_TEST_TARGET_UNDECLARED');
    expect(() => validateCargoSuite({ ...nativeSuite(), files: [runtimeTest] }, root)).toThrow('CARGO_TARGET_FILE_MISMATCH');
    expect(() => validateCargoSuite({ ...nativeSuite(), verificationInputs: [shared] }, root)).toThrow('CARGO_SOURCE_INPUT_REQUIRED');
    expect(() => validateCargoSuite({ ...nativeSuite(), framework: undefined }, root)).toThrow('CARGO_CONFIG_WITHOUT_FRAMEWORK');
  });

  it('recognizes multiple explicit Cargo targets without swallowing later manifest sections', () => {
    expect(cargoTestTargets('[package]\nname="owner"\n[[test]]\nname="one"\npath="first.test.rs"\n[[test]]\nname="two"\npath="second.test.rs"\n[lints]\nworkspace=true\n')).toEqual([{ name: 'one', path: 'first.test.rs' }, { name: 'two', path: 'second.test.rs' }]);
    expect(() => cargoTestTargets('[[test]]\nname="unnamed-file"\n')).toThrow('EXPLICIT_CARGO_TEST_TARGET_REQUIRED');
  });
  it('requires registered worker features so conditional native cases cannot disappear from a passing receipt',()=>{
    const root=fixtureRoot(),sources=nativeSources();
    writeFileSync(join(root,shared),sources.get(shared)!+'required-features = ["worker"]\n[features]\nworker=[]\n');
    expect(()=>validateCargoSuite(nativeSuite(),root)).toThrow('CARGO_REQUIRED_FEATURE_MISSING');
    expect(()=>validateCargoSuite({...nativeSuite(),cargo:{...nativeSuite().cargo!,features:['worker']}},root)).not.toThrow();
    expect(cargoTestTargets('[[test]]\nname="worker"\npath="worker.test.rs"\nrequired-features = [\n "worker",\n "contract",\n]\n')).toEqual([{name:'worker',path:'worker.test.rs',requiredFeatures:['worker','contract']}]);
  });

  it('maps shared Rust source changes through local Cargo dependencies without creating JavaScript owner cycles', () => {
    const files = nativeSources(), graph = createWorkspaceGraph(files);
    const suites = [nativeSuite(), nativeSuite('erpx-server-runtime', 'runtime_foundation', runtimeTest, runtime)];
    expect(dependencyClosure(graph, [runtimeTest])).toContain('platform/shared/server/src/domain/money.rs');
    expect(selectWorkspaceSuites(graph, suites, { changed: ['platform/shared/server/src/domain/money.rs'] }).suites).toEqual(suites);
    expect(selectWorkspaceSuites(graph, suites, { changed: ['platform/runtime/server/src/lib.rs'] }).suites).toEqual([suites[1]]);
    expect(runtimeOwnerCycles(graph)).toEqual([]);
    expect(graph.runtimeImports.get('platform/runtime/server/src/lib.rs')?.size).toBe(0);
  });

  it('invalidates a Rust pure-test cache for source, lockfile and toolchain changes', () => {
    const files = nativeSources(), before = createWorkspaceGraph(files), fingerprint = workspaceFingerprint(before, [runtimeTest]);
    for (const input of ['platform/shared/server/src/domain/money.rs', 'Cargo.lock', 'rust-toolchain.toml']) {
      const changed = new Map(files); changed.set(input, changed.get(input)! + '\n# changed');
      expect(workspaceFingerprint(createWorkspaceGraph(changed), [runtimeTest]), input).not.toBe(fingerprint);
    }
  });

  it('retains the deleted Rust source edge from the base graph for candidate selection', () => {
    const files = nativeSources(), before = createWorkspaceGraph(files), changed = new Map(files);
    changed.delete('platform/shared/server/src/domain/money.rs');
    const suites = [nativeSuite(), nativeSuite('erpx-server-runtime', 'runtime_foundation', runtimeTest, runtime)];
    expect(selectCandidateSuites(createWorkspaceGraph(changed), before, suites, ['platform/shared/server/src/domain/money.rs']).suites).toEqual(suites);
  });
  it('checks selected worker and contract features without enabling vendored packaging dependencies', () => {
    const sources = nativeSources();
    sources.set('modules/identity-access/server/Cargo.toml', '[package]\nname="erpx-server-identity-access"\n[features]\ncontracts=["dep:ts-rs"]\n');
    const legal = { ...nativeSuite(), cargo: { package: 'erpx-server-legal', targets: ['pdf_validation'], features: ['pdf-verifier'] } };
    expect(cargoQualityFeatureArguments(sources, [legal])).toEqual(['--features', 'erpx-server-identity-access/contracts,erpx-server-legal/pdf-verifier']);
    expect(cargoQualityFeatureArguments(nativeSources(), [nativeSuite()])).toEqual([]);
  });
  it('tracks a separate composition binary through runtime infrastructure without an owner dependency cycle', () => {
    const sources = nativeSources(), service = 'platform/composition/Cargo.toml', test = 'tests/unit/shared.architecture/rust-composition.test.rs';
    sources.set('Cargo.toml', sources.get('Cargo.toml')! + 'erpx-server-runtime = { path = "platform/runtime/server" }\n');
    sources.set(service, '[package]\nname="erpx-service"\n[dependencies]\nerpx-server-runtime.workspace = true\n[[test]]\nname="composition"\npath="../../tests/unit/shared.architecture/rust-composition.test.rs"\n');
    sources.set('platform/composition/src/main.rs', 'fn main() {}'); sources.set(test, '#[test] fn owners_are_pending() {}');
    const suite = nativeSuite('erpx-service', 'composition', test, service), graph = createWorkspaceGraph(sources);
    expect(dependencyClosure(graph, [test])).toContain('platform/shared/server/src/domain/money.rs');
    expect(selectWorkspaceSuites(graph, [nativeSuite(), suite], { changed: ['platform/composition/src/main.rs'] }).suites).toEqual([suite]);
    expect(runtimeOwnerCycles(graph)).toEqual([]);
  });

  it('includes added and removed migrations through declared native resource roots', () => {
    const sources = nativeSources(), migration = 'migrations/postgres/control/0001_init.sql', added = 'migrations/postgres/control/0002_next.sql';
    sources.set(runtime, sources.get(runtime)! + '[package.metadata.erpx]\nverification-roots = [\n  "../../../migrations/postgres",\n]\n');
    sources.set(migration, 'CREATE TABLE initial(id int);');
    const before = createWorkspaceGraph(sources), suites = [nativeSuite(), nativeSuite('erpx-server-runtime', 'runtime_foundation', runtimeTest, runtime)];
    const candidate = new Map(sources); candidate.set(added, 'ALTER TABLE initial ADD COLUMN next int;');
    expect(selectCandidateSuites(createWorkspaceGraph(candidate), before, suites, [added]).suites).toEqual([suites[1]]);
    expect(workspaceFingerprint(createWorkspaceGraph(candidate), [runtimeTest])).not.toBe(workspaceFingerprint(before, [runtimeTest]));
    const invalid = new Map(sources); invalid.set(runtime, sources.get(runtime)!.replace('../../../migrations/postgres', '../../../../outside'));
    expect(() => createWorkspaceGraph(invalid)).toThrow('CARGO_RESOURCE_ROOT_INVALID');
    candidate.delete(migration);
    expect(selectCandidateSuites(createWorkspaceGraph(candidate), before, suites, [migration]).suites).toEqual([suites[1]]);
  });

});
