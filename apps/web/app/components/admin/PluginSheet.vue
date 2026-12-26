<script setup lang="ts">
import type { PluginAbility, PluginAccess, PluginLook } from '~/api/types'
// Карточка плагина, как в магазине приложений: снимки, что умеет, что видит, что нового, подробности
interface Card extends PluginLook { name: string, version: string, author: string, provides?: PluginAbility[], hosts?: string[], access?: PluginAccess[], categories?: string[], readme?: string | null, changelog?: string | null, homepage?: string | null }
const props = defineProps<{ p: Card, home?: boolean, /** откуда взялся: каталог или сервер */ from?: string }>()
const { t } = useI18n()
const fmt = useFmt()
const { tagName } = usePluginTags()
const links = computed(() => ([['site', 'ph:globe-simple', props.p.links?.site ?? props.p.homepage], ['source', 'ph:code-simple', props.p.links?.source], ['support', 'ph:lifebuoy', props.p.links?.support]] as const).map(([key, icon, url]) => ({ key, icon, url: webLink(url) })).filter(l => l.url))
const facts = computed(() => [
  [t('plg.fact.version'), props.p.version],
  [t('plg.fact.updated'), props.p.updatedAt ? fmt.date(props.p.updatedAt, { day: 'numeric', month: 'long', year: 'numeric' }) : ''],
  [t('plg.fact.size'), props.p.sizeBytes ? fmt.size(props.p.sizeBytes) : ''],
  [t('plg.fact.category'), props.p.categories?.map(tagName).join(', ') ?? ''],
  [t('plg.fact.from'), props.from ?? ''],
  [t('plg.fact.license'), props.p.license ?? ''],
].filter(f => f[1]))
</script>

<template>
  <div class="plugsheet">
    <PluginShots class="plugsheet__shots" :shots="p.screenshots" :name="p.name" />
    <div class="plugsheet__main">
      <section v-if="p.provides?.length"><h3 class="plug__title">{{ $t('plugin.does') }}</h3><PluginCan :provides="p.provides" /></section>
      <section v-if="p.changelog"><h3 class="plug__title">{{ $t('plg.changelog') }}</h3><MdText :text="p.changelog" /></section>
      <section v-if="p.readme"><h3 class="plug__title">{{ $t('plg.more') }}</h3><MdText :text="p.readme" /></section>
      <slot />
    </div>
    <div class="plugsheet__side">
      <section v-if="p.hosts"><h3 class="plug__title">{{ $t('plg.rights') }}</h3><PluginRights :hosts="p.hosts" :access="p.access" :home="home" /></section>
      <section><h3 class="plug__title">{{ $t('plg.facts') }}</h3><dl class="tally"><div v-for="[name, value] in facts" :key="name"><dt>{{ name }}</dt><dd class="text-right wrap-anywhere">{{ value }}</dd></div></dl></section>
      <section v-if="links.length" class="plugsheet__links"><a v-for="l in links" :key="l.key" :href="l.url!" target="_blank" rel="noopener noreferrer"><Ic :n="l.icon" /><span>{{ $t(`plg.link.${l.key}`) }}</span><Ic n="ph:arrow-up-right" /></a></section>
      <slot name="side" />
    </div>
  </div>
</template>
