<script setup lang="ts">
const auth = useAuth()
const { data, error, old, reload } = useHomeAgent()
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.agent') }}</h1></div>
    <StateBlock v-if="old" icon="ph:house-line" :title="$t('ovw.old')" :text="$t('ovw.oldText')" />
    <ErrorBlock v-else-if="error && !data" :error="error" @retry="reload" />
    <template v-else-if="data"><p class="sect__lead">{{ $t(auth.downloadsOn ? 'homeAgent.lead' : 'homeAgent.leadPlain') }}</p><HomeAgent :agent="data" :reload="reload" /></template>
  </div>
</template>
