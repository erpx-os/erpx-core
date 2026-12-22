import { spawn } from 'node:child_process';
import { createServer, request } from 'node:http';
import { createServer as createPortProbe } from 'node:net';
import type { Duplex } from 'node:stream';
import { accountGatewayRoute, browserAccountTransportOptions, proxyNativeAccount } from './native-account-cutover';
import { nativeApiError } from './native-api-proxy';

const port = Number(process.env.ERPX_BROWSER_SIMULATION_PORT);
const sso = browserAccountTransportOptions(process.env, port);
const [entry, ...args] = process.argv.slice(2);
if (!sso || !entry) throw new Error('EXACT_BROWSER_SSO_GATEWAY_REQUIRED');

const probe = createPortProbe();
await new Promise<void>((resolve, reject) => {
  probe.once('error', reject);
  probe.listen(0, '127.0.0.1', resolve);
});
const address = probe.address();
if (!address || typeof address === 'string') throw new Error('BROWSER_SSO_APP_PORT_UNAVAILABLE');
const appPort = address.port;
await new Promise<void>((resolve, reject) => probe.close(error => error ? reject(error) : resolve()));

const upgraded = new Set<Duplex>();
const server = createServer((req, res) => {
  if (accountGatewayRoute(req.url ?? '/', process.env)) {
    if (req.headers.host !== new URL(sso.browserLoopbackOrigin).host) {
      return nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
    }
    void proxyNativeAccount({ ...sso, req, res }).catch(() => {
      if (res.headersSent) res.destroy();
      else nativeApiError(res, 503, 'NATIVE_ACCOUNT_UNAVAILABLE', 'The native Account request could not be completed.');
    });
    return;
  }
  const upstream = request({
    host: '127.0.0.1', port: appPort, method: req.method, path: req.url, headers: req.headers, agent: false,
  }, response => {
    res.writeHead(response.statusCode ?? 502, response.headers);
    response.pipe(res);
    response.once('error', () => res.destroy());
  });
  req.once('aborted', () => upstream.destroy());
  res.once('close', () => { if (!res.writableFinished) upstream.destroy(); });
  upstream.once('error', () => {
    if (res.headersSent) res.destroy();
    else res.writeHead(503, { 'cache-control': 'no-store' }).end('Browser application unavailable.');
  });
  req.pipe(upstream);
});
server.on('upgrade', (req, downstream, head) => {
  if (accountGatewayRoute(req.url ?? '/', process.env)) {
    downstream.end('HTTP/1.1 405 Method Not Allowed\r\nConnection: close\r\n\r\n');
    return;
  }
  const upstream = request({
    host: '127.0.0.1', port: appPort, method: req.method, path: req.url, headers: req.headers, agent: false,
  });
  upgraded.add(downstream);
  downstream.once('error', () => upstream.destroy());
  downstream.once('close', () => { upgraded.delete(downstream); upstream.destroy(); });
  upstream.once('upgrade', (response, socket, pending) => {
    downstream.write(`HTTP/1.1 ${response.statusCode} ${response.statusMessage}\r\n` +
      response.rawHeaders.reduce((head, value, index, headers) => index % 2 ? head : `${head}${value}: ${headers[index + 1]}\r\n`, '') + '\r\n');
    if (pending.length) downstream.write(pending);
    if (head.length) socket.write(head);
    downstream.pipe(socket).pipe(downstream);
    socket.once('error', () => downstream.destroy());
    downstream.once('error', () => socket.destroy());
  });
  upstream.once('response', response => { response.resume(); downstream.destroy(); });
  upstream.once('error', () => downstream.destroy());
  upstream.end();
});

await new Promise<void>((resolve, reject) => {
  server.once('error', reject);
  server.listen(port, '127.0.0.1', resolve);
});
const portFlag = args.lastIndexOf('-p');
if (portFlag !== -1 && args[portFlag + 1] === String(port)) args[portFlag + 1] = String(appPort);
const app = spawn(process.execPath, [entry, ...args], {
  env: { ...process.env, PORT: String(appPort), HOSTNAME: '127.0.0.1' },
  stdio: 'inherit',
});
function close() {
  server.close();
  server.closeAllConnections();
  for (const connection of upgraded) connection.destroy();
}
app.once('error', () => { close(); process.exitCode = 1; });
app.once('exit', code => { close(); process.exitCode = code ?? 0; });
for (const signal of ['SIGTERM', 'SIGINT'] as const) {
  process.once(signal, () => {
    close();
    app.kill(signal);
  });
}
