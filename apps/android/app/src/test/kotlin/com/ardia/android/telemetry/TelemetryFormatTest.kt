package com.ardia.android.telemetry

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TelemetryFormatTest {
    @Test
    fun outcomeNamesFromReadingMapToTheirCounts() {
        assertEquals(Counted.PageSummariesPinched, CountedOutcomes.pageSummaryOpened("pinch"))
        assertEquals(listOf(Counted.PageSummariesExcerpts), CountedOutcomes.pageSummarySettled("excerpts"))
        assertEquals(listOf(Counted.PageSummariesOnDevice, Counted.PageSummariesChatGPTFallbacks), CountedOutcomes.pageSummarySettled("on_device", chatGPTFellBack = true))
        assertEquals(listOf(Counted.PageSummariesFailed), CountedOutcomes.pageSummarySettled("failed", chatGPTFellBack = true))
        assertEquals(emptyList<Counted>(), CountedOutcomes.pageSummarySettled("stopped"))
        assertEquals(listOf(Counted.BrowseAnswersOnDevice), CountedOutcomes.browseForMeSettled("on_device"))
        assertEquals(listOf(Counted.BrowseAnswersNeedChatGPT), CountedOutcomes.browseForMeSettled("needs_chatgpt"))
        assertEquals(listOf(Counted.BrowseChatGPTFallbacks), CountedOutcomes.browseForMeSettled("stopped", chatGPTFellBack = true))
        assertEquals(Counted.TalkToMeRouteFailed, CountedOutcomes.talkToMe("route_failed"))
        assertNull(CountedOutcomes.talkToMe("anything"))
        assertEquals(Counted.GeminiNanoWriteFailed, CountedOutcomes.geminiNanoMissing("write_failed"))
        assertNull(CountedOutcomes.geminiNanoMissing(null))
    }
}
