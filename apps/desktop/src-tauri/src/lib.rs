use lumard_language::tr;
#[cfg(target_os = "linux")]
use lumard_language::trf;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{env, path::PathBuf};
#[cfg(target_os = "linux")]
use std::{fs, process::Command};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder,
    WindowEvent,
};

#[cfg(target_os = "linux")]
const KWIN_SCRIPT_ID: &str = "lumard-sticky-workspaces-v1";
#[cfg(target_os = "linux")]
const KWIN_STICKY_SCRIPT: &str = include_str!("../kwin-sticky.js");

#[cfg(target_os = "linux")]
fn run_qdbus(args: &[&str]) -> Result<std::process::Output, String> {
    let mut last_error = String::from(tr("qdbus6 não encontrado", "qdbus6 not found"));
    for binary in ["qdbus6", "qdbus"] {
        match Command::new(binary).args(args).output() {
            Ok(output) if output.status.success() => return Ok(output),
            Ok(output) => {
                last_error = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    Err(last_error)
}

#[cfg(target_os = "linux")]
fn enable_kde_workspace_pinning(app: &tauri::AppHandle) -> Result<(), String> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if !desktop
        .split(':')
        .any(|name| name.eq_ignore_ascii_case("kde"))
    {
        return Ok(());
    }

    let script_path = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?
        .join("kwin-sticky.js");
    let parent = script_path.parent().ok_or_else(|| {
        String::from(tr(
            "Diretório do script KWin inválido",
            "Invalid KWin script directory",
        ))
    })?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    fs::write(&script_path, KWIN_STICKY_SCRIPT).map_err(|error| error.to_string())?;
    let script_path = script_path.to_str().ok_or_else(|| {
        String::from(tr(
            "Caminho do script KWin inválido",
            "Invalid KWin script path",
        ))
    })?;

    let _ = run_qdbus(&[
        "org.kde.KWin",
        "/Scripting",
        "org.kde.kwin.Scripting.unloadScript",
        KWIN_SCRIPT_ID,
    ]);

    let loaded = run_qdbus(&[
        "org.kde.KWin",
        "/Scripting",
        "org.kde.kwin.Scripting.loadScript",
        script_path,
        KWIN_SCRIPT_ID,
    ])?;
    let script_instance = String::from_utf8_lossy(&loaded.stdout)
        .trim()
        .parse::<u32>()
        .map_err(|error| {
            trf!(
                "KWin retornou um ID de script inválido: {error}",
                "KWin returned an invalid script ID: {error}"
            )
        })?;
    let object_path = format!("/Scripting/Script{script_instance}");
    run_qdbus(&["org.kde.KWin", &object_path, "org.kde.kwin.Script.run"])?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn is_kde_session() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .any(|name| name.eq_ignore_ascii_case("kde"))
}

#[cfg(target_os = "linux")]
fn openwhispr_dictation_shortcut_names() -> Result<std::process::Output, String> {
    run_qdbus(&[
        "org.kde.kglobalaccel",
        "/component/openwhispr",
        "org.kde.kglobalaccel.Component.shortcutNames",
    ])
}

#[tauri::command]
fn openwhispr_dictation_available() -> bool {
    #[cfg(target_os = "linux")]
    {
        if !is_kde_session() {
            return false;
        }
        openwhispr_dictation_shortcut_names()
            .map(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .any(|name| name.trim() == "dictation")
            })
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "linux"))]
    false
}

#[tauri::command]
fn toggle_openwhispr_dictation() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        if !is_kde_session() {
            return Err(String::from(tr("O acionamento integrado do OpenWhispr está disponível nesta versão para KDE Plasma.", "The built-in OpenWhispr trigger is available in this version for KDE Plasma.")));
        }
        let shortcuts = openwhispr_dictation_shortcut_names().map_err(|_| {
            String::from(tr(
                "Não encontrei o OpenWhispr ativo no serviço de atalhos do KDE.",
                "I did not find OpenWhispr active in the KDE shortcut service.",
            ))
        })?;
        let has_dictation = String::from_utf8_lossy(&shortcuts.stdout)
            .lines()
            .any(|name| name.trim() == "dictation");
        if !has_dictation {
            return Err(String::from(tr(
                "O atalho de ditado do OpenWhispr não está registrado no KDE.",
                "The OpenWhispr dictation shortcut is not registered in KDE.",
            )));
        }
        run_qdbus(&[
            "org.kde.kglobalaccel",
            "/component/openwhispr",
            "org.kde.kglobalaccel.Component.invokeShortcut",
            "dictation",
        ])
        .map_err(|error| {
            trf!(
                "Não consegui acionar o OpenWhispr: {error}",
                "Could not trigger OpenWhispr: {error}"
            )
        })?;
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    Err(String::from(tr(
        "O acionamento integrado do OpenWhispr ainda não está disponível nesta plataforma.",
        "The built-in OpenWhispr trigger is not available on this platform yet.",
    )))
}

