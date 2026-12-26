<script setup lang="ts">
import type { DubReach } from '~/api/types'
// До какой серии дошла любимая студия
defineProps<{ list: DubReach[] }>()
const { t } = useI18n()
type Place = NonNullable<DubReach['here']>
const upTo = (p: Place) => ((p.season ?? 1) > 1 ? t('dubs.placeSeason', { n: p.episode, s: p.season }) : t('dubs.place', { n: p.episode }))
function said({ here, release, all }: DubReach) {
  const p = here ?? release!
  if (p.episode == null) return t(here ? 'dubs.film' : 'dubs.filmRelease')
  if (here && release) return t('dubs.both', { here: upTo(here), release: upTo(release) })
  if (all) return t(here ? 'dubs.all' : 'dubs.allRelease')
  return t(here ? 'dubs.upTo' : 'dubs.upToRelease', { place: upTo(p) })
}
</script>

<template>
  <p v-for="d in list.slice(0, 2)" :key="d.studioId" ><span><b>{{ d.studio }}</b> — {{ said(d) }}</span></p>
</template>
