//! qiu music 桌面端：原生窗口（Windows 下 WebView2）加载内嵌服务，不打开浏览器。
//!
//! 性能：所有模式都附加解除垂直同步/帧率上限的浏览器参数，配合前端 120Hz 动画泵
//! 与渲染减负（去大范围毛玻璃、小图背景、离屏卡片跳过渲染）让滚动与切换尽量流畅。
//!
//! 白屏自愈：部分环境（远程桌面 / 虚拟显示器 / 受限沙箱）下，WebView2 的 Chromium 沙箱
//! 进程无法启动：窗口创建“成功”但画面发白、页面始终不加载。实测这类环境关闭沙箱即可正常
//! 加载，且仍可走 ANGLE D3D11 独立显卡硬件加速（Chromium 在 Windows 的合成器固定为
//! D3D11；`--use-angle=gl` 等 OpenGL 参数会退回 WARP 软件渲染，所以不用 OpenGL）。
//! 看门狗以“前端加载后向后端报到”（`/api/client-ready`）判定页面是否真正加载，分三级递进：
//! 0 普通模式（沙箱 + GPU）→ 1 关闭沙箱 + 保留 GPU 硬件加速（`--no-sandbox`）→
//! 2 关闭沙箱 + 软件渲染兜底（`--no-sandbox --disable-gpu`）。
//! 超时仍未报到就写入兼容标记（`1` / `2`）并重启；自动重启的实例等 2 秒让旧 WebView2
//! 释放数据目录、建窗最多重试 5 次，且脱离父进程组独立运行；之后每次启动直接走标记对应
//! 级别，不再经历白屏等待。可用 `--normal` 或 `MELODY_COMPAT=0` 强制普通模式。
//!
//! 单实例：Windows 下用命名互斥体保证只运行一个实例；重复启动时把已有主窗口带到前台并退出，
//! 避免多开争抢端口（7788）与 WebView2 用户数据目录导致的白屏/重启循环。
//!
//! 桌面歌词：独立的透明置顶悬浮窗（WebviewUrl::App 加载内嵌的 lyrics.html），
//! 由内嵌 HTTP 服务通过回调切换到主线程创建/显示/隐藏/锁定，页面通过 Tauri 命令
//! 轮询歌词状态并上报拖动、锁定、关闭操作。关闭时只隐藏窗口，保留拖动后的位置；
//! 拖动后的坐标（物理像素）会防抖写入数据目录的 lyrics_pos.json，下次启动恢复。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use melody::server::LyricsAction;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

/// 已创建的应用句柄：看门狗超时时借此让旧实例走正常退出流程，
/// 及时释放 WebView2 用户数据目录，避免重启出的实例建窗失败（0x80080005）
static APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();

/// 命令行兼容模式开关
const COMPAT_FLAG: &str = "--compat";
/// 强制普通模式（忽略兼容标记）
const NORMAL_FLAG: &str = "--normal";
/// 自动重启的兼容实例附带此参数：稍等旧 WebView2 释放用户数据目录后再建窗口
const RETRY_FLAG: &str = "--retry";
/// 兼容模式第 1 级：关闭 Chromium 沙箱，保留 ANGLE D3D11 硬件加速（独立显卡渲染，毛玻璃/滚动流畅）。
/// 远程桌面 / 虚拟显示器等环境下 Chromium 沙箱进程无法启动导致白屏，关掉沙箱即可正常加载。
const COMPAT_GPU_ARGS: &str =
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --no-sandbox";
/// 兼容模式第 2 级：GPU 也不可用时的软件渲染兜底
const COMPAT_SOFT_ARGS: &str =
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --no-sandbox --disable-gpu";
/// 解除垂直同步与帧率上限（前端动画泵限制在 120Hz，配合实现 120fps）
const FRAME_ARGS: &str = "--disable-frame-rate-limit --disable-gpu-vsync";
/// 普通模式等待前端页面报到的最长时间，超时认为白屏并升级到兼容模式
const WATCHDOG_WAIT_NORMAL: Duration = Duration::from_secs(5);
/// 兼容 GPU 模式等待页面报到的余量（给冷启动留足时间，避免被误降级到软件渲染）
const WATCHDOG_WAIT_COMPAT: Duration = Duration::from_secs(10);
/// 桌面歌词悬浮窗尺寸（逻辑像素）
const LYRICS_W: f64 = 860.0;
const LYRICS_H: f64 = 148.0;
/// 歌词悬浮窗距屏幕底部的距离（逻辑像素，留出任务栏空间）
const LYRICS_BOTTOM_GAP: f64 = 112.0;

