// Hardware WebGPU adapter enforcement policy & pure classification helpers.
//
// Shared ES module used by:
// - `crates/ui-shell` on `wasm32` via `#[wasm_bindgen(module = "/src/gpu-policy.mjs")]`
// - Browser E2E harnesses (Node / Playwright) for consistent GPU classification.
//
// Pure classification helpers have zero DOM/window side effects when imported.

export const HARDWARE_GPU_REQUIRED_MARKER = 'HARDWARE_GPU_REQUIRED';

const GUARD_SYMBOL = Symbol.for('context_editor.webgpu_hardware_guard');
const DEVICE_GUARD_SYMBOL = Symbol.for('context_editor.webgpu_device_guard');

const SOFTWARE_SUBSTRINGS = [
  'llvmpipe',
  'lavapipe',
  'softpipe',
  'swrast',
  'swiftshader',
  'basic render driver',
  'microsoft basic render',
  'software rasterizer',
  'software renderer',
  'software adapter',
  'mesa offscreen',
  'osmesa',
  'null adapter',
  'dummy adapter',
];

const SOFTWARE_WORD_RE = /\b(warp|cpu|noop|software|emulated|emulator)\b/i;

const GENERIC_UNKNOWN_TOKENS = new Set([
  '',
  'unknown',
  'unavailable',
  'none',
  'n/a',
  'na',
  'generic',
  'default',
  'anonymous',
  'redacted',
  'hidden',
]);

// Vendors that commonly wrap both hardware and software adapters (e.g. Google SwiftShader,
// Microsoft Basic Render Driver / WARP, Mesa llvmpipe/lavapipe). Without positive hardware
// GPU evidence in architecture/device/description, fail closed.
const AMBIGUOUS_SOFTWARE_VENDORS = new Set([
  'google',
  'microsoft',
  '0x1414',
  '5140',
  'mesa',
]);

const KNOWN_HARDWARE_EVIDENCE_RE =
  /\b(nvidia|geforce|rtx|gtx|quadro|tesla|blackwell|ada|ampere|turing|pascal|volta|hopper|amd|ati|radeon|rdna|cdna|vega|polaris|navi|intel|arc|uhd|iris|xe|alchemist|battlemage|apple|metal|m1|m2|m3|m4|qualcomm|adreno|arm|mali|immortalis|imagination|powervr|broadcom|samsung|xclipse)\b/i;

function normalizeField(value) {
  return typeof value === 'string' ? value.trim() : '';
}

export function findSoftwareGpuIndicator(fields) {
  for (const raw of fields) {
    const text = normalizeField(raw);
    if (!text) continue;
    const lower = text.toLowerCase();
    for (const needle of SOFTWARE_SUBSTRINGS) {
      if (lower.includes(needle)) {
        return needle;
      }
    }
    const wordMatch = lower.match(SOFTWARE_WORD_RE);
    if (wordMatch) {
      return wordMatch[1];
    }
  }
  return null;
}

export function formatHardwareGpuError(reason) {
  return `${HARDWARE_GPU_REQUIRED_MARKER}: ${reason}`;
}

/**
 * Pure fail-closed classification of a WebGPU `GPUAdapter` and its `GPUAdapterInfo`.
 *
 * @param {object | null | undefined} adapter
 * @param {object | null | undefined} [adapterInfo]
 * @param {object | null | undefined} [requestOptions]
 * @returns {{ allowed: boolean, marker: string, reason: string, summary: object | null }}
 */
