package com.ardia.android.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import com.ardia.android.browse.Browser
import com.ardia.android.sync.AndroidSync
import com.ardia.android.theme.LocalSyncedLook
import com.ardia.android.theme.MaterialType
import com.ardia.android.theme.ThemeChoice
import com.ardia.android.theme.appearanceOf
import com.ardia.android.theme.themeAt
import com.ardia.design.Corners
import com.ardia.design.LocalProfileLook
import com.ardia.design.Radius
import com.ardia.design.Spacing
import com.ardia.mobile.BackgroundFrame
import com.ardia.mobile.BackgroundKind
import com.ardia.mobile.NewTabBackground
import com.ardia.mobile.SettingKey
import com.ardia.mobile.SettingValue
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

internal object BackgroundWords {
    const val title = "New Tab Background"
    const val none = "None"
    const val animated = "Animated"
    const val still = "Static"
    const val keepMine = "Keep Mine"
    const val matchTheme = "Match Theme"
    const val undo = "Undo"

    fun offer(name: String) = "Match your theme to $name?"

    fun matched(name: String) = "Your theme matches $name."

    fun eachSpace(name: String) = "For $name. Each Space keeps its own background."

    fun note(everySpace: Boolean, leavesMac: Boolean): String? = when {
        everySpace && leavesMac -> "This changes the theme in every Space and turns off Match My Mac."
        everySpace -> "This changes the theme in every Space."
        leavesMac -> "This turns off Match My Mac."
        else -> null
    }
}

private object BackgroundTiles {
    val narrowest = 96.dp
    val rest = 2.5.dp
    const val WIDTH = 110f
    const val HEIGHT = 176f
    const val FEWEST = 3
    const val MOST = 6
    const val STAR_SCALE = 0.5f
}

@Composable
internal fun NewTabBackgroundRow(browser: Browser, sync: AndroidSync?, open: () -> Unit) {
    val values by browser.store.settingValues.collectAsState()
    val snapshot by browser.snapshot.collectAsState()
    val space = shownProfile(syncedView(syncStateOf(sync)), snapshot.spaces)?.syncId
    val chosen = NewTabBackgrounds.chosen((values[SettingKey.NEW_TAB_BACKGROUNDS] as? SettingValue.Text)?.v1, space)
    SettingsGroup {
        item { SettingsNavRow(BackgroundWords.title, value = chosen?.name ?: BackgroundWords.none, onClick = open) }
    }
}

@Composable
internal fun NewTabBackgroundPane(browser: Browser, sync: AndroidSync?, back: (() -> Unit)?) {
    val values by browser.store.settingValues.collectAsState()
    val snapshot by browser.snapshot.collectAsState()
    val view = syncedView(syncStateOf(sync))
    val shownSpace = shownProfile(view, snapshot.spaces)
    val space = shownSpace?.syncId
    val sharesPhone = view?.profiles.orEmpty().size > 1
    val theme = remember(values) { appearanceOf(values) }
    val chosen = NewTabBackgrounds.chosen((values[SettingKey.NEW_TAB_BACKGROUNDS] as? SettingValue.Text)?.v1, space)
    val settings = remember(browser) { StoredBackgroundSettings(browser.store) }
    val choice = BackgroundChoice.shared
    val match = themeMatcher(theme)
    val suggestion = choice.suggestion(space, chosen, settings, match)
    val note = BackgroundWords.note(everySpace = sharesPhone, leavesMac = theme.color == null && view != null)
    SettingsFrame(
        title = BackgroundWords.title,
        back = back,
        close = null,
        bottomBar = { SuggestionCard(suggestion, note, onKeep = choice::keepMine, onMatch = { choice.match(it, settings) }, onUndo = { choice.undo(it, settings) }) },
    ) {
        BackgroundGallery(chosen, footer = if (sharesPhone) shownSpace?.name?.let(BackgroundWords::eachSpace) else null) { choice.choose(it, space, settings) }
    }
}

@Composable
private fun themeMatcher(choice: ThemeChoice): (NewTabBackground) -> ThemeMatch? {
    val look = LocalProfileLook.current
    val synced = LocalSyncedLook.current
    val scheme = MaterialTheme.colorScheme
    return remember(choice, look, synced, scheme) {
        { background ->
            if (choice.material) {
                materialMatch(background, choice, listOf(scheme.primary.rgbHex()))
            } else {
                classicMatch(background, choice.themeAt(false, synced)?.json, look.swatchColor.rgbHex())
            }
        }
    }
}

@Composable
internal fun BackgroundGallery(chosen: NewTabBackground?, footer: String?, onPick: (NewTabBackground?) -> Unit) {
    SettingsGroup(footer = footer) {
        item { SettingsCheckRow(BackgroundWords.none, chosen == null) { onPick(null) } }
    }
    for ((title, kind) in listOf(BackgroundWords.animated to BackgroundKind.ANIMATED, BackgroundWords.still to BackgroundKind.STILL)) {
        SettingsGroup(header = title) {
            custom { BackgroundGrid(NewTabBackgrounds.all.filter { it.kind == kind }, chosen, onPick) }
        }
    }
}

