package io.github.alneb.tankobon

import coil3.ImageLoader
import coil3.asImage
import coil3.decode.DecodeResult
import coil3.decode.Decoder
import coil3.decode.ImageSource
import coil3.fetch.SourceFetchResult
import coil3.request.Options
import coil3.size.Dimension
import com.awxkee.jxlcoder.JxlCoder
import com.awxkee.jxlcoder.PreferredColorConfig
import com.awxkee.jxlcoder.ScaleMode
import java.io.IOException
import kotlin.math.roundToInt
import kotlinx.coroutines.runInterruptible
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import okio.BufferedSource
import okio.ByteString
import okio.ByteString.Companion.decodeHex

/** JPEG XL begins as a bare codestream or as a box. */
private val JXL: List<ByteString> = listOf("ff0a".decodeHex(), "0000000c4a584c20".decodeHex())

fun isJxl(source: BufferedSource) = JXL.any { source.rangeEquals(0, it) }

/** `width` × `height` made to fit in a box, never larger; a side without a limit is null. */
fun shrunk(width: Int, height: Int, maxWidth: Int?, maxHeight: Int?): Pair<Int, Int> {
  val by = minOf(1.0, (maxWidth ?: width).toDouble() / width, (maxHeight ?: height).toDouble() / height)
  return (width * by).roundToInt().coerceAtLeast(1) to (height * by).roundToInt().coerceAtLeast(1)
}

/** For the decoders in the app: each uses several cores and holds a whole page. */
internal val PAGE_SLOTS = Semaphore(2)

/** JPEG XL pages, which Android itself cannot show, decoded here with libjxl. */
class JxlDecoder private constructor(private val source: ImageSource, private val options: Options) : Decoder {
  override suspend fun decode(): DecodeResult = PAGE_SLOTS.withPermit {
    runInterruptible {
      val bytes = source.source().use { it.readByteArray() }
      val size = JxlCoder.getSize(bytes) ?: throw IOException("not a JPEG XL picture")
      val (w, h) = shrunk(size.width, size.height, (options.size.width as? Dimension.Pixels)?.px, (options.size.height as? Dimension.Pixels)?.px)
      val sampled = w < size.width
      val bitmap = if (sampled) JxlCoder.decodeSampled(bytes, w, h, PreferredColorConfig.RGBA_8888, ScaleMode.FIT) else JxlCoder.decode(bytes, PreferredColorConfig.RGBA_8888)
      DecodeResult(bitmap.asImage(), sampled)
    }
  }

  class Factory : Decoder.Factory {
    override fun create(result: SourceFetchResult, options: Options, imageLoader: ImageLoader): Decoder? =
      if (isJxl(result.source.source())) JxlDecoder(result.source, options) else null
  }
}
