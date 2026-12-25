// Команды экрана: напечатать страницу и взять снимки. Android-часть — в папке android.
const COMMANDS: &[&str] = &["print", "pick"];

fn main() {
    tauri_plugin::Builder::new(COMMANDS).android_path("android").build();
}
