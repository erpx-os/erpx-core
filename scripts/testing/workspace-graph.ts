import { createHash } from "node:crypto";
import { existsSync, lstatSync, readFileSync, readlinkSync, readdirSync } from "node:fs";
import { resolve, posix } from "node:path";
import { execFileSync } from "node:child_process";
import { parseWorkspaceSource, type WorkspaceSource } from "./workspace-imports";
import { ownerWorkspaceDirectories, ownerWorkspacePath } from "../local/workspace-paths";
import { workspaceSourceCache } from "./workspace-source-cache";
import { appDefinitions, appDefinition } from "@erpx/platform-contracts/apps";
import { verificationSources, resolveImport, type Suite, repositoryRoot } from "./catalogue";
import { cargoRootInputs, cargoVerificationEdges, cargoResourceRoots, cargoResourcePath, isCargoInput } from './cargo';

export type WorkspaceGraph = { retirementPresence?: ReadonlySet<string>; appDirectories?: Map<string,string>; sourceCache?: {hits:number;misses:number;persisted:boolean;loaded:boolean}; runtimeImports: Map<string, Set<string>>; files: Map<string, string>; imports: Map<string, Set<string>>; reverse: Map<string, Set<string>>; apps: Map<string, Set<string>> };
// Exact filenames of the reviewed historical documentation cleanup. Only their
// presence is observed; private contents never enter the graph or source cache.
const retiredDocumentationPaths = new Set([
  ...Array.from({length:10}, (_, index) => `.scratch/docs-seamless/issues/${String(index+1).padStart(2,"0")}-${["inventory-contradiction-matrix","canonical-glossary-home","adr-authority-nextjs-era","plan-lineage-normalization","audits-prune-policy","docs-contracts-schema-role","top-level-entry-coherence","seamless-navigation-prototype","designed-skills-dedup","nextjs-ci-traceability"][index]}.md`),
  ".scratch/docs-seamless/map.md", ".scratch/docs-seamless/prototype/TOC-seamless.md", "audits/.gitkeep",
]);
function workingRetirementPresence(root:string):Set<string>{
  const present=new Set<string>();
  for(const file of retiredDocumentationPaths){
    try{lstatSync(resolve(root,file));present.add(file);}catch(error){if((error as NodeJS.ErrnoException).code!=="ENOENT")throw error;}
  }
  return present;
}
const resourcePrefix = 'resource-input:';
export function workspaceInputFile(file: string) { return file.startsWith(resourcePrefix) ? file.slice(resourcePrefix.length) : file; }
const sourceExtension = /\.(?:[cm]?[jt]sx?|rs|json|css|mjs|md|mdx|yml|yaml|py|sh|plist|toml|html|sql)$/;
const workspaceDirectories = ["apps", ...ownerWorkspaceDirectories, "src", "scripts", "tests", "fixtures", "public", "docs", ".github", "ops", "migrations", "contracts"];
const rootInputs = new Set(["next.config.ts", "tsconfig.base.json", "tsconfig.json", "postcss.config.mjs", "package.json", "bun.lock", ".env.example", "eslint.config.mjs", "README.md", "AGENTS.md", "CONTEXT.md", "docs/contracts/policy.md", "docs/community/LICENSING.md", "docs/community/GOVERNANCE.md", ".github/SECURITY.md", ".github/CODE_OF_CONDUCT.md", "CONTRACT_POLICY.md", "LICENSE", "NOTICE", "LICENSING.md", "CONTRIBUTING.md", "SECURITY.md", "CODE_OF_CONDUCT.md", "GOVERNANCE.md", ".bun-version", ".node-version", "bunfig.toml", "turbo.json", ".gitignore", ".gitattributes", ...cargoRootInputs]);
// Next metadata and app public assets are inputs even when no JS imports them.
// A public symlink is inventoried as its target text; never traverse its target.
const appResource = /^apps\/[^/]+\/(?:public(?:\/|$)|src\/app\/(?:[^/]+\/)*(?:favicon\.ico|(?:icon|apple-icon|opengraph-image|twitter-image)\d*\.(?:ico|jpe?g|png|svg|gif)|robots\.txt|sitemap\.xml|manifest\.webmanifest)$)/;
const sharedRouteResource = /^(?:packages|platform)\/workplace\/src\/routes\/(?:favicon\.ico|(?:icon|apple-icon|opengraph-image|twitter-image)\d*\.(?:ico|jpe?g|png|svg|gif))$/;
function resourceMember(file:string,roots:readonly string[]){return roots.some(root=>file===root||file.startsWith(root+'/'));}
function declaredCargoResource(file:string,roots:readonly string[]){return cargoResourcePath(file)&&resourceMember(file,roots);}
// `target` is also a real business route name. Only actual Cargo output trees
// or private subtrees of newly admitted resources are excluded for that name.
function privateWorkspacePath(file:string){return file.split('/').some(part=>/^\.env(?:\.|$)/.test(part)||['.git','.scratch','.runtime','node_modules','.next','.build','.cache','.turbo'].includes(part))||/^(?:packages\/server-[^/]+|src\/composition|platform\/(?:composition|(?:shared|runtime)\/server)|modules\/[^/]+\/server)\/target(?:\/|$)/.test(file);}
function workspacePath(file: string,roots:readonly string[]=[]) {
  return rootInputs.has(file) || !privateWorkspacePath(file) && (!resourceMember(file,roots)||cargoResourcePath(file)) && workspaceDirectories.some(directory => file.startsWith(directory + '/')) &&
    (sourceExtension.test(file) || /(?:^|[/.])Dockerfile$/.test(file) || sharedRouteResource.test(file) || isCargoInput(file) || file === '.github/CODEOWNERS' || /^(?:public|docs|fixtures)\//.test(file) || appResource.test(file)||declaredCargoResource(file,roots));
}
function resourceInput(file: string) {
  return /^(?:public|docs|\.github|ops|migrations)\//.test(file) || appResource.test(file) || sharedRouteResource.test(file) ||
    file === '.env.example' || file === 'LICENSE' || file === 'NOTICE' || /^[A-Z][A-Z_.-]*\.md$/.test(file);
}
function graphContent(file: string, bytes: Buffer, symlink = false,declared=false) {
  return resourceInput(file) || symlink || declared && !sourceExtension.test(file) && !isCargoInput(file)
    ? (symlink ? 'symlink-sha256:' : 'resource-sha256:') + createHash('sha256').update(bytes).digest('hex')
    : bytes.toString('utf8');
}
const ignored = new Set(["node_modules", ".next", ".build", ".cache", ".turbo"]);
function workspaceSourceInventory(root:string){
  function visit(directory: string): string[] {
    if (!existsSync(resolve(root, directory))) return [];
    return readdirSync(resolve(root, directory), { withFileTypes: true }).flatMap(entry => {
      const file = `${directory}/${entry.name}`;
      if (privateWorkspacePath(file) || entry.isDirectory() && entry.name === 'target' && existsSync(resolve(root,directory,'Cargo.toml'))) return [];
      return entry.isDirectory() && !ignored.has(entry.name) && !entry.name.startsWith(".next-") ? visit(file)
        : (entry.isFile() || entry.isSymbolicLink()) && !["next-env.d.ts", "next.config.compiled.js"].includes(entry.name) ? [file] : [];
    });
  }
  const candidates=[...workspaceDirectories.flatMap(visit), ...[...rootInputs].filter(file => existsSync(resolve(root, file)))];
  const manifests=new Map(candidates.filter(file=>file.endsWith('/Cargo.toml')&&workspacePath(file)&&!lstatSync(resolve(root,file)).isSymbolicLink()).map(file=>[file,readFileSync(resolve(root,file),'utf8')]));
  const roots=[...cargoResourceRoots(manifests).values()].flat();
  return {roots,paths:candidates.filter(file=>workspacePath(file,roots)&&(!lstatSync(resolve(root,file)).isSymbolicLink()||appResource.test(file)||sharedRouteResource.test(file)||declaredCargoResource(file,roots))).sort()};
}
export function workspaceSourcePaths(root = repositoryRoot): string[] {return workspaceSourceInventory(root).paths;}
export function createWorkspaceGraph(files: Map<string, string>, parseSource: (file:string,source:string)=>WorkspaceSource = parseWorkspaceSource, options:{excludeStyleSources?:boolean;runtimeOnly?:boolean}={}): WorkspaceGraph {
  files = new Map(files);
  const names = new Set(files.keys()), imports = new Map<string, Set<string>>(), reverse = new Map<string, Set<string>>();
  const parsed=new Map<string,WorkspaceSource>();
  const resources=new Map<string,Set<string>>();
  const manifests=new Map<string,{directory:string;exports?:Record<string,string>}>();
  // Historical revisions may place a stable app package in a different folder.
  const appDirectories=new Map<string,string>();
  for(const [file,text] of files){
    const directory=/^(apps\/[^/]+)\/package\.json$/.exec(file)?.[1];
    if(!directory)continue;
    const name=JSON.parse(text).name;
    if(typeof name!=='string')continue;
    if(appDirectories.has(name))throw new Error(`WORKSPACE_APP_IDENTITY_DUPLICATE:${name}`);
    appDirectories.set(name,directory);
  }
  for (const [file, text] of files) {
    const directory = ownerWorkspacePath(file);
    if (!directory || file !== directory + "/package.json") continue;
    const manifest = JSON.parse(text);
    manifests.set(manifest.name.slice("@erpx/".length), { directory, exports: manifest.exports });
  }
  const directories = new Map<string, string[]>();
  for (const file of names) {
    const parts = file.split("/");
    for (let length = 1; length < parts.length; length++) {
      const directory = parts.slice(0, length).join("/"), entries = directories.get(directory) ?? [];
      entries.push(file); directories.set(directory, entries);
    }
  }
  for (const [file, text] of [...files]) {
    const dependencies = new Set<string>();
    const reads=new Set<string>();resources.set(file,reads);
    const syntax=/\.[cm]?[jt]sx?$/.test(file)&&!(options.runtimeOnly&&file.startsWith('tests/'))?parseSource(file,text):undefined;
    if(syntax)parsed.set(file,syntax);
    const styleImports = file.endsWith('.css') ? [...text.matchAll(/@(?:import|reference)\s+["']([^"']+)["']/g)].map(match => match[1]) : [];
    for (const specifier of syntax ? syntax.modules.map(item=>item.specifier) : styleImports) {
      let target = resolveImport(file, specifier, names);
      if (specifier.startsWith("@erpx/")) {
        const [, owner, ...subpath] = specifier.split("/");
        const manifest = manifests.get(owner);
        if (manifest) {
          const exported = manifest.exports?.[subpath.length ? `./${subpath.join("/")}` : "."];
          if (typeof exported !== "string" || !exported.startsWith("./src/") || exported.split("/").includes(".."))
            throw new Error(`WORKSPACE_EXPORT_UNDECLARED:${file}:${specifier}`);
          target = manifest.directory + "/" + exported.slice(2);
          if (!names.has(target)) throw new Error(`WORKSPACE_EXPORT_UNRESOLVED:${file}:${specifier}`);
        }
      }
      if (target) {
        const sourceApp = /^apps\/([^/]+)\//.exec(file)?.[1];
        const targetApp = /^apps\/([^/]+)\//.exec(target)?.[1];
        if (targetApp && (sourceApp && sourceApp !== targetApp || ownerWorkspacePath(file)))
          throw new Error(`WORKSPACE_APP_IMPORT_FORBIDDEN:${file}:${target}`);
        dependencies.add(target);
      }
      else if (specifier.startsWith("@erpx/")) throw new Error(`WORKSPACE_EXPORT_UNRESOLVED:${file}:${specifier}`);
      else if (specifier.startsWith(".") || specifier.startsWith("@/")) throw new Error(`WORKSPACE_IMPORT_UNRESOLVED:${file}:${specifier}`);
    }
    if (file.endsWith('.css')&&!options.excludeStyleSources) for (const match of text.matchAll(/@source\s+["']([^"']+)["']/g)) {
      const path = posix.normalize(posix.join(posix.dirname(file), match[1])).replace(/\/$/, "");
      const sources = names.has(path) ? [path] : directories.get(path) ?? [];
      if (!sources.length) throw new Error(`WORKSPACE_STYLE_SOURCE_UNRESOLVED:${file}:${match[1]}`);
      for (const source of sources) {
        // Tailwind scans text. It does not execute that file's JavaScript
        // imports, so use a leaf input instead of expanding the server graph.
        if (!/\.[cm]?[jt]sx?$|\.html?$/.test(source)) continue;
        const sourceApp = /^apps\/([^/]+)\//.exec(file)?.[1], targetApp = /^apps\/([^/]+)\//.exec(source)?.[1];
        if (targetApp && (sourceApp && sourceApp !== targetApp || ownerWorkspacePath(file))) throw new Error(`WORKSPACE_APP_IMPORT_FORBIDDEN:${file}:${source}`);
        const resource = resourcePrefix + source;
        files.set(resource, createHash('sha256').update(files.get(source)!).digest('hex'));
        imports.set(resource, new Set());
        dependencies.add(resource);
        reads.add(resource);
        const readers = reverse.get(source) ?? new Set<string>(); readers.add(resource); reverse.set(source, readers);
      }
    }
    // Resolve resource syntax against today's file inventory, never cached targets.
    if(syntax){
      for(const literal of syntax.strings)if(names.has(literal))reads.add(literal);
      for(const path of syntax.paths){if(names.has(path))reads.add(path);else for(const candidate of directories.get(path)??[])reads.add(candidate);}
      for(const url of syntax.urls){const target=resolveImport(file,url,names);if(target)reads.add(target);}
      for(const target of reads)dependencies.add(target);
    }
    imports.set(file, dependencies);
    for (const target of dependencies) { const users = reverse.get(target) ?? new Set<string>(); users.add(file); reverse.set(target, users); }
  }
  for (const [file, dependencies] of cargoVerificationEdges(files)) {
    const existing = imports.get(file) ?? new Set<string>();
    for (const dependency of dependencies) {
      existing.add(dependency);
      const users = reverse.get(dependency) ?? new Set<string>(); users.add(file); reverse.set(dependency, users);
    }
    imports.set(file, existing);
  }
  const runtimeImports = new Map<string, Set<string>>();
  const executableImports = new Map<string, Set<string>>();
  for (const [file, dependencies] of imports) {
    if (isCargoInput(file)) { runtimeImports.set(file, new Set()); continue; }
    const runtime = new Set(dependencies);
    const syntax=parsed.get(file);
    if(syntax){
      const executable=new Map<string,boolean>();
      for(const {specifier,runtime:value} of syntax.modules){
        let target=resolveImport(file,specifier,names);
        if(specifier.startsWith('@erpx/')){const [,owner,...subpath]=specifier.split('/'),manifest=manifests.get(owner),exported=manifest?.exports?.[subpath.length?`./${subpath.join('/')}`:'.'];if(typeof exported==='string')target=manifest!.directory+"/"+exported.slice(2);}
        if(target)executable.set(target,executable.get(target)===true||value);
      }
      executableImports.set(file,new Set([...executable].filter(([,value])=>value).map(([target])=>target)));
      for(const [target,value]of executable)if(!value&&!resources.get(file)?.has(target))runtime.delete(target);
    }
    runtimeImports.set(file, runtime);
  }
  if(options.runtimeOnly){
    // Compile/style derivation does not validate independent test entrypoints.
    // Their source bytes and Cargo verification edges remain fingerprinted;
    // a product importing test code still fails instead of hiding its imports.
    const entries=[...names].filter(file=>/^apps\/[^/]+\/src\//.test(file));
    for(const file of dependencyClosure({imports:executableImports},entries))if(file.startsWith('tests/'))throw new Error(`WORKSPACE_RUNTIME_TEST_IMPORT_FORBIDDEN:${file}`);
  }
  const graph: WorkspaceGraph = { files, imports, runtimeImports, reverse, appDirectories, apps: new Map() };
  for (const app of appDefinitions) {
    const directory=appDirectories.get(app.package)??app.directory;
    const entries = [...names].filter(file => file.startsWith(`${directory}/src/`) || file === `${directory}/public` || file.startsWith(`${directory}/public/`) || file === `${directory}/next.config.mjs` || file === `${directory}/package.json`);
    graph.apps.set(app.id, dependencyClosure(graph, entries));
  }
  return graph;
}
function graphWithSourceCache(files:Map<string,string>,root:string,cacheRoot=root,excludeStyleSources=false,runtimeOnly=false):WorkspaceGraph{
  const cache=workspaceSourceCache(root,cacheRoot);
  try{const graph=createWorkspaceGraph(files,cache.parse,{excludeStyleSources,runtimeOnly});cache.flush();graph.sourceCache={...cache.stats};return graph;}catch(error){cache.flush();throw error;}
}
export function loadWorkspaceGraph(root = repositoryRoot, options:{cacheRoot?:string;excludeStyleSources?:boolean;runtimeOnly?:boolean}={}): WorkspaceGraph {
  const inventory=workspaceSourceInventory(root);
  const graph = graphWithSourceCache(new Map(inventory.paths.map(file => {
    const path = resolve(root, file), symlink = lstatSync(path).isSymbolicLink();
    return [file, graphContent(file, symlink ? Buffer.from(readlinkSync(path)) : readFileSync(path), symlink,!workspacePath(file)&&declaredCargoResource(file,inventory.roots))];
  })),root,options.cacheRoot,options.excludeStyleSources,options.runtimeOnly);
  graph.retirementPresence=workingRetirementPresence(root);
  return graph;
}

export function dependencyClosure(graph: Pick<WorkspaceGraph, "imports">, entries: Iterable<string>): Set<string> {
  const seen = new Set<string>(), pending = [...entries];
  for (const file of pending) { if (seen.has(file)) continue; seen.add(file); for (const dependency of graph.imports.get(file) ?? []) if (!seen.has(dependency)) pending.push(dependency); }
  return seen;
}
export function sourceUsers(graph: WorkspaceGraph, changed: Iterable<string>): Set<string> {
  const users = new Set<string>(), pending = [...changed];
  for (const file of pending) { if (users.has(file)) continue; users.add(file); for (const user of graph.reverse.get(file) ?? []) if (!users.has(user)) pending.push(user); }
  return users;
}
export function changedWorkspaceFiles(root = repositoryRoot, base = "HEAD", head?: string): string[] {
  const git = (args: string[]) => execFileSync("git", args, { cwd: root, encoding: "utf8", maxBuffer:64*1024*1024 }).split("\0").filter(Boolean);
  execFileSync("git", ["rev-parse", "--verify", `${base}^{commit}`], { cwd: root, stdio: "ignore" });
  const paths = git(["diff", "--name-only", "--no-renames", "-z", base, ...(head ? [head] : [])]);
  if (!head) paths.push(...git(["ls-files", "--others", "--exclude-standard", "-z"]));
  return [...new Set(paths)].sort();
}
export function selectWorkspaceSuites(graph: WorkspaceGraph, suites: readonly Suite[], options: { apps?: string[]; changed?: string[] }) {
  for (const id of options.apps ?? []) appDefinition(id);
  const users = sourceUsers(graph, options.changed ?? []);
  const selected = suites.filter(suite => {
    if (suite.lane === "provider" || suite.lane === "uat") return false;
    if (verificationSources([suite]).some(file => users.has(file))) return true;
    if (options.apps?.length) {
      if (!suite.apps || !suite.packages) throw new Error(`WORKSPACE_SUITE_OWNERSHIP_REQUIRED:${suite.id}`);
      return suite.apps.some(id => options.apps!.includes(id));
    }
    return false;
  });
  const affectedApps = options.apps?.length ? options.apps : appDefinitions.filter(app => [...graph.apps.get(app.id)!].some(file => users.has(file))).map(app => app.id);
  return { scope: "development" as const, acceptance: false as const, apps: affectedApps, suites: selected };
}
export function workspaceFingerprint(graph: WorkspaceGraph, entries: Iterable<string>, additional: Iterable<string> = []): string {
  const hash = createHash("sha256").update("erpx-workspace-input/v1:node26.11.1:bun1.4.3");
  const files = new Set([...dependencyClosure(graph, entries), ...additional, "bun.lock", "tsconfig.base.json"]);
  for (const file of [...files].sort()) { const content = graph.files.get(file); if (content !== undefined) hash.update(file).update("\0").update(content).update("\0"); }
  return hash.digest("hex");
}
export function appRuntimeFingerprint(graph: WorkspaceGraph, id: string) {
  const app = appDefinition(id);
  const directory=graph.appDirectories?.get(app.package)??app.directory;
  const runtime = { ...graph, imports: graph.runtimeImports, files:new Map(graph.files) };
  // This file is derived from the runtime identity during artifact assembly;
  // including its previous value would make that identity self-referential.
  if(runtime.files.has('platform/catalogue/src/release-artifact.json'))runtime.files.set('platform/catalogue/src/release-artifact.json','generated-runtime-release-identity');
  for (const [file, text] of runtime.files) if (/^apps\/[^/]+\/package\.json$/.test(file) || file === ownerWorkspacePath(file) + "/package.json") {
    const manifest = JSON.parse(text);
    if (manifest.scripts) for (const name of Object.keys(manifest.scripts)) if (/^(?:test(?::|$)|lint(?::|$)|typecheck(?::|$))/.test(name)) delete manifest.scripts[name];
    runtime.files.set(file, JSON.stringify(manifest));
  }
  const entries = [...graph.files.keys()].filter(file => file.startsWith(`${directory}/src/`) || file === `${directory}/public` || file.startsWith(`${directory}/public/`) || file.startsWith(`${directory}/`) && /(?:config|package)\./.test(file));
  const source = workspaceFingerprint(runtime, entries, ["scripts/local/app-next-config.ts", "next.config.ts", "postcss.config.mjs", ...[...graph.files.keys()].filter(file => /^(?:public|migrations)\//.test(file))]);
  return createHash("sha256").update(source).update(JSON.stringify(Object.entries(process.env).filter(([key]) => key.startsWith("NEXT_PUBLIC_")).sort(([a],[b]) => a.localeCompare(b)))).digest("hex");
}
if (import.meta.main) {
  const graph = loadWorkspaceGraph();
  console.log(JSON.stringify({ files: graph.files.size, apps: appDefinitions.map(app => ({ id: app.id, dependencies: graph.apps.get(app.id)!.size, fingerprint: appRuntimeFingerprint(graph, app.id) })) }, null, 2));
}

/** Read both sides of a candidate without switching the shared checkout. */
export function loadRevisionWorkspaceGraph(revision: string, root = repositoryRoot): WorkspaceGraph {
  const sha = execFileSync('git', ['rev-parse', '--verify', `${revision}^{commit}`], { cwd: root, encoding: 'utf8' }).trim();
  const entries = execFileSync('git', ['ls-tree', '-rz', '-l', sha], { cwd: root, encoding: 'utf8', maxBuffer:64*1024*1024 }).split('\0').filter(Boolean).map(row => {
    const separator = row.indexOf('\t');
    return { file: row.slice(separator + 1), symlink: row.startsWith('120000 '), size: Number(row.slice(0, separator).split(/\s+/).at(-1)) };
  });
  function read(tree:typeof entries,roots:readonly string[]=[]) {
    const paths=tree.map(({file})=>file);
    if(paths.some(file=>/[\r\n]/.test(file)))throw new Error('UNSUPPORTED_GIT_SOURCE_NAME');
    const files=new Map<string,string>();let chunk:typeof tree=[],bytes=0;
    const flush=()=>{
      if(!chunk.length)return;
      const contents=execFileSync('git',['cat-file','--batch'],{cwd:root,input:chunk.map(({file})=>`${sha}:${file}\n`).join(''),maxBuffer:bytes+chunk.reduce((total,{file})=>total+file.length+512,8192)});
      let offset=0;
      for(const {file,symlink}of chunk){
        const end=contents.indexOf(10,offset),metadata=contents.subarray(offset,end).toString().split(' '),size=Number(metadata.at(-1));
        if(metadata[1]!=='blob'||!Number.isSafeInteger(size))throw new Error(`GIT_SOURCE_UNREADABLE:${file}`);
        offset=end+1;files.set(file,graphContent(file,contents.subarray(offset,offset+size),symlink,!workspacePath(file)&&declaredCargoResource(file,roots)));offset+=size+1;
      }
      chunk=[];bytes=0;
    };
    for(const entry of tree){
      const size=Number.isSafeInteger(entry.size)&&entry.size>=0?entry.size:0;
      if(chunk.length&&bytes+size>16*1024*1024)flush();
      chunk.push(entry);bytes+=size;
    }
    flush();
    return files;
  }
  const manifests=read(entries.filter(({file,symlink})=>!symlink&&file.endsWith('/Cargo.toml')&&workspacePath(file)));
  const roots=[...cargoResourceRoots(manifests).values()].flat();
  const files=read(entries.filter(({file})=>workspacePath(file,roots)),roots);
  const graph=graphWithSourceCache(files,root);
  graph.retirementPresence=new Set(entries.map(({file})=>file).filter(file=>retiredDocumentationPaths.has(file)));
  return graph;
}
function configuredAppChanges(head: WorkspaceGraph, base: WorkspaceGraph, changed: readonly string[]) {
  const file='scripts/local/workspace-settings.json';
  if(!changed.includes(file))return [];
  function read(graph:WorkspaceGraph,required:boolean){
    const source=graph.files.get(file);
    if(source===undefined){if(required)throw new Error('WORKSPACE_SETTINGS_MAPPING_REQUIRED');return{bundlers:{} as Record<string,string>,defaultBundler:'webpack',activeApps:[] as string[]};}
    let value;try{value=JSON.parse(source);}catch{throw new Error('WORKSPACE_SETTINGS_MAPPING_REQUIRED');}
    const ids=new Set(['compat',...appDefinitions.map(app=>app.id)]),compilers=new Set(['webpack','turbopack']);
    // Base settings describe that exact revision, including apps retired since
    // then. Admit an additional historical ID only with its recorded package
    // owner and route entry; the current candidate still uses today's registry.
    if(!required)for(const [name,directory]of graph.appDirectories??[]){
      const id=/^@erpx\/app-([a-z][a-z0-9-]*)$/.exec(name)?.[1];
      if(id&&graph.files.has(`${directory}/src/app/page.tsx`))ids.add(id);
    }
    if(!value||typeof value!=='object'||value.version!==1||!value.bundlers||typeof value.bundlers!=='object'||Array.isArray(value.bundlers)||Object.entries(value.bundlers).some(([id,bundler])=>!ids.has(id)||!compilers.has(bundler as string))||!compilers.has(value.defaultBundler??'webpack')||!Array.isArray(value.activeApps)||value.activeApps.some((id:unknown)=>typeof id!=='string'||id==='compat'||!ids.has(id)))throw new Error('WORKSPACE_SETTINGS_MAPPING_REQUIRED');
    return{bundlers:value.bundlers as Record<string,string>,defaultBundler:value.defaultBundler??'webpack',activeApps:value.activeApps as string[]};
  }
  const before=read(base,false),after=read(head,true);
  return appDefinitions.filter(({id})=>
    (before.bundlers[id]??'webpack')!==(after.bundlers[id]??'webpack')||
    (before.bundlers[id]??before.defaultBundler)!==(after.bundlers[id]??after.defaultBundler)||
    before.activeApps.includes(id)!==after.activeApps.includes(id)).map(app=>app.id);
}
export type BrokenBaseFallback = { base: string; errorCode: string; file: string; specifier: string };
const brokenBaseCodes = new Set(["WORKSPACE_EXPORT_UNRESOLVED", "WORKSPACE_EXPORT_UNDECLARED", "WORKSPACE_IMPORT_UNRESOLVED", "WORKSPACE_STYLE_SOURCE_UNRESOLVED"]);
export function brokenBaseFallback(error: unknown, base: string, head: string, directory = repositoryRoot): BrokenBaseFallback | null {
  const text = error instanceof Error ? error.message : String(error);
  const first = text.indexOf(":");
  if (first < 0) return null;
  const errorCode = text.slice(0, first);
  if (!brokenBaseCodes.has(errorCode)) return null;
  const rest = text.slice(first + 1), split = rest.indexOf(":");
  if (split <= 0 || split === rest.length - 1) return null;
  try {
    const sha = (revision: string) => execFileSync("git", ["rev-parse", "--verify", `${revision}^{commit}`], { cwd: directory, encoding: "utf8" }).trim();
    const baseSha = sha(base), headSha = sha(head);
    if (baseSha === headSha) return null;
    execFileSync("git", ["merge-base", "--is-ancestor", baseSha, headSha], { cwd: directory, stdio: "ignore" });
  } catch { return null; }
  return { base, errorCode, file: rest.slice(0, split), specifier: rest.slice(split + 1) };
}
export function selectCandidateSuites(head: WorkspaceGraph, base: WorkspaceGraph | null, suites: readonly Suite[], changed: string[], apps: string[] = [], fallback?: BrokenBaseFallback | null) {
  if (base === null) {
    if (!fallback || !brokenBaseCodes.has(fallback.errorCode) || !fallback.file || !fallback.specifier) throw new Error("WORKSPACE_BASE_GRAPH_REQUIRED");
    return { scope: "development" as const, acceptance: false as const, apps: appDefinitions.map(app => app.id), changed, suites: suites.filter(suite => suite.lane !== "provider" && suite.lane !== "uat"), removed: changed.filter(file => !head.files.has(file)), fallback };
  }
  const known = changed.filter(file => head.files.has(file) || base.files.has(file));
  const retiredDeletion = (file:string) => retiredDocumentationPaths.has(file) && base.retirementPresence?.has(file) === true && head.retirementPresence !== undefined && !head.retirementPresence.has(file);
  const missing = changed.filter(file => !retiredDeletion(file) && !head.files.has(file) && !base.files.has(file) && !/^(?:docs|public|migrations|ops|\.github)\//.test(file) && !/^(?:[A-Z][A-Z_.-]*\.md|\.gitignore|\.bun-version|\.node-version|bunfig\.toml|turbo\.json|tsconfig(?:\.[\w-]+)?\.json)$/.test(file));
  if (missing.length) throw new Error(`WORKSPACE_CHANGE_UNMAPPED:${missing.join(',')}`);
  const a = selectWorkspaceSuites(head, suites, { apps, changed: known });
  const b = selectWorkspaceSuites(base, suites, { changed: known });
  const global = changed.some(file => ['bun.lock','package.json','tsconfig.base.json','tests/config/tsconfig.frontend.json','next.config.ts','postcss.config.mjs'].includes(file));
  const migrations=changed.filter(file=>file.startsWith('migrations/postgres/'));
  const configuredApps=configuredAppChanges(head,base,changed);
  const affectedApps = global || migrations.length ? appDefinitions.map(app => app.id) : [...new Set([...a.apps, ...b.apps,...configuredApps])];
  const selected = new Set([...a.suites, ...b.suites].map(suite => suite.id));
  // App entry points and package/public assets have no test import edge. Their
  // registered owners supply the integration and UI boundary coverage.
  if (global) for (const suite of suites) if (suite.lane !== 'provider' && suite.lane !== 'uat') selected.add(suite.id);
  const tracks=new Set(migrations.map(file=>file.split('/')[2]));
  const track=(slot:string)=>slot==='CONTROL_DB'?'control':slot==='CONTROL_READ_DB'?'control-read':slot.includes('_READ_')?'holding-read':'holding-write';
  for (const suite of suites) if (suite.postgres?.slots.some(slot=>tracks.has(track(slot)))) selected.add(suite.id);
  const boundaryApps = changed.some(file => /^(?:apps|public)\//.test(file)) ? affectedApps : configuredApps;
  if (changed.some(file => file.endsWith('.css'))) for (const suite of suites)
    if (['e2e','journeys'].includes(suite.lane) && suite.apps?.some(id => affectedApps.includes(id))) selected.add(suite.id);
  for (const suite of suites) if (suite.apps?.some(id => boundaryApps.includes(id)) && suite.lane !== 'provider' && suite.lane !== 'uat') selected.add(suite.id);
  const covered = new Set<string>();
  for (const graph of [head,base]) for (const suite of suites) for (const file of dependencyClosure(graph,verificationSources([suite]))) covered.add(file);
  const unmapped = known.filter(file => /^(?:packages|modules|products|platform|src|apps|tests\/(?:unit|integration))\//.test(file) && !covered.has(file) && !affectedApps.length && head.files.has(file));
  if (unmapped.length) throw new Error(`WORKSPACE_TEST_MAPPING_REQUIRED:${unmapped.join(',')}`);
  return { scope: 'development' as const, acceptance: false as const, apps: affectedApps, changed, suites: suites.filter(suite => selected.has(suite.id)), removed: changed.filter(file => base.files.has(file) && !head.files.has(file) || retiredDeletion(file)) };
}
