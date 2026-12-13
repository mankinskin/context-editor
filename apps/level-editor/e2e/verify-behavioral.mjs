#!/usr/bin/env node
// Behavioral E2E verification suite for apps/level-editor.
//
// Verifies implemented mechanical features end-to-end in Chromium:
//   T1: Bootstrap & zero-error health (WASM/WebGPU/console)
//   T2: World preset cycling (Calibration Grid, Physics Drop, Terrain, Default Scene)
//   T3: Camera modes & normalized scroll-wheel zoom symmetry (Ortho & Orbit)
//   T4: Orbit/Ortho WASD + QE orbit_target movement
//   T5: RMB viewport drag onto interactive UI controls (slider, color picker, select)
//       — pointer capture, no browser context menu, no focus steal, clean drag reset
//   T6: EDIT <-> PLAY mode toggle (Tab) & Command Palette (Ctrl+K)
//   T7: Asset Blueprint Stamp + Undo/Redo round-trip
//
// Usage:
//   node verify-behavioral.mjs                        # serves prebuilt dist/
//   node verify-behavioral.mjs --build                # runs `trunk build` first
//   node verify-behavioral.mjs --url http://127.0.0.1:8090
//   node verify-behavioral.mjs --list                 # print test IDs and exit
//   node verify-behavioral.mjs --only T5              # run specific test(s)
//   node verify-behavioral.mjs --only T3,T4 --grep orbit

import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  ensureXvfb,
  launchBrowser,
  startServer,
  waitFrames,
  withQueryParams,
} from './lib/harness.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const APP_DIR = path.resolve(__dirname, '..');
const VIEWPORT = { width: 960, height: 540 };

function printUsage() {
  console.log(`Usage: node verify-behavioral.mjs [options]

Options:
  --list, -l           List available test IDs and exit without launching a browser
  --only, --test <ids> Run only specified test IDs (comma-separated or repeatable, e.g. --only T3,T5)
  --grep, -g <substr>  Run only tests whose ID or name matches substring (case-insensitive)
  --build              Run \`trunk build\` before serving dist/
  --url <url>          Reuse an already-running server URL instead of serving dist/
  --help, -h           Show this help message
`);
}

function parseArgs(argv) {
  let url = null;
  let build = false;
  let list = false;
  let help = false;
  const only = [];
  let grep = null;

  for (let i = 2; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--help' || arg === '-h') {
      help = true;
    } else if (arg === '--list' || arg === '-l') {
      list = true;
    } else if (arg === '--build') {
      build = true;
    } else if (arg === '--url' && argv[i + 1]) {
      url = argv[++i];
    } else if (arg.startsWith('--url=')) {
      url = arg.slice('--url='.length);
    } else if ((arg === '--only' || arg === '--test') && argv[i + 1]) {
      only.push(...argv[++i].split(',').map((s) => s.trim()).filter(Boolean));
    } else if (arg.startsWith('--only=')) {
      only.push(...arg.slice('--only='.length).split(',').map((s) => s.trim()).filter(Boolean));
    } else if (arg.startsWith('--test=')) {
      only.push(...arg.slice('--test='.length).split(',').map((s) => s.trim()).filter(Boolean));
    } else if ((arg === '--grep' || arg === '-g') && argv[i + 1]) {
      grep = argv[++i];
    } else if (arg.startsWith('--grep=')) {
      grep = arg.slice('--grep='.length);
    } else {
      throw new Error(`Unknown argument: ${arg} (use --help for usage)`);
    }
  }
  return { url, build, list, help, only, grep };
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

async function bootstrapApp(page) {
  const canvas = page.locator('#bevy-canvas');
  await canvas.waitFor({ state: 'visible', timeout: 30_000 });
  await page.getByText(/SVO Nodes:\s*[1-9]\d*/).waitFor({ timeout: 45_000 });
  await waitFrames(page, 2);
}

