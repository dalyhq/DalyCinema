import Foundation

enum APIError: LocalizedError, Equatable {
    case unauthorized
    case server(status: Int, code: String, message: String)
    case badResponse
    case offline(String)

    var errorDescription: String? {
        switch self {
        case .unauthorized: L("Нужно войти заново")
        case .server(_, _, let message): message
        case .badResponse: L("Сервер ответил непонятно. Возможно, приложение или сервер пора обновить")
        case .offline(let why): why
        }
    }
    /// Раздача отвечает, но медленно: скачанное не пропадает, и такой же запрос продолжит ждать
    var isTorrentSlow: Bool { if case .server(_, "torrent_slow", _) = self { true } else { false } }
    /// Плагину нужен аккаунт самого человека
    var isPluginAccount: Bool { if case .server(_, let code, _) = self { code == "plugin_account" || code == "plugin_login" } else { false } }
    var isNotFound: Bool { if case .server(404, _, _) = self { true } else { false } }
    /// До сервера не дошло: нет связи или он перезапускается, и отвечает только прокси
    var isAway: Bool {
        switch self {
        case .offline, .server(502...504, _, _): true
        default: false
        }
    }
}

protocol Transport: Sendable {
    func send(_ request: URLRequest) async throws -> (Data, Int)
    func socket(_ request: URLRequest) -> any Socket
    /// Ответ, который приходит по частям: непустые строки по мере готовности. Не 200 или не поток — ошибка
    func lines(_ request: URLRequest) -> AsyncThrowingStream<String, any Error>
}

extension Transport {
    func lines(_: URLRequest) -> AsyncThrowingStream<String, any Error> { AsyncThrowingStream { $0.finish(throwing: APIError.badResponse) } }
}

/// Двусторонняя связь: текстовые сообщения, пока не закроют.
protocol Socket: Sendable {
    func send(_ text: String) async throws
    func receive() async throws -> String
    func close()
    /// Чем сервер ответил на просьбу о связи: 101 — открыл
    var status: Int? { get }
}
extension Socket { var status: Int? { nil } }

private struct WebSocket: Socket {
    let task: URLSessionWebSocketTask
    func send(_ text: String) async throws { try await task.send(.string(text)) }
    func receive() async throws -> String {
        switch try await task.receive() {
        case .string(let s): s
        case .data(let d): String(decoding: d, as: UTF8.self)
        @unknown default: ""
        }
    }
    func close() { task.cancel(with: .goingAway, reason: nil) }
    var status: Int? { (task.response as? HTTPURLResponse)?.statusCode }
}

struct NetworkTransport: Transport {
    static let session: URLSession = {
        let c = URLSessionConfiguration.default
        c.timeoutIntervalForRequest = 20
        c.waitsForConnectivity = false
        c.httpCookieStorage = nil
        c.urlCache = nil
        return URLSession(configuration: c)
    }()

    func send(_ request: URLRequest) async throws -> (Data, Int) {
        do {
            let (data, response) = try await Self.session.data(for: request)
            guard let http = response as? HTTPURLResponse else { throw APIError.badResponse }
            return (data, http.statusCode)
        } catch let e as URLError {
            if e.code == .cancelled { throw CancellationError() }
            throw APIError.offline(Self.explain(e))
        }
    }

    func socket(_ request: URLRequest) -> any Socket {
        let task = Self.session.webSocketTask(with: request)
        task.resume()
        return WebSocket(task: task)
    }

    func lines(_ request: URLRequest) -> AsyncThrowingStream<String, any Error> {
        AsyncThrowingStream { out in
            let task = Task {
                do {
                    let (bytes, response) = try await Self.session.bytes(for: request)
                    // Сервер постарше отвечает на незнакомый адрес страницей сайта
                    guard let http = response as? HTTPURLResponse, http.statusCode == 200, http.mimeType == "text/event-stream" else { throw APIError.badResponse }
                    for try await line in bytes.lines { out.yield(line) }
                    out.finish()
                } catch { out.finish(throwing: error) }
            }
            out.onTermination = { _ in task.cancel() }
        }
    }

