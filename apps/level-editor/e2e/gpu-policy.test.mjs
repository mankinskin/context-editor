#!/usr/bin/env node
// Focused JS unit & harness integration tests for shared WebGPU hardware-only
// policy (`crates/ui-shell/src/gpu-policy.mjs`), `harness.mjs`, and `probe-hardware.mjs`.
//
// Run with: node --test apps/level-editor/e2e/gpu-policy.test.mjs

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import vm from 'node:vm';

import {
  HARDWARE_GPU_REQUIRED_MARKER,
  classifyWebGpuAdapter,
  evaluateWebGpuAdapter,
  installWebGpuHardwareGuard,
  installWebGpuHardwareGuardOrThrow,
} from '../../../crates/ui-shell/src/gpu-policy.mjs';
import {
  assertHardwareWebGpu,
  getBrowserLaunchOptions,
  probeBrowserHardwareGpu,
  probePageHardwareWebGpu,
  withWarmContext,
} from './lib/harness.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const PROBE_SCRIPT = path.join(__dirname, 'probe-hardware.mjs');

function makeHardwareAdapter(overrides = {}) {
  const info = {
    vendor: 'nvidia',
    architecture: 'blackwell',
    device: '0x2c05',
    description: 'NVIDIA GeForce RTX 5070 Ti',
    isFallbackAdapter: false,
    ...(overrides.info || {}),
  };
  return {
    isFallbackAdapter: false,
    info,
    async requestDevice() {
      return { adapterInfo: info, destroy() {} };
    },
    ...overrides,
    info,
  };
}

function makeFakeDomGlobal(gpu) {
  const consoleErrors = [];
  const docBodyDataset = {};
  const bannerChildren = [];
  const banner = {
    id: 'hardware-gpu-required-banner',
    style: {},
    setAttribute() {},
    appendChild(child) {
      bannerChildren.push(child);
    },
    textContent: '',
  };
  const target = {
    navigator: gpu === undefined ? {} : { gpu },
    isSecureContext: true,
    location: { href: 'http://127.0.0.1:4321/' },
    console: {
      error(msg) {
        consoleErrors.push(String(msg));
      },
    },
    document: {
      body: {
        dataset: docBodyDataset,
        appendChild() {},
      },
      getElementById(id) {
        return id === banner.id ? banner : null;
      },
      createElement() {
        return {
          style: {},
          setAttribute() {},
          appendChild() {},
          textContent: '',
        };
      },
    },
    __consoleErrors: consoleErrors,
    __docBodyDataset: docBodyDataset,
    __bannerChildren: bannerChildren,
  };
  return target;
}

/**
 * Create a lightweight Playwright-shaped `Browser` backed by Node's `vm` realm so
 * actual `harness.mjs` loopback probe, Node classifier, `Promise.race`,
 * error normalization, caching, and cleanup run end-to-end.
 */
function createVmBackedBrowser({ gpuFactory, runtimeConsoleError = null, onNavigate = null }) {
  let contextCount = 0;
  let closedContexts = 0;
  let initScriptCount = 0;

  return {
    get contextCount() {
      return contextCount;
    },
    get closedContexts() {
      return closedContexts;
    },
    get initScriptCount() {
      return initScriptCount;
    },
    version() {
      return '151.0.0.0-vm';
    },
    async newContext() {
      contextCount += 1;
      const initScripts = [];
      let routeHandler = null;
      let closed = false;

      const fakeContext = {
        async route(_pattern, handler) {
          routeHandler = handler;
        },
        async addInitScript(script) {
          initScriptCount += 1;
          initScripts.push(script);
        },
        async newPage() {
          const listeners = { console: [], pageerror: [] };
          let realm = null;

          const page = {
            on(ev, fn) {
              if (listeners[ev]) listeners[ev].push(fn);
            },
            async goto(targetUrl) {
              if (routeHandler) {
                let continued = false;
                let aborted = false;
                await routeHandler({
                  request: () => ({ url: () => targetUrl, method: () => 'GET' }),
                  continue: async () => {
                    continued = true;
                  },
                  abort: async () => {
                    aborted = true;
                  },
                });
                if (aborted || !continued) {
                  throw new Error(`Navigation blocked for ${targetUrl}`);
                }
              }

              const consoleApi = {
                error(msg) {
                  for (const fn of listeners.console) {
                    fn({ type: () => 'error', text: () => String(msg) });
                  }
                },
              };

              const sandbox = {
                globalThis: null,
                window: null,
                isSecureContext: true,
                location: { href: targetUrl },
                navigator: {
                  userAgent: 'TestVmChromium/151.0',
                  gpu: gpuFactory ? gpuFactory() : undefined,
                },
                console: consoleApi,
                document: null,
                Error,
                Object,
                Symbol,
                Boolean,
                String,
                Promise,
                Set,
                RegExp,
              };
              sandbox.globalThis = sandbox;
              sandbox.window = sandbox;
              realm = vm.createContext(sandbox);

              for (const script of initScripts) {
                if (typeof script === 'string') {
                  vm.runInContext(script, realm);
                }
              }

              if (onNavigate) {
                onNavigate(sandbox);
              }
              if (runtimeConsoleError) {
                setTimeout(() => consoleApi.error(runtimeConsoleError), 10);
              }
            },
            async evaluate(fn, arg) {
              const src = `(${fn.toString()})(${arg === undefined ? 'undefined' : JSON.stringify(arg)})`;
              return await vm.runInContext(src, realm);
            },
          };
          return page;
        },
        async close() {
          if (!closed) {
            closed = true;
            closedContexts += 1;
          }
        },
      };
      return fakeContext;
    },
  };
}

