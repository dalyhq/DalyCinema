import type { GifAccess } from '~/api/types'
import { api } from '~/api/client'

/** KLIPY ждёт страну, а не язык */
const COUNTRY: Record<string, string> = { uk: 'ua', en: 'us' }

/** Поиск гифок. Ходит в KLIPY прямо отсюда: через свой сервер служба не разрешает */
export function useGifs(open: Ref<boolean>) {
  const { locale } = useI18n()
  const access = shallowRef<GifAccess | null>(null)
  const kind = ref<GifKind | null>(null)
  const q = ref('')
  const found = shallowRef<Gif[]>([])
  const state = ref<'idle' | 'busy' | 'failed' | 'refused' | 'often'>('idle')
  let page = 0
  let more = true
  let run = 0
  const pages = new Map<string, KlipyPage>()

  watch(open, (o) => { if (o) api.get<GifAccess | null>('/gifs').then((a) => { access.value = a; if (!a) kind.value = null }, () => { /* свои стикеры есть и без гифок */ }) })

  async function load() {
    const [a, k, text] = [access.value, kind.value, q.value.trim()]
    if (!a || !k || !more || state.value === 'busy') return
    const own = run
    state.value = 'busy'
    const url = gifUrl(a, k, text, page + 1, COUNTRY[locale.value] ?? locale.value)
    try {
      let got = pages.get(url)
      if (!got) {
        const r = await fetch(url, { credentials: 'omit', referrerPolicy: 'no-referrer', signal: AbortSignal.timeout(12_000) })
        if (own !== run) return
        if (!r.ok) { state.value = r.status === 429 ? 'often' : [401, 403, 404].includes(r.status) ? 'refused' : 'failed'; return }
        got = await r.json() as KlipyPage
        pages.set(url, got)
      }
      if (own !== run) return
      page++
      more = !!got.data?.has_next
      const known = new Set(found.value.map(g => g.slug))
      found.value = [...found.value, ...readGifs(got, k, text).filter(g => !known.has(g.slug))]
      state.value = 'idle'
    }
    catch { if (own === run) state.value = 'failed' }
  }
  function again() { run++; page = 0; more = true; found.value = []; state.value = 'idle'; load() }
  watch(kind, again)
  watchDebounced(q, again, { debounce: 400 })

  /** Служба просит отмечать, чем поделились: так она учится показывать нужное */
  function shared(g: Gif) {
    const a = access.value
    if (a) fetch(`${a.api}/${g.kind}/share/${encodeURIComponent(g.slug)}`, { method: 'POST', credentials: 'omit', referrerPolicy: 'no-referrer', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ customer_id: a.who, q: g.q }) }).catch(() => {})
  }
  return { access, kind, q, found, state, load, again, shared }
}
