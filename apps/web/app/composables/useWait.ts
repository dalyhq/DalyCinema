import type { Premiere } from '~/api/types'
import { api } from '~/api/client'

/** «Сообщить, когда выйдет»: придёт только уведомление, фильм сам не скачается */
export function useWait() {
  const ui = useUi()
  const fmt = useFmt()
  const { t } = useI18n()
  const { busy, act } = useAct()
  const waiting = (tmdb: number, p: Premiere) => ui.waits[tmdb] ?? p.waiting
  /** id спрашиваем в последнюю очередь: тайтл с витрины сначала нужно завести */
  const wait = (tmdb: number, p: Premiere, id: () => Promise<string>) => act(async () => {
    const on = !waiting(tmdb, p)
    await (on ? api.put : api.del)(`/titles/${await id()}/wait`)
    ui.waits[tmdb] = on
    ui.toast(t(on ? 'film.remindOn' : 'film.remindOff'), { key: 'wait' })
  })
  /** Год нужен, только когда день далеко */
  const day = (d: string) => fmt.date(`${d}T12:00:00`, { day: 'numeric', month: 'long', year: Math.abs(Date.parse(d) - Date.now()) > 300 * 86_400_000 ? 'numeric' : undefined })
  /** Чего ждать: выхода, если день объявлен, иначе — премьеры */
  const when = (p: Premiere) => (p.home ? t('film.home', { date: day(p.home) }) : t(p.showing ? 'film.since' : 'film.cinema', { date: day(p.cinema) }))
  return { busy, waiting, wait, when, day }
}
