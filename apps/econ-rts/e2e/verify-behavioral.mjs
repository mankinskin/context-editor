#!/usr/bin/env node
// P0 behavioral E2E and runtime Native == Browser WASM lockstep verification.
// Build the app first with `trunk build` from apps/econ-rts, then run this file.

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync } from 'node:fs';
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
} from '../../level-editor/e2e/lib/harness.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const APP_DIR = path.resolve(__dirname, '..');
const WORKSPACE_DIR = path.resolve(APP_DIR, '../..');
const VIEWPORT = { width: 1280, height: 720 };
const EXPECTED_NATIVE_HASH = '0x94119e1ba1ce9a8d';
const TARGET_TICK = 180;
const SCREENSHOT_DIR = process.env.QA_SCREENSHOT_DIR
  ?? path.join(WORKSPACE_DIR, 'target', 'e2e-screenshots');
const PROCESS_START_MS = Date.now();

function resolveTimeoutOverrideMs(name) {
  const raw = process.env[name];
  if (raw === undefined || raw.trim() === '') return null;
  const parsed = Number(raw);
  assert(
    Number.isFinite(parsed) && parsed > 0,
    `${name} must be a positive finite number in ms, got ${JSON.stringify(raw)}`,
  );
  return Math.floor(parsed);
}

function log(message) {
  console.log(`[econ-rts-e2e] ${message}`);
}

function readHash(page) {
  return page.locator('#rts-state-hash').getAttribute('data-state-hash');
}

async function waitForTick(page, tick = TARGET_TICK, timeout = 90_000) {
  try {
    await page.waitForFunction(
      (target) => {
        const text = document.querySelector('#rts-tick-badge')?.textContent ?? '';
        const match = text.match(/\bTick\s+(\d+)/);
        return match && Number(match[1]) >= target;
      },
      tick,
      { timeout },
    );
  } catch (err) {
    const observed = await readE2eSnapshot(page).catch(() => null);
    const text = await page.locator('#rts-tick-badge').innerText().catch(() => '(missing tick badge)');
    throw new Error(
      `waitForTick(${tick}) timed out after ${timeout}ms; badge=${text}; `
      + `snapshot_tick=${observed?.tick ?? '(missing)'}, frame=${observed?.frame ?? '(missing)'}, `
      + `hash=${observed?.state_hash ?? '(missing)'}; ${err.message}`,
    );
  }
}

async function readE2eSnapshot(page) {
  return page.evaluate(
    () => window.__econRtsE2E?.readSnapshot?.() ?? null,
  );
}

async function waitForBevyFrames(page, afterFrame, count, description, timeout = 25_000) {
  const targetFrame = afterFrame + count;
  try {
    await page.waitForFunction(
      (target) => {
        const frame = window.__econRtsE2E?.readSnapshot?.()?.frame;
        return Number.isFinite(frame) && frame >= target;
      },
      targetFrame,
      { timeout },
    );
  } catch (err) {
    const observed = await readE2eSnapshot(page).catch(() => null);
    throw new Error(
      `${description}: Bevy frame did not reach ${targetFrame} within ${timeout}ms; `
      + `observed frame=${observed?.frame ?? '(missing)'}, tick=${observed?.tick ?? '(missing)'}, `
      + `paused=${observed?.paused ?? '(missing)'}; ${err.message}`,
    );
  }
  return readE2eSnapshot(page);
}

export function loadNativeLockstepHashes(env = process.env) {
  const cachePath = env.CTX_LOCKSTEP_CACHE_FILE;
  const noCargoFallback =
    process.platform === 'win32' || env.CTX_NO_CARGO_LOCKSTEP_FALLBACK === '1';

  if (cachePath && existsSync(cachePath)) {
    let payload;
    try {
      payload = JSON.parse(readFileSync(cachePath, 'utf8'));
    } catch (err) {
      if (noCargoFallback) {
        throw new Error(
          `LOCKSTEP_CACHE_INVALID: malformed JSON in CTX_LOCKSTEP_CACHE_FILE (${cachePath}): ${err.message} (cargo fallback disabled on Windows)`,
        );
      }
      payload = null;
    }
    const scenarios = payload?.scenarios ?? {};
    const p0 = scenarios.p0_canonical_lockstep;
    const s01 = scenarios['01_bootstrap_loop'];
    const s02 = scenarios['02_depletion_and_farming'];
    const valid =
      payload &&
      typeof payload === 'object' &&
      (payload.schema_version === undefined || payload.schema_version === 1) &&
      /^0x[0-9a-f]{16}$/i.test(p0 ?? '') &&
      /^0x[0-9a-f]{16}$/i.test(s01 ?? '') &&
      /^0x[0-9a-f]{16}$/i.test(s02 ?? '');
    if (valid) {
      assert.equal(p0, EXPECTED_NATIVE_HASH, 'cached Native P0 lockstep hash fixture');
      log(`using cached T2 lockstep hashes from ${cachePath} (0 p0_lockstep_hash spawns)`);
      return { nativeHash: p0, s01NativeHash: s01, s02NativeHash: s02 };
    }
    if (noCargoFallback) {
      throw new Error(
        `LOCKSTEP_CACHE_INVALID: missing or invalid lockstep scenario hashes in ${cachePath} (cargo fallback disabled on Windows)`,
      );
    }
  } else if (noCargoFallback) {
    throw new Error(
      `LOCKSTEP_CACHE_INVALID: CTX_LOCKSTEP_CACHE_FILE ${cachePath ? `not found (${cachePath})` : 'is unset'} (cargo fallback disabled on Windows)`,
    );
  }

  log('running `cargo run --quiet -p sim-core --example p0_lockstep_hash -- --scenario all`');
  const result = spawnSync(
    'cargo',
    ['run', '--quiet', '-p', 'sim-core', '--example', 'p0_lockstep_hash', '--', '--scenario', 'all'],
    { cwd: WORKSPACE_DIR, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] },
  );
  assert.equal(result.status, 0, `native lockstep --scenario all exit code ${result.status}`);
  const scenarios = {};
  for (const line of result.stdout.trim().split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed.startsWith('{')) continue;
    const payload = JSON.parse(trimmed);
    if (payload.scenario && payload.state_hash) {
      scenarios[payload.scenario] = payload;
    }
  }
  const p0 = scenarios.p0_canonical_lockstep;
  const s01 = scenarios['01_bootstrap_loop'];
  const s02 = scenarios['02_depletion_and_farming'];
  assert(p0 && s01 && s02, `expected 3 scenarios from p0_lockstep_hash --scenario all, got ${Object.keys(scenarios).join(', ')}`);
  assert.equal(p0.ticks, TARGET_TICK, 'native P0 fixture tick count');
  assert.equal(p0.state_hash, EXPECTED_NATIVE_HASH, 'authoritative Native P0 hash fixture');
  assert.equal(s01.ticks, 1000, 'native 01_bootstrap_loop tick count');
  assert.equal(s02.ticks, 4000, 'native 02_depletion_and_farming tick count');
  log(`Native x86_64 hashes: p0=${p0.state_hash}, s01=${s01.state_hash}, s02=${s02.state_hash}`);
  return {
    nativeHash: p0.state_hash,
    s01NativeHash: s01.state_hash,
    s02NativeHash: s02.state_hash,
  };
}

async function runLockstep(page, expectedHash, perturbCamera, browserErrors) {
  await page.locator('#btn-rts-lockstep-p0').click();
  try {
    if (perturbCamera) {
      const canvas = page.locator('#bevy-canvas');
      const box = await canvas.boundingBox();
      assert(box && box.width > 100 && box.height > 100, 'canvas is present for camera perturbation');
      const x = box.x + box.width * 0.52;
      const y = box.y + box.height * 0.52;
      const perturb = (async () => {
        await page.mouse.move(x, y);
        for (let i = 0; i < 10; i += 1) {
          const snap = await readE2eSnapshot(page);
          if (snap?.tick >= TARGET_TICK) break;
          await page.mouse.down({ button: 'middle' });
          await page.mouse.move(x + ((i % 3) - 1) * 55, y + ((i % 2) ? 35 : -35), { steps: 2 });
          await page.mouse.up({ button: 'middle' });
          await page.mouse.wheel(0, i % 2 ? 80 : -80);
          await page.mouse.move(x + (i * 13), y + (i * 7), { steps: 2 });
          await waitForBevyFrames(page, snap.frame, 2, `lockstep camera perturbation ${i + 1}/10`);
        }
      })();
      await Promise.all([waitForTick(page), perturb]);
    } else {
      await waitForTick(page);
    }
  } catch (err) {
    const tickText = await page.locator('#rts-tick-badge').innerText().catch(() => '(missing tick badge)');
    const hash = await readHash(page).catch(() => '(missing hash)');
    throw new Error(`lockstep wait failed; observed ${tickText}, hash=${hash}; browser errors=${browserErrors.join(' | ')}; ${err.message}`);
  }
  const tickText = await page.locator('#rts-tick-badge').innerText();
  assert.match(tickText, /\bTick\s+180\b/, `lockstep should stop at 180, got "${tickText}"`);
  const browserHash = await readHash(page);
  assert.equal(browserHash, expectedHash, `Browser WASM lockstep hash at tick 180; tick=${tickText}`);
  log(`Browser wasm32 ${tickText}: state_hash() = ${browserHash}${perturbCamera ? ' after MMB/zoom/raycast perturbations' : ''}`);
}

async function runWorkflows(page) {
  const modeBadge = page.locator('#badge-protagonist-mode');
  const stanceBadge = page.locator('#badge-avatar-stance');

  await page.locator('#btn-rts-possess').click();
  await page.locator('#btn-rts-step').click();
  await page.waitForFunction(
    () => document.querySelector('#badge-protagonist-mode')?.textContent?.trim() === 'Possessed',
    null,
    { timeout: 8_000 },
  );
  assert.equal((await modeBadge.innerText()).trim(), 'Possessed', 'protagonist entered Possessed mode');
  await page.locator('#btn-rts-pause').click(); // Resume simulation so possessed WASD is live.

  const canvas = page.locator('#bevy-canvas');
  const box = await canvas.boundingBox();
  assert(box, 'canvas bounds available for possession controls');
  await page.mouse.click(box.x + box.width * 0.5, box.y + box.height * 0.5);
  const moveStart = await readE2eSnapshot(page);
  await page.keyboard.down('KeyW');
  await page.keyboard.down('KeyA');
  const afterMove = await waitForBevyFrames(page, moveStart.frame, 8, 'possessed WASD movement');
  await page.keyboard.up('KeyW');
  await page.keyboard.up('KeyA');

  let wheelFrame = afterMove.frame;
  for (let i = 0; i < 16; i += 1) {
    await page.mouse.wheel(0, 120);
    const snap = await waitForBevyFrames(page, wheelFrame, 1, `possessed zoom-out step ${i + 1}/16`);
    wheelFrame = snap.frame;
    if (snap.camera_mode === 'strategic') break;
  }
  await page.locator('#btn-rts-step').click();
  await page.waitForFunction(
    () => document.querySelector('#badge-protagonist-mode')?.textContent?.trim() === 'Autonomous',
    null,
    { timeout: 10_000 },
  );
  await page.waitForFunction(
    () => /SelfCare/i.test(document.querySelector('#badge-avatar-stance')?.textContent ?? ''),
    null,
    { timeout: 10_000 },
  );
  assert.match(await stanceBadge.innerText(), /SelfCare/i, 'zoom-out handoff restores Self-Care stance');
  await page.locator('#btn-rts-pause').click(); // Freeze workflow setup for deterministic single-step edit check.
  log('Possession WASD + zoom-out Autonomous/Self-Care handoff passed');

  await page.locator('#btn-rts-select-all').click();
  await page.locator('#card-selection').waitFor({ state: 'visible', timeout: 8_000 });
  await page.locator('#btn-rts-build-drawer').click();
  await page.locator('#drawer-build').waitFor({ state: 'visible', timeout: 8_000 });
  for (const selector of [
    '#btn-build-stockpile',
    '#btn-rts-rotate',
    '#btn-rts-snap',
    '#btn-rts-cancel-build',
  ]) {
    await page.locator(selector).click();
    await waitFrames(page, 2);
  }
  assert(await page.locator('#card-selection').isVisible(), 'selection card remains visible');
  assert(await page.locator('#drawer-build').isVisible(), 'build drawer remains visible');

  const beforeCrater = await readHash(page);
  await page.locator('#btn-rts-crater').click();
  await page.locator('#btn-rts-step').click();
  await page.waitForFunction(
    (previous) => document.querySelector('#rts-state-hash')?.getAttribute('data-state-hash') !== previous,
    beforeCrater,
    { timeout: 10_000 },
  );
  const afterCrater = await readHash(page);
  assert(afterCrater && afterCrater !== beforeCrater, `terrain crater changes deterministic state hash (${beforeCrater} -> ${afterCrater})`);
  log(`selection/build drawer/terrain edit passed; crater hash ${beforeCrater} -> ${afterCrater}`);

  // Deterministic Bevy frame barrier for RegionPager::sync_terrain_edits + PageManager GPU page upload.
  const craterSnap = await readE2eSnapshot(page);
  await waitForBevyFrames(page, craterSnap.frame, 12, 'crater RegionPager + GPU upload');

  mkdirSync(SCREENSHOT_DIR, { recursive: true });
  const screenshotPath = path.join(SCREENSHOT_DIR, 'econ-rts-upland-river-valley-selection-build-drawer.png');
  await page.screenshot({ path: screenshotPath, fullPage: false });
  log(`screenshot: ${screenshotPath}`);
}

async function runScenarioParity(page, buttonSelector, targetTick, expectedHash, timeoutMs, scenarioName, browserErrors) {
  await page.locator(buttonSelector).click();
  try {
    await waitForTick(page, targetTick, timeoutMs);
  } catch (err) {
    const tickText = await page.locator('#rts-tick-badge').innerText().catch(() => '(missing tick badge)');
    const hash = await readHash(page).catch(() => '(missing hash)');
    throw new Error(
      `${scenarioName} waitForTick(${targetTick}) failed; observed ${tickText}, hash=${hash}; browser errors=${browserErrors.join(' | ')}; ${err.message}`,
    );
  }
  const tickText = await page.locator('#rts-tick-badge').innerText();
  const browserHash = await readHash(page);
  assert.equal(
    browserHash,
    expectedHash,
    `Browser WASM ${scenarioName} hash at tick ${targetTick} (${tickText}): expected ${expectedHash}, got ${browserHash}`,
  );
  log(`Browser wasm32 ${scenarioName} (${tickText}): state_hash() = ${browserHash}`);
}

