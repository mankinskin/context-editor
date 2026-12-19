#!/usr/bin/env node
// Deterministic visual-baseline capture/verification for the context-editor
// sandbox-app. W3 foundation script — see
// transcripts/18-09-2026_context-editor-sandbox-architecture/03-build-validation-foundation.md
// and ticket d320e80d for the requirement this implements.
//
// Mechanism (explicit, reproducible):
//   1. Spawn `trunk serve` in this process for a single deterministic session
//      (uses the crate's committed Trunk.toml port; no ambient dev server is
//      assumed to already be running).
//   2. Poll the served URL until it responds, with a bounded timeout.
//   3. Connect a headless Chromium instance (Playwright) to that URL.
//   4. Wait for the sandbox `<canvas>` to appear, then wait a bounded number
//      of animation frames so the kernel's per-frame SVO paged-upload +
//      double-buffer swap (see kernel/src/svo/upload.rs) has completed at
//      least once before the capture is taken — this is the "exact
//      per-frame take_dirty_ranges sequence" determinism requirement from
//      ARTIFACTS.md §7: capturing before the first swap would show stale
//      (pre-upload) buffer state.
//   5. Screenshot the canvas and compare against the committed baseline using
//      a per-pixel tolerance diff (with configurable channel threshold and
//      maximum mismatch ratio, saving a visual diff PNG on failure). Pass
//      `--update` to intentionally overwrite the committed baseline.
//
// This script never silently skips: a missing `trunk` binary, a server that
// never becomes ready, or a browser/canvas that never appears is reported as
// a concrete non-zero-exit blocker, not treated as a pass.

import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  HARDWARE_GPU_REQUIRED_MARKER,
  LOOPBACK_UNREACHABLE_MARKER,
  WIN_TOOLING_REQUIRED_MARKER,
  assertHardwareWebGpu,
  ensureXvfb,
  launchBrowser,
  startServer,
  verifyBuildFingerprint,
  waitFrames,
  withWarmContext,
} from './lib/harness.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const SANDBOX_APP_DIR = path.resolve(__dirname, '..');
const BASELINE_DIR = path.join(__dirname, 'baselines');

const VIEWPORT = { width: 960, height: 640 };
const SETTLE_FRAME_COUNT = 15; // frames to await after SVO nodes appear
const CHANNEL_TOLERANCE = 6; // per-channel delta allowed for driver/AA variance
const MAX_MISMATCH_RATIO = 0.01; // up to 1.0% differing pixels allowed

const SCENARIOS = [
  {
    name: 'sandbox-default-scene',
    setup: async () => {},
  },
  {
    name: 'calibration-grid',
    setup: async (page) => {
      await page.getByRole('button', { name: 'Calibration Grid', exact: true }).click();
    },
  },
  {
    name: 'dynamic-entities',
    setup: async (page) => {
      await page.getByRole('button', { name: 'Dynamic Entities', exact: true }).click();
    },
  },
  {
    name: 'lod-showcase',
    setup: async (page) => {
      await page.getByRole('button', { name: 'LOD Showcase', exact: true }).click();
    },
  },
  {
    name: 'physics-drop',
    setup: async (page) => {
      await page.getByRole('button', { name: 'Physics Drop', exact: true }).click();
    },
  },
  {
    name: 'debug-normals',
    setup: async (page) => {
      await page.getByRole('button', { name: 'Default Scene', exact: true }).click();
      await waitFrames(page, 6);
      const debugSelect = page.locator('select', {
        has: page.locator('option', { hasText: 'Normals' }),
      });
      await debugSelect.selectOption({ label: 'Normals' });
    },
  },
  {
    name: 'debug-lod',
    setup: async (page) => {
      await page.getByRole('button', { name: 'LOD Showcase', exact: true }).click();
      await waitFrames(page, 6);
      const debugSelect = page.locator('select', {
        has: page.locator('option', { hasText: 'Normals' }),
      });
      await debugSelect.selectOption({ label: 'LOD' });
    },
  },
];

function printUsage() {
  console.log(`Usage: node verify-visual-baseline.mjs [options]

Options:
  --list, -l            List available visual baseline scenario names and exit
  --scenario <name>     Run only a single visual baseline scenario (e.g. --scenario sandbox-default-scene)
  --update              Intentionally create or overwrite committed baseline PNG + JSON metadata
  --build               Run \`trunk build\` before serving dist/
  --url <url>           Reuse an already-running server URL instead of serving dist/
  --help, -h            Show this help message
`);
}

