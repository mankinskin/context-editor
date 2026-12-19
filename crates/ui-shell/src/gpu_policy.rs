//! Hardware GPU adapter enforcement policy for all `ui-shell` rendering hosts.
//!
//! - **Native:** Enforces on the actual `RenderAdapter`, `RenderDevice`, and
//!   `RenderAdapterInfo` during `Plugin::finish` (and `PreStartup` fallback) before
//!   any frame is rendered. Rejects missing adapter/device, `DeviceType::Cpu`,
//!   `Backend::Noop`, software/WARP adapter names, `Other`/`VirtualGpu` with no
//!   hardware evidence, and forced fallback (`WGPU_FORCE_FALLBACK_ADAPTER`).
//!   Accepts discrete/integrated hardware GPUs including real D3D12 Dozen (`dzn`).
//! - **Web (`wasm32`):** Installs a tightly scoped `navigator.gpu.requestAdapter`
//!   guard from `gpu-policy.mjs` *before* Bevy initializes `wgpu`, enforcing the
//!   policy on the actual JS `GPUAdapter` returned to Bevy (because `wgpu 27`
//!   returns empty `AdapterInfo` on `BrowserWebGpu`), and verifies in
//!   `Plugin::finish` that the guard accepted the adapter and `RenderDevice` /
//!   `RenderAdapter` exist.

use bevy::prelude::*;
use bevy::render::renderer::{
    RenderAdapter,
    RenderAdapterInfo,
    RenderDevice,
};

/// Stable machine-readable marker included in all GPU policy rejection errors.
pub const HARDWARE_GPU_REQUIRED_MARKER: &str = "HARDWARE_GPU_REQUIRED";

const SOFTWARE_SUBSTRINGS: &[&str] = &[
    "llvmpipe",
    "lavapipe",
    "softpipe",
    "swrast",
    "swiftshader",
    "basic render driver",
    "microsoft basic render",
    "software rasterizer",
    "software renderer",
    "software adapter",
    "mesa offscreen",
    "osmesa",
    "null adapter",
    "dummy adapter",
];

const SOFTWARE_WORDS: &[&str] = &[
    "warp",
    "cpu",
    "noop",
    "software",
    "emulated",
    "emulator",
];

const GENERIC_UNKNOWN_TOKENS: &[&str] = &[
    "",
    "unknown",
    "unavailable",
    "none",
    "n/a",
    "na",
    "generic",
    "default",
    "anonymous",
    "redacted",
    "hidden",
];

const HARDWARE_EVIDENCE_WORDS: &[&str] = &[
    "nvidia",
    "geforce",
    "rtx",
    "gtx",
    "quadro",
    "tesla",
    "amd",
    "ati",
    "radeon",
    "intel",
    "arc",
    "uhd",
    "iris",
    "apple",
    "qualcomm",
    "adreno",
    "arm",
    "mali",
    "immortalis",
    "imagination",
    "powervr",
    "broadcom",
    "samsung",
];

/// Common hardware PCI vendor IDs used as supporting evidence when `DeviceType`
/// is `Other` or `VirtualGpu` (e.g. paravirtualized/wrapped hardware adapters).
const HARDWARE_PCI_VENDORS: &[u32] = &[
    0x10de, // NVIDIA
    0x1002, // AMD
    0x1022, // AMD
    0x8086, // Intel
    0x106b, // Apple
    0x5143, // Qualcomm
    0x13b5, // ARM
    0x1010, // Imagination
    0x14e4, // Broadcom
    0x144d, // Samsung
];