/// Opens Spectacle's interactive region picker. The image stays in a private
/// temporary directory only until it has been read for the chat draft.
#[tauri::command]
async fn capture_screen_region() -> Result<Vec<u8>, String> {
    #[cfg(target_os = "linux")]
    {
        tauri::async_runtime::spawn_blocking(|| {
            use std::os::unix::fs::DirBuilderExt;

            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|error| error.to_string())?
                .as_nanos();
            let dir =
                env::temp_dir().join(format!("lumard-capture-{}-{nonce}", std::process::id()));
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&dir)
                .map_err(|error| {
                    trf!(
                        "Não consegui preparar a captura: {error}",
                        "Could not prepare the capture: {error}"
                    )
                })?;
            let path = dir.join("capture.png");
            let result = (|| {
                let status = Command::new("spectacle")
                    .args(["--background", "--nonotify", "--region", "--output"])
                    .arg(&path)
                    .status()
                    .map_err(|_| {
                        String::from(tr(
                            "Spectacle não está disponível para capturar a tela.",
                            "Spectacle is not available to capture the screen.",
                        ))
                    })?;
                if !status.success() {
                    return Err(String::from(tr(
                        "Captura cancelada ou indisponível.",
                        "Capture cancelled or unavailable.",
                    )));
                }
                let data = fs::read(&path).map_err(|_| {
                    String::from(tr("A captura não foi salva.", "The capture was not saved."))
                })?;
                if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
                    return Err(String::from(tr(
                        "A captura retornou um formato inesperado.",
                        "The capture returned an unexpected format.",
                    )));
                }
                if data.len() > 8_000_000 {
                    return Err(String::from(tr(
                        "A captura excedeu 8 MB. Selecione uma região menor.",
                        "The capture is over 8 MB. Pick a smaller region.",
                    )));
                }
                Ok(data)
            })();
            let _ = fs::remove_file(&path);
            let _ = fs::remove_dir(&dir);
            result
        })
        .await
        .map_err(|error| {
            trf!(
                "Falha ao capturar a tela: {error}",
                "Failed to capture the screen: {error}"
            )
        })?
    }
    #[cfg(not(target_os = "linux"))]
    Err(String::from(tr(
        "A captura integrada está disponível nesta versão para KDE Plasma.",
        "The built-in capture is available in this version for KDE Plasma.",
    )))
}

#[tauri::command]
fn read_local_auth_token() -> Result<String, String> {
    let configured =
        env::var("LUMARD_DATA_DIR").unwrap_or_else(|_| String::from("~/.local/share/lumard"));
    let data_dir = if let Some(relative) = configured.strip_prefix("~/") {
        let home = env::var_os("HOME").ok_or_else(|| {
            String::from(tr("HOME não está disponível.", "HOME is not available."))
        })?;
        PathBuf::from(home).join(relative)
    } else {
        PathBuf::from(configured)
    };
    let token_path = data_dir.join("auth.token");
    let token = std::fs::read_to_string(&token_path)
        .map_err(|_| String::from(tr("Token local não encontrado.", "Local token not found.")))?;
    let token = token.trim().to_owned();
    if token.is_empty() {
        return Err(String::from(tr("Token local vazio.", "Empty local token.")));
    }
    Ok(token)
}

fn hide_window(app: &AppHandle, label: &str) {
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.hide();
    }
}

