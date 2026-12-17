#!/usr/bin/env node
// P0 behavioral E2E and runtime Native == Browser WASM lockstep verification.
// Build the app first with `trunk build` from apps/econ-rts, then run this file.

import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  ensureXvfb,
  launchBrowser,
  waitFrames,
} from '../../level-editor/e2e/lib/harness.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const APP_DIR = path.resolve(__dirname, '..');
const WORKSPACE_DIR = path.resolve(APP_DIR, '../..');
const VIEWPORT = { width: 1280, height: 720 };
const EXPECTED_NATIVE_HASH = '0x94119e1ba1ce9a8d';
const TARGET_TICK = 180;
const SCREENSHOT_DIR = process.env.QA_SCREENSHOT_DIR
  ?? '/home/linus/.copilot/session-state/9eaba99b-c4aa-4806-a292-654479698b5a/files';

function log(message) {
  console.log(`[econ-rts-e2e] ${message}`);
}

function readHash(page) {
  return page.locator('#rts-state-hash').getAttribute('data-state-hash');
}

async function waitForTick(page, tick = TARGET_TICK, timeout = 90_000) {
  await page.waitForFunction(
    (target) => {
      const text = document.querySelector('#rts-tick-badge')?.textContent ?? '';
      const match = text.match(/\bTick\s+(\d+)/);
      return match && Number(match[1]) >= target;
    },
    tick,
    { timeout },
  );
}

