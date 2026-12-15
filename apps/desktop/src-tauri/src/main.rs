//! Playlark desktop (PRD §16): one window running the web build from `playlark://localhost/`. The page reaches the disk
//! only through `playlarkNative` (bridge.js), which calls the commands below, and reads song bytes and covers from
//! its own address (media.rs).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(debug_assertions)]
mod checks;
mod choices;
mod files;
mod index;
#[cfg(target_os = "macos")]
mod mac;
mod media;
mod menu;
mod music_folder;
mod paths;
mod playlists;
mod songs;
mod stats;
#[cfg(test)]
mod testing;
mod window;
mod window_state;

use chrono::{Local, NaiveDate};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};
use tauri::ipc::{InvokeBody, Request};
use tauri::{AppHandle, Manager, RunEvent, State, WebviewWindow, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use choices::FolderInfo;
use files::{Code, Error};
use index::IndexFolder;
use music_folder::{Facts, LibraryFile};
use paths::{DataPaths, Env};

/// How long a closing window waits for the page to finish its last saves.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

/// Native UI a headless run would have shown, for the checks to read instead.
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeadlessLog {
    /// Links that would have opened in the browser.
    pub opened_links: Vec<String>,
    /// Files that would have been shown in Finder or File Explorer.
    pub revealed: Vec<String>,
    /// Dialogs that would have been shown; each is answered with Cancel.
    pub dialogs: Vec<String>,
    /// What the mouse did on the title bar.
    pub title_bar: Vec<String>,
}

/// The open music folder, and what the app keeps about it in its data folder.
pub struct Library {
    pub folder: PathBuf,
    pub index: IndexFolder,
}

pub struct Desktop {
    pub headless: bool,
    env: Env,
    pub paths: DataPaths,
    /// None before a folder is chosen.
    pub library: Mutex<Option<Library>>,
    pub log: Mutex<HeadlessLog>,
    pub window: window::WindowMemory,
    /// The window is on its way out: the page has been asked to save.
    closing: AtomicBool,
}

impl Desktop {
    fn folder_file(&self) -> PathBuf {
        self.paths.folder.join("folder.json")
    }

    fn settings_file(&self) -> PathBuf {
        self.paths.folder.join("settings.json")
    }

    fn open(&self, folder: &Path) -> Result<(), String> {
        let index = index::use_library(&self.paths.folder, folder, SystemTime::now()).map_err(text)?;
        *lock(&self.library) = Some(Library { folder: folder.into(), index });
        Ok(())
    }

    /// Opens `folder` and remembers it, if it is there.
    fn choose(&self, folder: &Path) -> Result<Option<FolderInfo>, String> {
        if !choices::folder_exists(folder).map_err(text)? {
            return Ok(None);
        }
        choices::save_folder(&self.folder_file(), folder).map_err(text)?;
        self.open(folder)?;
        choices::folder_info(folder).map(Some).map_err(text)
    }

    fn music(&self) -> Option<PathBuf> {
        lock(&self.library).as_ref().map(|library| library.folder.clone())
    }

    /// The open folder's index. Each folder has its own.
    fn index(&self) -> Result<IndexFolder, String> {
        let library = lock(&self.library);
        library.as_ref().map(|library| library.index.clone()).ok_or_else(|| NO_FOLDER.into())
    }

    fn would_show(&self, dialog: &str) {
        lock(&self.log).dialogs.push(dialog.into());
    }
}

const NO_FOLDER: &str = "No music folder is open.";

/// A lock that another thread's panic doesn't poison for good.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn text<E: std::fmt::Display>(error: E) -> String {
    error.to_string()
}

fn today() -> NaiveDate {
    Local::now().date_naive()
}

// ── The music folder ──

#[tauri::command(async)]
fn current_folder(desktop: State<Desktop>) -> Result<Option<FolderInfo>, String> {
    let Some(folder) = choices::start_folder(&desktop.env, &desktop.folder_file()).map_err(text)? else {
        return Ok(None);
    };
    let info = choices::folder_info(&folder).map_err(text)?;
    if info.missing {
        *lock(&desktop.library) = None;
    } else {
        desktop.open(&folder)?;
    }
    Ok(Some(info))
}

