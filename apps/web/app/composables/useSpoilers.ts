import type { Episode } from '~/api/types'

type Known = Pick<Episode, 'id' | 'watched' | 'positionMs'>

/** «Без спойлеров»: серию, которой человек ещё не видел, показываем номером */
export function useSpoilers() {
  const ui = useUi()
  const auth = useAuth()
  const { t } = useI18n()
  const hidden = (e?: Known | null) => !!e && auth.prefs.noSpoilers && isUnseen(e) && !ui.revealed.has(e.id)
  const name = (e: Known & Pick<Episode, 'title' | 'number'>) => (!hidden(e) && e.title) || t('fmt.episode', { n: e.number })
  return { hidden, name }
}
