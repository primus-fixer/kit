//! Резервные копии в приложении: пароль копий, папка, автокопии по расписанию и «Сделать копию» — на компьютере;
//! восстановление из файла — на компьютере и на телефоне. Признак `backup`.
//!
//! Из «Кармана», «Полки» и «Ящика», где это было сделано почти одинаково. Копия — журнал записей целиком
//! ([`kit_core::backup::journal`]) в файле, зашифрованном паролем копий. У приложения своё: формат копии, что в ней
//! посчитать и где лежит общая запись «когда была последняя копия» ([`Settings`]).
//!
//! Телефон копии не делает: после обмена его записи попадают в копии компьютера, а новый телефон получает всё
//! обратно от компьютера, из облака или из файла копии.
//!
//! Автокопия делается и пока приложение заблокировано PIN-кодом: она зашифрована паролем копий, а на экран ничего
//! не выходит. Пароль копий и пароль облака на компьютере — один; смена пароля перешифровывает и ключ облака.
//!
//! Подключение: приложение кладёт в состояние [`Copies`] (`app.manage(Copies::new(…))`), убирает брошенные загрузки
//! [`clean_uploads`], запускает автокопии [`start`] и объявляет команды экрана макросом
//! [`backup_commands!`](crate::backup_commands) — их имена одинаковы у всех приложений (`backup_status`, …).

use crate::cloud::unlocked;
use crate::{err, Res};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use kit_core::backup::journal::{self, Checked, Counts};
use kit_core::backup::{self, BackupKey, Format, Made, MadeBy, Reader};
use kit_core::cloud::{self as kc, CloudStore};
use kit_core::lan::Device;
use kit_core::AppNames;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// Ключ копий на устройстве (Argon2id от пароля копий; не обменивается). Его же знает облако:
/// [`crate::cloud::Settings::backup_key`].
pub const META_KEY: &str = "backup.key";
/// На устройстве: папка, как часто, последняя копия, почему не получилась автокопия.
const META_DIR: &str = "backup.dir";
const META_EVERY: &str = "backup.every";
const META_LOCAL: &str = "backup.local";
const META_ERROR: &str = "backup.error";

/// Файл копии при загрузке для восстановления — не больше 4 ГБ.
const MAX_UPLOAD: u64 = 4 << 30;
/// Копии делает компьютер.
const DESKTOP: bool = !cfg!(any(target_os = "android", target_os = "ios"));

/// Чем копии приложения отличаются от копий других приложений.
pub struct Settings<J> {
    /// Формат файла: метка, расширение, название.
    pub backup: &'static Format,
    /// Формат облака: на компьютере оно зашифровано паролем копий. `None` — облака у приложения нет.
    pub cloud: Option<&'static kc::Format>,
    /// Версия приложения и имя этого устройства — в сведения о копии.
    pub version: &'static str,
    pub device: String,
    /// Что посчитать: «строк 1240», «ящиков 3». Пока всё по нулям, автокопия не делается.
    pub counts: fn(&J) -> Counts,
    /// Общая запись «когда и где была последняя копия» («секунды|устройство»): её видят все устройства.
    pub last: fn(&J) -> Option<String>,
    pub set_last: fn(&mut J, &str) -> kit_core::Result<()>,
}

/// Копии в приложении: настройки и база.
pub struct Copies<J> {
    cfg: Settings<J>,
    store: Arc<Mutex<J>>,
    running: AtomicBool,
    /// Записи из копии легли в базу: приложение обновляет то, что держит в памяти.
    restored: Box<dyn Fn() + Send + Sync>,
}

impl<J: CloudStore + Device> Copies<J> {
    pub fn new(cfg: Settings<J>, store: Arc<Mutex<J>>, restored: impl Fn() + Send + Sync + 'static) -> Copies<J> {
        Copies { cfg, store, running: AtomicBool::new(false), restored: Box::new(restored) }
    }

