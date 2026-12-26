package rest.daly.cinema.player

import android.opengl.GLES11Ext
import android.opengl.GLES20
import android.opengl.GLES30.*
import java.nio.ByteBuffer
import java.nio.ByteOrder
import rest.daly.cinema.core.NeuralNet
import rest.daly.cinema.core.UpscaleShaders

/** Рисует кадр сетью. Живёт на том потоке, где включён контекст OpenGL ES 3 */
internal class Painter {
    /** Картинка в видеопамяти: `wide` — float16 для слоёв сети */
    private class Picture(val w: Int, val h: Int, wide: Boolean = false, smooth: Boolean = false) {
        val id = IntArray(1).also { glGenTextures(1, it, 0) }[0]
        init {
            glBindTexture(GL_TEXTURE_2D, id)
            glTexStorage2D(GL_TEXTURE_2D, 1, if (wide) GL_RGBA16F else GL_RGBA8, w, h)
            tune(GL_TEXTURE_2D, if (smooth) GL_LINEAR else GL_NEAREST)
        }
        fun free() = glDeleteTextures(1, intArrayOf(id), 0)
    }
    /** Куда пишет проход: до четырёх картинок разом */
    private class Target(private val pictures: List<Picture>) {
        val id = IntArray(1).also { glGenFramebuffers(1, it, 0) }[0]
        private val spots = IntArray(pictures.size) { GL_COLOR_ATTACHMENT0 + it }
        init {
            glBindFramebuffer(GL_FRAMEBUFFER, id)
            pictures.forEachIndexed { i, p -> glFramebufferTexture2D(GL_FRAMEBUFFER, spots[i], GL_TEXTURE_2D, p.id, 0) }
            glDrawBuffers(spots.size, spots, 0)
            if (glCheckFramebufferStatus(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE) error("нет памяти под кадр")
        }
        fun open() {
            glBindFramebuffer(GL_FRAMEBUFFER, id)
            // Прежнее содержимое не нужно: мобильному видеоядру не придётся поднимать его из памяти
            glInvalidateFramebuffer(GL_FRAMEBUFFER, spots.size, spots, 0)
            glViewport(0, 0, pictures[0].w, pictures[0].h)
        }
        fun free() = glDeleteFramebuffers(1, intArrayOf(id), 0)
    }
    private class Program(fragment: String, vertex: String = UpscaleShaders.vertex) {
        val id = glCreateProgram()
        init {
            val parts = listOf(GL_VERTEX_SHADER to vertex, GL_FRAGMENT_SHADER to fragment).map { (kind, text) -> glCreateShader(kind).also { glShaderSource(it, text); glCompileShader(it); glAttachShader(id, it) } }
            glBindAttribLocation(id, 0, "p")
            glLinkProgram(id)
            val ok = IntArray(1).also { glGetProgramiv(id, GL_LINK_STATUS, it, 0) }[0]
            val why = if (ok == 0) parts.joinToString("\n") { glGetShaderInfoLog(it) } + glGetProgramInfoLog(id) else ""
            parts.forEach(::glDeleteShader)
            if (ok == 0) error("шейдер не собрался: $why")
            glUseProgram(id)
        }
        fun at(name: String) = glGetUniformLocation(id, name)
    }