async function runP1HudAndLedgerChecks(page) {
  await page.locator('#btn-rts-scenario-sandbox').click();
  await page.waitForFunction(
    () => {
      const text = document.querySelector('#rts-tick-badge')?.textContent ?? '';
      const match = text.match(/\bTick\s+(\d+)/);
      return match && Number(match[1]) < 1000;
    },
    null,
    { timeout: 15_000 },
  );
  await waitFrames(page, 6);

  const localStocks = page.locator('#bar-local-stocks');
  await localStocks.waitFor({ state: 'visible', timeout: 8_000 });
  const stocksText = await localStocks.innerText();
  assert(
    stocksText.includes('Known Stockpiles (Local Sum)'),
    `#bar-local-stocks must display "Known Stockpiles (Local Sum)", got: ${stocksText}`,
  );

  const buildDrawer = page.locator('#drawer-build');
  if (!(await buildDrawer.isVisible())) {
    await page.locator('#btn-rts-build-drawer').click();
    await buildDrawer.waitFor({ state: 'visible', timeout: 8_000 });
  }

  const themeToggle = page.locator('#btn-rts-theme-toggle');
  const themeBefore = (await themeToggle.innerText()).trim();
  const drawerBefore = (await buildDrawer.innerText()).trim();

  await themeToggle.click();
  await waitFrames(page, 3);
  const themeAfter = (await themeToggle.innerText()).trim();
  const drawerAfter = (await buildDrawer.innerText()).trim();
  assert.notEqual(themeAfter, themeBefore, `theme label should toggle (${themeBefore} -> ${themeAfter})`);
  assert(
    (/Medieval/i.test(themeBefore) && /Futuristic/i.test(themeAfter))
      || (/Futuristic/i.test(themeBefore) && /Medieval/i.test(themeAfter)),
    `theme label should toggle between Medieval and Futuristic (${themeBefore} -> ${themeAfter})`,
  );
  assert.notEqual(drawerAfter, drawerBefore, 'build drawer labels should update on theme toggle');

  await themeToggle.click();
  await waitFrames(page, 3);
  const themeRestored = (await themeToggle.innerText()).trim();
  assert.equal(themeRestored, themeBefore, 'theme label should toggle back cleanly');

  const ledgerBtn = page.locator('#btn-rts-ledger');
  const ledgerPanel = page.locator('#panel-economy-ledger');
  await ledgerBtn.click();
  await ledgerPanel.waitFor({ state: 'visible', timeout: 8_000 });
  const conservationBadge = page.locator('#rts-conservation-badge');
  await conservationBadge.waitFor({ state: 'visible', timeout: 5_000 });
  const conservationText = (await conservationBadge.innerText()).trim();
  assert.match(conservationText, /conserved/i, `#rts-conservation-badge must report CONSERVED, got: ${conservationText}`);

  const ledgerCloseBtn = page.locator('#btn-rts-ledger-close');
  await ledgerCloseBtn.click();
  await ledgerPanel.waitFor({ state: 'hidden', timeout: 8_000 });

  await waitFrames(page, 4);
  mkdirSync(SCREENSHOT_DIR, { recursive: true });
  const p1ScreenshotPath = path.join(SCREENSHOT_DIR, 'econ-rts-p1-upland-river-valley-hud.png');
  await page.screenshot({ path: p1ScreenshotPath, fullPage: false });
  log(`P1 HUD & Ledger verified; screenshot: ${p1ScreenshotPath}`);
}

function entityKey(entity) {
  return `${entity.index}:${entity.generation}`;
}

async function waitForSelection(page, target, description, timeout = 8_000) {
  const before = await readE2eSnapshot(page);
  try {
    await page.waitForFunction(
      ({ index, generation, afterFrame }) => {
        const snap = window.__econRtsE2E?.readSnapshot?.();
        return snap?.frame > afterFrame
          && snap.selected_units?.some((unit) => unit.index === index && unit.generation === generation);
      },
      { index: target.index, generation: target.generation, afterFrame: before?.frame ?? -1 },
      { timeout },
    );
  } catch (err) {
    const observed = await readE2eSnapshot(page).catch(() => null);
    throw new Error(
      `${description}: expected selected entity ${entityKey(target)} after frame ${before?.frame ?? '(missing)'}; `
      + `observed frame=${observed?.frame ?? '(missing)'}, selected=${JSON.stringify(
        observed?.selected_units?.map((unit) => entityKey(unit)) ?? [],
      )}; ${err.message}`,
    );
  }
  return readE2eSnapshot(page);
}

async function setPaused(page, paused) {
  const snap = await readE2eSnapshot(page);
  if (snap.paused !== paused) {
    await page.locator('#btn-rts-pause').click();
    try {
      await page.waitForFunction(
        (expected) => window.__econRtsE2E?.readSnapshot?.()?.paused === expected,
        paused,
        { timeout: 8_000 },
      );
    } catch (err) {
      const observed = await readE2eSnapshot(page).catch(() => null);
      throw new Error(
        `pause transition to ${paused} timed out; observed paused=${observed?.paused ?? '(missing)'}, `
        + `tick=${observed?.tick ?? '(missing)'}, frame=${observed?.frame ?? '(missing)'}; ${err.message}`,
      );
    }
  }
}