    fn st(&self) -> MutexGuard<'_, J> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn names(&self) -> AppNames {
        self.cfg.backup.names
    }

    fn only_desktop(&self) -> Res<()> {
        if DESKTOP {
            Ok(())
        } else {
            Err(format!("Копии делает «{}» на компьютере", self.names().name))
        }
    }
}

/// Сбрасывает «копия делается», что бы ни случилось.
struct Running<'a>(&'a AtomicBool);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn copies<R: Runtime, J: CloudStore + Device>(app: &AppHandle<R>) -> tauri::State<'_, Copies<J>> {
    app.state::<Copies<J>>()
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn meta<J: Device>(st: &J, k: &str) -> Option<String> {
    st.local(k).filter(|v| !v.is_empty())
}

/// Последняя копия этого компьютера.
#[derive(Clone, Serialize, Deserialize)]
pub struct Last {
    /// Когда: секунды Unix.
    pub at: i64,
    pub path: String,
    pub auto: bool,
    pub bytes: u64,
    pub events: u64,
}

#[derive(Serialize)]
pub struct Status {
    /// Копии делает это устройство (компьютер).
    desktop: bool,
    password: bool,
    dir: String,
    /// Папку выбрали (а не папка по умолчанию).
    chosen: bool,
    /// day, week или off.
    every: String,
    /// Сколько автокопий хранится.
    keep: usize,
    last: Option<Last>,
    /// Последняя копия с любого устройства: «секунды|устройство».
    shared: Option<String>,
    /// Почему не получилась последняя автокопия.
    error: Option<String>,
    running: bool,
    /// Подключено облако: оно зашифровано тем же паролем.
    cloud: bool,
}

fn every<J: Device>(st: &J) -> &'static str {
    match meta(st, META_EVERY).as_deref() {
        Some("week") => "week",
        Some("off") => "off",
        _ => "day",
    }
}

fn keep(every: &str) -> usize {
    if every == "week" {
        8
    } else {
        14
    }
}

/// Папка по умолчанию: «Документы/Ящик — копии».
fn default_dir<R: Runtime>(app: &AppHandle<R>, names: AppNames) -> PathBuf {
    app.path().document_dir().or_else(|_| app.path().home_dir().map(|h| h.join("Documents"))).unwrap_or_else(|_| PathBuf::from(".")).join(format!("{} — копии", names.name))
}

fn dir_of<R: Runtime, J: Device>(app: &AppHandle<R>, names: AppNames, st: &J) -> (PathBuf, bool) {
    match meta(st, META_DIR) {
        Some(d) => (PathBuf::from(d), true),
        None => (default_dir(app, names), false),
    }
}

fn status_of<R: Runtime, J: CloudStore + Device>(app: &AppHandle<R>, c: &Copies<J>, st: &J) -> Status {
    let (dir, chosen) = dir_of(app, c.names(), st);
    let every = every(st);
    Status {
        desktop: DESKTOP,
        password: meta(st, META_KEY).is_some(),
        dir: dir.display().to_string(),
        chosen,
        keep: keep(every),
        every: every.into(),
        last: last_of(st),
        shared: (c.cfg.last)(st),
        error: meta(st, META_ERROR),
        running: c.running.load(Ordering::SeqCst),
        cloud: crate::cloud::key_meta(st).is_some(),
    }
}

fn last_of<J: Device>(st: &J) -> Option<Last> {
    meta(st, META_LOCAL).and_then(|s| serde_json::from_str(&s).ok())
}

/// Копии для экрана.
pub fn status<R: Runtime, J: CloudStore + Device>(app: &AppHandle<R>) -> Res<Status> {
    unlocked(app)?;
    let c = copies::<R, J>(app);
    let st = c.st();
    Ok(status_of(app, &c, &st))
}

