use crate::config::LauncherConfig;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Clone, Default)]
pub struct GameRunner {
    child: Arc<Mutex<Option<Child>>>,
}

impl GameRunner {
    pub fn is_running(&self) -> bool {
        let mut guard = self.child.lock().unwrap();
        if let Some(c) = guard.as_mut() {
            match c.try_wait() {
                Ok(Some(_)) => {
                    *guard = None;
                    false
                }
                Ok(None) => true,
                Err(_) => false,
            }
        } else {
            false
        }
    }

    pub fn stop(&self) -> Result<(), String> {
        let mut guard = self.child.lock().unwrap();
        if let Some(mut c) = guard.take() {
            c.kill().map_err(|e| format!("Failed to kill larp.exe: {e}"))?;
            let _ = c.wait();
            Ok(())
        } else {
            Err("Game is not currently running".into())
        }
    }

    pub fn launch<F, T, G>(
        &self,
        cfg: &LauncherConfig,
        on_log: F,
        on_tick: T,
        on_exit: G,
    ) -> Result<(), String>
    where
        F: Fn(String) + Send + Sync + 'static,
        T: Fn(u64, u64) + Send + 'static,
        G: Fn(i32, u64, u64) + Send + 'static,
    {
        if self.is_running() {
            return Err("LarpCity is already running".into());
        }

        let larp_dir = Path::new(&cfg.larp_dir);
        let larp_exe = larp_dir.join("bin").join("larp.exe");
        if !larp_exe.exists() {
            return Err(format!(
                "bin\\larp.exe not found in {}. Install LarpCity first!",
                cfg.larp_dir
            ));
        }

        let game_dir = cfg.game_dir.trim();
        let game_exe = Path::new(game_dir).join("game_scarlett_master.exe");
        if game_dir.is_empty() || !game_exe.exists() {
            return Err(format!(
                "game_scarlett_master.exe not found in '{}'. Set your Game Directory in Overview first.",
                game_dir
            ));
        }

        let cache_dir = larp_dir.join("cache");
        let data_dir = larp_dir.join("data");
        let logs_dir = larp_dir.join("logs");
        let _ = fs::create_dir_all(&cache_dir);
        let _ = fs::create_dir_all(&data_dir);
        let _ = fs::create_dir_all(&logs_dir);
        let play_log_path = logs_dir.join("play.log");
        let log_file = Arc::new(Mutex::new(
            OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&play_log_path)
                .ok(),
        ));

        let mut cmd = Command::new(&larp_exe);
        cmd.current_dir(larp_dir);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());

        // Clear any inherited LARP_* variables from the parent shell
        for (k, _) in std::env::vars() {
            if k.starts_with("LARP_") {
                cmd.env_remove(k);
            }
        }

        // Core runtime directory variables (matching bin\launch.ps1)
        cmd.env("LARP_GAME_DIR", game_dir);
        cmd.env("LARP_CACHE_DIR", &cache_dir);
        cmd.env("LARP_DATA_DIR", &data_dir);
        let dlss_dir = larp_dir.join("bin").join("dlss");
        if dlss_dir.exists() {
            cmd.env("LARP_DLSS_PATH", &dlss_dir);
        }
        let fsr_dir = larp_dir.join("bin").join("fsr");
        if fsr_dir.exists() {
            cmd.env("LARP_FSR_PATH", &fsr_dir);
        }

        // Exact CLI syntax: larp.exe run <EXE> --execute --console <profile> [--stream-budget <MB>] [-- -skipToIIS]
        cmd.arg("run");
        cmd.arg(game_exe.to_string_lossy().to_string());
        cmd.arg("--execute");
        if cfg.console_profile == "series-s" {
            cmd.args(["--console", "series-s"]);
        } else {
            cmd.args(["--console", "series-x"]);
        }

        let sb = cfg.stream_budget.trim();
        if !sb.is_empty() && sb != "default" {
            cmd.args(["--stream-budget", sb]);
        }

        if cfg.skip_intro {
            cmd.args(["--", "-skipToIIS"]);
        }

        if cfg.frame_rate != "default" && !cfg.frame_rate.is_empty() {
            cmd.env("LARP_FRAME_RATE", &cfg.frame_rate);
        }

        for (k, v) in &cfg.env_flags {
            let val = v.trim();
            if val.is_empty() || val == "default" || val == "auto" {
                cmd.env_remove(k);
            } else {
                cmd.env(k, val);
            }
        }

        for line in cfg.extra_env.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') || t.starts_with(';') {
                continue;
            }
            if let Some((k, v)) = t.split_once('=') {
                cmd.env(k.trim(), v.trim());
            }
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed starting larp.exe: {e}"))?;

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        {
            let mut guard = self.child.lock().unwrap();
            *guard = Some(child);
        }

        let on_log = Arc::new(on_log);

        if let Some(out) = stdout {
            let cb = on_log.clone();
            let lf = log_file.clone();
            thread::spawn(move || {
                let reader = BufReader::new(out);
                for line in reader.lines().map_while(Result::ok) {
                    if let Ok(mut f) = lf.lock() {
                        if let Some(file) = f.as_mut() {
                            let _ = writeln!(file, "{line}");
                        }
                    }
                    cb(line);
                }
            });
        }

        if let Some(err) = stderr {
            let cb = on_log.clone();
            let lf = log_file.clone();
            thread::spawn(move || {
                let reader = BufReader::new(err);
                for line in reader.lines().map_while(Result::ok) {
                    if let Ok(mut f) = lf.lock() {
                        if let Some(file) = f.as_mut() {
                            let _ = writeln!(file, "{line}");
                        }
                    }
                    cb(line);
                }
            });
        }

        let child_arc = self.child.clone();
        let started_at = std::time::Instant::now();
        thread::spawn(move || {
            let mut accounted_secs: u64 = 0;
            loop {
                thread::sleep(std::time::Duration::from_millis(500));
                let elapsed = started_at.elapsed().as_secs();
                if elapsed.saturating_sub(accounted_secs) >= 60 {
                    let delta = elapsed - accounted_secs;
                    accounted_secs = elapsed;
                    on_tick(delta, elapsed);
                }
                let mut guard = child_arc.lock().unwrap();
                match guard.as_mut() {
                    Some(c) => match c.try_wait() {
                        Ok(Some(status)) => {
                            let code = status.code().unwrap_or(-1);
                            *guard = None;
                            drop(guard);
                            let total_session = started_at.elapsed().as_secs();
                            let delta = total_session.saturating_sub(accounted_secs);
                            on_exit(code, delta, total_session);
                            break;
                        }
                        Ok(None) => {}
                        Err(_) => {
                            *guard = None;
                            drop(guard);
                            let total_session = started_at.elapsed().as_secs();
                            let delta = total_session.saturating_sub(accounted_secs);
                            on_exit(-1, delta, total_session);
                            break;
                        }
                    },
                    None => {
                        drop(guard);
                        let total_session = started_at.elapsed().as_secs();
                        let delta = total_session.saturating_sub(accounted_secs);
                        on_exit(0, delta, total_session);
                        break;
                    }
                }
            }
        });

        Ok(())
    }
}

pub fn read_tail_log(larp_dir: &str, max_lines: usize) -> Vec<String> {
    let path = Path::new(larp_dir).join("logs").join("play.log");
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let all: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    if all.len() > max_lines {
        all[all.len() - max_lines..].to_vec()
    } else {
        all
    }
}
