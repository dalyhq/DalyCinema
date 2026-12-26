import type { PlayTarget, TitleCard } from '~/api/types'
import { api } from '~/api/client'

export const watchLink = (t: { titleId: string, episodeId?: string | null }) => ({ path: `/watch/${t.titleId}`, query: t.episodeId ? { e: t.episodeId } : {} })

export function useTitleActions() {
  const ui = useUi()
  const queue = useQueue()
  const { t } = useI18n()
  const fmt = useFmt()
  const { tasteMenu } = useTaste()
  const { statusMenu, setScore } = useMarks()

  async function attempt(run: () => Promise<unknown>, undo: () => void) {
    try { await run(); return true }
    catch (e) { undo(); ui.toast(fmt.error(e)); return false }
  }
  async function toggleList(c: Pick<TitleCard, 'id' | 'title' | 'inList'>) {
    const was = ui.inList(c)
    ui.mark(c.id, { inList: !was })
    if (await attempt(() => (was ? api.del(`/titles/${c.id}/list`) : api.put(`/titles/${c.id}/list`)), () => ui.mark(c.id, { inList: was })))
      ui.toast(t(was ? 'act.listRemoved' : 'act.listAdded', { title: c.title }))
  }
  async function rate(c: Pick<TitleCard, 'id' | 'liked'>, value: -1 | 1) {
    const was = ui.liked(c)
    const score = ui.score(c)
    const next = was === value ? 0 : value
    // Оценка, которая говорила другое, снимается: мнение одно
    const kept = thumbOf(score) === next ? score : null
    ui.mark(c.id, { liked: next, myScore: kept })
    if (!await attempt(() => api.put(`/titles/${c.id}/rating`, { value: next }), () => ui.mark(c.id, { liked: was, myScore: score }))) return
    if (score && !kept) ui.toast(t('score.dropped', { n: score }), { action: t('act.undo'), onAction: () => setScore(c, score) })
    else if (next) ui.toast(t(next > 0 ? 'act.liked' : 'act.disliked'))
  }
  async function setWatched(c: TitleCard, watched: boolean, part: { season?: number, episodeId?: string } = {}) {
    const whole = !part.episodeId && part.season == null
    const was = ui.watched(c)
    if (whole) ui.mark(c.id, { watched })
    return attempt(() => api.put(`/titles/${c.id}/watched`, { watched, ...part }), () => whole && ui.mark(c.id, { watched: was }))
  }
  /** pick — карточка в каталоге, где можно выделять несколько */
  function cardMenu(c: TitleCard, el?: Element | null, pick = false) {
    const inList = ui.inList(c)
    const score = ui.score(c)
    const watched = ui.watched(c)
    ui.openMenu(c.title, [
      { icon: 'ph:play', label: t('act.watch'), act: () => navigateTo(watchLink({ titleId: c.id })) },
      { icon: inList ? 'ph:check' : 'ph:plus', label: t(inList ? 'act.listRemove' : 'act.listAdd'), act: () => toggleList(c) },
      { icon: 'ph:bookmarks-simple', label: t('anime.setStatus'), act: () => statusMenu(c.title, async () => c.id, el) },
      // О посоветованном спрашивают не «понравилось ли», а «советовать ли ещё»
      ...(c.reason
        ? tasteMenu(c)
        : [{ icon: score ? 'ph:star-fill' : 'ph:star', label: score ? t('score.change', { n: score }) : t('score.rate'), act: () => ui.openScore(c, el) }]),
      { icon: 'ph:check-circle', label: t(watched ? 'act.unwatched' : 'act.watched'), act: () => setWatched(c, !watched) },
      ...(queue.items.length ? [{ icon: 'ph:queue', label: t('que.put'), act: () => queue.add({ titleId: c.id }, c.title) }] : []),
      { icon: 'ph:playlist', label: t('pl.put'), act: () => { ui.playlisting = { title: c.title, items: [{ titleId: c.id }] } } },
      { icon: 'ph:folder-plus', label: t('coll.put'), act: () => { ui.collecting = { id: c.id, title: c.title } } },
      ...(pick ? [{ icon: 'ph:check-square', label: t('pick.start'), act: () => usePicked().start(c.id) }] : []),
      { icon: 'ph:info', label: t('act.info'), act: () => navigateTo(`/title/${c.id}`) },
    ], el)
  }
  /** Подпись главной кнопки по тому, что она запустит */
  function playLabel(target?: PlayTarget | null) {
    if (!target) return t('act.watch')
    const code = target.season != null && target.episode != null ? ` ${episodeCode(target.season, target.episode)}` : ''
    return (target.state === 'resume' ? t('act.resume') : target.state === 'rewatch' ? t('act.rewatch') : t('act.watch')) + code
  }
  return { toggleList, rate, setWatched, cardMenu, playLabel }
}
