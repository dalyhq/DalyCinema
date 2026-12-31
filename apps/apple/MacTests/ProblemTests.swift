import Foundation
import Testing

@MainActor struct ProblemTests {
    @Test func stepsKeepNoSearchWords() {
        Trail.screen("home")
        for _ in 0..<3 { Trail.api("GET", "/api/search?q=вымысел", 500) }
        Trail.screen("problem")
        #expect(Trail.steps.suffix(3).map(\.what) == ["home", "GET /api/search 500", "problem"])
        #expect(Trail.place == "home")
    }
    @Test func screensAreNamedByKind() {
        #expect(Route.title("вымысел", card: nil).kind == "title")
        #expect(Route.pluginCatalog.kind == "plugin-catalog")
        #expect(Route.part(.account).kind == "settings-account")
    }
    /// Так сбой записывает MetricKit: сверху место падения, глубже — кто вызвал
    @Test func aCrashKeepsTheThreadThatFell() {
        let json = """
        {"callStackPerThread":true,"callStacks":[
          {"threadAttributed":false,"callStackRootFrames":[{"binaryUUID":"0A1B2C3D-0000-4000-8000-000000000009","offsetIntoBinaryTextSegment":1,"binaryName":"чужой","address":10}]},
          {"threadAttributed":true,"callStackRootFrames":[{"binaryUUID":"0A1B2C3D-0000-4000-8000-000000000001","offsetIntoBinaryTextSegment":564,"sampleCount":1,"binaryName":"DalyCinema","address":4660,
            "subFrames":[{"binaryUUID":"0A1B2C3D-0000-4000-8000-000000000002","offsetIntoBinaryTextSegment":808,"binaryName":"SwiftUI","address":9000}]}]}]}
        """
        let f = Crash.frames(Data(json.utf8))
        #expect(f.map(\.image.name) == ["DalyCinema", "SwiftUI"])
        #expect(f.map(\.image.base) == [4096, 8192])
        #expect(Crash.frames(Data("нет".utf8)).isEmpty)
    }
}
