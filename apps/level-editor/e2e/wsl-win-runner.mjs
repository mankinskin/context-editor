#!/usr/bin/env node
// WSL2 -> Windows-native Playwright execution wrapper.
//
// Owns:
// - Read-only verification of isolated Windows-local Playwright tooling (no mid-test installs)
// - Linux-side loopback HTTP serving (`127.0.0.1` ephemeral) for probe & verified `dist/`
// - Linux-side `dist/.build-fingerprint.json` sidecar verification
// - Sanitized allowlisted env + `wslpath`/`WSLENV` path & artifact translation
// - Dedicated runner-owned temporary Windows browser profile directories
// - Bounded Windows process-tree & server cleanup on completion, SIGINT, or SIGTERM
//
// Exact CLI:
//   node apps/level-editor/e2e/wsl-win-runner.mjs --mode probe --script apps/level-editor/e2e/probe-hardware.mjs
//   node apps/level-editor/e2e/wsl-win-runner.mjs --mode test --app <econ-rts|level-editor> --script <repo-rel-leaf.mjs> -- <original leaf args...>

import { randomUUID } from 'node:crypto';
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  readBuildFingerprint,
  startLoopbackProbeServer,
  startServer,
  verifyBuildFingerprint,
} from './lib/harness.mjs';
import {
  buildAllowlistedWinEnv,
  checkWindowsTooling,
  getWinLocalAppData,
  getWinNodeExe,
  toLinuxPath,
  toWindowsPath,
} from './lib/win-tooling.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WORKSPACE_ROOT = path.resolve(__dirname, '../../..');
const STDIN_EOF_GRACE_MS = 1500;
const TASKKILL_TIMEOUT_MS = 1200;

function printUsage() {
  console.log(`Usage:
  node wsl-win-runner.mjs --mode probe --script apps/level-editor/e2e/probe-hardware.mjs
  node wsl-win-runner.mjs --mode test --app <econ-rts|level-editor> --script <repo-rel-leaf.mjs> -- <leaf args...>

Options:
  --mode <probe|test>     Execution mode
  --app <name>            Target app name under apps/ (required in --mode test)
  --script <rel-path>     Repo-relative .mjs script path to run under Windows Node
  --help, -h              Show this help message`);
}

export function parseArgs(argv, workspaceRoot = WORKSPACE_ROOT) {
  let mode = null;
  let app = null;
  let script = null;
  let help = false;
  let leafArgs = [];

  for (let i = 2; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--') {
      leafArgs = argv.slice(i + 1);
      break;
    }
    if (arg === '--help' || arg === '-h') {
      help = true;
    } else if (arg === '--mode' && argv[i + 1]) {
      mode = argv[++i];
    } else if (arg.startsWith('--mode=')) {
      mode = arg.slice('--mode='.length);
    } else if (arg === '--app' && argv[i + 1]) {
      app = argv[++i];
    } else if (arg.startsWith('--app=')) {
      app = arg.slice('--app='.length);
    } else if (arg === '--script' && argv[i + 1]) {
      script = argv[++i];
    } else if (arg.startsWith('--script=')) {
      script = arg.slice('--script='.length);
    } else {
      throw new Error(`INVALID_CLI: Unknown argument: ${arg} (use --help for usage)`);
    }
  }

  if (help) {
    return { help: true, mode, app, script, leafArgs };
  }

  if (mode !== 'probe' && mode !== 'test') {
    throw new Error(`INVALID_CLI: --mode must be "probe" or "test" (got ${JSON.stringify(mode)})`);
  }

  if (!script) {
    throw new Error('INVALID_CLI: --script <repo-rel-leaf.mjs> is required');
  }
  if (path.isAbsolute(script)) {
    throw new Error(`INVALID_CLI: --script must be repo-relative, got ${script}`);
  }
  const resolvedScript = path.resolve(workspaceRoot, script);
  if (
    !resolvedScript.startsWith(workspaceRoot + path.sep) ||
    !resolvedScript.endsWith('.mjs') ||
    !existsSync(resolvedScript)
  ) {
    throw new Error(`INVALID_CLI: --script does not resolve to an existing repo .mjs file: ${script}`);
  }

  if (mode === 'test') {
    if (!app || !/^[a-z0-9-]+$/.test(app)) {
      throw new Error(`INVALID_CLI: --app <econ-rts|level-editor> is required in --mode test`);
    }
    const appDir = path.resolve(workspaceRoot, 'apps', app);
    if (!existsSync(appDir)) {
      throw new Error(`INVALID_CLI: unknown --app "${app}" (missing ${appDir})`);
    }
  }

  return { help: false, mode, app, script, resolvedScript, leafArgs };
}