fn place_widget_next_to_launcher(app: &AppHandle, widget: &tauri::WebviewWindow) {
    let launcher = app.get_webview_window("launcher");
    let monitor = launcher
        .as_ref()
        .and_then(|window| window.current_monitor().ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else { return };
    let area = monitor.work_area();
    let launcher_position = launcher
        .as_ref()
        .and_then(|window| window.outer_position().ok())
        .unwrap_or_else(|| {
            PhysicalPosition::new(
                area.position.x + area.size.width as i32 - 58 - 24,
                area.position.y + area.size.height as i32 - 58 - 24,
            )
        });
    let launcher_size = launcher
        .as_ref()
        .and_then(|window| window.outer_size().ok())
        .unwrap_or(PhysicalSize::new(58, 58));
    let widget_size = PhysicalSize::new(420, 300);
    let gap = 8;
    let left = launcher_position.x - widget_size.width - gap;
    let right = launcher_position.x + launcher_size.width as i32 + gap;
    let desired_x = if left >= area.position.x { left } else { right };
    let max_x = area.position.x + area.size.width as i32 - widget_size.width;
    let max_y = area.position.y + area.size.height as i32 - widget_size.height;
    let x = desired_x.clamp(area.position.x, max_x.max(area.position.x));
    let y = (launcher_position.y + launcher_size.height as i32 - widget_size.height)
        .clamp(area.position.y, max_y.max(area.position.y));
    let _ = widget.set_position(PhysicalPosition::new(x, y));
}

fn show_window(app: &AppHandle, label: &str) {
    if let Some(window) = app.get_webview_window(label) {
        if label == "launcher" || label == "widget" {
            let (width, height) = if label == "launcher" {
                (58, 58)
            } else {
                (420, 300)
            };
            let _ = window.set_size(PhysicalSize::new(width, height));
        }
        if label == "widget" {
            place_widget_next_to_launcher(app, &window);
        } else if label == "launcher" {
            let monitor = app.primary_monitor().ok().flatten().or_else(|| {
                app.available_monitors()
                    .ok()
                    .and_then(|mut monitors| monitors.pop())
            });
            if let Some(monitor) = monitor {
                let area = monitor.work_area();
                let (width, height, margin) = (58, 58, 24);
                let x = area.position.x + area.size.width as i32 - width - margin;
                let y = area.position.y + area.size.height as i32 - height - margin;
                let _ = window.set_position(PhysicalPosition::new(x, y));
            }
        }
        let _ = window.show();
        if label == "launcher" || label == "widget" {
            let _ = window.set_visible_on_all_workspaces(true);
        }
        let _ = window.set_focus();
    }
    if label == "main" {
        hide_window(app, "launcher");
    }
}

/// WebKitGTK (Tauri's Linux webview) never connects its own `permission-request`
/// signal, so `getUserMedia` is denied by default with no prompt at all. The
/// Livechat mic capture needs this wired explicitly, scoped to media requests only.
#[cfg(target_os = "linux")]
fn allow_media_permissions(window: &tauri::WebviewWindow) {
    use webkit2gtk::{
        glib::ObjectExt, PermissionRequestExt, UserMediaPermissionRequest, WebViewExt,
    };
    let _ = window.with_webview(|platform_webview| {
        let webview = platform_webview.inner();
        webview.connect_permission_request(|_, request| {
            if request.is::<UserMediaPermissionRequest>() {
                request.allow();
                true
            } else {
                false
            }
        });
    });
}

/// KWin draws the active full-screen window above "always on top" windows and
/// ordinary notifications, but below critical ones, a type GTK has no name for.
/// It only takes effect before the window is first shown.
#[cfg(target_os = "linux")]
fn float_over_fullscreen(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    use gtk::{gdk, prelude::WidgetExt};
    let gtk_window = window.gtk_window()?;
    gtk_window.realize();
    if let Some(surface) = gtk_window.window() {
        let types = [
            "_KDE_NET_WM_WINDOW_TYPE_CRITICAL_NOTIFICATION",
            "_NET_WM_WINDOW_TYPE_NOTIFICATION",
        ]
        .map(|name| gdk::Atom::intern(name).value() as std::ffi::c_ulong);
        gdk::property_change(
            &surface,
            &gdk::Atom::intern("_NET_WM_WINDOW_TYPE"),
            &gdk::Atom::intern("ATOM"),
            32,
            gdk::PropMode::Replace,
            gdk::ChangeData::ULongs(&types),
        );
    }
    Ok(())
}

fn app_url(path: &str) -> WebviewUrl {
    #[cfg(debug_assertions)]
    {
        WebviewUrl::External(
            format!("http://127.0.0.1:5173/{path}")
                .parse::<tauri::Url>()
                .expect("the dev server URL is valid"),
        )
    }
    #[cfg(not(debug_assertions))]
    {
        WebviewUrl::App(path.into())
    }
}

#[tauri::command]
fn open_widget(app: AppHandle) {
    show_window(&app, "widget");
}

#[tauri::command]
fn open_main(app: AppHandle) {
    show_window(&app, "main");
    hide_window(&app, "widget");
}

/// Grows the launcher to show what the ear heard and answered, keeping its
/// bottom-right corner where the user left it, and shrinks it back after.
#[tauri::command]
fn set_launcher_size(app: AppHandle, mode: String) {
    let Some(window) = app.get_webview_window("launcher") else {
        return;
    };
    let (width, height): (u32, u32) = match mode.as_str() {
        "wide" => (380, 140),
        _ => (58, 58),
    };
    let (Ok(position), Ok(size)) = (window.outer_position(), window.outer_size()) else {
        return;
    };
    let x = position.x + size.width as i32 - width as i32;
    let y = position.y + size.height as i32 - height as i32;
    let _ = window.set_min_size(Some(PhysicalSize::new(width, height)));
    let _ = window.set_max_size(Some(PhysicalSize::new(width, height)));
    let _ = window.set_size(PhysicalSize::new(width, height));
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

fn pill_hidden_marker(app: &AppHandle) -> Option<PathBuf> {
    Some(app.path().app_data_dir().ok()?.join("agents-pill-hidden"))
}

#[tauri::command]
fn pill_visible(app: AppHandle) -> bool {
    app.get_webview_window("pill")
        .is_some_and(|window| window.is_visible().unwrap_or(false))
}

/// Shows or hides the agents pill and remembers the choice. It is never given
/// the focus: it appears while the user is typing somewhere else.
#[tauri::command]
fn set_pill_visible(app: AppHandle, visible: bool) -> Result<(), String> {
    let marker = pill_hidden_marker(&app).ok_or(tr(
        "Pasta de dados do app indisponível.",
        "App data folder unavailable.",
    ))?;
    if visible {
        match std::fs::remove_file(&marker) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(error.to_string())
            }
            _ => {}
        }
        show_pill(&app);
    } else {
        if let Some(parent) = marker.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(&marker, "").map_err(|error| error.to_string())?;
        hide_window(&app, "pill");
    }
    app.emit_to("main", "pill-visible", visible)
        .map_err(|error| error.to_string())
}