/// 兼容模式标记文件：记录本机需要兼容模式，下次直接以兼容模式启动
fn compat_flag_file() -> PathBuf {
    melody::favorites::data_dir().join("compat.flag")
}

/// 启动诊断日志：仅当环境变量 `MELODY_DEBUG_LOG=1` 时追加写入数据目录的 `startup.log`
/// （记录兼容级别、看门狗与窗口创建错误，便于排查白屏问题；平时不产生任何文件）
fn debug_log(msg: &str) {
    let on = std::env::var("MELODY_DEBUG_LOG")
        .map(|v| v == "1")
        .unwrap_or(false);
    if !on {
        return;
    }
    let path = melody::favorites::data_dir().join("startup.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        use std::io::Write as _;
        let _ = writeln!(f, "[pid {}] {}", std::process::id(), msg);
    }
}

/// 读取已记录的兼容级别：`1` = 关沙箱保留 GPU，`2` = 软件渲染兜底，空/不存在 = 普通模式
fn flag_tier() -> u8 {
    match std::fs::read_to_string(compat_flag_file()) {
        Ok(s) => match s.trim() {
            "2" => 2,
            "" => 0,
            _ => 1,
        },
        Err(_) => 0,
    }
}

/// 以兼容模式重启自身：脱离当前进程组与管道（Windows 下不继承控制台句柄、尽量脱离作业对象），
/// 旧实例随即退出后新实例仍能独立存活；附带 `--retry` 让新实例稍等旧 WebView2 释放数据目录。
fn relaunch_compat() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    // 先释放单实例名字，重启出的实例才能接管
    #[cfg(windows)]
    release_single_instance();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        let spawn_with = |flags: u32| -> bool {
            std::process::Command::new(&exe)
                .arg(COMPAT_FLAG)
                .arg(RETRY_FLAG)
                .creation_flags(flags)
                .spawn()
                .is_ok()
        };
        // 优先脱离作业对象；若当前作业不允许 breakaway 再退回普通脱离方式
        if !(spawn_with(CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS | CREATE_BREAKAWAY_FROM_JOB)
            || spawn_with(CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS))
        {
            let _ = std::process::Command::new(&exe)
                .arg(COMPAT_FLAG)
                .arg(RETRY_FLAG)
                .spawn();
        }
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new(exe)
            .arg(COMPAT_FLAG)
            .arg(RETRY_FLAG)
            .spawn();
    }
}

/// 兼容级别对应的 WebView2 参数
fn browser_args_for(tier: u8, env_args: &Option<String>) -> String {
    if tier == 0 {
        FRAME_ARGS.to_string()
    } else if tier >= 2 {
        if let Some(custom) = env_args {
            custom.clone()
        } else {
            format!("{COMPAT_SOFT_ARGS} {FRAME_ARGS}")
        }
    } else {
        format!("{COMPAT_GPU_ARGS} {FRAME_ARGS}")
    }
}

/// Windows 单实例与窗口聚焦（直接声明 Win32 API，避免额外依赖）
#[cfg(windows)]
mod win32 {
    use core::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        pub fn CreateMutexW(attrs: *mut c_void, initial_owner: i32, name: *const u16) -> isize;
        pub fn CloseHandle(h: isize) -> i32;
        pub fn GetLastError() -> u32;
    }
    #[link(name = "user32")]
    extern "system" {
        pub fn EnumWindows(cb: extern "system" fn(isize, isize) -> i32, lparam: isize) -> i32;
        pub fn GetWindowTextW(hwnd: isize, buf: *mut u16, max: i32) -> i32;
        pub fn IsWindowVisible(hwnd: isize) -> i32;
        pub fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
        pub fn SetForegroundWindow(hwnd: isize) -> i32;
    }
}

