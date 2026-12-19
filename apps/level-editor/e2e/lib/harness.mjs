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
import {
  HARDWARE_GPU_REQUIRED_MARKER,
  classifyWebGpuAdapter,
  evaluateWebGpuAdapter,
  formatHardwareGpuError,
  installWebGpuHardwareGuard,
} from '../../../../crates/ui-shell/src/gpu-policy.mjs';
import {
  DEFAULT_WORKSPACE_ROOT,
  LOOPBACK_UNREACHABLE_MARKER,
  WIN_TOOLING_REQUIRED_MARKER,
  formatLoopbackUnreachableError,
  importWindowsPlaywrightTest,
  installWinStdinEofCleanup,
  recordWinRunnerPidIfRequested,
  verifyLoopbackReachable,
} from './win-tooling.mjs';

export {
  HARDWARE_GPU_REQUIRED_MARKER,
  LOOPBACK_UNREACHABLE_MARKER,
  WIN_TOOLING_REQUIRED_MARKER,
  classifyWebGpuAdapter,
  evaluateWebGpuAdapter,
  formatHardwareGpuError,
  installWebGpuHardwareGuard,
};

const verifiedBrowsers = new WeakMap();
const activeBrowsers = new Set();

async function closeAllActiveBrowsers() {
  const browsers = [...activeBrowsers];
  activeBrowsers.clear();
  await Promise.allSettled(browsers.map((b) => b.close().catch(() => {})));
}

recordWinRunnerPidIfRequested();
installWinStdinEofCleanup(closeAllActiveBrowsers);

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
  options = {},
) {
  const checkSidecar = options.checkSidecar !== false;
  if (!checkSidecar) {
    if (expectedFingerprint) {
      if (!runtimeFingerprint) {
        throw new Error(
          `STALE_FINGERPRINT: missing runtime build_fingerprint (expected ${expectedFingerprint})`,
        );
      }
      if (runtimeFingerprint !== expectedFingerprint) {
        throw new Error(
          `STALE_FINGERPRINT: runtime build_fingerprint=${runtimeFingerprint} != expected=${expectedFingerprint}`,
        );
      }
    }
    return null;
  }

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
    if (process.platform === 'win32' || process.env.CTX_WIN_RUNNER === '1') {
      await verifyLoopbackReachable(url);
    }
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
        server.closeAllConnections?.();
        server.close(() => resolve());
      }),
  };
}

/**
 * Hardware-only Playwright Chromium launch options using the user's environment
 * (never forces vendor/driver overrides, --ignore-gpu-blocklist, SwiftShader,
 * or software WebGPU fallbacks).
 */
export function getBrowserLaunchOptions(baseEnv = process.env) {
  const headless =
    baseEnv.E2E_HEADLESS === '1' ||
    (process.platform === 'linux' && !baseEnv.DISPLAY);
  return {
    headless,
    channel: 'chromium',
    args: ['--enable-unsafe-webgpu', '--renderer-process-limit=1'],
    // Playwright injects `--enable-unsafe-swiftshader` by default in headless mode.
    // Strip it so Chromium never silently enables software WebGPU fallback.
    ignoreDefaultArgs: ['--enable-unsafe-swiftshader'],
  };
}

/**
 * Launch Playwright Chromium configured for hardware-only WebGPU with reduced process fan-out.
 * On Windows (`win32`), resolves Playwright strictly from the isolated Windows dependency
 * directory without ever falling back to Linux/repo `node_modules`.
 */
export async function launchBrowser() {
  const pw =
    process.platform === 'win32'
      ? await importWindowsPlaywrightTest({ workspaceRoot: DEFAULT_WORKSPACE_ROOT })
      : await import('@playwright/test');
  const browser = await pw.chromium.launch(getBrowserLaunchOptions());
  activeBrowsers.add(browser);
  browser.once('disconnected', () => {
    activeBrowsers.delete(browser);
  });
  return browser;
}

function normalizeHardwareGpuError(err) {
  const raw = err?.message ?? String(err);
  if (
    raw.includes(WIN_TOOLING_REQUIRED_MARKER) ||
    raw.includes(LOOPBACK_UNREACHABLE_MARKER)
  ) {
    return err instanceof Error ? err : new Error(raw);
  }
  const idx = raw.indexOf(HARDWARE_GPU_REQUIRED_MARKER);
  if (idx >= 0) {
    const line = raw.slice(idx).split(/\r?\n/)[0].trim();
    return new Error(line);
  }
  return new Error(formatHardwareGpuError(raw));
}