// Runs wholly in the browser against the read-only E2E API.  This deliberately
// does not consult hover_pick: screen rays, OBB/cylinder intersections, terrain
// occlusion, and projected screen points are independently reconstructed here.
async function independentOracle(request) {
  const snap = window.__econRtsE2E?.readSnapshot?.();
  if (!snap) throw new Error('readSnapshot unavailable inside independent oracle');
  const canvas = document.querySelector('#bevy-canvas');
  const canvasRect = canvas?.getBoundingClientRect();
  if (!canvasRect) throw new Error('#bevy-canvas bounds unavailable');

  const sample = (x, z) => window.__econRtsE2E.sampleTerrain(x, z);
  let renderScale = null;
  const getRenderScale = () => {
    if (renderScale !== null) return renderScale;
    for (const pos of [snap.camera_world_pos, ...snap.entities.slice(0, 4).map((entity) => entity.render_pos)]) {
      const a = sample(pos[0], pos[2]);
      const b = sample(pos[0] + 8, pos[2]);
      if (a?.in_bounds && b?.in_bounds) {
        const estimate = Math.abs(b.world_pos_fp[0] - a.world_pos_fp[0]) / (1024 * 8);
        if (Number.isFinite(estimate) && estimate > 0.02 && estimate < 20) {
          renderScale = estimate;
          return renderScale;
        }
      }
    }
    throw new Error('could not estimate physical/render scale near camera or first four entities');
  };
  const matrix = snap.ndc_from_world;
  const rows = Array.from({ length: 4 }, (_, r) =>
    Array.from({ length: 4 }, (_, c) => matrix[c][r]));
  const invert = (input) => {
    const a = input.map((row, i) => [
      ...row,
      ...Array.from({ length: 4 }, (_, j) => (i === j ? 1 : 0)),
    ]);
    for (let col = 0; col < 4; col += 1) {
      let pivot = col;
      for (let r = col + 1; r < 4; r += 1) {
        if (Math.abs(a[r][col]) > Math.abs(a[pivot][col])) pivot = r;
      }
      if (Math.abs(a[pivot][col]) < 1e-12) throw new Error('singular ndc_from_world matrix');
      [a[col], a[pivot]] = [a[pivot], a[col]];
      const d = a[col][col];
      for (let c = 0; c < 8; c += 1) a[col][c] /= d;
      for (let r = 0; r < 4; r += 1) {
        if (r === col) continue;
        const k = a[r][col];
        for (let c = 0; c < 8; c += 1) a[r][c] -= k * a[col][c];
      }
    }
    return a.map((row) => row.slice(4));
  };
  const inverse = invert(rows);
  const multiply = (m, v) => m.map((row) => row.reduce((sum, n, i) => sum + n * v[i], 0));
  const project = (p) => {
    const clip = multiply(rows, [p[0], p[1], p[2], 1]);
    if (!Number.isFinite(clip[3]) || clip[3] <= 0) return null;
    return [
      ((clip[0] / clip[3]) + 1) * snap.viewport[0] * 0.5,
      (1 - (clip[1] / clip[3])) * snap.viewport[1] * 0.5,
      clip[2] / clip[3],
    ];
  };
  const ray = (x, y) => {
    const nx = 2 * x / snap.viewport[0] - 1;
    const ny = 1 - 2 * y / snap.viewport[1];
    const p = multiply(inverse, [nx, ny, 0.5, 1]);
    if (Math.abs(p[3]) < 1e-10) return null;
    const q = [p[0] / p[3], p[1] / p[3], p[2] / p[3]];
    const o = snap.camera_world_pos;
    const d = [q[0] - o[0], q[1] - o[1], q[2] - o[2]];
    const length = Math.hypot(...d);
    if (!(length > 1e-8)) return null;
    return { o, d: d.map((v) => v / length) };
  };
  const slab = (o, d, min, max) => {
    let lo = 0;
    let hi = Infinity;
    for (let axis = 0; axis < 3; axis += 1) {
      if (Math.abs(d[axis]) < 1e-6) {
        if (o[axis] < min[axis] || o[axis] > max[axis]) return null;
      } else {
        let a = (min[axis] - o[axis]) / d[axis];
        let b = (max[axis] - o[axis]) / d[axis];
        if (a > b) [a, b] = [b, a];
        lo = Math.max(lo, a);
        hi = Math.min(hi, b);
        if (lo > hi) return null;
      }
    }
    return lo;
  };
  const hitEntity = (entity, o, d) => {
    // Rays and render_pos use render-space units; pick_bounds is physical-world
    // space, while pick_bounds_render is already scaled to match render_pos.
    const b = entity.pick_bounds_render;
    const base = entity.render_pos;
    if (b.kind === 'cylinder') {
      const radius = b.radius;
      const height = b.height;
      const rel = o.map((v, i) => v - base[i]);
      const a = d[0] ** 2 + d[2] ** 2;
      const bb = 2 * (rel[0] * d[0] + rel[2] * d[2]);
      const c = rel[0] ** 2 + rel[2] ** 2 - radius ** 2;
      let best = null;
      if (a > 1e-6) {
        const disc = bb * bb - 4 * a * c;
        if (disc >= 0) {
          for (const t of [(-bb - Math.sqrt(disc)) / (2 * a), (-bb + Math.sqrt(disc)) / (2 * a)]) {
            const y = rel[1] + d[1] * t;
            if (t >= 0 && y >= 0 && y <= height) best = best === null ? t : Math.min(best, t);
          }
        }
      }
      if (Math.abs(d[1]) > 1e-6) {
        for (const capY of [0, height]) {
          const t = (capY - rel[1]) / d[1];
          if (t >= 0) {
            const x = rel[0] + d[0] * t;
            const z = rel[2] + d[2] * t;
            if (x * x + z * z <= radius * radius) best = best === null ? t : Math.min(best, t);
          }
        }
      }
      return best;
    }
    const yaw = entity.yaw_rad;
    const sin = Math.sin(yaw);
    const cos = Math.cos(yaw);
    const relative = o.map((v, i) => v - base[i]);
    const localO = [
      relative[0] * cos - relative[2] * sin,
      relative[1],
      relative[0] * sin + relative[2] * cos,
    ];
    const localD = [
      d[0] * cos - d[2] * sin,
      d[1],
      d[0] * sin + d[2] * cos,
    ];
    return slab(
      localO,
      localD,
      [-b.half_x, 0, -b.half_z],
      [b.half_x, b.height, b.half_z],
    );
  };
  const entityHits = (o, d) => snap.entities
    .map((entity) => ({ entity, t: hitEntity(entity, o, d) }))
    .filter((hit) => hit.t !== null && hit.t >= 0 && hit.t <= snap.max_pick_dist_m / getRenderScale())
    .sort((a, b) => a.t - b.t
      || a.entity.index - b.entity.index
      || a.entity.generation - b.entity.generation);
  const surfaceHit = (o, d, limit) => {
    const worldScale = getRenderScale();
    const max = Math.min(snap.max_pick_dist_m / worldScale, limit);
    let previousT = 0;
    let t = 0;
    let previousAboveWater = false;
    let previousAboveGround = false;
    let atLimit = max <= 0;
    while (true) {
      const p = [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t];
      const terrain = sample(p[0], p[2]);
      if (terrain?.in_bounds) {
        const hasWater = terrain.water_depth_m > 0;
        if (t === 0) {
          previousAboveWater = !hasWater || p[1] > terrain.water_surface_ry;
          previousAboveGround = p[1] > terrain.ground_ry;
        } else {
          const crossedWater = hasWater && previousAboveWater && p[1] <= terrain.water_surface_ry;
          const crossedGround = previousAboveGround && p[1] <= terrain.ground_ry;
          if (crossedWater || crossedGround) {
            const water = crossedWater;
            let lo = previousT;
            let hi = t;
            for (let i = 0; i < 10; i += 1) {
              const mid = (lo + hi) * 0.5;
              const mp = [o[0] + d[0] * mid, o[1] + d[1] * mid, o[2] + d[2] * mid];
              const mt = sample(mp[0], mp[2]);
              if (!mt?.in_bounds) {
                lo = mid;
                continue;
              }
              const surfaceY = water && mt.water_depth_m > 0 ? mt.water_surface_ry : mt.ground_ry;
              if (mp[1] <= surfaceY) hi = mid;
              else lo = mid;
            }
            return { t: hi, kind: water ? 'water' : 'terrain' };
          }
          previousAboveWater = !hasWater || p[1] > terrain.water_surface_ry;
          previousAboveGround = p[1] > terrain.ground_ry;
        }
      }
      if (atLimit || t >= max) break;
      previousT = t;
      const physicalT = t * worldScale;
      // Independent coarse terrain march; detected crossings are refined below.
      const step = (physicalT < 60 ? 12 : 20) / worldScale;
      const next = t + step;
      if (next >= max) {
        t = max;
        atLimit = true;
      } else {
        t = next;
      }
    }
    return null;
  };
  const testPoint = (x, y, requireTarget = null) => {
    const r = ray(x, y);
    if (!r) return null;
    const hits = entityHits(r.o, r.d);
    if (requireTarget) {
      const first = hits[0];
      if (!first
        || first.entity.index !== requireTarget.index
        || first.entity.generation !== requireTarget.generation) {
        return { x, y, hits, expected: null, surface: null };
      }
    }
    const nearestT = hits[0]?.t ?? snap.max_pick_dist_m / getRenderScale();
    const surface = surfaceHit(r.o, r.d, nearestT);
    const first = hits[0];
    const expected = first && (!surface || first.t <= surface.t)
      ? { kind: 'entity', index: first.entity.index, generation: first.entity.generation }
      : surface ? { kind: surface.kind } : { kind: 'none' };
    return { x, y, hits, expected, surface };
  };
  const localToClient = (x, y) => [canvasRect.left + x, canvasRect.top + y];
  const blockingSelectors = [
    '#card-selection',
    '#drawer-build',
    '#panel-economy-ledger',
    '#popover-hand-craft',
    '#drawer-commands',
    '#pill-protagonist',
    '#bar-local-stocks',
    '.ui-interactive',
  ];
  const blockingRects = [];
  for (const sel of blockingSelectors) {
    for (const node of document.querySelectorAll(sel)) {
      const r = node.getBoundingClientRect();
      if (r.width > 0 && r.height > 0) {
        blockingRects.push([r.left - 2, r.top - 2, r.right + 2, r.bottom + 2]);
      }
    }
  }
  const isCanvasUncovered = (clientX, clientY) => {
    if (clientX < canvasRect.left + 8 || clientX > canvasRect.right - 8) return false;
    if (clientY < canvasRect.top + 8 || clientY > canvasRect.bottom - 8) return false;
    for (let i = 0; i < blockingRects.length; i += 1) {
      const br = blockingRects[i];
      if (clientX >= br[0] && clientX <= br[2] && clientY >= br[1] && clientY <= br[3]) {
        return false;
      }
    }
    const hitEl = document.elementFromPoint(clientX, clientY);
    return hitEl === canvas;
  };
  const safe = (x, y) => {
    if (!(x >= 16 && x <= snap.viewport[0] - 16 && y >= 16 && y <= snap.viewport[1] - 16)) {
      return false;
    }
    const [cx, cy] = localToClient(x, y);
    return isCanvasUncovered(cx, cy);
  };

  if (request.mode === 'catalog') {
    const worldScale = getRenderScale();
    const scatter = snap.entities.filter((entity) => /berry|reeds|loose_stone|fallen_branch|sapling|stump/i.test(entity.slug));
    const scatterAdjacent = scatter.filter((entity) => snap.entities.some((other) =>
      other !== entity
      && Math.hypot(entity.render_pos[0] - other.render_pos[0], entity.render_pos[2] - other.render_pos[2]) * worldScale <= 8));
    return {
      renderScale: worldScale,
      groups: {
        workers: snap.entities.filter((entity) => !entity.is_stationary && /worker|pioneer|protagonist|settler|laborer/i.test(entity.slug)),
        trees: snap.entities.filter((entity) => /timber_tree/i.test(entity.slug)),
        stone: snap.entities.filter((entity) => /stone_outcrop/i.test(entity.slug)),
        iron: snap.entities.filter((entity) => /iron_outcrop/i.test(entity.slug)),
        structures: snap.entities.filter((entity) => entity.is_stationary
          && !/timber_tree|stone_outcrop|iron_outcrop|berry|reeds|loose_stone|fallen_branch|sapling|stump/i.test(entity.slug)),
        scatterAdjacent,
      },
      counts: {
        entities: snap.entities.length,
        scatter: scatter.length,
        scatterAdjacent: scatterAdjacent.length,
      },
    };
  }

  if (request.mode === 'projected-entities') {
    const skipBase = Boolean(request.skipBase);
    return {
      entities: snap.entities.map((entity) => {
        const center = project([
          entity.render_pos[0],
          entity.render_pos[1] + entity.pick_bounds_render.height * 0.5,
          entity.render_pos[2],
        ]);
        const base = skipBase ? null : project(entity.render_pos);
        const centerLocal = center ? center.slice(0, 2) : null;
        const baseLocal = base ? base.slice(0, 2) : null;
        return {
          index: entity.index,
          generation: entity.generation,
          slug: entity.slug,
          is_stationary: entity.is_stationary,
          center: centerLocal,
          base: baseLocal,
          centerSafe: centerLocal ? safe(centerLocal[0], centerLocal[1]) : false,
          baseSafe: baseLocal ? safe(baseLocal[0], baseLocal[1]) : false,
          centerClient: centerLocal ? localToClient(centerLocal[0], centerLocal[1]) : null,
          baseClient: baseLocal ? localToClient(baseLocal[0], baseLocal[1]) : null,
        };
      }),
    };
  }

  if (request.mode === 'check-safe') {
    return {
      safe: (request.points ?? []).map(([clientX, clientY]) => isCanvasUncovered(clientX, clientY)),
    };
  }

  if (request.mode === 'adjacent-boundary') {
    const entity = snap.entities.find((candidate) => candidate.index === request.target.index
      && candidate.generation === request.target.generation);
    if (!entity) return { found: false, reason: 'target missing from snapshot', target: request.target };
    const projectedCenter = project([
      entity.render_pos[0],
      entity.render_pos[1] + entity.pick_bounds_render.height * 0.5,
      entity.render_pos[2],
    ]);
    if (!projectedCenter) return { found: false, reason: 'target has no projected center', target: request.target };
    const [cx, cy] = projectedCenter.slice(0, 2).map(Math.round);
    for (const radius of [6, 10, 14, 20, 28, 36, 48]) {
      for (let step = 0; step < 16; step += 1) {
        const angle = (step / 16) * Math.PI * 2;
        const x = Math.round(cx + Math.cos(angle) * radius);
        const y = Math.round(cy + Math.sin(angle) * radius);
        if (!safe(x, y)) continue;
        const res = testPoint(x, y);
        if (!res?.expected || res.expected.kind === 'none') continue;
        if (
          res.expected.kind === 'entity'
          && res.expected.index === entity.index
          && res.expected.generation === entity.generation
        ) {
          continue;
        }
        return {
          found: true,
          point: localToClient(x, y),
          local: [x, y],
          expected: res.expected,
          radiusPx: radius,
        };
      }
    }
    return { found: false, reason: 'no uncovered adjacent boundary pixel found around target', center: [cx, cy] };
  }

  if (request.mode === 'target') {
    const entity = snap.entities.find((candidate) => candidate.index === request.target.index
      && candidate.generation === request.target.generation);
    if (!entity) return { found: false, reason: 'target missing from snapshot', target: request.target };
    const projectedCenter = project([
      entity.render_pos[0],
      entity.render_pos[1] + entity.pick_bounds_render.height * 0.5,
      entity.render_pos[2],
    ]);
    const center = projectedCenter ? projectedCenter.slice(0, 2).map(Math.round) : null;
    if (!center) return { found: false, reason: 'target has no projected center', target: request.target };
    const [cx, cy] = center;
    const offsets = [
      [0, 0], [0, -3], [3, 0], [0, 3], [-3, 0],
      [0, -7], [7, 0], [0, 7], [-7, 0],
    ];
    let anyTargetHit = false;
    for (const [dx, dy] of offsets) {
      const x = cx + dx;
      const y = cy + dy;
      if (!safe(x, y)) continue;
      const result = testPoint(x, y, request.target);
      if (result?.hits?.some((hit) => hit.entity.index === request.target.index
        && hit.entity.generation === request.target.generation)) anyTargetHit = true;
      if (result?.expected?.kind === 'entity'
        && result.expected.index === request.target.index
        && result.expected.generation === request.target.generation) {
        return {
          found: true,
          point: localToClient(x, y),
          local: [x, y],
          expected: result.expected,
          intersections: result.hits.map((hit) => ({
            id: [hit.entity.index, hit.entity.generation],
            t_render: hit.t,
          })),
          overlapCount: result.hits.filter((hit) => !result.surface || hit.t <= result.surface.t).length,
          target: [entity.index, entity.generation],
          renderScale: getRenderScale(),
        };
      }
    }
    return {
      found: false,
      reason: anyTargetHit ? 'target geometry was occluded at tested pixels' : 'tested rays missed target bounds',
      target: [entity.index, entity.generation],
      center: [cx, cy],
      renderScale: getRenderScale(),
    };
  }

  if (request.mode === 'overlap') {
    for (const entity of snap.entities) {
      const projected = project([
        entity.render_pos[0],
        entity.render_pos[1] + entity.pick_bounds_render.height * 0.5,
        entity.render_pos[2],
      ]);
      if (!projected) continue;
      const [cx, cy] = projected.slice(0, 2).map(Math.round);
      for (const [dx, dy] of [[0, 0], [0, -4], [4, 0], [0, 4], [-4, 0], [0, -8], [8, 0], [0, 8], [-8, 0]]) {
        const x = cx + dx;
        const y = cy + dy;
        if (!safe(x, y)) continue;
        const r = ray(x, y);
        if (!r) continue;
        const hits = entityHits(r.o, r.d);
        if (hits.length < 2) continue;
        const surface = surfaceHit(r.o, r.d, hits[0].t);
        if (surface && surface.t < hits[0].t) continue;
        return {
          found: true,
          point: localToClient(x, y),
          local: [x, y],
          expected: { kind: 'entity', index: hits[0].entity.index, generation: hits[0].entity.generation },
          intersections: hits.map((hit) => ({
            id: [hit.entity.index, hit.entity.generation],
            t_render: hit.t,
          })),
          renderScale: getRenderScale(),
        };
      }
    }
    return { found: false, reason: 'no visible ray intersected two entity pick bounds', renderScale: getRenderScale() };
  }

  if (request.mode === 'terrain') {
    const worldScale = getRenderScale();
    const archetype = String(request.archetypeId);
    const horizontalForward = [
      snap.camera_forward[0],
      0,
      snap.camera_forward[2],
    ];
    const forwardLength = Math.hypot(horizontalForward[0], horizontalForward[2]) || 1;
    const forwardX = horizontalForward[0] / forwardLength;
    const forwardZ = horizontalForward[2] / forwardLength;
    const frontBases = [8, 16, 28, 44].map((meters) => [
      snap.camera_world_pos[0] + forwardX * meters / worldScale,
      snap.camera_world_pos[2] + forwardZ * meters / worldScale,
    ]);
    const bases = request.center
      ? [request.center]
      : [
        ...frontBases,
        [snap.camera_world_pos[0], snap.camera_world_pos[2]],
        ...snap.entities.slice(0, 8).map((entity) => [entity.render_pos[0], entity.render_pos[2]]),
      ];
    const radius = (request.radiusMeters ?? 28) / worldScale;
    const step = Math.max(2, (request.gridStepMeters ?? 4) / worldScale);
    const offsets = [[0, 0]];
    for (let ring = 1; ring <= Math.ceil(radius / step); ring += 1) {
      const d = ring * step;
      for (let i = -ring; i <= ring; i += 1) {
        offsets.push([i * step, -d], [i * step, d], [-d, i * step], [d, i * step]);
      }
    }
    let best = null;
    for (const base of bases) {
      const candidates = [];
      for (const [dx, dz] of offsets) {
        const x = base[0] + dx;
        const z = base[1] + dz;
        const terrain = sample(x, z);
        if (!terrain?.in_bounds) continue;
        const placement = terrain.can_place_archetype?.[archetype];
        if (!placement || placement.valid !== request.valid) continue;
        if (request.preferWater && request.valid === false && terrain.water_depth_m <= 0) continue;
        if (request.valid && terrain.water_depth_m > 0) continue;
        const projected = project([x, terrain.ground_ry + 0.02, z]);
        if (!projected || projected[2] < 0 || !safe(projected[0], projected[1])) continue;
        // Avoid snap-boundary ambiguity so clicked and independently sampled
        // terrain resolve to the same deterministic 1m grid cell.
        const fp = terrain.world_pos_fp;
        const snapMargin = (value) => {
          const frac = ((value % 1024) + 1024) % 1024 / 1024;
          return Math.min(frac, 1 - frac);
        };
        const margin = Math.min(snapMargin(fp[0]), snapMargin(fp[2]));
        if (margin > 0.20) continue;
        const score = Math.hypot(projected[0] - snap.viewport[0] / 2, projected[1] - snap.viewport[1] / 2)
          + (1 - margin) * 20
          + (!request.valid && terrain.water_depth_m <= 0 ? 500 : 0);
        candidates.push({
          point: localToClient(projected[0], projected[1]),
          local: projected.slice(0, 2),
          renderPoint: [x, terrain.ground_ry + 0.02, z],
          terrain: {
            in_bounds: terrain.in_bounds,
            water_depth_m: terrain.water_depth_m,
            substrate: terrain.substrate,
            placement,
            world_pos_fp: terrain.world_pos_fp,
          },
          expectedSnappedRenderPos: placement.snapped_render_pos,
          expectedPick: { kind: terrain.water_depth_m > 0 ? 'water' : 'terrain' },
          renderScale: worldScale,
          snapMargin: margin,
          score,
        });
      }
      candidates.sort((a, b) => a.score - b.score);
      for (const candidate of candidates) {
        const r = ray(candidate.local[0], candidate.local[1]);
        if (!r) continue;
        const toPoint = candidate.renderPoint.map((value, i) => value - r.o[i]);
        const pointT = toPoint.reduce((sum, value, i) => sum + value * r.d[i], 0);
        if (pointT <= 0) continue;
        const intersections = entityHits(r.o, r.d);
        if (intersections[0] && intersections[0].t < pointT - 0.1) continue;
        const surface = surfaceHit(r.o, r.d, pointT + 0.5);
        const expectedKind = candidate.expectedPick.kind;
        if (!surface || surface.kind !== expectedKind
          || (expectedKind === 'terrain' && surface.t < pointT - 0.75)) continue;
        best = {
          found: true,
          ...candidate,
          occluders: intersections
            .filter((hit) => hit.t < pointT)
            .map((hit) => [hit.entity.index, hit.entity.generation]),
        };
        break;
      }
      if (best && (request.center || request.valid
        || (request.preferWater && best.terrain.water_depth_m > 0))) break;
    }
    if (best) {
      delete best.score;
      delete best.renderPoint;
      return best;
    }
    return {
      found: false,
      reason: 'no in-bounds, visible, unoccluded terrain point matched requested placement validity',
      archetypeId: request.archetypeId,
      valid: request.valid,
      renderScale: worldScale,
    };
  }
  throw new Error(`unknown independent oracle mode: ${request.mode}`);
}

