const WAIT = 600
/** Быстрый просмотр на экране один */
let shown: (() => void) | null = null
/** Пока страница едет, под курсором меняются карточки: ни одну из них человек не выбирал */
let scrolled = 0
if (import.meta.client) addEventListener('scroll', () => { scrolled = Date.now() }, { capture: true, passive: true })

/** Карточка разворачивается, если на ней задержали курсор или фокус. can — можно ли сейчас */
export function useGlance(card: Readonly<Ref<HTMLElement | null>>, can: () => boolean = () => true) {
  const ui = useUi()
  const open = ref(false)
  /** Закрыли клавишей: пока с карточки не уйдут, сама не откроется */
  let shut = false
  let wait: ReturnType<typeof setTimeout> | undefined
  let bye: ReturnType<typeof setTimeout> | undefined
  function stop() { clearTimeout(wait); wait = undefined }
  function arm() {
    if (wait || open.value || shut) return
    wait = setTimeout(() => {
      wait = undefined
      if (Date.now() - scrolled < 200) { arm(); return }
      if (!can() || ui.menu || document.querySelector('[role="dialog"]')) return
      shown?.()
      shown = close
      open.value = true
    }, WAIT)
  }
  function close() {
    stop()
    clearTimeout(bye)
    if (!open.value) return
    // С клавиатуры место не теряется
    if (card.value?.querySelector('.glance :focus-visible')) card.value.querySelector<HTMLElement>('.card__link')?.focus({ preventScroll: true })
    open.value = false
    if (shown === close) shown = null
  }
  onScopeDispose(close)
  const on = {
    // Именно движение: когда страница сама подвинула карточку под курсор, это не выбор
    pointermove: (e: PointerEvent) => { if (e.pointerType !== 'touch') { clearTimeout(bye); arm() } },
    pointerenter: () => { shut = false },
    pointerleave: () => { stop(); if (open.value) bye = setTimeout(close, 120) },
    pointerdown: stop,
    focusin: (e: FocusEvent) => { if ((e.target as Element).matches(':focus-visible')) arm() },
    focusout: (e: FocusEvent) => {
      if (card.value?.contains(e.relatedTarget as Node) || card.value?.matches(':hover')) return
      shut = false
      close()
    },
    keydown: (e: KeyboardEvent) => { if (e.key === 'Escape' && open.value) { e.stopPropagation(); shut = true; close() } else if (e.key === 'Enter') stop() },
  }
  return { open, close, on }
}

type Handlers = Record<string, unknown>
/** Обработчики двух наборов на одном элементе */
export const both = (a: Handlers, b: Handlers) => Object.fromEntries([...new Set([...Object.keys(a), ...Object.keys(b)])].map(k => [k, [a[k], b[k]].filter(Boolean)]))
