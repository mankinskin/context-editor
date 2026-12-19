// Shared lightweight E2E harness for apps/level-editor.
//
// Avoids spawning `trunk serve` (Cargo + wasm-bindgen + file watcher) on every
// test invocation by serving the prebuilt `dist/` directory from an in-process
// Node HTTP server on an ephemeral port. Pass `--build` to run `trunk build`
// first, or `--url <url>` to attach to an already-running server.

import { spawnSync } from 'node:child_process';
import { createReadStream, existsSync, readFileSync, statSync } from 'node:fs';
import http from 'node:http';
import path from 'node:path';

const MIME_TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.wasm': 'application/wasm',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
  '.ico': 'image/x-icon',
};

/**
 * On Linux, transparently re-exec under `xvfb-run -a` so Chromium's WebGPU
 * adapter initializes reliably in an isolated virtual display without popping
 * up windows or failing on stale/missing `$DISPLAY`.
 *
 * Call this AFTER handling `--help` / `--list` so non-browser commands return
 * immediately without spawning Xvfb.
 */
export function ensureXvfb() {
  if (
    process.platform === 'linux' &&
    !process.env.E2E_UNDER_XVFB &&
    !process.env.E2E_HEADLESS &&
    !process.env.E2E_USE_HOST_DISPLAY
  ) {
    const probe = spawnSync('which', ['xvfb-run'], { stdio: 'ignore' });
    if (probe.status === 0) {
      const res = spawnSync(
        'xvfb-run',
        ['-a', process.execPath, ...process.execArgv, ...process.argv.slice(1)],
        {
          stdio: 'inherit',
          env: { ...process.env, E2E_UNDER_XVFB: '1' },
        },
      );
      process.exit(res.status ?? 1);
    }
  }
}

/**
 * Append or override query parameters on a URL string.
 */
export function withQueryParams(rawUrl, params) {
  const u = new URL(rawUrl);
  for (const [k, v] of Object.entries(params)) {
    if (v !== undefined && v !== null) {
      u.searchParams.set(k, String(v));
    }
  }
  return u.toString();
}

/**
 * Read `dist/.build-fingerprint.json` if present, returning parsed metadata or null.
 */
export function readBuildFingerprint(distDir) {
  const fpPath = path.join(distDir, '.build-fingerprint.json');
  if (!existsSync(fpPath)) return null;
  try {
    return JSON.parse(readFileSync(fpPath, 'utf8'));
  } catch (err) {
    throw new Error(`STALE_FINGERPRINT: invalid ${fpPath}: ${err.message}`);
  }
}

/**
 * Verify that `dist/.build-fingerprint.json` (and optional runtime snapshot
 * fingerprint) matches `expectedFingerprint`. Throws an Error prefixed with
 * `STALE_FINGERPRINT:` on mismatch or missing sidecar.
 */
export function verifyBuildFingerprint(
  distDir,
  expectedFingerprint = process.env.CTX_EXPECTED_BUILD_FINGERPRINT || null,
  runtimeFingerprint = null,
) {
  const meta = readBuildFingerprint(distDir);
  if (!expectedFingerprint) {
    if (meta?.build_fingerprint && runtimeFingerprint && meta.build_fingerprint !== runtimeFingerprint) {
      throw new Error(
        `STALE_FINGERPRINT: dist/.build-fingerprint.json=${meta.build_fingerprint} != runtime=${runtimeFingerprint}`,
      );
    }
    return meta;
  }
  if (!meta || !meta.build_fingerprint) {
    throw new Error(
      `STALE_FINGERPRINT: missing ${path.join(distDir, '.build-fingerprint.json')} (expected ${expectedFingerprint})`,
    );
  }
  if (meta.build_fingerprint !== expectedFingerprint) {
    throw new Error(
      `STALE_FINGERPRINT: dist/.build-fingerprint.json=${meta.build_fingerprint} != expected=${expectedFingerprint}`,
    );
  }
  if (runtimeFingerprint && runtimeFingerprint !== expectedFingerprint) {
    throw new Error(
      `STALE_FINGERPRINT: runtime build_fingerprint=${runtimeFingerprint} != expected=${expectedFingerprint}`,
    );
  }
  return meta;
}

/**
 * Run `trunk build` in `appDir` if requested or if `dist/index.html` is absent.
 */
export function ensureBuiltDist(
  appDir,
  forceBuild = false,
  expectedFingerprint = process.env.CTX_EXPECTED_BUILD_FINGERPRINT || null,
) {
  const distDir = path.join(appDir, 'dist');
  const indexPath = path.join(distDir, 'index.html');
  if (!forceBuild && existsSync(indexPath)) {
    verifyBuildFingerprint(distDir, expectedFingerprint);
    return distDir;
  }
  if (!forceBuild && expectedFingerprint) {
    throw new Error(
      `STALE_FINGERPRINT: prebuilt ${indexPath} missing while expected fingerprint ${expectedFingerprint} is required`,
    );
  }

  console.log(
    forceBuild
      ? `Building WASM bundle via "trunk build" in ${appDir} ...`
      : `Prebuilt dist/ not found; running "trunk build" in ${appDir} ...`,
  );
  const res = spawnSync('trunk', ['build'], {
    cwd: appDir,
    stdio: 'inherit',
  });
  if (res.error) {
    throw new Error(
      `failed to run "trunk build" (is trunk installed and on PATH?): ${res.error.message}`,
    );
  }
  if (res.status !== 0) {
    throw new Error(`"trunk build" exited with status ${res.status}`);
  }
  if (!existsSync(indexPath)) {
    throw new Error(`"trunk build" completed but ${indexPath} was not created`);
  }
  return distDir;
}

