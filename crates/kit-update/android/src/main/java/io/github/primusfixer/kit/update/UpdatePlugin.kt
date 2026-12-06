package io.github.primusfixer.kit.update

import android.app.Activity
import android.content.Intent
import androidx.core.content.FileProvider
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File

/** Поставщик скачанного APK установщику системы — свой класс, чтобы не спорить с другими FileProvider. */
class UpdateFiles : FileProvider()

@InvokeArg
class InstallArgs {
    lateinit var path: String
}

/**
 * Обновление на Android: Rust-часть скачивает APK в папку `dir`, `install` открывает для него установку системы.
 * Установщик сам спросит разрешение ставить приложения из этого источника (в первый раз) и подтверждение.
 */
@TauriPlugin
class UpdatePlugin(private val activity: Activity) : Plugin(activity) {
    @Command
    fun dir(invoke: Invoke) {
        val dir = File(activity.cacheDir, "kit-update")
        dir.mkdirs()
        val out = JSObject()
        out.put("path", dir.absolutePath)
        invoke.resolve(out)
    }

    @Command
    fun install(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(InstallArgs::class.java)
            val uri = FileProvider.getUriForFile(activity, activity.packageName + ".kitupdate", File(args.path))
            val intent = Intent(Intent.ACTION_VIEW)
                .setDataAndType(uri, "application/vnd.android.package-archive")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
            activity.startActivity(intent)
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject(e.message ?: e.toString())
        }
    }
}
