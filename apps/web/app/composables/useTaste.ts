import type { Feedback } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
import type { MenuItem } from '~/stores/ui'

/** Ответы уходят по очереди: «меньше такого» и сразу «вернуть» не должны поменяться местами */
let line: Promise<unknown> = Promise.resolve()

/** «Больше такого», «Меньше такого», «Не показывать»: видно сразу, вернуть можно там же */
export function useTaste() {
  const ui = useUi()
  const fmt = useFmt()
  const { t } = useI18n()
  const idOf = (x: Advised) => (isWide(x) ? x.titleId ?? ui.adopted[discoverKey(x)] : x.id)
  const verdict = (x: Advised): Verdict | null => tasteKeys(x, idOf(x)).map(k => ui.tastes[k]).find(Boolean) ?? null
  const isGone = (x: Advised) => ['less', 'hide'].includes(verdict(x) ?? '')

  async function say(x: Advised, value: Feedback['value']) {
    const was = verdict(x)
    const keys = tasteKeys(x, idOf(x))
    const put = (v: Feedback['value']) => { for (const k of keys) ui.tastes[k] = v }
    // Карточка сменится местом с «Вернуть» и обратно; тот же тайтл бывает на нескольких полках, фокус остаётся на своей
    const card = document.activeElement?.closest('.card')
    const row = card?.parentElement
    const at = row && card ? [...row.children].indexOf(card) : -1
    put(value)
    if (row) nextTick(() => { if (document.activeElement === document.body) row.children[at]?.querySelector<HTMLElement>('.gone__back, .card__link')?.focus({ preventScroll: true }) })
    if (value === 'more') ui.toast(t('rec.moreDone'), { key: 'taste', action: t('act.undo'), onAction: () => say(x, was) })
    const sent = line.catch(() => {}).then(() => api.put('/feedback', { ...tasteTarget(x, idOf(x)), value } satisfies Feedback))
    line = sent
    try { await sent }
    catch (e) {
      if (verdict(x) === value) put(was)
      ui.toast(e instanceof ApiFailure && [404, 405].includes(e.status) ? t('rec.old') : fmt.error(e), { key: 'taste' })
    }
  }
  const tasteMenu = (x: Advised): MenuItem[] => {
    const now = verdict(x)
    return [
      { icon: now === 'more' ? 'ph:check' : 'ph:plus-circle', label: t(now === 'more' ? 'rec.unmore' : 'rec.more'), act: () => say(x, now === 'more' ? null : 'more') },
      { icon: 'ph:minus-circle', label: t('rec.less'), act: () => say(x, 'less') },
      { icon: 'ph:eye-slash', label: t('rec.hide'), act: () => say(x, 'hide') },
    ]
  }
  return { verdict, isGone, say, tasteMenu }
}
