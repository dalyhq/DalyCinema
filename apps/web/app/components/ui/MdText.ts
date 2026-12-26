import type { MdSpan } from '~/utils/markdown'
import { h } from 'vue'

const TAG = { bold: 'strong', italic: 'em', code: 'code' } as const
const spans = (list: MdSpan[]) => list.map(s => (s.kind === 'text' ? s.text : s.kind === 'link' ? h('a', { class: 'link', href: s.href, target: '_blank', rel: 'noopener noreferrer' }, s.text) : h(TAG[s.kind], s.text)))
/** Текст автора плагина. Собираем узлами, а не HTML: вставить свою разметку он не может */
export default defineComponent({
  props: { text: { type: String, required: true } },
  setup: props => () => h('div', { class: 'md' }, mdBlocks(props.text).map((b) => {
    if (b.kind === 'title') return h(b.level > 1 ? 'h4' : 'h3', spans(b.spans))
    if (b.kind === 'list') return h(b.ordered ? 'ol' : 'ul', b.items.map(i => h('li', spans(i))))
    return b.kind === 'code' ? h('pre', { tabindex: 0 }, b.text) : h('p', spans(b.spans))
  })),
})