test('classifier rejects absent, forced-fallback, and software WebGPU adapters', () => {
  for (const [label, adapter, info, opts] of [
    ['null adapter', null, undefined, undefined],
    ['undefined adapter', undefined, undefined, undefined],
    ['forceFallbackAdapter=true', makeHardwareAdapter(), undefined, { forceFallbackAdapter: true }],
    ['adapter.isFallbackAdapter=true', makeHardwareAdapter({ isFallbackAdapter: true }), undefined, undefined],
    [
      'info.isFallbackAdapter=true',
      makeHardwareAdapter({ info: { isFallbackAdapter: true } }),
      undefined,
      undefined,
    ],
    [
      'non-boolean isFallbackAdapter',
      makeHardwareAdapter({ isFallbackAdapter: 'false' }),
      undefined,
      undefined,
    ],
    ['missing adapter.info', { isFallbackAdapter: false }, null, undefined],
    [
      'SwiftShader adapter',
      makeHardwareAdapter({
        info: { vendor: 'google', architecture: 'swiftshader', device: '', description: '' },
      }),
      undefined,
      undefined,
    ],
    [
      'llvmpipe adapter',
      makeHardwareAdapter({
        info: { vendor: 'mesa', architecture: 'llvmpipe', device: '', description: 'llvmpipe (LLVM)' },
      }),
      undefined,
      undefined,
    ],
    [
      'Microsoft Basic Render Driver / WARP',
      makeHardwareAdapter({
        info: {
          vendor: 'microsoft',
          architecture: '',
          device: '',
          description: 'Microsoft Basic Render Driver',
        },
      }),
      undefined,
      undefined,
    ],
    [
      'unknown/empty metadata',
      makeHardwareAdapter({
        info: { vendor: 'unknown', architecture: 'n/a', device: '', description: 'unavailable' },
      }),
      undefined,
      undefined,
    ],
    [
      'ambiguous google vendor without hardware evidence',
      makeHardwareAdapter({
        info: { vendor: 'google', architecture: '', device: '', description: 'Generic GPU' },
      }),
      undefined,
      undefined,
    ],
  ]) {
    const verdict = classifyWebGpuAdapter(adapter, info, opts);
    assert.equal(verdict.allowed, false, `${label} must be rejected`);
    assert.equal(verdict.marker, HARDWARE_GPU_REQUIRED_MARKER);
    assert.ok(verdict.reason.length > 0, `${label} must provide rejection reason`);
  }
});

test('classifier accepts legitimate discrete, integrated, and hardware-wrapped Dozen adapters', () => {
  for (const [label, info] of [
    [
      'NVIDIA discrete',
      { vendor: 'nvidia', architecture: 'blackwell', device: '0x2c05', description: 'RTX 5070 Ti' },
    ],
    [
      'Intel integrated',
      { vendor: 'intel', architecture: 'xe', device: '', description: 'Intel(R) Iris(R) Xe' },
    ],
    [
      'AMD Radeon',
      { vendor: 'amd', architecture: 'rdna3', device: '', description: 'AMD Radeon RX 7900' },
    ],
    [
      'Microsoft Dozen wrapping NVIDIA',
      {
        vendor: 'microsoft',
        architecture: '',
        device: '',
        description: 'Microsoft Direct3D12 (NVIDIA GeForce RTX 5070 Ti)',
      },
    ],
  ]) {
    const verdict = classifyWebGpuAdapter(makeHardwareAdapter({ info }));
    assert.equal(verdict.allowed, true, `${label} should be accepted: ${verdict.reason}`);
    assert.equal(verdict.summary.vendor, info.vendor);
  }
});

