/** Меньше движения: просит система или сам человек в настройках */
export function useCalm() {
  const system = usePreferredReducedMotion()
  const auth = useAuth()
  return computed(() => system.value === 'reduce' || !!auth.me?.settings.reduceMotion)
}
