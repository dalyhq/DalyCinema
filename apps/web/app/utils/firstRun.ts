const WORDS = {
  movies: /^(movies?|films?|фильмы?|фільми?|кино|кіно)$/i,
  series: /^(series|shows?|tv|tv[ ._-]?shows?|сериалы?|серіали?)$/i,
  anime: /^(anime|аниме|аніме)$/i,
}
/** Папка, по названию которой и так ясно, что внутри. */
export function guessFolder(kind: keyof typeof WORDS, dirs: { name: string, path: string }[]) {
  return dirs.find(d => WORDS[kind].test(d.path.split('/').pop() ?? d.name))?.path
}