async function findTargetClick(page, target) {
  return page.evaluate(independentOracle, {
    mode: 'target',
    target: { index: target.index, generation: target.generation },
  });
}

async function findTerrainClick(page, options) {
  return page.evaluate(independentOracle, { mode: 'terrain', ...options });
}

async function realCanvasClick(page, point, options = {}) {
  const box = await page.locator('#bevy-canvas').boundingBox();
  assert(box, '#bevy-canvas bounds available for real pointer input');
  if (!options.skipPreMove) {
    await page.mouse.move(point[0], point[1]);
  }
  const before = await readE2eSnapshot(page);
  await page.mouse.click(point[0], point[1], {
    button: options.button ?? 'left',
  });
  if (Number.isFinite(before?.frame)) {
    await waitForBevyFrames(
      page,
      before.frame,
      options.minFrames ?? 2,
      `real ${options.button ?? 'left'} click at ${JSON.stringify(point)}`,
      options.frameTimeout ?? 25_000,
    );
  }
}

async function perturbCameraWithPointer(page, iteration) {
  const box = await page.locator('#bevy-canvas').boundingBox();
  assert(box, '#bevy-canvas bounds available for camera orbit');
  const x = box.x + box.width * 0.52;
  const y = box.y + box.height * 0.52;
  const before = await readE2eSnapshot(page);
  const direction = iteration % 2 === 0 ? 1 : -1;
  const vertical = Math.floor(iteration / 2) % 2 === 0 ? 1 : -1;
  if (iteration % 10 === 0) {
    await page.mouse.move(x, y);
    await page.mouse.down({ button: 'middle' });
    await page.mouse.move(x + direction * 4, y + vertical * 3, { steps: 1 });
    await page.mouse.up({ button: 'middle' });
    await page.mouse.wheel(0, iteration % 20 === 0 ? 18 : -18);
    await waitForBevyFrames(page, before.frame, 1, `camera orbit perturbation ${iteration}`);
  } else {
    const key = Math.floor(iteration / 10) % 2 === 0 ? 'KeyW' : 'KeyS';
    await page.mouse.move(x, y);
    await page.mouse.wheel(0, iteration % 2 === 0 ? 14 : -14);
    await page.keyboard.down(key);
    await waitForBevyFrames(page, (await readE2eSnapshot(page)).frame, 1, `camera key ${key}`);
    await page.keyboard.up(key);
  }
}

async function panTowardTarget(page, target, options = {}) {
  const maxAttempts = options.maxAttempts ?? 12;
  const framesPerAttempt = options.framesPerAttempt ?? 5;
  const box = await page.locator('#bevy-canvas').boundingBox();
  assert(box, '#bevy-canvas bounds available for camera pan');
  await page.locator('#bevy-canvas').focus().catch(() => {});
  await page.mouse.move(box.x + box.width * 0.52, box.y + box.height * 0.52);
  const startingCamera = (await readE2eSnapshot(page)).camera_world_pos;

  for (let attempt = 0; attempt < maxAttempts; attempt += 1) {
    const directPick = await findTargetClick(page, target);
    if (directPick.found) return true;

    const snap = await readE2eSnapshot(page);
    const projected = await page.evaluate(independentOracle, { mode: 'projected-entities' });
    const projEntry = projected.entities.find((entity) =>
      entity.index === target.index && entity.generation === target.generation);
    const center = projEntry?.center;

    // Steer toward the open uncovered center-upper sweet spot (avoiding top bar y<=90,
    // left HUD x<=160, and bottom selection/build cards y>=420).
    const sweetX = snap.viewport[0] * 0.56;
    const sweetY = snap.viewport[1] * 0.42;
    const keys = [];
    if (center) {
      const dx = center[0] - sweetX;
      const dy = center[1] - sweetY;
      if (Math.abs(dx) > 36) keys.push(dx < 0 ? 'KeyA' : 'KeyD');
      if (Math.abs(dy) > 36) keys.push(dy < 0 ? 'KeyW' : 'KeyS');
      if (keys.length === 0) {
        keys.push(Math.abs(dx) >= Math.abs(dy)
          ? (dx < 0 ? 'KeyA' : 'KeyD')
          : (dy < 0 ? 'KeyW' : 'KeyS'));
      }
    } else {
      const entity = snap.entities.find((entry) =>
        entry.index === target.index && entry.generation === target.generation);
      if (!entity) return false;
      const denom = snap.camera_forward[1];
      const tLook = Math.abs(denom) > 1e-4
        ? Math.max(0, (entity.render_pos[1] - snap.camera_world_pos[1]) / denom)
        : 56;
      const lookX = snap.camera_world_pos[0] + snap.camera_forward[0] * tLook;
      const lookZ = snap.camera_world_pos[2] + snap.camera_forward[2] * tLook;
      const dx = entity.render_pos[0] - lookX;
      const dz = entity.render_pos[2] - lookZ;
      const rightLen = Math.hypot(snap.camera_right[0], snap.camera_right[2]) || 1;
      const fwdLen = Math.hypot(snap.camera_forward[0], snap.camera_forward[2]) || 1;
      const rightDot = (dx * snap.camera_right[0] + dz * snap.camera_right[2]) / rightLen;
      const forwardDot = (dx * snap.camera_forward[0] + dz * snap.camera_forward[2]) / fwdLen;
      if (Math.abs(rightDot) >= Math.abs(forwardDot) * 0.35) {
        keys.push(rightDot < 0 ? 'KeyA' : 'KeyD');
      }
      if (Math.abs(forwardDot) >= Math.abs(rightDot) * 0.35) {
        keys.push(forwardDot > 0 ? 'KeyW' : 'KeyS');
      }
      if (keys.length === 0) keys.push('KeyW');
    }

    for (const key of keys) {
      await page.keyboard.down(key);
    }
    try {
      await waitForBevyFrames(
        page,
        snap.frame,
        framesPerAttempt,
        `camera pan ${keys.join('+')} toward ${entityKey(target)} (${attempt + 1}/${maxAttempts})`,
      );
    } finally {
      for (const key of keys) {
        await page.keyboard.up(key).catch(() => {});
      }
    }
  }

  const finalPick = await findTargetClick(page, target);
  if (finalPick.found) return true;
  const finalProjection = await page.evaluate(independentOracle, { mode: 'projected-entities' });
  const finalCenter = finalProjection.entities.find((entity) =>
    entity.index === target.index && entity.generation === target.generation)?.center;
  const endingCamera = (await readE2eSnapshot(page)).camera_world_pos;
  return {
    found: false,
    center: finalCenter,
    cameraMoved: Math.hypot(...startingCamera.map((value, i) => value - endingCamera[i])),
  };
}

async function prepareStrategicPicking(page, zoomSteps = 4, options = {}) {
  const modeBefore = await readE2eSnapshot(page);
  if (modeBefore.camera_mode !== 'strategic') {
    await page.locator('#btn-rts-possess').click();
    await page.waitForFunction(
      () => window.__econRtsE2E?.readSnapshot?.()?.camera_mode === 'strategic',
      null,
      { timeout: 12_000 },
    );
  }
  const canvasBox = await page.locator('#bevy-canvas').boundingBox();
  assert(canvasBox, '#bevy-canvas bounds available for deterministic initial zoom');
  const zoomStart = await readE2eSnapshot(page);
  let zoomFrame = zoomStart.frame;
  await page.mouse.move(canvasBox.x + canvasBox.width * 0.52, canvasBox.y + canvasBox.height * 0.52);
  // Bevy's normalized positive wheel scroll zooms out (and negative zooms in).
  if (options.batchZoom && zoomSteps > 2) {
    const half = Math.floor(zoomSteps / 2);
    const rem = zoomSteps - half;
    await page.mouse.wheel(0, half * 120);
    zoomFrame = (await waitForBevyFrames(page, zoomFrame, 1, `initial picking zoom burst 1/2 (${half})`)).frame;
    await page.mouse.wheel(0, rem * 120);
    zoomFrame = (await waitForBevyFrames(page, zoomFrame, 1, `initial picking zoom burst 2/2 (${rem})`)).frame;
  } else {
    for (let i = 0; i < zoomSteps; i += 1) {
      await page.mouse.wheel(0, 120);
      zoomFrame = (await waitForBevyFrames(page, zoomFrame, 1, `initial picking zoom step ${i + 1}/${zoomSteps}`)).frame;
    }
  }
  await setPaused(page, true);
  const pickStart = await readE2eSnapshot(page);
  assert.equal(pickStart.placement?.active_archetype_id, null,
    `P1.7 picking requires placement mode to be inactive: ${JSON.stringify(pickStart.placement)}`);
  return page.evaluate(independentOracle, { mode: 'catalog' });
}

async function assertRealPick(page, target, label) {
  const candidate = await findTargetClick(page, target);
  assert(candidate.found, `${label}: independent ray could not find a visible target: ${JSON.stringify(candidate)}`);
  await realCanvasClick(page, candidate.point);
  const selected = await waitForSelection(page, target, `${label} real pointer selection`);
  const actual = selected.selected_units?.map((unit) => entityKey(unit)) ?? [];
  assert.deepEqual(actual, [entityKey(target)],
    `${label}: expected exactly ${entityKey(target)}; observed selection=${JSON.stringify(actual)}; point=${JSON.stringify(candidate.point)}`);
  return selected;
}

async function findVisibleCandidate(page, candidates) {
  for (const candidate of candidates) {
    const pick = await findTargetClick(page, candidate);
    if (pick.found) return { target: candidate, pick };
  }
  return null;
}

async function runP17PickingSmoke(page) {
  log('P1.7-L2-01 picking smoke: worker, DOM-unoccluded stationary target & scatter-adjacent boundary precision');
  const catalog = await prepareStrategicPicking(page);
  const workerHit = await findVisibleCandidate(page, catalog.groups.workers);
  assert(workerHit, `picking smoke requires a visible unoccluded worker; catalog=${JSON.stringify(catalog.counts)}`);
  await assertRealPick(page, workerHit.target, `worker pick ${entityKey(workerHit.target)}`);

  const stationaryPool = [
    ...catalog.groups.trees,
    ...catalog.groups.stone,
    ...catalog.groups.iron,
    ...catalog.groups.structures,
  ];
  assert(stationaryPool.length > 0, `picking smoke requires stationary targets; catalog=${JSON.stringify(catalog.counts)}`);
  let stationaryHit = await findVisibleCandidate(page, stationaryPool);
  if (!stationaryHit) {
    await panTowardTarget(page, stationaryPool[0]);
    stationaryHit = await findVisibleCandidate(page, stationaryPool);
  }
  assert(stationaryHit, `picking smoke could not find any 3D+DOM-unoccluded stationary target after pan`);
  await assertRealPick(
    page,
    stationaryHit.target,
    `stationary pick ${stationaryHit.target.slug}/${entityKey(stationaryHit.target)}`,
  );

  // Scatter-adjacent boundary precision: select a scatter entity adjacent to another entity,
  // then click an immediately adjacent boundary pixel and verify exact selection change.
  const scatterPool = catalog.groups.scatterAdjacent;
  assert(scatterPool.length > 0, `picking smoke requires scatterAdjacent targets; catalog=${JSON.stringify(catalog.counts)}`);
  let scatterHit = await findVisibleCandidate(page, scatterPool);
  if (!scatterHit) {
    await panTowardTarget(page, scatterPool[0]);
    scatterHit = await findVisibleCandidate(page, scatterPool);
  }
  assert(scatterHit, `picking smoke could not find a visible unoccluded scatterAdjacent target`);
  await assertRealPick(
    page,
    scatterHit.target,
    `scatter pick ${scatterHit.target.slug}/${entityKey(scatterHit.target)}`,
  );
  const boundary = await page.evaluate(independentOracle, {
    mode: 'adjacent-boundary',
    target: { index: scatterHit.target.index, generation: scatterHit.target.generation },
  });
  assert(boundary.found, `scatter-adjacent boundary probe failed: ${JSON.stringify(boundary)}`);
  await realCanvasClick(page, boundary.point);
  const afterBoundary = await readE2eSnapshot(page);
  const boundaryActual = afterBoundary.selected_units?.map((u) => entityKey(u)) ?? [];
  if (boundary.expected.kind === 'entity') {
    const expectedKey = `${boundary.expected.index}:${boundary.expected.generation}`;
    assert.deepEqual(
      boundaryActual,
      [expectedKey],
      `scatter-adjacent boundary entity mismatch: expected [${expectedKey}], got ${JSON.stringify(boundaryActual)}`,
    );
  } else {
    assert.deepEqual(
      boundaryActual,
      [],
      `scatter-adjacent bare ${boundary.expected.kind} boundary must clear selection, got ${JSON.stringify(boundaryActual)}`,
    );
  }
  log(`P1.7-L2-01 picking smoke PASS: worker, stationary (${stationaryHit.target.slug}), and scatter-adjacent boundary (${boundary.expected.kind}) matched`);
}

