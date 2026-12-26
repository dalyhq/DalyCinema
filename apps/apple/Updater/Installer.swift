import CoreServices
import Foundation

/// Ставит скачанное вместо приложения. Серверу не верит: подпись, заверение Apple, приложение и версию сверяет сама.
struct Installer {
    let app: URL
    let team: String
    /// Подпись этого разработчика и заверение Apple — независимо от того, включён ли на этом Mac Gatekeeper
    var trusted: String { Signature.developer(team) + " and notarized" }

    /// Возвращает папку с прежним приложением: оно ещё работает, удалить его можно, когда закроется
    func install(_ image: FileHandle) throws(UpdateRefusal) -> URL {
        let files = FileManager.default
        guard let own = try? Signature.check(app, Signature.developer(team)), let id = own.id, let version = own.version else { throw .broken }
        // Замена мгновенна только на том же диске; на образе диска такой папки не дадут
        guard let folder = (try? files.url(for: .itemReplacementDirectory, in: .userDomainMask, appropriateFor: app, create: true))
            ?? (try? files.url(for: .itemReplacementDirectory, in: .userDomainMask, appropriateFor: files.temporaryDirectory, create: true)) else { throw .broken }
        var installed = false
        defer { if !installed { try? files.removeItem(at: folder) } }

        // Чужой образ не открываем вовсе: сначала подпись, потом содержимое
        let copy = folder.appending(path: "new.dmg"), fresh = folder.appending(path: app.lastPathComponent)
        do { try Self.write(image, to: copy) } catch { throw .broken }
        try Signature.check(copy, trusted)
        try unpack(copy, to: fresh)
        try? files.removeItem(at: copy)

        // Проверяется ровно та копия, которая встанет на место
        let new = try Signature.check(fresh, trusted + " and identifier \"\(id)\"")
        guard let v = new.version, v > version, Self.fits(new.info) else { throw .alien }

        guard files.isWritableFile(atPath: app.path), files.isWritableFile(atPath: app.deletingLastPathComponent().path) else { throw .blocked }
        // Решение самого Gatekeeper, с проверкой на вредоносный код. Только после него карантин не нужен:
        // с ним система запускала бы приложение из временной копии, и следующее обновление не нашло бы, что менять
        guard Self.run("/usr/bin/gktool", "scan", fresh.path) == 0 else { throw .alien }
        Self.release(fresh)
        guard swap(with: fresh) else { throw .blocked }
        installed = true
        return folder
    }
    /// Меняет приложения местами одним действием: ни мгновения без приложения
    func swap(with other: URL) -> Bool {
        guard renamex_np(other.path, app.path, UInt32(RENAME_SWAP)) == 0 else { return false }
        LSRegisterURL(app as CFURL, true)
        return true
    }

    private func unpack(_ image: URL, to: URL) throws(UpdateRefusal) {
        let disk = to.deletingLastPathComponent().appending(path: "disk")
        guard (try? FileManager.default.createDirectory(at: disk, withIntermediateDirectories: true)) != nil,
              Self.run("/usr/bin/hdiutil", "attach", "-quiet", "-readonly", "-nobrowse", "-noautoopen", "-mountpoint", disk.path, image.path) == 0 else { throw .broken }
        defer { _ = Self.run("/usr/bin/hdiutil", "detach", "-quiet", "-force", disk.path) }
        do { try FileManager.default.copyItem(at: disk.appending(path: "DalyCinema.app"), to: to) } catch { throw .broken }
    }

    /// Собрано для системы новее этой — не запустится
    static func fits(_ info: [String: Any]?) -> Bool {
        guard let least = (info?["LSMinimumSystemVersion"] as? String)?.split(separator: ".").compactMap({ Int($0) }), !least.isEmpty else { return true }
        let at = { (i: Int) in least.indices.contains(i) ? least[i] : 0 }
        return ProcessInfo.processInfo.isOperatingSystemAtLeast(OperatingSystemVersion(majorVersion: at(0), minorVersion: at(1), patchVersion: at(2)))
    }

    private static let quarantine = "com.apple.quarantine"
    /// Копия остаётся в карантине, как и сам файл
    private static func write(_ from: FileHandle, to: URL) throws {
        try Data().write(to: to)
        let out = try FileHandle(forWritingTo: to)
        try from.seek(toOffset: 0)
        while let d = try from.read(upToCount: 1 << 20), !d.isEmpty { try out.write(contentsOf: d) }
        var mark = [UInt8](repeating: 0, count: 1024)
        let n = fgetxattr(from.fileDescriptor, quarantine, &mark, mark.count, 0, 0)
        if n > 0 { fsetxattr(out.fileDescriptor, quarantine, mark, n, 0, 0) }
        try out.close()
    }
    private static func release(_ app: URL) {
        removexattr(app.path, quarantine, XATTR_NOFOLLOW)
        for case let f as URL in FileManager.default.enumerator(at: app, includingPropertiesForKeys: nil) ?? .init() { removexattr(f.path, quarantine, XATTR_NOFOLLOW) }
    }

    static func run(_ tool: String, _ args: String...) -> Int32 {
        let p = Process()
        (p.executableURL, p.arguments, p.environment) = (URL(fileURLWithPath: tool), args, [:])
        (p.standardInput, p.standardOutput, p.standardError) = (FileHandle.nullDevice, FileHandle.nullDevice, FileHandle.nullDevice)
        guard (try? p.run()) != nil else { return -1 }
        p.waitUntilExit()
        return p.terminationStatus
    }
}