const TESTS = [
  {
    id: 'T1',
    name: 'Bootstrap & zero-error health',
    async fn(page) {
      const canvas = page.locator('#bevy-canvas');
      assert(await canvas.isVisible(), '#bevy-canvas is visible');
      const nodesText = await page.getByText(/SVO Nodes:\s*[1-9]\d*/).textContent();
      assert(nodesText && /SVO Nodes:\s*[1-9]\d*/.test(nodesText), `expected non-zero SVO nodes, got: ${nodesText}`);
    },
  },
  {
    id: 'T2',
    name: 'World preset cycling (Calibration Grid, Physics Drop, Terrain, Default Scene)',
    async fn(page) {
      for (const preset of ['Calibration Grid', 'Physics Drop', 'Terrain', 'Default Scene']) {
        await page.getByRole('button', { name: preset, exact: true }).click();
        await waitFrames(page, 2);
        const nodesText = await page.getByText(/SVO Nodes:\s*\d+/).textContent();
        assert(
          nodesText && /SVO Nodes:\s*[1-9]\d*/.test(nodesText),
          `expected non-zero SVO nodes after ${preset}, got: ${nodesText}`,
        );
      }
    },
  },
  {
    id: 'T3',
    name: 'Camera modes & normalized scroll-wheel zoom symmetry (Ortho & Orbit)',
    async fn(page) {
      const canvas = page.locator('#bevy-canvas');
      const box = await canvas.boundingBox();
      assert(box && box.width > 100 && box.height > 100, 'valid canvas bounding box');
      const cx = box.x + box.width * 0.5;
      const cy = box.y + box.height * 0.5;

      // Orthographic mode
      await page.getByRole('button', { name: 'Ortho', exact: true }).click();
      await waitFrames(page, 3);
      const orthoBefore = await readLabeledValue(page, 'Ortho Scale');
      assert(orthoBefore !== null && orthoBefore > 0, `expected Ortho Scale, got ${orthoBefore}`);

      await page.mouse.move(cx, cy);
      await page.mouse.wheel(0, -100);
      await waitFrames(page, 3);
      const orthoZoomedIn = await readLabeledValue(page, 'Ortho Scale');
      assert(
        orthoZoomedIn < orthoBefore && orthoZoomedIn > orthoBefore * 0.85,
        `expected gentle ~8% ortho zoom-in: before=${orthoBefore}, after=${orthoZoomedIn}`,
      );

      await page.mouse.wheel(0, 100);
      await waitFrames(page, 3);
      const orthoRoundTrip = await readLabeledValue(page, 'Ortho Scale');
      assert(
        Math.abs(orthoRoundTrip - orthoBefore) <= 0.15,
        `expected symmetric ortho zoom round-trip: before=${orthoBefore}, after=${orthoRoundTrip}`,
      );

      // Orbit mode
      await page.getByRole('button', { name: 'Orbit', exact: true }).click();
      await waitFrames(page, 3);
      const orbitBefore = await readLabeledValue(page, 'Orbit Distance');
      assert(orbitBefore !== null && orbitBefore > 0, `expected Orbit Distance, got ${orbitBefore}`);

      await page.mouse.move(cx, cy);
      await page.mouse.wheel(0, -100);
      await waitFrames(page, 3);
      const orbitZoomedIn = await readLabeledValue(page, 'Orbit Distance');
      assert(
        orbitZoomedIn < orbitBefore && orbitZoomedIn > orbitBefore * 0.85,
        `expected gentle ~8% orbit zoom-in: before=${orbitBefore}, after=${orbitZoomedIn}`,
      );

      await page.mouse.wheel(0, 100);
      await waitFrames(page, 3);
      const orbitRoundTrip = await readLabeledValue(page, 'Orbit Distance');
      assert(
        Math.abs(orbitRoundTrip - orbitBefore) <= 0.2,
        `expected symmetric orbit zoom round-trip: before=${orbitBefore}, after=${orbitRoundTrip}`,
      );
    },
  },
  {
    id: 'T4',
    name: 'Orbit WASD + QE moves orbit_target horizontally and vertically',
    async fn(page) {
      await page.getByRole('button', { name: 'Orbit', exact: true }).click();
      await waitFrames(page, 2);
      const canvas = page.locator('#bevy-canvas');
      const box = await canvas.boundingBox();
      await page.mouse.click(box.x + box.width * 0.5, box.y + box.height * 0.5);
      await waitFrames(page, 2);

      const before = await readOrbitTarget(page);
      assert(before !== null, 'Orbit Target readable before movement');

      await page.keyboard.down('KeyW');
      await page.keyboard.down('KeyE');
      await waitFrames(page, 5);
      await page.keyboard.up('KeyW');
      await page.keyboard.up('KeyE');
      await waitFrames(page, 2);

      const after = await readOrbitTarget(page);
      assert(after !== null, 'Orbit Target readable after movement');
      const horizDelta = Math.hypot(after.x - before.x, after.z - before.z);
      const vertDelta = after.y - before.y;
      assert(horizDelta > 0.2, `expected horizontal orbit_target delta > 0.2, got ${horizDelta.toFixed(3)}`);
      assert(vertDelta > 0.2, `expected +Y orbit_target delta > 0.2, got ${vertDelta.toFixed(3)}`);
    },
  },
  {
    id: 'T5',
    name: 'RMB viewport drag onto slider/color/select blocks contextmenu & focus steal',
    async fn(page) {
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
        await el.scrollIntoViewIfNeeded();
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

        await page.mouse.move(tbox.x + tbox.width * 0.5, tbox.y + tbox.height * 0.5, { steps: 4 });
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
    },
  },
  {
    id: 'T6',
    name: 'EDIT <-> PLAY toggle (Tab) and Command Palette (Ctrl+K)',
    async fn(page) {
      const editBtn = page.getByRole('button', { name: /EDIT\s+Tab/ });
      assert(await editBtn.isVisible(), 'starts in EDIT mode');

      await page.keyboard.press('Tab');
      await editBtn.waitFor({ state: 'hidden', timeout: 5_000 });

      await page.keyboard.press('Tab');
      await editBtn.waitFor({ state: 'visible', timeout: 5_000 });

      await page.locator('#btn-open-palette').dispatchEvent('click');
      const paletteInput = page.locator('input[placeholder="Type a command..."]').first();
      await paletteInput.waitFor({ state: 'visible', timeout: 5_000 });

      await page.keyboard.press('Escape');
      await paletteInput.waitFor({ state: 'hidden', timeout: 5_000 });
    },
  },
  {
    id: 'T7',
    name: 'Asset Blueprint Stamp + Undo/Redo round-trip',
    async fn(page) {
      const undoBtn = page.getByRole('button', { name: /Undo \(\d+\)/ });
      const undoBefore = parseInt((await undoBtn.textContent()).match(/\((\d+)\)/)[1], 10);

      const stampBtn = page.getByRole('button', { name: 'Stamp', exact: true }).first();
      await stampBtn.click();
      await page
        .getByRole('button', { name: new RegExp(`Undo \\(${undoBefore + 1}\\)`) })
        .waitFor({ timeout: 5_000 });

      await undoBtn.click();
      await page.getByRole('button', { name: /Redo \([1-9]\d*\)/ }).waitFor({ timeout: 5_000 });
    },
  },
  {
    id: 'T8',
    name: 'Dynamic Entities preset, Blueprint Spawn Entity, Bake -> World & Undo',
    async fn(page) {
      // Load Dynamic Entities showcase preset.
      await page.getByRole('button', { name: 'Dynamic Entities', exact: true }).click();
      await waitFrames(page, 6);

      // Select one of the shared-asset dynamic entities from Scene Entities.
      await page.getByRole('button', { name: 'Shared Crate A (1.0x)', exact: true }).click();
      await waitFrames(page, 4);

      // Voxel Volume Instance inspector section should appear and Bake button should enable.
      const bakeBtn = page.locator('#btn-sel-bake');
      await bakeBtn.waitFor({ state: 'visible', timeout: 5_000 });
      assert(!(await bakeBtn.isDisabled()), 'Bake -> World should be enabled for selected VoxelVolumeInstance');

      // Bake into static world SVO and verify Undo restores the entity.
      await bakeBtn.click();
      await waitFrames(page, 4);
      const undoBtn = page.getByRole('button', { name: /Undo \([1-9]\d*\)/ });
      await undoBtn.waitFor({ timeout: 5_000 });
      await undoBtn.click();
      await waitFrames(page, 4);

      // Toggle Asset Browser to Spawn Entity mode and spawn a blueprint as a dynamic entity.
      const modeBtn = page.locator('#btn-bp-spawn-mode');
      await modeBtn.click();
      await waitFrames(page, 2);
      const spawnBtn = page.getByRole('button', { name: 'Spawn', exact: true }).first();
      await spawnBtn.waitFor({ state: 'visible', timeout: 5_000 });
      await spawnBtn.click();
      await waitFrames(page, 4);
      assert(!(await bakeBtn.isDisabled()), 'Newly spawned blueprint entity should be selected and bakeable');
    },
  },
  {
    id: 'T9',
    name: 'Graphics Debugger HUD telemetry & SceneManifest Save/Load round-trip',
    async fn(page) {
      // Load Dynamic Entities so TLAS has active instances and deduplicated slabs.
      await page.getByRole('button', { name: 'Dynamic Entities', exact: true }).click();
      await waitFrames(page, 10);

      // Verify TLAS & Pool Telemetry section exists and reports live instances.
      await page.getByText('TLAS & Pool Telemetry').click();
      await waitFrames(page, 6);
      await page.getByText('Instances').waitFor({ state: 'visible', timeout: 5_000 });

      // Save full SceneManifest (.ctxscene), wipe world with Empty preset, then Load Scene back.
      await page.locator('#btn-save-scene').click();
      await waitFrames(page, 4);
      await page.getByRole('button', { name: 'Empty', exact: true }).click();
      await waitFrames(page, 6);
      await page.locator('#btn-load-scene').click();
      await waitFrames(page, 8);

      // Restored dynamic entity from SceneManifest should appear in Scene Entities tree.
      await page
        .getByRole('button', { name: 'Shared Crate A (1.0x)', exact: true })
        .waitFor({ state: 'visible', timeout: 5_000 });

      // Cycle debug visualization mode back to Lit after testing Normals.
      const debugSelect = page.locator('select', {
        has: page.locator('option', { hasText: 'Normals' }),
      });
      await debugSelect.selectOption({ label: 'Normals' });
      await waitFrames(page, 4);
      await debugSelect.selectOption({ label: 'Lit' });
      await waitFrames(page, 4);
    },
  },
];

