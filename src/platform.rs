use std::collections::HashMap;

pub fn attach_console() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

pub fn no_window(_command: &mut std::process::Command) {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(
        _command,
        windows_sys::Win32::System::Threading::CREATE_NO_WINDOW,
    );
}

pub fn let_others_take_focus() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
        AllowSetForegroundWindow(ASFW_ANY);
    }
}

// Written by the installer. Windows drops notifications of unknown ids.
#[cfg(windows)]
const APP_ID: &str = "debarjunthakur.ffs";

#[cfg(windows)]
fn installed() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, value) = (wide(&format!("Software\\Classes\\AppUserModelId\\{APP_ID}")), wide("DisplayName"));
    let none = std::ptr::null_mut;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            none(),
            none().cast(),
            none().cast(),
        ) == 0
    }
}

pub fn notify(title: &str, text: &str) {
    let mut message = notify_rust::Notification::new();
    message.summary(title).body(text).appname("ffs");
    #[cfg(windows)]
    if installed() {
        message.app_id(APP_ID);
    }
    std::thread::spawn(move || {
        if let Err(e) = message.show() {
            eprintln!("ffs: could not show a notification: {e}");
        }
    });
}

pub fn desktop_picture() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETDESKWALLPAPER, SystemParametersInfoW};
        let mut path = [0u16; 1024];
        let ok = unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, path.len() as u32, path.as_mut_ptr().cast(), 0) };
        let len = path.iter().position(|&c| c == 0)?;
        (ok != 0 && len > 0).then(|| String::from_utf16_lossy(&path[..len]).into())
    }
    #[cfg(not(windows))]
    None
}

/// The window that Wallpaper Engine, Lively and others put behind the icons of the desktop.
#[cfg(windows)]
fn live_window() -> Option<windows_sys::Win32::Foundation::HWND> {
    use std::ptr::null;

    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetClassNameW, IsWindowVisible};
    use windows_sys::core::w;

    let all = |parent: HWND, class: *const u16| {
        // SAFETY: windows that are gone are allowed, and the names end with a zero.
        let next = move |after: HWND| unsafe { FindWindowExW(parent, after, class, null()) };
        std::iter::successors(Some(next(std::ptr::null_mut())), move |&w| Some(next(w))).take_while(|w| !w.is_null())
    };
    let is = |window: HWND, class: &str| {
        let mut name = [0u16; 32];
        // SAFETY: the length is the one of the array.
        let long = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
        String::from_utf16_lossy(&name[..long.max(0) as usize]) == class
    };
    // The icons are in a window of their own.
    let live = |window: &HWND| unsafe { IsWindowVisible(*window) } != 0 && !is(*window, "SHELLDLL_DefView");
    let holds = |window: HWND| all(window, null()).any(|inside| live(&inside));
    // Since Windows 11 24H2 it is inside of Progman, before that next to it.
    let inside = |desktop: HWND| all(desktop, null()).filter(live).find(|&w| !is(w, "WorkerW") || holds(w));
    let desktops = |class| all(std::ptr::null_mut(), class);
    desktops(w!("Progman")).find_map(inside).or_else(|| desktops(w!("WorkerW")).filter(live).find(|&w| holds(w)))
}

/// What a live wallpaper shows right now on the main screen. None if there is none.
#[cfg(windows)]
pub fn live_desktop() -> Option<image::RgbaImage> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, SelectObject,
    };
    use windows_sys::Win32::Storage::Xps::PrintWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, GetWindowRect, PW_RENDERFULLCONTENT, SM_CXSCREEN, SM_CYSCREEN,
    };

    let window = live_window()?;
    let mut area = RECT::default();
    // SAFETY: the pixels are read before the picture they belong to is deleted, and there are w * h * 4 bytes of them.
    unsafe {
        if GetWindowRect(window, &mut area) == 0 {
            return None;
        }
        let (w, h) = (area.right - area.left, area.bottom - area.top);
        if w <= 0 || h <= 0 {
            return None;
        }
        let about = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            // The first line on top.
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        };
        let about = BITMAPINFO { bmiHeader: about, ..Default::default() };
        let (none, mut pixels) = (std::ptr::null_mut(), std::ptr::null_mut());
        let screen = CreateCompatibleDC(none);
        let bitmap = CreateDIBSection(screen, &about, DIB_RGB_COLORS, &mut pixels, none, 0);
        let mut picture = None;
        if !bitmap.is_null() {
            let before = SelectObject(screen, bitmap);
            if PrintWindow(window, screen, PW_RENDERFULLCONTENT) != 0 {
                let pixels = std::slice::from_raw_parts(pixels.cast::<u8>(), w as usize * h as usize * 4);
                // The window can go over all screens. The main one starts at 0, 0.
                let main = (-area.left, -area.top, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
                picture = cut(pixels, (w, h), main);
            }
            SelectObject(screen, before);
            DeleteObject(bitmap);
        }
        DeleteDC(screen);
        picture
    }
}