fn show_pill(app: &AppHandle) {
    let Some(window) = app.get_webview_window("pill") else {
        return;
    };
    if let (Ok(Some(monitor)), Ok(size)) = (app.primary_monitor(), window.outer_size()) {
        let area = monitor.work_area();
        // Before the first show the window still reports no size.
        let smallest = (230.0 * monitor.scale_factor()).round() as u32;
        let x = area.position.x + (area.size.width as i32 - size.width.max(smallest) as i32) / 2;
        let _ = window.set_position(PhysicalPosition::new(x, area.position.y + 6));
    }
    let _ = window.show();
    let _ = window.set_visible_on_all_workspaces(true);
}

/// Resizes the pill around its top center, inside the monitor it is on.
#[tauri::command]
fn resize_pill(app: AppHandle, width: u32, height: u32) {
    let Some(window) = app.get_webview_window("pill") else {
        return;
    };
    let scale = window.scale_factor().unwrap_or(1.0);
    let pixels = |value: u32, max: u32| (f64::from(value.clamp(36, max)) * scale).round() as u32;
    let next = PhysicalSize::new(pixels(width, 600), pixels(height, 600));
    let (Ok(position), Ok(size)) = (window.outer_position(), window.outer_size()) else {
        return;
    };
    let mut x = position.x + (size.width as i32 - next.width as i32) / 2;
    let mut y = position.y;
    if let Ok(Some(monitor)) = window.current_monitor() {
        let area = monitor.work_area();
        let last_x = area.position.x + area.size.width as i32 - next.width as i32;
        let last_y = area.position.y + area.size.height as i32 - next.height as i32;
        x = x.clamp(area.position.x, last_x.max(area.position.x));
        y = y.clamp(area.position.y, last_y.max(area.position.y));
    }
    let _ = window.set_min_size(Some(next));
    let _ = window.set_max_size(Some(next));
    let _ = window.set_size(next);
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

#[tauri::command]
fn open_agents(app: AppHandle) {
    show_window(&app, "main");
    let _ = app.emit_to("main", "open-agents", ());
}

struct TrayItems {
    open_main: MenuItem<tauri::Wry>,
    open_widget: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
}

#[tauri::command]
fn set_language(items: tauri::State<'_, TrayItems>, language: String) -> Result<(), String> {
    lumard_language::set_code(&language);
    items
        .open_main
        .set_text(tr("Abrir Lumard", "Open Lumard"))
        .and_then(|()| {
            items
                .open_widget
                .set_text(tr("Abrir mini chat", "Open mini chat"))
        })
        .and_then(|()| items.quit.set_text(tr("Sair", "Quit")))
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn main_closed(app: AppHandle) {
    hide_window(&app, "main");
    show_window(&app, "launcher");
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    lumard_language::set_from_system();
    tauri::Builder::default()
        .setup(|app| {
            #[cfg(target_os = "linux")]
            if let Err(error) = enable_kde_workspace_pinning(app.handle()) {
                eprintln!(
                    "{}",
                    trf!(
                        "Lumard: não foi possível configurar desktops do KWin: {error}",
                        "Lumard: could not set up KWin desktops: {error}"
                    )
                );
            }

            #[cfg(target_os = "linux")]
            if let Some(main_window) = app.get_webview_window("main") {
                allow_media_permissions(&main_window);
            }

            WebviewWindowBuilder::new(app, "widget", app_url("index.html?mode=widget"))
                .title("Lumard · Mini chat")
                .inner_size(420.0, 300.0)
                .min_inner_size(360.0, 240.0)
                .visible(false)
                .resizable(false)
                .decorations(false)
                .visible_on_all_workspaces(true)
                .always_on_top(true)
                .skip_taskbar(true)
                .build()?;
            WebviewWindowBuilder::new(app, "launcher", app_url("index.html?mode=launcher"))
                .title("Lumard · Launcher")
                .inner_size(58.0, 58.0)
                .min_inner_size(58.0, 58.0)
                .max_inner_size(58.0, 58.0)
                .visible(false)
                .resizable(false)
                .decorations(false)
                .transparent(true)
                .visible_on_all_workspaces(true)
                .always_on_top(true)
                .skip_taskbar(true)
                .build()?;
            let pill = WebviewWindowBuilder::new(app, "pill", app_url("index.html?mode=pill"))
                .title(tr("Lumard · Agents", "Lumard · Agents"))
                .inner_size(230.0, 36.0)
                .min_inner_size(230.0, 36.0)
                .max_inner_size(230.0, 36.0)
                .visible(false)
                // GTK gives a non-resizable webview at least 200 px of height;
                // equal minimum and maximum sizes fix it just the same.
                .resizable(true)
                .decorations(false)
                .transparent(true)
                .shadow(false)
                .focused(false)
                .focusable(false)
                .visible_on_all_workspaces(true)
                .always_on_top(true)
                .skip_taskbar(true)
                .build()?;
            #[cfg(target_os = "linux")]
            float_over_fullscreen(&pill)?;
            if !pill_hidden_marker(app.handle()).is_some_and(|marker| marker.exists()) {
                show_pill(app.handle());
            }
            let open_main = MenuItem::with_id(
                app,
                "open-main",
                tr("Abrir Lumard", "Open Lumard"),
                true,
                None::<&str>,
            )?;
            let open_widget = MenuItem::with_id(
                app,
                "open-widget",
                tr("Abrir mini chat", "Open mini chat"),
                true,
                None::<&str>,
            )?;
            let quit = MenuItem::with_id(app, "quit", tr("Sair", "Quit"), true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open_main, &open_widget, &quit])?;
            app.manage(TrayItems {
                open_main,
                open_widget,
                quit,
            });

            TrayIconBuilder::new()
                .icon(
                    app.default_window_icon()
                        .cloned()
                        .expect("Lumard default icon must be configured"),
                )
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open-main" => show_window(app, "main"),
                    "open-widget" => show_window(app, "widget"),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_window(tray.app_handle(), "widget");
                    }
                })
                .build(app)?;

            if env::args().any(|arg| arg == "--hidden") {
                hide_window(app.handle(), "main");
                show_window(app.handle(), "launcher");
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    let label = window.label();
                    let _ = window.hide();
                    if label == "main" {
                        show_window(window.app_handle(), "launcher");
                    }
                }
                // Alguns compositores entregam o fechamento como Destroyed em
                // vez de CloseRequested. O núcleo continua vivo e reapresenta
                // o launcher nesse caso também.
                WindowEvent::Destroyed if window.label() == "main" => {
                    show_window(window.app_handle(), "launcher");
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            open_widget,
            open_main,
            main_closed,
            set_launcher_size,
            set_language,
            pill_visible,
            set_pill_visible,
            resize_pill,
            open_agents,
            read_local_auth_token,
            openwhispr_dictation_available,
            toggle_openwhispr_dictation,
            capture_screen_region
        ])
        .run(tauri::generate_context!())
        .expect("error while running Lumard desktop");
}
