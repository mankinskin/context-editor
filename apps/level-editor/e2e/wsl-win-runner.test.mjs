import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { verifyBuildFingerprint } from './lib/harness.mjs';
import {
  DEFAULT_WORKSPACE_ROOT,
  LOOPBACK_UNREACHABLE_MARKER,
  WIN_TOOLING_REQUIRED_MARKER,
  buildAllowlistedWinEnv,
  checkWindowsTooling,
  computeWindowsDependencyInputsSha256,
  findChromiumInstall,
  isWsl2,
  toWindowsPath,
  verifyWinPlaywrightDirSafety,
  writeWinPlaywrightOwnerMarker,
} from './lib/win-tooling.mjs';
import { loadNativeLockstepHashes } from '../../econ-rts/e2e/verify-behavioral.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WORKSPACE_ROOT = DEFAULT_WORKSPACE_ROOT;

const mockWinPath = (p) => `C:\\mock${path.resolve(p).replace(/\//g, '\\')}`;
const identityPath = (p) => path.resolve(p);

function getLiveWinToolingStatus() {
  if (!isWsl2() && process.platform !== 'win32') {
    return { ok: false, reason: 'non-WSL Linux host' };
  }
  return checkWindowsTooling({ workspaceRoot: WORKSPACE_ROOT });
}

function createSyntheticWinToolingFixture(
  rootDir,
  { corruptLock = false, omitChromium = false, omitMarker = false, omitOwner = false } = {},
) {
  const pwDir = path.join(rootDir, 'playwright-e2e');
  const browsersDir = path.join(rootDir, 'ms-playwright');
  mkdirSync(path.join(pwDir, 'node_modules/@playwright/test'), { recursive: true });
  mkdirSync(path.join(pwDir, 'node_modules/playwright'), { recursive: true });
  mkdirSync(path.join(pwDir, 'node_modules/playwright-core'), { recursive: true });
  if (!omitOwner) {
    writeWinPlaywrightOwnerMarker(pwDir);
  }

  const repoPkg = path.join(__dirname, 'package.json');
  const repoLock = path.join(__dirname, 'package-lock.json');
  copyFileSync(repoPkg, path.join(pwDir, 'package.json'));
  if (corruptLock) {
    writeFileSync(path.join(pwDir, 'package-lock.json'), '{"lockfileVersion":3,"corrupt":true}\n');
  } else {
    copyFileSync(repoLock, path.join(pwDir, 'package-lock.json'));
  }

  const pinnedVersion = JSON.parse(readFileSync(repoPkg, 'utf8')).devDependencies['@playwright/test'];
  writeFileSync(
    path.join(pwDir, 'node_modules/@playwright/test/package.json'),
    JSON.stringify({ name: '@playwright/test', version: pinnedVersion }),
  );
  writeFileSync(
    path.join(pwDir, 'node_modules/playwright/package.json'),
    JSON.stringify({ name: 'playwright', version: pinnedVersion }),
  );
  writeFileSync(
    path.join(pwDir, 'node_modules/playwright-core/package.json'),
    JSON.stringify({ name: 'playwright-core', version: pinnedVersion }),
  );
  writeFileSync(
    path.join(pwDir, 'node_modules/playwright-core/browsers.json'),
    JSON.stringify({
      browsers: [
        { name: 'chromium', revision: '9999' },
        { name: 'chromium-headless-shell', revision: '9999' },
      ],
    }),
  );

  if (!omitChromium) {
    mkdirSync(path.join(browsersDir, 'chromium-9999/chrome-win64'), { recursive: true });
    mkdirSync(path.join(browsersDir, 'chromium_headless_shell-9999/chrome-headless-shell-win64'), {
      recursive: true,
    });
    writeFileSync(path.join(browsersDir, 'chromium-9999/chrome-win64/chrome.exe'), '');
    writeFileSync(
      path.join(
        browsersDir,
        'chromium_headless_shell-9999/chrome-headless-shell-win64/chrome-headless-shell.exe',
      ),
      '',
    );
    if (!omitMarker) {
      writeFileSync(path.join(browsersDir, 'chromium-9999/INSTALLATION_COMPLETE'), '');
      writeFileSync(path.join(browsersDir, 'chromium_headless_shell-9999/INSTALLATION_COMPLETE'), '');
    }
  }

  return { pwDir, browsersDir };
}

