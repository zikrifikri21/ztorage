package app.ztorage.mobile.data

/** What the transfer screen shows. Pure, so the progress rules are unit-tested without a device. */
enum class Phase { Ready, Waiting, Sending, Reconnecting, Done, Failed }

data class XferUi(
    val phase: Phase = Phase.Ready,
    val files: List<LinkFile> = emptyList(),
    val done: Long = 0,
    val total: Long = 0,
    val file: String = "",
    val speedBps: Long = 0,
    val error: String = "",
) {
    /** All bytes are on the wire but the other device is still verifying and saving: not finished yet. */
    val finalizing: Boolean get() = phase == Phase.Sending && total > 0 && done >= total

    /** Never 100% until the engine says Finished. */
    val fraction: Float get() = if (phase == Phase.Done) 1f else if (total > 0) (done.toDouble() / total).coerceIn(0.0, .99).toFloat() else 0f

    /** Sending starts as Waiting: nothing moves until the other device accepts, and the screen has to say so. */
    fun started() = copy(phase = Phase.Waiting, done = 0, total = files.sumOf { it.size }, error = "")

    fun on(e: LinkEvent): XferUi = if (phase == Phase.Done || phase == Phase.Failed) this else when (e) { // a finished transfer stays finished
        is LinkEvent.Progress -> copy(phase = Phase.Sending, done = e.done, total = e.total, file = e.file, speedBps = e.speedBps)
        LinkEvent.Finished -> copy(phase = Phase.Done, done = total, speedBps = 0)
        is LinkEvent.Failed -> copy(phase = Phase.Failed, error = e.message)
        is LinkEvent.Reconnecting -> if (phase == Phase.Ready) this else copy(phase = Phase.Reconnecting, speedBps = 0)
        is LinkEvent.Offer -> this
    }
}
