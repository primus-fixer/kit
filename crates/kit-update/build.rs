// Команды экрана: проверить обновление и поставить его. Android-часть (установка APK) — в папке android.
const COMMANDS: &[&str] = &["current", "check", "install"];

fn main() {
    tauri_plugin::Builder::new(COMMANDS).android_path("android").build();
}
