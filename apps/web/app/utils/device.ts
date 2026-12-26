const ICONS: Record<string, string> = {
  web: 'ph:browser', ios: 'ph:device-mobile', android: 'ph:device-mobile', ipados: 'ph:device-tablet', tvos: 'ph:television-simple', androidtv: 'ph:television-simple', macos: 'ph:laptop', windows: 'ph:desktop',
  visionos: 'ph:goggles',
  quest: 'ph:virtual-reality',
}
/** Значок устройства по тому, что назвало приложение: `Device.platform` */
export const deviceIcon = (platform: string) => ICONS[platform] ?? 'ph:devices'
