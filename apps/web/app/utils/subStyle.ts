import type { SubtitleStyle } from '~/api/types'

const FONTS: Record<SubtitleStyle['font'], string> = {
  default: '"Onest Variable", Onest, system-ui, sans-serif', serif: 'Georgia, "Times New Roman", serif', mono: 'ui-monospace, Menlo, Consolas, monospace', casual: '"Comic Sans MS", "Chalkboard SE", "Comic Neue", cursive',
}
const OUTLINE: Record<SubtitleStyle['outline'], string> = {
  none: 'none',
  outline: '-1.5px 0 1px #000, 1.5px 0 1px #000, 0 -1.5px 1px #000, 0 1.5px 1px #000, 1px 1px 1px #000, -1px -1px 1px #000, 1px -1px 1px #000, -1px 1px 1px #000',
  shadow: '0 2px 4px rgba(0, 0, 0, .95), 0 0 12px rgba(0, 0, 0, .7)',
}
export const hexRgba = (hex: string, a: number) => {
  const n = /^#([0-9a-f]{6})$/i.exec(hex)
  return n ? `rgba(${[0, 2, 4].map(i => parseInt(n[1]!.slice(i, i + 2), 16)).join(', ')}, ${a})` : `rgba(0, 0, 0, ${a})`
}
/** Вид субтитров → переменные CSS для .sub-line. Размер — множитель: сам кегль зависит от кадра */
export function subCss(s: SubtitleStyle): Record<string, string> {
  return {
    '--sub-k': String(clamp(s.size, 50, 250) / 100), '--sub-font': FONTS[s.font] ?? FONTS.default, '--sub-color': /^#[0-9a-f]{6}$/i.test(s.color) ? s.color : '#ffffff',
    '--sub-back': s.opacity > 0 ? hexRgba(s.background, clamp(s.opacity, 0, 1)) : 'transparent', '--sub-edge': OUTLINE[s.outline] ?? OUTLINE.outline, '--sub-y': `${clamp(s.position, 0, 40)}%`,
  }
}
