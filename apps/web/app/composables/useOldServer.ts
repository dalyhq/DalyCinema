import { ApiFailure } from '~/api/client'

/** Сервер старше сайта и такого раздела ещё не знает: говорим об этом спокойно, а не ошибкой */
export const useOldServer = (error: Ref<unknown>) => ({ old: computed(() => error.value instanceof ApiFailure && [404, 405].includes(error.value.status)) })
