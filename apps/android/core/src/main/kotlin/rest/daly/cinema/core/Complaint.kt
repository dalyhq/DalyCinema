package rest.daly.cinema.core

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject

// Жалобы и блокировка: контракт — apps/web/app/api/types.ts.

/** На кого жалуются или кого блокируют; в чате — ещё и на что */
data class Complaint(val userId: String, val name: String, val roomId: String? = null, val text: String? = null, val act: Act = Act.report) {
    enum class Reason {
        spam, abuse, sexual, other;
        val title get() = when (this) { spam -> L("Спам"); abuse -> L("Оскорбления или угрозы"); sexual -> L("Непристойное"); other -> L("Другое") }
    }
    enum class Act { report, block }

    fun body(reason: Reason): JsonObject =
        body(*listOfNotNull("userId" to userId, "reason" to reason.name, roomId?.let { "roomId" to it }, text?.let { "text" to it }).toTypedArray<Pair<String, Any?>>())
}

@Serializable data class Blocked(val id: String, val name: String, val avatarUrl: String? = null)