/// Пароль копий: из него считается ключ копий (около секунды) и хранится в базе. Прежние копии открываются прежним
/// паролем. Облако зашифровано тем же паролем: его ключ перешифровывается и уходит туда при обмене.
pub async fn password<R: Runtime, J: CloudStore + Device>(app: AppHandle<R>, password: String) -> Res<Status> {
    unlocked(&app)?;
    copies::<R, J>(&app).only_desktop()?;
    let mut bytes = password.into_bytes();
    tauri::async_runtime::spawn_blocking(move || {
        let c = copies::<R, J>(&app);
        let cloud_key = crate::cloud::key_meta(&*c.st());
        let made = std::str::from_utf8(&bytes).map_err(err).and_then(|p| {
            // Новый пароль — не из самых простых: им шифруются и копии, и облако.
            backup::check_new_password(c.cfg.backup, p).map_err(err)?;
            let key = BackupKey::new(p).map_err(err)?;
            let cloud_file = match (c.cfg.cloud, cloud_key.as_deref()) {
                (Some(fmt), Some(ck)) => Some(crate::cloud::rewrap(fmt, ck, p)?),
                _ => None,
            };
            Ok((key, cloud_file))
        });
        bytes.fill(0);
        std::hint::black_box(&bytes);
        let (key, cloud_file) = made?;
        let st = c.st();
        st.set_local(META_KEY, &key.to_meta()).map_err(err)?;
        if let Some(kf) = cloud_file {
            crate::cloud::save_keyfile(&*st, &kf)?;
        }
        Ok(status_of(&app, &c, &st))
    })
    .await
    .map_err(err)?
}

/// Как часто делать автокопию: `day`, `week` или `off`.
pub fn set_every<R: Runtime, J: CloudStore + Device>(app: &AppHandle<R>, every: String) -> Res<Status> {
    unlocked(app)?;
    if !["day", "week", "off"].contains(&every.as_str()) {
        return Err("Как часто: каждый день, раз в неделю или выключено".into());
    }
    let c = copies::<R, J>(app);
    let st = c.st();
    st.set_local(META_EVERY, &every).map_err(err)?;
    Ok(status_of(app, &c, &st))
}

/// В папку можно писать: создаём её и пробуем записать и удалить маленький файл.
fn check_writable(dir: &Path, names: AppNames) -> Res<()> {
    let bad = |e: std::io::Error| format!("В папку «{}» не записать: {e}", dir.display());
    std::fs::create_dir_all(dir).map_err(bad)?;
    let probe = dir.join(format!(".{}-probe", names.id));
    std::fs::write(&probe, b"ok").map_err(bad)?;
    std::fs::remove_file(&probe).map_err(bad)
}

/// Папка копий: путь или `None` — папка по умолчанию.
pub fn set_dir<R: Runtime, J: CloudStore + Device>(app: &AppHandle<R>, path: Option<String>) -> Res<Status> {
    unlocked(app)?;
    let c = copies::<R, J>(app);
    let text = match path.filter(|p| !p.trim().is_empty()) {
        Some(p) => {
            let dir = PathBuf::from(p.trim());
            if !dir.is_absolute() {
                return Err("Нужен полный путь к папке".into());
            }
            check_writable(&dir, c.names())?;
            dir.display().to_string()
        }
        None => String::new(),
    };
    let st = c.st();
    st.set_local(META_DIR, &text).map_err(err)?;
    Ok(status_of(app, &c, &st))
}

/// Папка копий в окне системы.
pub async fn pick_dir<R: Runtime, J: CloudStore + Device>(app: AppHandle<R>) -> Res<Status> {
    unlocked(&app)?;
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        use tauri_plugin_dialog::DialogExt;
        let current = {
            let c = copies::<R, J>(&app);
            let st = c.st();
            dir_of(&app, c.names(), &*st).0
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let mut dialog = app.dialog().file().set_title("Папка для резервных копий").set_can_create_directories(true);
        if current.is_dir() {
            dialog = dialog.set_directory(&current);
        }
        dialog.pick_folder(move |p| {
            let _ = tx.send(p);
        });
        let picked = tauri::async_runtime::spawn_blocking(move || rx.recv().ok().flatten()).await.map_err(err)?;
        if let Some(p) = picked {
            let dir = p.into_path().map_err(err)?;
            let c = copies::<R, J>(&app);
            check_writable(&dir, c.names())?;
            c.st().set_local(META_DIR, &dir.display().to_string()).map_err(err)?;
        }
    }
    status::<R, J>(&app)
}

