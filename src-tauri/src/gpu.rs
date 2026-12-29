use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuAdapterInfo {
    /// Reboot-stable hardware identifier (`vendor:device:subsys:ordinal`),
    /// resolved to the current boot's DXGI LUID at startup.
    pub id: String,
    pub name: String,
    pub vram_mb: u64,
    pub is_primary: bool,
    #[serde(skip)]
    pub luid_high: i32,
    #[serde(skip)]
    pub luid_low: u32,
}

// Different DXGI LUIDs can refer to the same PCI device. Count present instances
// rather than merging by the user-facing name or by memory size.
#[cfg(windows)]
fn present_pci_ids() -> Vec<String> {
    use windows::core::w;
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_Device_ID_List_SizeW, CM_Get_Device_ID_ListW, CM_GETIDLIST_FILTER_ENUMERATOR,
        CM_GETIDLIST_FILTER_PRESENT, CR_SUCCESS,
    };
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    let mut size = 0;
    // SAFETY: the filter is a static NUL-terminated string and the output slice
    // has the length returned by Configuration Manager, in UTF-16 code units.
    if unsafe { CM_Get_Device_ID_List_SizeW(&mut size, w!("PCI"), flags) } != CR_SUCCESS || size == 0 {
        return Vec::new();
    }
    let mut buffer = vec![0u16; size as usize];
    if unsafe { CM_Get_Device_ID_ListW(w!("PCI"), &mut buffer, flags) } != CR_SUCCESS {
        return Vec::new();
    }
    buffer.split(|unit| *unit == 0)
        .filter(|id| !id.is_empty())
        .map(|id| String::from_utf16_lossy(id).to_ascii_uppercase())
        .collect()
}

fn pci_count(ids: &[String], (vendor, device, subsystem): (u32, u32, u32)) -> usize {
    let prefix = format!(r"PCI\VEN_{vendor:04X}&DEV_{device:04X}&SUBSYS_{subsystem:08X}");
    ids.iter().filter(|id| id.starts_with(&prefix)).count()
}

/// Enumerate hardware GPU adapters on Windows ordered by DXGI High-Performance preference
/// (so index 0 is the primary / highest-performance GPU). Excludes software / virtual renderers.
#[cfg(windows)]
pub fn list_gpu_adapters() -> Vec<GpuAdapterInfo> {
    use windows::core::Interface;
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIFactory6,
        DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
    };

    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return Vec::new();
    };

    let mut raw: Vec<IDXGIAdapter1> = Vec::new();
    if let Ok(factory6) = factory.cast::<IDXGIFactory6>() {
        let mut idx = 0u32;
        while let Ok(adapter) = unsafe {
            factory6.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                idx,
                DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
            )
        } {
            raw.push(adapter);
            idx += 1;
        }
    }
    if raw.is_empty() {
        let mut idx = 0u32;
        while let Ok(adapter) = unsafe { factory.EnumAdapters1(idx) } {
            raw.push(adapter);
            idx += 1;
        }
    }

    let mut seen_luid: HashSet<(i32, u32)> = HashSet::new();
    let mut model_counts: HashMap<(u32, u32, u32), usize> = HashMap::new();
    let mut out = Vec::new();

    let mut pci_ids = None;
    for adapter in raw {
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        let is_software = (desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32)) != 0;
        let is_ms_basic = desc.VendorId == 0x1414 && desc.DeviceId == 0x008c;
        if is_software || is_ms_basic || desc.VendorId == 0 {
            continue;
        }
        let luid = (desc.AdapterLuid.HighPart, desc.AdapterLuid.LowPart);
        if !seen_luid.insert(luid) {
            continue;
        }
        let end = desc
            .Description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(desc.Description.len());
        let name = String::from_utf16_lossy(&desc.Description[..end])
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let key = (desc.VendorId, desc.DeviceId, desc.SubSysId);
        let ordinal = *model_counts.entry(key).or_insert(0);
        if ordinal > 0 {
            let count = pci_count(pci_ids.get_or_insert_with(present_pci_ids), key);
            if count > 0 && ordinal >= count {
                continue;
            }
        }
        *model_counts.get_mut(&key).unwrap() += 1;
        let id = format!(
            "{:04x}:{:04x}:{:08x}:{}",
            desc.VendorId, desc.DeviceId, desc.SubSysId, ordinal
        );
        let vram_mb = (desc.DedicatedVideoMemory as u64) / (1024 * 1024);
        out.push(GpuAdapterInfo {
            id,
            name,
            vram_mb,
            is_primary: out.is_empty(),
            luid_high: luid.0,
            luid_low: luid.1,
        });
    }
    out
}

#[cfg(not(windows))]
pub fn list_gpu_adapters() -> Vec<GpuAdapterInfo> {
    Vec::new()
}

