import type { Follow, FollowAction, FollowBody, TitleRequest } from '~/api/types'
import { api } from '~/api/client'

/** Слежение за тайтлом и заявка на него */
export function useFollow() {
  const auth = useAuth()
  const { t } = useI18n()
  const ui = useUi()
  const { busy, act } = useAct()

  /** Искать прямо сейчас; ответ сервера — человеку */
  const search = (id: string) => act(async () => {
    const r = await api.post<{ taken: string[], message: string }>(`/titles/${id}/follow/search`)
    ui.toast(r?.message || t('follow.searched'), { long: true })
  })
  const save = (id: string, body: FollowBody) => act(() => api.put<Follow>(`/titles/${id}/follow`, body), t('follow.on'))
  const stop = (id: string) => act(() => api.del(`/titles/${id}/follow`), t('follow.off'))

  const ask = (id: string, seasons?: number[], note?: string) => act(() => api.post<TitleRequest>('/requests', { titleId: id, seasons: seasons?.length ? seasons : undefined, note: note?.trim() || undefined }), t('request.sent'))
  const cancel = (r: TitleRequest) => act(() => api.del(`/requests/${r.id}`), t('request.cancelled'))
  const approve = (r: TitleRequest, action: FollowAction = 'download') => act(() => api.post<TitleRequest>(`/requests/${r.id}/approve`, { action }), t(auth.downloadsOn ? 'request.approvedDone' : 'request.approvedPlain', { title: r.title.title }))
  const decline = (r: TitleRequest, why?: string) => act(() => api.post<TitleRequest>(`/requests/${r.id}/decline`, { reason: why?.trim() || undefined }), t('request.declinedDone', { title: r.title.title }))
  return { busy, search, save, stop, ask, cancel, approve, decline }
}
