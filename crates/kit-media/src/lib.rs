//! Снимки и печать на Android — то, чего WebView там не умеет сам. На компьютере модуль подключается, но ничего не делает:
//! печатает `window.print()`, снимок выбирают и сохраняют файлом, HEIC не открывается нигде.
//!
//! - **Печать.** `window.print()` в WebView на Android не работает вовсе. Команда `print` отдаёт страницу печати системы:
//!   на бумагу уходит то, что страница оставляет для `@media print`, а в окне печати есть и «Сохранить как PDF».
//! - **Снимки.** Команда `pick` открывает галерею или камеру, а выбранное читает сама: из галереи WebView отдаёт странице не
//!   всякий снимок, HEIC (так снимают iPhone и часть телефонов Samsung) не показывает вовсе, а снятое камерой оставляет в папке
//!   приложения в полном размере. Здесь снимок сразу уменьшен и повёрнут как надо, а лишнего не остаётся.
//! - **«Поделиться».** [`Media::share`] кладёт файл в кэш приложения и открывает окно «Поделиться». Файл лежит там
//!   расшифрованным, поэтому прежние убираются при запуске и перед следующим.
//!
//! Подключение: `.plugin(tauri_plugin_kit_media::init())`, в разрешениях — `kit-media:default`, на экране — `printPage` и
//! `pickPhotos` из `@primus-fixer/kit/ui`. Kotlin без окна (виджет, «Поделиться» в приложение) пользуется `Jpeg` из модуля
//! `:tauri-plugin-kit-media`.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, Manager, Runtime};

/// Ответ команды экрану: данные или текст ошибки.
pub type Res<T> = Result<T, String>;

#[cfg(not(target_os = "android"))]
const ONLY_ANDROID: &str = "это умеет только телефон";

/// Лист для печати системой: окно печати откроется сразу с ним, а человек там же может выбрать другой.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Paper {
    /// `A4` или `A5`.
    pub size: String,
    /// На боку.
    pub wide: bool,
    /// Чёрно-белый: принтер печатает одной чёрной краской.
    pub mono: bool,
}

/// Снимок в JPEG: содержимое в base64 и размеры в точках.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Jpeg {
    pub data: String,
    pub w: u32,
    pub h: u32,
}

#[derive(Serialize)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
struct PrintArgs {
    name: String,
    #[serde(flatten)]
    paper: Paper,
}

/// Что выбрали: у каждого снимка — по JPEG на каждую из сторон, о которых спросили.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Picked {
    pub shots: Vec<Vec<Jpeg>>,
    /// Сколько не открылось и сколько выбрали сверх того, что просили.
    pub bad: u32,
    pub more: u32,
}

#[derive(Serialize)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
struct PickArgs {
    camera: bool,
    most: u32,
    sides: Vec<u32>,
}

#[derive(Serialize)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
struct ShareArgs {
    path: String,
    mime: String,
}

/// Модуль в приложении: `app.state::<Media<R>>()`.
pub struct Media<R: Runtime> {
    /// Папка для «Поделиться» в кэше приложения: наружу виден только её файл, и только тому, кого выбрали.
    dir: PathBuf,
    #[cfg(target_os = "android")]
    handle: tauri::plugin::PluginHandle<R>,
    #[cfg(not(target_os = "android"))]
    _r: std::marker::PhantomData<fn() -> R>,
}

impl<R: Runtime> Media<R> {
    #[cfg(target_os = "android")]
    fn ask<T: serde::de::DeserializeOwned>(&self, what: &str, args: impl Serialize) -> Res<T> {
        self.handle.run_mobile_plugin(what, args).map_err(|e| e.to_string())
    }

    #[cfg(not(target_os = "android"))]
    fn ask<T: serde::de::DeserializeOwned>(&self, _what: &str, _args: impl Serialize) -> Res<T> {
        Err(ONLY_ANDROID.into())
    }

    /// Для команд, которые ждут человека: поток приложения в это время свободен.
    #[cfg(target_os = "android")]
    async fn wait<T: serde::de::DeserializeOwned>(&self, what: &str, args: impl Serialize) -> Res<T> {
        self.handle.run_mobile_plugin_async(what, args).await.map_err(|e| e.to_string())
    }

    #[cfg(not(target_os = "android"))]
    async fn wait<T: serde::de::DeserializeOwned>(&self, _what: &str, _args: impl Serialize) -> Res<T> {
        Err(ONLY_ANDROID.into())
    }

