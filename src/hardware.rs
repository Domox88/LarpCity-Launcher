use serde::{Deserialize, Serialize};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareInfo {
    pub gpu_name: String,
    pub gpu_vendor: String, // "nvidia" | "amd" | "intel" | "unknown"
    pub recommended_track: String, // "nvidia" | "amd" | "arc"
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

    // 1) Try nvidia-smi first for NVIDIA discrete GPUs (exact VRAM & driver)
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

    // 2) CPU, RAM, and true 64-bit VRAM detection via Registry Display Class + CIM fallback.
    // Fixes Windows WMI Win32_VideoController.AdapterRAM 32-bit 4 GB cap on AMD / Intel GPUs!
    let ps_cmd = r#"
$cs = Get-CimInstance Win32_ComputerSystem
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1

$bestGpuName = ''
$bestVramBytes = [uint64]0
$bestDriver = ''
$bestScore = -1

$regBase = 'HKLM:\SYSTEM\ControlSet001\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}'
if (Test-Path $regBase) {
    Get-ChildItem $regBase -ErrorAction SilentlyContinue | Where-Object { $_.PSChildName -match '^\d{4}$' } | ForEach-Object {
        $p = Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue
        $name = [string]$p.DriverDesc
        if (-not $name -or $name -match 'Basic|Virtual|Parsec|Remote|Mirror|Indirect') { return }

        [uint64]$mem = 0
        $qw = $p.'HardwareInformation.qwMemorySize'
        if ($null -ne $qw) {
            if ($qw -is [byte[]]) {
                if ($qw.Length -ge 8) { $mem = [BitConverter]::ToUInt64($qw, 0) }
                elseif ($qw.Length -ge 4) { $mem = [uint64][BitConverter]::ToUInt32($qw, 0) }
            } else {
                try { $mem = [uint64]$qw } catch {}
            }
        }
        if ($mem -eq 0) {
            $dw = $p.'HardwareInformation.MemorySize'
            if ($null -ne $dw) {
                if ($dw -is [byte[]]) {
                    if ($dw.Length -ge 8) { $mem = [BitConverter]::ToUInt64($dw, 0) }
                    elseif ($dw.Length -ge 4) { $mem = [uint64][BitConverter]::ToUInt32($dw, 0) }
                } else {
                    try { $mem = [uint64]$dw } catch {}
                }
            }
        }

        # Prefer discrete GPUs over integrated graphics (e.g. Ryzen 'AMD Radeon(TM) Graphics')
        $isIgpu = ($name -match '^AMD Radeon\(TM\) Graphics$|^Intel\(R\) (UHD|HD|Iris)')
        $score = if ($isIgpu) { 0 } else { 100000000000 }
        $score += [double]$mem

        if ($score -gt $bestScore) {
            $bestScore = $score
            $bestGpuName = $name.Trim()
            $bestVramBytes = $mem
            if ($p.DriverVersion) { $bestDriver = ([string]$p.DriverVersion).Trim() }
        }
    }
}

# Fallback to Win32_VideoController if Registry yielded nothing
if (-not $bestGpuName) {
    $gpus = Get-CimInstance Win32_VideoController | Where-Object { $_.Name -notmatch 'Basic|Virtual|Parsec|Remote' }
    $gpu = $gpus | Sort-Object AdapterRAM -Descending | Select-Object -First 1
    if ($gpu) {
        $bestGpuName = $gpu.Name.Trim()
        if ($gpu.AdapterRAM) { $bestVramBytes = [uint64]$gpu.AdapterRAM }
        if ($gpu.DriverVersion) { $bestDriver = $gpu.DriverVersion.Trim() }
    }
}

[PSCustomObject]@{
  RamGB = [math]::Round($cs.TotalPhysicalMemory / 1GB)
  CpuName = $cpu.Name.Trim()
  Threads = [int]$cpu.NumberOfLogicalProcessors
  GpuName = $bestGpuName
  GpuVram = if ($bestVramBytes -gt 0) { [math]::Round($bestVramBytes / 1GB, 1) } else { 0 }
  GpuDriver = $bestDriver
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
                    if driver_version == "Unknown" {
                        if let Some(d) = v["GpuDriver"].as_str() {
                            if !d.is_empty() {
                                driver_version = d.to_string();
                            }
                        }
                    }
                }
            }
        }
    }

    let gpu_lower = gpu_name.to_lowercase();
    let gpu_vendor = if gpu_lower.contains("nvidia")
        || gpu_lower.contains("geforce")
        || gpu_lower.contains("rtx")
        || gpu_lower.contains("gtx")
    {
        "nvidia".to_string()
    } else if gpu_lower.contains("amd") || gpu_lower.contains("radeon") {
        "amd".to_string()
    } else if gpu_lower.contains("intel") || gpu_lower.contains("arc") {
        "intel".to_string()
    } else {
        "unknown".to_string()
    };

    let recommended_track = if gpu_vendor == "amd" {
        "amd".to_string()
    } else if gpu_vendor == "intel" {
        "arc".to_string()
    } else {
        "nvidia".to_string()
    };

    // 3) Check NVIDIA shader heap via larp.exe nv-profile (NVIDIA only)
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
        nv_shader_heap = "Not required (NVIDIA only)".into();
    } else {
        nv_shader_heap = "Install LarpCity to check".into();
    }

    // 4) Check Visual C++ x64 Runtime
    let vc_redist_ok = Path::new(r"C:\Windows\System32\vcruntime140.dll").exists()
        && Path::new(r"C:\Windows\System32\msvcp140.dll").exists();

    // 5) Compute smart hardware-aware recommendation for both AMD & NVIDIA
    let recommended_profile = "series-s".to_string();
    let recommended_budget = if vram_gb >= 15.5 {
        "default".to_string()
    } else if vram_gb >= 11.5 {
        "4000".to_string()
    } else if vram_gb >= 9.5 {
        "3500".to_string()
    } else if vram_gb >= 7.5 {
        "2500".to_string()
    } else if vram_gb > 0.0 {
        "1500".to_string()
    } else {
        "3000".to_string()
    };

    let recommendation_note = if gpu_vendor == "amd" {
        if vram_gb >= 15.5 {
            format!(
                "{} ({:.0} GB AMD VRAM) — AMD Windows build track selected automatically. Use Series S + FSR upscaling.",
                gpu_name, vram_gb
            )
        } else if vram_gb >= 11.5 {
            format!(
                "{} ({:.0} GB AMD VRAM) — AMD Windows build track selected. Series S + 4000 MB stream budget + FSR recommended.",
                gpu_name, vram_gb
            )
        } else if vram_gb >= 7.5 {
            format!(
                "{} ({:.0} GB AMD VRAM) — AMD Windows build track selected. Series S + 2500 MB stream budget + 1 level down textures recommended.",
                gpu_name, vram_gb
            )
        } else {
            format!(
                "{} — AMD Windows build track selected automatically. Use Series S + FSR upscaling.",
                gpu_name
            )
        }
    } else if gpu_vendor == "nvidia" {
        if vram_gb >= 15.5 {
            "16+ GB NVIDIA VRAM — NVIDIA build track selected. Series S runs effortlessly with full textures; Series X profile is also viable.".to_string()
        } else if vram_gb >= 11.5 {
            "12 GB NVIDIA VRAM — NVIDIA build track selected. Series S + 4000 MB stream budget + DLSS Quality recommended.".to_string()
        } else if vram_gb >= 9.5 {
            "10 GB NVIDIA VRAM — NVIDIA build track selected. Series S + 3500 MB stream budget + 1024 MiB shader heap recommended.".to_string()
        } else if vram_gb >= 7.5 {
            "8 GB NVIDIA VRAM — NVIDIA build track selected. Series S + 2500 MB stream budget + 1 level down textures recommended.".to_string()
        } else if vram_gb > 0.0 {
            "6 GB NVIDIA VRAM — Use Series S + 1500 MB stream budget + 2 levels down textures.".to_string()
        } else {
            "NVIDIA GPU detected — Series S is recommended for best stability and VRAM headroom.".to_string()
        }
    } else if gpu_vendor == "intel" {
        if vram_gb > 0.0 {
            format!(
                "{} ({:.0} GB Intel Arc VRAM) — Intel Arc Windows build track selected (B-series supported; use Experimental channel + FSR upscaling).",
                gpu_name, vram_gb
            )
        } else {
            format!(
                "{} — Intel Arc Windows build track selected (B-series supported; use Experimental channel + FSR upscaling).",
                gpu_name
            )
        }
    } else {
        format!(
            "{} detected — Series S with FSR upscaling is recommended.",
            gpu_name
        )
    };

    HardwareInfo {
        gpu_name,
        gpu_vendor,
        recommended_track,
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
