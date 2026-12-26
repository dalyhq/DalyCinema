import type { AuthMethods, Me, Role, Settings, SettingsPatch } from '~/api/types'
import { ApiFailure, api, BARRED, onBarred } from '~/api/client'

export const useAuth = defineStore('auth', () => {
  const me = ref<Me | null>(null)
  const methods = ref<AuthMethods | null>(null)
  const loaded = ref(false)
  /** Сервер не отвечает: показываем это, а не вход */
  const offline = ref(false)
  /** Доступ закрыт: человека заблокировали или срок вышел. Причину называет сервер */
  const barred = ref<{ code: string, message: string } | null>(null)

  async function load() {
    offline.value = false
    try {
      methods.value = await api.get<AuthMethods>('/auth/methods')
      if (methods.value.language) await useLanguage().follow(methods.value.language)
      me.value = await api.get<Me>('/me')
      barred.value = null
    }
    catch (e) {
      me.value = null
      if (e instanceof ApiFailure && BARRED.includes(e.code)) barred.value = { code: e.code, message: e.message }
      else if (!(e instanceof ApiFailure) || e.status === 0 || e.status >= 500) offline.value = true
      else barred.value = null
    }
    loaded.value = true
  }
  /** Доступ кончился посреди сеанса: узнали из ответа или по живой связи */
  function ended(code: string, message: string) {
    if (barred.value) return
    barred.value = { code, message }
    me.value = null
    navigateTo('/waiting')
  }
  if (import.meta.client) onBarred(ended)
  /** Настройки целиком: чего сервер не знает, то по умолчанию */
  const prefs = computed(() => fullSettings(me.value!.settings))
  const has = (role: Role) => !!me.value?.roles.some(r => r === role || r === 'admin')
  const isAdmin = computed(() => has('admin'))
  /** Части сервера: старый сервер о них не говорит, у него всё включено */
  const downloadsOn = computed(() => me.value?.features?.downloads !== false)
  const requestsOn = computed(() => me.value?.features?.requests !== false)
  const catalogsOn = computed(() => me.value?.features?.catalogs !== false)
  const animeOn = computed(() => me.value?.features?.anime !== false)
  const canDownload = computed(() => downloadsOn.value && has('downloader'))
  /** Свои субтитры к файлам загрузок не требуют */
  const canSubtitle = computed(() => has('downloader'))
  /** Выбирает раздачу сам: заявки такому человеку не нужны */
  const canFind = computed(() => canDownload.value || (downloadsOn.value && has('finder')))
  const canAsk = computed(() => requestsOn.value && !canFind.value && me.value?.limits?.requestsPerWeek !== 0)
  const canApprove = computed(() => requestsOn.value && has('approver'))

  // ─── Настройки: видны сразу, на сервер уходят по одной ───
  let sending = 0
  let line: Promise<unknown> = Promise.resolve()
  async function saveSettings(patch: SettingsPatch) {
    if (!me.value) return
    const before = me.value.settings
    me.value.settings = mergeSettings(before, patch)
    sending++
    // Ответ старого сервера короче запроса: присланное им — поверх, остальное держим сами
    const mine = line.catch(() => {}).then(() => api.patch<Settings>('/me/settings', patch))
    line = mine
    try { const s = await mine; sending--; hearSettings(s) }
    catch (e) { sending--; if (!sending) me.value.settings = before; throw e }
  }
  /** Настройки с сервера, в том числе с другого устройства. Пока своё в пути, оно новее */
  function hearSettings(s: Settings) { if (me.value && !sending) me.value.settings = { ...me.value.settings, ...s } }
  /** Связи не было: вдруг за это время что-то поменяли */
  async function refresh() { if (me.value) try { hearSettings((await api.get<Me>('/me')).settings) } catch { /* скажет следующий запрос */ } }
  async function logout() {
    await usePush().forget()
    await api.post('/auth/logout').catch(() => {})
    location.href = '/login'
  }
  return { me, prefs, methods, loaded, offline, barred, ended, load, has, isAdmin, downloadsOn, requestsOn, catalogsOn, animeOn, canDownload, canSubtitle, canFind, canAsk, canApprove, saveSettings, hearSettings, refresh, logout }
})
