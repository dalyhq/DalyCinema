import type { MyShow } from '~/api/types'

/** Есть что включить; вышло, но на сервере нет; всё просмотрено, ждём */
export const showState = (s: Pick<MyShow, 'left' | 'target'>) => (s.target ? 'play' : s.left ? 'absent' : 'wait')
