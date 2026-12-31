<script setup lang="ts">
import type { Friend, Room, RoomLine } from '~/api/types'
import { api } from '~/api/client'
import type { Stickers } from '~/composables/useStickers'
import type { Together } from '~/composables/useTogether'
// Кто в комнате, приглашение, чат и выход
const props = defineProps<{ room: Room, together: Together, stickers: Stickers }>()
const emit = defineEmits<{ leave: [] }>()
const { t } = useI18n()
const fmt = useFmt()
const auth = useAuth()
const ui = useUi()
const { busy, act } = useAct()
const link = computed(() => `${location.origin}/watch/${props.room.title.id}?room=${props.room.id}`)
const touch = useMediaQuery('(pointer: coarse)')
const share = computed(() => touch.value && 'share' in navigator)
async function copy() {
  if (share.value) { navigator.share({ title: props.room.title.title, url: link.value }).catch(() => {}); return }
  try { await navigator.clipboard.writeText(link.value); ui.toast(t('room.copied')) }
  catch { ui.toast(link.value, { long: true }) }
}
const host = computed(() => props.room.host.id === auth.me?.id)
const close = () => act(async () => { await api.del(`/rooms/${props.room.id}`); emit('leave') }, t('room.closed'))

// ─── Кого позвать ───
const inviting = ref(false)
const friends = shallowRef<Friend[]>([])
const called = reactive(new Set<string>())
async function invite() {
  inviting.value = !inviting.value
  if (inviting.value) { try { friends.value = (await loadFriends()).friends.filter(f => f.here).sort((a, b) => Number(b.online) - Number(a.online)) } catch { /* ссылка всё равно есть */ } }
}
const callable = computed(() => friends.value.filter(f => !props.room.people.some(p => p.id === f.id)))
const call = async (f: Friend) => { if (await act(() => api.post(`/rooms/${props.room.id}/invite`, { userId: f.id }))) called.add(f.id) }

// ─── Чат ───
const { part } = useSettings()
const over = part('together', 'chatOver')
// Комната одна, пока открыт плеер: её связь разбираем на части сразу
const { chat, draft, reading, linked, write, react, stickersOn } = props.together
const { open: throwing } = props.stickers
const loud = part('together', 'stickerSound')
const log = useTemplateRef<HTMLElement>('log')
/** Новое прокручивает вниз, только если человек не листает назад */
let near = true
const scrolled = () => { const e = log.value; near = !e || e.scrollHeight - e.scrollTop - e.clientHeight < 60 }
const down = () => nextTick(() => { if (near && log.value) log.value.scrollTop = log.value.scrollHeight })
watch(() => chat.value.at(-1)?.id, down)
watch(throwing, (o) => { reading.value = !o; if (!o) down() }, { immediate: true })
onMounted(down)
onBeforeUnmount(() => { reading.value = false; throwing.value = false })
function send() {
  const text = draft.value.trim()
  if (!text || !linked.value) return
  near = true
  draft.value = ''
  write(text)
}
/** Подряд от одного человека — имя один раз */
const first = (n: number) => { const a = chat.value[n - 1], b = chat.value[n]!; return !a || a.by !== b.by || Date.parse(b.at) - Date.parse(a.at) > 300_000 }
const safety = useSafety()
const who = (p: { id: string, name: string }, el: Element) => ui.openMenu(p.name, safety.items(p, { roomId: props.room.id }), el)
const line = (m: RoomLine, el: Element) => ui.openMenu(m.name, safety.items({ id: m.by, name: m.name }, { roomId: props.room.id, text: m.text }), el)
const time = (at: string) => new Date(at).toLocaleTimeString(fmt.locale.value, { hour: '2-digit', minute: '2-digit' })
const more = (el: Element) => ui.openMenu(t('room.act'), [
  { icon: over.value ? 'ph:check' : 'ph:chat-circle', label: t('room.over'), act: () => { over.value = !over.value } },
  { icon: stickersOn.value ? 'ph:check' : 'ph:sticker', label: t('stick.on'), act: () => { stickersOn.value = !stickersOn.value; if (!stickersOn.value) throwing.value = false } },
  ...(stickersOn.value ? [{ icon: loud.value ? 'ph:check' : 'ph:speaker-slash', label: t('stick.loud'), act: () => { loud.value = !loud.value } }] : []),
  { icon: 'ph:sign-out', label: t('room.leave'), act: () => emit('leave') },
  ...(host.value ? [{ icon: 'ph:x-circle', label: t('room.close'), act: () => { close() } }] : []),
], el)
</script>

