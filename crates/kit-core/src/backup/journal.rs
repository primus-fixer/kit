//! Копия журнала приложения целиком — то, что у приложений на kit одинаково: все события и вложения, проверка
//! только что записанного файла и восстановление «как обмен» (повторы пропускаются, при споре побеждает более
//! позднее). Что считать и что говорить на экране, решает приложение; свои записи копии (у «Полки» — файлы книг)
//! остаются в нём.
//!
//! Работает с любой базой, которая умеет обмен и облако ([`CloudStore`]): с записями kit (`kit_core::store`)
//! и со своим журналом приложения.

use super::{BackupKey, Format, Item, Made, MadeBy, Manifest, Reader, Writer};
use crate::cloud::CloudStore;
use crate::error::Result;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::io::{Read, Write};

/// Счётчики приложения в сведениях о копии: «ящиков 3», «строк 1240». В файле лежат рядом с общими полями —
/// так же, как их писали сами приложения, поэтому прежние копии показывают свои числа.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts(pub BTreeMap<String, u64>);

impl Counts {
    pub fn of<const N: usize>(list: [(&str, u64); N]) -> Counts {
        Counts(list.into_iter().map(|(k, n)| (k.to_string(), n)).collect())
    }

    /// Ничего нет — копировать ещё нечего.
    pub fn is_empty(&self) -> bool {
        self.0.values().all(|n| *n == 0)
    }
}

impl Serialize for Counts {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Counts {
    /// Берёт из сведений о копии только числа: остальные незнакомые поля — в `Manifest::extra`.
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Counts, D::Error> {
        let all = serde_json::Map::<String, serde_json::Value>::deserialize(d)?;
        Ok(Counts(all.into_iter().filter_map(|(k, v)| v.as_u64().map(|n| (k, n))).collect()))
    }
}

/// Что войдёт в копию. Снимается под замком базы, а файл пишется уже без него ([`write`]): экраны и обмен не ждут.
pub struct Snapshot<E> {
    pub manifest: Manifest<Counts>,
    pub events: Vec<E>,
    /// Номера вложений: сами они читаются из базы по одному, пока пишется файл.
    pub blobs: Vec<String>,
}

/// Снимок базы для копии.
pub fn snapshot<J: CloudStore>(st: &J, by: &MadeBy, counts: Counts) -> Result<Snapshot<J::Event>> {
    let events = st.events_missing(&Default::default())?;
    let blobs = st.present_blobs()?;
    Ok(Snapshot { manifest: Manifest::new(by, events.len() as u64, blobs.len() as u64, counts), events, blobs })
}

/// Пишет копию из снимка; `blob` отдаёт вложение по номеру (нет — пропускается). Возвращает, что записано, и сам
/// поток: его остаётся сбросить на диск.
pub fn write<E: Serialize, W: Write>(fmt: &Format, snap: &Snapshot<E>, key: &BackupKey, out: W, mut blob: impl FnMut(&str) -> Result<Option<(String, Vec<u8>)>>) -> Result<(Made, W)> {
    let mut w = Writer::new(fmt, out, key, &snap.manifest)?;
    w.events(&snap.events)?;
    for id in &snap.blobs {
        if let Some((mime, data)) = blob(id)? {
            w.blob(id, &mime, &data)?;
        }
    }
    w.finish()
}

/// Итог проверки: копия прочитана целиком.
#[derive(Clone, Debug, Serialize)]
pub struct Checked {
    pub manifest: Manifest<Counts>,
    pub events: u64,
    pub blobs: u64,
    /// События этого же устройства, которые расходятся с базой: его база была начата заново под тем же номером.
    pub conflicts: u64,
}

/// Читает копию целиком, ничего не меняя. `differs` получает события устройства `device` и говорит, расходятся ли
/// они с базой.
pub fn verify<J: CloudStore, R: Read>(mut r: Reader<R, Counts>, device: &str, mut differs: impl FnMut(&J::Event) -> Result<bool>) -> Result<Checked> {
    let mut conflicts = 0;
    while let Some(item) = r.next_item::<J::Event>()? {
        let Item::Events(events) = item else { continue };
        for ev in events.iter().filter(|e| J::origin(e).0 == device) {
            if differs(ev)? {
                conflicts += 1;
            }
        }
    }
    Ok(Checked { manifest: r.manifest.clone(), events: r.events, blobs: r.blobs, conflicts })
}

/// Сколько добавилось при восстановлении.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Restored {
    pub events: u64,
    pub blobs: u64,
}