test('evaluateWebGpuAdapter falls back to requestAdapterInfo() and handles failures', async () => {
  const legacyHw = {
    isFallbackAdapter: false,
    async requestAdapterInfo() {
      return { vendor: 'nvidia', architecture: 'ampere', device: '', description: 'RTX 3080' };
    },
  };
  const okVerdict = await evaluateWebGpuAdapter(legacyHw);
  assert.equal(okVerdict.allowed, true);

  const legacyBroken = {
    isFallbackAdapter: false,
    async requestAdapterInfo() {
      throw new Error('info denied');
    },
  };
  const badVerdict = await evaluateWebGpuAdapter(legacyBroken);
  assert.equal(badVerdict.allowed, false);
  assert.equal(badVerdict.marker, HARDWARE_GPU_REQUIRED_MARKER);
});

test('installWebGpuHardwareGuard intercepts missing, rejected, fallback, and hardware GPU requests', async () => {
  // 1. Missing navigator.gpu
  const missingGlobal = makeFakeDomGlobal(undefined);
  const missingRes = installWebGpuHardwareGuard(missingGlobal);
  assert.equal(missingRes.ok, false);
  assert.match(missingRes.error, /HARDWARE_GPU_REQUIRED/);
  assert.equal(missingGlobal.__ctxGpuPolicy.status, 'rejected');

  // installWebGpuHardwareGuardOrThrow throws on globalThis without navigator.gpu
  assert.throws(() => installWebGpuHardwareGuardOrThrow(), /HARDWARE_GPU_REQUIRED/);

  // 2. Request rejection
  const rejGlobal = makeFakeDomGlobal({
    async requestAdapter() {
      throw new Error('driver crashed');
    },
  });
  assert.equal(installWebGpuHardwareGuard(rejGlobal).ok, true);
  await assert.rejects(
    () => rejGlobal.navigator.gpu.requestAdapter(),
    /HARDWARE_GPU_REQUIRED.*driver crashed/,
  );
  assert.equal(rejGlobal.__ctxGpuPolicy.status, 'rejected');

  // 3. Fallback adapter & forced fallback option
  const swGlobal = makeFakeDomGlobal({
    async requestAdapter() {
      return makeHardwareAdapter({
        info: { vendor: 'google', architecture: 'swiftshader', device: '', description: '' },
        isFallbackAdapter: true,
      });
    },
  });
  installWebGpuHardwareGuard(swGlobal);
  await assert.rejects(
    () => swGlobal.navigator.gpu.requestAdapter({ forceFallbackAdapter: true }),
    /HARDWARE_GPU_REQUIRED.*forceFallbackAdapter=true/,
  );
  await assert.rejects(
    () => swGlobal.navigator.gpu.requestAdapter(),
    /HARDWARE_GPU_REQUIRED/,
  );
  assert.equal(swGlobal.__ctxGpuPolicy.status, 'rejected');

  // 4. Standalone adapter.requestDevice() rejection/null fails console + banner before first frame
  const devRejectGlobal = makeFakeDomGlobal({
    async requestAdapter() {
      return makeHardwareAdapter({
        async requestDevice() {
          throw new Error('device creation lost');
        },
      });
    },
  });
  installWebGpuHardwareGuard(devRejectGlobal);
  const devRejectAdapter = await devRejectGlobal.navigator.gpu.requestAdapter();
  await assert.rejects(
    () => devRejectAdapter.requestDevice(),
    /HARDWARE_GPU_REQUIRED.*device creation lost/,
  );
  assert.equal(devRejectGlobal.__ctxGpuPolicy.status, 'rejected');
  assert.equal(devRejectGlobal.__docBodyDataset.gpuPolicyError, HARDWARE_GPU_REQUIRED_MARKER);
  assert.ok(devRejectGlobal.__bannerChildren.length > 0, 'banner must render on requestDevice rejection');
  assert.ok(
    devRejectGlobal.__consoleErrors.some((e) => e.includes(HARDWARE_GPU_REQUIRED_MARKER)),
    'console.error must include HARDWARE_GPU_REQUIRED on requestDevice rejection',
  );

  const devNullGlobal = makeFakeDomGlobal({
    async requestAdapter() {
      return makeHardwareAdapter({
        async requestDevice() {
          return null;
        },
      });
    },
  });
  installWebGpuHardwareGuard(devNullGlobal);
  const devNullAdapter = await devNullGlobal.navigator.gpu.requestAdapter();
  await assert.rejects(
    () => devNullAdapter.requestDevice(),
    /HARDWARE_GPU_REQUIRED.*returned no GPUDevice/,
  );
  assert.equal(devNullGlobal.__ctxGpuPolicy.status, 'rejected');

  // 5. Missing adapter.requestDevice method fails closed
  const noDevMethodGlobal = makeFakeDomGlobal({
    async requestAdapter() {
      return {
        isFallbackAdapter: false,
        info: makeHardwareAdapter().info,
      };
    },
  });
  installWebGpuHardwareGuard(noDevMethodGlobal);
  await assert.rejects(
    () => noDevMethodGlobal.navigator.gpu.requestAdapter(),
    /HARDWARE_GPU_REQUIRED.*requestDevice/,
  );
  assert.equal(noDevMethodGlobal.__ctxGpuPolicy.status, 'rejected');

  // 6. Legitimate hardware adapter passes through, no global prototype changes, no duplicate wraps
  function FakeGPU() {}
  function FakeGPUAdapter() {}
  const origProtoRequestAdapter = async function protoRequestAdapter() {};
  const origProtoRequestDevice = async function protoRequestDevice() {};
  FakeGPU.prototype.requestAdapter = origProtoRequestAdapter;
  FakeGPUAdapter.prototype.requestDevice = origProtoRequestDevice;

  let deviceCalls = 0;
  const hwAdapter = makeHardwareAdapter({
    async requestDevice() {
      deviceCalls += 1;
      return { adapterInfo: makeHardwareAdapter().info, destroy() {} };
    },
  });
  const hwGlobal = makeFakeDomGlobal({
    async requestAdapter() {
      return hwAdapter;
    },
  });
  hwGlobal.GPU = FakeGPU;
  hwGlobal.GPUAdapter = FakeGPUAdapter;

  const first = installWebGpuHardwareGuard(hwGlobal);
  const second = installWebGpuHardwareGuard(hwGlobal);
  assert.equal(first.ok, true);
  assert.equal(second.alreadyInstalled, true);
  const got1 = await hwGlobal.navigator.gpu.requestAdapter({ powerPreference: 'high-performance' });
  const wrappedFnAfterFirst = got1.requestDevice;
  const got2 = await hwGlobal.navigator.gpu.requestAdapter({ powerPreference: 'high-performance' });
  assert.equal(got1, hwAdapter);
  assert.equal(got2, hwAdapter);
  assert.equal(got2.requestDevice, wrappedFnAfterFirst, 'must not duplicate-wrap adapter.requestDevice');
  assert.equal(FakeGPU.prototype.requestAdapter, origProtoRequestAdapter, 'must not mutate GPU.prototype');
  assert.equal(
    FakeGPUAdapter.prototype.requestDevice,
    origProtoRequestDevice,
    'must not mutate GPUAdapter.prototype',
  );
  await got1.requestDevice();
  assert.equal(deviceCalls, 1);
  assert.equal(hwGlobal.__ctxGpuPolicy.status, 'accepted');
  assert.equal(hwGlobal.__ctxGpuPolicy.summary.description, 'NVIDIA GeForce RTX 5070 Ti');
});

