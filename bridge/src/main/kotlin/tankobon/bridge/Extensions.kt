// Installing an extension: read the APK's manifest, check it is a Tachiyomi extension of a lib version we load,
// turn its dex into a jar (dex2jar, then Suwayomi's bytecode fixes), copy its assets in. Done once per version;
// after that only the jar is loaded. Follows Suwayomi's Extension.installAPK / PackageTools.
package tankobon.bridge

import com.googlecode.d2j.dex.Dex2jar
import com.googlecode.d2j.reader.MultiDexFileReader
import com.googlecode.dex2jar.tools.BaksmaliBaseDexExceptionHandler
import eu.kanade.tachiyomi.source.CatalogueSource
import eu.kanade.tachiyomi.source.ConfigurableSource
import eu.kanade.tachiyomi.source.online.HttpSource
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import net.dongliu.apk.parser.ApkFile
import net.dongliu.apk.parser.ApkParsers
import org.w3c.dom.Element
import org.w3c.dom.Node
import suwayomi.tachidesk.manga.impl.util.AndroidManifestParser
import suwayomi.tachidesk.manga.impl.util.BytecodeEditor
import xyz.nulldev.androidcompat.pm.toPackageInfo
import java.io.File
import java.util.zip.ZipEntry
import java.util.zip.ZipFile
import java.util.zip.ZipInputStream
import java.util.zip.ZipOutputStream
import javax.xml.parsers.DocumentBuilderFactory

object Extensions {
    private const val FEATURE = "tachiyomi.extension"
    private const val META_CLASS = "tachiyomi.extension.class"
    private const val META_NSFW = "tachiyomi.extension.nsfw"
    const val LIB_MIN = 1.3
    const val LIB_MAX = 1.6

    class Fail(
        message: String,
    ) : Exception(message)

    /** What both package kinds tell us. */
    private class Manifest(
        val pkg: String,
        val versionName: String,
        val versionCode: Int,
        val features: List<String>,
        val label: String?,
        val meta: Map<String, String?>,
    )

    /**
     * Installs from a prebuilt jar (what the Keiyoushi repo publishes now: already JVM bytecode, verified, with its
     * manifest as XML) or from an APK (converted with dex2jar, which some extensions' code does not survive).
     */
    fun install(file: File): JsonObject = if (file.name.endsWith(".jar")) installJar(file) else installApk(file)

    private fun installJar(src: File): JsonObject {
        val m =
            ZipFile(src).use { z ->
                val e = z.getEntry("AndroidManifest.xml") ?: throw Fail("${src.name} has no AndroidManifest.xml")
                z.getInputStream(e).use { AndroidManifestParser.parse(it) }
            }
        val man =
            Manifest(
                pkg = m.packageName,
                versionName = m.versionName ?: throw Fail("no versionName"),
                versionCode = m.versionCode ?: 0,
                features = m.usesFeatures.mapNotNull { it.name },
                label = m.application?.label,
                meta = m.application?.metaData.orEmpty().associate { it.name to it.value },
            )
        return finish(man) { jar -> src.copyTo(jar, overwrite = true) }
    }

    private fun installApk(apk: File): JsonObject {
        val info = ApkParsers.getMetaInfo(apk).toPackageInfo(apk)
        val meta = mutableMapOf<String, String?>()
        ApkFile(apk).use { parsed ->
            val doc =
                DocumentBuilderFactory
                    .newInstance()
                    .newDocumentBuilder()
                    .parse(parsed.manifestXml.byteInputStream())
            val kids = doc.getElementsByTagName("application").item(0)?.childNodes
            for (i in 0 until (kids?.length ?: 0)) {
                val n = kids!!.item(i)
                if (n.nodeType == Node.ELEMENT_NODE && (n as Element).tagName == "meta-data") {
                    meta[n.getAttribute("android:name")] = n.getAttribute("android:value")
                }
            }
        }
        val man =
            Manifest(
                pkg = info.packageName,
                versionName = info.versionName,
                versionCode = info.versionCode,
                features = info.reqFeatures.orEmpty().map { it.name },
                label = info.applicationInfo?.nonLocalizedLabel?.toString(),
                meta = meta,
            )
        return finish(man) { jar ->
            val tmp = File(jar.path + ".dex.part")
            dex2jar(apk, tmp)
            BytecodeEditor.fixAndroidClasses(tmp.toPath())
            addAssets(apk, tmp, jar)
            tmp.delete()
        }
    }

