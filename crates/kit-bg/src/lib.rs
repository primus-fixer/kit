//! Код приложения без окна на Android. Напоминание, виджет, проверка почты, обмен папками работают, когда приложение
//! закрыто: приёмник или служба Android запускается в отдельном процессе — без окна и без Tauri — и зовёт Rust приложения.
//! Здесь — общее для таких процессов: сам вызов ([`answer!`], в Kotlin — `Bg.call`), где лежит база (`Bg`), приёмник,
//! у которого есть время на работу (`BgReceiver`), и точные будильники (`Alarms`). Что делать и что показывать, решает
//! приложение.
//!
//! **Почему отдельный процесс.** Tauri задаёт контекст Android (`ndk_context`) один раз, когда открывается окно. Если тот же
//! процесс уже запустил приёмник и контекст задан, второй раз приложение упадёт. Поэтому приёмники и службы приложения
//! объявляются с `android:process=":имя"`, а [`answer!`] задаёт контекст только в таком процессе. База у процессов общая:
//! SQLite в режиме WAL, а `kit_core::store` начинает запись так, что второй процесс ждёт первого.
//!
//! Подключение:
//!
//! ```ignore
//! // lib.rs приложения: функция, которая отвечает без окна.
//! tauri_plugin_kit_bg::answer!(nowindow::answer); // fn(&Path, &str, &str) -> Result<String, String>
//!
//! // Где база и как называется библиотека приложения (`[lib] name` в Cargo.toml) — запоминается при запуске.
//! .plugin(tauri_plugin_kit_bg::init("doska_app_lib"))
//! ```
//!
//! В Android-части приложения (свой модуль Tauri) — `implementation(project(":tauri-plugin-kit-bg"))`, приёмник:
//!
//! ```kotlin
//! class DayReceiver : BgReceiver() {
//!     override fun work(context: Context, intent: Intent) {
//!         val answer = Bg.call(context, "tick", JSONObject().put("why", "time")) ?: return
//!         …
//!     }
//! }
//! ```
//!
//! и в его манифесте — `android:process=":имя"` и события, от которых проснуться: `BOOT_COMPLETED`, `MY_PACKAGE_REPLACED`,
//! `TIME_SET`, `TIMEZONE_CHANGED`. Разрешение на запуск после перезагрузки уже есть в манифесте kit, на точное время —
//! объявляет приложение, если оно ему нужно (см. `Alarms`).

use std::path::Path;
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Manager, Runtime};

#[doc(hidden)]
pub use jni;

/// Ответ приложения без окна: папка базы, что спросили и подробности (JSON, но kit в него не смотрит).
pub type Answer = fn(&Path, &str, &str) -> Result<String, String>;

/// Объявляет функцию, которую зовёт `Bg.call`. Имя у неё одно на все приложения — оно задано классом Kotlin
/// (`io.github.primusfixer.kit.bg.Native`), а сама функция попадает в библиотеку приложения, поэтому макрос стоит в нём.
#[macro_export]
macro_rules! answer {
    ($answer:path) => {
        #[doc(hidden)]
        #[no_mangle]
        pub extern "system" fn Java_io_github_primusfixer_kit_bg_Native_call<'l>(
            env: $crate::jni::JNIEnv<'l>,
            _class: $crate::jni::objects::JClass<'l>,
            context: $crate::jni::objects::JObject<'l>,
            dir: $crate::jni::objects::JString<'l>,
            what: $crate::jni::objects::JString<'l>,
            args: $crate::jni::objects::JString<'l>,
        ) -> $crate::jni::sys::jstring {
            $crate::call(env, context, [dir, what, args], $answer)
        }
    };
}

/// Тело функции из [`answer!`]: строки Java — в Rust, ответ — обратно. Ошибка и паника становятся исключением Java, а не
/// падением процесса: `Bg.call` запишет их в журнал телефона.
#[doc(hidden)]
pub fn call<'l>(mut env: jni::JNIEnv<'l>, context: jni::objects::JObject<'l>, words: [jni::objects::JString<'l>; 3], answer: Answer) -> jni::sys::jstring {
    give_context(&mut env, &context);
    let [dir, what, args] = words.map(|w| env.get_string(&w).map(String::from).unwrap_or_default());
    let out = std::panic::catch_unwind(|| answer(Path::new(&dir), &what, &args)).unwrap_or_else(|_| Err(format!("«{what}»: внутренняя ошибка")));
    let text = out.and_then(|s| env.new_string(s).map_err(|e| e.to_string()));
    match text {
        Ok(s) => s.into_raw(),
        Err(e) => {
            let _ = env.throw_new("java/lang/IllegalStateException", e);
            std::ptr::null_mut()
        }
    }
}

/// Процесс приёмников и служб: у него имя вида «приложение:имя». В процессе приложения контекст Android задаёт Tauri.
fn own_process() -> bool {
    std::fs::read("/proc/self/cmdline").is_ok_and(|c| c.split(|b| *b == 0).next().is_some_and(|name| cfg!(target_os = "android") && name.contains(&b':')))
}

/// Контекст Android — для ключа базы из Keystore: один раз на процесс.
fn give_context(env: &mut jni::JNIEnv, context: &jni::objects::JObject) {
    static INIT: std::sync::Once = std::sync::Once::new();
    if !own_process() {
        return;
    }
    INIT.call_once(|| {
        let Ok(vm) = env.get_java_vm() else { return };
        let Ok(app) = env.call_method(context, "getApplicationContext", "()Landroid/content/Context;", &[]).and_then(|v| v.l()) else { return };
        let Ok(app) = env.new_global_ref(app) else { return };
        // SAFETY: указатели живут весь процесс: JavaVM — всегда, глобальную ссылку на контекст не отпускаем.
        unsafe { ndk_context::initialize_android_context(vm.get_java_vm_pointer().cast(), app.as_obj().as_raw().cast()) };
        std::mem::forget(app);
    });
}

/// Где база и какую библиотеку загружать — для `Bg` в Kotlin.
#[derive(serde::Serialize)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
struct Remember {
    library: &'static str,
    dir: String,
}

/// Модуль Tauri. `library` — название библиотеки приложения: `[lib] name` в его `Cargo.toml`. На компьютере ничего не
/// делает: там без окна работает само приложение, из трея.
pub fn init<R: Runtime>(library: &'static str) -> TauriPlugin<R> {
    Builder::new("kit-bg")
        .setup(move |app, api| {
            let dir = app.path().app_data_dir()?;
            let known = Remember { library, dir: dir.to_string_lossy().into_owned() };
            #[cfg(target_os = "android")]
            api.register_android_plugin("io.github.primusfixer.kit.bg", "BgPlugin")?.run_mobile_plugin::<serde_json::Value>("remember", known)?;
            #[cfg(not(target_os = "android"))]
            let _ = (api, known);
            Ok(())
        })
        .build()
}
