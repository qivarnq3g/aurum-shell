use crate::sysinfo::to_wide;
use std::cell::RefCell;
use std::collections::HashMap;
use tiny_skia::Pixmap;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, LoadCursorW, RegisterClassExW, SetForegroundWindow,
    SetWindowPos, ShowWindow, UpdateLayeredWindow, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, HWND_TOP,
    HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_HIDE, SW_MINIMIZE, SW_RESTORE, ULW_ALPHA, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
};

pub type WndProcFn = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

struct CachedSurface {
    mem_dc: HDC,
    hbm: HBITMAP,
    old_obj: *mut core::ffi::c_void,
    bits: *mut u8,
    w: i32,
    h: i32,
}

impl Drop for CachedSurface {
    fn drop(&mut self) {
        unsafe {
            if !self.mem_dc.is_null() {
                if !self.old_obj.is_null() {
                    SelectObject(self.mem_dc, self.old_obj);
                }
                if !self.hbm.is_null() {
                    DeleteObject(self.hbm);
                }
                DeleteDC(self.mem_dc);
            }
        }
    }
}

thread_local! {
    static SURFACES: RefCell<HashMap<isize, CachedSurface>> = RefCell::new(HashMap::new());
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "ssse3")]
unsafe fn swizzle_rgba_to_bgra_ssse3(src: &[u8], dst: &mut [u8]) {
    use std::arch::x86_64::*;
    let mask = _mm_setr_epi8(2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15);
    let len = src.len().min(dst.len());
    let mut i = 0usize;
    let simd_end = len & !15;
    while i < simd_end {
        let v = _mm_loadu_si128(src.as_ptr().add(i) as *const __m128i);
        let out = _mm_shuffle_epi8(v, mask);
        _mm_storeu_si128(dst.as_mut_ptr().add(i) as *mut __m128i, out);
        i += 16;
    }
    while i + 4 <= len {
        *dst.get_unchecked_mut(i) = *src.get_unchecked(i + 2);
        *dst.get_unchecked_mut(i + 1) = *src.get_unchecked(i + 1);
        *dst.get_unchecked_mut(i + 2) = *src.get_unchecked(i);
        *dst.get_unchecked_mut(i + 3) = *src.get_unchecked(i + 3);
        i += 4;
    }
}

pub fn swizzle_rgba_to_bgra(src: &[u8], dst: &mut [u8]) {
    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("ssse3") {
            unsafe {
                swizzle_rgba_to_bgra_ssse3(src, dst);
            }
            return;
        }
    }
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
}

pub fn release_surface(hwnd: HWND) {
    if !hwnd.is_null() {
        SURFACES.with(|m| {
            m.borrow_mut().remove(&(hwnd as isize));
        });
    }
}

pub fn register_class(name: &str, wnd_proc: WndProcFn) {
    let class_name = to_wide(name);
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        RegisterClassExW(&wc);
    }
}

pub fn create_layered_window(
    class_name: &str,
    title: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> HWND {
    let cls = to_wide(class_name);
    let ttl = to_wide(title);
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            cls.as_ptr(),
            ttl.as_ptr(),
            WS_POPUP,
            x,
            y,
            w,
            h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        )
    }
}

pub fn create_chrome_overlay_window(
    class_name: &str,
    title: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> HWND {
    let cls = to_wide(class_name);
    let ttl = to_wide(title);
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            cls.as_ptr(),
            ttl.as_ptr(),
            WS_POPUP,
            x,
            y,
            w,
            h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        )
    }
}

pub fn create_app_layered_window(
    class_name: &str,
    title: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> HWND {
    let cls = to_wide(class_name);
    let ttl = to_wide(title);
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        CreateWindowExW(
            WS_EX_LAYERED,
            cls.as_ptr(),
            ttl.as_ptr(),
            WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU,
            x,
            y,
            w,
            h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        )
    }
}

pub fn destroy_layered_window(hwnd: HWND) {
    if !hwnd.is_null() {
        release_surface(hwnd);
        unsafe {
            DestroyWindow(hwnd);
        }
    }
}