    /** Checks the manifest, writes the jar (through a temp file), loads it to list its sources. */
    private fun finish(
        m: Manifest,
        write: (File) -> Unit,
    ): JsonObject {
        if (FEATURE !in m.features) throw Fail("${m.pkg} is not a Tachiyomi extension")
        val lib = m.versionName.substringBeforeLast('.').toDoubleOrNull() ?: 0.0
        if (lib < LIB_MIN || lib > LIB_MAX) throw Fail("extension lib $lib is not supported ($LIB_MIN–$LIB_MAX)")
        val cls = m.meta[META_CLASS]?.let { if (it.startsWith(".")) m.pkg + it else it } ?: throw Fail("no extension class")
        val jarName = "${m.pkg}-v${m.versionName}.jar"
        val jar = File(Runtime.extensions, jarName)
        val part = File(Runtime.extensions, "$jarName.part")
        part.delete()
        write(part)
        Sources.unloadJar(jar.name)
        jar.delete()
        check(part.renameTo(jar)) { "could not write $jar" }
        val sources = Sources.load(jar.name, cls)
        return buildJsonObject {
            put("pkg", m.pkg)
            put("name", m.label?.removePrefix("Tachiyomi: ") ?: m.pkg)
            put("version_name", m.versionName)
            put("version_code", m.versionCode)
            put("lib_version", lib)
            put("nsfw", m.meta[META_NSFW] == "1")
            put("class", cls)
            put("jar", jar.name)
            put("sources", JsonArray(sources.map(::sourceInfo)))
        }
    }

    fun sourceInfo(s: CatalogueSource): JsonObject =
        buildJsonObject {
            put("id", s.id)
            put("name", s.name)
            put("lang", s.lang)
            put("base_url", (s as? HttpSource)?.baseUrl)
            put("supports_latest", s.supportsLatest)
            put("configurable", s is ConfigurableSource)
        }

    private fun dex2jar(
        apk: File,
        jar: File,
    ) {
        val reader = MultiDexFileReader.open(apk.readBytes())
        val handler = BaksmaliBaseDexExceptionHandler()
        Dex2jar
            .from(reader)
            .withExceptionHandler(handler)
            .reUseReg(false)
            .topoLogicalSort()
            .skipDebug(true)
            .optimizeSynchronized(false)
            .printIR(false)
            .noCode(false)
            .skipExceptions(false)
            .dontSanitizeNames(true)
            .computeFrames(true)
            .to(jar.toPath())
        if (handler.hasException()) throw Fail("dex2jar could not convert ${apk.name}")
    }

    /** The jar's classes (without META-INF, whose signatures no longer match) plus the APK's `assets/`. */
    private fun addAssets(
        apk: File,
        jar: File,
        out: File,
    ) {
        ZipOutputStream(out.outputStream().buffered()).use { zout ->
            ZipInputStream(jar.inputStream().buffered()).use { zin ->
                generateSequence { zin.nextEntry }.filter { !it.name.startsWith("META-INF/") }.forEach {
                    zout.putNextEntry(ZipEntry(it.name))
                    zin.copyTo(zout)
                }
            }
            ZipInputStream(apk.inputStream().buffered()).use { zin ->
                generateSequence { zin.nextEntry }.filter { it.name.startsWith("assets/") && !it.isDirectory }.forEach {
                    zout.putNextEntry(ZipEntry(it.name))
                    zin.copyTo(zout)
                }
            }
        }
    }
}
