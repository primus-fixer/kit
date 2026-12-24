//! Резервные копии: пароль копий, папка, автокопии и восстановление из файла — общие, из kit
//! (`kit_tauri::backup`). Своё у «__NAME_GEN__» — формат файла (`__CRATE__::BACKUP`), что посчитать в копии и
//! где лежит общая запись «когда была последняя копия».

use __CRATE__::Store;
use kit_core::backup::journal::Counts;
use std::sync::{Arc, Mutex};
use tauri::AppHandle;

kit_tauri::backup_commands!(Store);

/// Копии в приложении — состояние для `app.manage`.
pub type Copies = kit_tauri::backup::Copies<Store>;

/// Когда и где была последняя копия — общая настройка всех устройств.
const LAST: &str = "backup.last";

/// Что посчитать в копии: пока всё по нулям, автокопия не делается. Слова — на экране (`screens/Backup.tsx`).
fn counts(st: &Store) -> Counts {
    Counts::of([("records", st.event_count().unwrap_or(0))])
}

pub fn copies(store: Arc<Mutex<Store>>, device: String) -> Copies {
    let cfg = kit_tauri::backup::Settings {
        backup: &__CRATE__::BACKUP,
        cloud: Some(&__CRATE__::CLOUD),
        version: crate::APP_VERSION,
        device,
        counts,
        last: |st| st.get::<String>("setting", LAST).ok().flatten(),
        set_last: |st, v| st.put("setting", LAST, &v),
    };
    Copies::new(cfg, store, || ())
}

/// Автокопии на компьютере.
pub fn start(app: AppHandle) {
    kit_tauri::backup::start::<_, Store>(app);
}