function selectTests(only, grep) {
  let selected = TESTS;
  if (only.length > 0) {
    const wanted = new Set(only.map((id) => id.toUpperCase()));
    const known = new Set(TESTS.map((t) => t.id.toUpperCase()));
    const unknown = [...wanted].filter((id) => !known.has(id));
    if (unknown.length > 0) {
      throw new Error(
        `Unknown test ID(s): ${unknown.join(', ')}. Available: ${TESTS.map((t) => t.id).join(', ')}`,
      );
    }
    selected = selected.filter((t) => wanted.has(t.id.toUpperCase()));
  }
  if (grep) {
    const needle = grep.toLowerCase();
    selected = selected.filter(
      (t) => t.id.toLowerCase().includes(needle) || t.name.toLowerCase().includes(needle),
    );
  }
  return selected;
}

async function runTests(page, errors, selectedTests) {
  const results = [];
  for (const t of selectedTests) {
    const label = `${t.id}: ${t.name}`;
    const startErrs = errors.length;
    const t0 = Date.now();
    try {
      await t.fn(page);
      const newErrs = errors.slice(startErrs);
      if (newErrs.length > 0) {
        throw new Error(`Console/page errors during ${label}:\n  ${newErrs.join('\n  ')}`);
      }
      const elapsed = Date.now() - t0;
      results.push({ name: label, ok: true });
      console.log(`  PASS  ${label} (${elapsed}ms)`);
    } catch (err) {
      const elapsed = Date.now() - t0;
      results.push({ name: label, ok: false, err });
      console.error(`  FAIL  ${label} (${elapsed}ms): ${err.message}`);
    }
  }
  return results;
}

