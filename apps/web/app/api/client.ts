import type { ApiError, LiveEvent } from './types'
import { readEvents } from '~/utils/sse'
import { stepApi } from '~/utils/trail'

export class ApiFailure extends Error {
  /** field — у какого поля показать ошибку: 'playback.crf' */
  constructor(public status: number, public code: string, message: string, public field?: string, /** Подробности отказа: кто занял экран, когда можно снова */ public more: NonNullable<ApiError['error']> | null = null) { super(message) }
}

/** Доступа больше нет: такой ответ приходит на любой запрос */
export const BARRED = ['blocked', 'access_expired']
let barred: (code: string, message: string) => void = () => {}
export const onBarred = (fn: typeof barred) => { barred = fn }

/** Язык ответов: полки называет сервер — на языке сайта, а не браузера */
let lang = 'ru'
export const speak = (l: string) => { lang = l }

type Query = Record<string, string | number | boolean | null | undefined>
type MockHandler = (method: string, path: string, query: URLSearchParams, body: unknown) => Promise<unknown>
let mock: MockHandler | null = null
/** Связь с комнатой: у WebSocket берём только это, чтобы мок мог её изобразить */
export type Socket = Pick<WebSocket, 'send' | 'close' | 'readyState' | 'onopen' | 'onclose' | 'onmessage'>
type MockStream = (path: string, query: URLSearchParams, signal: AbortSignal, on: (e: LiveEvent<unknown>) => void) => Promise<void>
let mockStream: MockStream | null = null
let mockSocket: ((path: string) => Socket) | null = null

/** Моки — только в разработке: `?mock=1` включает до закрытия вкладки, `?mock=0` выключает */
export async function setupMock() {
  if (!import.meta.dev) return
  const flag = new URLSearchParams(location.search).get('mock')
  if (flag) sessionStorage.setItem('dc_mock', flag)
  if (sessionStorage.getItem('dc_mock') === '1') { const m = await import('./mock'); mock = m.handle; mockSocket = m.socket; mockStream = m.stream }
}

export async function request<T>(method: string, path: string, opts: { query?: Query, body?: unknown, type?: string, signal?: AbortSignal } = {}): Promise<T> {
  const query = new URLSearchParams()
  for (const [k, v] of Object.entries(opts.query ?? {})) if (v != null && v !== '') query.set(k, String(v))
  if (mock) return await mock(method, path, query, opts.body) as T
  const qs = query.toString()
  const file = opts.body instanceof Blob
  let res: Response
  try {
    res = await fetch(`/api${path}${qs ? `?${qs}` : ''}`, {
      method,
      credentials: 'same-origin',
      headers: { 'accept-language': lang, ...(opts.body !== undefined && { 'content-type': file ? opts.type ?? 'application/octet-stream' : 'application/json' }) },
      body: opts.body === undefined ? undefined : file ? opts.body as Blob : JSON.stringify(opts.body),
      signal: opts.signal,
    })
  }
  catch (e) {
    if ((e as Error).name === 'AbortError') throw e
    stepApi(method, path, 0)
    throw new ApiFailure(0, 'offline', '')
  }
  if (!res.ok) { stepApi(method, path, res.status); throw await failure(res) }
  if (res.status === 204 || res.status === 202) return undefined as T
  const text = await res.text()
  return (text ? JSON.parse(text) : undefined) as T
}
async function failure(res: Response) {
  const err = await res.json().catch(() => null) as ApiError | null
  const code = err?.error?.code ?? 'http'
  if (res.status === 403 && BARRED.includes(code) && !res.url.endsWith('/api/me')) barred(code, err?.error?.message ?? '')
  return new ApiFailure(res.status, code, err?.error?.message ?? '', err?.error?.field ?? undefined, err?.error ?? null)
}

/** Живой ответ (SSE): события по мере готовности. Читаем сами, а не EventSource: тот молча переподключается и начинает поиск заново */
async function stream<T>(path: string, query: Query, signal: AbortSignal, on: (e: LiveEvent<T>) => void): Promise<void> {
  const qs = new URLSearchParams()
  for (const [k, v] of Object.entries(query)) if (v != null && v !== '') qs.set(k, String(v))
  if (mockStream) return await mockStream(path, qs, signal, on as (e: LiveEvent<unknown>) => void)
  let res: Response
  try { res = await fetch(`/api${path}?${qs}`, { credentials: 'same-origin', headers: { 'accept': 'text/event-stream', 'accept-language': lang }, signal }) }
  catch (e) { if ((e as Error).name === 'AbortError') throw e; throw new ApiFailure(0, 'offline', '') }
  if (!res.ok || !res.body) throw await failure(res)
  // Старый сервер отдаёт на незнакомый адрес страницу сайта
  if (!res.headers.get('content-type')?.includes('event-stream')) throw new ApiFailure(404, 'not_found', '')
  await readEvents(res.body, (event, data) => on({ event, data: JSON.parse(data) } as LiveEvent<T>))
}

export const api = {
  get: <T>(path: string, query?: Query, signal?: AbortSignal) => request<T>('GET', path, { query, signal }),
  post: <T = void>(path: string, body: unknown = {}, query?: Query) => request<T>('POST', path, { body, query }),
  put: <T = void>(path: string, body: unknown = {}) => request<T>('PUT', path, { body }),
  patch: <T = void>(path: string, body: unknown = {}) => request<T>('PATCH', path, { body }),
  /** Файл телом запроса, как есть */
  upload: <T = void>(path: string, file: Blob, query?: Query, type?: string) => request<T>('POST', path, { body: file, query, type }),
  /** Файл на место прежнего */
  replace: <T = void>(path: string, file: Blob) => request<T>('PUT', path, { body: file, type: file.type }),
  stream,
  del: <T = void>(path: string, query?: Query, body?: unknown) => request<T>('DELETE', path, { query, body }),
  socket: (path: string): Socket => mockSocket?.(path) ?? new WebSocket(`${location.origin.replace(/^http/, 'ws')}/api${path}`),
  /** Уход со страницы: запрос переживает закрытие вкладки */
  beacon: (path: string, body: unknown) => {
    if (mock) { mock('POST', path, new URLSearchParams(), body).catch(() => {}); return }
    navigator.sendBeacon(`/api${path}`, new Blob([JSON.stringify(body)], { type: 'application/json' }))
  },
}
