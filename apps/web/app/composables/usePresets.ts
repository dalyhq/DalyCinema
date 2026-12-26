import type { Invite, InviteBody, PersonPatch, PersonRow, Preset } from '~/api/types'
import { ApiFailure, api } from '~/api/client'

/** Наборы доступа. Старый сервер их не знает: тогда остаётся один — «просто смотреть» */
export function usePresets() {
  const { t } = useI18n()
  const load = useLoad(async (s) => {
    try { return await api.get<Preset[]>('/admin/presets', undefined, s) }
    catch (e) { if (e instanceof ApiFailure && e.status === 404) return [{ id: '', name: t('role.viewer'), ...accessOf({}), builtin: true }] as Preset[]; throw e }
  })
  return load
}

/** Действия над людьми с возможностью вернуть как было */
export function usePeopleActions(after: () => unknown) {
  const { t } = useI18n()
  const ui = useUi()
  const { busy, act } = useAct()
  const patch = (id: string, body: PersonPatch) => api.patch(`/admin/users/${id}`, body)
  const back = (p: PersonRow, body: PersonPatch) => ({ action: t('act.undo'), onAction: () => act(async () => { await patch(p.id, body); await after() }) })
  /** Впустить или выдать другой набор */
  const give = (p: PersonRow, preset: Preset) => act(async () => {
    const was: PersonPatch = { ...accessOf(p), roles: [...p.roles] }
    if (preset.id) await patch(p.id, { presetId: preset.id })
    else await api.put(`/admin/users/${p.id}/roles`, { roles: preset.roles })
    await after()
    ui.toast(t(p.roles.length ? 'ppl.given' : 'ppl.admitted', { name: p.name, preset: preset.name }), back(p, was))
  })
  const block = (p: PersonRow, on: boolean) => act(async () => {
    await patch(p.id, { blocked: on })
    await after()
    ui.toast(t(on ? 'ppl.blockedNow' : 'ppl.unblocked', { name: p.name }), back(p, { blocked: !on }))
  })
  /** Просит или выбирает сам: одно нажатие вместо страницы человека */
  const letChoose = (p: Pick<PersonRow, 'id' | 'name' | 'roles' | 'limits'>, way: AccessWay) => act(async () => {
    const was: PersonPatch = { roles: [...p.roles], limits: { ...p.limits } }
    await patch(p.id, withWay(p, way))
    await after()
    ui.toast(t(way === 'self' ? 'way.nowSelf' : 'way.nowAsk', { name: p.name }), { action: t('act.undo'), onAction: () => act(async () => { await patch(p.id, was); await after() }) })
  })
  return { busy, act, give, block, patch, let: letChoose }
}
export const invitePost = (body: InviteBody) => api.post<Invite>('/admin/invites', body)
