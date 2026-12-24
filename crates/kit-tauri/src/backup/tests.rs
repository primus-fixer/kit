use super::*;
use kit_core::store::{Store, NO_BLOBS};
use serde_json::json;
use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime};

const NAMES: AppNames = AppNames { id: "primer", name: "Полка", name_acc: "Полку", name_gen: "Полки", feminine: true };
static FMT: Format = Format { magic: b"PRIMERBK", ext: "primer", names: NAMES, common: &["primer", "полка"], records: &[] };

struct Tmp(PathBuf);

impl Tmp {
    fn new() -> Tmp {
        let hex: String = backup::random::<8>().unwrap().iter().map(|x| format!("{x:02x}")).collect();
        let d = std::env::temp_dir().join(format!("kit-copies-{hex}"));
        std::fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }

    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn lines(st: &Store) -> Counts {
    Counts::of([("lines", st.list::<serde_json::Value>("item").unwrap().len() as u64)])
}

fn app_with(dir: &Path, device: &str) -> tauri::App<MockRuntime> {
    let app = mock_builder().build(mock_context(noop_assets())).unwrap();
    let store = Store::open(&dir.join("primer.db"), &[7u8; 32], device, &NO_BLOBS).unwrap_or_else(|_| panic!("база не открылась"));
    let cfg = Settings {
        backup: &FMT,
        cloud: None,
        version: "0.1.0",
        device: "Ноутбук".into(),
        counts: lines,
        last: |st| st.get::<String>("setting", "backup.last").ok().flatten(),
        set_last: |st, v| st.put("setting", "backup.last", &v),
    };
    app.manage(Copies::new(cfg, Arc::new(Mutex::new(store)), || ()));
    app
}

#[test]
fn a_copy_is_made_checked_and_restored() {
    let (data, copies_dir, other) = (Tmp::new(), Tmp::new(), Tmp::new());
    let app = app_with(&data.0, "dev-a");
    let h = app.handle().clone();
    let c = copies::<_, Store>(&h);
    set_dir::<_, Store>(&h, Some(copies_dir.0.display().to_string())).unwrap();
    assert!(make::<_, Store>(&h, false).err().unwrap().contains("пароль копий"), "без пароля копии нет");

    // Пароль: простой не годится, хороший — запоминается ключом.
    let set = |p: &str| tauri::async_runtime::block_on(password::<_, Store>(h.clone(), p.into()));
    assert!(set("полка12345").err().unwrap().contains("Слишком простой"));
    assert!(set("страница на даче").unwrap().password);

    // Пока записей нет, автокопия не нужна; появились — пора.
    assert!(!due(&c, &c.st(), now()));
    c.st().put("item", "1", &json!({ "text": "сдать отчёт" })).unwrap();
    assert!(due(&c, &c.st(), now()));
    let last = make::<_, Store>(&h, true).unwrap();
    assert!(last.auto && last.path.contains("Полка автокопия "), "{}", last.path);
    assert!(!due(&c, &c.st(), now()) && due(&c, &c.st(), now() + 21 * 3600));
    set_every::<_, Store>(&h, "off".into()).unwrap();
    assert!(!due(&c, &c.st(), now() + 21 * 3600));

    let st = status::<_, Store>(&h).unwrap();
    assert!(st.chosen && !st.running && st.error.is_none() && st.last.is_some());
    assert!(st.shared.unwrap().ends_with("|Ноутбук"), "когда была копия — общая запись");
    assert_eq!(copies_dir.files().len(), 1, "временных файлов не осталось: {:?}", copies_dir.files());

    // Новое устройство: файл открывается паролем и показывает, что внутри; записи добавляются.
    let fresh = app_with(&other.0, "dev-b");
    let f = fresh.handle().clone();
    let path = PathBuf::from(&last.path);
    assert!(check_file::<_, Store>(&f, &path, "не тот пароль").err().unwrap().contains("Пароль не подходит"));
    let checked = check_file::<_, Store>(&f, &path, "страница на даче").unwrap();
    assert_eq!(checked.manifest.counts, Counts::of([("lines", 1)]));
    let to = copies::<_, Store>(&f);
    journal::restore(open_file::<_, Store>(&f, &path, "страница на даче").unwrap(), &mut *to.st()).unwrap();
    assert_eq!(lines(&to.st()), Counts::of([("lines", 1)]));
}

#[test]
fn prune_keeps_the_latest_autocopies_and_nothing_else() {
    let dir = Tmp::new();
    let real = |name: &str| std::fs::write(dir.0.join(name), [FMT.magic.as_slice(), b"rest"].concat()).unwrap();
    for d in 1..=5 {
        real(&format!("Полка автокопия 2026-11-0{d} 1000.primer"));
    }
    real("Полка копия 2026-11-01 0900.primer");
    // Похожее имя, но не копия приложения — не трогаем.
    std::fs::write(dir.0.join("Полка автокопия 2026-10-01 1000.primer"), b"my notes").unwrap();
    std::fs::write(dir.0.join("список.txt"), b"x").unwrap();
    prune(&dir.0, &FMT, 3);
    assert_eq!(
        dir.files(),
        [
            "Полка автокопия 2026-10-01 1000.primer",
            "Полка автокопия 2026-11-03 1000.primer",
            "Полка автокопия 2026-11-04 1000.primer",
            "Полка автокопия 2026-11-05 1000.primer",
            "Полка копия 2026-11-01 0900.primer",
            "список.txt",
        ]
    );
}

#[test]
fn stamps_and_unique_names() {
    // 14.11.2026 13:20 по UTC — это 18:20 в Алматы (UTC+5).
    let almaty = chrono::FixedOffset::east_opt(5 * 3600).unwrap();
    assert_eq!(stamp_in(&almaty, 1_794_662_400), "2026-11-14 1820");
    assert_eq!(stamp_in(&chrono::Utc, 1_794_662_400), "2026-11-14 1320");
    let dir = Tmp::new();
    let a = unique(&dir.0, "Полка копия 2026-11-14 1820", "primer");
    std::fs::write(&a, b"x").unwrap();
    assert!(unique(&dir.0, "Полка копия 2026-11-14 1820", "primer").to_string_lossy().ends_with("Полка копия 2026-11-14 1820 (2).primer"));
}

#[test]
fn a_chunk_comes_as_bytes_or_as_json() {
    use tauri::ipc::InvokeBody;
    assert_eq!(chunk(&InvokeBody::Raw(vec![1, 2, 255])).unwrap().as_ref(), [1, 2, 255]);
    assert_eq!(chunk(&InvokeBody::Json(json!({ "data": "AQL/" }))).unwrap().as_ref(), [1, 2, 255]);
    assert_eq!(chunk(&InvokeBody::Json(json!([1, 2, 255]))).unwrap().as_ref(), [1, 2, 255]);
    for bad in [json!({ "data": "не base64" }), json!([1, 256]), json!({}), json!("строка")] {
        assert!(chunk(&InvokeBody::Json(bad)).is_err());
    }
}

#[test]
fn upload_numbers_are_checked() {
    let dir = Tmp::new();
    let app = app_with(&dir.0, "dev-a");
    assert!(upload_path(app.handle(), "0123456789abcdef").is_ok());
    for bad in ["", "../../etc/passwd", "0123456789abcde", "0123456789abcdeg"] {
        assert!(upload_path(app.handle(), bad).is_err(), "{bad}");
    }
}
