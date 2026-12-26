<script setup lang="ts">
import type { MyPlugin } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
// Плагины человека: личные — из каталога, работают только у него; у общих — свои данные для входа и что им можно рассказать
const auth = useAuth()
const { data, error, pending, reload } = useLoad(() => api.get<MyPlugin[]>('/me/plugins').catch((e) => {
  // Сервер старше сайта: этого раздела на нём ещё нет
  if (e instanceof ApiFailure && e.status === 404) return []
  throw e
}))
useOAuthReturn(reload)
const own = computed(() => data.value?.filter(p => p.own) ?? [])
const common = computed(() => data.value?.filter(p => !p.own && (p.signIn || p.settings.length)) ?? [])
const listeners = computed(() => data.value?.filter(p => p.watching != null && p.enabled !== false) ?? [])
const may = computed(() => !!auth.me?.ownPlugins)
const put = (p: MyPlugin) => { data.value = data.value!.map(x => (x.id === p.id ? p : x)) }
const choosing = ref(false)
/** Только что поставленный сразу открыт: дальше в нём вводят своё */
const fresh = ref('')
async function added(p: MyPlugin) {
  fresh.value = p.id
  await reload()
  await nextTick()
  document.getElementById(`plugin-${p.id}`)?.scrollIntoView({ block: 'center', behavior: 'smooth' })
}
</script>

<template>
  <ErrorBlock v-if="error" :error="error" @retry="reload" />
  <div v-else-if="!data && pending" class="grid gap-3"><span v-for="n in 3" :key="n" class="sk h-14" /></div>
  <template v-else-if="data">
    <StateBlock v-if="!data.length && !may" icon="ph:puzzle-piece" :title="$t('acct.empty')" :text="$t('acct.emptyText')" />
    <section v-if="may || own.length" id="set-ownPlugins" class="sect"><h2 class="sect__title">{{ $t('myPlugin.title') }}</h2><p class="sect__lead">{{ $t('myPlugin.lead') }}</p>
      <div v-if="own.length" class="lines"><MyAccount v-for="p in own" :key="p.id" :p="p" :start="p.id === fresh" @saved="p => p ? put(p) : reload()" /></div>
      <button v-if="may" type="button" class="btn btn--ghost" :class="{ 'mt-4': own.length }" @click="choosing = true"><Ic n="ph:plus" /><span>{{ $t('myPlugin.add') }}</span></button>
      <MyCatalog v-model:open="choosing" @done="added" />
    </section>
    <section v-if="common.length" id="set-accounts" class="sect"><h2 class="sect__title">{{ $t('acct.title') }}</h2><p class="sect__lead">{{ $t('acct.lead') }}</p>
      <div class="lines"><MyAccount v-for="p in common" :key="p.id" :p="p" @saved="p => p ? put(p) : reload()" /></div>
    </section>
    <section v-if="listeners.length" id="set-watching" class="sect"><h2 class="sect__title">{{ $t('acct.watching') }}</h2><p class="sect__lead">{{ $t('acct.watchingLead') }}</p>
      <MyWatching v-for="p in listeners" :key="p.id" :p="p" @saved="put" />
    </section>
  </template>
</template>
