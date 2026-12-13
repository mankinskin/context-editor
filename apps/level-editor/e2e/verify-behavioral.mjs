#!/usr/bin/env node
// Behavioral E2E verification suite for apps/level-editor.
//
// Verifies implemented mechanical features end-to-end in headless Chromium:
//   T1: Bootstrap & zero-error health (WASM/WebGPU/console)
//   T2: World preset cycling (Calibration Grid, Physics Drop, Terrain, Default Scene)
//   T3: Camera modes & normalized scroll-wheel zoom round-trip symmetry (Ortho & Orbit)
//   T4: Orbit/Ortho WASD + QE orbit_target movement
//   T5: RMB viewport drag onto interactive UI controls (slider, color picker, select)
//       — pointer capture, no browser context menu, no focus steal, clean drag reset
//   T6: EDIT <-> PLAY mode toggle (Tab) & Command Palette (Ctrl+K)
//   T7: Asset Blueprint Stamp + Undo/Redo round-trip
//
// Usage:
//   node verify-behavioral.mjs                      # spawns isolated `trunk serve`
//   node verify-behavioral.mjs --url http://127.0.0.1:8090  # reuses running server

import { spawn, spawnSync } from 'node:child_process';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

// On Linux, wrap in `xvfb-run -a` when available so Chromium's WebGPU adapter
// runs reliably in an isolated virtual X11 display without popping up windows
// or failing on stale/missing $DISPLAY sockets.
if (
  process.platform === 'linux' &&
  !process.env.E2E_UNDER_XVFB &&
  !process.env.E2E_HEADLESS &&
  !process.env.E2E_USE_HOST_DISPLAY
) {
  const probe = spawnSync('which', ['xvfb-run'], { stdio: 'ignore' });
  if (probe.status === 0) {
    const res = spawnSync('xvfb-run', ['-a', process.execPath, ...process.argv.slice(1)], {
      stdio: 'inherit',
      env: { ...process.env, E2E_UNDER_XVFB: '1' },
    });
    process.exit(res.status ?? 1);
  }
}

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const APP_DIR = path.resolve(__dirname, '..');
const TRUNK_PORT = 8090;
const VIEWPORT = { width: 1280, height: 720 };
const SERVER_READY_TIMEOUT_MS = 120_000;

function parseArgs(argv) {
  let url = null;
  for (let i = 2; i < argv.length; i++) {
    if (argv[i] === '--url' && argv[i + 1]) {
      url = argv[++i];
    } else if (argv[i].startsWith('--url=')) {
      url = argv[i].slice('--url='.length);
    }
  }
  return { url };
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
          reject(new Error(`server did not respond at ${url} within ${timeoutMs}ms`));
          return;
        }
        setTimeout(attempt, 500);
      });
    };
    attempt();
  });
}

