//! Обновления приложений на kit. Каждая сборка из `main` — выпуск на GitHub (сценарий `release.yml`) с файлом
//! `latest.json`: номер версии, что нового, установщики. Приложение проверяет его при запуске и раз в несколько
//! часов, экран показывает «Доступна версия X — Обновить».
//!
//! - **Компьютер** — плагин обновлений Tauri: установщик скачивается, его подпись проверяется открытым ключом
//!   из `tauri.conf.json` (закрытый — секрет сборки `TAURI_SIGNING_PRIVATE_KEY`), обновление ставится, на
//!   Windows приложение закрывается и открывается уже новым.
//! - **Android** — плагину Tauri это не по силам: APK скачивается из того же выпуска в кэш приложения и
//!   открывается установка системы. Подтверждает человек (а в первый раз разрешает «Ящику», «Полке»…
//!   ставить приложения); APK подписан тем же ключом — встаёт поверх, данные остаются.
//!
//! Подключение: в `tauri.conf.json` — `plugins.updater` с открытым ключом и адресом `latest.json`:
//!
//! ```json
//! "plugins": { "updater": { "pubkey": "…", "endpoints": ["https://github.com/primus-fixer/polka/releases/latest/download/latest.json"], "requireSignedVersion": true } }
//! ```
//!
//! в приложении — `.plugin(tauri_plugin_kit_update::init())`, в разрешениях — `kit-update:default`, на экране —
//! `UpdateNotice` и `UpdateSection` из `@primus-fixer/kit/ui`.

use serde::{Deserialize, Serialize};
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

/// Ответ команды экрану: данные или текст ошибки.
pub type Res<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Событие для экрана: сколько скачано.
pub const PROGRESS: &str = "kit-update://progress";

/// Запись `latest.json` для APK (плагин Tauri её не читает, ему — `windows-x86_64…`).
pub const ANDROID: &str = "android-aarch64";

const NOT_CONFIGURED: &str = "обновления не настроены: в tauri.conf.json нет plugins.updater";
const NOT_FOUND: &str = "обновление не найдено — проверьте ещё раз";
#[cfg(all(mobile, not(target_os = "android")))]
const UNSUPPORTED: &str = "обновление на этой системе не поддерживается";

/// Что нашла проверка: версия, которая стоит, и новая, если она есть.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Checked {
    pub current: String,
    pub update: Option<Found>,
}

/// Новая версия: что показать человеку.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Found {
    pub version: String,
    /// Что нового — из описания выпуска.
    pub notes: String,
}

/// Ход загрузки: скачано байт и сколько всего (если сервер сказал).
#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub done: u64,
    pub total: Option<u64>,
}

/// `latest.json` выпуска — тот же файл, что читает плагин обновлений Tauri.
#[derive(Debug, Deserialize)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub platforms: std::collections::HashMap<String, Platform>,
}

#[derive(Debug, Deserialize)]
pub struct Platform {
    pub url: String,
}

/// Версия `found` новее `current` (по правилам semver; «v» в начале не мешает). Непонятная версия — не новее.
pub fn newer(found: &str, current: &str) -> bool {
    let parse = |v: &str| semver::Version::parse(v.trim().trim_start_matches('v')).ok();
    matches!((parse(found), parse(current)), (Some(f), Some(c)) if f > c)
}

/// Что предложить на телефоне: версия из `latest.json` новее стоящей и в выпуске есть APK. Второе — адрес APK.
pub fn android_offer(manifest: &Manifest, current: &str) -> Option<(Found, String)> {
    let apk = manifest.platforms.get(ANDROID)?;
    newer(&manifest.version, current).then(|| (Found { version: manifest.version.trim_start_matches('v').to_string(), notes: manifest.notes.clone() }, apk.url.clone()))
}

/// Адрес `latest.json` — первый из `plugins.updater.endpoints` настроек приложения.
pub fn manifest_url(config: &tauri::Config) -> Option<String> {
    config.plugins.0.get("updater")?.get("endpoints")?.as_array()?.first()?.as_str().map(str::to_string)
}

/// Найденное обновление ждёт «Обновить».
#[derive(Default)]
struct Pending {
    #[cfg(desktop)]
    update: Option<tauri_plugin_updater::Update>,
    /// Адрес APK из выпуска.
    #[cfg(mobile)]
    apk: Option<String>,
    /// Уже скачанный APK: откуда и куда. Человек закрыл установку системы — «Обновить» откроет её снова без загрузки.
    #[cfg(mobile)]
    downloaded: Option<(String, std::path::PathBuf)>,
}

