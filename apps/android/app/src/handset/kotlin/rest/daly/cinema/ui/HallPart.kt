package rest.daly.cinema.ui

import androidx.compose.foundation.lazy.LazyListScope
import rest.daly.cinema.app.AppModel

/** Раздел «Кинозал» есть только в сборке для шлема: src/quest */
internal val hallIcon get() = Ic.playCircle
internal fun LazyListScope.hall(app: AppModel) {}