    private static func explain(_ e: URLError) -> String {
        switch e.code {
        case .notConnectedToInternet: L("Нет сети")
        case .timedOut: L("Сервер не отвечает")
        case .cannotFindHost, .dnsLookupFailed: L("Такого адреса нет")
        case .cannotConnectToHost, .networkConnectionLost: L("Не удалось подключиться к серверу")
        case .secureConnectionFailed, .serverCertificateUntrusted, .serverCertificateHasUnknownRoot, .serverCertificateHasBadDate:
            L("Не удалось проверить сертификат сервера")
        default: L("Не удалось связаться с сервером")
        }
    }
}

struct APIClient: Sendable {
    let base: URL
    var token: String?
    /// Что включено на сервере: известно после входа
    var features: Features?
    let transport: any Transport

    init(base: URL, token: String? = nil, transport: any Transport = NetworkTransport()) {
        self.base = base
        self.token = token
        self.transport = transport
    }

    static let decoder = decoder(for: nil)
    static func decoder(for features: Features?) -> JSONDecoder {
        let d = JSONDecoder()
        if let features { d.userInfo[.features] = features }
        d.dateDecodingStrategy = .custom { decoder in
            let s = try decoder.singleValueContainer().decode(String.self)
            guard let date = parseDate(s) else {
                throw DecodingError.dataCorrupted(.init(codingPath: decoder.codingPath, debugDescription: "bad date \(s)"))
            }
            return date
        }
        return d
    }

    /// RFC 3339; доли секунды отбрасываются — сервер отдаёт их с разной точностью.
    static func parseDate(_ s: String) -> Date? {
        let clean = s.replacing(/\.\d+/, with: "")
        return try? Date(clean, strategy: .iso8601)
    }

    /// Адрес из ответа сервера: относительный путь или полный URL.
    func resolve(_ path: String) -> URL? {
        URL(string: path, relativeTo: base)?.absoluteURL
    }

    /// Картинка не уже `width` точек экрана. Размер умеют выбирать свой сервер и TMDB; остальное — как есть.
    func image(_ path: String?, width: Int) -> URL? {
        guard let path, let url = resolve(path) else { return nil }
        if path.hasPrefix("/api/images/") {
            // `q` меняется вместе со сжатием на сервере: адрес с прежним хранится год
            return url.appending(queryItems: [URLQueryItem(name: "w", value: String(width)), URLQueryItem(name: "q", value: "2")])
        }
        guard let m = path.wholeMatch(of: /(https:\/\/image\.tmdb\.org\/t\/p\/)(?:w(?:342|500|780|1280)|original)(\/.+\.jpg)/) else { return url }
        let size = [342, 500, 780, 1280].first { $0 >= width }.map { "w\($0)" } ?? "original"
        return URL(string: "\(m.1)\(size)\(m.2)")
    }

    /// Ответы, которых ждут от чужих серверов и участников раздачи: до минуты с запасом.
    static let patient: TimeInterval = 75

    func get<T: Decodable>(_ path: String, _ query: [String: String?] = [:], timeout: TimeInterval? = nil) async throws -> T {
        try decode(await raw("GET", path, query: query, timeout: timeout))
    }
    /// Первый вопрос серверу. Соединение изредка зависает, хотя сервер жив: ждём недолго и спрашиваем ещё раз
    func first<T: Decodable>(_ path: String) async throws -> T {
        do { return try await get(path, timeout: 6) } catch APIError.offline {
            try await Task.sleep(for: .milliseconds(400))
            return try await get(path)
        }
    }
    func send<T: Decodable>(_ method: String, _ path: String, _ body: (any Encodable & Sendable)? = nil, timeout: TimeInterval? = nil) async throws -> T {
        try decode(await raw(method, path, body: body, timeout: timeout))
    }
    func call(_ method: String, _ path: String, _ body: (any Encodable & Sendable)? = nil) async throws {
        _ = try await raw(method, path, body: body)
    }