pub struct Updates<R: Runtime> {
    /// В настройках приложения есть `plugins.updater`: без него плагин обновлений Tauri не запускается.
    configured: bool,
    /// Плагин обновлений Tauri подключён — при первой проверке, см. [`updater`].
    #[cfg(desktop)]
    updater_on: std::sync::Mutex<bool>,
    pending: std::sync::Mutex<Pending>,
    #[cfg(target_os = "android")]
    handle: tauri::plugin::PluginHandle<R>,
    #[cfg(not(target_os = "android"))]
    _r: std::marker::PhantomData<fn() -> R>,
}

impl<R: Runtime> Updates<R> {
    fn pending(&self) -> std::sync::MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Версия, которая стоит сейчас, — без сети.
#[tauri::command]
fn current<R: Runtime>(app: AppHandle<R>) -> String {
    app.package_info().version.to_string()
}

/// Проверить выпуск на GitHub: есть ли версия новее.
#[tauri::command]
async fn check<R: Runtime>(app: AppHandle<R>, state: State<'_, Updates<R>>) -> Res<Checked> {
    if !state.configured {
        return Err(NOT_CONFIGURED.into());
    }
    let current = app.package_info().version.to_string();
    #[cfg(desktop)]
    {
        let update = updater(&app, &state)?.check().await.map_err(err)?;
        let found = update.as_ref().map(|u| Found { version: u.version.clone(), notes: u.body.clone().unwrap_or_default() });
        state.pending().update = update;
        Ok(Checked { current, update: found })
    }
    #[cfg(mobile)]
    {
        let url = manifest_url(app.config()).ok_or(NOT_CONFIGURED)?;
        let manifest = tauri::async_runtime::spawn_blocking(move || fetch_manifest(&url)).await.map_err(err)??;
        let offer = android_offer(&manifest, &current);
        state.pending().apk = offer.as_ref().map(|(_, url)| url.clone());
        Ok(Checked { current, update: offer.map(|(found, _)| found) })
    }
}

/// Поставить найденное обновление. Компьютер: скачать, проверить подпись, поставить, перезапустить приложение.
/// Android: скачать APK и открыть установку системы.
#[tauri::command]
async fn install<R: Runtime>(app: AppHandle<R>, state: State<'_, Updates<R>>) -> Res<()> {
    #[cfg(desktop)]
    {
        // Копия: если загрузка оборвётся, «Обновить» можно нажать ещё раз без новой проверки.
        let update = state.pending().update.clone().ok_or(NOT_FOUND)?;
        let mut done = 0u64;
        update
            .download_and_install(
                |chunk, total| {
                    done += chunk as u64;
                    let _ = app.emit(PROGRESS, Progress { done, total });
                },
                || {},
            )
            .await
            .map_err(err)?;
        // На Windows приложение закрыл установщик (и откроет новым); здесь — macOS и Linux.
        app.restart();
    }
    #[cfg(mobile)]
    {
        let url = state.pending().apk.clone().ok_or(NOT_FOUND)?;
        let ready = state.pending().downloaded.clone().filter(|(from, path)| *from == url && path.is_file());
        let path = match ready {
            Some((_, path)) => path,
            None => {
                let path = apk_path(&state)?;
                let (file, from, events) = (path.clone(), url.clone(), app.clone());
                tauri::async_runtime::spawn_blocking(move || download(&from, &file, &|p| drop(events.emit(PROGRESS, p))))
                    .await
                    .map_err(err)??;
                state.pending().downloaded = Some((url, path.clone()));
                path
            }
        };
        open_installer(&state, &path)
    }
}

/// Плагин обновлений Tauri с настройками `plugins.updater`. Подключается при первой проверке, а не при запуске:
/// пока модули запускаются, Tauri держит их список занятым, и модуль, подключённый из настройки другого модуля,
/// ждал бы его вечно — приложение не открылось бы.
#[cfg(desktop)]
fn updater<R: Runtime>(app: &AppHandle<R>, state: &Updates<R>) -> Res<tauri_plugin_updater::Updater> {
    use tauri_plugin_updater::UpdaterExt;
    {
        let mut on = state.updater_on.lock().unwrap_or_else(|e| e.into_inner());
        if !*on {
            app.plugin(tauri_plugin_updater::Builder::new().build()).map_err(err)?;
            *on = true;
        }
    }
    app.updater_builder().timeout(std::time::Duration::from_secs(30)).build().map_err(err)
}

#[cfg(mobile)]
fn agent(body: Option<std::time::Duration>) -> ureq::Agent {
    use std::time::Duration;
    ureq::Agent::config_builder()
        .timeout_resolve(Some(Duration::from_secs(15)))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(body)
        .build()
        .into()
}

/// `latest.json` выпуска (GitHub отвечает переадресацией на файл — ureq идёт по ней сам).
#[cfg(mobile)]
fn fetch_manifest(url: &str) -> Res<Manifest> {
    let text = agent(Some(std::time::Duration::from_secs(30))).get(url).call().map_err(err)?.body_mut().with_config().limit(1024 * 1024).read_to_string().map_err(err)?;
    serde_json::from_str(&text).map_err(err)
}

/// Куда скачать APK: папка обновлений в кэше приложения. Прежние скачанные версии больше не нужны.
#[cfg(mobile)]
fn apk_path<R: Runtime>(state: &Updates<R>) -> Res<std::path::PathBuf> {
    let dir = update_dir(state)?;
    std::fs::create_dir_all(&dir).map_err(err)?;
    for old in std::fs::read_dir(&dir).map_err(err)?.flatten() {
        let _ = std::fs::remove_file(old.path());
    }
    Ok(dir.join("update.apk"))
}

/// Папку отдаёт Android-часть: тот же путь назовёт установщику FileProvider.
#[cfg(target_os = "android")]
fn update_dir<R: Runtime>(state: &Updates<R>) -> Res<std::path::PathBuf> {
    #[derive(Deserialize)]
    struct Dir {
        path: String,
    }
    Ok(state.handle.run_mobile_plugin::<Dir>("dir", ()).map_err(err)?.path.into())
}

#[cfg(all(mobile, not(target_os = "android")))]
fn update_dir<R: Runtime>(_: &Updates<R>) -> Res<std::path::PathBuf> {
    Err(UNSUPPORTED.into())
}

/// Скачать файл, сообщая ход загрузки через каждые 256 КБ.
#[cfg(mobile)]
fn download(url: &str, to: &std::path::Path, progress: &dyn Fn(Progress)) -> Res<()> {
    use std::io::{Read, Write};
    // APK приложений — десятки мегабайт; больше 500 МБ — точно не он.
    const MAX: u64 = 500 * 1024 * 1024;
    let res = agent(None).get(url).call().map_err(err)?;
    let total = res.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
    let mut body = res.into_body().into_with_config().limit(MAX).reader();
    let part = to.with_extension("part");
    let mut out = std::fs::File::create(&part).map_err(err)?;
    let (mut done, mut told, mut buf) = (0u64, 0u64, vec![0u8; 64 * 1024]);
    loop {
        let n = body.read(&mut buf).map_err(err)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(err)?;
        done += n as u64;
        if done - told >= 256 * 1024 {
            told = done;
            progress(Progress { done, total });
        }
    }
    out.sync_all().map_err(err)?;
    if total.is_some_and(|t| t != done) {
        return Err("загрузка оборвалась — попробуйте ещё раз".into());
    }
    progress(Progress { done, total });
    std::fs::rename(&part, to).map_err(err)
}

/// Открыть установку системы для скачанного APK.
#[cfg(target_os = "android")]
fn open_installer<R: Runtime>(state: &Updates<R>, path: &std::path::Path) -> Res<()> {
    #[derive(Serialize)]
    struct Install<'a> {
        path: &'a str,
    }
    state.handle.run_mobile_plugin::<serde_json::Value>("install", Install { path: &path.to_string_lossy() }).map(|_| ()).map_err(err)
}

