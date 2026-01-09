#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{thread, time::Duration};
use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::process::Command;
use std::collections::HashMap;
use tauri::{Manager, Emitter, AppHandle, WebviewWindowBuilder, WebviewUrl, State, window};
use tauri::menu::{Menu, MenuItem, ContextMenu}; 
use tauri::tray::TrayIconBuilder;
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_global_shortcut::{Code, Modifiers, ShortcutState, GlobalShortcutExt};
use sysinfo::{Networks, System}; 
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::Graphics::Gdi::*; 
use windows::core::PCWSTR;
use serde::{Serialize, Deserialize};
use serde_json::json;
use chrono::Local;
use std::os::windows::process::CommandExt;

const LABEL: &str = "speedbar";
const HISTORY_LABEL: &str = "history_window";
const SETTINGS_LABEL: &str = "settings_window";
const SPEEDTEST_LABEL: &str = "speedtest_window";
const CLICK_THROUGH: bool = false;

struct AppState {
    should_clear: Arc<AtomicBool>,
    is_hidden: Arc<AtomicBool>, 
}

#[derive(Serialize, Deserialize, Debug, Clone)]
struct DayRecord { date: String, download: u64, upload: u64 }

#[derive(Serialize, Deserialize, Debug, Clone)]
struct AppSettings {
    theme_color: String,
    data_limit_mb: u64,
    network_interface: String,
    #[serde(default)] 
    ghost_mode: bool, 
}

fn is_fullscreen_active() -> bool {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() { return false; }
        let mut window_rect = RECT::default();
        if GetWindowRect(hwnd, &mut window_rect).is_err() { return false; }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut monitor_info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut monitor_info);
        let m_rect = monitor_info.rcMonitor;
        return window_rect.left == m_rect.left && 
               window_rect.top == m_rect.top && 
               window_rect.right == m_rect.right && 
               window_rect.bottom == m_rect.bottom;
    }
}

// --- COMMANDS ---
#[tauri::command]
fn get_ip_info() -> (String, String) {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let local_cmd = Command::new("powershell").args(["-NoProfile", "-Command", "Get-NetIPAddress -AddressFamily IPv4 | Where-Object {$_.InterfaceAlias -notlike '*Loopback*'} | Select-Object -ExpandProperty IPAddress -First 1"]).creation_flags(CREATE_NO_WINDOW).output();
    let local = match local_cmd { Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(), Err(_) => "Unknown".to_string() };
    let pub_cmd = Command::new("powershell").args(["-NoProfile", "-Command", "irm https://api.ipify.org"]).creation_flags(CREATE_NO_WINDOW).output();
    let public = match pub_cmd { Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(), Err(_) => "Offline".to_string() };
    (local, public)
}

#[tauri::command]
fn run_ping_test() -> String { get_ping() }

#[tauri::command]
fn exit_app(app: AppHandle) { app.exit(0); }

// --- OPEN CONTEXT MENU (Native) ---
#[tauri::command]
fn show_context_menu(app: AppHandle, window: tauri::Window) {
    let speedtest_i = MenuItem::with_id(&app, "speedtest", "🚀 Speed Test", true, None::<&str>).unwrap();
    let history_i = MenuItem::with_id(&app, "history", "📊 History", true, None::<&str>).unwrap();
    let settings_i = MenuItem::with_id(&app, "settings", "⚙️ Settings", true, None::<&str>).unwrap();
    let quit_i = MenuItem::with_id(&app, "quit", "❌ Exit", true, None::<&str>).unwrap();
    
    let menu = Menu::with_items(&app, &[&speedtest_i, &history_i, &settings_i, &quit_i]).unwrap();
    
    // Ab ye chalega kyunki 'window' ka type ab 'Window' hai
    let _ = menu.popup(window);
}

fn handle_menu_click(app: &AppHandle, id: &str) {
    match id {
        "quit" => app.exit(0),
        "history" => { 
            if let Some(win) = app.get_webview_window(HISTORY_LABEL) { let _ = win.set_focus(); } 
            else { let _ = WebviewWindowBuilder::new(app, HISTORY_LABEL, WebviewUrl::App("history.html".into())).title("Traffic History").inner_size(500.0, 600.0).resizable(false).build(); } 
        },
        "settings" => { 
            if let Some(win) = app.get_webview_window(SETTINGS_LABEL) { let _ = win.set_focus(); } 
            else { let _ = WebviewWindowBuilder::new(app, SETTINGS_LABEL, WebviewUrl::App("settings.html".into())).title("Settings").inner_size(400.0, 500.0).resizable(false).build(); } 
        },
        "speedtest" => { 
            if let Some(win) = app.get_webview_window(SPEEDTEST_LABEL) { let _ = win.set_focus(); } 
            else { let _ = WebviewWindowBuilder::new(app, SPEEDTEST_LABEL, WebviewUrl::App("speedtest.html".into())).title("Speed Meter Test").inner_size(450.0, 500.0).resizable(false).build(); } 
        },
        _ => {}
    }
}

