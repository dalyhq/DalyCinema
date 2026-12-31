/** Разделы и меню профиля — одни для шапки, вкладок телефона и страницы «Ещё» */
export function useNav() {
  const { t } = useI18n()
  const auth = useAuth()
  const ui = useUi()
  const inbox = useInbox()
  const apps = useApps()
  const problem = useProblem()
  const doors = usePluginPages()
  const sections = computed(() => [
    { to: '/', label: t('nav.home') },
    { to: '/movies', label: t('nav.movies') },
    { to: '/series', label: t('nav.series') },
    ...(auth.animeOn ? [{ to: '/anime', label: t('nav.anime') }] : []),
    { to: '/list', label: t('nav.list') },
    { to: '/pick', label: t('wtw.title') },
  ])
  /** Фильмы, сериалы, аниме */
  const catalog = computed(() => sections.value.filter(s => ['/movies', '/series', '/anime'].includes(s.to)))
  function profileMenu(el: Element) {
    ui.openMenu(auth.me?.name ?? '', [
      { icon: 'ph:calendar-blank', label: t('nav.calendar'), act: () => navigateTo('/calendar') },
      { icon: 'ph:users', label: t('friends.title'), act: () => navigateTo('/friends') },
      ...(auth.canApprove || auth.canAsk ? [{ icon: 'ph:hand-waving', label: t('nav.requests'), count: inbox.pending, act: () => navigateTo('/requests') }] : []),
      { icon: 'ph:chart-bar', label: t('nav.activity'), act: () => navigateTo('/activity') },
      ...(auth.canDownload ? [{ icon: 'ph:download-simple', label: t('nav.downloads'), act: () => navigateTo('/downloads') }] : []),
      { icon: 'ph:screencast', label: t('remote.devices'), act: () => { ui.remote = { title: '' } } },
      ...(apps.any ? [{ icon: 'ph:devices', label: t('apps.title'), act: () => navigateTo('/apps') }] : []),
      { icon: 'ph:sliders-horizontal', label: t('nav.settings'), act: () => navigateTo('/settings') },
      ...(auth.isAdmin ? [{ icon: 'ph:hard-drives', label: t('nav.admin'), act: () => navigateTo('/admin') }] : []),
      ...doors.value.map(d => ({ icon: 'ph:browser', plugin: { icon: d.icon ?? null, ability: 'pages' }, label: d.title, act: () => navigateTo(`/plugin/${d.pluginId}`) })),
      ...(problem.can ? [{ icon: 'ph:bug', label: t('problem.act'), act: () => { problem.open = true } }] : []),
      { icon: 'ph:sign-out', label: t('nav.logout'), act: () => auth.logout() },
    ], el)
  }
  return { sections, catalog, profileMenu }
}
