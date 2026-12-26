/** Разбор text/event-stream: события через пустую строку, данные могут идти в несколько строк */
export async function readEvents(body: ReadableStream<Uint8Array>, on: (event: string, data: string) => void) {
  const reader = body.getReader()
  const decoder = new TextDecoder()
  let rest = ''
  const flush = (block: string) => {
    let event = 'message'
    const data: string[] = []
    for (const line of block.split('\n')) {
      if (line.startsWith('event:')) event = line.slice(6).trim()
      else if (line.startsWith('data:')) data.push(line.slice(line[5] === ' ' ? 6 : 5))
    }
    if (data.length) on(event, data.join('\n'))
  }
  for (;;) {
    const { done, value } = await reader.read()
    // \r в конце куска может быть половиной \r\n — нормализуем, когда блок собран
    rest += done ? decoder.decode() : decoder.decode(value, { stream: true })
    const blocks = rest.replace(/\r\n/g, '\n').split('\n\n')
    rest = blocks.pop()!
    blocks.forEach(flush)
    if (done) { if (rest.trim()) flush(rest); return }
  }
}