function hasOfflineLeafFlag(leafArgs) {
  return leafArgs.some((a) =>
    a === '--help' ||
    a === '-h' ||
    a === '--list' ||
    a === '-l' ||
    a === '--dry-run',
  );
}

function hasExplicitUrlFlag(leafArgs) {
  return leafArgs.some((a) => a === '--url' || a.startsWith('--url='));
}

function hasBuildFlag(leafArgs) {
  return leafArgs.includes('--build');
}

function readExactWinPid(pidFileFs) {
  if (!pidFileFs || !existsSync(pidFileFs)) return null;
  const raw = readFileSync(pidFileFs, 'utf8').trim();
  if (!/^\d+$/.test(raw)) return null;
  const pid = Number(raw);
  return Number.isSafeInteger(pid) && pid > 0 ? pid : null;
}

function killExactWinPidTree(pid) {
  if (!pid) return;
  spawnSync('taskkill.exe', ['/PID', String(pid), '/T', '/F'], {
    stdio: 'ignore',
    timeout: TASKKILL_TIMEOUT_MS,
  });
}

function createRunnerProfileDir(env = process.env) {
  const baseFs = env.CTX_E2E_PROFILE_BASE?.trim()
    ? path.resolve(env.CTX_E2E_PROFILE_BASE.trim())
    : path.join(toLinuxPath(getWinLocalAppData(env)), 'context-editor', 'profiles');
  mkdirSync(baseFs, { recursive: true });
  const dirFs = path.join(
    baseFs,
    `run-${process.pid}-${Date.now()}-${randomUUID().slice(0, 8)}`,
  );
  mkdirSync(dirFs, { recursive: true });
  return dirFs;
}

