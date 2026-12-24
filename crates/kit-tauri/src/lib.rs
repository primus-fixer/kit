//! Общая часть приложений на Tauri — то, что стоит между экранами и ядром.
//!
//! Здесь вход в приложение ([`guard`]): PIN-код, отпечаток или Windows Hello, автоблокировка; связь
//! по Wi-Fi ([`wifi`]): связанные устройства, код связи, поиск и обмен в фоне, команды экрана; облако
//! ([`cloud`]): вход, пароль копий, обмен в фоне, команды экрана; резервные копии (`backup`, признак `backup`);
//! значок в трее и запуск вместе с компьютером (`tray`, признак `tray`, только компьютер).

#[cfg(feature = "backup")]
pub mod backup;
pub mod cloud;
pub mod guard;
mod multicast;
mod netcheck;
#[cfg(all(feature = "tray", not(any(target_os = "android", target_os = "ios"))))]
pub mod tray;
pub mod wifi;

/// Ответ команды экрану: данные или текст ошибки.
pub type Res<T> = Result<T, String>;

pub(crate) fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