export function classifyWebGpuAdapter(adapter, adapterInfo = undefined, requestOptions = undefined) {
  if (requestOptions && requestOptions.forceFallbackAdapter === true) {
    return {
      allowed: false,
      marker: HARDWARE_GPU_REQUIRED_MARKER,
      reason: 'Forced fallback/software WebGPU adapter requested (forceFallbackAdapter=true).',
      summary: null,
    };
  }

  if (!adapter || typeof adapter !== 'object') {
    return {
      allowed: false,
      marker: HARDWARE_GPU_REQUIRED_MARKER,
      reason: 'No WebGPU adapter available from navigator.gpu.requestAdapter().',
      summary: null,
    };
  }

  if (adapter.isFallbackAdapter === true) {
    return {
      allowed: false,
      marker: HARDWARE_GPU_REQUIRED_MARKER,
      reason: 'WebGPU adapter reports adapter.isFallbackAdapter=true (software fallback).',
      summary: null,
    };
  }
  if (adapter.isFallbackAdapter !== undefined && typeof adapter.isFallbackAdapter !== 'boolean') {
    return {
      allowed: false,
      marker: HARDWARE_GPU_REQUIRED_MARKER,
      reason: 'WebGPU adapter.isFallbackAdapter has ambiguous non-boolean type; failing closed.',
      summary: null,
    };
  }

  const info = adapterInfo !== undefined ? adapterInfo : adapter.info;
  if (!info || typeof info !== 'object') {
    return {
      allowed: false,
      marker: HARDWARE_GPU_REQUIRED_MARKER,
      reason: 'WebGPU adapter metadata (adapter.info) is absent; cannot verify hardware GPU.',
      summary: null,
    };
  }

  if (info.isFallbackAdapter === true) {
    return {
      allowed: false,
      marker: HARDWARE_GPU_REQUIRED_MARKER,
      reason: 'WebGPU adapter reports adapter.info.isFallbackAdapter=true (software fallback).',
      summary: null,
    };
  }
  if (info.isFallbackAdapter !== undefined && typeof info.isFallbackAdapter !== 'boolean') {
    return {
      allowed: false,
      marker: HARDWARE_GPU_REQUIRED_MARKER,
      reason: 'WebGPU adapter.info.isFallbackAdapter has ambiguous non-boolean type; failing closed.',
      summary: null,
    };
  }

  const vendor = normalizeField(info.vendor);
  const architecture = normalizeField(info.architecture);
  const device = normalizeField(info.device);
  const description = normalizeField(info.description);
  const summary = {
    vendor,
    architecture,
    device,
    description,
    isFallbackAdapter: Boolean(info.isFallbackAdapter ?? adapter.isFallbackAdapter ?? false),
  };

  const swMatch = findSoftwareGpuIndicator([vendor, architecture, device, description]);
  if (swMatch) {
    return {
      allowed: false,
      marker: HARDWARE_GPU_REQUIRED_MARKER,
      reason: `Software/CPU WebGPU adapter rejected (matched "${swMatch}" in adapter metadata: vendor="${vendor}", architecture="${architecture}", device="${device}", description="${description}").`,
      summary,
    };
  }

  const informative = [vendor, architecture, device, description].filter(
    (v) => !GENERIC_UNKNOWN_TOKENS.has(v.toLowerCase()),
  );
  if (informative.length === 0) {
    return {
      allowed: false,
      marker: HARDWARE_GPU_REQUIRED_MARKER,
      reason: 'WebGPU adapter metadata is empty or ambiguous; failing closed without hardware GPU evidence.',
      summary,
    };
  }

  const vendorLower = vendor.toLowerCase();
  if (AMBIGUOUS_SOFTWARE_VENDORS.has(vendorLower)) {
    const hardwareEvidence = [architecture, device, description].some((field) =>
      KNOWN_HARDWARE_EVIDENCE_RE.test(field),
    );
    if (!hardwareEvidence) {
      return {
        allowed: false,
        marker: HARDWARE_GPU_REQUIRED_MARKER,
        reason: `Ambiguous WebGPU adapter vendor "${vendor}" lacks hardware GPU evidence (architecture="${architecture}", device="${device}", description="${description}").`,
        summary,
      };
    }
  }

  return {
    allowed: true,
    marker: HARDWARE_GPU_REQUIRED_MARKER,
    reason: 'Hardware WebGPU adapter accepted.',
    summary,
  };
}

/**
 * Evaluate a `GPUAdapter` asynchronously, reading `adapter.info` or falling back to
 * `await adapter.requestAdapterInfo()` on older browsers.
 */
export async function evaluateWebGpuAdapter(adapter, requestOptions = undefined) {
  if (requestOptions && requestOptions.forceFallbackAdapter === true) {
    return classifyWebGpuAdapter(adapter, null, requestOptions);
  }
  if (!adapter || typeof adapter !== 'object') {
    return classifyWebGpuAdapter(adapter, null, requestOptions);
  }
  let info = adapter.info;
  if ((!info || typeof info !== 'object') && typeof adapter.requestAdapterInfo === 'function') {
    try {
      info = await adapter.requestAdapterInfo();
    } catch {
      info = null;
    }
  }
  return classifyWebGpuAdapter(adapter, info, requestOptions);
}

