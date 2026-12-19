// Browser delivery only. The companion Rust scenarios verify application state.
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  ensureXvfb, launchBrowser, startServer, verifyBuildFingerprint,
  waitFrames, withQueryParams, withWarmContext,
} from './lib/harness.mjs';

const checks = {
  async 'svo-demo'(page) {
    await page.getByRole('button', { name: 'Normals', exact: true }).click();
    await page.getByText('Split (Lit | Debug)', { exact: true }).waitFor();
  },
  async 'graph-editor'(page) {
    await page.getByRole('button', { name: /Pause/ }).click();
    await page.getByRole('button', { name: /Resume/ }).waitFor();
    await page.getByRole('button', { name: /Command Palette/ }).click();
    const input = page.locator('#command-palette-input');
    await input.fill('camera');
    await input.press('Escape');
    await input.waitFor({ state: 'hidden' });
    // Labels float above their nodes. Use the projected center of an
    // exposed canvas point, avoiding sidebars and already selected nodes.
    const target = await page.waitForFunction(() => {
      for (const el of document.querySelectorAll('[data-node][data-x][data-y][data-selected=false]')) {
        const x = Number(el.dataset.x);
        const y = Number(el.dataset.y);
        if (document.elementFromPoint(x, y)?.id === 'bevy-canvas') {
          return { x, y, id: el.dataset.node };
        }
      }
    });
    const { x, y, id } = await target.jsonValue();
    await page.mouse.move(x, y);
    await waitFrames(page, 2);
    await page.mouse.down();
    await waitFrames(page, 2);
    await page.mouse.up();
    await page.locator(`[data-node="${id}"][data-selected=true]`).waitFor();
  },
  async 'turnbased-rpg'(page) {
    await page.getByRole('button', { name: /Ranger/ }).click();
    await page.getByRole('button', { name: /Ranger/, pressed: true }).waitFor();
    const cursor = page.getByText(/^Cursor \(/);
    const before = await cursor.innerText();
    // The default camera points at the board center.
    const canvas = page.locator('#bevy-canvas');
    await canvas.hover();
    await waitFrames(page, 2);
    await canvas.click();
    await page.getByText(before, { exact: true }).waitFor({ state: 'hidden' });
    await cursor.waitFor();
  },
};

const app = process.argv[2];
if (!Object.hasOwn(checks, app)) throw new Error('Expected a registered smoke app');
const appDir = fileURLToPath(new URL(`../../${app}/`, import.meta.url));
const urlIndex = process.argv.indexOf('--url');
const url = urlIndex < 0 ? null : process.argv[urlIndex + 1];
ensureXvfb();
const server = await startServer({ appDir, url });
let browser;
try {
  browser = await launchBrowser();
  await withWarmContext(browser, { width: 1440, height: 900 }, async (page) => {
    const errors = [];
    page.on('pageerror', e => errors.push(e.message));
    page.on('console', m => {
      if (m.type() === 'error' || /panicked at|wasm trap|WebGPU.*validation|validation error.*GPU/i.test(m.text())) {
        errors.push(m.text());
      }
    });
    try {
      page.setDefaultTimeout(30_000);
      await page.goto(withQueryParams(server.url, { e2e: '1' }));
      await page.locator('#bevy-canvas').waitFor();
      const fingerprint = await page.locator('[data-build]').first().getAttribute('data-build');
      verifyBuildFingerprint(path.join(appDir, 'dist'), process.env.CTX_EXPECTED_BUILD_FINGERPRINT,
        fingerprint, { checkSidecar: !url });
      await checks[app](page);
      await waitFrames(page, 3);
    } catch (error) {
      errors.unshift(error.message);
    }
    if (errors.length) throw new Error(errors.join('\n'));
  });
  console.log(`PASS ${app} browser interaction`);
} finally {
  await browser?.close();
  await server.close();
}
