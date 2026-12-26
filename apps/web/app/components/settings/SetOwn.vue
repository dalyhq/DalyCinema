<script setup lang="ts">
// Свои полки: порядок, главная, название. Новые заводят в каталоге — здесь об этом и сказано
const { t } = useI18n()
const route = useRoute()
const own = useOwnShelves()
const { act } = useAct()
own.ready()
const model = computed({ get: () => own.list.map(s => s.id), set: (v) => { act(() => own.order(v)) } })
const of = (id: string) => own.list.find(s => s.id === id)
const { list, said, dragged, grip } = useReorder(model, id => of(id)?.title ?? id)
// Сюда приходят по ссылке из меню полки, а список выше грузится дольше самой страницы
const box = useTemplateRef<HTMLElement>('box')
onMounted(() => { if (route.hash === '#set-own') box.value?.scrollIntoView({ block: 'center' }) })
const rows = computed(() => list.value.flatMap(id => of(id) ?? []))
</script>

<template>
  <section id="set-own" ref="box" class="sect"><h2 class="sect__title">{{ $t('myShelf.mine') }}</h2><p class="sect__lead">{{ $t('myShelf.note') }}</p>
    <ol v-if="rows.length" class="lines order"><li v-for="s in rows" :key="s.id" class="line order__row" :class="{ 'is-dragged': dragged(s.id) }" :style="dragged(s.id) || undefined">
      <button type="button" class="icon-btn icon-btn--sm order__grip" :aria-label="$t('order.move', { name: s.title })" v-on="grip(s.id)"><Ic n="ph:dots-six-vertical" /></button>
      <NuxtLink class="line__main" :to="ownPath(s)"><span class="line__name">{{ s.title }}</span><span class="line__meta">{{ [t(`nav.${s.section}`), s.source === 'server' && t('explore.onServer'), s.home && t('myShelf.onHome')].filter(Boolean).join(' · ') }}</span></NuxtLink>
      <OwnShelfMenu :s="s" listed />
    </li></ol>
    <p class="sr-only" aria-live="polite">{{ said }}</p>
  </section>
</template>
