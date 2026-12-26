<script setup lang="ts">
const props = defineProps<{ still?: string | null, /** id серии, о которой пока молчим */ secret?: string | null, eyebrow: string, title: string, /** подпись кнопки */ label: string, running: boolean, ended: boolean }>()
const emit = defineEmits<{ next: [], credits: [] }>()
const TOTAL = 10
const left = ref(TOTAL)
useIntervalFn(() => {
  if (!props.running) return
  left.value = Math.max(0, left.value - 0.1)
  if (left.value <= 0) { left.value = TOTAL; emit('next') }
}, 100)
</script>

<template>
  <div class="nextup" role="region" :aria-label="label">
    <span class="nextup__img overflow-hidden relative" :class="{ spoil: secret }"><Spoiler v-if="secret" :id="secret" /><Art :src="still" :w="160" title="" class="size-full object-cover" /></span>
    <div class="nextup__body">
      <p class="nextup__eyebrow">{{ running ? $t('player.nextIn', { s: Math.ceil(left) }) : eyebrow }}</p>
      <p class="nextup__title">{{ title }}</p>
      <div class="nextup__actions">
        <button class="btn btn--play btn--sm" type="button" @click="emit('next')"><Ic n="ph:play-fill" /><span>{{ label }}</span><i v-if="running" class="nextup__count" :style="{ transform: `scaleX(${left / TOTAL})` }" aria-hidden="true" /></button>
        <button v-if="!ended" class="btn btn--ghost btn--sm" type="button" @click="emit('credits')">{{ $t('player.credits') }}</button>
      </div>
    </div>
  </div>
</template>