function parseArgs(argv) {
  let url = null;
  let build = false;
  let update = false;
  let scenario = null;
  let list = false;
  let help = false;
  for (let i = 2; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--help' || arg === '-h') {
      help = true;
    } else if (arg === '--list' || arg === '-l') {
      list = true;
    } else if (arg === '--update') {
      update = true;
    } else if (arg === '--build') {
      build = true;
    } else if (arg === '--url' && argv[i + 1]) {
      url = argv[++i];
    } else if (arg.startsWith('--url=')) {
      url = arg.slice('--url='.length);
    } else if (arg === '--scenario' && argv[i + 1]) {
      scenario = argv[++i];
    } else if (arg.startsWith('--scenario=')) {
      scenario = arg.slice('--scenario='.length);
    } else {
      throw new Error(`INVALID_CLI: Unknown argument: ${arg} (use --help for usage)`);
    }
  }
  return { url, build, update, scenario, list, help };
}

function fail(message, code = null) {
  const text = String(message);
  console.error(`BLOCKER: ${text}`);
  const inferred =
    code ??
    (text.includes('STALE_FINGERPRINT:')
      ? 4
      : text.includes(HARDWARE_GPU_REQUIRED_MARKER) ||
          text.includes(WIN_TOOLING_REQUIRED_MARKER) ||
          text.includes(LOOPBACK_UNREACHABLE_MARKER)
        ? 3
        : text.includes('INVALID_CLI:')
          ? 2
          : 1);
  if (inferred === 4 || inferred === 3 || inferred === 2 || !process.exitCode) {
    process.exitCode = inferred;
  }
}

async function readSnapshot(page) {
  return page.evaluate(() => window.__levelEditorE2E?.readSnapshot?.() ?? null);
}

async function waitForEditorFrames(page, afterFrame, count, description = 'Bevy frames', timeout = 15_000) {
  const targetFrame = afterFrame + count;
  await page.waitForFunction(
    (target) => {
      const f = window.__levelEditorE2E?.readSnapshot?.()?.frame;
      return Number.isFinite(f) && f >= target;
    },
    targetFrame,
    { timeout },
  );
  return readSnapshot(page);
}

async function waitForSnapshot(page, predicate, arg = null, description = 'snapshot condition', timeout = 15_000) {
  try {
    await page.waitForFunction(
      ({ fnStr, data }) => {
        const snap = window.__levelEditorE2E?.readSnapshot?.();
        if (!snap) return false;
        const fn = new Function('snap', 'arg', `return (${fnStr})(snap, arg);`);
        return Boolean(fn(snap, data));
      },
      { fnStr: predicate.toString(), data: arg },
      { timeout },
    );
  } catch (err) {
    const snap = await readSnapshot(page).catch(() => null);
    throw new Error(`${description} timed out (${timeout}ms); last snapshot=${JSON.stringify(snap)}: ${err.message}`);
  }
  return readSnapshot(page);
}

function createRuntimeErrorCollector(page) {
  const errors = [];
  const wasmPanics = [];
  const webgpuValidationErrors = [];
  page.on('pageerror', (err) => errors.push(`uncaught JS: ${err.message}`));
  page.on('console', (msg) => {
    const text = msg.text();
    if (/panicked at|wasm trap/i.test(text)) {
      wasmPanics.push(text);
    }
    if (/WebGPU.*validation|validation error.*GPU|GPU validation/i.test(text)) {
      webgpuValidationErrors.push(text);
    }
    if (msg.type() === 'error' && !/\.well-known\/trunk\/ws|favicon\.ico/i.test(text)) {
      errors.push(`console.error: ${text}`);
    }
  });
  return { errors, wasmPanics, webgpuValidationErrors };
}

function formatRuntimeErrors(collector) {
  return (
    `JS errors=${collector.errors.join(' | ') || '(none)'}; ` +
    `WASM panics=${collector.wasmPanics.join(' | ') || '(none)'}; ` +
    `WebGPU validation=${collector.webgpuValidationErrors.join(' | ') || '(none)'}`
  );
}

