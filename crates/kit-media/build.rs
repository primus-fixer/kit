// Команды экрана: напечатать страницу и открыть снимок. Android-часть — в папке android.
const COMMANDS: &[&str] = &["print", "jpeg"];

fn main() {
    tauri_plugin::Builder::new(COMMANDS).android_path("android").build();
}
