import type { Onboarding } from '~/api/types'
import { ApiFailure, api } from '~/api/client'

let off = false
/** Знакомство нужно только новому: ответ «не нужно» запоминаем, чтобы не спрашивать при каждом открытии главной */
export function useMeet() {
  const auth = useAuth()
  const key = `dc-met:${auth.me?.id}`
  const known = () => { try { return off || localStorage.getItem(key) === '1' } catch { return off } }
  const done = () => { off = true; try { localStorage.setItem(key, '1') } catch { /* приватное окно */ } }
  async function needed() {
    if (known()) return false
    try {
      const r = await api.get<Onboarding>('/onboarding')
      if (r.needed && r.items.length) return true
      done()
    }
    catch (e) { if (e instanceof ApiFailure && e.status === 404) off = true }
    return false
  }
  return { needed, done }
}
