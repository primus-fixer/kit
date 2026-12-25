package io.github.primusfixer.kit.bg

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log
import java.util.concurrent.Executors

/**
 * Приёмник, у которого есть время на работу: до десяти секунд вместо мгновения. Работа идёт в своём потоке, одна за другой,
 * и телефон не засыпает, пока она не кончится, — в том числе когда приёмник разбудил точный будильник ([Alarms]).
 */
abstract class BgReceiver : BroadcastReceiver() {
    abstract fun work(context: Context, intent: Intent)

    final override fun onReceive(context: Context, intent: Intent) {
        run(context, goAsync()) { work(it, intent) }
    }

    companion object {
        private val queue = Executors.newSingleThreadExecutor { Thread(it, "kit-bg") }

        /**
         * Та же очередь — для приёмников, у которых свой предок: например, `AppWidgetProvider`. `pending` — ответ `goAsync()`,
         * для служб и окон его нет.
         */
        fun run(context: Context, pending: PendingResult?, work: (Context) -> Unit) {
            val app = context.applicationContext
            queue.execute {
                try {
                    work(app)
                } catch (e: Throwable) {
                    Log.w(Bg.TAG, "без окна: $e", e)
                } finally {
                    pending?.finish()
                }
            }
        }
    }
}