<template>
  <div class="party">
    <div class="party__top"><ul class="party__people" :aria-label="$t('room.people')"><li v-for="u in room.people" :key="u.id" class="party__one" :class="{ 'is-late': !u.ready }" :title="u.id === auth.me?.id ? $t('room.you', { name: u.name }) : u.name"><component :is="safety.about(u) ? 'button' : 'span'" class="party__who" v-bind="safety.about(u) && { 'type': 'button', 'aria-haspopup': 'menu', 'onClick': (e: Event) => who(u, e.currentTarget as Element) }"><span class="avatar"><Face :name="u.name" :src="u.avatarUrl" /></span><span class="party__name">{{ u.name }}</span><Ic v-if="!u.ready" n="ph:circle-notch" class="spin" /><span class="sr-only">{{ $t(u.ready ? 'room.ready' : 'room.loading') }}</span></component></li></ul>
      <button type="button" :class="room.people.length > 1 ? 'icon-btn' : 'btn btn--ghost btn--sm'" :aria-expanded="inviting" :title="$t('room.call')" :disabled="busy && !inviting" @click="invite"><Ic n="ph:user-plus" /><span :class="{ 'sr-only': room.people.length > 1 }">{{ $t('room.call') }}</span></button>
      <button type="button" class="icon-btn" aria-haspopup="menu" :aria-label="$t('nav.more')" @click="more($event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></div>
    <div v-if="inviting" class="party__invite">
      <ul v-if="callable.length" class="lines"><li v-for="f in callable" :key="f.id" class="line min-h-13! py-1!"><FriendFace :name="f.name" :src="f.avatarUrl" :online="f.online" /><span class="line__main"><span class="line__name">{{ f.name }}</span></span><span v-if="called.has(f.id)" class="room__state is-ready" role="status"><Ic n="ph:check" />{{ $t('room.called') }}</span><button v-else type="button" class="btn btn--text" :disabled="busy" @click="call(f)">{{ $t('room.callOne') }}</button></li></ul>
      <button type="button" class="btn btn--text -ml-3" @click="copy"><Ic :n="share ? 'ph:share' : 'ph:link-simple'" /><span>{{ $t(share ? 'room.share' : 'room.copy') }}</span></button>
      <p class="field__hint">{{ $t('room.note') }}</p>
    </div>
    <p v-if="!linked" class="field__hint" role="status">{{ $t('room.lost') }}</p>
    <StickerTray v-if="throwing" :stickers="stickers" />
    <div v-else ref="log" class="party__log" role="log" :aria-label="$t('room.chat')" tabindex="0" @scroll.passive="scrolled">
      <p v-if="!chat.length" class="party__none">{{ $t('room.quiet') }}</p>
      <div v-for="(m, n) in chat" :key="m.id" class="say" :class="{ 'is-first': first(n) }"><p v-if="first(n)" class="say__who"><b>{{ m.by === auth.me?.id ? $t('room.me') : m.name }}</b><time :datetime="m.at">{{ time(m.at) }}</time></p><button v-if="safety.about({ id: m.by, name: m.name })" type="button" class="say__text say__text--act" aria-haspopup="menu" @click="line(m, $event.currentTarget as Element)">{{ m.text }}</button><p v-else class="say__text">{{ m.text }}</p></div>
    </div>
    <div class="party__faces" role="group" :aria-label="$t('room.react')"><button v-for="e in FACES" :key="e" type="button" :aria-label="e" @click="react(e)">{{ e }}</button><button v-if="stickersOn" type="button" :aria-label="$t('stick.title')" :title="$t('stick.title')" :aria-expanded="throwing" @click="throwing = !throwing"><Ic n="ph:sticker" /></button></div>
    <form class="party__form" @submit.prevent="send"><input v-model="draft" class="input" maxlength="500" enterkeyhint="send" autocomplete="off" :placeholder="$t('room.say')" :aria-label="$t('room.say')" @keydown.esc.stop="($event.target as HTMLElement).blur()"><button class="icon-btn" :disabled="!draft.trim() || !linked" :aria-label="$t('room.send')"><Ic n="ph:paper-plane-right-fill" /></button></form>
  </div>
</template>
