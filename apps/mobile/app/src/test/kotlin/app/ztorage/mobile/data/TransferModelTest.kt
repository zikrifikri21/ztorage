package app.ztorage.mobile.data

import org.junit.Assert.assertEquals
import org.junit.Test

class TransferModelTest {
    private val files = listOf(LinkFile("a.bin", 100), LinkFile("b.bin", 300))

    @Test fun startedWaitsForTheOtherDeviceAtZeroPercent() {
        val s = XferUi(files = files).started()
        assertEquals(Phase.Waiting, s.phase)
        assertEquals(400L, s.total)
        assertEquals(0f, s.fraction, 0f)
    }

    @Test fun firstProgressMovesFromWaitingToSending() {
        val s = XferUi(files = files).started().on(LinkEvent.Progress(100, 400, "a.bin", 5_000_000))
        assertEquals(Phase.Sending, s.phase)
        assertEquals(0.25f, s.fraction, 0.0001f)
    }

    @Test fun finishedIsOneHundredPercentAndFailedKeepsTheMessage() {
        assertEquals(1f, XferUi(files = files).started().on(LinkEvent.Finished).fraction, 0f)
        val f = XferUi(files = files).started().on(LinkEvent.Failed("device not reachable on this network"))
        assertEquals(Phase.Failed, f.phase)
        assertEquals("device not reachable on this network", f.error)
    }

    @Test fun zeroTotalNeverDividesByZero() {
        assertEquals(0f, XferUi().on(LinkEvent.Progress(0, 0, "", 0)).fraction, 0f)
    }

    @Test fun allBytesSentIsFinalizingNotHundredPercent() {
        val s = XferUi(files = files).started().on(LinkEvent.Progress(400, 400, "b.bin", 0))
        assertEquals(true, s.finalizing)
        assertEquals(.99f, s.fraction, 0.0001f)
    }

    @Test fun lateProgressAfterFinishedDoesNotReopenTheTransfer() {
        val s = XferUi(files = files).started().on(LinkEvent.Finished).on(LinkEvent.Progress(400, 400, "b.bin", 0))
        assertEquals(Phase.Done, s.phase)
    }

    @Test fun droppedLinkReconnectsAndProgressResumesInTheSameTransfer() {
        val cut = XferUi(files = files).started().on(LinkEvent.Progress(100, 400, "a.bin", 0)).on(LinkEvent.Reconnecting(1))
        assertEquals(Phase.Reconnecting, cut.phase)
        val back = cut.on(LinkEvent.Progress(200, 400, "a.bin", 0))
        assertEquals(Phase.Sending, back.phase)
        assertEquals(0.5f, back.fraction, 0.0001f)
    }
}
