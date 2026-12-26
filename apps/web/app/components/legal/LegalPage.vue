<script setup lang="ts">
// Общий вид «Конфиденциальности» и «Помощи»: заголовок, разделы, язык
const props = defineProps<{ page: 'privacy' | 'support', /** разделы по порядку: `legal.<page>.<id>.name`, дальше абзацы `p1`, `p2`… */ parts: string[] }>()
const { lang, langs, say, has } = await useLegal(props.page)
const auth = useAuth()
const texts = (id: string) => [1, 2, 3, 4, 5, 6, 7].map(n => `legal.${props.page}.${id}.p${n}`).filter(has)
</script>

<template>
  <div class="legal" :lang="lang">
    <header class="legal__top"><NuxtLink to="/" class="legal__home"><Glyph class="legal__glyph" /><span>{{ auth.methods?.serverName || 'DalyCinema' }}</span></NuxtLink>
      <nav class="legal__langs" :aria-label="say('legal.lang')"><NuxtLink v-for="l in langs" :key="l.code" :to="{ query: { lang: l.code } }" replace :aria-current="l.code === lang ? 'true' : undefined" :lang="l.code" :aria-label="l.name">{{ l.code }}</NuxtLink></nav></header>
    <h1 class="page__title">{{ say(`legal.${page}.title`) }}</h1>
    <p class="legal__lead">{{ say(`legal.${page}.lead`) }}</p>
    <section v-for="id in parts" :key="id"><h2 class="sect__title">{{ say(`legal.${page}.${id}.name`) }}</h2><p v-for="k in texts(id)" :key="k">{{ say(k) }}</p><slot :name="id" /></section>
    <footer class="legal__foot"><a class="link" href="https://daly.rest" rel="noopener">daly.rest</a><NuxtLink class="link" :to="{ path: page === 'privacy' ? '/support' : '/privacy', query: $route.query }">{{ say(page === 'privacy' ? 'legal.support.title' : 'legal.privacy.title') }}</NuxtLink></footer>
  </div>
</template>
