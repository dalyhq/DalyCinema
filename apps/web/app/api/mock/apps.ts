import type { AppFile, AppsInfo } from '~/api/types'
import { ApiFailure } from '~/api/client'

/** ?apps=none — папка пуста, ?apps=files — без App Store, ?apps=old — сервер о приложениях не знает */
const mode = new URLSearchParams(location.search).get('apps')
const one = (platform: AppFile['platform'], ext: string, sizeBytes: number, minOs: string): AppFile => ({ platform, version: '1.1', build: '202612241830', sizeBytes, file: `DalyCinema-${platform === 'quest' ? 'Quest-' : ''}1.1-202612241830.${ext}`, publishedAt: new Date(Date.now() - 26 * 3_600_000).toISOString(), minOs })
export const appFiles: AppFile[] = mode === 'none' ? [] : [one('android', 'apk', 48_300_000, '8.0'), one('quest', 'apk', 61_200_000, '69'), one('windows', 'exe', 92_700_000, '10'), one('macos', 'dmg', 61_500_000, '15')]

export const appRoutes: [string, RegExp, () => unknown][] = [
  ['GET', /^\/apps$/, (): AppsInfo => {
    if (mode === 'old') throw new ApiFailure(404, 'not_found', 'Не найдено')
    return { apps: appFiles, appStore: mode ? null : 'https://apps.apple.com/app/id0000000000' }
  }],
]
