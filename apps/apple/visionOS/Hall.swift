import RealityKit
import SwiftUI

/// Свой кинозал: тёмная комната с экраном впереди. Фильм ставит на экран и приглушает свет сама система.
@MainActor @Observable final class Hall {
    /// Ряд, с которого смотрят: зал сдвигается к зрителю или от него
    enum Seat: String, CaseIterable {
        case near, middle, far
        var name: String { switch self { case .near: L("Ближний ряд"); case .middle: L("Середина зала"); case .far: L("Дальний ряд") } }
        /// Метры к экрану от места посередине
        var shift: Float { switch self { case .near: 3; case .middle: 0; case .far: -3 } }
    }
    private(set) var open = false
    var seat = Seat(rawValue: UserDefaults.standard.string(forKey: "hallSeat") ?? "") ?? .middle {
        didSet { UserDefaults.standard.set(seat.rawValue, forKey: "hallSeat") }
    }
    @ObservationIgnored private var dismiss: DismissImmersiveSpaceAction?

    func enter(_ space: OpenImmersiveSpaceAction, _ dismiss: DismissImmersiveSpaceAction) async {
        self.dismiss = dismiss
        guard !open else { return }
        open = await space(id: Scenes.hall) == .opened
    }
    func close() async {
        guard open else { return }
        await dismiss?()
        open = false
    }
    /// Вышли колёсиком или кнопкой на шлеме
    func left() { open = false }
}

struct HallView: View {
    @Environment(Hall.self) private var hall
    @State private var room = Entity()
    var body: some View {
        RealityView { content in
            // Размеры — как в scripts/hall.py: по ним посчитан отсвет на стенах
            let screen = Entity()
            screen.position = [0, 1.95, -8.5]
            var dock = DockingRegionComponent()
            dock.width = 9
            screen.components.set(dock)
            room.addChild(screen)
            if let url = Bundle.main.url(forResource: "Hall", withExtension: "usda", subdirectory: "Hall"), let walls = try? await Entity(contentsOf: url) { room.addChild(walls) }
            room.position.z = hall.seat.shift
            content.add(room)
        }
        .onChange(of: hall.seat) { room.position.z = hall.seat.shift }
        .onDisappear { hall.left() }
        // Руки в темноте отвлекают от фильма
        .upperLimbVisibility(.hidden)
    }
}