/// Копия сейчас, в папку копий.
pub async fn make_now<R: Runtime, J: CloudStore + Device>(app: AppHandle<R>) -> Res<Last> {
    unlocked(&app)?;
    tauri::async_runtime::spawn_blocking(move || make::<R, J>(&app, false)).await.map_err(err)?
}

/// «2026-11-29 1830» — время в поясе `zone`.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn stamp_in<Z: chrono::TimeZone>(zone: &Z, at: i64) -> String
where
    Z::Offset: std::fmt::Display,
{
    zone.timestamp_opt(at, 0).single().map_or_else(|| at.to_string(), |t| t.format("%Y-%m-%d %H%M").to_string())
}

/// «2026-11-29 1830» по местному времени компьютера.
fn stamp(at: i64) -> String {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    return stamp_in(&chrono::Local, at);
    #[cfg(any(target_os = "android", target_os = "ios"))]
    return at.to_string();
}

/// Имя без повторов: «… (2).yashik».
fn unique(dir: &Path, base: &str, ext: &str) -> PathBuf {
    let mut path = dir.join(format!("{base}.{ext}"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{base} ({n}).{ext}"));
        n += 1;
    }
    path
}

/// Начало имени автокопии: по нему [`prune`] узнаёт свои файлы.
fn auto_name(names: AppNames) -> String {
    format!("{} автокопия ", names.name)
}

/// Делает копию: снимок записей — под замком базы, файл пишется уже без него. Пишется во временный файл, читается
/// обратно целиком и только потом получает своё имя.
fn make<R: Runtime, J: CloudStore + Device>(app: &AppHandle<R>, auto: bool) -> Res<Last> {
    let c = copies::<R, J>(app);
    c.only_desktop()?;
    if c.running.swap(true, Ordering::SeqCst) {
        return Err("Копия уже делается — подождите немного".into());
    }
    let _running = Running(&c.running);
    let (fmt, names, at) = (c.cfg.backup, c.names(), now());
    let (key, dir, snap) = {
        let st = c.st();
        let key = meta(&*st, META_KEY).ok_or_else(|| "Сначала задайте пароль копий".to_string())?;
        let by = MadeBy { app: c.cfg.version.into(), created: at, device: c.cfg.device.clone(), device_id: st.device() };
        (BackupKey::from_meta(&key).map_err(err)?, dir_of(app, names, &*st).0, journal::snapshot(&*st, &by, (c.cfg.counts)(&st)).map_err(err)?)
    };
    check_writable(&dir, names)?;
    let base = if auto { format!("{}{}", auto_name(names), stamp(at)) } else { format!("{} копия {}", names.name, stamp(at)) };
    let path = unique(&dir, &base, fmt.ext);
    let tmp = path.with_file_name(format!("{}.tmp", path.file_name().and_then(|n| n.to_str()).unwrap_or("копия")));
    let written = (|| -> Res<Made> {
        let file = File::create(&tmp).map_err(err)?;
        let (made, out) = journal::write(fmt, &snap, &key, BufWriter::with_capacity(1 << 20, file), |id| c.st().blob(id)).map_err(err)?;
        out.into_inner().map_err(|e| err(e.error()))?.sync_all().map_err(err)?;
        // Проверка: копия читается целиком сохранённым ключом и сходится по числу записей.
        let r = Reader::<_, Counts>::open_with_key(fmt, BufReader::new(File::open(&tmp).map_err(err)?), &key).map_err(err)?;
        let checked = journal::verify::<J, _>(r, "", |_| Ok(false)).map_err(err)?;
        if (checked.events, checked.blobs) != (made.events, made.blobs) {
            return Err("копия не сошлась при проверке".into());
        }
        std::fs::rename(&tmp, &path).map_err(err)?;
        Ok(made)
    })();
    let made = written.map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Копия не сделана: {e}")
    })?;
    let last = Last { at, path: path.display().to_string(), auto, bytes: made.bytes, events: made.events };
    let kept = {
        let mut st = c.st();
        st.set_local(META_LOCAL, &serde_json::to_string(&last).map_err(err)?).map_err(err)?;
        st.set_local(META_ERROR, "").map_err(err)?;
        // Когда и где была копия — общая запись: её увидит и телефон.
        (c.cfg.set_last)(&mut st, &format!("{at}|{}", c.cfg.device)).map_err(err)?;
        keep(every(&*st))
    };
    if auto {
        prune(&dir, fmt, kept);
    }
    let _ = app.emit("backup", ());
    Ok(last)
}

