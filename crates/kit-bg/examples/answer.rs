//! Библиотека понарошку — для проверки `tests/java.rs`: как её зовёт Java, так на телефоне зовёт Kotlin.

use std::path::Path;

fn answer(dir: &Path, what: &str, args: &str) -> Result<String, String> {
    match what {
        "эхо" => Ok(format!("{} · {args}", dir.display())),
        "ошибка" => Err(format!("не вышло: {args}")),
        _ => panic!("такого не бывает"),
    }
}

tauri_plugin_kit_bg::answer!(answer);
