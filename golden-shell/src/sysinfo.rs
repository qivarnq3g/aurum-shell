use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows_sys::Win32::Foundation::{
    CloseHandle, BOOL, FILETIME, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, RECT,
};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
    TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ,
};
use windows_sys::Win32::System::Shutdown::{
    ExitWindowsEx, EWX_FORCEIFHUNG, EWX_REBOOT, EWX_SHUTDOWN, SHTDN_REASON_MAJOR_OTHER,
};
use windows_sys::Win32::System::SystemInformation::{
    GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetProcessTimes, GetSystemTimes, OpenProcess,
    OpenProcessToken, QueryFullProcessImageNameW, TerminateProcess,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetAncestor, GetForegroundWindow, GetSystemMetrics,
    GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
    IsIconic, IsWindow, IsWindowVisible, IsZoomed, SetForegroundWindow, SetWindowPos, ShowWindow,
    SystemParametersInfoW, EVENT_OBJECT_DESTROY, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW,
    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MOVESIZEEND, GA_ROOT, GWL_EXSTYLE, GWL_STYLE, GW_OWNER,
    SM_CXSCREEN, SM_CYSCREEN, SPIF_SENDCHANGE, SPI_GETWORKAREA, SPI_SETWORKAREA, SWP_NOACTIVATE,
    SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWNA, SW_SHOWNORMAL,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WS_CAPTION, WS_CHILD, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_THICKFRAME,
};

pub fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

pub fn screen_size() -> (i32, i32) {
    unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
}

pub struct MemoryInfo {
    pub used_gb: f32,
    pub total_gb: f32,
}

pub fn memory_info() -> MemoryInfo {
    let mut ms: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    ms.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    let ok = unsafe { GlobalMemoryStatusEx(&mut ms) };
    if ok == 0 || ms.ullTotalPhys == 0 {
        return MemoryInfo {
            used_gb: 0.0,
            total_gb: 0.0,
        };
    }
    let total = ms.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0);
    let used = (ms.ullTotalPhys.saturating_sub(ms.ullAvailPhys)) as f64 / (1024.0 * 1024.0 * 1024.0);
    MemoryInfo {
        used_gb: used as f32,
        total_gb: total as f32,
    }
}

pub fn formatted_clock() -> String {
    let mut st = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut st) };
    let days = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let dow = days.get(st.wDayOfWeek as usize).copied().unwrap_or("Day");
    let mon = months
        .get(st.wMonth.saturating_sub(1) as usize)
        .copied()
        .unwrap_or("Mon");
    format!(
        "{} {} {}  {:02}:{:02}",
        dow, mon, st.wDay, st.wHour, st.wMinute
    )
}

#[derive(Debug, Clone)]
pub struct DriveInfo {
    pub root: String,
    pub label: String,
    pub free_gb: f64,
    pub total_gb: f64,
    pub kind_label: &'static str,
}

pub fn list_drives() -> Vec<DriveInfo> {
    let mut buf = [0u16; 512];
    let len = unsafe { GetLogicalDriveStringsW(buf.len() as u32, buf.as_mut_ptr()) } as usize;
    if len == 0 || len >= buf.len() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut start = 0;
    for i in 0..len {
        if buf[i] == 0 {
            if i > start {
                let slice = &buf[start..=i];
                let root = String::from_utf16_lossy(&buf[start..i]);
                let dt = unsafe { GetDriveTypeW(slice.as_ptr()) };
                let kind_label = match dt {
                    2 => "USB",
                    3 => "Disk",
                    4 => "Net",
                    5 => "ISO",
                    6 => "RAM",
                    _ => "Vol",
                };
                let mut vol_name = [0u16; 128];
                let mut label = String::new();
                let ok_vol = unsafe {
                    GetVolumeInformationW(
                        slice.as_ptr(),
                        vol_name.as_mut_ptr(),
                        vol_name.len() as u32,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        0,
                    )
                };
                if ok_vol != 0 {
                    let end = vol_name.iter().position(|&c| c == 0).unwrap_or(0);
                    label = String::from_utf16_lossy(&vol_name[..end]);
                }
                let mut free_avail = 0u64;
                let mut total_bytes = 0u64;
                let mut total_free = 0u64;
                let ok_space = unsafe {
                    GetDiskFreeSpaceExW(
                        slice.as_ptr(),
                        &mut free_avail,
                        &mut total_bytes,
                        &mut total_free,
                    )
                };
                if ok_space != 0 && total_bytes > 0 {
                    out.push(DriveInfo {
                        root,
                        label,
                        free_gb: free_avail as f64 / (1024.0 * 1024.0 * 1024.0),
                        total_gb: total_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                        kind_label,
                    });
                }
            }
            start = i + 1;
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct RunningWindow {
    pub hwnd: isize,
    pub title: String,
    pub exe_path: String,
    pub exe_name_lower: String,
    pub is_foreground: bool,
}

#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(
        system_information_class: u32,
        system_information: *mut u8,
        system_information_length: u32,
        return_length: *mut u32,
    ) -> i32;
}

thread_local! {
    static PID_IMAGE_CACHE: RefCell<HashMap<u32, (String, String)>> = RefCell::new(HashMap::new());
}

fn cached_process_image(pid: u32) -> (String, String) {
    PID_IMAGE_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if let Some(entry) = cache.get(&pid) {
            return entry.clone();
        }
        let exe_path = process_image_path(pid);
        let exe_name_lower = Path::new(&exe_path)
            .file_name()
            .map(|s| s.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if cache.len() > 256 {
            cache.clear();
        }
        cache.insert(pid, (exe_path.clone(), exe_name_lower.clone()));
        (exe_path, exe_name_lower)
    })
}

