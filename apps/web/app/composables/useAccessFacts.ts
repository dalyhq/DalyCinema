/** Доступ в нескольких словах: одинаково у набора, приглашения и человека */
export function useAccessFacts() {
  const { t } = useI18n()
  const auth = useAuth()
  return (a: Access) => {
    const way = wayHere(a, auth.downloadsOn, auth.requestsOn)
    return [
      waysHere(auth.downloadsOn, auth.requestsOn).length > 0 && t(`way.short.${way}`),
      auth.downloadsOn && a.roles.includes('downloader') && t('pst.downloads'), auth.requestsOn && a.roles.includes('approver') && t('pst.approves'),
      a.libraryIds ? t('access.libraries', a.libraryIds.length) : null, a.maxAge != null && t('access.upTo', { n: a.maxAge }),
      a.limits.streams && t('pst.streams', a.limits.streams), a.limits.height && t('pst.height', { h: heightName(a.limits.height) }),
      (way === 'ask' || way === 'auto') && a.limits.requestsPerWeek && t('pst.requests', { n: a.limits.requestsPerWeek }),
    ]
  }
}
