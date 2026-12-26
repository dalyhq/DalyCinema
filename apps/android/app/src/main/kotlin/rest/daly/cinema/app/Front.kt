package rest.daly.cinema.app

import android.app.Activity
import android.app.Application
import android.os.Bundle

/** На экране ли приложение. Процесс бывает и без экрана: его поднимает система ради загрузок и новостей */
class Front(context: Application) : Application.ActivityLifecycleCallbacks {
    private var shown = 0
    private val heard = mutableListOf<(Boolean) -> Unit>()
    val on: Boolean get() = shown > 0
    init { context.registerActivityLifecycleCallbacks(this) }

    fun listen(work: (Boolean) -> Unit) { heard += work }
    private fun step(by: Int) { val was = on; shown += by; if (on != was) heard.forEach { it(on) } }
    override fun onActivityStarted(a: Activity) = step(1)
    override fun onActivityStopped(a: Activity) = step(-1)
    override fun onActivityCreated(a: Activity, saved: Bundle?) {}
    override fun onActivityResumed(a: Activity) {}
    override fun onActivityPaused(a: Activity) {}
    override fun onActivitySaveInstanceState(a: Activity, out: Bundle) {}
    override fun onActivityDestroyed(a: Activity) {}
}
