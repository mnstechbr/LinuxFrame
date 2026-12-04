//! Windows calls the app needs where Linux uses X11, /proc or libsecret: the game window, screen
//! pixels, keys 1–4, the EE.log identity and the warframe.market token in Credential Manager.

use image::RgbImage;
use std::{ffi::c_void, path::Path};
use windows_sys::{core::BOOL, Win32::{
    Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT},
    Graphics::Gdi::{
        BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject,
        BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, SRCCOPY,
    },
    System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION},
    UI::{Input::KeyboardAndMouse::GetAsyncKeyState, WindowsAndMessaging::{EnumWindows, GetClientRect, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible}},
}};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Whether `window` belongs to Warframe (its process is Warframe.x64.exe).
pub fn is_game(window: HWND) -> bool {
    let mut pid = 0;
    // SAFETY: plain queries on a window handle and a process handle this function closes.
    unsafe {
        GetWindowThreadProcessId(window, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return false;
        }
        let mut name = [0_u16; 520];
        let mut size = name.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, name.as_mut_ptr(), &mut size) != 0;
        CloseHandle(process);
        ok && String::from_utf16_lossy(&name[..size as usize]).to_lowercase().ends_with("warframe.x64.exe")
    }
}

/// The game's drawing area in screen pixels: [x, y, width, height].
pub fn client_area(window: HWND) -> Option<[i32; 4]> {
    let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let mut origin = POINT { x: 0, y: 0 };
    // SAFETY: the calls only fill the structures given.
    let ok = unsafe { GetClientRect(window, &mut rect) != 0 && ClientToScreen(window, &mut origin) != 0 };
    (ok && rect.right > 0 && rect.bottom > 0).then_some([origin.x, origin.y, rect.right, rect.bottom])
}

/// The largest visible Warframe window.
pub fn game_window() -> Option<HWND> {
    unsafe extern "system" fn visit(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the `Option<(HWND, i64)>` passed below, alive for the whole enumeration.
        let found = unsafe { &mut *(found as *mut Option<(HWND, i64)>) };
        if unsafe { IsWindowVisible(window) } != 0 && is_game(window) {
            if let Some([_, _, width, height]) = client_area(window) {
                let area = i64::from(width) * i64::from(height);
                if found.is_none_or(|(_, best)| area > best) {
                    *found = Some((window, area));
                }
            }
        }
        1
    }
    let mut found: Option<(HWND, i64)> = None;
    // SAFETY: the callback only reads windows and writes `found`, which outlives the call.
    unsafe { EnumWindows(Some(visit), &mut found as *mut _ as LPARAM) };
    found.map(|(window, _)| window)
}

/// The game window while it has the focus.
pub fn focused_game() -> Option<[i32; 4]> {
    // SAFETY: no arguments; a null handle is checked.
    let window = unsafe { GetForegroundWindow() };
    (!window.is_null() && is_game(window)).then(|| client_area(window)).flatten()
}

/// What the screen shows in this rectangle (the game and anything drawn over it). Works for
/// windowed and borderless games, which Windows composes; an exclusive fullscreen game reads black.
pub fn grab_screen(x: i32, y: i32, width: i32, height: i32) -> Result<RgbImage, Box<dyn std::error::Error>> {
    if width <= 0 || height <= 0 {
        return Err("área vazia".into());
    }
    let mut pixels = vec![0_u8; width as usize * height as usize * 4];
    // SAFETY: every GDI object made here is released before returning; GetDIBits writes at most
    // width × height 32-bit pixels, the size of `pixels`.
    let copied = unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let memory = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let previous = SelectObject(memory, bitmap);
        let mut ok = BitBlt(memory, 0, 0, width, height, screen, x, y, SRCCOPY) != 0;
        SelectObject(memory, previous);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed()
        };
        ok = ok && GetDIBits(memory, bitmap, 0, height as u32, pixels.as_mut_ptr().cast::<c_void>(), &mut info, DIB_RGB_COLORS) == height;
        DeleteObject(bitmap);
        DeleteDC(memory);
        ReleaseDC(std::ptr::null_mut(), screen);
        ok
    };
    if !copied {
        return Err("não foi possível copiar a tela".into());
    }
    // 32-bit DIBs are BGRX.
    Ok(RgbImage::from_fn(width as u32, height as u32, |x, y| {
        let at = (y as usize * width as usize + x as usize) * 4;
        image::Rgb([pixels[at + 2], pixels[at + 1], pixels[at]])
    }))
}

/// Whether the number key `digit` (1–4) is down right now.
pub fn digit_down(digit: u8) -> bool {
    // SAFETY: no pointers; the high bit means the key is down.
    unsafe { GetAsyncKeyState(i32::from(b'0' + digit)) < 0 }
}

/// Volume and file index: changes when the game deletes EE.log and writes a new one.
pub fn file_identity(file: &std::fs::File) -> Option<(u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    // SAFETY: the handle belongs to `file`; the call fills the structure.
    unsafe {
        let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        (GetFileInformationByHandle(file.as_raw_handle(), &mut info) != 0)
            .then_some((u64::from(info.dwVolumeSerialNumber), u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow)))
    }
}

/// The token is a generic credential in Windows Credential Manager.
const TARGET: &str = "LinuxFrame: warframe.market";

pub fn load_secret() -> Option<String> {
    use windows_sys::Win32::Security::Credentials::{CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC};
    let target = wide(TARGET);
    let mut credential: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: CredReadW hands back a buffer this function frees after copying the blob.
    unsafe {
        if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) == 0 {
            return None;
        }
        let blob = std::slice::from_raw_parts((*credential).CredentialBlob, (*credential).CredentialBlobSize as usize).to_vec();
        CredFree(credential.cast());
        String::from_utf8(blob).ok().filter(|token| !token.is_empty())
    }
}

pub fn store_secret(secret: &str) -> bool {
    use windows_sys::Win32::Security::Credentials::{CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC};
    let (target, user) = (wide(TARGET), wide("linuxframe"));
    let mut blob = secret.as_bytes().to_vec();
    // SAFETY: every pointer refers to a buffer alive until CredWriteW returns.
    unsafe {
        let mut credential: CREDENTIALW = std::mem::zeroed();
        credential.Type = CRED_TYPE_GENERIC;
        credential.TargetName = target.as_ptr().cast_mut();
        credential.UserName = user.as_ptr().cast_mut();
        credential.CredentialBlobSize = blob.len() as u32;
        credential.CredentialBlob = blob.as_mut_ptr();
        credential.Persist = CRED_PERSIST_LOCAL_MACHINE;
        CredWriteW(&credential, 0) != 0
    }
}

pub fn clear_secret() {
    use windows_sys::Win32::Security::Credentials::{CredDeleteW, CRED_TYPE_GENERIC};
    let target = wide(TARGET);
    // SAFETY: the name is NUL-terminated.
    unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
}

/// "Windows (build 22631)", for bug reports.
pub fn os_version() -> String {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let (key, value) = (wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"), wide("CurrentBuild"));
    let mut build = [0_u16; 32];
    let mut size = (build.len() * 2) as u32;
    // SAFETY: the call writes at most `size` bytes into `build`.
    let ok = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), build.as_mut_ptr().cast(), &mut size) } == 0;
    let build = String::from_utf16_lossy(&build[..(size as usize / 2).saturating_sub(1)]);
    if ok { format!("Windows (build {build})") } else { "Windows".into() }
}

/// The folder of LinuxFrame.exe, where the installer puts Tesseract and its tessdata.
pub fn app_folder() -> Option<std::path::PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}
