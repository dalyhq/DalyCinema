import type { SettingsPatch } from '~/api/types'

/** Настройки человека: меняются сразу, при сбое возвращаются как были */
export function useSettings() {
  const auth = useAuth()
  const { act } = useAct()
  const s = computed(() => auth.prefs)
  const save = (patch: SettingsPatch) => act(() => auth.saveSettings(patch))
  const bind = <K extends keyof typeof auth.prefs>(k: K) => computed({ get: () => auth.prefs[k], set: (v) => { save({ [k]: v } as SettingsPatch) } })
  /** Одна настройка внутри части: part('together', 'stickers') */
  const part = <K extends 'player' | 'upscale' | 'together', P extends keyof (typeof auth.prefs)[K]>(k: K, p: P) => computed<(typeof auth.prefs)[K][P]>({ get: () => auth.prefs[k][p], set: (v) => { save({ [k]: { [p]: v } } as SettingsPatch) } })
  return { s, save, bind, part }
}
