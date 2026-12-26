package rest.daly.cinema.app

/** «Напомнить, что было»: тайтл, о котором спросили */
data class RecallAsk(val id: String, val title: String)
/** «Итоги года»: какой год открыт. Для проверок — с какой карточки начать и не листать самим */
data class RecapAsk(val year: Int, val card: Int = 0, val hold: Boolean = false)
