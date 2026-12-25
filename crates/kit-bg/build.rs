// Команд для экрана нет: где база и как зовут библиотеку, процессу без окна говорит само приложение (Rust).
const COMMANDS: &[&str] = &[];

fn main() {
    tauri_plugin::Builder::new(COMMANDS).android_path("android").build();
}
