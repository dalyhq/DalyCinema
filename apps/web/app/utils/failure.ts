import type { FailureFrame } from '~/api/types'

/** Не ошибки сайта: обрыв связи, отменённый запрос, обновление сайта под открытой вкладкой */
const NOISE = /AbortError|ApiFailure|NotAllowedError|ResizeObserver loop|dynamically imported module|Importing a module script failed|Unable to preload CSS|Script error/

export interface Caught { kind: string, message: string, frames: FailureFrame[] }

/** Стек Chrome («at play (https://…/_nuxt/a.js:1:42)») и Safari с Firefox («play@https://…/_nuxt/a.js:1:42»). Чужие файлы не берём */
export function framesOf(stack: string, origin: string): FailureFrame[] {
  const out: FailureFrame[] = []
  for (const line of stack.split('\n')) {
    const m = /^\s*(?:at (?:async )?(?:(.*?) \()?|(.*?)@)?((?:https?):\/\/[^\s)]+?):(\d+):(\d+)\)?\s*$/.exec(line)
    if (!m || !m[3]!.startsWith(`${origin}/`)) continue
    out.push({ file: m[3]!.slice(origin.length + 1).split(/[?#]/)[0]!, function: (m[1] || m[2] || '').replace(/^new /, '').trim() || undefined, line: Number(m[4]), column: Number(m[5]) })
  }
  return out
}

/** Что прислать; null — об этом сообщать незачем */
export function caught(e: unknown, origin: string): Caught | null {
  if (!(e instanceof Error)) return null
  if (NOISE.test(e.name) || NOISE.test(e.constructor.name) || NOISE.test(e.message)) return null
  const frames = framesOf(e.stack ?? '', origin)
  // Без единой своей строки это расширение браузера
  return frames.length ? { kind: e.name, message: e.message, frames } : null
}
