//! Команды резервных копий так, как их зовёт экран приложения (`ui/backup.tsx`): по имени, с параметрами в JSON,
//! файл копии — кусками с заголовками. В приложении их объявляет макрос `backup_commands!` (его сборку проверяет
//! заготовка, `scripts/test-new-app.sh`); здесь — те же команды для окна понарошку.
#![cfg(all(feature = "backup", not(windows)))]

use kit_core::backup::journal::Counts;
use kit_core::store::{Store, NO_BLOBS};
use kit_core::{backup::Format, AppNames};
use kit_tauri::backup::{Copies, Settings};
use kit_tauri::guard::{Hooks, Lock, Meta};
use kit_tauri::Res;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tauri::{App, WebviewWindow, WebviewWindowBuilder};

const APP: AppNames = AppNames { id: "kitcopies", name: "Проба", name_acc: "Пробу", name_gen: "Пробы", feminine: true };
static FMT: Format = Format { magic: b"KITCOPBK", ext: "proba", names: APP, common: &[], records: &[] };

mod commands {
    use super::*;
    type H = tauri::AppHandle<MockRuntime>;

    #[tauri::command]
    pub fn backup_status(app: H) -> Res<kit_tauri::backup::Status> {
        kit_tauri::backup::status::<_, Store>(&app)
    }
    #[tauri::command]
    pub async fn backup_password(app: H, password: String) -> Res<kit_tauri::backup::Status> {
        kit_tauri::backup::password::<_, Store>(app, password).await
    }
    #[tauri::command]
    pub fn backup_every(app: H, every: String) -> Res<kit_tauri::backup::Status> {
        kit_tauri::backup::set_every::<_, Store>(&app, every)
    }
    #[tauri::command]
    pub fn backup_dir(app: H, path: Option<String>) -> Res<kit_tauri::backup::Status> {
        kit_tauri::backup::set_dir::<_, Store>(&app, path)
    }
    #[tauri::command]
    pub async fn backup_now(app: H) -> Res<kit_tauri::backup::Last> {
        kit_tauri::backup::make_now::<_, Store>(app).await
    }
    #[tauri::command]
    pub fn backup_upload(app: H, request: tauri::ipc::Request<'_>) -> Res<kit_tauri::backup::Upload> {
        kit_tauri::backup::upload::<_, Store>(&app, &request)
    }
    #[tauri::command]
    pub async fn backup_inspect(app: H, id: String, password: String) -> Res<kit_tauri::backup::Info> {
        kit_tauri::backup::inspect::<_, Store>(app, id, password).await
    }
    #[tauri::command]
    pub async fn backup_restore(app: H, id: String, password: String) -> Res<kit_tauri::backup::Added> {
        kit_tauri::backup::restore::<_, Store>(app, id, password).await
    }
    #[tauri::command]
    pub fn backup_discard(app: H, id: String) -> Res<()> {
        kit_tauri::backup::discard(&app, &id)
    }
}

struct NoPin;
impl Meta for NoPin {
    fn get(&self, _: &str) -> Res<Option<String>> {
        Ok(None)
    }
    fn set(&self, _: &str, _: &str) -> Res<()> {
        Ok(())
    }
}

static RESTORED: AtomicU32 = AtomicU32::new(0);

fn device(dir: &Path, id: &str) -> (App<MockRuntime>, WebviewWindow<MockRuntime>) {
    let store = Store::open(&dir.join(format!("{id}.db")), &[3u8; 32], id, &NO_BLOBS).unwrap_or_else(|_| panic!("база не открылась"));
    let cfg = Settings {
        backup: &FMT,
        cloud: None,
        version: "0.1.0",
        device: "Ноутбук".into(),
        counts: |st: &Store| Counts::of([("lines", st.list::<Value>("item").map_or(0, |l| l.len() as u64))]),
        last: |st| st.get::<String>("setting", "backup.last").ok().flatten(),
        set_last: |st, v| st.put("setting", "backup.last", &v),
    };
    let store = Arc::new(Mutex::new(store));
    let mut context = mock_context(noop_assets());
    // Своя папка данных у каждого «устройства»: загрузки кладутся туда.
    context.config_mut().identifier = format!("kit.copies.{}.{id}", std::process::id());
    let app = mock_builder()
        .manage(Lock::new(APP, NoPin, Hooks::default()))
        .manage(Copies::new(cfg, store.clone(), || {
            RESTORED.fetch_add(1, Ordering::SeqCst);
        }))
        .manage(store)
        .invoke_handler(tauri::generate_handler![
            commands::backup_status,
            commands::backup_password,
            commands::backup_every,
            commands::backup_dir,
            commands::backup_now,
            commands::backup_upload,
            commands::backup_inspect,
            commands::backup_restore,
            commands::backup_discard,
        ])
        .build(context)
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    (app, window)
}

fn send(window: &WebviewWindow<MockRuntime>, cmd: &str, body: InvokeBody, headers: &[(&str, &str)]) -> Result<Value, Value> {
    let request = InvokeRequest {
        cmd: cmd.into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: if cfg!(any(windows, target_os = "android")) { "http://tauri.localhost" } else { "tauri://localhost" }.parse().unwrap(),
        body,
        headers: headers.iter().map(|(k, v)| (k.parse::<tauri::http::HeaderName>().unwrap(), v.parse().unwrap())).collect(),
        invoke_key: INVOKE_KEY.to_string(),
    };
    get_ipc_response(window, request).map(|body| body.deserialize::<Value>().unwrap())
}