/// Opens the user's Music folder, or the one PLAYLARK_USUAL_MUSIC names. A headless run has none of its own.
#[tauri::command(async)]
fn use_music_folder(app: AppHandle, desktop: State<Desktop>) -> Result<Option<FolderInfo>, String> {
    let usual = match paths::named(&desktop.env, "PLAYLARK_USUAL_MUSIC") {
        Some(folder) => folder,
        None if desktop.headless => {
            desktop.would_show("Use Music Folder");
            return Ok(None);
        }
        None => app.path().audio_dir().map_err(text)?,
    };
    desktop.choose(&usual)
}

#[tauri::command(async)]
fn choose_folder(
    app: AppHandle,
    window: WebviewWindow,
    desktop: State<Desktop>,
) -> Result<Option<FolderInfo>, String> {
    if desktop.headless {
        desktop.would_show("Open Music Folder");
        return Ok(None);
    }
    let mut dialog = app.dialog().file().set_title("Open Music Folder").set_parent(&window);
    if let Some(folder) = desktop.music().or_else(|| app.path().audio_dir().ok()) {
        dialog = dialog.set_directory(folder);
    }
    let Some(picked) = dialog.blocking_pick_folder() else { return Ok(None) };
    desktop.choose(&picked.into_path().map_err(text)?)
}

#[tauri::command(async)]
fn list_files(desktop: State<Desktop>) -> Result<Vec<LibraryFile>, String> {
    music_folder::list(&desktop.music().ok_or(NO_FOLDER)?).map_err(text)
}

/// Show in Finder (PRD §14): only a file inside the open folder.
#[tauri::command(async)]
fn reveal_song(app: AppHandle, desktop: State<Desktop>, path: &str) -> Result<(), String> {
    let file = music_folder::resolve_inside(&desktop.music().ok_or(NO_FOLDER)?, path).map_err(text)?;
    if desktop.headless {
        lock(&desktop.log).revealed.push(file.to_string_lossy().into_owned());
        return Ok(());
    }
    app.opener().reveal_item_in_dir(file).map_err(text)
}

// ── Settings ──

#[tauri::command(async)]
fn load_settings(desktop: State<Desktop>) -> Result<Option<String>, String> {
    files::read_text(&desktop.settings_file()).map_err(text)
}

#[tauri::command(async)]
fn save_settings(desktop: State<Desktop>, text: &str) -> Result<(), String> {
    choices::save_settings(&desktop.settings_file(), text).map_err(|e| e.to_string())
}

/// Light or dark for the window's own parts: menus, the title bar, dialogs.
#[tauri::command]
fn set_appearance(app: AppHandle, appearance: &str) {
    if matches!(appearance, "system" | "light" | "dark") {
        app.set_theme(choices::theme(appearance));
    }
}

// ── The index ──

#[tauri::command(async)]
fn load_index(desktop: State<Desktop>) -> Result<Option<String>, String> {
    desktop.index()?.load().map_err(text)
}

