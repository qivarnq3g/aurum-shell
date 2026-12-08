use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IconKind {
    Files,
    Install,
    Disk,
    Search,
    Archive,
    Repair,
    Boot,
    Health,
    Editor,
    Terminal,
    Monitor,
    Network,
    Unlock,
    Power,
    App,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DockPin {
    pub name: String,
    pub exe: String,
    pub args: String,
    pub kind: IconKind,
    pub accent: [u8; 3],
    pub match_names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolEntry {
    pub name: String,
    pub subtitle: String,
    pub exe: String,
    pub args: String,
    pub kind: IconKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IconStyle {
    Default,
    Dark,
    Clear,
}

impl Default for IconStyle {
    fn default() -> Self {
        Self::Default
    }
}

impl IconStyle {
    pub fn next(self) -> Self {
        match self {
            Self::Default => Self::Dark,
            Self::Dark => Self::Clear,
            Self::Clear => Self::Default,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Dark => "Dark",
            Self::Clear => "Clear Glass",
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShellConfig {
    pub glass_intensity: f32,
    pub dark_glass: bool,
    #[serde(default)]
    pub icon_style: IconStyle,
    pub auto_hide_dock: bool,
    pub hide_classic_taskbar: bool,
    #[serde(default = "default_true")]
    pub hide_desktop_icons: bool,
    #[serde(default = "default_true")]
    pub mac_window_chrome: bool,
    pub wallpaper_path: String,
    pub pins: Vec<DockPin>,
    pub tools: Vec<ToolEntry>,
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            glass_intensity: 0.78,
            dark_glass: true,
            icon_style: IconStyle::Default,
            auto_hide_dock: false,
            hide_classic_taskbar: true,
            hide_desktop_icons: true,
            mac_window_chrome: true,
            wallpaper_path: String::new(),
            pins: vec![
                DockPin {
                    name: "Finder".into(),
                    exe: "builtin:finder".into(),
                    args: String::new(),
                    kind: IconKind::Files,
                    accent: [42, 138, 255],
                    match_names: vec![],
                },
                DockPin {
                    name: "WinNTSetup".into(),
                    exe: r"X:\Program Files\WinNTSetup\WinNTSetup_x64.exe".into(),
                    args: String::new(),
                    kind: IconKind::Install,
                    accent: [232, 108, 46],
                    match_names: vec!["winntsetup_x64.exe".into(), "winntsetup.exe".into()],
                },
                DockPin {
                    name: "DiskGenius".into(),
                    exe: r"X:\Program Files\DiskGenius\DiskGenius.exe".into(),
                    args: String::new(),
                    kind: IconKind::Disk,
                    accent: [46, 178, 114],
                    match_names: vec!["diskgenius.exe".into()],
                },
                DockPin {
                    name: "Gonavo".into(),
                    exe: r"X:\Program Files\Gonavo\Gonavo.exe".into(),
                    args: String::new(),
                    kind: IconKind::Search,
                    accent: [240, 168, 40],
                    match_names: vec!["gonavo.exe".into(), "gonavo-launcher.exe".into()],
                },
                DockPin {
                    name: "7-Zip".into(),
                    exe: r"X:\Program Files\7-Zip\7zFM.exe".into(),
                    args: String::new(),
                    kind: IconKind::Archive,
                    accent: [108, 124, 150],
                    match_names: vec!["7zfm.exe".into()],
                },
                DockPin {
                    name: "DISM++".into(),
                    exe: r"X:\Program Files\DISM++\Dism++x64.exe".into(),
                    args: String::new(),
                    kind: IconKind::Repair,
                    accent: [86, 124, 244],
                    match_names: vec!["dism++x64.exe".into(), "dism++.exe".into()],
                },
                DockPin {
                    name: "Bootice".into(),
                    exe: r"X:\Program Files\BOOTICE\BOOTICE.exe".into(),
                    args: String::new(),
                    kind: IconKind::Boot,
                    accent: [214, 76, 98],
                    match_names: vec!["bootice.exe".into()],
                },
                DockPin {
                    name: "DiskInfo".into(),
                    exe: r"X:\Program Files\CrystalDiskInfo\DiskInfo64.exe".into(),
                    args: String::new(),
                    kind: IconKind::Health,
                    accent: [42, 188, 186],
                    match_names: vec!["diskinfo64.exe".into(), "diskinfo32.exe".into()],
                },
                DockPin {
                    name: "Notepad3".into(),
                    exe: r"X:\Program Files\Notepad3\Notepad3.exe".into(),
                    args: String::new(),
                    kind: IconKind::Editor,
                    accent: [100, 192, 92],
                    match_names: vec!["notepad3.exe".into()],
                },
                DockPin {
                    name: "Terminal".into(),
                    exe: "cmd.exe".into(),
                    args: String::new(),
                    kind: IconKind::Terminal,
                    accent: [42, 48, 60],
                    match_names: vec!["cmd.exe".into(), "conhost.exe".into(), "powershell.exe".into()],
                },
                DockPin {
                    name: "Activity Monitor".into(),
                    exe: "builtin:activity-monitor".into(),
                    args: String::new(),
                    kind: IconKind::Monitor,
                    accent: [34, 194, 142],
                    match_names: vec!["systeminformer.exe".into()],
                },
            ],
            tools: vec![
                ToolEntry {
                    name: "WinNTSetup".into(),
                    subtitle: "Cai Windows tu ISO/WIM".into(),
                    exe: r"X:\Program Files\WinNTSetup\WinNTSetup_x64.exe".into(),
                    args: String::new(),
                    kind: IconKind::Install,
                },
                ToolEntry {
                    name: "DiskGenius".into(),
                    subtitle: "Phan vung & cuu du lieu".into(),
                    exe: r"X:\Program Files\DiskGenius\DiskGenius.exe".into(),
                    args: String::new(),
                    kind: IconKind::Disk,
                },
                ToolEntry {
                    name: "NT6Repair".into(),
                    subtitle: "Sua khoi dong Windows".into(),
                    exe: r"X:\Program Files\NT6Repair\NT6Repair.exe".into(),
                    args: String::new(),
                    kind: IconKind::Boot,
                },
                ToolEntry {
                    name: "Login Unlocker".into(),
                    subtitle: "Mo khoa mat khau Windows".into(),
                    exe: r"X:\Program Files\WLU\WLU_x64.exe".into(),
                    args: String::new(),
                    kind: IconKind::Unlock,
                },
                ToolEntry {
                    name: "PENetwork".into(),
                    subtitle: "Ket noi mang LAN / Wi-Fi".into(),
                    exe: r"X:\Program Files\PENetwork\PENetwork.exe".into(),
                    args: String::new(),
                    kind: IconKind::Network,
                },
                ToolEntry {
                    name: "DISM++".into(),
                    subtitle: "Sua anh he thong & driver".into(),
                    exe: r"X:\Program Files\DISM++\Dism++x64.exe".into(),
                    args: String::new(),
                    kind: IconKind::Repair,
                },
                ToolEntry {
                    name: "Bootice".into(),
                    subtitle: "Chinh BCD / UEFI / MBR".into(),
                    exe: r"X:\Program Files\BOOTICE\BOOTICE.exe".into(),
                    args: String::new(),
                    kind: IconKind::Boot,
                },
                ToolEntry {
                    name: "CrystalDiskInfo".into(),
                    subtitle: "Kiem tra suc khoe o cung".into(),
                    exe: r"X:\Program Files\CrystalDiskInfo\DiskInfo64.exe".into(),
                    args: String::new(),
                    kind: IconKind::Health,
                },
                ToolEntry {
                    name: "Rufus".into(),
                    subtitle: "Tao USB boot Windows / Linux".into(),
                    exe: r"X:\Program Files\Rufus\rufus.exe".into(),
                    args: String::new(),
                    kind: IconKind::Install,
                },
                ToolEntry {
                    name: "WinDirStat".into(),
                    subtitle: "Quet dung luong o dia truc quan".into(),
                    exe: r"X:\Program Files\WinDirStat\WinDirStat.exe".into(),
                    args: String::new(),
                    kind: IconKind::Disk,
                },
                ToolEntry {
                    name: "SumatraPDF".into(),
                    subtitle: "Doc tai lieu PDF / CHM".into(),
                    exe: r"X:\Program Files\SumatraPDF\SumatraPDF.exe".into(),
                    args: String::new(),
                    kind: IconKind::Editor,
                },
                ToolEntry {
                    name: "Explorer++".into(),
                    subtitle: "Quan ly tep nang cao (Dark)".into(),
                    exe: r"X:\Program Files\Explorer++\Explorer++.exe".into(),
                    args: String::new(),
                    kind: IconKind::Files,
                },
                ToolEntry {
                    name: "Activity Monitor".into(),
                    subtitle: "Theo doi CPU, RAM & tien trinh".into(),
                    exe: "builtin:activity-monitor".into(),
                    args: String::new(),
                    kind: IconKind::Monitor,
                },
                ToolEntry {
                    name: "System Informer".into(),
                    subtitle: "Phan tich he thong chuyen sau".into(),
                    exe: r"X:\Program Files\SystemInformer\SystemInformer.exe".into(),
                    args: String::new(),
                    kind: IconKind::Monitor,
                },
                ToolEntry {
                    name: "DiskPart".into(),
                    subtitle: "Chia o bang dong lenh".into(),
                    exe: "cmd.exe".into(),
                    args: "/k diskpart".into(),
                    kind: IconKind::Disk,
                },
                ToolEntry {
                    name: "Registry Editor".into(),
                    subtitle: "Chinh sua Registry".into(),
                    exe: "regedit.exe".into(),
                    args: String::new(),
                    kind: IconKind::Repair,
                },
            ],
        }
    }
}

impl ShellConfig {
    pub fn config_path() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("golden-shell.json")))
            .unwrap_or_else(|| PathBuf::from("golden-shell.json"))
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<Self>(&raw) {
                cfg.glass_intensity = cfg.glass_intensity.clamp(0.0, 1.0);
                if cfg.pins.is_empty() {
                    cfg.pins = Self::default().pins;
                }
                if cfg.tools.is_empty() {
                    cfg.tools = Self::default().tools;
                }
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }
}

pub fn resolve_executable(configured: &str) -> String {
    if Path::new(configured).exists() {
        return configured.to_string();
    }
    if let Some(rest) = configured
        .strip_prefix(r"X:\Program Files\")
        .or_else(|| configured.strip_prefix(r"x:\Program Files\"))
    {
        if let Ok(pf) = std::env::var("ProgramFiles") {
            let candidate = Path::new(&pf).join(rest);
            if candidate.exists() {
                return candidate.to_string_lossy().into_owned();
            }
        }
        if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
            let candidate = Path::new(&pf86).join(rest);
            if candidate.exists() {
                return candidate.to_string_lossy().into_owned();
            }
        }
    }
    if !configured.contains('\\') && !configured.contains('/') {
        if let Ok(sr) = std::env::var("SystemRoot") {
            let candidate = Path::new(&sr).join("System32").join(configured);
            if candidate.exists() {
                return candidate.to_string_lossy().into_owned();
            }
        }
    }
    configured.to_string()
}

pub fn resolve_files_manager(_cfg: &ShellConfig) -> String {
    let epp = resolve_executable(r"X:\Program Files\Explorer++\Explorer++.exe");
    if Path::new(&epp).exists() {
        return epp;
    }
    "explorer.exe".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_has_expected_rescue_pins() {
        let cfg = ShellConfig::default();
        assert_eq!(cfg.pins.len(), 11);
        assert!(cfg.pins.iter().any(|p| p.name == "WinNTSetup"));
        assert!(cfg.pins.iter().any(|p| p.name == "DiskGenius"));
        assert!(cfg.pins.iter().any(|p| p.name == "Finder"));
        assert!(cfg.pins.iter().any(|p| p.name == "Activity Monitor"));
        assert!(cfg.hide_desktop_icons);
        assert!(cfg.glass_intensity >= 0.0 && cfg.glass_intensity <= 1.0);
    }

    #[test]
    fn config_roundtrips_json() {
        let cfg = ShellConfig::default();
        let json = serde_json::to_string(&cfg).expect("serialize");
        let parsed: ShellConfig = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed.pins.len(), cfg.pins.len());
        assert_eq!(parsed.tools.len(), cfg.tools.len());
    }
}