/// Marker resource inserted once the hardware GPU policy has verified the host.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct HardwareGpuVerified {
    pub adapter_name: String,
    pub device_type: wgpu::DeviceType,
    pub backend: wgpu::Backend,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HardwareGpuAcceptance {
    pub adapter_name: String,
    pub device_type: wgpu::DeviceType,
    pub backend: wgpu::Backend,
    pub vendor: u32,
    pub device: u32,
    pub driver: String,
    pub driver_info: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HardwareGpuRejection {
    pub reason: String,
}

impl std::fmt::Display for HardwareGpuRejection {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for HardwareGpuRejection {}

fn rejection(detail: impl Into<String>) -> HardwareGpuRejection {
    HardwareGpuRejection {
        reason: format!("{HARDWARE_GPU_REQUIRED_MARKER}: {}", detail.into()),
    }
}

/// Returns `true` when `WGPU_FORCE_FALLBACK_ADAPTER` value enables fallback mode
/// (matching Bevy's `!(v.is_empty() || v == "0" || v == "false")` check).
pub fn is_forced_fallback_value(raw: &str) -> bool {
    let trimmed = raw.trim().to_ascii_lowercase();
    !(trimmed.is_empty() || trimmed == "0" || trimmed == "false")
}

/// Returns `true` if `WGPU_FORCE_FALLBACK_ADAPTER` is set to a truthy value.
pub fn is_forced_fallback_env() -> bool {
    std::env::var("WGPU_FORCE_FALLBACK_ADAPTER")
        .ok()
        .is_some_and(|v| is_forced_fallback_value(&v))
}

/// Fail-fast preflight check for native `launch_app` before window/renderer creation.
pub fn enforce_native_preflight_env() -> Result<(), HardwareGpuRejection> {
    if is_forced_fallback_env() {
        return Err(rejection(
            "Forced software/fallback GPU adapter is prohibited (WGPU_FORCE_FALLBACK_ADAPTER is set).",
        ));
    }
    Ok(())
}

fn find_software_indicator(fields: &[&str]) -> Option<&'static str> {
    for raw in fields {
        let lower = raw.trim().to_ascii_lowercase();
        if lower.is_empty() {
            continue;
        }
        for &needle in SOFTWARE_SUBSTRINGS {
            if lower.contains(needle) {
                return Some(needle);
            }
        }
        for token in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
            if token.is_empty() {
                continue;
            }
            for &word in SOFTWARE_WORDS {
                if token == word {
                    return Some(word);
                }
            }
        }
    }
    None
}

fn is_generic_unknown(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    GENERIC_UNKNOWN_TOKENS.contains(&lower.as_str())
}

fn has_hardware_evidence(info: &wgpu::AdapterInfo) -> bool {
    if HARDWARE_PCI_VENDORS.contains(&info.vendor) && !is_generic_unknown(&info.name) {
        return true;
    }
    for raw in [info.name.as_str(), info.driver.as_str(), info.driver_info.as_str()] {
        let lower = raw.trim().to_ascii_lowercase();
        for token in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
            if HARDWARE_EVIDENCE_WORDS.contains(&token) {
                return true;
            }
        }
    }
    false
}

/// Pure native adapter classification against the hardware-only GPU policy.
pub fn validate_native_adapter_info(
    info: &wgpu::AdapterInfo,
    forced_fallback: bool,
) -> Result<HardwareGpuAcceptance, HardwareGpuRejection> {
    if forced_fallback {
        return Err(rejection(
            "Forced software/fallback GPU adapter is prohibited (WGPU_FORCE_FALLBACK_ADAPTER).",
        ));
    }

    if info.backend == wgpu::Backend::Noop {
        return Err(rejection(format!(
            "Noop backend adapter '{}' is not a hardware GPU.",
            info.name
        )));
    }

    if let Some(indicator) = find_software_indicator(&[
        &info.name,
        &info.driver,
        &info.driver_info,
    ]) {
        return Err(rejection(format!(
            "Software/CPU adapter rejected (matched '{indicator}'): name='{}', driver='{}', driver_info='{}', type={:?}, backend={:?}.",
            info.name, info.driver, info.driver_info, info.device_type, info.backend
        )));
    }

    match info.device_type {
        wgpu::DeviceType::Cpu => {
            return Err(rejection(format!(
                "CPU/software adapter rejected: name='{}', driver='{}', backend={:?}. Hardware GPU is required.",
                info.name, info.driver, info.backend
            )));
        },
        wgpu::DeviceType::DiscreteGpu | wgpu::DeviceType::IntegratedGpu => {
            if is_generic_unknown(&info.name)
                && is_generic_unknown(&info.driver)
                && info.vendor == 0
            {
                return Err(rejection(format!(
                    "Adapter metadata is missing/ambiguous for {:?} ({:?}); failing closed.",
                    info.device_type, info.backend
                )));
            }
        },
        wgpu::DeviceType::VirtualGpu | wgpu::DeviceType::Other => {
            if !has_hardware_evidence(info) {
                return Err(rejection(format!(
                    "Unknown or virtual adapter with no hardware GPU evidence rejected: name='{}', vendor=0x{:04x}, device=0x{:04x}, driver='{}', type={:?}, backend={:?}.",
                    info.name, info.vendor, info.device, info.driver, info.device_type, info.backend
                )));
            }
        },
    }

    Ok(HardwareGpuAcceptance {
        adapter_name: info.name.clone(),
        device_type: info.device_type,
        backend: info.backend,
        vendor: info.vendor,
        device: info.device,
        driver: info.driver.clone(),
        driver_info: info.driver_info.clone(),
    })
}