/// 单实例互斥体句柄（进程存活期间保持打开，重启兼容实例前主动关闭以释放名字）
#[cfg(windows)]
static SINGLE_INSTANCE: OnceLock<isize> = OnceLock::new();

/// 尝试持有单实例互斥体；已有实例在运行时返回 None
#[cfg(windows)]
fn acquire_single_instance() -> Option<isize> {
    let name: Vec<u16> = "Local\\MelodyPlayerSingleInstance\0"
        .encode_utf16()
        .collect();
    unsafe {
        let h = win32::CreateMutexW(std::ptr::null_mut(), 0, name.as_ptr());
        if h == 0 {
            return None;
        }
        // ERROR_ALREADY_EXISTS = 183
        if win32::GetLastError() == 183 {
            win32::CloseHandle(h);
            None
        } else {
            Some(h)
        }
    }
}

#[cfg(windows)]
fn release_single_instance() {
    if let Some(h) = SINGLE_INSTANCE.get() {
        unsafe {
            win32::CloseHandle(*h);
        }
    }
}

#[cfg(windows)]
extern "system" fn focus_window_cb(hwnd: isize, lparam: isize) -> i32 {
    unsafe {
        let found = &mut *(lparam as *mut Option<isize>);
        if found.is_none() && win32::IsWindowVisible(hwnd) != 0 {
            let mut buf = [0u16; 64];
            let n = win32::GetWindowTextW(hwnd, buf.as_mut_ptr(), 64);
            let title = if n > 0 {
                String::from_utf16_lossy(&buf[..n as usize])
            } else {
                String::new()
            };
            if title == "qiu music" || title == "Melody" {
                *found = Some(hwnd);
                return 0;
            }
        }
    }
    1
}