fn invoke(window: &WebviewWindow<MockRuntime>, cmd: &str, args: Value) -> Result<Value, Value> {
    send(window, cmd, InvokeBody::Json(args), &[])
}

/// Загружает файл двумя кусками, как экран: первый — байтами, второй — строкой base64 (так — на Android).
fn upload(window: &WebviewWindow<MockRuntime>, file: &[u8]) -> String {
    use base64::Engine;
    let (a, b) = file.split_at(file.len() / 2);
    let r = send(window, "backup_upload", InvokeBody::Raw(a.to_vec()), &[("x-upload", "new"), ("x-offset", "0")]).unwrap();
    let id = r["id"].as_str().unwrap().to_string();
    assert_eq!(r["size"], json!(a.len()));
    // Кусок не по порядку не принимается.
    assert!(send(window, "backup_upload", InvokeBody::Raw(b.to_vec()), &[("x-upload", &id), ("x-offset", "1")]).is_err());
    let part = json!({ "data": base64::engine::general_purpose::STANDARD.encode(b) });
    let r = send(window, "backup_upload", InvokeBody::Json(part), &[("x-upload", &id), ("x-offset", &a.len().to_string())]).unwrap();
    assert_eq!(r["size"], json!(file.len()));
    id
}

struct Tmp(PathBuf);
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_copy_goes_from_one_device_to_another_through_the_screen() {
    let tmp = Tmp(std::env::temp_dir().join(format!("kit-copies-ipc-{}", std::process::id())));
    std::fs::create_dir_all(&tmp.0).unwrap();
    use tauri::Manager;

    let (a, wa) = device(&tmp.0, "dev-a");
    a.state::<Arc<Mutex<Store>>>().lock().unwrap().put("item", "1", &json!({ "text": "сдать отчёт" })).unwrap();
    let st = invoke(&wa, "backup_status", json!({})).unwrap();
    // Поля ответа, которые читает экран.
    for field in ["desktop", "password", "dir", "chosen", "every", "keep", "last", "shared", "error", "running", "cloud"] {
        assert!(st.get(field).is_some(), "в ответе нет поля {field}");
    }
    assert_eq!((&st["password"], &st["every"], &st["keep"]), (&json!(false), &json!("day"), &json!(14)));
    assert!(st["dir"].as_str().unwrap().ends_with("Проба — копии"));
    assert_eq!(invoke(&wa, "backup_every", json!({ "every": "week" })).unwrap()["keep"], json!(8));
    assert!(invoke(&wa, "backup_every", json!({ "every": "hour" })).is_err());
    let folder = tmp.0.join("копии");
    let st = invoke(&wa, "backup_dir", json!({ "path": folder.display().to_string() })).unwrap();
    assert_eq!(st["chosen"], json!(true));
    assert!(invoke(&wa, "backup_dir", json!({ "path": "копии" })).is_err(), "нужен полный путь");
    assert!(invoke(&wa, "backup_password", json!({ "password": "коротко" })).is_err());
    assert_eq!(invoke(&wa, "backup_password", json!({ "password": "страница на даче" })).unwrap()["password"], json!(true));
    let last = invoke(&wa, "backup_now", json!({})).unwrap();
    assert_eq!(last["auto"], json!(false));
    let file = std::fs::read(last["path"].as_str().unwrap()).unwrap();
    assert_eq!(last["bytes"], json!(file.len()));

    // Другое устройство: загрузить файл, посмотреть, что в нём, и добавить к своим записям.
    let (b, wb) = device(&tmp.0, "dev-b");
    let id = upload(&wb, &file);
    let wrong = invoke(&wb, "backup_inspect", json!({ "id": id, "password": "не тот пароль" })).unwrap_err();
    assert!(wrong.as_str().unwrap().contains("Пароль не подходит"), "{wrong}");
    let info = invoke(&wb, "backup_inspect", json!({ "id": id, "password": "страница на даче" })).unwrap();
    assert_eq!((&info["counts"], &info["device"], &info["app"]), (&json!({ "lines": 1 }), &json!("Ноутбук"), &json!("0.1.0")));
    let added = invoke(&wb, "backup_restore", json!({ "id": id, "password": "страница на даче" })).unwrap();
    assert_eq!(added["counts"], json!({ "lines": 1 }));
    assert_eq!(RESTORED.load(Ordering::SeqCst), 1, "приложение узнало, что записи добавились");
    assert_eq!(b.state::<Arc<Mutex<Store>>>().lock().unwrap().get::<Value>("item", "1").unwrap().unwrap()["text"], "сдать отчёт");
    // Файл после восстановления убран; лишняя загрузка убирается сама по себе.
    assert!(invoke(&wb, "backup_inspect", json!({ "id": id, "password": "страница на даче" })).is_err());
    let id = upload(&wb, &file);
    invoke(&wb, "backup_discard", json!({ "id": id })).unwrap();
    assert!(invoke(&wb, "backup_discard", json!({ "id": "../../key.sec" })).is_err());

    for app in [&a, &b] {
        if let Ok(dir) = app.path().app_data_dir() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}
