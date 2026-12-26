/** Выделение тайтлов в каталоге: режим один на страницу, выходим — пусто */
export const usePicked = defineStore('picked', () => {
  const on = ref(false)
  const ids = ref(new Set<string>())
  /** Что на экране по порядку — для Shift */
  const order = shallowRef<string[]>([])
  const last = ref<string | null>(null)
  function start(id?: string) { on.value = true; if (id) toggle(id) }
  function stop() { on.value = false; ids.value = new Set(); last.value = null }
  function toggle(id: string, range = false) {
    const next = new Set(ids.value)
    const add = !next.has(id)
    for (const x of range ? rangeIds(order.value, last.value, id) : [id]) if (add || range) next.add(x); else next.delete(x)
    ids.value = next
    last.value = id
  }
  const all = (list: string[]) => { ids.value = new Set(list) }
  return { on, ids, order, start, stop, toggle, all }
})
