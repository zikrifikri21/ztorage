package app.ztorage.mobile.ui.screens

import android.content.Context
import android.graphics.RenderEffect
import android.graphics.RuntimeShader
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.DocumentsContract
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PointMode
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.asComposeRenderEffect
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.ztorage.mobile.R
import app.ztorage.mobile.data.LinkFile
import app.ztorage.mobile.data.LinkRepository
import app.ztorage.mobile.data.Phase
import app.ztorage.mobile.data.XferUi
import app.ztorage.mobile.ui.components.formatSize
import app.ztorage.mobile.ui.copyToCache
import app.ztorage.mobile.ui.theme.Lime
import java.io.File
import kotlin.math.abs
import kotlin.math.exp
import androidx.compose.ui.graphics.toArgb
import kotlin.math.hypot
import kotlin.math.min
import kotlin.math.sin
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Where accepted files land. */
fun receiveDir(): String = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), "Ztorage").apply { mkdirs() }.path

/** Real path for documents on shared storage (we hold all-files access), else a cache copy. */
private fun pathOf(ctx: Context, uri: Uri): String? {
    if (uri.authority == "com.android.externalstorage.documents") {
        val (vol, rel) = DocumentsContract.getDocumentId(uri).split(":", limit = 2).let { it[0] to it.getOrElse(1) { "" } }
        if (vol == "primary" && rel.isNotEmpty()) File(Environment.getExternalStorageDirectory(), rel).takeIf { it.isFile }?.let { return it.path }
    }
    return copyToCache(ctx, uri) // ponytail: copies big files from cloud/other providers; hand the engine an fd to avoid it
}

/**
 * Glass lens from UI-Transfer.html: three merged circles (polynomial smooth-min), wobbling edge, refraction with a little colour dispersion,
 * soft shadow, rainbow arc while swiping. Lengths are px*[uS] (density). Pixels outside [uBox] return at once, so it costs almost nothing
 * away from the lens. The wobble (atan + 3 sin per sdf call) only runs while the lens moves. Needs Android 13+.
 */
private const val LENS = """
uniform shader uBg;
uniform float uS; uniform float uWob; uniform float uTime; uniform float uDark; uniform float uGlow;
uniform float4 uBox;
uniform float3 uA; uniform float3 uB; uniform float3 uC;
float smin(float a, float b, float k) { float h = clamp(.5 + .5 * (b - a) / k, 0., 1.); return mix(b, a, h) - k * h * (1. - h); }
float sdf(float2 p) {
  float d = smin(smin(length(p - uA.xy) - uA.z, length(p - uB.xy) - uB.z, 30. * uS), length(p - uC.xy) - uC.z, 30. * uS);
  if (uWob > .0005) { float g = atan(p.y - uA.y, p.x - uA.x + 1e-4); d -= uWob * (sin(2. * g + uTime * 9.) + .6 * sin(3. * g - uTime * 12.) + .3 * sin(5. * g + uTime * 15.)); }
  return d;
}
half4 main(float2 p) {
  float3 o = uBg.eval(p).rgb;
  if (p.x < uBox.x || p.y < uBox.y || p.x > uBox.z || p.y > uBox.w) return half4(half3(o), 1.);
  float d = sdf(p);
  o *= 1. - .09 * exp(-max(d - 4. * uS, 0.) / (14. * uS)) * step(0., d);
  if (d < 1.5 * uS) {
    float2 n = normalize(float2(sdf(p + float2(uS, 0.)) - sdf(p - float2(uS, 0.)), sdf(p + float2(0., uS)) - sdf(p - float2(0., uS))) + 1e-5);
    float depth = clamp(-d / (uA.z * .55), 0., 1.);
    float edge = pow(1. - depth, 2.5);
    float2 base = uA.xy + (p - uA.xy) * .88;
    float2 off = -n * edge * min(uA.z * .75, 90. * uS) * mix(.12, 1., smoothstep(220. * uS, 110. * uS, uA.z));
    float3 c = float3(uBg.eval(base + off * 1.22).r, uBg.eval(base + off).g, uBg.eval(base + off * .78).b);
    c = mix(c, float3(1.), .06 * uDark + .08);                 // body tint so the glass reads on a flat background
    if (uGlow > .01) {
      float2 q = (p - uA.xy) / uA.z;
      float r = length(q - float2(0., -.38));
      float low = smoothstep(-.05, .55, q.y);
      c = mix(c, float3(.35, .85, .9), uGlow * low * exp(-pow((r - .78) * 11., 2.)));
      c = mix(c, float3(.06, .12, .95), uGlow * low * exp(-pow((r - .95) * 11., 2.)));
      c = mix(c, float3(.75, .55, 1.), uGlow * low * .7 * exp(-pow((r - 1.14) * 9., 2.)));
    }
    float light = dot(n, normalize(float2(-.5, -.85)));
    c += edge * edge * (.16 * max(light, 0.) + .08 * max(-light, 0.));
    c += (.14 * uDark - .07 * (1. - uDark)) * smoothstep(3. * uS, 0., abs(d + 1.5 * uS));
    o = mix(c, o, smoothstep(-1. * uS, 1. * uS, d));
  }
  return half4(half3(o), 1.);
}
"""