async function main() {
  const args = parseArgs(process.argv);
  if (args.help) {
    printUsage();
    return;
  }
  if (args.list) {
    for (const t of TESTS) {
      console.log(`${t.id}  ${t.name}`);
    }
    return;
  }

  const selectedTests = selectTests(args.only, args.grep);
  if (selectedTests.length === 0) {
    throw new Error('No tests matched the given filter.');
  }

  ensureXvfb();

  const server = await startServer({
    appDir: APP_DIR,
    url: args.url,
    build: args.build,
  });
  const targetUrl = withQueryParams(server.url, { e2e: '1' });

  let browser;
  const cleanup = async () => {
    if (browser) {
      const b = browser;
      browser = null;
      await b.close().catch(() => {});
    }
    await server.close().catch(() => {});
  };
  process.once('SIGINT', () => {
    cleanup().finally(() => process.exit(130));
  });
  process.once('SIGTERM', () => {
    cleanup().finally(() => process.exit(143));
  });

  try {
    browser = await launchBrowser();
    const page = await browser.newPage({ viewport: VIEWPORT });

    const errors = [];
    page.on('pageerror', (err) => errors.push(`pageerror: ${err.message}`));
    page.on('console', (msg) => {
      const text = msg.text();
      if (msg.type() === 'error') {
        if (!text.includes('.well-known/trunk/ws')) {
          errors.push(`console.error: ${text}`);
        }
      } else if (/panicked at/i.test(text)) {
        errors.push(`wasm-panic: ${text}`);
      }
    });

    const suiteStart = Date.now();
    console.log(
      `Running ${selectedTests.length}/${TESTS.length} behavioral E2E test(s) against ${targetUrl} ...`,
    );
    await page.goto(targetUrl, { waitUntil: 'load', timeout: 30_000 });
    await bootstrapApp(page);
    if (errors.length > 0) {
      throw new Error(`Errors during app bootstrap:\n  ${errors.join('\n  ')}`);
    }

    const results = await runTests(page, errors, selectedTests);
    const failed = results.filter((r) => !r.ok);
    const totalMs = Date.now() - suiteStart;
    console.log(
      `\nSummary: ${results.length - failed.length}/${results.length} passed in ${(totalMs / 1000).toFixed(1)}s.`,
    );
    if (failed.length > 0) process.exitCode = 1;
  } finally {
    await cleanup();
  }
}

main().catch((err) => {
  console.error(`FATAL: ${err.message}`);
  process.exitCode = 1;
});