#[cfg(not(windows))]
pub fn live_desktop() -> Option<image::RgbaImage> {
    None
}

/// A part of a picture that Windows made, which has blue first and nothing in alpha.
#[cfg(windows)]
fn cut(pixels: &[u8], (w, h): (i32, i32), (x, y, wide, tall): (i32, i32, i32, i32)) -> Option<image::RgbaImage> {
    let (left, top, right, bottom) = (x.max(0), y.max(0), (x + wide).min(w), (y + tall).min(h));
    if left >= right || top >= bottom {
        return None;
    }
    let mut part = Vec::with_capacity(((right - left) * (bottom - top) * 4) as usize);
    for line in pixels.chunks_exact(w as usize * 4).take(bottom as usize).skip(top as usize) {
        let line = &line[left as usize * 4..right as usize * 4];
        part.extend(line.as_chunks::<4>().0.iter().flat_map(|&[b, g, r, _]| [r, g, b, 255]));
    }
    image::RgbaImage::from_raw((right - left) as u32, (bottom - top) as u32, part)
}

pub fn reduced_motion() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
        let mut on: i32 = 1;
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) != 0 && on == 0
    }
    #[cfg(not(windows))]
    false
}

/// Opens an address in the browser and a document in its program. Other files could be programs themselves, so
/// only their folder is opened.
pub fn open(target: &crate::links::Target) {
    use std::process::Command;

    use crate::links::Target;

    let (what, direct) = match target {
        Target::Web(url) => (url.clone().into(), true),
        Target::File(path, _) => (path.clone(), path.is_dir() || crate::preview::is_document(path)),
        Target::Changes(changes) => (changes.folder.clone(), true),
    };
    std::thread::spawn(move || {
        #[cfg(windows)]
        let done = if direct {
            use windows_sys::Win32::UI::Shell::ShellExecuteW;
            use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
            let wide = |text: &std::ffi::OsStr| {
                std::os::windows::ffi::OsStrExt::encode_wide(text).chain([0]).collect::<Vec<u16>>()
            };
            let (verb, what, none) = (wide("open".as_ref()), wide(what.as_os_str()), std::ptr::null());
            // SAFETY: the strings end with a zero and live until the call returns.
            let done =
                unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), what.as_ptr(), none, none, SW_SHOWNORMAL) };
            if done as usize > 32 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
        } else {
            let mut explorer = Command::new("explorer.exe");
            std::os::windows::process::CommandExt::raw_arg(&mut explorer, format!("/select,\"{}\"", what.display()));
            explorer.spawn().map(drop)
        };
        #[cfg(target_os = "macos")]
        let done = Command::new("open").args((!direct).then_some("-R")).arg(&what).status().map(drop);
        #[cfg(not(any(windows, target_os = "macos")))]
        let done = {
            let what = if direct { what.as_path() } else { what.parent().unwrap_or(&what) };
            Command::new("xdg-open").arg(what).status().map(drop)
        };
        if let Err(e) = done {
            eprintln!("ffs: could not open it: {e}");
        }
    });
}

/// The name that the user knows this computer by.
pub fn computer_name() -> String {
    static NAME: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let name = if cfg!(windows) {
            std::env::var("COMPUTERNAME").ok()
        } else {
            let said = std::process::Command::new("hostname").output().ok();
            said.map(|said| String::from_utf8_lossy(&said.stdout).trim().trim_end_matches(".local").to_owned())
        };
        name.filter(|name| !name.is_empty()).unwrap_or("Computer".into())
    });
    NAME.clone()
}

/// Writes a file that only this user can read.
#[cfg(unix)]
pub fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    forget(path)?;
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?.write_all(bytes)
}