export function reportHardwareGpuFailure(targetGlobal, message, verdict = null) {
  try {
    targetGlobal?.console?.error?.(message);
  } catch {}

  try {
    if (targetGlobal) {
      targetGlobal.__ctxGpuPolicy = {
        status: 'rejected',
        marker: HARDWARE_GPU_REQUIRED_MARKER,
        message,
        summary: verdict?.summary ?? null,
      };
    }
  } catch {}

  const doc = targetGlobal?.document;
  if (!doc) return;

  const renderBanner = () => {
    try {
      if (doc.body?.dataset) {
        doc.body.dataset.gpuPolicyError = HARDWARE_GPU_REQUIRED_MARKER;
        doc.body.dataset.gpuPolicyMessage = message;
      } else if (doc.documentElement?.dataset) {
        doc.documentElement.dataset.gpuPolicyError = HARDWARE_GPU_REQUIRED_MARKER;
      }

      const mountTarget = doc.body || doc.documentElement;
      if (!mountTarget) return;

      let banner = doc.getElementById('hardware-gpu-required-banner');
      if (!banner) {
        banner = doc.createElement('div');
        banner.id = 'hardware-gpu-required-banner';
        banner.setAttribute('role', 'alert');
        banner.setAttribute('data-marker', HARDWARE_GPU_REQUIRED_MARKER);
        banner.style.cssText = [
          'position:fixed',
          'inset:16px 16px auto 16px',
          'max-width:720px',
          'margin:0 auto',
          'z-index:99999',
          'padding:16px 20px',
          'border-radius:10px',
          'border:1px solid #f87171',
          'background:rgba(24,10,14,0.96)',
          'color:#fee2e2',
          'font-family:Inter,system-ui,-apple-system,sans-serif',
          'font-size:14px',
          'line-height:1.45',
          'box-shadow:0 16px 40px rgba(0,0,0,0.6)',
          'pointer-events:auto',
        ].join(';');
        mountTarget.appendChild(banner);
      }

      banner.textContent = '';

      const header = doc.createElement('div');
      header.style.cssText = 'display:flex;align-items:center;gap:8px;margin-bottom:6px;font-weight:700;font-size:15px;color:#fecaca';
      header.textContent = `Hardware GPU Required (${HARDWARE_GPU_REQUIRED_MARKER})`;
      banner.appendChild(header);

      const detail = doc.createElement('div');
      detail.style.cssText = 'font-family:ui-monospace,SFMono-Regular,Menlo,monospace;font-size:12px;color:#fca5a5;margin-bottom:8px;word-break:break-word';
      detail.textContent = message;
      banner.appendChild(detail);

      const hint = doc.createElement('div');
      hint.style.cssText = 'font-size:12px;color:#e2e8f0';
      hint.textContent = 'Software/CPU WebGPU fallbacks are disabled. Enable hardware WebGPU acceleration or launch on a supported GPU driver.';
      banner.appendChild(hint);
    } catch {}
  };

  if (doc.body || doc.documentElement) {
    renderBanner();
  } else if (typeof doc.addEventListener === 'function') {
    doc.addEventListener('DOMContentLoaded', renderBanner, { once: true });
  }
}

function wrapAdapterRequestDevice(targetGlobal, adapter, verdict) {
  if (!adapter || typeof adapter !== 'object') {
    return null;
  }
  if (adapter[DEVICE_GUARD_SYMBOL]) {
    return adapter;
  }
  if (typeof adapter.requestDevice !== 'function') {
    return null;
  }

  const origRequestDevice = adapter.requestDevice;
  const guardedRequestDevice = async function requestDevice(descriptor) {
    let device;
    try {
      device = await origRequestDevice.call(this || adapter, descriptor);
    } catch (err) {
      const msg = formatHardwareGpuError(
        `WebGPU adapter.requestDevice() failed: ${err?.message ?? String(err)}`,
      );
      reportHardwareGpuFailure(targetGlobal, msg, verdict);
      throw new Error(msg);
    }
    if (!device || typeof device !== 'object') {
      const msg = formatHardwareGpuError('WebGPU adapter.requestDevice() returned no GPUDevice.');
      reportHardwareGpuFailure(targetGlobal, msg, verdict);
      throw new Error(msg);
    }
    return device;
  };

  let wrapped = false;
  try {
    Object.defineProperty(adapter, 'requestDevice', {
      value: guardedRequestDevice,
      configurable: true,
      writable: true,
    });
    wrapped = true;
  } catch {
    try {
      adapter.requestDevice = guardedRequestDevice;
      wrapped = adapter.requestDevice === guardedRequestDevice;
    } catch {}
  }

  if (!wrapped) {
    return null;
  }

  try {
    Object.defineProperty(adapter, DEVICE_GUARD_SYMBOL, {
      value: true,
      configurable: true,
    });
  } catch {
    adapter[DEVICE_GUARD_SYMBOL] = true;
  }

  return adapter;
}

