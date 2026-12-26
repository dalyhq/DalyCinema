import type { Player } from './usePlayer'

export type Sleep = 'off' | 'end' | number
export const SLEEP_MIN = [15, 30, 45, 60, 90]
/** Таймер сна: через столько минут или в конце серии. Последние секунды звук тихо уходит */
export function useSleep(p: Player, video: Readonly<Ref<HTMLVideoElement | null>>) {
  const { t } = useI18n()
  const ui = useUi()
  const mode = ref<Sleep>('off')
  const until = ref(0)
  const now = ref(Date.now())
  const left = computed(() => (typeof mode.value === 'number' ? Math.max(0, until.value - now.value) : null))
  function set(m: Sleep) {
    mode.value = m
    now.value = Date.now()
    if (typeof m === 'number') until.value = now.value + m * 60_000
    if (video.value) video.value.volume = p.volume.value
  }
  useIntervalFn(() => {
    if (left.value == null) return
    now.value = Date.now()
    const v = video.value
    const ms = left.value
    if (ms > 0) { if (v && ms < 8000 && !p.lead.value) v.volume = p.volume.value * ms / 8000; return }
    p.pause()
    if (v) v.volume = p.volume.value
    set('off')
    ui.toast(t('sleep.done'), { long: true })
  }, 500)
  return { mode, left, set }
}
export type SleepTimer = ReturnType<typeof useSleep>