/// Оставляет последние автокопии. Трогает только свои файлы: по имени и по началу файла.
fn prune(dir: &Path, fmt: &Format, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let (start, end) = (auto_name(fmt.names), format!(".{}", fmt.ext));
    let mut autos: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.starts_with(&start) && name.ends_with(&end) && backup::is_backup(fmt, p)
        })
        .collect();
    // Имена со временем «ГГГГ-ММ-ДД ЧЧММ» сортируются по времени.
    autos.sort();
    while autos.len() > keep {
        let _ = std::fs::remove_file(autos.remove(0));
    }
}

/// Пора делать автокопию: задан пароль, есть что копировать, прошло больше суток (или недели) с прошлой копии.
fn due<J: CloudStore + Device>(c: &Copies<J>, st: &J, now: i64) -> bool {
    let hours = match every(st) {
        "day" => 20,
        "week" => 6 * 24 + 12,
        _ => return false,
    };
    if meta(st, META_KEY).is_none() || (c.cfg.counts)(st).is_empty() {
        return false;
    }
    now - last_of(st).map_or(0, |l| l.at) >= hours * 3600
}

/// Автокопии на компьютере: через полминуты после запуска и потом каждые четверть часа проверяем, не пора ли.
pub fn start<R: Runtime, J: CloudStore + Device>(app: AppHandle<R>) {
    if !DESKTOP {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(30));
        loop {
            let c = copies::<R, J>(&app);
            let is_due = due(&c, &c.st(), now());
            if is_due {
                if let Err(e) = make::<R, J>(&app, true) {
                    let _ = c.st().set_local(META_ERROR, &e);
                    let _ = app.emit("backup", ());
                }
            }
            std::thread::sleep(Duration::from_secs(15 * 60));
        }
    });
}

// ——— Восстановление ———

fn uploads<R: Runtime>(app: &AppHandle<R>) -> Res<PathBuf> {
    Ok(app.path().app_data_dir().map_err(err)?.join("restore"))
}

/// Загрузки, брошенные на полпути, убираем при запуске. `dir` — папка данных приложения.
pub fn clean_uploads(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir.join("restore"));
}

fn upload_path<R: Runtime>(app: &AppHandle<R>, id: &str) -> Res<PathBuf> {
    if id.len() != 16 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("неверный номер загрузки".into());
    }
    Ok(uploads(app)?.join(format!("{id}.part")))
}

#[derive(Serialize)]
pub struct Upload {
    id: String,
    size: u64,
}

const NOT_BYTES: &str = "ожидались байты файла";
const BROKEN_CHUNK: &str = "Кусок файла пришёл повреждённым — выберите файл снова";

/// Кусок файла из запроса. С компьютера он приходит байтами как есть. На Android Tauri передаёт с экрана только
/// JSON, поэтому там кусок едет строкой base64 в поле `data`; массив чисел (так Tauri на Android сам перекладывает
/// `Uint8Array`) тоже принимаем.
fn chunk(body: &tauri::ipc::InvokeBody) -> Res<Cow<'_, [u8]>> {
    use serde_json::Value;
    use tauri::ipc::InvokeBody;
    match body {
        InvokeBody::Raw(data) => Ok(Cow::Borrowed(data)),
        InvokeBody::Json(Value::Object(fields)) => match fields.get("data") {
            Some(Value::String(b64)) => B64.decode(b64).map(Cow::Owned).map_err(|_| BROKEN_CHUNK.into()),
            _ => Err(NOT_BYTES.into()),
        },
        InvokeBody::Json(Value::Array(items)) => {
            items.iter().map(|n| n.as_u64().and_then(|n| u8::try_from(n).ok())).collect::<Option<Vec<u8>>>().map(Cow::Owned).ok_or_else(|| BROKEN_CHUNK.into())
        }
        InvokeBody::Json(_) => Err(NOT_BYTES.into()),
    }
}

