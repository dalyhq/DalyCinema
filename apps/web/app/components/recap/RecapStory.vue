<script setup lang="ts">
import type { RecapCard } from '~/api/types'
// Одна карточка. Вид — по look, слова — от сервера; незнакомый вид показываем как fact
const props = defineProps<{ c: RecapCard, guessed: number | null }>()
defineEmits<{ guess: [n: number] }>()
const asking = computed(() => !!props.c.guess && props.guessed === null)
const size = computed(() => headingSize(props.c.value))
const right = computed(() => props.c.guess && props.guessed !== null && props.guessed >= 0 ? props.guessed === props.c.guess.answer : null)
</script>

<template>
  <div class="rs" :class="`rs--${c.look}`">
    <div v-if="asking" class="rs__ask">
      <h2 class="rs__q">{{ c.guess!.question }}</h2>
      <button v-for="(o, i) in c.guess!.options" :key="i" type="button" class="rs__opt" @click="$emit('guess', i)">{{ o }}</button>
    </div>
    <template v-else>
      <p class="rs__top">{{ right === null ? c.top : $t(right ? 'recap.right' : 'recap.wrong') }}</p>
      <h2 class="rs__value" :class="size">{{ c.value }}</h2>
      <p v-if="c.text" class="rs__text">{{ c.text }}</p>
      <div v-if="c.bars.length" class="rs__bars"><div v-for="(b, i) in c.bars" :key="b.name" class="rs__bar" :style="{ '--i': i }"><span class="rs__barname">{{ b.name }}</span><span class="rs__track"><i :style="{ width: `${b.share * 100}%` }" /></span><span class="rs__note">{{ b.note }}</span></div></div>
      <ol v-if="c.look === 'list' && c.items.length" class="rs__list"><li v-for="(x, i) in c.items" :key="x.titleId" :style="{ '--i': i }"><span class="rs__poster"><Art :src="x.poster" :w="120" :title="x.title" eager /></span><span class="rs__name">{{ x.title }}</span><span v-if="x.note" class="rs__note">{{ x.note }}</span></li></ol>
      <div v-else-if="c.items.length" class="rs__posters"><span v-for="(x, i) in c.items" :key="x.titleId" class="rs__poster" :style="{ '--i': i }"><Art :src="x.poster" :w="240" :title="x.title" eager /></span></div>
      <dl v-if="c.facts.length" class="rs__facts"><div v-for="f in c.facts" :key="f.name"><dt>{{ f.name }}</dt><dd>{{ f.value }}</dd></div></dl>
      <slot />
    </template>
  </div>
</template>