/// Validate the actual Bevy renderer resources (`RenderAdapter`, `RenderDevice`,
/// `RenderAdapterInfo`) on native targets before any rendered frame.
pub fn enforce_native_hardware_gpu_world(
    world: &World,
) -> Result<HardwareGpuAcceptance, HardwareGpuRejection> {
    if is_forced_fallback_env() {
        return Err(rejection(
            "Forced software/fallback GPU adapter is prohibited (WGPU_FORCE_FALLBACK_ADAPTER).",
        ));
    }
    if world.get_resource::<RenderAdapter>().is_none() {
        return Err(rejection(
            "Missing RenderAdapter resource; no active hardware GPU adapter was initialized.",
        ));
    }
    if world.get_resource::<RenderDevice>().is_none() {
        return Err(rejection(
            "Missing RenderDevice resource; no active hardware GPU device was initialized.",
        ));
    }
    let Some(adapter_info) = world.get_resource::<RenderAdapterInfo>() else {
        return Err(rejection(
            "Missing RenderAdapterInfo resource; cannot verify hardware GPU adapter.",
        ));
    };

    validate_native_adapter_info(&adapter_info.0, false)
}

#[cfg(target_arch = "wasm32")]
mod web_guard {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(module = "/src/gpu-policy.mjs")]
    extern "C" {
        #[wasm_bindgen(js_name = "installWebGpuHardwareGuardOrThrow", catch)]
        pub fn install_webgpu_hardware_guard_or_throw() -> Result<(), JsValue>;

        #[wasm_bindgen(js_name = "getWebGpuGuardStatus")]
        pub fn get_webgpu_guard_status() -> String;
    }
}