private class Body(var x: Float = 0f, var y: Float = 0f, var r: Float = 0f, var vx: Float = 0f, var vy: Float = 0f, var vr: Float = 0f)
private class Ball(var x: Float, var y: Float, val r: Float, val icon: android.graphics.drawable.Drawable, val tint: Color, val ph: Float, var vx: Float = 0f, var vy: Float = 0f, var ax: Float = 0f, var ay: Float = 0f)
/** Hugeicons (the app's own vector set) by file type. */
private fun iconRes(name: String, isDir: Boolean) = if (isDir) R.drawable.ic_folder else when (name.substringAfterLast('.', "").lowercase()) {
    "png", "jpg", "jpeg", "gif", "webp", "heic" -> R.drawable.ic_image
    "mov", "mp4", "mkv", "webm" -> R.drawable.ic_video
    "mp3", "wav", "flac", "m4a" -> R.drawable.ic_audio
    "zip", "rar", "7z" -> R.drawable.ic_file_zip
    else -> R.drawable.ic_file
}
private class Bubble(var x: Float, var y: Float, val vx: Float, val vy: Float, val r: Float, var life: Float, val color: Color)

/** Spring physics for the lens and its two trailing blobs, plus the bubbles it throws while sending. */
private class Sim {
    val a = Body(); val b = Body(); val c = Body()
    var wob = 0f; var swipe = 0f; var seeded = false
    var dragging = false; var dx = 0f; var dy = 0f; var dy0 = 0f
    val bubbles = ArrayList<Bubble>(); var spawn = 0f
    val balls = ArrayList<Ball>()

    /** One glass ball per file (max 12), popped out of the lens; size follows file size. */
    fun setFiles(ctx: Context, files: List<LinkFile>, dens: Float, palette: List<Color>, ink: Int) {
        balls.clear()
        files.take(8).forEachIndexed { i, f ->
            balls += Ball(a.x, a.y, (26f + minOf(20f, f.size / 1048576f / 3f)) * dens, androidx.core.content.ContextCompat.getDrawable(ctx, iconRes(f.name, f.isDir))!!.mutate().apply { setTint(ink) }, palette[i % palette.size], i * 1.7f)
        }
    }

    private fun moveBalls(dt: Float, w: Float, h: Float, dens: Float, phase: Phase, now: Float) {
        val n = balls.size
        val rMax = balls.maxOfOrNull { it.r } ?: return
        val perRow = if (phase == Phase.Ready) 4 else 5
        balls.forEachIndexed { i, b ->
            val row = i / perRow; val cnt = minOf(perRow, n - row * perRow)
            val col = i % perRow
            b.ax = w / 2 + (col - (cnt - 1) / 2f) * rMax * 2.3f
            b.ay = (if (phase == Phase.Ready) h * .50f - row * rMax * 2.3f else h * .10f + row * rMax * 2.3f) + sin(now * 1.6f + b.ph) * 5f * dens
            b.vx += ((b.ax - b.x) * 38f - b.vx * 7f) * dt; b.x += b.vx * dt
            b.vy += ((b.ay - b.y) * 38f - b.vy * 7f) * dt; b.y += b.vy * dt
        }
    }

