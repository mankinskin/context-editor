#!/usr/bin/env node
// Explicit, repeatable Windows-local Playwright setup for WSL2 E2E execution.
//
// Installs pinned `@playwright/test` from `apps/level-editor/e2e/package{.json,-lock.json}`
// into an isolated `%LOCALAPPDATA%\context-editor\playwright-e2e` directory (never
// sharing Linux `node_modules`) and reuses the existing Windows `%LOCALAPPDATA%\ms-playwright`
// Chromium cache when the pinned revision is already present.
//
// Usage:
//   node apps/level-editor/e2e/setup-win-playwright.mjs           # install/repair if needed
//   node apps/level-editor/e2e/setup-win-playwright.mjs --check   # read-only verification (exit 3 on WIN_TOOLING_REQUIRED)
//   node apps/level-editor/e2e/setup-win-playwright.mjs --force   # force npm ci sync

import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  DEFAULT_WORKSPACE_ROOT,
  checkWindowsTooling,
  findChromiumInstall,
  formatWinToolingError,
  getWinNodeExe,
  parseNodeMajor,
  probeWindowsNodeVersion,
  resolveWinBrowsersPaths,
  resolveWinPlaywrightPaths,
  toWindowsPath,
  verifyWinPlaywrightDirSafety,
  writeWinPlaywrightOwnerMarker,
} from './lib/win-tooling.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WORKSPACE_ROOT = path.resolve(__dirname, '../../..');

function printUsage() {
  console.log(`Usage: node setup-win-playwright.mjs [--check] [--force] [--help]

Explicitly provisions or verifies isolated Windows-local Playwright tooling
for WSL2 hardware WebGPU browser tests.

Options:
  --check   Read-only verification; exits 0 if ready or 3 (WIN_TOOLING_REQUIRED) if missing/mismatched
  --force   Re-copy pinned package manifests and run Windows npm ci even if already valid
  --help    Show this help message`);
}

function parseArgs(argv) {
  let check = false;
  let force = false;
  let help = false;
  for (let i = 2; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--check') check = true;
    else if (arg === '--force') force = true;
    else if (arg === '--help' || arg === '-h') help = true;
    else throw new Error(`INVALID_CLI: Unknown argument: ${arg} (use --help for usage)`);
  }
  return { check, force, help };
}

function resolveWinNpmCmd(env = process.env) {
  if (env.CTX_WIN_NPM_BIN) return env.CTX_WIN_NPM_BIN;
  return process.platform === 'win32' ? 'npm.cmd' : 'npm.cmd';
}

function runWindowsCommand(program, args, { cwd, env }) {
  const isCmdScript = /\.(cmd|bat)$/i.test(program);
  if (isCmdScript && process.platform !== 'win32') {
    const res = spawnSync('cmd.exe', ['/c', program, ...args], {
      cwd,
      env,
      stdio: 'inherit',
    });
    return res;
  }
  if (isCmdScript && process.platform === 'win32') {
    return spawnSync('cmd.exe', ['/c', program, ...args], {
      cwd,
      env,
      stdio: 'inherit',
    });
  }
  return spawnSync(program, args, {
    cwd,
    env,
    stdio: 'inherit',
  });
}

function formatResult(status) {
  return {
    schemaVersion: 1,
    status: 'ok',
    winDir: status.winDir,
    browsersPath: status.browsersPath,
    nodeVersion: status.nodeVersion,
    chromiumRevision: status.chromiumRevision,
    playwright: status.playwright,
  };
}

