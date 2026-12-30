import{workspaceBrowserFixtureProfile,type WorkspaceFixtureProfile}from '../testing/development-host-profile';
import {productIds,type ProductId} from "@erpx/platform-contracts/product-registry";
/** Disposable browser acceptance workspace. Never reuses development/production databases or sessions.
 * ERPX_BROWSER_SIMULATION_PORT=3104 bun run demo:prepare
 * ERPX_BROWSER_SIMULATION_PORT=3104 bun scripts/local/run-server-script.ts scripts/local/browser-simulation.ts prepare-diagnostic
 * ERPX_BROWSER_SIMULATION_PORT=3104 bun run demo:start <run-id>
 * ERPX_BROWSER_SIMULATION_PORT=3104 ERPX_BROWSER_SIMULATION_RELEASE_DIR=<release> bun run demo:start <run-id>
 * ERPX_BROWSER_SIMULATION_PORT=3104 bun run demo:destroy <run-id>
 */
import {mkdir,readFile,writeFile,chmod,open,rm,realpath,readdir,stat} from 'node:fs/promises';
import {existsSync} from 'node:fs';
import {resolve,join,dirname} from 'node:path';
import {createHash,randomBytes} from 'node:crypto';
import {spawn,spawnSync} from 'node:child_process';
import {createInterface} from 'node:readline';
import {createServer} from 'node:net';
import {createServer as createHttpServer,request as httpRequest} from 'node:http';
import {Pool} from 'pg';
import {PostgresDatabase} from "@erpx/platform-runtime-server/adapters/runtime/postgres";
import {inspectMigrations,migrateDatabase} from "@erpx/platform-runtime-server/adapters/runtime/migrations";
import {generalCompanyDemoGuide} from "../../fixtures/shared/builders/general-company-demo";
import {placeScopedBrowserEmployee} from "../../fixtures/people_payroll/builders/scoped-browser-staff";
import {runtimeSourceFingerprint,runtimeSourceManifest} from './source-fingerprint';
async function assertPreparationSource(root:string,app:string,sourceFingerprint:string){
 const [rootFingerprint,appFingerprint]=await Promise.all([runtimeSourceFingerprint(root),runtimeSourceFingerprint(app)]);
 if(rootFingerprint===sourceFingerprint&&appFingerprint===sourceFingerprint)return;
 const [rootFiles,appFiles]=await Promise.all([runtimeSourceManifest(root),runtimeSourceManifest(app)]);
 const missing=[...appFiles.keys()].filter(name=>!rootFiles.has(name)).slice(0,20);
 const extra=[...rootFiles.keys()].filter(name=>!appFiles.has(name)).slice(0,20);
 const changed=[...rootFiles].filter(([name,digest])=>appFiles.has(name)&&appFiles.get(name)!==digest).map(([name])=>name).slice(0,20);
 console.error(JSON.stringify({event:'browser_source_mismatch',rootFingerprint,appFingerprint,sourceFingerprint,missing,extra,changed}));
 throw new Error('BROWSER_PREPARATION_SOURCE_CHANGED');
}

