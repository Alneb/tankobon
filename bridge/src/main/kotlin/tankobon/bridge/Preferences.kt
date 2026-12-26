// A source's own settings, as it builds them for Android's settings screen. They are kept where the source looks for
// them: its SharedPreferences in the sidecar's data folder.
package tankobon.bridge

import android.app.Application
import androidx.preference.CheckBoxPreference
import androidx.preference.DialogPreference
import androidx.preference.EditTextPreference
import androidx.preference.ListPreference
import androidx.preference.MultiSelectListPreference
import androidx.preference.Preference
import androidx.preference.PreferenceScreen
import androidx.preference.TwoStatePreference
import eu.kanade.tachiyomi.source.ConfigurableSource
import eu.kanade.tachiyomi.source.Source
import eu.kanade.tachiyomi.source.sourcePreferences
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import uy.kohesive.injekt.Injekt
import uy.kohesive.injekt.api.get

object Preferences {
    fun list(source: Source): JsonArray = JsonArray(screen(source).map(::one))

    /** Changes the setting at [index] of the list, if the source agrees to the new value. */
    fun set(
        source: Source,
        index: Int,
        value: JsonElement,
    ) {
        val p = screen(source).getOrNull(index) ?: throw Extensions.Fail("this source has no setting $index")
        val new: Any =
            when (p) {
                is TwoStatePreference -> value.jsonPrimitive.boolean
                is MultiSelectListPreference -> value.jsonArray.map { it.jsonPrimitive.content }.toSet()
                else -> value.jsonPrimitive.content
            }
        if (p.callChangeListener(new)) p.saveNewValue(new)
    }

    private fun screen(source: Source): List<Preference> {
        val s = source as? ConfigurableSource ?: return emptyList()
        val screen = PreferenceScreen(Injekt.get<Application>())
        screen.sharedPreferences = s.sourcePreferences()
        s.setupPreferenceScreen(screen)
        return screen.preferences
    }

    private fun json(v: Any?): JsonElement =
        when (v) {
            null -> JsonNull
            is Boolean -> JsonPrimitive(v)
            is Collection<*> -> JsonArray(v.map { JsonPrimitive(it.toString()) })
            else -> JsonPrimitive(v.toString())
        }

    private fun texts(v: Array<CharSequence>?) = JsonArray(v.orEmpty().map { JsonPrimitive(it.toString()) })

    private fun one(p: Preference): JsonObject =
        buildJsonObject {
            put(
                "type",
                when (p) {
                    is CheckBoxPreference -> "checkbox"
                    is TwoStatePreference -> "switch"
                    is MultiSelectListPreference -> "multi"
                    is ListPreference -> "list"
                    is EditTextPreference -> "text"
                    else -> "other"
                },
            )
            put("key", p.key)
            put("title", p.title?.toString())
            put("summary", p.summary?.toString())
            put("enabled", p.isEnabled)
            put("visible", p.visible)
            put("default", json(p.defaultValue))
            put("value", json(p.currentValue))
            if (p is DialogPreference) {
                put("dialog_title", p.dialogTitle?.toString())
                put("dialog_message", p.dialogMessage?.toString())
            }
            if (p is EditTextPreference) put("text", p.text)
            if (p is ListPreference) {
                put("entries", texts(p.entries))
                put("entry_values", texts(p.entryValues))
            }
            if (p is MultiSelectListPreference) {
                put("entries", texts(p.entries))
                put("entry_values", texts(p.entryValues))
            }
        }
}
