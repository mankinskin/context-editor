// Windows-native Playwright tooling resolution, manifest verification,
// cross-OS path/env allowlisting, and bounded Windows child lifecycle helpers.
//
// Used by:
// - `apps/level-editor/e2e/setup-win-playwright.mjs`
// - `apps/level-editor/e2e/wsl-win-runner.mjs`
// - `apps/level-editor/e2e/lib/harness.mjs`
// - `apps/level-editor/e2e/probe-hardware.mjs`

import { createHash } from 'node:crypto';
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
export const DEFAULT_WORKSPACE_ROOT = path.resolve(__dirname, '../../../..');

export const WIN_TOOLING_REQUIRED_MARKER = 'WIN_TOOLING_REQUIRED';
export const LOOPBACK_UNREACHABLE_MARKER = 'LOOPBACK_UNREACHABLE';
export const SETUP_HINT = 'Run: node apps/level-editor/e2e/setup-win-playwright.mjs';
export const WIN_OWNER_MARKER_FILE = '.ctx-win-playwright-owner.json';
export const WIN_OWNER_ID = 'context-editor/apps/level-editor/e2e/setup-win-playwright';

export const WIN_MANIFEST_REL_PATHS = [
  'package.json',
  'package-lock.json',
  'node_modules/@playwright/test/package.json',
  'node_modules/playwright/package.json',
  'node_modules/playwright-core/package.json',
  'node_modules/playwright-core/browsers.json',
];

const PATH_ENV_KEYS = new Set([
  'CTX_LOCKSTEP_CACHE_FILE',
  'QA_SCREENSHOT_DIR',
  'CTX_WIN_PLAYWRIGHT_DIR',
  'PLAYWRIGHT_BROWSERS_PATH',
  'CTX_E2E_PROFILE_ROOT',
  'CTX_WIN_PID_FILE',
  'TEMP',
  'TMP',
]);

const EXACT_SCALAR_ENV_KEYS = new Set([
  'VK_ICD_FILENAMES',
  'VK_DRIVER_FILES',
  'VK_LAYER_PATH',
  'LIBGL_ALWAYS_SOFTWARE',
  'MESA_LOADER_DRIVER_OVERRIDE',
  'MESA_D3D12_DEFAULT_ADAPTER_NAME',
  'GALLIUM_DRIVER',
  'WGPU_BACKEND',
  'WGPU_POWER_PREF',
  'CHROME_PATH',
  'CHROMIUM_PATH',
]);

const BLOCKED_ENV_KEYS = new Set([
  'DISPLAY',
  'WAYLAND_DISPLAY',
  'XDG_RUNTIME_DIR',
  'E2E_UNDER_XVFB',
  'E2E_USE_HOST_DISPLAY',
  'HOME',
  'LD_LIBRARY_PATH',
  'NODE_OPTIONS',
  'WSLENV',
  'PATH',
  'PWD',
]);

let cachedWinLocalAppData = null;

export function formatWinToolingError(reason) {
  return `${WIN_TOOLING_REQUIRED_MARKER}: ${reason} (${SETUP_HINT})`;
}

export function formatLoopbackUnreachableError(reason) {
  return `${LOOPBACK_UNREACHABLE_MARKER}: ${reason}`;
}

export function isWsl2() {
  if (process.platform !== 'linux') return false;
  if (process.env.WSL_DISTRO_NAME || process.env.WSL_INTEROP) return true;
  try {
    const version = readFileSync('/proc/version', 'utf8');
    return /microsoft|wsl/i.test(version);
  } catch {
    return false;
  }
}

export function isWindowsPath(rawPath) {
  return typeof rawPath === 'string' && (/^[A-Za-z]:[\\/]/.test(rawPath) || rawPath.startsWith('\\\\'));
}

export function getWinNodeExe(env = process.env) {
  if (process.platform === 'win32') return process.execPath;
  return env.CTX_WIN_NODE_BIN || 'node.exe';
}