/// Файл копии приходит с экрана кусками (на телефоне его иначе не прочитать): заголовки `x-upload` (номер или `new`)
/// и `x-offset`.
pub fn upload<R: Runtime, J: CloudStore + Device>(app: &AppHandle<R>, request: &tauri::ipc::Request<'_>) -> Res<Upload> {
    unlocked(app)?;
    let data = chunk(request.body())?;
    let head = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string).ok_or_else(|| format!("нет заголовка {name}"));
    let offset: u64 = head("x-offset")?.parse().map_err(|_| "неверное смещение".to_string())?;
    let given = head("x-upload")?;
    let id = if given == "new" { backup::random::<8>().map_err(err)?.iter().map(|b| format!("{b:02x}")).collect() } else { given };
    let path = upload_path(app, &id)?;
    std::fs::create_dir_all(uploads(app)?).map_err(err)?;
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if offset != size {
        return Err("Файл пришёл не по порядку — выберите его снова".into());
    }
    if size + data.len() as u64 > MAX_UPLOAD {
        let _ = std::fs::remove_file(&path);
        return Err(format!("Файл слишком большой для копии «{}»", copies::<R, J>(app).names().name_gen));
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path).map_err(err)?;
    f.write_all(&data).map_err(err)?;
    Ok(Upload { id, size: size + data.len() as u64 })
}

fn open_file<R: Runtime, J: CloudStore + Device>(app: &AppHandle<R>, path: &Path, password: &str) -> Res<Reader<BufReader<File>, Counts>> {
    let file = File::open(path).map_err(|_| "Файл копии не загружен — выберите его снова".to_string())?;
    Reader::open(copies::<R, J>(app).cfg.backup, BufReader::new(file), password).map_err(err)
}

/// Проверка копии целиком; события этого же устройства сверяются с базой.
fn check_file<R: Runtime, J: CloudStore + Device>(app: &AppHandle<R>, path: &Path, password: &str) -> Res<Checked> {
    let c = copies::<R, J>(app);
    let device = c.st().device();
    let checked = journal::verify::<J, _>(open_file::<R, J>(app, path, password)?, &device, |ev| c.st().differs(ev)).map_err(err)?;
    if checked.conflicts > 0 {
        return Err(format!(
            "Копия сделана на этом же устройстве до того, как его база началась заново, и записи в ней расходятся с нынешними. Восстановите её на чистой установке «{}»: удалите данные приложения или поставьте его на другое устройство",
            c.names().name_gen
        ));
    }
    Ok(checked)
}

/// Что в копии — для экрана.
#[derive(Serialize)]
pub struct Info {
    created: i64,
    device: String,
    app: String,
    /// Счётчики приложения из копии: имя — сколько.
    counts: BTreeMap<String, u64>,
    events: u64,
    blobs: u64,
    bytes: u64,
}

/// Проверяет пароль и файл целиком, базу не меняет.
pub async fn inspect<R: Runtime, J: CloudStore + Device>(app: AppHandle<R>, id: String, password: String) -> Res<Info> {
    unlocked(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let path = upload_path(&app, &id)?;
        let bytes = std::fs::metadata(&path).map_err(|_| "Файл копии не загружен — выберите его снова".to_string())?.len();
        let c = check_file::<R, J>(&app, &path, &password)?;
        let m = c.manifest;
        Ok(Info { created: m.created, device: m.device, app: m.app, counts: m.counts.0, events: c.events, blobs: c.blobs, bytes })
    })
    .await
    .map_err(err)?
}

#[derive(Serialize)]
pub struct Added {
    events: u64,
    blobs: u64,
    /// На сколько выросли счётчики приложения.
    counts: BTreeMap<String, u64>,
}

