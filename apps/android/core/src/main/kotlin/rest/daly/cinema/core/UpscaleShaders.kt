package rest.daly.cinema.core

/**
 * Слой сети — один или два прохода по кадру: каждый пишет до четырёх картинок сразу, больше OpenGL ES 3.0 не обещает.
 * Веса лежат отдельным блоком на каждую четвёрку выхода: так и у `max` блок не больше 5 КБ при пределе в 16.
 */
object UpscaleShaders {
    const val TARGETS = 4
    const val LUMA = "vec3(0.2126, 0.7152, 0.0722)"

    /** Прямоугольник во весь кадр. Картинки лежат верхом вверх: `at.y = 0` — верхний край */
    const val vertex = "#version 300 es\nlayout(location = 0) in vec2 p; out highp vec2 at; void main() { at = p * 0.5 + 0.5; gl_Position = vec4(p, 0.0, 1.0); }"
    private const val head = "#version 300 es\nprecision mediump float; precision mediump sampler2D;\nin highp vec2 at;\n"

    /**
     * Проход слоя: четвёрки выхода с `from`, не больше TARGETS. Картинки: t0… — входы по порядку, a0… — слой, который прибавляем.
     * Матрица расписана по столбцам, и каждый — отдельное сложение с умножением: `mat4 * vec4` видеоядро считает впятеро дольше.
     * Девять точек одной картинки читаем разом, а не все сразу: на все у мобильного видеоядра не хватит регистров.
     */
    fun pass(net: NeuralNet, n: Int, from: Int): String {
        val l = net.layers[n]
        val outs = minOf(TARGETS, l.outs - from)
        val taps = l.side * l.side
        val sources = l.inputs.flatMap { i -> List(if (i < 0) 1 else net.layers[i].outs) { i } }
        return buildString {
            append(head)
            for (t in sources.indices) append("uniform sampler2D t$t;\n")
            for (o in 0 until outs) {
                if (l.add != null) append("uniform sampler2D a$o;\n")
                append("layout(std140) uniform W$o { vec4 w$o[${l.matrices * 4}]; vec4 b$o; };\nlayout(location = $o) out vec4 o$o;\n")
            }
            append("void main() {\nvec4 v, x[$taps]")
            for (o in 0 until outs) append(", r$o = b$o")
            append(";\n")
            /** Прибавляет картинку, помноженную на матрицы с `first` */
            fun add(first: Int, sign: String?, count: Int) {
                for (t in 0 until taps) {
                    append("v = ").append(if (sign == null) "x[$t]" else "max(${sign}x[$t], 0.0)").append(";\n")
                    for (o in 0 until outs) for (c in 0 until count) append("r$o += w$o[${(first + t) * 4 + c}] * v.${"xyzw"[c]};\n")
                }
            }
            // Матрицы входного слоя: сперва все четвёрки max(x, 0), за ними — max(−x, 0)
            var base = 0; var at = 0
            for (input in l.inputs) {
                val quads = if (input < 0) 1 else net.layers[input].outs
                val both = l.act == NeuralNet.Act.crelu
                for (q in 0 until quads) {
                    for (t in 0 until taps) {
                        val s = if (l.side == 1) "texture(t${at + q}, at)" else "textureOffset(t${at + q}, at, ivec2(${t % 3 - 1}, ${t / 3 - 1}))"
                        append("x[$t] = ").append(if (input >= 0) s else if (net.luma) "vec4(dot($s.rgb, $LUMA))" else "$s").append(";\n")
                    }
                    add((base + q) * taps, if (l.act == NeuralNet.Act.none) null else "", if (input >= 0) 4 else if (net.luma) 1 else 3)
                    if (both) add((base + quads + q) * taps, "-", 4)
                }
                base += if (both) quads * 2 else quads; at += quads
            }
            for (o in 0 until outs) append("o$o = r$o${if (l.add != null) " + texture(a$o, at)" else ""};\n")
            append("}\n")
        }
    }

    private const val flipped = "uniform highp vec2 to; uniform bool flip; out vec4 o;\nhighp vec2 spot() { return vec2(gl_FragCoord.x, flip ? to.y - gl_FragCoord.y : gl_FragCoord.y); }\n"
    /** Кадр плеера → обычная картинка верхом вверх. На старом языке: расширение для нового есть не у всех */
    const val take = "#extension GL_OES_EGL_image_external : require\nprecision highp float; uniform samplerExternalOES frame; uniform mat4 turn; varying vec2 at;\n" +
        "void main() { gl_FragColor = vec4(texture2D(frame, (turn * vec4(at.x, 1.0 - at.y, 0.0, 1.0)).xy).rgb, 1.0); }"
    const val takeVertex = "attribute vec2 p; varying highp vec2 at; void main() { at = p * 0.5 + 0.5; gl_Position = vec4(p, 0.0, 1.0); }"
    /** Кадр как есть: пока сеть собирается */
    const val show = head + "uniform sampler2D frame;\n" + flipped + "void main() { o = vec4(texture(frame, spot() / to).rgb, 1.0); }"
    /** Вдвое больше исходного: числа сети — точки 2×2, цвет — билинейно из кадра */
    fun twice(luma: Boolean) = head + "uniform sampler2D frame; uniform sampler2D net;\n" + flipped +
        "void main() {\nhighp vec2 s = spot(); highp ivec2 p = ivec2(s); vec4 n = texelFetch(net, p >> 1, 0); ivec2 q = p & 1;\n" +
        "float v = q.y == 0 ? (q.x == 0 ? n.x : n.y) : (q.x == 0 ? n.z : n.w);\nvec3 c = texture(frame, s / to).rgb;\n" +
        (if (luma) "c += clamp(v, 0.0, 1.0) - dot(c, $LUMA);\n" else "c += v;\n") + "o = vec4(clamp(c, 0.0, 1.0), 1.0);\n}"
    /** Экран меньше двойного кадра: усредняем треугольником шириной в точку экрана */
    const val shrink = head + "uniform sampler2D big; uniform highp vec2 size;\n" + flipped +
        "void main() {\nhighp vec2 f = max(size / to, 1.0), c = spot() * size / to, a = ceil(c - f - 0.5);\nhighp vec3 s = vec3(0.0); highp float all = 0.0;\n" +
        "for (int y = 0; y < 4; y++) for (int x = 0; x < 4; x++) {\nhighp vec2 p = a + vec2(x, y); highp vec2 w = max(1.0 - abs(p + 0.5 - c) / f, 0.0); highp float k = w.x * w.y;\n" +
        "s += texelFetch(big, ivec2(clamp(p, vec2(0.0), size - 1.0)), 0).rgb * k; all += k;\n}\no = vec4(s / all, 1.0);\n}"
}