export function toWindowsPath(rawPath) {
  if (!rawPath) return rawPath;
  if (isWindowsPath(rawPath)) return rawPath;
  if (process.platform === 'win32') return path.win32.resolve(rawPath);
  const abs = path.resolve(rawPath);
  const res = spawnSync('wslpath', ['-w', abs], { encoding: 'utf8' });
  if (res.error || res.status !== 0) {
    throw new Error(
      `wslpath -w failed for ${abs}: ${res.error?.message || res.stderr?.trim() || `exit ${res.status}`}`,
    );
  }
  return res.stdout.trim();
}

export function toLinuxPath(rawPath) {
  if (!rawPath) return rawPath;
  if (process.platform !== 'linux') return rawPath;
  if (!isWindowsPath(rawPath)) return path.resolve(rawPath);
  const res = spawnSync('wslpath', ['-u', rawPath], { encoding: 'utf8' });
  if (res.error || res.status !== 0) {
    throw new Error(
      `wslpath -u failed for ${rawPath}: ${res.error?.message || res.stderr?.trim() || `exit ${res.status}`}`,
    );
  }
  return res.stdout.trim();
}

export function probeWindowsNodeVersion(env = process.env) {
  if (process.platform === 'win32') {
    return { ok: true, version: process.version };
  }
  const winNode = getWinNodeExe(env);
  const res = spawnSync(winNode, ['-p', 'process.version'], { encoding: 'utf8' });
  if (res.error || res.status !== 0) {
    return {
      ok: false,
      reason: `Windows Node (${winNode}) is unavailable: ${res.error?.message || res.stderr?.trim() || `exit ${res.status}`}`,
    };
  }
  const version = res.stdout.trim();
  if (!/^v\d+\./.test(version)) {
    return {
      ok: false,
      reason: `Unexpected Windows Node version output from ${winNode}: ${JSON.stringify(version)}`,
    };
  }
  return { ok: true, version };
}

export function parseNodeMajor(version) {
  const m = String(version || '').trim().match(/^v?(\d+)\./);
  return m ? Number(m[1]) : 0;
}

export function getWinLocalAppData(env = process.env) {
  if (process.platform === 'win32') {
    const val = env.LOCALAPPDATA?.trim();
    if (!val) throw new Error(formatWinToolingError('Windows LOCALAPPDATA env var is unset.'));
    return val;
  }
  if (!env.CTX_WIN_NODE_BIN && cachedWinLocalAppData) {
    return cachedWinLocalAppData;
  }
  const winNode = getWinNodeExe(env);
  const res = spawnSync(winNode, ['-p', "process.env.LOCALAPPDATA || ''"], { encoding: 'utf8' });
  if (res.error || res.status !== 0) {
    throw new Error(
      formatWinToolingError(
        `Unable to query Windows LOCALAPPDATA via ${winNode}: ${res.error?.message || res.stderr?.trim() || `exit ${res.status}`}`,
      ),
    );
  }
  const val = res.stdout.trim();
  if (!val) {
    throw new Error(formatWinToolingError('Windows LOCALAPPDATA returned empty.'));
  }
  if (!env.CTX_WIN_NODE_BIN) {
    cachedWinLocalAppData = val;
  }
  return val;
}

export function resolveWinPlaywrightPaths(env = process.env, { translatePath = toWindowsPath, translateToFs = toLinuxPath } = {}) {
  const override = env.CTX_WIN_PLAYWRIGHT_DIR?.trim();
  if (override) {
    if (process.platform === 'win32') {
      const winPath = path.win32.resolve(override);
      return { winPath, fsPath: winPath, isOverride: true };
    }
    const winPath = translatePath(override);
    const fsPath = translateToFs(override);
    return { winPath, fsPath, isOverride: true };
  }
  const localAppData = getWinLocalAppData(env);
  const winPath = path.win32.join(localAppData, 'context-editor', 'playwright-e2e');
  const fsPath = process.platform === 'win32' ? winPath : translateToFs(winPath);
  return { winPath, fsPath, isOverride: false };
}