#[cfg(windows)]
pub fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::{Error, Write};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::FromRawHandle;

    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_WRITE, INVALID_HANDLE_VALUE, LocalFree};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows_sys::Win32::Storage::FileSystem::{CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    forget(path)?;
    let done = |ok: i32| if ok == 0 { Err(Error::last_os_error()) } else { Ok(()) };
    // SAFETY: every pointer is to something that lives until the call returns, and what Windows allocates is freed.
    unsafe {
        let mut token = std::ptr::null_mut();
        done(OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token))?;
        // Room for the user and the longest id there is, aligned like the pointer in it.
        let (mut user, mut size) = ([0u64; 16], 0);
        let read = done(GetTokenInformation(token, TokenUser, user.as_mut_ptr().cast(), 128, &mut size));
        CloseHandle(token);
        read?;
        let mut id = std::ptr::null_mut();
        done(ConvertSidToStringSidW((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut id))?;
        let len = (0..).take_while(|&i| *id.add(i) != 0).count();
        let name = String::from_utf16_lossy(std::slice::from_raw_parts(id, len));
        LocalFree(id.cast());
        // Only this user, and nothing from the folder.
        let rule: Vec<u16> = format!("D:P(A;;FA;;;{name})").encode_utf16().chain([0]).collect();
        let mut descriptor = std::ptr::null_mut();
        let none = std::ptr::null_mut();
        done(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            rule.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            none,
        ))?;
        let rules = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let none = std::ptr::null_mut();
        let file = CreateFileW(wide.as_ptr(), GENERIC_WRITE, 0, &rules, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, none);
        let failed = (file == INVALID_HANDLE_VALUE).then(Error::last_os_error);
        LocalFree(descriptor);
        match failed {
            Some(e) => Err(e),
            None => std::fs::File::from_raw_handle(file).write_all(bytes),
        }
    }
}

fn forget(path: &std::path::Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Keeps the computer from falling asleep on its own. The screen may still turn off.
pub struct Awake {
    #[cfg(windows)]
    _end: std::sync::mpsc::Sender<()>,
    #[cfg(not(windows))]
    helper: Option<std::process::Child>,
}

impl Awake {
    #[cfg(windows)]
    pub fn new() -> Self {
        use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
        let (end, ended) = std::sync::mpsc::channel::<()>();
        // It counts for as long as the thread that asked is there.
        std::thread::spawn(move || {
            unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
            let _ = ended.recv();
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        });
        Self { _end: end }
    }

    #[cfg(not(windows))]
    pub fn new() -> Self {
        // Both end by themselves when we do.
        let us = std::process::id().to_string();
        let mut command;
        if cfg!(target_os = "macos") {
            command = std::process::Command::new("caffeinate");
            command.args(["-i", "-w", &us]);
        } else {
            command = std::process::Command::new("systemd-inhibit");
            let wait = ["tail", "--pid", &us, "-f", "/dev/null"];
            command.args(["--what=idle:sleep", "--who=ffs", "--why=Phones may connect", "--mode=block"]).args(wait);
        }
        let none = std::process::Stdio::null;
        let helper = command.stdin(none()).stdout(none()).stderr(none()).spawn();
        Self { helper: helper.inspect_err(|e| eprintln!("ffs: the computer may fall asleep: {e}")).ok() }
    }
}

#[cfg(not(windows))]
impl Drop for Awake {
    fn drop(&mut self) {
        if let Some(mut helper) = self.helper.take() {
            let _ = helper.kill();
            let _ = helper.wait();
        }
    }
}

/// Starts ffs without a window.
pub fn start_in_background() -> std::io::Result<()> {
    let mut ffs = std::process::Command::new(std::env::current_exe()?);
    let none = std::process::Stdio::null;
    ffs.arg("--background").stdin(none()).stdout(none()).stderr(none()).spawn().map(drop)
}

/// Whether ffs starts when the user signs in.
pub fn start_at_sign_in(on: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_string_lossy();
    // Another ffs, for a test, does not touch the usual one.
    let name = format!("ffs{}", std::env::var("FFS_INSTANCE").unwrap_or_default());
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW};
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (key, name) = (wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run"), wide(&name));
        // SAFETY: the strings end with a zero and live until the calls return.
        let done = unsafe {
            if on {
                let command = wide(&format!("\"{exe}\" --sign-in"));
                let size = size_of_val(&command[..]) as u32;
                RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, command.as_ptr().cast(), size)
            } else {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr())
            }
        };
        match done {
            ERROR_SUCCESS => Ok(()),
            ERROR_FILE_NOT_FOUND if !on => Ok(()),
            code => Err(std::io::Error::from_raw_os_error(code as i32).to_string()),
        }
    }
    #[cfg(not(windows))]
    {
        let (folder, text) = if cfg!(target_os = "macos") {
            let exe = exe.replace('&', "&amp;").replace('<', "&lt;");
            let text = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict><key>Label</key>\
                 <string>{name}</string><key>ProgramArguments</key><array><string>{exe}</string>\
                 <string>--sign-in</string></array><key>RunAtLoad</key><true/></dict></plist>\n"
            );
            (dirs::home_dir().map(|home| home.join("Library/LaunchAgents").join(format!("{name}.plist"))), text)
        } else {
            let text = format!("[Desktop Entry]\nType=Application\nName=ffs\nExec=\"{exe}\" --sign-in\n");
            (dirs::config_dir().map(|config| config.join("autostart").join(format!("{name}.desktop"))), text)
        };
        let file = folder.ok_or("There is no folder for that.")?;
        let write = || {
            if !on {
                return forget(&file);
            }
            std::fs::create_dir_all(file.parent().unwrap_or(&file))?;
            std::fs::write(&file, text)
        };
        write().map_err(|e| format!("{}: {e}", file.display()))
    }
}

