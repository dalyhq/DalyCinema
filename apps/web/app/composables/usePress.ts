/** Меню карточки: правый клик, на сенсорном экране — долгое нажатие, с клавиатуры и пульта — удержание Enter.
 *  touch — если палец должен открыть не меню. Клик после долгого нажатия гасится */
export function usePress(open: (el: Element) => void, touch = open) {
  let timer: ReturnType<typeof setTimeout> | undefined
  let fired = false
  let x = 0
  let y = 0
  let held = false
  let finger = false
  const cancel = () => clearTimeout(timer)
  const link = (e: KeyboardEvent) => (e.key === 'Enter' && !e.metaKey && !e.ctrlKey && !e.shiftKey && !e.altKey ? (e.target as Element).closest<HTMLElement>('a[href]') : null)
  const long = (el: Element) => { cancel(); if (fired) return; fired = true; navigator.vibrate?.(10); touch(el) }
  onScopeDispose(cancel)
  const on = {
    // Android шлёт это же событие и на долгое нажатие, порой раньше нашего срока
    contextmenu: (e: Event) => { e.preventDefault(); if (finger) long(e.currentTarget as Element); else open(e.currentTarget as Element) },
    pointerdown: (e: PointerEvent) => {
      fired = false
      finger = e.pointerType === 'touch'
      if (!finger) return
      x = e.clientX; y = e.clientY
      const el = e.currentTarget as Element
      timer = setTimeout(long, 500, el)
    },
    pointermove: (e: PointerEvent) => { if (Math.hypot(e.clientX - x, e.clientY - y) > 10) cancel() },
    pointerup: cancel,
    pointercancel: cancel,
    // Ссылка открывается, когда клавишу отпустили: иначе удержания не дождаться
    keydown: (e: KeyboardEvent) => {
      if (!link(e)) return
      e.preventDefault()
      if (!held) { held = !e.repeat; return }
      held = false
      open(e.currentTarget as Element)
    },
    keyup: (e: KeyboardEvent) => { const a = link(e); if (held && a) { held = false; a.click() } },
    focusout: () => { held = false },
  }
  return {
    /** Всё, кроме клика: его карточка перехватывает сама */
    on,
    /** Было ли это долгим нажатием; спрашивают один раз */
    took: () => { const was = fired; fired = false; return was },
    clickCapture: (e: Event) => { if (fired) { fired = false; e.preventDefault(); e.stopPropagation() } },
  }
}