    /// Ответ как есть: у некоторых адресов он бывает пустым
    func post(_ path: String, _ body: any Encodable & Sendable) async throws -> Data { try await raw("POST", path, body: body) }

    /// Файл с сервера: картинка или звук за входом.
    func data(_ path: String) async throws -> Data { try await raw("GET", path) }
    /// Файл на сервер — телом запроса, как есть.
    func upload<T: Decodable>(_ path: String, _ file: Data, _ query: [String: String?] = [:]) async throws -> T {
        try decode(await raw("POST", path, query: query, file: file, timeout: Self.patient))
    }

    /// То же, когда ответ пуст.
    func put(_ path: String, _ file: Data, _ query: [String: String?] = [:]) async throws {
        _ = try await raw("POST", path, query: query, file: file, timeout: Self.patient)
    }

    func socket(_ path: String) -> (any Socket)? {
        guard let url = resolve(path), var parts = URLComponents(url: url, resolvingAgainstBaseURL: true) else { return nil }
        parts.scheme = parts.scheme == "https" ? "wss" : "ws"
        guard let ws = parts.url else { return nil }
        var r = URLRequest(url: ws)
        if let token { r.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        return transport.socket(r)
    }

    /// Живой ответ (SSE): события по порядку. Перестали слушать — сервер бросает работу.
    func events<T: Decodable & Sendable>(_ path: String, _ query: [String: String?] = [:]) throws -> AsyncThrowingStream<LiveEvent<T>, any Error> {
        var r = try request("GET", path, query: query, timeout: Self.patient)
        r.setValue("text/event-stream", forHTTPHeaderField: "Accept")
        let lines = transport.lines(r)
        return AsyncThrowingStream { out in
            let task = Task {
                do {
                    var name = ""
                    for try await line in lines {
                        if line.hasPrefix("event:") { name = line.dropFirst(6).trimmingCharacters(in: .whitespaces) }
                        guard line.hasPrefix("data:"), let e = try LiveEvent<T>(name, Data(line.dropFirst(5).utf8)) else { continue }
                        out.yield(e)
                    }
                    out.finish()
                } catch { out.finish(throwing: error) }
            }
            out.onTermination = { _ in task.cancel() }
        }
    }

    private func decode<T: Decodable>(_ data: Data) throws -> T {
        do { return try Self.decoder(for: features).decode(T.self, from: data) } catch {
            #if DEBUG
            print("decode \(T.self): \(error)")
            #endif
            throw APIError.badResponse
        }
    }

    private func request(_ method: String, _ path: String, query: [String: String?] = [:], timeout: TimeInterval? = nil) throws -> URLRequest {
        guard var parts = URLComponents(url: base.appending(path: "/"), resolvingAgainstBaseURL: true) else { throw APIError.badResponse }
        let split = path.split(separator: "?", maxSplits: 1)
        parts.path = String(split.first ?? "")
        var items = split.count > 1 ? URLComponents(string: "?\(split[1])")?.queryItems ?? [] : []
        items += query.compactMap { k, v in v.map { URLQueryItem(name: k, value: $0) } }.sorted { $0.name < $1.name }
        if !items.isEmpty { parts.queryItems = items }
        // «+» в запросе сервер читает как пробел
        parts.percentEncodedQuery = parts.percentEncodedQuery?.replacingOccurrences(of: "+", with: "%2B")
        guard let url = parts.url else { throw APIError.badResponse }

        var r = URLRequest(url: url)
        r.httpMethod = method
        if let timeout { r.timeoutInterval = timeout }
        r.setValue("application/json", forHTTPHeaderField: "Accept")
        // Названия полок сервер пишет на языке запроса, а приложение — на русском
        r.setValue(Lang.now.code, forHTTPHeaderField: "Accept-Language")
        if let token { r.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        return r
    }

    private func raw(_ method: String, _ path: String, query: [String: String?] = [:], body: (any Encodable & Sendable)? = nil, file: Data? = nil,
                     timeout: TimeInterval? = nil) async throws -> Data {
        var r = try request(method, path, query: query, timeout: timeout)
        if let body {
            r.setValue("application/json", forHTTPHeaderField: "Content-Type")
            r.httpBody = try JSONEncoder().encode(body)
        }
        if let file {
            r.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
            r.httpBody = file
        }
        let (data, status): (Data, Int)
        do { (data, status) = try await transport.send(r) } catch let e as APIError {
            await Trail.api(method, path, 0)
            throw e
        }
        guard !(200..<300).contains(status) else { return data }
        await Trail.api(method, path, status)
        // Неверный пароль — не отозванный вход: сервер сам скажет, что не так
        if status == 401, !path.hasPrefix("/api/auth/") { throw APIError.unauthorized }
        struct Body: Decodable { struct E: Decodable { var code: String; var message: String }; var error: E }
        let e = try? JSONDecoder().decode(Body.self, from: data).error
        throw APIError.server(status: status, code: e?.code ?? "unknown", message: e?.message ?? L("Ошибка сервера (\(status))"))
    }
}

/// Тело `{}` и простые тела из пар «ключ — значение».
struct JSONBody: Encodable, Sendable {
    enum Value: Sendable { case string(String), int(Int), double(Double), bool(Bool), null, object([String: Value]), strings([String]), ints([Int]) }
    let fields: [String: Value]
    init(_ fields: [String: Value]) { self.fields = fields }

    private struct Key: CodingKey {
        var stringValue: String
        var intValue: Int? { nil }
        init(stringValue: String) { self.stringValue = stringValue }
        init?(intValue: Int) { nil }
    }
    func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: Key.self)
        for (k, v) in fields {
            let key = Key(stringValue: k)
            switch v {
            case .string(let s): try c.encode(s, forKey: key)
            case .int(let i): try c.encode(i, forKey: key)
            case .double(let d): try c.encode(d, forKey: key)
            case .bool(let b): try c.encode(b, forKey: key)
            case .null: try c.encodeNil(forKey: key)
            case .object(let o): try c.encode(JSONBody(o), forKey: key)
            case .strings(let a): try c.encode(a, forKey: key)
            case .ints(let a): try c.encode(a, forKey: key)
            }
        }
    }
}

