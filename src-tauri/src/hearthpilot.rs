use crate::app_log;
use crate::card_db::CardDb;
use crate::models::{AppSettings, Deck};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const BRIDGE_SCRIPT_SOURCE: &str = include_str!("../assets/hearthpilot_bridge.py");
pub const HEARTHPILOT_GITHUB_PREFIX: &str = "https://github.com/AmazingAmbudance/HearthPilot";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HearthPilotEnvCheckItem {
    pub id: String,
    pub label: String,
    pub ok: bool,
    pub detail: String,
    pub hint_command: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HearthPilotEnvCheck {
    pub ready: bool,
    pub resolved_root: Option<String>,
    pub resolved_python: Option<String>,
    pub resolved_dotnet: Option<String>,
    pub resolved_checkpoint: Option<String>,
    pub cuda_available: bool,
    pub items: Vec<HearthPilotEnvCheckItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HearthPilotProfileEntry {
    pub id: String,
    pub label: String,
    pub deck_name: String,
    pub has_model: bool,
    pub is_auto: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HearthPilotWinrate {
    pub text: String,
    pub win_prob: Option<f64>,
    pub neural_win_prob: Option<f64>,
    pub tone: String, // "muted" | "good" | "mid" | "bad"
}

impl Default for HearthPilotWinrate {
    fn default() -> Self {
        Self {
            text: "预估胜率：--".to_string(),
            win_prob: None,
            neural_win_prob: None,
            tone: "muted".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HearthPilotCardChoice {
    pub card_id: String,
    pub name: String,
    pub cost: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HearthPilotMulliganView {
    pub keep: Vec<HearthPilotCardChoice>,
    pub replace: Vec<HearthPilotCardChoice>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HearthPilotChooseOption {
    pub index: usize,
    pub card_id: String,
    pub name: String,
    pub cost: i32,
    pub score_text: String,
    pub lethal: bool,
    pub is_best: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HearthPilotChooseView {
    pub source_name: String,
    pub options: Vec<HearthPilotChooseOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HearthPilotFollowUp {
    pub index: usize,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HearthPilotCandidate {
    pub text: String,
    pub score_text: String,
    pub is_best: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HearthPilotAdviseView {
    pub meta_line: Option<String>,
    pub reranker_changed: bool,
    pub next_step: Option<String>,
    pub follow_ups: Vec<HearthPilotFollowUp>,
    pub candidates: Vec<HearthPilotCandidate>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HearthPilotState {
    pub running: bool,
    pub model_ready: bool,
    pub phase: String, // "stopped" | "booting" | "ready" | "evaluating" | "error"
    pub dot_color: String, // "amber" | "emerald" | "rose"
    pub title: String,
    pub active_profile: String,
    pub active_profile_label: String,
    pub profiles: Vec<HearthPilotProfileEntry>,
    pub in_game: bool,
    pub paused_reason: Option<String>,
    pub posterior_text: String,
    pub winrate: HearthPilotWinrate,
    pub lethal_banner: Option<String>,
    pub response_kind: String, // "none" | "mulligan" | "choose" | "advise"
    pub mulligan: Option<HearthPilotMulliganView>,
    pub choose: Option<HearthPilotChooseView>,
    pub advise: Option<HearthPilotAdviseView>,
    pub footer: String,
    pub last_error: Option<String>,
    pub updated_at: i64,
}

impl Default for HearthPilotState {
    fn default() -> Self {
        Self {
            running: false,
            model_ready: false,
            phase: "stopped".to_string(),
            dot_color: "amber".to_string(),
            title: "HearthPilot 助手".to_string(),
            active_profile: "__hsbuddy_active__".to_string(),
            active_profile_label: "跟随 HSBuddy 卡组".to_string(),
            profiles: Vec::new(),
            in_game: false,
            paused_reason: None,
            posterior_text: "等待炉石对局".to_string(),
            winrate: HearthPilotWinrate::default(),
            lethal_banner: None,
            response_kind: "none".to_string(),
            mulligan: None,
            choose: None,
            advise: None,
            footer: "未启动（开启开关并启动炉石后自动预热）".to_string(),
            last_error: None,
            updated_at: now_ms(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveDeckPayload {
    pub name: String,
    pub deck_code: String,
    pub own_deck_cards: Vec<String>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(target_os = "windows")]
mod win_job {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;

    #[repr(C)]
    struct JobObjectBasicLimitInformation {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    struct IoCounters {
        read_operation_count: u64,
        write_operation_count: u64,
        other_operation_count: u64,
        read_transfer_count: u64,
        write_transfer_count: u64,
        other_transfer_count: u64,
    }

    #[repr(C)]
    struct JobObjectExtendedLimitInformation {
        basic_limit_information: JobObjectBasicLimitInformation,
        io_info: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: i32 = 9;

    extern "system" {
        fn CreateJobObjectW(lp_job_attributes: *mut c_void, lp_name: *const u16) -> *mut c_void;
        fn SetInformationJobObject(
            h_job: *mut c_void,
            job_object_information_class: i32,
            lp_job_object_information: *const c_void,
            cb_job_object_information_length: u32,
        ) -> i32;
        fn AssignProcessToJobObject(h_job: *mut c_void, h_process: *mut c_void) -> i32;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    pub struct JobGuard(*mut c_void);
    unsafe impl Send for JobGuard {}
    unsafe impl Sync for JobGuard {}

    impl JobGuard {
        pub fn attach(child: &Child) -> Option<Self> {
            unsafe {
                let job = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
                if job.is_null() {
                    return None;
                }
                let mut info: JobObjectExtendedLimitInformation = std::mem::zeroed();
                info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok_set = SetInformationJobObject(
                    job,
                    JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                    (&info as *const JobObjectExtendedLimitInformation).cast(),
                    std::mem::size_of::<JobObjectExtendedLimitInformation>() as u32,
                );
                if ok_set == 0 {
                    CloseHandle(job);
                    return None;
                }
                let proc_handle = child.as_raw_handle() as *mut c_void;
                let ok_assign = AssignProcessToJobObject(job, proc_handle);
                if ok_assign == 0 {
                    CloseHandle(job);
                    return None;
                }
                Some(Self(job))
            }
        }
    }

    impl Drop for JobGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CloseHandle(self.0);
                }
                self.0 = std::ptr::null_mut();
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LaunchSignature {
    root: String,
    python_path: String,
    device: String,
    logs_root: String,
}

struct RunningBridge {
    signature: LaunchSignature,
    child: Child,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    #[cfg(target_os = "windows")]
    _job: Option<win_job::JobGuard>,
}

pub struct HearthPilotManager {
    generation: u64,
    running: Option<RunningBridge>,
    state: Arc<Mutex<HearthPilotState>>,
    manual_keepalive_until: Option<Instant>,
    last_synced_deck: Option<Option<ActiveDeckPayload>>,
    last_paused: Option<(bool, Option<String>)>,
}

impl Default for HearthPilotManager {
    fn default() -> Self {
        Self {
            generation: 0,
            running: None,
            state: Arc::new(Mutex::new(HearthPilotState::default())),
            manual_keepalive_until: None,
            last_synced_deck: None,
            last_paused: None,
        }
    }
}

pub fn build_active_deck_payload(deck: Option<&Deck>, db: &CardDb) -> Option<ActiveDeckPayload> {
    let deck = deck?;
    let mut own_deck_cards = Vec::new();
    for entry in &deck.cards {
        if entry.sideboard_owner.is_some() {
            continue;
        }
        if let Some(info) = db.get_by_dbf(entry.dbf_id) {
            for _ in 0..entry.count {
                own_deck_cards.push(info.card_id.clone());
            }
        }
    }
    Some(ActiveDeckPayload {
        name: deck.name.clone(),
        deck_code: deck.deck_code.clone(),
        own_deck_cards,
    })
}

pub fn resolve_python_executable(root: &Path, custom_python: &str) -> Option<PathBuf> {
    let custom = custom_python.trim().trim_matches('"');
    if !custom.is_empty() {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return Some(p);
        }
        if p.is_dir() {
            for rel in ["python.exe", "Scripts/python.exe", "bin/python3", "bin/python"] {
                let cand = p.join(rel);
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
        return None;
    }

    for rel in [
        ".venv/Scripts/python.exe",
        "venv/Scripts/python.exe",
        ".venv/bin/python",
        "venv/bin/python",
    ] {
        let cand = root.join(rel);
        if cand.is_file() {
            return Some(cand);
        }
    }

    find_in_path(&["python.exe", "python", "python3"])
}

fn find_in_path(names: &[&str]) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in names {
            let cand = dir.join(name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

pub fn resolve_dotnet_executable() -> Option<PathBuf> {
    let binary = if cfg!(windows) { "dotnet.exe" } else { "dotnet" };
    if let Ok(root) = std::env::var("DOTNET_ROOT") {
        let cand = PathBuf::from(root).join(binary);
        if cand.is_file() {
            return Some(cand);
        }
    }
    if let Some(home) = dirs::home_dir() {
        let cand = home.join(".dotnet").join(binary);
        if cand.is_file() {
            return Some(cand);
        }
    }
    if cfg!(windows) {
        let prog = PathBuf::from(r"C:\Program Files\dotnet\dotnet.exe");
        if prog.is_file() {
            return Some(prog);
        }
    }
    find_in_path(&[binary, "dotnet"])
}

fn resolve_checkpoint_path(root: &Path) -> Option<PathBuf> {
    let client_dir = root.join("client");
    for cfg_name in ["config.json", "config.example.json"] {
        let cfg_path = client_dir.join(cfg_name);
        if let Ok(text) = std::fs::read_to_string(&cfg_path) {
            let clean = text.strip_prefix('\u{feff}').unwrap_or(&text);
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(clean) {
                if let Some(model_str) = val.get("model").and_then(|v| v.as_str()) {
                    let trimmed = model_str.trim();
                    if !trimmed.is_empty() {
                        let cand = client_dir.join(trimmed);
                        if cand.is_file() {
                            return Some(cand);
                        }
                    }
                }
            }
        }
    }

    let ckpt_dir = root.join("checkpoints");
    if let Ok(entries) = std::fs::read_dir(&ckpt_dir) {
        let mut pts: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("pt"))
                        .unwrap_or(false)
            })
            .collect();
        pts.sort();
        if let Some(first) = pts.into_iter().next() {
            return Some(first);
        }
    }
    None
}

fn run_command_capture(exe: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd.output().map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if out.status.success() {
        Ok(stdout)
    } else {
        Err(if !stderr.is_empty() { stderr } else { stdout })
    }
}

pub fn check_environment(
    root_dir: &str,
    custom_python: &str,
    device: &str,
) -> HearthPilotEnvCheck {
    let trimmed_root = root_dir.trim().trim_matches('"');
    let root_path = PathBuf::from(trimmed_root);
    let mut items = Vec::new();

    // 1. Repository root & core scripts
    let repo_ok = !trimmed_root.is_empty()
        && root_path.is_dir()
        && root_path.join("client").join("power_log_parser.py").is_file()
        && root_path.join("client").join("decision_client.py").is_file()
        && root_path.join("exp").join("autostone_advisor_bridge.py").is_file();

    items.push(HearthPilotEnvCheckItem {
        id: "repo".to_string(),
        label: "HearthPilot 项目目录".to_string(),
        ok: repo_ok,
        detail: if repo_ok {
            "已识别 client/ 与 exp/ 核心脚本".to_string()
        } else if trimmed_root.is_empty() {
            "请先填写或选择本地 HearthPilot 根目录".to_string()
        } else {
            "目录缺少 client/power_log_parser.py 或 exp/autostone_advisor_bridge.py".to_string()
        },
        hint_command: if repo_ok {
            None
        } else {
            Some("git clone https://github.com/AmazingAmbudance/HearthPilot.git".to_string())
        },
    });

    // 2. Python + PyTorch + numpy
    let resolved_py = resolve_python_executable(&root_path, custom_python);
    let mut cuda_available = false;
    let (py_ok, py_detail, py_hint) = match &resolved_py {
        None => (
            false,
            if custom_python.trim().is_empty() {
                "未找到 Python（可在高级设置中指定 venv / conda 的 python.exe）".to_string()
            } else {
                "指定的 Python 路径不存在".to_string()
            },
            Some("python -m pip install -r requirements.txt".to_string()),
        ),
        Some(py_exe) => {
            let probe = "import json, sys; import torch, numpy; print(json.dumps({'py': sys.version.split()[0], 'torch': torch.__version__, 'cuda': bool(torch.cuda.is_available())}))";
            match run_command_capture(py_exe, &["-c", probe]) {
                Ok(out) => {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&out) {
                        let py_ver = val["py"].as_str().unwrap_or("?");
                        let torch_ver = val["torch"].as_str().unwrap_or("?");
                        cuda_available = val["cuda"].as_bool().unwrap_or(false);
                        let cuda_note = if cuda_available {
                            "CUDA 可用"
                        } else if device == "cuda" {
                            "当前未检测到 CUDA（建议切回 auto 或 cpu）"
                        } else {
                            "CPU 模式"
                        };
                        (
                            true,
                            format!("Python {py_ver} · PyTorch {torch_ver} · {cuda_note}"),
                            None,
                        )
                    } else {
                        (true, "Python 与 PyTorch 可正常导入".to_string(), None)
                    }
                }
                Err(_) => (
                    false,
                    "已找到 Python，但缺少 torch 或 numpy 依赖".to_string(),
                    Some("python -m pip install -r requirements.txt".to_string()),
                ),
            }
        }
    };
    items.push(HearthPilotEnvCheckItem {
        id: "python".to_string(),
        label: "Python 与 PyTorch 依赖".to_string(),
        ok: py_ok,
        detail: py_detail,
        hint_command: py_hint,
    });

    // 3. .NET 10 runtime / SDK
    let resolved_dotnet = resolve_dotnet_executable();
    let (dotnet_ok, dotnet_detail, dotnet_hint) = match &resolved_dotnet {
        None => (
            false,
            "未检测到 dotnet（需要 .NET 10 SDK）".to_string(),
            Some("winget install Microsoft.DotNet.SDK.10".to_string()),
        ),
        Some(dn) => match run_command_capture(dn, &["--version"]) {
            Ok(ver) => {
                let is_v10 = ver.starts_with("10.");
                (
                    is_v10,
                    if is_v10 {
                        format!("已检测到 .NET SDK {ver}")
                    } else {
                        format!("检测到 .NET {ver}，HearthPilot 需要 .NET 10 SDK")
                    },
                    if is_v10 {
                        None
                    } else {
                        Some("winget install Microsoft.DotNet.SDK.10".to_string())
                    },
                )
            }
            Err(_) => (
                false,
                "找到 dotnet 但执行 --version 失败".to_string(),
                Some("winget install Microsoft.DotNet.SDK.10".to_string()),
            ),
        },
    };
    items.push(HearthPilotEnvCheckItem {
        id: "dotnet".to_string(),
        label: ".NET 10 运行环境".to_string(),
        ok: dotnet_ok,
        detail: dotnet_detail,
        hint_command: dotnet_hint,
    });

    // 4. Built Experiment.dll
    let dll_path = root_path
        .join("exp")
        .join("bin")
        .join("Release")
        .join("net10.0")
        .join("Experiment.dll");
    let dll_ok = repo_ok && dll_path.is_file();
    items.push(HearthPilotEnvCheckItem {
        id: "dll".to_string(),
        label: "FasterStone 模拟器（Experiment.dll）".to_string(),
        ok: dll_ok,
        detail: if dll_ok {
            "已编译 Release/net10.0/Experiment.dll".to_string()
        } else {
            "尚未构建 Experiment.dll，请在 HearthPilot 根目录执行编译命令".to_string()
        },
        hint_command: if dll_ok {
            None
        } else {
            Some("dotnet build exp/Experiment.csproj -c Release".to_string())
        },
    });

    // 5. Model checkpoint (.pt)
    let resolved_ckpt = if repo_ok {
        resolve_checkpoint_path(&root_path)
    } else {
        None
    };
    let ckpt_ok = resolved_ckpt.is_some();
    let ckpt_name = resolved_ckpt
        .as_ref()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("");
    items.push(HearthPilotEnvCheckItem {
        id: "checkpoint".to_string(),
        label: "模型权重文件（.pt）".to_string(),
        ok: ckpt_ok,
        detail: if ckpt_ok {
            format!("已检测到权重：{ckpt_name}")
        } else {
            "未在 checkpoints/ 下找到 .pt 模型权重，请从 GitHub Releases 下载并放入 checkpoints/"
                .to_string()
        },
        hint_command: None,
    });

    let ready = items.iter().all(|i| i.ok);
    HearthPilotEnvCheck {
        ready,
        resolved_root: if repo_ok {
            Some(root_path.to_string_lossy().to_string())
        } else {
            None
        },
        resolved_python: resolved_py.map(|p| p.to_string_lossy().to_string()),
        resolved_dotnet: resolved_dotnet.map(|p| p.to_string_lossy().to_string()),
        resolved_checkpoint: resolved_ckpt.map(|p| p.to_string_lossy().to_string()),
        cuda_available,
        items,
    }
}

pub fn open_plugin_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if !trimmed.starts_with(HEARTHPILOT_GITHUB_PREFIX)
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("仅允许打开 HearthPilot 官方 GitHub 页面".to_string());
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", trimmed])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("无法打开浏览器: {e}"))?;
        return Ok(());
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = trimmed;
        Err("当前仅支持 Windows 平台打开外部链接".to_string())
    }
}

pub fn pick_local_path(mode: &str, initial_dir: Option<&str>) -> Result<Option<String>, String> {
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (mode, initial_dir);
        return Err("当前仅支持 Windows 文件选择框".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        let init_clean = initial_dir
            .map(|s| s.trim().trim_matches('"'))
            .filter(|s| !s.is_empty() && Path::new(s).exists())
            .unwrap_or("");
        let ps_init = init_clean.replace('\'', "''");

        let script = match mode {
            "folder" => format!(
                "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); \
                 Add-Type -AssemblyName System.Windows.Forms; \
                 $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
                 $d.Description = '选择 HearthPilot 仓库根目录'; \
                 $d.UseDescriptionForTitle = $true; \
                 if ('{ps_init}' -ne '') {{ $d.SelectedPath = '{ps_init}' }}; \
                 if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ [Console]::Write($d.SelectedPath) }}"
            ),
            "python" => format!(
                "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); \
                 Add-Type -AssemblyName System.Windows.Forms; \
                 $d = New-Object System.Windows.Forms.OpenFileDialog; \
                 $d.Title = '选择 Python 可执行文件 (python.exe)'; \
                 $d.Filter = 'Python (python.exe)|python.exe|Executable (*.exe)|*.exe|All files (*.*)|*.*'; \
                 if ('{ps_init}' -ne '') {{ $d.InitialDirectory = '{ps_init}' }}; \
                 if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ [Console]::Write($d.FileName) }}"
            ),
            "log_file" => format!(
                "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); \
                 Add-Type -AssemblyName System.Windows.Forms; \
                 $d = New-Object System.Windows.Forms.OpenFileDialog; \
                 $d.Title = '选择炉石 Power.log 进行离线回放测试'; \
                 $d.Filter = 'Power.log (*.log)|*.log|All files (*.*)|*.*'; \
                 if ('{ps_init}' -ne '') {{ $d.InitialDirectory = '{ps_init}' }}; \
                 if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ [Console]::Write($d.FileName) }}"
            ),
            _ => return Err("不支持的路径选择模式".to_string()),
        };

        let out = Command::new("powershell.exe")
            .args(["-NoProfile", "-STA", "-Command", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("无法打开选择窗口: {e}"))?;

        if !out.status.success() {
            return Err("文件选择框未能正常完成".to_string());
        }
        let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if chosen.is_empty() {
            Ok(None)
        } else {
            Ok(Some(chosen))
        }
    }
}

fn ensure_bridge_script(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = crate::app_data_root(app).join("plugins");
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建插件脚本目录: {e}"))?;
    let script_path = dir.join("hearthpilot_bridge.py");
    let needs_write = match std::fs::read_to_string(&script_path) {
        Ok(existing) => existing != BRIDGE_SCRIPT_SOURCE,
        Err(_) => true,
    };
    if needs_write {
        std::fs::write(&script_path, BRIDGE_SCRIPT_SOURCE)
            .map_err(|e| format!("无法写入桥接脚本: {e}"))?;
    }
    Ok(script_path)
}

impl HearthPilotManager {
    pub fn snapshot(&self) -> HearthPilotState {
        self.state.lock().unwrap().clone()
    }

    pub fn touch_manual_keepalive(&mut self, duration: Duration) {
        self.manual_keepalive_until = Some(Instant::now() + duration);
    }

    fn is_manual_keepalive_active(&mut self) -> bool {
        if let Some(until) = self.manual_keepalive_until {
            if Instant::now() < until {
                return true;
            }
            self.manual_keepalive_until = None;
        }
        false
    }

    pub fn stop(&mut self, app: Option<&AppHandle>) {
        self.manual_keepalive_until = None;
        self.last_synced_deck = None;
        self.last_paused = None;
        if let Some(mut running) = self.running.take() {
            app_log::info("hearthpilot", "Stopping HearthPilot bridge process");
            if let Ok(mut guard) = running.stdin.lock() {
                if let Some(mut stdin) = guard.take() {
                    let _ = writeln!(stdin, r#"{{"cmd":"shutdown"}}"#);
                    let _ = stdin.flush();
                }
            }
            let _ = running.child.kill();
            let _ = running.child.wait();
            #[cfg(target_os = "windows")]
            drop(running._job);
        }

        let next = HearthPilotState::default();
        *self.state.lock().unwrap() = next.clone();
        if let Some(app) = app {
            let _ = app.emit("hearthpilot-state-updated", &next);
        }
    }

    pub fn sync_lifecycle(
        &mut self,
        app: &AppHandle,
        settings: &AppSettings,
        hs_running: bool,
        in_game: bool,
        is_standard_match: bool,
        active_deck: Option<ActiveDeckPayload>,
    ) {
        // Reap unexpectedly exited child process
        let mut exited_unexpectedly = false;
        if let Some(running) = self.running.as_mut() {
            if let Ok(Some(_status)) = running.child.try_wait() {
                exited_unexpectedly = true;
            }
        }
        if exited_unexpectedly {
            self.running = None;
            self.last_synced_deck = None;
            self.last_paused = None;
        }

        let enabled = settings.hearthpilot_enabled;
        let root_trimmed = settings.hearthpilot_root.trim().trim_matches('"').to_string();
        let manual_active = self.is_manual_keepalive_active();
        let should_run = !root_trimmed.is_empty() && ((enabled && hs_running) || manual_active);

        if !should_run {
            if self.running.is_some() {
                self.stop(Some(app));
            } else {
                // Keep idle footer informative when enabled & waiting for game
                let expected_footer = if !enabled {
                    "未启用"
                } else if root_trimmed.is_empty() {
                    "请先填写 HearthPilot 根目录"
                } else {
                    "已就绪待机（启动《炉石传说》后自动预热引擎）"
                };
                let mut changed = false;
                let snap = {
                    let mut st = self.state.lock().unwrap();
                    if st.phase == "stopped" && st.footer != expected_footer {
                        st.footer = expected_footer.to_string();
                        st.updated_at = now_ms();
                        changed = true;
                    }
                    st.clone()
                };
                if changed {
                    let _ = app.emit("hearthpilot-state-updated", &snap);
                }
            }
            return;
        }

        let logs_root = crate::log_watcher::find_latest_session_dir()
            .0
            .to_string_lossy()
            .to_string();
        let target_sig = LaunchSignature {
            root: root_trimmed.clone(),
            python_path: settings.hearthpilot_python_path.trim().to_string(),
            device: settings.hearthpilot_device.trim().to_lowercase(),
            logs_root: logs_root.clone(),
        };

        let need_spawn = match &self.running {
            Some(r) => r.signature != target_sig,
            None => true,
        };

        if need_spawn {
            if self.running.is_some() {
                self.stop(None);
            }
            if let Err(err) = self.spawn_bridge(app, target_sig, active_deck.clone()) {
                let snap = {
                    let mut st = self.state.lock().unwrap();
                    st.running = false;
                    st.model_ready = false;
                    st.phase = "error".to_string();
                    st.dot_color = "rose".to_string();
                    st.last_error = Some(err.clone());
                    st.footer = err;
                    st.updated_at = now_ms();
                    st.clone()
                };
                let _ = app.emit("hearthpilot-state-updated", &snap);
                return;
            }
            self.last_synced_deck = Some(active_deck.clone());
            self.last_paused = None;
        }

        // Sync active deck when changed
        if self.last_synced_deck.as_ref() != Some(&active_deck) {
            let cmd = serde_json::json!({
                "cmd": "sync_active_deck",
                "deck": active_deck,
            });
            if self.send_json(&cmd).is_ok() {
                self.last_synced_deck = Some(active_deck);
            }
        }

        // Sync non-Standard format pause state
        let paused = in_game && !is_standard_match;
        let reason = if paused {
            Some("仅支持标准模式，当前非标准对局已暂停".to_string())
        } else {
            None
        };
        let target_pause = (paused, reason.clone());
        if self.last_paused.as_ref() != Some(&target_pause) {
            let cmd = serde_json::json!({
                "cmd": "set_paused",
                "paused": paused,
                "reason": reason,
            });
            if self.send_json(&cmd).is_ok() {
                self.last_paused = Some(target_pause);
            }
        }
    }

    fn spawn_bridge(
        &mut self,
        app: &AppHandle,
        sig: LaunchSignature,
        initial_deck: Option<ActiveDeckPayload>,
    ) -> Result<(), String> {
        let root_path = PathBuf::from(&sig.root);
        if !root_path.join("client").join("power_log_parser.py").is_file() {
            return Err("HearthPilot 根目录无效，请先完成环境体检".to_string());
        }
        let python_exe = resolve_python_executable(&root_path, &sig.python_path)
            .ok_or_else(|| "未找到 Python 可执行文件，请在高级设置中指定路径".to_string())?;
        let script_path = ensure_bridge_script(app)?;

        let mut cmd = Command::new(&python_exe);
        cmd.arg("-u")
            .arg(&script_path)
            .arg("--hp-root")
            .arg(&root_path)
            .arg("--logs-root")
            .arg(&sig.logs_root)
            .arg("--device")
            .arg(if sig.device.is_empty() {
                "auto"
            } else {
                &sig.device
            })
            .env("PYTHONIOENCODING", "utf-8")
            .env("PYTHONUTF8", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        if let Some(dotnet_exe) = resolve_dotnet_executable() {
            if let Some(dotnet_dir) = dotnet_exe.parent() {
                cmd.env("DOTNET_ROOT", dotnet_dir);
            }
        }

        if let Some(deck) = initial_deck {
            if let Ok(json) = serde_json::to_string(&deck) {
                cmd.arg("--active-deck-json").arg(json);
            }
        }

        #[cfg(target_os = "windows")]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("无法启动 HearthPilot 桥接进程: {e}"))?;

        #[cfg(target_os = "windows")]
        let job = win_job::JobGuard::attach(&child);

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "无法打开桥接进程标准输入".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "无法打开桥接进程标准输出".to_string())?;
        let stderr = child.stderr.take();

        self.generation = self.generation.wrapping_add(1);
        let gen = self.generation;
        app_log::info(
            "hearthpilot",
            format!("Started HearthPilot bridge (gen={gen}, device={})", sig.device),
        );

        let booting_state = {
            let mut st = self.state.lock().unwrap();
            *st = HearthPilotState {
                running: true,
                model_ready: false,
                phase: "booting".to_string(),
                dot_color: "amber".to_string(),
                footer: "正在启动 HearthPilot 引擎…".to_string(),
                updated_at: now_ms(),
                ..HearthPilotState::default()
            };
            st.clone()
        };
        let _ = app.emit("hearthpilot-state-updated", &booting_state);

        let state_arc = Arc::clone(&self.state);
        let app_clone = app.clone();
        std::thread::Builder::new()
            .name(format!("hearthpilot-stdout-{gen}"))
            .spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
                        continue;
                    };
                    if val.get("event").and_then(|v| v.as_str()) == Some("state") {
                        if let Some(st_val) = val.get("state") {
                            if let Ok(parsed) =
                                serde_json::from_value::<HearthPilotState>(st_val.clone())
                            {
                                *state_arc.lock().unwrap() = parsed.clone();
                                let _ = app_clone.emit("hearthpilot-state-updated", &parsed);
                            }
                        }
                    }
                }
            })
            .ok();

        if let Some(stderr) = stderr {
            std::thread::Builder::new()
                .name(format!("hearthpilot-stderr-{gen}"))
                .spawn(move || {
                    let reader = BufReader::new(stderr);
                    for line in reader.lines().map_while(Result::ok) {
                        let trimmed = line.trim();
                        if !trimmed.is_empty() {
                            let safe: String = trimmed.chars().take(240).collect();
                            app_log::warn("hearthpilot", format!("bridge stderr: {safe}"));
                        }
                    }
                })
                .ok();
        }

        self.running = Some(RunningBridge {
            signature: sig,
            child,
            stdin: Arc::new(Mutex::new(Some(stdin))),
            #[cfg(target_os = "windows")]
            _job: job,
        });
        Ok(())
    }

    pub fn send_json(&self, value: &serde_json::Value) -> Result<(), String> {
        let Some(running) = &self.running else {
            return Err("HearthPilot 引擎尚未启动".to_string());
        };
        let line = serde_json::to_string(value).map_err(|e| e.to_string())?;
        let mut guard = running.stdin.lock().unwrap();
        let Some(stdin) = guard.as_mut() else {
            return Err("HearthPilot 通信管道已关闭".to_string());
        };
        writeln!(stdin, "{line}").map_err(|e| format!("写入桥接命令失败: {e}"))?;
        stdin.flush().map_err(|e| format!("刷新桥接命令失败: {e}"))?;
        Ok(())
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_plugin_url_rejects_untrusted_origins() {
        assert!(open_plugin_url("https://evil.example.com/HearthPilot").is_err());
        assert!(open_plugin_url("https://github.com/AmazingAmbudance/HearthPilot && calc").is_err());
        assert!(open_plugin_url("file:///C:/Windows/notepad.exe").is_err());
    }

    #[test]
    fn check_environment_reports_missing_files_cleanly() {
        let tmp = std::env::temp_dir().join(format!("hsbuddy-hp-test-{}", now_ms()));
        let _ = std::fs::create_dir_all(tmp.join("client"));
        let _ = std::fs::create_dir_all(tmp.join("exp"));
        let _ = std::fs::write(tmp.join("client/power_log_parser.py"), "");
        let _ = std::fs::write(tmp.join("client/decision_client.py"), "");
        let _ = std::fs::write(tmp.join("exp/autostone_advisor_bridge.py"), "");

        let check = check_environment(&tmp.to_string_lossy(), "", "auto");
        assert!(!check.ready);
        assert!(check.items.iter().any(|i| i.id == "repo" && i.ok));
        assert!(check.items.iter().any(|i| i.id == "dll" && !i.ok));
        assert!(check.items.iter().any(|i| i.id == "checkpoint" && !i.ok));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn hearthpilot_state_default_serializes_with_camel_case() {
        let st = HearthPilotState::default();
        let val = serde_json::to_value(&st).unwrap();
        assert_eq!(val["modelReady"], false);
        assert_eq!(val["dotColor"], "amber");
        assert_eq!(val["responseKind"], "none");
        assert_eq!(val["winrate"]["tone"], "muted");
    }
}
