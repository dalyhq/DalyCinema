<script setup lang="ts">
import { NuxtLink } from '#components'
import type { PluginBlock, PluginSetting } from '~/api/types'
// Страница плагина: он присылает данные, рисует сайт. Своего HTML и скриптов у него нет
defineProps<{ blocks: PluginBlock[], busy: boolean }>()
interface Ask { label: string, path: string, confirm?: string | null }
const emit = defineEmits<{ go: [path: string], turn: [place: { path: string, q?: string, page?: number }], send: [path: string, form: Record<string, unknown>] }>()
const forms = reactive<Record<number, PluginForm>>({})
const at = (i: number, fields: PluginSetting[]) => (forms[i] ??= pluginForm(fields, {}))
const none = ref<string[]>([])
const find = (path: string, e: Event) => emit('turn', { path, q: String(new FormData(e.target as HTMLFormElement).get('q') ?? '').trim() })
const asking = shallowRef<Ask | null>(null)
const open = computed({ get: () => !!asking.value, set: (o) => { if (!o) asking.value = null } })
const press = (b: Ask) => (b.confirm ? asking.value = b : emit('send', b.path, {}))
const { locale } = useI18n()
const n = (v: number) => v.toLocaleString(locale.value, { maximumFractionDigits: 2 })
</script>

