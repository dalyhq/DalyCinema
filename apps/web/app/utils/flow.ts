// Журнал передачи: что показать о просмотре и что скопировать для разбора. Проверяется bun test
import type { Flow, FlowDetails, FlowLine, FlowTrouble } from '~/api/types'
import { clock } from './format'

/** Самая частая беда и какую часть просмотра она портила */
export function worstOf(f: Pick<Flow, 'smooth' | 'trouble'>): { kind: FlowTrouble, share: number } | null {
  const list = Object.entries(f.trouble) as [FlowTrouble, number][]
  const all = f.smooth + list.reduce((n, x) => n + x[1], 0)
  const top = list.sort((a, b) => b[1] - a[1])[0]
  return top && all ? { kind: top[0], share: top[1] / all } : null
}
/** Кадров в секунду, пока видео шло */
export const perSec = (n: number | null | undefined, playedMs: number) => (n == null || playedMs < 1000 ? null : n * 1000 / playedMs)

/** Отчёт текстом: его присылают тому, кто разбирается */
export function flowText(d: FlowDetails): string {
  const f = d.flow
  const num = (n: number | null | undefined, k = 1, digits = 0) => (n == null ? '-' : (n / k).toFixed(digits))
  const line = (l: FlowLine) => {
    const head = `${l.at.slice(11, 19)} ${clock(l.positionMs)}`
    const h = l.health
    if (!h) return `${head} ${[l.note, l.part, l.ms != null && `${l.ms}ms`, l.text].filter(Boolean).join(' ')}`
    const s = l.served
    return `${head} ${l.trouble ?? 'ok'} played=${num(h.playedMs, 1000, 1)}/${num(h.ms, 1000, 1)}s decoded=${num(perSec(h.frames, h.playedMs), 1, 1)} dropped=${num(h.dropped)} shown=${num(perSec(h.shown, h.playedMs), 1, 1)} hz=${num(h.screenHz)} freeze=${num(h.freezeMs)}ms ahead=${num(h.aheadMs, 1000, 1)}s stalls=${h.stalls}/${num(h.stallMs)}ms seeks=${h.seeks} net=${num(h.netBps, 1e6, 1)}Mbit rate=${num(h.rate, 1, 3)} drift=${num(h.driftMs)}ms${h.hidden ? ' hidden' : ''}${h.error ? ` error="${h.error}"` : ''} | parts=${s?.parts ?? 0} sent=${num(s?.bytes, 1e6, 1)}MB wait=${s?.waitMs ?? 0}ms failed=${s?.failed ?? 0}${l.torrent ? ` torrent=${num(l.torrent.downBps, 1e6, 1)}MB/s peers=${l.torrent.peers}` : ''}`
  }
  return [
    `DalyCinema flow ${f.id}`, `${f.startedAt} — ${f.lastAt}`, `device: ${f.device ?? f.platform}`, `way: ${JSON.stringify(f.way)}`, `about: ${JSON.stringify(f.about)}`,
    `smooth=${f.smooth} trouble=${JSON.stringify(f.trouble)}`, '', ...[...d.lines].reverse().map(line),
  ].join('\n')
}