import {copyReleaseArtifact} from './copy-release-artifact';
import {workspaceCopyInput,copyWorkspaceSnapshot} from './workspace-copy-input';
import {developmentHostOrigin,workspaceBrowserApps,workspaceBrowserBundler} from '../testing/development-host-profile';
import {expandNativeApiPaths,loadNativeApiPaths} from './native-api-paths';
import {linkBrowserWorkspaceModules} from '../testing/browser-workspace-modules';
import {scannerEnv} from './app-task';
import {clonedFixtureMetadata,isolatedAiCredentialEnvironment,isClonedFixtureDocument,isCaseExecutionEvidence,moduleBrowserReleaseVerificationCompanyIds} from '../testing/browser-fixture-metadata';
import {browserChildEnvironment} from '../testing/runner-environment';
import {ephemeralFilesActor,validatedOfflineFilesConfig} from './offline-files-config';
import {cloneSchemaTemplate,ensureSchemaTemplate,postgresFixtureFingerprint,type DatabaseSlot,type Template} from '../../tests/support/postgres-templates';
const root=resolve(import.meta.dir,'../..'),parent=join(root,'.runtime/browser'),port=Number(process.env.ERPX_BROWSER_SIMULATION_PORT??'3102');
if(![3102,3104].includes(port))throw new Error('UNSUPPORTED_BROWSER_SIMULATION_PORT');
const useWebpack=process.env.ERPX_BROWSER_SIMULATION_WEBPACK==='1';
if(useWebpack&&port!==3104)throw new Error('WEBPACK_IS_FOR_UAT_SIMULATION_ONLY');
const origin=`http://127.0.0.1:${port}`;
const node=resolve(process.env.ERPX_NODE_BIN??join(root,'.runtime/node/node-v26.11.1-darwin-arm64/bin/node'));
const profile=process.env.ERPX_BROWSER_SIMULATION_PROFILE??'general-company';
if(!['general-company','hospitality','engineering','legal','uat','local-seed','staff-work','expense','work-cards','messaging','services','executive-work','booking'].includes(profile))throw new Error('UNSUPPORTED_BROWSER_SIMULATION_PROFILE');
const oasisInterview=process.env.ERPX_BROWSER_SIMULATION_OASIS_INTERVIEW==='1';
if(oasisInterview&&profile!=='general-company')throw new Error('OASIS_INTERVIEW_REQUIRES_GENERAL_COMPANY');
if(Bun.version!=='1.4.3'||Bun.spawnSync([node,'--version']).stdout.toString().trim()!=='v26.11.1')throw new Error('PINNED_TOOLCHAIN_REQUIRED');
let adminUrl=process.env.ERPX_TEST_ADMIN_URL;
if(!adminUrl)for(const file of ['.env.test.local','.env.test','.env.local']){const path=join(root,file);if(!existsSync(path))continue;const value=(await readFile(path,'utf8')).match(/^\s*(?:export\s+)?ERPX_TEST_ADMIN_URL\s*=\s*(.*?)\s*$/m)?.[1];if(value){adminUrl=value.replace(/^(["'])(.*)\1$/,'$2');break;}}
if(!adminUrl)throw new Error('ISOLATED_TEST_ADMIN_REQUIRED');
const connection=new URL(adminUrl);if(connection.hostname!=='127.0.0.1'||!['5432','49152'].includes(connection.port)||connection.username!=='erpx_test_admin'||connection.pathname!=='/postgres')throw new Error('UNSAFE_TEST_DATABASE_ADMIN');
const tracks={CONTROL_DB:'control',CONTROL_READ_DB:'control-read',H001_DB:'holding-write',H001_READ_DB:'holding-read',H002_DB:'holding-write',H002_READ_DB:'holding-read',H003_DB:'holding-write',H003_READ_DB:'holding-read'} as const;
const mode=process.argv[2],diagnostic=mode==='prepare-diagnostic',run=mode==='prepare'||diagnostic?(process.env.ERPX_BROWSER_SIMULATION_RUN_ID??randomBytes(6).toString('hex')):process.argv[3];
if(!run||!/^([a-f0-9]{12})$/.test(run))throw new Error('EXACT_BROWSER_RUN_ID_REQUIRED');
const directory=join(parent,run),app=join(directory,'app'),manifestPath=join(directory,'databases.json'),statePath=join(directory,'state.json');
type State={nativeAccount?:{pid:number;port:number;bin:string;authority?:string[]};workspaceFixtureProfile?:WorkspaceFixtureProfile;executionMode?:"development-smoke";workspaceApps?:string[];workspaceBundler?:"webpack"|"turbopack";workspaceConsoleRetired?:boolean;workspaceDom?:boolean;run:string;prefix:string;createdAt:string;origin:string;port?:number;profile?:string;providerFixture?:boolean;templateRun?:string;ready?:boolean;diagnostic?:boolean;pid?:number;applicationPoolMax?:number;controlPoolMax?:number;jobsPid?:number|null;jobsStartedAt?:string;readinessPid?:number;readinessEntrypoint?:string;jobsPaused?:boolean;sourceFingerprint?:string;softwareVersion?:string;webEntrypoint?:string;jobsEntrypoint?:string;productHosts?:boolean;executiveWorkHosts?:boolean;formsHosts?:boolean;release?:{id:string;fileManifestSha256:string};fixture?:Record<string,unknown>};
const productHosts=process.env.ERPX_BROWSER_SIMULATION_PRODUCT_HOSTS==='1';
if(productHosts&&(port!==3104||!process.env.ERPX_PRODUCT_HOST_PLAN||!process.env.ERPX_PRODUCT_HOST_PLAN_SHA256))throw Error('EXPLICIT_PRODUCT_HOST_ARM_REQUIRED');
const executiveWorkHosts=process.env.ERPX_BROWSER_SIMULATION_EXECUTIVE_WORK_HOSTS==='1';
if(executiveWorkHosts&&(port!==3104||profile!=='executive-work'||productHosts))throw Error('EXACT_EXECUTIVE_WORK_HOST_MODE_REQUIRED');
const formsHosts=process.env.ERPX_BROWSER_SIMULATION_FORMS_HOSTS==='1';
if(formsHosts&&(port!==3104||profile!=='engineering'||!process.env.ERPX_FORMS_HOST_PLAN||!process.env.ERPX_FORMS_HOST_PLAN_SHA256||productHosts||executiveWorkHosts))throw Error('EXACT_FORMS_HOST_ENGINEERING_MODE_REQUIRED');
if(!formsHosts&&(process.env.ERPX_FORMS_HOST_PLAN!==undefined||process.env.ERPX_FORMS_HOST_PLAN_SHA256!==undefined))throw Error('FORMS_HOST_PLAN_REQUIRES_FORMS_MODE');
if([productHosts,executiveWorkHosts,formsHosts].filter(Boolean).length>1)throw Error('BROWSER_HOST_MODES_ARE_EXCLUSIVE');
const workspaceApps=workspaceBrowserApps(process.env.ERPX_BROWSER_WORKSPACE_APPS);
const workspaceBundler=workspaceBrowserBundler(process.env.ERPX_BROWSER_WORKSPACE_BUNDLER);
const workspaceConsoleRetired=process.env.ERPX_BROWSER_WORKSPACE_CONSOLE_RETIRED==='1';
const workspaceFixtureProfile=workspaceBrowserFixtureProfile(process.env.ERPX_BROWSER_WORKSPACE_FIXTURE_PROFILE,workspaceApps,workspaceConsoleRetired);
if(process.env.ERPX_BROWSER_WORKSPACE_CONSOLE_RETIRED!==undefined&&(!workspaceApps||!workspaceConsoleRetired))throw new Error('EXPLICIT_DEVELOPMENT_CONSOLE_PROFILE_REQUIRED');
if(!workspaceApps&&process.env.ERPX_BROWSER_WORKSPACE_BUNDLER!==undefined)throw new Error('WORKSPACE_BUNDLER_REQUIRES_WORKSPACE_PROFILE');
if(workspaceApps&&(process.env.ERPX_BROWSER_EXECUTION_MODE!=='development-smoke'||port!==3104||productHosts||executiveWorkHosts||formsHosts||process.env.ERPX_BROWSER_SIMULATION_RELEASE_DIR||process.env.ERPX_PMS_PROVIDER_FIXTURE==='1'))throw new Error('WORKSPACE_BROWSER_IS_DEVELOPMENT_ONLY');
const workspaceDomRaw=process.env.ERPX_BROWSER_WORKSPACE_DOM;
if(workspaceDomRaw!==undefined&&workspaceDomRaw!=='1')throw new Error('EXPLICIT_WORKSPACE_DOM_PROFILE_REQUIRED');
const workspaceDom=workspaceDomRaw==='1';
if(workspaceDom&&(!workspaceApps||workspaceApps.includes('compat')))throw new Error('WORKSPACE_DOM_REQUIRES_WORKSPACE_PROFILE');
const localAttachmentMode=process.env.ERPX_BROWSER_SIMULATION_ATTACHMENTS==='local';
const localJobsEnabled=process.env.ERPX_BROWSER_SIMULATION_JOBS==='1';
const legalDemoEnabled=process.env.ERPX_BROWSER_SIMULATION_LEGAL==='1';
const menuImagesEnabled=process.env.ERPX_BROWSER_SIMULATION_MENU_IMAGES==='1';
const omitHospitalityFixture=workspaceDom&&Boolean(workspaceApps?.every(id=>['account','apps','admin','portal','legal-portal','forms'].includes(id)))&&profile==='general-company'&&workspaceFixtureProfile===undefined&&!legalDemoEnabled&&!menuImagesEnabled;
const pmsScaleEnabled=process.env.ERPX_BROWSER_SIMULATION_PMS_SCALE==='1';
const pmsProviderFixtureEnabled=process.env.ERPX_PMS_PROVIDER_FIXTURE==='1';
if(pmsProviderFixtureEnabled&&(profile!=='booking'||port!==3104||pmsScaleEnabled||!localJobsEnabled||!localAttachmentMode))throw new Error('PMS_PROVIDER_FIXTURE_REQUIRES_ISOLATED_BOOKING_SCANNER_JOBS');
if(pmsScaleEnabled&&(profile!=='booking'||port!==3104))throw new Error('PMS_SCALE_REQUIRES_EXACT_BOOKING_RELEASE_PROFILE');
const pmsScalePool=process.env.ERPX_BROWSER_SIMULATION_PMS_POOL_MAX??'4';
if(!['4','8','16'].includes(pmsScalePool)||(!pmsScaleEnabled&&process.env.ERPX_BROWSER_SIMULATION_PMS_POOL_MAX!==undefined))throw new Error('EXACT_PMS_SCALE_POOL_REQUIRED');
const pmsControlPool=process.env.ERPX_BROWSER_SIMULATION_PMS_CONTROL_POOL_MAX??'5';
if(!['5','8'].includes(pmsControlPool)||(!pmsScaleEnabled&&process.env.ERPX_BROWSER_SIMULATION_PMS_CONTROL_POOL_MAX!==undefined))throw new Error('EXACT_PMS_CONTROL_POOL_REQUIRED');
const assetsEnforced=process.env.ERPX_ASSETS_PACKAGE_ENFORCEMENT==='enforced';
if(process.env.ERPX_ASSETS_PACKAGE_ENFORCEMENT!==undefined&&!assetsEnforced)throw new Error('UNSUPPORTED_ASSETS_PACKAGE_ENFORCEMENT');
if(assetsEnforced&&((process.env.ERPX_ENVIRONMENT!==undefined&&process.env.ERPX_ENVIRONMENT!=='local')||productHosts||executiveWorkHosts||formsHosts||workspaceApps))throw new Error('ASSETS_ENFORCEMENT_REQUIRES_ISOLATED_LOCAL_RUN');
const safeEnv=(secret:string)=>({
 ...Object.fromEntries(Object.entries(process.env).filter(([name])=>name.startsWith('NEXT_PUBLIC_'))),
 PATH:`${dirname(node)}:${process.env.PATH??''}`,
 HOME:process.env.HOME??'',
 TMPDIR:process.env.TMPDIR??'/tmp',
 NODE_ENV:'development' as const,
 ...(workspaceApps?{ERPX_BROWSER_EXECUTION_MODE:'development-smoke',...(workspaceFixtureProfile?{ERPX_BROWSER_WORKSPACE_FIXTURE_PROFILE:workspaceFixtureProfile}:{}),ERPX_BROWSER_WORKSPACE_APPS:JSON.stringify(workspaceApps),ERPX_BROWSER_WORKSPACE_BUNDLER:workspaceBundler,...(workspaceConsoleRetired?{ERPX_BROWSER_WORKSPACE_CONSOLE_RETIRED:'1'}:{}),...(workspaceDom?{ERPX_BROWSER_WORKSPACE_DOM:'1'}:{})}:{}),
 // Match workspace dev headroom while compiling the complete route inventory.
 NODE_OPTIONS:'--max-old-space-size=8192',
 ERPX_ENVIRONMENT:'local',
 ...(assetsEnforced?{ERPX_ASSETS_PACKAGE_ENFORCEMENT:'enforced'}:{}),
 ERPX_BROWSER_SIMULATION_PORT:String(port),
 ERPX_BROWSER_SIMULATION_RUN_ID:run,
 ERPX_BROWSER_SIMULATION:'thai-hotel-v1',
 ERPX_AI_ADAPTER:'deterministic-v1',
 ERPX_PAYROLL_ADAPTER:'synthetic-fixtures-v1',
 ERPX_EMAIL_ADAPTER:'sandbox',
 ...(pmsScaleEnabled?{ERPX_BROWSER_SIMULATION_PMS_SCALE:'1',ERPX_BROWSER_SIMULATION_PMS_POOL_MAX:pmsScalePool,ERPX_BROWSER_SIMULATION_PMS_CONTROL_POOL_MAX:pmsControlPool,ERPX_PMS_RELEASE_DIAGNOSTICS:'1',ERPX_PERF_LOG:'1'}:{}),
 ...(profile==='booking'||workspaceFixtureProfile==='public-hosts'?{RESEND_API_KEY:'deterministic-browser-booking',RESEND_FROM:'Fictional Hotel <hotel@example.test>'}:{}),
 ...(process.env.ERPX_BROWSER_SIMULATION_CUSTOMER_PORTAL_INVITATIONS==='1'&&profile==='engineering'&&[3102,3104].includes(port)?{ERPX_BROWSER_SIMULATION_CUSTOMER_PORTAL_INVITATIONS:'1',RESEND_API_KEY:'isolated-sandbox-no-provider-key',RESEND_FROM:'Fictional <no-reply@example.test>'}:{}),
 ...(pmsProviderFixtureEnabled?{ERPX_PMS_PROVIDER_FIXTURE:'1',PMS_STRIPE_BOOKING_ENABLED:'true',POS_STRIPE_TEST_SECRET_KEY:'sk_test_erpx_fictional_provider',POS_STRIPE_TEST_WEBHOOK_SECRET:'whsec_erpx_fictional_provider'} : {}),
 // Explicit fixture activation for the existing restaurant/hotel pilot.
 // The compiled runtime still checks the enrolled Company and both owners.
 ERPX_POS_ROOM_CHARGE_PILOT_ENABLED:'true',
 ERPX_PUBLIC_ORIGIN:origin,
 ERPX_MARKETING_ORIGIN:`http://dev-erpx.localhost:${port}`,
 ERPX_FRONT_PMS_ORIGIN:`http://dev-pms.localhost:${port}`,
 ERPX_FRONT_POS_ORIGIN:`http://dev-pos.localhost:${port}`,
 BETTER_AUTH_URL:origin,
 BETTER_AUTH_SECRET:secret,
 ...isolatedAiCredentialEnvironment(secret),
 ERPX_DATA_DIR:directory,
 ERPX_DATABASE_MANIFEST:manifestPath,
 ERPX_PUBLIC_BETA:'false',
 NEXT_DEPLOYMENT_ID:`browser-simulation-${run}`,
 NEXT_TELEMETRY_DISABLED:'1',
 ERPX_DEV_PG_POOL_MAX:'2',
 ERPX_APP_PG_POOL_MAX:pmsScaleEnabled?pmsScalePool:'1',
 ERPX_CONTROL_PG_POOL_MAX:pmsScaleEnabled?pmsControlPool:'5',
 ...(localAttachmentMode||port===3104||profile==='engineering'?{
  ERPX_ATTACHMENTS_V2:'true',
  ERPX_ATTACHMENT_UPLOAD_FREEZE:'false',
  ...scannerEnv(process.env),
  ERPX_CLAMAV_DATABASE_DIR:process.env.ERPX_CLAMAV_DATABASE_DIR??join(root,'.scratch/dev/clamav/db'),
  ERPX_CLAMAV_VERSION:process.env.ERPX_CLAMAV_VERSION??'1.5.5',
  ERPX_HEIF_CONVERT:process.env.ERPX_HEIF_CONVERT??'/opt/homebrew/opt/libheif/bin/heif-convert',
  ERPX_HEIF_ENC:process.env.ERPX_HEIF_ENC??'/opt/homebrew/opt/libheif/bin/heif-enc',
  ERPX_PDFTOPPM_BIN:process.env.ERPX_PDFTOPPM_BIN??'/opt/homebrew/bin/pdftoppm',
  ERPX_FILES_PREVIEW_BIN:process.env.ERPX_FILES_PREVIEW_BIN??join(root,'target/debug/erpx-render-preview'),
  ...(process.env.ERPX_NATIVE_FILES_CONFIG?{ERPX_NATIVE_FILES_CONFIG:process.env.ERPX_NATIVE_FILES_CONFIG}:{}),
  ...(process.env.ERPX_NATIVE_PLATFORM_ENGINEERING_CONFIG?{ERPX_NATIVE_PLATFORM_ENGINEERING_CONFIG:process.env.ERPX_NATIVE_PLATFORM_ENGINEERING_CONFIG}:{}),
 }:{}),
});
async function assertAdmin(admin:Pool){const role=(await admin.query('SELECT current_user name,rolsuper,rolcreatedb,rolcreaterole FROM pg_roles WHERE rolname=current_user')).rows[0];if(role.name!=='erpx_test_admin'||role.rolsuper||!role.rolcreatedb||role.rolcreaterole)throw new Error('UNSAFE_TEST_DATABASE_ROLE');const forbidden=await admin.query("SELECT datname FROM pg_database WHERE (datname LIKE 'epsx\\_%' ESCAPE '\\' OR datname IN ('n8n','plf_webapp_dev')) AND has_database_privilege(current_user,datname,'CONNECT')");if(forbidden.rowCount)throw new Error('TEST_ADMIN_CAN_CONNECT_TO_OTHER_PROJECT');}
async function writePrivate(path:string,value:unknown){await writeFile(path,JSON.stringify(value,null,2)+'\n',{mode:0o600});await chmod(path,0o600);}
function assertCohortManifest(value:{version:number;databases:Record<string,string>;slots:Array<{id:string;write:string;read:string;files:string;internal?:boolean}>}){
 const expected=Object.keys(tracks).sort();
 if(value.version!==1||JSON.stringify(Object.keys(value.databases).sort())!==JSON.stringify(expected)||value.slots.length!==3)throw new Error('EXACT_EIGHT_COHORT_BINDINGS_REQUIRED');
 for(const binding of expected){const url=new URL(value.databases[binding]);if(url.hostname!=='127.0.0.1'||!['5432','49152'].includes(url.port)||url.username!=='erpx_test_admin'||url.pathname!==`/erpx_browser_${run}_${binding.toLowerCase()}`)throw new Error('COHORT_DATABASE_IDENTITY_CHANGED');}
 for(const id of ['h001','h002','h003']){const slot=value.slots.filter(item=>item.id===id),prefix=id.toUpperCase();if(slot.length!==1||slot[0].write!==`${prefix}_DB`||slot[0].read!==`${prefix}_READ_DB`||slot[0].files!==`${prefix}_FILES`||id==='h003'&&slot[0].internal!==true)throw new Error('COHORT_SLOT_IDENTITY_CHANGED');}
}
async function assertDomBundle(){const bundleDir=process.env.ERPX_BROWSER_DOM_BUNDLE_DIR;if(!bundleDir||resolve(bundleDir)!==bundleDir||!existsSync(join(bundleDir,'dom/index.html'))||!(await readFile(join(bundleDir,'dom/index.html'),'utf8')).includes('/dom/assets/'))throw new Error('DOM_BUNDLE_REQUIRED');return bundleDir;}
const reconcileStages=['source-identity','gate','scope','files-backfill','files-scan','files-reconcile','billing-bindings','billing-config','billing-drain','runtime-readiness','billing-reconcile','billing-readiness','adjudication','final-insert','receipt'] as const;
const reconcileCodes=['RECONCILIATION_SOURCE_IDENTITY_MISMATCH','FINAL_RECONCILIATION_REQUIRES_GATE_DISABLED','FINAL_RECONCILIATION_REQUIRES_APPLY_CHECKSUM_AND_UPLOAD_FREEZE','OFFLINE_SCAN_REQUIRES_APPLY_AND_UPLOAD_FREEZE','HOLDING_SLUG_AMBIGUOUS','HOLDING_SLUG_UNRESOLVED','BILLING_DRAIN_CONFIG_MALFORMED','BILLING_DRAIN_TARGET_MISMATCH','BILLING_DRAIN_TARGET_UNRESOLVED','BILLING_DRAIN_UNAVAILABLE','BILLING_DRAIN_CONFIGURATION_INVALID','BILLING_DRAIN_REQUEST_INVALID','BILLING_DRAIN_RESPONSE_INVALID','BILLING_DRAIN_OWNER_REJECTED','BILLING_DRAIN_UNKNOWN_FAILURE','RECONCILE_UNKNOWN_FAILURE'] as const;
type ReconcileStage=typeof reconcileStages[number];
type ReconcileCode=typeof reconcileCodes[number];
type ReconcileEvent={stage:ReconcileStage;code:ReconcileCode};
function safeReconcileEvent(value:unknown):ReconcileEvent|null{
 if(!value||typeof value!=='object')return null;
 const candidate=value as Record<string,unknown>;
 if(Object.keys(candidate).length!==4)return null;
 if(candidate.event!=='attachment_reconcile_failed'||candidate.schemaVersion!==1)return null;
 if(!reconcileStages.includes(candidate.stage as ReconcileStage))return null;
 if(!reconcileCodes.includes(candidate.code as ReconcileCode))return null;
 return {stage:candidate.stage as ReconcileStage,code:candidate.code as ReconcileCode};
}
function parseReconcileFailure(text:string):ReconcileEvent|null{
 for(const line of text.split('\n')){
  const trimmed=line.trim();
  if(!trimmed.startsWith('{"event":"attachment_reconcile_failed"'))continue;
  let parsed:unknown;
  try{parsed=JSON.parse(trimmed);}catch{return null;}
  return safeReconcileEvent(parsed);
 }
 return null;
}
async function readReconcileFailure(path:string):Promise<ReconcileEvent|null>{
 try{return parseReconcileFailure(await readFile(path,'utf8'));}catch{return null;}
}
const baselineStages=['scope','config','spawn','receipt','verify'] as const;
const baselineCategories=['scope-query-failed','config-invalid','spawn-failed','child-exit','receipt-invalid','gate-not-ready','scope-mismatch','unknown','invalid-evidence'] as const;
const baselineErrorCodes=['BROWSER_BASELINE_SCOPE_QUERY_FAILED','BROWSER_BASELINE_CONFIG_INVALID','BROWSER_BASELINE_SPAWN_FAILED','BROWSER_BASELINE_RECONCILIATION_FAILED','BROWSER_BASELINE_RECEIPT_UNPARSEABLE','BROWSER_BASELINE_ATTACHMENT_GATE_NOT_READY','BROWSER_BASELINE_RECONCILIATION_SCOPE_MISMATCH','BROWSER_BASELINE_UNKNOWN_FAILURE','BROWSER_BASELINE_EVIDENCE_INVALID'] as const;
type BaselineStage=typeof baselineStages[number];
type BaselineCategory=typeof baselineCategories[number];
type BaselineErrorCode=typeof baselineErrorCodes[number];
const baselineConfigReasons=['files-config-invalid','connection-port-invalid','lease-config-invalid','pos-seed-invalid','seed-native-stop-failed','seed-native-not-ready'] as const;
type BaselineConfigReason=typeof baselineConfigReasons[number];
type BaselineFailure={schemaVersion:1;stage:BaselineStage;category:BaselineCategory;childExit:number|null;errorCode:BaselineErrorCode;configReason:BaselineConfigReason|null;resultBytes:number|null;errorBytes:number|null;innerStage:ReconcileStage|null;innerCode:ReconcileCode|null};
const baselineFailureFallback:BaselineFailure={schemaVersion:1,stage:'receipt',category:'invalid-evidence',childExit:null,errorCode:'BROWSER_BASELINE_EVIDENCE_INVALID',configReason:null,resultBytes:null,errorBytes:null,innerStage:null,innerCode:null};
function safeBaselineFailure(value:unknown):BaselineFailure{
 if(!value||typeof value!=='object')return baselineFailureFallback;
 const candidate=value as Record<string,unknown>;
 const size=(entry:unknown)=>typeof entry==='number'&&Number.isSafeInteger(entry)&&entry>=0?entry:null;
 if(candidate.schemaVersion!==1)return baselineFailureFallback;
 if(!baselineStages.includes(candidate.stage as BaselineStage))return baselineFailureFallback;
 if(!baselineCategories.includes(candidate.category as BaselineCategory))return baselineFailureFallback;
 if(!baselineErrorCodes.includes(candidate.errorCode as BaselineErrorCode))return baselineFailureFallback;
 const inner=safeReconcileEvent({event:'attachment_reconcile_failed',schemaVersion:1,stage:candidate.innerStage,code:candidate.innerCode});
 return {schemaVersion:1,stage:candidate.stage as BaselineStage,category:candidate.category as BaselineCategory,childExit:typeof candidate.childExit==='number'&&Number.isSafeInteger(candidate.childExit)?candidate.childExit:null,errorCode:candidate.errorCode as BaselineErrorCode,configReason:candidate.category==='config-invalid'&&candidate.errorCode==='BROWSER_BASELINE_CONFIG_INVALID'&&baselineConfigReasons.includes(candidate.configReason as BaselineConfigReason)?candidate.configReason as BaselineConfigReason:null,resultBytes:size(candidate.resultBytes),errorBytes:size(candidate.errorBytes),innerStage:inner?.stage??null,innerCode:inner?.code??null};
}
async function reportPreservedBaselineFailure(runDirectory:string){
 const failurePath=join(runDirectory,'attachment-baseline-failure.json');
 if(!existsSync(failurePath))return;
 let failure:BaselineFailure;
 try{failure=safeBaselineFailure(JSON.parse(await readFile(failurePath,'utf8')));}catch{failure=baselineFailureFallback;}
 console.log(JSON.stringify({event:'browser_baseline_failure_preserved',...failure}));
}
async function freePort(){const server=createServer();await new Promise<void>((ok,no)=>{server.once('error',no);server.listen(port,'127.0.0.1',()=>server.close(error=>error?no(error):ok()));});}
if(mode==='prepare'||diagnostic){
 if(diagnostic&&port!==3104)throw new Error('SEED_DIAGNOSTIC_REQUIRES_ISOLATED_3104');
 const sourceFingerprint=await runtimeSourceFingerprint(root);
 if(process.env.ERPX_SERVER_SCRIPT_SOURCE_FINGERPRINT&&process.env.ERPX_SERVER_SCRIPT_SOURCE_FINGERPRINT!==sourceFingerprint)
  throw new Error('BROWSER_FIXTURE_COMPILED_SOURCE_MISMATCH');
 await freePort();if(existsSync(directory))throw new Error('BROWSER_RUN_ALREADY_EXISTS');await mkdir(directory,{recursive:true,mode:0o700});const prefix=`erpx_browser_${run}`,state:State={...(process.env.ERPX_BROWSER_EXECUTION_MODE==='development-smoke'?{executionMode:'development-smoke' as const}:{}),...(workspaceApps?{workspaceApps,workspaceBundler,workspaceConsoleRetired,workspaceFixtureProfile,...(workspaceDom?{workspaceDom:true}:{})}:{}),run,prefix,createdAt:new Date().toISOString(),origin,port,profile,sourceFingerprint,...(productHosts?{productHosts:true}:{}),...(executiveWorkHosts?{executiveWorkHosts:true}:{}),...(formsHosts?{productHosts:false,executiveWorkHosts:false,formsHosts:true}:{})};await writePrivate(statePath,state);
 if(workspaceDom)await assertDomBundle();
 const templateRun=process.env.ERPX_BROWSER_SIMULATION_TEMPLATE_RUN;
 if(templateRun){
  if(!/^[a-f0-9]{12}$/.test(templateRun)||templateRun===run)throw new Error('EXACT_BROWSER_TEMPLATE_RUN_REQUIRED');
  const templateDirectory=join(parent,templateRun),template=JSON.parse(await readFile(join(templateDirectory,'state.json'),'utf8')) as State;
  if((template.workspaceFixtureProfile??null)!==(workspaceFixtureProfile??null)||Boolean(template.workspaceConsoleRetired)!==workspaceConsoleRetired||(template.workspaceBundler??"webpack")!==workspaceBundler||Boolean(template.workspaceDom)!==workspaceDom||JSON.stringify(template.workspaceApps??null)!==JSON.stringify(workspaceApps)||template.executionMode!==state.executionMode||template.run!==templateRun||template.prefix!==`erpx_browser_${templateRun}`||template.profile!==profile||Boolean(template.productHosts)!==productHosts||Boolean(template.executiveWorkHosts)!==executiveWorkHosts||Boolean(template.formsHosts)!==formsHosts||template.port!==port||template.origin!==origin||!template.ready||template.diagnostic||template.pid||template.jobsPid||template.release||template.sourceFingerprint!==sourceFingerprint||await runtimeSourceFingerprint(join(templateDirectory,'app'))!==sourceFingerprint)throw new Error('FROZEN_BROWSER_TEMPLATE_REQUIRED');
  if(Boolean(template.providerFixture)!==pmsProviderFixtureEnabled)throw new Error('FROZEN_PROVIDER_TEMPLATE_SETTING_REQUIRED');
  const templateManifest=JSON.parse(await readFile(join(templateDirectory,'databases.json'),'utf8')) as {version:number;databases:Record<string,string>;slots:Array<{id:string;write:string;read:string;files:string;internal?:boolean}>};
  for(const [binding,value] of Object.entries(templateManifest.databases)){
   const url=new URL(value);if(!Object.keys(tracks).includes(binding)||url.hostname!=='127.0.0.1'||!['5432','49152'].includes(url.port)||url.username!=='erpx_test_admin'||url.pathname!==`/erpx_browser_${templateRun}_${binding.toLowerCase()}`)throw new Error('BROWSER_TEMPLATE_DATABASE_IDENTITY_CHANGED');
  }
  if(Object.keys(templateManifest.databases).length!==8)throw new Error('EXACT_EIGHT_TEMPLATE_DATABASES_REQUIRED');
  const admin=new Pool({connectionString:adminUrl,max:1}),databases:Record<string,string>={};
  try{
   await assertAdmin(admin);
   for(const binding of Object.keys(tracks)){
    const source=`erpx_browser_${templateRun}_${binding.toLowerCase()}`,name=`${prefix}_${binding.toLowerCase()}`;
    const owner=(await admin.query('SELECT pg_get_userbyid(datdba) owner FROM pg_database WHERE datname=$1',[source])).rows[0];
    if(owner?.owner!=='erpx_test_admin')throw new Error('QUIESCENT_OWNED_BROWSER_TEMPLATE_REQUIRED');
    // A just-exited preparation process can still have a backend finishing its
    // socket close. Never terminate it; wait for the owned template to quiesce.
    const until=Date.now()+10_000;
    while((await admin.query('SELECT 1 FROM pg_stat_activity WHERE datname=$1',[source])).rowCount){
     if(Date.now()>=until)throw new Error(`QUIESCENT_OWNED_BROWSER_TEMPLATE_REQUIRED:${binding}`);
     await new Promise(done=>setTimeout(done,100));
    }
    await admin.query(`CREATE DATABASE "${name}" TEMPLATE "${source}"`);
    const url=new URL(adminUrl);url.pathname=name;databases[binding]=url.href;
   }
  }finally{await admin.end();}
  await copyWorkspaceSnapshot(templateDirectory,directory,path=>{
   const relative=path.slice(templateDirectory.length+1);
   return !['state.json','databases.json','databases-jobs.json','databases-migrations.json','server.log','jobs.log','uat-auth','release','provider-fixture.json','provider-fixture.lock'].some(name=>relative===name||relative.startsWith(name+'/'))&&relative!=='app/node_modules'&&!isCaseExecutionEvidence(relative);
  });
  await linkBrowserWorkspaceModules(join(templateDirectory,'app'),app,workspaceBundler);
  for(const entry of await readdir(directory))if(entry.endsWith('.json')&&!entry.startsWith('databases')){
   const path=join(directory,entry),content=JSON.parse(await readFile(path,'utf8'));
   // Only metadata is rebound. Emails, IDs, snapshots and hashes still name
   // the exact seeded records copied by PostgreSQL, including their seed run.
   await writePrivate(path,isClonedFixtureDocument(entry)?clonedFixtureMetadata(content,templateRun,run,templateDirectory,directory):JSON.parse(JSON.stringify(content).replaceAll(templateDirectory,directory)));
  }
  const manifest={version:1,databases,slots:templateManifest.slots};assertCohortManifest(manifest);
  for(const name of ['databases.json','databases-jobs.json','databases-migrations.json'])await writePrivate(join(directory,name),manifest);
 const fixture=JSON.parse(JSON.stringify(template.fixture??{}).replaceAll(templateDirectory,directory));
  if(fixture.engineeringWorkplacePlatform)fixture.engineeringWorkplacePlatform=clonedFixtureMetadata(fixture.engineeringWorkplacePlatform,templateRun,run,templateDirectory,directory);
  Object.assign(state,{templateRun,softwareVersion:template.softwareVersion,fixture});
  if(pmsProviderFixtureEnabled){state.providerFixture=true;await writePrivate(join(directory,'provider-fixture.json'),{schemaVersion:1,keys:{},resources:{},requests:[]});}
  await assertPreparationSource(root,app,sourceFingerprint);
  state.ready=true;await writePrivate(statePath,state);console.log(JSON.stringify({run,templateRun,origin,statePath,ready:true}));process.exit(0);
 }
 const admin=new Pool({connectionString:adminUrl,max:1}),urls:Record<string,string>={};
 const schemaTemplates=new Map<string,Template>();
 // Compiled acceptance and diagnostic/migration paths retain real migrations.
 if(workspaceApps&&state.executionMode==='development-smoke'&&!diagnostic){
  const fixtureFingerprint=await postgresFixtureFingerprint(root);
  for(const track of new Set(Object.values(tracks)))schemaTemplates.set(track,await ensureSchemaTemplate(root,track,fixtureFingerprint));
 }
 try{await assertAdmin(admin);for(const [binding,track] of Object.entries(tracks)){
  const name=`${prefix}_${binding.toLowerCase()}`,template=schemaTemplates.get(track);
  if(template)await cloneSchemaTemplate(admin,{database:name,slot:binding as DatabaseSlot},template);
  else await admin.query(`CREATE DATABASE "${name}" TEMPLATE template0`);
  const url=new URL(adminUrl);url.pathname=name;urls[binding]=url.href;
  const db=new PostgresDatabase({connectionString:url.href,max:1});try{await migrateDatabase(db,track,join(root,'migrations/postgres'));const status=await inspectMigrations(db,track,join(root,'migrations/postgres'));if(status.pending.length)throw new Error(`BROWSER_FIXTURE_SCHEMA_INCOMPLETE:${binding}:${status.pending[0]}`);}finally{await db.close();}
 }}finally{await admin.end();}
 await writePrivate(manifestPath,{version:1,databases:urls,slots:[{id:'h001',write:'H001_DB',read:'H001_READ_DB',files:'H001_FILES'},{id:'h002',write:'H002_DB',read:'H002_READ_DB',files:'H002_FILES'},{id:'h003',write:'H003_DB',read:'H003_READ_DB',files:'H003_FILES',internal:true}]});
 // This is the same restricted disposable owner, never a development or
 // production migration identity. The normal Platform command verifies it
 // against the runtime cohort before replaying packaged migrations.
 await writePrivate(join(directory,'databases-migrations.json'),JSON.parse(await readFile(manifestPath,'utf8')));
 await writePrivate(join(directory,'databases-jobs.json'),JSON.parse(await readFile(manifestPath,'utf8')));
 const secret=randomBytes(32).toString('hex');await writePrivate(join(directory,'runtime.json'),{secret});
 // Bun loads the workspace dotenv before this launcher. Object.assign alone
 // leaves omitted deployment credentials behind; native seed commands must
 // use this cohort's private local files and explicitly declared adapters.
 const ambientSeedNativeBin=process.env.ERPX_BROWSER_NATIVE_ACCOUNT_BIN;
 const nativeEnvironment=browserChildEnvironment(process.env,safeEnv(secret));
 // Reuse the unchanged native compatibility fixture constructor, without inherited installed modes.
 // This seed is not purchased-product proof; the new compiled runtime below is enforced.
 if(productHosts)for(const name of Object.keys(nativeEnvironment))if(/^ERPX_(?:PRODUCT_(?:ROUTING|SSO|ENVIRONMENT)|CONSOLE_RETIRED|[A-Z_]+_PACKAGE_ENFORCEMENT)$/.test(name))delete nativeEnvironment[name];
 if(formsHosts)for(const name of Object.keys(nativeEnvironment))if(/^ERPX_(?:PRODUCT_(?:ROUTING|SSO|ENVIRONMENT)|CONSOLE_RETIRED|[A-Z_]+_PACKAGE_ENFORCEMENT)$/.test(name))delete nativeEnvironment[name];
 for(const name of Object.keys(process.env))if(!(name in nativeEnvironment))delete process.env[name];
 Object.assign(process.env,nativeEnvironment);
 const {getRuntime,closeRuntime}=await import("@erpx/platform-runtime-server/adapters/runtime/env"),env=getRuntime();
 let stopSeedNative:()=>Promise<void>=async()=>{};
 const ephemeralPort=async()=>{const probe=createServer();const probed=await new Promise<number>((ok,no)=>{probe.once('error',no);probe.listen(0,'127.0.0.1',()=>{const address=probe.address();probe.close(error=>error?no(error):ok(typeof address==='object'&&address?address.port:0));});});if(!probed)throw new Error('BROWSER_SEED_NATIVE_PORT_REQUIRED');return probed;};
 const seedNativeBin=ambientSeedNativeBin??join(root,'target/debug/erpx-server');
 if(!existsSync(seedNativeBin))throw new Error(`BROWSER_SEED_NATIVE_SERVER_BIN_REQUIRED:${seedNativeBin}`);
 const seedCompanies=Array.from({length:32},()=>`expense-${crypto.randomUUID()}`);
 process.env.ERPX_TEST_PREREGISTERED_COMPANIES=seedCompanies.join(',');
 const seedHoldingsBase=[{holdingId:'h001',holdingSlug:'simulation',host:'simulation.erpxbrowser.test',companyId:'acme-co'},{holdingId:'h002',holdingSlug:'riverside-lantern',host:'riverside.erpxbrowser.test',companyId:'riverside-co'},{holdingId:'h003',holdingSlug:'erpx',host:'erpx.erpxbrowser.test',companyId:'erpx-co'}] as const;
 const seedHoldings=workspaceDom?seedHoldingsBase.map(holding=>holding.holdingId==='h001'?{...holding,holdingSlug:'acme',host:'acme.jesadakorn.com'}:holding):seedHoldingsBase;
 const seedNativePort=await ephemeralPort();
 const seedConfig={version:1,mode:'development',environment:'development',transport:'direct-loopback',listen:`127.0.0.1:${seedNativePort}`,accountHost:workspaceDom?'account-dev-erpx.jesadakorn.com':'account.erpxbrowser.test:3102',requireEmailVerification:false,passwordWorkers:2,maximumRequests:64,requestTimeoutMs:10000,control:{url:urls.CONTROL_DB,browser:true},holdings:seedHoldings.map(holding=>({holdingId:holding.holdingId,slug:holding.holdingSlug,host:holding.host,writeBinding:`${holding.holdingId.toUpperCase()}_DB`,readBinding:`${holding.holdingId.toUpperCase()}_READ_DB`,filesBinding:`${holding.holdingId.toUpperCase()}_FILES`,database:{url:urls[`${holding.holdingId.toUpperCase()}_DB`],browser:true},readDatabase:{url:urls[`${holding.holdingId.toUpperCase()}_READ_DB`],browser:true}})),productOrigins:[],accountSecurityKeys:{current:'native-test-current',keys:[{id:'native-test-current',keyHex:'11'.repeat(32)},{id:'native-test-previous',keyHex:'22'.repeat(32)}]},accountBootstrap:true,financeJournalReads:seedHoldings.map(holding=>({holdingId:holding.holdingId,companyId:holding.companyId})),operationsCompanies:seedHoldings.map(holding=>({holdingId:holding.holdingId,companyId:holding.companyId})),maintenanceCompanies:seedHoldings.map(holding=>({holdingId:holding.holdingId,companyId:holding.companyId}))};
 const seedConfigPath=join(directory,'browser-seed-native.json');await writePrivate(seedConfigPath,seedConfig);
 await env.CONTROL_DB.prepare("INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES('h001','simulation','Browser simulation','H001_DB','H001_READ_DB','H001_FILES','active')").run();
 if(workspaceDom)await env.CONTROL_DB.prepare("UPDATE holding_bindings SET slug='acme' WHERE holding_id='h001'").run();
 await env.CONTROL_DB.prepare("INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES('h002','riverside-lantern','Riverside Lantern Hotel & Kitchen','H002_DB','H002_READ_DB','H002_FILES','active')").run();
 await env.CONTROL_DB.prepare("INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES('h003','erpx','ERPX browser realm','H003_DB','H003_READ_DB','H003_FILES','active') ON CONFLICT(holding_id) DO UPDATE SET slug=excluded.slug,display_name=excluded.display_name,write_binding=excluded.write_binding,read_binding=excluded.read_binding,files_binding=excluded.files_binding,status='active'").run();
 const billingOwnerSecret=randomBytes(32).toString('hex');
 const billingEvidenceSecret=randomBytes(32).toString('hex');
 process.env.ERPX_BILLING_OWNER_WRITE_SYSTEM_SECRET=billingOwnerSecret;
 process.env.ERPX_BILLING_EVIDENCE_SYSTEM_SECRET=billingEvidenceSecret;
 let seedNativeStderr='';
 let seedNativeChild!: ReturnType<typeof spawn>;
 let seedNativeStop:Promise<void>|null=null;
 const spawnSeedNative=(frozen:boolean)=>{seedNativeStderr='';seedNativeStop=null;const child=spawn(seedNativeBin,['private-api','--development-config',seedConfigPath],{cwd:root,env:{...seedNativeBaseEnv,ERPX_PROCESS_ROLE:'app',ERPX_BROWSER_SIMULATION_RUN_ID:run,ERPX_BILLING_OWNER_WRITE_SYSTEM_SECRET:billingOwnerSecret,ERPX_BILLING_EVIDENCE_SYSTEM_SECRET:billingEvidenceSecret,ERPX_NATIVE_BILLING_CONFIG:JSON.stringify({privateBaseUrl:`http://127.0.0.1:${seedNativePort}`,timeoutMs:10000,holdings:seedHoldings.map(holding=>({holdingId:holding.holdingId,holdingSlug:holding.holdingSlug,host:holding.host,origin:`https://${holding.host}`}))}),ERPX_NATIVE_BILLING_EVIDENCE_CONFIG:JSON.stringify({privateBaseUrl:`http://127.0.0.1:${seedNativePort}`,timeoutMs:10000}),...(frozen?{ERPX_ATTACHMENTS_V2:'false',ERPX_ATTACHMENT_UPLOAD_FREEZE:'true'}:{})},stdio:['ignore','ignore','pipe']});child.stderr.on('data',chunk=>{if(seedNativeChild===child)seedNativeStderr=(seedNativeStderr+String(chunk)).slice(-16384);});return child;};
 const seedNativeBaseEnv={...process.env};seedNativeChild=spawnSeedNative(false);
 const seedProxyPort=await ephemeralPort();
 const seedProxy=createHttpServer((incoming,outgoing)=>{void(async()=>{try{const target=new URL(incoming.url??'/',`http://127.0.0.1:${seedNativePort}`),headers={...incoming.headers};if(target.pathname.includes('/workflow/wave3-command')||target.pathname.includes('/workflow/wave3-execute')||target.pathname.includes('/finance/owner-write')||target.pathname.includes('/finance/native-lane-4')){headers['x-erpx-context-user']??=process.env.ERPX_TEST_CONTEXT_USER??'user-1';headers['x-erpx-context-assignment']??=process.env.ERPX_TEST_CONTEXT_ASSIGNMENT??'assignment-1';}if(target.pathname.includes('/commerce/read-execute')||target.pathname.includes('/commerce/owner-write')){headers['x-erpx-context-user']??=process.env.ERPX_TEST_CONTEXT_USER??'user-1';headers['x-erpx-context-company']??=seedCompanies[0];}if(target.pathname.includes('/pos/owner-write')){headers['x-erpx-context-user']??=process.env.ERPX_TEST_CONTEXT_USER??'user-1';headers['x-erpx-context-assignment']??=process.env.ERPX_TEST_CONTEXT_ASSIGNMENT??'assignment-1';}if(target.pathname.includes('/crm/leads')){headers['x-erpx-context-user']??=process.env.ERPX_TEST_CONTEXT_USER??'user-1';headers['x-erpx-context-company']??=seedCompanies[0];headers['x-erpx-context-assignment']??=process.env.ERPX_TEST_CONTEXT_ASSIGNMENT??'assignment-1';headers['x-erpx-context-revision']??='1';headers['x-erpx-context-assignment-version']??='1';}if(target.pathname.includes('/inventory/command-plan')||target.pathname.includes('/inventory/guard-plan')||target.pathname.includes('/inventory/lock-plan')){headers['x-erpx-context-user']??=process.env.ERPX_TEST_CONTEXT_USER??'user-1';headers['x-erpx-context-assignment']??=process.env.ERPX_TEST_CONTEXT_ASSIGNMENT??'assignment-1';headers['x-erpx-context-revision']??='1';headers['x-erpx-context-assignment-version']??='1';headers['x-erpx-context-permissions']??='inventory.read,inventory.write,inventory.prepare';headers['x-erpx-context-modules']??='inventory';}if(target.pathname.includes('/files/command-plan')||target.pathname.includes('/files/commands')){headers['x-erpx-context-user']??=process.env.ERPX_TEST_CONTEXT_USER??'user-1';headers['x-erpx-context-assignment']??=process.env.ERPX_TEST_CONTEXT_ASSIGNMENT??'assignment-1';}if(headers.host===`127.0.0.1:${seedProxyPort}`){let originHost:string|undefined;try{originHost=new URL(String(headers.origin)).host;}catch{}headers.host=originHost??`127.0.0.1:${seedNativePort}`;}const upstream=httpRequest(target,{method:incoming.method,headers},response=>{outgoing.writeHead(response.statusCode??502,response.headers);response.pipe(outgoing);});upstream.once('error',()=>{if(!outgoing.headersSent)outgoing.writeHead(503,{'content-type':'application/json'});outgoing.end(JSON.stringify({error:{code:'BROWSER_SEED_NATIVE_UNAVAILABLE',message:'The native seed service is unavailable.'}}));});incoming.pipe(upstream);}catch{if(!outgoing.headersSent)outgoing.writeHead(503,{'content-type':'application/json'});outgoing.end(JSON.stringify({error:{code:'BROWSER_SEED_NATIVE_UNAVAILABLE',message:'The native seed service is unavailable.'}}));}})();});
 await new Promise<void>((ok,no)=>{seedProxy.once('error',no);seedProxy.listen(seedProxyPort,'127.0.0.1',()=>ok());});
 const waitSeedNativeExit=(child:typeof seedNativeChild,timeoutMs:number)=>new Promise<boolean>(done=>{if(child.exitCode!==null||child.signalCode!==null)return done(true);const onExit=()=>{clearTimeout(timer);done(true);};const timer=setTimeout(()=>{child.removeListener('exit',onExit);done(false);},timeoutMs);child.once('exit',onExit);});
 const stopSeedNativeChild=()=>{if(seedNativeStop)return seedNativeStop;const child=seedNativeChild;seedNativeStop=(async()=>{if(child.exitCode===null&&child.signalCode===null){try{child.kill('SIGTERM');}catch{}if(!await waitSeedNativeExit(child,5000)){try{child.kill('SIGKILL');}catch{}if(!await waitSeedNativeExit(child,5000))throw new Error('BROWSER_SEED_NATIVE_SERVER_UNREADY');}}child.stderr?.removeAllListeners('data');})();return seedNativeStop;};
 stopSeedNative=async()=>{await new Promise<void>(done=>seedProxy.close(()=>done()));await stopSeedNativeChild();};
 let seedNativeReady=false;
 for(let attempt=0;attempt<300&&!seedNativeReady;attempt++){if(seedNativeChild.exitCode!==null||seedNativeChild.signalCode!==null)break;try{const response=await fetch(`http://127.0.0.1:${seedNativePort}/api/health`,{redirect:'manual',signal:AbortSignal.timeout(2000)});void response;seedNativeReady=true;}catch{await new Promise(done=>setTimeout(done,100));}}
 if(!seedNativeReady){const detail=seedNativeStderr.split('\n')[0]??'';await stopSeedNative();throw new Error(`BROWSER_SEED_NATIVE_SERVER_UNREADY:${detail}`);}
 const seedBase=`http://127.0.0.1:${seedProxyPort}`;
 const seedRows=seedHoldings.map(holding=>({holdingId:holding.holdingId,holdingSlug:holding.holdingSlug,host:holding.host,origin:`https://${holding.host}`}));
 const seedCompanyRows=seedHoldings.map(holding=>({holdingId:holding.holdingId,holdingSlug:holding.holdingSlug,host:holding.host,origin:`https://${holding.host}`,companyId:holding.companyId}));
 const seedLead=seedRows[0]!;
 const seedSingular={privateBaseUrl:seedBase,host:seedLead.host,holdingSlug:seedLead.holdingSlug,origin:seedLead.origin,timeoutMs:10000};
 Object.assign(process.env,{
 ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,systemHoldingId:'h001',holdings:seedRows}),
 ERPX_NATIVE_ORGANIZATION_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedRows}),
 ERPX_NATIVE_IDENTITY_ACCESS_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedRows}),
 ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedCompanyRows}),
 ERPX_NATIVE_PEOPLE_PAYROLL_LANE7_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedCompanyRows}),
 ERPX_NATIVE_IDENTITY_ACCESS_LANE_11_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:[...seedRows,{...seedLead,holdingSlug:'test'}]}),
 ERPX_NATIVE_RECORDS_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:[...seedCompanies.map(companyId=>({...seedLead,companyId})),...seedCompanyRows]}),
 ERPX_NATIVE_RUNTIME_CONTROL_PLANE_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:[...seedRows,{...seedLead,holdingSlug:'test'}]}),
 ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,host:seedLead.host,holdingSlug:seedLead.holdingSlug,origin:seedLead.origin,holdings:[...seedCompanies.map(companyId=>({holdingId:seedLead.holdingId,holdingSlug:seedLead.holdingSlug,host:seedLead.host,origin:seedLead.origin,companyId})),...seedCompanyRows.slice(1).map(row=>({holdingId:row.holdingId,holdingSlug:row.holdingSlug,host:row.host,origin:row.origin,companyId:row.companyId}))]}),
 ERPX_NATIVE_COMMERCE_WAVE2_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedRows.map(row=>({holdingId:row.holdingId,holdingSlug:row.holdingSlug,host:row.host,origin:row.origin}))}),
 ERPX_NATIVE_ECOMMERCE_WAVE2_CONFIG:JSON.stringify(seedSingular),
 ERPX_NATIVE_MARKETING_WAVE2_CONFIG:JSON.stringify(seedSingular),