@Composable
private fun BackgroundGrid(backgrounds: List<NewTabBackground>, chosen: NewTabBackground?, onPick: (NewTabBackground?) -> Unit) {
    BoxWithConstraints(Modifier.fillMaxWidth().padding(Spacing.small)) {
        val perRow = (maxWidth / BackgroundTiles.narrowest).toInt().coerceIn(BackgroundTiles.FEWEST, BackgroundTiles.MOST)
        Column(Modifier.selectableGroup(), verticalArrangement = Arrangement.spacedBy(Spacing.small)) {
            backgrounds.chunked(perRow).forEach { row ->
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Spacing.tight)) {
                    row.forEach { background -> BackgroundTile(background, background == chosen, Modifier.weight(1f)) { onPick(background) } }
                    repeat(perRow - row.size) { Spacer(Modifier.weight(1f)) }
                }
            }
        }
    }
}

@Composable
private fun BackgroundTile(background: NewTabBackground, selected: Boolean, modifier: Modifier, onPick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Column(
        modifier.clip(Corners.field).selectable(selected, role = Role.RadioButton, onClick = onPick).padding(bottom = Spacing.hairline),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Spacing.hairline),
    ) {
        Box(Modifier.border(BackgroundTiles.rest, if (selected) scheme.primary else Color.Transparent, Corners.field).padding(Spacing.hairline)) {
            BackgroundThumbnail(background, Modifier.fillMaxWidth().aspectRatio(BackgroundTiles.WIDTH / BackgroundTiles.HEIGHT).clip(Corners.tile))
        }
        Text(background.name, style = MaterialType.labelMedium, color = if (selected) scheme.onSurface else scheme.onSurfaceVariant, textAlign = TextAlign.Center)
    }
}

private val drawnThumbnails = mutableMapOf<String, ImageBitmap>()

@Composable
private fun BackgroundThumbnail(background: NewTabBackground, modifier: Modifier) {
    val scale = LocalDensity.current.density
    var picture by remember(background.id) { mutableStateOf(drawnThumbnails[background.id]) }
    LaunchedEffect(background.id) {
        if (picture != null) return@LaunchedEffect
        val frame = BackgroundFrame(BackgroundTiles.WIDTH, BackgroundTiles.HEIGHT, scale, NewTabBackgrounds.STILL, null)
        val drawn = withContext(Dispatchers.Default) { coreScenes.draw(background.id, frame, null)?.picture?.image() } ?: return@LaunchedEffect
        drawnThumbnails[background.id] = drawn
        picture = drawn
    }
    Canvas(modifier.background(MaterialTheme.colorScheme.surfaceContainerHighest).clearAndSetSemantics { }) {
        picture?.let {
            drawImage(it, dstSize = IntSize(size.width.roundToInt(), size.height.roundToInt()))
            stars(background.stars, scale = BackgroundTiles.STAR_SCALE)
        }
    }
}

@Composable
internal fun SuggestionCard(
    suggestion: BackgroundSuggestion?,
    note: String?,
    onKeep: () -> Unit,
    onMatch: (BackgroundSuggestion.Match) -> Unit,
    onUndo: (MatchedTheme) -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    AnimatedContent(
        suggestion,
        modifier = Modifier.fillMaxWidth(),
        transitionSpec = { fadeIn(BrowserMotion.fade.spec()) togetherWith fadeOut(BrowserMotion.fade.spec()) },
        contentAlignment = Alignment.BottomCenter,
        label = "backgroundSuggestion",
    ) { shown ->
        if (shown == null) return@AnimatedContent
        Box(Modifier.fillMaxWidth().windowInsetsPadding(WindowInsets.navigationBars).padding(horizontal = Spacing.page, vertical = Spacing.tight), contentAlignment = Alignment.Center) {
            Surface(
                modifier = Modifier.widthIn(max = 480.dp).fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
                shape = Corners.of(Radius.panel),
                color = scheme.surfaceBright,
                shadowElevation = liftOf(6.dp),
                border = flatEdge(),
            ) {
                when (shown) {
                    is BackgroundSuggestion.Match -> Column(Modifier.padding(Spacing.page), verticalArrangement = Arrangement.spacedBy(Spacing.small)) {
                        Column(verticalArrangement = Arrangement.spacedBy(Spacing.hairline)) {
                            Text(BackgroundWords.offer(shown.background.name), style = MaterialType.bodyLarge, color = scheme.onSurface)
                            if (note != null) Text(note, style = MaterialType.bodyMedium, color = scheme.onSurfaceVariant)
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(Spacing.tight)) {
                            OutlinedButton(onClick = onKeep, modifier = Modifier.weight(1f)) { Text(BackgroundWords.keepMine) }
                            Button(onClick = { onMatch(shown) }, modifier = Modifier.weight(1f)) { Text(BackgroundWords.matchTheme) }
                        }
                    }
                    is BackgroundSuggestion.Undo -> Row(Modifier.padding(start = Spacing.page, end = Spacing.tight, top = Spacing.hairline, bottom = Spacing.hairline), verticalAlignment = Alignment.CenterVertically) {
                        Text(BackgroundWords.matched(shown.matched.background.name), modifier = Modifier.weight(1f), style = MaterialType.bodyLarge, color = scheme.onSurface)
                        TextButton(onClick = { onUndo(shown.matched) }) { Text(BackgroundWords.undo) }
                    }
                }
            }
        }
    }
}