async function startPythonStaticServer() {
  const probe = net.createServer();
  await new Promise((resolve, reject) => {
    probe.once('error', reject);
    probe.listen(0, '127.0.0.1', resolve);
  });
  const port = probe.address().port;
  await new Promise((resolve) => probe.close(resolve));

  const child = spawn(process.execPath, [path.join(__dirname, 'static-server.mjs'), String(port)], {
    cwd: APP_DIR,
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  let serverStderr = '';
  child.stdout.setEncoding('utf8');
  child.stdout.on('data', (chunk) => {
    serverStderr = (serverStderr + chunk).slice(-2_000);
  });
  child.stderr.setEncoding('utf8');
  child.stderr.on('data', (chunk) => {
    serverStderr = (serverStderr + chunk).slice(-2_000);
  });
  child.once('error', (err) => {
    serverStderr += `\nserver spawn error: ${err.message}`;
  });

  const url = `http://127.0.0.1:${port}`;
  const deadline = Date.now() + 10_000;
  while (Date.now() < deadline) {
    if (child.exitCode !== null) {
      throw new Error(`static server exited early (pid=${child.pid}): ${serverStderr}`);
    }
    try {
      const response = await fetch(`${url}/`);
      if (response.ok) {
        log(`serving prebuilt dist/ at ${url} (PID ${child.pid})`);
        return { child, url, getStderr: () => serverStderr };
      }
    } catch {
      // Wait briefly for Python's listener.
    }
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  child.kill('SIGTERM');
  throw new Error(`static server did not become ready (PID ${child.pid}): ${serverStderr}`);
}

async function stopPythonStaticServer(server) {
  if (!server?.child || server.child.exitCode !== null || server.child.signalCode !== null) return;
  const pid = server.child.pid;
  log(`sending SIGTERM to exact static-server PID ${pid}`);
  const exited = new Promise((resolve) => server.child.once('exit', resolve));
  server.child.kill('SIGTERM');
  await Promise.race([
    exited,
    new Promise((resolve) => setTimeout(resolve, 5_000)),
  ]);
  if (server.child.exitCode === null && server.child.signalCode === null) {
    throw new Error(`static server PID ${pid} did not terminate: ${server.getStderr()}`);
  }
  log(`static-server PID ${pid} exited`);
}

function nativeLockstepHash() {
  log('running `cargo run -p sim-core --example p0_lockstep_hash`');
  const result = spawnSync(
    'cargo',
    ['run', '-p', 'sim-core', '--example', 'p0_lockstep_hash'],
    { cwd: WORKSPACE_DIR, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] },
  );
  assert.equal(result.status, 0, `native lockstep command exit code ${result.status}`);
  const output = result.stdout.trim().split(/\r?\n/).at(-1);
  const payload = JSON.parse(output);
  assert.equal(payload.ticks, TARGET_TICK, 'native fixture tick count');
  assert.equal(payload.state_hash, EXPECTED_NATIVE_HASH, 'authoritative Native hash fixture');
  log(`Native x86_64 ${payload.ticks}-tick state_hash() = ${payload.state_hash}`);
  return payload.state_hash;
}

function nativeScenarioHash(scenario, expectedTicks) {
  log(`running \`cargo run --quiet -p sim-core --example p0_lockstep_hash -- --scenario ${scenario}\``);
  const result = spawnSync(
    'cargo',
    ['run', '--quiet', '-p', 'sim-core', '--example', 'p0_lockstep_hash', '--', '--scenario', scenario],
    { cwd: WORKSPACE_DIR, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] },
  );
  assert.equal(result.status, 0, `native ${scenario} command exit code ${result.status}`);
  const output = result.stdout.trim().split(/\r?\n/).at(-1);
  const payload = JSON.parse(output);
  assert.equal(payload.scenario, scenario, `native scenario name for ${scenario}`);
  assert.equal(payload.ticks, expectedTicks, `native tick count for ${scenario}`);
  assert.match(payload.state_hash, /^0x[0-9a-f]{16}$/i, `native state_hash format for ${scenario}`);
  log(`Native x86_64 ${scenario} (${payload.ticks} ticks) state_hash() = ${payload.state_hash}`);
  return payload.state_hash;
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
          await page.mouse.down({ button: 'middle' });
          await page.mouse.move(x + ((i % 3) - 1) * 55, y + ((i % 2) ? 35 : -35), { steps: 2 });
          await page.mouse.up({ button: 'middle' });
          await page.mouse.wheel(0, i % 2 ? 80 : -80);
          await page.mouse.move(x + (i * 13), y + (i * 7), { steps: 2 });
          await new Promise((resolve) => setTimeout(resolve, 90));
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
  await page.keyboard.down('KeyW');
  await page.keyboard.down('KeyA');
  await new Promise((resolve) => setTimeout(resolve, 350));
  await page.keyboard.up('KeyW');
  await page.keyboard.up('KeyA');

  for (let i = 0; i < 14; i += 1) {
    await page.mouse.wheel(0, 120);
    await new Promise((resolve) => setTimeout(resolve, 70));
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

  // Allow RegionPager::sync_terrain_edits + PageManager GPU page upload to render the carved crater.
  await new Promise((resolve) => setTimeout(resolve, 1200));
  await waitFrames(page, 6);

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

async function main() {
  if (process.argv.includes('--help') || process.argv.includes('-h')) {
    console.log('Usage: node verify-behavioral.mjs (run trunk build first; serves prebuilt dist/)');
    return;
  }
  if (process.argv.includes('--list') || process.argv.includes('-l')) {
    console.log('Gate 1: Boot, valley HUD & possession/selection/build drawer/terrain edit workflows');
    console.log('Gate 2: Native == Browser WASM canonical 180-tick P0 lockstep state_hash parity');
    console.log('Gate 3: camera/raycast perturbation invariance');
    console.log('Gate 4: Native == Browser WASM P1 canonical economy scenarios parity (01_bootstrap_loop @ 1000, 02_depletion_and_farming @ 4000)');
    console.log('Gate 5: P1 Sandbox HUD, local stockpiles bar, dual-theme toggle, and economy ledger conservation');
    return;
  }
  ensureXvfb();
  const nativeHash = nativeLockstepHash();
  const s01NativeHash = nativeScenarioHash('01_bootstrap_loop', 1000);
  const s02NativeHash = nativeScenarioHash('02_depletion_and_farming', 4000);
  const server = await startPythonStaticServer();
  let browser;
  try {
    browser = await launchBrowser();
    const page = await browser.newPage({ viewport: VIEWPORT });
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

    await page.goto(server.url, { waitUntil: 'load', timeout: 30_000 });
    await page.locator('#bevy-canvas').waitFor({ state: 'visible', timeout: 30_000 });
    await page.locator('#rts-state-hash').waitFor({ state: 'visible', timeout: 45_000 });
    await waitFrames(page, 5);
    assert.equal(errors.length, 0, `zero uncaught JS errors at boot:\n${errors.join('\n')}`);
    assert.equal(wasmPanics.length, 0, `zero WASM panics at boot:\n${wasmPanics.join('\n')}`);
    assert.equal(webgpuValidationErrors.length, 0, `zero WebGPU validation errors at boot:\n${webgpuValidationErrors.join('\n')}`);
    log('WASM/WebGPU boot clean');

    await runLockstep(page, nativeHash, false, errors);
    await runLockstep(page, nativeHash, true, errors);
    await runWorkflows(page);
    await runScenarioParity(page, '#btn-rts-scenario-01', 1000, s01NativeHash, 90_000, '01_bootstrap_loop', errors);
    await runScenarioParity(page, '#btn-rts-scenario-02', 4000, s02NativeHash, 120_000, '02_depletion_and_farming', errors);
    await runP1HudAndLedgerChecks(page);

    assert.equal(errors.length, 0, `zero uncaught JS errors:\n${errors.join('\n')}`);
    assert.equal(wasmPanics.length, 0, `zero WASM panics:\n${wasmPanics.join('\n')}`);
    assert.equal(webgpuValidationErrors.length, 0, `zero WebGPU validation errors:\n${webgpuValidationErrors.join('\n')}`);
    log('PASS: 5/5 behavioral gates; Native/WASM P0+P1 hashes bit-identical; zero JS/WASM/WebGPU errors');
  } finally {
    if (browser) await browser.close().catch(() => {});
    await stopPythonStaticServer(server);
  }
}

main().catch((err) => {
  console.error(`[econ-rts-e2e] FAIL: ${err.stack ?? err.message}`);
  process.exitCode = 1;
});