ERPX_NATIVE_MARKETING_READ_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:[...seedCompanies.map(companyId=>({...seedLead,companyId})),...seedCompanyRows]}),
ERPX_NATIVE_MARKETING_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:[...seedCompanies.map(companyId=>({...seedLead,companyId})),...seedCompanyRows]}),
ERPX_NATIVE_MARKETING_LANE40_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:[...seedCompanies.map(companyId=>({...seedLead,companyId})),...seedCompanyRows]}),
 ERPX_NATIVE_COMMERCE_LANE14_CONFIG:JSON.stringify(seedSingular),
 ERPX_NATIVE_COMMERCIAL_OWNER_WRITE_CONFIG:JSON.stringify(seedSingular),
 ERPX_NATIVE_COMMERCIAL_WAVE2_CONFIG:JSON.stringify(seedSingular),
 ERPX_NATIVE_LANE37_COMMERCIAL_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedRows}),
 ERPX_NATIVE_LANE_21_READ_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedRows}),
 ERPX_NATIVE_AGENT_OWNER_WRITE_CONFIG:JSON.stringify({privateBaseUrl:seedBase,holdingSlug:seedLead.holdingSlug,holdingId:seedLead.holdingId,origin:seedLead.origin,timeoutMs:10000}),
 ERPX_NATIVE_MANUFACTURING_OWNER_WRITE_CONFIG:JSON.stringify(seedSingular),
 ERPX_NATIVE_FINANCE_OWNER_WRITE_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:[seedLead,{...seedRows[1]!,companyId:'riverside-co'}]}),
 ERPX_NATIVE_FINANCE_LANE4_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:[seedLead,{...seedRows[1]!,companyId:'riverside-co'},seedRows[2]!]}),
 ERPX_NATIVE_FINANCE_READ_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:[...seedCompanies.map(companyId=>({...seedLead,companyId})),{...seedRows[1]!,companyId:'riverside-co'}]}),
 ERPX_NATIVE_PMS_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedRows.map(row=>({holdingId:row.holdingId,holdingSlug:row.holdingSlug,origin:row.origin}))}),