async function runP17PickingStress(page) {
  log('P1.7-L2-01 stress: ensuring structure fixture & pausing simulation for 100 real-pointer independent-ray cases');
  const initialCatalog = await page.evaluate(independentOracle, { mode: 'catalog' });
  if (initialCatalog.groups.structures.length === 0) {
    // Sandbox starts with ecology + units only; place real structure blueprints
    // via genuine UI/pointer input so the structure category is populated deterministically.
    await setPaused(page, false);
    await openBuildDrawer(page);
    const buttons = await page.locator('#drawer-build [data-archetype-id]').evaluateAll((nodes) =>
      nodes.map((node) => ({
        archetypeId: node.getAttribute('data-archetype-id'),
        button: node.id,
      })));
    const wanted = [
      buttons.find((button) => /stockpile/i.test(button.button)) ?? buttons[0],
      buttons.find((button) => /campfire/i.test(button.button)),
    ].filter(Boolean);
    assert(wanted.length > 0, 'picking-stress structure setup requires a buildable structure button');
    for (const [idx, buildButton] of wanted.entries()) {
      const archetypeId = Number(buildButton.archetypeId);
      const sitesBefore = (await readE2eSnapshot(page)).construction_sites.length;
      await startPlacement(page, buildButton);
      const sitePoint = await findTerrainClick(page, {
        archetypeId,
        valid: true,
        radiusMeters: 30 + idx * 8,
      });
      assert(sitePoint.found, `picking-stress structure setup terrain search failed: ${JSON.stringify(sitePoint)}`);
      await page.mouse.move(sitePoint.point[0], sitePoint.point[1]);
      await page.waitForFunction(
        () => document.querySelector('#badge-build-suitability')?.getAttribute('data-placement-status') === 'valid',
        null,
        { timeout: 10_000 },
      );
      await realCanvasClick(page, sitePoint.point);
      await page.waitForFunction(
        (before) => window.__econRtsE2E?.readSnapshot?.()?.construction_sites?.length === before + 1,
        sitesBefore,
        { timeout: 20_000 },
      );
    }
    await page.locator('#btn-rts-build-drawer').click();
    await page.locator('#drawer-build').waitFor({ state: 'hidden', timeout: 8_000 });
    const afterPlace = await readE2eSnapshot(page);
    await waitForBevyFrames(page, afterPlace.frame, 2, 'settle placed structure entities in E2E snapshot');
  }

  const initialPrep = await prepareStrategicPicking(page, 7, { batchZoom: true });
  // Adjust strategic camera pitch shallower (~ -0.39 rad) via real MMB drag and pan
  // slightly south with KeyS so all 6 target categories (incl. timber_tree + overlaps)
  // are simultaneously in the uncovered viewport sweet spot without ping-pong panning.
  const stressBox = await page.locator('#bevy-canvas').boundingBox();
  assert(stressBox, '#bevy-canvas bounds available for strategic pitch/pan framing');
  const cx = stressBox.x + stressBox.width * 0.52;
  const cy = stressBox.y + stressBox.height * 0.52;
  await page.mouse.move(cx, cy);
  let frameCursor = (await readE2eSnapshot(page)).frame;
  await page.mouse.down({ button: 'middle' });
  await page.mouse.move(cx, cy - 75, { steps: 4 });
  await page.mouse.up({ button: 'middle' });
  frameCursor = (await waitForBevyFrames(page, frameCursor, 2, 'picking-stress shallow MMB pitch')).frame;
  await page.locator('#bevy-canvas').focus().catch(() => {});
  await page.keyboard.down('KeyS');
  try {
    await waitForBevyFrames(page, frameCursor, 5, 'picking-stress KeyS framing');
  } finally {
    await page.keyboard.up('KeyS').catch(() => {});
  }
  const catalog = initialPrep;
  const nowStrategic = await readE2eSnapshot(page);
  log(`P1.7 picking stress catalog: ${JSON.stringify(catalog.counts)}; structures=${catalog.groups.structures.length}; render_scale=${catalog.renderScale}; `
    + `camera_mode=${nowStrategic.camera_mode}; camera=${JSON.stringify(nowStrategic.camera_world_pos)}`);
  const groups = [
    ['worker', catalog.groups.workers],
    ['timber_tree', catalog.groups.trees],
    ['stone_outcrop', catalog.groups.stone],
    ['iron_outcrop', catalog.groups.iron],
    ['structure', catalog.groups.structures],
    ['scatter-adjacent', catalog.groups.scatterAdjacent],
  ];
  for (const [name, entities] of groups) {
    assert(entities.length > 0, `P1.7 picking coverage requires visible-world ${name} targets; catalog=${JSON.stringify(catalog.counts)}`);
  }

  let seed = 0x17c0ffee;
  const next = (max) => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed % max;
  };
  const categoryMatches = Object.fromEntries(groups.map(([name]) => [name, 0]));
  let exactMatches = 0;
  let occlusionCases = 0;
  let occlusionMatches = 0;
  const failures = [];
  const caseLimit = 100;
  const stressTimeoutMs = resolveTimeoutOverrideMs('CTX_PICKING_STRESS_TIMEOUT_MS')
    ?? resolveTimeoutOverrideMs('CTX_NODE_TIMEOUT_MS')
    ?? 600_000;
  const nodeTimeoutMs = resolveTimeoutOverrideMs('CTX_NODE_TIMEOUT_MS');
  const stressStartMs = Date.now();
  const stressLoopDeadline = stressStartMs + stressTimeoutMs;
  const nodeBudgetDeadline = nodeTimeoutMs !== null
    ? PROCESS_START_MS + nodeTimeoutMs - Math.min(5_000, Math.floor(nodeTimeoutMs * 0.1))
    : Infinity;
  const stressDeadline = Math.min(stressLoopDeadline, nodeBudgetDeadline);
  log(`P1.7 picking stress budget: stress_timeout=${stressTimeoutMs}ms; node_timeout=${nodeTimeoutMs ?? 'unset'}`);
  let cachedProjKey = null;
  let cachedSafeSet = null;
  let panCount = 0;
  let extraConfirmFrames = 0;

  for (let i = 0; i < caseLimit; i += 1) {
    assert(Date.now() < stressDeadline,
      `P1.7 picking stress exceeded ${stressTimeoutMs}ms budget (node_timeout=${nodeTimeoutMs ?? 'unset'}) after ${i}/${caseLimit} cases; no partial sample is accepted as PASS`);
    const caseStartMs = Date.now();
    const caseStartFrame = (await readE2eSnapshot(page)).frame;
    if (i % 5 === 0) await perturbCameraWithPointer(page, i);
    const [name, pool] = groups[i % groups.length];
    const eligibleIds = new Set(pool.map(entityKey));
    let live = await readE2eSnapshot(page);
    const visibleInSafeArea = async (snapshot) => {
      const projKey = `${snapshot.camera_revision}:${snapshot.selected_units?.length ?? 0}:${snapshot.selected_units?.[0]?.archetype_id ?? 'none'}`;
      if (cachedProjKey !== projKey || !cachedSafeSet) {
        const projected = await page.evaluate(independentOracle, { mode: 'projected-entities', skipBase: true });
        cachedSafeSet = new Set(
          projected.entities
            .filter((entity) => entity.centerSafe)
            .map((entity) => `${entity.index}:${entity.generation}`),
        );
        cachedProjKey = projKey;
      }
      return snapshot.entities.filter((entity) =>
        eligibleIds.has(entityKey(entity)) && cachedSafeSet.has(entityKey(entity)),
      );
    };
    let visible = await visibleInSafeArea(live);
    let casePanned = false;
    if (visible.length === 0) {
      // Real strategic WASD input pans toward a deterministic target whenever
      // earlier category pans or perturbations shifted this category out of view.
      casePanned = true;
      panCount += 1;
      const focusIdx = next(pool.length);
      const focus = pool[focusIdx];
      let pan = await panTowardTarget(page, focus);
      live = await readE2eSnapshot(page);
      visible = await visibleInSafeArea(live);
      if (visible.length === 0 && pool.length > 1) {
        const alt = pool[(focusIdx + 1) % pool.length];
        pan = await panTowardTarget(page, alt);
        live = await readE2eSnapshot(page);
        visible = await visibleInSafeArea(live);
      }
      if (visible.length === 0) {
        failures.push(`case=${i} class=${name} pan did not expose a safe screen target: ${JSON.stringify(pan)}`);
      }
    }
    let accepted = null;
    const start = visible.length > 0 ? next(visible.length) : 0;
    const tryLimit = Math.min(8, visible.length);
    const preferOverlap = occlusionCases < 2;
    for (let attempt = 0; attempt < tryLimit; attempt += 1) {
      const target = visible[(start + attempt) % visible.length];
      const candidate = await findTargetClick(page, target);
      if (candidate.found) {
        if (!accepted) accepted = { target, candidate };
        if (!preferOverlap || candidate.overlapCount >= 2 || attempt >= 3) {
          if (candidate.overlapCount >= 2) accepted = { target, candidate };
          break;
        }
      }
    }
    if (!accepted && visible.length === 0) {
      // Fallback: check pool directly in case entity center was behind HUD while an offset pixel is safe.
      const poolStart = next(pool.length);
      for (let attempt = 0; attempt < Math.min(6, pool.length); attempt += 1) {
        const target = pool[(poolStart + attempt) % pool.length];
        const candidate = await findTargetClick(page, target);
        if (candidate.found) {
          accepted = { target, candidate };
          break;
        }
      }
    }
    if (!accepted) {
      failures.push(`case=${i} class=${name} no independent-oracle-visible target; pool=${pool.length}; visible=${visible.length}`);
      if (i % 10 === 9) log(`P1.7 picking progress: case=${i + 1}/100; exact=${exactMatches}; overlaps=${occlusionMatches}/${occlusionCases}`);
      continue;
    }
    let matchedCategory = name;
    let { target, candidate } = accepted;
    if (i >= caseLimit - 3 && occlusionCases === 0) {
      const overlapProbe = await page.evaluate(independentOracle, { mode: 'overlap' });
      if (overlapProbe.found && overlapProbe.expected?.kind === 'entity') {
        const overlapTarget = live.entities.find((e) =>
          e.index === overlapProbe.expected.index && e.generation === overlapProbe.expected.generation);
        if (overlapTarget) {
          target = overlapTarget;
          candidate = { ...overlapProbe, overlapCount: overlapProbe.intersections.length };
          const ownerGroup = groups.find(([, grp]) => grp.some((g) => entityKey(g) === entityKey(overlapTarget)));
          if (ownerGroup) matchedCategory = ownerGroup[0];
        }
      }
    }
    categoryMatches[matchedCategory] += 1;
    if (candidate.overlapCount >= 2) occlusionCases += 1;
    await realCanvasClick(page, candidate.point, { minFrames: 1, skipPreMove: true });
    let selected = await readE2eSnapshot(page);
    let actual = selected.selected_units?.map((unit) => entityKey(unit)) ?? [];
    let matched = actual.length === 1 && actual[0] === entityKey(target);
    if (!matched) {
      extraConfirmFrames += 1;
      selected = await waitForBevyFrames(page, selected.frame, 1, `confirm picking case ${i} selection`);
      actual = selected.selected_units?.map((unit) => entityKey(unit)) ?? [];
      matched = actual.length === 1 && actual[0] === entityKey(target);
    }
    if (matched) {
      exactMatches += 1;
      if (candidate.overlapCount >= 2) occlusionMatches += 1;
    } else {
      failures.push(
        `case=${i} class=${name} target=${entityKey(target)} expected=${JSON.stringify(candidate.expected)} `
        + `actual_selected=${JSON.stringify(selected.selected_units?.map((unit) => [unit.index, unit.generation]))} `
        + `point=${JSON.stringify(candidate.point)} overlap_count=${candidate.overlapCount} `
        + `intersections=${JSON.stringify(candidate.intersections)}`,
      );
    }
    if (casePanned || i % 10 === 9) {
      const elapsedSec = ((Date.now() - stressStartMs) / 1000).toFixed(1);
      const caseMs = Date.now() - caseStartMs;
      const caseFrames = selected.frame - caseStartFrame;
      log(
        `P1.7 picking progress: case=${i + 1}/${caseLimit} class=${name} vis=${visible.length} `
        + `panned=${casePanned} case_ms=${caseMs} case_frames=${caseFrames} `
        + `exact=${exactMatches} overlaps=${occlusionMatches}/${occlusionCases} `
        + `pans=${panCount} extra_frames=${extraConfirmFrames} frame=${selected.frame} elapsed=${elapsedSec}s`,
      );
    }
  }

  log(
    `P1.7 picking measurements: exact=${exactMatches}/${caseLimit}; overlap=${occlusionMatches}/${occlusionCases}; `
    + `class_cases=${JSON.stringify(categoryMatches)}; seed=0x17c0ffee`,
  );
  assert.equal(failures.length, 0, `P1.7 real-pointer picking diagnostics:\n${failures.join('\n')}`);
  assert(exactMatches >= 99, `P1.7 exact selection accuracy ${exactMatches}/100 is below 99/100`);
  assert(occlusionCases > 0, 'P1.7 requires at least one independently observed nearest-occluder overlap case');
  assert.equal(occlusionMatches, occlusionCases, 'P1.7 nearest-occluder overlap accuracy must be 100%');
  for (const [name, count] of Object.entries(categoryMatches)) {
    assert(count > 0, `P1.7 coverage missing target class ${name}`);
  }
  log('P1.7-L2-01 stress PASS: 100 deterministic fixed-seed real-pointer picking cases');
}

