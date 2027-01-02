import {createServer, type Server} from 'node:http';
import {afterEach,beforeEach,expect,it,vi} from 'vitest';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {nativeCountCommandSave,nativeCountCommandTransition} from '@erpx/inventory-server/public/native-count-command';
import {saveCount,transitionCount} from '@erpx/inventory-server/public/inventory-counts';

const actor = {
  userId: 'user-1',
  assignmentId: 'assignment-1',
  companyId: 'company-1',
  holdingId: 'h001',
  holdingSlug: 'acme',
  branchId: null,
  departmentId: null,
} as unknown as WorkContext;

let server: Server | undefined;
let requests: Array<{method: string | undefined; url: string | undefined; headers: Record<string, string | string[] | undefined>; body: string}> = [];

beforeEach(async () => {
  requests = [];
  server = createServer((req, res) => {
    const chunks: Buffer[] = [];
    req.on('data', (chunk: Buffer) => chunks.push(chunk));
    req.on('end', () => {
      requests.push({method: req.method, url: req.url, headers: req.headers, body: Buffer.concat(chunks).toString('utf8')});
      if (req.url?.endsWith('/submit')) {
        res.writeHead(200, {'content-type': 'application/json'});
        res.end(JSON.stringify({data: {id: 'count-1', status: 'submitted', version: 2}}));
        return;
      }
      if (req.headers['idempotency-key'] === 'bad-key') {
        res.writeHead(422, {'content-type': 'application/json'});
        res.end(JSON.stringify({error: {code: 'INVENTORY_COUNT_INPUT_INVALID', message: 'Provide a valid stock Count command.'}}));
        return;
      }
      res.writeHead(201, {'content-type': 'application/json'});
      res.end(JSON.stringify({data: {id: 'count-1', status: 'draft', version: 1}}));
    });
  });
  await new Promise<void>((resolve) => server!.listen(0, '127.0.0.1', resolve));
  const port = (server.address() as {port: number}).port;
  vi.stubEnv('ERPX_NATIVE_INVENTORY_COUNT_COMMAND_CONFIG', JSON.stringify({
    privateBaseUrl: `http://127.0.0.1:${port}`,
    timeoutMs: 5000,
    holdings: [{origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'h001'}],
  }));
  vi.stubEnv('ERPX_NATIVE_INVENTORY_COUNT_CONFIG', '');
});

afterEach(async () => {
  vi.unstubAllEnvs();
  if (server) await new Promise<void>((resolve) => server!.close(() => resolve()));
  server = undefined;
});

it('posts the session-less count save with actor headers and idempotency key', async () => {
  const input = {warehouseId: 'warehouse-1', countDate: '2026-12-25', reason: 'Opening stock', lines: [{productId: 'product-1', countedQuantity: '5', unitCost: '10.00', allocations: [{lotId: 'lot-1', countedQuantity: '5', manufacturedDate: '', expiryDate: ''}]}]};
  const first = await saveCount(actor, null, input, 'count-key-1');
  const replay = await saveCount(actor, null, input, 'count-key-1');
  expect(first).toEqual({id: 'count-1', status: 'draft', version: 1});
  expect(replay).toEqual(first);
  expect(requests).toHaveLength(2);
  expect(requests[0]!.method).toBe('POST');
  expect(requests[0]!.url).toBe('/api/v1/holdings/acme/stock-counts');
  expect(requests[0]!.headers.host).toBe('acme.example.test');
  expect(requests[0]!.headers.origin).toBe('https://acme.example.test');
  expect(requests[0]!.headers['idempotency-key']).toBe('count-key-1');
  expect(requests[1]!.headers['idempotency-key']).toBe('count-key-1');
  expect(requests[0]!.headers['x-erpx-context-user']).toBe('user-1');
  expect(requests[0]!.headers['x-erpx-context-assignment']).toBe('assignment-1');
  expect(requests[0]!.headers['x-erpx-context-company']).toBe('company-1');
  expect(JSON.parse(requests[0]!.body).lines[0].allocations[0]).toEqual({lotId: 'lot-1', countedQuantity: '5'});
});

it('posts transitions and maps native errors', async () => {
  const result = await transitionCount(actor, 'count-1', 'submit', {expectedVersion: 1, attachmentSetIds: []}, 'submit-key');
  expect(result).toEqual({id: 'count-1', status: 'submitted', version: 2});
  expect(requests[0]!.url).toBe('/api/v1/holdings/acme/stock-counts/count-1/submit');
  await expect(nativeCountCommandSave(actor, null, {warehouseId: 'warehouse-1'}, 'bad-key')).rejects.toMatchObject({status: 422, code: 'INVENTORY_COUNT_INPUT_INVALID'});
});

it('fails closed without native count configuration', async () => {
  vi.stubEnv('ERPX_NATIVE_INVENTORY_COUNT_COMMAND_CONFIG', '');
  await expect(saveCount(actor, null, {warehouseId: 'warehouse-1'}, 'count-key-2')).rejects.toMatchObject({status: 503, code: 'NATIVE_INVENTORY_COUNT_REQUIRED'});
  await expect(transitionCount(actor, 'count-1', 'submit', {expectedVersion: 1}, 'submit-key-2')).rejects.toMatchObject({status: 503, code: 'NATIVE_INVENTORY_COUNT_REQUIRED'});
  expect(requests).toHaveLength(0);
});
