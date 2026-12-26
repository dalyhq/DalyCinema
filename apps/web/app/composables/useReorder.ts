/** Перестановка строк: тянут ручку, с клавиатуры — стрелками. Наружу порядок уходит один раз, когда отпустили */
export function useReorder(model: Ref<string[]>, name: (v: string) => string) {
  const { t } = useI18n()
  const list = ref([...model.value])
  watch(model, (v) => { if (!drag.value) list.value = [...v] })
  const said = ref('')
  const drag = ref<{ value: string, y: number, dy: number, step: number, box: HTMLElement | null } | null>(null)

  function grab(v: string, e: PointerEvent) {
    if (e.button) return
    const el = e.currentTarget as HTMLElement
    el.setPointerCapture(e.pointerId)
    drag.value = { value: v, y: e.clientY, dy: 0, step: el.closest<HTMLElement>('li')!.offsetHeight, box: el.closest('.sheet, .dlg, .drawer__body') }
  }
  function pull(e: PointerEvent) {
    const d = drag.value
    if (!d) return
    d.dy = e.clientY - d.y
    // У края список едет сам: длинный иначе не перетащить
    const push = e.clientY < 110 ? -14 : e.clientY > innerHeight - 110 ? 14 : 0
    if (push) {
      const top = () => d.box?.scrollTop ?? scrollY
      const was = top()
      if (d.box) d.box.scrollTop += push
      else scrollBy(0, push)
      d.y -= top() - was
      d.dy = e.clientY - d.y
    }
    const from = list.value.indexOf(d.value)
    const to = clamp(from + Math.round(d.dy / d.step), 0, list.value.length - 1)
    if (to === from) return
    list.value = moved(list.value, from, to)
    d.y += (to - from) * d.step
    d.dy = e.clientY - d.y
  }
  function drop(keep: boolean) {
    if (!drag.value) return
    drag.value = null
    if (!keep) list.value = [...model.value]
    else if (list.value.join() !== model.value.join()) model.value = list.value
  }
  async function step(v: string, by: number, e: KeyboardEvent) {
    e.preventDefault()
    e.stopPropagation()
    const from = list.value.indexOf(v)
    const to = from + by
    if (to < 0 || to >= list.value.length) return
    const el = e.currentTarget as HTMLElement
    list.value = moved(list.value, from, to)
    model.value = list.value
    said.value = t('order.said', { name: name(v), n: to + 1, total: list.value.length })
    // Перестановка строки в разметке снимает фокус
    await nextTick()
    el.focus()
  }
  const grip = (v: string) => ({
    pointerdown: (e: PointerEvent) => grab(v, e), pointermove: pull, pointerup: () => drop(true), pointercancel: () => drop(false),
    keydown: (e: KeyboardEvent) => { if (e.key === 'ArrowUp') step(v, -1, e); else if (e.key === 'ArrowDown') step(v, 1, e) },
  })
  const dragged = (v: string) => (drag.value?.value === v ? { transform: `translateY(${drag.value.dy}px)` } : null)
  return { list, said, dragged, grip }
}