extension JSONBody.Value {
    static func maybe(_ s: String?) -> Self { s.map { .string($0) } ?? .null }
}

enum ServerAddress {
    /// «cinema.local:8500» → http://cinema.local:8500, «cinema.example.com» → https://…
    /// Возвращает варианты по порядку попыток.
    static func candidates(_ input: String) -> [URL] {
        var s = input.trimmingCharacters(in: .whitespacesAndNewlines)
        while s.hasSuffix("/") { s.removeLast() }
        guard !s.isEmpty else { return [] }
        if s.lowercased().hasPrefix("http://") || s.lowercased().hasPrefix("https://") {
            return [origin(s)].compactMap(\.self)
        }
        guard !s.contains("://") else { return [] }
        let host = s.split(separator: "/").first.map(String.init) ?? s
        let name = host.split(separator: ":").first.map(String.init) ?? host
        let local = !name.contains(".") || name.hasSuffix(".local") || name.wholeMatch(of: /[\d.]+/) != nil
        return (local ? ["http://", "https://"] : ["https://", "http://"]).compactMap { origin($0 + s) }
    }
    private static func origin(_ s: String) -> URL? {
        guard let u = URLComponents(string: s), let host = u.host, !host.isEmpty else { return nil }
        var o = URLComponents()
        o.scheme = u.scheme?.lowercased(); o.host = host; o.port = u.port
        return o.url
    }
}