fn process_image_path(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok != 0 && len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        }
    }
}

fn window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if n > 0 {
        String::from_utf16_lossy(&buf[..n as usize])
    } else {
        String::new()
    }
}

struct EnumState {
    self_pid: u32,
    fg_hwnd: isize,
    items: Vec<RunningWindow>,
    seen_pids: HashSet<u32>,
}

unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let state = &mut *(lparam as *mut EnumState);
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    if !GetWindow(hwnd, GW_OWNER).is_null() {
        return 1;
    }
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    if (style & WS_CHILD) != 0 || (ex_style & WS_EX_TOOLWINDOW) != 0 {
        return 1;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 || pid == state.self_pid {
        return 1;
    }
    let title = window_title(hwnd);
    if title.trim().is_empty() {
        return 1;
    }
    state.seen_pids.insert(pid);
    let (exe_path, exe_name_lower) = cached_process_image(pid);
    if exe_name_lower == "winxshell.exe"
        || exe_name_lower == "progman"
        || exe_name_lower == "textinputhost.exe"
        || exe_name_lower == "applicationframehost.exe"
        || exe_name_lower == "shellexperiencehost.exe"
    {
        return 1;
    }
    if exe_name_lower == "penetwork.exe" && IsIconic(hwnd) != 0 {
        return 1;
    }
    let raw_h = hwnd as isize;
    state.items.push(RunningWindow {
        hwnd: raw_h,
        title,
        exe_path,
        exe_name_lower,
        is_foreground: raw_h == state.fg_hwnd,
    });
    1
}

pub fn list_running_windows() -> Vec<RunningWindow> {
    let fg = unsafe { GetForegroundWindow() } as isize;
    let mut state = EnumState {
        self_pid: unsafe { GetCurrentProcessId() },
        fg_hwnd: fg,
        items: Vec::with_capacity(16),
        seen_pids: HashSet::with_capacity(16),
    };
    unsafe {
        EnumWindows(Some(enum_cb), (&mut state as *mut EnumState) as LPARAM);
    }
    PID_IMAGE_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.len() > state.seen_pids.len() + 32 {
            cache.retain(|pid, _| state.seen_pids.contains(pid));
        }
    });
    state.items
}

