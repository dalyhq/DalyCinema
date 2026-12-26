/** Файл забирает сам браузер: видна докачка и сколько осталось */
export function saveFile(path: string) {
  const a = Object.assign(document.createElement('a'), { href: `/api${path}`, download: '' })
  document.body.append(a)
  a.click()
  a.remove()
}
