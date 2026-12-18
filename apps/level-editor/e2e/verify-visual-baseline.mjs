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
  ensureXvfb,
  launchBrowser,
  startServer,
  waitFrames,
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

function parseArgs(argv) {
  let url = null;
  let build = false;
  let update = false;
  let scenario = null;
  for (let i = 2; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--update') {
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
    }
  }
  return { url, build, update, scenario };
}

function fail(message) {
  console.error(`BLOCKER: ${message}`);
  process.exitCode = 1;
}

async function verifyScenario(page, canvas, scenario, updateBaseline) {
  const baselinePng = path.join(BASELINE_DIR, `${scenario.name}.png`);
  const baselineJson = path.join(BASELINE_DIR, `${scenario.name}.json`);
  const actualPng = path.join(BASELINE_DIR, `${scenario.name}.actual.png`);
  const diffPng = path.join(BASELINE_DIR, `${scenario.name}.diff.png`);

  await scenario.setup(page);
  await waitFrames(page, SETTLE_FRAME_COUNT);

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
  const { url, build, update: UPDATE_BASELINE, scenario: scenarioFilter } =
    parseArgs(process.argv);
  const selectedScenarios = scenarioFilter
    ? SCENARIOS.filter((s) => s.name === scenarioFilter)
    : SCENARIOS;
  if (selectedScenarios.length === 0) {
    fail(
      `unknown --scenario=${scenarioFilter}. Available: ${SCENARIOS.map((s) => s.name).join(', ')}`,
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

  let server;
  try {
    server = await startServer({ appDir: SANDBOX_APP_DIR, url, build });
  } catch (err) {
    fail(err.message);
    return;
  }

  let browser;
  try {
    try {
      browser = await launchBrowser();
    } catch (err) {
      fail(
        `failed to launch Chromium (run "npm ci && npx playwright install chromium" in ${__dirname}): ${err.message}`,
      );
      return;
    }

    try {
      const page = await browser.newPage({ viewport: VIEWPORT });
      const errors = [];
      page.on('pageerror', (err) => errors.push(`pageerror: ${err.message}`));
      page.on('console', (msg) => {
        if (msg.type() === 'error') {
          const text = msg.text();
          if (!text.includes('.well-known/trunk/ws')) {
            errors.push(`console.error: ${text}`);
          }
        }
      });

      await page.goto(server.url, { waitUntil: 'load', timeout: 30_000 });

      let canvas;
      try {
        canvas = page.locator('#bevy-canvas, canvas').first();
        await canvas.waitFor({ state: 'visible', timeout: 30_000 });
        await page.getByText(/SVO Nodes:\s*[1-9]\d*/).waitFor({ timeout: 45_000 });
      } catch (err) {
        fail(
          `level-editor canvas never became ready at ${server.url}: ${err.message}`,
        );
        return;
      }

      for (const sc of selectedScenarios) {
        await verifyScenario(page, canvas, sc, UPDATE_BASELINE);
      }

      if (errors.length > 0) {
        fail(`console/page errors during visual baseline run:\n  ${errors.join('\n  ')}`);
      }
    } finally {
      await browser.close().catch(() => {});
    }
  } finally {
    await server.close().catch(() => {});
  }
}

main().catch((err) => {
  fail(`unexpected error: ${err.stack || err.message}`);
});