pub fn clamp_single_window(
    hwnd: HWND,
    work_area: RECT,
    screen_w: i32,
    screen_h: i32,
    avoid_rect: Option<RECT>,
) {
    unsafe {
        if hwnd.is_null()
            || IsWindow(hwnd) == 0
            || GetAncestor(hwnd, GA_ROOT) != hwnd
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || IsZoomed(hwnd) != 0
        {
            return;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == GetCurrentProcessId() {
            return;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (style & WS_CHILD) != 0 || (ex_style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)) != 0 {
            return;
        }
        if (style & WS_CAPTION) == 0 && (style & WS_THICKFRAME) == 0 {
            return;
        }
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut rc) == 0 {
            return;
        }
        if rc.left <= -20000 || rc.top <= -20000 {
            return;
        }
        let ww = rc.right - rc.left;
        let wh = rc.bottom - rc.top;
        if ww < 120 || wh < 80 || (ww >= screen_w && wh >= screen_h) {
            return;
        }

        let wa_h = (work_area.bottom - work_area.top).max(200);
        let resizable = (style & WS_THICKFRAME) != 0;
        let mut new_x = rc.left;
        let mut new_y = rc.top;
        let new_w = ww;
        let mut new_h = wh;

        if new_y < work_area.top {
            new_y = work_area.top;
        }
        if new_y + new_h > work_area.bottom {
            let push_up = (new_y + new_h - work_area.bottom).min(new_y - work_area.top);
            new_y -= push_up;
        }
        if new_y + new_h > work_area.bottom && resizable {
            new_h = (work_area.bottom - new_y).clamp(160, wa_h);
        }

        if let Some(av) = avoid_rect {
            let ix0 = new_x.max(av.left);
            let iy0 = new_y.max(av.top);
            let ix1 = (new_x + new_w).min(av.right);
            let iy1 = (new_y + new_h).min(av.bottom);
            if ix1 > ix0 && iy1 > iy0 {
                let overlap = (ix1 - ix0) as i64 * (iy1 - iy0) as i64;
                let area = (new_w as i64 * new_h as i64).max(1);
                if overlap * 100 / area > 55 {
                    let right_room = screen_w - av.right;
                    let left_room = av.left;
                    if right_room >= new_w.min(340) && av.right + 12 + new_w <= screen_w {
                        new_x = av.right + 12;
                    } else if left_room >= new_w.min(340) && av.left - 12 - new_w >= 0 {
                        new_x = av.left - 12 - new_w;
                    }
                }
            }
        }

        if new_x != rc.left || new_y != rc.top || new_w != ww || new_h != wh {
            let mut flags = SWP_NOZORDER | SWP_NOACTIVATE;
            if new_w == ww && new_h == wh {
                flags |= SWP_NOSIZE;
            }
            SetWindowPos(hwnd, std::ptr::null_mut(), new_x, new_y, new_w, new_h, flags);
        }
    }
}

pub fn clamp_windows_to_work_area(
    windows: &[RunningWindow],
    work_area: RECT,
    screen_w: i32,
    screen_h: i32,
) {
    for w in windows {
        clamp_single_window(w.hwnd as HWND, work_area, screen_w, screen_h, None);
    }
}

pub type WinEventCallback = unsafe extern "system" fn(
    HWINEVENTHOOK,
    u32,
    HWND,
    i32,
    i32,
    u32,
    u32,
);

pub fn install_window_bounds_hooks(cb: WinEventCallback) -> Vec<HWINEVENTHOOK> {
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    let ranges = [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
        (EVENT_OBJECT_DESTROY, EVENT_OBJECT_SHOW),
        (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
    ];
    let mut out = Vec::with_capacity(ranges.len());
    unsafe {
        for (lo, hi) in ranges {
            let h = SetWinEventHook(lo, hi, std::ptr::null_mut(), Some(cb), 0, 0, flags);
            if !h.is_null() {
                out.push(h);
            }
        }
    }
    out
}

pub fn uninstall_window_bounds_hooks(hooks: Vec<HWINEVENTHOOK>) {
    unsafe {
        for h in hooks {
            if !h.is_null() {
                UnhookWinEvent(h);
            }
        }
    }
}

pub fn set_desktop_icons_visible(visible: bool) {
    let progman_cls = to_wide("Progman");
    let worker_cls = to_wide("WorkerW");
    let defview_cls = to_wide("SHELLDLL_DefView");
    let list_cls = to_wide("SysListView32");
    let cmd = if visible { SW_SHOWNA } else { SW_HIDE };

    unsafe {
        let apply_parent = |parent: HWND| {
            if parent.is_null() {
                return;
            }
            let mut lv = std::ptr::null_mut();
            loop {
                lv = FindWindowExW(parent, lv, list_cls.as_ptr(), std::ptr::null());
                if lv.is_null() {
                    break;
                }
                ShowWindow(lv, cmd);
            }
            let mut dv = std::ptr::null_mut();
            loop {
                dv = FindWindowExW(parent, dv, defview_cls.as_ptr(), std::ptr::null());
                if dv.is_null() {
                    break;
                }
                let inner_lv = FindWindowExW(dv, std::ptr::null_mut(), list_cls.as_ptr(), std::ptr::null());
                if !inner_lv.is_null() {
                    ShowWindow(inner_lv, cmd);
                }
            }
        };

        let pm = FindWindowW(progman_cls.as_ptr(), std::ptr::null());
        apply_parent(pm);

        let mut ww = std::ptr::null_mut();
        loop {
            ww = FindWindowExW(std::ptr::null_mut(), ww, worker_cls.as_ptr(), std::ptr::null());
            if ww.is_null() {
                break;
            }
            apply_parent(ww);
        }
    }
}

pub fn foreground_app_label(
    windows: &[RunningWindow],
    finder_active: bool,
    monitor_active: bool,
) -> String {
    if finder_active {
        return "Finder".to_string();
    }
    if monitor_active {
        return "Activity Monitor".to_string();
    }
    if let Some(w) = windows.iter().find(|w| w.is_foreground) {
        if !w.exe_name_lower.is_empty() {
            let stem = Path::new(&w.exe_name_lower)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| w.title.clone());
            return pretty_app_name(&stem);
        }
        return w.title.clone();
    }
    "Finder".to_string()
}

