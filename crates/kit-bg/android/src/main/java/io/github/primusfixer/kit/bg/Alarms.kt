package io.github.primusfixer.kit.bg

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build

/**
 * Точные будильники. Android забывает их при перезагрузке, обновлении и остановке приложения — тогда их ставят заново
 * ([BgReceiver] с `BOOT_COMPLETED` и `MY_PACKAGE_REPLACED`). Разрешение объявляет приложение: `USE_EXACT_ALARM` — Android
 * 13 и новее выдаёт его при установке — и `SCHEDULE_EXACT_ALARM` до 12-го включительно (`maxSdkVersion="32"`).
 */
object Alarms {
    /** Android даст будить точно. Нет — будильник сработает позже, когда телефон проснётся сам. */
    fun exact(context: Context): Boolean =
        Build.VERSION.SDK_INT < 31 || context.getSystemService(AlarmManager::class.java).canScheduleExactAlarms()

    /**
     * Отправить `intent` приёмнику в момент `at` (миллисекунды Unix); `null` — отменить. Будильник узнаётся по `code`: новый с
     * тем же номером заменяет прежний. `wake` — разбудить телефон; иначе приёмник получит его, когда телефон проснётся сам:
     * так обновляют виджет, на который во сне никто не смотрит.
     */
    fun set(context: Context, code: Int, intent: Intent, at: Long?, wake: Boolean) {
        val manager = context.getSystemService(AlarmManager::class.java)
        val pending = PendingIntent.getBroadcast(context, code, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        if (at == null) {
            manager.cancel(pending)
            pending.cancel()
            return
        }
        when {
            !wake && exact(context) -> manager.setExact(AlarmManager.RTC, at, pending)
            !wake -> manager.set(AlarmManager.RTC, at, pending)
            exact(context) -> manager.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pending)
            else -> manager.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pending)
        }
    }
}
