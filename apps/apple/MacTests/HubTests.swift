import Foundation
import Testing

/// То, что появляется рядом с DalyHub, на встроенных данных: саундтрек тайтла и приватная сессия. Старый сервер о них молчит.
@MainActor
@Suite(.serialized)
struct HubTests {
    private func app(_ scenario: String) async -> AppModel {
        let a = AppModel()
        await a.launch(with: APIClient(base: URL(string: "http://127.0.0.1:9")!, token: "mock", transport: MockTransport(scenario: scenario)))
        return a
    }
    private func title(_ id: String, _ app: AppModel) async -> TitleModel {
        let m = TitleModel(id: id)
        await m.load(app)
        // Страница уже есть, саундтрек спрашивают отдельно
        #expect(m.value != nil && m.soundtrack == nil)
        await m.loadSoundtrack(app)
        return m
    }

    @Test func soundtrack() async throws {
        let app = await app("full")
        let s = try #require(await title("saito", app).soundtrack)
        #expect(s.app?.scheme == "dalywave" && s.web?.host() == "wave.example" && s.playlist == false)
        #expect(await title("last-car", app).soundtrack?.playlist == true)
        #expect(await title("paper-boats", app).soundtrack == nil)
        #expect(await title("saito", self.app("old")).soundtrack == nil)
    }
    @Test func privateSession() async {
        let app = await app("full")
        #expect(app.settings?.privateSession == false)
        await app.updateSettings(JSONBody(["privateSession": .bool(true)]))
        #expect(app.settings?.privateSession == true && app.settings?.friendsSee != false)
        #expect(await self.app("old").settings?.privateSession == nil)
    }
}