async function run() {
  let parsed;
  try {
    parsed = parseArgs(process.argv, WORKSPACE_ROOT);
  } catch (err) {
    process.stderr.write(`${err.message}\n`);
    process.exitCode = 2;
    return;
  }

  if (parsed.help) {
    printUsage();
    return;
  }

  const tooling = checkWindowsTooling({ workspaceRoot: WORKSPACE_ROOT });
  if (!tooling.ok) {
    process.stderr.write(`${tooling.formatted}\n`);
    process.exitCode = 3;
    return;
  }

  let server = null;
  let profileDirFs = null;
  let pidFileFs = null;
  let child = null;
  let childExited = false;
  let cleanupPromise = null;

  const cleanupResources = async ({ interruptChild = false } = {}) => {
    if (cleanupPromise) return cleanupPromise;
    cleanupPromise = (async () => {
      if (interruptChild && child && !childExited) {
        try {
          child.stdin?.end();
        } catch {}

        await new Promise((resolve) => {
          if (childExited) {
            resolve();
            return;
          }
          const timer = setTimeout(resolve, STDIN_EOF_GRACE_MS);
          child.once('exit', () => {
            clearTimeout(timer);
            resolve();
          });
        });

        if (!childExited) {
          const exactWinPid = readExactWinPid(pidFileFs);
          killExactWinPidTree(exactWinPid);
          try {
            child.kill('SIGKILL');
          } catch {}
          await new Promise((resolve) => {
            if (childExited) {
              resolve();
              return;
            }
            const timer = setTimeout(resolve, 300);
            child.once('exit', () => {
              clearTimeout(timer);
              resolve();
            });
          });
        }
      }

      if (server) {
        const s = server;
        server = null;
        await s.close().catch(() => {});
      }

      if (profileDirFs) {
        const dir = profileDirFs;
        profileDirFs = null;
        try {
          rmSync(dir, { recursive: true, force: true });
        } catch {}
      }
    })();
    return cleanupPromise;
  };

  let signalHandled = false;
  const handleSignal = (sig, exitCode) => {
    if (signalHandled) return;
    signalHandled = true;
    cleanupResources({ interruptChild: true }).finally(() => {
      process.exit(exitCode);
    });
  };
  process.once('SIGINT', () => handleSignal('SIGINT', 130));
  process.once('SIGTERM', () => handleSignal('SIGTERM', 143));

  try {
    let winLeafArgs = [...parsed.leafArgs];
    let forwardedExpectedFp = process.env.CTX_EXPECTED_BUILD_FINGERPRINT || null;

    if (parsed.mode === 'probe') {
      server = await startLoopbackProbeServer();
      winLeafArgs.push('--probe-url', server.url);
    } else if (parsed.mode === 'test') {
      const offline = hasOfflineLeafFlag(winLeafArgs);
      if (!offline && !hasExplicitUrlFlag(winLeafArgs)) {
        const appDir = path.join(WORKSPACE_ROOT, 'apps', parsed.app);
        const distDir = path.join(appDir, 'dist');
        const buildFlag = hasBuildFlag(winLeafArgs);
        if (!buildFlag && !existsSync(path.join(distDir, 'index.html'))) {
          throw new Error(
            `STALE_FINGERPRINT: prebuilt ${path.join(distDir, 'index.html')} missing`,
          );
        }
        const meta = verifyBuildFingerprint(distDir, forwardedExpectedFp);
        if (!forwardedExpectedFp && meta?.build_fingerprint) {
          forwardedExpectedFp = meta.build_fingerprint;
        }
        server = await startServer({
          appDir,
          build: buildFlag,
          expectedFingerprint: forwardedExpectedFp,
        });
        // Strip --build on Windows side since Linux already verified/built dist/
        winLeafArgs = winLeafArgs.filter((a) => a !== '--build');
        winLeafArgs.push('--url', server.url);
      }
    }

    profileDirFs = createRunnerProfileDir(process.env);
    pidFileFs = path.join(profileDirFs, 'win-runner.pid');

    const { env: winEnv } = buildAllowlistedWinEnv(process.env, {
      TEMP: profileDirFs,
      TMP: profileDirFs,
      CTX_E2E_PROFILE_ROOT: profileDirFs,
      CTX_WIN_PID_FILE: pidFileFs,
      ...(forwardedExpectedFp
        ? { CTX_EXPECTED_BUILD_FINGERPRINT: forwardedExpectedFp }
        : {}),
    });

    const winScriptPath = toWindowsPath(parsed.resolvedScript);
    const winNode = getWinNodeExe(process.env);

    child = spawn(winNode, [winScriptPath, ...winLeafArgs], {
      cwd: WORKSPACE_ROOT,
      env: winEnv,
      stdio: ['pipe', 'pipe', 'pipe'],
      detached: true,
    });

    child.stdout.on('data', (chunk) => process.stdout.write(chunk));
    child.stderr.on('data', (chunk) => process.stderr.write(chunk));

    const exitResult = await new Promise((resolve, reject) => {
      child.once('error', (err) => {
        childExited = true;
        reject(err);
      });
      child.once('exit', (code, signal) => {
        childExited = true;
        resolve({ code, signal });
      });
    });

    if (!signalHandled) {
      if (exitResult.code !== null) {
        process.exitCode = exitResult.code;
      } else {
        process.exitCode = 1;
      }
    }
  } catch (err) {
    const msg = String(err?.message ?? err);
    process.stderr.write(`${msg}\n`);
    if (msg.includes('STALE_FINGERPRINT:')) {
      process.exitCode = 4;
    } else if (
      msg.includes('WIN_TOOLING_REQUIRED') ||
      msg.includes('LOOPBACK_UNREACHABLE') ||
      msg.includes('HARDWARE_GPU_REQUIRED')
    ) {
      process.exitCode = 3;
    } else if (msg.includes('INVALID_CLI:')) {
      process.exitCode = 2;
    } else {
      process.exitCode = 1;
    }
  } finally {
    if (!signalHandled) {
      await cleanupResources({ interruptChild: false });
    }
  }
}

const isMain =
  process.argv[1] &&
  path.resolve(process.argv[1]) === path.resolve(fileURLToPath(import.meta.url));
if (isMain) {
  run();
}
