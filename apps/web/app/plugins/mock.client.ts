import { setupMock } from '~/api/client'

// Раньше проверки входа: middleware уже ходит в API
export default defineNuxtPlugin({ name: 'api-mock', enforce: 'pre', setup: setupMock })
