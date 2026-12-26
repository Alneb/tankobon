// tankobon: stands in for Suwayomi's server config, with only the values the vendored network code reads.
// They come from the sidecar's command line (see tankobon.bridge.Main).
package suwayomi.tachidesk.server

import kotlinx.coroutines.flow.MutableStateFlow

@Suppress("ClassName")
object serverConfig {
    val flareSolverrEnabled = MutableStateFlow(false)
    val flareSolverrUrl = MutableStateFlow("http://localhost:8191")
    val flareSolverrTimeout = MutableStateFlow(60)
    val flareSolverrSessionName = MutableStateFlow("tankobon")
    val flareSolverrSessionTtl = MutableStateFlow(15)
    val flareSolverrAsResponseFallback = MutableStateFlow(false)
}
