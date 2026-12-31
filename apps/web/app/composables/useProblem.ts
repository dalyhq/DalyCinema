import type { ProblemBody } from '~/api/types'
import { api } from '~/api/client'

/** «Сообщить о проблеме»: окно одно на весь сайт (ProblemHost) */
export const useProblem = defineStore('problem', () => {
  const { t } = useNuxtApp().$i18n
  const auth = useAuth()
  const ui = useUi()
  const route = useRoute()
  const { busy, act } = useAct()
  const open = ref(false)
  /** Недописанное не пропадает, если окно закрыли случайно */
  const text = ref('')
  /** Снимок экрана в base64 */
  const shot = ref('')
  const attach = (file?: Blob | null) => file && act(async () => {
    try { shot.value = await shotOf(file) }
    catch { ui.toast(t('problem.badShot')) }
  })
  const can = computed(() => !!auth.me?.problems)
  const outside = computed(() => auth.me?.problems === 'developers' && auth.me.settings.shareProblems !== false)
  const send = () => act(async () => {
    await api.post('/problems', { text: text.value.trim(), screen: screenOf(route.path), app: __VERSION__, trail: trail(), ...(shot.value && { shot: shot.value }) } satisfies ProblemBody)
    open.value = false
    text.value = ''
    shot.value = ''
    ui.toast(t('problem.sent'))
  })
  return { open, text, shot, attach, can, outside, busy, send }
})
