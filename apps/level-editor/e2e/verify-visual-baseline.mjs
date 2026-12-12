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

import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const SANDBOX_APP_DIR = path.resolve(__dirname, '..');
const BASELINE_DIR = path.join(__dirname, 'baselines');
const BASELINE_NAME = 'sandbox-default-scene';
const BASELINE_PNG = path.join(BASELINE_DIR, `${BASELINE_NAME}.png`);
const BASELINE_JSON = path.join(BASELINE_DIR, `${BASELINE_NAME}.json`);
const ACTUAL_PNG = path.join(BASELINE_DIR, `${BASELINE_NAME}.actual.png`);
const DIFF_PNG = path.join(BASELINE_DIR, `${BASELINE_NAME}.diff.png`);

const TRUNK_PORT = 8090; // must match apps/level-editor/Trunk.toml [serve].port
const BASE_URL = `http://127.0.0.1:${TRUNK_PORT}`;
const VIEWPORT = { width: 960, height: 640 };
const SERVER_READY_TIMEOUT_MS = 60_000;
const SETTLE_FRAME_COUNT = 30; // frames to await after canvas appears
const CHANNEL_TOLERANCE = 6; // per-channel delta allowed for driver/AA variance
const MAX_MISMATCH_RATIO = 0.01; // up to 1.0% differing pixels allowed
const UPDATE_BASELINE = process.argv.includes('--update');

function fail(message) {
  console.error(`BLOCKER: ${message}`);
  process.exitCode = 1;
}

function waitForServer(url, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  return new Promise((resolve, reject) => {
    const attempt = () => {
      const req = http.get(url, (res) => {
        res.resume();
        resolve();
      });
      req.on('error', () => {
        if (Date.now() > deadline) {
          reject(
            new Error(
              `trunk serve did not respond at ${url} within ${timeoutMs}ms`,
            ),
          );
          return;
        }
        setTimeout(attempt, 500);
      });
    };
    attempt();
  });
}

async function main() {
  mkdirSync(BASELINE_DIR, { recursive: true });

  let trunkProc;
  try {
    trunkProc = spawn('trunk', ['serve', '--port', String(TRUNK_PORT)], {
      cwd: SANDBOX_APP_DIR,
      stdio: ['ignore', 'pipe', 'pipe'],
    });
  } catch (err) {
    fail(
      `failed to spawn "trunk serve" (is trunk installed and on PATH?): ${err.message}`,
    );
    return;
  }

  let trunkStderr = '';
  trunkProc.stderr?.on('data', (chunk) => {
    trunkStderr += chunk.toString();
  });

  const trunkExitedEarly = new Promise((resolve) => {
    trunkProc.once('exit', (code, signal) => resolve({ code, signal }));
  });

  try {
    const readyOrExit = await Promise.race([
      waitForServer(BASE_URL, SERVER_READY_TIMEOUT_MS).then(() => 'ready'),
      trunkExitedEarly.then((r) => ({ exitedEarly: r })),
    ]);

    if (readyOrExit && readyOrExit.exitedEarly) {
      const { code, signal } = readyOrExit.exitedEarly;
      fail(
        `trunk serve exited before the server became ready (code=${code}, signal=${signal}). stderr:\n${trunkStderr}`,
      );
      return;
    }

    let chromium;
    try {
      ({ chromium } = await import('@playwright/test'));
    } catch (err) {
      fail(
        `@playwright/test is not installed in ${path.join(
          __dirname,
        )} — run "npm install" in this directory first: ${err.message}`,
      );
      return;
    }

    let browser;
    try {
      browser = await chromium.launch({ headless: true });
    } catch (err) {
      fail(
        `failed to launch headless Chromium (browser binaries may be missing — run "npx playwright install chromium"): ${err.message}`,
      );
      return;
    }

    try {
      const page = await browser.newPage({ viewport: VIEWPORT });
      await page.goto(BASE_URL, { waitUntil: 'load', timeout: 30_000 });

      let canvas;
      try {
        canvas = page.locator('canvas').first();
        await canvas.waitFor({ state: 'attached', timeout: 30_000 });
      } catch (err) {
        fail(
          `sandbox-app canvas never appeared within 30s at ${BASE_URL}: ${err.message}`,
        );
        return;
      }

      // Wait for SETTLE_FRAME_COUNT animation frames so at least one full
      // svo_paged_upload_system → double_buffer_swap_system cycle has run
      // before capture (see module doc above).
      await page.evaluate((frames) => {
        return new Promise((resolve) => {
          let remaining = frames;
          function step() {
            remaining -= 1;
            if (remaining <= 0) {
              resolve();
            } else {
              requestAnimationFrame(step);
            }
          }
          requestAnimationFrame(step);
        });
      }, SETTLE_FRAME_COUNT);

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
      await browser.close();
    }
  } finally {
    trunkProc.kill();
  }
}

main().catch((err) => {
  fail(`unexpected error: ${err.stack || err.message}`);
});