function assertZeroRuntimeErrors(contextLabel, collector) {
  if (collector.errors.length > 0) {
    throw new Error(`uncaught JS/console errors during ${contextLabel}:\n  ${collector.errors.join('\n  ')}`);
  }
  if (collector.wasmPanics.length > 0) {
    throw new Error(`WASM panics during ${contextLabel}:\n  ${collector.wasmPanics.join('\n  ')}`);
  }
  if (collector.webgpuValidationErrors.length > 0) {
    throw new Error(`WebGPU validation errors during ${contextLabel}:\n  ${collector.webgpuValidationErrors.join('\n  ')}`);
  }
}

async function bootstrapApp(page, expectedFingerprint, hasLocalDist) {
  const canvas = page.locator('#bevy-canvas');
  await canvas.waitFor({ state: 'visible', timeout: 30_000 });
  const snap = await waitForSnapshot(
    page,
    (s) => Boolean(s.build_fingerprint) && Number.isFinite(s.svo_nodes) && s.svo_nodes > 0,
    null,
    'level-editor E2E snapshot bootstrap',
    45_000,
  );
  if (hasLocalDist || expectedFingerprint) {
    verifyBuildFingerprint(path.join(SANDBOX_APP_DIR, 'dist'), expectedFingerprint, snap.build_fingerprint, {
      checkSidecar: hasLocalDist,
    });
  }
  await waitForEditorFrames(page, snap.frame, 2, 'initial app boot');
  return { canvas, snap: await readSnapshot(page) };
}