    private fun spring(o: Body, tx: Float, ty: Float, tr: Float, dt: Float) {
        o.vx += ((tx - o.x) * 150f - o.vx * 11f) * dt; o.x += o.vx * dt
        o.vy += ((ty - o.y) * 150f - o.vy * 11f) * dt; o.y += o.vy * dt
        o.vr += ((tr - o.r) * 150f - o.vr * 11f) * dt; o.r += o.vr * dt
    }

    fun step(dt: Float, w: Float, h: Float, dens: Float, phase: Phase, now: Float, palette: List<Color>) {
        val ready = phase == Phase.Ready
        val want = if (ready && dragging) ((dy0 - dy) / (h * .32f)).coerceIn(0f, 1f) else 0f
        swipe += (want - swipe) * min(1f, dt * 14f)
        val e = swipe * swipe * (3f - 2f * swipe)
        val tx: Float; val ty: Float; val tr: Float
        when (phase) {
            Phase.Ready -> {
                val r0 = w * .62f; val y0 = h - 200f * dens + r0
                tx = w / 2 + (dx - w / 2) * e; ty = y0 + (h * .55f - y0) * e; tr = r0 + (w * .24f - r0) * e
            }
            Phase.Waiting, Phase.Sending, Phase.Reconnecting -> { tx = w / 2; ty = h * .40f + sin(now * 1.4f) * 3f * dens; tr = w * .20f }
            Phase.Done -> { tx = w / 2; ty = h * .40f; tr = w * .13f }
            Phase.Failed -> { tx = w / 2; ty = h * .40f; tr = w * .11f }
        }
        // once past Ready the lens is a toy: hold it and it follows the finger and wobbles, let go and it springs home
        val grab = !ready && dragging
        if (!seeded) { for (o in listOf(a, b, c)) { o.x = tx; o.y = ty; o.r = tr }; seeded = true }
        if (grab) spring(a, dx, dy - 30f * dens, 78f * dens, dt) else spring(a, tx, ty, tr, dt)
        val f = min(1f, dt * 9f)
        b.x += (a.x - b.x) * f; b.y += (a.y - b.y) * f; b.r = a.r * .68f
        c.x += (b.x - c.x) * f; c.y += (b.y - c.y) * f; c.r = a.r * .45f
        wob = maxOf(wob * exp(-2.5f * dt), min(1f, hypot(a.vx, a.vy) / (700f * dens)))

        if (phase == Phase.Sending) {
            spawn += dt
            if (spawn > .12f) {
                spawn = 0f
                val k = (Math.random().toFloat() - .5f)
                bubbles += Bubble(a.x + k * a.r, a.y - a.r * .3f, k * 120f * dens, -(140f + Math.random().toFloat() * 160f) * dens, (8f + Math.random().toFloat() * 14f) * dens, 1.8f, palette.random())
            }
        }
        moveBalls(dt, w, h, dens, phase, now)
        val it = bubbles.iterator()
        while (it.hasNext()) { val bb = it.next(); bb.x += bb.vx * dt; bb.y += bb.vy * dt; bb.life -= dt; if (bb.life <= 0f) it.remove() }
    }
}


/** Translucent glass disc shared by file balls and spray, so they always match. */
private val INK_LIGHT = Color(0xFF1B2230)
private fun DrawScope.glassDisc(x: Float, y: Float, r: Float, dens: Float, dark: Boolean, a: Float = 1f) {
    val c = Offset(x, y)
    // same look as the swap lens: faint body tint, brighter edge toward the top-left light, thin rim, no gloss blob
    // on a light stage white glass vanishes, so the glass is tinted dark there (like the lens's own darker rim)
    val ink = if (dark) Color.White else INK_LIGHT; val k = if (dark) 1f else .8f
    drawCircle(Brush.radialGradient(0f to ink.copy(alpha = .10f * k * a), .72f to ink.copy(alpha = .12f * k * a), 1f to ink.copy(alpha = .26f * k * a), center = c, radius = r), r, c)
    drawCircle(Brush.linearGradient(listOf(ink.copy(alpha = .45f * a), ink.copy(alpha = .12f * a)), Offset(x - r, y - r), Offset(x + r, y + r)), r, c, style = Stroke(1.6f * dens))
}

