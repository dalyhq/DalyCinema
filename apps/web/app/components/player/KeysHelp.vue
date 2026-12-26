<script setup lang="ts">
// Шпаргалка по клавишам. Внутри плеера, а не общим окном: общее в полном экране не видно
const props = defineProps<{ back: number, fwd: number }>()
const emit = defineEmits<{ close: [] }>()
const { t } = useI18n()
const s = (ms: number) => ms / 1000
const groups = computed(() => [
  [['Space', 'K'], t('keys.toggle')], [['←', 'J'], t('player.backN', { n: s(props.back) })], [['→', 'L'], t('player.fwdN', { n: s(props.fwd) })], [[',', '.'], t('keys.frame')], [['0', '…', '9'], t('keys.digits')], [['PgUp', 'PgDn'], t('keys.chapter')], [['S'], t('keys.skip')], [['N', 'P'], t('keys.next')], [['Shift', '<', '>'], t('keys.speed')],
  [['↑', '↓'], t('player.volume')], [['M'], t('player.mute')], [['F'], t('player.full')], [['I'], t('player.pip')], [['Z'], t('player.fit')], [['A'], t('tracks.both')], [['C'], t('keys.subs')], [['E'], t('title.episodes')], [['Q'], t('que.title')], [['T'], t('room.act')], [['X'], t('stick.title')], [['D'], t('player.stats')], [['?'], t('player.keys')],
] as [string[], string][])
const box = useTemplateRef<HTMLElement>('box')
onMounted(() => box.value?.querySelector('button')?.focus())
</script>

<template>
  <div class="keys" role="dialog" :aria-label="$t('player.keys')" @click.self="emit('close')">
    <div ref="box" class="keys__box">
      <div class="sheet__head static! m-0! p-0!"><h2 class="sheet__h">{{ $t('player.keys') }}</h2><button type="button" class="icon-btn" :aria-label="$t('act.close')" @click="emit('close')"><Ic n="ph:x" /></button></div>
      <dl class="keys__list"><div v-for="[k, what] in groups" :key="what"><dt>{{ what }}</dt><dd><kbd v-for="x in k" :key="x">{{ x }}</kbd></dd></div></dl>
    </div>
  </div>
</template>
