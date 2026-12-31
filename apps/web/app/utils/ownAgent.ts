// Команды, которыми подключают свой компьютер: их копируют как есть
import type { AgentProgram, HomeAgentState } from '~/api/types'

export const AGENT_SYSTEMS = ['mac', 'windows', 'linux'] as const
export type AgentSystem = typeof AGENT_SYSTEMS[number]
export const AGENT_SYSTEM_NAMES: Record<AgentSystem, string> = { mac: 'Mac', windows: 'Windows', linux: 'Linux' }
const OS_NAMES: Record<string, string> = { macos: 'macOS', windows: 'Windows', linux: 'Linux' }
/** Через кого сервер ходит наружу: компьютер из DalyHub, а если его нет — подключённый здесь. Хаб молчит — считаем, что компьютер там есть */
export const agentReady = (a: HomeAgentState) => !!a.token || (!!a.hub && (!a.hub.known || !!a.hub.computer))
export const agentOnline = (a: HomeAgentState) => a.online || !!a.hub?.computer?.online
export const osName = (os: string | null) => os && (OS_NAMES[os] ?? os)

/** На каком компьютере открыт сайт. Телефон программу не запустит, но подключать могут и другой компьютер */
export const systemHere = (ua: string): AgentSystem => (ua.includes('Windows') ? 'windows' : /Linux|X11/.test(ua) && !ua.includes('Android') ? 'linux' : 'mac')
export const agentFile = (file: string) => `/api/agent/files/${file}`
/** Токен уходит только по https; сам себе компьютер — исключение */
export const agentReaches = (origin: string) => { const u = new URL(origin); return u.protocol === 'https:' || ['localhost', '127.0.0.1', '[::1]'].includes(u.hostname) }

export function agentCommands(system: 'windows' | 'linux', program: AgentProgram | null, origin: string, code: string) {
  const windows = system === 'windows'
  // Собранная из исходников ложится туда, где её находят по имени
  const run = !program ? 'dalycinema-agent' : windows ? `.\\${program.file}` : '~/.local/bin/dalycinema-agent'
  const get = !program
    ? 'cargo install --locked --path crates/agent'
    : windows ? null : `mkdir -p ~/.local/bin\ncurl -fLo ~/.local/bin/dalycinema-agent ${origin}${agentFile(program.file)}\nchmod +x ~/.local/bin/dalycinema-agent`
  return {
    get,
    pair: `${run} setup ${origin} ${code.slice(0, 4)}-${code.slice(4)}`,
    run: `${run} run`,
    auto: windows ? `${run} unit | cmd` : `mkdir -p ~/.config/systemd/user\n${run} unit > ~/.config/systemd/user/dalycinema-agent.service\nsystemctl --user enable --now dalycinema-agent`,
  }
}
