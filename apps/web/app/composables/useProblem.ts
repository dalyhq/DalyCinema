import type { ProblemBody } from '~/api/types'
import { api } from '~/api/client'

/** Вид экрана для сообщения о проблеме: первое слово адреса без номеров и названий */
export const screenOf = (path: string) => {
  const [, first = '', second = ''] = path.split('/')
  if (!first) return 'home'
  if (first === 'watch') return 'player'
  return ((first === 'admin' || first === 'settings') && /^[a-z]+$/.test(second) ? `${first}-${second}` : first).replace(/[^a-z-]/g, '')
}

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
  const can = computed(() => !!auth.me?.problems)
  const outside = computed(() => auth.me?.problems === 'developers' && auth.me.settings.shareProblems !== false)
  const send = () => act(async () => {
    await api.post('/problems', { text: text.value.trim(), screen: screenOf(route.path) } satisfies ProblemBody)
    open.value = false
    text.value = ''
    ui.toast(t('problem.sent'))
  })
  return { open, text, can, outside, busy, send }
})