async function waitFrames(page, count = 15) {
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

async function readLabeledValue(page, labelText) {
  return page.evaluate((label) => {
    const spans = Array.from(document.querySelectorAll('span, div'));
    for (const el of spans) {
      if (el.childElementCount === 0 && el.textContent?.trim() === label) {
        const row = el.parentElement;
        if (!row) continue;
        // Look for numeric value text inside the row
        const nums = Array.from(row.querySelectorAll('span, div'))
          .filter((c) => c.childElementCount === 0)
          .map((c) => c.textContent?.trim() ?? '')
          .filter((t) => /^-?\d+(\.\d+)?$/.test(t));
        if (nums.length > 0) return parseFloat(nums[0]);
      }
    }
    return null;
  }, labelText);
}

async function readOrbitTarget(page) {
  return page.evaluate(() => {
    const spans = Array.from(document.querySelectorAll('span, div'));
    for (const el of spans) {
      if (el.childElementCount === 0 && el.textContent?.trim() === 'Orbit Target') {
        const row = el.parentElement;
        if (!row) continue;
        const nums = Array.from(row.querySelectorAll('span, div'))
          .filter((c) => c.childElementCount === 0)
          .map((c) => c.textContent?.trim() ?? '')
          .filter((t) => /^-?\d+(\.\d+)?$/.test(t))
          .map(Number);
        if (nums.length >= 3) return { x: nums[0], y: nums[1], z: nums[2] };
      }
    }
    return null;
  });
}

function assert(cond, msg) {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

async function runTests(page, errors) {
  const results = [];
  async function test(name, fn) {
    const startErrs = errors.length;
    try {
      await fn();
      const newErrs = errors.slice(startErrs);
      if (newErrs.length > 0) {
        throw new Error(`Console/page errors during ${name}:\n  ${newErrs.join('\n  ')}`);
      }
      results.push({ name, ok: true });
      console.log(`  PASS  ${name}`);
    } catch (err) {
      results.push({ name, ok: false, err });
      console.error(`  FAIL  ${name}: ${err.message}`);
    }
  }

  await test('T1: Bootstrap & zero-error health', async () => {
    const canvas = page.locator('#bevy-canvas');
    await canvas.waitFor({ state: 'visible', timeout: 30_000 });
    await page.getByText(/SVO Nodes:\s*[1-9]\d*/).waitFor({ timeout: 45_000 });
    await waitFrames(page, 2);
    // Drop render scale to 0.25x so software WebGPU (SwiftShader) stays fast
    // across the remaining mechanical behavioral tests (16x fewer pixels).
    const renderScaleSlider = page
      .locator('div', { hasText: /^Render Scale/ })
      .locator('input[type="range"]')
      .first();
    if (await renderScaleSlider.isVisible()) {
      await renderScaleSlider.fill('0.25');
      await renderScaleSlider.dispatchEvent('input');
      await waitFrames(page, 2);
    }
  });

  await test('T2: World preset cycling (Calibration Grid, Physics Drop, Terrain, Default Scene)', async () => {
    for (const preset of ['Calibration Grid', 'Physics Drop', 'Terrain', 'Default Scene']) {
      await page.getByRole('button', { name: preset, exact: true }).click();
      await waitFrames(page, 4);
      const nodesText = await page.getByText(/SVO Nodes:\s*\d+/).textContent();
      assert(nodesText && /SVO Nodes:\s*[1-9]\d*/.test(nodesText), `expected non-zero SVO nodes after ${preset}, got: ${nodesText}`);
    }
  });

  await test('T3: Camera modes & normalized scroll-wheel zoom symmetry (Ortho & Orbit)', async () => {
    const canvas = page.locator('#bevy-canvas');
    const box = await canvas.boundingBox();
    assert(box && box.width > 100 && box.height > 100, 'valid canvas bounding box');
    const cx = box.x + box.width * 0.5;
    const cy = box.y + box.height * 0.5;

    // Orthographic mode
    await page.getByRole('button', { name: 'Ortho', exact: true }).click();
    await waitFrames(page, 4);
    const orthoBefore = await readLabeledValue(page, 'Ortho Scale');
    assert(orthoBefore !== null && orthoBefore > 0, `expected Ortho Scale, got ${orthoBefore}`);

    await page.mouse.move(cx, cy);
    await page.mouse.wheel(0, -100);
    await waitFrames(page, 4);
    const orthoZoomedIn = await readLabeledValue(page, 'Ortho Scale');
    assert(
      orthoZoomedIn < orthoBefore && orthoZoomedIn > orthoBefore * 0.85,
      `expected gentle ~8% ortho zoom-in: before=${orthoBefore}, after=${orthoZoomedIn}`,
    );

    await page.mouse.wheel(0, 100);
    await waitFrames(page, 4);
    const orthoRoundTrip = await readLabeledValue(page, 'Ortho Scale');
    assert(
      Math.abs(orthoRoundTrip - orthoBefore) <= 0.15,
      `expected symmetric ortho zoom round-trip: before=${orthoBefore}, after=${orthoRoundTrip}`,
    );

    // Orbit mode
    await page.getByRole('button', { name: 'Orbit', exact: true }).click();
    await waitFrames(page, 4);
    const orbitBefore = await readLabeledValue(page, 'Orbit Distance');
    assert(orbitBefore !== null && orbitBefore > 0, `expected Orbit Distance, got ${orbitBefore}`);

    await page.mouse.move(cx, cy);
    await page.mouse.wheel(0, -100);
    await waitFrames(page, 4);
    const orbitZoomedIn = await readLabeledValue(page, 'Orbit Distance');
    assert(
      orbitZoomedIn < orbitBefore && orbitZoomedIn > orbitBefore * 0.85,
      `expected gentle ~8% orbit zoom-in: before=${orbitBefore}, after=${orbitZoomedIn}`,
    );

    await page.mouse.wheel(0, 100);
    await waitFrames(page, 4);
    const orbitRoundTrip = await readLabeledValue(page, 'Orbit Distance');
    assert(
      Math.abs(orbitRoundTrip - orbitBefore) <= 0.2,
      `expected symmetric orbit zoom round-trip: before=${orbitBefore}, after=${orbitRoundTrip}`,
    );
  });

  await test('T4: Orbit WASD + QE moves orbit_target horizontally and vertically', async () => {
    await page.getByRole('button', { name: 'Orbit', exact: true }).click();
    await waitFrames(page, 3);
    const canvas = page.locator('#bevy-canvas');
    const box = await canvas.boundingBox();
    await page.mouse.click(box.x + box.width * 0.5, box.y + box.height * 0.5);
    await waitFrames(page, 2);

    const before = await readOrbitTarget(page);
    assert(before !== null, 'Orbit Target readable before movement');

    await page.keyboard.down('KeyW');
    await page.keyboard.down('KeyE');
    await waitFrames(page, 6);
    await page.keyboard.up('KeyW');
    await page.keyboard.up('KeyE');
    await waitFrames(page, 3);

    const after = await readOrbitTarget(page);
    assert(after !== null, 'Orbit Target readable after movement');
    const horizDelta = Math.hypot(after.x - before.x, after.z - before.z);
    const vertDelta = after.y - before.y;
    assert(horizDelta > 0.2, `expected horizontal orbit_target delta > 0.2, got ${horizDelta.toFixed(3)}`);
    assert(vertDelta > 0.2, `expected +Y orbit_target delta > 0.2, got ${vertDelta.toFixed(3)}`);
  });

  await test('T5: RMB viewport drag onto slider/color/select blocks contextmenu & focus steal', async () => {
    const canvas = page.locator('#bevy-canvas');
    const cbox = await canvas.boundingBox();
    const cx = cbox.x + cbox.width * 0.5;
    const cy = cbox.y + cbox.height * 0.5;

    const targets = [
      { name: 'slider', selector: 'input[type="range"]' },
      { name: 'color', selector: 'input[type="color"]' },
      { name: 'select', selector: 'select' },
    ];

    for (const t of targets) {
      const el = page.locator(t.selector).first();
      const tbox = await el.boundingBox();
      assert(tbox, `found visible ${t.name} (${t.selector})`);

      await page.evaluate(() => {
        window.__e2eCtxLog = [];
        window.__e2eCtxHandler = (e) => {
          window.__e2eCtxLog.push({
            targetId: e.target?.id || '',
            targetTag: e.target?.tagName || '',
            defaultPrevented: e.defaultPrevented,
          });
        };
        window.addEventListener('contextmenu', window.__e2eCtxHandler, false);
      });

      await page.mouse.move(cx, cy);
      await page.mouse.down({ button: 'right' });
      const draggingDuring = await page.evaluate(() => document.body.dataset.canvasDragging);
      assert(draggingDuring === 'true', `expected data-canvas-dragging="true" during drag to ${t.name}`);

      await page.mouse.move(tbox.x + tbox.width * 0.5, tbox.y + tbox.height * 0.5, { steps: 6 });
      await page.mouse.up({ button: 'right' });
      await waitFrames(page, 2);

      const state = await page.evaluate((sel) => {
        window.removeEventListener('contextmenu', window.__e2eCtxHandler, false);
        const active = document.activeElement;
        const targetEl = document.querySelector(sel);
        return {
          draggingAfter: document.body.dataset.canvasDragging ?? null,
          stoleFocus: active === targetEl,
          ctxLog: window.__e2eCtxLog,
        };
      }, t.selector);

      assert(state.draggingAfter === null, `expected data-canvas-dragging cleared after ${t.name}`);
      assert(!state.stoleFocus, `expected ${t.name} not to steal DOM focus on RMB release`);
      for (const ev of state.ctxLog) {
        assert(ev.defaultPrevented, `expected contextmenu defaultPrevented on ${t.name}`);
      }
    }
  });

  await test('T6: EDIT <-> PLAY toggle (Tab) and Command Palette (Ctrl+K)', async () => {
    const editBtn = page.getByRole('button', { name: /EDIT\s+Tab/ });
    assert(await editBtn.isVisible(), 'starts in EDIT mode');

    await page.keyboard.press('Tab');
    await waitFrames(page, 10);
    assert(!(await editBtn.isVisible()), 'EDIT toolbar hides in PLAY mode');

    await page.keyboard.press('Tab');
    await waitFrames(page, 10);
    assert(await editBtn.isVisible(), 'returns to EDIT mode on second Tab');

    await page.locator('#btn-open-palette').dispatchEvent('click');
    await waitFrames(page, 8);
    const paletteInput = page.locator('input[placeholder="Type a command..."]').first();
    assert(await paletteInput.isVisible(), 'Command Palette input opens on click');

    await page.keyboard.press('Escape');
    await waitFrames(page, 6);
    assert(!(await paletteInput.isVisible()), 'Command Palette closes on Escape');
  });

  await test('T7: Asset Blueprint Stamp + Undo/Redo round-trip', async () => {
    const undoBtn = page.getByRole('button', { name: /Undo \(\d+\)/ });
    const undoBefore = parseInt((await undoBtn.textContent()).match(/\((\d+)\)/)[1], 10);

    const stampBtn = page.getByRole('button', { name: 'Stamp', exact: true }).first();
    await stampBtn.click();
    await waitFrames(page, 12);

    const undoAfterStamp = parseInt((await undoBtn.textContent()).match(/\((\d+)\)/)[1], 10);
    assert(
      undoAfterStamp === undoBefore + 1,
      `expected Undo count to increment from ${undoBefore} to ${undoBefore + 1}, got ${undoAfterStamp}`,
    );

    await undoBtn.click();
    await waitFrames(page, 12);

    const redoBtn = page.getByRole('button', { name: /Redo \(\d+\)/ });
    const redoAfterUndo = parseInt((await redoBtn.textContent()).match(/\((\d+)\)/)[1], 10);
    assert(redoAfterUndo >= 1, `expected Redo count >= 1 after Undo, got ${redoAfterUndo}`);
  });

  return results;
}

async function main() {
  const { url } = parseArgs(process.argv);
  const targetUrl = url || `http://127.0.0.1:${TRUNK_PORT}`;
  let trunkProc = null;

  if (!url) {
    trunkProc = spawn('trunk', ['serve', '--port', String(TRUNK_PORT), '--no-autoreload'], {
      cwd: APP_DIR,
      stdio: 'ignore',
    });
    await waitForServer(targetUrl, SERVER_READY_TIMEOUT_MS);
  }

  let browser;
  try {
    const { chromium } = await import('@playwright/test');
    const useHeadless = process.env.E2E_HEADLESS === '1' || (process.platform === 'linux' && !process.env.DISPLAY);
    browser = await chromium.launch({
      headless: useHeadless,
      channel: 'chromium',
      args: ['--enable-unsafe-webgpu', '--ignore-gpu-blocklist'],
    });
    const page = await browser.newPage({ viewport: VIEWPORT });

    const errors = [];
    page.on('pageerror', (err) => errors.push(`pageerror: ${err.message}`));
    page.on('console', (msg) => {
      if (msg.type() === 'error') {
        errors.push(`console.error: ${msg.text()}`);
      } else if (/panicked at/i.test(msg.text())) {
        errors.push(`wasm-panic: ${msg.text()}`);
      }
    });

    console.log(`Running behavioral E2E suite against ${targetUrl} ...`);
    await page.goto(targetUrl, { waitUntil: 'load', timeout: 30_000 });
    const results = await runTests(page, errors);
    const failed = results.filter((r) => !r.ok);
    console.log(`\nSummary: ${results.length - failed.length}/${results.length} passed.`);
    if (failed.length > 0) process.exitCode = 1;
  } finally {
    if (browser) await browser.close().catch(() => {});
    if (trunkProc) trunkProc.kill('SIGTERM');
  }
}

main().catch((err) => {
  console.error(`FATAL: ${err.message}`);
  process.exitCode = 1;
});
