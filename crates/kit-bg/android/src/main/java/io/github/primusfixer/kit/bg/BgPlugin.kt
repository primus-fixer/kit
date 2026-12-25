package io.github.primusfixer.kit.bg

import android.app.Activity
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.Plugin

@InvokeArg
class RememberArgs {
    lateinit var library: String
    lateinit var dir: String
}

/** При каждом запуске приложение говорит, где его база: после обновления или переноса она могла переехать. */
@TauriPlugin
class BgPlugin(private val activity: Activity) : Plugin(activity) {
    @Command
    fun remember(invoke: Invoke) {
        val args = invoke.parseArgs(RememberArgs::class.java)
        Bg.remember(activity.applicationContext, args.library, args.dir)
        invoke.resolve()
    }
}