    /** Сеть: программы, веса и промежуточные картинки. Собирается по шагу за раз, чтобы видео в это время шло */
    inner class Loaded(val net: NeuralNet) {
        private inner class Pass(val layer: NeuralNet.Layer, val n: Int, val from: Int) {
            val outs = minOf(UpscaleShaders.TARGETS, layer.outs - from)
            lateinit var program: Program
            var target: Target? = null
        }
        private val passes = net.layers.flatMapIndexed { n, l -> (0 until l.outs step UpscaleShaders.TARGETS).map { Pass(l, n, it) } }
        private val programs = HashMap<String, Program>()
        private val weights = IntArray(1)
        private val starts = HashMap<Pair<Int, Int>, Int>()
        private var pictures = emptyList<Picture>()
        private var built = 0
        val ready get() = built == passes.size

        fun build() {
            if (weights[0] == 0) upload()
            val p = passes[built]
            // Одинаковые слои делят программу: отличаются только весами
            p.program = programs.getOrPut(UpscaleShaders.pass(net, p.n, p.from)) {
                Program(UpscaleShaders.pass(net, p.n, p.from)).also { g ->
                    val inputs = p.layer.inputs.sumOf { if (it < 0) 1 else net.layers[it].outs }
                    for (t in 0 until inputs) glUniform1i(g.at("t$t"), t)
                    for (o in 0 until p.outs) { if (p.layer.add != null) glUniform1i(g.at("a$o"), inputs + o); glUniformBlockBinding(g.id, glGetUniformBlockIndex(g.id, "W$o"), o) }
                }
            }
            built++
        }
        /** Веса каждой четвёрки выхода и её смещение — подряд: это один блок шейдера */
        private fun upload() {
            val align = IntArray(1).also { glGetIntegerv(GL_UNIFORM_BUFFER_OFFSET_ALIGNMENT, it, 0) }[0].coerceAtLeast(16)
            var size = 0
            for ((n, l) in net.layers.withIndex()) for (o in 0 until l.outs) { starts[n to o] = size; size += (l.matrices * 64 + 16 + align - 1) / align * align }
            val b = ByteBuffer.allocateDirect(size).order(ByteOrder.nativeOrder())
            for ((n, l) in net.layers.withIndex()) for (o in 0 until l.outs) {
                val f = b.duplicate().order(ByteOrder.nativeOrder()).apply { position(starts.getValue(n to o)) }.slice().order(ByteOrder.nativeOrder()).asFloatBuffer()
                f.put(net.weights, l.at + o * l.matrices * 16, l.matrices * 16); f.put(net.weights, l.biases + o * 4, 4)
            }
            glGenBuffers(1, weights, 0)
            glBindBuffer(GL_UNIFORM_BUFFER, weights[0])
            glBufferData(GL_UNIFORM_BUFFER, size, b, GL_STATIC_DRAW)
        }
        private fun fit(w: Int, h: Int) {
            if (pictures.firstOrNull()?.let { it.w == w && it.h == h } == true) return
            drop()
            while (glGetError() != GL_NO_ERROR) Unit
            pictures = List(net.pictures) { Picture(w, h, wide = true) }
            if (glGetError() != GL_NO_ERROR) error("нет памяти под слои")
            for (p in passes) p.target = Target((0 until p.outs).map { pictures[net.places[p.n][p.from + it]] })
        }
        /** Проходы по кадру; возвращает картинку, где на каждую точку — четыре числа */
        fun run(frame: Int, w: Int, h: Int): Int {
            fit(w, h)
            for (p in passes) {
                p.target!!.open()
                glUseProgram(p.program.id)
                var unit = 0
                for (i in p.layer.inputs) if (i < 0) bind(unit++, frame) else for (x in net.places[i]) bind(unit++, pictures[x].id)
                p.layer.add?.let { a -> for (o in 0 until p.outs) bind(unit++, pictures[net.places[a][p.from + o]].id) }
                for (o in 0 until p.outs) glBindBufferRange(GL_UNIFORM_BUFFER, o, weights[0], starts.getValue(p.n to p.from + o), p.layer.matrices * 64 + 16)
                glDrawArrays(GL_TRIANGLES, 0, 3)
            }
            return pictures[net.places.last()[0]].id
        }
        private fun drop() { for (p in passes) p.target?.free(); pictures.forEach { it.free() }; pictures = emptyList() }
        fun free() { drop(); programs.values.forEach { glDeleteProgram(it.id) }; if (weights[0] != 0) glDeleteBuffers(1, weights, 0) }
    }

    private val take = Program(UpscaleShaders.take, UpscaleShaders.takeVertex)
    private val turn = take.at("turn")
    private val show = Program(UpscaleShaders.show)
    private val shrink = Program(UpscaleShaders.shrink).also { glUniform1i(it.at("big"), 0) }
    private val twice = listOf(false, true).associateWith { luma -> Program(UpscaleShaders.twice(luma)).also { glUniform1i(it.at("frame"), 0); glUniform1i(it.at("net"), 1) } }
    private var frame: Pair<Picture, Target>? = null
    private var big: Pair<Picture, Target>? = null
    private val extensions = glGetString(GL_EXTENSIONS) ?: ""
    /** Точное время видеоядра; где его нет — время до готовности кадра */
    private val clock = if ("GL_EXT_disjoint_timer_query" in extensions) IntArray(1).also { glGenQueries(1, it, 0) }[0] else 0

    init {
        if ("GL_EXT_color_buffer_float" !in extensions && "GL_EXT_color_buffer_half_float" !in extensions) error("видеоядро не рисует в float16")
        // Один треугольник накрывает весь кадр
        val b = ByteBuffer.allocateDirect(24).order(ByteOrder.nativeOrder()).asFloatBuffer().put(floatArrayOf(-1f, -1f, 3f, -1f, -1f, 3f)).apply { rewind() }
        glBindBuffer(GL_ARRAY_BUFFER, IntArray(1).also { glGenBuffers(1, it, 0) }[0])
        glBufferData(GL_ARRAY_BUFFER, 24, b, GL_STATIC_DRAW)
        glVertexAttribPointer(0, 2, GL_FLOAT, false, 0, 0)
        glEnableVertexAttribArray(0)
        glDisable(GL_DITHER)
    }

