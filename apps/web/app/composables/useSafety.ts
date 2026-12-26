import type { Blocked, ReportBody, ReportReason } from '~/api/types'
import type { MenuItem } from '~/stores/ui'
import { api } from '~/api/client'

export const REPORT_REASONS: ReportReason[] = ['abuse', 'sexual', 'spam', 'other']
export type Suspect = Pick<Blocked, 'id' | 'name'>
/** О чём речь: сообщение и комната, если жалуются из чата */
type Where = Pick<ReportBody, 'roomId' | 'text'>

/** Жалобы и блокировка: окна одни на весь сайт (SafetyHost) */
export const useSafety = defineStore('safety', () => {
  const { t } = useNuxtApp().$i18n
  const auth = useAuth()
  const ui = useUi()
  const { busy, act } = useAct()
  const reporting = shallowRef<(Suspect & Where) | null>(null)
  const blocking = shallowRef<Suspect | null>(null)
  /** Заблокированные только что: сказанное ими уходит с экрана сразу */
  const hidden = shallowRef(new Set<string>())
  /** Меняется с каждой блокировкой: списки людей перечитываются */
  const turn = ref(0)

  const about = (p: Suspect) => !!auth.me?.safety && p.id !== auth.me.id
  const items = (p: Suspect, where: Where = {}): MenuItem[] => (about(p)
    ? [
        { icon: 'ph:flag', label: t('safe.report'), act: () => { reporting.value = { id: p.id, name: p.name, ...where } } },
        { icon: 'ph:prohibit', label: t('safe.block'), act: () => { blocking.value = p } },
      ]
    : [])
  function set(id: string, on: boolean) {
    const s = new Set(hidden.value)
    if (on) s.add(id)
    else s.delete(id)
    hidden.value = s
    turn.value++
  }
  const report = (reason: ReportReason, note: string) => act(async () => {
    const { id, name, roomId, text } = reporting.value!
    await api.post('/reports', { userId: id, roomId, text, reason, note: note.trim() || undefined } satisfies ReportBody)
    reporting.value = null
    ui.toast(t('safe.sent'), hidden.value.has(id) ? {} : { action: t('safe.block'), onAction: () => { blocking.value = { id, name } } })
  })
  const block = () => act(async () => {
    const { id, name } = blocking.value!
    await api.put(`/blocks/${id}`)
    set(id, true)
    blocking.value = null
    ui.toast(t('safe.blocked', { name }), { action: t('act.undo'), onAction: () => { unblock({ id, name }) } })
  })
  const unblock = (p: Suspect) => act(async () => { await api.del(`/blocks/${p.id}`); set(p.id, false) }, t('safe.unblocked', { name: p.name }))
  return { busy, reporting, blocking, hidden, turn, about, items, report, block, unblock }
})
