import Foundation

@MainActor
enum HomeText {
    static var title: String { L("Домашний агент") }
    static var about: String { L("Плагины откроют сайты с\u{00A0}адреса этого Mac. Агент один на\u{00A0}компьютер, общий с\u{00A0}DalyWave. Видео через него не\u{00A0}идёт.") }
    static var foreign: String { L("На\u{00A0}этом Mac его включил другой человек. Включите\u{00A0}— и\u{00A0}компьютер перейдёт к\u{00A0}вам.") }
    static var failed: String { L("Не\u{00A0}получилось подключить этот Mac") }
    static func through(_ app: String) -> String { L("Работает в\u{00A0}приложении \(app)") }

    /// Что случилось и что с этим делать
    static func why(_ s: AgentModel.Status, primary: String?, hub: String) -> String? {
        switch s {
        case .offline: L("\(hub) не\u{00A0}отвечает. Агент подключится сам, когда он вернётся.")
        case .replaced: primary.map { L("Основной\u{00A0}— «\($0)». Сменить его можно в\u{00A0}\(hub).") } ?? AgentText.why(.replaced, host: nil)
        case .refused(.badToken): L("Этот Mac отвязали. Включите агента ещё раз.")
        case .refused(.insecure): L("Агенту нужен адрес \(hub) с\u{00A0}https.")
        case .refused(.oldAgent): L("\(hub) новее приложения. Обновите DalyCinema на\u{00A0}этом Mac.")
        case .refused: L("\(hub) не\u{00A0}принял этот Mac.")
        default: nil
        }
    }
}
