<script setup lang="ts">
// Сдвиг дорожки в миллисекундах — один и тот же для озвучки и субтитров
defineProps<{ label: string }>()
const model = defineModel<number>({ required: true })
const text = ref(String(model.value))
watch(model, (v) => { if (Number(text.value) !== v) text.value = String(v) })
const put = (v: number) => { model.value = clamp(Math.round(v), -600_000, 600_000); text.value = String(model.value) }
// Пока набирают минус или пусто, прежний сдвиг остаётся
function type(e: Event) {
  text.value = (e.target as HTMLInputElement).value
  const v = Number(text.value.replace('−', '-').replace(',', '.'))
  if (text.value.trim() && Number.isFinite(v)) model.value = clamp(Math.round(v), -600_000, 600_000)
}
</script>

<template>
  <div class="offset"><button type="button" class="chip" @click="put(model - 50)">−50</button><input :value="text" class="input input--sm w-24! text-center" inputmode="text" :aria-label="label" @input="type" @blur="text = String(model)"><button type="button" class="chip" @click="put(model + 50)">+50</button><slot /></div>
</template>
