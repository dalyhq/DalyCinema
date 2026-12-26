<script setup lang="ts">
// Глазок на размытом кадре. Лежит внутри ссылки на серию, поэтому кнопкой не притворяется: с клавиатуры то же есть в меню серии
defineProps<{ id: string }>()
const ui = useUi()
</script>

<template><span class="spoil__eye" :title="$t('spoil.show')" @click.prevent.stop="ui.revealed.add(id)"><Ic n="ph:eye" /></span></template>
