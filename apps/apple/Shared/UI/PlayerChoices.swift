import SwiftUI

/// Что можно выбрать в «Качестве»: сами файлы и, для слабой сети, сжатие на сервере. Выбрано всегда одно.
struct PictureChoice: Identifiable {
    let id: String
    let name: String
    let meta: String?
    let on: Bool
    let squeezed: Bool
    let pick: @MainActor () -> Void
}

extension PlayerModel {
    var pictures: [PictureChoice] {
        guard let s = session else { return [] }
        let squeezed = s.qualities.filter { $0 != .original }
        // Один файл без сжатия: выбирать не из чего
        guard s.versions.count > 1 || s.qualities.count > 1 else { return [] }
        let files = s.versions.map { v in
            PictureChoice(id: v.id, name: v.label, meta: Format.versionMeta(v), on: s.quality == .original && v.id == s.version.id, squeezed: false) { [weak self] in
                if v.id != s.version.id { self?.choose(version: v) } else if s.quality != .original { self?.choose(quality: .original) }
            }
        }
        return files + squeezed.map { q in
            PictureChoice(id: q.rawValue, name: Format.quality(q), meta: nil, on: s.quality == q, squeezed: true) { [weak self] in
                if q != s.quality { self?.choose(quality: q) }
            }
        }
    }
    var picture: String { pictures.first(where: \.on)?.name ?? "" }
}
