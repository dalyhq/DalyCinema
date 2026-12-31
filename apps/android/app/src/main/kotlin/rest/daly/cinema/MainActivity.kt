package rest.daly.cinema

import android.content.Intent
import android.content.pm.ActivityInfo
import android.graphics.Color
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.RecapAsk
import rest.daly.cinema.app.Route
import rest.daly.cinema.app.SettingsPart
import rest.daly.cinema.core.DiscoverItem
import rest.daly.cinema.core.Kind
import rest.daly.cinema.core.PlaybackRequest
import rest.daly.cinema.core.Scope
import rest.daly.cinema.ui.Root
import rest.daly.cinema.ui.Tab

class MainActivity : ComponentActivity() {
    private val app: AppModel get() = (application as App).model

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge(SystemBarStyle.dark(Color.TRANSPARENT), SystemBarStyle.dark(Color.TRANSPARENT))
        super.onCreate(savedInstanceState)
        // Телевизор всегда лежит на боку, телефон и планшет — как держат
        requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        val x = intent.takeIf { BuildConfig.DEBUG && savedInstanceState == null }
        val server = x?.getStringExtra("server")
        x?.getStringExtra("lang")?.let { app.speak(it.takeIf { l -> l != "auto" }) }
        x?.getStringExtra("q")?.let { app.query = it }
        x?.getStringExtra("update")?.let { app.updates.force(it == "on") }
        app.go {
            app.launch(server?.let { it to x.getStringExtra("token") })
            x?.getStringExtra("open")?.let(::openForCheck)
        }
        // Открыли снова из недавних: нажатое уведомление уже отработало
        if (savedInstanceState == null && intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0) link(intent)
        val tab = x?.getStringExtra("tab")?.let { t -> Tab.entries.firstOrNull { it.name.equals(t, true) } }
        setContent { Root(app, tab, x?.getStringExtra("open")?.let(::routeForCheck)) }
    }
    override fun onNewIntent(intent: Intent) { super.onNewIntent(intent); link(intent) }
    private fun link(i: Intent) { app.push.tapped(i); i.dataString?.takeIf { it.startsWith("dalycinema:") }?.let { app.go { app.open(it) } } }

    /** Для снимков: `-e open title:saito`, `-e open screen:plugins`, `-e open settings:watching` — см. README */
    private fun routeForCheck(s: String): Route? {
        val at = s.substringAfter(':')
        return when (s.substringBefore(':')) {
            "title" -> Route.Title(at)
            // Тайтл витрины, которого на сервере нет: `missing:4`, `missing:4/releases`
            "missing" -> Route.Missing(DiscoverItem("tmdb", at.substringBefore('/').toIntOrNull() ?: return null, Kind.series, title = "Missing"), releases = '/' in at)
            "person" -> Route.Person(at, "")
            "explore" -> Route.Explore(at, "", Scope.all)
            "collection" -> Route.Collection(at, "")
            "saga" -> Route.Saga(at, "")
            "plugin" -> Route.Plugin(at, "", "")
            "account" -> Route.Account(at, "")
            "friend" -> Route.Friend(at, "")
            "settings" -> if (at == "blocked") Route.Blocked else if (at == "problem") Route.Problem else SettingsPart.entries.firstOrNull { it.name.equals(at, true) }?.let(Route::Part)
            "screen" -> mapOf(
                "settings" to Route.Settings, "studios" to Route.Studios, "plugins" to Route.Plugins, "plugin-catalog" to Route.PluginCatalog, "requests" to Route.Requests, "friends" to Route.Friends,
                "computers" to Route.Computers, "notices" to Route.Notices, "push" to Route.Push, "downloads" to Route.Downloads, "lists" to Route.Lists, "shelves" to Route.Shelves,
            )[at]
            else -> null
        }
    }
    private fun openForCheck(s: String) {
        val at = s.substringAfter(':').split('/')
        when (s.substringBefore(':')) {
            "play" -> app.play(PlaybackRequest(titleId = at[0], episodeId = at.getOrNull(1)))
            "room" -> app.go { app.openRoom(at[0], at.getOrNull(1)) }
            "join" -> app.go { app.join(at[0]) }
            "recap" -> at[0].toIntOrNull()?.let { app.recapping = RecapAsk(it, at.getOrNull(1)?.toIntOrNull() ?: 0, at.size > 1) }
        }
    }
}