async function verifyScenario(page, canvas, scenario, updateBaseline) {
  const baselinePng = path.join(BASELINE_DIR, `${scenario.name}.png`);
  const baselineJson = path.join(BASELINE_DIR, `${scenario.name}.json`);
  const actualPng = path.join(BASELINE_DIR, `${scenario.name}.actual.png`);
  const diffPng = path.join(BASELINE_DIR, `${scenario.name}.diff.png`);

  await scenario.setup(page);
  await waitFrames(page, SETTLE_FRAME_COUNT);
  const settledSnap = await readSnapshot(page);
  if (!settledSnap || !Number.isFinite(settledSnap.svo_nodes) || settledSnap.svo_nodes <= 0) {
    throw new Error(
      `scenario ${scenario.name} lost structured SVO readiness before capture (snapshot=${JSON.stringify(settledSnap)})`,
    );
  }

  const capture = await canvas.screenshot();
  const hash = createHash('sha256').update(capture).digest('hex');

  if (updateBaseline) {
    writeFileSync(baselinePng, capture);
    writeFileSync(
      baselineJson,
      JSON.stringify(
        {
          scenario: scenario.name,
          sha256: hash,
          viewport: VIEWPORT,
          settleFrames: SETTLE_FRAME_COUNT,
          capturedAt: new Date().toISOString(),
          comparisonMethod: 'per-pixel-tolerance',
          channelTolerance: CHANNEL_TOLERANCE,
          maxMismatchRatio: MAX_MISMATCH_RATIO,
        },
        null,
        2,
      ) + '\n',
    );
    console.log(
      `Baseline updated: ${scenario.name} (sha256=${hash}).`,
    );
    return;
  }

  if (!existsSync(baselinePng) || !existsSync(baselineJson)) {
    throw new Error(
      `missing visual baseline for ${scenario.name} (${baselinePng}, ${baselineJson}); pass --update to create`,
    );
  }

  const baselineMeta = JSON.parse(readFileSync(baselineJson, 'utf8'));
  if (hash === baselineMeta.sha256) {
    console.log(
      `Visual baseline verified (exact match): ${scenario.name} (sha256=${hash}).`,
    );
    return;
  }

  const baselineBytes = readFileSync(baselinePng);
  const diffResult = await page.evaluate(
    async ({ expectedB64, actualB64, channelTol }) => {
      async function decode(b64) {
        const resp = await fetch(`data:image/png;base64,${b64}`);
        const blob = await resp.blob();
        const bmp = await createImageBitmap(blob);
        const c = document.createElement('canvas');
        c.width = bmp.width;
        c.height = bmp.height;
        const ctx = c.getContext('2d');
        ctx.drawImage(bmp, 0, 0);
        return {
          width: bmp.width,
          height: bmp.height,
          data: ctx.getImageData(0, 0, bmp.width, bmp.height).data,
        };
      }

      const exp = await decode(expectedB64);
      const act = await decode(actualB64);
      if (exp.width !== act.width || exp.height !== act.height) {
        return {
          sizeMismatch: true,
          expSize: [exp.width, exp.height],
          actSize: [act.width, act.height],
        };
      }

      const totalPixels = exp.width * exp.height;
      let mismatched = 0;
      let absSum = 0;
      const diffCanvas = document.createElement('canvas');
      diffCanvas.width = exp.width;
      diffCanvas.height = exp.height;
      const diffCtx = diffCanvas.getContext('2d');
      const diffImg = diffCtx.createImageData(exp.width, exp.height);

      for (let i = 0; i < exp.data.length; i += 4) {
        const dr = Math.abs(exp.data[i] - act.data[i]);
        const dg = Math.abs(exp.data[i + 1] - act.data[i + 1]);
        const db = Math.abs(exp.data[i + 2] - act.data[i + 2]);
        absSum += dr + dg + db;
        if (Math.max(dr, dg, db) > channelTol) {
          mismatched += 1;
          diffImg.data[i] = 255;
          diffImg.data[i + 1] = 0;
          diffImg.data[i + 2] = 200;
          diffImg.data[i + 3] = 255;
        } else {
          diffImg.data[i] = act.data[i] >> 2;
          diffImg.data[i + 1] = act.data[i + 1] >> 2;
          diffImg.data[i + 2] = act.data[i + 2] >> 2;
          diffImg.data[i + 3] = 255;
        }
      }
      diffCtx.putImageData(diffImg, 0, 0);
      return {
        sizeMismatch: false,
        totalPixels,
        mismatched,
        mismatchRatio: mismatched / totalPixels,
        meanAbsError: absSum / (totalPixels * 3),
        diffDataUrl: diffCanvas.toDataURL('image/png'),
      };
    },
    {
      expectedB64: baselineBytes.toString('base64'),
      actualB64: capture.toString('base64'),
      channelTol: CHANNEL_TOLERANCE,
    },
  );

  if (diffResult.sizeMismatch) {
    writeFileSync(actualPng, capture);
    fail(
      `visual baseline dimension mismatch for ${scenario.name}: expected ${diffResult.expSize.join('x')}, got ${diffResult.actSize.join('x')}. Actual written to ${actualPng}.`,
    );
  } else if (diffResult.mismatchRatio <= MAX_MISMATCH_RATIO) {
    console.log(
      `Visual baseline verified within tolerance: ${scenario.name} ` +
        `(mismatched=${(diffResult.mismatchRatio * 100).toFixed(3)}% <= ${(MAX_MISMATCH_RATIO * 100).toFixed(1)}%, MAE=${diffResult.meanAbsError.toFixed(2)}).`,
    );
  } else {
    writeFileSync(actualPng, capture);
    const diffBase64 = diffResult.diffDataUrl.replace(/^data:image\/png;base64,/, '');
    writeFileSync(diffPng, Buffer.from(diffBase64, 'base64'));
    fail(
      `visual baseline mismatch for ${scenario.name}: ${(diffResult.mismatchRatio * 100).toFixed(2)}% pixels differed ` +
        `(${diffResult.mismatched}/${diffResult.totalPixels}, MAE=${diffResult.meanAbsError.toFixed(2)}). ` +
        `Actual written to ${actualPng} and diff written to ${diffPng}. Re-run with --update if intentional.`,
    );
  }
}