ERPX_NATIVE_POS_OWNER_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000}),
 ERPX_NATIVE_FINANCE_COMPANY_MONEY_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000}),
 ERPX_NATIVE_CRM_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:[{...seedLead,companyId:seedCompanies[0]}]}),
 ERPX_NATIVE_INVENTORY_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedCompanyRows}),
 ERPX_NATIVE_INVENTORY_COUNT_COMMAND_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedRows}),
 ERPX_NATIVE_COLLABORATION_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedRows}),
 ERPX_NATIVE_FILES_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:[...seedCompanyRows.map(row=>({...row,...ephemeralFilesActor})),...seedCompanies.map(companyId=>({...seedLead,companyId,...ephemeralFilesActor})),{...seedRows[2]!,companyId:'browser-erpx-realm',...ephemeralFilesActor}]}),
 ERPX_NATIVE_OPERATIONS_READ_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:[{...seedLead,companyId:'acme-co'}]}),
 ERPX_NATIVE_OPERATIONS_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedRows}),
 ERPX_NATIVE_OPERATIONS_LANE28_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:[...seedCompanies.map(companyId=>({...seedLead,companyId})),...seedCompanyRows]}),
 ERPX_NATIVE_PROJECTS_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedRows}),
 ERPX_NATIVE_MAINTENANCE_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedRows}),
 ERPX_NATIVE_ACCOUNT_PROFILE_CONFIG:JSON.stringify(seedSingular),
 ERPX_NATIVE_PROVIDER_CONTEXT_CONFIG:JSON.stringify(seedSingular),
 ERPX_NATIVE_IDENTITY_WRITE_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedCompanyRows}),
 ERPX_NATIVE_IDENTITY_CONTROL_READ_CONFIG:JSON.stringify({privateBaseUrl:seedBase,origin:seedLead.origin,timeoutMs:10000,holdings:[{holdingSlug:seedLead.holdingSlug}]}),
 ERPX_NATIVE_ACCOUNT_SESSION_CONFIG:JSON.stringify({privateBaseUrl:seedBase,accountOrigin:'https://account.erpxbrowser.test',holdingOrigins:seedRows.map(holding=>holding.origin),timeoutMs:10000}),
 ERPX_NATIVE_FIELD_SERVICE_WORKSPACE_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedRows,products:[]}),
 ERPX_NATIVE_ASSETS_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedRows}),
 ERPX_NATIVE_ASSETS_READ_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedRows}),
 ERPX_NATIVE_LEGAL_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedRows}),
 ERPX_NATIVE_LEGAL_READ_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedRows}),
 ERPX_NATIVE_WORK_PROJECTION_OWNER_WRITE_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdingSlug:seedLead.holdingSlug,holdingId:seedLead.holdingId,origin:seedLead.origin}),
 ERPX_NATIVE_BENEFITS_OWNER_READ_CONFIG:JSON.stringify(seedSingular),
 ERPX_NATIVE_LEARNING_OWNER_READ_CONFIG:JSON.stringify(seedSingular),
 ERPX_NATIVE_MANUFACTURING_READ_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:[seedLead]}),
 ERPX_NATIVE_MANUFACTURING_WAVE3_CONFIG:JSON.stringify({baseUrl:seedBase,host:seedLead.host,origin:seedLead.origin,timeoutMs:10000}),
 ERPX_NATIVE_SUPPORT_READ_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,production:false,holdings:seedRows}),
 ERPX_NATIVE_SUPPORT_PLAN_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedCompanyRows}),
 ERPX_NATIVE_BILLING_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,holdings:seedRows}),
 ERPX_NATIVE_BILLING_EVIDENCE_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000}),
 });
 try{
  if(['local-seed','staff-work','expense','work-cards','messaging','services','executive-work','booking'].includes(profile)){
   const {prepareModuleBrowser}=await import("../../fixtures/shared/builders/module-browser");
   state.fixture=await prepareModuleBrowser(profile,env,directory);await writePrivate(statePath,state);
  }else{
  const {seedExpenseCompany}=await import('../../fixtures/expenses/company'),{mapSpendingOrganization}=await import("../../tests/support/helpers/spending-organization");
  const f=await seedExpenseCompany(env.H001_DB,env.H001_FILES);await mapSpendingOrganization(f);
  await env.H001_DB.prepare('UPDATE organization_nodes SET display_name=? WHERE id=?').bind(oasisInterview?'Andaman Kitchen Demo':'Isolated browser simulation',f.company).run();
  const {hashPassword}=await import('better-auth/crypto'),{businessRoles}=await import("@erpx/identity-access-ui/lib/business-roles"),{moduleRegistry}=await import('@erpx/platform-catalogue/module-registry');
 const password=`Simulation-${randomBytes(15).toString('hex')}`,hash=await hashPassword(password),now=Date.now(),users:Array<{label:string;email:string;role:string;userId:string;roles:string[];scope?:string;scopeNode?:string;scopeParentNode?:string}> = [];
  for(const [actor,role,label,email] of [[f.owner,'holding_owner','Source operator','source@simulation.test'],[f.head,'warehouse_manager','Receiving operator','receiver@simulation.test'],[f.manager,'finance_approver','Finance reviewer','finance@simulation.test'],[f.reviewer,'finance_preparer','Finance preparer','preparer@simulation.test'],[f.payer,'quality_manager','Quality release manager','quality-manager@simulation.test'],[f.it,'purchasing_manager','Purchasing manager','buyer@simulation.test'],[f.claimant,'support_agent',oasisInterview?'Kitchen salesperson':'Support agent','support-agent@simulation.test'],[f.tie,'support_manager',oasisInterview?'Kitchen sales manager':'Support manager','support-manager@simulation.test']] as const){
   actor.role=role;actor.branchId=null;actor.departmentId=null;actor.holdingSlug=seedLead.holdingSlug;actor.holdingName='Browser simulation';actor.scope.holdingSlug=seedLead.holdingSlug;actor.scope.holdingName='Browser simulation';actor.assignmentId=await f.grant(actor,role);
   await env.H001_DB.prepare('UPDATE assignments SET revoked_at=? WHERE user_id=? AND company_id=? AND id<>?').bind(now,actor.userId,f.company,actor.assignmentId).run();
   const modules=role==='holding_owner'?moduleRegistry.map(m=>m.id):businessRoles[role as keyof typeof businessRoles];await env.H001_DB.prepare('UPDATE assignments SET modules_json=? WHERE id=?').bind(JSON.stringify(modules),actor.assignmentId).run();
   await env.H001_DB.prepare('UPDATE hr_people SET legal_name=?,preferred_name=?,email=? WHERE company_id=? AND user_id=?').bind(label,label,email,f.company,actor.userId).run();
   await env.CONTROL_DB.batch([env.CONTROL_DB.prepare('INSERT INTO "user"(id,name,email,emailVerified,createdAt,updatedAt) VALUES(?,?,?,1,?,?)').bind(actor.userId,label,email,now,now),env.CONTROL_DB.prepare("INSERT INTO account(id,accountId,providerId,issuer,userId,password,createdAt,updatedAt) VALUES(?,?,'credential','local:credential',?,?,?,?)").bind(`account-${actor.userId}`,actor.userId,actor.userId,hash,now,now),env.CONTROL_DB.prepare("INSERT INTO principals(id,user_id,display_name,status,created_at) VALUES(?,?,?,'active',?)").bind(`principal-${actor.userId}`,actor.userId,label,now)]);
   users.push({label,email,role,userId:actor.userId,roles:[role]});
  }
  const extraGrant=async(actor:typeof f.claimant,role:keyof typeof businessRoles|'holding_owner')=>{const id=await f.grant(actor,role);const modules=role==='holding_owner'?moduleRegistry.map(m=>m.id):businessRoles[role];await env.H001_DB.prepare('UPDATE assignments SET modules_json=? WHERE id=?').bind(JSON.stringify(modules),id).run();return id;};
  if(oasisInterview) {
    const {seedOasisInterview}=await import('../../fixtures/sales/builders/oasis-interview');
    const salesperson={...f.claimant,role:'sales_operator',assignmentId:await extraGrant(f.claimant,'sales_operator')};
    const manager={...f.tie,role:'sales_manager',assignmentId:await extraGrant(f.tie,'sales_manager')};
    const actors=users.filter(user=>user.userId===salesperson.userId||user.userId===manager.userId).map(user=>({
      ...user,role:user.userId===salesperson.userId?'sales_operator':'sales_manager',
    }));
    const dueDate=new Intl.DateTimeFormat('sv-SE',{timeZone:'Asia/Bangkok'}).format(new Date(now+86_400_000));
    const kitchen=await seedOasisInterview(env.H001_DB,{
      run,companyId:f.company,branchId:f.branch,salespersonId:salesperson.userId,managerId:manager.userId,dueDate,
      finance:{chart:f.chart,receivable:f.accounts.cash,revenue:f.accounts.revenue,tax:f.accounts.payable,preparerId:f.reviewer.userId,reviewerId:f.manager.userId},
    });
    state.fixture={companyId:f.company,oasisInterview:kitchen};
    await writePrivate(statePath,state);
    await writePrivate(join(directory,'credentials.json'),{password,users:actors});
    await writePrivate(join(directory,'demo-guide.json'),{run,origin,...kitchen,actors});
  }else{
  const employeeActor={...f.claimant,role:'employee',assignmentId:await extraGrant(f.claimant,'employee')};
  await extraGrant(f.head,'people_manager');
  await extraGrant(f.payer,'hr_admin');users.find(user=>user.userId===f.payer.userId)!.roles.push('hr_admin');
  const {changeAppointment}=await import("@erpx/organization-server/public/department-authority");
  const hrSeat=await env.H001_DB.prepare("SELECT version FROM authority_seats WHERE company_id=? AND kind='hr' AND scope_id=?").bind(f.company,f.company).first<{version:number}>();
  await changeAppointment(env.H001_DB,f.owner,{kind:'hr',positionId:null,personId:`person-${f.payer.userId}`,expectedVersion:Number(hrSeat?.version??0),reason:'Fictional Company owner appoints the independent HR reviewer for organization changes.'},crypto.randomUUID());
  await extraGrant(f.payer,'holding_owner');users.find(user=>user.userId===f.payer.userId)!.roles.push('holding_owner');
  await extraGrant(f.it,'purchasing_operator');
  await extraGrant(f.it,'warehouse_manager');
  await extraGrant(f.tie,'purchasing_manager');
  const salesOperatorAssignment=await extraGrant(f.claimant,'sales_operator');
  // An action-card owner selects one published role that can open both the
  // collaboration workspace and its Sales source. The Employee role remains
  // limited to its normal self-service permissions.
  const collaborationOwnerRole='custom_demo_sales_collaboration_owner';
  await env.H001_DB.batch([
   env.H001_DB.prepare('INSERT INTO iam_roles(company_id,id,name,built_in,published_revision) VALUES(?,?,?,false,1)').bind(f.company,collaborationOwnerRole,'Fictional Sales collaboration owner'),
   env.H001_DB.prepare("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES(?,?,1,?,'[]','[\"holding\"]','fixture',?)").bind(f.company,collaborationOwnerRole,JSON.stringify(['records.read','records.write','commerce.read','module.sales.read','module.collaboration.read','self.tasks']),now),
  ]);
  const collaborationOwnerAssignment=await f.grant(f.claimant,collaborationOwnerRole);
  await env.H001_DB.prepare('UPDATE assignments SET modules_json=? WHERE id=?').bind(JSON.stringify(['sales','collaboration']),collaborationOwnerAssignment).run();
  users.find(user=>user.userId===f.claimant.userId)!.roles.push(collaborationOwnerRole);
  if(process.env.ERPX_BROWSER_WORKSPACE_DOM==='1'){
   const menuApproverRole='custom_demo_dom848_menu_approver';
   await env.H001_DB.batch([
    env.H001_DB.prepare('INSERT INTO iam_roles(company_id,id,name,built_in,published_revision) VALUES(?,?,?,false,1)').bind(f.company,menuApproverRole,'Fictional menu approver'),
    env.H001_DB.prepare("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES(?,?,1,?,'[]','[\"holding\"]','fixture',?)").bind(f.company,menuApproverRole,JSON.stringify(['agent.menu.publish','agent.menu.visible:*']),now),
   ]);
   const menuApproverAssignment=await f.grant(f.owner,menuApproverRole);
   await env.H001_DB.prepare('UPDATE assignments SET modules_json=? WHERE id=?').bind(JSON.stringify(['agent']),menuApproverAssignment).run();
   users.find(user=>user.userId===f.owner.userId)!.roles.push(menuApproverRole);
  }
  await extraGrant(f.tie,'sales_manager');
  await extraGrant(f.reviewer,'quality_inspector');
  await extraGrant(f.reviewer,'finance_approver');users.find(user=>user.userId===f.reviewer.userId)!.roles.push('finance_approver');
  const {setFinanceCompanyTool}=await import('@erpx/finance-server/public/finance-company-tools');
  await setFinanceCompanyTool(f.reviewer,{tool:'bank_automation',enabled:true,expectedVersion:0,reason:'Fictional isolated BankImport lost-response recovery browser checkpoint'},crypto.randomUUID());
  await extraGrant(f.payer,'treasury');users.find(user=>user.userId===f.payer.userId)!.roles.push('treasury');
  await extraGrant(f.owner,'payroll_preparer');users.find(user=>user.userId===f.owner.userId)!.roles.push('payroll_preparer');
  await extraGrant(f.manager,'payroll_approver');users.find(user=>user.userId===f.manager.userId)!.roles.push('payroll_approver');
  const addScopedEmployee=async(label:string,email:string,scope:'branch'|'department',node:string,parentNode?:string)=>{
   const actor=await f.member(`uat-${scope}`,'employee');actor.holdingSlug=seedLead.holdingSlug;actor.holdingName='Browser simulation';actor.scope.holdingSlug=seedLead.holdingSlug;actor.scope.holdingName='Browser simulation';
   const assignmentId=await f.grant(actor,'employee',scope,node),modules=businessRoles.employee;
   await env.H001_DB.batch([
    env.H001_DB.prepare('UPDATE assignments SET revoked_at=? WHERE user_id=? AND company_id=? AND id<>?').bind(now,actor.userId,f.company,assignmentId),
    env.H001_DB.prepare('UPDATE assignments SET modules_json=? WHERE id=?').bind(JSON.stringify(modules),assignmentId),
    env.H001_DB.prepare('UPDATE hr_people SET legal_name=?,preferred_name=?,email=? WHERE company_id=? AND user_id=?').bind(label,label,email,f.company,actor.userId),
   ]);
   await env.CONTROL_DB.batch([
    env.CONTROL_DB.prepare('INSERT INTO "user"(id,name,email,emailVerified,createdAt,updatedAt) VALUES(?,?,?,1,?,?)').bind(actor.userId,label,email,now,now),
    env.CONTROL_DB.prepare("INSERT INTO account(id,accountId,providerId,issuer,userId,password,createdAt,updatedAt) VALUES(?,?,'credential','local:credential',?,?,?,?)").bind(`account-${actor.userId}`,actor.userId,actor.userId,hash,now,now),
    env.CONTROL_DB.prepare("INSERT INTO principals(id,user_id,display_name,status,created_at) VALUES(?,?,?,'active',?)").bind(`principal-${actor.userId}`,actor.userId,label,now),
   ]);
   await placeScopedBrowserEmployee(f,{userId:actor.userId,assignmentId,scope,nodeId:node,...(parentNode?{parentNodeId:parentNode}:{})});
   users.push({label,email,role:'employee',userId:actor.userId,roles:['employee'],scope,scopeNode:node,...(parentNode?{scopeParentNode:parentNode}:{})});
  };
  await addScopedEmployee('Branch employee','branch@simulation.test','branch',f.branch);
  await addScopedEmployee('Department employee','department@simulation.test','department',f.department,f.branch);
  // Keep every role used by the operator guide discoverable in the isolated
  // credentials file. Each role still has its own assignment and must be
  // selected explicitly by the browser session; this only makes the account
  // capable of exercising the documented joiner/manager handoffs.
  for(const [userId,role] of [[f.claimant.userId,'employee'],[f.head.userId,'people_manager'],[f.it.userId,'purchasing_operator'],[f.it.userId,'warehouse_manager'],[f.tie.userId,'purchasing_manager'],[f.claimant.userId,'sales_operator'],[f.tie.userId,'sales_manager'],[f.reviewer.userId,'quality_inspector']] as const){const user=users.find(item=>item.userId===userId);if(user&&!user.roles.includes(role))user.roles.push(role);}
  const demoPayrollGroup=`${f.company}-demo-pay-group`,demoPayrollCompensation=`${f.company}-demo-pay-compensation`;
  await env.H001_DB.prepare("INSERT INTO hr_pay_groups(id,company_id,name,country_code,currency,frequency,timezone,overtime_multiplier_bps,proration_method,created_by,created_at,updated_at) VALUES(?,?,?,'TH','THB','monthly','Asia/Bangkok',15000,'calendar_days',?,?,?)").bind(demoPayrollGroup,f.company,'Demo monthly payroll',f.owner.userId,now,now).run();
  const demoEngagement=await env.H001_DB.prepare("SELECT e.id FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.company_id=? AND p.user_id=? AND e.status='active' ORDER BY e.start_date LIMIT 1").bind(f.company,f.claimant.userId).first<{id:string}>();
  if(demoEngagement){
    await env.H001_DB.prepare("UPDATE hr_engagements SET pay_group_id=?,currency='THB',version=version+1,updated_at=? WHERE id=?").bind(demoPayrollGroup,now,demoEngagement.id).run();
    // Declared synthetic monthly THB 1,000 and THB 10/hour compensation for
    // the legacy native payroll/210-minute overtime journey. Real Thai payroll
    // uses the separate independently approved dated statutory fixture below.
    await env.H001_DB.prepare("INSERT INTO hr_compensation_revisions(id,engagement_id,effective_from,pay_frequency,base_amount_minor,hourly_rate_minor,expected_hours,currency,components_json,status,created_by,created_at,updated_at) VALUES(?,?, '2026-09-01','monthly',100000,1000,160,'THB','[]','approved',?,?,?)").bind(demoPayrollCompensation,demoEngagement.id,f.owner.userId,now,now).run();
  }
  // Payroll has more than one eligible specialist in this Demo (the payment
  // operator also carries the HR admin role). Persist an explicit owner for
  // every handoff so a reset starts actionable and never leaves the first
  // calculation or independent payment approval waiting for manual routing.
  for(const [stepKey,userId,reason] of [
    ['calculate',f.owner.userId,'Simulation payroll preparation owner'],
    ['preview',f.owner.userId,'Simulation payroll submission owner'],
    ['in_review',f.manager.userId,'Simulation independent payroll reviewer'],
    ['approved',f.manager.userId,'Simulation Finance posting owner'],
    ['posted',f.manager.userId,'Simulation payroll payment preparation owner'],
    ['payment_draft',f.payer.userId,'Simulation independent payroll payment approver'],
    ['payment_approved',f.payer.userId,'Simulation payroll export owner'],
    ['payment_exported',f.payer.userId,'Simulation payroll confirmation owner'],
    ['payment_partially_settled',f.payer.userId,'Simulation payroll retry owner'],
    ['payment_settled',f.payer.userId,'Simulation payroll settlement owner'],
  ] as const)
    await env.H001_DB.prepare("INSERT INTO flow_defaults(company_id,kind,step_key,primary_user_id,created_by,reason,created_at) VALUES(?,'payroll',?,?,?,?,?)").bind(f.company,stepKey,userId,f.owner.userId,reason,now).run();
  const serviceTeamId=crypto.randomUUID(),serviceTeamNow=Date.now(),serviceTeamConfig=JSON.stringify({name:'Demo purchasing team',active:true,expectedVersion:1,members:[{userId:f.it.userId,responsibility:'lead'},{userId:f.tie.userId,responsibility:'member'}],coverage:[{category:'purchasing',scopeKind:'holding',scopeNodeId:f.company}]});
  await env.H001_DB.batch([
    env.H001_DB.prepare("INSERT INTO service_teams(id,company_id,name,active,version,configuration_json,created_by,created_at,updated_at) VALUES(?,?,?,1,1,?,?,?,?)").bind(serviceTeamId,f.company,'Demo purchasing team',serviceTeamConfig,f.owner.userId,serviceTeamNow,serviceTeamNow),
    env.H001_DB.prepare("INSERT INTO service_team_revisions(company_id,team_id,version,configuration_json,actor_id,created_at) VALUES(?,?,1,?,?,?)").bind(f.company,serviceTeamId,serviceTeamConfig,f.owner.userId,serviceTeamNow),
    env.H001_DB.prepare("INSERT INTO service_team_members(company_id,team_id,user_id,responsibility) VALUES(?,?,?,?)").bind(f.company,serviceTeamId,f.it.userId,'lead'),
    env.H001_DB.prepare("INSERT INTO service_team_members(company_id,team_id,user_id,responsibility) VALUES(?,?,?,?)").bind(f.company,serviceTeamId,f.tie.userId,'member'),
    env.H001_DB.prepare("INSERT INTO service_team_coverage(company_id,team_id,category,scope_kind,scope_node_id) VALUES(?,?,?,?,?)").bind(f.company,serviceTeamId,'purchasing','holding',f.company),
  ]);
  const {seedRequiredSupplierBillPolicy}=await import("../../fixtures/procurement/supplier-bill-policy");
  await seedRequiredSupplierBillPolicy(env.H001_DB,{
    companyId:f.company,actorId:f.owner.userId,key:crypto.randomUUID(),now:Date.now(),
    reason:'Demo Company requires independent receipt and supplier invoice matching before AP',
  });
  const requestKey=crypto.randomUUID(),purchaseRequest={id:`request-${requestKey}`};
  await env.H001_DB.prepare("INSERT INTO employee_requests(id,company_id,branch_id,department_id,category,title,description,location,impact,needed_date,items_json,currency,kind,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES(?,?,?,?,'purchasing',?,?,?,?,'2026-10-15',?,'THB','purchase',?,?,1,1,?,?)")
    .bind(purchaseRequest.id,f.company,f.branch,f.department,'Laptop 10 เครื่องสำหรับทีมบริการลูกค้า','เปลี่ยนเครื่องที่หมดอายุและเพิ่มเครื่องสำหรับพนักงานใหม่ ใช้ข้อมูลจำลองเท่านั้น','สำนักงานใหญ่ ชั้น 4','normal',JSON.stringify([{description:'Business laptop พร้อมประกัน 3 ปี',quantity:'10',unit:'each',estimatedCost:'25000'}]),employeeActor.userId,employeeActor.userId,now,now).run();
  await env.H001_DB.prepare("INSERT INTO flow_defaults(company_id,kind,step_key,primary_user_id,created_by,reason,created_at) VALUES(?,'transfer','submitted',?,?,'Simulation receiving responsibility',?)").bind(f.company,f.head.userId,f.owner.userId,now).run();
  for(const [stepKey,userId,reason] of [['submitted',f.tie.userId,'Simulation independent purchasing approval'],['confirmed',f.head.userId,'Simulation warehouse receiving responsibility'],['stock_gl',f.manager.userId,'Simulation independent goods GL review'],['invoicing',f.reviewer.userId,'Simulation Finance invoice preparation']] as const)
    await env.H001_DB.prepare("INSERT INTO flow_defaults(company_id,kind,step_key,primary_user_id,created_by,reason,created_at) VALUES(?,'order',?,?,?, ?,?)").bind(f.company,stepKey,userId,f.owner.userId,reason,now).run();
  await env.H001_DB.prepare("INSERT INTO flow_defaults(company_id,kind,step_key,primary_user_id,created_by,reason,created_at) VALUES(?,'invoice','draft',?,?,'Simulation independent Finance invoice review',?)").bind(f.company,f.manager.userId,f.owner.userId,now).run();
  const inventoryAccountId=`${f.company}-inventory`,clearingAccountId=`${f.company}-clearing`,receivableAccountId=`${f.company}-receivable`,openingEquityAccountId=`${f.company}-opening-equity`;
  await env.H001_DB.batch([env.H001_DB.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES(?,?,?,'INV','Simulation inventory','asset','THB',?,?)").bind(inventoryAccountId,f.chart,f.company,now,now),env.H001_DB.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES(?,?,?,'GRNI','Simulation goods received clearing','liability','THB',?,?)").bind(clearingAccountId,f.chart,f.company,now,now),env.H001_DB.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES(?,?,?,'AR','Simulation receivables','asset','THB',?,?)").bind(receivableAccountId,f.chart,f.company,now,now),env.H001_DB.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES(?,?,?,'OPEN','Simulation opening equity','equity','THB',?,?)").bind(openingEquityAccountId,f.chart,f.company,now,now),env.H001_DB.prepare('UPDATE commerce_settings SET inventory_account_id=?,clearing_account_id=?,receivable_account_id=? WHERE company_id=?').bind(inventoryAccountId,clearingAccountId,receivableAccountId,f.company)]);
  const {seedFinanceJournal,markFinanceJournalPosted}=await import("../../tests/support/helpers/finance-journal-seed"),{resolveFlow,assignFlowPrimary}=await import("@erpx/workflow-server/public/flow-routing");
  // Declared imported quantities below carry THB 10 + 500 + 1000 + 10.
  // The independently reviewed opening GL covers every initial stock row.
  const opening=await seedFinanceJournal(env.H001_DB,{companyId:f.company,chartId:f.chart,periodId:f.period,entryDate:'2026-01-01',currency:'THB',memo:'Fictional imported opening stock: sales item, single laptops, laptop cases and dedicated transport item',key:crypto.randomUUID(),createdBy:f.owner.userId,isOpening:true,lines:[{accountId:inventoryAccountId,debit:'1520',credit:'0'},{accountId:openingEquityAccountId,debit:'0',credit:'1520'}]});
  await env.H001_DB.prepare("INSERT INTO flow_defaults(company_id,kind,step_key,primary_user_id,created_by,reason,created_at) VALUES(?,'journal','draft',?,?,'Simulation independent journal review',?)").bind(f.company,f.manager.userId,f.owner.userId,now).run();
  const openingFlow=await resolveFlow(env.H001_DB,f.owner,'journal',opening.id);await assignFlowPrimary(env.H001_DB,f.owner,'journal',opening.id,{stepKey:'draft',userId:f.manager.userId,expectedVersion:openingFlow.version,recordVersion:1,reason:'Simulation independent opening balance review',saveDefault:false},crypto.randomUUID());
  await markFinanceJournalPosted(env.H001_DB,opening.id,f.manager.userId);
  const browserOpeningChartId=`${f.company}-browser-opening-chart`,browserOpeningCashId=`${f.company}-browser-opening-cash`,browserOpeningEquityId=`${f.company}-browser-opening-equity`;
  await env.H001_DB.exec(`
    INSERT INTO finance_charts(id,company_id,name,base_currency,accounting_basis,status,created_by,created_at,updated_at)
      VALUES('${browserOpeningChartId}','${f.company}','Demo opening import chart','THB','IFRS','active','${f.owner.userId}',${now},${now});
    INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,control_kind,created_at,updated_at) VALUES
      ('${browserOpeningCashId}','${browserOpeningChartId}','${f.company}','1100','Demo opening cash','asset','THB',0,'none',${now},${now}),
      ('${browserOpeningEquityId}','${browserOpeningChartId}','${f.company}','3100','Demo opening equity','equity','THB',0,'none',${now},${now});
  `);
  const refundEvidenceDate=new Date(Date.now()+86_400_000).toISOString().slice(0,10);
  // Exercise the new account defaults through independent Finance owner review in this disposable cohort.
  await env.H001_DB.prepare("UPDATE finance_accounts SET is_control=1,control_kind='receivable' WHERE id=?").bind(receivableAccountId).run();
  const {prepareSalesDefaults,decideSalesDefaults}=await import('@erpx/finance-server/public/sales');
  const salesDefaults=await prepareSalesDefaults(f.reviewer,{chartId:f.chart,currency:'THB',receivableAccountId,revenueAccountId:f.accounts.revenue,taxAccountId:f.accounts.payable,reason:'Fictional independently reviewed sales account defaults for browser simulation'},crypto.randomUUID());
  await decideSalesDefaults(f.manager,String(salesDefaults.id),{expectedVersion:1,action:'approve',reason:'Independent fixture Finance approver verified active sales accounts'},crypto.randomUUID());
  const closePeriods:[string,string]=[`${f.company}-close-2027-01`,`${f.company}-close-2027-02`],closeBank=`${f.company}-close-bank`,closeAr=`${f.company}-close-ar`,closeAp=`${f.company}-close-ap`,closeEquity=`${f.company}-close-equity`,closeCustomer=`${f.company}-close-customer`,closeSupplier=`${f.company}-close-supplier`,closeJournal=`${f.company}-close-opening`,paymentPeriod=`${f.company}-payment-2027-03`,paymentSupplier=`${f.company}-payment-supplier`,paymentInvoice=`${f.company}-payment-invoice`,paymentInvoiceJournal=`${f.company}-payment-invoice-journal`,bankMatchPayment=`${f.company}-bank-match-payment`,bankMatchJournal=`${f.company}-bank-match-journal`,bankMatchClearing=`${f.company}-bank-match-clearing`,paymentStatement=`${f.company}-payment-bank-statement`,paymentBankTransaction=`${f.company}-payment-bank-row`,refundStatement=`${f.company}-refund-bank-statement`,refundBankTransaction=`${f.company}-refund-bank-row`;
  await env.H001_DB.exec(`
    INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,control_kind,created_at,updated_at) VALUES
      ('${closeBank}','${f.chart}','${f.company}','CLOSE-BANK','Demo operating bank','asset','THB',1,'bank',${now},${now}),
      ('${closeAr}','${f.chart}','${f.company}','CLOSE-AR','Demo receivables','asset','THB',1,'receivable',${now},${now}),
      ('${closeAp}','${f.chart}','${f.company}','CLOSE-AP','Demo payables','liability','THB',1,'payable',${now},${now}),
      ('${closeEquity}','${f.chart}','${f.company}','CLOSE-EQUITY','Demo opening equity','equity','THB',0,'none',${now},${now}),
      ('${bankMatchClearing}','${f.chart}','${f.company}','CLOSE-UNAPPLIED-RECEIPTS','Demo unapplied customer receipts','liability','THB',0,'none',${now},${now});
    UPDATE commerce_settings SET receivable_account_id='${receivableAccountId}',cash_account_id='${closeBank}' WHERE company_id='${f.company}';
    INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES
      ('${closePeriods[0]}','${f.company}','January 2027','2027-01-01','2027-01-31',${now}),
      ('${closePeriods[1]}','${f.company}','February 2027','2027-02-01','2027-02-28',${now}),
      ('${paymentPeriod}','${f.company}','March 2027','2027-03-01','2027-03-31',${now});
    INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,created_at,updated_at) VALUES
      ('${closeCustomer}','${f.company}','customer','CLOSE-CUSTOMER','Demo close customer','THB','active',${now},${now}),
      ('${closeSupplier}','${f.company}','supplier','CLOSE-SUPPLIER','Demo close supplier','THB','active',${now},${now}),
      ('${paymentSupplier}','${f.company}','supplier','PAYMENT-SUPPLIER','Demo controlled payment supplier','THB','active',${now},${now});
    INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES
      ('${closeJournal}','${f.company}','${f.chart}','${closePeriods[0]}','DEMO-CLOSE-OPEN','2027-01-01','THB',1000000,'opening_import',NULL,'Reconciled close demo opening','posted','${f.reviewer.userId}','${f.manager.userId}',${now},${now},${now}),
      ('${paymentInvoiceJournal}','${f.company}','${f.chart}','${paymentPeriod}','DEMO-PAYABLE-JOURNAL','2027-03-10','THB',1000000,'invoice','${paymentInvoice}','Demo controlled payment source invoice','posted','${f.reviewer.userId}','${f.manager.userId}',${now},${now},${now}),
      ('${bankMatchJournal}','${f.company}','${f.chart}','${paymentPeriod}','DEMO-RECONCILIATION-RECEIPT','2027-03-15','THB',1000000,'finance_payment','${bankMatchPayment}','Previously posted customer receipt awaiting exact bank reconciliation','posted','${f.reviewer.userId}','${f.manager.userId}',${now},${now},${now});
    INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES
      ('${closeJournal}-bank','${closeJournal}','${closeBank}',100000,0,100000,0,0),
      ('${closeJournal}-ar','${closeJournal}','${closeAr}',30000,0,30000,0,1),
      ('${closeJournal}-ap','${closeJournal}','${closeAp}',0,20000,0,20000,2),
      ('${closeJournal}-equity','${closeJournal}','${closeEquity}',0,110000,0,110000,3),
      ('${paymentInvoiceJournal}-expense','${paymentInvoiceJournal}','${f.accounts.expense}',12500,0,12500,0,0),
      ('${paymentInvoiceJournal}-payable','${paymentInvoiceJournal}','${closeAp}',0,12500,0,12500,1),
      ('${bankMatchJournal}-bank','${bankMatchJournal}','${closeBank}',12500,0,12500,0,0),
      ('${bankMatchJournal}-unapplied','${bankMatchJournal}','${bankMatchClearing}',0,12500,0,12500,1);
    INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,source_type,source_id,status,journal_id,created_by,approved_by,posted_at,created_at,updated_at,fx_rate_micros,base_total_minor,base_outstanding_minor) VALUES
      ('${f.company}-close-ar-invoice','${f.company}','${closeCustomer}','receivable','DEMO-OPEN-AR','2027-01-01','2027-01-31','THB',30000,30000,30000,'${closeAr}','${closeEquity}','opening_import','${closeJournal}','posted','${closeJournal}','${f.reviewer.userId}','${f.manager.userId}',${now},${now},${now},1000000,30000,30000),
      ('${f.company}-close-ap-invoice','${f.company}','${closeSupplier}','payable','DEMO-OPEN-AP','2027-01-01','2027-01-31','THB',20000,20000,20000,'${closeEquity}','${closeAp}','opening_import','${closeJournal}','posted','${closeJournal}','${f.reviewer.userId}','${f.manager.userId}',${now},${now},${now},1000000,20000,20000),
      ('${paymentInvoice}','${f.company}','${paymentSupplier}','payable','DEMO-CONTROLLED-PAYMENT','2027-03-10','2027-03-31','THB',12500,12500,12500,'${f.accounts.expense}','${closeAp}','standalone',NULL,'posted','${paymentInvoiceJournal}','${f.reviewer.userId}','${f.manager.userId}',${now},${now},${now},1000000,12500,12500);
    INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,status,journal_id,version,created_by,approved_by,released_by,created_at,updated_at) VALUES
      ('${bankMatchPayment}','${f.company}','${closeCustomer}','receipt','DEMO-RECONCILIATION-RECEIPT','2027-03-15','THB',12500,0,'${closeBank}','settled','${bankMatchJournal}',4,'${f.reviewer.userId}','${f.manager.userId}','${f.payer.userId}',${now},${now});
    INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,status,source_hash,imported_by,created_at) VALUES
      ('${f.company}-close-bank-jan','${f.company}','${closeBank}','DEMO-JAN-2027','2027-01-31',100000,100000,'reconciled','${f.company}-close-bank-jan-hash','${f.reviewer.userId}',${now}),
      ('${f.company}-close-bank-feb','${f.company}','${closeBank}','DEMO-FEB-2027','2027-02-28',100000,100000,'reconciled','${f.company}-close-bank-feb-hash','${f.reviewer.userId}',${now}+1),
      ('${paymentStatement}','${f.company}','${closeBank}','DEMO-MARCH-PAYMENT','2027-03-31',100000,87500,'imported','${f.company}-payment-bank-hash','${f.reviewer.userId}',${now}+2),
      ('${refundStatement}','${f.company}','${closeBank}','DEMO-REFUND-CUSTOMER','${refundEvidenceDate}',87500,86500,'imported','${f.company}-refund-bank-hash','${f.reviewer.userId}',${now}+3);
    INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency,match_status,version) VALUES
      ('${paymentBankTransaction}','${paymentStatement}','${f.company}','2027-03-15','DEMO-BANK-PAY-125','Controlled supplier transfer',-12500,'THB','unmatched',1),
      ('${refundBankTransaction}','${refundStatement}','${f.company}','${refundEvidenceDate}','DEMO-BANK-REFUND-10','Customer return refund',-1000,'THB','unmatched',1);
  `);
  const {saveMaster,saveOrder,orderSchema}=await import("@erpx/commerce-server/public/commerce");
  const source=String((await saveMaster(f.owner,'warehouses',null,{branchId:f.branch,code:'SIM-SOURCE',name:'Simulation source warehouse'},crypto.randomUUID())).id),target=String((await saveMaster(f.owner,'warehouses',null,{branchId:f.branch,code:'SIM-TARGET',name:'Simulation receiving warehouse'},crypto.randomUUID())).id),product=String((await saveMaster(f.owner,'products',null,{sku:'SIM-ITEM',name:'Simulation stock only',price:'10'},crypto.randomUUID())).id),laptopEach=String((await saveMaster(f.owner,'products',null,{sku:'SIM-LAP-EACH',name:'Demo laptop single unit',unit:'each',price:'25000'},crypto.randomUUID())).id),laptopCase=String((await saveMaster(f.owner,'products',null,{sku:'SIM-LAP-CASE',name:'Demo laptop case of two',unit:'case',price:'50000'},crypto.randomUUID())).id),demoSuppliers=[String((await saveMaster(f.owner,'parties',null,{kind:'supplier',code:'SIM-SUP-A',name:'Demo supplier A'},crypto.randomUUID())).id),String((await saveMaster(f.owner,'parties',null,{kind:'supplier',code:'SIM-SUP-B',name:'Demo supplier B'},crypto.randomUUID())).id)];
  const lotProduct=String((await saveMaster(f.owner,'products',null,{sku:'SIM-LOT-MED',name:'Demo lot-tracked medical supplies',unit:'box',trackingMode:'lot',price:'1200'},crypto.randomUUID())).id),serialProduct=String((await saveMaster(f.owner,'products',null,{sku:'SIM-SERIAL-DEVICE',name:'Demo serial-tracked service device',unit:'each',trackingMode:'serial',price:'35000'},crypto.randomUUID())).id);
  const transitProduct=String((await saveMaster(f.owner,'products',null,{sku:'SIM-TRANSIT-ITEM',name:'Fictional transport stock only',price:'10'},crypto.randomUUID())).id);
  await env.H001_DB.batch([
    env.H001_DB.prepare('INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor,version) VALUES(?,?,3000,1000,1)').bind(source,product),
    env.H001_DB.prepare('INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor,version) VALUES(?,?,2000,50000,1)').bind(source,laptopEach),
    env.H001_DB.prepare('INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor,version) VALUES(?,?,2000,100000,1)').bind(source,laptopCase),
    env.H001_DB.prepare('INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor,version) VALUES(?,?,3000,1000,1)').bind(source,transitProduct),
  ]);
  const initialStock=await env.H001_DB.prepare('SELECT COALESCE(SUM(s.value_minor),0)::bigint value FROM commerce_stock s JOIN commerce_warehouses w ON w.id=s.warehouse_id WHERE w.company_id=?').bind(f.company).first<{value:number}>();
  const initialInventoryGl=await env.H001_DB.prepare("SELECT COALESCE(SUM(l.base_debit_minor-l.base_credit_minor),0)::bigint value FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id=? AND j.status='posted' AND l.account_id=?").bind(f.company,inventoryAccountId).first<{value:number}>();
  if(Number(initialStock?.value)!==152000||Number(initialInventoryGl?.value)!==152000)throw new Error('FICTIONAL_INITIAL_STOCK_GL_NOT_RECONCILED');
  const {seedNativeQualityHold}=await import("../../fixtures/quality/hold");
  const demoDate=(offset:number)=>new Date(Date.now()+offset*86_400_000).toISOString().slice(0,10);
  const qualityDueSoon=await seedNativeQualityHold(env.H001_DB,f.head,{warehouseId:source,productId:laptopEach,expectedStockVersion:1,dueDate:demoDate(0),reason:'Demo laptop intake requires inspection before service deployment'},'demo-quality-due-soon');
  const qualityOverdue=await seedNativeQualityHold(env.H001_DB,f.head,{warehouseId:source,productId:laptopCase,expectedStockVersion:1,dueDate:demoDate(-1),reason:'Demo laptop case packaging review missed its target date'},'demo-quality-overdue');
  await env.H001_DB.batch([
    env.H001_DB.prepare("INSERT INTO inventory_quality_alerts(id,hold_id,phase,source_version,due_date,detected_at) SELECT 'quality-alert-due-soon-'||h.id,h.id,'due_soon',h.version,h.due_date::date,? FROM inventory_quality_holds h WHERE h.id=? ON CONFLICT(id) DO NOTHING").bind(Date.now(),qualityDueSoon.id),
    env.H001_DB.prepare("INSERT INTO inventory_quality_alerts(id,hold_id,phase,source_version,due_date,detected_at) SELECT 'quality-alert-overdue-'||h.id,h.id,'overdue',h.version,h.due_date::date,? FROM inventory_quality_holds h WHERE h.id=? ON CONFLICT(id) DO NOTHING").bind(Date.now(),qualityOverdue.id),
  ]);
  const customer=await saveMaster(f.owner,'parties',null,{kind:'customer',code:'SIM-CUSTOMER',name:'Simulation customer only'},crypto.randomUUID());
  const duplicateCustomerLeft=await saveMaster(f.owner,'parties',null,{kind:'customer',code:'SIM-DUP-A',name:'Demo Harbor Logistics'},crypto.randomUUID()),duplicateCustomerRight=await saveMaster(f.owner,'parties',null,{kind:'customer',code:'SIM-DUP-B',name:'Demo Harbor Logistic'},crypto.randomUUID());
  await env.H001_DB.prepare('UPDATE finance_parties SET tax_registration=? WHERE id IN (?,?)').bind('SIM-TAX-204812340001',duplicateCustomerLeft.id,duplicateCustomerRight.id).run();
  const duplicateCustomerQuotation=await saveOrder(f.owner,null,orderSchema.parse({kind:'quote',partyId:duplicateCustomerRight.id,warehouseId:source,orderDate:'2026-09-20',dueDate:'2026-09-23',lines:[{productId:product,quantity:'1',price:'10',taxBps:0}]}),crypto.randomUUID());
  const salesOperatorActor={...f.claimant,role:'sales_operator' as const,assignmentId:salesOperatorAssignment,holdingSlug:seedLead.holdingSlug,branchId:null,departmentId:null};
  const quotation=await saveOrder(salesOperatorActor,null,orderSchema.parse({kind:'quote',partyId:customer.id,warehouseId:source,orderDate:'2026-09-20',dueDate:'2026-09-23',lines:[{productId:product,quantity:'1',price:'10',taxBps:0}]}),crypto.randomUUID());
  const quotationFlow=await resolveFlow(env.H001_DB,f.owner,'order',String(quotation.id));
  await assignFlowPrimary(env.H001_DB,f.owner,'order',String(quotation.id),{stepKey:'confirmed',userId:f.claimant.userId,expectedVersion:quotationFlow.version,recordVersion:quotationFlow.recordVersion,reason:'Demo sales operator owns quotation conversion',saveDefault:false},crypto.randomUUID());
  const {createCRMLead}=await import("@erpx/crm-server/public/crm");
  const crmLead=await createCRMLead(salesOperatorActor,{branchId:f.branch,title:'Demo installation scheduling inquiry',contactName:'Demo customer contact',contactDetail:'Email channel is approved for this fictional customer',source:'Demo Customer 360 scenario',brief:'Customer needs a confirmed installation window before quotation follow-up.',dueDate:'2026-09-26'},crypto.randomUUID());
  const actor=(userId:string,role:string)=>{const user=users.find(item=>item.userId===userId)!;return {label:user.label,email:user.email,userId,role};};
  const guide=generalCompanyDemoGuide({run,origin,holdingSlug:seedLead.holdingSlug,organizationReviewer:actor(f.payer.userId,'hr_admin'),customerId:String(customer.id),customerDuplicateIds:[String(duplicateCustomerLeft.id),String(duplicateCustomerRight.id)],customerOperator:actor(f.claimant.userId,'sales_operator'),crmLeadId:String(crmLead.id),qualityDueSoonHoldId:String(qualityDueSoon.id),qualityOverdueHoldId:String(qualityOverdue.id),qualityInspector:actor(f.reviewer.userId,'quality_inspector'),qualityManager:actor(f.payer.userId,'quality_manager'),requestId:String(purchaseRequest.id),quotationId:String(quotation.id),sourceWarehouseId:source,targetWarehouseId:target,movementProductId:transitProduct,lotProductId:lotProduct,serialProductId:serialProduct,closePeriodIds:closePeriods,controlledPaymentInvoiceId:paymentInvoice,actors:{employee:actor(f.claimant.userId,'employee'),manager:actor(f.head.userId,'people_manager'),hrApprover:actor(f.payer.userId,'hr_admin'),payrollPreparer:actor(f.owner.userId,'payroll_preparer'),buyer:actor(f.it.userId,'purchasing_operator'),purchasingManager:actor(f.tie.userId,'purchasing_manager'),salesOperator:actor(f.claimant.userId,'sales_operator'),salesManager:actor(f.tie.userId,'sales_manager'),warehouse:actor(f.head.userId,'warehouse_manager'),sourceWarehouse:actor(f.it.userId,'warehouse_manager'),financePreparer:actor(f.reviewer.userId,'finance_preparer'),financeApprover:actor(f.manager.userId,'finance_approver'),treasury:actor(f.payer.userId,'treasury'),administrator:actor(f.owner.userId,'holding_owner')}});
  const {seedHospitalityBrowserDemo}=await import("../../fixtures/pms/builders/hospitality-browser-demo");
  const hospitality=omitHospitalityFixture?null:await seedHospitalityBrowserDemo({db:env.H002_DB,control:env.CONTROL_DB,files:env.H002_FILES,passwordHash:hash,run,origin,menuImages:menuImagesEnabled&&localAttachmentMode,publishBooking:workspaceFixtureProfile==='public-hosts'});
  state.fixture={customerId:customer.id,customerDuplicateIds:[duplicateCustomerLeft.id,duplicateCustomerRight.id],customerDuplicateQuotationId:duplicateCustomerQuotation.id,quotationId:quotation.id,crmLeadId:crmLead.id,purchaseRequestId:purchaseRequest.id,companyId:f.company,inventoryAccountId,clearingAccountId,openingEquityAccountId,openingJournalId:opening.id,browserOpeningChartId,browserOpeningCashId,browserOpeningEquityId,sourceWarehouseId:source,targetWarehouseId:target,productId:product,transitProductId:transitProduct,laptopEachProductId:laptopEach,laptopCaseProductId:laptopCase,lotProductId:lotProduct,serialProductId:serialProduct,qualityDueSoonHoldId:qualityDueSoon.id,qualityOverdueHoldId:qualityOverdue.id,demoSupplierIds:demoSuppliers,periodId:f.period,closePeriodIds:closePeriods,closeBankAccountId:closeBank,bankMatchPaymentId:bankMatchPayment,controlledPaymentPeriodId:paymentPeriod,controlledPaymentInvoiceId:paymentInvoice,controlledPaymentBankTransactionId:paymentBankTransaction,customerRefundBankTransactionId:refundBankTransaction,expenseAccountId:f.accounts.expense,supplierInvoiceMatchingPolicy:'required',users,scenarioIds:guide.scenarios.map(s=>s.id),...(hospitality?{hospitality:{companyId:hospitality.companyId,propertyId:hospitality.propertyId,registerId:hospitality.registerId,warehouseId:hospitality.warehouseId,openingJournalId:hospitality.openingJournalId,openingInventoryAccountId:hospitality.openingInventoryAccountId,roomIds:hospitality.roomIds,roomTypeIds:hospitality.roomTypeIds,rateIds:hospitality.rateIds,productIds:hospitality.productIds,supplierIds:hospitality.supplierIds,purchaseRequestId:hospitality.purchaseRequestId,payrollGroupId:hospitality.payrollGroupId,payrollEngagementIds:hospitality.payrollEngagementIds,payrollPersonIds:hospitality.payrollPersonIds,leaveTypeId:hospitality.leaveTypeId,leavePolicyId:hospitality.leavePolicyId,leaveAssignmentId:hospitality.leaveAssignmentId,rosterWeekId:hospitality.rosterWeekId,rosterShiftId:hospitality.rosterShiftId}}:{})};await writePrivate(statePath,state);await writePrivate(join(directory,'credentials.json'),{password,users:[...users,...(hospitality?hospitality.users:[])]});await writePrivate(join(directory,'demo-guide.json'),guide);if(hospitality)await writePrivate(join(directory,'hospitality-guide.json'),hospitality.guide);
  if(legalDemoEnabled) {
    if(port!==3104)throw new Error('LEGAL_UAT_REQUIRES_3104');
    const legal=await (await import("../../fixtures/legal/builders/legal-browser-demo")).seedLegalBrowserDemo({run,directory,control:env.CONTROL_DB as PostgresDatabase,h001:env.H001_DB as PostgresDatabase,h002:env.H002_DB as PostgresDatabase,h001Files:env.H001_FILES,h002Files:env.H002_FILES});
    state.fixture.legal=legal;await writePrivate(statePath,state);
  }
  if(port===3104||profile==='engineering') {
    const {seedEngineeringMoneyPeopleBrowser}=await import("../../fixtures/finance/builders/engineering-money-people-browser");
    const {seedEngineeringBusinessBrowser}=await import("../../fixtures/shared/builders/engineering-business-browser");
    const {seedEngineeringWorkplacePlatformBrowser}=await import("../../fixtures/shared/builders/engineering-workplace-platform-browser");
    const {seedEngineeringThaiPayrollBrowser}=await import("../../fixtures/people_payroll/builders/engineering-thai-payroll-browser");
    const {seedEngineeringFinanceCloseBrowser}=await import("../../fixtures/finance/builders/engineering-finance-close-browser");
    const {createEngineeringShowcaseGuide}=await import("../../fixtures/shared/builders/engineering-showcase-guide");
    state.fixture.engineeringMoneyPeople=await seedEngineeringMoneyPeopleBrowser({run,directory,control:env.CONTROL_DB as PostgresDatabase,db:env.H001_DB as PostgresDatabase,files:env.H001_FILES,holdingSlug:seedLead.holdingSlug,...(workspaceDom?{holdingName:'Browser simulation'}:{}),...(workspaceFixtureProfile==='money-people'?{workspaceProducts:['finance','people','apps'] as ProductId[]}:workspaceConsoleRetired?{workspaceProducts:workspaceApps!.filter((id):id is ProductId=>productIds.includes(id as ProductId))}:{})});
    // Account/Apps/Admin need the foundation fixture; Learn additionally declares
    // its fictional academy package. Other profiles retain the full cohort.
    const foundationOnly=workspaceApps?.every(id=>['account','apps','admin','portal','legal-portal','forms'].includes(id));
    const academyOnly=workspaceApps?.includes('learn')&&workspaceApps.every(id=>['account','apps','learn'].includes(id));
    const productApps=workspaceApps?.filter(id=>['apps','people','recruit','service'].includes(id))??[];
    const productOnly=productApps.length>0&&workspaceApps?.every(id=>['account','apps','apps','people','recruit','service'].includes(id))||workspaceConsoleRetired&&workspaceApps?.every(id=>['account','apps',...productIds].includes(id));
    if(academyOnly){
     const {seedLearningWorkspacePackages}=await import('../../fixtures/learning/builders/workspace-browser');
     await seedLearningWorkspacePackages({run,db:env.H001_DB as PostgresDatabase,academy:JSON.parse(await readFile(join(directory,'engineering-money-people.json'),'utf8'))});
    }
    if(workspaceFixtureProfile==='money-people'){
     const {seedWorkspaceProductPackages}=await import('../../fixtures/shared/builders/workspace-product-packages');
     await seedWorkspaceProductPackages({run,db:env.H001_DB as PostgresDatabase,apps:['apps','people','finance'],cohort:JSON.parse(await readFile(join(directory,'engineering-money-people.json'),'utf8'))});
    }
    if(productOnly&&!workspaceConsoleRetired&&workspaceFixtureProfile!=='money-people'){
     const {seedWorkspaceProductPackages}=await import('../../fixtures/shared/builders/workspace-product-packages');
     await seedWorkspaceProductPackages({run,db:env.H001_DB as PostgresDatabase,apps:productApps,cohort:JSON.parse(await readFile(join(directory,'engineering-money-people.json'),'utf8'))});
    }
    if(workspaceApps?.includes('forms')){const {seedWorkspaceForms}=await import('../../fixtures/marketing/builders/workspace-browser');await seedWorkspaceForms({run,directory,db:env.H001_DB as PostgresDatabase,files:env.H001_FILES});}
    if(!foundationOnly&&!academyOnly&&!productOnly&&!workspaceFixtureProfile){
    state.fixture.engineeringBusiness=await seedEngineeringBusinessBrowser({run,db:env.H001_DB,f});
    state.fixture.engineeringWorkplacePlatform=await seedEngineeringWorkplacePlatformBrowser({run,directory,control:env.CONTROL_DB as PostgresDatabase,h001:env.H001_DB as PostgresDatabase,h002:env.H002_DB as PostgresDatabase,h003:env.H003_DB as PostgresDatabase,h001Files:env.H001_FILES,h002Files:env.H002_FILES,h003Files:env.H003_FILES});
    state.fixture.engineeringThaiPayroll=await seedEngineeringThaiPayrollBrowser({run,directory,control:env.CONTROL_DB as PostgresDatabase,db:env.H001_DB as PostgresDatabase,files:env.H001_FILES});
    state.fixture.engineeringFinanceClose=await seedEngineeringFinanceCloseBrowser({run,directory,control:env.CONTROL_DB as PostgresDatabase,db:env.H001_DB as PostgresDatabase,files:env.H001_FILES});
    }
    if(port===3104&&legalDemoEnabled){
     const showcaseGuide=await createEngineeringShowcaseGuide({run,directory,origin,sourceFingerprint,fixture:state.fixture,databases:{CONTROL_DB:env.CONTROL_DB as PostgresDatabase,H001_DB:env.H001_DB as PostgresDatabase,H002_DB:env.H002_DB as PostgresDatabase,H003_DB:env.H003_DB as PostgresDatabase}});
     await writePrivate(join(directory,'engineering-showcase-guide.json'),showcaseGuide);
     state.fixture.engineeringShowcaseGuide={moduleCount:showcaseGuide.moduleCount,path:join(directory,'engineering-showcase-guide.json')};
    }
    await writePrivate(statePath,state);
  }
  }
  }
 if(localAttachmentMode&&!diagnostic){
  const baselineHoldingIds=profile==='booking'?['h001']:['h001','h002','h003'];
  const baselineCompanyIds:Record<string,string[]>={};
  const baselineFailurePath=join(directory,'attachment-baseline-failure.json');
  let baselineChildExit:number|null=null;
  const baselineFail=async(stage:BaselineStage,category:BaselineCategory,errorCode:BaselineErrorCode,configReason:BaselineConfigReason|null=null,childExit:number|null=baselineChildExit):Promise<never>=>{
   let resultBytes:number|null=null,errorBytes:number|null=null;
   try{resultBytes=(await stat(join(directory,'attachment-baseline.json'))).size;}catch{}
   try{errorBytes=(await stat(join(directory,'attachment-baseline-error.log'))).size;}catch{}
   const inner=await readReconcileFailure(join(directory,'attachment-baseline-error.log'));
   const failure=safeBaselineFailure({schemaVersion:1,stage,category,childExit,errorCode,configReason,resultBytes,errorBytes,innerStage:inner?.stage??null,innerCode:inner?.code??null});
   try{await writePrivate(baselineFailurePath,failure);}catch{}
   console.error(JSON.stringify({event:'browser_baseline_failed',...failure}));
   throw new Error(errorCode);
  };
  try{
   for(const [holdingId,db] of [['h001',env.H001_DB],['h002',env.H002_DB],['h003',env.H003_DB]] as const){
    if(!baselineHoldingIds.includes(holdingId))continue;
    baselineCompanyIds[holdingId]=[seedCompanyRows.find(row=>row.holdingId===holdingId)!.companyId];
    const rows=(await db.prepare("SELECT id FROM organization_nodes WHERE kind='company' ORDER BY id").all<{id:string}>()).results;
    for(const row of rows)if(typeof row.id==='string'&&row.id&&!baselineCompanyIds[holdingId]!.includes(row.id))baselineCompanyIds[holdingId]!.push(row.id);
   }
  }catch{await baselineFail('scope','scope-query-failed','BROWSER_BASELINE_SCOPE_QUERY_FAILED');}
  let baselineFilesConfig='';
  try{baselineFilesConfig=validatedOfflineFilesConfig(process.env.ERPX_NATIVE_FILES_CONFIG,baselineCompanyIds,{allowEphemeralStub:true});}catch{await baselineFail('config','config-invalid','BROWSER_BASELINE_CONFIG_INVALID','files-config-invalid');}
  // Establish actual scanner/checksum/quota receipts once before freezing the
  // template. Each isolated case inherits only this prerequisite evidence.
  // The baseline runs while the seed native service is alive and uses the
  // same validated enrolled scope as the offline path; it never inherits an
  // ambient Files config bound to another Holding.
  if(connection.port!=='49152')await baselineFail('config','config-invalid','BROWSER_BASELINE_CONFIG_INVALID','connection-port-invalid');
  try{
   const leaseManifest=JSON.parse(await readFile(manifestPath,'utf8')) as {version:number;databases:Record<string,string>;slots:Array<{id:string;write:string;read:string;files:string;internal?:boolean}>};
   assertCohortManifest(leaseManifest);
   for(const [binding,value] of Object.entries(leaseManifest.databases)){const url=new URL(value);if(url.hostname!=='127.0.0.1'||url.port!=='49152'||url.username!=='erpx_test_admin'||url.pathname!==`/erpx_browser_${run}_${binding.toLowerCase()}`)throw new Error('lease');}
   const leaseAdmin=new Pool({connectionString:adminUrl,max:1});
   try{
    await assertAdmin(leaseAdmin);
    for(const name of [`erpx_browser_${run}_control_db`,`erpx_browser_${run}_h001_db`]){const owner=(await leaseAdmin.query('SELECT pg_get_userbyid(datdba) owner FROM pg_database WHERE datname=$1',[name])).rows[0];if(owner?.owner!=='erpx_test_admin')throw new Error('lease');}
   }finally{await leaseAdmin.end();}
  }catch{await baselineFail('config','config-invalid','BROWSER_BASELINE_CONFIG_INVALID','lease-config-invalid');}
  const posSystemActorSuffix=randomBytes(16).toString('hex');
  const posSystemActor={systemUserId:`pos-system-${posSystemActorSuffix}`,systemAssignmentId:`pos-system-assignment-${posSystemActorSuffix}`};
  try{
   const posSystemActorNow=Date.now();
   await env.CONTROL_DB.prepare(`INSERT INTO "user"(id,name,email,"emailVerified","createdAt","updatedAt") VALUES(?,'POS System Reconciliation',?,1,?,?)`).bind(posSystemActor.systemUserId,`${posSystemActor.systemUserId}@test.invalid`,posSystemActorNow,posSystemActorNow).run();
   await env.H001_DB.prepare(`INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','pos_reconciliation','POS Reconciliation',false,1,'active') ON CONFLICT (company_id,id) DO NOTHING`).run();
   await env.H001_DB.prepare(`INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','pos_reconciliation',1,'["pos.read"]','[]','["holding"]','system',?) ON CONFLICT (company_id,role_id,revision) DO NOTHING`).bind(posSystemActorNow).run();
   await env.H001_DB.prepare(`INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) VALUES('acme-co',?,?,'active','local',1)`).bind(posSystemActor.systemUserId,`local:${posSystemActor.systemUserId}`).run();
   await env.H001_DB.prepare(`INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES(?,?,'pos_reconciliation','["pos"]','acme-co',0,9999999999999,'holding')`).bind(posSystemActor.systemAssignmentId,posSystemActor.systemUserId).run();
   const verified=(await env.H001_DB.prepare(`SELECT a.role,a.modules_json,a.company_id,a.revoked_at,m.status AS member_status,iam_assignment_active(a.id,floor(extract(epoch from clock_timestamp())*1000)::bigint) AS active FROM assignments a JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id WHERE a.id=? AND a.user_id=?`).bind(posSystemActor.systemAssignmentId,posSystemActor.systemUserId).all<{role:string;modules_json:string;company_id:string;revoked_at:number|null;member_status:string;active:boolean}>()).results;
   const row=verified[0];
   if(verified.length!==1||row.role!=='pos_reconciliation'||row.modules_json!=='["pos"]'||row.company_id!=='acme-co'||row.revoked_at!==null||row.member_status!=='active'||row.active!==true)throw new Error('seed');
  }catch{await baselineFail('config','config-invalid','BROWSER_BASELINE_CONFIG_INVALID','pos-seed-invalid');}
  try{await stopSeedNativeChild();}catch{await baselineFail('config','config-invalid','BROWSER_BASELINE_CONFIG_INVALID','seed-native-stop-failed',seedNativeChild.exitCode);}
  seedNativeChild=spawnSeedNative(true);
  let frozenSeedNativeReady=false;
  for(let attempt=0;attempt<300&&!frozenSeedNativeReady;attempt++){if(seedNativeChild.exitCode!==null||seedNativeChild.signalCode!==null)break;try{const response=await fetch(`http://127.0.0.1:${seedNativePort}/api/health`,{redirect:'manual',signal:AbortSignal.timeout(2000)});void response;frozenSeedNativeReady=true;}catch{await new Promise(done=>setTimeout(done,100));}}
  if(!frozenSeedNativeReady)await baselineFail('config','config-invalid','BROWSER_BASELINE_CONFIG_INVALID','seed-native-not-ready',seedNativeChild.exitCode);
  const resultLog=await open(join(directory,'attachment-baseline.json'),'w',0o600),errorLog=await open(join(directory,'attachment-baseline-error.log'),'w',0o600);
  try{
   const reconciliation=Bun.spawn([process.execPath,'--env-file=/dev/null',join(root,'scripts/local/run-server-script.ts'),join(root,'scripts/local/reconcile-attachments.ts'),'--apply','--checksum','--scan','--final',`--holdings=${baselineHoldingIds.join(',')}`],{
    cwd:root,env:{...Object.fromEntries(Object.entries(process.env).filter(([name])=>!/^(?:ERPX_MINIO_|MINIO_)/.test(name))),...safeEnv(secret),ERPX_NATIVE_FILES_CONFIG:baselineFilesConfig,ERPX_ATTACHMENTS_V2:'false',ERPX_ATTACHMENT_UPLOAD_FREEZE:'true',ERPX_NATIVE_POS_OWNER_CONFIG:JSON.stringify({privateBaseUrl:seedBase,timeoutMs:10000,testReconciliation:{systemUserId:posSystemActor.systemUserId,systemAssignmentId:posSystemActor.systemAssignmentId,kinds:['pos_read_attachment_backfill_images','attach_stagebackfillspecializedattachmentseffect13_5']}})},stdout:resultLog.fd,stderr:errorLog.fd,
   });
   baselineChildExit=await reconciliation.exited;
  }catch{await baselineFail('spawn','spawn-failed','BROWSER_BASELINE_SPAWN_FAILED');}finally{await resultLog.close();await errorLog.close();}
  if(baselineChildExit!==0)await baselineFail('spawn','child-exit','BROWSER_BASELINE_RECONCILIATION_FAILED');
  let receipt:{gateReady?:unknown;sourceFingerprint?:unknown;results?:unknown}={};
  try{receipt=JSON.parse(await readFile(join(directory,'attachment-baseline.json'),'utf8')) as typeof receipt;}catch{await baselineFail('receipt','receipt-invalid','BROWSER_BASELINE_RECEIPT_UNPARSEABLE');}
  if(receipt.gateReady!==true||receipt.sourceFingerprint!==sourceFingerprint)await baselineFail('verify','gate-not-ready','BROWSER_BASELINE_ATTACHMENT_GATE_NOT_READY');
  let baselineResultIds:string[]=[];
  try{baselineResultIds=[...new Set((receipt.results as Array<{holdingId:string}>).map(result=>result.holdingId))].sort();}catch{await baselineFail('verify','scope-mismatch','BROWSER_BASELINE_RECONCILIATION_SCOPE_MISMATCH');}
  if(JSON.stringify(baselineResultIds)!==JSON.stringify([...baselineHoldingIds].sort()))await baselineFail('verify','scope-mismatch','BROWSER_BASELINE_RECONCILIATION_SCOPE_MISMATCH');
 }
 }finally{await closeRuntime();await stopSeedNative();}
 // Fixture diagnostics never become a runnable cohort or release evidence.
 // They exercise every native seed while implementation continues, avoiding
 // an expensive app copy and a misleading ready flag on changing source.
 if(diagnostic){state.ready=false;state.diagnostic=true;await writePrivate(statePath,state);console.log(JSON.stringify({run,origin,statePath,ready:false,diagnostic:true,nativeSeedsCompleted:true}));process.exit(0);}
 await mkdir(app,{recursive:true});for(const name of ['apps','modules','products','platform','public','scripts','fixtures','migrations/postgres','tests/support','tests/catalogue','tests/config','ops/macos/clamav','ops/macos/install-attachment-runtime.py','ops/macos/attachment-rollout.md','ops/macos/erpxctl.py','ops/macos/offsite.py','ops/macos/recovery_status.py','package.json','bun.lock','next.config.ts','tsconfig.json','tsconfig.base.json','next-env.d.ts','postcss.config.mjs','Cargo.toml','Cargo.lock','rust-toolchain.toml','LICENSE','NOTICE','docs/community/LICENSING.md','CONTRIBUTING.md','SECURITY.md','CODE_OF_CONDUCT.md','.github/SECURITY.md','.github/CODE_OF_CONDUCT.md','docs/community/GOVERNANCE.md','node_modules'])await copyWorkspaceSnapshot(join(root,name),join(app,name),path=>workspaceCopyInput(root,path));for(const name of ['LICENSING.md','GOVERNANCE.md'])if(existsSync(join(root,name)))await copyWorkspaceSnapshot(join(root,name),join(app,name),path=>workspaceCopyInput(root,path));
 await assertPreparationSource(root,app,sourceFingerprint);
 state.softwareVersion=`release-${sourceFingerprint}`;
 await writeFile(join(app,'platform/catalogue/src/release-artifact.json'),JSON.stringify({softwareVersion:state.softwareVersion})+'\n');
 if(pmsProviderFixtureEnabled){
  state.providerFixture=true;
  await writePrivate(join(directory,'provider-fixture.json'),{schemaVersion:1,keys:{},resources:{},requests:[]});
 }
 state.ready=true;await writePrivate(statePath,state);
 console.log(JSON.stringify({run,origin,statePath,credentialsPath:join(directory,'credentials.json'),guidePath:join(directory,'demo-guide.json'),...(!omitHospitalityFixture?{hospitalityGuidePath:join(directory,'hospitality-guide.json')}:{}),ready:true}));
}else if(mode==='start'){
 const state=JSON.parse(await readFile(statePath,'utf8')) as State;if(state.run!==run||state.prefix!==`erpx_browser_${run}`)throw new Error('BROWSER_STATE_MISMATCH');if((state.port??3102)!==port||state.origin!==origin)throw new Error('BROWSER_SIMULATION_PORT_MISMATCH');if(state.diagnostic||!state.ready||!existsSync(join(app,'package.json')))throw new Error('BROWSER_PREPARATION_INCOMPLETE');await freePort();const {secret}=JSON.parse(await readFile(join(directory,'runtime.json'),'utf8'));const environment:NodeJS.ProcessEnv={...safeEnv(secret),ERPX_REPOSITORY_ROOT:app};
 if(Boolean(state.productHosts)!==productHosts)throw Error('PRODUCT_HOST_MODE_CHANGED');
 if(Boolean(state.executiveWorkHosts)!==executiveWorkHosts)throw Error('EXECUTIVE_WORK_HOST_MODE_CHANGED');
 if(Boolean(state.formsHosts)!==formsHosts)throw Error('FORMS_HOST_MODE_CHANGED');
 if(formsHosts&&(productHosts||executiveWorkHosts||port!==3104||profile!=='engineering'||!process.env.ERPX_BROWSER_SIMULATION_RELEASE_DIR||!state.fixture?.engineeringWorkplacePlatform))throw Error('EXACT_FORMS_HOST_ENGINEERING_RELEASE_REQUIRED');
 if(productHosts){
  const armPath=resolve(process.env.ERPX_PRODUCT_HOST_PLAN!),raw=await readFile(armPath),arm=JSON.parse(raw.toString());
  if(!armPath.startsWith(join(root,'.scratch/dev/'))||await realpath(armPath)!==armPath||createHash('sha256').update(raw).digest('hex')!==process.env.ERPX_PRODUCT_HOST_PLAN_SHA256||arm.enabled!==true||arm.expiresAt<=Date.now()||arm.runtimeFingerprint!==state.sourceFingerprint||!process.env.ERPX_BROWSER_SIMULATION_RELEASE_DIR||arm.allowIsolatedNormalMfa!==true||arm.allowIsolatedNormalCommercial!==true)throw Error('CURRENT_PRODUCT_HOST_ARM_REQUIRED');
  Object.assign(environment,{ERPX_PRODUCT_ROUTING:'enabled',ERPX_PRODUCT_SSO:'enabled',ERPX_PRODUCT_ENVIRONMENT:'development',ERPX_CONSOLE_RETIRED:'enabled'});
  for(const owner of ['WORK','SUPPORT','SERVICE','POS','PMS','FINANCE','PEOPLE','COMMERCE','PROJECTS','ASSETS','LEARNING','MANUFACTURING','TALENT','LEGAL'])Object.assign(environment,{[`ERPX_${owner}_PACKAGE_ENFORCEMENT`]:'enforced'});
 }
 if(executiveWorkHosts){
  if(productHosts||profile!=='executive-work'||port!==3104||!process.env.ERPX_BROWSER_SIMULATION_RELEASE_DIR)throw Error('EXACT_EXECUTIVE_WORK_RELEASE_COHORT_REQUIRED');
  if(Object.keys(environment).some(name=>/^(?:ERPX_(?:COMMERCIAL|MFA|CONSOLE_RETIRED)|ERPX_[A-Z_]+_PACKAGE_ENFORCEMENT)$/.test(name)))throw Error('EXECUTIVE_WORK_FLAGS_MUST_REMAIN_UNSET');
  Object.assign(environment,{ERPX_PRODUCT_ROUTING:'enabled',ERPX_PRODUCT_SSO:'enabled',ERPX_PRODUCT_ENVIRONMENT:'development'});
 }
 if(formsHosts&&Object.keys(environment).some(name=>/^(?:ERPX_(?:COMMERCIAL|MFA|CONSOLE_RETIRED|PRODUCT_(?:ROUTING|SSO|ENVIRONMENT))|ERPX_[A-Z_]+_PACKAGE_ENFORCEMENT)$/.test(name)))throw Error('FORMS_HOST_INSTALLED_MODES_MUST_REMAIN_UNSET');
 assertCohortManifest(JSON.parse(await readFile(manifestPath,'utf8')));
 if(localAttachmentMode){
  const required=[...(environment.ERPX_CLAMAV_PROVIDER==="clamd"?[environment.ERPX_CLAMD_SOCKET]:[environment.ERPX_CLAMSCAN_BIN]),environment.ERPX_CLAMAV_DATABASE_DIR,environment.ERPX_HEIF_CONVERT,environment.ERPX_PDFTOPPM_BIN];
  if(required.some(value=>typeof value!=='string'||!existsSync(value)))throw new Error('LOCAL_ATTACHMENT_RUNTIME_FILES_MISSING');
  const {attachmentRuntimeReadiness}=await import("@erpx/files-server/public/attachments/readiness");
  const readiness=await attachmentRuntimeReadiness(environment);
  if(!readiness.ready)throw new Error(`LOCAL_ATTACHMENT_RUNTIME_NOT_READY:${readiness.scanner.error??readiness.preview.error??'UNKNOWN'}`);
 }
 let webEntrypoint=join(app,'node_modules/next/dist/bin/next'),jobsBundle=join(app,'.runtime/jobs/jobs.mjs');
 if(!workspaceApps&&!process.env.ERPX_BROWSER_SIMULATION_RELEASE_DIR)throw new Error('WORKSPACE_BROWSER_PROFILE_REQUIRED');
 let webArgs=[webEntrypoint,'dev',join(app,'apps/launcher'),...(useWebpack?['--webpack']:[]),'--hostname','127.0.0.1','-p',String(port)],workingDirectory=app;
 const suppliedRelease=process.env.ERPX_BROWSER_SIMULATION_RELEASE_DIR;
 if(Boolean(state.providerFixture)!==pmsProviderFixtureEnabled||pmsProviderFixtureEnabled&&!suppliedRelease)throw new Error('PMS_PROVIDER_FIXTURE_COMPILED_RELEASE_REQUIRED');
 if(workspaceApps){
  if(Boolean(state.workspaceConsoleRetired)!==workspaceConsoleRetired||Boolean(state.workspaceDom)!==workspaceDom||state.executionMode!=='development-smoke'||JSON.stringify(state.workspaceApps)!==JSON.stringify(workspaceApps)||(state.workspaceBundler??'webpack')!==workspaceBundler||state.release)throw new Error('WORKSPACE_BROWSER_STATE_APPS_CHANGED');
  const output=join(app,'.runtime/workspace-gateway');await mkdir(output,{recursive:true});
  const bundle=await Bun.build({entrypoints:[join(app,'scripts/testing/workspace-browser-runtime.ts')],outdir:output,target:'node',format:'esm',naming:'gateway.mjs',env:'disable'});
  if(!bundle.success)throw new Error('WORKSPACE_BROWSER_GATEWAY_BUILD_FAILED');
  webEntrypoint=join(output,'gateway.mjs');webArgs=[webEntrypoint];
 }
 if(suppliedRelease){
  if(port!==3104||!localJobsEnabled||!localAttachmentMode)throw new Error('RELEASE_VERIFICATION_REQUIRES_3104_SCANNER_AND_JOBS');
  const releaseRoot=await realpath(resolve(suppliedRelease)),allowedRoot=join(root,'.runtime/releases')+'/';
  if(!releaseRoot.startsWith(allowedRoot))throw new Error('LOCAL_RELEASE_DIRECTORY_REQUIRED');
  const release=JSON.parse(await readFile(join(releaseRoot,'release.json'),'utf8'));
  if(release.node!=='26.11.1'||release.sourceFingerprint!==state.sourceFingerprint||release.softwareVersion!==state.softwareVersion)
   throw new Error('BROWSER_RELEASE_SOURCE_MISMATCH');
  const manifestBytes=await readFile(join(releaseRoot,'release-files.json'));
  if(createHash('sha256').update(manifestBytes).digest('hex')!==release.fileManifestSha256)throw new Error('RELEASE_FILE_MANIFEST_MISMATCH');
  for(const [name,digest] of Object.entries(JSON.parse(manifestBytes.toString()) as Record<string,string>)){
   const path=resolve(releaseRoot,name);if(!path.startsWith(releaseRoot+'/')||createHash('sha256').update(await readFile(path)).digest('hex')!==digest)
    throw new Error('RELEASE_FILE_CHECKSUM_MISMATCH');
  }
  workingDirectory=join(directory,'release');await copyReleaseArtifact(releaseRoot,workingDirectory);
  // Current releases ship entry.mjs, which answers /api/ready from the native
  // operator readiness authority (preset origin below, or its own spawn).
  // Launching server.js directly would bypass it and 404 readiness, since no
  // Next /api/ready route remains. Pre-entry releases keep the server.js path.
  webEntrypoint=existsSync(join(workingDirectory,'entry.mjs'))?join(workingDirectory,'entry.mjs'):join(workingDirectory,'server.js');jobsBundle=join(workingDirectory,'tools/jobs.mjs');webArgs=[webEntrypoint];
  Object.assign(environment,{NODE_ENV:'production',PORT:String(port),HOSTNAME:'127.0.0.1',NEXT_DEPLOYMENT_ID:release.deploymentId});
  Object.assign(environment,{ERPX_ENGINEERING_VERIFICATION_RUN:run,ERPX_ENGINEERING_SOURCE_FINGERPRINT:state.sourceFingerprint});
  state.release={id:release.id,fileManifestSha256:release.fileManifestSha256};
  const {enrollEngineeringVerification}=await import("@erpx/platform-administration-server/public/engineering-verification");
  const urls=JSON.parse(await readFile(manifestPath,'utf8')).databases as Record<string,string>;
  const legal=state.fixture?.legal as {companies?:Record<string,{id:string}>}|undefined;
  const company=state.fixture?.companyId as string,hospitality=state.fixture?.hospitality as {companyId:string};
  const moneyPeople=state.fixture?.engineeringMoneyPeople as {companyIds:string[]}|undefined;
  const thaiPayroll=state.fixture?.engineeringThaiPayroll as {companyIds:string[]}|undefined;
  const financeClose=state.fixture?.engineeringFinanceClose as {companyIds:string[]}|undefined;
  const workplace=state.fixture?.engineeringWorkplacePlatform as {companyId:string;realmCompanyId:string}|undefined;
  const bookingFixture=profile==='booking'&&state.profile==='booking'&&state.fixture?.profile==='booking'&&state.fixture?.holdingSlug==='booking-test';
  const moduleCompanyIds=moduleBrowserReleaseVerificationCompanyIds(state.profile??'',state.fixture);
  const completeNormalAccountCohort=typeof company==='string'&&typeof hospitality?.companyId==='string'&&Boolean(moneyPeople?.companyIds.length)&&thaiPayroll?.companyIds.length===2&&financeClose?.companyIds.length===2&&Boolean(workplace?.companyId)&&Boolean(workplace?.realmCompanyId);
  if(!bookingFixture&&!completeNormalAccountCohort&&(!moduleCompanyIds||productHosts))throw new Error('COMPLETE_NORMAL_ACCOUNT_COHORT_REQUIRED');
  const enrollment={run,sourceFingerprint:release.sourceFingerprint,softwareVersion:release.softwareVersion,fileManifestSha256:release.fileManifestSha256};
  const first=new PostgresDatabase({connectionString:urls.H001_DB,max:1}),second=new PostgresDatabase({connectionString:urls.H002_DB,max:1}),third=new PostgresDatabase({connectionString:urls.H003_DB,max:1});
  const enrolledCompanyIds:Record<string,string[]>={};
  const offlineCompanyIds:Record<string,string[]>={};
  const reconcileHoldingIds=bookingFixture||(moduleCompanyIds&&!completeNormalAccountCohort)?['h001']:['h001','h002','h003'];
  try{
   let attestation;
   if(bookingFixture){
    // A public guest journey needs only its own isolated hotel. Never enroll
    // arbitrary IDs from metadata or reuse the broad normal-account cohort.
    const hotel=await first.prepare('SELECT id FROM pms_properties WHERE id=? AND company_id=?').bind(state.fixture!.propertyId,company).first();
    if(!hotel)throw new Error('EXACT_BOOKING_PROPERTY_REQUIRED');
    enrolledCompanyIds.h001=[company];
    attestation=await enrollEngineeringVerification(first,{...enrollment,companyIds:[company]});
   }else if(moduleCompanyIds&&!completeNormalAccountCohort){
    // General module suites exercise their exact native Company fixture. They
    // need the isolated compiled-runtime attestation, but must not inherit the
    // unrelated all-product engineering cohort or its Company grants.
    enrolledCompanyIds.h001=[...moduleCompanyIds];
    attestation=await enrollEngineeringVerification(first,{...enrollment,companyIds:moduleCompanyIds});
   }else{
    enrolledCompanyIds.h001=[company,...moneyPeople!.companyIds,...thaiPayroll!.companyIds,...financeClose!.companyIds,workplace!.companyId,...(legal?.companies?.A?[legal.companies.A.id]:[])];
    enrolledCompanyIds.h002=[hospitality.companyId,...(legal?.companies?.C?[legal.companies.C.id]:[])];
    enrolledCompanyIds.h003=[workplace!.realmCompanyId];
    attestation=await enrollEngineeringVerification(first,{...enrollment,companyIds:enrolledCompanyIds.h001,disabledCompanyIds:legal?.companies?.B?[legal.companies.B.id]:[]});
    await enrollEngineeringVerification(second,{...enrollment,companyIds:enrolledCompanyIds.h002});
    await enrollEngineeringVerification(third,{...enrollment,companyIds:enrolledCompanyIds.h003});
   }
   await writePrivate(join(directory,'engineering-attestation.json'),attestation);
   for(const [holdingId,db] of [['h001',first],['h002',second],['h003',third]] as const){
    if(!reconcileHoldingIds.includes(holdingId))continue;
    offlineCompanyIds[holdingId]=[...(enrolledCompanyIds[holdingId]??[])];
    const rows=(await db.prepare("SELECT id FROM organization_nodes WHERE kind='company' ORDER BY id").all<{id:string}>()).results;
    for(const row of rows)if(typeof row.id==='string'&&row.id&&!offlineCompanyIds[holdingId]!.includes(row.id))offlineCompanyIds[holdingId]!.push(row.id);
   }
  }finally{await first.close();await second.close();await third.close();}
  // Establish real scan, ownership, checksum and quota receipts before the
  // isolated gate is opened. No web/jobs process can upload during this pass.
  const offlineFilesConfig=validatedOfflineFilesConfig(environment.ERPX_NATIVE_FILES_CONFIG,offlineCompanyIds);
  const offlineHoldingIds=[...new Set((JSON.parse(offlineFilesConfig).holdings as Array<{holdingId:string}>).map(entry=>entry.holdingId))].sort();
  if(JSON.stringify(offlineHoldingIds)!==JSON.stringify([...reconcileHoldingIds].sort()))throw new Error('OFFLINE_FILES_SPAWN_SCOPE_MISMATCH');
  const reconcileLog=await open(join(directory,'attachment-final.json'),'w',0o600);
  const reconciliation=spawn(node,[join(workingDirectory,'tools/reconcile-attachments.mjs'),'--apply','--checksum','--scan','--final',`--holdings=${reconcileHoldingIds.join(',')}`],{
   cwd:workingDirectory,env:{...environment,ERPX_NATIVE_FILES_CONFIG:offlineFilesConfig,ERPX_ATTACHMENTS_V2:'false',ERPX_ATTACHMENT_UPLOAD_FREEZE:'true'},stdio:['ignore',reconcileLog.fd,reconcileLog.fd],
  });
  const reconciliationExit=await new Promise<number|null>((ok,no)=>{reconciliation.once('error',no);reconciliation.once('exit',ok);});
  await reconcileLog.close();
  if(reconciliationExit!==0)throw new Error('BROWSER_FINAL_ATTACHMENT_RECONCILIATION_FAILED');
  const receipt=JSON.parse(await readFile(join(directory,'attachment-final.json'),'utf8'));
  if(receipt.gateReady!==true)throw new Error('BROWSER_FINAL_ATTACHMENT_GATE_NOT_READY');
  const finalResultIds=[...new Set((receipt.results as Array<{holdingId:string}>).map(result=>result.holdingId))].sort();
  if(JSON.stringify(finalResultIds)!==JSON.stringify([...reconcileHoldingIds].sort()))throw new Error('OFFLINE_FILES_FINAL_SCOPE_MISMATCH');
 }
 if(localJobsEnabled&&!suppliedRelease){
  const outdir=join(app,'.runtime/jobs');await mkdir(outdir,{recursive:true});
  if(!state.sourceFingerprint||await runtimeSourceFingerprint(app)!==state.sourceFingerprint)throw new Error('BROWSER_WORKER_SOURCE_CHANGED');
  const bundle=await Bun.build({entrypoints:[join(app,'scripts/local/jobs.ts')],outdir,target:'node',format:'esm',conditions:['react-server'],external:['pg'],naming:'jobs.mjs',
   plugins:[{name:'next-server-navigation',setup(build){build.onResolve({filter:/^next\/navigation$/},()=>({path:join(app,'node_modules/next/dist/client/components/navigation.react-server.js')}));}}],
  });
  if(!bundle.success)throw new Error('BROWSER_SIMULATION_JOBS_BUILD_FAILED');
 }
 // The preload validates persisted release identity before either process executes.
 await writePrivate(statePath,state);
 if(pmsProviderFixtureEnabled)environment.NODE_OPTIONS+=` --import=${join(workingDirectory,'tools/pms-provider-fixture.mjs')}`;
 const spawnJobsWorker=async()=>{
  const jobsNativeBin=process.env.ERPX_BROWSER_NATIVE_ACCOUNT_BIN??process.env.ERPX_NATIVE_SERVER_BIN??join(root,'target/debug/erpx-server');
  if(!existsSync(jobsBundle)||!existsSync(jobsNativeBin))throw new Error('BROWSER_SIMULATION_JOBS_WORKER_REQUIRED');
  const jobsLog=await open(join(directory,'jobs.log'),'a',0o600);
  const worker=spawn(node,[jobsBundle],{cwd:workingDirectory,env:{...environment,ERPX_PROCESS_ROLE:'jobs',ERPX_DATABASE_MANIFEST:manifestPath,ERPX_NATIVE_SERVER_BIN:jobsNativeBin},detached:true,stdio:['ignore',jobsLog.fd,jobsLog.fd]});
  if(!worker.pid){await jobsLog.close();throw new Error('BROWSER_SIMULATION_JOBS_FAILED');}
  state.jobsPid=worker.pid;state.jobsStartedAt=Bun.spawnSync(['ps','-p',String(worker.pid),'-o','lstart=']).stdout.toString().trim();state.jobsPaused=false;state.jobsEntrypoint=jobsBundle;await writePrivate(statePath,state);worker.unref();await jobsLog.close();
 };
 if(process.env.ERPX_NATIVE_BROWSER_ACCOUNT==='1'){
  const templatePath=process.env.ERPX_NATIVE_BROWSER_ACCOUNT_TEMPLATE;
  if(!templatePath)throw new Error('BROWSER_NATIVE_ACCOUNT_TEMPLATE_REQUIRED');
  const template=JSON.parse(await readFile(templatePath,'utf8')),manifest=JSON.parse(await readFile(manifestPath,'utf8')),databases=manifest.databases;
  const servicePort=3300+(parseInt(run.slice(0,4),16)%100);
  template.listen=`127.0.0.1:${servicePort}`;
  const domNative=workspaceDom;
  template.accountHost=domNative?'account-dev-erpx.jesadakorn.com':'account.erpxbrowser.test:3102';
  template.holdings=[0,1,2].map((i:number)=>({...template.holdings[Math.min(i,template.holdings.length-1)],
   holdingId:`h00${i+1}`,slug:i===0?(domNative?'acme':'simulation'):i===1?'riverside-lantern':'erpx',
   host:i===0?(domNative?'acme.jesadakorn.com':'holding.erpxbrowser.test'):i===1?'holding2.erpxbrowser.test':'holding3.erpxbrowser.test',
   writeBinding:`H00${i+1}_DB`,readBinding:`H00${i+1}_READ_DB`,filesBinding:`H00${i+1}_FILES`,
   database:{url:databases[`H00${i+1}_DB`],browser:true},
   readDatabase:{url:databases[`H00${i+1}_READ_DB`],browser:true}}));
  template.control={url:databases.CONTROL_DB,browser:true};
  if(domNative)template.webBundleDir=await assertDomBundle();
  const domFixtureCompany=domNative?String(state.fixture?.companyId??''):'';if(domNative&&!/^[a-z0-9][a-z0-9_-]{0,127}$/.test(domFixtureCompany))throw new Error('DOM_FIXTURE_COMPANY_REQUIRED');
  const domExtensionField=process.env.ERPX_DOM_EXTENSION_FIELD??'shift.note';if(domNative&&!/^[a-z][a-z0-9_]*\.[a-z][a-z0-9_]*$/.test(domExtensionField))throw new Error('DOM_EXTENSION_FIELD_INVALID');
  template.financeJournalReads=[{holdingId:'h001',companyId:domNative?domFixtureCompany:'acme-co'}];template.posCompanies=domNative?[{holdingId:'h001',companyId:domFixtureCompany}]:[];template.crmCompanies=[];template.operationsCompanies=domNative?[{holdingId:'h001',companyId:domFixtureCompany}]:[];template.commerceCompanies=[];template.assetsCompanies=[];template.platformAdministrationCompanies=[];template.maintenanceCompanies=[];
  if(domNative)template.supplementaryMenuExtensionFields=[{holdingId:'h001',companyId:domFixtureCompany,extensionFields:[domExtensionField]}];
  template.fieldServiceReads=[{holdingId:'h001',companyId:'acme-co'}];
  // The native browser runtime requires exactly three declared Holdings. The
  // module profiles seed h001/h002; add the internal Executable realm binding
  // so the native startup check sees the same exact three.
  const boundControl=new PostgresDatabase({connectionString:databases.CONTROL_DB,max:1});
  try{await boundControl.prepare("INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES('h003','erpx','ERPX browser realm','H003_DB','H003_READ_DB','H003_FILES','active') ON CONFLICT(holding_id) DO UPDATE SET slug=excluded.slug,display_name=excluded.display_name,write_binding=excluded.write_binding,read_binding=excluded.read_binding,files_binding=excluded.files_binding,status='active'").run();}
  finally{await boundControl.close();}
  const account=domNative?{privateBaseUrl:`http://127.0.0.1:${servicePort}`,accountOrigin:'https://account-dev-erpx.jesadakorn.com',holdingOrigins:[...new Set(['https://acme.jesadakorn.com',...workspaceApps!.map(developmentHostOrigin)])],timeoutMs:5000}:{privateBaseUrl:`http://127.0.0.1:${servicePort}`,accountOrigin:'http://account.erpxbrowser.test:3102',holdingOrigins:['http://holding.erpxbrowser.test:3102'],timeoutMs:5000};
  const work=domNative?{privateBaseUrl:`http://127.0.0.1:${servicePort}`,timeoutMs:5000,holdings:[{origin:'https://acme.jesadakorn.com',holdingSlug:'acme',holdingId:'h001'}]}:{privateBaseUrl:`http://127.0.0.1:${servicePort}`,timeoutMs:5000,holdings:[{origin:'http://holding.erpxbrowser.test:3102',holdingSlug:'acme',holdingId:'h001'}]};
  Object.assign(environment,{NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE:'loopback',ERPX_NATIVE_ORIGIN_PROFILE:'loopback',ERPX_NATIVE_ACCOUNT_SESSION_CONFIG:JSON.stringify(account),ERPX_NATIVE_FIELD_SERVICE_WORKSPACE_CONFIG:JSON.stringify(work)});
  if(domNative){const expandedNativePaths=expandNativeApiPaths(loadNativeApiPaths(join(root,'scripts/local/native-api-paths.json')),[{hostname:'acme.jesadakorn.com',holdingSlug:'acme'}]);if(!expandedNativePaths.paths.includes('|POST|/api/v1/holdings/acme/agent/supplementary-menus/publish-initial')||!expandedNativePaths.paths.includes('|POST|/api/v1/holdings/acme/workspaces/'))throw new Error('DOM_NATIVE_PATHS_REQUIRED');Object.assign(environment,{ERPX_DEV_NATIVE_API:`http://127.0.0.1:${servicePort}/`,ERPX_HOLDING_ROUTING:'enabled',ERPX_NATIVE_ORIGIN_PROFILE:'public',NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE:'public',ERPX_DEV_NATIVE_PATHS:expandedNativePaths.paths,...(expandedNativePaths.rewrites?{ERPX_DEV_NATIVE_REWRITES:expandedNativePaths.rewrites}:{})});}
  const configPath=join(directory,'browser-native-account.json');await writePrivate(configPath,template);
  const controlDb=new PostgresDatabase({connectionString:databases.CONTROL_DB,max:1});
  try{
   const salt=randomBytes(16).toString('hex'),nativeHash=spawnSync('argon2',[salt,'-id','-t','3','-k','65536','-p','1','-e'],{input:'Mali-ERPX-2026!',encoding:'utf8'});
   if(nativeHash.status!==0||!nativeHash.stdout.trim().startsWith('$argon2id$'))throw new Error('BROWSER_NATIVE_PASSWORD_HASH_FAILED');
   await controlDb.prepare('UPDATE account SET password=? WHERE "userId" IN (SELECT id FROM "user" WHERE email=?)').bind(nativeHash.stdout.trim(),'mali@erpx.dev').run();
  }finally{await controlDb.close();}
  const readiness:{attempts:number;transport:number;timeout:number;http:number;unparseable:number;lastOutcome:string;lastStatus:number|null;firstResponseAttempt:number|null;lastResponseAttempt:number|null;pidAlive:boolean|null;nativeLogBytes:number|null;health:null|{status:string|null;schemaVersion:number|null;schemaMin:number|null;schemaMax:number|null;writesAllowed:boolean|null;migrationReady:boolean|null;pendingHoldings:number|null;billingReady:boolean|null;billingScanReady:boolean|null;billingReconciliationReady:boolean|null;jobsReady:boolean|null;jobsAttachmentReady:boolean|null;heartbeatPresent:boolean|null;scannerReady:boolean|null;previewReady:boolean|null}}={attempts:0,transport:0,timeout:0,http:0,unparseable:0,lastOutcome:'transport',lastStatus:null,firstResponseAttempt:null,lastResponseAttempt:null,pidAlive:null,nativeLogBytes:null,health:null};
  const safeInt=(value:unknown)=>typeof value==='number'&&Number.isSafeInteger(value)?value:null;
  const nativeLogPath=`/tmp/erpx-browser-native-${run}.log`;
  const nativeLog=await open(nativeLogPath,'a',0o600);
  const nativeBinary=process.env.ERPX_BROWSER_NATIVE_ACCOUNT_BIN??join(root,'target/debug/erpx-server');
 const native=spawn(nativeBinary,['private-api','--development-config',configPath],{cwd:root,env:{...(Object.fromEntries(Object.entries(process.env).filter(([name])=>!(/^(?:ERPX_MINIO_|MINIO_)/.test(name)||(!suppliedRelease&&/^(?:ERPX_NATIVE_BILLING_CONFIG|ERPX_NATIVE_BILLING_EVIDENCE_CONFIG|ERPX_BILLING_OWNER_WRITE_SYSTEM_SECRET|ERPX_BILLING_EVIDENCE_SYSTEM_SECRET)$/.test(name))))) as NodeJS.ProcessEnv),ERPX_DATABASE_MANIFEST:manifestPath,ERPX_DATA_DIR:directory,ERPX_BROWSER_SIMULATION_RUN_ID:run},detached:true,stdio:['ignore',nativeLog.fd,nativeLog.fd]});
  native.unref();await nativeLog.close();
  if(!native.pid)throw new Error('BROWSER_NATIVE_ACCOUNT_FAILED');
  state.nativeAccount={pid:native.pid,port:servicePort,bin:nativeBinary,authority:[account.accountOrigin,...account.holdingOrigins]};await writePrivate(statePath,state);
  if(localJobsEnabled)await spawnJobsWorker();
  let ready=false;
  const safeBool=(value:unknown)=>typeof value==='boolean'?value:null;
  for(let attempt=0;attempt<300;attempt++){
   readiness.attempts=attempt+1;
   try{
    const response=await fetch(`http://127.0.0.1:${servicePort}/api/health`,{signal:AbortSignal.timeout(2000)});
    readiness.lastOutcome='http';readiness.lastStatus=response.status;readiness.http++;readiness.firstResponseAttempt??=attempt+1;readiness.lastResponseAttempt=attempt+1;
    if(response.status===200){ready=true;break;}
    let parsed:any=null;
    try{parsed=JSON.parse(await response.text());}catch{readiness.unparseable++;readiness.lastOutcome='unparseable';}
    const jobs=parsed?.attachments?.jobs;
    readiness.health={status:parsed?.status==='ok'||parsed?.status==='degraded'?parsed.status:null,schemaVersion:safeInt(parsed?.client?.schemaVersion),schemaMin:safeInt(parsed?.client?.schemaMin),schemaMax:safeInt(parsed?.client?.schemaMax),writesAllowed:safeBool(parsed?.client?.writesAllowed),migrationReady:safeBool(parsed?.attachments?.migration?.ready),pendingHoldings:safeInt(parsed?.attachments?.migration?.pendingHoldings),billingReady:safeBool(parsed?.attachments?.billing?.ready),billingScanReady:safeBool(parsed?.attachments?.billing?.scanReady),billingReconciliationReady:safeBool(parsed?.attachments?.billing?.reconciliationReady),jobsReady:safeBool(jobs?.ready),jobsAttachmentReady:safeBool(jobs?.attachmentReady),heartbeatPresent:jobs&&typeof jobs==='object'?typeof jobs.heartbeatAt==='number':null,scannerReady:safeBool(parsed?.attachments?.scanner?.ready),previewReady:safeBool(parsed?.attachments?.preview?.ready)};
   }catch(error){
    if((error as {name?:unknown})?.name==='TimeoutError'||(error as {name?:unknown})?.name==='AbortError'){readiness.timeout++;readiness.lastOutcome='timeout';}else{readiness.transport++;readiness.lastOutcome='transport';}
   }
   await new Promise(resolve=>setTimeout(resolve,100));
  }
  if(!ready){
   try{process.kill(native.pid!,0);readiness.pidAlive=true;}catch{readiness.pidAlive=false;}
   try{readiness.nativeLogBytes=(await stat(nativeLogPath)).size;}catch{readiness.nativeLogBytes=null;}
   console.error(`BROWSER_NATIVE_READINESS_STATUS ${JSON.stringify(readiness)}`);
   try{await writePrivate(join(directory,'native-readiness.json'),readiness);}catch{}
   throw new Error('BROWSER_NATIVE_ACCOUNT_NOT_READY');
  }
  if(!workspaceApps){
   const output=join(workingDirectory,'.runtime/browser-sso-gateway');await mkdir(output,{recursive:true});
   const bundle=await Bun.build({entrypoints:[join(app,'scripts/local/browser-sso-gateway.ts')],outdir:output,target:'node',format:'esm',naming:'gateway.mjs',env:'disable'});
   if(!bundle.success)throw new Error('BROWSER_SSO_GATEWAY_BUILD_FAILED');
   webEntrypoint=join(output,'gateway.mjs');webArgs=[webEntrypoint,...webArgs];
  }
 }
  if(suppliedRelease){
  const readinessBin=join(workingDirectory,'tools/erpx-operator-readiness');
  if(existsSync(readinessBin)){
   const readinessLog=await open(join(directory,'readiness.log'),'a',0o600);
   const readiness=spawn(readinessBin,[],{cwd:workingDirectory,env:environment,detached:true,stdio:['ignore','pipe',readinessLog.fd]});
   if(!readiness.pid){await readinessLog.close();throw new Error('BROWSER_OPERATOR_READINESS_FAILED');}
   const readinessPid=readiness.pid;await readinessLog.close();
   try{
    const readinessOrigin=await new Promise<string>((resolve,reject)=>{
     const lines=createInterface({input:readiness.stdout!});
     let timer:ReturnType<typeof setTimeout>|undefined;let settled=false;
     const fail=(error:Error)=>{if(settled)return;settled=true;if(timer)clearTimeout(timer);reject(error);};
     timer=setTimeout(()=>fail(new Error('OPERATOR_READINESS_START_TIMEOUT')),5000);
     lines.once('line',line=>{const match=/^http:\/\/127\.0\.0\.1:([1-9]\d{0,4})$/.exec(line);if(match&&Number(match[1])>1023&&Number(match[1])<=65535){if(!settled){settled=true;if(timer)clearTimeout(timer);resolve(line);}}else fail(new Error('OPERATOR_READINESS_INVALID_ADDRESS'));});
     readiness.once('error',()=>fail(new Error('OPERATOR_READINESS_SPAWN_FAILED')));
     readiness.once('exit',()=>fail(new Error('OPERATOR_READINESS_EXITED')));
    });
    Object.assign(environment,{ERPX_OPERATOR_READINESS_ORIGIN:readinessOrigin});state.readinessPid=readinessPid;state.readinessEntrypoint=readinessBin;await writePrivate(statePath,state);readiness.unref();
   }catch(error){try{process.kill(-readinessPid,'SIGTERM');}catch{}throw error;}
  }
 }
  const log=await open(join(directory,'server.log'),'a',0o600);
 const child=spawn(node,webArgs,{cwd:workingDirectory,env:environment,detached:true,stdio:['ignore',log.fd,log.fd]});if(!child.pid)throw new Error('BROWSER_SERVER_FAILED');state.pid=child.pid;state.applicationPoolMax=Number(environment.ERPX_APP_PG_POOL_MAX??1);state.controlPoolMax=Number(environment.ERPX_CONTROL_PG_POOL_MAX??5);state.webEntrypoint=webEntrypoint;await writePrivate(statePath,state);child.unref();await log.close();
 if(localJobsEnabled&&!state.jobsPid)await spawnJobsWorker();
 console.log(JSON.stringify({run,pid:state.pid,...(state.jobsPid?{jobsPid:state.jobsPid}:{}),origin,runtime:workspaceApps?'workspace-development':suppliedRelease?'standalone-release':useWebpack?'webpack':'turbopack',softwareVersion:state.softwareVersion}));
}else if(mode==='pause-jobs'||mode==='resume-jobs'){
 const state=JSON.parse(await readFile(statePath,'utf8')) as State,workingDirectory=state.release?join(directory,'release'):app,entrypoint=state.release?join(workingDirectory,'tools/jobs.mjs'):join(app,'.runtime/jobs/jobs.mjs');
 if(Boolean(state.providerFixture)!==pmsProviderFixtureEnabled)throw new Error('PMS_PROVIDER_FIXTURE_RESTART_SETTING_CHANGED');
 if(!localJobsEnabled||!localAttachmentMode||state.run!==run||state.prefix!==`erpx_browser_${run}`||state.port!==port||state.origin!==origin||state.jobsEntrypoint!==entrypoint)throw new Error('EXACT_BROWSER_COHORT_JOBS_REQUIRED');
 const release=state.release?JSON.parse(await readFile(join(workingDirectory,'release.json'),'utf8')):undefined;
 if(release){if(port!==3104||release.sourceFingerprint!==state.sourceFingerprint||release.softwareVersion!==state.softwareVersion||release.fileManifestSha256!==state.release!.fileManifestSha256||createHash('sha256').update(await readFile(join(workingDirectory,'release-files.json'))).digest('hex')!==release.fileManifestSha256)throw new Error('COHORT_JOBS_RELEASE_MISMATCH');}
 else if(await runtimeSourceFingerprint(app)!==state.sourceFingerprint)throw new Error('BROWSER_WORKER_SOURCE_CHANGED');
 const releaseManifestSha256=release?.fileManifestSha256??null,scope=release?'isolated-engineering':'isolated-browser';
 const manifest=JSON.parse(await readFile(manifestPath,'utf8'));
 assertCohortManifest(manifest);
 const receiptPath=join(directory,'jobs-pause.json');
 if(mode==='pause-jobs'){
  if(state.jobsPaused&&!state.jobsPid){console.log(JSON.stringify({run,jobsPaused:true,replayed:true}));process.exit(0);}
  const pid=state.jobsPid;if(!pid||!state.jobsStartedAt)throw new Error('EXACT_COHORT_JOB_PID_REQUIRED');
  const command=Bun.spawnSync(['ps','-p',String(pid),'-o','command=']).stdout.toString().trim();
  const startedAt=Bun.spawnSync(['ps','-p',String(pid),'-o','lstart=']).stdout.toString().trim();
  const actualCwd=Bun.spawnSync(['lsof','-a','-p',String(pid),'-d','cwd','-Fn']).stdout.toString().split('\n').find(line=>line.startsWith('n'))?.slice(1);
  if(!command.includes(entrypoint)||startedAt!==state.jobsStartedAt||actualCwd!==workingDirectory)throw new Error('COHORT_JOB_PROCESS_IDENTITY_CHANGED');
  process.kill(-pid,'SIGTERM');
  const deadline=Date.now()+5_000;while(Date.now()<deadline&&Bun.spawnSync(['ps','-p',String(pid),'-o','pid=']).stdout.toString().trim())await Bun.sleep(100);
  if(Bun.spawnSync(['ps','-p',String(pid),'-o','pid=']).stdout.toString().trim())process.kill(-pid,'SIGKILL');
  const stoppedDeadline=Date.now()+5_000;while(Date.now()<stoppedDeadline&&Bun.spawnSync(['ps','-p',String(pid),'-o','pid=']).stdout.toString().trim())await Bun.sleep(100);
  if(Bun.spawnSync(['ps','-p',String(pid),'-o','pid=']).stdout.toString().trim())throw new Error('COHORT_JOB_DID_NOT_STOP');
  await writePrivate(receiptPath,{scope,run,sourceFingerprint:state.sourceFingerprint,softwareVersion:state.softwareVersion,releaseManifestSha256,jobsPid:pid,jobsStartedAt:startedAt,entrypoint,cwd:actualCwd,stopped:true,pausedAt:new Date().toISOString()});
  state.jobsPid=null;state.jobsPaused=true;await writePrivate(statePath,state);console.log(JSON.stringify({run,jobsPaused:true,stoppedPid:pid}));
 }else{
  if(!state.jobsPaused||state.jobsPid)throw new Error('COHORT_JOBS_ALREADY_RUNNING');
  const pause=JSON.parse(await readFile(receiptPath,'utf8'));if(!pause.stopped||pause.scope!==scope||pause.run!==run||pause.sourceFingerprint!==state.sourceFingerprint||pause.softwareVersion!==state.softwareVersion||pause.entrypoint!==entrypoint||pause.cwd!==workingDirectory||pause.releaseManifestSha256!==releaseManifestSha256)throw new Error('COHORT_JOBS_PAUSE_RECEIPT_REQUIRED');
  const {secret}=JSON.parse(await readFile(join(directory,'runtime.json'),'utf8'));
  const environment:NodeJS.ProcessEnv={...safeEnv(secret),ERPX_REPOSITORY_ROOT:workingDirectory,ERPX_RESOURCE_ROOT:workingDirectory,...(release?{NODE_ENV:'production',PORT:String(port),HOSTNAME:'127.0.0.1',NEXT_DEPLOYMENT_ID:release.deploymentId,ERPX_ENGINEERING_VERIFICATION_RUN:run,ERPX_ENGINEERING_SOURCE_FINGERPRINT:state.sourceFingerprint}:{}),ERPX_PROCESS_ROLE:'jobs',ERPX_DATABASE_MANIFEST:manifestPath};
  if(pmsProviderFixtureEnabled)environment.NODE_OPTIONS+=` --import=${join(workingDirectory,'tools/pms-provider-fixture.mjs')}`;
  const log=await open(join(directory,'jobs.log'),'a',0o600),worker=spawn(node,[entrypoint],{cwd:workingDirectory,env:environment,detached:true,stdio:['ignore',log.fd,log.fd]});
  if(!worker.pid){await log.close();throw new Error('COHORT_JOBS_RESTART_FAILED');}
  state.jobsPid=worker.pid;state.jobsStartedAt=Bun.spawnSync(['ps','-p',String(worker.pid),'-o','lstart=']).stdout.toString().trim();state.jobsPaused=false;await writePrivate(statePath,state);worker.unref();await log.close();
  await writePrivate(join(directory,'jobs-resume.json'),{scope,run,sourceFingerprint:state.sourceFingerprint,softwareVersion:state.softwareVersion,releaseManifestSha256,jobsPid:state.jobsPid,jobsStartedAt:state.jobsStartedAt,resumedAt:new Date().toISOString()});
  console.log(JSON.stringify({run,jobsPaused:false,jobsPid:state.jobsPid}));
 }
}else if(mode==='destroy'){
 const state=JSON.parse(await readFile(statePath,'utf8')) as State;if(state.run!==run||state.prefix!==`erpx_browser_${run}`)throw new Error('BROWSER_STATE_MISMATCH');if((state.port??3102)!==port||state.origin!==origin)throw new Error('BROWSER_SIMULATION_PORT_MISMATCH');
 if(existsSync(manifestPath))assertCohortManifest(JSON.parse(await readFile(manifestPath,'utf8')));
 let stopped=false;
 if(state.nativeAccount){
  const {pid,port:nativePort}=state.nativeAccount;
  const command=Bun.spawnSync(['ps','-p',String(pid),'-o','command=']).stdout.toString();
  if(command.trim()){
   const actualCwd=Bun.spawnSync(['lsof','-a','-p',String(pid),'-d','cwd','-Fn']).stdout.toString().split('\n').find(line=>line.startsWith('n'))?.slice(1);
   const listening=Bun.spawnSync(['lsof','-nP','-a','-p',String(pid),'-iTCP:'+nativePort,'-sTCP:LISTEN','-Fn']).stdout.toString();
   if(!command.includes(state.nativeAccount.bin)||!command.includes('private-api')||actualCwd!==root||!listening.includes('n127.0.0.1:'+nativePort))throw new Error('BROWSER_NATIVE_ACCOUNT_IDENTITY_CHANGED');
   process.kill(pid,'SIGTERM');stopped=true;
  }
  delete state.nativeAccount;
 }
 const webMarker=state.webEntrypoint??join(app,'node_modules/next/dist/bin/next'),jobsMarker=state.jobsEntrypoint??join(app,'.runtime/jobs/jobs.mjs');
 if(![join(app,'node_modules/next/dist/bin/next'),join(directory,'release/server.js'),join(directory,'release/entry.mjs'),
   ...(!state.workspaceApps?[join(state.release?join(directory,'release'):app,'.runtime/browser-sso-gateway/gateway.mjs')]:[]),
   ...(state.workspaceApps&&state.executionMode==='development-smoke'&&!state.release?[join(app,'.runtime/workspace-gateway/gateway.mjs')]:[])].includes(webMarker)||
   ![join(app,'.runtime/jobs/jobs.mjs'),join(directory,'release/tools/jobs.mjs')].includes(jobsMarker))throw new Error('BROWSER_ENTRYPOINT_MISMATCH');
 for(const [key,pid,marker,group] of [['pid',state.pid,webMarker,!state.workspaceApps],['jobsPid',state.jobsPid,jobsMarker,true],['readinessPid',state.readinessPid,state.readinessEntrypoint??join(directory,'release/tools/erpx-operator-readiness'),true]] as const){
  if(!pid)continue;
  const command=Bun.spawnSync(['ps','-p',String(pid),'-o','command=']).stdout.toString();
  if(command.trim()){
   const expectedCwd=marker.startsWith(join(directory,'release')+'/')?join(directory,'release'):app;
   const actualCwd=Bun.spawnSync(['lsof','-a','-p',String(pid),'-d','cwd','-Fn']).stdout.toString().split('\n').find(line=>line.startsWith('n'))?.slice(1);
   const ownedNextTitle=key==='pid'&&/^next-server(?:\s|$)/.test(command.trim())&&actualCwd===expectedCwd;
   if(!(command.includes(marker)||ownedNextTitle)||actualCwd!==expectedCwd)throw new Error(key==='pid'?'BROWSER_PROCESS_IDENTITY_CHANGED':key==='readinessPid'?'BROWSER_READINESS_IDENTITY_CHANGED':'BROWSER_JOBS_IDENTITY_CHANGED');
   process.kill(group?-pid:pid,'SIGTERM');stopped=true;if(state.workspaceApps)continue;
  }
  delete state[key];
 }
 if(stopped){console.log('Stopped only the owned browser simulation and worker process groups. Run destroy again after they exit.');await writePrivate(statePath,state);process.exit(0);}
 await freePort();const admin=new Pool({connectionString:adminUrl,max:1});try{await assertAdmin(admin);for(const binding of Object.keys(tracks)){const name=`${state.prefix}_${binding.toLowerCase()}`,owner=(await admin.query('SELECT pg_get_userbyid(datdba) owner FROM pg_database WHERE datname=$1',[name])).rows[0];if(!owner)continue;if(owner.owner!=='erpx_test_admin')throw new Error('BROWSER_DATABASE_OWNER_CHANGED');await admin.query(`DROP DATABASE "${name}"`);}}finally{await admin.end();}
 // Keep evidence/credentials private until the owned data has been dropped, then remove this exact run only.
 await reportPreservedBaselineFailure(directory);await rm(directory,{recursive:true,force:false});console.log(JSON.stringify({run,destroyed:true}));
}else throw new Error('Use prepare, start <run-id>, pause-jobs <run-id>, resume-jobs <run-id>, or destroy <run-id>.');
