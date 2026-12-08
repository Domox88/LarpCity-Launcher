use serde::{Deserialize, Serialize};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareInfo {
    pub gpu_name: String,
    pub gpu_vendor: String, // "nvidia" | "amd" | "intel" | "unknown"
    pub vram_gb: f64,
    pub ram_gb: u32,
    pub cpu_name: String,
    pub cpu_threads: u32,
    pub driver_version: String,
    pub nv_shader_heap: String,
    pub vc_redist_ok: bool,
    pub recommendation_note: String,
    pub recommended_budget: String,
    pub recommended_profile: String,
}

pub fn detect_hardware(larp_dir: &str) -> HardwareInfo {
    let mut gpu_name = "Unknown GPU".to_string();
    let mut vram_gb = 0.0f64;
    let mut driver_version = "Unknown".to_string();

    // 1) Try nvidia-smi first (exact VRAM & driver)
    if let Ok(out) = Command::new("nvidia-smi")
        .args([
            "--query-gpu=name,memory.total,driver_version",
            "--format=csv,noheader,nounits",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some(first) = text.lines().next() {
                let parts: Vec<&str> = first.split(',').map(|s| s.trim()).collect();
                if parts.len() >= 3 {
                    gpu_name = parts[0].to_string();
                    if let Ok(mb) = parts[1].parse::<f64>() {
                        vram_gb = (mb / 1024.0 * 10.0).round() / 10.0;
                    }
                    driver_version = parts[2].to_string();
                }
            }
        }
    }

    // 2) CPU, RAM, and fallback GPU via PowerShell CIM
    let ps_cmd = r#"
$cs = Get-CimInstance Win32_ComputerSystem
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$gpu = Get-CimInstance Win32_VideoController | Where-Object { $_.Name -notmatch 'Basic|Virtual|Parsec|Remote' } | Select-Object -First 1
[PSCustomObject]@{
  RamGB = [math]::Round($cs.TotalPhysicalMemory / 1GB)
  CpuName = $cpu.Name.Trim()
  Threads = [int]$cpu.NumberOfLogicalProcessors
  GpuName = if ($gpu) { $gpu.Name.Trim() } else { '' }
  GpuVram = if ($gpu -and $gpu.AdapterRAM) { [math]::Round($gpu.AdapterRAM / 1GB, 1) } else { 0 }
} | ConvertTo-Json -Compress
"#;

    let mut ram_gb = 0u32;
    let mut cpu_name = "Unknown CPU".to_string();
    let mut cpu_threads = 0u32;

    if let Ok(out) = Command::new("powershell")
        .args(["-NoProfile", "-Command", ps_cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(text.trim()) {
                ram_gb = v["RamGB"].as_u64().unwrap_or(0) as u32;
                if let Some(c) = v["CpuName"].as_str() {
                    if !c.is_empty() {
                        cpu_name = c.to_string();
                    }
                }
                cpu_threads = v["Threads"].as_u64().unwrap_or(0) as u32;
                if gpu_name == "Unknown GPU" {
                    if let Some(g) = v["GpuName"].as_str() {
                        if !g.is_empty() {
                            gpu_name = g.to_string();
                        }
                    }
                    if vram_gb == 0.0 {
                        vram_gb = v["GpuVram"].as_f64().unwrap_or(0.0);
                    }
                }
            }
        }
    }

    let gpu_lower = gpu_name.to_lowercase();
    let gpu_vendor = if gpu_lower.contains("nvidia") || gpu_lower.contains("geforce") || gpu_lower.contains("rtx") || gpu_lower.contains("gtx") {
        "nvidia".to_string()
    } else if gpu_lower.contains("amd") || gpu_lower.contains("radeon") {
        "amd".to_string()
    } else if gpu_lower.contains("intel") || gpu_lower.contains("arc") {
        "intel".to_string()
    } else {
        "unknown".to_string()
    };

    // 3) Check NVIDIA shader heap via larp.exe nv-profile
    let mut nv_shader_heap = "Not checked".to_string();
    let larp_exe = Path::new(larp_dir).join("bin").join("larp.exe");
    if gpu_vendor == "nvidia" && larp_exe.exists() {
        if let Ok(out) = Command::new(&larp_exe)
            .arg("nv-profile")
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            for line in combined.lines() {
                if line.contains("MiB") || line.contains("MB") || line.to_lowercase().contains("heap") {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        nv_shader_heap = trimmed.to_string();
                        if trimmed.contains("1024") {
                            nv_shader_heap = "1024 MiB (Configured)".into();
                            break;
                        } else if trimmed.contains("2048") {
                            nv_shader_heap = "2048 MiB (Configured)".into();
                            break;
                        } else if trimmed.contains("512") || trimmed.to_lowercase().contains("default") {
                            nv_shader_heap = "512 MiB (Default — raise recommended)".into();
                            break;
                        }
                    }
                }
            }
        }
    } else if gpu_vendor != "nvidia" {
        nv_shader_heap = "NVIDIA only".into();
    } else {
        nv_shader_heap = "Install LarpCity to check".into();
    }

    // 4) Check Visual C++ x64 Runtime (required by larp.exe)
    let vc_redist_ok = Path::new(r"C:\Windows\System32\vcruntime140.dll").exists()
        && Path::new(r"C:\Windows\System32\msvcp140.dll").exists();

    // 5) Compute smart hardware-aware recommendation
    let (recommended_budget, recommended_profile, recommendation_note) = if gpu_vendor != "nvidia" {
        (
            "2500".to_string(),
            "series-s".to_string(),
            format!(
                "Detected {} — LarpCity's main Windows releases are tuned primarily for NVIDIA GPUs. Use Series S with FSR upscaling.",
                gpu_name
            ),
        )
    } else if vram_gb >= 15.5 {
        (
            "default".to_string(),
            "series-s".to_string(),
            "16+ GB NVIDIA VRAM — Series S runs effortlessly with full textures; Series X profile is also viable.".to_string(),
        )
    } else if vram_gb >= 11.5 {
        (
            "4000".to_string(),
            "series-s".to_string(),
            "12 GB NVIDIA VRAM — Series S + 4000 MB stream budget + DLSS Quality recommended.".to_string(),
        )
    } else if vram_gb >= 9.5 {
        (
            "3500".to_string(),
            "series-s".to_string(),
            "10 GB NVIDIA VRAM — Series S + 3500 MB stream budget + 1024 MiB shader heap recommended.".to_string(),
        )
    } else if vram_gb >= 7.5 {
        (
            "2500".to_string(),
            "series-s".to_string(),
            "8 GB NVIDIA VRAM — Series S + 2500 MB stream budget + 1 level down textures recommended.".to_string(),
        )
    } else if vram_gb > 0.0 {
        (
            "1500".to_string(),
            "series-s".to_string(),
            "6 GB VRAM — Use Series S + 1500 MB stream budget + 2 levels down textures.".to_string(),
        )
    } else {
        (
            "3000".to_string(),
            "series-s".to_string(),
            "Hardware ready — Series S is recommended for best stability and VRAM headroom.".to_string(),
        )
    };

    HardwareInfo {
        gpu_name,
        gpu_vendor,
        vram_gb,
        ram_gb,
        cpu_name,
        cpu_threads,
        driver_version,
        nv_shader_heap,
        vc_redist_ok,
        recommendation_note,
        recommended_budget,
        recommended_profile,
    }
}