export function resolveWinBrowsersPaths(env = process.env, { translatePath = toWindowsPath, translateToFs = toLinuxPath } = {}) {
  const override = env.PLAYWRIGHT_BROWSERS_PATH?.trim();
  if (override) {
    if (process.platform === 'win32') {
      const winPath = path.win32.resolve(override);
      return { winPath, fsPath: winPath, isOverride: true };
    }
    const winPath = translatePath(override);
    const fsPath = translateToFs(override);
    return { winPath, fsPath, isOverride: true };
  }
  const localAppData = getWinLocalAppData(env);
  const winPath = path.win32.join(localAppData, 'ms-playwright');
  const fsPath = process.platform === 'win32' ? winPath : translateToFs(winPath);
  return { winPath, fsPath, isOverride: false };
}

function isPathSameOrInside(parentDir, candidateDir) {
  const rel = path.relative(path.resolve(parentDir), path.resolve(candidateDir));
  return rel === '' || (!rel.startsWith('..') && !path.isAbsolute(rel));
}

export function hasWinPlaywrightOwnerMarker(fsPath) {
  const markerPath = path.join(fsPath, WIN_OWNER_MARKER_FILE);
  if (!existsSync(markerPath)) return false;
  try {
    const parsed = JSON.parse(readFileSync(markerPath, 'utf8'));
    return parsed?.owner === WIN_OWNER_ID;
  } catch {
    return false;
  }
}

export function writeWinPlaywrightOwnerMarker(fsPath) {
  const markerPath = path.join(fsPath, WIN_OWNER_MARKER_FILE);
  writeFileSync(
    markerPath,
    JSON.stringify({ schemaVersion: 1, owner: WIN_OWNER_ID }, null, 2) + '\n',
    'utf8',
  );
}

export function verifyWinPlaywrightDirSafety(
  pwPaths,
  { workspaceRoot = DEFAULT_WORKSPACE_ROOT, forSetup = false } = {},
) {
  if (isPathSameOrInside(workspaceRoot, pwPaths.fsPath)) {
    return {
      ok: false,
      reason: `Isolated Windows Playwright dir (${pwPaths.winPath}) must not be inside the repository (${workspaceRoot})`,
    };
  }

  if (!existsSync(pwPaths.fsPath)) {
    return { ok: true };
  }

  if (hasWinPlaywrightOwnerMarker(pwPaths.fsPath)) {
    return { ok: true };
  }

  const entries = readdirSync(pwPaths.fsPath);
  if (entries.length === 0) {
    return { ok: true };
  }

  if (!pwPaths.isOverride) {
    // Allow adopting an already-provisioned fixed default directory if its package.json matches ours.
    const pkgPath = path.join(pwPaths.fsPath, 'package.json');
    if (existsSync(pkgPath)) {
      try {
        const pkg = JSON.parse(readFileSync(pkgPath, 'utf8'));
        if (pkg?.name === 'sandbox-app-e2e') {
          return { ok: true };
        }
      } catch {}
    }
  }

  if (forSetup || pwPaths.isOverride) {
    return {
      ok: false,
      reason: `Refusing to use or overwrite unowned non-empty directory ${pwPaths.winPath} (missing ${WIN_OWNER_MARKER_FILE})`,
    };
  }

  return { ok: true };
}

export function computeWindowsDependencyInputsSha256(winDirFsPath) {
  const hasher = createHash('sha256');
  hasher.update('CTX_WIN_PLAYWRIGHT_INPUTS_V1\0');
  const sorted = [...WIN_MANIFEST_REL_PATHS].sort();
  for (const rel of sorted) {
    const full = path.join(winDirFsPath, rel);
    if (!existsSync(full)) {
      throw new Error(formatWinToolingError(`Missing Windows Playwright manifest: ${full}`));
    }
    const bytes = readFileSync(full);
    hasher.update(`F:${rel}\0`);
    hasher.update(`L:${bytes.length}:`);
    hasher.update(bytes);
    hasher.update('\0');
  }
  return hasher.digest('hex');
}