/// Build the Chromium / WebView2 GPU command-line arguments for the chosen `gpu_preference`.
/// - `"system"`: no override (let Windows decide)
/// - `"primary"` (default): pin to index 0 (highest-performance GPU) on multi-GPU systems
/// - `<adapter_id>`: pin to that specific hardware adapter's live DXGI LUID (falls back to primary)
pub fn build_webview2_gpu_args(
    gpu_preference: &str,
    adapters: &[GpuAdapterInfo],
) -> Option<String> {
    let pref = gpu_preference.trim();
    if adapters.len() <= 1 || pref.eq_ignore_ascii_case("system") {
        return None;
    }
    let primary = &adapters[0];
    let target = if pref.is_empty() || pref.eq_ignore_ascii_case("primary") {
        primary
    } else {
        adapters.iter().find(|a| a.id == pref).or_else(|| {
            // Preserve a saved selection that pointed to a duplicate DXGI entry.
            let (model, ordinal) = pref.rsplit_once(':')?;
            ordinal.parse::<usize>().ok()?;
            let first_id = format!("{model}:0");
            adapters.iter().find(|a| a.id == first_id)
        }).unwrap_or(primary)
    };
    if target.is_primary {
        Some(format!(
            "--force_high_performance_gpu --use-adapter-luid={},{}",
            target.luid_high, target.luid_low
        ))
    } else {
        Some(format!(
            "--use-adapter-luid={},{}",
            target.luid_high, target.luid_low
        ))
    }
}

/// Merge GPU browser arguments into `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` without
/// clobbering unrelated user flags or duplicating old GPU flags across restarts.
pub fn merge_browser_args(existing: &str, gpu_args: Option<&str>) -> String {
    let mut kept: Vec<&str> = existing
        .split_whitespace()
        .filter(|tok| {
            !tok.eq_ignore_ascii_case("--force_high_performance_gpu")
                && !tok.eq_ignore_ascii_case("--force_low_power_gpu")
                && !tok
                    .to_ascii_lowercase()
                    .starts_with("--use-adapter-luid=")
        })
        .collect();
    if let Some(extra) = gpu_args {
        kept.extend(extra.split_whitespace());
    }
    kept.join(" ")
}

/// Apply the configured GPU adapter preference to WebView2 BEFORE `tauri::Builder` creates any windows.
pub fn apply_gpu_preference_env(gpu_preference: &str) {
    let adapters = list_gpu_adapters();
    let gpu_args = build_webview2_gpu_args(gpu_preference, &adapters);
    let existing = std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").unwrap_or_default();
    let merged = merge_browser_args(&existing, gpu_args.as_deref());
    if merged.is_empty() {
        std::env::remove_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS");
    } else {
        std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", merged);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_physical_instances_without_merging_identical_cards() {
        let model = (0x10de, 0x2d59, 0x11b41043);
        let mut ids = vec![
            r"PCI\VEN_10DE&DEV_2D59&SUBSYS_11B41043&REV_A1\1".into(),
            r"PCI\VEN_10DE&DEV_2D59&SUBSYS_11B41042&REV_A1\2".into(),
        ];
        assert_eq!(pci_count(&[], model), 0);
        assert_eq!(pci_count(&ids, model), 1);
        ids.push(r"PCI\VEN_10DE&DEV_2D59&SUBSYS_11B41043&REV_A1\3".into());
        assert_eq!(pci_count(&ids, model), 2);
    }

    #[cfg(windows)]
    #[test]
    fn enumerated_adapters_have_unique_ids() {
        let adapters = list_gpu_adapters();
        let mut ids = HashSet::new();
        for adapter in adapters {
            println!("{} ({})", adapter.name, adapter.id);
            assert!(ids.insert(adapter.id));
        }
    }

    fn sample_adapters() -> Vec<GpuAdapterInfo> {
        vec![
            GpuAdapterInfo {
                id: "10de:2d59:11b41043:0".into(),
                name: "NVIDIA GeForce RTX 5060 Laptop GPU".into(),
                vram_mb: 8192,
                is_primary: true,
                luid_high: 0,
                luid_low: 72110,
            },
            GpuAdapterInfo {
                id: "1002:13c0:11b41043:0".into(),
                name: "AMD Radeon(TM) 610M".into(),
                vram_mb: 512,
                is_primary: false,
                luid_high: 0,
                luid_low: 68421,
            },
        ]
    }

    #[test]
    fn gpu_args_respect_primary_specific_system_and_fallback() {
        let gpus = sample_adapters();
        assert_eq!(
            build_webview2_gpu_args("primary", &gpus).as_deref(),
            Some("--force_high_performance_gpu --use-adapter-luid=0,72110")
        );
        assert_eq!(
            build_webview2_gpu_args("1002:13c0:11b41043:0", &gpus).as_deref(),
            Some("--use-adapter-luid=0,68421")
        );
        assert_eq!(build_webview2_gpu_args("system", &gpus), None);
        assert_eq!(
            build_webview2_gpu_args("1002:13c0:11b41043:1", &gpus),
            build_webview2_gpu_args("1002:13c0:11b41043:0", &gpus)
        );
        // Unplugged / missing GPU falls back cleanly to primary GPU
        assert_eq!(
            build_webview2_gpu_args("dead:beef:00000000:0", &gpus).as_deref(),
            Some("--force_high_performance_gpu --use-adapter-luid=0,72110")
        );
        // Single GPU needs no override
        assert_eq!(build_webview2_gpu_args("primary", &gpus[..1]), None);
    }

    #[test]
    fn merge_args_strips_stale_gpu_flags_and_preserves_others() {
        let prev = "--enable-features=Foo --force_high_performance_gpu --use-adapter-luid=0,111";
        assert_eq!(
            merge_browser_args(prev, Some("--use-adapter-luid=0,222")),
            "--enable-features=Foo --use-adapter-luid=0,222"
        );
        assert_eq!(merge_browser_args(prev, None), "--enable-features=Foo");
    }
}
