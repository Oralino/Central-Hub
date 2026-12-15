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

/// Total and free physical RAM in MB. Also read by the RAM sampler (`ram`, T-063).
#[cfg(windows)]
pub(crate) fn read_ram() -> (u64, u64) {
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
pub(crate) fn read_ram() -> (u64, u64) {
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

/// Tauri command (T-123): the models Ollama has in memory now, for Home's "This computer";
/// `None` when Ollama didn't answer (not installed or not running). Read only.
#[tauri::command(async)]
pub fn ollama_loaded_models() -> Option<Vec<String>> {
    ollama::loaded_models(ollama::DEFAULT_BASE_URL, Duration::from_millis(800)).ok()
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

/// Tauri command (T-046): unloads other loaded local models (Ollama in memory, or hub-started
/// Strata runs) before switching models or loading another local one, freeing memory. Ollama
/// unloads are best-effort; returns the names or ids unloaded or stopped, or an error when a
/// Strata run did not stop in time (so the caller doesn't load a second model beside it).
#[tauri::command(async)]
pub fn unload_other_local_models(
    app: tauri::AppHandle,
    keep_source: Option<String>,
    keep_model: Option<String>,
) -> Result<Vec<String>, String> {
    use tauri::Manager;

    let mut unloaded = Vec::new();
    let keeps_ollama = keep_source.as_deref() == Some("ollama");
    let keep_ollama = keeps_ollama.then_some(keep_model.as_deref()).flatten();
    // Keeping "an Ollama model" without naming it: unload nothing rather than everything.
    let skip_ollama = keeps_ollama && keep_ollama.is_none();

    if !skip_ollama
        && let Ok(loaded) =
            ollama::loaded_models(ollama::DEFAULT_BASE_URL, Duration::from_millis(800))
    {
        for name in loaded {
            if keep_ollama.is_some_and(|k| ollama::same_model(&name, k))
                || !crate::chats::runs::valid_model(&name)
            {
                continue;
            }
            // Re-read right before each unload: earlier unloads can take seconds, and a run, job
            // or handoff writer may have started on this model since.
            if ollama_models_in_use(&app)
                .iter()
                .any(|u| ollama::same_model(&name, u))
            {
                continue;
            }
            if ollama::set_loaded(
                ollama::DEFAULT_BASE_URL,
                &name,
                false,
                Duration::from_secs(30),
            )
            .is_ok()
            {
                unloaded.push(name);
            }
        }
    }

    let keep_strata = (keep_source.as_deref() == Some("strata"))
        .then_some(keep_model.as_deref())
        .flatten();
    let rt = app.state::<crate::providers::strata_runtime::StrataRuntime>();
    unloaded.extend(rt.stop_other_hub_runs(&app, keep_strata)?);
    Ok(unloaded)
}

/// Ollama models in use right now: chat runs and switches in flight, non-terminal orchestrator
/// jobs, and the background handoff writer. Called by `unload_other_local_models` and
/// `chats::handoff::OllamaWriterGuard` before unloading a model.
pub(crate) fn ollama_models_in_use(app: &tauri::AppHandle) -> Vec<String> {
    use tauri::Manager;
    let mut in_use = app
        .state::<crate::chats::runs::ChatRuns>()
        .active_ollama_models();
    if let Some(m) = app
        .state::<crate::chats::ChatsState>()
        .handoffs
        .active_ollama_model()
    {
        in_use.push(m);
    }
    for job in app
        .state::<crate::orchestrator::OrchestratorState>()
        .list_jobs()
    {
        if job.status.is_terminal() {
            continue;
        }
        if !job.orchestrator_model.is_empty() {
            in_use.push(job.orchestrator_model);
        }
        for agent in job.agents {
            if agent.provider.eq_ignore_ascii_case("ollama") {
                in_use.push(agent.model);
            }
        }
    }
    in_use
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

/// Style words Windows puts in a font's registry name ("Segoe UI Semibold Italic"); the family is
/// what comes before them.
const FONT_STYLE_WORDS: [&str; 22] = [
    "Regular",
    "Bold",
    "Italic",
    "Oblique",
    "Light",
    "Semilight",
    "Semibold",
    "Medium",
    "Black",
    "Thin",
    "ExtraBold",
    "ExtraLight",
    "Heavy",
    "Demi",
    "DemiBold",
    "UltraBold",
    "Book",
    "Roman",
    "Narrow",
    "Condensed",
    "SemiCondensed",
    "Extra",
];

/// The font families in the output of `reg query ...\Fonts`: one value per line, named like
/// "Arial Bold Italic (TrueType)". Skips collections that list several families ("A & B") and
/// duplicates; sorted, case-insensitively. Pure, so it can be tested.
pub fn parse_font_families(out: &str) -> Vec<String> {
    let mut families: Vec<String> = Vec::new();
    for line in out.lines() {
        let line = line.trim();
        let Some(idx) = line.find("REG_") else {
            continue;
        };
        let name = line[..idx].trim();
        let name = name.rsplit_once(" (").map_or(name, |(n, _)| n).trim();
        if name.is_empty() || name.contains(" & ") {
            continue;
        }
        let mut words: Vec<&str> = name.split(' ').collect();
        while words.len() > 1 && words.last().is_some_and(|w| FONT_STYLE_WORDS.contains(w)) {
            words.pop();
        }
        let family = words.join(" ");
        if family.chars().count() <= 80
            && !family.chars().any(|c| c.is_control())
            && !families.iter().any(|f| f.eq_ignore_ascii_case(&family))
        {
            families.push(family);
        }
    }
    families.sort_by_key(|f| f.to_lowercase());
    families
}

/// Tauri command (T-089): the font families installed on this PC, for Appearance > Text. Read
/// from the registry's font list (machine and user); an empty list when it cannot be read.
#[tauri::command(async)]
pub fn list_system_fonts() -> Vec<String> {
    let mut all = String::new();
    for key in [
        r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts",
        r"HKCU\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts",
    ] {
        if let Ok(out) = process::run_collect(
            std::path::Path::new("reg"),
            vec!["query".into(), key.into()],
            Duration::from_secs(5),
            "reg",
        ) {
            all.push_str(&out);
            all.push('\n');
        }
    }
    parse_font_families(&all)
}

#[cfg(test)]
mod font_tests {
    use super::*;

    #[test]
    fn families_lose_style_words_and_duplicates() {
        let out = "HKEY_LOCAL_MACHINE\\X\\Fonts\n    Arial (TrueType)    REG_SZ    arial.ttf\n    Arial Bold Italic (TrueType)    REG_SZ    arialbi.ttf\n    Segoe UI Semibold (TrueType)    REG_SZ    seguisb.ttf\n    Cambria & Cambria Math (TrueType)    REG_SZ    cambria.ttc\n    Consolas (TrueType)    REG_SZ    consola.ttf\n";
        assert_eq!(parse_font_families(out), ["Arial", "Consolas", "Segoe UI"]);
    }
}