test('buildAllowlistedWinEnv translates paths, sets WSLENV, and blocks Linux display/library env', () => {
  const { env, forwarded, wslenvKeys } = buildAllowlistedWinEnv(
    {
      DISPLAY: ':0',
      WAYLAND_DISPLAY: 'wayland-0',
      XDG_RUNTIME_DIR: '/run/user/1000',
      E2E_UNDER_XVFB: '1',
      HOME: '/home/tester',
      LD_LIBRARY_PATH: '/usr/local/lib',
      NODE_OPTIONS: '--max-old-space-size=4096',
      WSLENV: 'AMBIENT_LEAK/p',
      CTX_EXPECTED_BUILD_FINGERPRINT: 'deadbeef1234',
      CTX_LOCKSTEP_CACHE_FILE: 'apps/econ-rts/e2e/verify-behavioral.mjs',
      QA_SCREENSHOT_DIR: '/tmp/ctx-shots',
      E2E_HEADLESS: '1',
      UNRELATED_VAR: 'should_not_forward',
    },
    {
      TEMP: '/tmp/ctx-prof',
      TMP: '/tmp/ctx-prof',
    },
    { translatePath: mockWinPath },
  );

  assert.equal(env.DISPLAY, undefined);
  assert.equal(env.WAYLAND_DISPLAY, undefined);
  assert.equal(env.XDG_RUNTIME_DIR, undefined);
  assert.equal(env.E2E_UNDER_XVFB, undefined);
  assert.equal(env.LD_LIBRARY_PATH, undefined);
  assert.equal(env.NODE_OPTIONS, undefined);
  assert.equal(forwarded.UNRELATED_VAR, undefined);

  assert.equal(forwarded.CTX_EXPECTED_BUILD_FINGERPRINT, 'deadbeef1234');
  assert.equal(forwarded.E2E_HEADLESS, '1');
  assert.equal(forwarded.CTX_NO_CARGO_LOCKSTEP_FALLBACK, '1');
  assert.equal(forwarded.CTX_WIN_WATCH_STDIN_EOF, '1');
  assert.equal(forwarded.CTX_WIN_RUNNER, '1');

  assert.match(forwarded.CTX_LOCKSTEP_CACHE_FILE, /^(\\\\|[A-Za-z]:\\)/);
  assert.match(forwarded.QA_SCREENSHOT_DIR, /^(\\\\|[A-Za-z]:\\)/);
  assert.match(forwarded.TEMP, /^(\\\\|[A-Za-z]:\\)/);
  assert(!env.WSLENV.includes('AMBIENT_LEAK'));
  assert(!env.WSLENV.includes('DISPLAY'));
  assert(wslenvKeys.includes('CTX_LOCKSTEP_CACHE_FILE'));
  assert(wslenvKeys.includes('QA_SCREENSHOT_DIR'));
  assert(wslenvKeys.includes('CTX_EXPECTED_BUILD_FINGERPRINT'));
});

