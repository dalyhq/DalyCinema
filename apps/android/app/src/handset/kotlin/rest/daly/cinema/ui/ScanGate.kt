package rest.daly.cinema.ui

import androidx.compose.runtime.Composable

/** Вход взглядом на QR-код есть только в сборке для шлема: src/quest */
@Composable
internal fun canScan(): Boolean = false
@Composable
internal fun ScanGate(back: String, onBack: () -> Unit) {}