/// Добавляет копию к базе: события — как при обмене, вложения — если их нет. Копию нужно сначала проверить целиком
/// ([`verify`]): здесь записи применяются по мере чтения.
pub fn restore<J: CloudStore, R: Read>(mut r: Reader<R, Counts>, st: &mut J) -> Result<Restored> {
    let mut out = Restored::default();
    while let Some(item) = r.next_item::<J::Event>()? {
        match item {
            Item::Events(events) => out.events += st.apply_remote(&events)? as u64,
            Item::Blob { id, mime, data } => {
                if st.blob(&id)?.is_none() {
                    st.put_blob_checked(&id, &mime, &data)?;
                    out.blobs += 1;
                }
            }
            Item::Custom { .. } => {}
        }
    }
    Ok(out)
}

#[cfg(all(test, feature = "store"))]
mod tests {
    use super::*;
    use crate::backup::Kdf;
    use crate::store::{Blobs, Store};
    use crate::AppNames;
    use serde_json::json;
    use std::io::Cursor;
    use std::path::{Path, PathBuf};

    const FAST: Kdf = Kdf { m_kib: 8 * 1024, t: 1, p: 1 };
    const FMT: Format = Format {
        magic: b"PRIMERBK",
        ext: "primer",
        names: AppNames { id: "primer", name: "Пример", name_acc: "Пример", name_gen: "Примера", feminine: false },
        common: &["primer", "пример"],
        records: &[],
    };

    fn any(_mime: &str, _data: &[u8]) -> bool {
        true
    }
    static BLOBS: Blobs = Blobs { max: 1024, check: any, refs: &["$.photo"] };