/// Install the tightly scoped `navigator.gpu.requestAdapter` hardware GPU guard
/// on `wasm32` before Bevy / `wgpu` initializes, panicking immediately if WebGPU
/// is missing or the guard cannot be installed.
#[cfg(target_arch = "wasm32")]
pub fn install_webgpu_guard_or_panic() {
    if let Err(err) = web_guard::install_webgpu_hardware_guard_or_throw() {
        let detail = err
            .as_string()
            .unwrap_or_else(|| format!("{err:?}"));
        if detail.contains(HARDWARE_GPU_REQUIRED_MARKER) {
            panic!("{detail}");
        } else {
            panic!("{HARDWARE_GPU_REQUIRED_MARKER}: {detail}");
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn enforce_web_hardware_gpu_world(
    world: &World,
) -> Result<HardwareGpuAcceptance, HardwareGpuRejection> {
    if world.get_resource::<RenderAdapter>().is_none() {
        return Err(rejection(
            "Missing RenderAdapter resource; no active WebGPU adapter was initialized.",
        ));
    }
    if world.get_resource::<RenderDevice>().is_none() {
        return Err(rejection(
            "Missing RenderDevice resource; no active WebGPU device was initialized.",
        ));
    }
    let Some(adapter_info) = world.get_resource::<RenderAdapterInfo>() else {
        return Err(rejection(
            "Missing RenderAdapterInfo resource; WebGPU renderer failed to initialize.",
        ));
    };

    // wgpu 27 returns empty AdapterInfo on BrowserWebGpu; verify our JS guard
    // inspected and accepted the actual GPUAdapter returned to Bevy.
    if adapter_info.0.backend == wgpu::Backend::BrowserWebGpu {
        let status = web_guard::get_webgpu_guard_status();
        if status != "accepted" {
            return Err(rejection(format!(
                "WebGPU JS adapter policy guard did not accept an adapter (status='{status}')."
            )));
        }
        return Ok(HardwareGpuAcceptance {
            adapter_name: adapter_info.0.name.clone(),
            device_type: adapter_info.0.device_type,
            backend: adapter_info.0.backend,
            vendor: adapter_info.0.vendor,
            device: adapter_info.0.device,
            driver: adapter_info.0.driver.clone(),
            driver_info: adapter_info.0.driver_info.clone(),
        });
    }

    validate_native_adapter_info(&adapter_info.0, false)
}

fn log_accepted(_accepted: &HardwareGpuAcceptance) {
    #[cfg(all(not(target_arch = "wasm32"), feature = "native-ui"))]
    bevy::log::info!(
        "Hardware GPU policy verified: '{}' (type={:?}, backend={:?}, vendor=0x{:04x}, device=0x{:04x}, driver='{}')",
        _accepted.adapter_name,
        _accepted.device_type,
        _accepted.backend,
        _accepted.vendor,
        _accepted.device,
        _accepted.driver,
    );
}

fn log_rejected(err: &HardwareGpuRejection) {
    #[cfg(all(not(target_arch = "wasm32"), feature = "native-ui"))]
    bevy::log::error!("{err}");
    #[cfg(not(all(not(target_arch = "wasm32"), feature = "native-ui")))]
    eprintln!("{err}");
}

#[cfg(not(target_arch = "wasm32"))]
fn verify_hardware_gpu_prestartup_system(
    world: &mut World,
) {
    if world.contains_resource::<HardwareGpuVerified>() {
        return;
    }
    match enforce_native_hardware_gpu_world(world) {
        Ok(accepted) => {
            log_accepted(&accepted);
            world.insert_resource(HardwareGpuVerified {
                adapter_name: accepted.adapter_name,
                device_type: accepted.device_type,
                backend: accepted.backend,
            });
        },
        Err(err) => {
            log_rejected(&err);
            panic!("{err}");
        },
    }
}

/// Bevy plugin enforcing hardware-only GPU policy in `Plugin::finish` (and
/// `PreStartup` on native) before any frame is rendered.
pub struct HardwareGpuPolicyPlugin;

impl Plugin for HardwareGpuPolicyPlugin {
    fn build(
        &self,
        _app: &mut App,
    ) {
        #[cfg(not(target_arch = "wasm32"))]
        _app.add_systems(PreStartup, verify_hardware_gpu_prestartup_system);
    }

    fn finish(
        &self,
        app: &mut App,
    ) {
        #[cfg(not(target_arch = "wasm32"))]
        let result = enforce_native_hardware_gpu_world(app.world());
        #[cfg(target_arch = "wasm32")]
        let result = enforce_web_hardware_gpu_world(app.world());

        match result {
            Ok(accepted) => {
                log_accepted(&accepted);
                app.insert_resource(HardwareGpuVerified {
                    adapter_name: accepted.adapter_name,
                    device_type: accepted.device_type,
                    backend: accepted.backend,
                });
            },
            Err(err) => {
                log_rejected(&err);
                panic!("{err}");
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_info(
        name: &str,
        device_type: wgpu::DeviceType,
        backend: wgpu::Backend,
        vendor: u32,
        driver: &str,
        driver_info: &str,
    ) -> wgpu::AdapterInfo {
        wgpu::AdapterInfo {
            name: name.to_string(),
            vendor,
            device: 0x1234,
            device_type,
            driver: driver.to_string(),
            driver_info: driver_info.to_string(),
            backend,
        }
    }

    #[test]
    fn allows_discrete_integrated_and_real_d3d12_dozen_adapters() {
        let discrete = make_info(
            "NVIDIA GeForce RTX 5070 Ti",
            wgpu::DeviceType::DiscreteGpu,
            wgpu::Backend::Vulkan,
            0x10de,
            "NVIDIA",
            "570.12",
        );
        assert!(validate_native_adapter_info(&discrete, false).is_ok());

        let integrated = make_info(
            "Intel(R) Iris(R) Xe Graphics",
            wgpu::DeviceType::IntegratedGpu,
            wgpu::Backend::Vulkan,
            0x8086,
            "Intel open-source Mesa driver",
            "Mesa 24.3",
        );
        assert!(validate_native_adapter_info(&integrated, false).is_ok());

        let dozen_discrete = make_info(
            "Microsoft Direct3D12 (NVIDIA GeForce RTX 5070 Ti)",
            wgpu::DeviceType::DiscreteGpu,
            wgpu::Backend::Vulkan,
            0x10de,
            "Dozen",
            "Mesa 25.1.0",
        );
        assert!(validate_native_adapter_info(&dozen_discrete, false).is_ok());

        // Even if Dozen reports VirtualGpu while wrapping an NVIDIA hardware GPU,
        // positive hardware evidence accepts it.
        let dozen_virtual_hw = make_info(
            "Microsoft Direct3D12 (NVIDIA GeForce RTX 5070 Ti)",
            wgpu::DeviceType::VirtualGpu,
            wgpu::Backend::Vulkan,
            0x10de,
            "Dozen",
            "Mesa 25.1.0",
        );
        assert!(validate_native_adapter_info(&dozen_virtual_hw, false).is_ok());
    }

    #[test]
    fn rejects_cpu_noop_warp_software_unknown_and_forced_fallback() {
        let llvmpipe = make_info(
            "llvmpipe (LLVM 19.1.1, 256 bits)",
            wgpu::DeviceType::Cpu,
            wgpu::Backend::Vulkan,
            0x10005,
            "llvmpipe",
            "Mesa 24.3",
        );
        let err = validate_native_adapter_info(&llvmpipe, false).unwrap_err();
        assert!(err.reason.contains(HARDWARE_GPU_REQUIRED_MARKER));

        let noop = make_info(
            "Noop Adapter",
            wgpu::DeviceType::Other,
            wgpu::Backend::Noop,
            0,
            "",
            "",
        );
        let err = validate_native_adapter_info(&noop, false).unwrap_err();
        assert!(err.reason.contains(HARDWARE_GPU_REQUIRED_MARKER));

        // WARP / Basic Render Driver rejected even if device_type is misreported.
        let warp = make_info(
            "Microsoft Basic Render Driver",
            wgpu::DeviceType::VirtualGpu,
            wgpu::Backend::Dx12,
            0x1414,
            "WARP",
            "",
        );
        assert!(validate_native_adapter_info(&warp, false).is_err());

        let dozen_warp = make_info(
            "Microsoft Direct3D12 (Microsoft Basic Render Driver)",
            wgpu::DeviceType::DiscreteGpu,
            wgpu::Backend::Vulkan,
            0x1414,
            "Dozen",
            "Mesa 25.1.0",
        );
        assert!(validate_native_adapter_info(&dozen_warp, false).is_err());

        let swiftshader = make_info(
            "ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device (Subzero)))",
            wgpu::DeviceType::Other,
            wgpu::Backend::Gl,
            0x1ae0,
            "SwiftShader",
            "",
        );
        assert!(validate_native_adapter_info(&swiftshader, false).is_err());

        let unknown_no_evidence = make_info(
            "Unknown",
            wgpu::DeviceType::Other,
            wgpu::Backend::Vulkan,
            0,
            "",
            "",
        );
        assert!(validate_native_adapter_info(&unknown_no_evidence, false).is_err());

        let discrete_forced_fallback = make_info(
            "NVIDIA GeForce RTX 5070 Ti",
            wgpu::DeviceType::DiscreteGpu,
            wgpu::Backend::Vulkan,
            0x10de,
            "NVIDIA",
            "570.12",
        );
        let err = validate_native_adapter_info(&discrete_forced_fallback, true)
            .unwrap_err();
        assert!(err.reason.contains(HARDWARE_GPU_REQUIRED_MARKER));

        assert!(!is_forced_fallback_value(""));
        assert!(!is_forced_fallback_value("0"));
        assert!(!is_forced_fallback_value("false"));
        assert!(!is_forced_fallback_value("FALSE"));
        assert!(is_forced_fallback_value("1"));
        assert!(is_forced_fallback_value("true"));
    }

    #[test]
    fn missing_adapter_or_device_fails_hard_before_frames() {
        let world = World::new();
        let err = enforce_native_hardware_gpu_world(&world).unwrap_err();
        assert!(err.reason.contains(HARDWARE_GPU_REQUIRED_MARKER));
        assert!(err.reason.contains("Missing RenderAdapter"));
    }

    #[test]
    #[should_panic(expected = "HARDWARE_GPU_REQUIRED")]
    fn plugin_finish_panics_when_adapter_or_device_missing() {
        let mut app = App::new();
        app.add_plugins(HardwareGpuPolicyPlugin);
        app.finish();
    }
}
