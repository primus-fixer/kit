package io.github.primusfixer.kit.bg

import android.content.Context
import android.util.Log
import org.json.JSONObject

/** Функция Rust в библиотеке приложения — её объявляет макрос `answer!`. */
internal object Native {
    @JvmStatic
    external fun call(context: Context, dir: String, what: String, args: String): String?
}

/** Rust приложения — из процесса без окна. */
object Bg {
    const val TAG = "KitBg"
    private const val PREFS = "kit_bg"
    private var loaded = false

    /** Процессу без окна узнать, где база и как называется библиотека, больше не у кого: говорит само приложение. */
    fun remember(context: Context, library: String, dir: String) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putString("library", library)
            .putString("dir", dir)
            .apply()
    }

    /** Приложение уже открывали: есть куда обращаться. */
    fun ready(context: Context): Boolean = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).contains("dir")

    /**
     * Спросить Rust приложения; ответ — JSON. `null` — приложение ещё ни разу не открывали или ответить не вышло: причина —
     * в журнале телефона. Вызывать не из главного потока.
     */
    fun call(context: Context, what: String, args: JSONObject = JSONObject()): JSONObject? {
        val known = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val library = known.getString("library", null) ?: return null
        val dir = known.getString("dir", null) ?: return null
        return try {
            load(library)
            Native.call(context, dir, what, args.toString())?.let { JSONObject(it) }
        } catch (e: Throwable) {
            Log.w(TAG, "$what: $e")
            null
        }
    }

    @Synchronized
    private fun load(library: String) {
        if (loaded) return
        System.loadLibrary(library)
        loaded = true
    }
}
