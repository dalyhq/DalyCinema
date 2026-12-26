import { api } from '~/api/client'

/** Сайт плагина вернул человека: вход заканчивается здесь, и адрес снова становится обычным */
export function useOAuthReturn(done: () => unknown) {
  const route = useRoute()
  const { t } = useI18n()
  const ui = useUi()
  const { busy, act } = useAct()
  onMounted(async () => {
    const back = String(route.query.oauth ?? '')
    if (!back) return
    const { oauth: _, ...query } = route.query
    await navigateTo({ path: route.path, query }, { replace: true })
    const trip = endTrip(back)
    if (!trip) { ui.toast(t('acct.oauthOld')); return }
    if (await act(() => api.post(`${trip.base}/oauth/finish`, { state: back }), t('acct.connectedTo', { name: trip.name }))) await done()
  })
  return { busy }
}
