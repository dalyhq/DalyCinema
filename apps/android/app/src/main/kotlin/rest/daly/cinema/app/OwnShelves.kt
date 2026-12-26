package rest.daly.cinema.app

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.OwnShelf

/** Свои полки человека: сохранённые отборы каталога */
class OwnShelves {
    /** null — ещё не спрашивали или сервер их не знает */
    var list by mutableStateOf<List<OwnShelf>?>(null)
    /** Сервер без своих полок: точного отбора у него тоже нет */
    var old by mutableStateOf(false)

    fun clear() { list = null; old = false }
    suspend fun refresh(app: AppModel) {
        try { list = app.api?.get("/api/shelves"); old = false } catch (e: ApiError) { if (e.isNotFound) { list = null; old = true } }
    }
}
