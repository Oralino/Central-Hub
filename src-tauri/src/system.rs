//! "This computer" readings for the context panel (T-039): graphics memory from `nvidia-smi`,
//! RAM from `GlobalMemoryStatusEx`, and how much memory a picked local model needs (Ollama's
//! model size, Strata's model files). The UI polls `system_memory` every 2 s only while the
//! card is on screen, so nothing here runs in the background.

use std::path::PathBuf;
use std::time::Duration;

use serde::Serialize;

use crate::providers::{ollama, process, strata};

const MB: u64 = 1024 * 1024;
/// `nvidia-smi` answers in well under a second; past this the card says it couldn't read it.
const GPU_TIMEOUT: Duration = Duration::from_secs(3);
/// `strata models inspect` starts Python, so it gets longer.
const STRATA_TIMEOUT: Duration = Duration::from_secs(20);

/// One graphics card, in MiB as `nvidia-smi` reports them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    pub name: String,
    pub total_mb: u64,
    pub free_mb: u64,
}

/// One reading for the card. `gpus` is empty when no card could be read; `gpu_note` says why.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemorySnapshot {
    pub gpus: Vec<Gpu>,
    pub gpu_note: Option<String>,
    pub ram_total_mb: u64,
    pub ram_free_mb: u64,
}

/// Where a model's memory need has to fit: Ollama loads into graphics memory; Strata's figure
/// is graphics memory and RAM together, as Strata's own "Needs N GB of memory" is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NeedScope {
    Graphics,
    Combined,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelNeed {
    pub bytes: u64,
    pub scope: NeedScope,
}

/// Parses `nvidia-smi --query-gpu=name,memory.total,memory.free --format=csv,noheader,nounits`:
/// one card per line, MiB values. Lines that don't parse are skipped.
pub fn parse_nvidia_smi(out: &str) -> Vec<Gpu> {
    out.lines()
        .filter_map(|line| {
            let mut parts = line.rsplitn(3, ',').map(str::trim);
            let free_mb = parts.next()?.parse().ok()?;
            let total_mb = parts.next()?.parse().ok()?;
            let name = parts.next()?.to_string();
            (!name.is_empty()).then_some(Gpu {
                name,
                total_mb,
                free_mb,
            })
        })
        .collect()
}

/// `nvidia-smi` from System32, where the NVIDIA driver installs it; else whatever PATH finds.
fn nvidia_smi() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join(r"System32\nvidia-smi.exe"))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("nvidia-smi"))
}

fn read_gpus() -> Result<Vec<Gpu>, String> {
    let args = [
        "--query-gpu=name,memory.total,memory.free",
        "--format=csv,noheader,nounits",
    ];
    let out = process::run_collect(
        &nvidia_smi(),
        args.iter().map(Into::into).collect(),
        GPU_TIMEOUT,
        "nvidia-smi",
    )?;
    Ok(parse_nvidia_smi(&out))
}

#[cfg(windows)]
fn read_ram() -> (u64, u64) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: a plain struct for the call to fill; dwLength must be set first.
    unsafe {
        let mut status: MEMORYSTATUSEX = std::mem::zeroed();
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut status) == 0 {
            return (0, 0);
        }
        (status.ullTotalPhys / MB, status.ullAvailPhys / MB)
    }
}

#[cfg(not(windows))]
fn read_ram() -> (u64, u64) {
    (0, 0)
}

/// Tauri command (T-039): graphics memory and RAM right now. Called every 2 s by
/// `ThisComputerCard` while it's visible.
#[tauri::command(async)]
pub fn system_memory() -> MemorySnapshot {
    let (ram_total_mb, ram_free_mb) = read_ram();
    let (gpus, gpu_note) = match read_gpus() {
        Ok(g) if !g.is_empty() => (g, None),
        Ok(_) => (
            Vec::new(),
            Some("nvidia-smi listed no graphics card.".into()),
        ),
        Err(_) => (
            Vec::new(),
            Some("The graphics card's memory can't be read on this PC.".into()),
        ),
    };
    MemorySnapshot {
        gpus,
        gpu_note,
        ram_total_mb,
        ram_free_mb,
    }
}

/// Tauri command (T-039): how much memory `model` on `source` needs, or `None` when it isn't
/// known (another source, a model that isn't installed, a CLI that didn't answer). Called
/// once per picked model by `ThisComputerCard`.
#[tauri::command(async)]
pub fn model_memory_need(source: String, model: String) -> Option<ModelNeed> {
    match source.as_str() {
        "ollama" => ollama::list_models(ollama::DEFAULT_BASE_URL, Duration::from_secs(2))
            .ok()?
            .into_iter()
            // The sidebar tag drops ":latest" (`ChatBackend::label`), so both forms match.
            .find(|m| m.name == model || m.name.strip_suffix(":latest") == Some(&model))?
            .size
            .map(|bytes| ModelNeed {
                bytes,
                scope: NeedScope::Graphics,
            }),
        "strata" => {
            let bin = strata::find_strata()?;
            let size = strata::model_size(&bin, &model, STRATA_TIMEOUT).ok()?;
            Some(ModelNeed {
                bytes: size.bytes,
                scope: NeedScope::Combined,
            })
        }
        _ => None,
    }
}

/// Tauri command (T-041): whether Ollama has `model` in memory now, or `None` when Ollama
/// didn't answer. Polled with `system_memory` by `ThisComputerCard` for its Load switch.
#[tauri::command(async)]
pub fn ollama_loaded(model: String) -> Option<bool> {
    if !crate::chats::runs::valid_model(&model) {
        return None;
    }
    ollama::is_loaded(ollama::DEFAULT_BASE_URL, &model, Duration::from_millis(800)).ok()
}

/// Tauri command (T-041): loads or unloads `model` in Ollama for the card's Load switch and
/// returns once done. A load reads the whole model into memory, so it may take a minute.
#[tauri::command(async)]
pub fn ollama_set_loaded(model: String, loaded: bool) -> Result<(), String> {
    if !crate::chats::runs::valid_model(&model) {
        return Err("This model name isn't one the hub can send to Ollama.".into());
    }
    ollama::set_loaded(
        ollama::DEFAULT_BASE_URL,
        &model,
        loaded,
        Duration::from_secs(300),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nvidia_smi_lines() {
        let out = "NVIDIA GeForce RTX 5080, 16303, 12077\n\nbad line\nTesla, P40, 24576, 24000\n";
        assert_eq!(
            parse_nvidia_smi(out),
            vec![
                Gpu {
                    name: "NVIDIA GeForce RTX 5080".into(),
                    total_mb: 16303,
                    free_mb: 12077,
                },
                // A comma in the card's name stays part of the name.
                Gpu {
                    name: "Tesla, P40".into(),
                    total_mb: 24576,
                    free_mb: 24000,
                },
            ]
        );
    }

    #[test]
    fn nvidia_smi_errors_give_no_cards() {
        assert!(
            parse_nvidia_smi("NVIDIA-SMI has failed because it couldn't communicate").is_empty()
        );
        assert!(parse_nvidia_smi("").is_empty());
    }

    #[test]
    fn reads_this_pcs_ram() {
        let (total, free) = read_ram();
        if cfg!(windows) {
            assert!(total > 0 && free <= total);
        }
    }
}
