const WAYS: Record<string, Way> = { ArrowUp: 'up', ArrowDown: 'down', ArrowLeft: 'left', ArrowRight: 'right' }
const FOCUSABLE = 'a[href], button:not(:disabled), input:not(:disabled), textarea, [tabindex="0"]'
/** До этого стрелками не ходят: у карточки всё есть в меню по долгому нажатию, полку листает сам фокус */
const SKIP = '.glance *, .card__more, .more-btn, .shelf__nav *, .spot__dots *, [aria-hidden="true"] *'
const FIXED = '.topnav, .tabbar, .toasts'
/** У этих стрелки уже заняты своим делом */
const BUSY = '.menu, .pop, .bchart__plot, .order__grip, [role="slider"], [role="listbox"], [role="combobox"], [role="menu"], select, [contenteditable]'

/** Стрелки между карточками, как на телевизоре. С клавиатуры — когда фокус уже на карточке, с пульта — всегда */
export function useArrows() {
  const route = useRoute()
  const calm = useCalm()
  const remote = useMediaQuery('(any-pointer: none)')
  let on = false
  useEventListener(window, 'pointerdown', () => { on = false })
  useEventListener(window, 'keydown', (e) => {
    const way = WAYS[e.key]
    if (e.key === 'Tab') on = false
    if (!way || e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey || route.path.startsWith('/watch/')) return
    const now = document.activeElement as HTMLElement | null
    const card = now?.closest('.card, [data-arrows]')
    if (!card && !on && !remote.value) return
    if (now?.closest(BUSY)) return
    if (now?.matches('input, textarea') && (!remote.value || way === 'left' || way === 'right')) return
    const box = now?.closest<HTMLElement>('[role="dialog"]') ?? document.body
    const all = [...box.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(x => x !== now && !x.matches(SKIP) && x.checkVisibility({ visibilityProperty: true }))
    if (!now || now === document.body) { all.find(x => x.closest('main'))?.focus(); on = true; e.preventDefault(); return }
    const row = way === 'left' || way === 'right' ? now.closest('.row') : null
    const from = now.getBoundingClientRect()
    const near = (list: HTMLElement[]) => {
      const boxes = list.map(x => x.getBoundingClientRect())
      // Вверх и вниз — только к тому, что не уехало за край своей полки
      const ok = row ? list : list.filter((_, i) => way === 'left' || way === 'right' || (boxes[i]!.right > 0 && boxes[i]!.left < innerWidth))
      return ok[nextBox(from, ok.map(x => x.getBoundingClientRect()), way)]
    }
    const next = row ? near(all.filter(x => row.contains(x))) : near(all.filter(x => !x.closest(FIXED))) ?? near(all.filter(x => x.closest(FIXED)))
    // У края полки страница не должна дёргаться
    if (row || next) e.preventDefault()
    if (!next) return
    on = true
    next.focus({ preventScroll: true })
    if (!next.closest(FIXED)) (next.closest('.card') ?? next).scrollIntoView({ block: row ? 'nearest' : 'center', inline: 'nearest', behavior: calm.value || e.repeat ? 'auto' : 'smooth' })
  })
}
