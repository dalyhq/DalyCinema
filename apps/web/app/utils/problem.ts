import type { Problem } from '~/api/types'

const PLATFORMS: Record<string, string> = { web: 'Web', ios: 'iPhone', ipados: 'iPad', macos: 'Mac', tvos: 'Apple TV', visionos: 'Vision Pro', android: 'Android', androidtv: 'Android TV', quest: 'Meta Quest', windows: 'Windows' }
/** Где случилось: «iPhone 1.2.0», а у сайта — браузер */
export const problemWhere = (p: Problem) => (p.platform === 'web' ? p.system ?? 'Web' : `${PLATFORMS[p.platform.toLowerCase()] ?? p.platform} ${p.app}`)

/** Заполненная форма issue: её ещё прочитают перед отправкой, а внутри только очищенный текст */
export function issueLink(repository: string, p: Problem) {
  const first = p.outgoing.split('\n')[0]!
  const title = first.length > 70 ? `${first.slice(0, 69).trimEnd()}…` : first
  const about = [`DalyCinema ${p.server}`, problemWhere(p), p.platform !== 'web' && p.system, p.screen].filter(Boolean).join('\n')
  return `https://github.com/${repository}/issues/new?${new URLSearchParams({ title, body: `${p.outgoing}\n\n\`\`\`text\n${about}\n\`\`\``, labels: 'bug' })}`
}