export function findChromiumInstall(browsersFsPath, browsersJson) {
  const browsers = Array.isArray(browsersJson?.browsers) ? browsersJson.browsers : [];
  const chromiumEntry = browsers.find((b) => b.name === 'chromium');
  const shellEntry = browsers.find((b) => b.name === 'chromium-headless-shell');
  if (!chromiumEntry?.revision) {
    return { ok: false, reason: 'playwright-core/browsers.json missing chromium revision' };
  }
  const rev = String(chromiumEntry.revision);
  const chromiumDir = path.join(browsersFsPath, `chromium-${rev}`);
  const chromeCandidates = [
    path.join(chromiumDir, 'chrome-win64', 'chrome.exe'),
    path.join(chromiumDir, 'chrome-win', 'chrome.exe'),
  ];
  const chromeExe = chromeCandidates.find((p) => existsSync(p)) || null;
  if (!chromeExe || !existsSync(path.join(chromiumDir, 'INSTALLATION_COMPLETE'))) {
    return {
      ok: false,
      revision: rev,
      reason: `Missing Windows Chromium revision ${rev} under ${browsersFsPath} (expected ${chromeCandidates[0]})`,
    };
  }

  let shellExe = null;
  if (shellEntry?.revision) {
    const shellRev = String(shellEntry.revision);
    const shellDir = path.join(browsersFsPath, `chromium_headless_shell-${shellRev}`);
    const shellCandidates = [
      path.join(shellDir, 'chrome-headless-shell-win64', 'chrome-headless-shell.exe'),
      path.join(shellDir, 'chrome-headless-shell-win', 'chrome-headless-shell.exe'),
    ];
    shellExe = shellCandidates.find((p) => existsSync(p)) || null;
    if (!shellExe || !existsSync(path.join(shellDir, 'INSTALLATION_COMPLETE'))) {
      return {
        ok: false,
        revision: rev,
        reason: `Missing Windows Chromium headless shell revision ${shellRev} under ${browsersFsPath}`,
      };
    }
  }

  return { ok: true, revision: rev, chromeExe, shellExe };
}