#[tauri::command(async)]
fn save_index(desktop: State<Desktop>, text: &str) -> Result<(), String> {
    desktop.index()?.save(text).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn load_queue(desktop: State<Desktop>) -> Result<Option<String>, String> {
    desktop.index()?.load_queue().map_err(text)
}

#[tauri::command(async)]
fn save_queue(desktop: State<Desktop>, text: &str) -> Result<(), String> {
    desktop.index()?.save_queue(text).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn load_stats(desktop: State<Desktop>) -> Result<Option<String>, String> {
    desktop.index()?.load_stats().map_err(text)
}

#[tauri::command(async)]
fn save_stats(desktop: State<Desktop>, text: &str) -> Result<(), String> {
    desktop.index()?.save_stats(text).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn prune_covers(desktop: State<Desktop>, keep: HashSet<String>) -> Result<(), String> {
    desktop.index()?.prune_covers(&keep).map_err(text)
}

/// A call with bytes: a line of JSON with the other arguments, then the bytes (bridge.js).
fn with_bytes<'a, T: DeserializeOwned>(request: &'a Request) -> Result<(T, &'a [u8]), String> {
    let InvokeBody::Raw(body) = request.body() else { return Err("The call has no bytes.".into()) };
    let end = body.iter().position(|b| *b == b'\n').ok_or("The call has no arguments.")?;
    Ok((serde_json::from_slice(&body[..end]).map_err(text)?, &body[end + 1..]))
}

#[tauri::command(async)]
fn save_cover(request: Request<'_>, desktop: State<'_, Desktop>) -> Result<(), String> {
    let ((id, mime), bytes): ((String, String), _) = with_bytes(&request)?;
    desktop.index()?.save_cover(&id, &mime, bytes).map_err(text)
}

// ── Playlists and songs: the outcome is a `PlaylistResult` or a `SongReplaced` in the page ──

fn refused(e: &Error) -> Value {
    json!({ "ok": false, "code": e.code, "message": e.message })
}

/// The new version, or why the write was refused.
fn playlist_result(desktop: &Desktop, write: impl FnOnce(&Path) -> files::Result<String>) -> Value {
    let written = match desktop.music() {
        Some(folder) => write(&folder),
        None => Err(Error::new(Code::Failed, NO_FOLDER)),
    };
    written.map_or_else(|e| refused(&e), |version| json!({ "ok": true, "version": version }))
}

#[tauri::command(async)]
fn write_playlist(request: Request<'_>, desktop: State<'_, Desktop>) -> Result<Value, String> {
    let ((path, base), bytes): ((String, Option<String>), _) = with_bytes(&request)?;
    Ok(playlist_result(&desktop, |folder| playlists::write(folder, &path, bytes, base.as_deref())))
}

#[tauri::command(async)]
fn rename_playlist(desktop: State<Desktop>, from: &str, to: &str) -> Value {
    playlist_result(&desktop, |folder| playlists::rename(folder, from, to))
}

#[tauri::command(async)]
fn trash_playlist(desktop: State<Desktop>, path: &str, base: &str) -> Value {
    playlist_result(&desktop, |folder| playlists::trash(folder, path, base, &desktop.paths.folder, today()))
}

/// Puts a song the page wrote new tags into in the old one's place, or only checks that the old one is as the page
/// last saw it.
#[tauri::command(async)]
fn replace_song(request: Request<'_>, desktop: State<'_, Desktop>) -> Result<Value, String> {
    let ((path, expected, write), bytes): ((String, Facts, bool), _) = with_bytes(&request)?;
    let data = &desktop.paths.folder;
    let replaced = match desktop.music() {
        Some(folder) => songs::replace(&folder, &path, write.then_some(bytes), expected, data, today()),
        None => Err(Error::new(Code::Failed, NO_FOLDER)),
    };
    Ok(replaced.map_or_else(|e| refused(&e), |file| json!({ "ok": true, "file": file })))
}

// ── The menu bar and the window ──

#[tauri::command]
fn set_menu(app: AppHandle, items: Vec<Value>) -> Result<(), String> {
    show_menu(&app, menu::page_items(&items)).map_err(text)
}

fn show_menu(app: &AppHandle, page: Vec<menu::Item>) -> tauri::Result<()> {
    let menus = menu::with_standard_menus(page, cfg!(target_os = "macos"), cfg!(debug_assertions));
    // A bad accelerator, say, leaves the menu bar there is.
    app.set_menu(menu::build(app, &menus)?)?;
    Ok(())
}

/// The page has saved, so the window that asked it to may go.
#[tauri::command]
fn close_ready(window: WebviewWindow, desktop: State<Desktop>) {
    if desktop.closing.load(Ordering::SeqCst) {
        destroy(&window);
    }
}

#[tauri::command]
fn drag_window(window: WebviewWindow, desktop: State<Desktop>) -> Result<(), String> {
    if desktop.headless {
        lock(&desktop.log).title_bar.push("drag".into());
        return Ok(());
    }
    window.start_dragging().map_err(text)
}

#[tauri::command]
fn title_bar_double_click(window: WebviewWindow, desktop: State<Desktop>) -> Result<(), String> {
    if desktop.headless {
        lock(&desktop.log).title_bar.push("double-click".into());
        return Ok(());
    }
    window::title_bar_double_click(&window).map_err(text)
}

/// A menu item was chosen: the app's own, or a command for the page.
pub fn run_menu_item(app: &AppHandle, id: &str) {
    let Some(window) = window::main(app) else { return };
    let desktop = app.state::<Desktop>();
    let done = match id {
        menu::QUIT => {
            close(&window);
            Ok(())
        }
        menu::ZOOM_RESET => window::zoom(&window, &desktop.window, |_| 1.0),
        menu::ZOOM_IN => window::zoom(&window, &desktop.window, |z| z * window::zoom_step()),
        menu::ZOOM_OUT => window::zoom(&window, &desktop.window, |z| z / window::zoom_step()),
        menu::FULL_SCREEN => window.is_fullscreen().and_then(|on| window.set_fullscreen(!on)),
        menu::MINIMIZE => window.minimize(),
        menu::MAXIMIZE => window::toggle_maximized(&window),
        #[cfg(debug_assertions)]
        menu::DEV_TOOLS => {
            if window.is_devtools_open() {
                window.close_devtools();
            } else {
                window.open_devtools();
            }
            Ok(())
        }
        id => {
            // The system flips the tick of the item chosen. Only the page knows whether it should be there.
            if let Some(item) = menu::checkbox(app, id) {
                let _ = item.is_checked().and_then(|on| item.set_checked(!on));
            }
            tell_page(&window, &format!("command({})", json!(id)))
        }
    };
    if let Err(e) = done {
        eprintln!("{id} failed: {e}");
    }
}

/// Calls a function of the page's `__playlarkHost` (bridge.js).
fn tell_page(window: &WebviewWindow, call: &str) -> tauri::Result<()> {
    window.eval(format!("__playlarkHost.{call}"))
}

/// Opens a link from the page in the browser or the mail app; anything else is refused.
fn open_link(app: &AppHandle, url: &tauri::Url) {
    if !matches!(url.scheme(), "http" | "https" | "mailto") {
        return;
    }
    let desktop = app.state::<Desktop>();
    if desktop.headless {
        lock(&desktop.log).opened_links.push(url.to_string());
    } else if let Err(e) = app.opener().open_url(url.as_str(), None::<&str>) {
        eprintln!("Could not open {url}: {e}");
    }
}

/// Quits once the window has saved and closed.
pub fn quit(app: &AppHandle) {
    match window::main(app) {
        Some(window) => close(&window),
        None => app.exit(0),
    }
}

/// Asks the page for its last saves (the queue, favourites and play counts); it answers with `close_ready`, and then the
/// window goes, and the app with it. A page that doesn't answer in time is closed anyway.
fn close(window: &WebviewWindow) {
    let desktop = window.state::<Desktop>();
    if desktop.closing.swap(true, Ordering::SeqCst) {
        return;
    }
    window::remember(window, &desktop.window);
    let late = window.clone();
    std::thread::spawn(move || {
        std::thread::sleep(CLOSE_WAIT);
        destroy(&late);
    });
    if let Err(e) = tell_page(window, "closing()") {
        eprintln!("The page could not be asked to save: {e}");
    }
}

/// Closes the window for good. One that is gone already stays gone.
fn destroy(window: &WebviewWindow) {
    let _ = window.destroy();
}

fn on_window_event(window: &WebviewWindow, event: &WindowEvent) {
    let desktop = window.state::<Desktop>();
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            close(window);
        }
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
            // Full screen hides the traffic lights, so the page drops the room it keeps for them.
            if let Some(on) = window::full_screen_changed(window, &desktop.window)
                && let Err(e) = tell_page(window, &format!("fullScreen({on})"))
            {
                eprintln!("The page could not be told about full screen: {e}");
            }
            window::note(&desktop.window);
        }
        _ => {}
    }
}

