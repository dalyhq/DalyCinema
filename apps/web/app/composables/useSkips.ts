import type { Marker } from '~/api/types'
import { api } from '~/api/client'
import type { Player } from './usePlayer'

/** Отметки: что показать сейчас, автопропуск с «Вернуть», предложение включить автопропуск */
export function useSkips(p: Player, /** есть ли что играть дальше: серия или следующее в очереди */ more: () => boolean) {
  const { t } = useI18n()
  const ui = useUi()
  const markers = ref<Marker[]>([])
  const skip = ref(p.session.value?.skip)
  const kept = reactive(new Set<string>())
  watch(p.session, (s) => { if (s) { markers.value = [...s.markers].sort((a, b) => a.startMs - b.startMs); skip.value = s.skip } })
  // Поменяли в настройках, хоть и на другом устройстве, — действует сразу. Своё правило тайтла остаётся в силе
  const auth = useAuth()
  watch(() => auth.prefs.skip, (now, was) => {
    const s = skip.value
    if (s) skip.value = Object.fromEntries((Object.keys(s) as (keyof typeof s)[]).map(k => [k, s[k] === was[k] ? now[k] : s[k]])) as unknown as typeof s
  })
  const current = computed(() => markerAt(markers.value, p.time.value))
  const hasNext = computed(more)
  const due = computed(() => p.ended.value || nextUpDue(markers.value, p.time.value, p.durationMs.value))
  /** Титры перед самым концом превращаются в «Следующую серию», остальное — в «Пропустить» */
  const button = computed(() => {
    const m = current.value
    if (!m || !skip.value || skipMode(m.type, skip.value) === 'never') return null
    if (due.value && hasNext.value) return null
    if (m.type === 'preview' || p.durationMs.value - m.endMs < 5000) return null
    return m
  })
  const fresh = computed(() => !!button.value && p.time.value - button.value.startMs < 6000)

  // В комнате сами не прыгаем: перемотка там общая
  watch(() => (p.opening.value || p.paused.value || p.lead.value ? null : button.value?.id), () => {
    const m = button.value
    if (!m || p.opening.value || p.paused.value || kept.has(m.id) || !skip.value || !canAutoSkip(m, skip.value)) return
    kept.add(m.id)
    p.seek(m.endMs)
    ui.toast(t(`player.autoSkipped.${m.type}`), { action: t('act.undo'), onAction: () => p.seek(m.startMs) })
  })

  const counts = useSessionStorage<Record<string, number>>('dc_skips', {})
  function skipNow() {
    const m = button.value
    const s = p.session.value
    if (!m || !s) return
    p.seek(m.endMs)
    if (m.type !== 'opening' || s.title.kind !== 'series') return
    const n = counts.value[s.title.id] = (counts.value[s.title.id] ?? 0) + 1
    if (n !== 3) return
    ui.toast(t('player.suggestAuto', { title: s.title.title }), { long: true, action: t('player.suggestYes'), secondary: t('player.suggestNo'), onAction: async () => {
      if (skip.value) skip.value = { ...skip.value, opening: 'auto' }
      try { await api.put(`/titles/${s.title.id}/prefs`, { skip: { opening: 'auto' } }); ui.toast(t('player.suggestDone')) }
      catch { ui.toast(t('err.common')) }
    } })
  }
  return { markers, current, button, fresh, due, hasNext, skipNow }
}
export type Skips = ReturnType<typeof useSkips>