fn get_ping() -> String {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let output = Command::new("ping").args(["-n", "1", "-w", "1000", "8.8.8.8"]).creation_flags(CREATE_NO_WINDOW).output();
    if let Ok(o) = output {
        let stdout = String::from_utf8_lossy(&o.stdout);
        if let Some(time_idx) = stdout.find("time=") {
            let rest = &stdout[time_idx + 5..];
            if let Some(end_idx) = rest.find("ms") { return format!("{} ms", &rest[..end_idx]); }
        } else if let Some(_) = stdout.find("time<") { return "<1 ms".to_string(); }
    }
    "ERR".to_string()
}

fn get_history_path(app: &AppHandle) -> PathBuf { app.path().app_data_dir().unwrap().join("traffic_history.json") }
fn get_settings_path(app: &AppHandle) -> PathBuf { app.path().app_data_dir().unwrap().join("app_settings.json") }

fn load_history(path: &PathBuf) -> Vec<DayRecord> {
    if path.exists() {
        if let Ok(mut file) = File::open(path) {
            let mut data = String::new();
            if file.read_to_string(&mut data).is_ok() {
                if let Ok(records) = serde_json::from_str::<Vec<DayRecord>>(&data) { return records; }
            }
        }
    }
    Vec::new()
}

fn save_history(path: &PathBuf, records: &Vec<DayRecord>) {
    if let Some(parent) = path.parent() { let _ = fs::create_dir_all(parent); }
    if let Ok(json) = serde_json::to_string_pretty(records) { let _ = fs::write(path, json); }
}

fn load_settings(path: &PathBuf) -> AppSettings {
    if path.exists() {
        if let Ok(content) = fs::read_to_string(path) {
            if let Ok(settings) = serde_json::from_str::<AppSettings>(&content) { return settings; }
        }
    }
    AppSettings { theme_color: "#00ffff".to_string(), data_limit_mb: 0, network_interface: "All".to_string(), ghost_mode: false }
}

#[tauri::command]
fn get_network_interfaces() -> Vec<String> {
    let nets = Networks::new_with_refreshed_list();
    let mut interfaces: Vec<String> = nets.iter().map(|(name, _)| name.clone()).collect();
    interfaces.sort();
    interfaces.insert(0, "All".to_string());
    interfaces
}

#[tauri::command]
fn get_app_settings(app: AppHandle) -> AppSettings { load_settings(&get_settings_path(&app)) }

#[tauri::command]
fn save_app_settings(app: AppHandle, settings: AppSettings) {
    let path = get_settings_path(&app);
    if let Some(parent) = path.parent() { let _ = fs::create_dir_all(parent); }
    if let Ok(json) = serde_json::to_string_pretty(&settings) { let _ = fs::write(path, json); }
    let _ = app.emit("theme-update", settings.theme_color);
}

#[tauri::command]
fn get_traffic_history(app: AppHandle) -> Vec<DayRecord> { load_history(&get_history_path(&app)) }

#[tauri::command]
fn clear_traffic_history(app: AppHandle, state: State<'_, AppState>) -> bool {
    let path = get_history_path(&app);
    if path.exists() { let _ = fs::remove_file(path); }
    state.should_clear.store(true, Ordering::Relaxed);
    true
}

