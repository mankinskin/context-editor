#!/usr/bin/env node
// W1 boot, runtime build_fingerprint parity, and zero-error check for apps/econ-rts.
//
// Replaces the inline ESM string previously embedded in tools/xtask/src/workspace_dag.rs.
//
// Usage:
//   node apps/econ-rts/e2e/verify-boot.mjs                  # serves prebuilt dist/ locally
//   node apps/econ-rts/e2e/verify-boot.mjs --url <url>      # attaches to Linux-served loopback URL
//   node apps/econ-rts/e2e/verify-boot.mjs --build          # runs `trunk build` before serving

import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  HARDWARE_GPU_REQUIRED_MARKER,
  LOOPBACK_UNREACHABLE_MARKER,
  WIN_TOOLING_REQUIRED_MARKER,
  ensureXvfb,
  launchBrowser,
  startServer,
  verifyBuildFingerprint,
  withQueryParams,
  withWarmContext,
} from '../../level-editor/e2e/lib/harness.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const APP_DIR = path.resolve(__dirname, '..');
const VIEWPORT = { width: 1280, height: 720 };

function printUsage() {
  console.log(`Usage: node verify-boot.mjs [--url <url>] [--build] [--help]

Verifies econ-rts WASM/WebGPU boot, runtime build_fingerprint parity, and zero console/page errors.`);
}

function parseArgs(argv) {
  let url = null;
  let build = false;
  let help = false;
  for (let i = 2; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--help' || arg === '-h') {
      help = true;
    } else if (arg === '--build') {
      build = true;
    } else if (arg === '--url' && argv[i + 1]) {
      url = argv[++i];
    } else if (arg.startsWith('--url=')) {
      url = arg.slice('--url='.length);
    } else {
      throw new Error(`INVALID_CLI: Unknown argument: ${arg} (use --help for usage)`);
    }
  }
  return { url, build, help };
}

async function main() {
  const args = parseArgs(process.argv);
  if (args.help) {
    printUsage();
    return;
  }

  ensureXvfb();

  const expected = process.env.CTX_EXPECTED_BUILD_FINGERPRINT || null;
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
    server = await startServer({
      appDir: APP_DIR,
      url: args.url,
      build: args.build,
      expectedFingerprint: expected,
    });
    const targetUrl = withQueryParams(server.url, { e2e: '1' });

    browser = await launchBrowser();
    await withWarmContext(browser, VIEWPORT, async (page) => {
      const errors = [];
      page.on('pageerror', (e) => errors.push(e.message));
      page.on('console', (m) => {
        if (m.type() === 'error' && !/\.well-known\/trunk\/ws|favicon\.ico/i.test(m.text())) {
          errors.push(m.text());
        }
      });

      await page.goto(targetUrl, { waitUntil: 'load', timeout: 30_000 });
      await page.locator('#bevy-canvas').waitFor({ state: 'visible', timeout: 30_000 });
      await page.waitForFunction(
        () => Boolean(window.__econRtsE2E?.readSnapshot?.()?.build_fingerprint),
        null,
        { timeout: 15_000 },
      );
      const snap = await page.evaluate(() => window.__econRtsE2E.readSnapshot());
      verifyBuildFingerprint(
        path.join(APP_DIR, 'dist'),
        expected,
        snap.build_fingerprint,
        { checkSidecar: !args.url },
      );
      if (errors.length > 0) {
        throw new Error(`Console/page errors: ${errors.join('; ')}`);
      }
      console.log(`BOOT_OK fingerprint=${snap.build_fingerprint}`);
    });
  } finally {
    await cleanup();
  }
}

main().catch((err) => {
  const msg = String(err?.message ?? err);
  console.error(`[econ-rts-boot] FAIL: ${msg}`);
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