    /// Открывает «Поделиться» с файлом. `name` — как файл назовётся у того, кому его отправят.
    pub fn share(&self, name: &str, mime: &str, data: &[u8]) -> Res<()> {
        sweep(&self.dir, SystemTime::now());
        let path = place(&self.dir, name).map_err(|e| format!("файл не подготовить: {e}"))?;
        std::fs::write(&path, data).map_err(|e| format!("файл не подготовить: {e}"))?;
        self.ask::<serde_json::Value>("share", ShareArgs { path: path.to_string_lossy().into_owned(), mime: mime.into() }).map(|_| ())
    }
}

/// Сколько живёт файл после «Поделиться»: другое приложение может дочитывать его уже в фоне.
const LIVES: Duration = Duration::from_secs(3600);

/// Убирает файлы прежних «Поделиться».
fn sweep(dir: &Path, now: SystemTime) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = entry.metadata().and_then(|m| m.modified()).map(|t| now.duration_since(t).is_ok_and(|d| d >= LIVES)).unwrap_or(true);
        if old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Своя папка для файла: имя остаётся чистым, даже если такой же ещё лежит рядом.
fn place(dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    let clean: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = clean.trim_matches(['.', ' ']);
    for n in 0.. {
        let own = dir.join(format!("{n}"));
        std::fs::create_dir_all(dir)?;
        match std::fs::create_dir(&own) {
            Ok(()) => return Ok(own.join(if clean.is_empty() { "файл" } else { clean })),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

/// Напечатать страницу. Ответ приходит, когда открылось окно печати.
#[tauri::command]
async fn print<R: Runtime>(app: AppHandle<R>, name: String, paper: Paper) -> Res<()> {
    app.state::<Media<R>>().ask::<serde_json::Value>("print", PrintArgs { name, paper }).map(|_| ())
}

/// Снимки из галереи или, с `camera`, прямо с камеры — не больше `most`, каждый уменьшен до каждой из `sides` точек по длинной
/// стороне. Отменили — ответ пустой.
#[tauri::command]
async fn pick<R: Runtime>(app: AppHandle<R>, camera: bool, most: u32, sides: Vec<u32>) -> Res<Picked> {
    app.state::<Media<R>>().wait("pick", PickArgs { camera, most, sides }).await
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("kit-media")
        .invoke_handler(tauri::generate_handler![print, pick])
        .setup(|app, api| {
            let dir = app.path().app_cache_dir()?.join("kit-media");
            sweep(&dir, SystemTime::now());
            #[cfg(target_os = "android")]
            let media = Media { dir, handle: api.register_android_plugin("io.github.primusfixer.kit.media", "MediaPlugin")? };
            #[cfg(not(target_os = "android"))]
            let media = {
                let _ = api;
                Media::<R> { dir, _r: std::marker::PhantomData }
            };
            app.manage(media);
            Ok(())
        })
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kit-media-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn shared_file_keeps_its_name() {
        let dir = tmp("name");
        let first = place(&dir, "Щит в подвале.jpg").unwrap();
        std::fs::write(&first, b"1").unwrap();
        let second = place(&dir, "Щит в подвале.jpg").unwrap();
        assert_ne!(first, second);
        assert_eq!([&first, &second].map(|p| p.file_name().unwrap().to_str().unwrap()), ["Щит в подвале.jpg"; 2]);
        // Имя берётся из текста дела: ни путь, ни запрещённые знаки наружу не уходят.
        for (name, clean) in [("../../акт 12/3.jpg", "акт 12 3.jpg"), ("a:b*c?.jpg", "a b c .jpg"), ("…", "…"), ("..", "файл"), ("\n", "файл")] {
            let p = place(&dir, name).unwrap();
            assert_eq!(p.file_name().unwrap().to_str().unwrap(), clean, "{name}");
            assert_eq!(p.parent().unwrap().parent().unwrap(), dir);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn old_shared_files_are_swept() {
        let dir = tmp("sweep");
        let path = place(&dir, "a.jpg").unwrap();
        std::fs::write(&path, b"1").unwrap();
        sweep(&dir, SystemTime::now());
        assert!(path.exists(), "другое приложение ещё может его читать");
        sweep(&dir, SystemTime::now() + LIVES + Duration::from_secs(60));
        assert!(!path.exists());
        sweep(&tmp("none"), SystemTime::now());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// На компьютере модуль подключается, а команды отвечают понятной ошибкой.
    #[test]
    fn computer_says_it_cannot() {
        let app = tauri::test::mock_builder().plugin(init()).build(tauri::test::mock_context(tauri::test::noop_assets())).unwrap();
        let media = app.state::<Media<tauri::test::MockRuntime>>();
        assert_eq!(media.ask::<serde_json::Value>("print", ()).unwrap_err(), ONLY_ANDROID);
    }
}
