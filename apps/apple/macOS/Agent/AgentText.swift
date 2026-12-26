import Foundation

@MainActor
enum AgentText {
    static func title(_ k: AgentModel.Kind) -> String {
        k == .own ? L("Мой компьютер") : L("Общий агент")
    }
    static var use: String { L("Работать на\u{00A0}этом Mac") }
    static func about(_ k: AgentModel.Kind) -> String {
        k == .own
            ? L("Плагины откроют сайты с\u{00A0}адреса этого Mac. Через него идут только ваши запросы, видео\u{00A0}— нет.")
            : L("Выбранные источники и\u{00A0}плагины ходят через этот Mac за\u{00A0}всех, у\u{00A0}кого нет своего. Видео и\u{00A0}раздачи качает сам сервер.")
    }
    static var missing: String {
        L("В\u{00A0}этой сборке приложения нет агента для этого Mac: соберите её там, где установлен Rust.")
    }

    static func status(_ s: AgentModel.Status) -> String {
        switch s {
        case .off: L("Выключен")
        case .paused: L("Приостановлен")
        case .connecting: L("Соединяется")
        case .online: L("На\u{00A0}связи")
        case .offline: L("Не\u{00A0}на\u{00A0}связи")
        case .replaced: L("На\u{00A0}другом компьютере")
        case .refused: L("Не\u{00A0}подключён")
        }
    }
    /// Что случилось и что с этим делать
    static func why(_ s: AgentModel.Status, host: String?, own: Bool = false) -> String? {
        switch s {
        case .offline: L("Сервер не\u{00A0}отвечает. Агент подключится сам, когда он вернётся.")
        case .replaced:
            (host.map { L("Сейчас работает «\($0)».") + " " } ?? "")
                + L("Этот Mac подключится сам, когда место освободится.")
        case .refused(.badToken) where own: L("Этот Mac отключили на\u{00A0}сайте или забрали доступ.")
        case .refused(.badToken): L("Доступ отозвали на\u{00A0}сайте или выдали другому компьютеру.")
        case .refused(.insecure): insecure
        case .refused(.oldAgent): L("Сервер новее приложения. Обновите DalyCinema на\u{00A0}этом Mac.")
        case .refused(.oldServer): oldServer
        case .refused: L("Сервер не\u{00A0}принял агента.")
        default: nil
        }
    }
    static var insecure: String {
        L("Агенту нужен адрес сервера с\u{00A0}https: по\u{00A0}http токен ушёл бы по\u{00A0}сети открытым. Исключение — сервер на\u{00A0}этом же Mac.")
    }
    static var oldServer: String { L("Сервер ещё не\u{00A0}умеет работать с\u{00A0}агентом. Обновите его.") }

    static var connect: String { L("Подключить этот Mac") }
    static var cancel: String { L("Отмена") }
    static func other(_ host: String?) -> String {
        host.map { L("Агент уже работает на\u{00A0}компьютере «\($0)»") }
            ?? L("Агент уже настроен на\u{00A0}другом компьютере")
    }
    static var otherNote: String { L("Он бывает только один: тот компьютер отключится.") }

    static var through: String { L("Ходят через этот Mac") }
    static var nobody: String { L("Пока никто. Отметьте источники и\u{00A0}плагины на\u{00A0}сайте.") }
    static var site: String { L("Открыть источники на\u{00A0}сайте") }
    static var failed: String { L("не\u{00A0}ответил") }

    static var access: String { L("Разрешения") }
    static var home: String { L("Домашняя сеть") }
    static var computer: String { L("Этот компьютер") }
    static var accessNote: String {
        L("Нужны, только если сам источник стоит у\u{00A0}вас дома или на\u{00A0}этом Mac. Плагину её нужно открыть ещё и\u{00A0}на\u{00A0}сайте.")
    }
    static var login: String { L("Запускать при входе в\u{00A0}систему") }
    static var loginNote: String { L("Окно не\u{00A0}откроется: DalyCinema появится только в\u{00A0}строке меню.") }
    static var loginBlocked: String { L("Разрешите запуск в\u{00A0}Системных настройках") }

    static var open: String { L("Открыть DalyCinema") }
    static var pause: String { L("Приостановить") }
    static var resume: String { L("Продолжить") }
    static var quit: String { L("Завершить DalyCinema") }
}