pub fn move_layered_window(hwnd: HWND, x: i32, y: i32) {
    if !hwnd.is_null() {
        unsafe {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

pub fn move_chrome_window(hwnd: HWND, insert_after: Option<HWND>, x: i32, y: i32) {
    if !hwnd.is_null() {
        unsafe {
            let (z, flags) = match insert_after {
                Some(h) => (h, SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW),
                None => (std::ptr::null_mut(), SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW),
            };
            SetWindowPos(hwnd, z, x, y, 0, 0, flags);
        }
    }
}

fn upload_layered_bits(hwnd: HWND, x: i32, y: i32, pixmap: &Pixmap) -> bool {
    let w = pixmap.width() as i32;
    let h = pixmap.height() as i32;
    if hwnd.is_null() || w <= 0 || h <= 0 {
        return false;
    }
    let key = hwnd as isize;
    unsafe {
        let screen_dc = GetDC(std::ptr::null_mut());
        let ok = SURFACES.with(|cell| {
            let mut map = cell.borrow_mut();
            let needs_new = map
                .get(&key)
                .map(|s| s.w != w || s.h != h || s.bits.is_null())
                .unwrap_or(true);
            if needs_new {
                let mem_dc = CreateCompatibleDC(screen_dc);
                let mut bmi: BITMAPINFO = std::mem::zeroed();
                bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bmi.bmiHeader.biWidth = w;
                bmi.bmiHeader.biHeight = -h;
                bmi.bmiHeader.biPlanes = 1;
                bmi.bmiHeader.biBitCount = 32;
                bmi.bmiHeader.biCompression = BI_RGB;
                let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
                let hbm = CreateDIBSection(
                    mem_dc,
                    &bmi,
                    DIB_RGB_COLORS,
                    &mut bits,
                    std::ptr::null_mut(),
                    0,
                );
                if hbm.is_null() || bits.is_null() {
                    DeleteDC(mem_dc);
                    return false;
                }
                let old_obj = SelectObject(mem_dc, hbm);
                map.insert(
                    key,
                    CachedSurface {
                        mem_dc,
                        hbm,
                        old_obj,
                        bits: bits as *mut u8,
                        w,
                        h,
                    },
                );
            }
            let surf = map.get(&key).unwrap();
            let src = pixmap.data();
            let dst = std::slice::from_raw_parts_mut(surf.bits, src.len());
            swizzle_rgba_to_bgra(src, dst);
            let dst_pt = POINT { x, y };
            let size = SIZE { cx: w, cy: h };
            let src_pt = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                hwnd,
                screen_dc,
                &dst_pt,
                &size,
                surf.mem_dc,
                &src_pt,
                0,
                &blend,
                ULW_ALPHA,
            );
            true
        });
        ReleaseDC(std::ptr::null_mut(), screen_dc);
        ok
    }
}

pub fn present_pixmap(hwnd: HWND, x: i32, y: i32, pixmap: &Pixmap) {
    if !upload_layered_bits(hwnd, x, y, pixmap) {
        return;
    }
    unsafe {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

pub fn present_chrome_pixmap(hwnd: HWND, insert_after: HWND, x: i32, y: i32, pixmap: &Pixmap) {
    if !upload_layered_bits(hwnd, x, y, pixmap) {
        return;
    }
    unsafe {
        SetWindowPos(
            hwnd,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

pub fn present_app_pixmap(hwnd: HWND, x: i32, y: i32, pixmap: &Pixmap, activate: bool) {
    if !upload_layered_bits(hwnd, x, y, pixmap) {
        return;
    }
    unsafe {
        if activate {
            ShowWindow(hwnd, SW_RESTORE);
            SetWindowPos(
                hwnd,
                HWND_TOP,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            SetForegroundWindow(hwnd);
        } else {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
}

pub fn minimize_window(hwnd: HWND) {
    if !hwnd.is_null() {
        unsafe {
            ShowWindow(hwnd, SW_MINIMIZE);
        }
    }
}

pub fn hide_window(hwnd: HWND) {
    if !hwnd.is_null() {
        unsafe {
            ShowWindow(hwnd, SW_HIDE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simd_swizzle_matches_scalar_on_unaligned_length() {
        let src: Vec<u8> = (0u8..76).collect();
        let mut dst = vec![0u8; src.len()];
        swizzle_rgba_to_bgra(&src, &mut dst);
        for (d, s) in dst.chunks_exact(4).zip(src.chunks_exact(4)) {
            assert_eq!(d, &[s[2], s[1], s[0], s[3]]);
        }
    }
}
