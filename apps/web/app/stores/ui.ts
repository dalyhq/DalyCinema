import type { DiscoverItem, Feedback, PlayTarget, PlaylistAdd, TitleCard } from '~/api/types'

export interface Toast { id: number, text: string, action?: string, secondary?: string, long?: boolean, /** новое уведомление с тем же ключом заменяет старое */ key?: string, onAction?: () => void }
export interface MenuItem { icon: string, /** пункт плагина: его значок вместо нашего */ plugin?: { icon: string | null, ability: string }, label: string, danger?: boolean, /** выбранное сейчас */ on?: boolean, /** тихое число справа */ count?: number, act: () => void }
interface MenuState { title: string, items: MenuItem[], anchor?: DOMRect }

export const useUi = defineStore('ui', () => {
  const toasts = ref<Toast[]>([])
  const menu = shallowRef<MenuState | null>(null)
  let seq = 0
  function dismiss(id: number) { toasts.value = toasts.value.filter(t => t.id !== id) }
  function toast(text: string, o: Omit<Toast, 'id' | 'text'> = {}) {
    const id = ++seq
    toasts.value = [...toasts.value.filter(t => !o.key || t.key !== o.key).slice(-2), { id, text, ...o }]
    setTimeout(() => dismiss(id), o.long ? 9000 : o.action ? 6000 : 3200)
    return id
  }
  function openMenu(title: string, items: MenuItem[], el?: Element | null) {
    menu.value = { title, items, anchor: el?.getBoundingClientRect() }
  }

  /** Свежие отметки поверх загруженных карточек: «в списке», оценка, просмотрено — сразу на всех полках */
  const marks = reactive<Record<string, Partial<Pick<TitleCard, 'inList' | 'liked' | 'watched' | 'myScore'>>>>({})
  const mark = (id: string, patch: (typeof marks)[string]) => { marks[id] = { ...marks[id], ...patch } }
  const inList = (t: Pick<TitleCard, 'id' | 'inList'>) => marks[t.id]?.inList ?? t.inList
  const liked = (t: Pick<TitleCard, 'id' | 'liked'>) => marks[t.id]?.liked ?? t.liked
  const score = (t: Pick<TitleCard, 'id' | 'myScore'>) => { const m = marks[t.id]?.myScore; return (m === undefined ? t.myScore : m) ?? null }
  const watched = (t: TitleCard) => marks[t.id]?.watched ?? t.watched

  /** Свежие ответы на рекомендации: ключ — id тайтла или его имя на витрине (tasteKeys) */
  const tastes = reactive<Record<string, Feedback['value']>>({})

  /** Тайтлы витрины, которые завели только что: ключ → id на сервере */
  const adopted = reactive<Record<string, string>>({})
  /** О каких фильмах просили сказать только что: номер TMDB → ждёт ли */
  const waits = reactive<Record<number, boolean>>({})
  /** Что кладём в подборку: диалог один на весь сайт */
  const collecting = shallowRef<{ id: string, title: string, /** сразу несколько, выбранных в каталоге */ ids?: string[] } | null>(null)
  /** Что добавляем в плейлист */
  const playlisting = shallowRef<{ title: string, items: PlaylistAdd[] } | null>(null)
  /** «Играть на…»; без titleId — просто пульт */
  const remote = shallowRef<{ titleId?: string, episodeId?: string | null, positionMs?: number, title: string } | null>(null)
  /** По чему нажали: страница тайтла показывает это, пока едет остальное */
  const peek = shallowRef<DiscoverItem | null>(null)
  /** Лист быстрого просмотра: на сенсорном экране он вместо раскрытой карточки */
  const glance = shallowRef<{ x: Advised, target?: PlayTarget, menu: () => void, /** о показанной рекомендации: её открыли */ opened?: () => void } | null>(null)
  /** Серии, которые человек открыл поверх «без спойлеров»: до перезагрузки страницы */
  const revealed = reactive(new Set<string>())
  /** «Напомнить, что было»: по какому тайтлу */
  const recalling = shallowRef<{ titleId: string, title: string } | null>(null)
  /** Кому ставим оценку: окошко одно на весь сайт (ScoreHost) */
  const scoring = shallowRef<{ title: Pick<TitleCard, 'id' | 'title' | 'liked' | 'myScore'>, anchor?: DOMRect } | null>(null)
  const openScore = (title: NonNullable<typeof scoring.value>['title'], el?: Element | null) => { scoring.value = { title, anchor: el?.getBoundingClientRect() } }
  /** Только что досмотренный тайтл: его страница один раз спросит, понравилось ли */
  const finished = ref<string | null>(null)
  return { glance, revealed, recalling, score, scoring, openScore, finished, tastes, adopted, waits, peek, collecting, playlisting, remote, toasts, menu, toast, dismiss, openMenu, mark, inList, liked, watched }
})
