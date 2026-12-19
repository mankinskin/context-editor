import assert from 'node:assert/strict';

const snapshot = page => page.evaluate(() => window.__econRtsE2E.readSnapshot());

async function frames(page, count = 2) {
  const { frame } = await snapshot(page);
  await page.waitForFunction(target => window.__econRtsE2E.readSnapshot().frame >= target, frame + count);
}

// Rust supplies the projected center. Only the browser knows whether DOM chrome covers it.
async function target(page, pattern) {
  return page.evaluate(source => {
    const canvas = document.querySelector('#bevy-canvas');
    const rect = canvas.getBoundingClientRect();
    const snap = window.__econRtsE2E.readSnapshot();
    const match = new RegExp(source, 'i');
    for (const { index, generation, slug, screen_center_px: center } of snap.entities) {
      if (!center || !match.test(slug)) continue;
      const x = rect.left + center[0] * rect.width / snap.viewport[0];
      const y = rect.top + center[1] * rect.height / snap.viewport[1];
      if (document.elementFromPoint(x, y) === canvas) return { index, generation, x, y };
    }
    throw new Error('No uncovered target for ' + source);
  }, pattern.source);
}

async function pausedSandbox(page) {
  await page.locator('#btn-rts-scenario-sandbox').click();
  await frames(page, 6);
  if (!(await snapshot(page)).paused) await page.locator('#btn-rts-pause').click();
  await page.waitForFunction(() => window.__econRtsE2E.readSnapshot().paused);
}

export async function runSmoke(page) {
  await pausedSandbox(page);
  await page.locator('#bevy-canvas').hover();
  await page.mouse.wheel(0, 480);
  await frames(page, 4);
  await checkMarquee(page);
  const worker = await target(page, /pioneer/);
  await page.mouse.click(worker.x, worker.y);
  await frames(page);
  const { selected_units } = await snapshot(page);
  assert.deepEqual(selected_units.map(u => [u.index, u.generation]), [[worker.index, worker.generation]]);
  const resource = await target(page, /timber_tree|stone_outcrop|iron_outcrop/);
  await page.mouse.click(resource.x, resource.y, { button: 'right' });
  await page.locator('#btn-rts-pause').click();
  await page.waitForFunction(() => window.__econRtsE2E.readSnapshot().last_enqueued_cmd === 'ContextualOrder');
  await page.locator('#rts-projected-overlays [data-badge-id]').first().waitFor();
  await checkBadges(page);
}

export async function runHud(page) {
  await pausedSandbox(page);
  await checkPlacement(page);
  await checkHud(page);
}

async function checkBadges(page) {
  const box = await page.locator('#bevy-canvas').boundingBox();
  assert(box, '#bevy-canvas bounds available for projected badge camera movement');
  const centerX = box.x + box.width * 0.52;
  const centerY = box.y + box.height * 0.50;
  await page.mouse.move(centerX, centerY);

  await page.mouse.down({ button: 'middle' });
  await page.mouse.move(centerX + 8, centerY + 4);
  await frames(page, 1);
  // Keep the camera moving throughout sampling. Idle overlays deliberately retain their last frame.
  await page.keyboard.down('KeyW');
  await frames(page);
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
      await frames(page, 1);
      if (i % 5 === 0) {
        await page.mouse.wheel(0, i % 10 === 0 ? 35 : -35);
        await frames(page, 1);
      }
    }
  })();
  let samples;
  try {
    [samples] = await Promise.all([samplePromise, dragPromise]);
  } finally {
    await page.keyboard.up('KeyW');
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
  console.log(
    `P1.7 badge measurements: frames=${validSamples.length}; max_anchor_error=${maxError.toFixed(3)}px; `
    + `projection_frame_advances=${advancing}; lagged_samples=${lagged.length}`,
  );
  assert.equal(bad.length, 0, `P1.7 badge anchor projection exceeded 2 CSS px:\n${JSON.stringify(bad.slice(0, 6))}`);
  assert.equal(lagged.length, 0, `P1.7 data-projection-frame lag diagnostics:\n${JSON.stringify(lagged.slice(0, 6))}`);
  assert(advancing >= 10, `P1.7 projection frame advanced only ${advancing} times across 36 rAF samples`);
  console.log('P1.7-L2-02 badge smoke assertions passed');
}

async function checkMarquee(page) {
  const { entities, viewport } = await snapshot(page);
  const workers = entities.filter(e => !e.is_stationary && /worker|pioneer|protagonist|settler|laborer/i.test(e.slug));
  assert.equal(workers.length, 6);
  const box = await page.locator('#bevy-canvas').boundingBox();
  const xs = workers.map(e => box.x + e.screen_center_px[0] * box.width / viewport[0]);
  const ys = workers.map(e => box.y + e.screen_center_px[1] * box.height / viewport[1]);
  // Synchronize after each input phase so a slow frame can't merge press and release.
  await page.mouse.move(Math.min(...xs) - 18, Math.min(...ys) - 18);
  await frames(page);
  await page.mouse.down();
  await frames(page);
  await page.mouse.move(Math.max(...xs) + 18, Math.max(...ys) + 36, { steps: 8 });
  await frames(page);
  await page.mouse.up();
  await frames(page);
  const ids = list => list.map(e => [e.index, e.generation]).sort();
  assert.deepEqual(ids((await snapshot(page)).selected_units), ids(workers));
  await page.locator('#card-selection').waitFor();
}

async function checkPlacement(page) {
  await page.locator('#btn-rts-build-drawer').click();
  await page.locator('#drawer-build [data-archetype-id]').first().click();
  await frames(page);
  const badge = page.locator('#badge-build-suitability');
  const previews = new Map();
  // Exercise DOM feedback only. Rust owns terrain suitability and snapped coordinates.
  for (const [x, y] of [[640,360],[480,300],[790,400],[540,440],[720,290],[410,420],[860,330]]) {
    await page.mouse.move(x, y);
    await frames(page);
    const status = await badge.getAttribute('data-placement-status');
    if (status === 'invalid') assert((await badge.getAttribute('data-placement-reason'))?.trim());
    if (status === 'valid' || status === 'invalid') previews.set(status, [x, y]);
    if (previews.size === 2) break;
  }
  assert.equal(previews.size, 2, 'expected valid and invalid placement previews');
  await page.mouse.click(...previews.get('valid'));
  await page.locator('#badge-pending-blueprints').waitFor({ timeout: 5000 });
  await page.locator('#btn-rts-pause').click();
  await page.locator('#badge-pending-blueprints').waitFor({ state: 'hidden', timeout: 5000 });
}

async function checkHud(page) {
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
  await frames(page, 3);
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
  await frames(page, 3);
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
}
