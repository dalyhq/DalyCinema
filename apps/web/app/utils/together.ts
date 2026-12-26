// «Смотреть вместе»: часы, место и догоняющая скорость. Чистая логика — проверяется bun test
import type { Room, RoomLine } from '~/api/types'
import { clamp } from './format'

/** Разница часов с сервером. Верим самому быстрому ответу: у него меньше всего неизвестного в пути */
export function serverClock(keep = 8) {
  let samples: { rtt: number, diff: number }[] = []
  return {
    pong(sent: number, now: string | number, got: number) {
      const at = typeof now === 'number' ? now : Date.parse(now)
      if (!Number.isFinite(at) || got < sent) return
      samples = [...samples, { rtt: got - sent, diff: at - (sent + got) / 2 }].slice(-keep)
    },
    /** Который час на сервере */
    now(local: number) { return local + (samples.length ? samples.reduce((a, b) => (b.rtt < a.rtt ? b : a)).diff : 0) },
    known: () => samples.length > 0,
    reset() { samples = [] },
  }
}

/** Чем отвечают на сцену; другого сервер не передаст */
export const FACES = ['😂', '😮', '😢', '❤️', '🔥', '👏'] as const
const KEEP = 200
/** Чат после новой порции: после обрыва связи сервер присылает разговор целиком, поэтому повторы пропускаем */
export function addLines(was: RoomLine[], more: RoomLine[]): RoomLine[] {
  const known = new Set(was.map(m => m.id))
  const fresh = more.filter(m => !known.has(m.id))
  return fresh.length ? [...was, ...fresh].sort((a, b) => (a.id < b.id ? -1 : 1)).slice(-KEEP) : was
}

/** Где сейчас должно быть видео */
export function roomPosition(r: Pick<Room, 'state' | 'positionMs' | 'at' | 'rate'>, serverNow: number, durationMs = Infinity): number {
  const gone = r.state === 'playing' ? Math.max(0, serverNow - Date.parse(r.at)) * r.rate : 0
  return clamp(r.positionMs + gone, 0, durationMs)
}

/** Больше — перематываем: скоростью догоняли бы дольше десяти секунд */
export const FAR_MS = 250
/** С этого расхождения начинаем догонять и на этом останавливаемся */
const START_MS = 60
const STOP_MS = 20
const MAX_RATE = 0.03
/** После перемотки кадру нужно время: сразу мерить и перематывать снова нельзя */
const SETTLE_MS = 500
const AGAIN_MS = 3000

/** Держит видео рядом с комнатой. drift = своё место минус место комнаты; больше нуля — убежали вперёд.
 *  Считает в обычном времени: при скорости 2× расхождение вдвое меньше, а скорость и перемотка умножаются на неё */
export function keeper() {
  /** Перемотка сама занимает время: сколько прибавлять, чтобы попасть в точку */
  let lead = 0
  let seekAt = -Infinity
  let learn = false
  let chasing = false
  /** Узнали задержку перемотки — один раз поправляемся сразу, не дожидаясь AGAIN_MS */
  let again = false
  return {
    next(drift: number, now: number): { rate: number, /** на сколько перемотать от места комнаты */ seek?: number } {
      const since = now - seekAt
      if (since < SETTLE_MS) return { rate: 1 }
      if (learn) { learn = false; if (Math.abs(drift) < 1500) lead = clamp(lead - drift, 0, 600) }
      const far = Math.abs(drift)
      const fresh = since > AGAIN_MS
      if (far > FAR_MS && (fresh || again)) {
        again = fresh
        seekAt = now
        learn = true
        chasing = false
        return { rate: 1, seek: lead }
      }
      chasing = far > (chasing ? STOP_MS : START_MS)
      // Вблизи скорость возвращается к обычной плавно, чтобы не проскочить
      return { rate: chasing ? 1 - clamp(drift / 3000, -MAX_RATE, MAX_RATE) : 1 }
    },
    /** Только что перемотали сами: человек или комната */
    moved(now: number) { seekAt = now; learn = false; chasing = false; again = true },
  }
}

/** Пауза перед новой попыткой связи: 0,5 с, 1, 2… до 8; разброс — чтобы после сбоя не вернулись все разом */
export const retryIn = (n: number, random = Math.random()) => Math.min(8000, 500 * 2 ** n) * (0.75 + random / 2)

/** Кого ждём: имена тех, у кого ещё не загрузилось */
export const waitsFor = (r: Pick<Room, 'state' | 'people'>, me?: string) => (r.state === 'paused' ? r.people.filter(p => !p.ready && p.id !== me).map(p => p.name) : [])
/** Кто пришёл между двумя состояниями комнаты */
export const joined = (was: Pick<Room, 'people'>, now: Pick<Room, 'people'>) => now.people.filter(p => !was.people.some(x => x.id === p.id)).map(p => p.name)