async function runP17ProjectedBadgeGate(page) {
  log('P1.7-L2-02: unpausing and measuring floating badges against independent matrix projection');
  await setPaused(page, false);
  const unpauseSnap = await readE2eSnapshot(page);
  await waitForBevyFrames(page, unpauseSnap.frame, 3, 'settle projected badges after unpause');
  let badges = await page.locator('#rts-projected-overlays [data-badge-id]').count();
  if (badges === 0) {
    const catalog = await page.evaluate(independentOracle, { mode: 'catalog' });
    const pioneers = catalog.groups.workers.filter((w) => /pioneer/i.test(w.slug));
    const workerPool = pioneers.length > 0 ? pioneers : catalog.groups.workers;
    let workerHit = await findVisibleCandidate(page, workerPool);
    if (!workerHit && workerPool.length > 0) {
      await panTowardTarget(page, workerPool[0]);
      workerHit = await findVisibleCandidate(page, workerPool);
    }
    assert(workerHit, 'P1.7 projected badge setup requires a visible worker');
    await realCanvasClick(page, workerHit.pick.point);
    const afterSelect = await readE2eSnapshot(page);
    await waitForBevyFrames(page, afterSelect.frame, 2, 'check selected worker pill badge');
    badges = await page.locator('#rts-projected-overlays [data-badge-id]').count();
    if (badges === 0) {
      // Selected worker is Idle; issue a real RMB ContextualOrder to a visible resource so it exhibits an active job pill.
      const resourcePool = [
        ...catalog.groups.trees,
        ...catalog.groups.stone,
        ...catalog.groups.iron,
      ];
      let resourceHit = await findVisibleCandidate(page, resourcePool);
      if (!resourceHit && resourcePool.length > 0) {
        await panTowardTarget(page, resourcePool[0]);
        resourceHit = await findVisibleCandidate(page, resourcePool);
      }
      assert(resourceHit, 'P1.7 projected badge setup requires a visible resource for ContextualOrder');
      await realCanvasClick(page, resourceHit.pick.point, { button: 'right' });
    }
    await page.waitForFunction(
      () => document.querySelector('#rts-projected-overlays [data-badge-id]'),
      null,
      { timeout: 15_000 },
    );
    badges = await page.locator('#rts-projected-overlays [data-badge-id]').count();
  }
  assert(badges > 0, 'P1.7 requires at least one visible floating badge in #rts-projected-overlays');

  const box = await page.locator('#bevy-canvas').boundingBox();
  assert(box, '#bevy-canvas bounds available for projected badge camera movement');
  const centerX = box.x + box.width * 0.52;
  const centerY = box.y + box.height * 0.50;
  await page.mouse.move(centerX, centerY);
  const dragStart = await readE2eSnapshot(page);
  await page.mouse.down({ button: 'middle' });
  let observedFrame = (await waitForBevyFrames(page, dragStart.frame, 1, 'badge camera drag start')).frame;
  const samplePromise = page.evaluate(async () => {
    const samples = [];
    for (let i = 0; i < 36; i += 1) {
      await new Promise((resolve) => requestAnimationFrame(resolve));
      const snap = window.__econRtsE2E.readSnapshot();
      const layer = document.querySelector('#rts-projected-overlays');
      const badge = layer?.querySelector('[data-badge-id]');
      if (!snap || !layer || !badge) {
        samples.push({ missing: true, frame: snap?.frame ?? null });
        continue;
      }
      const id = badge.getAttribute('data-badge-id');
      const oracleBadge = snap.badges.find((entry) => entry.id === id);
      if (!oracleBadge) {
        samples.push({ missing: true, frame: snap.frame, id });
        continue;
      }
      const rect = badge.getBoundingClientRect();
      const m = snap.ndc_from_world;
      const p = [...oracleBadge.anchor_world, 1];
      const clip = [0, 0, 0, 0];
      for (let r = 0; r < 4; r += 1) {
        for (let c = 0; c < 4; c += 1) clip[r] += m[c][r] * p[c];
      }
      const ndc = [clip[0] / clip[3], clip[1] / clip[3]];
      const canvasRect = document.querySelector('#bevy-canvas').getBoundingClientRect();
      const projected = [
        canvasRect.left + (ndc[0] + 1) * 0.5 * snap.viewport[0],
        canvasRect.top + (1 - ndc[1]) * 0.5 * snap.viewport[1],
      ];
      const actual = [rect.x + rect.width * 0.5, rect.bottom];
      const projectionFrameAttribute = layer.getAttribute('data-projection-frame');
      samples.push({
        id,
        label: oracleBadge?.label ?? '',
        errorPx: Math.hypot(actual[0] - projected[0], actual[1] - projected[1]),
        frame: snap.frame,
        badgeFrame: oracleBadge?.frame ?? null,
        projectionFrame: projectionFrameAttribute === null ? null : Number(projectionFrameAttribute),
        actual,
        projected,
      });
    }
    return samples;
  });
  const dragPromise = (async () => {
    for (let i = 0; i < 28; i += 1) {
      const dx = i % 2 === 0 ? 7 : -7;
      const dy = i % 4 < 2 ? 3 : -3;
      await page.mouse.move(centerX + dx * (i + 1), centerY + dy * (i + 1), { steps: 1 });
      observedFrame = (await waitForBevyFrames(
        page,
        observedFrame,
        1,
        `badge camera drag step ${i + 1}/28`,
      )).frame;
      if (i % 5 === 0) {
        await page.mouse.wheel(0, i % 10 === 0 ? 35 : -35);
        observedFrame = (await waitForBevyFrames(
          page,
          observedFrame,
          1,
          `badge camera zoom step ${i + 1}/28`,
        )).frame;
      }
      if (i === 13) {
        await page.keyboard.down('KeyW');
        observedFrame = (await waitForBevyFrames(page, observedFrame, 4, 'badge camera pan with KeyW')).frame;
        await page.keyboard.up('KeyW');
      }
    }
  })();
  let samples;
  try {
    [samples] = await Promise.all([samplePromise, dragPromise]);
  } finally {
    await page.mouse.up({ button: 'middle' });
  }
  const validSamples = samples.filter((sample) => !sample.missing);
  assert(validSamples.length >= 20, `P1.7 same-frame badge test captured ${validSamples.length}/36 frames`);
  const bad = validSamples.filter((sample) => !Number.isFinite(sample.errorPx) || sample.errorPx > 2.0);
  const lagged = validSamples.filter((sample) =>
    sample.projectionFrame === null
    || sample.frame - sample.projectionFrame > 2
    || sample.projectionFrame - sample.frame > 1);
  const advancing = validSamples.reduce((count, sample, index) =>
    index > 0 && sample.projectionFrame > validSamples[index - 1].projectionFrame ? count + 1 : count, 0);
  const maxError = Math.max(...validSamples.map((sample) => sample.errorPx));
  log(
    `P1.7 badge measurements: frames=${validSamples.length}; max_anchor_error=${maxError.toFixed(3)}px; `
    + `projection_frame_advances=${advancing}; lagged_samples=${lagged.length}`,
  );
  assert.equal(bad.length, 0, `P1.7 badge anchor projection exceeded 2 CSS px:\n${JSON.stringify(bad.slice(0, 6))}`);
  assert.equal(lagged.length, 0, `P1.7 data-projection-frame lag diagnostics:\n${JSON.stringify(lagged.slice(0, 6))}`);
  assert(advancing >= 10, `P1.7 projection frame advanced only ${advancing} times across 36 rAF samples`);
  log('P1.7-L2-02 badge smoke assertions passed');
}

async function openBuildDrawer(page) {
  const drawer = page.locator('#drawer-build');
  if (!(await drawer.isVisible())) {
    await page.locator('#btn-rts-build-drawer').click();
    await drawer.waitFor({ state: 'visible', timeout: 8_000 });
  }
}

async function chooseBuildArchetype(page) {
  await openBuildDrawer(page);
  const buttons = await page.locator('#drawer-build [data-archetype-id]').evaluateAll((nodes) =>
    nodes.map((node) => ({
      archetypeId: node.getAttribute('data-archetype-id'),
      button: node.id,
      label: node.innerText,
    })));
  assert(buttons.length > 0, 'P1.7 build drawer exposes [data-archetype-id] buttons');
  const selected = buttons.find((button) => /campfire/i.test(button.button))
    ?? buttons.find((button) => /stockpile/i.test(button.button))
    ?? buttons[0];
  return selected;
}

async function startPlacement(page, button) {
  const before = await readE2eSnapshot(page);
  await page.locator(`#${button.button}`).click();
  await waitForBevyFrames(page, before.frame, 2, `select blueprint ${button.archetypeId}`);
}

async function runP17BlueprintGate(page) {
  log('P1.7-L2-04: testing strategic, invalid, possessed, and paused real-click blueprint placement');
  await setPaused(page, false);
  const mode = await page.locator('#rts-hud-root').getAttribute('data-e2e-mode');
  if (mode === 'possessed') {
    await page.locator('#btn-rts-possess').click();
    await page.waitForFunction(
      () => window.__econRtsE2E?.readSnapshot?.()?.camera_mode === 'strategic',
      null,
      { timeout: 10_000 },
    );
  }
  const button = await chooseBuildArchetype(page);
  const archetypeId = Number(button.archetypeId);
  assert(Number.isInteger(archetypeId), `invalid data-archetype-id: ${button.archetypeId} (button=${button.button})`);
  const sitesBefore = (await readE2eSnapshot(page)).construction_sites.length;
  await startPlacement(page, button);
  const strategic = await findTerrainClick(page, { archetypeId, valid: true });
  assert(strategic.found, `P1.7 strategic valid terrain search failed: ${JSON.stringify(strategic)}`);
  await page.mouse.move(strategic.point[0], strategic.point[1]);
  await page.waitForFunction(
    () => document.querySelector('#badge-build-suitability')?.getAttribute('data-placement-status') === 'valid',
    null,
    { timeout: 8_000 },
  );
  await realCanvasClick(page, strategic.point);
  await page.waitForFunction(
    (before) => window.__econRtsE2E?.readSnapshot?.()?.construction_sites?.length === before + 1,
    sitesBefore,
    { timeout: 20_000 },
  );
  let snap = await readE2eSnapshot(page);
  const firstSite = snap.construction_sites.at(-1);
  const distance = Math.hypot(
    firstSite.render_pos[0] - strategic.expectedSnappedRenderPos[0],
    firstSite.render_pos[1] - strategic.expectedSnappedRenderPos[1],
    firstSite.render_pos[2] - strategic.expectedSnappedRenderPos[2],
  );
  assert(distance <= 0.05,
    `P1.7 strategic snapped placement mismatch: expected=${JSON.stringify(strategic.expectedSnappedRenderPos)} `
    + `actual=${JSON.stringify(firstSite.render_pos)} distance=${distance}`);
  log(`P1.7 strategic blueprint: site=${firstSite.index}:${firstSite.generation}, snapped_error=${distance.toFixed(4)} render units`);

  // Invalid rejection is isolated with the simulation paused so any accidental
  // inventory/entity/state mutation is observable rather than hidden by ticks.
  await setPaused(page, true);
  await startPlacement(page, button);
  const invalid = await findTerrainClick(page, {
    archetypeId,
    valid: false,
    preferWater: true,
    radiusMeters: 42,
  });
  assert(invalid.found, `P1.7 invalid terrain search failed: ${JSON.stringify(invalid)}`);
  const invalidBefore = await readE2eSnapshot(page);
  await page.mouse.move(invalid.point[0], invalid.point[1]);
  await page.waitForFunction(
    () => document.querySelector('#badge-build-suitability')?.getAttribute('data-placement-status') === 'invalid',
    null,
    { timeout: 8_000 },
  );
  await realCanvasClick(page, invalid.point);
  await page.waitForFunction(
    () => {
      const error = document.querySelector('#badge-build-error');
      return error && error.textContent.trim().length > 0;
    },
    null,
    { timeout: 8_000 },
  );
  const invalidStatus = await page.locator('#badge-build-suitability').getAttribute('data-placement-status');
  const invalidReason = await page.locator('#badge-build-suitability').getAttribute('data-placement-reason');
  assert.equal(invalidStatus, 'invalid', 'P1.7 invalid click exposes data-placement-status=invalid');
  assert(invalidReason?.trim(), 'P1.7 invalid click exposes non-empty data-placement-reason');
  const invalidAfter = await readE2eSnapshot(page);
  assert.equal(invalidAfter.state_hash, invalidBefore.state_hash, 'P1.7 invalid placement must not mutate simulation state');
  assert.equal(invalidAfter.entities.length, invalidBefore.entities.length, 'P1.7 invalid placement must not mutate entity count');
  assert.equal(invalidAfter.construction_sites.length, invalidBefore.construction_sites.length, 'P1.7 invalid placement must not create a site');
  assert.deepEqual(
    invalidAfter.entities.map((entity) => [entity.index, entity.generation]),
    invalidBefore.entities.map((entity) => [entity.index, entity.generation]),
    'P1.7 invalid placement must not mutate entity IDs',
  );
  log(`P1.7 invalid placement rejected: reason=${invalidReason}; no state/entity/site mutation`);
  await page.locator('#btn-rts-cancel-build').click();

  await setPaused(page, false);
  await page.locator('#bevy-canvas').focus().catch(() => {});
  await page.keyboard.press('F1');
  await page.waitForFunction(
    () => {
      const snap = window.__econRtsE2E?.readSnapshot?.();
      return snap?.camera_mode === 'possessed';
    },
    null,
    { timeout: 12_000 },
  );
  // Wait for ThirdPersonFollow camera pose and Possessed control mode to settle before probing hover_pick.
  const preSettle = await readE2eSnapshot(page);
  await waitForBevyFrames(page, preSettle.frame, 3, 'ThirdPersonFollow camera settle');
  // ThirdPersonFollow (F1 Possessed) hover_pick verification against independent oracle.
  const possessedSnap = await readE2eSnapshot(page);
  const possessedTerrainHover = await findTerrainClick(page, { archetypeId, valid: true, radiusMeters: 32 });
  assert(possessedTerrainHover.found, `P1.7 possessed picking probe failed: ${JSON.stringify(possessedTerrainHover)}`);
  await page.mouse.move(possessedTerrainHover.point[0], possessedTerrainHover.point[1]);
  await waitForBevyFrames(page, possessedSnap.frame, 3, 'possessed hover_pick update');
  const hoveredSnap = await readE2eSnapshot(page);
  assert.equal(
    hoveredSnap.hover_pick?.kind,
    possessedTerrainHover.expectedPick.kind,
    `Possessed ThirdPersonFollow hover_pick kind mismatch: expected=${possessedTerrainHover.expectedPick.kind}, actual=${JSON.stringify(hoveredSnap.hover_pick)}`,
  );
  await startPlacement(page, button);
  const possessed = await findTerrainClick(page, { archetypeId, valid: true, radiusMeters: 36 });
  assert(possessed.found, `P1.7 possessed valid terrain search failed: ${JSON.stringify(possessed)}`);
  const possessedBefore = (await readE2eSnapshot(page)).construction_sites.length;
  await page.mouse.move(possessed.point[0], possessed.point[1]);
  await page.waitForFunction(
    () => document.querySelector('#badge-build-suitability')?.getAttribute('data-placement-status') === 'valid',
    null,
    { timeout: 8_000 },
  );
  await realCanvasClick(page, possessed.point);
  await page.waitForFunction(
    (before) => window.__econRtsE2E?.readSnapshot?.()?.construction_sites?.length === before + 1,
    possessedBefore,
    { timeout: 20_000 },
  );
  snap = await readE2eSnapshot(page);
  const possessedSite = snap.construction_sites.at(-1);
  const possessedDistance = Math.hypot(
    possessedSite.render_pos[0] - possessed.expectedSnappedRenderPos[0],
    possessedSite.render_pos[1] - possessed.expectedSnappedRenderPos[1],
    possessedSite.render_pos[2] - possessed.expectedSnappedRenderPos[2],
  );
  assert(possessedDistance <= 0.05,
    `P1.7 possessed snapped placement mismatch: expected=${JSON.stringify(possessed.expectedSnappedRenderPos)} `
    + `actual=${JSON.stringify(possessedSite.render_pos)} distance=${possessedDistance}`);
  log(`P1.7 possessed blueprint spawned: ${possessedSite.index}:${possessedSite.generation}`);
  await page.locator('#btn-rts-possess').click();
  await page.waitForFunction(
    () => window.__econRtsE2E?.readSnapshot?.()?.camera_mode === 'strategic',
    null,
    { timeout: 12_000 },
  );

  await setPaused(page, true);
  await startPlacement(page, button);
  const pausedPoint = await findTerrainClick(page, { archetypeId, valid: true, radiusMeters: 38 });
  assert(pausedPoint.found, `P1.7 paused valid terrain search failed: ${JSON.stringify(pausedPoint)}`);
  const pausedBefore = await readE2eSnapshot(page);
  await page.mouse.move(pausedPoint.point[0], pausedPoint.point[1]);
  await page.waitForFunction(
    () => document.querySelector('#badge-build-suitability')?.getAttribute('data-placement-status') === 'valid',
    null,
    { timeout: 8_000 },
  );
  await realCanvasClick(page, pausedPoint.point);
  await page.waitForFunction(
    () => (window.__econRtsE2E?.readSnapshot?.()?.pending_blueprint_count ?? 0) > 0,
    null,
    { timeout: 8_000 },
  );
  await page.locator('#badge-pending-blueprints').waitFor({ state: 'visible', timeout: 8_000 });
  const pending = await readE2eSnapshot(page);
  assert.equal(pending.construction_sites.length, pausedBefore.construction_sites.length,
    'P1.7 paused placement remains pending and does not spawn early');
  assert(pending.pending_blueprint_count > 0, 'P1.7 paused placement increments pending_blueprint_count');
  await setPaused(page, false);
  await page.waitForFunction(
    (before) => {
      const current = window.__econRtsE2E?.readSnapshot?.();
      return current?.pending_blueprint_count === 0
        && current.construction_sites.length === before + 1;
    },
    pausedBefore.construction_sites.length,
    { timeout: 20_000 },
  );
  const resumed = await readE2eSnapshot(page);
  const resumedSite = resumed.construction_sites.at(-1);
  const resumedDistance = Math.hypot(
    resumedSite.render_pos[0] - pausedPoint.expectedSnappedRenderPos[0],
    resumedSite.render_pos[1] - pausedPoint.expectedSnappedRenderPos[1],
    resumedSite.render_pos[2] - pausedPoint.expectedSnappedRenderPos[2],
  );
  assert(resumedDistance <= 0.05,
    `P1.7 resumed placement was not deterministic: expected=${JSON.stringify(pausedPoint.expectedSnappedRenderPos)} `
    + `actual=${JSON.stringify(resumedSite.render_pos)} distance=${resumedDistance}`);
  log(`P1.7 paused pending blueprint applied deterministically: ${resumedSite.index}:${resumedSite.generation}`);
}