/** A textured stage (gradient, soft colour blobs, dot grid) so the lens has something to bend; balls and spray are part of it. */
private fun DrawScope.stage(sim: Sim, dots: List<Offset>, dens: Float, bg: Color, tint: Color, fg: Color, palette: List<Color>, dark: Boolean) {
    drawRect(Brush.verticalGradient(listOf(bg, bg.copy(red = bg.red * .85f + tint.red * .15f, green = bg.green * .85f + tint.green * .15f, blue = bg.blue * .85f + tint.blue * .15f))))
    palette.forEachIndexed { i, c ->
        val cx = size.width * (.15f + .35f * i); val cy = size.height * (.22f + .28f * i)
        drawCircle(Brush.radialGradient(listOf(c.copy(alpha = .32f), Color.Transparent), Offset(cx, cy), size.width * .65f), size.width * .65f, Offset(cx, cy))
    }
    drawPoints(dots, PointMode.Points, fg.copy(alpha = .16f), 2.2f * dens, StrokeCap.Round)
    for (bb in sim.bubbles) glassDisc(bb.x, bb.y, bb.r, dens, dark, (bb.life / 1.8f).coerceIn(0f, 1f))
    for (b in sim.balls) {
        glassDisc(b.x, b.y, b.r, dens, dark)
        val h = (b.r * .5f).toInt()
        b.icon.setBounds((b.x - h).toInt(), (b.y - h).toInt(), (b.x + h).toInt(), (b.y + h).toInt())
        b.icon.draw(drawContext.canvas.nativeCanvas)
    }
}

/**
 * Transfer screen: a glass lens on a coloured stage. Pick files, swipe up (or press Send), then it says whether it is waiting for the other
 * device to accept or how far along it is. Receiving ([incoming] != null) opens straight on progress.
 */