fn to_wstring(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }
fn hwnd_from_tauri(win: &tauri::WebviewWindow) -> HWND { let raw = win.hwnd().expect("No HWND"); unsafe { std::mem::transmute(raw) } }
fn apply_styles(hwnd: HWND) {
    unsafe {
        let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        ex |= WS_EX_TOOLWINDOW.0 as isize | WS_EX_NOACTIVATE.0 as isize | WS_EX_LAYERED.0 as isize;
        if CLICK_THROUGH { ex |= WS_EX_TRANSPARENT.0 as isize; }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}
fn get_taskbar_rect() -> RECT {
    unsafe {
        let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, ..Default::default() };
        SHAppBarMessage(ABM_GETTASKBARPOS, &mut abd);
        abd.rc
    }
}
fn get_tray_rect() -> Option<RECT> {
    unsafe {
        let class_name = to_wstring("Shell_TrayWnd");
        let taskbar = FindWindowW(PCWSTR(class_name.as_ptr()), PCWSTR::null()).ok()?;
        let tray_class = to_wstring("TrayNotifyWnd");
        let tray = FindWindowExW(Some(taskbar), None, PCWSTR(tray_class.as_ptr()), PCWSTR::null()).ok()?;
        let mut r = RECT::default();
        if GetWindowRect(tray, &mut r).is_ok() { Some(r) } else { None }
    }
}
fn move_near_taskbar(hwnd: HWND, w: i32, h: i32) {
    let taskbar_rect = get_taskbar_rect();
    let mut x = taskbar_rect.right - w - 20; 
    let mut y = taskbar_rect.top + (taskbar_rect.bottom - taskbar_rect.top - h) / 2;
    if let Some(tray_rect) = get_tray_rect() {
        let gap = -4; 
        x = tray_rect.left - w - gap;
        y = taskbar_rect.top + (taskbar_rect.bottom - taskbar_rect.top - h) / 2;
    }
    unsafe { let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW); }
}
fn format_rate(v: f64) -> String {
    const KB: f64 = 1024.0; const MB: f64 = KB * 1024.0;
    if v >= MB { format!("{:.2} MB/s", v / MB) } else if v >= KB { format!("{:.2} KB/s", v / KB) } else { format!("{:.0} B/s", v) }
}
fn format_bytes(v: u64) -> String {
    let v = v as f64; const KB: f64 = 1024.0; const MB: f64 = KB * 1024.0; const GB: f64 = MB * 1024.0;
    if v >= GB { format!("{:.2} GB", v / GB) } else if v >= MB { format!("{:.2} MB", v / MB) } else if v >= KB { format!("{:.2} KB", v / KB) } else { format!("{:.0} B", v) }
}
fn force_on_top(hwnd: HWND) { unsafe { let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } }

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init()) 
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![])))
        .plugin(tauri_plugin_global_shortcut::Builder::new().with_handler(move |app, shortcut, event| {
            if event.state == ShortcutState::Pressed {
                if shortcut.matches(Modifiers::CONTROL | Modifiers::ALT, Code::KeyH) {
                    let state = app.state::<AppState>();
                    let is_hidden = state.is_hidden.load(Ordering::Relaxed);
                    if let Some(win) = app.get_webview_window(LABEL) {
                        if is_hidden { let _ = win.show(); state.is_hidden.store(false, Ordering::Relaxed); } 
                        else { let _ = win.hide(); state.is_hidden.store(true, Ordering::Relaxed); }
                    }
                }
            }
        }).build())
        .on_menu_event(|app, event| {
             handle_menu_click(app, event.id().as_ref());
        })
        .invoke_handler(tauri::generate_handler![
            get_traffic_history, clear_traffic_history, get_app_settings, save_app_settings, 
            get_network_interfaces, run_ping_test, get_ip_info, exit_app,
            show_context_menu 
        ])
        .setup(|app| {
            let should_clear = Arc::new(AtomicBool::new(false));
            let is_hidden = Arc::new(AtomicBool::new(false));
            
            app.manage(AppState { 
                should_clear: should_clear.clone(),
                is_hidden: is_hidden.clone() 
            });

            let _ = app.global_shortcut().register(tauri_plugin_global_shortcut::Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyH));
            let autostart_manager = app.autolaunch();
            if !autostart_manager.is_enabled().unwrap_or(false) { let _ = autostart_manager.enable(); }
            
            let history_path = get_history_path(app.handle());
            let settings_path = get_settings_path(app.handle());
            let thread_history_path = history_path.clone();
            let thread_settings_path = settings_path.clone();
            let app_handle = app.handle().clone();

            let ping_value = Arc::new(Mutex::new("...".to_string()));
            let thread_ping = ping_value.clone();
            thread::spawn(move || {
                loop {
                    let p = get_ping();
                    if let Ok(mut val) = thread_ping.lock() { *val = p; }
                    thread::sleep(Duration::from_secs(1));
                }
            });

            let settings_i = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
            let speedtest_i = MenuItem::with_id(app, "speedtest", "Speed Meter Test", true, None::<&str>)?;
            let history_i = MenuItem::with_id(app, "history", "Traffic History", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Exit Speedometer", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&settings_i, &speedtest_i, &history_i, &quit_i])?;

            let _tray = TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .show_menu_on_left_click(true)
                .build(app)?;

            let win = app.get_webview_window(LABEL).unwrap();
            let hwnd = hwnd_from_tauri(&win);
            apply_styles(hwnd);
            move_near_taskbar(hwnd, 130, 40); 
            let emitter = win.clone();
            let hwnd_val = hwnd.0 as isize;
            let is_hidden_clone = is_hidden.clone();

            thread::spawn(move || {
                let thread_hwnd = HWND(hwnd_val as *mut _);
                let mut nets = Networks::new_with_refreshed_list();
                let mut sys = System::new_all();
                let mut interface_last_rx: HashMap<String, u64> = HashMap::new();
                let mut interface_last_tx: HashMap<String, u64> = HashMap::new();
                
                thread::sleep(Duration::from_millis(500));
                nets.refresh();
                for (name, data) in &nets {
                    interface_last_rx.insert(name.clone(), data.total_received());
                    interface_last_tx.insert(name.clone(), data.total_transmitted());
                }
                let mut history = load_history(&thread_history_path);
                let mut save_counter = 0;
                let mut alert_shown = false;
                let mut current_settings = load_settings(&thread_settings_path);
                let mut settings_check_counter = 0;
                let mut interface_refresh_counter = 0;
                let mut ghost_hidden = false;

                loop {
                    thread::sleep(Duration::from_millis(500));
                    
                    let user_wants_hidden = is_hidden_clone.load(Ordering::Relaxed);
                    if user_wants_hidden {
                    } else {
                        if current_settings.ghost_mode {
                            let is_fs = is_fullscreen_active();
                            if is_fs && !ghost_hidden { unsafe { let _ = ShowWindow(thread_hwnd, SW_HIDE); } ghost_hidden = true; } 
                            else if !is_fs && ghost_hidden { unsafe { let _ = ShowWindow(thread_hwnd, SW_SHOWNA); } ghost_hidden = false; }
                        } else if !current_settings.ghost_mode && ghost_hidden {
                            unsafe { let _ = ShowWindow(thread_hwnd, SW_SHOWNA); } ghost_hidden = false;
                        }
                        if !ghost_hidden { move_near_taskbar(thread_hwnd, 130, 40); force_on_top(thread_hwnd); }
                    }

                    if should_clear.load(Ordering::Relaxed) {
                        history.clear(); save_history(&thread_history_path, &history); should_clear.store(false, Ordering::Relaxed);
                        alert_shown = false; interface_last_rx.clear(); interface_last_tx.clear(); nets.refresh();
                        for (name, data) in &nets {
                            interface_last_rx.insert(name.clone(), data.total_received());
                            interface_last_tx.insert(name.clone(), data.total_transmitted());
                        }
                    }
                    settings_check_counter += 1; if settings_check_counter >= 5 { current_settings = load_settings(&thread_settings_path); settings_check_counter = 0; }
                    interface_refresh_counter += 1; if interface_refresh_counter >= 25 { nets.refresh_list(); interface_refresh_counter = 0; }
                    nets.refresh();
                    
                    let mut total_dr = 0; let mut total_dt = 0;
                    for (name, data) in &nets {
                        if current_settings.network_interface != "All" && !current_settings.network_interface.is_empty() && current_settings.network_interface != *name { continue; }
                        let current_rx = data.total_received(); let current_tx = data.total_transmitted();
                        let prev_rx = *interface_last_rx.get(name).unwrap_or(&current_rx); let prev_tx = *interface_last_tx.get(name).unwrap_or(&current_tx);
                        total_dr += current_rx.saturating_sub(prev_rx); total_dt += current_tx.saturating_sub(prev_tx);
                        interface_last_rx.insert(name.clone(), current_rx); interface_last_tx.insert(name.clone(), current_tx);
                    }
                    sys.refresh_cpu(); sys.refresh_memory();
                    let cpu_usage = sys.global_cpu_info().cpu_usage();
                    let ram_usage = sys.used_memory() as f64 / sys.total_memory() as f64 * 100.0;
                    let today = Local::now().format("%Y-%m-%d").to_string();
                    let today_up_total; let today_down_total;

                    if let Some(record) = history.iter_mut().find(|r| r.date == today) {
                        record.download += total_dr; record.upload += total_dt; today_up_total = record.upload; today_down_total = record.download;
                    } else {
                        alert_shown = false; history.push(DayRecord { date: today, download: total_dr, upload: total_dt }); today_up_total = total_dt; today_down_total = total_dr;
                    }
                    save_counter += 1; if save_counter >= 50 { save_history(&thread_history_path, &history); save_counter = 0; }
                    let today_total = today_up_total + today_down_total;
                    if current_settings.data_limit_mb > 0 && !alert_shown {
                        let total_mb = today_total as f64 / (1024.0 * 1024.0);
                        if total_mb >= current_settings.data_limit_mb as f64 {
                            let _ = app_handle.notification().builder().title("⚠️ Data Limit Exceeded!").body(&format!("Used over {} MB today.", current_settings.data_limit_mb)).show();
                            alert_shown = true;
                        }
                    }
                    let current_ping = if let Ok(val) = ping_value.lock() { val.clone() } else { "ERR".to_string() };
                    let json_data = json!({
                        "up": format_rate(total_dt as f64), "down": format_rate(total_dr as f64),
                        "today_up": format_bytes(today_up_total), "today_down": format_bytes(today_down_total),
                        "today_total": format_bytes(today_total),
                        "cpu": format!("{:.0}%", cpu_usage), "ram": format!("{:.0}%", ram_usage),
                        "ping": current_ping
                    });
                    if let Err(_) = emitter.emit("speed-update", json_data.to_string()) {}
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Tauri failed");
}