    struct Tmp(PathBuf);
    impl Tmp {
        fn new() -> Tmp {
            let hex: String = crate::backup::random::<8>().unwrap().iter().map(|x| format!("{x:02x}")).collect();
            let d = std::env::temp_dir().join(format!("kit-copy-{hex}"));
            std::fs::create_dir_all(&d).unwrap();
            Tmp(d)
        }
        fn store(&self, name: &str, device: &str) -> Store {
            Store::open(&self.0.join(name), &[5u8; 32], device, &BLOBS).unwrap_or_else(|_| panic!("база {name} не открылась"))
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn by() -> MadeBy {
        MadeBy { app: "0.1.0".into(), created: 1_798_100_000, device: "Ноутбук".into(), device_id: "dev-a".into() }
    }

    fn copy_of(st: &Store, key: &BackupKey, counts: Counts) -> (Made, Vec<u8>) {
        write(&FMT, &snapshot(st, &by(), counts).unwrap(), key, Vec::new(), |id| st.blob(id)).unwrap()
    }

    #[test]
    fn records_and_blobs_come_back_on_a_new_device() {
        let dir = Tmp::new();
        let mut src = dir.store("a.db", "dev-a");
        let photo = src.put_blob("image/png", b"picture").unwrap();
        src.put("item", "1", &json!({ "text": "сдать отчёт", "photo": photo })).unwrap();
        src.put("item", "2", &json!({ "text": "лишнее" })).unwrap();
        src.delete("item", "2").unwrap();
        let key = BackupKey::new_with("страница на даче", FAST).unwrap();
        let (made, file) = copy_of(&src, &key, Counts::of([("lines", 1)]));
        assert_eq!((made.events, made.blobs, made.bytes as usize), (3, 1, file.len()));

        let open = || Reader::<_, Counts>::open_with_key(&FMT, Cursor::new(&file), &key).unwrap();
        let checked = verify::<Store, _>(open(), "dev-b", |_| Ok(false)).unwrap();
        assert_eq!((checked.events, checked.blobs, checked.conflicts), (3, 1, 0));
        assert_eq!(checked.manifest.counts.0.get("lines"), Some(&1));

        let mut dst = dir.store("b.db", "dev-b");
        assert_eq!(restore(open(), &mut dst).unwrap(), Restored { events: 3, blobs: 1 });
        assert_eq!(dst.get::<serde_json::Value>("item", "1").unwrap().unwrap()["text"], "сдать отчёт");
        assert_eq!(dst.get::<serde_json::Value>("item", "2").unwrap(), None);
        assert_eq!(dst.blob(&photo).unwrap().unwrap().1, b"picture");
        // Второй раз добавлять нечего.
        assert_eq!(restore(open(), &mut dst).unwrap(), Restored::default());
    }

    #[test]
    fn a_later_change_survives_an_old_copy() {
        let dir = Tmp::new();
        let mut st = dir.store("a.db", "dev-a");
        st.put("item", "1", &json!({ "text": "как было" })).unwrap();
        let key = BackupKey::new_with("страница на даче", FAST).unwrap();
        let (_, file) = copy_of(&st, &key, Counts::default());
        st.put("item", "1", &json!({ "text": "как стало" })).unwrap();
        st.put("item", "3", &json!({ "text": "после копии" })).unwrap();
        let r = Reader::<_, Counts>::open_with_key(&FMT, Cursor::new(&file), &key).unwrap();
        assert_eq!(restore(r, &mut st).unwrap().events, 0);
        assert_eq!(st.get::<serde_json::Value>("item", "1").unwrap().unwrap()["text"], "как стало");
        assert!(st.get::<serde_json::Value>("item", "3").unwrap().is_some());
    }

    #[test]
    fn a_copy_of_a_restarted_base_is_spotted() {
        let dir = Tmp::new();
        let mut old = dir.store("old.db", "dev-a");
        old.put("item", "1", &json!({ "text": "прежняя база" })).unwrap();
        let key = BackupKey::new_with("страница на даче", FAST).unwrap();
        let (_, file) = copy_of(&old, &key, Counts::default());
        // Та же база — событие то же самое; начатая заново — под тем же номером другое.
        let mut fresh = dir.store("fresh.db", "dev-a");
        fresh.put("item", "9", &json!({ "text": "новая база" })).unwrap();
        for (st, conflicts) in [(&old, 0), (&fresh, 1)] {
            let r = Reader::<_, Counts>::open_with_key(&FMT, Cursor::new(&file), &key).unwrap();
            assert_eq!(verify::<Store, _>(r, "dev-a", |ev| st.differs(ev)).unwrap().conflicts, conflicts);
        }
    }

    /// Счётчики лежат там же, где их писали сами приложения: прежняя копия показывает свои числа.
    #[test]
    fn counts_of_older_copies_are_read() {
        #[derive(Clone, Serialize, Deserialize)]
        struct Accounts {
            accounts: u64,
        }
        let key = BackupKey::new_with("почта на даче", FAST).unwrap();
        let made = Writer::new(&FMT, Vec::new(), &key, &Manifest::new(&by(), 0, 0, Accounts { accounts: 2 })).unwrap().finish().unwrap().1;
        let r = Reader::<_, Counts>::open_with_key(&FMT, Cursor::new(&made), &key).unwrap();
        assert_eq!(r.manifest.counts, Counts::of([("accounts", 2)]));
        assert_eq!(r.manifest.device, "Ноутбук");
        // И наоборот: новую копию читает версия со своими счётчиками.
        let made = Writer::new(&FMT, Vec::new(), &key, &Manifest::new(&by(), 0, 0, Counts::of([("accounts", 3)]))).unwrap().finish().unwrap().1;
        assert_eq!(Reader::<_, Accounts>::open_with_key(&FMT, Cursor::new(&made), &key).unwrap().manifest.counts.accounts, 3);
        assert!(Counts::of([("lines", 0)]).is_empty() && !Counts::of([("lines", 1)]).is_empty());
    }

    #[test]
    fn is_a_file_of_this_app() {
        let dir = Tmp::new();
        let path: &Path = &dir.0.join("a.primer");
        let key = BackupKey::new_with("страница на даче", FAST).unwrap();
        std::fs::write(path, copy_of(&dir.store("a.db", "dev-a"), &key, Counts::default()).1).unwrap();
        assert!(crate::backup::is_backup(&FMT, path));
    }
}