test('harness launch options use hardware-only Chromium with user env and no overrides', () => {
  const opts = getBrowserLaunchOptions({ HOME: '/nonexistent-home', PATH: process.env.PATH });
  assert.ok(opts.args.includes('--enable-unsafe-webgpu'));
  assert.equal(opts.args.includes('--ignore-gpu-blocklist'), false);
  assert.ok(opts.ignoreDefaultArgs.includes('--enable-unsafe-swiftshader'));
  assert.equal(opts.env, undefined);
  assert.equal(opts.envOverrides, undefined);
  for (const arg of opts.args) {
    assert.equal(/swiftshader|disable-gpu/i.test(arg), false, `unexpected software arg: ${arg}`);
  }
});

test('harness probeBrowserHardwareGpu fails promptly with HARDWARE_GPU_REQUIRED across failure modes', async () => {
  const absentBrowser = createVmBackedBrowser({ gpuFactory: () => undefined });
  await assert.rejects(
    () => probeBrowserHardwareGpu(absentBrowser),
    /HARDWARE_GPU_REQUIRED/,
  );
  assert.equal(absentBrowser.closedContexts, absentBrowser.contextCount);

  const swBrowser = createVmBackedBrowser({
    gpuFactory: () => ({
      async requestAdapter() {
        return makeHardwareAdapter({
          isFallbackAdapter: true,
          info: { vendor: 'google', architecture: 'swiftshader', device: '', description: '' },
        });
      },
    }),
  });
  await assert.rejects(
    () => probeBrowserHardwareGpu(swBrowser),
    /HARDWARE_GPU_REQUIRED/,
  );
  assert.equal(swBrowser.closedContexts, swBrowser.contextCount);

  const rejectAdapterBrowser = createVmBackedBrowser({
    gpuFactory: () => ({
      async requestAdapter() {
        throw new Error('no vulkan icd');
      },
    }),
  });
  await assert.rejects(
    () => probeBrowserHardwareGpu(rejectAdapterBrowser),
    /HARDWARE_GPU_REQUIRED.*no vulkan icd/,
  );

  const rejectDeviceBrowser = createVmBackedBrowser({
    gpuFactory: () => ({
      async requestAdapter() {
        return makeHardwareAdapter({
          async requestDevice() {
            throw new Error('OperationError: valid external Instance reference no longer exists');
          },
        });
      },
    }),
  });
  await assert.rejects(
    () => probeBrowserHardwareGpu(rejectDeviceBrowser),
    /HARDWARE_GPU_REQUIRED.*requestDevice\(\) failed/,
  );
  assert.equal(rejectDeviceBrowser.closedContexts, rejectDeviceBrowser.contextCount);
});

