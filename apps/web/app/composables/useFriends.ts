import type { Friend, FriendBrief, FriendsView } from '~/api/types'
import { api } from '~/api/client'

/** Действия с друзьями: одинаковы в списке, на странице друга и в поиске */
export function useFriends(reload?: () => unknown) {
  const { t } = useI18n()
  const ui = useUi()
  const { busy, act } = useAct()
  const again = async (ok: Promise<boolean>) => { const done = await ok; if (done) await reload?.(); return done }
  /** Позвать в друзья или принять приглашение */
  const add = (p: Pick<FriendBrief, 'id' | 'name'>) => again(act(async () => {
    const r = await api.put<{ relation: 'friend' | 'outgoing' }>(`/friends/${p.id}`)
    ui.toast(t(r.relation === 'friend' ? 'friends.now' : 'friends.asked', { name: p.name }))
  }))
  const remove = (p: Pick<FriendBrief, 'id' | 'name'>, done?: string) => again(act(() => api.del(`/friends/${p.id}`), done))
  return { busy, add, remove }
}
export const loadFriends = (signal?: AbortSignal) => api.get<FriendsView>('/friends', undefined, signal)

/** Что друг делает сейчас. Пусто — скрыл или давно не заходил */
export function useFriendState() {
  const { t } = useI18n()
  const fmt = useFmt()
  return (f: Friend): string | null => {
    if (!f.here) return t('friends.noAccess')
    if (f.watching) return t(f.watching.roomId ? 'friends.inRoom' : 'friends.watching', { title: [f.watching.title.title, f.watching.episode].filter(Boolean).join(' · ') })
    if (f.online) return t('friends.online')
    return f.lastSeenAt ? t('friends.seen', { ago: fmt.ago(f.lastSeenAt) }) : null
  }
}