/**
 * Start a lightweight static HTTP server for `dist/` (streaming files so large
 * `.wasm` bundles don't spike RAM), or return the user-supplied `--url` as-is.
 */
export async function startServer({
  appDir,
  url = null,
  build = false,
  expectedFingerprint = process.env.CTX_EXPECTED_BUILD_FINGERPRINT || null,
}) {
  if (url) {
    return { url, close: async () => {} };
  }

  const distDir = ensureBuiltDist(appDir, build, expectedFingerprint);
  const resolvedRoot = path.resolve(distDir);

  const server = http.createServer((req, res) => {
    const reqUrl = new URL(req.url || '/', 'http://127.0.0.1');
    let relPath = decodeURIComponent(reqUrl.pathname);
    if (relPath === '/') relPath = '/index.html';

    const filePath = path.resolve(resolvedRoot, '.' + relPath);
    if (!filePath.startsWith(resolvedRoot + path.sep) && filePath !== resolvedRoot) {
      res.writeHead(403);
      res.end('Forbidden');
      return;
    }

    let stat;
    try {
      stat = statSync(filePath);
    } catch {
      if (relPath === '/favicon.ico') {
        res.writeHead(204);
        res.end();
        return;
      }
      res.writeHead(404);
      res.end('Not found');
      return;
    }

    if (!stat.isFile()) {
      res.writeHead(404);
      res.end('Not found');
      return;
    }

    const ext = path.extname(filePath).toLowerCase();
    res.writeHead(200, {
      'Content-Type': MIME_TYPES[ext] || 'application/octet-stream',
      'Content-Length': stat.size,
      'Cache-Control': 'no-cache',
    });
    createReadStream(filePath).pipe(res);
  });

  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => resolve());
  });

  const addr = server.address();
  const servedUrl = `http://127.0.0.1:${addr.port}`;
  return {
    url: servedUrl,
    close: () =>
      new Promise((resolve) => {
        server.close(() => resolve());
      }),
  };
}

/**
 * Launch Playwright Chromium configured for WebGPU with reduced process fan-out.
 */
export async function launchBrowser() {
  const { chromium } = await import('@playwright/test');
  const useHeadless =
    process.env.E2E_HEADLESS === '1' ||
    (process.platform === 'linux' && !process.env.DISPLAY);
  return chromium.launch({
    headless: useHeadless,
    channel: 'chromium',
    args: [
      '--enable-unsafe-webgpu',
      '--ignore-gpu-blocklist',
      '--renderer-process-limit=1',
    ],
  });
}

const ALLOWED_NON_HTTP_PROTOCOLS = new Set(['data:', 'blob:', 'about:']);
const ALLOWED_LOOPBACK_HOSTS = new Set(['127.0.0.1', 'localhost', '[::1]', '::1']);

/**
 * Returns true only for local data/blob/about URLs or HTTP(S) loopback hosts
 * (`127.0.0.1`, `localhost`, `[::1]`). Any external network request fails closed.
 */
export function isAllowedLoopbackOrLocalUrl(rawUrl) {
  let parsed;
  try {
    parsed = new URL(rawUrl);
  } catch {
    return false;
  }
  if (ALLOWED_NON_HTTP_PROTOCOLS.has(parsed.protocol)) {
    return true;
  }
  if (parsed.protocol === 'http:' || parsed.protocol === 'https:') {
    return ALLOWED_LOOPBACK_HOSTS.has(parsed.hostname.toLowerCase());
  }
  return false;
}

/**
 * Enforce loopback-only browser requests on a BrowserContext, blocking and
 * failing closed with `EXTERNAL_NETWORK_REQUEST_BLOCKED` on any non-loopback
 * HTTP(S) request.
 */
export async function installLoopbackOnlyNetworkGuard(context, onFailure = null) {
  await context.route('**/*', async (route) => {
    const req = route.request();
    const reqUrl = req.url();
    if (isAllowedLoopbackOrLocalUrl(reqUrl)) {
      await route.continue();
      return;
    }
    const diagnosticErr = new Error(
      `EXTERNAL_NETWORK_REQUEST_BLOCKED: ${req.method()} ${reqUrl}`,
    );
    await route.abort('blockedbyclient').catch(() => {});
    if (typeof onFailure === 'function') {
      onFailure(diagnosticErr);
    } else {
      throw diagnosticErr;
    }
  });
}

/**
 * Reuse an existing Chromium browser instance across multiple isolated scenarios,
 * creating a fresh BrowserContext + Page per scenario so zero cookies, storage,
 * or DOM state bleed across scenarios.
 */
export async function withWarmContext(browser, viewport, fn) {
  const context = await browser.newContext({ viewport });
  let rejectRouteFailure;
  const routeFailurePromise = new Promise((_, reject) => {
    rejectRouteFailure = reject;
  });
  routeFailurePromise.catch(() => {});

  try {
    await installLoopbackOnlyNetworkGuard(context, rejectRouteFailure);
    const page = await context.newPage();
    const fnPromise = Promise.resolve().then(() => fn(page, context));
    fnPromise.catch(() => {});
    return await Promise.race([fnPromise, routeFailurePromise]);
  } finally {
    await context.close().catch(() => {});
  }
}

/**
 * Wait for `count` browser animation frames.
 */
export async function waitFrames(page, count = 2) {
  await page.evaluate(
    (n) =>
      new Promise((resolve) => {
        let i = 0;
        const step = () => {
          if (++i >= n) resolve();
          else requestAnimationFrame(step);
        };
        requestAnimationFrame(step);
      }),
    count,
  );
}
