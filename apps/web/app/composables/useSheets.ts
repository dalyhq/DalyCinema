/** Листы с кадрами для перемотки. Пока раздача качается, лист — это один кадр, и сервер снимает его по вопросу. */
export function useSheets(url: () => string | undefined) {
  const ready = reactive(new Set<number>())
  let image: HTMLImageElement | null = null
  let timer: ReturnType<typeof setTimeout> | undefined
  const stop = () => {
    clearTimeout(timer)
    if (image) { image.onload = null; image.src = '' }
    image = null
  }
  watch(url, () => { stop(); ready.clear() })
  onScopeDispose(stop)
  return {
    /** Нужен этот лист; прежний вопрос отменяется, чтобы сервер не работал зря */
    want(n?: number) {
      stop()
      const to = url()
      if (n == null || !to || ready.has(n)) return
      timer = setTimeout(() => {
        const i = image = new Image()
        i.onload = () => { ready.add(n); image = null }
        i.src = to.replace('{n}', String(n))
      }, 60)
    },
    has: (n?: number) => n != null && ready.has(n),
    near(n: number, within: number) {
      for (let d = 1; d <= within; d++) for (const x of [n - d, n + d]) if (ready.has(x)) return x
      return null
    },
  }
}
