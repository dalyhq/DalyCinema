/** Меню и настройки управления без частей, выключенных на этом сервере */
export function useAdminMap() {
  const auth = useAuth()
  const route = useRoute()
  const groups = computed(() => adminGroups(auth.downloadsOn))
  const settings = computed(() => SETTINGS.filter(s => auth.downloadsOn || s.topic !== 'downloads'))
  const cur = computed(() => adminPageOf(route.path, groups.value))
  return { groups, settings, cur }
}