export function checkWindowsTooling({
  workspaceRoot = DEFAULT_WORKSPACE_ROOT,
  env = process.env,
  translatePath = toWindowsPath,
  translateToFs = toLinuxPath,
} = {}) {
  const fail = (reason, extra = {}) => ({
    ok: false,
    reason,
    formatted: formatWinToolingError(reason),
    ...extra,
  });

  const nodeProbe = probeWindowsNodeVersion(env);
  if (!nodeProbe.ok) {
    return fail(nodeProbe.reason);
  }
  if (parseNodeMajor(nodeProbe.version) < 20) {
    return fail(`Windows Node ${nodeProbe.version} is older than required >=20`);
  }

  const repoE2eDir = path.join(workspaceRoot, 'apps', 'level-editor', 'e2e');
  const repoPkgPath = path.join(repoE2eDir, 'package.json');
  const repoLockPath = path.join(repoE2eDir, 'package-lock.json');
  if (!existsSync(repoPkgPath) || !existsSync(repoLockPath)) {
    return fail(`Missing repo pinned manifests in ${repoE2eDir}`);
  }
  const repoPkgBytes = readFileSync(repoPkgPath);
  const repoLockBytes = readFileSync(repoLockPath);
  const repoPkg = JSON.parse(repoPkgBytes.toString('utf8'));
  const expectedPwVersion = repoPkg?.devDependencies?.['@playwright/test'];
  if (!expectedPwVersion) {
    return fail('Repo package.json missing devDependencies["@playwright/test"]');
  }

  let pwPaths;
  let browsersPaths;
  try {
    pwPaths = resolveWinPlaywrightPaths(env, { translatePath, translateToFs });
    browsersPaths = resolveWinBrowsersPaths(env, { translatePath, translateToFs });
  } catch (err) {
    const raw = err?.message ?? String(err);
    return {
      ok: false,
      reason: raw,
      formatted: raw.includes(WIN_TOOLING_REQUIRED_MARKER) ? raw : formatWinToolingError(raw),
    };
  }

  const safety = verifyWinPlaywrightDirSafety(pwPaths, { workspaceRoot, forSetup: false });
  if (!safety.ok) {
    return fail(safety.reason, {
      winDir: pwPaths.winPath,
      browsersPath: browsersPaths.winPath,
    });
  }

  if (!existsSync(pwPaths.fsPath)) {
    return fail(`Isolated Windows Playwright directory does not exist: ${pwPaths.winPath}`, {
      winDir: pwPaths.winPath,
      browsersPath: browsersPaths.winPath,
    });
  }

  for (const rel of WIN_MANIFEST_REL_PATHS) {
    const full = path.join(pwPaths.fsPath, rel);
    if (!existsSync(full)) {
      return fail(`Missing ${rel} in isolated Windows Playwright dir ${pwPaths.winPath}`, {
        winDir: pwPaths.winPath,
        browsersPath: browsersPaths.winPath,
      });
    }
  }

  const winPkgBytes = readFileSync(path.join(pwPaths.fsPath, 'package.json'));
  const winLockBytes = readFileSync(path.join(pwPaths.fsPath, 'package-lock.json'));
  if (!winPkgBytes.equals(repoPkgBytes) || !winLockBytes.equals(repoLockBytes)) {
    return fail(
      `Isolated Windows manifests in ${pwPaths.winPath} do not match pinned repo apps/level-editor/e2e/package{.json,-lock.json}`,
      { winDir: pwPaths.winPath, browsersPath: browsersPaths.winPath },
    );
  }

  const installedPwPkg = JSON.parse(
    readFileSync(path.join(pwPaths.fsPath, 'node_modules/@playwright/test/package.json'), 'utf8'),
  );
  if (installedPwPkg.version !== expectedPwVersion) {
    return fail(
      `Installed Windows @playwright/test version ${installedPwPkg.version} != pinned ${expectedPwVersion}`,
      { winDir: pwPaths.winPath, browsersPath: browsersPaths.winPath },
    );
  }

  const browsersJson = JSON.parse(
    readFileSync(path.join(pwPaths.fsPath, 'node_modules/playwright-core/browsers.json'), 'utf8'),
  );
  const chromiumCheck = findChromiumInstall(browsersPaths.fsPath, browsersJson);
  if (!chromiumCheck.ok) {
    return fail(chromiumCheck.reason, {
      winDir: pwPaths.winPath,
      browsersPath: browsersPaths.winPath,
    });
  }

  const inputsSha256 = computeWindowsDependencyInputsSha256(pwPaths.fsPath);
  return {
    ok: true,
    winDir: pwPaths.winPath,
    winDirFs: pwPaths.fsPath,
    browsersPath: browsersPaths.winPath,
    browsersPathFs: browsersPaths.fsPath,
    nodeVersion: nodeProbe.version,
    chromiumRevision: chromiumCheck.revision,
    playwright: {
      version: installedPwPkg.version,
      inputsSha256,
    },
  };
}

export function getWindowsPlaywrightMetadata({
  workspaceRoot = DEFAULT_WORKSPACE_ROOT,
  env = process.env,
} = {}) {
  const status = checkWindowsTooling({ workspaceRoot, env });
  if (!status.ok) {
    throw new Error(status.formatted);
  }
  return status.playwright;
}

export async function importWindowsPlaywrightTest({
  workspaceRoot = DEFAULT_WORKSPACE_ROOT,
  env = process.env,
} = {}) {
  const status = checkWindowsTooling({ workspaceRoot, env });
  if (!status.ok) {
    throw new Error(status.formatted);
  }
  const entryPath = path.join(status.winDirFs, 'node_modules', '@playwright', 'test', 'index.mjs');
  if (!existsSync(entryPath)) {
    throw new Error(formatWinToolingError(`Missing @playwright/test ESM entry at ${entryPath}`));
  }
  return import(pathToFileURL(entryPath).href);
}

