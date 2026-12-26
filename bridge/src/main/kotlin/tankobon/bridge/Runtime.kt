// Brings up the emulated Android app the extensions expect: config, Koin/Injekt, AndroidCompat. A trimmed copy of
// Suwayomi's applicationSetup (server/ServerSetup.kt): no web server, no database, no KCEF.
package tankobon.bridge

import android.os.Looper
import eu.kanade.tachiyomi.App
import eu.kanade.tachiyomi.createAppModule
import org.bouncycastle.jce.provider.BouncyCastleProvider
import org.koin.core.context.startKoin
import suwayomi.tachidesk.server.serverConfig
import xyz.nulldev.androidcompat.AndroidCompat
import xyz.nulldev.androidcompat.AndroidCompatInitializer
import xyz.nulldev.androidcompat.androidCompatModule
import xyz.nulldev.ts.config.CONFIG_PREFIX
import xyz.nulldev.ts.config.configManagerModule
import java.io.File
import java.security.Security

object Runtime {
    lateinit var data: File
        private set

    val extensions: File get() = File(data, "extensions")

    fun setup(
        data: File,
        flareSolverr: String?,
    ) {
        this.data = data
        extensions.mkdirs()
        System.setProperty("$CONFIG_PREFIX.server.rootDir", data.path)
        if (flareSolverr != null) {
            serverConfig.flareSolverrEnabled.value = true
            serverConfig.flareSolverrUrl.value = flareSolverr
        }
        // Android's main thread: some extensions post to a Handler on it.
        Thread({
            Looper.prepareMainLooper()
            Looper.loop()
        }, "main-looper").apply { isDaemon = true }.start()

        val app = App()
        startKoin {
            modules(createAppModule(app), androidCompatModule(), configManagerModule())
        }
        AndroidCompatInitializer().init()
        AndroidCompat().startApp(app)
        Security.addProvider(BouncyCastleProvider())
    }
}