// Hiding a visible window blocks for 1s on Windows 11, minimizing it first does not.
pub fn hide(window: &winit::window::Window) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|h| h.as_raw()) {
            let on: i32 = 1;
            let what = DWMWA_TRANSITIONS_FORCEDISABLED as u32;
            // SAFETY: the window is alive and the attribute is a 4 byte BOOL.
            unsafe { DwmSetWindowAttribute(handle.hwnd.get() as _, what, (&raw const on).cast(), 4) };
        }
        window.set_minimized(true);
    }
    window.set_visible(false);
}

pub fn blur_behind(window: &winit::window::Window, on: bool) {
    #[cfg(windows)]
    {
        use winit::platform::windows::{BackdropType, WindowExtWindows};
        window.set_system_backdrop(if on { BackdropType::TransientWindow } else { BackdropType::None });
    }
    #[cfg(not(windows))]
    window.set_blur(on);
}

#[cfg(windows)]
pub fn current_env() -> HashMap<String, String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::TOKEN_QUERY;
    use windows_sys::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut env = HashMap::new();
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return env;
        }
        let mut block = std::ptr::null_mut();
        if CreateEnvironmentBlock(&mut block, token, 0) != 0 {
            let mut p = block as *const u16;
            while *p != 0 {
                let len = (0..).take_while(|&i| *p.add(i) != 0).count();
                let entry = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
                if let Some((name, value)) = entry.split_once('=').filter(|(n, _)| !n.is_empty()) {
                    env.insert(name.to_owned(), value.to_owned());
                }
                p = p.add(len + 1);
            }
            DestroyEnvironmentBlock(block);
        }
        CloseHandle(token);
    }
    env
}

// TODO: pass the environment of the caller.
#[cfg(not(windows))]
pub fn current_env() -> HashMap<String, String> {
    HashMap::new()
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn env_has_path() {
        let env = super::current_env();
        assert!(env.iter().any(|(k, v)| k.eq_ignore_ascii_case("path") && v.contains('\\')));
    }

    #[test]
    fn only_the_main_screen_is_cut_out() {
        // Two screens of 2x1 next to each other, the main one on the right.
        let pixels: Vec<u8> = (0..4).flat_map(|i| [i, 10, 20, 0]).collect();
        let main = super::cut(&pixels, (4, 1), (2, 0, 2, 1)).unwrap();
        assert_eq!((main.dimensions(), main.into_raw()), ((2, 1), vec![20, 10, 2, 255, 20, 10, 3, 255]));
        assert!(super::cut(&pixels, (4, 1), (4, 0, 2, 1)).is_none());
    }

    #[test]
    fn a_private_file_has_one_reader() {
        let file = std::env::temp_dir().join(format!("ffs-private-{}", std::process::id()));
        for text in ["first", "second"] {
            super::write_private(&file, text.as_bytes()).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        }
        let rules = std::process::Command::new("icacls").arg(&file).output().unwrap();
        let rules = String::from_utf8_lossy(&rules.stdout).into_owned();
        assert_eq!(rules.matches(":(").count(), 1, "{rules}");
        assert!(rules.contains(&std::env::var("USERNAME").unwrap()) && rules.contains(":(F)"), "{rules}");
        std::fs::remove_file(file).unwrap();
    }
}