fn setup(app: &AppHandle, env: Env, headless: bool) -> Result<(), Box<dyn std::error::Error>> {
    let paths = paths::data_paths(&env, headless, &app.path().config_dir()?, || {
        let temp = std::env::temp_dir();
        paths::remove_stale_profiles(&temp, SystemTime::now());
        temp.join(format!("{}{}", paths::HEADLESS_PREFIX, std::process::id()))
    });
    std::fs::create_dir_all(&paths.folder)?;
    app.manage(Desktop {
        headless,
        env,
        window: window::WindowMemory::load(&paths.folder, !headless),
        paths,
        library: Mutex::default(),
        log: Mutex::default(),
        closing: AtomicBool::new(false),
    });
    let desktop = app.state::<Desktop>();
    // Before the window opens, so it starts in the right colours (PRD §19).
    app.set_theme(choices::saved_theme(&desktop.settings_file()));
    if let Err(e) = playlists::empty_old_trash(&desktop.paths.folder, today()) {
        eprintln!("Could not empty the old trash: {e}");
    }
    #[cfg(target_os = "macos")]
    {
        mac::spell_as_a_browser_does();
        mac::save_before_terminating(app);
    }
    show_menu(app, Vec::new())?;
    let window = window::create(app)?;
    let for_events = window.clone();
    window.on_window_event(move |event| on_window_event(&for_events, event));
    Ok(())
}

