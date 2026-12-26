import Foundation

// Служба обновления внутри приложения, вне песочницы. Есть только в сборке с сайта (DC_SELF_UPDATE=YES), в App Store её нет.
// С ключом --reopen тот же файл дожидается, пока приложение закроется, и открывает новое: саму службу система закрывает вместе с ним.

/// …/DalyCinema.app/Contents/XPCServices/<служба>.xpc
private let app = Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()

final class Service: NSObject, UpdateService, NSXPCListenerDelegate, @unchecked Sendable {
    func listener(_: NSXPCListener, shouldAcceptNewConnection c: NSXPCConnection) -> Bool {
        guard let team = Signature.ownTeam else { return false }
        c.setCodeSigningRequirement(Signature.developer(team))
        c.exportedInterface = NSXPCInterface(with: UpdateService.self)
        c.exportedObject = self
        c.resume()
        return true
    }
    func install(_ image: FileHandle, answer: @escaping @Sendable (String?) -> Void) {
        guard let team = Signature.ownTeam, let pid = NSXPCConnection.current()?.processIdentifier else { return answer(UpdateRefusal.broken.rawValue) }
        do {
            let old = try Installer(app: app, team: team).install(image)
            // Себя же, но из прежнего приложения: на месте службы теперь новая
            let own = Bundle.main.executableURL!.path.dropFirst(app.path.count)
            let p = Process()
            p.executableURL = URL(fileURLWithPath: old.appending(path: app.lastPathComponent).path + own)
            p.arguments = ["--reopen", String(pid), app.path, old.path]
            p.environment = [:]
            try p.run()
            answer(nil)
        } catch { answer((error as? UpdateRefusal ?? .broken).rawValue) }
    }
}

/// Ждёт выхода приложения, открывает новое и убирает прежнее. Новое не открылось — прежнее возвращается
private func reopen(_ pid: Int32, _ app: URL, _ old: URL) {
    // Служба уходит вместе с приложением, а этот процесс должен остаться
    setsid()
    let queue = kqueue()
    var ask = kevent(ident: UInt(pid), filter: Int16(EVFILT_PROC), flags: UInt16(EV_ADD), fflags: NOTE_EXIT, data: 0, udata: nil), said = kevent()
    if kevent(queue, &ask, 1, nil, 0, nil) == 0 { kevent(queue, nil, 0, &said, 1, nil) }
    if Installer.run("/usr/bin/open", app.path) != 0, Installer(app: app, team: "").swap(with: old.appending(path: app.lastPathComponent)) {
        _ = Installer.run("/usr/bin/open", app.path)
    }
    try? FileManager.default.removeItem(at: old)
}

let args = CommandLine.arguments
if args.count == 5, args[1] == "--reopen", let pid = Int32(args[2]) {
    reopen(pid, URL(fileURLWithPath: args[3]), URL(fileURLWithPath: args[4]))
} else {
    let service = Service()
    let listener = NSXPCListener.service()
    listener.delegate = service
    listener.resume()
}