async function runP17RealOrdersGate(page) {
  log('P1.7-L2-03 orders gate: real LMB marquee selection, 6-unit DirectSquad cap=5 saturation, and ContextualOrder progress');
  await setPaused(page, true);
  let catalog = await page.evaluate(independentOracle, { mode: 'catalog' });
  assert(
    catalog.groups.workers.length >= 6,
    `orders cap=5 saturation requires >= 6 friendly mobiles via ?e2e=1&e2e_extra_pioneers=2; got ${catalog.groups.workers.length}`,
  );

  // Zoom out slightly if needed so all 6 friendly mobiles project into uncovered canvas bounds.
  const canvasBox = await page.locator('#bevy-canvas').boundingBox();
  assert(canvasBox, '#bevy-canvas bounds available for marquee drag');
  const workerKeys = new Set(catalog.groups.workers.map(entityKey));
  let projectedWorkers = [];
  for (let zoomStep = 0; zoomStep <= 6; zoomStep += 1) {
    const projected = await page.evaluate(independentOracle, { mode: 'projected-entities' });
    projectedWorkers = projected.entities.filter((e) => workerKeys.has(`${e.index}:${e.generation}`));
    if (projectedWorkers.length === catalog.groups.workers.length && projectedWorkers.every((e) => e.baseSafe)) {
      break;
    }
    const snapBefore = await readE2eSnapshot(page);
    await page.mouse.move(canvasBox.x + canvasBox.width * 0.52, canvasBox.y + canvasBox.height * 0.52);
    await page.mouse.wheel(0, 120);
    await waitForBevyFrames(page, snapBefore.frame, 2, `marquee zoom-out step ${zoomStep + 1}`);
  }
  assert.equal(projectedWorkers.length, catalog.groups.workers.length, 'all 6 friendly mobiles projected');
  assert(
    projectedWorkers.every((e) => e.baseClient && e.baseSafe),
    `all 6 friendly mobiles must be inside uncovered canvas area for marquee: ${JSON.stringify(projectedWorkers)}`,
  );

  const xs = projectedWorkers.map((e) => e.baseClient[0]);
  const ys = projectedWorkers.map((e) => e.baseClient[1]);
  const minX = Math.min(...xs);
  const maxX = Math.max(...xs);
  const minY = Math.min(...ys);
  const maxY = Math.max(...ys);

  // Pick safe uncovered marquee corners enclosing all 6 projected mobile bases.
  let startPt = [minX - 18, minY - 18];
  let endPt = [maxX + 18, maxY + 18];
  const cornerCheck = await page.evaluate(independentOracle, {
    mode: 'check-safe',
    points: [startPt, endPt],
  });
  if (!cornerCheck.safe[0] || !cornerCheck.safe[1]) {
    startPt = [
      Math.max(canvasBox.x + 20, minX - 10),
      Math.max(canvasBox.y + 80, minY - 10),
    ];
    endPt = [
      Math.min(canvasBox.x + canvasBox.width - 20, maxX + 10),
      Math.min(canvasBox.y + canvasBox.height - 90, maxY + 10),
    ];
  }
  const boxMinLocalX = Math.min(startPt[0], endPt[0]) - canvasBox.x;
  const boxMaxLocalX = Math.max(startPt[0], endPt[0]) - canvasBox.x;
  const boxMinLocalY = Math.min(startPt[1], endPt[1]) - canvasBox.y;
  const boxMaxLocalY = Math.max(startPt[1], endPt[1]) - canvasBox.y;

  const expectedMarqueeKeys = projectedWorkers
    .filter((e) =>
      e.base[0] >= boxMinLocalX && e.base[0] <= boxMaxLocalX
      && e.base[1] >= boxMinLocalY && e.base[1] <= boxMaxLocalY,
    )
    .map((e) => `${e.index}:${e.generation}`)
    .sort();
  assert.equal(
    expectedMarqueeKeys.length,
    6,
    `marquee rectangle must enclose all 6 friendly mobiles; got ${expectedMarqueeKeys.length}`,
  );

  const beforeMarquee = await readE2eSnapshot(page);
  await page.mouse.move(startPt[0], startPt[1]);
  const f1 = (await waitForBevyFrames(page, beforeMarquee.frame, 1, 'marquee cursor at startPt')).frame;
  await page.mouse.down({ button: 'left' });
  const f2 = (await waitForBevyFrames(page, f1, 1, 'marquee LMB down')).frame;
  await page.mouse.move(endPt[0], endPt[1], { steps: 8 });
  const f3 = (await waitForBevyFrames(page, f2, 1, 'marquee drag to endPt')).frame;
  await page.mouse.up({ button: 'left' });
  const afterMarquee = await waitForBevyFrames(page, f3, 2, 'real LMB marquee selection');
  const actualMarqueeKeys = (afterMarquee.selected_units ?? []).map(entityKey).sort();
  assert.deepEqual(
    actualMarqueeKeys,
    expectedMarqueeKeys,
    `real LMB marquee selection mismatch: expected=${JSON.stringify(expectedMarqueeKeys)}, actual=${JSON.stringify(actualMarqueeKeys)}`,
  );
  log(`P1.7 real LMB marquee selected all ${actualMarqueeKeys.length} friendly mobiles`);

  const buildChoice = await chooseBuildArchetype(page);
  const archetypeId = Number(buildChoice.archetypeId);
  assert(Number.isInteger(archetypeId), `invalid data-archetype-id: ${buildChoice.archetypeId}`);
  // Close build drawer after reading archetypeId so bottom-right canvas stays uncovered during orders.
  await page.locator('#btn-rts-build-drawer').click();
  await page.locator('#drawer-build').waitFor({ state: 'hidden', timeout: 8_000 });
  const movePoint = await findTerrainClick(page, { archetypeId, valid: true, radiusMeters: 36 });
  assert(movePoint.found, `orders smoke could not find a valid bare-terrain RMB point: ${JSON.stringify(movePoint)}`);

  const moveBefore = await readE2eSnapshot(page);
  await realCanvasClick(page, movePoint.point, { button: 'right' });
  await setPaused(page, false);
  await waitForTick(page, moveBefore.tick + 1, 15_000);
  let snap = await readE2eSnapshot(page);
  assert.equal(snap.last_enqueued_cmd, 'MoveUnits',
    `bare-terrain RMB should enqueue MoveUnits within one tick; observed ${snap.last_enqueued_cmd}`);
  assert.equal(snap.retinue_cap, 5, `expected retinue_cap=5, observed ${snap.retinue_cap}`);
  assert.equal(snap.direct_squad_ids.length, 5,
    `6-unit MoveUnits must saturate DirectSquad at cap=5; observed ${snap.direct_squad_ids.length}/${snap.retinue_cap}`);
  const directCount = snap.selected_units.filter((u) => u.control_mode === 'DirectSquad').length;
  const autoCount = snap.selected_units.filter((u) => u.control_mode === 'Autonomous').length;
  assert.equal(directCount, 5, `expected exactly 5 selected units in DirectSquad, got ${directCount}`);
  assert.equal(autoCount, 1, `expected 6th selected unit to stay Autonomous, got ${autoCount}`);
  log(`P1.7 6-unit MoveUnits cap=5 saturation verified: DirectSquad=${directCount}/${snap.retinue_cap}, Autonomous=${autoCount}`);

  // Pick one of the DirectSquad workers for ContextualOrder -> Autonomous release + harvest progress.
  const worker = catalog.groups.workers.find((w) =>
    snap.direct_squad_ids.some(([idx, gen]) => idx === w.index && gen === w.generation),
  );
  assert(worker, 'expected at least one worker in DirectSquad');

  await setPaused(page, true);
  snap = await readE2eSnapshot(page);
  let movedWorker = snap.entities.find((entity) => entity.index === worker.index && entity.generation === worker.generation);
  assert(movedWorker, `moved worker ${entityKey(worker)} is absent from the paused snapshot`);
  // Reselect movedWorker FIRST while it is in view (shrinks #card-selection and keeps
  // worker selected even if we subsequently pan toward a harvestable resource).
  if (!(await findTargetClick(page, movedWorker)).found) {
    for (let zoomStep = 0; zoomStep < 2; zoomStep += 1) {
      const zoomBefore = await readE2eSnapshot(page);
      await page.mouse.move(canvasBox.x + canvasBox.width * 0.52, canvasBox.y + canvasBox.height * 0.52);
      await page.mouse.wheel(0, 120);
      await waitForBevyFrames(page, zoomBefore.frame, 2, `reselect worker zoom-out step ${zoomStep + 1}/2`);
      snap = await readE2eSnapshot(page);
      movedWorker = snap.entities.find((entity) => entity.index === worker.index && entity.generation === worker.generation);
      if (movedWorker && (await findTargetClick(page, movedWorker)).found) break;
    }
    if (movedWorker && !(await findTargetClick(page, movedWorker)).found) {
      await panTowardTarget(page, movedWorker, { maxAttempts: 6, framesPerAttempt: 4 });
      snap = await readE2eSnapshot(page);
      movedWorker = snap.entities.find((entity) => entity.index === worker.index && entity.generation === worker.generation);
    }
  }
  assert(movedWorker, `moved worker ${entityKey(worker)} is absent after camera framing`);
  const selectedWorker = await assertRealPick(page, movedWorker, `reselect DirectSquad worker ${entityKey(worker)}`);
  assert(selectedWorker.direct_squad_ids.some(([index, generation]) =>
    index === worker.index && generation === worker.generation),
  `real pointer selection lost DirectSquad membership before ContextualOrder: ${JSON.stringify(selectedWorker.direct_squad_ids)}`);

  snap = await readE2eSnapshot(page);
  const resources = snap.entities
    .filter((entity) => entity.is_economic_target
      && entity.remaining_yield > 0
      && /timber_tree|stone_outcrop|iron_outcrop/i.test(entity.slug))
    .sort((a, b) => Math.hypot(a.render_pos[0] - movedWorker.render_pos[0], a.render_pos[2] - movedWorker.render_pos[2])
      - Math.hypot(b.render_pos[0] - movedWorker.render_pos[0], b.render_pos[2] - movedWorker.render_pos[2]));
  assert(resources.length > 0, 'orders gate requires an active harvestable tree or mineral target');

  const scanVisibleResource = async () => {
    const current = await readE2eSnapshot(page);
    for (const candidate of resources) {
      const live = current.entities.find((entity) => entity.index === candidate.index
        && entity.generation === candidate.generation
        && entity.remaining_yield > 0);
      if (!live) continue;
      const pick = await findTargetClick(page, live);
      if (pick.found) return { resource: live, resourcePick: pick };
    }
    return null;
  };

  let foundResource = await scanVisibleResource();
  if (!foundResource) {
    // Favor a small real wheel zoom-out first before panning across the valley.
    for (let zoomStep = 0; zoomStep < 2; zoomStep += 1) {
      const zoomBefore = await readE2eSnapshot(page);
      await page.mouse.move(canvasBox.x + canvasBox.width * 0.52, canvasBox.y + canvasBox.height * 0.52);
      await page.mouse.wheel(0, 120);
      await waitForBevyFrames(page, zoomBefore.frame, 2, `resource scan zoom-out step ${zoomStep + 1}/2`);
      foundResource = await scanVisibleResource();
      if (foundResource) break;
    }
  }
  if (!foundResource) {
    for (const panCandidate of resources.slice(0, 3)) {
      await panTowardTarget(page, panCandidate, { maxAttempts: 4, framesPerAttempt: 4 });
      foundResource = await scanVisibleResource();
      if (foundResource) break;
    }
  }
  assert(foundResource,
    `no active resource target has an independent visible ray after strategic pan; candidates=${resources.map(entityKey).join(',')}`);
  const { resource, resourcePick } = foundResource;
  const beforeOrder = await readE2eSnapshot(page);
  const unitBefore = beforeOrder.selected_units.find((unit) => unit.index === worker.index && unit.generation === worker.generation);
  assert(unitBefore, `selected worker ${entityKey(worker)} is missing from E2E selection snapshot`);
  await setPaused(page, false);
  await realCanvasClick(page, resourcePick.point, { button: 'right' });
  await waitForTick(page, beforeOrder.tick + 1, 15_000);
  snap = await readE2eSnapshot(page);
  assert.equal(snap.last_enqueued_cmd, 'ContextualOrder',
    `resource RMB should enqueue ContextualOrder within one tick; observed ${snap.last_enqueued_cmd}`);
  assert(!snap.direct_squad_ids.some(([index, generation]) =>
    index === worker.index && generation === worker.generation),
  `ContextualOrder did not release ${entityKey(worker)} from DirectSquad: ${JSON.stringify(snap.direct_squad_ids)}`);
  const selectedAfterOrder = snap.selected_units.find((unit) => unit.index === worker.index && unit.generation === worker.generation);
  assert.equal(selectedAfterOrder?.control_mode, 'Autonomous',
    `ContextualOrder did not return ${entityKey(worker)} to Autonomous; observed control_mode=${selectedAfterOrder?.control_mode ?? '(missing)'}`);

  const resourceBefore = beforeOrder.entities.find((entity) =>
    entity.index === resource.index && entity.generation === resource.generation);
  const deadlineTick = snap.tick + 40;
  const progressTimeoutMs = 60_000;
  const progressDeadline = Date.now() + progressTimeoutMs;
  let resourceProgress = null;
  while (snap.tick <= deadlineTick && Date.now() < progressDeadline) {
    const currentResource = snap.entities.find((entity) => entity.index === resource.index && entity.generation === resource.generation);
    const currentUnit = snap.selected_units.find((unit) => unit.index === worker.index && unit.generation === worker.generation);
    if ((currentResource?.remaining_yield ?? Infinity) < (resourceBefore?.remaining_yield ?? Infinity)
      || (currentUnit?.inventory_total ?? 0) > unitBefore.inventory_total
      || (currentUnit?.task && currentUnit.task !== unitBefore.task && !/Idle/i.test(currentUnit.task))) {
      resourceProgress = {
        remaining_yield: currentResource?.remaining_yield,
        inventory_total: currentUnit?.inventory_total,
        task: currentUnit?.task,
        tick: snap.tick,
      };
      break;
    }
    snap = await waitForBevyFrames(page, snap.frame, 1, 'observe post-order worker/resource progress');
  }
  assert(resourceProgress,
    `ContextualOrder produced no harvest/task progress within 40 ticks or ${Math.round(progressTimeoutMs / 1000)}s; target=${entityKey(resource)} `
    + `yield_before=${resourceBefore?.remaining_yield}; worker=${entityKey(worker)} `
    + `task_before=${unitBefore.task}; inventory_before=${unitBefore.inventory_total}; `
    + `observed_tick=${snap.tick}, frame=${snap.frame}`);
  log(`P1.7 ContextualOrder returned worker to Autonomous and progressed: ${JSON.stringify(resourceProgress)}`);
}

