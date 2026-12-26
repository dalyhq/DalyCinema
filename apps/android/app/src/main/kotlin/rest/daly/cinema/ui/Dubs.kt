package rest.daly.cinema.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import rest.daly.cinema.app.Route
import rest.daly.cinema.core.DubReach
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L

/** До какой серии дошли любимые студии */
@Composable
fun DubLines(list: List<DubReach>, modifier: Modifier = Modifier) {
    val lines = list.take(3).mapNotNull { d -> d.text?.let { d.studio to it } }
    if (lines.isEmpty()) return
    Column(modifier, Arrangement.spacedBy(6.dp)) {
        for ((studio, text) in lines) Row(Modifier.semantics(mergeDescendants = true) {}, Arrangement.spacedBy(8.dp)) {
            Sign(Ic.mic, 16.dp, Modifier.padding(top = 2.dp), color = Color.text3)
            BasicText(buildAnnotatedString {
                withStyle(SpanStyle(color = Color.text1, fontWeight = Semi)) { append(studio) }
                append("${Format.nb}— $text")
            }, style = onest(14).copy(color = Color.text2))
        }
    }
}

/** В «Аниме»: вход к любимым студиям */
@Composable
fun DubsButton(modifier: Modifier = Modifier) {
    val open = LocalOpen.current
    GhostButton(L("Озвучка"), { open(Route.Studios) }, modifier, icon = Ic.mic, compact = true)
}