fn pretty_app_name(stem: &str) -> String {
    match stem {
        "explorer++" => "Explorer++".into(),
        "winntsetup_x64" | "winntsetup" => "WinNTSetup".into(),
        "diskgenius" => "DiskGenius".into(),
        "gonavo" | "gonavo-launcher" => "Gonavo".into(),
        "everything" => "Everything".into(),
        "7zfm" => "7-Zip".into(),
        "dism++x64" | "dism++" => "DISM++".into(),
        "bootice" => "Bootice".into(),
        "diskinfo64" | "diskinfo32" => "CrystalDiskInfo".into(),
        "notepad++" => "Notepad++".into(),
        "notepad3" => "Notepad3".into(),
        "rufus" => "Rufus".into(),
        "windirstat" => "WinDirStat".into(),
        "sumatrapdf" => "SumatraPDF".into(),
        "cmd" | "conhost" => "Terminal".into(),
        "powershell" | "pwsh" => "PowerShell".into(),
        "penetwork" => "PENetwork".into(),
        "wlu_x64" | "wlu" => "Login Unlocker".into(),
        "nt6repair" => "NT6Repair".into(),
        "systeminformer" => "System Informer".into(),
        "taskmgr" => "Task Manager".into(),
        "regedit" => "Registry Editor".into(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => "GoldenPE".into(),
            }
        }
    }
}

pub fn focus_or_toggle_window(hwnd_raw: isize) {
    let hwnd = hwnd_raw as HWND;
    unsafe {
        if IsWindow(hwnd) == 0 {
            return;
        }
        let fg = GetForegroundWindow();
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        } else if fg == hwnd {
            ShowWindow(hwnd, SW_MINIMIZE);
        } else {
            SetForegroundWindow(hwnd);
        }
    }
}

pub fn minimize_all_windows(windows: &[RunningWindow]) {
    for w in windows {
        let hwnd = w.hwnd as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 && IsIconic(hwnd) == 0 {
                ShowWindow(hwnd, SW_MINIMIZE);
            }
        }
    }
}

pub fn launch_program(exe: &str, args: &str) {
    let verb = to_wide("open");
    let file = to_wide(exe);
    let params = to_wide(args);
    let work_dir = Path::new(exe)
        .parent()
        .filter(|p| p.exists())
        .map(|p| to_wide(&p.to_string_lossy()));
    let dir_ptr = work_dir
        .as_ref()
        .map(|w| w.as_ptr())
        .unwrap_or(std::ptr::null());
    let param_ptr = if args.is_empty() {
        std::ptr::null()
    } else {
        params.as_ptr()
    };
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            param_ptr,
            dir_ptr,
            SW_SHOWNORMAL,
        );
    }
}