    private fun frame(w: Int, h: Int): Pair<Picture, Target> {
        frame?.let { if (it.first.w == w && it.first.h == h) return it; it.first.free(); it.second.free() }
        return Picture(w, h, smooth = true).let { it to Target(listOf(it)) }.also { frame = it }
    }
    /** Забирает кадр плеера. `matrix` — как его положил декодер */
    fun take(external: Int, matrix: FloatArray, w: Int, h: Int) {
        frame(w, h).second.open()
        glUseProgram(take.id)
        glUniformMatrix4fv(turn, 1, false, matrix, 0)
        glActiveTexture(GL_TEXTURE0)
        glBindTexture(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, external)
        glDrawArrays(GL_TRIANGLES, 0, 3)
    }
    /** Готовая картинка вместо кадра плеера: для сверки с эталоном */
    fun put(rgba: ByteBuffer, w: Int, h: Int) {
        glBindTexture(GL_TEXTURE_2D, frame(w, h).first.id)
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, rgba)
    }

    /** Рисует последний кадр в `out` (0 — окно) и возвращает, сколько работало видеоядро, мс */
    fun paint(net: Loaded?, out: Int, w: Int, h: Int): Float {
        val f = frame?.first ?: return 0f
        val began = System.nanoTime()
        var spent = 0L
        if (clock != 0) { glGetIntegerv(DISJOINT, IntArray(1), 0); glBeginQuery(ELAPSED, clock) }
        if (net == null) { window(out, w, h, show); bind(0, f.id) } else {
            val four = net.run(f.id, f.w, f.h)
            // Дальше начинается окно: ожидание его буфера — не работа сети
            if (clock == 0) { settle(); spent = System.nanoTime() - began }
            val exact = w == f.w * 2 && h == f.h * 2
            val g = twice.getValue(net.net.luma)
            if (exact) window(out, w, h, g) else {
                val b = big?.takeIf { it.first.w == f.w * 2 && it.first.h == f.h * 2 } ?: run { big?.run { first.free(); second.free() }; Picture(f.w * 2, f.h * 2).let { it to Target(listOf(it)) }.also { big = it } }
                b.second.open()
                aim(g, f.w * 2, f.h * 2, false)
            }
            bind(0, f.id); bind(1, four)
            if (!exact) {
                glDrawArrays(GL_TRIANGLES, 0, 3)
                window(out, w, h, shrink)
                glUniform2f(shrink.at("size"), f.w * 2f, f.h * 2f)
                bind(0, big!!.first.id)
            }
        }
        glDrawArrays(GL_TRIANGLES, 0, 3)
        if (clock != 0) glEndQuery(ELAPSED)
        return spent / 1e6f
    }
    private fun window(out: Int, w: Int, h: Int, g: Program) { glBindFramebuffer(GL_FRAMEBUFFER, out); glViewport(0, 0, w, h); aim(g, w, h, out == 0) }
    /** В окне начало координат снизу, в картинках — сверху */
    private fun aim(g: Program, w: Int, h: Int, flip: Boolean) { glUseProgram(g.id); glUniform2f(g.at("to"), w.toFloat(), h.toFloat()); glUniform1i(g.at("flip"), if (flip) 1 else 0) }

    /** Ждёт, пока видеоядро закончит: очередь кадров не копим */
    fun settle() {
        val s = glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0)
        glClientWaitSync(s, GL_SYNC_FLUSH_COMMANDS_BIT, 1_000_000_000L)
        glDeleteSync(s)
    }
    /** Время последнего кадра по часам видеоядра, мс; null — часов нет или замер сорвался */
    fun elapsed(): Float? {
        if (clock == 0) return null
        val v = IntArray(1)
        glGetQueryObjectuiv(clock, GL_QUERY_RESULT, v, 0)
        val broken = IntArray(1).also { glGetIntegerv(DISJOINT, it, 0) }[0] != 0
        return if (broken || v[0] == 0) null else v[0].toUInt().toFloat() / 1e6f
    }
    fun healthy() = glGetError() == GL_NO_ERROR

    companion object {
        private const val ELAPSED = 0x88BF
        private const val DISJOINT = 0x8FBB
        private fun tune(kind: Int, filter: Int) {
            glTexParameteri(kind, GL_TEXTURE_MIN_FILTER, filter); glTexParameteri(kind, GL_TEXTURE_MAG_FILTER, filter)
            glTexParameteri(kind, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE); glTexParameteri(kind, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE)
        }
        private fun bind(unit: Int, id: Int) { glActiveTexture(GL_TEXTURE0 + unit); glBindTexture(GL_TEXTURE_2D, id) }
        /** Картинка, в которую пишет декодер */
        fun external(): Int = IntArray(1).also { GLES20.glGenTextures(1, it, 0); glBindTexture(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, it[0]); tune(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GL_LINEAR) }[0]
    }
}
