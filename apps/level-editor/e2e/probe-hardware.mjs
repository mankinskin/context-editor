#!/usr/bin/env node
// Cheap single-browser WebGPU hardware preflight probe for xtask & standalone E2E.
//
// Usable before WASM build / dist/ and with zero external network access.
// Probes the same Playwright Chromium launch configuration inside a secure
// loopback HTTP context (`http://127.0.0.1:<port>/`) using the shared
// `crates/ui-shell/src/gpu-policy.mjs` classifier & guard plus device creation.
//
// Success: stdout is strictly one JSON object, exit 0.
// Failure: stderr includes `HARDWARE_GPU_REQUIRED: ...`, stdout empty, exit 3.

import os from 'node:os';
import {
  HARDWARE_GPU_REQUIRED_MARKER,
  LOOPBACK_UNREACHABLE_MARKER,
  WIN_TOOLING_REQUIRED_MARKER,
  ensureXvfb,
  formatHardwareGpuError,
  getBrowserLaunchOptions,
  isAllowedLoopbackOrLocalUrl,
  launchBrowser,
  probeBrowserHardwareGpu,
} from './lib/harness.mjs';
import {
  DEFAULT_WORKSPACE_ROOT,
  getWindowsPlaywrightMetadata,
  verifyLoopbackReachable,
} from './lib/win-tooling.mjs';

function printUsage() {
  console.log(`Usage: node probe-hardware.mjs [--help] [--probe-url <loopback-url>]

Probes Playwright Chromium WebGPU hardware availability in a secure loopback
context using the shared gpu-policy.mjs classifier and adapter.requestDevice().
Emits one JSON object to stdout on success (exit 0) or HARDWARE_GPU_REQUIRED
to stderr on failure (exit 3).`);
}

function parseArgs(argv) {
  let help = false;
  let probeUrl = null;
  for (let i = 2; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--help' || arg === '-h') {
      help = true;
    } else if (arg === '--probe-url' && argv[i + 1]) {
      probeUrl = argv[++i];
    } else if (arg.startsWith('--probe-url=')) {
      probeUrl = arg.slice('--probe-url='.length);
    } else {
      throw new Error(`INVALID_CLI: Unknown argument: ${arg} (use --help for usage)`);
    }
  }
  if (probeUrl !== null && !isAllowedLoopbackOrLocalUrl(probeUrl)) {
    throw new Error(`INVALID_CLI: --probe-url must be a loopback HTTP(S) URL, got: ${probeUrl}`);
  }
  return { help, probeUrl };
}

function failUnavailable(message) {
  const raw = String(message || 'Hardware WebGPU probe failed.');
  const formatted =
    raw.includes(WIN_TOOLING_REQUIRED_MARKER) ||
    raw.includes(LOOPBACK_UNREACHABLE_MARKER) ||
    raw.includes(HARDWARE_GPU_REQUIRED_MARKER)
      ? raw
      : formatHardwareGpuError(raw);
  process.stderr.write(`${formatted}\n`);
  process.exitCode = 3;
}

async function main() {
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

  ensureXvfb();

  const launchOpts = getBrowserLaunchOptions();
  let browser;
  const cleanup = async () => {
    if (browser) {
      const b = browser;
      browser = null;
      await b.close().catch(() => {});
    }
  };
  process.once('SIGINT', () => {
    cleanup().finally(() => process.exit(130));
  });
  process.once('SIGTERM', () => {
    cleanup().finally(() => process.exit(143));
  });

  try {
    let winPlaywrightMeta = null;
    if (process.platform === 'win32') {
      try {
        winPlaywrightMeta = getWindowsPlaywrightMetadata({
          workspaceRoot: DEFAULT_WORKSPACE_ROOT,
        });
      } catch (err) {
        failUnavailable(err?.message ?? String(err));
        return;
      }
    }

    if (parsed.probeUrl) {
      try {
        await verifyLoopbackReachable(parsed.probeUrl);
      } catch (err) {
        failUnavailable(err?.message ?? String(err));
        return;
      }
    }

    try {
      browser = await launchBrowser();
    } catch (err) {
      const raw = err?.message ?? String(err);
      if (raw.includes(WIN_TOOLING_REQUIRED_MARKER)) {
        failUnavailable(raw);
      } else {
        failUnavailable(`Chromium launch failed: ${raw}`);
      }
      return;
    }

    const probeResult = await probeBrowserHardwareGpu(browser, {
      force: true,
      probeUrl: parsed.probeUrl || undefined,
    });
    const report = {
      schemaVersion: 1,
      status: 'ok',
      marker: HARDWARE_GPU_REQUIRED_MARKER,
      gpu: probeResult.gpu,
      browser: {
        name: 'chromium',
        channel: launchOpts.channel,
        version: browser.version(),
      },
      platform: {
        os: process.platform,
        arch: process.arch,
        release: os.release(),
        xvfb: process.platform === 'win32' ? false : Boolean(process.env.E2E_UNDER_XVFB),
      },
      node: {
        version: process.version,
      },
      launchOptions: {
        headless: launchOpts.headless,
        channel: launchOpts.channel,
        args: launchOpts.args,
        ignoreDefaultArgs: launchOpts.ignoreDefaultArgs,
      },
    };
    if (process.platform === 'win32') {
      report.backend = 'windows';
      report.playwright = winPlaywrightMeta;
    }
    process.stdout.write(`${JSON.stringify(report)}\n`);
  } catch (err) {
    failUnavailable(err?.message ?? String(err));
  } finally {
    await cleanup();
  }
}

main().catch((err) => {
  failUnavailable(err?.message ?? String(err));
});