pub fn current_wallpaper_from_registry() -> Option<String> {
    let subkey = to_wide(r"Control Panel\Desktop");
    let val = to_wide("WallPaper");
    let mut hkey: HKEY = std::ptr::null_mut();
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return None;
        }
        let mut typ = 0u32;
        let mut bytes = [0u8; 1040];
        let mut size = bytes.len() as u32;
        let rc = RegQueryValueExW(
            hkey,
            val.as_ptr(),
            std::ptr::null_mut(),
            &mut typ,
            bytes.as_mut_ptr(),
            &mut size,
        );
        RegCloseKey(hkey);
        if rc != 0 || typ != REG_SZ || size < 2 {
            return None;
        }
        let u16s: Vec<u16> = bytes[..size as usize]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&v| v != 0)
            .collect();
        let s = String::from_utf16_lossy(&u16s);
        if !s.is_empty() && Path::new(&s).exists() {
            Some(s)
        } else {
            None
        }
    }
}

pub fn set_classic_taskbar_visible(visible: bool) {
    let cls = to_wide("Shell_TrayWnd");
    unsafe {
        let hwnd = FindWindowW(cls.as_ptr(), std::ptr::null());
        if !hwnd.is_null() {
            ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
        }
    }
}

pub fn get_work_area() -> RECT {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            (&mut rc as *mut RECT) as *mut _,
            0,
        );
    }
    rc
}

pub fn set_work_area(rc: RECT) {
    let mut copy = rc;
    unsafe {
        SystemParametersInfoW(
            SPI_SETWORKAREA,
            0,
            (&mut copy as *mut RECT) as *mut _,
            SPIF_SENDCHANGE,
        );
    }
}

pub fn trigger_power(reboot: bool) {
    let arg = if reboot { "reboot" } else { "shutdown" };
    if Path::new(r"X:\Windows\System32\wpeutil.exe").exists() {
        launch_program(r"X:\Windows\System32\wpeutil.exe", arg);
        return;
    }
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        ) != 0
        {
            let priv_name = to_wide("SeShutdownPrivilege");
            let mut luid = std::mem::zeroed();
            if LookupPrivilegeValueW(std::ptr::null(), priv_name.as_ptr(), &mut luid) != 0 {
                let tp = TOKEN_PRIVILEGES {
                    PrivilegeCount: 1,
                    Privileges: [LUID_AND_ATTRIBUTES {
                        Luid: luid,
                        Attributes: SE_PRIVILEGE_ENABLED,
                    }],
                };
                AdjustTokenPrivileges(token, 0, &tp, 0, std::ptr::null_mut(), std::ptr::null_mut());
            }
            CloseHandle(token);
        }
        let flags = if reboot { EWX_REBOOT } else { EWX_SHUTDOWN } | EWX_FORCEIFHUNG;
        ExitWindowsEx(flags, SHTDN_REASON_MAJOR_OTHER);
    }
}

fn ft_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

#[derive(Debug, Clone)]
pub struct ProcessSample {
    pub pid: u32,
    pub name: String,
    pub name_lower: String,
    pub cpu_pct: f32,
    pub mem_mb: f32,
    pub threads: u32,
}

#[derive(Debug, Clone)]
pub struct SystemSnapshot {
    pub total_cpu_pct: f32,
    pub total_threads: u32,
    pub processes: Vec<ProcessSample>,
}

pub struct ProcessSampler {
    prev_sys_idle: u64,
    prev_sys_total: u64,
    prev_proc_times: HashMap<u32, u64>,
    nt_buf: Vec<u8>,
}

impl ProcessSampler {
    pub fn new() -> Self {
        Self {
            prev_sys_idle: 0,
            prev_sys_total: 0,
            prev_proc_times: HashMap::with_capacity(128),
            nt_buf: vec![0u8; 262_144],
        }
    }

