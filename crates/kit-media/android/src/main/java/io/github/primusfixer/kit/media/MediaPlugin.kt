package io.github.primusfixer.kit.media

import android.app.Activity
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.os.Environment
import android.print.PrintAttributes
import android.print.PrintManager
import android.util.Base64
import android.webkit.WebView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.FileProvider
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import kotlin.concurrent.thread

/** Поставщик файлов для «Поделиться» — свой класс, чтобы не спорить с другими FileProvider. */
class MediaFiles : FileProvider()

@InvokeArg
class PrintArgs {
    lateinit var name: String
    var size: String = "A4"
    var wide: Boolean = false
    var mono: Boolean = false
}

@InvokeArg
class JpegArgs {
    lateinit var data: String
    var side: Int = 1600
}

@InvokeArg
class ShareArgs {
    lateinit var path: String
    lateinit var mime: String
}

@TauriPlugin
class MediaPlugin(private val activity: Activity) : Plugin(activity) {
    private var web: WebView? = null

    override fun load(webView: WebView) {
        super.load(webView)
        web = webView
        tidy()
    }

    override fun onResume(activity: AppCompatActivity) = tidy()

    /**
     * Снимок с камеры WebView получает файлом в папке приложения — в полном размере и незашифрованным — и там его забывает.
     * Странице он нужен, только пока она его читает.
     */
    private fun tidy() {
        thread(name = "kit-tidy") {
            val old = System.currentTimeMillis() - TAKEN_FOR
            activity.getExternalFilesDir(Environment.DIRECTORY_PICTURES)
                ?.listFiles { file -> file.name.startsWith("JPEG_") && file.lastModified() < old }
                ?.forEach { it.delete() }
        }
    }

    /** Страница уходит в печать системы: поля и размер листа — уже те, что выбраны в приложении. */
    @Command
    fun print(invoke: Invoke) {
        val args = invoke.parseArgs(PrintArgs::class.java)
        activity.runOnUiThread {
            try {
                val page = web ?: throw IllegalStateException("страница ещё не открылась")
                val sheet = if (args.size == "A5") PrintAttributes.MediaSize.ISO_A5 else PrintAttributes.MediaSize.ISO_A4
                val paper = PrintAttributes.Builder()
                    .setMediaSize(if (args.wide) sheet.asLandscape() else sheet.asPortrait())
                    .setColorMode(if (args.mono) PrintAttributes.COLOR_MODE_MONOCHROME else PrintAttributes.COLOR_MODE_COLOR)
                    .setMinMargins(PrintAttributes.Margins.NO_MARGINS)
                    .build()
                val manager = activity.getSystemService(Context.PRINT_SERVICE) as? PrintManager ?: throw IllegalStateException("на этом телефоне нет печати")
                manager.print(args.name, page.createPrintDocumentAdapter(args.name), paper)
                invoke.resolve()
            } catch (e: Exception) {
                invoke.reject(e.message ?: e.toString())
            }
        }
    }

    /** Снимок, который WebView не открыл. Большой читается полсекунды — не в потоке экрана. */
    @Command
    fun jpeg(invoke: Invoke) {
        val args = invoke.parseArgs(JpegArgs::class.java)
        thread(name = "kit-jpeg") {
            try {
                val made = Jpeg.of(Base64.decode(args.data, Base64.DEFAULT), args.side)
                val out = JSObject()
                out.put("data", Base64.encodeToString(made.bytes, Base64.NO_WRAP))
                out.put("w", made.width)
                out.put("h", made.height)
                invoke.resolve(out)
            } catch (e: Throwable) {
                invoke.reject(e.message ?: e.toString())
            }
        }
    }

    @Command
    fun share(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(ShareArgs::class.java)
            val uri = FileProvider.getUriForFile(activity, activity.packageName + ".kitmedia", File(args.path))
            val send = Intent(Intent.ACTION_SEND)
                .setType(args.mime)
                .putExtra(Intent.EXTRA_STREAM, uri)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            // Маленький снимок в самом окне «Поделиться».
            send.clipData = ClipData.newRawUri(null, uri)
            activity.startActivity(Intent.createChooser(send, null))
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject(e.message ?: e.toString())
        }
    }

    private companion object {
        /** Десяти минут хватит прочитать снимок и на самом медленном телефоне. */
        const val TAKEN_FOR = 10 * 60_000L
    }
}