<template>
  <div class="pblocks">
    <template v-for="(b, i) in blocks" :key="i">
      <h2 v-if="b.kind === 'heading'" class="sect__title pblocks__title">{{ b.text }}</h2>
      <MdText v-else-if="b.kind === 'text'" :text="b.text" />
      <hr v-else-if="b.kind === 'divider'">
      <dl v-else-if="b.kind === 'stats'" class="nums"><div v-for="(x, k) in b.items" :key="k" class="flex flex-col-reverse justify-end"><dt class="num__l">{{ x.label }}<template v-if="x.note"> · {{ x.note }}</template></dt><dd class="num__v m-0">{{ x.value }}</dd></div></dl>
      <div v-else-if="b.kind === 'table'" class="tablewrap" tabindex="0" role="region" :aria-label="b.columns.join(', ')"><table class="table"><thead><tr><th v-for="(c, k) in b.columns" :key="k" scope="col">{{ c }}</th></tr></thead><tbody><tr v-for="(r, k) in b.rows" :key="k"><td v-for="(c, j) in r" :key="j">{{ c }}</td></tr></tbody></table></div>
      <div v-else-if="b.kind === 'list'" class="lines"><div v-for="(x, k) in b.items" :key="k" class="line"><component :is="x.path ? 'button' : webLink(x.link) ? 'a' : 'span'" :type="x.path ? 'button' : undefined" :href="!x.path && webLink(x.link) ? x.link : undefined" :target="!x.path && x.link ? '_blank' : undefined" :rel="!x.path && x.link ? 'noopener noreferrer' : undefined" class="pblocks__row" @click="x.path && emit('go', x.path)"><span class="line__main"><span class="line__name whitespace-normal!">{{ x.title }}</span><span v-if="x.note" class="line__meta">{{ x.note }}</span></span><Ic v-if="x.path || webLink(x.link)" :n="x.path ? 'ph:caret-right' : 'ph:arrow-up-right'" class="text-fg-4" /></component><template v-for="(y, j) in x.buttons" :key="j"><button v-if="y.icon" type="button" class="icon-btn" :disabled="busy" :aria-label="`${y.label}: ${x.title}`" :title="y.label" @click="press(y)"><Ic :n="deedIcon(y.icon)" /></button><button v-else type="button" class="btn btn--ghost btn--sm" :disabled="busy" @click="press(y)">{{ y.label }}</button></template></div></div>
      <section v-else-if="b.kind === 'cards'"><h2 v-if="b.title" class="sect__title mb-3">{{ b.title }}</h2><div class="eyes"><component :is="c.id ? NuxtLink : 'span'" v-for="(c, k) in b.items" :key="k" class="eyes__one" :to="c.id ? `/title/${c.id}` : undefined"><span class="eyes__img"><Art :src="c.poster" :w="140" title="" /></span><span class="eyes__name">{{ c.title }}</span><span class="line__meta">{{ c.year }}</span></component></div></section>
      <form v-else-if="b.kind === 'form'" class="form pblocks__form" @submit.prevent="emit('send', b.path, pluginValues(b.fields, at(i, b.fields)))"><PluginField v-for="s in pluginShown(b.fields, at(i, b.fields))" :key="s.key" v-model="at(i, b.fields)[s.key]!" v-model:dropped="none" :s="s" :kept="false" :issue="pluginIssues(b.fields, at(i, b.fields), [])[s.key]" /><div class="form__actions"><button class="btn btn--play" :disabled="busy || Object.keys(pluginIssues(b.fields, at(i, b.fields), [])).length > 0">{{ b.submit }}</button></div></form>
      <div v-else-if="b.kind === 'button'"><button type="button" class="btn btn--ghost" :disabled="busy" @click="press(b)">{{ b.label }}</button></div>
      <section v-else-if="b.kind === 'chart'"><h2 class="sect__title mb-4">{{ b.title }}</h2><BarChart :label="b.title" :points="b.points.map((x, k) => ({ key: String(k), name: x.label, tick: b.points.length < 9 || k % Math.ceil(b.points.length / 6) === 0 ? x.label : '', value: Math.max(0, x.value), text: b.unit ? `${n(x.value)} ${b.unit}` : n(x.value) }))" /></section>
      <figure v-else-if="b.kind === 'image' && ownImage(b.url)" class="m-0 grid gap-2"><FadeImg class="pblocks__img" :src="b.url" :alt="b.note ?? ''" /><figcaption v-if="b.note" class="line__meta">{{ b.note }}</figcaption></figure>
      <div v-else-if="b.kind === 'progress'" class="grid gap-2"><p class="flex justify-between gap-4 text-[15px]"><span class="wrap-anywhere">{{ b.label }}</span><span class="flex-none text-fg-3">{{ b.note ?? `${n(b.value)} / ${n(b.max)}` }}</span></p><ProgressLine :value="b.value / b.max" :label="b.label" /></div>
      <div v-else-if="b.kind === 'tabs'" class="seg scroll-x -ml-3" role="radiogroup" :aria-label="$t('title.sections')"><button v-for="x in b.items" :key="x.path" type="button" role="radio" :aria-checked="x.path === b.current" @click="emit('turn', { path: x.path })">{{ x.title }}</button></div>
      <form v-else-if="b.kind === 'search'" class="pblocks__find" role="search" @submit.prevent="find(b.path, $event)"><Ic n="ph:magnifying-glass" /><input class="input" type="search" name="q" :value="b.value" :placeholder="b.label ?? $t('nav.search')" :aria-label="b.label ?? $t('nav.search')"></form>
      <nav v-else-if="b.kind === 'pager'" class="flex items-center gap-3" :aria-label="$t('acct.pages')"><button type="button" class="icon-btn -ml-3" :disabled="b.page < 2" :aria-label="$t('act.back')" @click="emit('turn', { path: b.path, q: b.q, page: b.page - 1 })"><Ic n="ph:caret-left" /></button><span class="line__meta">{{ $t('acct.pageOf', { n: b.page, total: b.pages }) }}</span><button type="button" class="icon-btn" :disabled="b.page >= b.pages" :aria-label="$t('act.forward')" @click="emit('turn', { path: b.path, q: b.q, page: b.page + 1 })"><Ic n="ph:caret-right" /></button></nav>
    </template>
    <Confirm v-model:open="open" :title="asking?.label ?? ''" :text="asking?.confirm ?? undefined" :action="asking?.label ?? ''" :busy="busy" @confirm="emit('send', asking!.path, {}); asking = null" />
  </div>
</template>

<style scoped>
.pblocks__row { flex: 1; min-width: 0; min-height: 44px; display: flex; align-items: center; gap: 12px; text-align: left; color: inherit; }
.pblocks__img { max-width: 100%; max-height: 460px; border-radius: 10px; }
.pblocks__find { position: relative; max-width: 420px; }
.pblocks__find > :first-child { position: absolute; left: 14px; top: 50%; translate: 0 -50%; color: var(--text-3); pointer-events: none; }
.pblocks__find .input { padding-left: 42px; }
</style>
