//! Приём широковещательного поиска на Android.
//!
//! Пока никто не держит `WifiManager.MulticastLock`, фильтр пакетов Wi-Fi на телефоне (APF) отбрасывает
//! широковещательные пакеты — кроме служебных — ещё до приложения. Тогда запрос поиска с другого
//! устройства до ответчика не доходит, и телефон в сети не находят (сам телефон другие устройства
//! находит: ответы на его запрос приходят на его адрес). Поэтому, пока открыт порт поиска, держим
//! замок (разрешение `CHANGE_WIFI_MULTICAST_STATE` добавляет `scripts/android-patch.sh`). На других
//! системах замок не нужен — ничего не делаем.

/// Замок держится, пока значение живо; отпускается при удалении.
pub(crate) struct MulticastLock(#[cfg(target_os = "android")] jni::objects::GlobalRef);

#[cfg(target_os = "android")]
mod android {
    use super::MulticastLock;
    use jni::objects::{JObject, JValue};
    use jni::{JNIEnv, JavaVM};

    /// Вызовы JNI в потоке, подключённом к Java; ошибка — в журнал (поиск работает и без замка, хуже).
    fn with_env<T>(what: &str, f: impl FnOnce(&mut JNIEnv) -> jni::errors::Result<T>) -> Option<T> {
        let ctx = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.ok()?;
        let mut env = vm.attach_current_thread().ok()?;
        match f(&mut env) {
            Ok(v) => Some(v),
            Err(e) => {
                // Исключение Java нужно снять, иначе следующие вызовы JNI упадут.
                if env.exception_check().unwrap_or(false) {
                    let _ = env.exception_describe();
                    let _ = env.exception_clear();
                }
                eprintln!("обмен по Wi-Fi: {what}: {e}");
                None
            }
        }
    }

    impl MulticastLock {
        /// Взять замок: `getApplicationContext().getSystemService("wifi").createMulticastLock(…).acquire()`.
        pub(crate) fn acquire() -> Option<MulticastLock> {
            with_env("MulticastLock не взять", |env| {
                let ctx = ndk_context::android_context();
                let context = unsafe { JObject::from_raw(ctx.context().cast()) };
                let app = env.call_method(&context, "getApplicationContext", "()Landroid/content/Context;", &[])?.l()?;
                let service = env.new_string("wifi")?;
                let wifi = env.call_method(&app, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[JValue::Object(&service)])?.l()?;
                let tag = env.new_string("kit-lan")?;
                let lock = env
                    .call_method(&wifi, "createMulticastLock", "(Ljava/lang/String;)Landroid/net/wifi/WifiManager$MulticastLock;", &[JValue::Object(&tag)])?
                    .l()?;
                // Без счёта: одно «отпустить» снимает замок, сколько бы раз его ни брали.
                env.call_method(&lock, "setReferenceCounted", "(Z)V", &[JValue::Bool(0)])?;
                env.call_method(&lock, "acquire", "()V", &[])?;
                Ok(MulticastLock(env.new_global_ref(&lock)?))
            })
        }
    }

    impl Drop for MulticastLock {
        fn drop(&mut self) {
            let lock = self.0.clone();
            with_env("MulticastLock не отпустить", |env| env.call_method(lock.as_obj(), "release", "()V", &[]).map(|_| ()));
        }
    }
}

#[cfg(not(target_os = "android"))]
impl MulticastLock {
    /// На компьютере широковещательные пакеты приходят и так.
    pub(crate) fn acquire() -> Option<MulticastLock> {
        None
    }
}
