package rest.daly.cinema.core

import com.sun.net.httpserver.HttpServer
import java.io.File
import java.net.InetSocketAddress
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import okhttp3.HttpUrl.Companion.toHttpUrl
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** Закачка с докачкой против настоящего HTTP-сервера, который умеет оборвать связь */
class FetchTest {
    @get:Rule val folder = TemporaryFolder()
    private lateinit var server: HttpServer
    private lateinit var api: Api
    private var film = ByteArray(1_000_000) { (it * 31 + it / 977).toByte() }
    private var tag = "\"one\""
    /** После стольких байт сервер бросает трубку */
    private var cut = Int.MAX_VALUE
    private var slow = 0L
    private val asked = mutableListOf<String?>()
    private val to by lazy { File(folder.root, "video.part") }

    @Before fun up() {
        server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        server.executor = java.util.concurrent.Executors.newCachedThreadPool()
        server.createContext("/file") { x ->
            val range = x.requestHeaders.getFirst("Range")
            asked += range
            val from = if (x.requestHeaders.getFirst("If-Range") == tag) range?.removePrefix("bytes=")?.removeSuffix("-")?.toInt() ?: 0 else 0
            x.responseHeaders.set("ETag", tag)
            if (from >= film.size) { x.responseHeaders.set("Content-Range", "bytes */${film.size}"); x.sendResponseHeaders(416, -1); return@createContext }
            if (from > 0) x.responseHeaders.set("Content-Range", "bytes $from-${film.size - 1}/${film.size}")
            x.sendResponseHeaders(if (from > 0) 206 else 200, (film.size - from).toLong())
            try {
                var at = from
                while (at < film.size && at < cut) { val n = minOf(50_000, film.size - at, cut - at); x.responseBody.write(film, at, n); x.responseBody.flush(); at += n; if (slow > 0) Thread.sleep(slow) }
            } catch (_: java.io.IOException) { /* та сторона ушла: её и проверяем */ }
            x.close()
        }
        server.createContext("/busy") { x -> val b = """{"error":{"code":"unavailable","message":"копия ещё готовится"}}""".toByteArray(); x.sendResponseHeaders(503, b.size.toLong()); x.responseBody.write(b); x.close() }
        server.start()
        api = Api("http://127.0.0.1:${server.address.port}/".toHttpUrl(), "t")
    }
    @After fun down() = server.stop(0)
    private suspend fun failure(work: suspend () -> Unit): Throwable? = try { work(); null } catch (e: ApiError) { e }

    @Test fun continuesWhereItBroke() = runBlocking {
        cut = 400_000
        assertTrue(failure { api.fetch("/file", to) { _, _ -> } } is ApiError.Offline)
        assertEquals(400_000L, to.length())
        cut = Int.MAX_VALUE
        var last = 0L to 0L
        var least = Long.MAX_VALUE
        api.fetch("/file", to) { n, all -> last = n to all; least = minOf(least, n) }
        assertEquals(listOf(null, "bytes=400000-"), asked)
        assertArrayEquals(film, to.readBytes())
        assertEquals(1_000_000L to 1_000_000L, last)
        assertTrue(least > 400_000)
        // Оборвалось уже после последнего байта: качать нечего
        api.fetch("/file", to) { n, all -> last = n to all }
        assertEquals(1_000_000L to 1_000_000L, last)
        assertArrayEquals(film, to.readBytes())
    }
    /** Пока связи не было, файл на сервере заменили: чужие половины не склеиваем */
    @Test fun startsOverWhenReplaced() = runBlocking {
        cut = 400_000
        failure { api.fetch("/file", to) { _, _ -> } }
        cut = Int.MAX_VALUE; tag = "\"two\""; film = ByteArray(300_000) { 7 }
        api.fetch("/file", to) { _, _ -> }
        assertArrayEquals(film, to.readBytes())
    }
    @Test fun pauseKeepsWhatCame() = runBlocking {
        slow = 40
        val work = launch(Dispatchers.Default) { api.fetch("/file", to) { _, _ -> } }
        while (to.length() < 100_000) delay(10)
        work.cancelAndJoin()
        val n = to.length()
        assertTrue(n in 100_000 until film.size)
        slow = 0
        api.fetch("/file", to) { _, _ -> }
        assertEquals("bytes=$n-", asked.last())
        assertArrayEquals(film, to.readBytes())
    }
    @Test fun refusalLeavesNoFile() = runBlocking {
        val e = failure { api.fetch("/busy", to) { _, _ -> } } as ApiError.Server
        assertEquals(503 to "копия ещё готовится", e.status to e.message)
        assertTrue(!to.exists())
        server.stop(0)
        assertTrue(failure { api.fetch("/file", to) { _, _ -> } } is ApiError.Offline)
        assertNull(failure {})
    }
}
