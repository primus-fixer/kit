package io.github.primusfixer.kit.media

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ImageDecoder
import android.graphics.Matrix
import android.media.ExifInterface
import android.net.Uri
import android.os.Build
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.nio.ByteBuffer
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * Снимок любого вида, который знает Android, — в JPEG не больше `side` точек по длинной стороне. Уменьшается уже при чтении:
 * снимок на 50 мегапикселей целиком в памяти не разворачивается. Поворот берётся из самого снимка.
 */
object Jpeg {
    class Made(val bytes: ByteArray, val width: Int, val height: Int)

    /** Столько хватает снимку с шильдиком или чеком: читается, а весит 200–400 КБ. */
    const val QUALITY = 82

    fun of(data: ByteArray, side: Int): Made =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) made(decode(ImageDecoder.createSource(ByteBuffer.wrap(data)), side)) else made(old(data, side))

    /** Снимок, который отдали через «Поделиться» или выбор файла. */
    fun of(context: Context, uri: Uri, side: Int): Made =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            made(decode(ImageDecoder.createSource(context.contentResolver, uri), side))
        } else {
            of(context.contentResolver.openInputStream(uri)?.use { it.readBytes() } ?: throw IOException("снимок не прочитать"), side)
        }

    @androidx.annotation.RequiresApi(Build.VERSION_CODES.P)
    private fun decode(source: ImageDecoder.Source, side: Int): Bitmap =
        ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
            val (w, h) = fit(info.size.width, info.size.height, side)
            // Не в памяти видеокарты: снимок дальше рисуют и сжимают.
            decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            decoder.setTargetSize(w, h)
        }

    /** До Android 9: HEIC тогда ещё не открывался, а поворот снимка записан отдельно. */
    private fun old(data: ByteArray, side: Int): Bitmap {
        val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(data, 0, data.size, size)
        if (size.outWidth <= 0) throw IOException("снимок не открылся")
        val some = BitmapFactory.Options()
        some.inSampleSize = 1
        while (max(size.outWidth, size.outHeight) / (some.inSampleSize * 2) >= side) some.inSampleSize *= 2
        val read = BitmapFactory.decodeByteArray(data, 0, data.size, some) ?: throw IOException("снимок не открылся")
        val (w, h) = fit(read.width, read.height, side)
        val turn = Matrix().apply { postScale(w.toFloat() / read.width, h.toFloat() / read.height) }
        when (data.inputStream().use { ExifInterface(it) }.getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)) {
            ExifInterface.ORIENTATION_ROTATE_90 -> turn.postRotate(90f)
            ExifInterface.ORIENTATION_ROTATE_180 -> turn.postRotate(180f)
            ExifInterface.ORIENTATION_ROTATE_270 -> turn.postRotate(270f)
        }
        return Bitmap.createBitmap(read, 0, 0, read.width, read.height, turn, true)
    }

    private fun fit(w: Int, h: Int, side: Int): Pair<Int, Int> {
        val k = min(1f, side.toFloat() / max(w, h))
        return Pair(max(1, (w * k).roundToInt()), max(1, (h * k).roundToInt()))
    }

    private fun made(bitmap: Bitmap): Made {
        // Прозрачное в JPEG стало бы чёрным.
        val flat = if (bitmap.hasAlpha()) {
            Bitmap.createBitmap(bitmap.width, bitmap.height, Bitmap.Config.ARGB_8888).also {
                Canvas(it).apply {
                    drawColor(Color.WHITE)
                    drawBitmap(bitmap, 0f, 0f, null)
                }
            }
        } else {
            bitmap
        }
        val out = ByteArrayOutputStream()
        if (!flat.compress(Bitmap.CompressFormat.JPEG, QUALITY, out)) throw IOException("снимок не сохранился")
        return Made(out.toByteArray(), flat.width, flat.height)
    }
}