/**
 * Start a minimal ephemeral loopback HTTP server so WebGPU can be probed in a
 * secure loopback context (`http://127.0.0.1:<port>/`) without WASM `dist/`.
 */
export async function startLoopbackProbeServer() {
  const server = http.createServer((req, res) => {
    if (req.url === '/favicon.ico') {
      res.writeHead(204);
      res.end();
      return;
    }
    res.writeHead(200, {
      'Content-Type': 'text/html; charset=utf-8',
      'Cache-Control': 'no-cache',
    });
    res.end('<!doctype html><html><head><title>gpu-probe</title></head><body>gpu-probe</body></html>');
  });

  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => resolve());
  });

  const addr = server.address();
  return {
    url: `http://127.0.0.1:${addr.port}/`,
    close: () =>
      new Promise((resolve) => {
        server.closeAllConnections?.();
        server.close(() => resolve());
      }),
  };
}

/**
 * Probe WebGPU hardware availability and device creation on an already-navigated
 * secure loopback `Page` by reading adapter metadata in the browser, classifying
 * it in Node with `classifyWebGpuAdapter` before requesting a device, and then
 * verifying `adapter.requestDevice()`.
 */
export async function probePageHardwareWebGpu(page) {
  const ADAPTER_SYM = 'context_editor.probe_adapter';
  try {
    const pre = await page.evaluate(async (symName) => {
      if (!window.isSecureContext) {
        throw new Error('HARDWARE_GPU_REQUIRED: WebGPU probe requires a secure loopback context.');
      }
      const gpu = navigator.gpu;
      if (!gpu || typeof gpu.requestAdapter !== 'function') {
        throw new Error(
          'HARDWARE_GPU_REQUIRED: WebGPU (navigator.gpu.requestAdapter) is unavailable in this browser. A hardware WebGPU GPU is required.',
        );
      }

      const adapter = await gpu.requestAdapter({ powerPreference: 'high-performance' });
      if (!adapter || typeof adapter !== 'object') {
        return { hasAdapter: false, isFallbackAdapter: undefined, info: null };
      }

      let info = adapter.info;
      if ((!info || typeof info !== 'object') && typeof adapter.requestAdapterInfo === 'function') {
        try {
          info = await adapter.requestAdapterInfo();
        } catch {
          info = null;
        }
      }

      globalThis[Symbol.for(symName)] = adapter;
      return {
        hasAdapter: true,
        isFallbackAdapter: adapter.isFallbackAdapter,
        info:
          info && typeof info === 'object'
            ? {
                vendor: info.vendor,
                architecture: info.architecture,
                device: info.device,
                description: info.description,
                isFallbackAdapter: info.isFallbackAdapter,
              }
            : null,
      };
    }, ADAPTER_SYM);

    const adapterStub = pre?.hasAdapter
      ? { isFallbackAdapter: pre.isFallbackAdapter }
      : null;
    const verdict = classifyWebGpuAdapter(adapterStub, pre?.info ?? null, {
      powerPreference: 'high-performance',
    });
    if (!verdict.allowed) {
      throw new Error(formatHardwareGpuError(verdict.reason));
    }

    const dev = await page.evaluate(async (symName) => {
      const sym = Symbol.for(symName);
      const adapter = globalThis[sym];
      delete globalThis[sym];
      if (!adapter || typeof adapter.requestDevice !== 'function') {
        throw new Error('HARDWARE_GPU_REQUIRED: WebGPU adapter is missing requestDevice().');
      }

      let device;
      try {
        device = await adapter.requestDevice();
      } catch (err) {
        throw new Error(
          `HARDWARE_GPU_REQUIRED: WebGPU adapter.requestDevice() failed: ${err?.message ?? String(err)}`,
        );
      }
      if (!device || typeof device !== 'object') {
        throw new Error('HARDWARE_GPU_REQUIRED: WebGPU adapter.requestDevice() returned no GPUDevice.');
      }
      try {
        device.destroy?.();
      } catch {}
      return { ok: true };
    }, ADAPTER_SYM);

    if (!dev?.ok) {
      throw new Error(formatHardwareGpuError('WebGPU hardware probe did not verify GPUDevice.'));
    }

    return {
      ok: true,
      gpu: {
        ...verdict.summary,
        isFallbackAdapter: false,
        deviceVerified: true,
      },
    };
  } catch (err) {
    await page
      .evaluate((symName) => {
        delete globalThis[Symbol.for(symName)];
      }, ADAPTER_SYM)
      .catch(() => {});
    throw normalizeHardwareGpuError(err);
  }
}

