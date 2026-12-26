package io.github.alneb.tankobon

import android.graphics.Bitmap
import coil3.ImageLoader
import coil3.asImage
import coil3.decode.DecodeResult
import coil3.decode.Decoder
import coil3.decode.ImageSource
import coil3.fetch.SourceFetchResult
import coil3.request.Options
import coil3.size.Dimension
import java.io.IOException
import java.nio.ByteBuffer
import kotlinx.coroutines.runInterruptible
import kotlinx.coroutines.sync.withPermit
import okio.BufferedSource
import okio.ByteString.Companion.encodeUtf8
import org.aomedia.avif.android.AvifDecoder

private val AVIF = listOf("ftypavif".encodeUtf8(), "ftypavis".encodeUtf8())

fun isAvif(source: BufferedSource) = AVIF.any { source.rangeEquals(4, it) }

/** AVIF pages, decoded here with libavif: Android's own way goes through the device's video decoder, and some of those
 *  garble a page. */
class AvifPages private constructor(private val source: ImageSource, private val options: Options) : Decoder {
  override suspend fun decode(): DecodeResult = PAGE_SLOTS.withPermit {
    runInterruptible {
      val bytes = source.source().use { it.readByteArray() }
      // The library reads only memory outside Java's.
      val direct = ByteBuffer.allocateDirect(bytes.size).put(bytes).apply { rewind() }
      val info = AvifDecoder.Info()
      if (!AvifDecoder.getInfo(direct, bytes.size, info)) throw IOException("not an AVIF picture")
      val (w, h) = shrunk(info.width, info.height, (options.size.width as? Dimension.Pixels)?.px, (options.size.height as? Dimension.Pixels)?.px)
      // It fills the bitmap it is given, scaling where that is smaller.
      val bitmap = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
      bitmap.setHasAlpha(info.alphaPresent)
      if (!AvifDecoder.decode(direct, bytes.size, bitmap, THREADS)) throw IOException("a broken AVIF picture")
      DecodeResult(bitmap.asImage(), w < info.width)
    }
  }

  class Factory : Decoder.Factory {
    override fun create(result: SourceFetchResult, options: Options, imageLoader: ImageLoader): Decoder? =
      if (isAvif(result.source.source())) AvifPages(result.source, options) else null
  }

  private companion object {
    const val THREADS = 4
  }
}