    #[cfg(target_pointer_width = "64")]
    fn sample_via_nt(&mut self, d_total: u64) -> Option<(u32, Vec<ProcessSample>, HashMap<u32, u64>)> {
        const SYSTEM_PROCESS_INFORMATION: u32 = 5;
        const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;

        if self.nt_buf.len() < 131_072 {
            self.nt_buf.resize(262_144, 0);
        }
        let mut ret_len = 0u32;
        for _ in 0..6 {
            let status = unsafe {
                NtQuerySystemInformation(
                    SYSTEM_PROCESS_INFORMATION,
                    self.nt_buf.as_mut_ptr(),
                    self.nt_buf.len() as u32,
                    &mut ret_len,
                )
            };
            if status == STATUS_INFO_LENGTH_MISMATCH {
                let want = (ret_len as usize).saturating_add(65_536).max(self.nt_buf.len() * 2);
                if want > 32 * 1024 * 1024 {
                    return None;
                }
                self.nt_buf.resize(want, 0);
                continue;
            }
            if status < 0 {
                return None;
            }
            let used = if ret_len > 0 {
                (ret_len as usize).min(self.nt_buf.len())
            } else {
                self.nt_buf.len()
            };
            let mut processes = Vec::with_capacity(96);
            let mut next_times = HashMap::with_capacity(96);
            let mut total_threads = 0u32;
            let mut offset = 0usize;
            while offset + 0x98 <= used {
                let base = unsafe { self.nt_buf.as_ptr().add(offset) };
                let next_entry = unsafe { std::ptr::read_unaligned(base as *const u32) };
                let threads = unsafe { std::ptr::read_unaligned(base.add(0x04) as *const u32) };
                let user_time = unsafe { std::ptr::read_unaligned(base.add(0x28) as *const i64) }.max(0) as u64;
                let kernel_time = unsafe { std::ptr::read_unaligned(base.add(0x30) as *const i64) }.max(0) as u64;
                let name_bytes = unsafe { std::ptr::read_unaligned(base.add(0x38) as *const u16) } as usize;
                let name_ptr = unsafe { std::ptr::read_unaligned(base.add(0x40) as *const usize) } as *const u16;
                let pid = unsafe { std::ptr::read_unaligned(base.add(0x50) as *const usize) } as u32;
                let working_set = unsafe { std::ptr::read_unaligned(base.add(0x90) as *const usize) };

                total_threads = total_threads.saturating_add(threads);
                if pid != 0 {
                    let pt = kernel_time.saturating_add(user_time);
                    let cpu_pct = if let Some(&prev_pt) = self.prev_proc_times.get(&pid) {
                        if d_total > 0 {
                            let d_proc = pt.saturating_sub(prev_pt);
                            (d_proc as f64 / d_total as f64 * 100.0).clamp(0.0, 100.0) as f32
                        } else {
                            0.0
                        }
                    } else {
                        0.0
                    };
                    next_times.insert(pid, pt);

                    let raw_name = if !name_ptr.is_null() && name_bytes >= 2 {
                        let start_addr = name_ptr as usize;
                        let buf_start = self.nt_buf.as_ptr() as usize;
                        let buf_end = buf_start + used;
                        if start_addr >= buf_start && start_addr.saturating_add(name_bytes) <= buf_end {
                            let slice = unsafe { std::slice::from_raw_parts(name_ptr, name_bytes / 2) };
                            String::from_utf16_lossy(slice)
                        } else {
                            String::new()
                        }
                    } else if pid == 4 {
                        "System".to_string()
                    } else {
                        String::new()
                    };

                    let clean_name = raw_name
                        .strip_suffix(".exe")
                        .or_else(|| raw_name.strip_suffix(".EXE"))
                        .unwrap_or(&raw_name)
                        .to_string();
                    let name_lower = clean_name.to_ascii_lowercase();
                    processes.push(ProcessSample {
                        pid,
                        name: clean_name,
                        name_lower,
                        cpu_pct,
                        mem_mb: working_set as f32 / (1024.0 * 1024.0),
                        threads,
                    });
                }

                if next_entry == 0 {
                    break;
                }
                let next_off = offset.saturating_add(next_entry as usize);
                if next_off <= offset {
                    break;
                }
                offset = next_off;
            }
            if !processes.is_empty() {
                return Some((total_threads, processes, next_times));
            }
            return None;
        }
        None
    }

