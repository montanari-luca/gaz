package com.ardia.android.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.ardia.android.core.CoreStore
import com.ardia.android.theme.ThemeChoice
import com.ardia.android.theme.usesWallpaper
import com.ardia.mobile.NewTabBackground
import com.ardia.mobile.SettingKey
import com.ardia.mobile.SettingValue
import com.ardia.mobile.backgroundPreset
import com.ardia.mobile.backgroundTheme
import com.ardia.mobile.withBackgroundForSpace

internal interface BackgroundSettings {
    fun value(key: SettingKey): SettingValue

    fun set(key: SettingKey, value: SettingValue)

    fun text(key: SettingKey): String? = (value(key) as? SettingValue.Text)?.v1
}

internal class StoredBackgroundSettings(private val store: CoreStore) : BackgroundSettings {
    override fun value(key: SettingKey): SettingValue = store.settingValues.value[key] ?: SettingValue.Unset

    override fun set(key: SettingKey, value: SettingValue) = store.set(key, value)
}

internal data class ThemeMatch(val changes: Map<SettingKey, SettingValue>)

internal data class MatchedTheme(val background: NewTabBackground, val before: Map<SettingKey, SettingValue>, val after: Map<SettingKey, SettingValue>)

internal sealed interface BackgroundSuggestion {
    data class Match(val background: NewTabBackground, val theme: ThemeMatch) : BackgroundSuggestion

    data class Undo(val matched: MatchedTheme) : BackgroundSuggestion
}

internal fun classicMatch(background: NewTabBackground, theme: String?, swatch: String): ThemeMatch? =
    runCatching { backgroundTheme(background.id, theme, swatch) }.getOrNull()?.let {
        ThemeMatch(mapOf(SettingKey.CUSTOM_THEME to SettingValue.Text(it), SettingKey.COLOR to SettingValue.Text(CUSTOM_CHOICE)))
    }

internal fun materialMatch(background: NewTabBackground, choice: ThemeChoice, shown: List<String>): ThemeMatch? =
    runCatching { backgroundPreset(background.id, shown) }.getOrNull()
        ?.takeIf { it != choice.color || choice.usesWallpaper() }
        ?.let { ThemeMatch(mapOf(SettingKey.COLOR to SettingValue.Text(it), SettingKey.DYNAMIC_COLORS to SettingValue.Bool(false))) }

internal class BackgroundChoice {
    private data class Offer(val background: NewTabBackground, val space: String?)

    private var offered by mutableStateOf<Offer?>(null)
    private var matched by mutableStateOf<MatchedTheme?>(null)

    fun choose(background: NewTabBackground?, space: String?, settings: BackgroundSettings) {
        val choices = runCatching { withBackgroundForSpace(settings.text(SettingKey.NEW_TAB_BACKGROUNDS), space, background?.id) }.getOrNull() ?: return
        settings.set(SettingKey.NEW_TAB_BACKGROUNDS, SettingValue.Text(choices))
        offered = background?.let { Offer(it, space) }
    }

    fun keepMine() {
        offered = null
    }

    fun suggestion(space: String?, chosen: NewTabBackground?, settings: BackgroundSettings, match: (NewTabBackground) -> ThemeMatch?): BackgroundSuggestion? {
        offered?.takeIf { it.space == space && it.background == chosen }?.let { offer ->
            match(offer.background)?.let { return BackgroundSuggestion.Match(offer.background, it) }
        }
        return matched?.takeIf { it.holds(settings) }?.let { BackgroundSuggestion.Undo(it) }
    }

    fun match(suggestion: BackgroundSuggestion.Match, settings: BackgroundSettings) {
        val earlier = matched?.takeIf { it.holds(settings) }?.before.orEmpty()
        val changes = suggestion.theme.changes
        val before = changes.keys.associateWith(settings::value) + earlier
        changes.forEach(settings::set)
        offered = null
        matched = MatchedTheme(suggestion.background, before, changes.keys.associateWith(settings::value))
    }

    fun undo(match: MatchedTheme, settings: BackgroundSettings) {
        match.before.forEach(settings::set)
        offered = null
        matched = null
    }

    private fun MatchedTheme.holds(settings: BackgroundSettings) = after.all { (key, value) -> settings.value(key) == value }

    companion object {
        val shared = BackgroundChoice()
    }
}
