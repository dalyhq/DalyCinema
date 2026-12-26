// Простой Markdown из описаний плагинов: разбираем в дерево, разметку рисует MdText. HTML остаётся текстом
export type MdSpan = { kind: 'text' | 'bold' | 'italic' | 'code', text: string } | { kind: 'link', text: string, href: string }
export type MdBlock = { kind: 'title', level: number, spans: MdSpan[] } | { kind: 'text', spans: MdSpan[] } | { kind: 'list', ordered: boolean, items: MdSpan[][] } | { kind: 'code', text: string }

export function mdSpans(s: string): MdSpan[] {
  const out: MdSpan[] = []
  let from = 0
  for (const m of s.matchAll(/`([^`]+)`|\*\*([^*]+)\*\*|\*([^*\s][^*]*)\*|\[([^\]]+)\]\(([^)\s]+)\)/g)) {
    if (m.index > from) out.push({ kind: 'text', text: s.slice(from, m.index) })
    const href = m[5]
    if (m[1]) out.push({ kind: 'code', text: m[1] })
    else if (m[2]) out.push({ kind: 'bold', text: m[2] })
    else if (m[3]) out.push({ kind: 'italic', text: m[3] })
    // javascript: и прочее ссылкой не становится
    else out.push(/^https?:\/\//i.test(href!) ? { kind: 'link', text: m[4]!, href: href! } : { kind: 'text', text: m[4]! })
    from = m.index + m[0].length
  }
  if (from < s.length) out.push({ kind: 'text', text: s.slice(from) })
  return out
}

export function mdBlocks(source: string): MdBlock[] {
  const out: MdBlock[] = []
  let par: string[] = []
  const flush = () => { if (par.length) out.push({ kind: 'text', spans: mdSpans(par.join(' ')) }); par = [] }
  const rows = source.replaceAll('\r\n', '\n').split('\n')
  for (let i = 0; i < rows.length; i++) {
    const row = rows[i]!
    if (/^\s*```/.test(row)) {
      flush()
      const body: string[] = []
      while (++i < rows.length && !/^\s*```/.test(rows[i]!)) body.push(rows[i]!)
      out.push({ kind: 'code', text: body.join('\n') })
      continue
    }
    const title = /^(#{1,6})\s+(.*)$/.exec(row)
    const item = /^\s*(?:[-*+]|(\d+)[.)])\s+(.*)$/.exec(row)
    if (title) { flush(); out.push({ kind: 'title', level: title[1]!.length, spans: mdSpans(title[2]!) }) }
    else if (item) {
      flush()
      const last = out.at(-1)
      const ordered = !!item[1]
      if (last?.kind === 'list' && last.ordered === ordered && rows[i - 1]?.trim()) last.items.push(mdSpans(item[2]!))
      else out.push({ kind: 'list', ordered, items: [mdSpans(item[2]!)] })
    }
    else if (row.trim()) par.push(row.trim())
    else flush()
  }
  flush()
  return out
}
