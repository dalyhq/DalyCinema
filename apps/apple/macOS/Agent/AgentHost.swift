import Foundation

@MainActor
protocol AgentRunning: AnyObject {
    var onEvent: ((AgentEvent) -> Void)? { get set }
    func start(_ config: AgentConfig)
    func stop()
    /// Дожидается, пока отпущенный помощник выйдет
    func left() async
}
extension AgentRunning { func left() async {} }

/// Держит помощника запущенным: упал — поднимает с нарастающей паузой.
/// Токен уходит только в stdin. Умрёт приложение — канал закроется, и помощник выйдет сам.
/// Один и тот же файл ведёт и агента этого сервера (`run`), и агента DalyHub (`hub`).
@MainActor
final class AgentHost: AgentRunning, HomeRunning {
    /// Помощник, собранный вместе с приложением (`scripts/agent.sh`)
    static var bundled: URL? {
        let u = Bundle.main.bundleURL.appending(path: "Contents/Helpers/dalycinema-agent")
        return FileManager.default.isExecutableFile(atPath: u.path) && fits(u) ? u : nil
    }
    /// Собран ли файл и под этот Mac: без цели Rust для Intel помощник бывает только под Apple silicon
    static func fits(_ file: URL, cpu: Int32 = here) -> Bool {
        guard let list = CFBundleCopyExecutableArchitecturesForURL(file as CFURL) as? [Int32] else { return true }
        return list.contains(cpu)
    }
    #if arch(arm64)
    static let here = CPU_TYPE_ARM64
    #else
    static let here = CPU_TYPE_X86_64
    #endif

    var onEvent: ((AgentEvent) -> Void)?
    var onLine: ((String) -> Void)?
    private let binary: URL
    private let pauses: [Duration]
    /// Проработал столько — следующее падение снова считается первым
    private let steady: Duration

    private final class Run { let process = Process(); let input = Pipe(); let output = Pipe() }
    private var run: Run?
    private var job: (arguments: [String], line: Data)?
    /// Сказано, пока помощник ещё не запущен
    private var waiting: [Data] = []
    /// Уже отпущен, но ещё выходит
    private var leaving: Process?
    private var failures = 0
    private var again: Task<Void, Never>?
    var pid: Int32? { run?.process.processIdentifier }

    init(binary: URL, pauses: [Duration] = [.seconds(1), .seconds(2), .seconds(5), .seconds(15), .seconds(60)], steady: Duration = .seconds(60)) {
        (self.binary, self.pauses, self.steady) = (binary, pauses, steady)
    }

    func start(_ config: AgentConfig) { start(["run", "--stdio"], config.line) }
    func start(_ arguments: [String], _ line: Data) {
        stop()
        job = (arguments, line)
        failures = 0
        launch()
    }
    func send(_ line: Data) {
        if let run { try? run.input.fileHandleForWriting.write(contentsOf: line) } else if job != nil { waiting.append(line) }
    }

    func stop() {
        again?.cancel()
        again = nil
        job = nil
        waiting = []
        guard let r = run else { return }
        run = nil
        try? r.input.fileHandleForWriting.write(contentsOf: AgentConfig.stop)
        try? r.input.fileHandleForWriting.close()
        let p = r.process
        leaving = p
        Task {
            // Не вышел сам — помогаем
            try? await Task.sleep(for: .seconds(3))
            if p.isRunning { p.terminate() }
            try? await Task.sleep(for: .seconds(2))
            if p.isRunning { kill(p.processIdentifier, SIGKILL) }
        }
    }

    func left() async { while let p = leaving, p.isRunning { try? await Task.sleep(for: .milliseconds(20)) } }

    private func launch() {
        guard let job else { return }
        // Прежний успел бы подключиться вслед за новым и занять его место на сервере
        if let p = leaving, p.isRunning {
            again = Task {
                while p.isRunning, !Task.isCancelled { try? await Task.sleep(for: .milliseconds(20)) }
                if !Task.isCancelled { launch() }
            }
            return
        }
        leaving = nil
        let r = Run(), p = r.process
        p.executableURL = binary
        p.arguments = job.arguments
        // Из среды — ничего своего: в ней могли оказаться чужие ключи и прокси
        p.environment = ["HOME": NSHomeDirectory(), "TMPDIR": NSTemporaryDirectory()]
        p.standardInput = r.input
        p.standardOutput = r.output
        p.standardError = FileHandle.nullDevice
        // Помощник мог уже упасть: запись в закрытый канал не должна уронить приложение
        _ = fcntl(r.input.fileHandleForWriting.fileDescriptor, F_SETNOSIGPIPE, 1)

        let (exits, exited) = AsyncStream.makeStream(of: Void.self)
        p.terminationHandler = { _ in exited.yield(); exited.finish() }
        let (chunks, chunk) = AsyncStream.makeStream(of: Data.self)
        r.output.fileHandleForReading.readabilityHandler = { h in
            let d = h.availableData
            if d.isEmpty { h.readabilityHandler = nil; chunk.finish() } else { chunk.yield(d) }
        }
        do { try p.run() } catch {
            r.output.fileHandleForReading.readabilityHandler = nil
            return failed(lived: .zero)
        }
        run = r
        let born = ContinuousClock.now
        onEvent?(.state(.connecting, nil))
        for line in [job.line] + waiting { try? r.input.fileHandleForWriting.write(contentsOf: line) }
        waiting = []
        Task {
            var lines = LineCutter()
            for await d in chunks {
                for line in lines.add(d) where run === r {
                    onLine?(line)
                    if let e = AgentEvent(line: line) { onEvent?(e) }
                }
            }
            // Сначала дочитано последнее слово, потом разбираемся, почему вышел
            for await _ in exits {}
            guard run === r else { return }
            run = nil
            failed(lived: born.duration(to: .now))
        }
    }

    private func failed(lived: Duration) {
        if lived >= steady { failures = 0 }
        let pause = pauses[min(failures, pauses.count - 1)]
        failures += 1
        onEvent?(.state(.connecting, nil))
        again = Task {
            try? await Task.sleep(for: pause)
            if !Task.isCancelled { launch() }
        }
    }
}