/// 把已在运行的主窗口恢复并带到前台
#[cfg(windows)]
fn focus_existing_window() {
    let mut found: Option<isize> = None;
    unsafe {
        win32::EnumWindows(focus_window_cb, &mut found as *mut _ as isize);
        if let Some(h) = found {
            win32::ShowWindow(h, 9); // SW_RESTORE
            win32::SetForegroundWindow(h);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let force_normal = args.iter().any(|a| a == NORMAL_FLAG)
        || std::env::var("MELODY_COMPAT")
            .map(|v| v == "0")
            .unwrap_or(false);
    let force_compat = args.iter().any(|a| a == COMPAT_FLAG)
        || std::env::var("MELODY_COMPAT")
            .map(|v| v == "1")
            .unwrap_or(false);
    // 兼容级别：0 普通；1 关沙箱保留 GPU；2 软件渲染兜底。
    // 环境变量 MELODY_WV2_ARGS 可直接覆盖浏览器参数（视为第 2 级，不再自动重启）。
    let env_args = std::env::var("MELODY_WV2_ARGS")
        .ok()
        .filter(|s| !s.trim().is_empty());
    let tier = if force_normal {
        0
    } else if env_args.is_some() {
        2
    } else if force_compat {
        flag_tier().max(1)
    } else {
        flag_tier()
    };
    let browser_args = browser_args_for(tier, &env_args);
    // 只在 0/1 级启用看门狗：超时自动升级到下一级并重启
    let watchdog = !force_normal && tier < 2;
    debug_log(&format!(
        "start tier={tier} watchdog={watchdog} args={browser_args}"
    ));
    // 单实例：重复启动时聚焦已有窗口并退出，避免多开抢端口 / 抢 WebView2 数据目录
    let is_retry = args.iter().any(|a| a == RETRY_FLAG);
    #[cfg(windows)]
    {
        if is_retry {
            // 重启出的实例：等旧实例退出释放单实例互斥体（最多 6 秒）
            let mut got = None;
            for _ in 0..30 {
                if let Some(h) = acquire_single_instance() {
                    got = Some(h);
                    break;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            match got {
                Some(h) => {
                    let _ = SINGLE_INSTANCE.set(h);
                }
                None => {
                    debug_log("retry launch: single-instance lock still held, abort");
                    return;
                }
            }
        } else if let Some(h) = acquire_single_instance() {
            let _ = SINGLE_INSTANCE.set(h);
        } else {
            debug_log("another instance is running: focusing existing window and exiting");
            focus_existing_window();
            return;
        }
    }
    // 自动重启出的兼容实例先稍等片刻，让上一个进程的 WebView2 子进程彻底释放用户数据目录
    if is_retry {
        debug_log("retry launch: waiting 2s before window creation");
        std::thread::sleep(Duration::from_millis(2000));
    }

    // 启动内嵌服务（首选 7788，被占用时自动换系统分配的端口）
    let port = match melody::server::spawn_in_background(7788) {
        Ok(p) => p,
        Err(e) => {
            show_error(&format!("qiu music 服务启动失败：{e}"));
            return;
        }
    };
    debug_log(&format!("server port {port}"));
    let url = match format!("http://127.0.0.1:{port}/").parse::<tauri::Url>() {
        Ok(u) => u,
        Err(e) => {
            show_error(&format!("本地服务地址无效：{e}"));
            return;
        }
    };

    // 看门狗：等待前端页面向后端报到；超时仍未报到说明当前级别白屏，
    // 记下下一级兼容标记并以兼容模式重启。
    if watchdog {
        let next_flag = if tier == 0 { "1" } else { "2" };
        let wait = if tier == 0 {
            WATCHDOG_WAIT_NORMAL
        } else {
            WATCHDOG_WAIT_COMPAT
        };
        std::thread::spawn(move || {
            let deadline = Instant::now() + wait;
            while Instant::now() < deadline {
                if melody::server::client_ready() {
                    debug_log(&format!("client-ready observed at tier {tier}"));
                    return; // 前端已正常加载，放行
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if melody::server::client_ready() {
                debug_log(&format!("client-ready observed at tier {tier} (late)"));
                return;
            }
            debug_log(&format!(
                "watchdog timeout at tier {tier} -> write flag {next_flag} and relaunch"
            ));
            let _ = std::fs::write(compat_flag_file(), next_flag);
            relaunch_compat();
            // 当前进程的 WebView2 是白屏状态：优先走应用正常退出（释放 WebView2 数据目录），
            // 若 3 秒内未能退出则强制结束进程
            if let Some(handle) = APP_HANDLE.get() {
                debug_log("requesting graceful exit of white-screen instance");
                handle.exit(0);
                std::thread::sleep(Duration::from_millis(3000));
            }
            std::process::exit(0);
        });
    }

    let browser_args_for_setup = browser_args.clone();
    let browser_args_for_handler = browser_args.clone();

    let result = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_lyrics_state,
            lyrics_window_cmd,
            lyrics_font_data,
            set_app_orientation
        ])
        .setup(move |app| {
            let _ = APP_HANDLE.set(app.handle().clone());
            debug_log("setup: creating main window");
            // 上次正常退出时保存的横竖屏状态（settings.json 的 orientation）：启动直接按该方向创建窗口
            let landscape = saved_orientation();
            let (start_w, start_h, min_w, min_h) = if landscape {
                (900.0, 520.0, 680.0, 420.0)
            } else {
                (520.0, 900.0, 400.0, 680.0)
            };
            debug_log(&format!("main window orientation landscape={landscape}"));
            let mut last_err = None;
            for attempt in 1..=5 {
                if app.get_webview_window("main").is_some() {
                    debug_log("main window already exists");
                    last_err = None;
                    break;
                }
                let mut builder =
                    WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.clone()))
                        .title("qiu music")
                        // 无边框窗口：不显示系统标题栏（软件名），顶栏颜色与内容融为一体，
                        // 拖拽 / 最小化 / 关闭由页面顶栏自己完成（capabilities 已放行）
                        .decorations(false)
                        .inner_size(start_w, start_h)
                        .min_inner_size(min_w, min_h)
                        .resizable(true)
                        .center();
                builder = builder.additional_browser_args(&browser_args_for_setup);
                if let Some(dir) = webview_data_dir() {
                    builder = builder.data_directory(dir);
                }
                match builder.build() {
                    Ok(_) => {
                        debug_log(&format!("main window built (attempt {attempt})"));
                        last_err = None;
                        break;
                    }
                    Err(e) => {
                        debug_log(&format!(
                            "main window build failed (attempt {attempt}): {e}"
                        ));
                        last_err = Some(e);
                        if attempt < 5 {
                            std::thread::sleep(Duration::from_millis(1500));
                        }
                    }
                }
            }
            if let Some(e) = last_err {
                return Err(e.into());
            }

            // 注册桌面歌词窗口控制器：HTTP 服务线程触发 -> 切回主线程创建/显示/隐藏/锁定悬浮窗
            let handle = app.handle().clone();
            let handler_args = browser_args_for_handler.clone();
            melody::server::set_lyrics_handler(Arc::new(move |action| {
                let handle = handle.clone();
                let h_args = handler_args.clone();
                let main_handle = handle.clone();
                let _ = handle.run_on_main_thread(move || {
                    handle_lyrics_action(&main_handle, action, &h_args);
                });
            }));
            // 上次退出时桌面歌词处于打开状态：自动恢复悬浮窗（含锁定穿透与保存的位置）
            melody::server::auto_show_lyrics();
            Ok(())
        })
        .on_window_event(|window, event| match window.label() {
            "lyrics" => match event {
                WindowEvent::Moved(pos) => {
                    if let Ok(size) = window.outer_size() {
                        record_lyrics_pos((pos.x, pos.y, size.width as i32, size.height as i32));
                    }
                }
                WindowEvent::CloseRequested { .. } => flush_lyrics_pos(),
                WindowEvent::Destroyed => {
                    flush_lyrics_pos();
                    melody::server::notify_lyrics_closed();
                }
                _ => {}
            },
            "main" => {
                if matches!(event, WindowEvent::CloseRequested { .. }) {
                    flush_lyrics_pos();
                }
                if matches!(event, WindowEvent::Destroyed) {
                    flush_lyrics_pos();
                    // 主窗口关闭后退出应用（连带销毁桌面歌词悬浮窗）
                    window.app_handle().exit(0);
                }
            }
            _ => {}
        })
        .run(tauri::generate_context!());

    if let Err(e) = result {
        debug_log(&format!("tauri run error at tier {tier}: {e}"));
        // 当前级别创建失败时，记下下一级兼容标记并尝试兼容模式兜底
        if tier < 2 && !force_normal {
            let next_flag = if tier == 0 { "1" } else { "2" };
            let _ = std::fs::write(compat_flag_file(), next_flag);
            relaunch_compat();
            return;
        }
        show_error(&format!("qiu music 启动失败：{e}"));
    }
}

/// 桌面歌词位置保存文件（物理像素坐标，重启后仍停在上次拖动的位置）
fn lyrics_pos_file() -> PathBuf {
    melody::favorites::data_dir().join("lyrics_pos.json")
}

/// 桌面歌词窗口矩形：(x, y, w, h)，均为物理像素
type LyricsRect = (i32, i32, i32, i32);

static PENDING_LYRICS_POS: OnceLock<Mutex<Option<LyricsRect>>> = OnceLock::new();
static LYRICS_POS_GEN: AtomicU64 = AtomicU64::new(0);

fn write_lyrics_pos(rect: LyricsRect) {
    let path = lyrics_pos_file();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let json = serde_json::json!({
        "x": rect.0, "y": rect.1, "w": rect.2, "h": rect.3
    })
    .to_string();
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, json).is_ok() && std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// 拖动时窗口会连续触发 Moved：防抖 280ms 合并写入，松手后即落盘
fn record_lyrics_pos(rect: LyricsRect) {
    let gen = LYRICS_POS_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    if let Ok(mut g) = PENDING_LYRICS_POS.get_or_init(|| Mutex::new(None)).lock() {
        *g = Some(rect);
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(280));
        if LYRICS_POS_GEN.load(Ordering::SeqCst) != gen {
            return;
        }
        let pending = PENDING_LYRICS_POS
            .get()
            .and_then(|m| m.lock().ok())
            .and_then(|mut g| g.take());
        if let Some(r) = pending {
            write_lyrics_pos(r);
        }
    });
}

