import type { TitleCard } from '~/api/types'

/** Карточка тайтла: меню, долгое нажатие и выделение — одни для постера, кадра и строки */
export function useTile(t: () => TitleCard, pickable: () => boolean | undefined, opened?: () => void) {
  const ui = useUi()
  const picked = usePicked()
  const { cardMenu } = useTitleActions()
  const menu = (el?: Element | null) => cardMenu(t(), el, pickable())
  const pick = (then: (el: Element) => void) => (el: Element) => { if (picked.on) picked.toggle(t().id); else then(el) }
  const press = usePress(pick(el => menu(el.querySelector('.card__media, .tline__img'))), pick(() => { ui.glance = { x: t(), menu: () => menu(), opened } }))
  const picking = computed(() => !!pickable() && picked.on)
  const chosen = computed(() => picking.value && picked.ids.has(t().id))
  function click(e: MouseEvent) {
    if (!picking.value) { press.clickCapture(e); return }
    e.preventDefault()
    e.stopPropagation()
    // Долгое нажатие уже отметило — отпускание пальца не снимает
    if (!press.took()) picked.toggle(t().id, e.shiftKey)
  }
  return { on: press.on, click, picking, chosen, menu }
}