/**
 * Probe an already-launched Playwright `Browser` once in a secure loopback context
 * and verify a hardware WebGPU adapter + device are usable. Caches positive
 * results per `Browser` instance to avoid duplicate probes/startups.
 */
export async function probeBrowserHardwareGpu(browser, options = {}) {
  if (!options.force && verifiedBrowsers.has(browser)) {
    return verifiedBrowsers.get(browser);
  }

  const probeServer = options.probeUrl ? null : await startLoopbackProbeServer();
  const probeUrl = options.probeUrl || probeServer.url;
  const context = await browser.newContext({
    viewport: options.viewport ?? { width: 320, height: 240 },
  });
  let rejectRouteFailure;
  const routeFailurePromise = new Promise((_, reject) => {
    rejectRouteFailure = reject;
  });
  routeFailurePromise.catch(() => {});

  try {
    await installLoopbackOnlyNetworkGuard(context, rejectRouteFailure);
    const page = await context.newPage();
    const probePromise = (async () => {
      try {
        await page.goto(probeUrl, { waitUntil: 'domcontentloaded', timeout: 15_000 });
      } catch (err) {
        if (options.probeUrl) {
          throw new Error(
            formatLoopbackUnreachableError(
              `Chromium navigation to WSL2 loopback probe ${probeUrl} failed: ${err?.message ?? String(err)}`,
            ),
          );
        }
        throw err;
      }
      return probePageHardwareWebGpu(page);
    })();
    probePromise.catch(() => {});
    const result = await Promise.race([probePromise, routeFailurePromise]);
    if (!options.skipCache) {
      verifiedBrowsers.set(browser, result);
    }
    return result;
  } catch (err) {
    throw normalizeHardwareGpuError(err);
  } finally {
    await context.close().catch(() => {});
    if (probeServer) {
      await probeServer.close().catch(() => {});
    }
  }
}

/**
 * Assert that `browser` has a verified hardware WebGPU adapter & device,
 * failing promptly with `HARDWARE_GPU_REQUIRED` if missing/fallback/software.
 */
export async function assertHardwareWebGpu(browser, options = {}) {
  return probeBrowserHardwareGpu(browser, options);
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
 * or DOM state bleed across scenarios. Enforces loopback-only network requests
 * and fail-fast hardware-only WebGPU policy.
 */
export async function withWarmContext(browser, viewport, fn) {
  await assertHardwareWebGpu(browser);

  const context = await browser.newContext({ viewport });
  let rejectRouteFailure;
  const routeFailurePromise = new Promise((_, reject) => {
    rejectRouteFailure = reject;
  });
  routeFailurePromise.catch(() => {});

  let rejectGpuFailure;
  const gpuFailurePromise = new Promise((_, reject) => {
    rejectGpuFailure = reject;
  });
  gpuFailurePromise.catch(() => {});

  try {
    await installLoopbackOnlyNetworkGuard(context, rejectRouteFailure);
    const page = await context.newPage();

    const maybeFailGpu = (text) => {
      if (typeof text === 'string' && text.includes(HARDWARE_GPU_REQUIRED_MARKER)) {
        rejectGpuFailure(normalizeHardwareGpuError(text));
      }
    };
    page.on('pageerror', (err) => maybeFailGpu(err?.message ?? String(err)));
    page.on('console', (msg) => {
      if (msg.type() === 'error') {
        maybeFailGpu(msg.text());
      }
    });

    const fnPromise = Promise.resolve().then(() => fn(page, context));
    fnPromise.catch(() => {});
    return await Promise.race([fnPromise, routeFailurePromise, gpuFailurePromise]);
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
