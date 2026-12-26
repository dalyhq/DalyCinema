// Моки «Своей озвучки». `?dub=ask` — сервер предлагает студию, `film`, `all`, `far` — что говорит страница тайтла, `none` — ничего
import type { DiscoverItem, DubMark, DubReach, MyDubs, Settings, TitleCard, TitleDetail } from '../types'

// eslint-disable-next-line @typescript-eslint/no-explicit-any -- тело запроса в моке любое
type Route = [string, RegExp, (m: string[], q: URLSearchParams, b: any) => unknown]
const NAMES: Record<string, string> = { st1: 'Jaskier', st2: 'AniLibria', st3: 'StudioBand' }

export function dubs({ flags, cards, settings }: { flags: URLSearchParams, cards: Map<string, TitleCard>, settings: Settings }) {
  const say = flags.get('dub')
  const studio = () => NAMES[settings.audioStudios[0] ?? '']
  const of = (id: string | null): DubMark | null => {
    const c = id ? cards.get(id) : null
    return c?.anime && studio() && say !== 'none' ? { studio: studio()!, here: c.id.length % 3 > 0 } : null
  }
  for (const c of cards.values()) c.dub = of(c.id)
  const mark = <T extends DiscoverItem>(d: T): T => ({ ...d, dub: of(d.titleId) })
  const more = (d: TitleDetail): TitleDetail => {
    if (!of(d.id)) return d
    const at = (episode: number, season = 1) => ({ season, episode })
    const reach: Pick<DubReach, 'here' | 'release' | 'all'> = say === 'film' || d.kind === 'movie' ? { here: { season: null, episode: null }, release: null, all: false } : say === 'all' ? { here: at(12), release: null, all: true } : { here: at(8), release: at(3, 2), all: false }
    return { ...d, dub: of(d.id), dubs: [{ studioId: settings.audioStudios[0]!, studio: studio()!, ...reach }, ...(say === 'far' ? [{ studioId: 'st3', studio: 'StudioBand', here: null, release: at(4), all: false }] : [])] }
  }
  const routes: Route[] = [
    ['GET', /^\/anime\/dubs$/, (): MyDubs => ({ studios: settings.audioStudios.map(id => ({ id, name: NAMES[id] ?? id })), suggest: say === 'ask' ? { id: 'st2', name: NAMES.st2! } : null })],
  ]
  return { routes, more, mark }
}
