import { describe, expect, it } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { relative, resolve } from 'node:path';
import { appDefinition, appDefinitions } from '@erpx/platform-contracts/apps';
import { repositoryRoot, type Suite } from '../../../scripts/testing/catalogue';
import { createWorkspaceGraph, selectCandidateSuites } from '../../../scripts/testing/workspace-graph';
import { workspaceTaskDefinition } from '../../../scripts/testing/workspace-tasks';

const configuration = 'tests/config/tsconfig.frontend.json';
const read = (file: string) => JSON.parse(readFileSync(resolve(repositoryRoot, file), 'utf8'));
const frontendSurface = /^(?:modules\/[^/]+\/(?:ui|iam-ui)|products\/[^/]+\/ui|platform\/(?:ui|workplace|front|shared\/ui|runtime\/ui))$/;
function workspaceDirectories() {
  const directories = new Set<string>();
  for (const owner of readdirSync(resolve(repositoryRoot, 'modules'), { withFileTypes: true })) {
    if (!owner.isDirectory()) continue;
    for (const surface of ['ui', 'server', 'iam-ui']) {
      const directory = `modules/${owner.name}/${surface}`;
      if (existsSync(resolve(repositoryRoot, directory, 'package.json'))) directories.add(directory);
    }
  }
  for (const owner of readdirSync(resolve(repositoryRoot, 'products'), { withFileTypes: true })) {
    if (!owner.isDirectory()) continue;
    const directory = `products/${owner.name}/ui`;
    if (existsSync(resolve(repositoryRoot, directory, 'package.json'))) directories.add(directory);
  }
  for (const directory of [
    'platform/ui', 'platform/workplace', 'platform/front', 'platform/contracts',
    'platform/catalogue', 'platform/native-sdk',
    'platform/shared/ui', 'platform/shared/server', 'platform/runtime/ui', 'platform/runtime/server',
  ]) if (existsSync(resolve(repositoryRoot, directory, 'package.json'))) directories.add(directory);
  return [...directories].sort();
}

describe('standalone frontend package typechecks', () => {
  it('declares Next ambient CSS types without relying on an app-generated next-env file', () => {
    expect(read(configuration)).toEqual({ extends: '../../tsconfig.base.json', compilerOptions: { types: ['node', 'bun', 'next'] } });
    expect(read('tsconfig.base.json').compilerOptions.types ?? []).not.toContain('next');
  });

  it('applies frontend ambient types to UI workspaces while keeping backend owners separate', () => {
    const directories = workspaceDirectories();
    expect(directories.length).toBeGreaterThan(40);
    for (const directory of directories) {
      if (!existsSync(resolve(repositoryRoot, directory, 'tsconfig.json'))) continue;
      expect(read(`${directory}/package.json`).name, directory).toBeTruthy();
      const base = frontendSurface.test(directory) ? configuration : 'tsconfig.base.json';
      expect(read(`${directory}/tsconfig.json`).extends, directory)
        .toBe(relative(resolve(repositoryRoot, directory), resolve(repositoryRoot, base)));
    }
  });

  it('includes the shared frontend config in verification cache inputs and affected app selection', () => {
    const files = new Map([['apps/finance/src/app/page.tsx', 'export const Page=()=>null;'], [configuration, '{"compilerOptions":{"types":["next"]}}']]);
    const before = createWorkspaceGraph(files), afterFiles = new Map(files); afterFiles.set(configuration, '{"compilerOptions":{"types":[]}}');
    const after = createWorkspaceGraph(afterFiles), task = workspaceTaskDefinition(before, appDefinition('finance'));
    expect(task.tasks.typecheck.inputs).toContain('$TURBO_ROOT$/' + configuration);
    const suite: Suite = { id: 'finance.fixture.unit', owner: 'finance', lane: 'unit', modules: ['finance'], files: ['tests/unit/finance/fixture.test.ts'], fixture: 'none', requires: { jobs: false, scanner: false }, apps: ['finance'], packages: [] };
    expect(selectCandidateSuites(after, before, [suite], [configuration]).apps).toEqual(appDefinitions.map(app => app.id));
  });
});
