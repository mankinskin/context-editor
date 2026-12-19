import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';

// Native execution and fixture validation belong to xtask T2, including on WSL.
export function loadNativeLockstepHashes(env = process.env) {
  const file = env.CTX_LOCKSTEP_CACHE_FILE;
  if (!file) throw new Error('LOCKSTEP_CACHE_INVALID: CTX_LOCKSTEP_CACHE_FILE unset');
  if (!existsSync(file)) throw new Error('LOCKSTEP_CACHE_INVALID: cache not found');
  let payload;
  try {
    payload = JSON.parse(readFileSync(file, 'utf8'));
  } catch (error) {
    throw new Error('LOCKSTEP_CACHE_INVALID: malformed JSON', { cause: error });
  }
  const scenarios = payload?.scenarios;
  const hashes = {
    nativeHash: scenarios?.p0_canonical_lockstep,
    s01NativeHash: scenarios?.['01_bootstrap_loop'],
    s02NativeHash: scenarios?.['02_depletion_and_farming'],
  };
  if (payload?.schema_version !== 2 || Object.values(hashes).some(h => !/^0x[0-9a-f]{16}$/i.test(h))) {
    throw new Error('LOCKSTEP_CACHE_INVALID: missing or invalid scenario hashes');
  }
  return hashes;
}

export async function runParity(page) {
  const { nativeHash, s01NativeHash, s02NativeHash } = loadNativeLockstepHashes();
  for (const [button, tick, hash, perturb] of [
    ['lockstep-p0', 180, nativeHash, false],
    ['lockstep-p0', 180, nativeHash, true],
    ['scenario-01', 1000, s01NativeHash, false],
    ['scenario-02', 4000, s02NativeHash, false],
  ]) {
    await page.locator('#btn-rts-' + button).click();
    if (perturb) {
      const box = await page.locator('#bevy-canvas').boundingBox();
      assert(box && box.width > 100 && box.height > 100);
      const x = box.x + box.width / 2;
      const y = box.y + box.height / 2;
      for (let i = 0; i < 10; i++) {
        const frame = await page.evaluate(() => window.__econRtsE2E.readSnapshot().frame);
        await page.mouse.move(x, y);
        await page.mouse.down({ button: 'middle' });
        await page.mouse.move(x + (i % 3 - 1) * 55, y + (i % 2 ? 35 : -35), { steps: 2 });
        await page.mouse.up({ button: 'middle' });
        await page.mouse.wheel(0, i % 2 ? 80 : -80);
        await page.waitForFunction(f => window.__econRtsE2E.readSnapshot().frame >= f + 2, frame);
      }
    }
    await page.waitForFunction(({ tick, hash }) => {
      const text = document.querySelector('#rts-tick-badge')?.textContent ?? '';
      return Number(text.match(/\bTick\s+(\d+)/)?.[1]) === tick
        && document.querySelector('#rts-state-hash')?.getAttribute('data-state-hash') === hash;
    }, { tick, hash }, { timeout: 120_000 });
    console.log(button, tick, hash, { perturb });
  }
}