function isAllowedScalarEnvKey(key) {
  if (BLOCKED_ENV_KEYS.has(key) || PATH_ENV_KEYS.has(key)) return false;
  if (EXACT_SCALAR_ENV_KEYS.has(key)) return true;
  return (
    key.startsWith('CTX_') ||
    key.startsWith('E2E_') ||
    key.startsWith('PLAYWRIGHT_') ||
    key.startsWith('GPU_') ||
    key.startsWith('WGPU_')
  );
}

/**
 * Construct a sanitized allowlisted environment + `WSLENV` for spawning
 * Windows `node.exe` from WSL2 without leaking Linux paths or Linux display/library env.
 */
export function buildAllowlistedWinEnv(
  linuxEnv = process.env,
  overrides = {},
  { translatePath = toWindowsPath } = {},
) {
  const merged = { ...linuxEnv, ...overrides };
  const childEnv = {
    ...linuxEnv,
    CTX_NO_CARGO_LOCKSTEP_FALLBACK: '1',
    CTX_WIN_WATCH_STDIN_EOF: '1',
    CTX_WIN_RUNNER: '1',
  };

  for (const key of BLOCKED_ENV_KEYS) {
    if (key !== 'PATH' && key !== 'PWD') {
      delete childEnv[key];
    }
  }

  const forwarded = {};

  for (const key of PATH_ENV_KEYS) {
    const raw = merged[key];
    if (typeof raw === 'string' && raw.trim() !== '') {
      forwarded[key] = translatePath(raw.trim());
    }
  }

  for (const [key, val] of Object.entries(merged)) {
    if (typeof val !== 'string' || val === '') continue;
    if (isAllowedScalarEnvKey(key)) {
      forwarded[key] = val;
    }
  }

  forwarded.CTX_NO_CARGO_LOCKSTEP_FALLBACK = '1';
  forwarded.CTX_WIN_WATCH_STDIN_EOF = '1';
  forwarded.CTX_WIN_RUNNER = '1';

  for (const [k, v] of Object.entries(forwarded)) {
    childEnv[k] = v;
  }

  const wslenvKeys = Object.keys(forwarded).sort();
  childEnv.WSLENV = wslenvKeys.join(':');

  return {
    env: childEnv,
    forwarded,
    wslenvKeys,
  };
}

export async function verifyLoopbackReachable(rawUrl, timeoutMs = 5000) {
  try {
    const res = await fetch(rawUrl, {
      method: 'GET',
      signal: AbortSignal.timeout(timeoutMs),
    });
    if (!res.ok) {
      throw new Error(`HTTP ${res.status}`);
    }
    await res.text();
  } catch (err) {
    throw new Error(
      formatLoopbackUnreachableError(
        `Windows could not reach WSL2 loopback server at ${rawUrl}: ${err?.message ?? String(err)}`,
      ),
    );
  }
}

let pidRecorded = false;
export function recordWinRunnerPidIfRequested() {
  if (pidRecorded) return;
  pidRecorded = true;
  if (process.platform !== 'win32') return;
  const pidFile = process.env.CTX_WIN_PID_FILE?.trim();
  if (!pidFile) return;
  try {
    writeFileSync(pidFile, `${process.pid}\n`, 'utf8');
  } catch {}
}

let stdinWatcherInstalled = false;
export function installWinStdinEofCleanup(onEof) {
  if (stdinWatcherInstalled) return;
  if (process.platform !== 'win32') return;
  if (process.env.CTX_WIN_WATCH_STDIN_EOF !== '1') return;
  stdinWatcherInstalled = true;

  let triggered = false;
  const handleEof = () => {
    if (triggered) return;
    triggered = true;
    Promise.resolve()
      .then(() => onEof?.())
      .catch(() => {})
      .finally(() => process.exit(143));
  };

  try {
    process.stdin.once('end', handleEof);
    process.stdin.once('close', handleEof);
    process.stdin.resume();
    process.stdin.unref();
  } catch {}
}