test('checkWindowsTooling verifies synthetic Windows manifests, ownership, Chromium markers, and fails closed on mismatch', () => {
  const tmp = mkdtempSync(path.join(os.tmpdir(), 'ctx-win-tooling-'));
  try {
    const validRoot = path.join(tmp, 'valid');
    const { pwDir, browsersDir } = createSyntheticWinToolingFixture(validRoot);
    const ok = checkWindowsTooling({
      workspaceRoot: WORKSPACE_ROOT,
      env: {
        ...process.env,
        CTX_WIN_NODE_BIN: process.execPath,
        CTX_WIN_PLAYWRIGHT_DIR: pwDir,
        PLAYWRIGHT_BROWSERS_PATH: browsersDir,
      },
      translatePath: mockWinPath,
      translateToFs: identityPath,
    });
    assert.equal(ok.ok, true, ok.reason);
    assert.match(ok.playwright.inputsSha256, /^[0-9a-f]{64}$/);
    const secondDigest = computeWindowsDependencyInputsSha256(pwDir);
    assert.equal(secondDigest, ok.playwright.inputsSha256);

    const missing = checkWindowsTooling({
      workspaceRoot: WORKSPACE_ROOT,
      env: {
        ...process.env,
        CTX_WIN_NODE_BIN: process.execPath,
        CTX_WIN_PLAYWRIGHT_DIR: path.join(tmp, 'does-not-exist'),
        PLAYWRIGHT_BROWSERS_PATH: browsersDir,
      },
      translatePath: mockWinPath,
      translateToFs: identityPath,
    });
    assert.equal(missing.ok, false);
    assert.match(missing.formatted, new RegExp(`^${WIN_TOOLING_REQUIRED_MARKER}:`));
    assert.match(missing.formatted, /setup-win-playwright\.mjs/);

    const mismatchRoot = path.join(tmp, 'mismatch');
    const mismatch = createSyntheticWinToolingFixture(mismatchRoot, { corruptLock: true });
    const mismatchRes = checkWindowsTooling({
      workspaceRoot: WORKSPACE_ROOT,
      env: {
        ...process.env,
        CTX_WIN_NODE_BIN: process.execPath,
        CTX_WIN_PLAYWRIGHT_DIR: mismatch.pwDir,
        PLAYWRIGHT_BROWSERS_PATH: mismatch.browsersDir,
      },
      translatePath: mockWinPath,
      translateToFs: identityPath,
    });
    assert.equal(mismatchRes.ok, false);
    assert.match(mismatchRes.formatted, new RegExp(`^${WIN_TOOLING_REQUIRED_MARKER}:`));

    const noChromeRoot = path.join(tmp, 'no-chrome');
    const noChrome = createSyntheticWinToolingFixture(noChromeRoot, { omitChromium: true });
    const noChromeRes = checkWindowsTooling({
      workspaceRoot: WORKSPACE_ROOT,
      env: {
        ...process.env,
        CTX_WIN_NODE_BIN: process.execPath,
        CTX_WIN_PLAYWRIGHT_DIR: noChrome.pwDir,
        PLAYWRIGHT_BROWSERS_PATH: noChrome.browsersDir,
      },
      translatePath: mockWinPath,
      translateToFs: identityPath,
    });
    assert.equal(noChromeRes.ok, false);
    assert.match(noChromeRes.formatted, /Missing Windows Chromium revision 9999/);

    const incompleteRoot = path.join(tmp, 'incomplete-chrome');
    const incomplete = createSyntheticWinToolingFixture(incompleteRoot, { omitMarker: true });
    const browsersJson = JSON.parse(
      readFileSync(path.join(incomplete.pwDir, 'node_modules/playwright-core/browsers.json'), 'utf8'),
    );
    const incompleteChrome = findChromiumInstall(incomplete.browsersDir, browsersJson);
    assert.equal(incompleteChrome.ok, false);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test('ownership guard blocks repo dir and unowned non-empty CTX_WIN_PLAYWRIGHT_DIR overrides', (t) => {
  const tmp = mkdtempSync(path.join(os.tmpdir(), 'ctx-win-owner-'));
  try {
    const insideRepo = verifyWinPlaywrightDirSafety(
      { winPath: 'C:\\repo\\apps\\level-editor\\e2e', fsPath: __dirname, isOverride: true },
      { workspaceRoot: WORKSPACE_ROOT, forSetup: true },
    );
    assert.equal(insideRepo.ok, false);
    assert.match(insideRepo.reason, /must not be inside the repository/);

    const unownedDir = path.join(tmp, 'unrelated-project');
    mkdirSync(path.join(unownedDir, 'node_modules/unrelated-pkg'), { recursive: true });
    const sentinelPkg = '{"name":"unrelated-project","version":"9.9.9"}\n';
    writeFileSync(path.join(unownedDir, 'package.json'), sentinelPkg);
    writeFileSync(path.join(unownedDir, 'node_modules/unrelated-pkg/index.js'), 'module.exports = 42;\n');

    const unownedSafety = verifyWinPlaywrightDirSafety(
      { winPath: mockWinPath(unownedDir), fsPath: unownedDir, isOverride: true },
      { workspaceRoot: WORKSPACE_ROOT, forSetup: true },
    );
    assert.equal(unownedSafety.ok, false);
    assert.match(unownedSafety.reason, /unowned non-empty directory/);

    if (isWsl2()) {
      const setupRes = spawnSync(
        process.execPath,
        [path.join(__dirname, 'setup-win-playwright.mjs')],
        {
          cwd: WORKSPACE_ROOT,
          env: {
            ...process.env,
            CTX_WIN_PLAYWRIGHT_DIR: unownedDir,
          },
          encoding: 'utf8',
        },
      );
      assert.equal(setupRes.status, 3);
      assert.match(setupRes.stderr, /WIN_TOOLING_REQUIRED:.*unowned non-empty directory/);
    } else {
      t.diagnostic('subprocess setup-win-playwright check skipped on non-WSL host; pure guard verified');
    }

    // Confirm unrelated manifests and node_modules were never overwritten or cleared.
    assert.equal(readFileSync(path.join(unownedDir, 'package.json'), 'utf8'), sentinelPkg);
    assert.equal(
      readFileSync(path.join(unownedDir, 'node_modules/unrelated-pkg/index.js'), 'utf8'),
      'module.exports = 42;\n',
    );
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test('setup-win-playwright.mjs --check fails closed with exit 3 on missing isolated dir and exit 2 on bad flags', () => {
  const missingRes = spawnSync(
    process.execPath,
    [path.join(__dirname, 'setup-win-playwright.mjs'), '--check'],
    {
      cwd: WORKSPACE_ROOT,
      env: {
        ...process.env,
        CTX_WIN_PLAYWRIGHT_DIR: path.join(os.tmpdir(), 'ctx-missing-win-pw-dir'),
      },
      encoding: 'utf8',
    },
  );
  assert.equal(missingRes.status, 3);
  assert.match(missingRes.stderr, /WIN_TOOLING_REQUIRED:/);

  const badCliRes = spawnSync(
    process.execPath,
    [path.join(__dirname, 'setup-win-playwright.mjs'), '--bogus'],
    { cwd: WORKSPACE_ROOT, encoding: 'utf8' },
  );
  assert.equal(badCliRes.status, 2);
  assert.match(badCliRes.stderr, /INVALID_CLI:/);
});

test('wsl-win-runner.mjs CLI validation and missing tooling (exit 3)', () => {
  const helpRes = spawnSync(
    process.execPath,
    [path.join(__dirname, 'wsl-win-runner.mjs'), '--help'],
    { cwd: WORKSPACE_ROOT, encoding: 'utf8' },
  );
  assert.equal(helpRes.status, 0);

  for (const badArgs of [
    ['--mode', 'bogus', '--script', 'apps/level-editor/e2e/probe-hardware.mjs'],
    ['--mode', 'test', '--script', 'apps/level-editor/e2e/verify-behavioral.mjs'],
    ['--mode', 'probe', '--script', '../../outside.mjs'],
    ['--mode', 'test', '--app', 'nonexistent-app', '--script', 'apps/level-editor/e2e/verify-behavioral.mjs'],
  ]) {
    const res = spawnSync(
      process.execPath,
      [path.join(__dirname, 'wsl-win-runner.mjs'), ...badArgs],
      { cwd: WORKSPACE_ROOT, encoding: 'utf8' },
    );
    assert.equal(res.status, 2, `expected exit 2 for ${badArgs.join(' ')}, got ${res.status}: ${res.stderr}`);
    assert.match(res.stderr, /INVALID_CLI:/);
  }

  const missingToolingRes = spawnSync(
    process.execPath,
    [
      path.join(__dirname, 'wsl-win-runner.mjs'),
      '--mode',
      'probe',
      '--script',
      'apps/level-editor/e2e/probe-hardware.mjs',
    ],
    {
      cwd: WORKSPACE_ROOT,
      env: {
        ...process.env,
        CTX_WIN_PLAYWRIGHT_DIR: path.join(os.tmpdir(), 'ctx-missing-win-pw-runner'),
      },
      encoding: 'utf8',
    },
  );
  assert.equal(missingToolingRes.status, 3);
  assert.match(missingToolingRes.stderr, /WIN_TOOLING_REQUIRED:/);
});

test('wsl-win-runner.mjs fails closed with exit 4 on stale/mismatched dist fingerprint (live Windows tooling)', (t) => {
  const tooling = getLiveWinToolingStatus();
  if (!tooling.ok) {
    t.skip(`requires live WSL2 Windows tooling: ${tooling.reason}`);
    return;
  }

  const staleRes = spawnSync(
    process.execPath,
    [
      path.join(__dirname, 'wsl-win-runner.mjs'),
      '--mode',
      'test',
      '--app',
      'level-editor',
      '--script',
      'apps/level-editor/e2e/verify-behavioral.mjs',
      '--',
      '--only',
      'T1',
    ],
    {
      cwd: WORKSPACE_ROOT,
      env: {
        ...process.env,
        CTX_EXPECTED_BUILD_FINGERPRINT: '0000000000000000000000000000000000000000000000000000000000000000',
      },
      encoding: 'utf8',
    },
  );
  assert.equal(staleRes.status, 4);
  assert.match(staleRes.stderr, /STALE_FINGERPRINT:/);
});

test('verifyBuildFingerprint enforces runtime fingerprint parity when checkSidecar=false (--url handoff)', () => {
  const nonexistentDist = path.join(os.tmpdir(), 'ctx-nonexistent-dist');
  assert.doesNotThrow(() =>
    verifyBuildFingerprint(nonexistentDist, 'abc123', 'abc123', { checkSidecar: false }),
  );
  assert.throws(
    () => verifyBuildFingerprint(nonexistentDist, 'abc123', 'mismatch', { checkSidecar: false }),
    /STALE_FINGERPRINT:/,
  );
  assert.throws(
    () => verifyBuildFingerprint(nonexistentDist, 'abc123', null, { checkSidecar: false }),
    /STALE_FINGERPRINT:/,
  );
});

test('W2 loadNativeLockstepHashes fails closed without cargo fallback on missing/malformed cache', () => {
  const tmp = mkdtempSync(path.join(os.tmpdir(), 'ctx-w2-lockstep-'));
  try {
    assert.throws(
      () => loadNativeLockstepHashes({ CTX_NO_CARGO_LOCKSTEP_FALLBACK: '1' }),
      /LOCKSTEP_CACHE_INVALID:.*unset/,
    );
    assert.throws(
      () =>
        loadNativeLockstepHashes({
          CTX_NO_CARGO_LOCKSTEP_FALLBACK: '1',
          CTX_LOCKSTEP_CACHE_FILE: path.join(tmp, 'missing.json'),
        }),
      /LOCKSTEP_CACHE_INVALID:.*not found/,
    );

    const malformed = path.join(tmp, 'malformed.json');
    writeFileSync(malformed, '{not-json');
    assert.throws(
      () =>
        loadNativeLockstepHashes({
          CTX_NO_CARGO_LOCKSTEP_FALLBACK: '1',
          CTX_LOCKSTEP_CACHE_FILE: malformed,
        }),
      /LOCKSTEP_CACHE_INVALID:.*malformed JSON/,
    );

    const incomplete = path.join(tmp, 'incomplete.json');
    writeFileSync(
      incomplete,
      JSON.stringify({
        schema_version: 1,
        fingerprint: 'abc',
        scenarios: { p0_canonical_lockstep: '0x94119e1ba1ce9a8d' },
      }),
    );
    assert.throws(
      () =>
        loadNativeLockstepHashes({
          CTX_NO_CARGO_LOCKSTEP_FALLBACK: '1',
          CTX_LOCKSTEP_CACHE_FILE: incomplete,
        }),
      /LOCKSTEP_CACHE_INVALID:.*missing or invalid/,
    );

    const valid = path.join(tmp, 'valid.json');
    writeFileSync(
      valid,
      JSON.stringify({
        schema_version: 1,
        fingerprint: 'abc',
        scenarios: {
          p0_canonical_lockstep: '0x94119e1ba1ce9a8d',
          '01_bootstrap_loop': '0x1111111111111111',
          '02_depletion_and_farming': '0x2222222222222222',
        },
      }),
    );
    const parsed = loadNativeLockstepHashes({
      CTX_NO_CARGO_LOCKSTEP_FALLBACK: '1',
      CTX_LOCKSTEP_CACHE_FILE: valid,
    });
    assert.equal(parsed.nativeHash, '0x94119e1ba1ce9a8d');
    assert.equal(parsed.s01NativeHash, '0x1111111111111111');
    assert.equal(parsed.s02NativeHash, '0x2222222222222222');
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test('probe-hardware.mjs on Windows fails closed with LOOPBACK_UNREACHABLE (exit 3) on closed port (live Windows tooling)', (t) => {
  const tooling = getLiveWinToolingStatus();
  if (!tooling.ok) {
    t.skip(`requires live WSL2 Windows tooling: ${tooling.reason}`);
    return;
  }
  const winProbe = toWindowsPath(path.join(__dirname, 'probe-hardware.mjs'));
  const res = spawnSync(
    'node.exe',
    [winProbe, '--probe-url', 'http://127.0.0.1:1/'],
    { cwd: WORKSPACE_ROOT, encoding: 'utf8', timeout: 15_000 },
  );
  assert.equal(res.status, 3, `expected exit 3, got ${res.status}: ${res.stderr}`);
  assert.match(res.stderr, new RegExp(LOOPBACK_UNREACHABLE_MARKER));
  assert.equal(res.stdout.trim(), '');
});

test('wsl-win-runner.mjs cleans up Windows child PID and dedicated temp profile on SIGTERM to Linux process group (live Windows tooling)', async (t) => {
  const tooling = getLiveWinToolingStatus();
  if (!tooling.ok) {
    t.skip(`requires live WSL2 Windows tooling: ${tooling.reason}`);
    return;
  }

  const profileBase = mkdtempSync(path.join(os.tmpdir(), 'ctx-win-lifecycle-'));
  try {
    const runner = spawn(
      process.execPath,
      [
        path.join(__dirname, 'wsl-win-runner.mjs'),
        '--mode',
        'probe',
        '--script',
        'apps/level-editor/e2e/probe-hardware.mjs',
      ],
      {
        cwd: WORKSPACE_ROOT,
        detached: true,
        env: {
          ...process.env,
          CTX_E2E_PROFILE_BASE: profileBase,
        },
        stdio: ['ignore', 'pipe', 'pipe'],
      },
    );

    let winPid = null;
    const deadline = Date.now() + 8000;
    while (Date.now() < deadline && !winPid) {
      const dirs = readdirSync(profileBase);
      for (const d of dirs) {
        const pidFile = path.join(profileBase, d, 'win-runner.pid');
        if (existsSync(pidFile)) {
          const text = readFileSync(pidFile, 'utf8').trim();
          if (/^\d+$/.test(text)) {
            winPid = Number(text);
            break;
          }
        }
      }
      if (!winPid) {
        await new Promise((r) => setTimeout(r, 30));
      }
    }
    assert(winPid && winPid > 0, 'Windows child should record exact owned PID before probe finishes');

    const sigSentAt = Date.now();
    process.kill(-runner.pid, 'SIGTERM');
    const exitCode = await new Promise((resolve) => {
      runner.once('exit', (code) => resolve(code));
    });
    const elapsedMs = Date.now() - sigSentAt;
    assert(elapsedMs < 3000, `bounded cleanup exceeded 3s: ${elapsedMs}ms`);
    assert.equal(exitCode, 143, `expected exit 143 on SIGTERM, got ${exitCode}`);

    // Verify runner-owned temporary profile directory was completely removed.
    assert.deepEqual(readdirSync(profileBase), [], 'runner-owned temp profile dir should be cleaned up');

    // Verify the exact owned Windows PID is no longer running.
    const taskRes = spawnSync(
      'tasklist.exe',
      ['/FI', `PID eq ${winPid}`, '/FO', 'CSV', '/NH'],
      { encoding: 'utf8', timeout: 5000 },
    );
    assert(
      !taskRes.stdout.includes(`"${winPid}"`),
      `orphaned Windows PID ${winPid} still alive: ${taskRes.stdout}`,
    );
  } finally {
    rmSync(profileBase, { recursive: true, force: true });
  }
});