/// 隐藏/退出前立即落盘尚未写入的最终位置
fn flush_lyrics_pos() {
    LYRICS_POS_GEN.fetch_add(1, Ordering::SeqCst);
    let pending = PENDING_LYRICS_POS
        .get()
        .and_then(|m| m.lock().ok())
        .and_then(|mut g| g.take());
    if let Some(r) = pending {
        write_lyrics_pos(r);
    }
}

/// 读取上次保存的位置，并校验它仍与某块显示器有足够重叠（换分辨率/拔掉副屏后自动回到底部居中）
/// 返回矩形及所在显示器的缩放比例
fn saved_lyrics_rect(app: &AppHandle, fallback_scale: f64) -> Option<(LyricsRect, f64)> {
    let text = std::fs::read_to_string(lyrics_pos_file()).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let x = v.get("x")?.as_i64()? as i32;
    let y = v.get("y")?.as_i64()? as i32;
    let mut w = v.get("w").and_then(|n| n.as_i64()).unwrap_or(0) as i32;
    let mut h = v.get("h").and_then(|n| n.as_i64()).unwrap_or(0) as i32;
    if w < 120 || h < 40 {
        w = (LYRICS_W * fallback_scale).round() as i32;
        h = (LYRICS_H * fallback_scale).round() as i32;
    }
    let monitors = app.available_monitors().ok()?;
    let mut best: Option<(i32, f64)> = None;
    for m in monitors.iter() {
        let mp = m.position();
        let ms = m.size();
        let ix = (x + w).min(mp.x + ms.width as i32) - x.max(mp.x);
        let iy = (y + h).min(mp.y + ms.height as i32) - y.max(mp.y);
        if ix >= 80 && iy >= 36 {
            let area = ix.saturating_mul(iy);
            if best.map(|(a, _)| area > a).unwrap_or(true) {
                best = Some((area, m.scale_factor()));
            }
        }
    }
    best.map(|(_, scale)| ((x, y, w, h), scale))
}