test('harness withWarmContext caches hardware probe per browser and aborts promptly on runtime GPU error', async () => {
  const hwBrowser = createVmBackedBrowser({
    gpuFactory: () => ({
      async requestAdapter() {
        return makeHardwareAdapter();
      },
    }),
  });

  const probeRes = await assertHardwareWebGpu(hwBrowser);
  assert.equal(probeRes.ok, true);
  assert.equal(probeRes.gpu.deviceVerified, true);
  assert.equal(probeRes.gpu.description, 'NVIDIA GeForce RTX 5070 Ti');
  assert.equal(hwBrowser.contextCount, 1);

  // Two subsequent withWarmContext runs reuse the cached probe without injecting init scripts.
  await withWarmContext(hwBrowser, { width: 960, height: 540 }, async (page) => {
    await page.goto('http://127.0.0.1:9000/');
    const res = await probePageHardwareWebGpu(page);
    assert.equal(res.gpu.deviceVerified, true);
  });
  await withWarmContext(hwBrowser, { width: 960, height: 540 }, async () => {});
  assert.equal(hwBrowser.contextCount, 3);
  assert.equal(hwBrowser.closedContexts, 3);
  assert.equal(hwBrowser.initScriptCount, 0, 'harness must not inject redundant init scripts');

  // Uninstrumented standalone app requestDevice() failure uses the app's own guard,
  // renders banner + console.error HARDWARE_GPU_REQUIRED, and aborts withWarmContext promptly.
  const standaloneBannerChildren = [];
  const standaloneDataset = {};
  const standaloneAppFailBrowser = createVmBackedBrowser({
    gpuFactory: () => ({
      async requestAdapter() {
        return makeHardwareAdapter({
          async requestDevice() {
            throw new Error('standalone device rejected');
          },
        });
      },
    }),
    onNavigate(sandbox) {
      sandbox.document = {
        body: { dataset: standaloneDataset, appendChild() {} },
        getElementById: () => null,
        createElement: () => ({
          style: {},
          setAttribute() {},
          appendChild(child) {
            standaloneBannerChildren.push(child);
          },
          textContent: '',
        }),
      };
      installWebGpuHardwareGuard(sandbox);
      setTimeout(async () => {
        try {
          const adapter = await sandbox.navigator.gpu.requestAdapter();
          await adapter.requestDevice();
        } catch {}
      }, 10);
    },
  });
  const tApp0 = Date.now();
  await assert.rejects(
    () =>
      withWarmContext(standaloneAppFailBrowser, { width: 960, height: 540 }, async (page) => {
        await page.goto('http://127.0.0.1:9000/');
        await new Promise((resolve) => setTimeout(resolve, 10_000));
      }),
    /HARDWARE_GPU_REQUIRED.*standalone device rejected/,
  );
  assert.ok(Date.now() - tApp0 < 2_000, 'expected prompt abort on uninstrumented app requestDevice failure');
  assert.equal(standaloneDataset.gpuPolicyError, HARDWARE_GPU_REQUIRED_MARKER);
  assert.ok(standaloneBannerChildren.length > 0, 'standalone banner rendered on requestDevice failure');
  assert.equal(standaloneAppFailBrowser.initScriptCount, 0);
  assert.equal(standaloneAppFailBrowser.closedContexts, standaloneAppFailBrowser.contextCount);

  // Runtime HARDWARE_GPU_REQUIRED error aborts immediately instead of waiting for a long app-ready wait.
  const runtimeFailBrowser = createVmBackedBrowser({
    gpuFactory: () => ({
      async requestAdapter() {
        return makeHardwareAdapter();
      },
    }),
    runtimeConsoleError: 'HARDWARE_GPU_REQUIRED: simulated late device loss',
  });
  const t0 = Date.now();
  await assert.rejects(
    () =>
      withWarmContext(runtimeFailBrowser, { width: 960, height: 540 }, async (page) => {
        await page.goto('http://127.0.0.1:9000/');
        await new Promise((resolve) => setTimeout(resolve, 10_000));
      }),
    /HARDWARE_GPU_REQUIRED: simulated late device loss/,
  );
  const elapsedMs = Date.now() - t0;
  assert.ok(elapsedMs < 2_000, `expected prompt abort (<2000ms), took ${elapsedMs}ms`);
  assert.equal(runtimeFailBrowser.closedContexts, runtimeFailBrowser.contextCount);
});

