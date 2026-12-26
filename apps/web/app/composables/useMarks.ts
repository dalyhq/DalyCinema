import type { Marks, TitleCard, WatchStatus } from '~/api/types'
import { api } from '~/api/client'

/** Свои статус и оценка: выбор меню и запись */
export function useMarks() {
  const { t } = useI18n()
  const ui = useUi()
  const { act } = useAct()

  async function put(id: string, what: 'status' | 'score', value: WatchStatus | number | null): Promise<Marks | null> {
    let marks: Marks | null = null
    await act(async () => {
      marks = await api.put<Marks>(`/titles/${id}/${what}`, { [what]: value })
      ui.mark(id, { inList: marks.inList, myScore: marks.myScore, ...(marks.liked != null && { liked: marks.liked }) })
    })
    return marks
  }
  /** Оценка 1…10 или null — убрать. Видна сразу, а не приняли — возвращается прежняя */
  async function setScore(c: Pick<TitleCard, 'id' | 'liked' | 'myScore'>, n: number | null) {
    const was = { myScore: ui.score(c), liked: ui.liked(c) }
    ui.mark(c.id, { myScore: n, liked: thumbOf(n) })
    if (!await put(c.id, 'score', n)) ui.mark(c.id, was)
    else if (thumbOf(n)) ui.toast(t(n! >= 8 ? 'act.liked' : 'act.disliked'))
  }
  const ICONS: Record<WatchStatus, string> = { watching: 'ph:play-circle', planned: 'ph:bookmark-simple', completed: 'ph:check-circle', paused: 'ph:pause-circle', dropped: 'ph:x-circle' }
  /** Статус из меню карточки. `id` может завестись по дороге: у тайтла витрины его ещё нет */
  function statusMenu(title: string, id: () => Promise<string>, el?: Element | null, o: { now?: WatchStatus | null, done?: () => void } = {}) {
    const set = (s: WatchStatus | null) => act(async () => {
      if (!await put(await id(), 'status', s)) return
      // На странице новый статус виден и так
      if (o.done) o.done()
      else if (s) ui.toast(t('anime.moved', { title, status: t(`anime.status.${s}`) }))
    })
    ui.openMenu(title, [
      ...WATCH_STATUSES.map(s => ({ icon: ICONS[s], label: t(`anime.status.${s}`), on: s === o.now, act: () => set(s) })),
      ...(o.now ? [{ icon: 'ph:arrow-counter-clockwise', label: t(o.now === 'planned' ? 'act.listRemove' : 'anime.auto'), act: () => set(null) }] : []),
    ], el)
  }
  return { put, setScore, statusMenu, ICONS }
}
