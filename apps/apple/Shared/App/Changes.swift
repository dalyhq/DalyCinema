import Foundation

/// Перемены с других устройств: пока приложение на экране, сервер говорит о них сам.
extension AppModel {
    /// Держит связь, пока задачу не отменят: приложение ушло с экрана или человек вышел.
    func listen() async {
        guard let who = me?.id else { return }
        // Только что вошли — всё и так свежее, вернулись на экран — пока спали, связи не было
        if !fresh { await reread() }
        fresh = false
        var fails = 0
        while !Task.isCancelled, me?.id == who {
            var old = false
            // Своё так и не ушло — связи нет, слушать рано. Поэтому пока она открыта, ждать в очереди нечему
            if !wishes.held {
                guard let socket = api?.socket("/api/me/changes") else { return }
                link = socket
                let since = ContinuousClock.now
                await withTaskCancellationHandler {
                    while let text = try? await socket.receive() {
                        guard !Task.isCancelled else { break }
                        if let m = try? APIClient.decoder.decode(AccountHear.self, from: Data(text.utf8)) { await hear(m) }
                    }
                } onCancel: { socket.close() }
                socket.close()
                // Продержалась — обрыв случайный, начинаем с короткой паузы
                if since.duration(to: .now) > .seconds(30) { fails = 0 }
                old = socket.status == 404
            }
            guard !Task.isCancelled, me?.id == who else { return }
            guard (try? await Task.sleep(for: .seconds(AccountHear.wait(fails, old: old)))) != nil else { return }
            fails += 1
            if !old || wishes.held { await reread() }
        }
    }

    func hear(_ m: AccountHear) async {
        switch m {
        case .settings(let s): hear(s)
        case .title(let id): touch(title: id)
        case .access("session_closed"): handle(APIError.unauthorized)
        // Вход цел, но прав не осталось: что показать, скажет сам сервер
        case .access: await closePlayer(); await loadMe()
        case .unknown: break
        }
    }

    /// Связи не было: сначала уходит своё, потом спрашиваем, что поменяли за это время.
    func reread() async {
        await sendWishes()
        guard let api, let who = me?.id, !wishes.held else { return }
        let turn = wishes.last
        do {
            let me: Me = try await api.get("/api/me")
            guard self.me?.id == who else { return }
            // Пока спрашивали, человек выбрал новое: ответ о нём может не знать
            guard wishes.last == turn else { return await reread() }
            take(me)
            touch(title: nil)
        } catch APIError.unauthorized { handle(APIError.unauthorized) } catch { /* скажет следующий запрос */ }
    }
}