/// Добавляет копию к записям: сначала проверяет файл целиком, потом применяет — как обмен: повторы пропускаются,
/// более позднее изменение побеждает.
pub async fn restore<R: Runtime, J: CloudStore + Device>(app: AppHandle<R>, id: String, password: String) -> Res<Added> {
    unlocked(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let path = upload_path(&app, &id)?;
        check_file::<R, J>(&app, &path, &password)?;
        let r = open_file::<R, J>(&app, &path, &password)?;
        let c = copies::<R, J>(&app);
        let (added, before, after) = {
            let mut st = c.st();
            let before = (c.cfg.counts)(&st).0;
            let added = journal::restore(r, &mut *st).map_err(err)?;
            (added, before, (c.cfg.counts)(&st).0)
        };
        let _ = std::fs::remove_file(&path);
        (c.restored)();
        let counts = after.into_iter().map(|(k, n)| (k.clone(), n.saturating_sub(before.get(&k).copied().unwrap_or(0)))).collect();
        Ok(Added { events: added.events, blobs: added.blobs, counts })
    })
    .await
    .map_err(err)?
}

/// Загрузка не нужна: выбрали другой файл или передумали.
pub fn discard<R: Runtime>(app: &AppHandle<R>, id: &str) -> Res<()> {
    let _ = std::fs::remove_file(upload_path(app, id)?);
    Ok(())
}

/// Команды экрана «Резервная копия» — в самом приложении: команды Tauri не бывают обобщёнными. `$store` — база
/// приложения (та же, что в [`Copies`]).
#[macro_export]
macro_rules! backup_commands {
    ($store:ty) => {
        #[::tauri::command]
        pub fn backup_status(app: ::tauri::AppHandle) -> $crate::Res<$crate::backup::Status> {
            $crate::backup::status::<_, $store>(&app)
        }

        #[::tauri::command]
        pub async fn backup_password(app: ::tauri::AppHandle, password: String) -> $crate::Res<$crate::backup::Status> {
            $crate::backup::password::<_, $store>(app, password).await
        }

        #[::tauri::command]
        pub fn backup_every(app: ::tauri::AppHandle, every: String) -> $crate::Res<$crate::backup::Status> {
            $crate::backup::set_every::<_, $store>(&app, every)
        }

        /// Папка копий: путь или `None` — папка по умолчанию.
        #[::tauri::command]
        pub fn backup_dir(app: ::tauri::AppHandle, path: Option<String>) -> $crate::Res<$crate::backup::Status> {
            $crate::backup::set_dir::<_, $store>(&app, path)
        }

        #[::tauri::command]
        pub async fn backup_pick_dir(app: ::tauri::AppHandle) -> $crate::Res<$crate::backup::Status> {
            $crate::backup::pick_dir::<_, $store>(app).await
        }

        #[::tauri::command]
        pub async fn backup_now(app: ::tauri::AppHandle) -> $crate::Res<$crate::backup::Last> {
            $crate::backup::make_now::<_, $store>(app).await
        }

        #[::tauri::command]
        pub fn backup_upload(app: ::tauri::AppHandle, request: ::tauri::ipc::Request<'_>) -> $crate::Res<$crate::backup::Upload> {
            $crate::backup::upload::<_, $store>(&app, &request)
        }

        #[::tauri::command]
        pub async fn backup_inspect(app: ::tauri::AppHandle, id: String, password: String) -> $crate::Res<$crate::backup::Info> {
            $crate::backup::inspect::<_, $store>(app, id, password).await
        }

        #[::tauri::command]
        pub async fn backup_restore(app: ::tauri::AppHandle, id: String, password: String) -> $crate::Res<$crate::backup::Added> {
            $crate::backup::restore::<_, $store>(app, id, password).await
        }

        #[::tauri::command]
        pub fn backup_discard(app: ::tauri::AppHandle, id: String) -> $crate::Res<()> {
            $crate::backup::discard(&app, &id)
        }
    };
}

#[cfg(all(test, not(windows)))]
mod tests;
