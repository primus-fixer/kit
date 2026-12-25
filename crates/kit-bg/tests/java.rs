//! Настоящая Java загружает библиотеку с `answer!` и зовёт её так же, как `Bg.call` на телефоне: русские слова и смайлики
//! доходят в обе стороны, ошибка и паника становятся исключением, а не падением процесса.

use std::path::PathBuf;
use std::process::Command;

const NATIVE: &str = r#"
package io.github.primusfixer.kit.bg;

public class Native {
    static native String call(Object context, String dir, String what, String args);

    static String ask(String what, String args) {
        try {
            return call(null, "/данные/доска", what, args);
        } catch (IllegalStateException e) {
            return "исключение: " + e.getMessage();
        }
    }

    public static void main(String[] args) throws Exception {
        System.load(args[0]);
        java.io.PrintStream out = new java.io.PrintStream(System.out, true, "UTF-8");
        out.println(ask("эхо", "{\"text\":\"Ёлка 🎄 №5 → завтра\"}"));
        out.println(ask("ошибка", "база занята"));
        out.println(ask("паника", ""));
        out.println(ask("эхо", "и дальше работает"));
    }
}
"#;

#[test]
fn java_gets_answers_and_exceptions() {
    if Command::new("javac").arg("-version").output().is_err() {
        eprintln!("Java нет — проверка пропущена");
        return;
    }
    let built: PathBuf = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().join("examples");
    let library = built.join(format!("{}answer{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX));
    assert!(library.exists(), "нет {}: её собирает cargo test вместе с примерами", library.display());
    let dir = std::env::temp_dir().join(format!("kit-bg-{}", std::process::id()));
    let package = dir.join("io/github/primusfixer/kit/bg");
    std::fs::create_dir_all(&package).unwrap();
    std::fs::write(package.join("Native.java"), NATIVE).unwrap();
    let javac = Command::new("javac").args(["-encoding", "UTF-8", "-d"]).arg(&dir).arg(package.join("Native.java")).output().unwrap();
    assert!(javac.status.success(), "{}", String::from_utf8_lossy(&javac.stderr));
    let java = Command::new("java").arg("-cp").arg(&dir).arg("io.github.primusfixer.kit.bg.Native").arg(&library).output().unwrap();
    let said = String::from_utf8(java.stdout).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        said.lines().collect::<Vec<_>>(),
        [
            "/данные/доска · {\"text\":\"Ёлка 🎄 №5 → завтра\"}",
            "исключение: не вышло: база занята",
            "исключение: «паника»: внутренняя ошибка",
            "/данные/доска · и дальше работает",
        ],
        "{}",
        String::from_utf8_lossy(&java.stderr)
    );
}
