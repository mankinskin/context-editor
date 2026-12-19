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

import { mkdirSync } from 'node:fs';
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
  withQueryParams,
  withWarmContext,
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
      throw new Error(`INVALID_CLI: Unknown argument: ${arg} (use --help for usage)`);
    }
  }
  return { url, build, list, help, only, grep };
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

function assert(cond, msg) {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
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
    verifyBuildFingerprint(path.join(APP_DIR, 'dist'), expectedFingerprint, snap.build_fingerprint, {
      checkSidecar: hasLocalDist,
    });
  }
  await waitForEditorFrames(page, snap.frame, 2, 'initial app boot');
  return readSnapshot(page);
}

const TESTS = [
  {
    id: 'T1',
    name: 'Bootstrap & zero-error health',
    async fn(page) {
      const canvas = page.locator('#bevy-canvas');
      assert(await canvas.isVisible(), '#bevy-canvas is visible');
      const snap = await readSnapshot(page);
      assert(snap && snap.svo_nodes > 0, `expected non-zero svo_nodes, got: ${snap?.svo_nodes}`);
      assert(snap.build_fingerprint && snap.build_fingerprint.length > 0, 'expected non-empty build_fingerprint');
      assert(snap.editor_enabled === true, `expected editor_enabled=true at boot, got: ${snap.editor_enabled}`);
    },
  },
  {
    id: 'T2',
    name: 'World preset cycling (Calibration Grid, Physics Drop, Terrain, Default Scene)',
    async fn(page) {
      for (const preset of ['Calibration Grid', 'Physics Drop', 'Terrain', 'Default Scene']) {
        const before = await readSnapshot(page);
        await page.getByRole('button', { name: preset, exact: true }).click();
        const after = await waitForEditorFrames(page, before.frame, 3, `preset ${preset}`);
        assert(
          after && after.svo_nodes > 0,
          `expected non-zero svo_nodes after ${preset}, got: ${after?.svo_nodes}`,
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
      let snap = await waitForSnapshot(page, (s) => s.camera_mode === 'Orthographic', null, 'switch to Orthographic');
      snap = await waitForEditorFrames(page, snap.frame, 2, 'settle Orthographic');
      const orthoBefore = snap.ortho_scale;
      assert(Number.isFinite(orthoBefore) && orthoBefore > 0, `expected ortho_scale > 0, got ${orthoBefore}`);

      await page.mouse.move(cx, cy);
      await page.mouse.wheel(0, -100);
      snap = await waitForEditorFrames(page, snap.frame, 3, 'ortho zoom in');
      const orthoZoomedIn = snap.ortho_scale;
      assert(
        orthoZoomedIn < orthoBefore && orthoZoomedIn > orthoBefore * 0.85,
        `expected gentle ~8% ortho zoom-in: before=${orthoBefore}, after=${orthoZoomedIn}`,
      );

      await page.mouse.wheel(0, 100);
      snap = await waitForEditorFrames(page, snap.frame, 3, 'ortho zoom out');
      const orthoRoundTrip = snap.ortho_scale;
      assert(
        Math.abs(orthoRoundTrip - orthoBefore) <= 0.15,
        `expected symmetric ortho zoom round-trip: before=${orthoBefore}, after=${orthoRoundTrip}`,
      );

      // Orbit mode
      await page.getByRole('button', { name: 'Orbit', exact: true }).click();
      snap = await waitForSnapshot(page, (s) => s.camera_mode === 'OrbitFocus', null, 'switch to OrbitFocus');
      snap = await waitForEditorFrames(page, snap.frame, 2, 'settle OrbitFocus');
      const orbitBefore = snap.orbit_distance;
      assert(Number.isFinite(orbitBefore) && orbitBefore > 0, `expected orbit_distance > 0, got ${orbitBefore}`);

      await page.mouse.move(cx, cy);
      await page.mouse.wheel(0, -100);
      snap = await waitForEditorFrames(page, snap.frame, 3, 'orbit zoom in');
      const orbitZoomedIn = snap.orbit_distance;
      assert(
        orbitZoomedIn < orbitBefore && orbitZoomedIn > orbitBefore * 0.85,
        `expected gentle ~8% orbit zoom-in: before=${orbitBefore}, after=${orbitZoomedIn}`,
      );

      await page.mouse.wheel(0, 100);
      snap = await waitForEditorFrames(page, snap.frame, 3, 'orbit zoom out');
      const orbitRoundTrip = snap.orbit_distance;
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
      let snap = await waitForSnapshot(page, (s) => s.camera_mode === 'OrbitFocus', null, 'switch to OrbitFocus');
      const canvas = page.locator('#bevy-canvas');
      const box = await canvas.boundingBox();
      await page.mouse.click(box.x + box.width * 0.5, box.y + box.height * 0.5);
      snap = await waitForEditorFrames(page, snap.frame, 2, 'focus canvas');

      const before = snap.orbit_target;
      assert(Array.isArray(before) && before.length === 3, 'orbit_target readable before movement');

      await page.keyboard.down('KeyW');
      await page.keyboard.down('KeyE');
      // Movement integrates elapsed time. Five frames can be too short on a fast GPU.
      snap = await waitForSnapshot(
        page,
        (s, start) => Math.hypot(s.orbit_target[0] - start[0], s.orbit_target[2] - start[2]) > 0.2
          && s.orbit_target[1] - start[1] > 0.2,
        before,
        'WASD + QE movement',
        5_000,
      );
      await page.keyboard.up('KeyW');
      await page.keyboard.up('KeyE');
      snap = await waitForEditorFrames(page, snap.frame, 2, 'settle after key release');

      const after = snap.orbit_target;
      assert(Array.isArray(after) && after.length === 3, 'orbit_target readable after movement');
      const horizDelta = Math.hypot(after[0] - before[0], after[2] - before[2]);
      const vertDelta = after[1] - before[1];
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

        const before = await readSnapshot(page);
        await page.mouse.move(cx, cy);
        await page.mouse.down({ button: 'right' });
        const draggingDuring = await page.evaluate(() => document.body.dataset.canvasDragging);
        assert(draggingDuring === 'true', `expected data-canvas-dragging="true" during drag to ${t.name}`);

        await page.mouse.move(tbox.x + tbox.width * 0.5, tbox.y + tbox.height * 0.5, { steps: 4 });
        const beforeRelease = await readSnapshot(page);
        await page.mouse.up({ button: 'right' });
        await waitForEditorFrames(page, beforeRelease.frame, 2, `RMB release over ${t.name}`);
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
      assert((await readSnapshot(page)).editor_enabled === true, 'snapshot starts with editor_enabled=true');

      await page.keyboard.press('Tab');
      await waitForSnapshot(page, (s) => s.editor_enabled === false, null, 'Tab to PLAY mode');
      await editBtn.waitFor({ state: 'hidden', timeout: 5_000 });

      await page.keyboard.press('Tab');
      await waitForSnapshot(page, (s) => s.editor_enabled === true, null, 'Tab back to EDIT mode');
      await editBtn.waitFor({ state: 'visible', timeout: 5_000 });

      await page.locator('#btn-open-palette').dispatchEvent('click');
      await waitForSnapshot(page, (s) => s.palette_open === true, null, 'open command palette');
      const paletteInput = page.locator('input[placeholder="Type a command..."]').first();
      await paletteInput.waitFor({ state: 'visible', timeout: 5_000 });

      await page.keyboard.press('Escape');
      await waitForSnapshot(page, (s) => s.palette_open === false, null, 'close command palette');
      await paletteInput.waitFor({ state: 'hidden', timeout: 5_000 });
    },
  },
  {
    id: 'T7',
    name: 'Asset Blueprint Stamp + Undo/Redo round-trip',
    async fn(page) {
      const before = await readSnapshot(page);
      const undoBefore = before.undo_len;

      const stampBtn = page.getByRole('button', { name: 'Stamp', exact: true }).first();
      await stampBtn.click();
      await waitForSnapshot(
        page,
        (s, expected) => s.undo_len === expected,
        undoBefore + 1,
        'stamp increments undo_len',
        8_000,
      );

      const undoBtn = page.getByRole('button', { name: new RegExp(`Undo \\(${undoBefore + 1}\\)`) });
      await undoBtn.click();
      const afterUndo = await waitForSnapshot(
        page,
        (s, expected) => s.undo_len === expected && s.redo_len > 0,
        undoBefore,
        'undo decrements undo_len and increments redo_len',
        8_000,
      );
      assert(afterUndo.redo_len > 0, `expected redo_len > 0 after undo, got ${afterUndo.redo_len}`);
    },
  },
  {
    id: 'T8',
    name: 'Dynamic Entities preset, Blueprint Spawn Entity, Bake -> World & Undo',
    async fn(page) {
      await page.getByRole('button', { name: 'Dynamic Entities', exact: true }).click();
      await waitForSnapshot(
        page,
        (s) => s.scene_entities.some((e) => e.name === 'Shared Crate A (1.0x)'),
        null,
        'Dynamic Entities preset loaded',
      );

      await page.getByRole('button', { name: 'Shared Crate A (1.0x)', exact: true }).click();
      let snap = await waitForSnapshot(
        page,
        (s) => s.selected_is_voxel_volume === true && s.selected_count === 1,
        null,
        'Shared Crate A selected',
      );

      const bakeBtn = page.locator('#btn-sel-bake');
      await bakeBtn.waitFor({ state: 'visible', timeout: 5_000 });
      await page.locator('#btn-sel-bake:enabled').waitFor({ timeout: 5_000 });
      assert(!(await bakeBtn.isDisabled()), 'Bake -> World should be enabled for selected VoxelVolumeInstance');

      const undoBeforeBake = snap.undo_len;
      await bakeBtn.click();
      snap = await waitForSnapshot(
        page,
        (s, prevUndo) => s.undo_len > prevUndo && !s.scene_entities.some((e) => e.name === 'Shared Crate A (1.0x)'),
        undoBeforeBake,
        'bake entity into world SVO',
      );

      const undoBtn = page.getByRole('button', { name: /Undo \([1-9]\d*\)/ });
      await undoBtn.click();
      await waitForSnapshot(
        page,
        (s) => s.scene_entities.some((e) => e.name === 'Shared Crate A (1.0x)'),
        null,
        'undo bake restores entity',
      );

      const modeBtn = page.locator('#btn-bp-spawn-mode');
      await modeBtn.click();
      snap = await waitForSnapshot(
        page,
        (s) => s.blueprint_spawn_as_entity === true,
        null,
        'blueprint spawn mode enabled',
      );
      const countBeforeSpawn = snap.scene_entities.length;
      const spawnBtn = page.getByRole('button', { name: 'Spawn', exact: true }).first();
      await spawnBtn.waitFor({ state: 'visible', timeout: 5_000 });
      await spawnBtn.click();
      await waitForSnapshot(
        page,
        (s, prevCount) => s.scene_entities.length > prevCount && s.selected_is_voxel_volume === true,
        countBeforeSpawn,
        'spawned blueprint entity selected',
      );
      await page.locator('#btn-sel-bake:enabled').waitFor({ timeout: 5_000 });
      assert(!(await bakeBtn.isDisabled()), 'Newly spawned blueprint entity should be selected and bakeable');
    },
  },
  {
    id: 'T9',
    name: 'Graphics Debugger HUD telemetry & SceneManifest Save/Load round-trip',
    async fn(page) {
      await page.getByRole('button', { name: 'Dynamic Entities', exact: true }).click();
      let snap = await waitForSnapshot(
        page,
        (s) => s.scene_entities.some((e) => e.name === 'Shared Crate A (1.0x)'),
        null,
        'Dynamic Entities loaded for T9',
      );
      snap = await waitForEditorFrames(page, snap.frame, 6, 'TLAS upload settle');

      await page.getByText('TLAS & Pool Telemetry').click();
      await page.getByText('Instances', { exact: true }).waitFor({ state: 'visible', timeout: 5_000 });

      await page.locator('#btn-save-scene').click();
      snap = await waitForEditorFrames(page, snap.frame, 3, 'save scene');
      await page.getByRole('button', { name: 'Empty', exact: true }).click();
      snap = await waitForSnapshot(
        page,
        (s) => !s.scene_entities.some((e) => e.name === 'Shared Crate A (1.0x)'),
        null,
        'Empty preset cleared scene entities',
      );
      await page.locator('#btn-load-scene').click();
      snap = await waitForSnapshot(
        page,
        (s) => s.scene_entities.some((e) => e.name === 'Shared Crate A (1.0x)'),
        null,
        'Load Scene restored Shared Crate A',
      );

      await page
        .getByRole('button', { name: 'Shared Crate A (1.0x)', exact: true })
        .first()
        .waitFor({ state: 'visible', timeout: 5_000 });

      const debugSelect = page.locator('select', {
        has: page.locator('option', { hasText: 'Normals' }),
      });
      await debugSelect.selectOption({ label: 'Normals' });
      snap = await waitForEditorFrames(page, snap.frame, 3, 'debug Normals');
      await debugSelect.selectOption({ label: 'Lit' });
      await waitForEditorFrames(page, snap.frame, 3, 'debug Lit');
    },
  },
  {
    id: 'T10',
    name: 'Preset 9 P0 Sim Debugger: hash, geology readout, sector grid & terrain edits',
    async fn(page) {
      await page.getByRole('button', { name: 'P0 Upland River Valley Sandbox', exact: true }).click();
      let snap = await waitForSnapshot(
        page,
        (s) =>
          s.sim_active === true &&
          /^0x[0-9a-f]{16}$/i.test(s.sim_state_hash) &&
          s.sim_surface_readout_valid === true,
        null,
        'Preset 9 sim active with live hash and surface readout',
        20_000,
      );

      const simHeading = page.getByRole('button', { name: /Simulation \(P0\)/ });
      if ((await simHeading.innerText()).trim().startsWith('▶')) {
        await simHeading.click();
      }
      await page.locator('#sim-state-hash').waitFor({ state: 'visible', timeout: 15_000 });

      const readout = (await page.locator('#sim-surface-readout').innerText()).trim();
      assert(readout.length > 0 && !readout.includes('inactive'), `expected live geology readout, got: ${readout}`);

      const grid = page.locator('#btn-sim-sector-grid');
      await grid.click();
      snap = await waitForSnapshot(page, (s) => s.sim_show_sector_grid === true, null, 'sector grid toggle active');
      // The DOM commit can trail the Bevy state snapshot by a frame.
      await page.locator('#btn-sim-sector-grid.action-btn-active').waitFor({ timeout: 5_000 });
      assert((await grid.getAttribute('class'))?.includes('action-btn-active'), 'sector grid toggle is active');

      assert(snap.sim_conservation_ok === true, `expected sim_conservation_ok=true`);
      const conservation = page.locator('#sim-conservation-status');
      await conservation.waitFor({ state: 'visible', timeout: 8_000 });
      const conservationText = (await conservation.innerText()).trim();
      assert(
        conservationText.includes('CONSERVED'),
        `expected #sim-conservation-status to contain "CONSERVED", got: ${conservationText}`,
      );

      assert(snap.sim_archetypes_len > 0, `expected sim_archetypes_len > 0, got ${snap.sim_archetypes_len}`);
      const archetypeTable = page.locator('#sim-archetype-table');
      await archetypeTable.waitFor({ state: 'visible', timeout: 8_000 });
      const archetypeRows = await page.locator('#sim-archetype-table .ui-data-table-row').count();
      assert(archetypeRows > 0, `expected ArchetypeRegistry rows in #sim-archetype-table, got ${archetypeRows}`);

      for (const [overlayId, field] of [
        ['#btn-sim-trample-overlay', 'sim_show_trample_wear'],
        ['#btn-sim-haul-routes', 'sim_show_haul_routes'],
      ]) {
        const btn = page.locator(overlayId);
        await btn.waitFor({ state: 'visible', timeout: 5_000 });
        await btn.click();
        await waitForSnapshot(page, (s, f) => s[f] === true, field, `${overlayId} toggle active`);
        await page.locator(overlayId + '.action-btn-active').waitFor({ timeout: 5_000 });
        assert((await btn.getAttribute('class'))?.includes('action-btn-active'), `${overlayId} should toggle active`);
        await btn.click();
        await waitForSnapshot(page, (s, f) => s[f] === false, field, `${overlayId} toggle inactive`);
        await page.locator(overlayId + ':not(.action-btn-active)').waitFor({ timeout: 5_000 });
        assert(!(await btn.getAttribute('class'))?.includes('action-btn-active'), `${overlayId} should toggle inactive`);
      }

      const advanceAndCheckEdit = async (buttonId) => {
        const beforeSnap = await readSnapshot(page);
        const before = beforeSnap.sim_state_hash;
        await page.locator(buttonId).click();
        await page.locator('#btn-sim-step').click();
        const afterSnap = await waitForSnapshot(
          page,
          (s, prev) => s.sim_state_hash !== prev,
          before,
          `${buttonId} updates sim_state_hash`,
          10_000,
        );
        const after = afterSnap.sim_state_hash;
        assert(after && after !== before, `${buttonId} must update sim state hash (${before} -> ${after})`);
        return afterSnap;
      };

      await advanceAndCheckEdit('#btn-sim-crater');
      snap = await advanceAndCheckEdit('#btn-sim-flatten-pad');

      // Deterministic Bevy frame barrier for RegionPager::sync_terrain_edits + PageManager GPU page upload.
      snap = await waitForSnapshot(
        page,
        (s) => s.sim_terrain_edits_len >= 2 && s.svo_nodes > 0,
        null,
        'both terrain edits synced',
      );
      await waitForEditorFrames(page, snap.frame, 8, 'render synced terrain edits');

      const screenshotDir = process.env.QA_SCREENSHOT_DIR
        || path.resolve(APP_DIR, '../../target/qa-screenshots');
      mkdirSync(screenshotDir, { recursive: true });
      const screenshotPath = path.join(screenshotDir, 'level-editor-preset-9-p0-sim-debugger.png');
      await page.screenshot({ path: screenshotPath, fullPage: false });
      console.log(`  Screenshot: ${screenshotPath}`);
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

async function runTests(browser, targetUrl, selectedTests, expectedFingerprint, hasLocalDist) {
  const results = [];
  for (const t of selectedTests) {
    const label = `${t.id}: ${t.name}`;
    const t0 = Date.now();
    try {
      await withWarmContext(browser, VIEWPORT, async (page) => {
        const runtimeErrors = createRuntimeErrorCollector(page);

        try {
          await page.goto(targetUrl, { waitUntil: 'load', timeout: 30_000 });
          await bootstrapApp(page, expectedFingerprint, hasLocalDist);
        } catch (err) {
          throw new Error(`${err.message}; ${formatRuntimeErrors(runtimeErrors)}`);
        }
        assertZeroRuntimeErrors('app bootstrap', runtimeErrors);

        try {
          await t.fn(page);
        } catch (err) {
          throw new Error(`${err.message}; ${formatRuntimeErrors(runtimeErrors)}`);
        }
        assertZeroRuntimeErrors(label, runtimeErrors);
      });
      const elapsed = Date.now() - t0;
      results.push({ name: label, ok: true });
      console.log(`  PASS  ${label} (${elapsed}ms)`);
    } catch (err) {
      const msg = String(err?.message ?? '');
      if (
        msg.includes(HARDWARE_GPU_REQUIRED_MARKER) ||
        msg.includes(WIN_TOOLING_REQUIRED_MARKER) ||
        msg.includes(LOOPBACK_UNREACHABLE_MARKER)
      ) {
        throw err;
      }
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
    if (args.build) {
      browser = await launchBrowser();
      await assertHardwareWebGpu(browser);
    }

    server = await startServer({
      appDir: APP_DIR,
      url: args.url,
      build: args.build,
      expectedFingerprint,
    });
    const targetUrl = withQueryParams(server.url, { e2e: '1' });

    if (!browser) {
      browser = await launchBrowser();
      await assertHardwareWebGpu(browser);
    }

    const suiteStart = Date.now();
    console.log(
      `Running ${selectedTests.length}/${TESTS.length} isolated behavioral E2E test(s) against ${targetUrl} ...`,
    );

    const results = await runTests(browser, targetUrl, selectedTests, expectedFingerprint, !args.url);
    const failed = results.filter((r) => !r.ok);
    const totalMs = Date.now() - suiteStart;
    console.log(
      `\nSummary: ${results.length - failed.length}/${results.length} passed in ${(totalMs / 1000).toFixed(1)}s.`,
    );
    if (failed.some((r) => String(r.err?.message ?? '').includes('STALE_FINGERPRINT:'))) {
      process.exitCode = 4;
    } else if (
      failed.some((r) => {
        const m = String(r.err?.message ?? '');
        return (
          m.includes(HARDWARE_GPU_REQUIRED_MARKER) ||
          m.includes(WIN_TOOLING_REQUIRED_MARKER) ||
          m.includes(LOOPBACK_UNREACHABLE_MARKER)
        );
      })
    ) {
      process.exitCode = 3;
    } else if (failed.length > 0) {
      process.exitCode = 1;
    }
  } finally {
    await cleanup();
  }
}

main().catch((err) => {
  const msg = String(err?.message ?? err);
  console.error(`FATAL: ${msg}`);
  process.exitCode = msg.includes('INVALID_CLI:')
    ? 2
    : msg.includes('STALE_FINGERPRINT:')
      ? 4
      : msg.includes(HARDWARE_GPU_REQUIRED_MARKER) ||
          msg.includes(WIN_TOOLING_REQUIRED_MARKER) ||
          msg.includes(LOOPBACK_UNREACHABLE_MARKER)
        ? 3
        : 1;
});