/// 可选：用环境变量把 WebView2 用户数据目录重定向到指定路径（便携/测试时避免写入系统盘）
fn webview_data_dir() -> Option<PathBuf> {
    std::env::var("MELODY_WEBVIEW_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
}

fn handle_lyrics_action(app: &AppHandle, action: LyricsAction, browser_args: &str) {
    match action {
        LyricsAction::Show => show_lyrics_window(app, browser_args),
        LyricsAction::Hide => {
            flush_lyrics_pos();
            // 只隐藏不销毁：再次打开时秒开，并保留用户拖动后的位置
            if let Some(w) = app.get_webview_window("lyrics") {
                let _ = w.set_ignore_cursor_events(false);
                let _ = w.hide();
            }
        }
        LyricsAction::SetLocked(locked) => {
            if let Some(w) = app.get_webview_window("lyrics") {
                let _ = w.set_ignore_cursor_events(locked);
            }
        }
    }
}

/// 创建（或显示）透明、无边框、始终置顶的桌面歌词悬浮窗：
/// 有保存位置且仍在屏幕内则回到上次拖动的位置，否则默认放在主屏底部居中
fn show_lyrics_window(app: &AppHandle, browser_args: &str) {
    if let Some(w) = app.get_webview_window("lyrics") {
        let _ = w.show();
        let _ = w.set_ignore_cursor_events(melody::server::lyrics_locked());
        return;
    }

    let mut builder =
        WebviewWindowBuilder::new(app, "lyrics", WebviewUrl::App("lyrics.html".into()))
            .title("qiu music 桌面歌词")
            .inner_size(LYRICS_W, LYRICS_H)
            .min_inner_size(420.0, 110.0)
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .shadow(false)
            .focused(false)
            .visible(true);

    let mut scale = 1.0_f64;
    if let Ok(Some(monitor)) = app.primary_monitor() {
        scale = monitor.scale_factor();
        let size = monitor.size();
        let pos = monitor.position();
        let logical_w = size.width as f64 / scale;
        let logical_h = size.height as f64 / scale;
        let x = pos.x as f64 / scale + ((logical_w - LYRICS_W) / 2.0).max(0.0);
        let y = pos.y as f64 / scale + (logical_h - LYRICS_H - LYRICS_BOTTOM_GAP).max(0.0);
        builder = builder.position(x, y);
    }
    // 已有保存位置：直接用保存的坐标创建，避免先闪到默认位置再跳过去
    let saved = saved_lyrics_rect(app, scale);
    if let Some(((sx, sy, _, _), saved_scale)) = saved {
        builder = builder.position(sx as f64 / saved_scale, sy as f64 / saved_scale);
    }
    builder = builder.additional_browser_args(browser_args);
    if let Some(dir) = webview_data_dir() {
        builder = builder.data_directory(dir);
    }

    match builder.build() {
        Ok(w) => {
            // 再用物理像素精确定位一次（跨 DPI 时与保存坐标完全一致）
            if let Some(((sx, sy, _, _), _)) = saved {
                let _ = w.set_position(tauri::PhysicalPosition::new(sx, sy));
            }
            let _ = w.set_ignore_cursor_events(melody::server::lyrics_locked());
        }
        Err(e) => {
            eprintln!("桌面歌词窗口创建失败: {e}");
            melody::server::notify_lyrics_closed();
        }
    }
}

/// 读取设置文件里保存的横竖屏状态（landscape = 横屏）
fn saved_orientation() -> bool {
    let path = melody::favorites::data_dir().join("settings.json");
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| {
            v.get("orientation")
                .and_then(|x| x.as_str())
                .map(|s| s == "landscape")
        })
        .unwrap_or(false)
}

