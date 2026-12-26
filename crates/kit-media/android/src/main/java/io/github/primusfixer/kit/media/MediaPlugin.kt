package io.github.primusfixer.kit.media

import android.Manifest
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.print.PrintAttributes
import android.print.PrintManager
import android.provider.MediaStore
import android.util.Base64
import android.util.Log
import android.webkit.WebView
import androidx.activity.result.ActivityResult
import androidx.core.content.FileProvider
import app.tauri.PermissionState
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import kotlin.concurrent.thread

/** Поставщик файлов для камеры и «Поделиться» — свой класс, чтобы не спорить с другими FileProvider. */
class MediaFiles : FileProvider()

@InvokeArg
class PrintArgs {
    lateinit var name: String
    var size: String = "A4"
    var wide: Boolean = false
    var mono: Boolean = false
}

@InvokeArg
class PickArgs {
    var camera: Boolean = false
    var most: Int = 1
    var sides: IntArray = intArrayOf(1600)
}

@InvokeArg
class ShareArgs {
    lateinit var path: String
    lateinit var mime: String
}

@TauriPlugin(permissions = [Permission(strings = [Manifest.permission.CAMERA], alias = "camera")])
class MediaPlugin(private val activity: Activity) : Plugin(activity) {
    private var web: WebView? = null

    override fun load(webView: WebView) {
        super.load(webView)
        web = webView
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

    /* ---------- Снимки ---------- */

    /**
     * Снимки из галереи или прямо с камеры, уже уменьшенные. Читает их сам Android, а не WebView: он знает HEIC, а большой
     * снимок не разворачивает в памяти целиком. Отменили — ответ пустой.
     */
    @Command
    fun pick(invoke: Invoke) {
        val args = invoke.parseArgs(PickArgs::class.java)
        if (!args.camera) {
            val choose = Intent(Intent.ACTION_GET_CONTENT)
                .setType("image/*")
                .addCategory(Intent.CATEGORY_OPENABLE)
                .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, args.most > 1)
            return launch(invoke, choose, "chosen", "На этом телефоне нет галереи")
        }
        // Камеру приложение могло объявить и ради другого — QR-кода: тогда без разрешения Android её не откроет.
        if (isPermissionDeclared("camera") && getPermissionState("camera") != PermissionState.GRANTED) {
            return requestPermissionForAlias("camera", invoke, "allowed")
        }
        shoot(invoke)
    }

    @PermissionCallback
    fun allowed(invoke: Invoke) {
        if (getPermissionState("camera") == PermissionState.GRANTED) shoot(invoke) else invoke.reject("Камера не разрешена. Разрешить её можно в настройках телефона")
    }

    private fun shoot(invoke: Invoke) {
        val file = shot()
        file.parentFile?.mkdirs()
        file.delete()
        val uri = shared(file)
        val take = Intent(MediaStore.ACTION_IMAGE_CAPTURE)
            .putExtra(MediaStore.EXTRA_OUTPUT, uri)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
        take.clipData = ClipData.newRawUri(null, uri)
        launch(invoke, take, "taken", "На этом телефоне нет камеры")
    }

    private fun launch(invoke: Invoke, intent: Intent, then: String, none: String) {
        try {
            startActivityForResult(invoke, intent, then)
        } catch (e: ActivityNotFoundException) {
            invoke.reject(none)
        }
    }

    @ActivityCallback
    fun chosen(invoke: Invoke, result: ActivityResult) {
        val data = result.data?.takeIf { result.resultCode == Activity.RESULT_OK }
        val clip = data?.clipData
        val all = if (clip != null) (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri } else listOfNotNull(data?.data)
        answer(invoke, all)
    }

    @ActivityCallback
    fun taken(invoke: Invoke, result: ActivityResult) {
        // Камера пишет снимок в полном размере; прочитан — больше не нужен.
        val file = shot()
        answer(invoke, if (result.resultCode == Activity.RESULT_OK) listOf(Uri.fromFile(file)) else emptyList()) { file.delete() }
    }

    /** Большой снимок читается до секунды — не в потоке экрана. Не открылся один — остальные всё равно уйдут. */
    private fun answer(invoke: Invoke, all: List<Uri>, done: () -> Unit = {}) {
        val args = invoke.parseArgs(PickArgs::class.java)
        thread(name = "kit-pick") {
            val shots = JSArray()
            var bad = 0
            for (uri in all.take(args.most)) {
                try {
                    shots.put(sizes(uri, args.sides))
                } catch (e: Throwable) {
                    Log.w("KitMedia", "снимок не открылся: $e")
                    bad++
                }
            }
            done()
            val out = JSObject()
            out.put("shots", shots)
            out.put("bad", bad)
            out.put("more", (all.size - args.most).coerceAtLeast(0))
            invoke.resolve(out)
        }
    }

    /** Снимок на каждую из сторон: с диска читается один раз, меньшие — уже из большего. */
    private fun sizes(uri: Uri, sides: IntArray): JSArray {
        val most = sides.maxOrNull() ?: 1600
        val full = Jpeg.of(activity, uri, most)
        val out = JSArray()
        for (side in sides) {
            val made = if (side == most) full else Jpeg.of(full.bytes, side)
            val one = JSObject()
            one.put("data", Base64.encodeToString(made.bytes, Base64.NO_WRAP))
            one.put("w", made.width)
            one.put("h", made.height)
            out.put(one)
        }
        return out
    }

    /** Место для снимка с камеры — в той же папке, что и файлы для «Поделиться»: забытое убирается при запуске. */
    private fun shot() = File(activity.cacheDir, "kit-media/camera/shot.jpg")

    private fun shared(file: File): Uri = FileProvider.getUriForFile(activity, activity.packageName + ".kitmedia", file)

    /* ---------- «Поделиться» ---------- */

    @Command
    fun share(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(ShareArgs::class.java)
            val uri = shared(File(args.path))
            val send = Intent(Intent.ACTION_SEND)
                .setType(args.mime)
                .putExtra(Intent.EXTRA_STREAM, uri)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            // Маленький снимок в самом окне «Поделиться».
            send.clipData = ClipData.newRawUri(null, uri)
            // Себе самому отдавать незачем.
            val mine = activity.packageManager.queryIntentActivities(send, 0)
                .map { it.activityInfo }
                .filter { it.packageName == activity.packageName }
                .map { ComponentName(it.packageName, it.name) }
            activity.startActivity(Intent.createChooser(send, null).putExtra(Intent.EXTRA_EXCLUDE_COMPONENTS, mine.toTypedArray()))
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject(e.message ?: e.toString())
        }
    }
}