function main() {
  let parsed;
  try {
    parsed = parseArgs(process.argv);
  } catch (err) {
    process.stderr.write(`${err.message}\n`);
    process.exitCode = 2;
    return;
  }

  if (parsed.help) {
    printUsage();
    return;
  }

  if (parsed.check) {
    const status = checkWindowsTooling({ workspaceRoot: WORKSPACE_ROOT });
    if (!status.ok) {
      process.stderr.write(`${status.formatted}\n`);
      process.exitCode = 3;
      return;
    }
    process.stdout.write(`${JSON.stringify(formatResult(status))}\n`);
    return;
  }

  if (!parsed.force) {
    const existing = checkWindowsTooling({ workspaceRoot: WORKSPACE_ROOT });
    if (existing.ok) {
      process.stdout.write(`${JSON.stringify({ ...formatResult(existing), action: 'already-up-to-date' })}\n`);
      return;
    }
  }

  const nodeProbe = probeWindowsNodeVersion();
  if (!nodeProbe.ok || parseNodeMajor(nodeProbe.version) < 20) {
    process.stderr.write(
      `${formatWinToolingError(nodeProbe.ok ? `Windows Node ${nodeProbe.version} < 20` : nodeProbe.reason)}\n`,
    );
    process.exitCode = 3;
    return;
  }

  let pwPaths;
  let browsersPaths;
  try {
    pwPaths = resolveWinPlaywrightPaths();
    browsersPaths = resolveWinBrowsersPaths();
  } catch (err) {
    process.stderr.write(`${err?.message ?? String(err)}\n`);
    process.exitCode = 3;
    return;
  }

  const repoE2eDir = path.join(DEFAULT_WORKSPACE_ROOT, 'apps', 'level-editor', 'e2e');
  const repoPkg = path.join(repoE2eDir, 'package.json');
  const repoLock = path.join(repoE2eDir, 'package-lock.json');
  if (!existsSync(repoPkg) || !existsSync(repoLock)) {
    process.stderr.write(`${formatWinToolingError(`Missing repo package manifests in ${repoE2eDir}`)}\n`);
    process.exitCode = 3;
    return;
  }

  const safety = verifyWinPlaywrightDirSafety(pwPaths, {
    workspaceRoot: WORKSPACE_ROOT,
    forSetup: true,
  });
  if (!safety.ok) {
    process.stderr.write(`${formatWinToolingError(safety.reason)}\n`);
    process.exitCode = 3;
    return;
  }

  mkdirSync(pwPaths.fsPath, { recursive: true });
  writeWinPlaywrightOwnerMarker(pwPaths.fsPath);
  const targetPkg = path.join(pwPaths.fsPath, 'package.json');
  const targetLock = path.join(pwPaths.fsPath, 'package-lock.json');
  const manifestsMatch =
    existsSync(targetPkg) &&
    existsSync(targetLock) &&
    readFileSync(targetPkg).equals(readFileSync(repoPkg)) &&
    readFileSync(targetLock).equals(readFileSync(repoLock)) &&
    existsSync(path.join(pwPaths.fsPath, 'node_modules/@playwright/test/package.json')) &&
    existsSync(path.join(pwPaths.fsPath, 'node_modules/playwright-core/browsers.json'));

  if (parsed.force || !manifestsMatch) {
    copyFileSync(repoPkg, targetPkg);
    copyFileSync(repoLock, targetLock);
    console.error(`[setup-win-playwright] Installing locked npm dependencies into ${pwPaths.winPath} ...`);
    const npmEnv = {
      ...process.env,
      PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD: '1',
      WSLENV: 'PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD',
    };
    const npmRes = runWindowsCommand(
      resolveWinNpmCmd(),
      ['ci', '--no-audit', '--no-fund'],
      { cwd: pwPaths.fsPath, env: npmEnv },
    );
    if (npmRes.error || npmRes.status !== 0) {
      process.stderr.write(
        `${formatWinToolingError(`Windows npm ci failed in ${pwPaths.winPath}: ${npmRes.error?.message || `exit ${npmRes.status}`}`)}\n`,
      );
      process.exitCode = 3;
      return;
    }
  }

  const browsersJsonPath = path.join(pwPaths.fsPath, 'node_modules/playwright-core/browsers.json');
  if (!existsSync(browsersJsonPath)) {
    process.stderr.write(`${formatWinToolingError(`Missing ${browsersJsonPath} after npm ci`)}\n`);
    process.exitCode = 3;
    return;
  }
  const browsersJson = JSON.parse(readFileSync(browsersJsonPath, 'utf8'));
  const chromiumCheck = findChromiumInstall(browsersPaths.fsPath, browsersJson);
  if (!chromiumCheck.ok) {
    console.error(
      `[setup-win-playwright] Installing Windows Chromium revision ${chromiumCheck.revision || 'pinned'} into ${browsersPaths.winPath} ...`,
    );
    const pwCliWin = toWindowsPath(path.join(pwPaths.fsPath, 'node_modules/playwright-core/cli.js'));
    const installEnv = {
      ...process.env,
      PLAYWRIGHT_BROWSERS_PATH: browsersPaths.winPath,
      WSLENV: 'PLAYWRIGHT_BROWSERS_PATH',
    };
    delete installEnv.PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD;
    const installRes = runWindowsCommand(
      getWinNodeExe(),
      [pwCliWin, 'install', 'chromium'],
      { cwd: pwPaths.fsPath, env: installEnv },
    );
    if (installRes.error || installRes.status !== 0) {
      process.stderr.write(
        `${formatWinToolingError(`Windows playwright install chromium failed: ${installRes.error?.message || `exit ${installRes.status}`}`)}\n`,
      );
      process.exitCode = 3;
      return;
    }
  } else {
    console.error(
      `[setup-win-playwright] Reusing existing Windows Chromium revision ${chromiumCheck.revision} in ${browsersPaths.winPath}.`,
    );
  }

  const verified = checkWindowsTooling({ workspaceRoot: WORKSPACE_ROOT });
  if (!verified.ok) {
    process.stderr.write(`${verified.formatted}\n`);
    process.exitCode = 3;
    return;
  }
  process.stdout.write(`${JSON.stringify({ ...formatResult(verified), action: 'configured' })}\n`);
}

main();