#[cfg(all(mobile, not(target_os = "android")))]
fn open_installer<R: Runtime>(_: &Updates<R>, _: &std::path::Path) -> Res<()> {
    Err(UNSUPPORTED.into())
}

/// Модуль обновлений. На компьютере он же подключает плагин обновлений Tauri (с настройками `plugins.updater`) —
/// при первой проверке. Без настроек приложение работает, а проверка отвечает, что обновления не настроены.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("kit-update")
        .invoke_handler(tauri::generate_handler![current, check, install])
        .setup(|app, api| {
            let configured = manifest_url(app.config()).is_some();
            #[cfg(target_os = "android")]
            let state = Updates { configured, pending: Default::default(), handle: api.register_android_plugin("io.github.primusfixer.kit.update", "UpdatePlugin")? };
            #[cfg(not(target_os = "android"))]
            let state = {
                let _ = api;
                Updates::<R> {
                    configured,
                    #[cfg(desktop)]
                    updater_on: Default::default(),
                    pending: Default::default(),
                    _r: std::marker::PhantomData,
                }
            };
            app.manage(state);
            Ok(())
        })
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_version_is_newer() {
        assert!(newer("0.12.58", "0.12.57"));
        assert!(newer("v0.13.1", "0.12.900"));
        assert!(newer("0.16.300", "0.16.1"), "номер сборки растёт вместе с числом коммитов");
        assert!(!newer("0.12.57", "0.12.57"));
        assert!(!newer("0.12.5", "0.12.57"));
        assert!(!newer("новая", "0.1.0"));
    }

    #[test]
    fn android_takes_its_own_entry() {
        let json = r#"{"version":"0.1.58","notes":"Тёмные письма","pub_date":"2026-12-02T15:00:00Z","platforms":{
            "windows-x86_64-nsis":{"signature":"dW50cnVzdGVk","url":"https://github.com/primus-fixer/yashik/releases/download/v0.1.58/yashik-0.1.58-setup.exe"},
            "android-aarch64":{"signature":"","url":"https://github.com/primus-fixer/yashik/releases/download/v0.1.58/yashik-0.1.58.apk"}}}"#;
        let m: Manifest = serde_json::from_str(json).unwrap();
        let (found, url) = android_offer(&m, "0.1.57").unwrap();
        assert_eq!(found, Found { version: "0.1.58".into(), notes: "Тёмные письма".into() });
        assert!(url.ends_with("/yashik-0.1.58.apk"));
        assert!(android_offer(&m, "0.1.58").is_none(), "та же версия — не предлагать");
        let no_apk: Manifest = serde_json::from_str(r#"{"version":"0.1.59","platforms":{}}"#).unwrap();
        assert!(android_offer(&no_apk, "0.1.57").is_none(), "в выпуске нет APK — нечего ставить");
    }

    #[test]
    fn manifest_address_from_settings() {
        let mut config: tauri::Config = serde_json::from_value(serde_json::json!({"identifier": "io.github.primusfixer.polka"})).unwrap();
        assert_eq!(manifest_url(&config), None);
        config.plugins.0.insert("updater".into(), serde_json::json!({"pubkey": "k", "endpoints": ["https://github.com/primus-fixer/polka/releases/latest/download/latest.json"]}));
        assert_eq!(manifest_url(&config).as_deref(), Some("https://github.com/primus-fixer/polka/releases/latest/download/latest.json"));
    }

    /// С `plugins.updater` приложение запускается (раньше подключение плагина обновлений из настройки модуля
    /// ждало само себя), а при проверке модуль подключает плагин обновлений Tauri с этими настройками.
    #[test]
    fn app_with_settings_gets_the_updater() {
        let mut ctx = tauri::test::mock_context(tauri::test::noop_assets());
        ctx.config_mut().plugins.0.insert(
            "updater".into(),
            serde_json::json!({"pubkey": "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDc3RkZDNjE5NUIwQTlGNzQKUldSMG53cGJHY2IvZC9RY0ZkZEd1ZXJSK2RiQzJzWG5mc3Z0R2pCUnh3UHlod1Zzdmh1YWdoODcK", "endpoints": ["https://github.com/primus-fixer/yashik/releases/latest/download/latest.json"], "requireSignedVersion": true}),
        );
        let app = tauri::test::mock_builder().plugin(init()).build(ctx).unwrap();
        let state = app.state::<Updates<tauri::test::MockRuntime>>();
        assert!(state.configured);
        assert!(updater(app.handle(), &state).is_ok(), "плагин обновлений подключён и принял настройки");
        assert!(updater(app.handle(), &state).is_ok(), "второй раз — тот же, без повторного подключения");
    }

    /// Приложение без `plugins.updater` запускается: проверка отвечает, что обновления не настроены.
    #[test]
    fn app_without_settings_starts() {
        let app = tauri::test::mock_builder().plugin(init()).build(tauri::test::mock_context(tauri::test::noop_assets())).unwrap();
        let state = app.state::<Updates<tauri::test::MockRuntime>>();
        assert!(!state.configured);
        assert_eq!(current(app.handle().clone()), app.package_info().version.to_string());
    }
}
