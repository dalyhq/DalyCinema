#if SELF_UPDATE
import Foundation
import Security

/// Подписи Apple: своя и скачанного.
enum Signature {
    /// Developer ID этой команды. Команда берётся из своей подписи, а не из кода и не с сервера
    static func developer(_ team: String) -> String {
        "anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = \"\(team)\""
    }

    /// Команда этой программы; nil — подписана не Developer ID: из App Store, отладочная или без подписи
    static let ownTeam: String? = {
        var me: SecCode?, still: SecStaticCode?
        guard SecCodeCopySelf([], &me) == errSecSuccess, let me, SecCodeCopyStaticCode(me, [], &still) == errSecSuccess, let still,
              let team = info(still)[kSecCodeInfoTeamIdentifier as String] as? String, team.wholeMatch(of: /[A-Z0-9]+/) != nil,
              let demand = try? requirement(developer(team)), SecCodeCheckValidity(me, [], demand) == errSecSuccess else { return nil }
        return team
    }()

    struct Program { var id: String?; var info: [String: Any]?
        var version: AppVersion? { AppVersion(info: info) }
    }
    /// Проверяет файл или приложение целиком: строго, все архитектуры и всё вложенное. Info.plist — тот, что под подписью
    @discardableResult
    static func check(_ file: URL, _ demand: String) throws(UpdateRefusal) -> Program {
        var code: SecStaticCode?
        guard SecStaticCodeCreateWithPath(file as CFURL, [], &code) == errSecSuccess, let code else { throw .alien }
        let flags = SecCSFlags(rawValue: kSecCSStrictValidate | kSecCSCheckAllArchitectures | kSecCSCheckNestedCode | kSecCSRestrictSymlinks)
        guard let demand = try? requirement(demand), SecStaticCodeCheckValidity(code, flags, demand) == errSecSuccess else { throw .alien }
        let i = info(code)
        return Program(id: i[kSecCodeInfoIdentifier as String] as? String, info: i[kSecCodeInfoPList as String] as? [String: Any])
    }

    private static func requirement(_ text: String) throws(UpdateRefusal) -> SecRequirement {
        var r: SecRequirement?
        guard SecRequirementCreateWithString(text as CFString, [], &r) == errSecSuccess, let r else { throw .alien }
        return r
    }
    private static func info(_ code: SecStaticCode) -> [String: Any] {
        var d: CFDictionary?
        SecCodeCopySigningInformation(code, SecCSFlags(rawValue: kSecCSSigningInformation), &d)
        return d as? [String: Any] ?? [:]
    }
}
#endif
