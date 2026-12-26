import { expect, test } from 'bun:test'
import { appHere, appLink, appSystem } from '../app/utils/apps'

const MAC = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 Safari/605.1.15'
test('система угадывается по браузеру', () => {
  expect(appHere('Mozilla/5.0 (Windows NT 10.0; Win64; x64)', 0)).toBe('windows')
  expect(appHere('Mozilla/5.0 (Linux; Android 16; Pixel 10)', 5)).toBe('android')
  expect(appHere('Mozilla/5.0 (X11; Linux x86_64; Quest 3) AppleWebKit/537.36 OculusBrowser/41.0 Chrome/138.0 VR Safari/537.36', 5)).toBe('quest')
  expect(appHere('Mozilla/5.0 (Linux; Android 14; Quest 3) AppleWebKit/537.36 OculusBrowser/41.0 Chrome/138.0 Mobile VR Safari/537.36', 5)).toBe('quest')
  expect(appHere('Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X)', 5)).toBe('ios')
  expect(appHere(MAC, 0)).toBe('macos')
})
test('iPad выдаёт касание, а Linux предложить нечего', () => {
  expect(appHere(MAC, 5)).toBe('ios')
  expect(appHere('Mozilla/5.0 (X11; Linux x86_64)', 0)).toBeNull()
})
test('подписи и адрес файла', () => {
  expect(appSystem({ platform: 'macos', minOs: '15' })).toBe('macOS\u00A015')
  expect(appSystem({ platform: 'android', minOs: '8.0' })).toBe('Android\u00A08.0')
  expect(appSystem({ platform: 'quest', minOs: '69' })).toBe('Horizon\u00A0OS\u00A069')
  expect(appLink({ file: 'DalyCinema-1.1-5.apk' })).toBe('/api/apps/DalyCinema-1.1-5.apk')
})
