use super::Region;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, WebviewWindow};

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use crate::AppState;
    use std::time::{Duration, Instant};
    use tauri::{Emitter, Manager, PhysicalPosition};
    use windows::Win32::{
        Foundation::{
            GetLastError, SetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WIN32_ERROR, WPARAM,
        },
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        },
        UI::{
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON},
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                GetClassNameW, GetCursorPos, GetDesktopWindow, GetForegroundWindow, GetShellWindow,
                GetWindowLongW, GetWindowRect, SetWindowLongW, SetWindowPos, GWL_EXSTYLE,
                STYLESTRUCT, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
                SWP_NOZORDER, WM_NCDESTROY, WM_STYLECHANGING, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
                WS_EX_TOOLWINDOW,
            },
        },
    };

    fn hwnd(window: &WebviewWindow) -> Result<HWND, String> {
        window.hwnd().map(|h| HWND(h.0)).map_err(|e| e.to_string())
    }

    // Tao rebuilds GWL_EXSTYLE whenever click-through or focusability changes.
    // Preserve the tool-window bit in that write, on the window's owning thread.
    unsafe extern "system" fn keep_tool_window(
        handle: HWND,
        message: u32,
        param: WPARAM,
        data: LPARAM,
        id: usize,
        _: usize,
    ) -> LRESULT {
        if message == WM_STYLECHANGING && param.0 as i32 == GWL_EXSTYLE.0 {
            // Windows supplies a writable STYLESTRUCT for the duration of this message.
            let style = &mut *(data.0 as *mut STYLESTRUCT);
            style.styleNew = (style.styleNew | WS_EX_TOOLWINDOW.0) & !WS_EX_APPWINDOW.0;
        } else if message == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(handle, Some(keep_tool_window), id);
        }
        DefSubclassProc(handle, message, param, data)
    }

    pub fn apply_island_window_styles(window: &WebviewWindow) -> Result<(), String> {
        let handle = hwnd(window)?;
        if !unsafe { SetWindowSubclass(handle, Some(keep_tool_window), 1, 0) }.as_bool() {
            return Err("无法设置灵动岛窗口样式".into());
        }
        set_focusable(window, false)
    }

    pub fn set_focusable(window: &WebviewWindow, focusable: bool) -> Result<(), String> {
        let handle = hwnd(window)?;
        // Keep the runtime's own focus flag in sync with the native extended styles.
        window.set_focusable(focusable).map_err(|e| e.to_string())?;
        unsafe {
            let old = GetWindowLongW(handle, GWL_EXSTYLE) as u32;
            let style = old | WS_EX_TOOLWINDOW.0;
            let style = if focusable {
                style & !WS_EX_NOACTIVATE.0
            } else {
                style | WS_EX_NOACTIVATE.0
            };
            if old != style {
                SetLastError(WIN32_ERROR(0));
                if SetWindowLongW(handle, GWL_EXSTYLE, style as i32) == 0 {
                    let error = GetLastError();
                    if error.0 != 0 {
                        return Err(std::io::Error::from_raw_os_error(error.0 as i32).to_string());
                    }
                }
                SetWindowPos(
                    handle,
                    HWND::default(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
                )
                .map_err(|e| e.to_string())?;
            }
        }
        if focusable {
            window.set_focus().map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn position_window(
        window: &WebviewWindow,
        anchor: &str,
        offset_y: i32,
    ) -> Result<(), String> {
        position_on_monitor(window, anchor, offset_y, "primary")
    }

    pub fn position_on_monitor(
        window: &WebviewWindow,
        anchor: &str,
        offset_y: i32,
        name: &str,
    ) -> Result<(), String> {
        let mut monitor = window.primary_monitor().map_err(|e| e.to_string())?;
        if name != "primary" {
            if let Some(selected) = window
                .available_monitors()
                .map_err(|e| e.to_string())?
                .into_iter()
                .find(|m| m.name().is_some_and(|s| s == name))
            {
                monitor = Some(selected);
            }
        }
        let monitor = monitor.ok_or("找不到显示器")?;
        let area = monitor.work_area();
        let scale = monitor.scale_factor();
        let free_x = (area.size.width as i32 - (480.0 * scale).round() as i32).max(0);
        let free_y = (area.size.height as i32 - (580.0 * scale).round() as i32).max(0);
        let x = match anchor {
            "left" => 0,
            "right" => free_x,
            _ => free_x / 2,
        };
        let y = ((offset_y as f64 * scale).round() as i32).clamp(0, free_y);
        window
            .set_position(PhysicalPosition::new(
                area.position.x + x,
                area.position.y + y,
            ))
            .map_err(|e| e.to_string())
    }

    fn covers_monitor(own: HWND) -> bool {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.0.is_null() || fg == own || fg == GetDesktopWindow() || fg == GetShellWindow() {
                return false;
            }
            let monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
            if monitor != MonitorFromWindow(own, MONITOR_DEFAULTTONEAREST) {
                return false;
            }
            let mut name = [0u16; 64];
            let len = GetClassNameW(fg, &mut name) as usize;
            if matches!(
                String::from_utf16_lossy(&name[..len]).as_str(),
                "WorkerW" | "Progman" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return false;
            }
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let mut rect = RECT::default();
            if !GetMonitorInfoW(monitor, &mut info).as_bool()
                || GetWindowRect(fg, &mut rect).is_err()
            {
                return false;
            }
            let m = info.rcMonitor;
            rect.left <= m.left
                && rect.top <= m.top
                && rect.right >= m.right
                && rect.bottom >= m.bottom
        }
    }

    pub fn start_hit_test_and_fullscreen_loop(app: AppHandle, region: Arc<Mutex<Region>>) {
        std::thread::spawn(move || {
            let Some(window) = app.get_webview_window("main") else {
                return;
            };
            let Ok(handle) = hwnd(&window) else {
                return;
            };
            let mut ignored = None;
            let mut fullscreen = false;
            let mut next_check = Instant::now();
            let (mut mouse_down, mut escape_down) = (false, false);
            loop {
                let mut cursor = POINT::default();
                let mut bounds = RECT::default();
                if unsafe { GetWindowRect(handle, &mut bounds) }.is_err() {
                    break;
                }
                if Instant::now() >= next_check {
                    let state = app.state::<AppState>();
                    let enabled = state
                        .data
                        .lock()
                        .is_ok_and(|d| d.snapshot.settings.fullscreen_auto_hide);
                    let next = enabled && covers_monitor(handle);
                    // A WebView starting during fullscreen may subscribe after the first event.
                    let visible_island = region.lock().is_ok_and(|r| r.rect.width > 0.0);
                    if next != fullscreen || (next && visible_island) {
                        let _ = app.emit("lookit://fullscreen-changed", next);
                    }
                    fullscreen = next;
                    next_check = Instant::now() + Duration::from_secs(1);
                }
                let Ok(hit) = region.lock().map(|r| *r) else {
                    break;
                };
                // GetCursorPos can fail on an inactive input desktop. Pass clicks through
                // until Windows supplies a position again.
                let cursor_available = unsafe { GetCursorPos(&mut cursor) }.is_ok();
                let scale = f64::from(bounds.right - bounds.left) / 480.0;
                let inside = cursor_available
                    && !fullscreen
                    && hit.rect.contains_physical(
                        f64::from(cursor.x - bounds.left),
                        f64::from(cursor.y - bounds.top),
                        scale,
                    );
                if ignored != Some(!inside) && window.set_ignore_cursor_events(!inside).is_ok() {
                    if ignored == Some(false) && !inside {
                        let _ = app.emit("lookit://pointer-left", ());
                    }
                    ignored = Some(!inside);
                }
                let expanded = hit.expanded && cursor_available && !fullscreen;
                let down = expanded && unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) } < 0;
                let esc = expanded && unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE.0)) } < 0;
                if (down && !mouse_down && !inside) || (esc && !escape_down) {
                    let _ = app.emit("lookit://dismiss-panel", ());
                }
                (mouse_down, escape_down) = (down, esc);
                std::thread::sleep(Duration::from_millis(25));
            }
        });
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use super::*;
    pub fn apply_island_window_styles(_: &WebviewWindow) -> Result<(), String> {
        Ok(())
    }
    pub fn set_focusable(_: &WebviewWindow, _: bool) -> Result<(), String> {
        Ok(())
    }
    pub fn position_window(_: &WebviewWindow, _: &str, _: i32) -> Result<(), String> {
        Ok(())
    }
    pub fn position_on_monitor(_: &WebviewWindow, _: &str, _: i32, _: &str) -> Result<(), String> {
        Ok(())
    }
    pub fn start_hit_test_and_fullscreen_loop(_: AppHandle, _: Arc<Mutex<Region>>) {}
}
pub use platform::*;
