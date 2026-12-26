export default defineNuxtRouteMiddleware(async (to) => {
  const auth = useAuth()
  if (!auth.loaded) await auth.load()
  // Приглашение, новый пароль, приложения, политику и помощь открывают без входа
  if (auth.offline || /^\/(join|password)\//.test(to.path) || ['/apps', '/privacy', '/support'].includes(to.path)) return
  // Пустой сервер ждёт хозяина; дальше мастер открыт только ему
  if (auth.methods?.setup && !auth.me) return to.path === '/setup' ? undefined : navigateTo('/setup')
  if (to.path === '/setup') return auth.isAdmin ? undefined : navigateTo('/')
  if (auth.barred) return to.path === '/waiting' ? undefined : navigateTo('/waiting')
  if (!auth.me) return to.path === '/login' ? undefined : navigateTo({ path: '/login', query: to.fullPath === '/' ? {} : { next: to.fullPath } })
  if (!auth.me.roles.length) return to.path === '/waiting' || to.path === '/link' ? undefined : navigateTo('/waiting')
  if (to.path === '/login' || to.path === '/waiting') return navigateTo('/')
  if (to.path.startsWith('/admin') && !auth.isAdmin) return navigateTo('/')
  // Выключенных на сервере частей нет и по старой ссылке
  if (!auth.downloadsOn && adminPageOf(to.path) && !adminPageOf(to.path, adminGroups(false))) return navigateTo('/admin')
  if (to.path === '/anime' && !auth.animeOn) return navigateTo('/')
  if (['/anime/season', '/anime/schedule'].includes(to.path) && !auth.catalogsOn) return navigateTo('/anime')
  if (to.path === '/requests' && !auth.requestsOn) return navigateTo('/')
  if (to.path === '/downloads' && !auth.canDownload) return navigateTo('/')
})
