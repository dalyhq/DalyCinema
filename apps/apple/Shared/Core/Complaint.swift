import Foundation

// Жалобы и блокировка: контракт — apps/web/app/api/types.ts.

/// На кого жалуются или кого блокируют; в чате — ещё и на что.
struct Complaint: Hashable, Sendable {
    enum Reason: String, CaseIterable, Sendable {
        case spam, abuse, sexual, other
        var name: String { switch self { case .spam: L("Спам"); case .abuse: L("Оскорбления или угрозы"); case .sexual: L("Непристойное"); case .other: L("Другое") } }
    }
    enum Act: Sendable { case report, block }
    var userId: String
    var name: String
    var roomId: String?
    var text: String?
    var act = Act.report

    func body(_ reason: Reason) -> JSONBody {
        var b: [String: JSONBody.Value] = ["userId": .string(userId), "reason": .string(reason.rawValue)]
        if let roomId { b["roomId"] = .string(roomId) }
        if let text { b["text"] = .string(text) }
        return JSONBody(b)
    }
}

struct Blocked: Codable, Hashable, Sendable, Identifiable { var id: String; var name: String; var avatarUrl: String? }
