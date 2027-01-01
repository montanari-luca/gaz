package com.ardia.android.ui

import com.ardia.android.theme.appearanceOf
import com.ardia.mobile.NewTabBackground
import com.ardia.mobile.SettingKey
import com.ardia.mobile.SettingValue
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BackgroundChoiceTest {
    private class Saved(val values: MutableMap<SettingKey, SettingValue> = mutableMapOf()) : BackgroundSettings {
        override fun value(key: SettingKey): SettingValue = values[key] ?: SettingValue.Unset

        override fun set(key: SettingKey, value: SettingValue) {
            values[key] = value
        }
    }

    private val settings = Saved()
    private val choice = BackgroundChoice()
    private val ember = background("ember-sky")
    private val lagoon = background("lagoon")
    private val classic: (NewTabBackground) -> ThemeMatch? = { classicMatch(it, settings.text(SettingKey.CUSTOM_THEME), "#7A3E6B") }

    private fun background(id: String) = NewTabBackgrounds.all.single { it.id == id }

    private fun chosen(space: String?) = NewTabBackgrounds.chosen(settings.text(SettingKey.NEW_TAB_BACKGROUNDS), space)

    private fun suggestion(match: (NewTabBackground) -> ThemeMatch? = classic) = choice.suggestion(null, chosen(null), settings, match)

    @Test
    fun aNewInstallHasNoBackground() {
        assertNull(chosen(null))
        assertNull(chosen("work"))
        assertNull(suggestion())
    }

    @Test
    fun eachSpaceKeepsItsOwnBackground() {
        choice.choose(ember, "work", settings)
        choice.choose(lagoon, "home", settings)
        assertEquals(ember, chosen("work"))
        assertEquals(lagoon, chosen("home"))
        choice.choose(null, "work", settings)
        assertNull(chosen("work"))
        assertEquals(lagoon, chosen("home"))
    }

    @Test
    fun choosingNeverChangesTheThemeByItself() {
        choice.choose(lagoon, null, settings)
        assertTrue(suggestion() is BackgroundSuggestion.Match)
        assertEquals(setOf(SettingKey.NEW_TAB_BACKGROUNDS), settings.values.keys)
        choice.keepMine()
        assertNull(suggestion())
        assertEquals(setOf(SettingKey.NEW_TAB_BACKGROUNDS), settings.values.keys)
    }

    @Test
    fun matchingTwiceStillUndoesToTheFirstTheme() {
        settings.set(SettingKey.COLOR, SettingValue.Text("rose"))
        choice.choose(lagoon, null, settings)
        choice.match(suggestion() as BackgroundSuggestion.Match, settings)
        assertEquals(CUSTOM_CHOICE, settings.text(SettingKey.COLOR))
        assertNotNull(settings.text(SettingKey.CUSTOM_THEME))
        choice.choose(ember, null, settings)
        choice.match(suggestion() as BackgroundSuggestion.Match, settings)
        choice.undo((suggestion() as BackgroundSuggestion.Undo).matched, settings)
        assertEquals("rose", settings.text(SettingKey.COLOR))
        assertEquals(SettingValue.Unset, settings.value(SettingKey.CUSTOM_THEME))
        assertEquals(ember, chosen(null))
        assertNull(suggestion())
    }

    @Test
    fun changingTheThemeByHandWithdrawsTheUndo() {
        choice.choose(lagoon, null, settings)
        choice.match(suggestion() as BackgroundSuggestion.Match, settings)
        assertTrue(suggestion() is BackgroundSuggestion.Undo)
        settings.set(SettingKey.COLOR, SettingValue.Text("rose"))
        assertNull(suggestion())
    }

    @Test
    fun materialMatchesWithABuiltInColorAndGivesTheWallpaperColorsBack() {
        val material: (NewTabBackground) -> ThemeMatch? = { materialMatch(it, appearanceOf(settings.values), listOf("#B3261E")) }
        choice.choose(lagoon, null, settings)
        choice.match(suggestion(material) as BackgroundSuggestion.Match, settings)
        assertEquals(SettingValue.Bool(false), settings.value(SettingKey.DYNAMIC_COLORS))
        assertNull(settings.text(SettingKey.CUSTOM_THEME))
        choice.choose(lagoon, null, settings)
        val undo = suggestion(material) as BackgroundSuggestion.Undo
        choice.undo(undo.matched, settings)
        assertEquals(SettingValue.Unset, settings.value(SettingKey.COLOR))
        assertEquals(SettingValue.Unset, settings.value(SettingKey.DYNAMIC_COLORS))
    }
}
