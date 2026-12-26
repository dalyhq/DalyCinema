/** Действие с занятостью и ошибкой в уведомлении: сохранить, удалить, проверить */
export function useAct() {
  const busy = ref(false)
  const ui = useUi()
  const fmt = useFmt()
  async function act(fn: () => Promise<unknown>, done?: string): Promise<boolean> {
    busy.value = true
    try { await fn(); if (done) ui.toast(done); return true }
    catch (e) { ui.toast(fmt.error(e)); return false }
    finally { busy.value = false }
  }
  return { busy, act }
}
