//! Значок в трее и запуск вместе с компьютером — для приложений, которые работают в фоне: закрытое окно не
//! выключает приложение, а прячется в трей; выйти — из меню значка. Только компьютер, признак `tray`.
//!
//! Из «Ящика» (почта в фоне) и «Кармана» (напоминания уведомлениями Windows), где это было сделано одинаково:
//! значок с меню «Открыть «…»» — свои пункты — «Выйти», нажатие на значок открывает окно, запуск вместе с
//! компьютером — сразу в трей (аргумент [`HIDDEN`]). Прятать ли окно при закрытии и что делают свои пункты
//! меню, решает приложение.
//!
//! Подключение: признак `tray` у `kit-tauri` (он включает значки Tauri и `tauri-plugin-autostart`), в приложении —
//! плагин автозапуска с аргументом [`HIDDEN`]:
//!
//! ```ignore
//! .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![kit_tauri::tray::HIDDEN])))
//! ```

use crate::{err, Res};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Runtime};

/// Аргумент запуска вместе с компьютером: окно не показывать — сразу в трей.
pub const HIDDEN: &str = "--hidden";

/// Номера пунктов меню значка, которые ставит kit.
const OPEN: &str = "open";
const QUIT: &str = "quit";

/// Значок: номер (по нему его находят), подсказка, пункт «Открыть …», свои пункты и «Выйти».
pub struct Tray<'a> {
    pub id: &'a str,
    pub tooltip: &'a str,
    /// Первый пункт меню: «Открыть «Ящик»».
    pub open: &'a str,
    /// Свои пункты между «Открыть» и «Выйти»: номер и название. Номера `open` и `quit` заняты.
    pub items: &'a [(&'a str, &'a str)],
    /// Последний пункт: «Выйти».
    pub quit: &'a str,
}

/// Запущено вместе с компьютером ([`HIDDEN`]): окно не показывать.
pub fn started_hidden() -> bool {
    std::env::args().any(|a| a == HIDDEN)
}

/// Показать главное окно `main`: развернуть, показать, сделать активным — из трея и при повторном запуске.
pub fn show_main<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Значок `id` стоит.
pub fn exists<R: Runtime>(app: &AppHandle<R>, id: &str) -> bool {
    app.tray_by_id(id).is_some()
}

/// Поставить значок; уже стоит — ничего не делать. Нажатие на значок и «Открыть» показывают окно, «Выйти»
/// закрывает приложение, свои пункты получает `on_item` (номером). Перед «Выйти» — черта, если есть свои пункты.
///
/// Не вышло — ошибка: на компьютере нет области значков, а в Linux без libayatana-appindicator библиотека
/// значков падает, а не возвращает ошибку, — это тоже ошибка, приложение работает дальше без значка.
pub fn show<R: Runtime>(app: &AppHandle<R>, tray: &Tray<'_>, on_item: impl Fn(&AppHandle<R>, &str) + Send + Sync + 'static) -> Res<()> {
    if exists(app, tray.id) {
        return Ok(());
    }
    let build = || -> tauri::Result<()> {
        let open = MenuItem::with_id(app, OPEN, tray.open, true, None::<&str>)?;
        let own = tray.items.iter().map(|(id, title)| MenuItem::with_id(app, *id, *title, true, None::<&str>)).collect::<tauri::Result<Vec<_>>>()?;
        let line = PredefinedMenuItem::separator(app)?;
        let quit = MenuItem::with_id(app, QUIT, tray.quit, true, None::<&str>)?;
        let mut items: Vec<&dyn tauri::menu::IsMenuItem<R>> = vec![&open];
        items.extend(own.iter().map(|i| i as &dyn tauri::menu::IsMenuItem<R>));
        if !own.is_empty() {
            items.push(&line);
        }
        items.push(&quit);
        let menu = Menu::with_items(app, &items)?;
        let mut builder = TrayIconBuilder::with_id(tray.id).tooltip(tray.tooltip).menu(&menu).show_menu_on_left_click(false);
        if let Some(icon) = app.default_window_icon() {
            builder = builder.icon(icon.clone());
        }
        builder
            .on_menu_event(move |app, event| match event.id().as_ref() {
                OPEN => show_main(app),
                QUIT => app.exit(0),
                other => on_item(app, other),
            })
            .on_tray_icon_event(|icon, event| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                    show_main(icon.app_handle());
                }
            })
            .build(app)?;
        Ok(())
    };
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(build)) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(format!("значок в трее не появился: {e}")),
        Err(_) => Err("значок в трее не появился: нет библиотеки значков".into()),
    }
}

/// Подсказка значка: «Ящик — непрочитанных: 3».
pub fn tooltip<R: Runtime>(app: &AppHandle<R>, id: &str, text: &str) {
    if let Some(icon) = app.tray_by_id(id) {
        let _ = icon.set_tooltip(Some(text));
    }
}

/// Убрать значок.
pub fn remove<R: Runtime>(app: &AppHandle<R>, id: &str) {
    let _ = app.remove_tray_by_id(id);
}

/// Запуск вместе с компьютером включён.
pub fn autostart_on<R: Runtime>(app: &AppHandle<R>) -> bool {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().unwrap_or(false)
}

/// Включить или выключить запуск вместе с компьютером (сразу в трей — аргумент [`HIDDEN`] задаёт плагин).
pub fn set_autostart<R: Runtime>(app: &AppHandle<R>, on: bool) -> Res<()> {
    use tauri_plugin_autostart::ManagerExt;
    let auto = app.autolaunch();
    if on {
        auto.enable().map_err(|e| format!("Не получилось включить запуск вместе с компьютером: {}", err(e)))
    } else {
        // Уже выключено или записи нет — не ошибка.
        let _ = auto.disable();
        Ok(())
    }
}