/**
 * Install a tightly scoped guard on `navigator.gpu.requestAdapter` and the
 * returned `GPUAdapter` instance's `requestDevice` so missing/rejected/software/
 * ambiguous adapters and failed device creation fail visibly before any frame
 * is rendered, without mutating global WebGPU prototypes.
 */
export function installWebGpuHardwareGuard(targetGlobal = globalThis) {
  const gpu = targetGlobal?.navigator?.gpu;
  if (!gpu || typeof gpu.requestAdapter !== 'function') {
    const msg = formatHardwareGpuError(
      'WebGPU (navigator.gpu.requestAdapter) is unavailable in this browser. A hardware WebGPU GPU is required.',
    );
    reportHardwareGpuFailure(targetGlobal, msg, null);
    return { ok: false, installed: false, error: msg };
  }

  if (gpu[GUARD_SYMBOL]) {
    return { ok: true, installed: true, alreadyInstalled: true };
  }

  const origRequestAdapter = gpu.requestAdapter;
  const guardedRequestAdapter = async function requestAdapter(requestOptions) {
    if (requestOptions && requestOptions.forceFallbackAdapter === true) {
      const msg = formatHardwareGpuError(
        'Forced fallback/software WebGPU adapter requested (forceFallbackAdapter=true).',
      );
      reportHardwareGpuFailure(targetGlobal, msg, null);
      throw new Error(msg);
    }

    let adapter;
    try {
      adapter = await origRequestAdapter.call(this || gpu, requestOptions);
    } catch (err) {
      const msg = formatHardwareGpuError(
        `navigator.gpu.requestAdapter() failed: ${err?.message ?? String(err)}`,
      );
      reportHardwareGpuFailure(targetGlobal, msg, null);
      throw new Error(msg);
    }

    const verdict = await evaluateWebGpuAdapter(adapter, requestOptions);
    if (!verdict.allowed) {
      const msg = formatHardwareGpuError(verdict.reason);
      reportHardwareGpuFailure(targetGlobal, msg, verdict);
      throw new Error(msg);
    }

    const guardedAdapter = wrapAdapterRequestDevice(targetGlobal, adapter, verdict);
    if (!guardedAdapter) {
      const msg = formatHardwareGpuError(
        'WebGPU adapter lacks a guardable requestDevice() method; failing closed.',
      );
      reportHardwareGpuFailure(targetGlobal, msg, verdict);
      throw new Error(msg);
    }

    try {
      targetGlobal.__ctxGpuPolicy = {
        status: 'accepted',
        marker: HARDWARE_GPU_REQUIRED_MARKER,
        summary: verdict.summary,
      };
    } catch {}

    return guardedAdapter;
  };

  let installed = false;
  try {
    Object.defineProperty(gpu, 'requestAdapter', {
      value: guardedRequestAdapter,
      configurable: true,
      writable: true,
    });
    installed = true;
  } catch {
    try {
      gpu.requestAdapter = guardedRequestAdapter;
      installed = gpu.requestAdapter === guardedRequestAdapter;
    } catch {}
  }

  if (!installed) {
    const msg = formatHardwareGpuError(
      'Unable to install WebGPU requestAdapter hardware GPU policy guard.',
    );
    reportHardwareGpuFailure(targetGlobal, msg, null);
    return { ok: false, installed: false, error: msg };
  }

  try {
    Object.defineProperty(gpu, GUARD_SYMBOL, {
      value: true,
      configurable: true,
    });
  } catch {
    gpu[GUARD_SYMBOL] = true;
  }

  return { ok: true, installed: true, alreadyInstalled: false };
}

export function installWebGpuHardwareGuardOrThrow() {
  const res = installWebGpuHardwareGuard(globalThis);
  if (!res.ok) {
    throw new Error(res.error);
  }
}

export function getWebGpuGuardStatus() {
  return globalThis?.__ctxGpuPolicy?.status ?? '';
}