test('probe-hardware.mjs CLI contract (--help, invalid flag, and real browser preflight)', () => {
  const helpRes = spawnSync(process.execPath, [PROBE_SCRIPT, '--help'], { encoding: 'utf8' });
  assert.equal(helpRes.status, 0);
  assert.match(helpRes.stdout, /Usage: node probe-hardware\.mjs/);

  const badCliRes = spawnSync(process.execPath, [PROBE_SCRIPT, '--bogus'], { encoding: 'utf8' });
  assert.equal(badCliRes.status, 2);
  assert.match(badCliRes.stderr, /INVALID_CLI:/);

  const probeRes = spawnSync(process.execPath, [PROBE_SCRIPT], {
    encoding: 'utf8',
    timeout: 30_000,
  });
  assert.ok(
    probeRes.status === 0 || probeRes.status === 3,
    `probe-hardware.mjs must exit 0 or 3, got ${probeRes.status} (stderr=${probeRes.stderr})`,
  );
  if (probeRes.status === 0) {
    const lines = probeRes.stdout.trim().split(/\r?\n/);
    assert.equal(lines.length, 1, 'stdout must be exactly one JSON line');
    const obj = JSON.parse(lines[0]);
    assert.equal(obj.schemaVersion, 1);
    assert.equal(obj.status, 'ok');
    assert.equal(obj.marker, HARDWARE_GPU_REQUIRED_MARKER);
    assert.equal(obj.gpu.isFallbackAdapter, false);
    assert.equal(obj.gpu.deviceVerified, true);
    assert.equal(obj.browser.name, 'chromium');
    assert.ok(obj.browser.version);
    assert.equal('userAgent' in obj.browser, false);
    assert.ok(obj.node.version);
    assert.ok(obj.platform.os);
    assert.equal(typeof obj.platform.xvfb, 'boolean');
    assert.equal('display' in obj.platform, false);
    assert.equal(typeof obj.launchOptions.headless, 'boolean');
    assert.ok(Array.isArray(obj.launchOptions.args));
    assert.equal('envOverrides' in obj.launchOptions, false);
  } else {
    assert.equal(probeRes.stdout.trim(), '', 'stdout must be empty on failure');
    assert.match(probeRes.stderr, /HARDWARE_GPU_REQUIRED:/);
  }
});
