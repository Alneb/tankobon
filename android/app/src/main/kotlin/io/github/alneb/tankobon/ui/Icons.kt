package io.github.alneb.tankobon.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** The web UI's line icons (web/src/lib/Icon.svelte), on a grid of 24. */
enum class Pic(path: String) {
  LIBRARY("M4 4h4v16H4zM10 4h4v16h-4zM16.5 4.5l3.5 1-4 15-3.5-1z"),
  UPDATES("M12 3v4M12 17v4M3 12h4M17 12h4M5.6 5.6l2.8 2.8M15.6 15.6l2.8 2.8M5.6 18.4l2.8-2.8M15.6 8.4l2.8-2.8"),
  HISTORY("M3 12a9 9 0 1 0 3-6.7M3 4v5h5M12 7v5l3 3"),
  BROWSE("M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3 12h18M12 3c2.5 3 2.5 15 0 18M12 3c-2.5 3-2.5 15 0 18"),
  MORE("M5 12h.01M12 12h.01M19 12h.01"),
  SEARCH("M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-3.5-3.5"),
  BACK("M15 18 9 12l6-6"),
  NEXT("m9 18 6-6-6-6"),
  GRID("M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z"),
  LIST("M4 6h16M4 12h16M4 18h16"),
  SHARE("M10 14a4 4 0 0 0 5.7 0l3.6-3.6a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3.6 3.6a4 4 0 0 0 5.7 5.7l1-1"),
  LOCK("M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3"),
  TRASH("M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3"),
  SORT("M7 4v16M3 16l4 4 4-4M17 20V4M13 8l4-4 4 4"),
  CHECK("M5 12l5 5L20 7"),
  BOOKMARK("M6 3h12v18l-6-4-6 4z"),
  REFRESH("M20 11a8 8 0 1 0-2.3 5.7M20 4v7h-7"),
  CLOSE("M6 6l12 12M18 6 6 18"),
  SETTINGS("M4 7h10M18 7h2M4 17h4M12 17h8M14 4v6M8 14v6"),
  SELECT("M4 4h16v16H4zM8 12l3 3 5-6"),
  UP("m6 15 6-6 6 6"),
  PLAY("M8 5.5v13l10.5-6.5z"),
  PAUSE("M8 5v14M16 5v14"),
  DOWNLOAD("M12 4v11M7 10l5 5 5-5M5 20h14"),
  DOWNLOADED("M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM8 12l3 3 5-6"),
  TOP("M5 4h14M12 20V8M7 13l5-5 5 5"),
  DOWN("m6 9 6 6 6-6"),
  FILTER("M3 5h18l-7 8v6l-4 2v-8z"),
  TAG("M3 12V3h9l9 9-9 9zM7.5 7.5h.01"),
  MIGRATE("M4 8h14m-4-4 4 4-4 4M20 16H6m4-4-4 4 4 4"),
  PEN("M4 20l1-4L16 5l3 3L8 19zM14 7l3 3"),
  ERASER("M9 20l-5-5 9-10 7 7-7 8zM9 20h11M8.5 10.5l7 7"),
  UNDO("M8 5 4 9l4 4M4 9h10a5 5 0 0 1 0 10h-3"),
  HAND("M9 13V5.5a1.5 1.5 0 0 1 3 0V11m0-1.5a1.5 1.5 0 0 1 3 0V11m0-.5a1.5 1.5 0 0 1 3 0V15a6 6 0 0 1-6 6c-3 0-4-1.5-5-3l-3-4.5a1.5 1.5 0 0 1 2.5-1.5L9 14"),
  BOOK("M12 6c-2-1.5-5-2-8-2v14c3 0 6 .5 8 2 2-1.5 5-2 8-2V4c-3 0-6 .5-8 2zM12 6v14"),
  ;

  val image: ImageVector by lazy {
    ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f)
      .addPath(addPathNodes(path), stroke = SolidColor(Color.Black), strokeLineWidth = 1.8f, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round)
      .build()
  }
}

@Composable
fun Icon(pic: Pic, says: String?, modifier: Modifier = Modifier, colour: Color = colours.ink, size: Dp = 22.dp) =
  Image(pic.image, says, modifier.size(size), colorFilter = ColorFilter.tint(colour))
