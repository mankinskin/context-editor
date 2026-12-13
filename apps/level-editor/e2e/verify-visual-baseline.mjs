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
const BASELINE_NAME = 'sandbox-default-scene';
const BASELINE_PNG = path.join(BASELINE_DIR, `${BASELINE_NAME}.png`);
const BASELINE_JSON = path.join(BASELINE_DIR, `${BASELINE_NAME}.json`);
const ACTUAL_PNG = path.join(BASELINE_DIR, `${BASELINE_NAME}.actual.png`);
const DIFF_PNG = path.join(BASELINE_DIR, `${BASELINE_NAME}.diff.png`);

const VIEWPORT = { width: 960, height: 640 };
const SETTLE_FRAME_COUNT = 15; // frames to await after SVO nodes appear
const CHANNEL_TOLERANCE = 6; // per-channel delta allowed for driver/AA variance
const MAX_MISMATCH_RATIO = 0.01; // up to 1.0% differing pixels allowed

function parseArgs(argv) {
  let url = null;
  let build = false;
  let update = false;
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
    }
  }
  return { url, build, update };
}

function fail(message) {
  console.error(`BLOCKER: ${message}`);
  process.exitCode = 1;
}

async function main() {
  const { url, build, update: UPDATE_BASELINE } = parseArgs(process.argv);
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

      // Wait for SETTLE_FRAME_COUNT animation frames so at least one full
      // svo_paged_upload_system → double_buffer_swap_system cycle has run
      // before capture (see module doc above).
      await waitFrames(page, SETTLE_FRAME_COUNT);

      const capture = await canvas.screenshot();
      const hash = createHash('sha256').update(capture).digest('hex');

      if (UPDATE_BASELINE || !existsSync(BASELINE_PNG) || !existsSync(BASELINE_JSON)) {
        writeFileSync(BASELINE_PNG, capture);
        writeFileSync(
          BASELINE_JSON,
          JSON.stringify(
            {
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
          `Baseline ${UPDATE_BASELINE ? 'updated' : 'created'}: ${BASELINE_PNG} (sha256=${hash}).`,
        );
        return;
      }

      const baselineMeta = JSON.parse(readFileSync(BASELINE_JSON, 'utf8'));
      if (hash === baselineMeta.sha256) {
        console.log(
          `Visual baseline verified (exact match): ${BASELINE_NAME} (sha256=${hash}).`,
        );
        return;
      }

      const baselineBytes = readFileSync(BASELINE_PNG);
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
        writeFileSync(ACTUAL_PNG, capture);
        fail(
          `visual baseline dimension mismatch for ${BASELINE_NAME}: expected ${diffResult.expSize.join('x')}, got ${diffResult.actSize.join('x')}. Actual written to ${ACTUAL_PNG}.`,
        );
      } else if (diffResult.mismatchRatio <= MAX_MISMATCH_RATIO) {
        console.log(
          `Visual baseline verified within tolerance: ${BASELINE_NAME} ` +
            `(mismatched=${(diffResult.mismatchRatio * 100).toFixed(3)}% <= ${(MAX_MISMATCH_RATIO * 100).toFixed(1)}%, MAE=${diffResult.meanAbsError.toFixed(2)}).`,
        );
      } else {
        writeFileSync(ACTUAL_PNG, capture);
        const diffBase64 = diffResult.diffDataUrl.replace(/^data:image\/png;base64,/, '');
        writeFileSync(DIFF_PNG, Buffer.from(diffBase64, 'base64'));
        fail(
          `visual baseline mismatch for ${BASELINE_NAME}: ${(diffResult.mismatchRatio * 100).toFixed(2)}% pixels differed ` +
            `(${diffResult.mismatched}/${diffResult.totalPixels}, MAE=${diffResult.meanAbsError.toFixed(2)}). ` +
            `Actual written to ${ACTUAL_PNG} and diff written to ${DIFF_PNG}. Re-run with --update if intentional.`,
        );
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