    pub fn sample(&mut self) -> SystemSnapshot {
        let mut idle_ft: FILETIME = unsafe { std::mem::zeroed() };
        let mut kernel_ft: FILETIME = unsafe { std::mem::zeroed() };
        let mut user_ft: FILETIME = unsafe { std::mem::zeroed() };
        unsafe {
            GetSystemTimes(&mut idle_ft, &mut kernel_ft, &mut user_ft);
        }
        let sys_idle = ft_to_u64(idle_ft);
        let sys_total = ft_to_u64(kernel_ft).saturating_add(ft_to_u64(user_ft));
        let d_total = sys_total.saturating_sub(self.prev_sys_total);
        let d_idle = sys_idle.saturating_sub(self.prev_sys_idle);
        let total_cpu_pct = if self.prev_sys_total > 0 && d_total > 0 {
            ((d_total.saturating_sub(d_idle)) as f64 / d_total as f64 * 100.0).clamp(0.0, 100.0)
                as f32
        } else {
            0.0
        };
        self.prev_sys_idle = sys_idle;
        self.prev_sys_total = sys_total;

        #[cfg(target_pointer_width = "64")]
        if let Some((total_threads, processes, next_times)) = self.sample_via_nt(d_total) {
            self.prev_proc_times = next_times;
            return SystemSnapshot {
                total_cpu_pct,
                total_threads,
                processes,
            };
        }

        let mut processes = Vec::new();
        let mut total_threads = 0u32;
        let mut next_times = HashMap::new();

        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap != INVALID_HANDLE_VALUE && !snap.is_null() {
                let mut pe: PROCESSENTRY32W = std::mem::zeroed();
                pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
                if Process32FirstW(snap, &mut pe) != 0 {
                    loop {
                        let pid = pe.th32ProcessID;
                        let end = pe
                            .szExeFile
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(pe.szExeFile.len());
                        let raw_name = String::from_utf16_lossy(&pe.szExeFile[..end]);
                        let threads = pe.cntThreads;
                        total_threads = total_threads.saturating_add(threads);

                        if pid != 0 {
                            let mut mem_mb = 0.0f32;
                            let mut cpu_pct = 0.0f32;
                            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                            if !handle.is_null() {
                                let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
                                pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                                if K32GetProcessMemoryInfo(handle, &mut pmc, pmc.cb) != 0 {
                                    mem_mb = pmc.WorkingSetSize as f32 / (1024.0 * 1024.0);
                                }
                                let mut c_ft: FILETIME = std::mem::zeroed();
                                let mut e_ft: FILETIME = std::mem::zeroed();
                                let mut k_ft: FILETIME = std::mem::zeroed();
                                let mut u_ft: FILETIME = std::mem::zeroed();
                                if GetProcessTimes(handle, &mut c_ft, &mut e_ft, &mut k_ft, &mut u_ft) != 0 {
                                    let pt = ft_to_u64(k_ft).saturating_add(ft_to_u64(u_ft));
                                    if let Some(&prev_pt) = self.prev_proc_times.get(&pid) {
                                        if d_total > 0 {
                                            let d_proc = pt.saturating_sub(prev_pt);
                                            cpu_pct = (d_proc as f64 / d_total as f64 * 100.0)
                                                .clamp(0.0, 100.0)
                                                as f32;
                                        }
                                    }
                                    next_times.insert(pid, pt);
                                }
                                CloseHandle(handle);
                            }
                            let clean_name = raw_name
                                .strip_suffix(".exe")
                                .or_else(|| raw_name.strip_suffix(".EXE"))
                                .unwrap_or(&raw_name)
                                .to_string();
                            let name_lower = clean_name.to_ascii_lowercase();
                            processes.push(ProcessSample {
                                pid,
                                name: clean_name,
                                name_lower,
                                cpu_pct,
                                mem_mb,
                                threads,
                            });
                        }

                        if Process32NextW(snap, &mut pe) == 0 {
                            break;
                        }
                    }
                }
                CloseHandle(snap);
            }
        }

        self.prev_proc_times = next_times;
        SystemSnapshot {
            total_cpu_pct,
            total_threads,
            processes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nt_process_sampler_finds_current_process_with_memory() {
        let mut sampler = ProcessSampler::new();
        let snap = sampler.sample();
        let self_pid = unsafe { GetCurrentProcessId() };
        let me = snap.processes.iter().find(|p| p.pid == self_pid).expect("self pid");
        assert!(me.threads >= 1);
        assert!(me.mem_mb > 0.1);
        assert!(!me.name.is_empty());
    }
}

pub fn terminate_process_by_pid(pid: u32) -> bool {
    let self_pid = unsafe { GetCurrentProcessId() };
    if pid <= 4 || pid == self_pid {
        return false;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if handle.is_null() {
            return false;
        }
        let ok = TerminateProcess(handle, 1) != 0;
        CloseHandle(handle);
        ok
    }
}

pub fn find_running_shell_bar() -> HWND {
    let cls = to_wide("GoldenShellBar");
    unsafe { FindWindowW(cls.as_ptr(), std::ptr::null()) }
}