@Composable
fun TransferScreen(link: LinkRepository, peerId: String, peerName: String, incoming: List<LinkFile>?, preset: List<String>? = null, onClose: () -> Unit) {
    val ctx = LocalContext.current
    val dens = LocalDensity.current.density
    val scope = rememberCoroutineScope()
    val cs = MaterialTheme.colorScheme
    val dark = cs.background.luminance() < .5f
    val receiving = incoming != null
    var ui by remember { mutableStateOf(if (incoming != null) XferUi(files = incoming).started().copy(phase = Phase.Sending) else XferUi()) }
    var paths by remember { mutableStateOf(preset.orEmpty()) }
    // files chosen in Home/Files arrive as paths: show what will be sent (folders are summed) before anything moves
    LaunchedEffect(preset) {
        if (preset != null) ui = XferUi(files = withContext(Dispatchers.IO) { preset.map { File(it).let { f -> LinkFile(f.name, if (f.isDirectory) f.walkTopDown().filter { x -> x.isFile }.sumOf { x -> x.length() } else f.length(), f.isDirectory) } } })
    }
    var size by remember { mutableStateOf(IntSize.Zero) }
    val sim = remember { Sim() }
    var frame by remember { mutableLongStateOf(0L) }
    val phase by rememberUpdatedState(ui.phase)
    val palette = listOf(cs.primary, Color(0xFF2D8AE6), Lime)

    LaunchedEffect(Unit) { link.events.collect { ui = ui.on(it) } }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) scope.launch {
            val picked = withContext(Dispatchers.IO) { uris.mapNotNull { pathOf(ctx, it) } }
            paths = picked
            ui = XferUi(files = picked.map { File(it).let { f -> LinkFile(f.name, f.length()) } })
        }
    }
    fun choose() = picker.launch(arrayOf("*/*"))
    fun send() {
        if (paths.isEmpty()) return choose()
        ui = ui.started()
        val p = paths
        scope.launch(Dispatchers.IO) { link.send(peerId, p) }
    }

    LaunchedEffect(Unit) {
        var last = 0L
        while (true) {
            val settled = (phase == Phase.Done || phase == Phase.Failed) && !sim.dragging && abs(sim.a.vx) + abs(sim.a.vy) + abs(sim.a.vr) < 2f && sim.bubbles.isEmpty()
            if (settled) { delay(250); last = 0L; continue }   // nothing moves once finished: stop burning frames
            withFrameNanos { t ->
            val dt = if (last == 0L) .016f else ((t - last) / 1e9f).coerceAtMost(.033f)
            last = t
            if (size.width > 0) sim.step(dt, size.width.toFloat(), size.height.toFloat(), dens, phase, t / 1e9f, palette)
            frame = t
            }
        }
    }
    LaunchedEffect(ui.files, size.width > 0, dark) { if (size.width > 0) sim.setFiles(ctx, ui.files, dens, palette, if (dark) android.graphics.Color.WHITE else INK_LIGHT.toArgb()) }
    val dots = remember(size) {
        val gap = 30f * dens
        buildList { var y = gap / 2; while (y < size.height) { var x = gap / 2; while (x < size.width) { add(Offset(x, y)); x += gap }; y += gap } }
    }
    val shader = remember { if (Build.VERSION.SDK_INT >= 33) RuntimeShader(LENS) else null }

    Box(Modifier.fillMaxSize().onSizeChanged { size = it }.background(cs.background)) {
        // stage, text and buttons share ONE layer, so the lens bends them all (not just the background)
        Box(Modifier.fillMaxSize().graphicsLayer {
                frame // read: re-runs every frame
                if (Build.VERSION.SDK_INT >= 33 && shader != null && size.width > 0) {
                    val pad = 70f * dens
                    shader.setFloatUniform("uBox",
                        minOf(sim.a.x - sim.a.r, sim.b.x - sim.b.r, sim.c.x - sim.c.r) - pad, minOf(sim.a.y - sim.a.r, sim.b.y - sim.b.r, sim.c.y - sim.c.r) - pad,
                        maxOf(sim.a.x + sim.a.r, sim.b.x + sim.b.r, sim.c.x + sim.c.r) + pad, maxOf(sim.a.y + sim.a.r, sim.b.y + sim.b.r, sim.c.y + sim.c.r) + pad)
                    shader.setFloatUniform("uS", dens); shader.setFloatUniform("uWob", min(sim.a.r, 90f * dens) * (.012f + .065f * sim.wob))
                    shader.setFloatUniform("uTime", frame / 1e9f % 400f); shader.setFloatUniform("uDark", if (dark) 1f else 0f)
                    shader.setFloatUniform("uGlow", if (phase == Phase.Ready) (sim.swipe * 2.2f).coerceAtMost(1f) else 0f)
                    shader.setFloatUniform("uA", sim.a.x, sim.a.y, maxOf(sim.a.r, 1f)); shader.setFloatUniform("uB", sim.b.x, sim.b.y, maxOf(sim.b.r, 1f))
                    shader.setFloatUniform("uC", sim.c.x, sim.c.y, maxOf(sim.c.r, 1f))
                    renderEffect = RenderEffect.createRuntimeShaderEffect(shader, "uBg").asComposeRenderEffect()
                }
}) {
        Canvas(Modifier.fillMaxSize()) {
            frame
            stage(sim, dots, dens, cs.background, cs.primary, cs.onBackground, palette, dark)
            if (Build.VERSION.SDK_INT < 33) for (o in listOf(sim.c, sim.b, sim.a)) { // no shader: a plain frosted circle
                drawCircle(Color.White.copy(alpha = .10f), o.r, Offset(o.x, o.y)); drawCircle(Color.White.copy(alpha = .35f), o.r, Offset(o.x, o.y), style = Stroke(2f * dens))
            }
        }
        // swipe up anywhere (Ready) works as "send"; the buttons below do the same for people who don't find the gesture
        Box(Modifier.fillMaxSize().pointerInput(Unit) {
            detectDragGestures(
                onDragStart = {
                    // Ready: anywhere. Otherwise only a grab on the lens itself counts
                    if (phase == Phase.Ready || hypot(it.x - sim.a.x, it.y - sim.a.y) < sim.a.r + 40f * dens) { sim.dragging = true; sim.dx = it.x; sim.dy = it.y; sim.dy0 = it.y }
                },
                onDrag = { change, _ -> sim.dx = change.position.x; sim.dy = change.position.y },
                onDragEnd = { sim.dragging = false; if (phase == Phase.Ready && sim.swipe > .4f) send() },
                onDragCancel = { sim.dragging = false },
            )
        })

        val title: String; val sub: String
        val big = if (ui.phase == Phase.Sending || ui.phase == Phase.Done) "${(ui.fraction * 100).toInt()}%" else ""
        when (ui.phase) {
            Phase.Ready -> if (ui.files.isEmpty()) { title = "Send to $peerName"; sub = "Choose files, then swipe up" } else { title = if (ui.files.size == 1) ui.files[0].name else "${ui.files.size} files ready"; sub = "${formatSize(ui.files.sumOf { it.size })} · swipe up to send" }
            Phase.Waiting -> { title = "Waiting for $peerName"; sub = "Accept the transfer on the other device" }
            Phase.Sending -> { title = if (ui.finalizing) "Finishing up…" else if (receiving) "Receiving from $peerName" else "Sending to $peerName"; sub = if (ui.finalizing) "$peerName is verifying and saving the files" else ui.file.ifEmpty { " " } + if (ui.speedBps > 0) " · ${formatSize(ui.speedBps)}/s" else "" }
            Phase.Reconnecting -> { title = "Connection lost"; sub = "Reconnecting to $peerName. The transfer continues where it stopped." }
            Phase.Done -> { title = if (receiving) "Received" else "Sent"; sub = "${ui.files.size.coerceAtLeast(1)} file${if (ui.files.size == 1) "" else "s"} · ${formatSize(ui.total)}" }
            Phase.Failed -> { title = "Transfer failed"; sub = ui.error }
        }
        Column(Modifier.fillMaxSize().statusBarsPadding().padding(horizontal = 28.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(top = 260.dp)) {
                    Text(title, color = cs.onBackground, fontSize = 22.sp, maxLines = 2, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
                    if (big.isNotEmpty()) Text(big, color = cs.onBackground, fontSize = 44.sp, fontWeight = FontWeight.Bold)
                    if (ui.phase == Phase.Sending || ui.phase == Phase.Waiting || ui.phase == Phase.Reconnecting) Box(Modifier.fillMaxWidth(.7f).height(6.dp).clip(RoundedCornerShape(3.dp)).background(cs.onBackground.copy(alpha = .15f))) {
                        Box(Modifier.fillMaxHeight().fillMaxWidth(ui.fraction.coerceAtLeast(.02f)).background(cs.primary))
                    }
                    Text(sub, color = cs.onBackground.copy(alpha = .7f), fontSize = 14.sp, textAlign = TextAlign.Center, maxLines = 2)
                }
            }
            Row(Modifier.fillMaxWidth().navigationBarsPadding().padding(bottom = 20.dp), horizontalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterHorizontally)) {
                when (ui.phase) {
                    Phase.Ready -> {
                        OutlinedButton(onClick = ::choose, colors = ButtonDefaults.outlinedButtonColors(contentColor = cs.onBackground)) { Text("Choose files") }
                        Button(onClick = ::send, enabled = ui.files.isNotEmpty(), colors = ButtonDefaults.buttonColors(containerColor = Lime, contentColor = Color.Black, disabledContainerColor = cs.onBackground.copy(alpha = .12f), disabledContentColor = cs.onBackground.copy(alpha = .45f))) { Text("Send") }
                    }
                    Phase.Waiting, Phase.Sending, Phase.Reconnecting -> TextButton(onClick = { link.cancel(); onClose() }) { Text("Cancel") }
                    Phase.Done -> {
                        if (!receiving && paths.isNotEmpty()) OutlinedButton(onClick = ::send, colors = ButtonDefaults.outlinedButtonColors(contentColor = cs.onBackground)) { Text("Send again") }
                        Button(onClick = onClose) { Text("Done") }
                    }
                    Phase.Failed -> { OutlinedButton(onClick = { ui = XferUi(files = ui.files) }) { Text("Try again") }; Button(onClick = onClose) { Text("Close") } }
                }
            }
        }
        }
    }
}