/// 歌词悬浮窗轮询：返回窗口状态与当前歌词行/进度信息
#[tauri::command]
fn get_lyrics_state() -> serde_json::Value {
    melody::server::lyrics_snapshot()
}

/// 横竖屏切换：把主窗口调整为竖屏 520×900 或横屏 900×520，并同步最小尺寸限制
#[tauri::command]
fn set_app_orientation(window: tauri::WebviewWindow, landscape: bool) -> serde_json::Value {
    if landscape {
        let _ = window.set_min_size(Some(tauri::Size::Logical(tauri::LogicalSize::new(
            680.0, 420.0,
        ))));
        let _ = window.set_size(tauri::LogicalSize::new(900.0, 520.0));
    } else {
        let _ = window.set_min_size(Some(tauri::Size::Logical(tauri::LogicalSize::new(
            400.0, 680.0,
        ))));
        let _ = window.set_size(tauri::LogicalSize::new(520.0, 900.0));
    }
    let _ = window.center();
    serde_json::json!({ "ok": true, "landscape": landscape })
}

/// 桌面歌词自定义字体：返回字体文件 base64 数据（仅悬浮窗页面调用）
#[tauri::command]
fn lyrics_font_data(id: String) -> Result<String, String> {
    melody::server::lyrics_font_base64(&id)
}

/// 歌词悬浮窗主动操作：拖动 / 关闭 / 锁定穿透
#[tauri::command]
fn lyrics_window_cmd(
    window: tauri::WebviewWindow,
    action: String,
    value: Option<bool>,
) -> serde_json::Value {
    match action.as_str() {
        "drag" => {
            let _ = window.start_dragging();
        }
        "hide" => {
            flush_lyrics_pos();
            // 隐藏而非销毁：保留位置，主窗口再次打开时直接显示
            let _ = window.set_ignore_cursor_events(false);
            let _ = window.hide();
            melody::server::set_lyrics_open(false);
        }
        "lock" => {
            let locked = value.unwrap_or(false);
            let _ = window.set_ignore_cursor_events(locked);
            melody::server::set_lyrics_locked(locked);
        }
        _ => {}
    }
    serde_json::json!({ "ok": true })
}

#[cfg(windows)]
fn show_error(msg: &str) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(
            hwnd: *mut core::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            u_type: u32,
        ) -> i32;
    }
    let text: Vec<u16> = msg.encode_utf16().chain(std::iter::once(0)).collect();
    let caption: Vec<u16> = "qiu music"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), 0x10);
    }
}

#[cfg(not(windows))]
fn show_error(msg: &str) {
    eprintln!("{msg}");
}
