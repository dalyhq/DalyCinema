package rest.daly.cinema.app

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import rest.daly.cinema.core.Api
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.L
import rest.daly.cinema.ui.FailView
import rest.daly.cinema.ui.LoadingView

/** Слова ошибки для человека */
val Throwable.words: String get() = if (this is ApiError) message!! else L("Не удалось связаться с сервером")

/** Загрузка одного ответа с состояниями «ждём / есть / ошибка» */
class Loader<T : Any> {
    var value by mutableStateOf<T?>(null)
        private set
    var error by mutableStateOf<String?>(null)
        private set
    var loading by mutableStateOf(false)
        private set
    val settled get() = value != null || error != null

    suspend fun load(app: AppModel, work: suspend (Api) -> T) {
        val api = app.api ?: return
        // Повтор после ошибки: видно, что снова ждём
        if (value == null) error = null
        loading = true
        try {
            value = work(api)
            error = null
        } catch (e: CancellationException) { throw e } catch (e: ApiError.Unauthorized) { app.handle(e) } catch (e: ApiError) {
            // Старое содержимое полезнее экрана ошибки
            if (value == null) error = e.words else app.say(e.words)
        } finally { loading = false }
    }
    fun mutate(f: (T) -> T) { value = value?.let(f) }
}

/** Содержимое, ожидание или ошибка с повтором */
@Composable
fun <T : Any> Loadable(loader: Loader<T>, retry: () -> Unit, content: @Composable (T) -> Unit) {
    val v = loader.value; val e = loader.error
    if (v != null) content(v) else if (e != null) FailView(e, retry) else LoadingView()
}