async function main() {
  const {
    url,
    build,
    update: UPDATE_BASELINE,
    scenario: scenarioFilter,
    list,
    help,
  } = parseArgs(process.argv);

  if (help) {
    printUsage();
    return;
  }
  if (list) {
    for (const sc of SCENARIOS) {
      console.log(sc.name);
    }
    return;
  }

  const selectedScenarios = scenarioFilter
    ? SCENARIOS.filter((s) => s.name === scenarioFilter)
    : SCENARIOS;
  if (selectedScenarios.length === 0) {
    fail(
      `unknown --scenario=${scenarioFilter}. Available: ${SCENARIOS.map((s) => s.name).join(', ')}`,
      2,
    );
    return;
  }

  if (!UPDATE_BASELINE) {
    const missing = [];
    for (const sc of selectedScenarios) {
      const png = path.join(BASELINE_DIR, `${sc.name}.png`);
      const json = path.join(BASELINE_DIR, `${sc.name}.json`);
      if (!existsSync(png)) missing.push(png);
      if (!existsSync(json)) missing.push(json);
    }
    if (missing.length > 0) {
      console.error(
        `BLOCKER: missing visual baseline file(s) without --update:\n  ${missing.join('\n  ')}\nPass --update to intentionally create or refresh baselines.`,
      );
      process.exitCode = 2;
      return;
    }
  }

  ensureXvfb();
  mkdirSync(BASELINE_DIR, { recursive: true });

  const expectedFingerprint = process.env.CTX_EXPECTED_BUILD_FINGERPRINT || null;
  let server = null;
  let browser = null;
  const cleanup = async () => {
    if (browser) {
      const b = browser;
      browser = null;
      await b.close().catch(() => {});
    }
    if (server) {
      const s = server;
      server = null;
      await s.close().catch(() => {});
    }
  };
  process.once('SIGINT', () => {
    cleanup().finally(() => process.exit(130));
  });
  process.once('SIGTERM', () => {
    cleanup().finally(() => process.exit(143));
  });

  try {
    if (build) {
      try {
        browser = await launchBrowser();
      } catch (err) {
        fail(
          `failed to launch Chromium (run "npm ci && npx playwright install chromium" in ${__dirname}): ${err.message}`,
        );
        return;
      }
      try {
        await assertHardwareWebGpu(browser);
      } catch (err) {
        fail(err?.message ?? String(err), 3);
        return;
      }
    }

    try {
      server = await startServer({
        appDir: SANDBOX_APP_DIR,
        url,
        build,
        expectedFingerprint,
      });
    } catch (err) {
      fail(err.message);
      return;
    }
    const targetParsed = new URL(server.url);
    for (const key of ['e2e', 'render_scale', 'shadows', 'reflections']) {
      targetParsed.searchParams.delete(key);
    }
    // Keep e2e=1 strictly before render overrides: the WASM query parser evaluates
    // params left-to-right, where e2e=1 enables readSnapshot() and steps down
    // VoxelRenderSettings (render_scale=0.25, shadow/reflection rays off), so
    // trailing render_scale=1&shadows=1&reflections=1 restore production visual parity.
    targetParsed.searchParams.set('e2e', '1');
    targetParsed.searchParams.set('render_scale', '1');
    targetParsed.searchParams.set('shadows', '1');
    targetParsed.searchParams.set('reflections', '1');
    const targetUrl = targetParsed.toString();

    if (!browser) {
      try {
        browser = await launchBrowser();
      } catch (err) {
        fail(
          `failed to launch Chromium (run "npm ci && npx playwright install chromium" in ${__dirname}): ${err.message}`,
        );
        return;
      }
      try {
        await assertHardwareWebGpu(browser);
      } catch (err) {
        fail(err?.message ?? String(err), 3);
        return;
      }
    }

    await withWarmContext(browser, VIEWPORT, async (page) => {
      const runtimeErrors = createRuntimeErrorCollector(page);

      let canvas;
      try {
        await page.goto(targetUrl, { waitUntil: 'load', timeout: 30_000 });
        ({ canvas } = await bootstrapApp(page, expectedFingerprint, !url));
        assertZeroRuntimeErrors('app bootstrap', runtimeErrors);
      } catch (err) {
        const msg = String(err?.message ?? err);
        if (msg.includes('STALE_FINGERPRINT:')) {
          fail(msg, 4);
        } else {
          fail(
            `level-editor canvas never became ready at ${targetUrl}: ${msg}; ${formatRuntimeErrors(runtimeErrors)}`,
          );
        }
        return;
      }

      for (const sc of selectedScenarios) {
        try {
          await verifyScenario(page, canvas, sc, UPDATE_BASELINE);
        } catch (err) {
          fail(
            `scenario ${sc.name} failed: ${err.message}; ${formatRuntimeErrors(runtimeErrors)}`,
          );
        }
      }

      try {
        assertZeroRuntimeErrors('visual baseline run', runtimeErrors);
      } catch (err) {
        fail(err.message);
      }
    });
  } finally {
    await cleanup();
  }
}

main().catch((err) => {
  fail(err?.stack || err?.message || String(err));
});
