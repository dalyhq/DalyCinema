<script setup lang="ts">
import { PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger } from 'reka-ui'
import type { CatalogSize, CatalogView } from '~/api/types'
// Вид каталога запоминается у человека, а не в браузере: на всех его устройствах одинаково
const auth = useAuth()
const now = computed(() => auth.prefs.catalog)
const { act } = useAct()
const put = (patch: Partial<{ view: CatalogView, size: CatalogSize }>) => act(() => auth.saveSettings({ catalog: { ...now.value, ...patch } }))
const VIEWS = [['poster', 'ph:squares-four'], ['thumb', 'ph:image'], ['list', 'ph:rows']] as const
const SIZES = ['s', 'm', 'l'] as const
</script>

<template>
  <PopoverRoot>
    <PopoverTrigger class="icon-btn icon-btn--sq" :aria-label="$t('cat.view')" :title="$t('cat.view')"><Ic :n="VIEWS.find(v => v[0] === now.view)?.[1] ?? 'ph:squares-four'" /></PopoverTrigger>
    <PopoverPortal><PopoverContent class="pop pop--view" align="end" :side-offset="6" :collision-padding="12">
      <p class="fgroup__t">{{ $t('cat.view') }}</p>
      <div class="viewpick" role="radiogroup" :aria-label="$t('cat.view')"><button v-for="[v, icon] in VIEWS" :key="v" type="button" role="radio" :aria-checked="now.view === v" @click="put({ view: v })"><Ic :n="icon" />{{ $t(`cat.views.${v}`) }}</button></div>
      <template v-if="now.view !== 'list'"><p class="fgroup__t mt-4!">{{ $t('cat.size') }}</p>
        <div class="viewpick" role="radiogroup" :aria-label="$t('cat.size')"><button v-for="s in SIZES" :key="s" type="button" role="radio" :aria-checked="now.size === s" @click="put({ size: s })">{{ $t(`cat.sizes.${s}`) }}</button></div></template>
    </PopoverContent></PopoverPortal>
  </PopoverRoot>
</template>