const INTERACTION_GROUPS = {
  picking: runP17PickingSmoke,
  orders: runP17RealOrdersGate,
  badges: runP17ProjectedBadgeGate,
  placement: runP17BlueprintGate,
  'picking-stress': runP17PickingStress,
};

function parseArguments() {
  const args = process.argv.slice(2);
  const parsed = { help: false, list: false, dryRun: false, group: null, url: null, build: false };
  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i];
    if (arg === '--help' || arg === '-h') parsed.help = true;
    else if (arg === '--list' || arg === '-l') parsed.list = true;
    else if (arg === '--dry-run') parsed.dryRun = true;
    else if (arg === '--build') parsed.build = true;
    else if (arg === '--url' && args[i + 1]) parsed.url = args[++i];
    else if (arg.startsWith('--url=')) parsed.url = arg.slice('--url='.length);
    else if (arg === '--group') {
      const name = args[++i];
      if (!name) throw new Error('INVALID_CLI: --group requires one named group');
      if (parsed.group) throw new Error('INVALID_CLI: select one --group per invocation; groups run independently');
      if (!Object.hasOwn(INTERACTION_GROUPS, name)) {
        throw new Error(`INVALID_CLI: unknown interaction group "${name}"; use --list to see available groups`);
      }
      parsed.group = name;
    } else {
      throw new Error(`INVALID_CLI: unknown argument "${arg}"; use --help for usage`);
    }
  }
  return parsed;
}

function printUsage() {
  console.log('Usage: node verify-behavioral.mjs [--group picking|orders|badges|placement|picking-stress] [--dry-run] [--build] [--url <url>]');
  console.log('  No --group: run the legacy behavioral + Native/WASM lockstep suite.');
  console.log('  --group NAME: run one independently initialized real-pointer interaction gate.');
  console.log('  picking-stress: explicit opt-in 100-case seeded picking stress gate; never part of default suite.');
  console.log('  --build: run `trunk build` before serving dist/.');
  console.log('  --list and --dry-run are offline and do not start a browser or server.');
}

async function enterSandbox(page) {
  const before = await readE2eSnapshot(page);
  await page.locator('#btn-rts-scenario-sandbox').click({ timeout: 10_000 });
  const ready = await waitForBevyFrames(page, before.frame, 6, 'load sandbox scenario');
  assert(ready?.entities?.length > 0,
    `sandbox scenario did not expose entities after frame ${ready?.frame ?? '(missing)'}`);
  log(`sandbox ready at Bevy frame=${ready.frame}, tick=${ready.tick}, entities=${ready.entities.length}`);
}

async function main() {
  const options = parseArguments();
  if (options.help) {
    printUsage();
    return;
  }
  if (options.list) {
    console.log('Legacy (default): boot/workflows, P0 lockstep + camera perturbation, P1 scenario parity, HUD/ledger.');
    console.log('Interaction groups (each starts a fresh browser page and sandbox scenario):');
    console.log('  picking        Real-pointer worker, stationary & scatter-adjacent boundary precision picks.');
    console.log('  orders         Real-pointer marquee, 6-unit DirectSquad cap=5 saturation, ContextualOrder, progress.');
    console.log('  badges         Same-frame projected badge accuracy during pan/orbit/zoom input.');
    console.log('  placement      Strategic/possessed (F1 picking+placement), valid/invalid, and paused/resumed placement.');
    console.log('  picking-stress Explicit opt-in; all 100 seeded picking cases and nearest-overlap assertions.');
    return;
  }
  if (options.dryRun) {
    console.log(options.group
      ? `DRY RUN: would execute interaction group "${options.group}" against prebuilt dist/; no browser/server started.`
      : 'DRY RUN: would execute the legacy behavioral + lockstep suite against prebuilt dist/; no browser/server started.');
    return;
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
    if (options.build) {
      browser = await launchBrowser();
      await assertHardwareWebGpu(browser);
    }

    server = await startServer({
      appDir: APP_DIR,
      url: options.url,
      build: options.build,
      expectedFingerprint,
    });
    const queryParams = options.group === 'orders'
      ? { e2e: '1', e2e_extra_pioneers: '2' }
      : { e2e: '1' };
    const targetUrl = withQueryParams(server.url, queryParams);

    if (!browser) {
      browser = await launchBrowser();
      await assertHardwareWebGpu(browser);
    }
    const lockstep = options.group ? null : loadNativeLockstepHashes();
    await withWarmContext(browser, VIEWPORT, async (page) => {
      page.setDefaultTimeout(10_000);
      page.setDefaultNavigationTimeout(30_000);
      const errors = [];
      const wasmPanics = [];
      const webgpuValidationErrors = [];
      page.on('pageerror', (err) => errors.push(`uncaught JS: ${err.message}`));
      page.on('console', (msg) => {
        const text = msg.text();
        if (/panicked at|wasm trap/i.test(text)) wasmPanics.push(text);
        if (/WebGPU.*validation|validation error.*GPU|GPU validation/i.test(text)) {
          webgpuValidationErrors.push(text);
        }
        if (msg.type() === 'error' && !/\.well-known\/trunk\/ws|favicon\.ico/i.test(text)) {
          errors.push(`console.error: ${text}`);
        }
      });

      await page.goto(targetUrl, { waitUntil: 'load', timeout: 30_000 });
      await page.locator('#bevy-canvas').waitFor({ state: 'visible', timeout: 30_000 });
      await page.locator('#rts-state-hash').waitFor({ state: 'visible', timeout: 45_000 });
      await page.waitForFunction(
        () => Boolean(window.__econRtsE2E?.readSnapshot?.()?.build_fingerprint),
        null,
        { timeout: 10_000 },
      );
      const e2eSnapshot = await readE2eSnapshot(page);
      assert(
        e2eSnapshot?.build_fingerprint,
        'E2E hook exposes a non-empty build_fingerprint; verify the served dist contains E2E instrumentation',
      );
      if (!options.url || expectedFingerprint) {
        verifyBuildFingerprint(
          path.join(APP_DIR, 'dist'),
          expectedFingerprint,
          e2eSnapshot.build_fingerprint,
          { checkSidecar: !options.url },
        );
      }
      await waitForBevyFrames(page, e2eSnapshot.frame, 5, 'initial app boot');
      log(
        `E2E build_fingerprint=${e2eSnapshot.build_fingerprint}; build_id=${e2eSnapshot.build_id}; `
        + `initial_frame=${e2eSnapshot.frame}; entities=${e2eSnapshot.entities?.length ?? 0}`,
      );
      assert.equal(errors.length, 0, `zero uncaught JS errors at boot:\n${errors.join('\n')}`);
      assert.equal(wasmPanics.length, 0, `zero WASM panics at boot:\n${wasmPanics.join('\n')}`);
      assert.equal(webgpuValidationErrors.length, 0, `zero WebGPU validation errors at boot:\n${webgpuValidationErrors.join('\n')}`);
      log('WASM/WebGPU boot clean');

      if (options.group) {
        await enterSandbox(page);
        try {
          await INTERACTION_GROUPS[options.group](page);
        } catch (err) {
          mkdirSync(SCREENSHOT_DIR, { recursive: true });
          const failShot = path.join(SCREENSHOT_DIR, `econ-rts-${options.group}-failure.png`);
          await page.screenshot({ path: failShot, fullPage: false }).catch(() => {});
          const failSnap = await readE2eSnapshot(page).catch(() => null);
          const snapDiag = failSnap
            ? `frame=${failSnap.frame}, tick=${failSnap.tick}, paused=${failSnap.paused}, `
              + `camera_mode=${failSnap.camera_mode}, cam=${JSON.stringify(failSnap.camera_world_pos)}, `
              + `selected=${failSnap.selected_units?.length ?? 0}, hover=${failSnap.hover_pick?.kind ?? 'none'}, `
              + `cmd=${failSnap.last_enqueued_cmd ?? 'none'}`
            : '(snapshot unavailable)';
          throw new Error(
            `interaction group "${options.group}" failed: ${err.message}; `
            + `snapshot=[${snapDiag}]; screenshot=${failShot}; `
            + `JS errors=${errors.join(' | ') || '(none)'}; `
            + `WASM panics=${wasmPanics.join(' | ') || '(none)'}; `
            + `WebGPU validation=${webgpuValidationErrors.join(' | ') || '(none)'}`,
          );
        }
        assert.equal(errors.length, 0, `zero uncaught JS errors in ${options.group}:\n${errors.join('\n')}`);
        assert.equal(wasmPanics.length, 0, `zero WASM panics in ${options.group}:\n${wasmPanics.join('\n')}`);
        assert.equal(webgpuValidationErrors.length, 0, `zero WebGPU validation errors in ${options.group}:\n${webgpuValidationErrors.join('\n')}`);
        log(`PASS: interaction group "${options.group}"; zero JS/WASM/WebGPU errors`);
        return;
      }

      await runLockstep(page, lockstep.nativeHash, false, errors);
      await runLockstep(page, lockstep.nativeHash, true, errors);
      await runWorkflows(page);
      await runScenarioParity(page, '#btn-rts-scenario-01', 1000, lockstep.s01NativeHash, 90_000, '01_bootstrap_loop', errors);
      await runScenarioParity(page, '#btn-rts-scenario-02', 4000, lockstep.s02NativeHash, 120_000, '02_depletion_and_farming', errors);
      await runP1HudAndLedgerChecks(page);

      assert.equal(errors.length, 0, `zero uncaught JS errors:\n${errors.join('\n')}`);
      assert.equal(wasmPanics.length, 0, `zero WASM panics:\n${wasmPanics.join('\n')}`);
      assert.equal(webgpuValidationErrors.length, 0, `zero WebGPU validation errors:\n${webgpuValidationErrors.join('\n')}`);
      log('PASS: legacy behavioral gates; Native/WASM P0+P1 hashes bit-identical; zero JS/WASM/WebGPU errors');
    });
  } finally {
    await cleanup();
  }
}

const isMain =
  process.argv[1] &&
  path.resolve(process.argv[1]).toLowerCase() ===
    path.resolve(fileURLToPath(import.meta.url)).toLowerCase();

if (isMain) {
  main().catch((err) => {
    const msg = String(err?.message ?? err);
    console.error(`[econ-rts-e2e] FAIL: ${err.stack ?? msg}`);
    if (msg.includes('INVALID_CLI:')) {
      process.exitCode = 2;
    } else if (msg.includes('STALE_FINGERPRINT:')) {
      process.exitCode = 4;
    } else if (
      msg.includes(WIN_TOOLING_REQUIRED_MARKER) ||
      msg.includes(LOOPBACK_UNREACHABLE_MARKER) ||
      msg.includes(HARDWARE_GPU_REQUIRED_MARKER)
    ) {
      process.exitCode = 3;
    } else {
      process.exitCode = 1;
    }
  });
}