/// A headless run that hits a bug says so on stderr and exits with code 1, on whatever thread it happens, so the check
/// fails. Aborting instead would make the system show its crash report.
fn exit_on_panic() {
    let print = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        print(panic);
        std::process::exit(1);
    }));
}

fn main() {
    let env = std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .collect::<Env>();
    let args = std::env::args_os().filter_map(|a| a.into_string().ok()).collect::<Vec<_>>();
    let headless = paths::is_headless(&args, &env);
    if headless {
        exit_on_panic();
    }

    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // Its own click handler would take every link and call a command the page may not: `open_link` opens them.
        .plugin(tauri_plugin_opener::Builder::new().open_js_links_on_click(false).build())
        // The app builds its own menu bar; until the page sends its part, it has only the standard one.
        .enable_macos_default_menu(false);
    // A check never meets the owner's running copy.
    if !headless && paths::named(&env, "PLAYLARK_USER_DATA").is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            let Some(window) = window::main(app) else { return };
            if let Err(e) = window.unminimize().and_then(|()| window.show()).and_then(|()| window.set_focus())
            {
                eprintln!("Could not show the window: {e}");
            }
        }));
    }
    // A page whose process died can't save any more, so a window that is closing needn't wait for it.
    #[cfg(target_os = "macos")]
    {
        builder = builder.on_web_content_process_terminate(|webview| {
            let app = webview.app_handle();
            if app.state::<Desktop>().closing.load(Ordering::SeqCst)
                && let Some(window) = window::main(app)
            {
                destroy(&window);
            } else {
                window::load_again(webview);
            }
        });
    }
    builder
        .register_asynchronous_uri_scheme_protocol(media::SCHEME, |context, request, responder| {
            let app = context.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || responder.respond(media::answer(&app, &request)));
        })
        .invoke_handler(tauri::generate_handler![
            current_folder,
            use_music_folder,
            choose_folder,
            list_files,
            reveal_song,
            load_settings,
            save_settings,
            set_appearance,
            load_index,
            save_index,
            load_queue,
            save_queue,
            load_stats,
            save_stats,
            prune_covers,
            save_cover,
            write_playlist,
            rename_playlist,
            trash_playlist,
            replace_song,
            set_menu,
            close_ready,
            drag_window,
            title_bar_double_click,
        ])
        .on_menu_event(|app, event| run_menu_item(app, event.id().as_ref()))
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            if headless {
                app.set_activation_policy(tauri::ActivationPolicy::Prohibited);
            }
            setup(app.handle(), env, headless)
        })
        .build(tauri::generate_context!())
        .expect("Playlark could not start")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                let paths = &app.state::<Desktop>().paths;
                if paths.temporary {
                    let _ = std::fs::remove_dir_all(&paths.folder);
                }
            }
        });
}
